//! Native port adapter. CoreMIDI/ALSA/Windows bytes cross a dedicated bounded
//! queue; parsing and the shared musical policy run only in the music worker.
use midir::{MidiInput, MidiInputConnection};
use note_core::midi_input::{NativeConfiguration, NativeDevice, NativeState};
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
fn choose_input<'a>(
    devices: &'a [NativeDevice],
    chosen: Option<&NativeDevice>,
    waiting: bool,
) -> Option<&'a NativeDevice> {
    if let Some(saved) = chosen {
        let mut named = devices
            .iter()
            .filter(|d| !saved.name.is_empty() && d.name == saved.name);
        return devices
            .iter()
            .find(|d| !saved.id.is_empty() && d.id == saved.id)
            .or_else(|| {
                let first = named.next()?;
                named.next().is_none().then_some(first)
            });
    }
    if waiting {
        return None;
    }
    devices.iter().find(|d| !mini_port(&d.name, "daw"))
}

struct Packet {
    daw: bool,
    generation: u64,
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
    _connection: MidiInputConnection<()>,
    #[cfg(target_os = "macos")]
    source: coremidi::Source,
}
impl InputPort {
    fn current(&self, id: &str) -> bool {
        #[cfg(target_os = "macos")]
        { online_source(id).as_ref() == Some(&self.source) }
        #[cfg(not(target_os = "macos"))]
        { let _ = id; true }
    }
}

