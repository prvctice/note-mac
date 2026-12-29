//! Ordinary-thread host for the existing shared MIDI note/pedal/wheel policy.
//! No OS callback enters this interpreter or the music owner directly.
use super::*;
pub use note_core::held_notes::Forget;
use note_core::{midi_input as midi, take::FieldValue as V};

/// One keyboard's own input state: running status, settings and what its
/// pedal is doing. The held notes are the shared policy's, keyed by keyboard
/// ([`midi::Command::HandleSource`]).
pub struct Keyboard {
    decoder: midi::StreamParser,
    observing: bool,
    minilab: bool,
    pub modulation_channels: u16,
    velocity_curve: Option<[u8; 127]>,
    /// This keyboard's own channel filter; `None` follows the shared
    /// configuration, `Some(None)` hears all.
    channel: Option<Option<u8>>,
    pedal: bool,
    /// The mod wheel's last value and the channel it came on.
    wheel: (u8, u8),
    /// Aftertouch: the channel's, and each key still pressed.
    pressure: u8,
    keys: std::collections::BTreeMap<u8, u8>,
}
impl Default for Keyboard {
    /// The mod wheel works on every keyboard until the player's own mapping
    /// says otherwise.
    fn default() -> Self {
        Keyboard {
            decoder: Default::default(),
            observing: false,
            minilab: false,
            modulation_channels: u16::MAX,
            velocity_curve: None,
            channel: None,
            pedal: false,
            wheel: (0, 0),
            pressure: 0,
            keys: Default::default(),
        }
    }
}
impl Keyboard {
    /// How far this keyboard lifts pad Y (0..1): the mod wheel, and
    /// aftertouch adding up to half of what the wheel leaves. The pad is the
    /// whole track's, so the hardest-pressed key speaks for them all.
    fn modulation(&self) -> f64 {
        let (value, channel) = self.wheel;
        let wheel = if self.modulation_channels & (1 << channel) != 0 {
            f64::from(value) / 127.
        } else {
            0.0
        };
        let pressure = self.keys.values().copied().chain([self.pressure]).max().unwrap_or(0);
        wheel + (1.0 - wheel) * PRESSURE_REACH * f64::from(pressure) / 127.
    }
    fn lift(&mut self) {
        self.wheel.0 = 0;
        self.pressure = 0;
        self.keys.clear();
    }
    /// What `message` does to the wheel and aftertouch; true when either may
    /// have moved.
    fn turn(&mut self, message: &midi::Message) -> bool {
        let status = message.status as u8;
        match (status & 0xf0, message.data1 as u8) {
            (0xb0, 1) => self.wheel = (message.data2 as u8, status & 15),
            (0xb0, 121) => self.lift(),
            (0xd0, value) => self.pressure = value,
            (0xa0, key) if message.data2 > 0.0 => {
                self.keys.insert(key, message.data2 as u8);
            }
            (0xa0 | 0x80, key) => return self.keys.remove(&key).is_some(),
            (0x90, key) if message.data2 == 0.0 => return self.keys.remove(&key).is_some(),
            _ => return false,
        }
        true
    }
    /// Indexed by positive note-on velocity minus one. Zero is a release.
    pub fn set_velocity_curve(&mut self, curve: &[u8]) -> Result<()> {
        if curve.len() != 127 || curve[0] != 1 || curve[126] != 127
            || curve.windows(2).any(|pair| pair[0] > pair[1])
        {
            return Err("Invalid MIDI velocity curve.".into());
        }
        self.velocity_curve = Some(curve.try_into().unwrap());
        Ok(())
    }
    pub fn clear_velocity_curve(&mut self) {
        self.velocity_curve = None;
    }
    pub fn set_minilab(&mut self, enabled: bool) {
        self.minilab = enabled;
    }
}

/// How far full aftertouch lifts pad Y, of what is left above the wheel.
const PRESSURE_REACH: f64 = 0.5;

/// Every open keyboard, playing one instrument. Source 0 is the only one a
/// host with a single input needs.
#[derive(Default)]
pub struct MidiPlayer {
    model: midi::MidiInput,
    pub configuration: midi::NativeConfiguration,
    keyboards: std::collections::BTreeMap<u32, Keyboard>,
    /// The keyboard whose pitch wheel moved last: the bend is its own.
    bender: u32,
    release_revision: u64,
    pub messages: u64,
}
fn number(v: &V) -> f64 {
    if let V::Number(n) = v {
        *n
    } else {
        f64::NAN
    }
}
fn text(v: &V) -> String {
    if let V::Text(v) = v {
        String::from_utf16_lossy(v)
    } else {
        String::new()
    }
}
fn property(v: &V, key: &str) -> V {
    if let V::Object(values) = v {
        values
            .iter()
            .find(|(k, _)| k == key)
            .map_or(V::Undefined, |(_, v)| v.clone())
    } else {
        V::Undefined
    }
}
fn value(v: &V, key: &str) -> f64 {
    number(&property(v, key))
}

impl MidiPlayer {
    /// How far up the mod wheel is (0..1): the highest of the keyboards'.
    pub fn modulation(&self) -> f64 {
        self.keyboards.values().map(Keyboard::modulation).fold(0.0, f64::max)
    }
    /// The pitch wheel as MIDI's 14 bits, centre 8192.
    fn bend14(&self) -> u16 {
        let raw = self.wheel();
        (8192. + raw * if raw < 0. { 4096. } else { 4095.5 }).round() as u16
    }
    pub fn follow_wheel(&mut self, host: &mut Host) -> Result<()> {
        host.set_live_mod(self.modulation(), self.bend14())
    }
    pub fn keyboard(&mut self, source: u32) -> &mut Keyboard {
        self.keyboards.entry(source).or_default()
    }
    /// [`Keyboard::set_minilab`] for a host with a single input.
    pub fn set_minilab(&mut self, enabled: bool) {
        self.keyboard(0).set_minilab(enabled);
    }
    /// The channel keyboard `source` is heard on.
    pub fn channel(&self, source: u32) -> Option<u8> {
        self.keyboards
            .get(&source)
            .and_then(|k| k.channel)
            .unwrap_or(self.configuration.channel)
    }
    /// Give one keyboard its own channel; what it holds lets go when the
    /// filter changes, as its key-ups could now be filtered away.
    pub fn set_channel(&mut self, host: &mut Host, source: u32, channel: Option<u8>) -> Result<()> {
        if self.channel(source) != channel {
            self.synchronize(host)?;
            self.release_keyboard(host, source)?;
        }
        self.keyboard(source).channel = Some(channel);
        Ok(())
    }
    fn others_hold_pedal(&self, source: u32) -> bool {
        self.keyboards.iter().any(|(id, k)| *id != source && k.pedal)
    }
    fn release_keyboard(&mut self, host: &mut Host, source: u32) -> Result<()> {
        let held: Vec<u8> = self
            .model
            .held()
            .iter()
            .filter_map(|(key, _)| {
                let (from, note) = midi::source_key(number(key));
                (from == source).then_some(note)
            })
            .collect();
        for note in held {
            self.apply(host, source, 0x80, note, 0)?;
        }
        if let Some(k) = self.keyboards.get_mut(&source) {
            k.lift();
        }
        self.follow_wheel(host)?;
        let pedal = self.keyboards.get_mut(&source).is_some_and(|k| std::mem::take(&mut k.pedal));
        if pedal && !self.others_hold_pedal(source) {
            self.apply(host, source, 0xb0, 64, 0)?;
        }
        if self.bender == source && self.model.wheel() != 0.0 {
            self.apply(host, source, 0xe0, 0, 64)?;
        }
        Ok(())
    }
    /// Keyboard `source` is gone: the keys it holds let go, its pedal lifts
    /// and a bend it left is centred. Another keyboard's notes stay.
    pub fn drop_keyboard(&mut self, host: &mut Host, source: u32) -> Result<()> {
        self.synchronize(host)?;
        if !self.keyboards.contains_key(&source) {
            return Ok(());
        }
        if self.keyboards.len() == 1 {
            self.release(host)?;
            self.keyboards.clear();
            return Ok(());
        }
        self.release_keyboard(host, source)?;
        self.keyboards.remove(&source);
        self.follow_wheel(host)
    }
    fn apply(&mut self, host: &mut Host, source: u32, status: u8, data1: u8, data2: u8) -> Result<bool> {
        let message = midi::Message {
            status: f64::from(status),
            data1: f64::from(data1),
            data2: f64::from(data2),
        };
        self.execute(host, source, midi::Command::HandleSource(message, source))
    }
    // Only the dedicated DAW port can supply Mackie buttons. Never pass its
    // note-on messages to the synth, including unrecognized ones.
    pub fn daw_button(&mut self, host: &mut Host, source: u32, number: u8, pressed: bool) {
        self.messages = self.messages.saturating_add(1);
        host.midi_event(source, midi::NativeEvent::DawButton { number, pressed });
    }

