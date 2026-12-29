//! Native port adapter. CoreMIDI/ALSA/Windows bytes cross a dedicated bounded
//! queue; parsing and the shared musical policy run only in the music worker.
use midir::{MidiInput, MidiInputConnection};
use note_core::midi_input::{NativeConfiguration, NativeDevice, NativeInput, NativeState};
use note_native_audio::audio_input::mono_ns;
use note_native_audio::control::{Forget, Host, MidiPlayer};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
    Arc,
};

const PACKET_BYTES: usize = 256;
const PACKETS: usize = 1024;
// MiniLab 37 ARTURIA program, not the DAW-program screen (04 02).
// Field 1 is the instrument name below the smaller field 2 label.
// Only printable seven-bit text may
// enter the packet, including when a library instrument has a custom name.
fn display_text(browsing: bool, name: &str) -> Vec<u8> {
    let mut bytes = vec![0xf0, 0, 0x20, 0x6b, 0x7f, 0x42, 4, 1, 0x60, 1];
    bytes.extend(name.chars().take(20).map(|c| {
        if c.is_ascii_graphic() || c == ' ' { c as u8 } else { b'?' }
    }));
    bytes.extend([0, 2]);
    bytes.extend_from_slice(if browsing { b"Browsing" } else { b"Playing" });
    bytes.extend([0, 0xf7]);
    bytes
}

#[test]
fn minilab_display_bounds_untrusted_text() {
    let screen = display_text(true, "Clav\0\u{f7}0123456789abcdefghijklmnop");
    assert_eq!(&screen[..10], &[0xf0, 0, 0x20, 0x6b, 0x7f, 0x42, 4, 1, 0x60, 1]);
    assert_eq!(&screen[10..], b"Clav??0123456789abcd\0\x02Browsing\0\xf7");
    assert!(screen[1..screen.len()-1].iter().all(|b| *b < 128));
    assert_eq!(&display_text(false, "Organ")[10..], b"Organ\0\x02Playing\0\xf7");
}

fn mini_port(name: &str, suffix: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(' ', "");
    name.strip_suffix(suffix)
        .is_some_and(|n| matches!(n, "minilab37" | "arturiaminilab37"))
}
// Only used for a paired MiniLab DAW port. Its Arturia program sends CCs,
// while MCU sends notes. Normalize both to the same Mackie transport IDs.
// The instrument port must remain free to play and learn these numbers.
fn daw_button(status: u8, number: u8, value: u8) -> Option<(u8, bool)> {
    let button = match (status, number) {
        (0x80 | 0x90, n) => n,
        (0xb0, 105) => 46, // loop
        (0xb0, 106) => 93, // stop
        (0xb0, 107) => 94, // play
        (0xb0, 108) => 95, // record
        _ => return None,
    };
    Some((button, status != 0x80 && value > 0))
}
/// A port that is not a keyboard: a controller's DAW or control-surface port
/// (opened as one it would double what the keys send, or play its buttons as
/// notes) and macOS's own bus. Left closed unless the player turns it on.
fn not_a_keyboard(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    mini_port(name, "daw")
        || lower.starts_with("iac ")
        || words.any(|w| matches!(w, "daw" | "mcu" | "hui" | "mackie"))
}
/// Whether `saved` (a choice kept between runs) is this device: by id, or by
/// name once its saved id is nowhere to be seen (some ports come back with a
/// new one).
fn chosen(saved: &[NativeDevice], device: &NativeDevice, present: &[NativeDevice]) -> bool {
    saved.iter().any(|s| {
        (!s.id.is_empty() && s.id == device.id)
            || (!s.name.is_empty() && s.name == device.name && !present.iter().any(|p| p.id == s.id))
    })
}
fn same_device(a: &NativeDevice, b: &NativeDevice) -> bool {
    a.id == b.id || (!a.name.is_empty() && a.name == b.name)
}
/// Whether a port plays: every keyboard does until the player turns it off.
fn plays(device: &NativeDevice, off: &[NativeDevice], on: &[NativeDevice], present: &[NativeDevice]) -> bool {
    !chosen(off, device, present) && (!not_a_keyboard(&device.name) || chosen(on, device, present))
}

/// Ports can still be appearing this long after MIDI comes on; they were
/// plugged in all along.
const SETTLE_SECONDS: f64 = 2.0;

struct Packet {
    daw: bool,
    /// The connection it came through; one since closed is stale.
    handle: u32,
    len: usize,
    bytes: [u8; PACKET_BYTES],
    /// The port's timestamp (midir: microseconds on the platform's MIDI
    /// clock; CoreMIDI's is the host clock).
    stamp: u64,
    /// When the callback received it (`audio_input::mono_ns`).
    received: u64,
}
/// A stamp further than this before its reception is not this packet's
/// (a broken or foreign clock): the packet is placed when it arrived.
const MAX_DELIVERY_NS: i128 = 250_000_000;
/// The port clock's lead over the process clock (`audio_input::mono_ns`),
/// in ns, where midir's stamps are on a clock this process can read.
/// CoreMIDI's are the host clock (`AudioConvertHostTimeToNanos`, which is
/// `CLOCK_UPTIME_RAW`), the clock `std::time::Instant` reads on macOS: the
/// two differ by a constant. Elsewhere packets are placed at reception.
#[cfg(target_os = "macos")]
fn port_clock_lead() -> Option<i128> {
    extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const CLOCK_UPTIME_RAW: u32 = 8;
    let before = mono_ns();
    // SAFETY: a libSystem clock read with a valid clock id; no pointers.
    let port = unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) };
    let after = mono_ns();
    (port != 0).then(|| i128::from(port) - (i128::from(before) + i128::from(after)) / 2)
}
#[cfg(not(target_os = "macos"))]
fn port_clock_lead() -> Option<i128> {
    None
}
/// The moment (`audio_input::mono_ns`) a packet stamped `stamp` µs on the
/// port clock and received at `received` was played: its stamp when the
/// port clock is known (`lead`) and the stamp is at most
/// [`MAX_DELIVERY_NS`] before reception, else its reception. Never after
/// it arrived.
fn played(stamp: u64, received: u64, lead: Option<i128>) -> u64 {
    let received_ns = i128::from(received);
    lead.map(|lead| i128::from(stamp) * 1000 - lead)
        .filter(|played| *played >= received_ns - MAX_DELIVERY_NS)
        .map_or(received, |played| played.clamp(0, received_ns) as u64)
}
// A fast replug can replace the endpoint between scans while preserving
// its public ID. Keep the actual source the subscription was opened on.
#[cfg(target_os = "macos")]
fn online_source(id: &str) -> Option<coremidi::Source> {
    let source = coremidi::Source::from_unique_id(id.parse().ok()?)?;
    let offline = source.get_property(&coremidi::Properties::offline()).unwrap_or(false);
    (!offline).then_some(source)
}

struct InputPort {
    /// None only for a test's stand-in port.
    _connection: Option<MidiInputConnection<()>>,
    #[cfg(target_os = "macos")]
    source: Option<coremidi::Source>,
}
impl InputPort {
    fn current(&self, id: &str) -> bool {
        #[cfg(target_os = "macos")]
        { self.source.is_none() || online_source(id) == self.source }
        #[cfg(not(target_os = "macos"))]
        { let _ = id; true }
    }
}