/// The keyboard link: the only record of whether MIDI is on and which
/// keyboard is open. `NativeState.enabled`, `input` and the "waiting"
/// status are read from it.
enum Link {
    /// MIDI is off.
    Disabled,
    /// On, no keyboard open: the chosen keyboard opens when it appears, or
    /// (with none chosen) the first one does.
    Searching,
    /// On, waiting for the chosen keyboard alone: it was unplugged, would
    /// not open, or was picked from a stale list. No other keyboard is
    /// opened in its place. A keyboard that would not open is tried again
    /// at `retry_at` (wall seconds), backing off.
    Waiting { retry_at: f64, failures: u32 },
    /// Playing from `device`.
    Connected {
        device: NativeDevice,
        port: InputPort,
    },
}
/// The longest wait before opening a keyboard that would not open again.
const MAX_RETRY_SECONDS: f64 = 8.0;
pub struct Midi {
    pub(crate) output_gate: Option<note_native_audio::lifecycle::Lifecycle>,
    player: MidiPlayer,
    state: NativeState,
    link: Link,
    daw: Option<(String, InputPort)>,
    display: Option<midir::MidiOutputConnection>,
    daw_generation: u64,
    daw_down: std::collections::BTreeSet<u8>,
    daw_decoder: note_core::midi_input::StreamParser,
    enumerator: Option<MidiInput>,
    sender: SyncSender<Packet>,
    receiver: Receiver<Packet>,
    overflow: Arc<AtomicBool>,
    generation: u64,
    last_refresh: f64,
    /// The input gate (restoring, closing): kept apart from the link.
    paused: bool,
    /// Wakes the control thread as a packet arrives (session.rs).
    waker: crate::session::Waker,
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
            link: Link::Disabled,
            daw: None,
            display: None,
            daw_generation: 0,
            daw_down: Default::default(),
            daw_decoder: Default::default(),
            enumerator: None,
            sender,
            receiver,
            overflow: Arc::new(AtomicBool::new(false)),
            generation: 0,
            last_refresh: f64::NEG_INFINITY,
            paused: false,
            waker: Default::default(),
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
            enabled: !matches!(self.link, Link::Disabled),
            input: match &self.link {
                Link::Connected { device, .. } => Some(device.clone()),
                _ => None,
            },
            configuration: self.player.configuration,
            held: self.player.held(),
            pedalled: self.player.pedalled(),
            sustain: self.player.sustain(),
            wheel: self.player.wheel(),
            messages: self.player.messages,
            ..self.state.clone()
        }
    }
    pub fn configure(&mut self, host: &mut Host, c: NativeConfiguration) -> Result<(), String> {
        self.player.configure(host, c)
    }
    // Best-effort screen feedback on the paired DAW port only. No program
    // change or controller configuration. Never send from the audio callback.
    pub fn display(&mut self, input: &NativeDevice, browsing: bool, name: &str) {
        if self.daw.is_none() || !matches!(&self.link, Link::Connected {device, ..}
            if device == input && mini_port(&device.name, "midi")) {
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
    pub fn modulation(&mut self, input: &NativeDevice, channels: u16) {
        if matches!(&self.link, Link::Connected { device, .. } if device == input) {
            self.player.modulation_channels = channels;
        }
    }
    pub fn velocity(&mut self, input: &NativeDevice, curve: &[u8]) -> Result<(), String> {
        // A late panel edit must never retune a different keyboard.
        if matches!(&self.link, Link::Connected { device, .. } if device == input) {
            self.player.set_velocity_curve(curve)?;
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
            if packet.generation == self.generation && !packet.daw {
                self.player.observe(host, &packet.bytes[..packet.len])?;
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
    /// Close the open keyboard, if any, and forget its notes and pedal; the
    /// link becomes `next`.
    fn close_port(&mut self, host: &mut Host, next: Link) -> Result<(), String> {
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Native MIDI generation exhausted.")?;
        self.drop_daw(host);
        self.player.clear_velocity_curve();
        self.player.set_minilab(false);
        self.link = next;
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
        self.close_port(host, Link::Disabled)?;
        self.reset_discovery();
        self.state.devices.clear();
        self.state.error = None;
        self.state.status = "MIDI disconnected.".into();
        Ok(())
    }
    /// Turn MIDI on, waiting for `chosen` (the saved keyboard). Once MIDI is
    /// on this is the page's "Refresh MIDI devices": the keyboard chosen in
    /// this session stays chosen (the page saves it, and sends it back).
    pub fn connect(&mut self, host: &mut Host, chosen: Option<NativeDevice>) -> Result<(), String> {
        if matches!(self.link, Link::Disabled) {
            self.state.chosen = chosen;
            self.link = Link::Searching;
        }
        self.rescan(host)
    }
    /// An explicit Look again must retry now, even after an open error.
    pub fn rescan(&mut self, host: &mut Host) -> Result<(), String> {
        self.reset_discovery();
        if let Link::Waiting { retry_at, .. } = &mut self.link {
            *retry_at = host.wall;
        }
        self.refresh(host)
    }
    pub fn select(&mut self, host: &mut Host, id: &str) -> Result<(), String> {
        let device = self.state.devices.iter().find(|p| p.id == id).cloned();
        match device {
            Some(device) => {
                self.close_port(host, Link::Searching)?;
                self.open(host, device)
            }
            None => {
                // Picked from a stale list: that keyboard is the choice now,
                // so wait for it rather than reopening the previous one.
                self.close_port(
                    host,
                    Link::Waiting {
                        retry_at: host.wall,
                        failures: 0,
                    },
                )?;
                self.state.chosen = Some(NativeDevice {
                    id: id.to_owned(),
                    name: String::new(),
                });
                self.state.status = "That MIDI keyboard is not connected. Waiting for it.".into();
                Ok(())
            }
        }
    }
    fn input_port(
        &self,
        device: &NativeDevice,
        daw: bool,
    ) -> Result<InputPort, String> {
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
        let generation = if daw {
            self.daw_generation
        } else {
            self.generation
        };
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
                        generation,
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
            _connection: connection,
            #[cfg(target_os = "macos")]
            source,
        })
    }
    fn drop_daw(&mut self, host: &mut Host) {
        self.display = None;
        self.daw = None;
        self.daw_generation = self.daw_generation.wrapping_add(1);
        self.release_daw_buttons(host);
    }
    fn release_daw_buttons(&mut self, host: &mut Host) {
        self.daw_decoder = Default::default();
        // A release packet may have gone missing with the port. Unlatch
        // only those transport buttons, leaving the piano and pedal alone.
        for number in std::mem::take(&mut self.daw_down) {
            self.player.daw_button(host, number, false);
        }
    }
    // CoreMIDI can enumerate the music and transport ports independently.
    // Pair only a unique MiniLab pair. Keep the music connection alive.
    fn sync_daw(&mut self, host: &mut Host, device: &NativeDevice) {
        let ports = &self.state.devices;
        let mut candidates = ports.iter().filter(|p| mini_port(&p.name, "daw"));
        let desired = candidates.next().filter(|_| {
            mini_port(&device.name, "midi")
                && candidates.next().is_none()
                && ports.iter().filter(|p| mini_port(&p.name, "midi")).count() == 1
        });
        if self.daw.as_ref().map(|d| &d.0) != desired.map(|d| &d.id)
            || self.daw.as_ref().is_some_and(|(id, port)| !port.current(id))
        {
            let desired = desired.cloned();
            self.drop_daw(host);
            if let Some(port) = desired {
                if let Ok(connection) = self.input_port(&port, true) {
                    self.daw = Some((port.id, connection));
                }
            }
        }
        self.state.status = format!(
            "Connected · {}{}",
            device.name,
            if self.daw.is_some() { " + DAW" } else { "" }
        );
    }
    fn open(&mut self, host: &mut Host, device: NativeDevice) -> Result<(), String> {
        // A failed explicit choice must keep waiting for that keyboard rather
        // than silently returning to the previously selected device.
        self.state.chosen = Some(device.clone());
        let result = self.input_port(&device, false);
        match result {
            Ok(connection) => {
                let mini = mini_port(&device.name, "midi");
                self.player.set_minilab(mini);
                self.sync_daw(host, &device);
                self.state.error = None;
                self.link = Link::Connected {
                    device,
                    port: connection,
                };
            }
            Err(error) => {
                let failures = match self.link {
                    Link::Waiting { failures, .. } => failures.saturating_add(1),
                    _ => 1,
                };
                self.link = Link::Waiting {
                    retry_at: host.wall + retry_delay(failures),
                    failures,
                };
                self.state.error = Some(error);
                self.state.status = "Could not connect the MIDI keyboard. Try again.".into();
            }
        }
        Ok(())
    }
    pub fn refresh(&mut self, host: &mut Host) -> Result<(), String> {
        if matches!(self.link, Link::Disabled) {
            return Ok(());
        }
        self.last_refresh = host.wall;
        if self.enumerator.is_none() {
            match MidiInput::new("NOTE devices") {
                Ok(input) => self.enumerator = Some(input),
                Err(error) => {
                    self.state.error = Some(error.to_string());
                    self.state.status = "MIDI is unavailable. Try connecting again.".into();
                    return Ok(());
                }
            }
        }
        let input = self.enumerator.as_ref().unwrap();
        self.state.devices = input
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
        self.state.devices.retain(|d| online_source(&d.id).is_some());
        if let Link::Connected { device, port } = &self.link {
            let listed = self.state.devices.iter().any(|p| p.id == device.id);
            if listed && port.current(&device.id) {
                let device = device.clone();
                self.sync_daw(host, &device);
                return Ok(());
            }
            self.close_port(
                host,
                Link::Waiting {
                    retry_at: host.wall,
                    failures: 0,
                },
            )?;
            if listed {
                // Publish the disconnect before reopening the same ID so
                // controller bindings and velocity settings are reapplied.
                self.state.status = "Reconnecting MIDI keyboard…".into();
                return Ok(());
            }
        }
        // A failed or empty enumeration (e.g. after sleep) must not
        // leave the next automatic scan bound to a stale system client.
        if self.state.devices.is_empty() {
            self.reset_discovery();
        }
        if let Link::Waiting { retry_at, .. } = self.link {
            if host.wall < retry_at {
                return Ok(());
            }
        }
        // A remembered port can still be enumerating at launch. Treat it
        // like a hot unplug: wait for that choice, never take a different
        // keyboard or its companion DAW input while it is missing.
        let chosen = self.state.chosen.as_ref();
        let waiting = chosen.is_some() || matches!(self.link, Link::Waiting { .. });
        let next = choose_input(&self.state.devices, chosen, waiting).cloned();
        if let Some(device) = next {
            self.open(host, device)?;
        } else {
            self.state.status = if waiting {
                format!(
                    "{} disconnected. Waiting for it to return.",
                    chosen
                        .filter(|c| !c.name.is_empty())
                        .map_or("MIDI keyboard", |c| c.name.as_str())
                )
            } else {
                "No keyboard connected. Plug one in to continue.".into()
            };
        }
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
        if !matches!(self.link, Link::Disabled) && host.wall - self.last_refresh >= 0.5 {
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
                if packet.generation != self.daw_generation || self.daw.is_none() {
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
                            self.player.daw_button(host, button, pressed);
                        }
                    }
                }
                continue;
            }
            if packet.generation != self.generation {
                continue;
            }
            if paused {
                // Track the pedal and wheel; sound nothing.
                self.player.observe(host, &packet.bytes[..packet.len])?;
            } else {
                // Recorded where the player heard it, sounding at once.
                let played = played(packet.stamp, packet.received, lead);
                // The interpreter owns channel filtering, the drum map and
                // running status. Raw packet shape cannot tell us which
                // messages actually reached the player.
                if self
                    .player
                    .packet_at(host, &packet.bytes[..packet.len], Some(played))?
                {
                    if let Some(gate) = &self.output_gate {
                        gate.resume_output_after(played);
                    }
                }
            }
        }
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
    fn fixture() -> (Renderer, Host, Midi) {
        let (r, p) = Renderer::new(48000).unwrap();
        (
            r,
            Host::interactive(p, 48000, None).unwrap(),
            Midi::default(),
        )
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
    fn packet(m: &Midi, bytes: &[u8]) {
        packet_from(m, m.generation, bytes);
    }
    fn packet_from(m: &Midi, generation: u64, bytes: &[u8]) {
        let received = mono_ns();
        let mut p = Packet {
            daw: false,
            generation,
            len: bytes.len(),
            bytes: [0; PACKET_BYTES],
            stamp: received / 1000,
            received,
        };
        p.bytes[..bytes.len()].copy_from_slice(bytes);
        m.sender.try_send(p).unwrap();
    }
    #[test]
    fn remembered_input_waits_for_its_keyboard_when_ports_arrive_out_of_order() {
        let port = |id: &str, name: &str| NativeDevice {
            id: id.into(),
            name: name.into(),
        };
        let saved = port("1", "Minilab37 MIDI");
        let mut devices = vec![port("2", "Minilab37 DAW"), port("3", "Another keyboard")];
        assert!(choose_input(&devices, Some(&saved), true).is_none());
        assert_eq!(choose_input(&devices, None, false).unwrap().id, "3");
        devices.push(port("4", "Minilab37 MIDI"));
        assert_eq!(choose_input(&devices, Some(&saved), true).unwrap().id, "4");
        devices.push(port("5", "Minilab37 MIDI"));
        assert!(choose_input(&devices, Some(&saved), true).is_none());
        devices.push(saved.clone());
        assert_eq!(choose_input(&devices, Some(&saved), true).unwrap().id, "1");
    }
    #[test]
    #[ignore = "requires the native OS MIDI service and virtual ports"]
    #[cfg(unix)]
    fn transport_can_arrive_late_and_return_while_a_note_is_held() {
        use midir::os::unix::VirtualOutput;
        let name = format!("NOTE QA transport {}", std::process::id());
        let mut source = midir::MidiOutput::new("NOTE QA transport")
            .unwrap()
            .create_virtual(&name)
            .unwrap();
        let (mut r, mut h, mut m) = fixture();
        // Use the private virtual port's real ID with a synthetic MiniLab
        // name. Never open the musician's keyboard or transport.
        let input = MidiInput::new("NOTE QA enumeration").unwrap();
        let port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).unwrap() == name)
            .unwrap();
        let keys = NativeDevice {
            id: "keys".into(),
            name: "Minilab37 MIDI".into(),
        };
        let daw = NativeDevice {
            id: port.id(),
            name: "Minilab37 DAW".into(),
        };
        m.state.devices = vec![keys.clone()];
        m.sync_daw(&mut h, &keys);
        assert!(m.daw.is_none());
        packet(&m, &[0x90, 60, 100, 0xb0, 64, 127]);
        advance(&mut r, &mut h, &mut m, 0.05, false);
        for _ in 0..2 {
            m.state.devices.push(daw.clone());
            m.sync_daw(&mut h, &keys);
            assert!(m.daw.is_some());
            let generation = m.daw_generation;
            m.sync_daw(&mut h, &keys);
            assert_eq!(m.daw_generation, generation);
            source.send(&[0xb0, 107, 127]).unwrap();
            advance(&mut r, &mut h, &mut m, 0.08, false);
            assert!(m.daw_down.contains(&94));
            m.state.devices.push(NativeDevice {
                id: "other".into(),
                name: daw.name.clone(),
            });
            m.sync_daw(&mut h, &keys);
            assert!(m.daw.is_none() && m.daw_down.is_empty());
            m.state.devices.truncate(1);
            m.sync_daw(&mut h, &keys);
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
        let old = m.generation;
        // A sustained key, then a held key, leaving Note On as running status.
        packet(&m, &[0xb0, 64, 127, 0x90, 60, 100, 60, 0, 62, 100]);
        m.pump(&mut h, false).unwrap();
        assert_eq!(m.snapshot().pedalled, vec![60]);
        assert_eq!(h.snapshot().held, 2);
        gate.cut_output();
        m.disconnect(&mut h).unwrap();
        assert!(m.snapshot().pedalled.is_empty() && !m.snapshot().sustain);
        assert_eq!(h.snapshot().held, 0);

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
        packet_from(&m, m.generation.wrapping_sub(1), &[0xb0, 64, 127]);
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
    #[ignore = "requires the native OS MIDI service and virtual ports"]
    #[cfg(unix)]
    fn look_again_retries_now_without_dropping_a_held_key() {
        use midir::os::unix::VirtualOutput;
        let name = format!("NOTE QA rescan {}", std::process::id());
        let mut port = midir::MidiOutput::new("NOTE QA rescan").unwrap().create_virtual(&name).unwrap();
        let (mut r, mut h, mut m) = fixture();
        m.connect(&mut h, Some(NativeDevice {id: String::new(), name: name.clone()})).unwrap();
        m.close_port(&mut h, Link::Waiting {retry_at: 10000., failures: 6}).unwrap();
        m.refresh(&mut h).unwrap();
        assert!(m.snapshot().input.is_none());
        m.rescan(&mut h).unwrap();
        assert_eq!(m.snapshot().input.unwrap().name, name);
        port.send(&[0x90, 60, 90]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        advance(&mut r, &mut h, &mut m, 0.03, false);
        assert!(!m.snapshot().held.is_empty());
        m.rescan(&mut h).unwrap();
        assert!(!m.snapshot().held.is_empty());
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    #[ignore = "requires the native OS MIDI service and virtual ports"]
    #[cfg(unix)]
    fn virtual_port_disconnect_waits_for_chosen_device_and_reconnects_by_name() {
        use midir::os::unix::VirtualOutput;
        let name = format!("NOTE QA chosen {}", std::process::id());
        let other_name = format!("NOTE QA other {}", std::process::id());
        let mut source = midir::MidiOutput::new("NOTE QA source")
            .unwrap()
            .create_virtual(&name)
            .unwrap();
        let _other = midir::MidiOutput::new("NOTE QA other")
            .unwrap()
            .create_virtual(&other_name)
            .unwrap();
        let (mut r, mut h, mut m) = fixture();
        m.connect(
            &mut h,
            Some(NativeDevice {
                id: String::new(),
                name: name.clone(),
            }),
        )
        .unwrap();
        assert_eq!(m.snapshot().input.unwrap().name, name);
        source.send(&[0x90, 60, 100]).unwrap();
        advance(&mut r, &mut h, &mut m, 0.1, false);
        assert_eq!(m.snapshot().held, vec![(60, 60)]);
        drop(source);
        std::thread::sleep(std::time::Duration::from_millis(60));
        m.refresh(&mut h).unwrap();
        assert!(m.snapshot().input.is_none());
        assert!(m.snapshot().held.is_empty());
        assert!(m.snapshot().status.contains("Waiting"));
        assert!(m.snapshot().devices.iter().any(|d| d.name == other_name));
        source = midir::MidiOutput::new("NOTE QA source return")
            .unwrap()
            .create_virtual(&name)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        m.refresh(&mut h).unwrap();
        assert_eq!(m.snapshot().input.unwrap().name, name);
        source.send(&[0x90, 64, 100]).unwrap();
        advance(&mut r, &mut h, &mut m, 0.1, false);
        assert_eq!(m.snapshot().held, vec![(64, 64)]);
        let absent = NativeDevice {
            id: "missing-qa-port".into(),
            name: "Missing QA keyboard".into(),
        };
        m.state.devices.push(absent.clone());
        m.select(&mut h, &absent.id).unwrap();
        m.refresh(&mut h).unwrap();
        assert!(m.snapshot().input.is_none());
        assert_eq!(m.snapshot().chosen, Some(absent));
        assert!(
            m.snapshot().held.is_empty(),
            "Failed selection releases its old held notes"
        );
        close(&mut r, &mut h, &mut m);
    }
}