    /// Instrument/track changes can release the player inside the shared music
    /// owner. Forget those MIDI mappings before admitting or releasing another
    /// note; do not depend on a later frontend projection to discover it.
    pub fn synchronize(&mut self, host: &mut Host) -> Result<()> {
        host.flush_instrument_follow()?;
        if self.release_revision != host.player_release_revision {
            self.reset(host)?;
        }
        Ok(())
    }
    pub fn configure(
        &mut self,
        host: &mut Host,
        configuration: midi::NativeConfiguration,
    ) -> Result<()> {
        if !configuration.valid() {
            return Err("Invalid native MIDI configuration.".into());
        }
        self.synchronize(host)?;
        if self.configuration.channel != configuration.channel {
            self.panic(host)?;
        }
        self.configuration = configuration;
        Ok(())
    }
    pub fn packet(&mut self, host: &mut Host, bytes: &[u8]) -> Result<()> {
        self.packet_at(host, bytes, None).map(|_| ())
    }
    /// A packet the keyboard sent at `mono_ns` (`audio_input::mono_ns`):
    /// its notes, pedal and releases record where the player heard them
    /// ([`Host::struck`]) and sound at once.
    /// Reports a strike only when the keyboard policy delivered a press
    /// or the drum machine accepted a mapped pad. One packet can contain
    /// several messages or continue the previous packet's running status.
    pub fn packet_at(
        &mut self,
        host: &mut Host,
        bytes: &[u8],
        mono_ns: Option<u64>,
    ) -> Result<bool> {
        self.packet_from(host, 0, bytes, mono_ns)
    }
    /// [`Self::packet_at`] from one of several keyboards.
    pub fn packet_from(
        &mut self,
        host: &mut Host,
        source: u32,
        bytes: &[u8],
        mono_ns: Option<u64>,
    ) -> Result<bool> {
        host.struck(mono_ns, |host| self.interpret(host, source, bytes))
    }
    fn interpret(&mut self, host: &mut Host, source: u32, bytes: &[u8]) -> Result<bool> {
        let mut struck = false;
        self.synchronize(host)?;
        if self.keyboard(source).observing {
            // Paused input tracks the physical pedal without sending
            // commands. Update the piano before its first resumed attack.
            host.set_sustain(self.model.sustain())?;
            let keyboard = self.keyboard(source);
            keyboard.decoder.discard_partial();
            keyboard.observing = false;
        }
        for &byte in bytes {
            let Some(mut message) = self.keyboard(source).decoder.push(f64::from(byte)) else { continue };
            // Channel 10 is the drums (General MIDI): its notes play the
            // drum machine's pads, unless the keyboard is set to channel 10.
            let channel = self.channel(source);
            let minilab = self.keyboard(source).minilab;
            if let Some(pad) = drum_pad(&message, channel, minilab) {
                self.messages = self.messages.saturating_add(1);
                if let Some((pad, velocity)) = pad {
                    host.midi_pad(pad, velocity)?;
                    host.midi_event(source, midi::NativeEvent::Pad {
                        key: message.data1 as u8,
                        pad,
                        velocity: message.data2 as u8,
                    });
                    struck = true;
                }
                continue;
            }
            if channel.is_some_and(|c| message.status as u8 & 15 != c) {
                continue;
            }
            self.messages = self.messages.saturating_add(1);
            // Every keyboard's pedal is one foot's: it is up when the last
            // of them is. 121 lifts this keyboard's alone.
            let others = self.others_hold_pedal(source);
            let (status, data1) = (message.status as u8 & 0xf0, message.data1 as u8);
            let mut keep_pedal = false;
            if status == 0xb0 && data1 == 64 {
                let down = message.data2 >= 64.0;
                self.keyboard(source).pedal = down;
                if !down && others {
                    continue;
                }
            } else if status == 0xb0 && data1 == 121 {
                self.keyboard(source).pedal = false;
                keep_pedal = others;
            } else if status == 0xb0 && matches!(data1, 120 | 123) {
                self.keyboards.values_mut().for_each(|k| k.pedal = false);
            } else if status == 0xe0 {
                self.bender = source;
            }
            // The drum pads' own pressure is not the keys'.
            let aftertouch = matches!(status, 0xa0 | 0xd0);
            let drums = message.status as u8 & 15 == DRUM_CHANNEL && channel != Some(DRUM_CHANNEL);
            if !(aftertouch && drums) {
                if aftertouch {
                    let poly = status == 0xa0;
                    host.midi_event(source, midi::NativeEvent::Pressure {
                        channel: message.status as u8 & 15,
                        key: poly.then_some(data1),
                        value: if poly { message.data2 as u8 } else { data1 },
                    });
                }
                if self.keyboard(source).turn(&message) {
                    self.follow_wheel(host)?;
                }
            }
            if host.loop_in_pass() || host.interactive {
                let status = message.status as u8;
                let bend = self.bend14();
                match status & 0xf0 {
                    0xe0 => host.capture_midi_wheel(
                        bend, message.data1 as u16 | ((message.data2 as u16) << 7), None),
                    0x90 if message.data2 > 0. => {
                        if bend != 8192 {
                            host.capture_midi_wheel(bend, bend, None);
                        }
                        // A take that starts with the wheel already up.
                        if self.modulation() > 0.0 {
                            host.capture_live_mod(bend)?;
                        }
                    }
                    0xb0 if message.data1 == 121. => host.capture_midi_wheel(bend, 8192, None),
                    _ => {}
                }
            }
            struck |= self.execute(host, source, midi::Command::HandleSource(message, source))?;
            if keep_pedal {
                message = midi::Message { status: f64::from(0xb0 | (message.status as u8 & 15)), data1: 64.0, data2: 127.0 };
                self.execute(host, source, midi::Command::HandleSource(message, source))?;
            }
            // All Sound Off / All Notes Off clear the policy's pedal
            // without invoking the normal CC64 pedal handler.
            if message.status as u8 & 0xf0 == 0xb0 && matches!(message.data1 as u8, 120 | 123) {
                host.set_sustain(self.model.sustain())?;
            }
        }
        Ok(struck && !host.stopped())
    }
    fn execute(&self, host: &mut Host, source: u32, command: midi::Command) -> Result<bool> {
        let mut adapter = PolicyHost {
            host,
            source,
            configuration: self.configuration,
            velocity_curve: self.keyboards.get(&source).and_then(|k| k.velocity_curve.as_ref()),
            error: None,
            struck: false,
        };
        let result = midi::run(&self.model, command, &mut adapter);
        if let Some(error) = adapter.error {
            return Err(error);
        }
        result
            .map(|_| adapter.struck)
            .map_err(|e| format!("Native MIDI policy: {e:?}"))
    }
    /// Release every MIDI note and forget the device: its port closed or
    /// another one was chosen, so its pedal, wheel and running status are
    /// unknown now ([`Forget::NotesAndPedal`]).
    pub fn release(&mut self, host: &mut Host) -> Result<()> {
        self.forget(host, Forget::NotesAndPedal)
    }
    /// Release every MIDI note, saying what else is forgotten. With
    /// [`Forget::Notes`] (packets were lost, or input paused) the keyboard is
    /// still there: the player's foot still holds the pedal, the wheel stays
    /// where it is, and later notes sustain as before. Running status is
    /// always forgotten: the next packet may not continue the last one.
    pub fn forget(&mut self, host: &mut Host, forget: Forget) -> Result<()> {
        self.synchronize(host)?;
        match forget {
            Forget::Notes => {
                self.execute(host, 0, midi::Command::ReleaseNotes)?;
                // The wheel stays where it is; no key is pressed any more.
                self.keyboards.values_mut().for_each(|k| {
                    k.pressure = 0;
                    k.keys.clear();
                });
                self.follow_wheel(host)?;
            }
            Forget::NotesAndPedal => {
                self.execute(host, 0, midi::Command::Panic)?;
                self.model = midi::MidiInput::new();
                self.keyboards.values_mut().for_each(|k| {
                    k.pedal = false;
                    k.lift();
                });
                host.set_sustain(false)?;
                self.follow_wheel(host)?;
            }
        }
        self.keyboards.values_mut().for_each(|k| k.decoder = Default::default());
        Ok(())
    }
    /// The browser's panic (a channel change): every note and the pedal.
    pub fn panic(&mut self, host: &mut Host) -> Result<()> {
        self.synchronize(host)?;
        self.keyboards.values_mut().for_each(|k| {
            k.decoder.discard_partial();
            k.pedal = false;
            k.lift();
        });
        self.follow_wheel(host)?;
        self.execute(host, 0, midi::Command::Panic)?;
        host.set_sustain(self.model.sustain())
    }
    /// A packet that arrived while input is paused: nothing sounds, but its
    /// pedal and wheel moves are the player's, so they are kept.
    pub fn observe(&mut self, host: &mut Host, source: u32, bytes: &[u8]) -> Result<()> {
        let keyboard = self.keyboard(source);
        if !keyboard.observing {
            keyboard.decoder.discard_partial();
            keyboard.observing = true;
        }
        for &byte in bytes {
            let Some(message) = self.keyboard(source).decoder.push(f64::from(byte)) else { continue };
            if self.channel(source).is_some_and(|c| message.status as u8 & 15 != c) {
                continue;
            }
            let others = self.others_hold_pedal(source);
            let (status, data1) = (message.status as u8 & 0xf0, message.data1 as u8);
            if status == 0xb0 && data1 == 64 {
                let down = message.data2 >= 64.0;
                self.keyboard(source).pedal = down;
                if !down && others {
                    continue;
                }
            } else if status == 0xb0 && data1 == 121 {
                self.keyboard(source).pedal = false;
                if others {
                    if self.keyboard(source).turn(&message) {
                        self.follow_wheel(host)?;
                    }
                    continue;
                }
            }
            let drums = status != 0xb0 && message.status as u8 & 15 == DRUM_CHANNEL;
            if !drums && self.keyboard(source).turn(&message) {
                self.follow_wheel(host)?;
            }
            self.execute(host, source, midi::Command::Observe(message))?;
        }
        Ok(())
    }
    /// All player voices were already released by the session's independent lane.
    /// Preserve the shared policy's physical pedal/wheel and running status.
    pub fn reset(&mut self, host: &mut Host) -> Result<()> {
        self.keyboards.values_mut().for_each(|k| k.decoder.discard_partial());
        self.execute(host, 0, midi::Command::Reset)?;
        self.release_revision = host.player_release_revision;
        Ok(())
    }
    /// Held keys and the pitch each plays, once each however many keyboards
    /// hold it.
    pub fn held(&self) -> Vec<(u8, u8)> {
        let mut held: Vec<(u8, u8)> = Vec::new();
        for (a, b) in self.model.held() {
            let key = (midi::source_key(number(&a)).1, number(&b) as u8);
            if !held.contains(&key) {
                held.push(key);
            }
        }
        held
    }
    pub fn pedalled(&self) -> Vec<u8> {
        self.model
            .pedalled()
            .iter()
            .map(|v| number(v) as u8)
            .collect()
    }
    pub fn sustain(&self) -> bool {
        self.model.sustain()
    }
    pub fn wheel(&self) -> f64 {
        self.model.wheel()
    }
}
/// The General MIDI drum channel (10, zero-based 9).
pub const DRUM_CHANNEL: u8 = 9;
/// A channel-10 note message (when the keyboard is not itself set to
/// channel 10): `Some(Some((pad, velocity)))` for a struck pad of the drum
/// machine, `Some(None)` for anything else the drums take (a note-off, a
/// note no pad plays), `None` when it is not the drums'.
fn drum_pad(
    message: &midi::Message,
    channel: Option<u8>,
    minilab: bool,
) -> Option<Option<(u8, f64)>> {
    let status = message.status as u8;
    if status & 15 != DRUM_CHANNEL || channel == Some(DRUM_CHANNEL) {
        return None;
    }
    match status & 0xF0 {
        0x90 if message.data2 > 0.0 => {
            let key = message.data1 as u8;
            // Bank A: kick, snare, hats, clap, rim, toms. B adds high tom,
            // crash, ride and percussion, then repeats the first four hits.
            const BANKS: [u8; 16] = [
                36, 38, 42, 46, 39, 37, 41, 45, 48, 49, 51, 56, 36, 38, 42, 46,
            ];
            let pad = if minilab && (36..52).contains(&key) {
                BANKS[usize::from(key - 36)]
            } else {
                key
            };
            Some(
                note_core::drum_machine::voice_for_pad(pad)
                    .map(|_| (pad, (message.data2 / 127.0).clamp(0.0, 1.0))),
            )
        }
        0x80 | 0x90 => Some(None),
        _ => None,
    }
}
struct PolicyHost<'a> {
    source: u32,
    velocity_curve: Option<&'a [u8; 127]>,
    host: &'a mut Host,
    configuration: midi::NativeConfiguration,
    error: Option<String>,
    struck: bool,
}
impl PolicyHost<'_> {
    fn invoke(&mut self, method: V, args: Vec<V>) -> Result<V> {
        let arg = args.first().unwrap_or(&V::Undefined);
        match text(&method).as_str() {
            "ensure" => {} // The native device is already owned by this worker.
            "normalize" => {
                // The low octave playing the plate keeps its own keys.
                let note = value(arg, "note");
                if note.is_finite()
                    && (0.0..=127.0).contains(&note)
                    && self.host.chord_low_key(note as u8)
                {
                    return Ok(V::Object(vec![
                        ("midi".into(), V::Number(note)),
                        (
                            "velocity".into(),
                            V::Number(pitch::note_velocity(2, value(arg, "velocity"))),
                        ),
                    ]));
                }
                let c = self.configuration;
                let root = f64::from(c.root);
                let mask = (0..pitch::note_scale_len(u32::from(c.scale))).fold(0, |mask, i| {
                    mask | (1 << pitch::note_scale_pc(u32::from(c.scale), i, root) as u32)
                });
                return Ok(V::Object(vec![
                    (
                        "midi".into(),
                        V::Number(pitch::note_quantize(
                            value(arg, "note"),
                            root,
                            mask,
                            u32::from(c.in_key),
                        )),
                    ),
                    (
                        "velocity".into(),
                        V::Number(pitch::note_velocity(2, value(arg, "velocity"))),
                    ),
                ]));
            }
            "on" => {
                let midi = value(arg, "midi");
                let raw = value(arg, "velocity");
                if (0.0..=127.0).contains(&midi) && self.host.chord_low_key(midi as u8) {
                    self.host.chord_low(midi as u8, true)?;
                    self.struck = true;
                    return Ok(V::Undefined);
                }
                // One transformation before the live bus fans out to the synth
                // and recorder. Playback, pad hits and key releases bypass it.
                let raw_velocity = (raw * 127.0).round().clamp(1.0, 127.0) as u8;
                let velocity = self.velocity_curve.map_or(raw, |table| {
                    f64::from(table[usize::from(raw_velocity) - 1]) / 127.0
                });
                self.host.midi_event(self.source, midi::NativeEvent::Press {
                    midi,
                    raw_velocity,
                    velocity,
                });
                self.host.player_on_normalized(midi as u8, velocity)?;
                self.struck = true;
            }
            "keyUp" => {
                let midi = value(arg, "midi");
                if (0.0..=127.0).contains(&midi) && self.host.chord_low_held(midi as u8) {
                    self.host.chord_low(midi as u8, false)?;
                    return Ok(V::Undefined);
                }
                // Like the original Tracks subscription, only the later bus
                // Release ends the recorded note. Finger lift is separate feedback.
                self.host.midi_event(self.source, midi::NativeEvent::KeyUp { midi });
            }
            "pedal" => {
                let v = value(arg, "value");
                self.host.midi_event(self.source, midi::NativeEvent::Pedal { value: v });
                self.host.set_sustain(v >= 64.0)?;
            }
            "control" => self.host.midi_event(self.source, midi::NativeEvent::Control {
                program: text(&property(arg, "type")) == "program",
                number: value(arg, "number"),
                value: value(arg, "value"),
                channel: value(arg, "channel"),
            }),
            _ => return Err("Unexpected native MIDI invocation.".into()),
        }
        Ok(V::Undefined)
    }
    fn effect(&mut self, effect: midi::Effect) -> Result<midi::Reply> {
        use midi::{BusMethod as B, Effect as E, Reply as R};
        Ok(match effect {
            E::CaptureHook(midi::Hook::EnsureAudio) => R::Value(V::text("ensure")),
            E::CaptureBus(method) => R::Value(V::text(match method {
                B::Normalize => "normalize",
                B::On => "on",
                B::KeyUp => "keyUp",
                B::Pedal => "pedal",
                B::Control => "control",
                B::Bend => "bend",
                B::Off => "off",
            })),
            E::Invoke { method, args } => R::Value(self.invoke(method, args)?),
            E::Get { object, key } => R::Value(property(&object, &text(&key))),
            E::SetHeld { .. }
            | E::DeleteHeld(_)
            | E::AddPedalled(_)
            | E::DeletePedalled(_)
            | E::Clear(_) => R::None,
            E::Release { midi, .. } => {
                let midi = number(&midi);
                if (0.0..=127.0).contains(&midi) && self.host.chord_low_end(midi as u8)? {
                    return Ok(R::None);
                }
                self.host.player_off(midi as u8)?;
                self.host.midi_event(self.source, midi::NativeEvent::Release { midi });
                R::None
            }
            E::Bend {
                midis, semitones, ..
            } => {
                let semitones = number(&semitones);
                let midis = midis.iter().map(number).collect::<Vec<_>>();
                self.host.bus_command(bus::Command::Bend {
                    midis: midis.clone(),
                    semitones,
                })?;
                for midi in midis {
                    self.host
                        .midi_event(self.source, midi::NativeEvent::Bend { midi, semitones });
                }
                R::None
            }
            _ => return Err("Unexpected native MIDI policy effect.".into()),
        })
    }
}
impl midi::Host for PolicyHost<'_> {
    fn effect(&mut self, effect: midi::Effect) -> midi::Reply {
        match self.effect(effect) {
            Ok(reply) => reply,
            Err(error) => {
                self.error = Some(error.clone());
                midi::Reply::Thrown(V::text(&error))
            }
        }
    }
}
impl Host {
    /// The sustain pedal down or up, to the renderer's resonator pianos
    /// (their open strings). Sent only on a change.
    pub fn set_sustain(&mut self, down: bool) -> Result<()> {
        if self.sustain_sent == Some(down) {
            return Ok(());
        }
        self.port
            .commands
            .sustain(down)
            .map_err(|_| "Control queue full; the sustain pedal was not sent.".to_owned())?;
        self.sustain_sent = Some(down);
        Ok(())
    }
    fn midi_event(&mut self, source: u32, event: midi::NativeEvent) {
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        if let Some(visual) = self.visual.as_mut() {
            visual.publish(VisualEventKind::Midi(event, source), frame, self.wall);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    fn fixture() -> (Renderer, Host, MidiPlayer) {
        let (r, p) = Renderer::new(48000).unwrap();
        (
            r,
            Host::interactive(p, 48000, None).unwrap(),
            MidiPlayer::default(),
        )
    }
    fn step(r: &mut Renderer, h: &mut Host, seconds: f64) {
        let end = h.now() + seconds;
        while h.now() < end {
            r.output(&mut [0.0; BLOCK * 2], 2, false);
            h.pump(h.now()).unwrap();
        }
    }
    fn close(r: &mut Renderer, h: &mut Host, m: &mut MidiPlayer) {
        m.release(h).unwrap();
        h.stop("midi-test").unwrap();
        step(r, h, crate::render::DRAIN_SECONDS);
        assert!(h.drained(), "{}", h.cleanup());
    }
    #[test]
    fn split_keys_pedal_and_realtime_bytes_preserve_every_release() {
        let (mut r, mut h, mut m) = fixture();
        for &b in &[0x90, 60, 98, 64, 94, 67, 75, 0xb0, 64, 127] {
            m.packet(&mut h, &[b, 0xf8]).unwrap();
        }
        assert_eq!(m.held().len(), 3);
        assert!(m.sustain());
        step(&mut r, &mut h, 0.04);
        for &b in &[0x80, 60, 0, 64, 0, 67, 0] {
            m.packet(&mut h, &[b, 0xfe]).unwrap();
        }
        assert!(m.held().is_empty());
        assert_eq!(m.pedalled().len(), 3);
        m.packet(&mut h, &[0xb0, 64]).unwrap();
        m.packet(&mut h, &[0xf8, 0]).unwrap();
        assert!(!m.sustain());
        assert!(m.pedalled().is_empty());
        assert_eq!(h.snapshot().held, 0);
        close(&mut r, &mut h, &mut m);
    }

    #[test]
    fn a_partial_strike_cannot_leak_across_an_input_boundary() {
        let (mut r, mut h, mut m) = fixture();
        m.observe(&mut h, 0, &[0x90, 60]).unwrap();
        m.packet(&mut h, &[127]).unwrap();
        m.packet(&mut h, &[0x90, 63]).unwrap();
        m.reset(&mut h).unwrap();
        m.packet(&mut h, &[120]).unwrap();
        m.packet(&mut h, &[0x90, 64]).unwrap();
        m.release(&mut h).unwrap();
        m.packet(&mut h, &[98, 101]).unwrap();
        assert_eq!(h.snapshot().held, 0);
        assert!(m.held().is_empty());
        close(&mut r, &mut h, &mut m);
    }

    #[test]
    fn touch_keeps_raw_strikes_and_leaves_releases_alone() {
        let (mut r, mut h, mut m) = fixture();
        let (sender, events) = std::sync::mpsc::sync_channel(128);
        h.attach_visual_events(sender).unwrap();
        let mut table: Vec<u8> = (1..=127).collect();
        table[74..98].fill(75);
        m.keyboard(0).set_velocity_curve(&table).unwrap();
        table[12] = 0;
        assert!(m.keyboard(0).set_velocity_curve(&table).is_err());
        assert!(m.keyboard(0).set_velocity_curve(&[]).is_err());
        m.packet(&mut h, &[0x9c, 60, 98, 60, 0, 61, 1, 61, 0, 62, 127, 62, 0]).unwrap();
        assert!(m.held().is_empty());
        m.keyboard(0).clear_velocity_curve();
        m.packet(&mut h, &[0x90, 64, 98, 64, 0]).unwrap();
        let pairs: Vec<_> = events.try_iter().filter_map(|e| match e.kind {
            VisualEventKind::Midi(midi::NativeEvent::Press { raw_velocity, velocity, .. }, _) =>
                Some((raw_velocity, (velocity * 127.).round() as u8)),
            _ => None,
        }).collect();
        assert_eq!(pairs, [(98, 75), (1, 1), (127, 127), (98, 98)]);
        close(&mut r, &mut h, &mut m);
    }

    #[test]
    fn minilab_banks_are_scoped_and_the_paired_dial_reaches_the_controller() {
        let (mut r, mut h, mut m) = fixture();
        let (sender, events) = std::sync::mpsc::sync_channel(128);
        h.attach_visual_events(sender).unwrap();
        m.keyboard(0).set_minilab(true);
        m.packet(&mut h, &[176, 114, 64, 176, 114, 65]).unwrap();
        m.packet(&mut h, &[176, 112, 64, 176, 112, 62]).unwrap();
        let controls: Vec<_> = events
            .try_iter()
            .filter_map(|e| match e.kind {
                VisualEventKind::Midi(midi::NativeEvent::Control { number, value, .. }, _) => {
                    Some((number as u8, value as u8))
                }
                _ => None,
            })
            .collect();
        assert_eq!(controls, [(114, 64), (114, 65), (112, 64), (112, 62)]);
        for (i, expected) in [
            36, 38, 42, 46, 39, 37, 41, 45, 48, 49, 51, 56, 36, 38, 42, 46,
        ]
        .into_iter()
        .enumerate()
        {
            let key = 36 + i as u8;
            m.packet(&mut h, &[0x99, key, 81, 0x89, key, 0]).unwrap();
            assert!(events.try_iter().any(|e| matches!(e.kind,
                VisualEventKind::Midi(midi::NativeEvent::Pad {key:k,pad,velocity:81}, _) if k == key && pad == expected)));
            step(&mut r, &mut h, 0.04);
        }
        m.keyboard(0).set_minilab(false);
        m.packet(&mut h, &[0x99, 37, 80]).unwrap();
        assert!(events.try_iter().any(|e| matches!(
            e.kind,
            VisualEventKind::Midi(midi::NativeEvent::Pad { pad: 37, .. }, _)
        )));
        assert!(m.held().is_empty());
        // The drum mixer drains its effect tail after the stop command.
        m.release(&mut h).unwrap();
        h.stop("minilab-test").unwrap();
        step(&mut r, &mut h, crate::render::DRAIN_SECONDS + 2.);
        assert!(h.drained(), "{}", h.cleanup());
    }

    #[test]
    fn normalized_strikes_keep_their_mapping_until_note_off_and_follow_channel() {
        let (mut r, mut h, mut m) = fixture();
        m.configure(
            &mut h,
            midi::NativeConfiguration {
                root: 2,
                scale: 3,
                in_key: true,
                channel: Some(1),
            },
        )
        .unwrap();
        m.packet(&mut h, &[0x90, 60, 127]).unwrap();
        assert_eq!(h.snapshot().held, 0);
        m.packet(&mut h, &[0x91, 61, 100, 248, 65, 80]).unwrap();
        assert_eq!(m.held(), vec![(61, 64), (65, 67)]);
        assert_eq!(h.snapshot().held, 2);
        m.configure(
            &mut h,
            midi::NativeConfiguration {
                root: 0,
                ..m.configuration
            },
        )
        .unwrap();
        m.packet(&mut h, &[0x81, 61, 0, 65, 0]).unwrap();
        assert_eq!(h.snapshot().held, 0);
        assert!(m.held().is_empty());
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn two_keys_snapped_to_one_pitch_sound_until_the_last_lets_go() {
        let (mut r, mut h, mut m) = fixture();
        m.configure(&mut h, midi::NativeConfiguration { root: 2, scale: 3, in_key: true, channel: None }).unwrap();
        for pedal in [false, true] {
            m.packet(&mut h, &[0x90, 61, 100, 62, 100]).unwrap();
            assert_eq!(m.held()[0].1, m.held()[1].1, "both keys play one pitch");
            if pedal {
                m.packet(&mut h, &[0xB0, 64, 127]).unwrap();
            }
            m.packet(&mut h, &[0x80, 61, 0]).unwrap();
            if pedal {
                m.packet(&mut h, &[0xB0, 64, 0]).unwrap();
            }
            assert!(h.snapshot().held > 0, "the other key is still down");
            m.packet(&mut h, &[0x80, 62, 0]).unwrap();
            assert_eq!(h.snapshot().held, 0);
        }
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn releasing_notes_after_lost_packets_keeps_the_pedal_down() {
        let (mut r, mut h, mut m) = fixture();
        m.packet(&mut h, &[0xB0, 64, 127, 0x90, 60, 100]).unwrap();
        assert_eq!(h.snapshot().held, 1);
        // Packets were lost: notes are released, the foot is still down.
        m.forget(&mut h, Forget::Notes).unwrap();
        assert_eq!(h.snapshot().held, 0);
        assert!(m.held().is_empty() && m.pedalled().is_empty());
        assert!(m.sustain(), "the pedal is not forgotten while it is down");
        // So the next note sustains after its key-up, until the pedal lifts.
        m.packet(&mut h, &[0x90, 62, 100]).unwrap();
        step(&mut r, &mut h, 0.05);
        m.packet(&mut h, &[0x80, 62, 0]).unwrap();
        assert_eq!(m.pedalled(), vec![62]);
        assert_eq!(h.snapshot().held, 1, "sustained by the pedal");
        m.packet(&mut h, &[0xB0, 64, 0]).unwrap();
        assert_eq!(h.snapshot().held, 0);
        // A closed port forgets the pedal too: that device is gone.
        m.packet(&mut h, &[0xB0, 64, 127]).unwrap();
        m.release(&mut h).unwrap();
        assert!(!m.sustain());
        // Paused input tracks the pedal without sounding anything.
        m.observe(&mut h, 0, &[0xB0, 64, 127, 0x90, 64, 100]).unwrap();
        assert!(m.sustain());
        assert_eq!(h.snapshot().held, 0);
        m.observe(&mut h, 0, &[0xB0, 64, 0]).unwrap();
        assert!(!m.sustain());
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn recall_keeps_the_low_keys_and_the_length_heard_through_the_pedal() {
        use note_core::recall::RecallAction;
        let (mut r, mut h, mut m) = fixture();
        h.configure_chords(note_core::chords::Settings {
            shown: true,
            ..Default::default()
        })
        .unwrap();
        m.packet(&mut h, &[0x90, 38, 80, 0xB0, 64, 127]).unwrap();
        step(&mut r, &mut h, 0.25);
        m.packet(&mut h, &[0x80, 38, 0]).unwrap();
        step(&mut r, &mut h, 0.50);
        m.packet(&mut h, &[0xB0, 64, 0]).unwrap();
        let super::super::RecallResult::View(v) = h.recall(RecallAction::Open).unwrap() else {
            panic!()
        };
        assert_eq!(v.count, 1);
        assert_eq!(v.marks[0][2], 38.);
        assert!((v.seconds - 0.75).abs() < 0.01);
        h.recall(RecallAction::Close { token: v.token }).unwrap();
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn sustain_keeps_the_track_note_open_until_pedal_lift_and_logs_key_up() {
        let (mut r, mut h, mut m) = fixture();
        h.set_count_in(0).unwrap();
        h.set_loop_tempo(120.0).unwrap();
        h.loop_command(note_core::looper::Command::Record).unwrap();
        m.packet(&mut h, &[0x90, 60, 100, 0xB0, 64, 127]).unwrap();
        step(&mut r, &mut h, 0.25);
        m.packet(&mut h, &[0x80, 60, 0]).unwrap();
        assert!(m.sustain());
        assert_eq!(m.pedalled(), vec![60]);
        assert_eq!(h.snapshot().held, 1);
        step(&mut r, &mut h, 0.5);
        m.packet(&mut h, &[0xB0, 64, 0]).unwrap();
        assert_eq!(h.snapshot().held, 0);
        h.loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        let view = h.snapshot().looper.unwrap();
        assert_eq!(view.notes.len(), 1);
        assert!(
            (view.notes[0].duration - 1.5).abs() < 0.02,
            "{:?}",
            view.notes
        );
        close(&mut r, &mut h, &mut m);
    }
    /// A late batch of timestamped packets records as played: each note at
    /// its own moment, and the pedal lift ending the sustained note at the
    /// lift's.
    #[test]
    fn timestamped_packets_record_where_they_were_played_including_the_pedal_lift() {
        let (mut r, mut h, mut m) = fixture();
        h.set_count_in(0).unwrap();
        h.set_loop_tempo(120.0).unwrap();
        step(&mut r, &mut h, 0.5);
        let anchor = std::sync::Arc::new(crate::audio_input::AnchorCell::new());
        h.attach_output_clock(anchor.clone());
        // The latest callback: its first frame is heard 20 ms later.
        let callback = 9_000_000_000u64;
        let frame = h.port.shared.frame.load(Ordering::Acquire);
        anchor.write(frame, callback + 20_000_000, callback, callback, 48000);
        h.loop_command(note_core::looper::Command::Record).unwrap();
        let ms = |t: f64| Some(callback - 200_000_000 + (t * 1e6) as u64);
        // All arrive together, long after they were played.
        m.packet_at(&mut h, &[0x90, 60, 100], ms(0.0)).unwrap();
        m.packet_at(&mut h, &[0xB0, 64, 127], ms(10.0)).unwrap();
        m.packet_at(&mut h, &[0x80, 60, 0], ms(50.0)).unwrap();
        m.packet_at(&mut h, &[0x90, 64, 100], ms(125.0)).unwrap();
        m.packet_at(&mut h, &[0xB0, 64, 0], ms(175.0)).unwrap();
        m.packet_at(&mut h, &[0x80, 64, 0], ms(187.5)).unwrap();
        h.loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        let view = h.snapshot().looper.unwrap();
        let mut notes = view.notes.to_vec();
        notes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        let found: Vec<_> = notes.iter().map(|n| (n.midi, n.beat, n.duration)).collect();
        // 120 bpm: a beat is 500 ms. The first note is beat 0 (no count-in).
        let expected = [(60.0, 0.0, 0.35), (64.0, 0.25, 0.125)];
        assert_eq!(found.len(), 2, "{found:?}");
        for ((midi, beat, duration), (m0, b0, d0)) in found.iter().zip(expected) {
            assert_eq!(*midi, m0);
            assert!((beat - b0).abs() < 1e-6, "{found:?}");
            assert!((duration - d0).abs() < 1e-6, "{found:?}");
        }
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn wheel_and_reset_are_owned_by_midi_and_do_not_stop_other_player_notes() {
        let (mut r, mut h, mut m) = fixture();
        let (sender, events) = std::sync::mpsc::sync_channel(128);
        h.attach_visual_events(sender).unwrap();
        h.player_on_normalized(72, 0.7).unwrap();
        m.packet(&mut h, &[0x90, 60, 100, 0xE0, 127, 127]).unwrap();
        assert_eq!(m.wheel(), 2.0);
        m.packet(&mut h, &[0xB0, 64, 127, 0x80, 60, 0, 0xB0, 121, 0])
            .unwrap();
        assert_eq!(m.wheel(), 0.0);
        assert!(!m.sustain());
        assert!(m.pedalled().is_empty());
        assert_eq!(h.snapshot().held, 1);
        m.packet(&mut h, &[0x90, 64, 90, 0xE0, 0, 0]).unwrap();
        m.release(&mut h).unwrap();
        assert_eq!(h.snapshot().held, 1);
        assert_eq!(m.wheel(), 0.0);
        let events = events.try_iter().collect::<Vec<_>>();
        assert!(events.iter().any(|e| matches!(
            e.kind,
            VisualEventKind::Midi(midi::NativeEvent::Bend {
                midi: 60.0,
                semitones: 2.0
            }, _)
        )));
        assert!(!events.iter().any(|e| matches!(
            e.kind,
            VisualEventKind::Midi(midi::NativeEvent::Bend { midi: 72.0, .. }, _)
        )));
        h.release_player().unwrap();
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn piano_sustain_tracks_resume_and_midi_panic() {
        let (mut r, mut h, mut m) = fixture();
        m.packet(&mut h, &[0xb0, 64, 127]).unwrap();
        assert_eq!(h.sustain_sent, Some(true));
        for value in [0, 127] {
            m.observe(&mut h, 0, &[0xb0, 64, value]).unwrap();
            assert_eq!(m.sustain(), value >= 64);
            m.packet(&mut h, &[0x90, 67, 90, 67, 0]).unwrap();
            assert_eq!(h.sustain_sent, Some(m.sustain()), "after paused input");
            assert_eq!(h.snapshot().held, usize::from(m.sustain()));
        }
        for cc in [120, 123] {
            m.packet(&mut h, &[0xb0, 64, 127, cc, 0]).unwrap();
            assert!(!m.sustain());
            assert_eq!(h.sustain_sent, Some(false), "after CC{cc}");
            assert_eq!(h.snapshot().held, 0);
        }
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn lifecycle_reset_and_panic_preserve_the_shared_controller_policy() {
        let (mut r, mut h, mut m) = fixture();
        m.packet(&mut h, &[0x90, 60, 100, 0xE0, 127, 127, 0xB0, 64, 127])
            .unwrap();
        h.release_player().unwrap();
        m.reset(&mut h).unwrap();
        assert!(m.held().is_empty());
        assert!(m.pedalled().is_empty());
        assert!(m.sustain());
        assert_eq!(m.wheel(), 2.0);
        m.packet(&mut h, &[0x90, 64, 100, 0x80, 64, 0]).unwrap();
        assert_eq!(m.pedalled(), vec![64]);
        assert_eq!(h.snapshot().held, 1);
        m.panic(&mut h).unwrap();
        assert!(!m.sustain());
        assert_eq!(m.wheel(), 2.0);
        assert_eq!(h.snapshot().held, 0);
        m.release(&mut h).unwrap();
        assert_eq!(m.wheel(), 0.0);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn changing_track_target_forgets_released_midi_before_a_later_player_note() {
        let (mut r, mut h, mut m) = fixture();
        h.set_track_instrument(0, Instrument::Glass).unwrap();
        h.set_track_instrument(1, Instrument::Rhodes).unwrap();
        m.configure(
            &mut h,
            midi::NativeConfiguration {
                root: 2,
                ..Default::default()
            },
        )
        .unwrap();
        m.packet(&mut h, &[0x90, 60, 100]).unwrap();
        assert_eq!(m.held(), vec![(60, 62)]);
        h.loop_command(note_core::looper::Command::Arm(1.0))
            .unwrap();
        h.pump(h.now()).unwrap();
        assert_eq!(
            h.snapshot().held,
            0,
            "The shared instrument controller releases old player voices"
        );
        m.packet(&mut h, &[]).unwrap();
        assert!(
            m.held().is_empty(),
            "Native MIDI must forget ownership released by the shared instrument controller"
        );
        h.player_on_normalized(62, 0.7).unwrap();
        m.panic(&mut h).unwrap();
        assert_eq!(
            h.snapshot().held,
            1,
            "A later MIDI panic cannot release the new non-MIDI player note"
        );
        h.release_player().unwrap();
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn sustained_chord_passages_record_and_retire_without_session_failure() {
        let (mut r, mut h, mut m) = fixture();
        h.select_instrument(Instrument::Rhodes).unwrap();
        h.set_count_in(0).unwrap();
        h.set_loop_tempo(120.0).unwrap();
        h.loop_command(note_core::looper::Command::Record).unwrap();
        m.packet(&mut h, &[0xB0, 64, 127]).unwrap();
        for chord in 0..32 {
            let root = 48 + [0, 5, 7, 2][chord % 4];
            let notes = [0, 4, 7, 12, 16, 19].map(|n| root + n);
            let on = notes
                .iter()
                .flat_map(|n| [0x90, *n, 100])
                .collect::<Vec<_>>();
            m.packet(&mut h, &on)
                .unwrap_or_else(|e| panic!("Chord {chord}: {e}; {}", h.cleanup()));
            step(&mut r, &mut h, 0.18);
            let off = notes.iter().flat_map(|n| [0x80, *n, 0]).collect::<Vec<_>>();
            m.packet(&mut h, &off).unwrap();
            step(&mut r, &mut h, 0.12);
            if chord % 4 == 3 {
                m.packet(&mut h, &[0xB0, 64, 0, 0xB0, 64, 127]).unwrap();
            }
        }
        m.packet(&mut h, &[0xB0, 64, 0]).unwrap();
        h.loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        assert_eq!(
            h.snapshot().looper.unwrap().notes.len(),
            32 * 6,
            "Each played note records once"
        );
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn full_polyphony_chord_retriggers_keep_the_music_owner_alive() {
        let (mut r, mut h, mut m) = fixture();
        h.select_instrument(Instrument::Waves).unwrap();
        h.set_sound(SoundSettings {
            release: 3.0,
            ..h.snapshot().sound
        })
        .unwrap();
        let chord = (48..80).flat_map(|n| [0x90, n, 100]).collect::<Vec<_>>();
        for strike in 0..5 {
            m.packet(&mut h, &chord)
                .unwrap_or_else(|e| panic!("Chord {strike}: {e}; {}", h.cleanup()));
            step(&mut r, &mut h, 0.1);
        }
        assert_eq!(h.snapshot().held, 32);
        assert_eq!(h.refused_voice_starts, 0);
        assert_eq!(h.voices.counts().allocated, 5 * 32);
        assert!(!h.snapshot().stopped);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn input_burst_without_a_render_callback_refuses_starts_and_recovers() {
        let (mut r, mut h, mut m) = fixture();
        let (sender, events) = std::sync::mpsc::sync_channel(4096);
        h.attach_visual_events(sender).unwrap();
        h.select_instrument(Instrument::Waves).unwrap();
        // Deliberately withhold the renderer: no owner may pretend that a
        // stopped voice has physically retired merely to admit another one.
        for strike in 0..200 {
            m.packet(&mut h, &[0x90, 24 + (strike % 80) as u8, 100])
                .unwrap();
        }
        assert!(h.refused_voice_starts > 0);
        let refused = events
            .try_iter()
            .filter(|event| {
                matches!(
                    event.kind,
                    VisualEventKind::VoiceRefused {
                        owner: bus::Owner::Player,
                        ..
                    }
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(refused.len() as u64, h.refused_voice_starts);
        assert!(refused.iter().all(|event| event.audio_frame == 0));
        assert_eq!(h.snapshot().held, HELD_VOICES);
        assert!(!h.snapshot().stopped);
        assert_eq!(h.voices.counts().forced, 0);
        m.panic(&mut h).unwrap();
        step(&mut r, &mut h, 1.0);
        let admitted = h.voices.counts().allocated;
        m.packet(&mut h, &[0x90, 108, 100]).unwrap();
        assert_eq!(h.voices.counts().allocated, admitted + 1);
        assert_eq!(h.snapshot().held, 1);
        close(&mut r, &mut h, &mut m);
    }
    #[test]
    fn long_release_glissando_keeps_the_music_owner_alive() {
        // Suite and Rhodes have different release/stop interpreters.
        for instrument in [Instrument::Waves, Instrument::Rhodes] {
            let (mut r, mut h, mut m) = fixture();
            h.select_instrument(instrument).unwrap();
            h.set_sound(SoundSettings {
                release: 3.0,
                ..h.snapshot().sound
            })
            .unwrap();
            h.set_count_in(0).unwrap();
            h.loop_command(note_core::looper::Command::Record).unwrap();
            for strike in 0..100 {
                let note = 48 + (strike % 36) as u8;
                m.packet(&mut h, &[0x90, note, 100]).unwrap_or_else(|e| {
                    panic!("{instrument:?} strike {strike}: {e}; {}", h.cleanup())
                });
                step(&mut r, &mut h, 0.02);
                m.packet(&mut h, &[0x80, note, 0]).unwrap();
                step(&mut r, &mut h, 0.02);
            }
            h.loop_command(note_core::looper::Command::Stop(String::new()))
                .unwrap();
            assert_eq!(h.snapshot().looper.unwrap().notes.len(), 100);
            assert!(!h.snapshot().stopped);
            close(&mut r, &mut h, &mut m);
        }
    }
    #[test]
    fn the_mod_wheel_lifts_pad_y_on_any_keyboard_and_lets_go_at_rest() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(port, 48000, None).unwrap();
        let synth = "note-synth";
        h.put_instrument(synth, note_instrument::suite(synth).unwrap()).unwrap();
        h.select_instrument(Choice::Custom(synth.into())).unwrap();
        h.set_track_controls(0, &[("pad_y".into(), 0.25)]).unwrap();
        let mut m = MidiPlayer::default();
        let heard = |h: &mut Host| {
            h.apply_live_mod().unwrap();
            h.snapshot().sound_fields.moving[0].get("pad_y").copied()
        };
        let set = |h: &mut Host| h.track_player_controls(0).unwrap().into_iter().find(|c| c.name == "pad_y").unwrap().value;
        assert_eq!(heard(&mut h), None);
        m.packet(&mut h, &[0xb0, 1, 127]).unwrap();
        assert_eq!(heard(&mut h), Some(1.0));
        assert_eq!(set(&mut h), 0.25, "the setting is never written");
        // Two wheels: the higher one, until it lets go or leaves.
        m.packet_from(&mut h, 1, &[0xb0, 1, 64], None).unwrap();
        m.packet(&mut h, &[0xb0, 1, 0]).unwrap();
        let half = 0.25 + 0.75 * 64. / 127.;
        assert!((heard(&mut h).unwrap() - half).abs() < 1e-9);
        m.drop_keyboard(&mut h, 1).unwrap();
        assert_eq!(heard(&mut h), None);
        for lift in [&[0xb0, 121, 0][..], &[0xb0, 1, 0]] {
            m.packet(&mut h, &[0xb0, 1, 90]).unwrap();
            assert!(heard(&mut h).is_some());
            m.packet(&mut h, lift).unwrap();
            assert_eq!(heard(&mut h), None);
        }
        // A mapping of the player's own takes the wheel away.
        m.keyboard(0).modulation_channels = 0;
        m.packet(&mut h, &[0xb0, 1, 127]).unwrap();
        assert_eq!(heard(&mut h), None);
    }

    #[test]
    fn aftertouch_adds_gently_to_the_wheel_and_leaves_with_its_key() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(port, 48000, None).unwrap();
        let mut m = MidiPlayer::default();
        let at = |m: &MidiPlayer| (m.modulation() * 1000.).round() / 1000.;
        m.packet(&mut h, &[0x90, 60, 90, 64, 90]).unwrap();
        m.packet(&mut h, &[0xd0, 127]).unwrap();
        assert_eq!(at(&m), 0.5);
        m.packet(&mut h, &[0xb0, 1, 127]).unwrap();
        assert_eq!(at(&m), 1.0, "neither cancels the other");
        m.packet(&mut h, &[0xd0, 0]).unwrap();
        assert_eq!(at(&m), 1.0);
        m.packet(&mut h, &[0xb0, 1, 0]).unwrap();
        // Key pressure: the hardest key, until it lets go.
        m.packet(&mut h, &[0xa0, 60, 127, 64, 64]).unwrap();
        assert_eq!(at(&m), 0.5);
        m.packet(&mut h, &[0x80, 60, 0]).unwrap();
        assert_eq!(at(&m), 0.252);
        m.packet(&mut h, &[0x90, 64, 0]).unwrap();
        assert_eq!(at(&m), 0.0);
        // The drum pads' pressure is not the keys', and the channel filter holds.
        m.packet(&mut h, &[0xd9, 127, 0xa9, 36, 127]).unwrap();
        assert_eq!(at(&m), 0.0);
        m.keyboard(0).channel = Some(Some(1));
        m.packet(&mut h, &[0xd0, 127]).unwrap();
        assert_eq!(at(&m), 0.0);
        m.packet(&mut h, &[0xd1, 127]).unwrap();
        assert_eq!(at(&m), 0.5);
        m.drop_keyboard(&mut h, 0).unwrap();
        assert_eq!(at(&m), 0.0);
    }

}
