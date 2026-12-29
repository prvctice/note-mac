//! Ordinary control-thread host: shared domain operations, real audio clock,
//! and independently advancing wall-clock lifecycle timers. Never audio-thread code.
pub mod audio_tracks;
mod audition_host;
mod bass_host;
mod chords_host;
mod click_host;
mod custom_host;
mod drum_host;
mod drum_samples;
mod instrument_host;
mod lane_host;
mod library_host;
mod loop_host;
mod loudness_host;
pub use loudness_host::LoudnessReading;
mod live_timing;
mod midi_host;
mod midi_output;
mod mixer_host;
mod movement_host;
mod organ_host;
mod piano_host;
mod preview_host;
pub mod player_controls;
mod rack_host;
mod recall_host;
mod recall_wheels;
pub use recall_host::RecallResult;
pub mod residency;
#[cfg(test)]
mod rhodes_host;
mod settings_host;
mod settings_undo;
mod shared_host;
pub(crate) mod song_mix_host;
pub mod sound;
use crate::{
    capture::CaptureBuffer,
    render::{Ack, Applied, Control, Message, Port, VOICES},
};
pub use click_host::ClickSnapshot;
use custom_host::CustomNote;
pub use custom_host::{Instruments, PlanOutcome};
pub use shared_host::SharedMeter;
pub use drum_host::{kit_for as drum_kit_for, kits as drum_kits};
pub use drum_samples::{
    DrumSampleAction, DrumSampleReceipt, DrumSampleSnapshot, KitEntry as DrumKitEntry, PadSource,
};
pub use instrument_host::{
    recorded_piano_allowed, synthesized_pianos_only, Choice, AVAILABLE as AVAILABLE_INSTRUMENTS,
    FALLBACK, RECORDED_PIANO_IDS,
};
pub use library_host::{LibraryOutcome, PutError};
pub use loop_host::{
    EditRefusal, LoopLoadGuard, LoopLoadReceipt, LoopSnapshot, NoteActionResult, NEW_TRACK_INSTRUMENT,
};
pub use midi_host::{Forget, MidiPlayer};
pub use midi_output::{MidiOutEvent, DRUM_CHANNEL};
pub use note_dsp::piano::Key as PianoKey;
pub use piano_host::PianoSnapshot;

pub const LIVE_TRACE_ROWS: usize = 4096;
/// Teardown stage limits (see `lifecycle.rs` for the shutdown order): a
/// recording take finishes within this, inside [`Host::stop`].
pub const FINISH_TAKES_SECONDS: f64 = 1.5;
/// The piano lets go of its sample workers within this after the device
/// drops.
pub const PIANO_RELEASE_SECONDS: f64 = 2.0;
// Match the original engine: long releases must not accumulate unbounded tails.
// A chord of more than this keeps as many tails as it had keys (`tail_room`).
const MAX_RELEASING: usize = 32;
/// Voices kept free of held notes and release tails for what lands on top of
/// them: every one of the drum kit's twelve pads ringing, and the chords'
/// bass.
const SPARE_VOICES: usize = 16;
/// The most notes the player and the song hold together (and, with their
/// release tails, the most voices they take): all the renderer's but the
/// spare ones. A note past it takes the place of one that fades quickly
/// (the note bus picks it: a doubled backing note first, never a key the
/// player holds while the song has one to give).
pub const HELD_VOICES: usize = VOICES - SPARE_VOICES;
use note_audio_control::{session::Session as VoiceSession, timers::Timers, Voice as LogicalVoice};
pub use note_core::music_settings::Organ as OrganSettings;
use note_core::{demo, expression, note_bus as bus, pitch, transport};

fn wheel_pitch(raw: u16) -> f64 {
    note_core::midi_input::bend_semitones(f64::from(raw & 127), f64::from(raw >> 7))
}
pub use note_dsp::instrument::Instrument;
use note_dsp::{live_timing::VoiceToken, voice_control as voice, GlassParams, RenderCommand};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    sync::{
        atomic::Ordering,
        mpsc::{SyncSender, TrySendError},
    },
};

type Result<T> = std::result::Result<T, String>;
/// Why the host did not do something. A plain error is a fault.
#[derive(Debug)]
enum Stopped {
    /// It cannot be done now, or not to this song: the reason is said as a
    /// notice and the session goes on.
    Declined(String),
    /// The engine itself failed (the device, the renderer, a full internal
    /// queue): the session ends.
    Fault(String),
}
impl From<String> for Stopped {
    fn from(error: String) -> Self {
        Self::Fault(error)
    }
}
impl From<&str> for Stopped {
    fn from(error: &str) -> Self {
        Self::Fault(error.into())
    }
}

#[derive(Deserialize)]
pub struct InputScore {
    bpm: f64,
    meter: Option<f64>,
    #[serde(rename = "loopBeats")]
    loop_beats: Option<f64>,
    events: Vec<(f64, f64, f64, f64)>,
}
impl InputScore {
    pub fn into_score(self, max_seconds: f64) -> Result<demo::Score> {
        if !self.bpm.is_finite()
            || self.bpm <= 0.0
            || self.events.is_empty()
            || self.events.len() > 100_000
        {
            return Err("Score needs positive bpm and 1..100000 ordered events.".into());
        }
        let mut previous = 0.0;
        let mut events = Vec::with_capacity(self.events.len());
        // Decode and validate only. Sequencer remains the sole playback iterator.
        for (beat, on, midi, velocity) in self.events {
            if !beat.is_finite()
                || beat < previous
                || (on != 0.0 && on != 1.0)
                || !midi.is_finite()
                || midi.fract() != 0.0
                || !(0.0..=127.0).contains(&midi)
                || !velocity.is_finite()
                || !(0.0..=1.0).contains(&velocity)
            {
                return Err("Invalid score event: require sorted nonnegative beats, on 0/1, integer MIDI 0..127, velocity 0..1.".into());
            }
            previous = beat;
            events.push(demo::ScoreEvent {
                beat,
                on: on == 1.0,
                midi,
                velocity,
            });
        }
        let duration = previous * 60.0 / self.bpm + transport::TIMING[5];
        if !duration.is_finite() || duration + 2.0 > max_seconds {
            return Err("Score and cleanup tail exceed --max-seconds.".into());
        }
        Ok(demo::Score {
            bpm: self.bpm,
            meter: self.meter,
            loop_beats: self.loop_beats,
            events,
        })
    }
}
enum Pending {
    On {
        midi: f64,
        velocity: f64,
        voice: Option<u32>,
        owner: bus::Owner,
    },
    Off {
        midi: f64,
        at: Option<f64>,
        owner: bus::Owner,
    },
    /// A drum hit's moment (`drum_host`): its voice already sounds.
    Hit(drum_host::Strike),
    /// A drum hit's scene light goes out.
    HitLight {
        light: u32,
        pad: u8,
    },
    /// A note the chord performer planned (`chords_host`): its chord, and
    /// where a recording puts it.
    ChordOn {
        chord: u32,
        midi: u8,
        velocity: f64,
        voice: Option<u32>,
        record: f64,
    },
    ChordOff {
        chord: u32,
        midi: u8,
        record: f64,
    },
    /// A note of the bass under the chords (`bass_host`): its voice, built
    /// ahead, and that voice's start.
    BassOn {
        midi: u8,
        velocity: f64,
        voice: Option<(u32, f64)>,
        record: f64,
    },
    BassOff {
        at: f64,
        record: f64,
    },
}
#[derive(Clone, Copy)]
enum TimerKind {
    Tick(f64),
    LoopTick(f64),
    MetroTick(f64),
    Clean(u32),
}

/// Bounded ordinary-thread copies for the native visual consumer. These are
/// observed bus edges, not reconstructed snapshots or audio onset promises.
#[derive(Clone, Copy, Debug)]
pub struct VisualEvent {
    pub sequence: u64,
    pub audio_frame: u64,
    pub sample_rate: u32,
    /// Most recent control-owner wall sample (`Host::wall`), not a UI clock.
    pub control_seconds: f64,
    pub kind: VisualEventKind,
}
#[derive(Clone, Copy, Debug)]
pub enum VisualEventKind {
    /// An input event, and the handle of the keyboard it came from.
    Midi(note_core::midi_input::NativeEvent, u32),
    /// Presentation state was dropped; the following edges replay current ownership.
    Reset {
        dropped: u64,
    },
    VoiceOn {
        midi: f64,
        owner: bus::Owner,
        voice: u32,
        velocity: f64,
    },
    VoiceRefused {
        midi: f64,
        owner: bus::Owner,
    },
    VoiceOff {
        midi: f64,
        owner: bus::Owner,
        voice: u32,
        end: bus::VoiceEnd,
    },
    // These are the website scene destination's actual visual semantics.
    LightOn {
        light: u32,
        midi: f64,
        owner: bus::Owner,
        velocity: f64,
        x: f64,
        y: f64,
        positioned: bool,
    },
    LightOff {
        light: u32,
        midi: f64,
    },
    Move {
        midi: f64,
        x: f64,
        y: f64,
    },
    /// A drum hit sounding now (`drum_host`).
    Hit {
        pad: u8,
        velocity: f64,
        voice: u8,
        step: Option<u8>,
    },
    /// The chord sounding, the plate's lit keys and the voicing changed
    /// (`chords_host`): the Display names it, the plate lights.
    Chord(note_core::chords::Face),
}
#[derive(Clone, Copy)]
struct VisualLight {
    owner: bus::Owner,
    positioned: bool,
    midi: f64,
    velocity: f64,
    x: f64,
    y: f64,
}
struct VisualPublisher {
    sample_rate: u32,
    sender: SyncSender<VisualEvent>,
    published: u64,
    lights: BTreeMap<u32, VisualLight>,
    voices: BTreeMap<u32, VisualEventKind>,
    reset_pending: bool,
    dropped: u64,
    fault: Option<&'static str>,
    undelivered: Option<VisualEvent>,
}
impl VisualPublisher {
    fn send(&mut self, kind: VisualEventKind, audio_frame: u64, control_seconds: f64) -> bool {
        if self.fault.is_some() {
            return false;
        }
        let Some(sequence) = self.published.checked_add(1) else {
            self.fault = Some("Native visual event sequence exhausted.");
            return false;
        };
        let event = VisualEvent {
            sample_rate: self.sample_rate,
            sequence,
            audio_frame,
            control_seconds,
            kind,
        };
        match self.sender.try_send(event) {
            Ok(()) => {
                self.published = sequence;
                true
            }
            Err(TrySendError::Full(event) | TrySendError::Disconnected(event)) => {
                self.undelivered = Some(event);
                self.dropped = self.dropped.saturating_add(1);
                self.reset_pending = true;
                false
            }
        }
    }
    fn publish(&mut self, kind: VisualEventKind, audio_frame: u64, control_seconds: f64) {
        match kind {
            VisualEventKind::VoiceOn { voice, .. } => {
                self.voices.insert(voice, kind);
            }
            VisualEventKind::VoiceOff { voice, .. } => {
                self.voices.remove(&voice);
            }
            _ => {}
        }
        if self.reset_pending {
            self.flush(audio_frame, control_seconds);
        } else {
            self.send(kind, audio_frame, control_seconds);
        }
    }
    fn flush(&mut self, audio_frame: u64, control_seconds: f64) {
        if !self.reset_pending {
            return;
        }
        if !self.send(
            VisualEventKind::Reset {
                dropped: self.dropped,
            },
            audio_frame,
            control_seconds,
        ) {
            return;
        }
        self.reset_pending = false;
        // Replay is bounded by native voice/light capacity. It describes current
        // presentation ownership at this audio time, never a musical retrigger.
        let replay: Vec<_> = self
            .voices
            .values()
            .copied()
            .chain(
                self.lights
                    .iter()
                    .map(|(id, light)| VisualEventKind::LightOn {
                        light: *id,
                        midi: light.midi,
                        owner: light.owner,
                        velocity: light.velocity,
                        x: light.x,
                        y: light.y,
                        positioned: light.positioned,
                    }),
            )
            .collect();
        for kind in replay {
            if !self.send(kind, audio_frame, control_seconds) {
                break;
            }
        }
    }
}

/// The host's side of a logical voice operation (`Session::run`): the
/// fields an effect touches, borrowed apart from the voice session.
struct VoiceEffects<'a> {
    port: &'a mut Port,
    sent: &'a mut u64,
    rate: u32,
    wall: f64,
    timers: &'a mut Timers<TimerKind>,
    voice_timers: &'a mut BTreeMap<u32, Vec<u32>>,
    organ_keys: &'a mut note_dsp::organ_keys::Keys<VOICES>,
    piano: &'a mut Option<Box<piano_host::PianoHost>>,
    releasing: &'a mut VecDeque<u32>,
    interactive: bool,
    event_rows: &'a mut u64,
    events: &'a mut Vec<Value>,
}
impl note_audio_control::session::Effects for VoiceEffects<'_> {
    fn now(&mut self) -> f64 {
        self.port.shared.frame.load(Ordering::Acquire) as f64 / self.rate as f64
    }
    fn cancel_pending_samples(&mut self, id: u32) -> Result<()> {
        if let Some(piano) = self.piano.as_mut() {
            piano.cancel(id)?;
        }
        Ok(())
    }
    fn release_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<()> {
        self.organ_keys
            .release(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ release failed: {e:?}"))
    }
    fn stop_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<()> {
        self.organ_keys
            .stop(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ stop failed: {e:?}"))
    }
    fn rhodes_gain(&mut self, token: VoiceToken) -> Option<f32> {
        let value = self.port.shared.rhodes_output_value(token);
        *self.event_rows += 1;
        if !self.interactive || self.events.len() < LIVE_TRACE_ROWS {
            self.events.push(json!({"kind":"rhodes-gain-read","slot":token.slot,"generation":token.generation,"origin":if value.is_some(){"renderer"}else{"initial-value"},"value":value.unwrap_or(1.0)}));
        }
        value
    }
    fn send(&mut self, message: Message) -> Result<()> {
        self.port
            .commands
            .push(message)
            .map_err(|_| "Control queue full; no command was silently dropped.".to_owned())?;
        *self.sent += 1;
        Ok(())
    }
    fn start_timer(&mut self, id: u32, delay_ms: f64) -> Result<voice::TimerId> {
        let timer = self.timers
            .schedule(self.wall, delay_ms / 1000.0, TimerKind::Clean(id))
            .map_err(|e| e.to_string())?;
        self.voice_timers.entry(id).or_default().push(timer);
        Ok(voice::TimerId(timer))
    }
    fn clear_timer(&mut self, id: u32, timer: voice::TimerId) {
        self.timers.cancel(timer.0);
        if let Some(owned) = self.voice_timers.get_mut(&id) {
            owned.retain(|&t| t != timer.0);
        }
    }
    fn detach(&mut self, token: VoiceToken) {
        self.organ_keys.remove(token);
    }
    fn ended(&mut self, id: u32) {
        // A source-ended receipt or a shorter stop timer can finish the
        // voice before its release fallback. Neither timer outlives it.
        if let Some(owned) = self.voice_timers.remove(&id) {
            for timer in owned {
                self.timers.cancel(timer);
            }
        }
        self.releasing.retain(|voice| *voice != id);
    }
}

/// What became of one publication to the renderer. A command queue
/// that is momentarily full is [`Publish::Busy`]: nothing changed and what
/// was wanted stays wanted, so the next pump tries again. A refusal for
/// good is an `Err` with its reason, kept and said by its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Publish {
    Sent,
    Busy,
}
/// The host's own life: one value, so a reason exists only once it stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPhase {
    Running,
    /// Torn down by [`Host::stop`] for this reason ("window-close",
    /// "finished", "deadline-stop"…).
    Stopped { reason: &'static str },
}