/// An open keyboard.
struct Open {
    device: NativeDevice,
    handle: u32,
    arrived: bool,
    port: InputPort,
}
/// The longest wait before opening a keyboard that would not open again.
const MAX_RETRY_SECONDS: f64 = 8.0;
pub struct Midi {
    pub(crate) output_gate: Option<note_native_audio::lifecycle::Lifecycle>,
    player: MidiPlayer,
    state: NativeState,
    /// Every open keyboard: the only record of which inputs play.
    ports: Vec<Open>,
    /// A keyboard that would not open: how often, and when to try again
    /// (wall seconds), backing off.
    failures: std::collections::BTreeMap<String, (u32, f64)>,
    /// The paired MiniLab DAW port, open for its transport buttons.
    daw: Option<(String, u32, InputPort)>,
    display: Option<midir::MidiOutputConnection>,
    daw_down: std::collections::BTreeSet<u8>,
    daw_decoder: note_core::midi_input::StreamParser,
    enumerator: Option<MidiInput>,
    sender: SyncSender<Packet>,
    receiver: Receiver<Packet>,
    overflow: Arc<AtomicBool>,
    last_handle: u32,
    last_refresh: f64,
    /// When MIDI came on (wall seconds): what opens just after was there
    /// already.
    since: f64,
    /// The port the player just switched on.
    asked: Option<String>,
    /// The input gate (restoring, closing): kept apart from the ports.
    paused: bool,
    /// Wakes the control thread as a packet arrives (session.rs).
    waker: crate::session::Waker,
    /// Only ports named with this are opened: an isolated QA run must never
    /// attach to the musician's own keyboards.
    only: Option<String>,
    /// Stands in for the system's port list in tests.
    #[cfg(test)]
    fake: Option<Vec<NativeDevice>>,
}
impl Default for Midi {
    fn default() -> Self {
        let (sender, receiver) = mpsc::sync_channel(PACKETS);
        Self {
            player: MidiPlayer::default(),
            output_gate: None,
            state: NativeState {
                status: "Your MIDI keyboard plays the selected instrument.".into(),
                ..Default::default()
            },
            ports: Vec::new(),
            failures: Default::default(),
            daw: None,
            display: None,
            daw_down: Default::default(),
            daw_decoder: Default::default(),
            enumerator: None,
            sender,
            receiver,
            overflow: Arc::new(AtomicBool::new(false)),
            last_handle: 0,
            last_refresh: f64::NEG_INFINITY,
            since: 0.0,
            asked: None,
            paused: false,
            waker: Default::default(),
            only: std::env::var_os("NOTE_DESKTOP_QA_DIR").map(|_| "NOTE private QA ".to_owned()),
            #[cfg(test)]
            fake: None,
        }
    }
}
impl Midi {
    /// Packets wake the control thread through `waker`.
    pub(crate) fn waking(
        mut self,
        waker: crate::session::Waker,
        discovery: Option<MidiInput>,
    ) -> Self {
        self.enumerator = discovery;
        self.waker = waker;
        self
    }
    pub fn snapshot(&self) -> NativeState {
        NativeState {
            inputs: self
                .ports
                .iter()
                .map(|p| NativeInput {
                    id: p.device.id.clone(),
                    name: p.device.name.clone(),
                    handle: p.handle,
                    channel: self.player.channel(p.handle),
                    arrived: p.arrived,
                })
                .collect(),
            daw: self.daw.as_ref().map(|d| d.0.clone()),
            configuration: self.player.configuration,
            held: self.player.held(),
            pedalled: self.player.pedalled(),
            sustain: self.player.sustain(),
            wheel: self.player.wheel(),
            modulation: self.player.modulation(),
            messages: self.player.messages,
            ..self.state.clone()
        }
    }
    fn open_port(&self, input: &NativeDevice) -> Option<u32> {
        self.ports.iter().find(|p| &p.device == input).map(|p| p.handle)
    }
    pub fn configure(&mut self, host: &mut Host, c: NativeConfiguration) -> Result<(), String> {
        self.player.configure(host, c)
    }
    // Best-effort screen feedback on the paired DAW port only. No program
    // change or controller configuration. Never send from the audio callback.
    pub fn display(&mut self, input: &NativeDevice, browsing: bool, name: &str) {
        if self.daw.is_none() || self.open_port(input).is_none() || !mini_port(&input.name, "midi") {
            return;
        }
        if self.display.is_none() {
            let Ok(out) = midir::MidiOutput::new("NOTE MiniLab display") else { return };
            let mut matches = out.ports().into_iter().filter(|p| {
                out.port_name(p).is_ok_and(|name| mini_port(&name, "daw"))
            });
            let Some(port) = matches.next() else { return };
            if matches.next().is_some() { return; }
            self.display = out.connect(&port, "NOTE instrument name").ok();
        }
        if let Some(display) = &mut self.display {
            if display.send(&display_text(browsing, name)).is_err() {
                self.display = None;
            }
        }
    }
    // A late panel edit must never retune a different keyboard: each of
    // these names the keyboard it is for.
    pub fn modulation(&mut self, input: &NativeDevice, channels: u16) {
        if let Some(handle) = self.open_port(input) {
            self.player.keyboard(handle).modulation_channels = channels;
        }
    }
    pub fn velocity(&mut self, input: &NativeDevice, curve: &[u8]) -> Result<(), String> {
        if let Some(handle) = self.open_port(input) {
            self.player.keyboard(handle).set_velocity_curve(curve)?;
        }
        Ok(())
    }
    pub fn channel(&mut self, host: &mut Host, input: &NativeDevice, channel: Option<u8>) -> Result<(), String> {
        if let Some(handle) = self.open_port(input) {
            self.player.set_channel(host, handle, channel)?;
        }
        Ok(())
    }
    fn clear_packets(&mut self) {
        self.daw_decoder = Default::default();
        for _ in 0..PACKETS {
            if self.receiver.try_recv().is_err() {
                break;
            }
        }
        self.overflow.store(false, Ordering::Release);
    }
    /// The session's release lane (a release, a panic, the closing save, or
    /// a note-off that met a full command queue): every player note goes,
    /// but the keyboard is still there. Packets already queued are read for
    /// their pedal and wheel moves only, as while paused, so a pedal lift in
    /// flight is not lost and no note sustains on a pedal the foot left.
    pub fn reset(&mut self, host: &mut Host) -> Result<(), String> {
        self.observe_queued(host)?;
        self.player.reset(host)
    }
    fn observe_queued(&mut self, host: &mut Host) -> Result<(), String> {
        for _ in 0..PACKETS {
            let Ok(packet) = self.receiver.try_recv() else {
                break;
            };
            if !packet.daw && self.ports.iter().any(|p| p.handle == packet.handle) {
                self.player.observe(host, packet.handle, &packet.bytes[..packet.len])?;
            }
        }
        // The producer can overflow again as we drain. Only pump consumes
        // that flag, before the recovery pass, never after it.
        Ok(())
    }
    pub fn panic(&mut self, host: &mut Host) -> Result<(), String> {
        self.clear_packets();
        self.player.panic(host)
    }
    /// Close keyboard `index`: its own notes and pedal let go.
    fn close_port(&mut self, host: &mut Host, index: usize) -> Result<Open, String> {
        let open = self.ports.remove(index);
        if self.state.current == open.handle {
            self.state.current = 0;
        }
        self.player.drop_keyboard(host, open.handle)?;
        Ok(open)
    }
    fn close_all(&mut self, host: &mut Host) -> Result<(), String> {
        self.drop_daw(host);
        self.ports.clear();
        self.state.current = 0;
        self.clear_packets();
        self.player.release(host)
    }
    fn reset_discovery(&mut self) {
        // CoreMIDI's list is process-wide. Keep the main-loop client alive,
        // including when a scan finds no devices or MIDI is turned off.
        if !cfg!(target_os = "macos") {
            self.enumerator = None;
        }
    }
    pub fn disconnect(&mut self, host: &mut Host) -> Result<(), String> {
        self.state.enabled = false;
        self.close_all(host)?;
        self.reset_discovery();
        self.failures.clear();
        self.state.devices.clear();
        self.state.waiting.clear();
        self.state.error = None;
        self.state.status = "MIDI disconnected.".into();
        Ok(())
    }
    /// Turn MIDI on: every keyboard plays but the ones in `off`, and the
    /// other ports named in `on`. Once MIDI is on this is the page's
    /// "Refresh MIDI devices": this session's choices stand.
    pub fn connect(&mut self, host: &mut Host, off: Vec<NativeDevice>, on: Vec<NativeDevice>) -> Result<(), String> {
        if !self.state.enabled {
            self.state.enabled = true;
            self.since = host.wall;
            self.state.off = off;
            self.state.on = on;
        }
        self.rescan(host)
    }
    /// An explicit Look again must retry now, even after an open error.
    pub fn rescan(&mut self, host: &mut Host) -> Result<(), String> {
        self.reset_discovery();
        self.failures.clear();
        self.refresh(host)
    }
    /// Turn one port on or off; the choice is kept.
    pub fn switch(&mut self, host: &mut Host, id: &str, on: bool) -> Result<(), String> {
        let device = self
            .state
            .devices
            .iter()
            .chain(&self.state.off)
            .chain(&self.state.on)
            .chain(&self.state.waiting)
            .find(|d| d.id == id)
            .cloned()
            .unwrap_or_else(|| NativeDevice { id: id.to_owned(), name: String::new() });
        self.state.off.retain(|d| !same_device(d, &device));
        self.state.on.retain(|d| !same_device(d, &device));
        self.state.waiting.retain(|d| !same_device(d, &device));
        if on {
            if not_a_keyboard(&device.name) {
                self.state.on.push(device.clone());
            }
            if !self.state.enabled {
                self.state.enabled = true;
                self.since = host.wall;
            }
            self.asked = Some(id.to_owned());
            self.failures.remove(id);
        } else {
            if let Some(index) = self.ports.iter().position(|p| p.device.id == id) {
                self.close_port(host, index)?;
            }
            self.state.off.push(device);
        }
        let result = self.refresh(host);
        self.asked = None;
        result
    }
    fn input_port(
        &self,
        device: &NativeDevice,
        daw: bool,
        handle: u32,
    ) -> Result<InputPort, String> {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return if fake.contains(device) {
                Ok(InputPort { _connection: None, #[cfg(target_os = "macos")] source: None })
            } else {
                Err("The MIDI keyboard is offline.".into())
            };
        }
        #[cfg(target_os = "macos")]
        let source = online_source(&device.id).ok_or("The MIDI keyboard is offline.")?;
        let mut input = MidiInput::new("NOTE keyboard").map_err(|e| e.to_string())?;
        input.ignore(midir::Ignore::None);
        let port = input
            .find_port_by_id(&device.id)
            .ok_or("The MIDI keyboard is no longer available.")?;
        let sender = self.sender.clone();
        let overflow = self.overflow.clone();
        let waker = self.waker.clone();
        let connection = input
            .connect(
                &port,
                "NOTE input",
                move |stamp, bytes, _| {
                    // Never allocate, parse or call the musical owner in this callback.
                    // Clock and Active Sensing carry no note or controller
                    // data. Do not let them consume slots needed by releases.
                    if bytes.iter().all(|&b| b >= 248) {
                        return;
                    }
                    let received = mono_ns();
                    if bytes.len() > PACKET_BYTES {
                        overflow.store(true, Ordering::Release);
                        return;
                    }
                    let mut packet = Packet {
                        daw,
                        handle,
                        len: bytes.len(),
                        bytes: [0; PACKET_BYTES],
                        stamp,
                        received,
                    };
                    packet.bytes[..bytes.len()].copy_from_slice(bytes);
                    if sender.try_send(packet).is_err() {
                        overflow.store(true, Ordering::Release);
                    }
                    waker.wake();
                },
                (),
            )
            .map_err(|e| e.to_string())?;
        Ok(InputPort {
            _connection: Some(connection),
            #[cfg(target_os = "macos")]
            source: Some(source),
        })
    }
    fn drop_daw(&mut self, host: &mut Host) {
        self.display = None;
        self.daw = None;
        self.release_daw_buttons(host);
    }
    /// The keyboard the DAW port's buttons belong to.
    fn mini_handle(&self) -> u32 {
        self.ports.iter().find(|p| mini_port(&p.device.name, "midi")).map_or(0, |p| p.handle)
    }
    fn release_daw_buttons(&mut self, host: &mut Host) {
        self.daw_decoder = Default::default();
        // A release packet may have gone missing with the port. Unlatch
        // only those transport buttons, leaving the piano and pedal alone.
        let source = self.mini_handle();
        for number in std::mem::take(&mut self.daw_down) {
            self.player.daw_button(host, source, number, false);
        }
    }
    fn next_handle(&mut self) -> Result<u32, String> {
        self.last_handle = self.last_handle.checked_add(1).ok_or("Native MIDI connections exhausted.")?;
        Ok(self.last_handle)
    }
    // CoreMIDI can enumerate the music and transport ports independently.
    // Pair only a unique MiniLab pair. Keep the music connection alive.
    fn sync_daw(&mut self, host: &mut Host) -> Result<(), String> {
        let ports = &self.state.devices;
        let mut candidates = ports.iter().filter(|p| mini_port(&p.name, "daw"));
        let desired = candidates.next().filter(|daw| {
            candidates.next().is_none()
                && ports.iter().filter(|p| mini_port(&p.name, "midi")).count() == 1
                && self.ports.iter().any(|p| mini_port(&p.device.name, "midi"))
                // Turned on as a keyboard of its own, it is that instead.
                && !self.ports.iter().any(|p| p.device.id == daw.id)
        });
        if self.daw.as_ref().map(|d| &d.0) != desired.map(|d| &d.id)
            || self.daw.as_ref().is_some_and(|(id, _, port)| !port.current(id))
        {
            let desired = desired.cloned();
            self.drop_daw(host);
            if let Some(port) = desired {
                let handle = self.next_handle()?;
                if let Ok(connection) = self.input_port(&port, true, handle) {
                    self.daw = Some((port.id, handle, connection));
                }
            }
        }
        Ok(())
    }
    fn open(&mut self, host: &mut Host, device: NativeDevice) -> Result<(), String> {
        let handle = self.next_handle()?;
        match self.input_port(&device, false, handle) {
            Ok(port) => {
                self.player.keyboard(handle).set_minilab(mini_port(&device.name, "midi"));
                self.failures.remove(&device.id);
                self.state.waiting.retain(|d| !same_device(d, &device));
                self.state.error = None;
                let arrived = host.wall - self.since > SETTLE_SECONDS && self.asked.as_ref() != Some(&device.id);
                self.ports.push(Open { device, handle, arrived, port });
            }
            Err(error) => {
                let failures = self.failures.get(&device.id).map_or(1, |f| f.0.saturating_add(1));
                self.failures.insert(device.id, (failures, host.wall + retry_delay(failures)));
                self.state.error = Some(error);
            }
        }
        Ok(())
    }
    fn list(&mut self) -> Option<Vec<NativeDevice>> {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return Some(fake.clone());
        }
        if self.enumerator.is_none() {
            match MidiInput::new("NOTE devices") {
                Ok(input) => self.enumerator = Some(input),
                Err(error) => {
                    self.state.error = Some(error.to_string());
                    self.state.status = "MIDI is unavailable. Try connecting again.".into();
                    return None;
                }
            }
        }
        let input = self.enumerator.as_ref().unwrap();
        #[allow(unused_mut)]
        let mut devices: Vec<NativeDevice> = input
            .ports()
            .into_iter()
            .filter_map(|p| {
                input
                    .port_name(&p)
                    .ok()
                    .filter(|name| !crate::midi_out::own_source(name))
                    .map(|name| NativeDevice { id: p.id(), name })
            })
            .collect();
        #[cfg(target_os = "macos")]
        devices.retain(|d| online_source(&d.id).is_some());
        Some(devices)
    }
    pub fn refresh(&mut self, host: &mut Host) -> Result<(), String> {
        if !self.state.enabled {
            return Ok(());
        }
        self.last_refresh = host.wall;
        let Some(devices) = self.list() else { return Ok(()) };
        self.state.devices = devices;
        // Unplugged (or replaced under the same id): let its keys go and
        // wait for it. A replaced one is opened on the next scan, so the
        // page sees it leave and applies its settings again.
        let mut replaced = Vec::new();
        let mut index = 0;
        while index < self.ports.len() {
            let open = &self.ports[index];
            let listed = self.state.devices.iter().any(|d| d.id == open.device.id);
            if listed && open.port.current(&open.device.id) {
                index += 1;
                continue;
            }
            let gone = self.close_port(host, index)?.device;
            if listed {
                replaced.push(gone.id.clone());
            }
            self.state.waiting.retain(|d| !same_device(d, &gone));
            self.state.waiting.push(gone);
        }
        let wanted: Vec<NativeDevice> = self
            .state
            .devices
            .iter()
            .filter(|d| plays(d, &self.state.off, &self.state.on, &self.state.devices))
            .filter(|d| self.only.as_ref().is_none_or(|only| d.name.starts_with(only.as_str())))
            .filter(|d| !self.ports.iter().any(|p| p.device.id == d.id) && !replaced.contains(&d.id))
            .filter(|d| self.failures.get(&d.id).is_none_or(|f| host.wall >= f.1))
            .cloned()
            .collect();
        for device in wanted {
            self.open(host, device)?;
        }
        // A failed or empty enumeration (e.g. after sleep) must not
        // leave the next automatic scan bound to a stale system client.
        if self.state.devices.is_empty() {
            self.reset_discovery();
        }
        self.sync_daw(host)?;
        self.state.status = if !self.ports.is_empty() {
            format!(
                "Connected · {}{}",
                self.ports.iter().map(|p| p.device.name.as_str()).collect::<Vec<_>>().join(", "),
                if self.daw.is_some() { " + DAW" } else { "" }
            )
        } else if let Some(gone) = self.state.waiting.last() {
            let name = if gone.name.is_empty() { "MIDI keyboard" } else { &gone.name };
            format!("{name} disconnected. Waiting for it to return.")
        } else if !self.failures.is_empty() {
            "Could not connect the MIDI keyboard. Try again.".into()
        } else {
            "No keyboard connected. Plug one in to continue.".into()
        };
        Ok(())
    }
    pub fn pump(&mut self, host: &mut Host, paused: bool) -> Result<(), String> {
        self.player.synchronize(host)?;
        if paused && !self.paused {
            // Nothing may sound while paused, but the keyboard is still
            // there: the pedal stays as the player's foot holds it. Packets
            // already queued are read below for their pedal moves only.
            self.player.forget(host, Forget::Notes)?;
        }
        if self.paused != paused {
            self.daw_decoder = Default::default();
        }
        self.paused = paused;
        if self.state.enabled && host.wall - self.last_refresh >= 0.5 {
            self.refresh(host)?;
        }
        if self.overflow.swap(false, Ordering::AcqRel) {
            self.state.overflows = self.state.overflows.saturating_add(1);
            // A discarded backlog can contain the only pedal lift or
            // wheel return. Read those controls in order, never sounding
            // strikes. Packet loss breaks running status on both ports.
            self.release_daw_buttons(host);
            self.observe_queued(host)?;
            self.player.forget(host, Forget::Notes)?;
            self.state.error = Some(
                "MIDI input was too busy. Held MIDI notes were released; playback continues."
                    .into(),
            );
        }
        let lead = port_clock_lead();
        for _ in 0..256 {
            let Ok(packet) = self.receiver.try_recv() else {
                break;
            };
            if packet.daw {
                if self.daw.as_ref().is_none_or(|d| d.1 != packet.handle) {
                    continue;
                }
                if !paused {
                    for &byte in &packet.bytes[..packet.len] {
                        let Some(m) = self.daw_decoder.push(f64::from(byte)) else { continue };
                        if let Some((button, pressed)) =
                            daw_button(m.status as u8, m.data1 as u8, m.data2 as u8)
                        {
                            if pressed {
                                self.daw_down.insert(button);
                            } else {
                                self.daw_down.remove(&button);
                            }
                            let source = self.mini_handle();
                            self.player.daw_button(host, source, button, pressed);
                        }
                    }
                }
                continue;
            }
            if !self.ports.iter().any(|p| p.handle == packet.handle) {
                continue;
            }
            if paused {
                // Track the pedal and wheel; sound nothing.
                self.player.observe(host, packet.handle, &packet.bytes[..packet.len])?;
            } else {
                self.state.current = packet.handle;
                // Recorded where the player heard it, sounding at once.
                let played = played(packet.stamp, packet.received, lead);
                // The interpreter owns channel filtering, the drum map and
                // running status. Raw packet shape cannot tell us which
                // messages actually reached the player.
                if self
                    .player
                    .packet_from(host, packet.handle, &packet.bytes[..packet.len], Some(played))?
                {
                    if let Some(gate) = &self.output_gate {
                        gate.resume_output_after(played);
                    }
                }
            }
        }
        // Also what a changed mapping or a closed keyboard left the wheel at.
        self.player.follow_wheel(host)?;
        host.apply_live_mod()?;
        Ok(())
    }
}
/// How long to wait before opening, again, a keyboard that would not open
/// `failures` times in a row.
fn retry_delay(failures: u32) -> f64 {
    (0.5 * 2f64.powi(failures.saturating_sub(1).min(8) as i32)).min(MAX_RETRY_SECONDS)
}
/// Private acceptance fixture: actual OS virtual MIDI sources, never a direct
/// call into the musical engine. The desktop only exposes it in isolated QA.
#[doc(hidden)]
#[derive(Default)]
pub struct QaSources {
    ports: std::collections::BTreeMap<u8, Arc<std::sync::Mutex<midir::MidiOutputConnection>>>,
    cancel: Arc<AtomicBool>,
    jobs: Vec<std::thread::JoinHandle<Result<(), String>>>,
}
impl QaSources {
    pub fn command(
        &mut self,
        action: &str,
        key: u8,
        bytes: &[u8],
    ) -> Result<serde_json::Value, String> {
        if key > 1 || bytes.len() > 256 {
            return Err("Invalid MIDI fixture command.".into());
        }
        let name = format!("NOTE private QA {} {key}", std::process::id());
        match action {
            "create" => {
                if self.ports.contains_key(&key) {
                    return Err("The QA port already exists.".into());
                }
                #[cfg(unix)]
                {
                    use midir::os::unix::VirtualOutput;
                    let port = midir::MidiOutput::new("NOTE private QA")
                        .map_err(|e| e.to_string())?
                        .create_virtual(&name)
                        .map_err(|e| e.to_string())?;
                    self.ports
                        .insert(key, Arc::new(std::sync::Mutex::new(port)));
                }
                #[cfg(not(unix))]
                {
                    return Err("This fixture requires OS virtual MIDI ports.".into());
                }
            }
            "drop" => {
                self.finish_jobs()?;
                self.ports.remove(&key);
            }
            "send" => self
                .ports
                .get(&key)
                .ok_or("QA port missing")?
                .lock()
                .map_err(|_| "QA port lock")?
                .send(bytes)
                .map_err(|e| e.to_string())?,
            "sequence" | "glissando" | "chords" => {
                let port = self.ports.get(&key).ok_or("QA port missing")?.clone();
                let cancel = self.cancel.clone();
                let passage = if action == "glissando" {
                    (0..100)
                        .flat_map(|strike| {
                            let note = 48 + strike % 36;
                            [(20, vec![0x90, note, 100]), (20, vec![0x80, note, 0])]
                        })
                        .collect::<Vec<_>>()
                } else if action == "chords" {
                    let on = (48..80).flat_map(|n| [0x90, n, 100]).collect::<Vec<_>>();
                    let off = (48..80).flat_map(|n| [0x80, n, 0]).collect::<Vec<_>>();
                    let mut chords = vec![(100, on); 5];
                    chords.push((100, off));
                    chords
                } else {
                    vec![
                        (100, vec![0x90, 60, 100]),
                        (150, vec![0x80, 60, 0]),
                        (100, vec![0x90, 67, 90]),
                        (150, vec![0x80, 67, 0]),
                    ]
                };
                self.jobs.push(
                    std::thread::Builder::new()
                        .name("note-midi-qa-source".into())
                        .spawn(move || {
                            for (delay, message) in passage {
                                std::thread::sleep(std::time::Duration::from_millis(delay));
                                if cancel.load(Ordering::Acquire) {
                                    return Ok(());
                                }
                                port.lock()
                                    .map_err(|_| "QA port lock")?
                                    .send(&message)
                                    .map_err(|e| e.to_string())?;
                            }
                            Ok(())
                        })
                        .map_err(|e| e.to_string())?,
                );
            }
            "complete" => self.finish_jobs()?,
            _ => return Err("Unknown MIDI fixture command.".into()),
        }
        Ok(serde_json::json!({"name":name}))
    }
    fn finish_jobs(&mut self) -> Result<(), String> {
        for job in self.jobs.drain(..) {
            job.join().map_err(|_| "QA MIDI source thread failed")??;
        }
        Ok(())
    }
}
impl Drop for QaSources {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        let _ = self.finish_jobs();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use note_native_audio::render::{Renderer, BLOCK};
    fn device(id: &str, name: &str) -> NativeDevice {
        NativeDevice { id: id.into(), name: name.into() }
    }
    fn engine() -> (Renderer, Host) {
        let (r, p) = Renderer::new(48000).unwrap();
        (r, Host::interactive(p, 48000, None).unwrap())
    }
    /// Stand-in ports: no real keyboard is ever opened.
    fn plugged(h: &mut Host, devices: &[NativeDevice]) -> Midi {
        let mut m = Midi { fake: Some(devices.to_vec()), only: None, ..Midi::default() };
        m.connect(h, vec![], vec![]).unwrap();
        m
    }
    fn fixture() -> (Renderer, Host, Midi) {
        let (r, mut h) = engine();
        let m = plugged(&mut h, &[device("1", "Test keys")]);
        (r, h, m)
    }
    fn advance(r: &mut Renderer, h: &mut Host, m: &mut Midi, seconds: f64, paused: bool) {
        let end = h.now() + seconds;
        while h.now() < end {
            r.output(&mut [0.0; BLOCK * 2], 2, false);
            h.pump(h.now()).unwrap();
            m.pump(h, paused).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    fn close(r: &mut Renderer, h: &mut Host, m: &mut Midi) {
        m.disconnect(h).unwrap();
        h.stop("midi-port-test").unwrap();
        advance(r, h, m, note_native_audio::render::DRAIN_SECONDS, true);
        assert!(h.drained(), "{}", h.cleanup());
    }
    fn handle(m: &Midi, name: &str) -> u32 {
        m.ports.iter().find(|p| p.device.name == name).unwrap().handle
    }
    fn packet(m: &Midi, bytes: &[u8]) {
        packet_from(m, m.ports[0].handle, bytes);
    }
    fn packet_on(m: &Midi, name: &str, bytes: &[u8]) {
        packet_from(m, handle(m, name), bytes);
    }
    fn packet_from(m: &Midi, handle: u32, bytes: &[u8]) {
        send(m, false, handle, bytes);
    }
    fn send(m: &Midi, daw: bool, handle: u32, bytes: &[u8]) {
        let received = mono_ns();
        let mut p = Packet {
            daw,
            handle,
            len: bytes.len(),
            bytes: [0; PACKET_BYTES],
            stamp: received / 1000,
            received,
        };
        p.bytes[..bytes.len()].copy_from_slice(bytes);
        m.sender.try_send(p).unwrap();
    }
    fn unplug(h: &mut Host, m: &mut Midi, name: &str) {
        m.fake.as_mut().unwrap().retain(|d| d.name != name);
        m.refresh(h).unwrap();
    }
    fn plug(h: &mut Host, m: &mut Midi, d: NativeDevice) {
        m.fake.as_mut().unwrap().push(d);
        m.refresh(h).unwrap();
    }
    fn names(m: &Midi) -> Vec<String> {
        m.snapshot().inputs.into_iter().map(|i| i.name).collect()
    }
    #[test]
    fn every_keyboard_plays_and_companion_ports_and_turned_off_ones_do_not() {
        let present = [
            device("1", "Launchkey MK3 49 MIDI Out"),
            device("2", "Launchkey MK3 49 DAW Out"),
            device("3", "Minilab3 MCU/HUI"),
            device("4", "Minilab37DAW"),
            device("5", "IAC Driver Bus 1"),
            device("6", "Keystation 49"),
            device("7", "Dawn Audio DIN"),
        ];
        let playing = |off: &[NativeDevice], on: &[NativeDevice]| {
            present.iter().filter(|d| plays(d, off, on, &present)).map(|d| d.id.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(playing(&[], &[]), ["1", "6", "7"]);
        assert_eq!(playing(&[device("6", "Keystation 49")], &[]), ["1", "7"]);
        // Back with a new id: still off. Turned on: a port that is not a keyboard.
        assert_eq!(playing(&[device("old", "Keystation 49")], &[device("5", "IAC Driver Bus 1")]), ["1", "5", "7"]);
        // Two of one name: only the one turned off stays off.
        let twins = [device("1", "Same"), device("2", "Same")];
        assert!(!plays(&twins[0], &[twins[0].clone()], &[], &twins));
        assert!(plays(&twins[1], &[twins[0].clone()], &[], &twins));
    }
    #[test]
    fn two_keyboards_play_together_and_one_note_lasts_until_the_last_lets_go() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A"), device("2", "B")]);
        assert_eq!(names(&m), ["A", "B"]);
        // Running status is each port's own.
        packet_on(&m, "A", &[0x90, 60, 100]);
        packet_on(&m, "B", &[0x90, 67, 100]);
        packet_on(&m, "A", &[62, 100]);
        packet_on(&m, "B", &[60, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 3, "60, 62, 67");
        assert_eq!(m.snapshot().current, handle(&m, "B"));
        packet_on(&m, "A", &[0x80, 60, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 3, "B still holds 60");
        packet_on(&m, "B", &[0x80, 60, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 2);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn unplugging_releases_only_that_keyboards_keys_and_it_returns_by_itself() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A"), device("2", "B")]);
        packet_on(&m, "A", &[0x90, 60, 100, 64, 100, 0xe0, 127, 127]);
        packet_on(&m, "B", &[0x90, 64, 100, 67, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 3);
        assert_eq!(m.snapshot().wheel, 2.0);
        let old = handle(&m, "A");
        unplug(&mut h, &mut m, "A");
        assert_eq!(h.snapshot().held, 2, "64 is B's too");
        assert_eq!(m.snapshot().wheel, 0.0, "A's bend is centred");
        assert_eq!(m.snapshot().waiting, [device("1", "A")]);
        assert_eq!(names(&m), ["B"]);
        assert!(m.snapshot().enabled);
        packet_from(&m, old, &[0x90, 72, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 2, "a late packet from the closed port");
        unplug(&mut h, &mut m, "B");
        assert_eq!(h.snapshot().held, 0);
        assert!(m.snapshot().status.contains("Waiting"));
        // Back with a new id, and a newcomer: both play, nothing to choose.
        plug(&mut h, &mut m, device("9", "A"));
        plug(&mut h, &mut m, device("3", "C"));
        assert_eq!(names(&m), ["A", "C"]);
        assert_eq!(m.snapshot().waiting, [device("2", "B")]);
        packet_on(&m, "A", &[0x90, 60, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 1);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn only_what_is_plugged_in_while_running_is_news() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A")]);
        let news = |m: &Midi| m.snapshot().inputs.iter().filter(|i| i.arrived).map(|i| i.name.clone()).collect::<Vec<_>>();
        assert!(news(&m).is_empty(), "there at launch");
        advance(&mut r, &mut h, &mut m, 3.0, false);
        plug(&mut h, &mut m, device("2", "B"));
        assert_eq!(news(&m), ["B"]);
        m.switch(&mut h, "1", false).unwrap();
        m.switch(&mut h, "1", true).unwrap();
        assert_eq!(news(&m), ["B"], "switched on by the player");
        unplug(&mut h, &mut m, "A");
        plug(&mut h, &mut m, device("1", "A"));
        assert_eq!(news(&m), ["B", "A"], "back again");
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn one_foot_holds_every_keyboard_and_unplugging_the_pedal_lets_go() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A"), device("2", "B")]);
        packet_on(&m, "A", &[0xb0, 64, 127]);
        packet_on(&m, "B", &[0x90, 60, 100, 60, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 1, "A's pedal holds B's note");
        packet_on(&m, "B", &[0xb0, 64, 127, 64, 0]);
        m.pump(&mut h, false).unwrap();
        assert!(m.snapshot().sustain, "B's lift leaves A's foot down");
        assert_eq!(h.snapshot().held, 1);
        unplug(&mut h, &mut m, "A");
        assert!(!m.snapshot().sustain);
        assert_eq!(h.snapshot().held, 0);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn a_keyboard_turned_off_stays_off_and_turned_on_plays_again() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A"), device("2", "B")]);
        packet_on(&m, "A", &[0x90, 60, 100]);
        packet_on(&m, "B", &[0x90, 62, 100]);
        m.pump(&mut h, false).unwrap();
        m.switch(&mut h, "1", false).unwrap();
        assert_eq!(h.snapshot().held, 1);
        assert_eq!(names(&m), ["B"]);
        assert_eq!(m.snapshot().off, [device("1", "A")]);
        assert!(m.snapshot().waiting.is_empty(), "turned off is not unplugged");
        unplug(&mut h, &mut m, "A");
        plug(&mut h, &mut m, device("1", "A"));
        assert_eq!(names(&m), ["B"]);
        m.switch(&mut h, "1", true).unwrap();
        assert_eq!(names(&m), ["B", "A"]);
        assert!(m.snapshot().off.is_empty());
        // The saved choice is honoured on the next run.
        let mut next = Midi { fake: Some(vec![device("1", "A"), device("2", "B")]), only: None, ..Midi::default() };
        next.connect(&mut h, vec![device("1", "A")], vec![]).unwrap();
        assert_eq!(names(&next), ["B"]);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn each_keyboard_keeps_its_own_channel_and_velocity_curve() {
        let (mut r, mut h) = engine();
        let mut m = plugged(&mut h, &[device("1", "A"), device("2", "B")]);
        let (sender, events) = std::sync::mpsc::sync_channel(128);
        h.attach_visual_events(sender).unwrap();
        m.channel(&mut h, &device("1", "A"), Some(1)).unwrap();
        packet_on(&m, "A", &[0x90, 60, 100]);
        packet_on(&m, "B", &[0x90, 62, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(m.snapshot().held, [(62, 62)]);
        let channels: Vec<_> = m.snapshot().inputs.iter().map(|i| i.channel).collect();
        assert_eq!(channels, [Some(1), None]);
        let flat = |v: u8| {
            let mut curve = vec![v; 127];
            curve[0] = 1;
            curve[126] = 127;
            curve
        };
        m.velocity(&device("2", "B"), &flat(9)).unwrap();
        events.try_iter().for_each(drop);
        m.channel(&mut h, &device("1", "A"), None).unwrap();
        packet_on(&m, "A", &[0x90, 70, 100]);
        packet_on(&m, "B", &[0x90, 72, 100]);
        m.pump(&mut h, false).unwrap();
        let played: Vec<_> = events.try_iter().filter_map(|e| match e.kind {
            note_native_audio::control::VisualEventKind::Midi(
                note_core::midi_input::NativeEvent::Press { velocity, .. }, from) =>
                Some((from, (velocity * 127.).round() as u8)),
            _ => None,
        }).collect();
        assert_eq!(played, [(handle(&m, "A"), 100), (handle(&m, "B"), 9)]);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn the_minilab_daw_port_is_paired_for_its_buttons_and_never_a_second_keyboard() {
        let (mut r, mut h) = engine();
        let keys = device("1", "Minilab37 MIDI");
        let daw = device("2", "Minilab37 DAW");
        let mut m = plugged(&mut h, &[keys.clone(), device("3", "Another")]);
        assert!(m.daw.is_none());
        packet_on(&m, "Minilab37 MIDI", &[0x90, 60, 100, 0xb0, 64, 127]);
        advance(&mut r, &mut h, &mut m, 0.05, false);
        for _ in 0..2 {
            plug(&mut h, &mut m, daw.clone());
            assert_eq!(names(&m), ["Minilab37 MIDI", "Another"]);
            assert_eq!(m.snapshot().daw.as_deref(), Some("2"));
            let paired = m.daw.as_ref().unwrap().1;
            m.refresh(&mut h).unwrap();
            assert_eq!(m.daw.as_ref().unwrap().1, paired);
            send(&m, true, paired, &[0xb0, 107, 127]);
            advance(&mut r, &mut h, &mut m, 0.08, false);
            assert!(m.daw_down.contains(&94));
            plug(&mut h, &mut m, device("4", "Minilab37 DAW"));
            assert!(m.daw.is_none() && m.daw_down.is_empty(), "two: no unique pair");
            unplug(&mut h, &mut m, "Minilab37 DAW");
            assert_eq!(m.snapshot().held, vec![(60, 60)]);
            assert!(m.snapshot().sustain);
        }
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn minilab_shift_pads_and_mackie_have_the_same_press_and_release() {
        let mut running = 0.;
        for (cc, key) in [(107, 94), (106, 93), (105, 46), (108, 95)] {
            let (messages, next) = note_core::midi_input::parse_packet(
                &[176., cc as f64, 127., cc as f64, 0.],
                running,
            );
            running = next;
            let buttons: Vec<_> = messages
                .iter()
                .filter_map(|m| daw_button(m.status as u8, m.data1 as u8, m.data2 as u8))
                .collect();
            assert_eq!(buttons, vec![(key, true), (key, false)]);
            assert_eq!(daw_button(0x90, key, 127), Some((key, true)));
            assert_eq!(daw_button(0x80, key, 64), Some((key, false)));
            assert_eq!(daw_button(0x90, key, 0), Some((key, false)));
        }
        assert_eq!(daw_button(0xb0, 9, 127), None);
        assert_eq!(daw_button(0xb1, 108, 127), None);
        assert_eq!(daw_button(0xb0, 17, 127), None);
    }
    #[test]
    fn port_stamps_place_packets_when_they_were_played() {
        let lead = 7_345_678_912_000i128;
        let stamp = |played: u64| ((i128::from(played) + lead) / 1000) as u64;
        let t = 2_000_000_000u64;
        // Delivered 3 ms late: placed at its stamp (to the µs).
        assert_eq!(played(stamp(t), t + 3_000_000, Some(lead)), t);
        // Without the port clock, at reception.
        assert_eq!(played(stamp(t), t + 3_000_000, None), t + 3_000_000);
        // A stamp after its arrival (a scheduled message) is its arrival.
        assert_eq!(played(stamp(t + 5_000_000), t, Some(lead)), t);
        // A stamp far before arrival is not this packet's.
        assert_eq!(
            played(stamp(t), t + 400_000_000, Some(lead)),
            t + 400_000_000
        );
        assert_eq!(played(0, t, Some(lead)), t);
        // A stamp just before the process clock started must not wrap to
        // a future time and defeat a later Stop.
        assert_eq!(played(0, 50, Some(10)), 0);
    }
    /// CoreMIDI stamps (midir: `AudioConvertHostTimeToNanos` of the packet's
    /// host time, in µs) and the process clock differ by the measured lead.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_core_midi_clock_is_the_process_clock_plus_its_lead() {
        #[link(name = "CoreAudio", kind = "framework")]
        extern "C" {
            fn AudioGetCurrentHostTime() -> u64;
            fn AudioConvertHostTimeToNanos(host: u64) -> u64;
        }
        let lead = port_clock_lead().unwrap();
        for _ in 0..5 {
            let before = mono_ns();
            // SAFETY: CoreAudio clock reads; no pointers.
            let host = unsafe { AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()) };
            let after = mono_ns();
            let stamp = host / 1000;
            let at = played(stamp, after, Some(lead));
            assert!(
                at + 2_000 >= before && at <= after,
                "{before} <= {at} <= {after}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            (port_clock_lead().unwrap() - lead).abs() < 20_000,
            "a constant lead"
        );
    }
    #[test]
    fn stop_gate_follows_only_fresh_midi_strikes_accepted_by_the_player() {
        // Stop and a synthetic strike can fit in one clock tick. The output
        // gate deliberately rejects equal timestamps, so ensure a later tick
        // for input the test intends to be fresh.
        fn fresh_packet(m: &Midi, bytes: &[u8]) {
            let tick = mono_ns().max(1);
            while mono_ns() <= tick {
                std::thread::yield_now();
            }
            packet(m, bytes);
        }
        let (mut r, mut h, mut m) = fixture();
        let gate = note_native_audio::lifecycle::Lifecycle::default();
        m.output_gate = Some(gate.clone());
        m.configure(
            &mut h,
            NativeConfiguration {
                channel: Some(1),
                ..Default::default()
            },
        )
        .unwrap();

        gate.cut_output();
        for bytes in [
            &[0x90, 60, 100][..], // unselected keyboard channel
            &[0x99, 0, 100],      // unmapped drum note
            &[0x91, 60, 0],       // note-off
            &[0xb1, 64, 0],       // pedal
            &[0x91, 60],          // incomplete
        ] {
            fresh_packet(&m, bytes);
            m.pump(&mut h, false).unwrap();
            assert!(gate.output_cut(), "{bytes:?}");
        }
        assert_eq!(h.snapshot().held, 0);

        packet(&m, &[0x91, 60, 100]);
        gate.cut_output(); // the strike was queued before this Stop
        m.pump(&mut h, false).unwrap();
        assert!(gate.output_cut());
        fresh_packet(&m, &[62, 95]); // running status across packets
        m.pump(&mut h, false).unwrap();
        assert!(!gate.output_cut());

        gate.cut_output();
        fresh_packet(&m, &[0x91, 64, 80, 0xf8, 67, 90, 0x81, 64, 0]);
        m.pump(&mut h, false).unwrap();
        assert!(!gate.output_cut(), "a mixed packet included a strike");
        assert!(m.player.held().iter().any(|(key, _)| *key == 67));
        assert!(!m.player.held().iter().any(|(key, _)| *key == 64));

        gate.cut_output();
        fresh_packet(&m, &[0x99, 36, 100]);
        m.pump(&mut h, false).unwrap();
        assert!(!gate.output_cut(), "mapped drum pad");
        gate.cut_output();
        fresh_packet(&m, &[0x91, 69, 100]);
        m.pump(&mut h, true).unwrap();
        assert!(gate.output_cut(), "paused input only observes the keyboard");
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn disconnect_forgets_pedal_and_rejects_late_strikes_from_the_old_port() {
        let (mut r, mut h, mut m) = fixture();
        let gate = note_native_audio::lifecycle::Lifecycle::default();
        m.output_gate = Some(gate.clone());
        let old = m.ports[0].handle;
        // A sustained key, then a held key, leaving Note On as running status.
        packet(&m, &[0xb0, 64, 127, 0x90, 60, 100, 60, 0, 62, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(m.snapshot().pedalled, vec![60]);
        assert_eq!(h.snapshot().held, 2);
        gate.cut_output();
        m.disconnect(&mut h).unwrap();
        assert!(m.snapshot().pedalled.is_empty() && !m.snapshot().sustain);
        assert_eq!(h.snapshot().held, 0);
        m.connect(&mut h, vec![], vec![]).unwrap();

        // Neither a late callback nor bare data on the new port may undo Stop.
        packet_from(&m, old, &[0x90, 64, 95]);
        packet(&m, &[65, 85]);
        m.pump(&mut h, false).unwrap();
        assert!(gate.output_cut());
        assert_eq!(h.snapshot().held, 0);
        packet(&m, &[0x90, 67, 100]);
        m.pump(&mut h, false).unwrap();
        assert!(!gate.output_cut());
        assert_eq!(h.snapshot().held, 1);
        packet(&m, &[67, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn startup_input_waits_for_restore_and_cannot_poison_preference_loading() {
        let (mut r, mut h, mut m) = fixture();
        packet(&m, &[0x90, 60, 90]);
        crate::session::pump_midi_input(&mut m, &mut h, false, true).unwrap();
        assert_eq!(
            h.snapshot().held,
            0,
            "MIDI must not create a voice while session restoration is pending"
        );
        let mut saved = h.music_settings();
        saved.instrument = "vibraphone".into();
        saved.bpm = 137.0;
        h.restore_music_settings(saved).unwrap();
        packet(&m, &[0x90, 64, 90]);
        crate::session::pump_midi_input(&mut m, &mut h, false, false).unwrap();
        assert_eq!(h.snapshot().held, 1);
        assert_eq!(h.music_settings().instrument, "vibraphone");
        assert_eq!(h.music_settings().bpm, 137.0);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn ingress_overflow_releases_midi_keeps_other_owners_and_recovers() {
        let (mut r, mut h, mut m) = fixture();
        h.player_on_normalized(72, 0.7).unwrap();
        packet(&m, &[0x90, 60, 90]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 2);
        for _ in 0..PACKETS {
            packet(&m, &[0xE0, 0, 64]);
        }
        m.overflow.store(true, Ordering::Release);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 1);
        assert_eq!(m.snapshot().overflows, 1);
        assert!(!h.snapshot().stopped);
        packet(&m, &[0x90, 64, 90]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 2);
        m.pump(&mut h, true).unwrap();
        assert_eq!(h.snapshot().held, 1);
        packet(&m, &[0x90, 67, 90]);
        m.pump(&mut h, true).unwrap();
        assert_eq!(h.snapshot().held, 1);
        packet(&m, &[0x90, 69, 90]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 2);
        h.release_player().unwrap();
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn overflow_hears_the_queued_pedal_lift_and_wheel_without_playing_the_backlog() {
        let (mut r, mut h, mut m) = fixture();
        let gate = note_native_audio::lifecycle::Lifecycle::default();
        m.output_gate = Some(gate.clone());
        packet(&m, &[0xb0, 64, 127, 0x90, 60, 90, 60, 0, 0xe0, 127, 127]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(m.snapshot().pedalled, vec![60]);
        assert_eq!(m.snapshot().wheel, 2.0);
        gate.cut_output();
        m.daw_down.insert(46);
        for _ in 0..PACKETS - 4 {
            packet(&m, &[0x90, 65, 100]);
        }
        packet(&m, &[0xb0, 64]);
        packet(&m, &[0xf8, 0, 0xe0, 0, 64]);
        packet_from(&m, 0, &[0xb0, 64, 127]);
        packet(&m, &[0x90, 61]);
        m.overflow.store(true, Ordering::Release);
        m.pump(&mut h, false).unwrap();
        assert!(!m.snapshot().sustain);
        assert_eq!(m.snapshot().wheel, 0.0);
        assert_eq!(h.snapshot().held, 0);
        assert!(gate.output_cut(), "backlogged strikes must not undo Stop");
        assert!(m.daw_down.is_empty(), "a lost button-up must not leave a latch");
        packet(&m, &[127, 65, 127]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0, "do not reuse status across packet loss");
        packet(&m, &[0x90, 62, 90, 62, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0, "a new note ends at its own key-up");
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn overflow_and_pause_keep_the_sustain_pedal_the_player_still_holds() {
        let (mut r, mut h, mut m) = fixture();
        packet(&m, &[0xB0, 64, 127, 0x90, 60, 90]);
        m.pump(&mut h, false).unwrap();
        assert!(m.snapshot().sustain);
        // A burst overflows the queue: MIDI notes are released...
        m.overflow.store(true, Ordering::Release);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0);
        // ...but the pedal is still down, so the next note still sustains.
        assert!(m.snapshot().sustain, "the pedal is not forgotten");
        packet(&m, &[0x90, 62, 90]);
        m.pump(&mut h, false).unwrap();
        packet(&m, &[0x80, 62, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(m.snapshot().pedalled, vec![62]);
        assert_eq!(h.snapshot().held, 1, "sustained until the pedal lifts");
        // Pausing releases the notes and keeps the pedal; a lift while
        // paused is still heard, so no note sustains after resuming.
        m.pump(&mut h, true).unwrap();
        assert_eq!(h.snapshot().held, 0);
        assert!(m.snapshot().sustain);
        packet(&m, &[0xB0, 64, 0]);
        m.pump(&mut h, true).unwrap();
        assert!(!m.snapshot().sustain);
        packet(&m, &[0x90, 64, 90]);
        m.pump(&mut h, false).unwrap();
        packet(&m, &[0x80, 64, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(
            h.snapshot().held,
            0,
            "a key-up ends the note: no stale pedal"
        );
        // A lift still queued when input pauses is read, not dropped.
        packet(&m, &[0xB0, 64, 127]);
        m.pump(&mut h, false).unwrap();
        assert!(m.snapshot().sustain);
        packet(&m, &[0xB0, 64, 0]);
        m.pump(&mut h, true).unwrap();
        assert!(!m.snapshot().sustain, "the queued lift is heard");
        m.pump(&mut h, false).unwrap();
        close(&mut r, &mut h, &mut m);
    }
    /// The session's release lane (also the fallback for a note-off that
    /// meets a full command queue) releases every note but keeps the
    /// player's foot: a pedal lift still queued is read, not dropped.
    #[test]
    fn the_release_lane_reads_a_queued_pedal_lift() {
        let (mut r, mut h, mut m) = fixture();
        packet(&m, &[0xB0, 64, 127, 0x90, 60, 90]);
        m.pump(&mut h, false).unwrap();
        assert!(m.snapshot().sustain);
        // The foot lifts and a key sounds, both still queued when the
        // release lane runs.
        packet(&m, &[0xB0, 64, 0]);
        packet(&m, &[0x90, 62, 90]);
        m.reset(&mut h).unwrap();
        h.release_player().unwrap();
        assert!(!m.snapshot().sustain, "the queued lift is heard");
        assert!(m.snapshot().held.is_empty(), "nothing queued sounds");
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0);
        // So a later note ends with its key, not on a stale pedal.
        packet(&m, &[0x90, 64, 90]);
        m.pump(&mut h, false).unwrap();
        packet(&m, &[0x80, 64, 0]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(h.snapshot().held, 0, "no stale pedal after a release");
        // A pedal still down is kept (the release forgets notes only).
        packet(&m, &[0xB0, 64, 127]);
        m.pump(&mut h, false).unwrap();
        m.reset(&mut h).unwrap();
        h.release_player().unwrap();
        assert!(m.snapshot().sustain, "the foot still holds the pedal");
        packet(&m, &[0xB0, 64, 0]);
        m.pump(&mut h, false).unwrap();
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn a_keyboard_that_will_not_open_is_waited_for_with_a_growing_delay() {
        assert_eq!(retry_delay(1), 0.5);
        assert_eq!(retry_delay(2), 1.0);
        assert_eq!(retry_delay(3), 2.0);
        assert_eq!(retry_delay(40), MAX_RETRY_SECONDS);
    }
    #[test]
    fn look_again_retries_now_without_dropping_a_held_key() {
        let (mut r, mut h, mut m) = fixture();
        packet(&m, &[0x90, 60, 90]);
        advance(&mut r, &mut h, &mut m, 0.03, false);
        m.failures.insert("2".into(), (6, 10_000.));
        m.fake.as_mut().unwrap().push(device("2", "Slow to open"));
        m.refresh(&mut h).unwrap();
        assert_eq!(names(&m), ["Test keys"]);
        m.rescan(&mut h).unwrap();
        assert_eq!(names(&m), ["Test keys", "Slow to open"]);
        assert!(!m.snapshot().held.is_empty());
        close(&mut r, &mut h, &mut m);
    }
    /// Real CoreMIDI ports, restricted to this test's own virtual sources.
    #[test]
    #[ignore = "requires the native OS MIDI service and virtual ports"]
    #[cfg(unix)]
    fn virtual_ports_play_together_and_one_returns_by_name() {
        use midir::os::unix::VirtualOutput;
        let prefix = format!("NOTE QA {} ", std::process::id());
        let create = |name: &str| {
            midir::MidiOutput::new("NOTE QA source")
                .unwrap()
                .create_virtual(&format!("{prefix}{name}"))
                .unwrap()
        };
        let mut first = create("first");
        let mut other = create("other");
        let (mut r, mut h) = engine();
        let mut m = Midi { only: Some(prefix.clone()), ..Midi::default() };
        m.connect(&mut h, vec![], vec![]).unwrap();
        assert_eq!(m.ports.len(), 2);
        first.send(&[0x90, 60, 100]).unwrap();
        other.send(&[0x90, 64, 100]).unwrap();
        advance(&mut r, &mut h, &mut m, 0.1, false);
        assert_eq!(h.snapshot().held, 2);
        drop(first);
        std::thread::sleep(std::time::Duration::from_millis(60));
        m.refresh(&mut h).unwrap();
        assert_eq!(m.ports.len(), 1);
        assert_eq!(m.snapshot().held, vec![(64, 64)]);
        assert!(m.snapshot().waiting.iter().any(|d| d.name.ends_with("first")));
        first = create("first");
        std::thread::sleep(std::time::Duration::from_millis(60));
        m.refresh(&mut h).unwrap();
        assert_eq!(m.ports.len(), 2);
        first.send(&[0x90, 67, 100]).unwrap();
        advance(&mut r, &mut h, &mut m, 0.1, false);
        assert_eq!(h.snapshot().held, 2);
        close(&mut r, &mut h, &mut m);
    }
}