/// The lead an immediate start keeps on the desktop: `TIMING[2]` (12 ms,
/// the time the control thread may be held up between reading the clock and
/// queueing the start) plus what the callback in use can still render
/// before it takes commands again. The renderer publishes its clock after
/// every 256-frame chunk but takes commands only at each chunk's start, so
/// a start timed from a clock read after a callback's first chunk can wait
/// `callback - BLOCK` frames: nothing at 128 and 256, 5.3 ms at 512 and
/// 16 ms at 1024 (48 kHz), more than the 12 ms alone. The margin is then
/// the full 12 ms at every Buffer step and rate.
pub fn start_lead(callback_frames: u32, rate: u32) -> f64 {
    let wait = (callback_frames as usize).saturating_sub(crate::render::BLOCK);
    transport::TIMING[2] + wait as f64 / f64::from(rate.max(1))
}
/// The longest the control thread was measured to be held up between
/// reading the clock and queueing a live start, with a margin
/// (docs/engine/PERFORMANCE.md, "What made Waves and key response faster").
pub const LIVE_HOLD_SECONDS: f64 = 0.002;
/// The lead a live key, pad hit or audition keeps once the device's
/// callback size is known: one whole callback (the clock can be read just
/// before a callback takes its commands, and the start queued just after),
/// plus what a callback past [`BLOCK`](crate::render::BLOCK) still renders
/// after it publishes its clock (as in [`start_lead`]), plus the measured
/// hold-up ([`LIVE_HOLD_SECONDS`]); never more than [`start_lead`]. With no
/// callback size yet (no device: an offline render, a test) it is
/// [`start_lead`]. Song notes built ahead keep [`start_lead`].
pub fn live_lead(callback_frames: u32, rate: u32) -> f64 {
    let lead = start_lead(callback_frames, rate);
    if callback_frames == 0 {
        return lead;
    }
    let wait = (callback_frames as usize).saturating_sub(crate::render::BLOCK);
    let rate = f64::from(rate.max(1));
    lead.min((callback_frames as usize + wait) as f64 / rate + LIVE_HOLD_SECONDS)
}
/// The session's control side. It travels by value as it is built and
/// handed on (into a bounce, a device session), so its larger parts (the
/// voice session, the Organ's keys, the sound fields, the racks, the Piano,
/// the audio tracks, the plan slots) live on the heap, boxed on this
/// control thread: each move then costs a few KiB of stack, not 47.
pub struct Host {
    pub port: Port,
    rate: u32,
    pub wall: f64,
    sequencer: demo::Sequencer,
    queue: transport::TransportQueue,
    bus: bus::NoteBus,
    player_release_revision: u64,
    wheels: [Option<note_core::loop_format::WheelPoint>; crate::render::TRACKS as usize],
    /// The mod wheel as it stands (0 at rest): it lifts the armed track's
    /// pad Y from the player's setting toward the top, and lets go at rest.
    live_mod: f64,
    /// The track and wheel step the held notes were last given.
    live_applied: (usize, u8),
    /// That track's pad Y as heard, while the wheel is up.
    live_pad: Option<(usize, f64)>,
    // Boxed: the host travels by value (bounce/stack_tests.rs).
    movement: Box<movement_host::Movement>,
    pending: BTreeMap<u32, Pending>,
    timers: Timers<TimerKind>,
    /// Cleanup timer IDs by logical voice, independent of renderer slot reuse.
    voice_timers: BTreeMap<u32, Vec<u32>>,
    voices: Box<VoiceSession<VOICES>>,
    releasing: VecDeque<u32>,
    /// The release tails allowed now: [`MAX_RELEASING`], or the most notes
    /// held since the tails last ran out, so letting go of a big chord does
    /// not cut it.
    tail_room: usize,
    /// [`HELD_VOICES`], except where a test compares with the website's.
    held_limit: usize,
    /// Mono (legato) voices sounding, per instrument and destination: the
    /// voice and how many of the bus's keys it plays (a legato note adds
    /// one; the voice releases when the last is let go).
    mono_voices: note_sound_core::MonoVoices<bus::Owner>,
    refused_voice_starts: u64,
    /// Release tails stopped early because more than MAX_RELEASING were
    /// sounding (each cut with the shared short fade).
    stopped_release_tails: u64,
    // The UI reads held notes in strike order, as the website held map does.
    lights: Vec<u64>,
    next_event: u32,
    sent: u64,
    acknowledged: u64,
    /// The sustain pedal as last sent to the renderer.
    sustain_sent: Option<bool>,
    /// The host's own life: running, or torn down (and why).
    phase: HostPhase,
    pub events: Vec<Value>,
    pub commands: Vec<Value>,
    pub capture: CaptureBuffer,
    interactive: bool,
    sound: SoundSettings,
    accompaniment_volume: f64,
    mixer: note_core::mixer::MixerState,
    mixer_meters: Option<crate::render::MeterFrame>,
    shared: Box<shared_host::SharedHost>,
    loudness: Box<loudness_host::LoudnessMeter>,
    meter_start: u64,
    instruments: instrument_host::InstrumentHost,
    organ: OrganSettings,
    organ_keys: Box<note_dsp::organ_keys::Keys<VOICES>>,
    looping: Option<loop_host::LoopHost>,
    click: click_host::ClickHost,
    settings_revision: u64,
    settings_restored_at: Option<u64>,
    /// The scene the page shows (song_mix_host.rs): kept with the open
    /// song's mix. Its revision moves with each change; `opened` with each
    /// song that opened with a scene of its own (the page then shows it).
    song_scene: Option<std::sync::Arc<Value>>,
    song_scene_revision: u64,
    song_scene_opened: u64,
    /// The player's changes to the mix so far (song_mix_host.rs).
    song_mix_edits: u64,
    event_rows: u64,
    command_rows: u64,
    expression: expression::Expression,
    visual: Option<VisualPublisher>,
    midi_out: Option<midi_output::Outbox>,
    piano: Option<Box<piano_host::PianoHost>>,
    custom: custom_host::CustomHost,
    library: library_host::LibraryHost,
    audio: Option<Box<audio_tracks::AudioTracks>>,
    pub(crate) audio_send: Option<Box<crate::audio_send::Control>>,
    /// Listen…'s excerpts and what plays (preview_host.rs).
    preview: Option<Box<crate::preview::PreviewControl>>,
    sound_fields: Box<sound::SoundHost>,
    /// The note the timeline's editor is auditioning (audition_host.rs).
    audition: Option<audition_host::Audition>,
    recall: Box<recall_host::Recall>,
    /// The drum machine's hits and pads (drum_host.rs).
    drums: Box<drum_host::DrumHost>,
    /// The room amounts the renderer has been sent, and the tracks playing
    /// in a room of their own (mixer_host.rs `sync_rooms`).
    rooms_sent: Box<[Option<(f64, f64)>; note_dsp::mixer::ROOM_SENDS]>,
    own_rooms: [bool; crate::render::TRACKS as usize],
    /// The Mixer strips' racks (rack_host.rs).
    racks: Box<rack_host::RackHost>,
    /// The chord performer every player note goes through (chords_host.rs).
    chords: Box<chords_host::ChordHost>,
    /// The bass under its chords (bass_host.rs).
    bass: Box<bass_host::BassHost>,
    residency: residency::Residency,
    /// The mixer as it was before each whole configuration sent
    /// (`MixerControl::Strips`), oldest first, until the renderer answers:
    /// a refused one is put back (mixer_host.rs).
    strips_sent: std::collections::VecDeque<note_core::mixer::MixerState>,
    /// A refused initial configuration waiting to go again as a glide
    /// because the command queue was full when it was refused
    /// (`Publish::Busy`; mixer_host.rs `resend_strips`).
    /// Boxed: the host travels by value (bounce/stack_tests.rs).
    strips_retry: Option<Box<StripsRetry>>,
}
type StripsRetry = (
    [note_dsp::strip::Parameters; crate::render::TRACKS as usize + 1],
    note_core::mixer::MixerState,
);

/// Source controls plus global room/monitor controls. Volume never scales voices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundSettings {
    pub attack: f64,
    pub release: f64,
    pub brightness: f64,
    pub volume: f64,
    pub reverb: f64,
}
impl Default for SoundSettings {
    fn default() -> Self {
        let p = note_core::app_settings::InstrumentDefaults::default();
        Self {
            attack: p.attack_ms / 1000.0,
            release: p.release_ms / 1000.0,
            brightness: p.brightness / 8500.0,
            volume: p.volume,
            reverb: p.reverb,
        }
    }
}
/// The few [`Snapshot`] fields the control thread compares on every turn,
/// read without cloning the rest (the mixer, the organ, the racks, the sound
/// fields): the full snapshot is built only when it is published.
#[derive(Clone, Debug)]
pub struct TurnView {
    pub state: demo::State,
    pub stopped: bool,
    pub lit_notes: Vec<f64>,
    pub choice: Choice,
    /// The looper's tempo, when it has a view ([`Snapshot::looper`]).
    pub tempo: Option<f64>,
}
/// A callback that has not come for this long has stopped: the heard time holds
/// there instead of running on.
const CLOCK_STALE_NS: u64 = 200_000_000;
/// The live output anchor, shared with whoever answers the page: it keeps
/// telling the time while the control thread is busy.
#[derive(Clone, Default)]
pub struct OutputClock {
    anchor: Option<std::sync::Arc<crate::audio_input::AnchorCell>>,
    monitor_latency: u64,
}
impl std::fmt::Debug for OutputClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutputClock")
    }
}
impl OutputClock {
    /// The renderer seconds being heard at `mono_ns`, by the same rule that
    /// places a recorded key (`loop_host::heard_at`). `None` without a device clock.
    pub fn heard(&self, mono_ns: u64) -> Option<f64> {
        let anchor = self.anchor.as_ref()?.read()?;
        let now = mono_ns.min(anchor.mono_ns.saturating_add(CLOCK_STALE_NS));
        loop_host::heard_at(anchor, now, self.monitor_latency)
    }
}
/// Owned ordinary-thread view; it contains no callback or renderer references.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub state: demo::State,
    pub stopped: bool,
    pub audio_time: f64,
    /// What the speakers are playing, asked whenever it is wanted.
    pub output_clock: OutputClock,
    pub sample_rate: u32,
    pub lit_notes: Vec<f64>,
    pub expression: expression::Value,
    pub held: usize,
    pub leases: usize,
    pub peak: f32,
    pub rms: f32,
    pub sound: SoundSettings,
    pub mixer: note_core::mixer::MixerState,
    pub mixer_meters: Option<crate::render::MeterFrame>,
    /// The shared channels' own, with the others.
    pub shared_meters: Vec<SharedMeter>,
    /// The Master strip's reading; with the meters, none otherwise.
    pub loudness: Option<LoudnessReading>,
    /// The built-in the player sounds through (the fallback while a custom
    /// definition is selected; see `choice`).
    pub instrument: Instrument,
    /// What the player plays: a built-in or a custom (library) id.
    pub choice: Choice,
    pub organ: OrganSettings,
    pub looper: Option<LoopSnapshot>,
    pub click: ClickSnapshot,
    pub settings_restored_at: Option<u64>,
    pub settings_revision: u64,
    pub preferences: note_core::music_settings::MusicSettings,
    /// The scene kept with the open song's mix (as the page reported it, or
    /// as the song opened with it), and how many songs opened with a scene
    /// of their own (song_mix_host.rs).
    pub song_scene: Option<std::sync::Arc<Value>>,
    pub song_scene_opened: u64,
    pub piano: PianoSnapshot,
    pub audio_tracks: Option<audio_tracks::AudioTracksSnapshot>,
    pub sound_fields: sound::SoundSnapshot,
    /// The drum machine's sampler: the pads' sources, imports, user kits.
    pub drum_samples: DrumSampleSnapshot,
    /// The Mixer strips' racks, the Add menu and the saved chains.
    pub racks: std::sync::Arc<note_core::rack::RackState>,
}
impl Host {
    pub fn new(port: Port, rate: u32, max_seconds: f64) -> Result<Self> {
        Self::with_mode(port, rate, Some(max_seconds), false, Instruments::new())
    }
    /// An interactive host with an empty custom instrument set.
    pub fn interactive(port: Port, rate: u32, record_seconds: Option<f64>) -> Result<Self> {
        Self::interactive_with_instruments(port, rate, record_seconds, Instruments::new())
    }
    /// An interactive host playing `instruments`, a set owned above this
    /// session: every definition in it is republished to this session's
    /// renderer at `rate` (its generations unchanged) before the host
    /// returns, and binds in the renderer's first blocks.
    pub fn interactive_with_instruments(
        port: Port,
        rate: u32,
        record_seconds: Option<f64>,
        instruments: Instruments,
    ) -> Result<Self> {
        Self::with_mode(port, rate, record_seconds, true, instruments)
    }
    fn with_mode(
        port: Port,
        rate: u32,
        record_seconds: Option<f64>,
        interactive: bool,
        instruments: Instruments,
    ) -> Result<Self> {
        if record_seconds.is_some_and(|n| !n.is_finite() || n <= 0.0) {
            return Err("Invalid native capture duration.".into());
        }
        let capture =
            CaptureBuffer::new(record_seconds.map(|n| (rate as f64 * n).ceil() as usize))?;
        let mut bus = bus::NoteBus::for_playback(HELD_VOICES);
        bus.subscribe(1);
        let mut host = Self {
            port,
            rate,
            wall: 0.0,
            sequencer: demo::Sequencer::new(false, transport::TIMING[0], transport::TIMING[1]),
            queue: transport::TransportQueue::default(),
            bus,
            player_release_revision: 0,
            wheels: [None; crate::render::TRACKS as usize],
            live_mod: 0.0,
            live_applied: (0, 0),
            live_pad: None,
            movement: Default::default(),
            pending: BTreeMap::new(),
            timers: Timers::default(),
            voice_timers: BTreeMap::new(),
            voices: Box::new(VoiceSession::new().map_err(|e| e.to_string())?),
            releasing: VecDeque::with_capacity(HELD_VOICES + 1),
            tail_room: MAX_RELEASING,
            held_limit: HELD_VOICES,
            mono_voices: note_sound_core::MonoVoices::new(),
            refused_voice_starts: 0,
            stopped_release_tails: 0,
            lights: Vec::new(),
            next_event: 0,
            sent: 0,
            acknowledged: 0,
            sustain_sent: None,
            phase: HostPhase::Running,
            events: Vec::new(),
            commands: Vec::new(),
            capture,
            interactive,
            sound: SoundSettings::default(),
            accompaniment_volume: note_core::app_settings::InstrumentDefaults::default()
                .accompaniment_volume,
            instruments: instrument_host::InstrumentHost::new(),
            mixer: note_core::mixer::MixerState::new(note_core::mixer::Shape::new(
                crate::render::TRACKS,
            )),
            mixer_meters: None,
            shared: Default::default(),
            loudness: Box::new(loudness_host::LoudnessMeter::new(rate)),
            meter_start: 0,
            organ: OrganSettings::default(),
            organ_keys: Box::default(),
            looping: interactive.then(loop_host::LoopHost::new),
            click: click_host::ClickHost::new(),
            settings_revision: 0,
            settings_restored_at: None,
            song_scene: None,
            song_scene_revision: 0,
            song_scene_opened: 0,
            song_mix_edits: 0,
            event_rows: 0,
            command_rows: 0,
            expression: expression::Expression::new(),
            visual: None,
            midi_out: None,
            piano: Some(Box::new(piano_host::PianoHost::new(rate))),
            custom: custom_host::CustomHost {
                set: instruments,
                ..Default::default()
            },
            library: Default::default(),
            audio: None,
            audio_send: None,
            sound_fields: Box::new(sound::SoundHost::new()),
            racks: Box::new(rack_host::RackHost::new()),
            chords: Box::default(),
            bass: Box::default(),
            residency: Default::default(),
            strips_sent: Default::default(),
            strips_retry: None,
            audition: None,
            preview: None,
            recall: Box::default(),
            drums: Default::default(),
            rooms_sent: Default::default(),
            own_rooms: Default::default(),
        };
        host.republish_instruments()?;
        if interactive {
            host.loop_command(note_core::looper::Command::NewSong)?;
        }
        Ok(host)
    }
    fn event(&mut self, row: Value) {
        self.event_rows += 1;
        if !self.interactive || self.events.len() < LIVE_TRACE_ROWS {
            self.events.push(row);
        }
    }
    fn command(&mut self, row: Value) {
        self.command_rows += 1;
        if !self.interactive || self.commands.len() < LIVE_TRACE_ROWS {
            self.commands.push(row);
        }
    }
    pub fn interactive_mode(&self) -> bool {
        self.interactive
    }
    /// The Sound panel's settings. A Reverb moved here is the armed
    /// track's, and no other's.
    pub fn set_sound(&mut self, settings: SoundSettings) -> Result<()> {
        let moved = settings.reverb != self.sound.reverb;
        if moved {
            self.settle_rooms();
        }
        self.apply_sound(settings)?;
        if moved && self.looping.is_some() && !self.stopped() {
            let armed = self.armed_track();
            if let Some(added) = self.mixer.strips().get(armed).map(|s| s.reverb_added) {
                if self.mixer.set_room(armed, Some(settings.reverb), added) {
                    self.sync_rooms()?;
                }
            }
        }
        Ok(())
    }
    /// The settings themselves, no track's room with them: a restore, a
    /// song opening with its own mix (both bring the tracks' amounts).
    fn apply_sound(&mut self, settings: SoundSettings) -> Result<()> {
        if !note_core::music_settings::Sound::from(settings).valid() {
            return Err("Invalid instrument sound settings.".into());
        }
        if self.sound != settings {
            if self.sound.volume != settings.volume || self.sound.reverb != settings.reverb {
                self.send_mixer(crate::render::MixerControl::Sound {
                    volume: settings.volume,
                    reverb: settings.reverb,
                })?;
            }
            self.sound = settings;
            self.settings_changed()?;
        }
        Ok(())
    }
    pub fn trace_stats(&self) -> Value {
        json!({"bounded":self.interactive,"limit":if self.interactive{Some(LIVE_TRACE_ROWS)}else{None},
            "eventRows":self.event_rows,"retainedEvents":self.events.len(),"commandRows":self.command_rows,"retainedCommands":self.commands.len()})
    }
    /// Stop only score playback; player ownership and the device remain live.
    pub fn stop_playback(&mut self) -> Result<()> {
        if !self.interactive {
            return Err("Nonterminal playback Stop requires an interactive host.".into());
        }
        if self.stopped() {
            return Ok(());
        }
        self.sequence(demo::Command::Stop { finished: false })?;
        self.click_command(note_core::click_controller::Command::Stop)?;
        Ok(())
    }
    /// The output's device is gone: held keys let go and the song pauses
    /// where it is, ending a pass that records; its notes and its audio take
    /// are kept.
    pub fn output_lost(&mut self) -> Result<()> {
        self.release_player()?;
        self.loop_command(note_core::looper::Command::Stop(String::new()))?;
        self.stop_playback()?;
        self.click_command(note_core::click_controller::Command::Stop)?;
        Ok(())
    }
    /// Attach once, before any voice is constructed. The finite CLI has no
    /// publisher; a native window supplies its own bounded ordinary-thread lane.
    pub fn attach_visual_events(&mut self, sender: SyncSender<VisualEvent>) -> Result<()> {
        if self.visual.is_some() || self.voices.counts().allocated != 0 || self.stopped() {
            return Err("Visual events must attach once before the first native voice.".into());
        }
        self.visual = Some(VisualPublisher {
            sample_rate: self.rate,
            sender,
            published: 0,
            lights: BTreeMap::new(),
            voices: BTreeMap::new(),
            reset_pending: false,
            dropped: 0,
            fault: None,
            undelivered: None,
        });
        Ok(())
    }
    pub fn visual_failure(&self) -> Option<&'static str> {
        self.visual.as_ref().and_then(|visual| visual.fault)
    }
    fn copy_visual_event(&mut self, event: &bus::Event) {
        let Some(visual) = self.visual.as_mut() else {
            return;
        };
        let kind = match *event {
            bus::Event::VoiceOn {
                midi,
                owner,
                voice,
                velocity,
            } => VisualEventKind::VoiceOn {
                midi,
                owner,
                voice,
                velocity,
            },
            bus::Event::VoiceOff {
                midi,
                owner,
                voice,
                end,
            } => VisualEventKind::VoiceOff {
                midi,
                owner,
                voice,
                end,
            },
            bus::Event::LightOn {
                light,
                owner,
                positioned,
            } => {
                if let Some(value) = visual.lights.get_mut(&light) {
                    value.owner = owner;
                    value.positioned = positioned;
                }
                let Some(value) = visual.lights.get(&light).copied() else {
                    visual
                        .fault
                        .get_or_insert("Native visual light event has no resolved light.");
                    return;
                };
                VisualEventKind::LightOn {
                    light,
                    owner,
                    positioned,
                    midi: value.midi,
                    velocity: value.velocity,
                    x: value.x,
                    y: value.y,
                }
            }
            bus::Event::LightOff { light, midi } => {
                visual.lights.remove(&light);
                VisualEventKind::LightOff { light, midi }
            }
            bus::Event::Move { midi, x, y } => VisualEventKind::Move { midi, x, y },
            _ => return,
        };
        let audio_frame = self.port.shared.frame.load(Ordering::Acquire);
        visual.publish(kind, audio_frame, self.wall);
    }
    pub fn now(&self) -> f64 {
        self.port.shared.frame.load(Ordering::Acquire) as f64 / self.rate as f64
    }
    /// How far after [`Self::now`] an immediate start is timed: the
    /// callback in use ([`Shared::callback_frames`]) can still render that
    /// many frames less one chunk before it takes the start
    /// ([`start_lead`]).
    pub fn start_lead(&self) -> f64 {
        start_lead(
            self.port.shared.callback_frames.load(Ordering::Relaxed),
            self.rate,
        )
    }
    /// How far after [`Self::now`] a live key, pad hit or audition is
    /// timed ([`live_lead`]).
    pub fn live_lead(&self) -> f64 {
        live_lead(
            self.port.shared.callback_frames.load(Ordering::Relaxed),
            self.rate,
        )
    }
    /// Live gestures can use the position inside this output period. The
    /// transport, Link, prebuilt score and recording clock stay independent.
    fn live_start(&self) -> f64 {
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        let frames = self.port.shared.callback_frames.load(Ordering::Relaxed);
        let now = frame as f64 / f64::from(self.rate);
        let fallback = now + live_lead(frames, self.rate);
        let Some(anchor) = self.live_output_anchor() else { return fallback };
        live_timing::start(frame, frames, self.rate, anchor, crate::audio_input::mono_ns())
            .unwrap_or(fallback)
    }

    fn send(&mut self, message: Message) -> Result<()> {
        self.port
            .commands
            .push(message)
            .map_err(|_| "Control queue full; no command was silently dropped.".to_owned())?;
        self.sent += 1;
        Ok(())
    }
    fn timer(&mut self, delay: f64, kind: TimerKind) -> Result<u32> {
        match kind {
            TimerKind::Tick(interval)
            | TimerKind::LoopTick(interval)
            | TimerKind::MetroTick(interval) => self.timers.interval(self.wall, interval, kind),
            TimerKind::Clean(_) => self.timers.schedule(self.wall, delay, kind),
        }
        .map_err(|e| e.to_string())
    }
    fn voice_capacity_available(&self) -> bool {
        self.voices.active_leases() < VOICES
    }
    /// When a voice built ahead for a note at `when` starts: at `when`, but
    /// never sooner than the lead every immediate start keeps (the renderer
    /// may already be a callback past `now` when the start arrives; a
    /// start in its past plays late and is counted). A note scheduled within
    /// the lead (a loop's first pass after Finish) sounds a few
    /// milliseconds late instead. The lead is [`Self::start_lead`].
    fn prebuilt_start(&self, when: f64) -> f64 {
        when.max(self.now() + self.start_lead())
    }
    fn build_voice_for(
        &mut self,
        midi: f64,
        velocity: f64,
        at: f64,
        owner: bus::Owner,
    ) -> Result<u32> {
        let choice = self.instrument_for(owner)?;
        let volume = if owner == bus::Owner::Demo {
            self.accompaniment_volume
        } else {
            1.0
        };
        self.build_voice_with(choice, midi, velocity, at, owner, volume)
    }
    /// Build a voice of `choice` for `owner` at per-note `volume`.
    fn build_voice_with(
        &mut self,
        choice: Choice,
        midi: f64,
        velocity: f64,
        at: f64,
        owner: bus::Owner,
        volume: f64,
    ) -> Result<u32> {
        if let CustomNote::Playable(custom) | CustomNote::Previous(custom) =
            self.custom_note(&choice)
        {
            return self.build_custom_voice(custom, midi, velocity, at, owner);
        }
        // A custom id that is not installed plays the fallback built-in.
        let instrument = choice.builtin().unwrap_or(FALLBACK);
        let sound = self.sound_for_choice(&choice);
        let params = GlassParams {
            midi,
            velocity,
            start_time: at,
            release: sound.release,
            brightness: sound.brightness,
            volume,
            attack: sound.attack,
        };
        let reservation = self.voices.reserve().map_err(|e| e.to_string())?;
        let id = reservation.id();
        let token = reservation.token();
        let route = self.voice_destination(owner);
        let family = note_audio_render::instruments()?.get(instrument).family();
        // First-key percussion is decided from the destination key ledger.
        let destination = (family == note_instrument::Family::Tonewheel).then_some(route);
        let setup = (|| {
            let options = if let Some(destination) = destination {
                let percussion = self
                    .organ_keys
                    .insert(token, destination as u32, at, self.now())
                    .map_err(|e| format!("Organ key reservation failed: {e:?}"))?;
                self.organ_options(percussion)?
            } else {
                Default::default()
            };
            LogicalVoice::prepare(self.rate, token, instrument, params, route, options)
                .map_err(|e| e.to_string())
        })();
        let (logical, construction) = match setup {
            Ok(value) => value,
            Err(error) => {
                self.organ_keys.remove(token);
                self.voices.abort_unsubmitted(reservation);
                return Err(error);
            }
        };
        if let Err(error) = self.send(construction) {
            self.voices.abort_unsubmitted(reservation);
            self.organ_keys.remove(token);
            return Err(error);
        }
        let prepared_mask = logical.prepared_mask();
        self.voices
            .commit(reservation, logical)
            .map_err(|e| e.to_string())?;
        self.voice_command(id, voice::Command::Initialize)?;
        if family == note_instrument::Family::Sampled {
            self.request_piano(id, params, instrument, prepared_mask)?;
        }
        Ok(id)
    }
    fn voice_command(&mut self, id: u32, command: voice::Command) -> Result<()> {
        let first_release = matches!(command, voice::Command::Release { .. })
            && self.voices.get(id).is_some_and(|v| !v.state().released);
        let mut effects = VoiceEffects {
            port: &mut self.port,
            sent: &mut self.sent,
            rate: self.rate,
            wall: self.wall,
            timers: &mut self.timers,
            voice_timers: &mut self.voice_timers,
            organ_keys: &mut self.organ_keys,
            piano: &mut self.piano,
            releasing: &mut self.releasing,
            interactive: self.interactive,
            event_rows: &mut self.event_rows,
            events: &mut self.events,
        };
        if !self.voices.run(id, command, &mut effects)? {
            return Ok(());
        }
        // The bass keeps its own few tails: the player's are never cut for it.
        if first_release
            && !self.bass.lets_go(id)
            && self.voices.get(id).is_some_and(|v| !v.state().ended)
        {
            self.releasing.push_back(id);
            self.trim_tails()?;
        }
        Ok(())
    }
    /// Test seam: hold as few notes as the website, which shares the policy
    /// but not the limit. Before any note.
    #[doc(hidden)]
    pub fn hold_at_most(&mut self, voices: usize) {
        self.held_limit = voices;
        self.bus = bus::NoteBus::for_playback(voices);
        self.bus.subscribe(1);
    }
    /// Stop the oldest release tails past what may ring: `tail_room`, and
    /// never more than the held notes leave of [`HELD_VOICES`].
    fn trim_tails(&mut self) -> Result<()> {
        let room = self
            .tail_room
            .min(HELD_VOICES.saturating_sub(self.bus.held_voices()));
        while self.releasing.len() > room {
            let tail = self.releasing.pop_front().unwrap();
            self.stopped_release_tails = self.stopped_release_tails.saturating_add(1);
            // Stop uses the shared short fade. Physical ownership remains
            // with the renderer until its ordinary retirement receipt.
            self.voice_command(tail, voice::Command::Stop)?;
        }
        Ok(())
    }
    fn bus_command(&mut self, command: bus::Command) -> Result<()> {
        let previously_faulted = self.visual_failure().is_some();
        let unprepared = match &command {
            bus::Command::On(note) if note.voice.is_none() => Some(*note),
            _ => None,
        };
        // The key a note-off lifts (a mono voice needs to know which).
        let lifted = match &command {
            bus::Command::Off { midi, .. } => Some(*midi),
            _ => None,
        };
        let pressed = matches!(command, bus::Command::On(_));
        if pressed && self.releasing.is_empty() && self.bus.held_voices() <= MAX_RELEASING {
            self.tail_room = MAX_RELEASING;
        }
        let mut operation = self.bus.begin(command);
        let mut reply = bus::Reply::None;
        while let Some(action) = self.bus.advance(&mut operation, reply) {
            reply = bus::Reply::None;
            match action {
                bus::Action::Ready => {
                    let mut ready = unprepared.is_none() || self.voice_capacity_available();
                    // A custom note that cannot sound (its new version is
                    // still binding, or no zone covers the key) is refused
                    // here, never failed later.
                    let refusal = match unprepared.filter(|_| ready) {
                        Some(note) => self.custom_note_refusal(&note)?,
                        None => None,
                    };
                    if refusal.is_some() {
                        ready = false;
                    }
                    if !ready {
                        self.refused_voice_starts = self.refused_voice_starts.saturating_add(1);
                        match refusal {
                            Some(reason) => self.event(json!({"kind":"custom-note-refused","midi":unprepared.map(|n|n.midi),"reason":reason,"audioTime":self.now(),"refused":self.refused_voice_starts})),
                            None => self.event(json!({"kind":"voice-capacity","audioTime":self.now(),"refused":self.refused_voice_starts})),
                        }
                        let note = unprepared.unwrap();
                        let frame = self.port.shared.frame.load(Ordering::Acquire);
                        if let Some(visual) = self.visual.as_mut() {
                            visual.publish(
                                VisualEventKind::VoiceRefused {
                                    midi: note.midi,
                                    owner: note.owner,
                                },
                                frame,
                                self.wall,
                            );
                        }
                    }
                    reply = bus::Reply::Ready(ready);
                }
                bus::Action::BuildVoice(note) => {
                    reply = bus::Reply::Voice(self.build_voice_for(
                        note.midi,
                        note.velocity,
                        self.live_start(),
                        note.owner,
                    )?)
                }
                bus::Action::ReleaseVoice(id) => {
                    // A mono voice plays the most recent of its keys still
                    // down: a key coming up that was sounding returns the
                    // voice to the one before (legato, sliding back); it
                    // releases with the last key, or on any other release.
                    if !self.mono_key_up(id, lifted)? {
                        self.voice_command(id, voice::Command::Release { at: None })?
                    }
                }
                bus::Action::Position(midi) => {
                    reply = bus::Reply::Position {
                        x: 0.5,
                        y: pitch::note_position_y(midi),
                    }
                }
                bus::Action::LightAdded {
                    id,
                    midi,
                    velocity,
                    x,
                    y,
                    ..
                } => {
                    if let Some(visual) = self.visual.as_mut() {
                        visual.lights.insert(
                            id,
                            VisualLight {
                                owner: bus::Owner::Player,
                                positioned: false,
                                midi,
                                velocity,
                                x,
                                y,
                            },
                        );
                    }
                    if !self.lights.contains(&midi.to_bits()) {
                        self.lights.push(midi.to_bits());
                    }
                }
                bus::Action::LightRemoved(midi) => {
                    self.lights.retain(|pitch| *pitch != midi.to_bits());
                }
                bus::Action::PositionChanged { midi, x, y } => {
                    if let Some(visual) = self.visual.as_mut() {
                        for light in visual
                            .lights
                            .values_mut()
                            .filter(|light| light.midi == midi)
                        {
                            light.x = x;
                            light.y = y;
                        }
                    }
                }
                bus::Action::BendVoice(id, semitones) => {
                    self.voice_command(id, voice::Command::PitchBend(semitones))?
                }
                bus::Action::VoiceAdded { .. } | bus::Action::VoiceRemoved { .. } => {}
                bus::Action::Call(_, _, event) => {
                    // Copy at the real destination call, after light resolution.
                    // A failed copy does not abandon a half-applied bus operation.
                    self.copy_visual_event(&event);
                    self.midi_out_note(&event);
                    match event {
                        // Match the website's looper subscription: capture the
                        // player's Press/Release intents, never loop playback.
                        bus::Event::Press(note) if note.owner == bus::Owner::Player => {
                            self.capture_loop(true, note.midi, note.velocity)?;
                        }
                        bus::Event::Release {
                            midi,
                            owner: bus::Owner::Player,
                        } => {
                            self.capture_loop(false, midi, 0.0)?;
                        }
                        bus::Event::VoiceOn {
                            owner,
                            midi,
                            velocity,
                            voice,
                            ..
                        } => {
                            if let bus::Owner::Loop(Some(track)) = owner {
                                if let Some(p) = self.wheels.get(track as usize).copied().flatten() {
                                    if p.bend != 8192 {
                                        self.voice_command(voice, voice::Command::PitchBend(wheel_pitch(p.bend)))?;
                                    }
                                }
                            }
                            self.expression.press(f64::from(voice), velocity);
                            self.event(json!({"kind":"voice-on", "midi":midi,"velocity":velocity,"voice":voice,"audioTime":self.now()}));
                        }
                        bus::Event::VoiceOff { midi, voice, .. } => {
                            self.expression.release(f64::from(voice));
                            self.event(json!({"kind":"voice-off", "midi":midi,"voice":voice,"audioTime":self.now()}));
                        }
                        _ => {}
                    }
                }
                _ => return Err("Unexpected bus effect in the native audio host.".into()),
            }
        }
        if pressed {
            self.tail_room = self.tail_room.max(self.bus.held_voices());
            self.trim_tails()?;
        }
        // First delivery failure reaches the existing caller's terminal device
        // path promptly. Later cleanup commands finish without rethrowing it;
        // they are not claimed as delivered visual events.
        if !previously_faulted {
            if let Some(error) = self.visual_failure() {
                return Err(error.into());
            }
        }
        Ok(())
    }
    fn due(&mut self, now: f64) -> Result<()> {
        while let Some(id) = self.queue.pop_due(now) {
            match self
                .pending
                .remove(&id)
                .ok_or("Missing transport callback.")?
            {
                Pending::On {
                    midi,
                    velocity,
                    voice,
                    owner,
                } => self.bus_command(bus::Command::On(bus::Note {
                    midi,
                    velocity,
                    voice,
                    owner,
                    x: None,
                    y: None,
                }))?,
                Pending::Off { midi, at, owner } => {
                    self.bus_command(bus::Command::Off { midi, at, owner })?
                }
                Pending::Hit(strike) => self.drum_due(strike)?,
                Pending::HitLight { light, pad } => self.drum_light_off(light, pad),
                Pending::ChordOn {
                    chord,
                    midi,
                    velocity,
                    voice,
                    record,
                } => self.chord_note_on(chord, midi, velocity, voice, Some(record))?,
                Pending::ChordOff {
                    chord,
                    midi,
                    record,
                } => self.chord_note_off(chord, midi, Some(record))?,
                Pending::BassOn {
                    midi,
                    velocity,
                    voice,
                    record,
                } => self.bass_on(midi, velocity, voice, record)?,
                Pending::BassOff { at, record } => self.bass_off(at, record)?,
            }
        }
        Ok(())
    }
    fn cancel(&mut self, now: f64) -> Result<()> {
        self.cancel_source(now, transport::Owner::from("demo"))
    }
    fn cancel_source(&mut self, now: f64, owner: transport::Owner) -> Result<()> {
        self.due(now)?;
        let token = self.queue.begin_cancel(owner);
        while let Some(id) = self.queue.next_cancelled(token) {
            match self.pending.remove(&id) {
                Some(Pending::On {
                    voice: Some(id), ..
                })
                | Some(Pending::ChordOn {
                    voice: Some(id), ..
                })
                | Some(Pending::BassOn {
                    voice: Some((id, _)),
                    ..
                }) => self.voice_command(id, voice::Command::Stop)?,
                Some(Pending::Hit(drum_host::Strike {
                    built: Some(id), ..
                })) => {
                    self.drum_withdrawn(id);
                    self.voice_command(id, voice::Command::Stop)?
                }
                // A withdrawn light was never lit.
                _ => {}
            }
        }
        Ok(())
    }
    fn schedule(&mut self, when: Option<f64>, note: Pending) -> Result<()> {
        let owner = match &note {
            Pending::On { owner, .. } | Pending::Off { owner, .. } => transport::note_owner(*owner),
            Pending::ChordOn { chord, .. } | Pending::ChordOff { chord, .. } => chords_host::owner(*chord),
            Pending::Hit(_) => transport::Owner::from(drum_host::PATTERN),
            Pending::HitLight { .. } => transport::Owner::from(drum_host::LIGHTS),
            Pending::BassOn { .. } | Pending::BassOff { .. } => transport::note_owner(bus::Owner::Bass),
        };
        self.schedule_owned(when, note, owner)
    }
    /// Queue `note` for `when` under transport owner `owner`.
    fn schedule_owned(
        &mut self,
        when: Option<f64>,
        note: Pending,
        owner: transport::Owner,
    ) -> Result<()> {
        self.next_event = self
            .next_event
            .checked_add(1)
            .ok_or("Native transport IDs exhausted.")?;
        self.pending.insert(self.next_event, note);
        self.queue.add(self.next_event, when.unwrap_or(0.0), owner);
        self.due(self.now())
    }
    fn sequence(&mut self, command: demo::Command) -> Result<()> {
        let mut operation = self.sequencer.begin(command);
        let mut reply = demo::Reply::None;
        while let Some(action) = self.sequencer.advance(&mut operation, reply) {
            reply = demo::Reply::None;
            match action {
                demo::Action::ReadClock => reply = demo::Reply::Clock(self.now()),
                demo::Action::ClearTimer(id) => {
                    self.timers.cancel(id);
                }
                demo::Action::StartTimer { interval_ms } => {
                    reply = demo::Reply::Timer(Some(
                        self.timer(interval_ms / 1000.0, TimerKind::Tick(interval_ms / 1000.0))?,
                    ))
                }
                demo::Action::NoteOn {
                    midi,
                    velocity,
                    when,
                } => {
                    self.event(json!({"kind":"note-on","midi":midi,"velocity":velocity,"when":when,"audioTime":self.now()}));
                    let velocity = pitch::note_velocity(6, velocity);
                    let voice = if transport::should_prebuild(self.now(), when)
                        && self.voice_capacity_available()
                    {
                        let at = self.prebuilt_start(when.unwrap());
                        Some(self.build_voice_for(midi, velocity, at, bus::Owner::Demo)?)
                    } else {
                        None
                    };
                    self.schedule(
                        when,
                        Pending::On {
                            midi,
                            velocity,
                            voice,
                            owner: bus::Owner::Demo,
                        },
                    )?;
                }
                demo::Action::NoteOff { midi, when } => {
                    self.event(
                        json!({"kind":"note-off","midi":midi,"when":when,"audioTime":self.now()}),
                    );
                    self.schedule(
                        when,
                        Pending::Off {
                            midi,
                            at: when,
                            owner: bus::Owner::Demo,
                        },
                    )?;
                }
                demo::Action::Cancel(now) => self.cancel(now)?,
                demo::Action::Publish(publication) => {
                    self.event(json!({"kind":"state","state":format!("{:?}",publication.state),"audioTime":self.now()}));
                }
                demo::Action::Fail(error) => return Err(format!("Sequencer error: {error:?}")),
            }
        }
        Ok(())
    }
    pub fn start(&mut self, score: demo::Score) -> Result<()> {
        self.flush_instrument_follow()?;
        if let Some(error) = self.visual_failure() {
            return Err(error.into());
        }
        if self.stopped()
            || (!self.interactive && self.sequencer.state() != demo::State::Idle)
            || (self.interactive
                && matches!(
                    self.sequencer.state(),
                    demo::State::Playing | demo::State::Loading
                ))
        {
            return Err("This finite session has already started or stopped.".into());
        }
        self.sequence(demo::Command::Stop { finished: false })?;
        self.sequence(demo::Command::Load)?;
        self.sequence(demo::Command::Prepared(Rc::new(score)))
    }
    pub fn collect(&mut self) -> Result<()> {
        self.collect_clicks()?;
        self.port.collect_retired_plans();
        while let Ok(ack) = self.port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    slot,
                    generation,
                    status,
                    frame,
                } => self.plan_acknowledged(slot, generation, status, frame),
                Ack::Mixer {
                    control,
                    frame,
                    status,
                } => {
                    self.acknowledged += 1;
                    let intent = match control {
                        crate::render::MixerControl::Strips { values, initial } => {
                            json!({"kind":"mixer-control","operation":"strips","initial":initial,"values":values.map(|s|[s.gain,s.pan,s.eq[0],s.eq[1],s.eq[2]])})
                        }
                        crate::render::MixerControl::Sound { volume, reverb } => {
                            json!({"kind":"mixer-control","operation":"sound","volume":volume,"reverb":reverb})
                        }
                        crate::render::MixerControl::Warm(instrument) => {
                            json!({"kind":"mixer-control","operation":"warm","instrument":instrument.id()})
                        }
                        crate::render::MixerControl::Strip {
                            strip,
                            field,
                            value,
                        } => {
                            json!({"kind":"mixer-control","operation":"strip","strip":strip,"field":field as u32,"value":value})
                        }
                        crate::render::MixerControl::Input { track } => {
                            json!({"kind":"mixer-control","operation":"input","track":track})
                        }
                        crate::render::MixerControl::InputChain { track } => {
                            json!({"kind":"mixer-control","operation":"input-chain","track":track})
                        }
                        crate::render::MixerControl::Chain {
                            slot,
                            generation,
                            set,
                        } => {
                            json!({"kind":"mixer-control","operation":"chain","slot":slot,"generation":generation,"changes":set.len()})
                        }
                        crate::render::MixerControl::EnvironmentParams { layout, set } => {
                            json!({"kind":"mixer-control","operation":"environment-params","layout":layout,"changes":set.len()})
                        }
                        crate::render::MixerControl::TrackParams { track, layout, set } => {
                            json!({"kind":"mixer-control","operation":"track-params","track":track,"layout":layout,"changes":set.len()})
                        }
                        crate::render::MixerControl::VolumeLanes(_) => {
                            json!({"kind":"mixer-control","operation":"volume-lanes"})
                        }
                        crate::render::MixerControl::Beat(grid) => {
                            json!({"kind":"mixer-control","operation":"beat","origin":grid.map(|g|g.origin),"period":grid.map(|g|g.period)})
                        }
                        crate::render::MixerControl::Environment => {
                            json!({"kind":"mixer-control","operation":"environment"})
                        }
                        crate::render::MixerControl::RackParams { place, layout, set } => {
                            json!({"kind":"mixer-control","operation":"rack-params","place":format!("{place:?}"),"layout":layout,"changes":set.len()})
                        }
                        crate::render::MixerControl::RackEnabled { place, layout, block, on } => {
                            json!({"kind":"mixer-control","operation":"rack-enabled","place":format!("{place:?}"),"layout":layout,"block":block,"on":on})
                        }
                        crate::render::MixerControl::Rack { place } => {
                            json!({"kind":"mixer-control","operation":"rack","place":format!("{place:?}")})
                        }
                        crate::render::MixerControl::Room { slot, plain, own } => {
                            json!({"kind":"mixer-control","operation":"room","slot":slot,"plain":plain,"own":own})
                        }
                        crate::render::MixerControl::BusFader { plan, gain, pan, cut } => {
                            if status == Applied::Stale {
                                self.drum_fader_stale();
                            }
                            json!({"kind":"mixer-control","operation":"bus-fader","plan":plan.map(|p|[p.0 as f64,p.1 as f64]),"gain":gain,"pan":pan,"cut":cut})
                        }
                    };
                    self.command(json!({"intent":intent,"appliedFrame":frame,"status":format!("{status:?}")}));
                    if let crate::render::MixerControl::Strips { values, initial } = control {
                        // A whole configuration refused leaves the mixer as it
                        // was: the host follows (mixer_host.rs), audio runs on.
                        self.strips_answered(values, initial, status == Applied::Rejected)?;
                    } else if status == Applied::Rejected {
                        return Err(
                            "Renderer rejected mixer configuration; see command trace.".into()
                        );
                    }
                }
                Ack::PianoSample {
                    token,
                    operation,
                    frame,
                    status,
                } => {
                    self.acknowledged += 1;
                    if operation == crate::render::SampleOperation::Install {
                        self.library_sample_acknowledged(token, status == Applied::Rejected);
                    }
                    self.command(json!({"intent":{"kind":"piano-resource","operation":format!("{operation:?}"),"resourceSlot":token.slot,"resourceGeneration":token.generation},"appliedFrame":frame,"status":format!("{status:?}")}));
                }
                Ack::Organ {
                    control,
                    frame,
                    status,
                } => {
                    self.acknowledged += 1;
                    self.command(json!({"intent":{"kind":"organ-control","speed":control.speed.map(|s|s as u32),"chorus":control.chorus.map(|c|c as u32),"requestedTime":control.requested_at},"appliedFrame":frame,"status":format!("{status:?}")}));
                    if status == Applied::Rejected {
                        return Err(
                            "Renderer rejected Organ configuration; see command trace.".into()
                        );
                    }
                }
                Ack::SourceEnded { token, frame } => {
                    let id = self.voices.id_for(token);
                    if let Some(id) = id {
                        self.event(json!({"kind":"source-ended","voice":id,"slot":token.slot,"generation":token.generation,"audioFrame":frame}));
                        self.voice_command(id, voice::Command::Clean)?;
                    }
                }
                Ack::Retired(token) => {
                    self.voices.retire(token);
                }
                Ack::Command {
                    message,
                    frame,
                    status,
                } => {
                    self.acknowledged += 1;
                    let intent = match message.control {
                        Control::Start {
                            params,
                            destination,
                        } => {
                            json!({"kind":"start","requestedTime":params.start_time,"midi":params.midi,
                            "velocity":params.velocity,"release":params.release,"brightness":params.brightness,"volume":params.volume,"attack":params.attack,"destination":destination})
                        }
                        Control::StartInstrument {
                            instrument,
                            params,
                            destination,
                        } => {
                            json!({"kind":"start","instrument":instrument.id(),"requestedTime":params.start_time,"midi":params.midi,"velocity":params.velocity,"release":params.release,"brightness":params.brightness,"volume":params.volume,"attack":params.attack,"destination":destination})
                        }
                        Control::StartCustom {
                            slot,
                            generation,
                            params,
                            pending,
                            destination,
                            ..
                        } => {
                            json!({"kind":"start-custom","slot":slot,"generation":generation,"pending":pending,"requestedTime":params.start_time,"midi":params.midi,"velocity":params.velocity,"release":params.release,"brightness":params.brightness,"volume":params.volume,"attack":params.attack,"destination":destination})
                        }
                        Control::StartPendingPiano {
                            instrument,
                            params,
                            destination,
                        } => {
                            json!({"kind":"pending-piano","instrument":instrument.id(),"requestedTime":params.start_time,"midi":params.midi,"velocity":params.velocity,"release":params.release,"brightness":params.brightness,"volume":params.volume,"destination":destination})
                        }
                        Control::AttachPiano {
                            bindings,
                            semitones,
                        } => {
                            json!({"kind":"attach-piano","bindings":bindings.0.map(|t|t.map(|t|[u32::from(t.slot),t.generation])),"pitchBend":semitones})
                        }
                        Control::StartOrgan {
                            params,
                            options,
                            destination,
                        } => {
                            json!({"kind":"start","instrument":"organ","requestedTime":params.start_time,"midi":params.midi,"velocity":params.velocity,"release":params.release,"brightness":params.brightness,"volume":params.volume,"attack":params.attack,"registration":options.registration as u32,"percussion":options.percussion,"destination":destination})
                        }
                        Control::Envelope(ending) => {
                            json!({"kind":"envelope","endKind":format!("{:?}",ending.kind),
                            "requestedTime":ending.requested_at,"at":ending.at,"held":ending.held,"duration":ending.duration})
                        }
                        Control::Render(RenderCommand::ExponentialEnvelope {
                            at,
                            held,
                            duration,
                        }) => {
                            json!({"kind":"exponential-envelope","at":at,"held":held,"duration":duration})
                        }
                        Control::Render(RenderCommand::Volume {
                            value,
                            requested_at,
                            tau,
                        }) => {
                            json!({"kind":"volume","value":value,"requestedTime":requested_at,"tau":tau})
                        }
                        Control::Render(RenderCommand::StopMode { mode, at }) => {
                            json!({"kind":"stop-mode","mode":mode,"at":at})
                        }
                        Control::Render(RenderCommand::CleanMode { mode }) => {
                            json!({"kind":"clean-mode","mode":mode})
                        }
                        Control::Render(RenderCommand::Disconnect) => json!({"kind":"disconnect"}),
                        Control::Render(RenderCommand::Detune {
                            mode,
                            cents,
                            requested_at,
                            tau,
                        }) => {
                            json!({"kind":"detune","mode":mode,"cents":cents,"requestedTime":requested_at,"tau":tau})
                        }
                        Control::Render(_) => {
                            return Err("Unexpected render effect acknowledgment.".into())
                        }
                    };
                    self.command(json!({"intent":intent,"appliedFrame":frame,
                        "slot":message.token.slot,"generation":message.token.generation,"status":format!("{status:?}")}));
                    if status == Applied::Rejected {
                        return Err("Renderer rejected a command; see command trace.".into());
                    }
                }
            }
        }
        let playing = self
            .looping
            .as_ref()
            .is_some_and(|l| l.core().playing_beat_at(self.now(), l.tempo).is_some());
        self.loudness.follow(playing);
        while let Ok(pcm) = self.port.capture.pop() {
            self.loudness.push(&pcm.left[..pcm.len], &pcm.right[..pcm.len]);
            self.capture.push(&pcm)?;
            if let Some(send) = &mut self.audio_send {
                send.push(&pcm);
            }
            if self.port.shared.meters_requested.load(Ordering::Acquire) {
                if let Some(meters) = pcm.meters.filter(|m| m.frame > self.meter_start) {
                    self.mixer_meters = Some(meters);
                }
            }
        }
        self.collect_piano()?;
        self.flush_library_retirements();
        Ok(())
    }
    fn record_wheel(&self, before: u16, bend: u16, pad: Option<(u8, u8)>) {
        if let Some(l) = &self.looping {
            l.core().capture_wheel(self.strike_at().unwrap_or_else(|| self.now()), l.tempo, before, bend, pad);
        }
    }
    fn sync_wheels(&mut self) -> Result<()> {
        let Some(l) = &self.looping else { return Ok(()) };
        let mut next = [None; crate::render::TRACKS as usize];
        l.core().wheels_at(self.now(), l.tempo, &mut next);
        for (track, point) in next.into_iter().enumerate() {
            let old = std::mem::replace(&mut self.wheels[track], point);
            let bend = point.map_or(8192, |p| p.bend);
            if old.map_or(8192, |p| p.bend) != bend {
                // The player and another track can be holding the same key.
                let owner = bus::Owner::Loop(Some(track as u32));
                for key in 0..128 {
                    if let Some(id) = self.bus.voice_at(f64::from(key), owner) {
                        self.voice_command(id, voice::Command::PitchBend(wheel_pitch(bend)))?;
                    }
                }
            }
            if old.and_then(|p| p.pad_y) != point.and_then(|p| p.pad_y) {
                self.refresh_wheel_pad(track)?;
            }
        }
        Ok(())
    }
    pub fn pump(&mut self, wall: f64) -> Result<()> {
        if !self.stopped() {
            if let Some(error) = self.visual_failure() {
                return Err(error.into());
            }
        }
        let now = self.now();
        if let Some(audio) = self.audio.as_mut() {
            audio.pump(now)?;
        }
        self.end_lost_take()?;
        self.follow_song_tempo(wall)?;
        self.follow_imports()?;
        self.run_waiting_command()?;
        self.preview_collect();
        self.expression.step(wall - self.wall);
        self.wall = wall;
        self.collect()?;
        // The wanted drum kit, until it installs (a failed install retries),
        // and the drums' strip on its bus once it is bound.
        if self.drums.kit.as_deref() != self.wanted_drum_kit() {
            self.sync_drum_kit()?;
        }
        self.resend_strips()?;
        self.sync_drum_fader()?;
        self.sync_rooms()?;
        self.sync_drum_samples()?;
        self.sync_residency()?;
        if self.interactive {
            self.sync_movement()?;
        }
        self.apply_live_mod()?;
        self.due(self.now())?;
        self.chords_tick()?;
        self.bass_tick()?;
        self.pump_recall()?;
        while let Some((_, kind)) = self.timers.pop_due(wall).map_err(|e| e.to_string())? {
            match kind {
                TimerKind::Tick(_) => self.sequence(demo::Command::Tick)?,
                TimerKind::LoopTick(_) => {
                    self.loop_command(note_core::looper::Command::Tick)?;
                }
                TimerKind::Clean(voice) => self.voice_command(voice, voice::Command::Clean)?,
                TimerKind::MetroTick(_) => self.metro_tick()?,
            }
        }
        if !self.interactive && !self.stopped() && self.sequencer.state() == demo::State::Finished {
            self.stop("finished")?;
        }
        self.flush_instrument_follow()?;
        self.refresh_click()?;
        if self.interactive {
            self.sync_wheels()?;
            self.sync_shared()?;
            // A lane that goes lets go of its effect before the effect is
            // set, and one that stays finds the effect that runs now.
            self.sync_volume_lanes()?;
            self.sync_racks()?;
            self.sync_volume_lanes()?;
            self.sync_sound()?;
            // The page's view of the racks, kept ready for snapshots.
            self.rack_state();
        }
        let audio_frame = self.port.shared.frame.load(Ordering::Acquire);
        if let Some(visual) = self.visual.as_mut() {
            visual.flush(audio_frame, self.wall);
        }
        Ok(())
    }
    /// Teardown: every step runs, whatever an earlier one returned, and the
    /// first error is returned after the last step. (An early return here
    /// once left the library and piano open, so the session waited out its
    /// whole drain deadline; a second `stop` is a no-op.)
    /// The host's phase.
    pub fn phase(&self) -> HostPhase {
        self.phase
    }
    /// The host has been torn down: it plays, records and changes nothing
    /// more. (The session's own answer to "is it closing" is its
    /// lifecycle's phase; the control thread stops the host once that has
    /// ended, so the two never disagree for longer than one turn.)
    pub fn stopped(&self) -> bool {
        matches!(self.phase, HostPhase::Stopped { .. })
    }
    /// Why it stopped ("running" while it runs).
    pub fn stop_reason(&self) -> &'static str {
        match self.phase {
            HostPhase::Running => "running",
            HostPhase::Stopped { reason } => reason,
        }
    }
    pub fn stop(&mut self, reason: &'static str) -> Result<()> {
        self.disable_audio_tap();
        self.set_metering(false);
        if self.stopped() {
            return Ok(());
        }
        // A drag's last move reaches the song before it closes.
        let sound_error = self.flush_sound_document().err();
        let loop_error = self.close_loop().err().or(sound_error);
        if let Some(audio) = self.audio.as_mut() {
            audio.finish_takes(std::time::Duration::from_secs_f64(FINISH_TAKES_SECONDS));
            audio.shutdown();
        }
        let click_error = self
            .click_command(note_core::click_controller::Command::Set(false))
            .err();
        self.instruments.core.dispose();
        self.instruments.follow_queued = false;
        self.phase = HostPhase::Stopped { reason };
        let mut first = loop_error.or(click_error);
        let mut keep = |result: Result<()>| {
            if let Err(error) = result {
                first.get_or_insert(error);
            }
        };
        keep(self.sequence(demo::Command::Shutdown));
        keep(self.cancel(self.now()));
        keep(self.silence_bass());
        keep(self.bus_command(bus::Command::ReleaseAll {
            keep_playback: false,
        }));
        self.bus.unsubscribe(1);
        // A manual stop fades every prebuilt or held voice, including released tails.
        // Natural completion keeps release tails already scheduled by the score.
        if reason != "finished" {
            for id in self.voices.ids().collect::<Vec<_>>() {
                keep(self.voice_command(id, voice::Command::Stop));
            }
        }
        self.close_library();
        self.close_drum_samples();
        keep(self.close_piano());
        first.map_or(Ok(()), Err)
    }
    fn prepare_live_audition(&mut self, velocity: f64) -> Result<()> {
        if velocity > 0. && !self.racks.audition && self.looping.as_ref()
            .and_then(|l| l.publication.as_ref())
            .is_some_and(|p| matches!(p.state, note_core::looper::Mode::Paused | note_core::looper::Mode::Empty))
        {
            self.racks.audition = true;
            self.sync_volume_lanes()?;
        }
        Ok(())
    }
    /// Existing computer-key entry retains its source-specific velocity policy.
    pub fn player_on(&mut self, midi: u8, velocity: f64) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        if midi > 127 || !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return Err("Invalid player note.".into());
        }
        self.player_on_normalized(midi, pitch::note_velocity(1, velocity))
    }
    /// A native input host has already used shared pitch normalization. Preserve
    /// its strike value; bus and Glass still own every voice and lead decision.
    pub fn player_on_normalized(&mut self, midi: u8, velocity: f64) -> Result<()> {
        self.flush_instrument_follow()?;
        if let Some(error) = self.visual_failure() {
            return Err(error.into());
        }
        if self.stopped() {
            return Ok(());
        }
        if midi > 127 || !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return Err("Invalid player note.".into());
        }
        // While chords play, the performer plays the key's chord instead.
        self.prepare_live_audition(velocity)?;
        if self.chord_press(midi, velocity)? {
            return Ok(());
        }
        self.bus_command(bus::Command::On(bus::Note {
            midi: f64::from(midi),
            velocity,
            owner: bus::Owner::Player,
            x: None,
            y: None,
            voice: None,
        }))
    }
    pub fn player_off(&mut self, midi: u8) -> Result<()> {
        if self.chord_release(midi)? {
            return Ok(());
        }
        self.bus_command(bus::Command::Off {
            midi: f64::from(midi),
            at: None,
            owner: bus::Owner::Player,
        })
    }
    /// Desktop inputs arrive normalized by the shared pitch policy. Musical
    /// ownership and all resulting visual edges remain in this native bus.
    pub fn positioned_on(
        &mut self,
        midi: u8,
        velocity: f64,
        x: Option<f64>,
        y: Option<f64>,
    ) -> Result<()> {
        if midi > 127
            || !velocity.is_finite()
            || !(0.0..=1.0).contains(&velocity)
            || x.is_some_and(|n| !n.is_finite())
            || y.is_some_and(|n| !n.is_finite())
        {
            return Err("Invalid desktop note.".into());
        }
        self.flush_instrument_follow()?;
        if self.stopped() {
            return Ok(());
        }
        self.prepare_live_audition(velocity)?;
        if self.chord_press(midi, velocity)? {
            return Ok(());
        }
        self.bus_command(bus::Command::On(bus::Note {
            midi: f64::from(midi),
            velocity,
            owner: bus::Owner::Player,
            x,
            y,
            voice: None,
        }))
    }
    pub fn player_drag(
        &mut self,
        midi: u8,
        x: f64,
        y: f64,
        bend: f64,
        expected_voice: u32,
    ) -> Result<()> {
        if midi > 127 || ![x, y, bend].iter().all(|n| n.is_finite()) {
            return Err("Invalid desktop drag.".into());
        }
        let voice = self.bus.voice_at(f64::from(midi), bus::Owner::Player);
        if voice != Some(expected_voice) {
            return Ok(());
        }
        self.bus_command(bus::Command::Drag {
            midi: f64::from(midi),
            x,
            y,
            voice,
            bend,
        })
    }
    pub fn player_bend(&mut self, semitones: f64) -> Result<()> {
        if !semitones.is_finite() || semitones.abs() > 48.0 {
            return Err("Invalid desktop bend.".into());
        }
        let midis = (0..=127)
            .map(f64::from)
            .filter(|midi| self.bus.voice_at(*midi, bus::Owner::Player).is_some())
            .collect();
        self.bus_command(bus::Command::Bend { midis, semitones })
    }
    pub fn release_player(&mut self) -> Result<()> {
        // Closing (and a MIDI reset) releases the player first: a pending
        // field move reaches the song document before it is saved.
        if let Err(error) = self.flush_sound_document() {
            self.sound_fields.set_notice(error);
        }
        self.player_release_revision = self
            .player_release_revision
            .checked_add(1)
            .ok_or("Player release revision exhausted.")?;
        // The editor's audition is the track's, not the player's: ReleaseAll
        // keeps playback owners, so it ends here explicitly.
        self.audition_off()?;
        self.stop_recall()?;
        self.chords_release_all()?;
        self.bus_command(bus::Command::ReleaseAll {
            keep_playback: true,
        })?;
        self.chords_released();
        Ok(())
    }
    /// [`Snapshot`]'s state, stopped, lit notes, choice and loop tempo,
    /// exactly as [`Self::snapshot`] reads them.
    pub fn turn_view(&self) -> TurnView {
        TurnView {
            state: self.sequencer.state(),
            stopped: self.stopped(),
            lit_notes: self
                .lights
                .iter()
                .map(|bits| f64::from_bits(*bits))
                .collect(),
            choice: self.selected_choice(),
            tempo: self
                .looping
                .as_ref()
                .and_then(|l| l.snapshot.as_ref())
                .map(|view| view.tempo),
        }
    }
    /// The already published loop. Autosave reads it every control turn,
    /// independently of the UI snapshot and instrument/effect descriptions.
    pub fn loop_snapshot(&self) -> Option<&LoopSnapshot> {
        self.looping.as_ref()?.snapshot.as_ref()
    }
    /// The knob movement the running pass holds (0: none), for its recovery
    /// copy.
    pub fn pass_movement(&self) -> usize {
        self.looping
            .as_ref()
            .map_or(0, |l| l.core().pass_movement())
    }
    /// The song as Stop would keep the running MIDI pass now
    /// ([`note_core::looper::Looper::pass_document`]), for its recovery copy.
    pub fn pass_document(&mut self) -> Option<note_core::looper::Document> {
        use note_core::click_controller::{Command, Outcome};
        let Ok(Outcome::Number(meter)) = self.click_command(Command::Meter) else {
            return None;
        };
        let state = self.looping.as_ref()?;
        state.core().pass_document(state.tempo, meter)
    }
    pub fn snapshot(&self) -> Snapshot {
        let peak = self.capture.recent_peak();
        Snapshot {
            sample_rate: self.rate,
            rms: self.capture.recent_mono_rms(),
            state: self.sequencer.state(),
            stopped: self.stopped(),
            audio_time: self.now(),
            output_clock: OutputClock {
                anchor: self.looping.as_ref().and_then(|l| l.anchor_cell()),
                monitor_latency: self.port.shared.monitor_latency.load(Ordering::Acquire),
            },
            lit_notes: self
                .lights
                .iter()
                .map(|bits| f64::from_bits(*bits))
                .collect(),
            expression: *self.expression.value(),
            held: self.bus.held_voices(),
            leases: self.voices.active_leases(),
            peak,
            sound: self.sound,
            mixer: self.mixer_view(),
            mixer_meters: self.mixer_meters,
            shared_meters: self.shared_meters(),
            loudness: self.mixer_meters.map(|_| self.loudness.reading()),
            instrument: self.instruments.builtin(),
            choice: self.selected_choice(),
            organ: self.organ.clone(),
            looper: self.looping.as_ref().and_then(|l| l.snapshot.clone()),
            click: self.click.snapshot(self.port.click.volume()),
            settings_restored_at: self.settings_restored_at,
            settings_revision: self.settings_revision,
            preferences: self.music_settings(),
            song_scene: self.song_scene.clone(),
            song_scene_opened: self.song_scene_opened,
            piano: self.piano_snapshot(),
            audio_tracks: self.audio_snapshot(),
            sound_fields: self.sound_snapshot(),
            drum_samples: self.drum_sample_snapshot(),
            racks: self.rack_state(),
        }
    }
    pub fn drained(&self) -> bool {
        self.drained_but_tails() && self.port.shared.mixer_tail_frames.load(Ordering::Acquire) == 0
    }
    /// Drained but for the mixer's tail: a sound chain's tail may ring
    /// longer than a close can wait (up to a minute), or never end (an
    /// always-on noise floor); a closing window cuts it then.
    pub fn drained_but_tails(&self) -> bool {
        self.stopped()
            && self.queue.is_empty()
            && self.pending.is_empty()
            && self.timers.is_empty()
            && self.bus.held_voices() == 0
            && self.voices.is_empty()
            && self.releasing.is_empty()
            && self.organ_keys.retained() == 0
            && self.lights.is_empty()
            && self.voices.active_leases() == 0
            && self.sent == self.acknowledged
            && self.port.shared.active.load(Ordering::Acquire) == 0
            && self.piano.as_ref().is_some_and(|p| p.drained())
            && self.port.commands.piano_sample_credits() == 0
            && self.click.drained()
            && self.port.shared.click_active.load(Ordering::Acquire) == 0
    }
    /// Fault cleanup only after stream destruction has dropped its renderer owner.
    /// This is explicitly reported as forced teardown, never a successful tail drain.
    pub fn after_device_drop(&mut self) -> Result<()> {
        if self.port.shared.alive.load(Ordering::Acquire) {
            return Err("Device retained its renderer after drop.".into());
        }
        if !self.drained() {
            self.piano_after_device_drop()?;
            self.voices.after_renderer_drop();
            self.releasing.clear();
            self.tail_room = MAX_RELEASING;
            self.click.after_device_drop();
            *self.organ_keys = Default::default();
            self.timers.clear();
            self.voice_timers.clear();
            self.pending.clear();
            self.lights.clear();
            self.queue = transport::TransportQueue::default();
            self.bus = bus::NoteBus::for_playback(self.held_limit);
            self.expression.clear();
            if let Some(visual) = self.visual.as_mut() {
                visual.lights.clear();
                visual.voices.clear();
                visual.reset_pending = false;
            }
        }
        Ok(())
    }
    pub fn cleanup(&self) -> Value {
        json!({"queued":self.queue.len(),"callbacks":self.pending.len(),"timers":self.timers.len(),
            "heldVoices":self.bus.held_voices(),"logicalVoices":self.voices.len(),"releasingVoices":self.releasing.len(),"organKeys":self.organ_keys.retained(),"lights":self.lights.len(),
            "leases":self.voices.active_leases(),"renderVoices":self.port.shared.active.load(Ordering::Acquire),
            "refusedVoiceStarts":self.refused_voice_starts,"stoppedReleaseTails":self.stopped_release_tails,
            "rendererAlive":self.port.shared.alive.load(Ordering::Acquire),"mixerTailFrames":self.port.shared.mixer_tail_frames.load(Ordering::Acquire),"allocatedVoices":self.voices.counts().allocated,
            "logicalEnded":self.voices.counts().logical_ended,"renderRetired":self.voices.counts().render_retired,"forcedLeaseTeardown":self.voices.counts().forced,
            "commandsSent":self.sent,"commandsAcknowledged":self.acknowledged,
            "metersRequested":self.port.shared.meters_requested.load(Ordering::Acquire),
            "click":self.click.cleanup(),
            "piano":self.piano_cleanup(),
            "visualEvents":self.visual.as_ref().map(|v|json!({"published":v.published,"dropped":v.dropped,"resetPending":v.reset_pending,"fault":v.fault,"resolvedLights":v.lights.len(),
                "undelivered":v.undelivered.map(|e|json!({"sequence":e.sequence,"audioFrame":e.audio_frame,"controlSeconds":e.control_seconds,"kind":format!("{:?}",e.kind)}))}))})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};

    fn run(renderer: &mut Renderer, host: &mut Host, blocks: usize) {
        let mut out = vec![0.0f32; BLOCK * 2];
        for _ in 0..blocks {
            renderer.output(&mut out[..], 2, false);
            let now = host.now();
            host.pump(now).unwrap();
        }
    }

    /// The notes held at once reach all the renderer's voices but the spare
    /// ones, a big chord keeps its tails when let go, and past the ceiling
    /// every new note still sounds while the player's held keys stay.
    #[test]
    fn many_notes_are_held_up_to_the_renderers_voices_and_the_players_stay() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        assert_eq!(HELD_VOICES, 80);
        // A chord of 64: all held (32 was the limit), and all its tails ring.
        for midi in 30..94 {
            host.player_on(midi, 0.7).unwrap();
        }
        run(&mut renderer, &mut host, 20);
        assert_eq!(host.bus.held_voices(), 64);
        for midi in 30..94 {
            host.player_off(midi).unwrap();
        }
        assert_eq!(host.releasing.len(), 64);
        assert_eq!(host.stopped_release_tails, 0);
        run(&mut renderer, &mut host, 2000);
        assert_eq!((host.releasing.len(), host.voices.active_leases()), (0, 0));
        // The player holds eight; the song piles far past the ceiling.
        for midi in 20..28 {
            host.player_on(midi, 0.7).unwrap();
        }
        assert_eq!(host.tail_room, MAX_RELEASING, "a small chord has the usual room");
        let song = bus::Owner::Loop(Some(0));
        for midi in 28..128 {
            host.bus_command(bus::Command::On(bus::Note {
                midi: f64::from(midi),
                velocity: 0.5,
                owner: song,
                x: None,
                y: None,
                voice: None,
            }))
            .unwrap();
            // About twenty notes a second: a replaced voice's fade keeps its
            // slot for a tenth of a second.
            run(&mut renderer, &mut host, 8);
            assert!(host.bus.held_voices() <= HELD_VOICES);
        }
        assert_eq!(host.bus.held_voices(), HELD_VOICES);
        assert!((20..28).all(|midi| host.bus.voice_at(f64::from(midi), bus::Owner::Player).is_some()));
        // A full house and a chord struck within one callback: each note
        // takes a held note's place, and none is refused.
        run(&mut renderer, &mut host, 40);
        assert_eq!(host.refused_voice_starts, 0);
        for midi in 130..146 {
            host.bus_command(bus::Command::On(bus::Note {
                midi: f64::from(midi - 20) + 0.5,
                velocity: 0.5,
                owner: bus::Owner::Player,
                x: None,
                y: None,
                voice: None,
            }))
            .unwrap();
        }
        assert_eq!(host.refused_voice_starts, 0);
        assert_eq!(host.bus.held_voices(), HELD_VOICES);
        assert!(host.voices.active_leases() <= VOICES);
        run(&mut renderer, &mut host, 40);
        assert!(host.voices.active_leases() <= HELD_VOICES + 1, "the replaced notes faded out");
    }

    /// At a 1024-frame buffer a start timed
    /// 12 ms after the clock read just after a callback's first chunk is
    /// taken after its frame (the callback renders 768 more frames before
    /// it takes commands). The lead adds what the callback in use can
    /// still render, at every Buffer step and rate.
    #[test]
    fn the_start_lead_covers_what_a_callback_renders_before_it_takes_a_start() {
        for rate in [44100, 48000, 88200, 96000, 176400, 192000] {
            for step in crate::device::BUFFER_STEPS {
                let frames = crate::device::buffer_frames_for(step, rate);
                let wait = frames.saturating_sub(BLOCK as u32) as f64 / f64::from(rate);
                let lead = start_lead(frames, rate);
                assert!(lead >= wait + transport::TIMING[2] - 1e-12, "{step} at {rate}");
                assert!(lead < wait + transport::TIMING[2] + 1e-9, "no more than that");
            }
        }
        assert_eq!(start_lead(128, 48000), transport::TIMING[2]);
        assert_eq!(start_lead(256, 48000), transport::TIMING[2]);
        // The worst case on a real renderer at 1024 frames: the clock read
        // after the first chunk of a callback, the start queued just after
        // that callback's last chunk took its commands, so it is taken at
        // the next callback's first frame.
        let late = |lead: f64| {
            let (mut renderer, mut port) = Renderer::new(48000).unwrap();
            let mut callback = vec![0.0f32; 1024 * 2];
            renderer.output(&mut callback[..], 2, false);
            let read = 1024 + BLOCK as u64;
            renderer.output(&mut callback[..], 2, false);
            port.commands
                .push(Message {
                    token: VoiceToken { slot: 1, generation: 1 },
                    control: Control::Start {
                        params: GlassParams {
                            start_time: read as f64 / 48000.0 + lead,
                            ..GlassParams::default()
                        },
                        destination: 0,
                    },
                })
                .unwrap();
            renderer.output(&mut callback[..], 2, false);
            port.shared.late_starts.load(Ordering::Acquire)
        };
        assert_eq!(late(transport::TIMING[2]), 1, "12 ms alone is late at 1024");
        assert_eq!(late(start_lead(1024, 48000)), 0, "the lead covers it");
        // A live key's lead: never more than the song notes' lead, the same
        // with no callback size (offline renders keep their 12 ms), and at
        // least a whole callback plus what a long callback renders after it
        // publishes its clock, plus the measured hold-up.
        for rate in [44100, 48000, 96000, 192000] {
            assert_eq!(live_lead(0, rate), start_lead(0, rate));
            for step in crate::device::BUFFER_STEPS {
                let frames = crate::device::buffer_frames_for(step, rate);
                let live = live_lead(frames, rate);
                assert!(live <= start_lead(frames, rate), "{step} at {rate}");
                let wait = frames.saturating_sub(BLOCK as u32);
                assert!(live >= f64::from(frames + wait) / f64::from(rate) + LIVE_HOLD_SECONDS - 1e-12
                    || live == start_lead(frames, rate), "{step} at {rate}");
            }
        }
        assert!((live_lead(128, 48000) - (128.0 / 48000.0 + LIVE_HOLD_SECONDS)).abs() < 1e-12);
        assert!((live_lead(256, 48000) - (256.0 / 48000.0 + LIVE_HOLD_SECONDS)).abs() < 1e-12);
        assert_eq!(late(live_lead(1024, 48000)), 0, "the live lead covers it too");
        // The race the live lead is sized for: the clock read just before a
        // callback takes its commands, the start queued just after.
        for frames in [128usize, 256] {
            let (mut renderer, mut port) = Renderer::new(48000).unwrap();
            let mut callback = vec![0.0f32; frames * 2];
            renderer.output(&mut callback[..], 2, false);
            let read = port.shared.frame.load(Ordering::Acquire);
            renderer.output(&mut callback[..], 2, false);
            port.commands
                .push(Message {
                    token: VoiceToken { slot: 1, generation: 1 },
                    control: Control::Start {
                        params: GlassParams {
                            start_time: read as f64 / 48000.0 + live_lead(frames as u32, 48000),
                            ..GlassParams::default()
                        },
                        destination: 0,
                    },
                })
                .unwrap();
            renderer.output(&mut callback[..], 2, false);
            assert_eq!(port.shared.late_starts.load(Ordering::Acquire), 0, "{frames}");
        }
        // The host reads the callback in use from what the device's
        // callback publishes; an offline render publishes none (its host
        // reads the clock only between pulls) and keeps the 12 ms.
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let host = Host::new(port, 48000, 5.0).unwrap();
        assert_eq!(host.start_lead(), transport::TIMING[2]);
        host.port.shared.callback_frames.store(1024, Ordering::Relaxed);
        assert_eq!(host.start_lead(), start_lead(1024, 48000));
    }

    #[test]
    fn suite_per_note_volume_reaches_the_renderer_before_and_after_release() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let id = host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        host.voice_command(id, voice::Command::Volume(0.25))
            .unwrap();
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.collect().unwrap();
        host.voice_command(id, voice::Command::Release { at: None })
            .unwrap();
        host.voice_command(id, voice::Command::Volume(0.6)).unwrap();
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.collect().unwrap();
        let levels = host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "volume")
            .collect::<Vec<_>>();
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[0]["intent"]["value"], 0.25);
        assert_eq!(levels[1]["intent"]["value"], 0.6);
        assert!(levels.iter().all(|row| row["status"] == "Ok"));
        host.stop("volume-test").unwrap();
        host.pump(1.0).unwrap();
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.collect().unwrap();
        assert_eq!(host.voices.active_leases(), 0);
    }

    #[test]
    fn glass_settings_are_atomic_and_captured_per_voice() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.player_on(60, 0.7).unwrap();
        let settings = SoundSettings {
            attack: 0.016,
            release: 1.4,
            brightness: 0.5,
            volume: 0.4,
            reverb: 0.35,
        };
        host.set_sound(settings).unwrap();
        host.player_on(64, 0.7).unwrap();
        for invalid in [
            SoundSettings {
                release: f64::NAN,
                ..settings
            },
            SoundSettings {
                brightness: 2.0,
                ..settings
            },
            SoundSettings {
                volume: -0.1,
                ..settings
            },
        ] {
            assert!(host.set_sound(invalid).is_err());
            assert_eq!(host.snapshot().sound, settings);
        }
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let starts: Vec<_> = host
            .commands
            .iter()
            .filter(|v| v["intent"]["kind"] == "start")
            .collect();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0]["intent"]["release"], 0.7);
        assert_eq!(starts[0]["intent"]["brightness"], 1.0);
        assert_eq!(starts[0]["intent"]["volume"], 1.0);
        assert_eq!(starts[1]["intent"]["release"], 1.4);
        assert_eq!(starts[1]["intent"]["brightness"], 0.5);
        assert_eq!(starts[1]["intent"]["volume"], 1.0);
        assert_eq!(
            host.bus.held_voices(),
            2,
            "changing settings retains existing note owners"
        );
        host.stop("test-close").unwrap();
        for _ in 0..400 {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained());
    }

    fn score() -> demo::Score {
        serde_json::from_str::<InputScore>(r#"{"bpm":120,"events":[[0,1,60,0.7],[0.25,0,60,0]]}"#)
            .unwrap()
            .into_score(5.0)
            .unwrap()
    }
    #[test]
    fn finite_shared_score_drains_every_owner_and_captures_real_samples() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.start(score()).unwrap();
        let mut device = [0.0f32; BLOCK * 2];
        for block in 0..800 {
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            if host.drained() {
                break;
            }
            renderer.output(&mut device, 2, false);
        }
        assert!(host.drained(), "{}", host.cleanup());
        assert_eq!(host.stop_reason(), "finished");
        assert_eq!(host.voices.counts().allocated, 1);
        assert_eq!(host.voices.counts().logical_ended, 1);
        assert_eq!(host.voices.counts().render_retired, 1);
        assert!(host
            .capture
            .full_samples()
            .iter()
            .any(|frame| frame[0] != 0.0));
        assert_eq!(host.port.shared.device_nonzero.load(Ordering::Acquire), 0);
        drop(renderer);
        host.collect().unwrap();
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.counts().forced, 0);
        assert!(!host.port.shared.alive.load(Ordering::Acquire));
    }
    #[test]
    fn wall_clock_cleanup_does_not_release_a_lease_before_renderer_acknowledgment() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.start(score()).unwrap();
        // Prepared starts the shared 25 ms timer; it does not run a tick.
        // Deliver that first tick before suspending the renderer, so this test
        // actually owns the future voice whose cleanup it intends to exercise.
        host.pump(transport::TIMING[1] / 1000.0).unwrap();
        assert_eq!(host.voices.counts().allocated, 1);
        assert_eq!(host.voices.active_leases(), 1);
        host.stop("user-stop").unwrap();
        // Simulate a suspended audio clock while wall timers continue.
        host.pump(1.0).unwrap();
        assert_eq!(host.now(), 0.0);
        assert!(host.voices.is_empty());
        assert!(host.timers.is_empty());
        assert_eq!(host.voices.counts().logical_ended, 1);
        assert_eq!(host.voices.active_leases(), 1);
        assert!(!host.drained());
        renderer.output(&mut [0.0f32; BLOCK * 2], 2, false);
        host.collect().unwrap();
        assert!(host.drained(), "{}", host.cleanup());
        assert_eq!(host.voices.counts().render_retired, 1);
    }
    #[test]
    fn failed_device_drop_is_explicit_forced_cleanup_not_a_successful_drain() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.start(score()).unwrap();
        host.pump(transport::TIMING[1] / 1000.0).unwrap();
        assert_eq!(host.voices.counts().allocated, 1);
        assert_eq!(host.voices.active_leases(), 1);
        assert!(host.after_device_drop().is_err());
        host.port.shared.fail(crate::render::Fault::Device);
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.counts().forced, 1);
        assert_eq!(host.voices.active_leases(), 0);
        assert!(host.voices.is_empty());
        assert!(host.pending.is_empty());
        assert!(host.timers.is_empty());
        assert!(!host.drained());
    }
    #[test]
    fn native_player_uses_shared_lead_and_focus_release_preserves_score_playback() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        let mut score = score();
        score.events[1].beat = 2.0;
        host.start(score).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        for block in 0..50 {
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            renderer.output(&mut output, 2, false);
        }
        assert_eq!(host.bus.held_voices(), 1);
        let requested = host.now() + transport::TIMING[2];
        host.player_on(72, 0.72).unwrap();
        assert_eq!(host.bus.held_voices(), 2);
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let start = host
            .commands
            .iter()
            .find(|c| c["intent"]["kind"] == "start" && c["intent"]["midi"].as_f64() == Some(72.0))
            .expect("the native player start must be acknowledged");
        assert_eq!(start["intent"]["requestedTime"].as_f64(), Some(requested));
        host.release_player().unwrap();
        assert_eq!(host.bus.held_voices(), 1);
        assert_eq!(host.sequencer.state(), demo::State::Playing);
        assert!(host.lights.contains(&60.0f64.to_bits()));
        assert!(!host.lights.contains(&72.0f64.to_bits()));
        host.stop("window-close").unwrap();
        for block in
            51..(51 + (crate::render::DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize)
        {
            renderer.output(&mut output, 2, false);
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained(), "{}", host.cleanup());
        assert_eq!(host.expression.held_len(), 0);
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.counts().forced, 0);
    }
    #[test]
    fn native_note_snapshot_preserves_strike_order_for_shared_names() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.player_on(67, 0.72).unwrap();
        host.player_on(60, 0.72).unwrap();
        assert_eq!(host.snapshot().lit_notes, vec![67.0, 60.0]);
        assert_eq!(
            note_core::music::sounding_name(&host.snapshot().lit_notes).as_deref(),
            Some("C4")
        );
        host.player_on(64, 0.72).unwrap();
        assert_eq!(host.snapshot().lit_notes, vec![67.0, 60.0, 64.0]);
        assert_eq!(
            note_core::music::sounding_name(&host.snapshot().lit_notes).as_deref(),
            Some("C")
        );
        host.player_off(60).unwrap();
        assert_eq!(host.snapshot().lit_notes, vec![67.0, 64.0]);
        host.stop("readout-test").unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        for block in 0..200 {
            renderer.output(&mut output, 2, false);
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained(), "{}", host.cleanup());
        assert!(host.snapshot().lit_notes.is_empty());
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn native_player_input_cannot_reopen_a_stopped_session() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.player_on(60, 0.7).unwrap();
        assert_eq!(host.phase(), HostPhase::Running);
        assert_eq!(host.stop_reason(), "running");
        host.stop("window-close").unwrap();
        assert_eq!(host.phase(), HostPhase::Stopped { reason: "window-close" });
        // A second stop is a no-op: the first reason stays.
        host.stop("deadline-stop").unwrap();
        assert_eq!(host.stop_reason(), "window-close");
        let allocated = host.voices.counts().allocated;
        host.player_on(64, 0.7).unwrap();
        host.player_off(60).unwrap();
        assert_eq!(host.voices.counts().allocated, allocated);
        for block in 0..100 {
            renderer.output(&mut [0.0f32; BLOCK * 2], 2, false);
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained(), "{}", host.cleanup());
    }
    /// A full command ring at shutdown: `stop` reports the error but still
    /// closes the library and the piano, so the drain can finish (returning at
    /// the first `?` would leave the session waiting out its deadline).
    #[test]
    fn teardown_runs_every_step_when_the_command_ring_is_full() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        host.player_on(60, 0.7).unwrap();
        renderer.output(&mut [0.0f32; BLOCK * 2], 2, false);
        host.pump(BLOCK as f64 / 48000.0).unwrap();
        // The renderer stops reading: fill the ring until it refuses.
        let mut level = 0.0;
        while host
            .set_mixer(0, note_core::mixer::Key::Level, level)
            .is_ok()
        {
            level = if level == 0.0 { -6.0 } else { 0.0 };
        }
        let error = host.stop("window-close").unwrap_err();
        assert!(error.contains("queue full"), "{error}");
        assert!(host.stopped());
        assert!(
            host.piano.as_ref().is_some_and(|p| p.closing()),
            "the piano closes even after an earlier step failed"
        );
        assert!(host.stop("window-close").is_ok(), "a second stop is a no-op");
    }
    #[test]
    fn normalized_pointer_strike_keeps_velocity_and_shared_lead_without_changing_computer_entry() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        let velocity = pitch::note_velocity(0, 0.9);
        let requested = host.now() + transport::TIMING[2];
        host.player_on_normalized(61, velocity).unwrap();
        host.player_on(64, 0.9).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        for (midi, expected) in [(61.0, velocity), (64.0, pitch::note_velocity(1, 0.9))] {
            let start = host
                .commands
                .iter()
                .find(|c| {
                    c["intent"]["kind"] == "start" && c["intent"]["midi"].as_f64() == Some(midi)
                })
                .unwrap();
            assert_eq!(start["intent"]["velocity"].as_f64(), Some(expected));
            assert_eq!(start["intent"]["requestedTime"].as_f64(), Some(requested));
        }
        host.release_player().unwrap();
        host.stop("keyboard-surface-test").unwrap();
        for block in 1..200 {
            renderer.output(&mut output, 2, false);
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained(), "{}", host.cleanup());
        assert_eq!(host.expression.held_len(), 0);
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.counts().forced, 0);
    }
    fn visual_host(capacity: usize) -> (Renderer, Host, std::sync::mpsc::Receiver<VisualEvent>) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::new(port, 48000, 5.0).unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(capacity);
        host.attach_visual_events(sender).unwrap();
        (renderer, host, receiver)
    }
    fn kind_name(event: &VisualEvent) -> &'static str {
        match event.kind {
            VisualEventKind::Midi(..) => "midi",
            VisualEventKind::Reset { .. } => "reset",
            VisualEventKind::VoiceOn { .. } => "voice-on",
            VisualEventKind::VoiceRefused { .. } => "voice-refused",
            VisualEventKind::VoiceOff { .. } => "voice-off",
            VisualEventKind::LightOn { .. } => "light-on",
            VisualEventKind::LightOff { .. } => "light-off",
            VisualEventKind::Move { .. } => "move",
            VisualEventKind::Hit { .. } => "hit",
            VisualEventKind::Chord(_) => "chord",
        }
    }
    #[test]
    fn visual_lane_keeps_a_complete_short_tap_between_snapshots() {
        let (renderer, mut host, receiver) = visual_host(8);
        host.wall = 0.125;
        host.port.shared.frame.store(256, Ordering::Release);
        host.player_on_normalized(60, 0.73).unwrap();
        host.player_off(60).unwrap();
        assert!(host.snapshot().lit_notes.is_empty());
        let events: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            events.iter().map(kind_name).collect::<Vec<_>>(),
            ["voice-on", "light-on", "voice-off", "light-off"]
        );
        for (i, event) in events.iter().enumerate() {
            assert_eq!(event.sequence, i as u64 + 1);
            assert_eq!(event.audio_frame, 256);
            assert_eq!(event.control_seconds, 0.125);
        }
        let voice = match events[0].kind {
            VisualEventKind::VoiceOn {
                voice,
                owner: bus::Owner::Player,
                velocity,
                ..
            } => {
                assert_eq!(velocity, 0.73);
                voice
            }
            _ => panic!(),
        };
        assert!(
            matches!(events[2].kind,VisualEventKind::VoiceOff{voice:v,end:bus::VoiceEnd::Release{at:None},..} if v==voice)
        );
        assert!(matches!(
            events[1].kind,
            VisualEventKind::LightOn {
                midi: 60.0,
                x: 0.5,
                positioned: false,
                ..
            }
        ));
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn visual_lane_preserves_owner_overlap_without_extra_paper_strikes() {
        let (renderer, mut host, receiver) = visual_host(16);
        host.player_on_normalized(60, 0.7).unwrap();
        host.bus_command(bus::Command::On(bus::Note {
            midi: 60.0,
            velocity: 0.6,
            owner: bus::Owner::Demo,
            x: None,
            y: None,
            voice: None,
        }))
        .unwrap();
        host.bus_command(bus::Command::Off {
            midi: 60.0,
            at: Some(0.4),
            owner: bus::Owner::Demo,
        })
        .unwrap();
        host.player_off(60).unwrap();
        let events: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            events.iter().map(kind_name).collect::<Vec<_>>(),
            [
                "voice-on",
                "light-on",
                "voice-on",
                "voice-off",
                "voice-off",
                "light-off"
            ]
        );
        assert!(matches!(
            events[2].kind,
            VisualEventKind::VoiceOn {
                owner: bus::Owner::Demo,
                ..
            }
        ));
        assert!(matches!(
            events[3].kind,
            VisualEventKind::VoiceOff {
                owner: bus::Owner::Demo,
                end: bus::VoiceEnd::Release { at: Some(0.4) },
                ..
            }
        ));
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn visual_lane_retrigger_and_move_keep_actual_bus_order_and_positions() {
        let (renderer, mut host, receiver) = visual_host(20);
        host.bus_command(bus::Command::On(bus::Note {
            midi: 64.0,
            velocity: 0.8,
            owner: bus::Owner::Player,
            x: Some(0.2),
            y: Some(0.7),
            voice: None,
        }))
        .unwrap();
        let voice = host.bus.voice_at(64.0, bus::Owner::Player).unwrap();
        let sent = host.sent;
        host.player_drag(64, 0.6, 0.3, 1.25, voice).unwrap();
        assert!(
            host.sent > sent,
            "The real held voice must receive its bend"
        );
        let light = host
            .visual
            .as_ref()
            .unwrap()
            .lights
            .values()
            .next()
            .unwrap();
        assert_eq!((light.x, light.y), (0.6, 0.3));
        host.player_on_normalized(64, 0.5).unwrap();
        let sent = host.sent;
        host.player_drag(64, 0.1, 0.9, -1.0, voice).unwrap();
        assert_eq!(
            host.sent, sent,
            "A stale gesture cannot bend its replacement"
        );
        host.player_bend(0.5).unwrap();
        assert!(
            host.sent > sent,
            "Stream bend reaches the current player voice"
        );
        let events: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            events.iter().map(kind_name).collect::<Vec<_>>(),
            [
                "voice-on",
                "light-on",
                "move",
                "voice-off",
                "voice-on",
                "light-off",
                "light-on"
            ]
        );
        assert!(matches!(
            events[1].kind,
            VisualEventKind::LightOn {
                x: 0.2,
                y: 0.7,
                positioned: true,
                ..
            }
        ));
        assert!(matches!(
            events[2].kind,
            VisualEventKind::Move {
                midi: 64.0,
                x: 0.6,
                y: 0.3
            }
        ));
        assert!(matches!(
            events[3].kind,
            VisualEventKind::VoiceOff {
                end: bus::VoiceEnd::Retrigger,
                ..
            }
        ));
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn visual_overflow_resynchronizes_without_stopping_audio_or_stranding_off_edges() {
        let (mut renderer, mut host, receiver) = visual_host(4);
        for _ in 0..8 {
            host.player_on_normalized(60, 0.7).unwrap();
            host.player_off(60).unwrap();
        }
        assert!(host.visual.as_ref().unwrap().dropped > 0);
        assert!(host.visual_failure().is_none());
        assert_eq!(receiver.try_iter().count(), 4);
        host.player_on_normalized(62, 0.8).unwrap();
        let replay: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            replay.iter().map(kind_name).collect::<Vec<_>>(),
            ["reset", "voice-on", "light-on"]
        );
        host.player_off(62).unwrap();
        let mut output = [0.0; BLOCK * 2];
        for block in 0..8 {
            renderer.output(&mut output, 2, false);
            host.pump(block as f64 * BLOCK as f64 / 48000.0).unwrap();
        }
        assert!(!host.stopped());
        assert_eq!(host.bus.held_voices(), 0);
        host.stop("overflow-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.active_leases(), 0);
    }
    #[test]
    fn all_4096_visual_slots_can_fill_while_the_native_renderer_keeps_running() {
        let (mut renderer, mut host, receiver) = visual_host(4096);
        host.player_on_normalized(60, 0.7).unwrap();
        let voice = host.bus.voice_at(60.0, bus::Owner::Player).unwrap();
        let mut output = [0.0; BLOCK * 2];
        for i in 0..5000 {
            host.player_drag(60, i as f64 / 5000.0, 0.5, 0.5, voice)
                .unwrap();
            if i % 16 == 0 {
                renderer.output(&mut output, 2, false);
                host.pump(i as f64 / 3000.0).unwrap();
            }
        }
        assert!(!host.stopped());
        assert!(host.now() > 1.5);
        assert!(host.visual_failure().is_none());
        assert!(host.visual.as_ref().unwrap().dropped > 0);
        assert_eq!(receiver.try_iter().count(), 4096);
        host.pump(2.0).unwrap();
        let replay: Vec<_> = receiver.try_iter().collect();
        assert_eq!(
            replay.iter().map(kind_name).collect::<Vec<_>>(),
            ["reset", "voice-on", "light-on"]
        );
        assert!(
            matches!(replay[2].kind, VisualEventKind::LightOn { x, .. } if x == 4999.0 / 5000.0)
        );
        host.player_off(60).unwrap();
        host.stop("4096-visual-overflow-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.active_leases(), 0);
    }
    #[test]
    fn visual_disconnected_receiver_is_not_an_audio_failure_but_exhausted_sequence_is_reported() {
        let (renderer, mut host, receiver) = visual_host(4);
        drop(receiver);
        host.player_on_normalized(60, 0.7).unwrap();
        host.player_off(60).unwrap();
        assert!(host.visual_failure().is_none());
        host.stop("visual-disconnected").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.active_leases(), 0);
        let (renderer, mut host, _receiver) = visual_host(4);
        host.visual.as_mut().unwrap().published = u64::MAX;
        assert!(host
            .player_on_normalized(60, 0.7)
            .unwrap_err()
            .contains("sequence exhausted"));
        host.stop("visual-fault").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn visual_lane_is_one_shot_and_keeps_idle_and_shutdown_edges() {
        let (renderer, mut host, receiver) = visual_host(12);
        let (sender, _) = std::sync::mpsc::sync_channel(4);
        assert!(host.attach_visual_events(sender).is_err());
        assert!(receiver.try_recv().is_err());
        host.wall = 1.25;
        host.player_on_normalized(72, 0.7).unwrap();
        host.player_off(72).unwrap();
        let first: Vec<_> = receiver.try_iter().collect();
        assert_eq!(first.len(), 4);
        host.wall = 2.5;
        host.player_on_normalized(60, 0.6).unwrap();
        host.stop("window-close").unwrap();
        let second: Vec<_> = receiver.try_iter().collect();
        assert_eq!(second.len(), 4);
        assert_eq!(second[0].sequence, 5);
        assert_eq!(second[0].control_seconds, 2.5);
        assert_eq!(kind_name(&second[3]), "light-off");
        drop(renderer);
        host.after_device_drop().unwrap();
        drop(host);
        assert!(matches!(
            receiver.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn visual_retrigger_overflow_preserves_the_native_bus_transition() {
        let (renderer, mut host, receiver) = visual_host(2);
        host.player_on_normalized(60, 0.7).unwrap();
        host.player_on_normalized(60, 0.5).unwrap();
        assert_eq!(host.voices.counts().allocated, 2);
        assert_eq!(host.bus.held_voices(), 1);
        assert!(host.visual_failure().is_none());
        assert_eq!(receiver.try_iter().count(), 2);
        host.stop("visual-overflow").unwrap();
        assert_eq!(host.bus.held_voices(), 0);
        drop(renderer);
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.active_leases(), 0);
    }
    #[test]
    fn interactive_completion_and_stop_keep_player_and_device_reusable() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        host.start(score()).unwrap();
        host.player_on(72, 0.7).unwrap();
        for _ in 0..300 {
            host.pump(host.now()).unwrap();
            renderer.output(&mut output, 2, false);
        }
        host.pump(host.now()).unwrap();
        assert_eq!(host.snapshot().state, demo::State::Finished);
        assert!(!host.stopped());
        assert_eq!(host.bus.held_voices(), 1);
        host.start(score()).unwrap();
        host.stop_playback().unwrap();
        assert!(!host.stopped());
        assert_eq!(host.snapshot().state, demo::State::Idle);
        assert_eq!(host.bus.held_voices(), 1);
        host.player_off(72).unwrap();
        host.player_on(76, 0.6).unwrap();
        for _ in 0..50 {
            host.pump(host.now()).unwrap();
            renderer.output(&mut output, 2, false);
        }
        assert!(host.capture.stats()["peak"].as_f64().unwrap() > 0.0);
        assert_eq!(host.bus.held_voices(), 1);
        host.stop("test-close").unwrap();
        for _ in 0..600 {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained(), "{}", host.cleanup());
        drop(renderer);
        host.collect().unwrap();
        host.after_device_drop().unwrap();
        assert_eq!(host.voices.counts().forced, 0);
    }
    #[test]
    fn interactive_monitor_survives_old_duration_and_retains_bounded_pcm() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        host.start(score()).unwrap();
        let mut late = false;
        for block in 0..22500 {
            host.pump(host.now()).unwrap();
            if block == 12000 {
                host.player_on(67, 0.8).unwrap();
            }
            if block == 12060 {
                host.player_off(67).unwrap();
            }
            if (12010..12060).contains(&block) {
                late |= host.snapshot().peak > 0.0;
            }
            renderer.output(&mut output, 2, false);
        }
        host.pump(host.now()).unwrap();
        assert!(late);
        assert!(!host.stopped());
        assert!(host.now() >= 120.0);
        assert_eq!(
            host.capture.retained_frames(),
            crate::capture::RECENT_FRAMES
        );
        assert_eq!(host.capture.observed_frames(), 22500 * BLOCK as u64);
        assert!(host.capture.full_samples().is_empty());
        host.stop("test-close").unwrap();
        for _ in 0..600 {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
            if host.drained() {
                break;
            }
        }
        assert!(host.drained());
        drop(renderer);
        host.collect().unwrap();
        host.after_device_drop().unwrap();
    }
    #[test]
    fn interactive_diagnostics_keep_prefix_and_total_counts_without_growth() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        for n in 0..LIVE_TRACE_ROWS + 20 {
            host.event(json!({"n":n}));
            host.command(json!({"n":n}));
        }
        assert_eq!(host.events.len(), LIVE_TRACE_ROWS);
        assert_eq!(host.commands.len(), LIVE_TRACE_ROWS);
        assert_eq!(host.events[0]["n"], 0);
        assert_eq!(host.events.last().unwrap()["n"], LIVE_TRACE_ROWS - 1);
        assert_eq!(host.event_rows, (LIVE_TRACE_ROWS + 20) as u64);
        host.stop("test-close").unwrap();
        drop(renderer);
        host.collect().unwrap();
        host.after_device_drop().unwrap();
    }
    #[test]
    fn exhausted_transport_ids_fail_before_publishing() {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.next_event = u32::MAX;
        assert!(host
            .schedule(
                None,
                Pending::Off {
                    midi: 60.0,
                    at: None,
                    owner: bus::Owner::Demo,
                }
            )
            .unwrap_err()
            .contains("transport IDs"));
        assert!(host.pending.is_empty());
        host.stop("test-close").unwrap();
        drop(renderer);
        host.collect().unwrap();
        host.after_device_drop().unwrap();
    }
}
