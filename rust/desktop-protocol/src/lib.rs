//! Desktop wire types. Generation tools depend on these types; musical owners do not.
use note_core::looper::{DrawnNote, Publication, Region, TakeGroup};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
pub mod sound;
pub mod export;
pub mod song_file;
pub use song_file::{
    InstrumentDeleteQuestion, InstrumentDeleted, InstrumentFileImported, InstrumentFileSaved, MidiImported, SongFileOpened, SongFileSaved, SongFileSource,
    INSTRUMENT_FILE_EXTENSION, SONG_FILE_EXTENSION,
    CHAIN_FILE_EXTENSION, CHARACTER_FILE_EXTENSION, KIT_FILE_EXTENSION, LibraryFileImported, LibraryFileKind,
};
pub use export::{
    ExportEnded, ExportFinish, ExportKind, ExportListen, ExportOutcome, ExportPhase, ExportProgress, ExportReceipt, ExportRenders, ExportRequest, FilmJob, ListenRequest, FilmOptions, EXPORT_RATES, EXPORT_STOPPED,
    FILM_HEIGHTS, FILM_RATES,
};
/// 40: `Health.audioPressure` (the engine's cumulative overruns, late notes and input overruns, and the
/// longest output callback of the last second).
/// 41: `On`/`Off` carry `age` (how long ago their key event was: recorded there); the song's drums name their kit (`DrumMachine.kitSource`, `DrumEdit::LoadKit.id`, `DrumEdit::KeepKit`) and
/// `DrumState.kitChanged` says whether the pads moved since.
/// 42: `DrumHit` carries `age` too (a live pad records where it was played, as a key does).
/// 43: song export can write an editable DAWproject session.
/// 44: chords (`Chords`, `ChordPlate`, `EventKind::Chord`): the chord plate, chords in a key and Play → Chords
/// (note_core::chords).
/// 45: the accompaniment player is gone (`BackingPlay`, `BackingStop`, `BackingRetune`, `BackingVolume`,
/// `MusicCapture.backing`, `StateChange::Backing`).
/// 46: Recall reads the live player's recent phrase on demand.
/// 47: Health reports outgoing MIDI and Link Audio independently of speaker monitoring.
/// 48: The metronome has a saved, monitor-only volume (percent).
/// 49: MIDI controller and transport events.
/// 50: Per-input velocity table and the original strike alongside the played velocity.
/// 52: Recall selections, timed listening and alternate takes.
/// 53: `OutputState.notice`: an output lost, or back, by itself.
/// 54: export finishes (`ExportRequest.finish`: as is, warm, loud) and Listen… (`desktop_finish_listen`,
/// `SongsState.listen`).
/// 55: updates download by themselves (`desktop_update`: `fetch`, `stop`).
/// 56: recorded knob movement. `loop` `clearMovement`, `Region.movement`, a drag's `gesture` and `letGo` for the pad
/// and knobs, the rack action `letGo`, `SoundState.moving`; song version 9. `mixer` takes a drag's `gesture`.
/// 57: audio files onto tracks (`audioImportCancel`, `AudioState.imports`), and the question about their tempo.
/// 58: audio parts follow the song's tempo: `audioFollow` (in place of `audioMatch` and `audioOriginalSpeed`),
/// `AudioClip.tempo`, `AudioTake.reach`.
/// 59: a bass under the chords (`ChordSettings.bass`, `bassSound`; the visual events' owner `bass`).
/// 60: `gesture` on `sound` and `tempo`: a drag's moves are one undo step.
/// 61: every connected keyboard plays at once. `NativeState.inputs` (with
/// `current`, `off`, `on`, `waiting`, `daw`) replaces `input` and `chosen`,
/// `MidiConnect` takes the turned-off and turned-on ports, `MidiSwitch`
/// replaces `MidiSelect`, `MidiChannel` is new and MIDI events name their
/// input.
/// 62: editing. `loop` `quantizeStrength` (with `gesture`), `LoopView.quantizeStrength`, triplet quantize grids; song
/// version 10.
/// 63: a song's shared effect channels and its automation beside the volume: the rack strip `shared`, the rack
/// actions `shared` and `lane`, `SongRacks.shared`, `SongRacks.lanes`, `Meters.shared`.
pub const VERSION: u32 = 63;
/// The live spectrum's bands (`Meters::spectrum`, version 30): third-octave centres in Hz, as the engine's analyser
/// (note_dsp::spectrum::CENTRES) has them.
pub const SPECTRUM_CENTRES: [f64; 29] = [
    25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0,
    1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0,
];
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Message {
    Initialize {
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        settings: Value,
    },
    Ensure,
    ChooseOutput {
        x: f64,
        y: f64,
    },
    TestOutput,
    SelectOutput {
        device_id: Option<String>,
    },
    /// Settings → Audio → Buffer: the step (128, 256, 512 or 1024: its size
    /// at 44.1 and 48 kHz; higher rates scale it to the same milliseconds).
    /// The output (and an open audio input) reopens with it, as a device
    /// change does; refused while a take records. Reply:
    /// `CommandReply::Output`, whose `bufferFrames` is the size in use.
    OutputBuffer {
        step: u32,
    },
    /// Turn MIDI on (version 61): every keyboard plays but those in `off`;
    /// `on` names ports that are not keyboards and are to play all the same.
    MidiConnect {
        off: Vec<note_core::midi_input::NativeDevice>,
        on: Vec<note_core::midi_input::NativeDevice>,
    },
    MidiDisconnect,
    MidiRefresh,
    /// Turn one input on or off (version 61).
    MidiSwitch {
        id: String,
        on: bool,
    },
    /// The channel one open keyboard is heard on; `null`: all (version 61).
    MidiChannel {
        device: note_core::midi_input::NativeDevice,
        channel: Option<u8>,
    },
    MidiModulation {
        device: note_core::midi_input::NativeDevice,
        channels: u16,
    },
    MidiDisplay {
        device: note_core::midi_input::NativeDevice,
        browsing: bool,
        name: String,
    },
    MidiVelocity {
        device: note_core::midi_input::NativeDevice,
        curve: Vec<u8>,
    },
    MidiConfigure {
        configuration: note_core::midi_input::NativeConfiguration,
    },
    MidiPanic,
    MidiReset,
    Edit {
        revision: u64,
        action: TimelineAction,
    },
    Recall { action: note_core::recall::RecallAction },
    CaptureLoop,
    CaptureMusic,
    LoadLoop {
        request_id: String,
        guard: LoopLoadGuard,
        tempo: f64,
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        document: Value,
    },
    On {
        midi: u8,
        velocity: f64,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        x: Option<f64>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        y: Option<f64>,
        /// How long ago (ms, the page's clock) the key or pointer event was,
        /// as the page sends it: the note records there (version 41).
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        age: Option<f64>,
    },
    Off {
        midi: u8,
        /// As `On`'s `age`.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        age: Option<f64>,
    },
    Release,
    /// Play → Chords and Key mode (version 44): the plate shown, chords in the key, the performance, its rate,
    /// range and pattern, Hold or Latch, the MIDI keyboard's low octave, and the bass under the chords (version 59).
    /// Sent on boot and with every change.
    Chords {
        settings: note_core::chords::Settings,
    },
    /// A plate key (version 44): down or up from a held key (the number row), or `tap` (a pointer's press, which
    /// latches it). The chord held takes the new shape; the plate's state comes back as `EventKind::Chord`.
    ChordPlate {
        button: note_core::chords::Button,
        down: bool,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        tap: Option<bool>,
    },
    /// The note editor's audition: a note pressed or dragged on the timeline
    /// sounds through its own track's instrument, never the live player, and
    /// is never recorded (refused while a pass runs). A new one ends the last.
    AuditionOn {
        track: u8,
        midi: u8,
        /// 0–1, the note's own.
        velocity: f64,
    },
    /// End the editor's audition (idempotent; a release).
    AuditionOff,
    Drag {
        midi: u8,
        x: f64,
        y: f64,
        bend: f64,
        voice: u32,
    },
    Bend {
        semitones: f64,
    },
    Monitor {
        enabled: bool,
    },
    Instrument {
        id: String,
    },
    TrackInstrument {
        track: u8,
        id: String,
    },
    Organ {
        registration: String,
        chorus: String,
        rotary: String,
    },
    /// The scene the page shows (`{id, look, subject}`), kept with the open
    /// song's mix (`note_core::song_mix`). `chosen`: the player chose it (the
    /// song is then due to be saved); false: the page reports what it shows
    /// as it loads, or after a song opened with a scene of its own.
    Scene {
        #[cfg_attr(feature = "typescript", ts(type = "Record<string, unknown>"))]
        scene: Value,
        chosen: bool,
    },
    Sound {
        attack: f64,
        release: f64,
        brightness: f64,
        volume: f64,
        reverb: f64,
        /// A drag still on the control: its moves are one undo step.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    Tempo {
        bpm: f64,
        /// A drag still on the control: its moves are one undo step.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    CountIn {
        bars: u8,
    },
    ClickVolume {
        percent: u8,
    },
    Click {
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        action: Option<String>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        enabled: Option<bool>,
    },
    Metering {
        enabled: bool,
    },
    /// The Mixer display's live spectrum (version 30): the strip to analyse (`Configuration::mixer_strips` index: a
    /// track, or the master), while metering; `null` stops it (the Mixer closed).
    Spectrum {
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        strip: Option<usize>,
    },
    /// A looper command. `action` "addTrack" / "removeTrack" (version 28):
    /// the song uses one track more (up to `Configuration::tracks`) or one
    /// fewer (the last; at least one); the transport state's
    /// `state.tracksInUse` says how many it uses. Version 29: "removeTrack"
    /// with `track` removes that track (any the song uses), the later ones
    /// moving up a place (`state.trackIds` says where each place went).
    Loop {
        action: String,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        track: Option<u8>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        value: Option<f64>,
        /// The page's request number: once the engine has handled (or
        /// refused) the command, the transport state's `answered` reaches it.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        ticket: Option<u32>,
        /// A drag still on the control (`quantizeStrength`, version 61): its
        /// moves are one undo step.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    /// Give track `track` its own name (version 29); `null`, empty or only
    /// spaces gives it back its default ("Track N"). The engine cleans it
    /// (`loop_format::track_name`: control characters out, trimmed, at most
    /// 24 characters) and keeps it in the song; one undo step. The
    /// transport state's `state.tracks[t].name` says it.
    RenameTrack {
        track: u8,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        name: Option<String>,
    },
    Mixer {
        strip: usize,
        key: String,
        value: f64,
        /// A drag still on the control: its moves are one undo step.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    /// Make a track record notes (`midi`) or sound (`audio`).
    TrackKind {
        track: u8,
        kind: note_core::loop_format::TrackKind,
    },
    /// An audio track's input channels and whether its input is monitored.
    AudioInput {
        track: u8,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        source: Option<AudioSource>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        monitor: Option<bool>,
        /// The device pair the track records, by its first channel (0-based:
        /// 0 is inputs 1/2, 2 is inputs 3/4); `source` picks from the pair.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        first_channel: Option<u32>,
        /// Input gain in dB, −24 to +24 (refused outside): applied before
        /// the take is written and before monitoring.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gain_db: Option<f64>,
    },
    /// Clear a track's input clip latch (`null`: every track's).
    AudioClearClip {
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        track: Option<u8>,
    },
    /// Open (`true`) or close the audio input. Opening is the moment macOS
    /// asks for microphone access; nothing records until Record.
    AudioArm {
        enabled: bool,
    },
    /// Choose the audio input device (`null` follows the system default).
    AudioDevice {
        device_id: Option<String>,
    },
    AudioRefresh,
    /// Manual latency trim in milliseconds, added to the measured
    /// compensation: positive moves new recordings earlier.
    AudioOffset {
        ms: f64,
    },
    /// Cancel a file coming onto a track.
    AudioImportCancel {
        id: u32,
    },
    /// The audio part at `index` of the song follows the song's tempo at its
    /// own pitch, or keeps its own speed. For a part whose take's tempo is
    /// known.
    AudioFollow {
        index: u32,
        on: bool,
    },
    /// The answer to `AudioState::tempo_offer`.
    AudioTempoAnswer {
        answer: AudioTempoAnswer,
    },
    /// Waveform peaks of one take (reply: `CommandReply::AudioPeaks`).
    AudioPeaks {
        id: String,
    },
    /// A sound-field action (reply: `CommandReply::SoundFields`).
    SoundFields {
        action: sound::SoundAction,
    },
    /// The instrument library's listing (reply: `CommandReply::Library`).
    /// Changes also arrive as `StateChange::Library`.
    Library,
    /// Edit the drum machine (reply: `CommandReply::Drum`). The first edit
    /// makes the song's drum machine. Edits that share a `gesture` id in a
    /// row are one undo step (a drag's paints). A live pad is `DrumHit`,
    /// never a `recordHit` edit (refused here).
    Drum {
        edit: note_core::drum_machine::DrumEdit,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    /// Hold (or let go of) Fill: a performance control, not saved.
    DrumFill {
        on: bool,
    },
    /// Edit a Mixer strip's rack (version 33; reply: `CommandReply::Rack`,
    /// the racks afterwards). The song keeps it; edits are undo steps, and
    /// edits that share a `gesture` id in a row are one (a knob's drag:
    /// send its moves with one id, a fresh id per drag). Changes also
    /// arrive as `StateChange::Racks`.
    Rack {
        action: note_core::rack::RackAction,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        gesture: Option<u64>,
    },
    /// The drum machine's sampler: a user sample on a pad, or a user kit
    /// (reply: `CommandReply::DrumSample`). State arrives as
    /// `StateChange::DrumSamples` (the pads' sources) and
    /// `StateChange::DrumKits` (stock and user kits).
    DrumSample {
        action: DrumSampleAction,
    },
    /// A pad played live (computer keys, mouse or MIDI): it sounds at once,
    /// and while the transport records it is recorded into the pattern
    /// playing, at the moment it was played. `erase` removes the step
    /// there instead (it still sounds nothing then). Answers nothing; the
    /// hit arrives as `EventKind::Hit` like every other.
    DrumHit {
        /// The General MIDI drum note (36 kick … 56 perc).
        pad: u8,
        /// 0–1.
        velocity: f64,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        quantize: Option<note_core::drum_machine::Quantize>,
        /// How far quantize pulls the hit to the grid, 0–1 (default 1).
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        strength: Option<f64>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        erase: Option<bool>,
        /// As `On`'s `age`: the hit records where it was played (version 42).
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        age: Option<f64>,
    },
}
impl Message {
    /// How long ago a played input (a key's `On` or `Off`, a live pad) was
    /// played, from the `age` the page sends (ms), held to a second; zero for
    /// any other message or without a usable age. The session records the
    /// input that much earlier; it still sounds on arrival.
    pub fn played_age(&self) -> std::time::Duration {
        let age = match self {
            Message::On { age, .. } | Message::Off { age, .. } | Message::DrumHit { age, .. } => *age,
            _ => None,
        };
        age.filter(|a| a.is_finite() && *a > 0.0)
            .map_or(std::time::Duration::ZERO, |a| std::time::Duration::from_secs_f64(a.min(1000.0) / 1000.0))
    }
}
/// A sampler action (`Message::DrumSample`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum DrumSampleAction {
    /// Put the audio file at `path` (WAV, AIFF or FLAC) on drum voice
    /// `voice` (0–11, pad order). The file is copied into the app's own
    /// store; the pad changes once it is ready (`StateChange::DrumSamples`
    /// lists the voice in `importing` meanwhile). A refused file leaves the
    /// pad and sets `notice`. One undo step.
    SetPadSample { voice: u8, path: String },
    /// Back to the current stock kit's synthesized sound. One undo step.
    ClearPadSample { voice: u8 },
    /// Save the pads' sound (every voice's source, controls and choke
    /// group, and the stock kit under them) as a new user kit; the reply
    /// names its id.
    SaveKit { name: String },
    /// Save the pads' sound over user kit `id` ("Save kit"): its id, name
    /// and file stay; the reply names it. A stock kit is refused. Not an
    /// undo step (no kit save is: kits live outside the song).
    UpdateKit { id: String },
    /// Load a kit: a stock kit's id (as `DrumEdit::SetKit`) or a user
    /// kit's (its samples and controls). One undo step.
    LoadKit { id: String },
    RenameKit { id: String, name: String },
    /// Move a user kit to the Mac's Trash (songs keep their samples).
    DeleteKit { id: String },
}
/// A sampler action's answer, once the engine has run it.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumSampleReceipt {
    /// The loop revision that shows it.
    pub revision: u64,
    /// The kit saved or renamed (`null` otherwise).
    pub kit: Option<String>,
}
/// Where one pad's sound comes from (the panel's pad face).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DrumPadSource {
    /// The kit's synthesized voice.
    Synth,
    /// A user sample: its file name. `missing`: its stored file is gone or
    /// unreadable, so the pad plays the kit's sound. `loading`: not ready
    /// yet (a hit is seen but silent).
    Sample {
        name: String,
        missing: bool,
        loading: bool,
    },
}
/// The sampler's state on the state lane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumSamplesState {
    /// Twelve pads, in voice order.
    pub pads: Vec<DrumPadSource>,
    /// Voices with an import under way.
    pub importing: Vec<u8>,
    /// The latest import refusal or note, in plain words (`null`: none).
    pub notice: Option<String>,
}
/// Which input channels an audio track records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum AudioSource {
    #[default]
    Mono1,
    Mono2,
    Stereo,
}

/// A timeline edit as the page sends it, and one note's change in it: the
/// wire types live with their validation in note-core
/// (`timeline_notes::wire`), so the web host (which has no Tauri) checks
/// an edit with the same code.
pub use note_core::timeline_notes::wire::{EditNote, TimelineAction};
/// Why the engine refused a timeline edit: made against another revision,
/// a recording pass under way (its count-in too), or the engine's own limit
/// (past the song, over a repeat limit, no room).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum EditRefusal {
    Revision,
    Pass,
    Engine,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct EditReceipt {
    pub revision: u64,
    pub accepted: bool,
    /// Why it was not accepted (absent when it was).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub refusal: Option<EditRefusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub selection: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub region: Option<Option<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "unknown"))]
    pub clipboard: Option<Value>,
}

/// A completed read at one position in the native command FIFO, never an
/// admission acknowledgement or a projection from the UI's polling cache.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LoopCapture {
    pub revision: u64,
    pub settings_revision: u64,
    pub tempo: f64,
    pub document: Option<note_core::loop_format::LoopData>,
}
/// Native-owned musical fields captured together. Presentation settings need a
/// separately guarded frontend composition.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MusicCapture {
    pub arrangement: LoopCapture,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, unknown>"))]
    pub preferences: Value,
    pub muted: bool,
    pub hard_muted: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoopLoadGuard {
    pub revision: u64,
    pub settings_revision: u64,
}
/// Completion after preparation, final revision checks and native commitment.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LoopLoadReceipt {
    pub request_id: String,
    pub revision: u64,
    pub settings_revision: u64,
    pub tempo: f64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum CommandReply {
    Recall(note_core::recall::RecallView),
    Edit(EditReceipt),
    LoopCapture(LoopCapture),
    MusicCapture(MusicCapture),
    LoopLoaded(LoopLoadReceipt),
    Output(OutputState),
    AudioPeaks(AudioPeaks),
    SoundFields(sound::SoundDescription),
    Library(LibraryState),
    Drum(DrumReceipt),
    DrumSample(DrumSampleReceipt),
    Rack(note_core::rack::RackState),
}
/// A drum edit's answer (`Message::Drum`), once the engine has run it.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumReceipt {
    /// `null`: nothing changed (or the edit was refused). Otherwise the
    /// pattern slot the edit wrote or made, or −1 when it is not about one
    /// pattern (a voice, the mode, the kit…).
    pub drum: Option<f64>,
    /// The loop revision that shows the edit (`StateChange::Drums`).
    pub revision: u64,
}
/// The song's drum machine on the state lane.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumState {
    /// The loop revision this machine belongs to (`LoopData.revision`):
    /// it moves with every edit, undo and load.
    pub revision: u64,
    /// `null`: the song has no drum machine yet (the first edit makes one).
    pub machine: Option<note_core::drum_machine::DrumMachine>,
    /// The pads' sound moved since the kit was chosen, loaded or saved
    /// (`machine.kitSource`; `DrumMachine::kit_changed`, version 41): the
    /// kit picker's lamp, and whether "Save kit" has something to save.
    pub kit_changed: bool,
}
/// A drum kit the engine can play (`DrumMachine.kit` names one by `id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumKit {
    pub id: String,
    pub name: String,
    /// A kit the user saved (renamable, deletable); stock kits are not.
    pub user: bool,
}
/// A library entry's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum LibraryStatus {
    /// On disk; being read or installed; not playable yet.
    Loading,
    /// Playable.
    Ready,
    /// Something is wrong (`errors`); `playing` says whether an earlier
    /// version still plays.
    Error,
}
/// One problem with a library file: which file, where in it (a JSON path),
/// and what.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct LibraryIssue {
    pub file: String,
    pub path: Option<String>,
    pub message: String,
}
/// One library instrument (`<library>/instruments/<id>/`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LibraryInstrument {
    pub id: String,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    /// The renderer family: sampled, modal, tine, strings.
    pub family: String,
    pub status: LibraryStatus,
    pub playing: bool,
    pub errors: Vec<LibraryIssue>,
    pub warnings: Vec<LibraryIssue>,
    pub generation: Option<u64>,
    pub zones: usize,
    /// Recording memory at the engine rate.
    pub bytes: usize,
    pub load_seconds: Option<f64>,
    /// Ships with NOTE: one of the stock suite (the Sound panel lists these
    /// first; the player's own follow in a column of their own).
    pub bundled: bool,
    /// The player controls (the pad's two axes, the three knobs); empty for
    /// a capture, whose square moves its attitude and environment.
    pub controls: Vec<InstrumentControl>,
    /// Who made it: `recording` (NOTE's maker, from a dropped or chosen
    /// recording), `builder` (the instrument builder, note-mcp) or `import`
    /// (anything else; a definition without `origin` reads as this).
    pub origin: String,
}
/// One player control of an instrument: `pad_x`, `pad_y`, `k1`, `k2`, `k3`,
/// `glide`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentControl {
    pub name: String,
    pub label: String,
    /// The resting position (0..1).
    pub default: f64,
    /// A pad axis's words: the low end, then the high end.
    pub poles: Option<[String; 2]>,
    pub readout: Option<ControlReadout>,
}
/// How a knob shows its value: 0..1 maps onto `from..to` in `unit`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ControlReadout {
    pub from: f64,
    pub to: f64,
    pub unit: String,
    pub exponential: bool,
}
/// One standalone character (`<library>/characters/<id>.json`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct LibraryCharacter {
    pub id: String,
    /// attitude or environment (empty when it did not read).
    pub field: String,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub errors: Vec<LibraryIssue>,
}
/// The desktop instrument library.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LibraryState {
    /// Moves on every change.
    pub revision: u64,
    /// The library folder.
    pub root: String,
    pub instruments: Vec<LibraryInstrument>,
    pub characters: Vec<LibraryCharacter>,
    /// Recording memory of every installed instrument, and the budgets.
    pub bytes: usize,
    pub instrument_budget: usize,
    pub library_budget: usize,
    /// The latest "it is gone, so its tracks play the Piano" (a library
    /// instrument deleted or removed in Finder while a song named it, an
    /// undo that named one, a song restored at launch); the main window
    /// says each `serial` once. `null`: none yet.
    pub notice: Option<LibraryNotice>,
}
/// A plain sentence the main window says once (a toast).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LibraryNotice {
    pub serial: u64,
    pub text: String,
}
/// A recording dropped on the window, becoming a library instrument
/// (desktop only; `src-tauri/src/make.rs`). One quiet line says where it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentCapture {
    /// Moves on every change (0: nothing dropped yet).
    pub revision: u64,
    /// A capture is running (or waiting for the library to load it).
    pub working: bool,
    /// The line to show: "Capturing Porch guitar…", "Captured · Porch
    /// guitar", or a plain reason it could not.
    pub line: String,
    /// The new library instrument once it plays (select it).
    pub instrument: Option<String>,
    /// The recording's name as the capture names it ("Porch guitar"); empty
    /// before the first capture.
    pub name: String,
    /// What a running capture is doing (None once it is over).
    pub step: Option<CaptureStep>,
    /// When the running (or last) capture began, ms since the epoch.
    pub started: Option<f64>,
    /// How the last capture ended (None while one runs or before any).
    pub outcome: Option<CaptureOutcome>,
    /// The instrument it made, by its name ("Porch guitar 2").
    pub made: Option<String>,
    /// The instrument window (`panel-instrument`, a dialog) is open: the main
    /// window says nothing of the capture meanwhile.
    pub window: bool,
}
/// The capture's steps, in order (src-tauri/src/make.rs). The capture code
/// reports no fraction: the window shows the step and a travelling lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum CaptureStep {
    /// Behind another capture.
    Waiting,
    Reading,
    Analysing,
    Fitting,
    Writing,
    /// Published; the library loads it.
    Loading,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum CaptureOutcome {
    Made,
    Failed,
}
/// Where a song open is (desktop only; rust/native-window/src/songs.rs
/// `OpenPhase`): the open song is saved first, then each step is journaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SongStep {
    Saving,
    Prepared,
    Swapped,
    Loading,
    /// The looper holds the target's music; only the list is left to write.
    Loaded,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SongOpening {
    pub from: String,
    pub to: String,
    pub step: SongStep,
}
/// What the Library's songs are doing (desktop only). The page reads this,
/// never a copy of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SongsState {
    /// A song is opening (or an open waits to be resolved).
    pub opening: Option<SongOpening>,
    /// A song export runs (one at a time).
    pub exporting: bool,
    /// The export under way once its save sheet opens: where it is and how
    /// far (`null` before the sheet, and once it ends).
    pub export: Option<ExportProgress>,
    /// How the last export ended once its file was chosen (finished, failed
    /// or stopped), for any window to show until it is dismissed
    /// (`desktop_export_dismiss`, or the Export window closed once it is
    /// over) or the next export's file is chosen. `null`: none to show.
    pub ended: Option<ExportEnded>,
    /// The Export window (src-tauri/src/panels.rs, a dialog window) is open:
    /// it speaks for the export, so the main window says nothing of it.
    pub export_window: bool,
    /// Listen… is open in the Export window: the finishes being heard
    /// before an export (`desktop_finish_listen`).
    pub listen: Option<export::ExportListen>,
    /// Song files that came from Finder (a double-click, a drop on the Dock
    /// icon or on the window) and wait for the page to open them, one at a
    /// time (`desktop_song_file_open` with `SongFileSource::Waiting`).
    pub files_waiting: u32,
    /// Instrument files (`.noteinstrument`) that came from Finder the same
    /// ways and wait for the page to import them, one at a time
    /// (`desktop_instrument_file_import` with `SongFileSource::Waiting`).
    pub instruments_waiting: u32,
}
/// A take's waveform overview: one `[min, max]` pair per bucket of
/// `1 / buckets_per_second` seconds, mixed to mono.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioPeaks {
    pub id: String,
    pub buckets_per_second: f64,
    pub seconds: f64,
    #[cfg_attr(feature = "typescript", ts(type = "ReadonlyArray<number>"))]
    pub min: Arc<[f32]>,
    #[cfg_attr(feature = "typescript", ts(type = "ReadonlyArray<number>"))]
    pub max: Arc<[f32]>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackState {
    pub kind: note_core::loop_format::TrackKind,
    pub source: AudioSource,
    pub monitor: bool,
    /// Effect slots the chain builder fills: the track's attitude chain and
    /// an environment override (`None`: the song's shared environment).
    pub attitude: Option<String>,
    pub environment: Option<String>,
    /// First device channel (0-based) of the pair the track records.
    pub first_channel: u32,
    /// The input reached full scale on this track since its take began (or
    /// the latch was cleared): after its gain, or at the device.
    pub clipped: bool,
    /// Of that, the device's own input was at full scale: clipped at the
    /// converter, which the gain cannot undo.
    pub input_clipped: bool,
    /// Input gain, dB (−24 to +24; 0 by default).
    pub gain_db: f64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioInputDevice {
    pub id: String,
    pub name: String,
    pub system_default: bool,
    /// Input channels, when the listing could read them.
    pub channels: Option<u16>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioInputState {
    pub devices: Vec<AudioInputDevice>,
    pub selected: Option<String>,
    pub armed: bool,
    pub open: bool,
    pub name: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    /// A file stands in for the microphone (QA).
    pub simulated: bool,
    pub error: Option<String>,
    pub xruns: u64,
    pub dropped_frames: u64,
    /// The device channels (0-based) in use as the pair while open.
    pub pair: Option<[u32; 2]>,
    /// Input overs this session (full-scale runs, each counted once).
    pub overs: u64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioLatency {
    pub input_ms: Option<f64>,
    pub output_ms: Option<f64>,
    pub mixer_ms: f64,
    pub offset_ms: f64,
    /// What recordings are shifted by: measured round trip plus offset.
    pub compensation_ms: Option<f64>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum AudioTakeState {
    Recording,
    Loading,
    Ready,
    Missing,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioTake {
    pub id: String,
    pub state: AudioTakeState,
    pub seconds: f64,
    pub sample_rate: u32,
    pub channels: u16,
    /// Changes when the take's peaks change (while recording, on load).
    pub peaks_revision: u64,
    /// Its audio is in memory and plays.
    pub loaded: bool,
    /// The disk stopped taking audio: the take ends early.
    pub truncated: bool,
    /// Why it ended early.
    pub error: Option<String>,
    /// Brought in from a file.
    pub imported: bool,
    /// The tempo its beats are counted at by every part that does not say
    /// otherwise (`AudioClip::tempo`): the song's when it was recorded, or
    /// the imported file's own; null when unknown.
    pub tempo: Option<f64>,
    /// How slow and how fast it can follow: the song's tempo over the one a
    /// part counts at. Past either, the part keeps its own speed.
    pub reach: [f64; 2],
}
/// A file coming onto a track, or (`matching`) a part whose audio is being
/// made for the song's tempo.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioImport {
    pub id: u32,
    pub track: u32,
    /// The song beat it starts at.
    pub at: f64,
    /// The file's name; empty for a part that was recorded.
    pub name: String,
    /// 0 to 1.
    pub progress: f64,
    pub matching: bool,
}
/// The question about imported files' tempo, present while it may be asked.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioTempoOffer {
    /// Each file's own tempo, in the order placed.
    pub files: Vec<f64>,
    pub song: f64,
    /// Nothing but these files is in the song: it can take their tempo.
    pub can_use: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum AudioTempoAnswer {
    Match,
    Keep,
    Use,
}
/// A take recovered from a recording the app left behind when it last
/// closed mid-take.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioRecoveredTake {
    pub id: String,
    pub seconds: f64,
    /// When it was recorded (its last write, Unix ms), when known.
    pub recorded_ms: Option<f64>,
    /// The open song's track it is on (put back where it was recorded, or
    /// already named by the song); null: in no song, kept in the audio
    /// folder.
    pub track: Option<u32>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub tracks: Vec<AudioTrackState>,
    pub input: AudioInputState,
    pub latency: AudioLatency,
    pub takes: Vec<AudioTake>,
    pub recording: Option<String>,
    pub notice: Option<String>,
    pub recovered: Vec<AudioRecoveredTake>,
    pub imports: Vec<AudioImport>,
    pub tempo_offer: Option<AudioTempoOffer>,
    /// Take audio in memory, and the most it may hold (bytes).
    pub loaded_bytes: u64,
    pub budget_bytes: u64,
}

/// The session's lifecycle as the page reads it (`src/desktop/client.ts`
/// `desktopPhase`): one value, with one predicate per question there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SessionPhase {
    /// The device, the saved song or the preferences are still loading.
    Starting,
    /// Playing, editing and device changes all work.
    Ready,
    /// Running, but no output works: edit and choose an output; no playing.
    Degraded,
    /// A close is being prepared, saved, decided or drained.
    Closing,
    /// Ended cleanly.
    Closed,
    /// Ended on an error; Reload starts a new session.
    Failed,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub phase: SessionPhase,
    pub ready: bool,
    pub done: bool,
    pub error: Option<String>,
    pub monitor: bool,
    pub hard_muted: bool,
    pub midi_out_enabled: bool,
    pub link_audio_enabled: bool,
    /// What went late or was dropped since the session began (null until the session runs): every one a click or
    /// a late note at most, never the end of the music. `src/core/picture-pressure.ts` reads the counts.
    pub audio_pressure: Option<AudioPressure>,
}
/// The audio's pressure, cumulative since the engine started (a reader keeps its own baseline; a count that
/// rises is fresh pressure, one that falls is a new engine).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioPressure {
    /// Output overloads: the output device missed a deadline (a click).
    pub overruns: u64,
    /// Notes (and clicks) that reached the renderer after their frame: a note plays at once, a click is skipped.
    pub late_notes: u64,
    /// Input overloads: the input device missed a deadline.
    pub input_overruns: u64,
    /// The longest output callback in the last second, as a share of the buffer's period (1 or more: it took the
    /// whole period, a click).
    pub callback_share: f64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioClock {
    pub time: f64,
    /// The renderer seconds the speakers are playing as this is answered
    /// (output and monitoring delay included), for drawing the playhead;
    /// `null` without a device clock.
    pub heard: Option<f64>,
    pub sample_rate: u32,
    pub held: usize,
    pub leases: usize,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EventKind {
    Midi {
        event: note_core::midi_input::NativeEvent,
        /// The `NativeInput::handle` it came from (version 61).
        device: u32,
    },
    Reset {
        dropped: u64,
    },
    VoiceOn {
        midi: f64,
        owner: String,
        voice: u32,
        velocity: f64,
    },
    VoiceRefused {
        midi: f64,
        owner: String,
    },
    VoiceOff {
        midi: f64,
        owner: String,
        voice: u32,
    },
    LightOn {
        light: u32,
        midi: f64,
        owner: String,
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
    /// A drum hit sounding now (a pattern step, or a pad played live): for
    /// pad and step animation and the scene's hit pulse. Every window gets
    /// every one. A drum hit also lights the scene like a note
    /// (`lightOn`/`lightOff` with owner `drums`).
    Hit {
        /// The General MIDI drum note.
        pad: u8,
        /// 0–1, accent applied.
        velocity: f64,
        /// The voice (0–11, pad order).
        voice: u8,
        /// The step of its lane it came from; `null` for a pad played live.
        step: Option<u8>,
    },
    /// The chord the performer sounds (its names, notes), the plate's lit keys and the voicing step, whenever one of
    /// them changes (version 44). No forms: no chord sounds now.
    Chord {
        chord: note_core::chords::Readout,
    },
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub sequence: u64,
    pub audio_frame: u64,
    pub audio_time: f64,
    pub control_seconds: f64,
    #[serde(flatten)]
    pub kind: EventKind,
}
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct EventReceipts {
    pub received: u64,
    pub voice_on: u64,
    pub voice_off: u64,
    pub light_on: u64,
    pub light_off: u64,
    pub moves: u64,
    pub resets: u64,
    pub dropped: u64,
    pub last_sequence: u64,
    pub last_audio_frame: Option<u64>,
    pub last_control_seconds: Option<f64>,
    pub producer_closed: bool,
    pub fault: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Events {
    pub version: u32,
    #[serde(rename = "closeRequest")]
    pub close_request: Option<u32>,
    pub health: Health,
    pub clock: Option<AudioClock>,
    pub events: Vec<Event>,
    pub receipts: EventReceipts,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Configuration {
    pub tracks: usize,
    pub mixer_strips: Vec<String>,
    pub master_strip: usize,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OutputState {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: String,
    pub device_id: Option<String>,
    pub available: bool,
    pub changing: bool,
    pub error: Option<String>,
    /// What last happened to the output by itself (its device disconnected,
    /// or came back), to say once. `error` is set while it is still lost.
    pub notice: Option<String>,
    /// The Buffer step chosen (128, 256, 512 or 1024).
    pub buffer: u32,
    /// The callback size in use, frames (what the device hands NOTE);
    /// null before its first callback when it runs at its own default.
    pub buffer_frames: Option<u32>,
    /// The size NOTE asked the device for; null: the device refused it and
    /// runs at its own default.
    pub buffer_requested: Option<u32>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct PianoState {
    pub queued: usize,
    pub preparing: usize,
    pub cached: usize,
    pub pending: usize,
    pub loaded: u64,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MusicState {
    pub initialized: bool,
    pub revision: u64,
    pub instrument: String,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, unknown>"))]
    pub preferences: Value,
    pub piano: PianoState,
    /// The scene kept with the open song's mix (`null`: none reported yet).
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, unknown> | null"))]
    pub scene: Option<Value>,
    /// How many songs have opened with a scene of their own: when it moves,
    /// the page shows `scene`.
    #[serde(rename = "sceneOpened")]
    pub scene_opened: u64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClickState {
    pub enabled: bool,
    pub state: ClickMode,
    pub beat: Option<f64>,
    pub count_in: u8,
    pub volume: u8,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ClickMode {
    Off,
    Armed,
    Sounding,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LoopData {
    pub revision: u64,
    pub notes: Arc<[DrawnNote]>,
    pub regions: Arc<[Region]>,
    pub takes: Arc<[Vec<TakeGroup>]>,
    pub instruments: Vec<Option<String>>,
    pub quantize: Vec<f64>,
    /// How far each track's quantize moves a note, 0–1 (version 61).
    pub quantize_strength: Vec<f64>,
    pub document: Option<note_core::loop_format::LoopData>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TransportState {
    pub state: Publication,
    pub position: f64,
    /// The renderer seconds `position` is for, and its beats a second from
    /// there (both 0 while it rests).
    pub at: f64,
    pub rate: f64,
    pub tempo: f64,
    pub pass: Arc<[DrawnNote]>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The newest transport request (`Loop.ticket`) the engine has handled
    /// or refused: the page's "requested" state ends there.
    pub answered: u32,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StorageState {
    pub label: String,
    pub error: Option<String>,
    /// Saved preferences that went back to their defaults as they were read,
    /// in plain words (the page says it once).
    pub notice: Option<String>,
    pub loading: bool,
    pub pending: bool,
    pub needs_decision: bool,
    pub can_retry: bool,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum StateChange {
    Health(Health),
    Configuration(Configuration),
    Music(MusicState),
    Midi(note_core::midi_input::NativeState),
    Output(Option<OutputState>),
    Click(ClickState),
    Loop(Option<LoopData>),
    Transport(Option<TransportState>),
    Storage(StorageState),
    AudioTracks(Option<AudioState>),
    SoundFields(Option<sound::SoundState>),
    /// The instrument library (desktop only; `null` without one).
    Library(Option<LibraryState>),
    /// A dropped recording becoming an instrument (desktop only).
    InstrumentCapture(InstrumentCapture),
    /// The Library's songs: an open under way, an export running (desktop only).
    Songs(SongsState),
    /// The song's drum machine (`null` before the engine's looper is up).
    /// Its playhead is the transport's `state.drums`.
    Drums(Option<DrumState>),
    /// The drum kits the engine plays, in the panel's order: the stock
    /// kits, then the user's.
    DrumKits(Vec<DrumKit>),
    /// The sampler: each pad's sound source, imports, a notice (`null`
    /// before the engine is up).
    DrumSamples(Option<DrumSamplesState>),
    /// The Mixer strips' racks, the Add menu and the saved chains (version
    /// 33; `null` before the engine is up).
    Racks(Option<note_core::rack::RackState>),
}
impl StateChange {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Health(_) => "health",
            Self::Configuration(_) => "configuration",
            Self::Music(_) => "music",
            Self::Midi(_) => "midi",
            Self::Output(_) => "output",
            Self::Click(_) => "click",
            Self::Loop(_) => "loop",
            Self::Transport(_) => "transport",
            Self::Storage(_) => "storage",
            Self::AudioTracks(_) => "audioTracks",
            Self::SoundFields(_) => "soundFields",
            Self::Library(_) => "library",
            Self::InstrumentCapture(_) => "instrumentCapture",
            Self::Songs(_) => "songs",
            Self::Drums(_) => "drums",
            Self::DrumKits(_) => "drumKits",
            Self::DrumSamples(_) => "drumSamples",
            Self::Racks(_) => "racks",
        }
    }
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StateDelta {
    pub version: u32,
    pub revision: u64,
    pub base_revision: u64,
    pub full: bool,
    pub changes: Vec<StateChange>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeterReading {
    pub peak: Option<f64>,
    pub rms: Option<f64>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Meters {
    pub version: u32,
    pub audio_time: f64,
    pub peak: f32,
    pub rms: f32,
    pub strips: Option<Vec<MeterReading>>,
    /// Audio-track input levels (peak dB per track) while the input is open.
    pub inputs: Option<Vec<MeterReading>>,
    /// The drums' strip (post-fader), while metering.
    #[serde(default)]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub drums: Option<MeterReading>,
    /// Audio-track input peak holds (dB per track, `null` for silence)
    /// while the input is open: the highest peak of the last 1.5 s.
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub input_holds: Option<Vec<Option<f64>>>,
    /// The live spectrum of the strip `Message::Spectrum` asked for (version 30), while metering: its third-octave
    /// bands (`SPECTRUM_CENTRES`) as RMS dBFS over the last meter interval, `null` for silence.
    #[serde(default)]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub spectrum: Option<SpectrumReading>,
    /// Final music limiter reduction in dB, positive for attenuation. Absent on older hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub output_reduction_db: Option<f32>,
    /// Insert reduction (positive dB) by rack and unit. The drum and master racks follow all track slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub rack_reductions_db: Option<Vec<Vec<f32>>>,
    /// The song's shared channels, while metering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub shared: Option<Vec<SharedMeterReading>>,
    /// The finished music's loudness since it last started to play (ITU-R BS.1770), while metering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub loudness: Option<LoudnessReading>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LoudnessReading {
    /// Gated, LUFS; none for silence.
    pub integrated: Option<f32>,
    /// The last 3 s, LUFS.
    pub short_term: Option<f32>,
    /// dBTP.
    pub true_peak: Option<f32>,
}
/// A shared channel's meters: after its fader, and its effects' reductions
/// as in [`Meters::rack_reductions_db`].
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SharedMeterReading {
    pub id: u32,
    pub peak: Option<f64>,
    pub rms: Option<f64>,
    pub reductions_db: Vec<f32>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SpectrumReading {
    pub strip: usize,
    pub bands: Vec<Option<f64>>,
}

#[cfg(feature = "typescript")]
pub fn typescript() -> String {
    use ts_rs::{Config, TS};
    let cfg = Config::new().with_large_int("number");
    let mut text = format!("// Generated from Rust. Run node scripts/generate-desktop-protocol.mjs.\nexport const DESKTOP_BRIDGE_VERSION = {VERSION} as const;\nexport const ENGINE_TRACK_COUNT = {} as const;\nexport const EXPORT_STOPPED = {:?} as const;\nexport const EXPORT_RATES = {:?} as const;\nexport const FILM_HEIGHTS = {:?} as const;\nexport const FILM_RATES = {:?} as const;\nexport const SPECTRUM_CENTRES = {:?} as const;\nexport const SONG_FILE_EXTENSION = {:?} as const;\nexport const INSTRUMENT_FILE_EXTENSION = {:?} as const;\n", note_core::config::TRACK_COUNT, EXPORT_STOPPED, EXPORT_RATES, FILM_HEIGHTS, FILM_RATES, SPECTRUM_CENTRES, SONG_FILE_EXTENSION, INSTRUMENT_FILE_EXTENSION);
    // Library files (kits, chains, characters; files/stage3).
    text.push_str(&format!("export const KIT_FILE_EXTENSION = {KIT_FILE_EXTENSION:?} as const;\nexport const CHAIN_FILE_EXTENSION = {CHAIN_FILE_EXTENSION:?} as const;\nexport const CHARACTER_FILE_EXTENSION = {CHARACTER_FILE_EXTENSION:?} as const;\n"));
    macro_rules! declarations { ($($ty:ty),* $(,)?) => { $(text.push_str("export "); text.push_str(&<$ty>::decl(&cfg)); text.push('\n');)* }; }
    declarations!(
        note_core::midi_input::NativeConfiguration,
        note_core::chords::Button,
        note_core::chords::Performance,
        note_core::chords::Rate,
        note_core::chords::bass::Mode,
        note_core::chords::bass::Sound,
        note_core::chords::Settings,
        note_core::chords::Readout,
        note_core::midi_input::NativeDevice,
        note_core::midi_input::NativeInput,
        note_core::midi_input::NativeState,
        note_core::midi_input::NativeEvent,
        note_core::looper::Mode,
        note_core::looper::Phase,
        note_core::looper::Cycle,
        note_core::looper::TrackInfo,
        note_core::looper::Publication,
        note_core::loop_format::TrackKind,
        note_core::looper::SectionOp,
        note_core::signature::TimeSignature,
        note_core::loop_format::AudioClip,
        note_core::loop_format::LoopNote,
        note_core::loop_format::WheelPoint,
        note_core::loop_format::MoveLane,
        note_core::loop_format::FieldSound,
        note_core::loop_format::TrackControls,
        note_core::loop_format::TrackSound,
        note_core::loop_format::SongSound,
        note_core::loop_format::RackUnit,
        note_core::loop_format::Rack,
        note_core::loop_format::RackStrip,
        note_core::loop_format::SharedChannel,
        note_core::loop_format::SharedControl,
        note_core::loop_format::SharedEdit,
        note_core::loop_format::SongRacks,
        note_core::rack::RackAction,
        note_core::rack::RackDisplay,
        note_core::rack::RackParam,
        note_core::rack::RackOption,
        note_core::rack::RackUnitView,
        note_core::rack::RackStripView,
        note_core::rack::RackMenuItem,
        note_core::rack::RackMenuGroup,
        note_core::rack::RackChainInfo,
        note_core::rack::RackState,
        note_core::loop_format::Layer,
        note_core::drum_machine::Mode,
        note_core::drum_machine::Condition,
        note_core::drum_machine::LockParam,
        note_core::drum_machine::Locks,
        note_core::drum_machine::Step,
        note_core::drum_machine::Voice,
        note_core::drum_machine::Lane,
        note_core::drum_machine::Pattern,
        note_core::drum_machine::DrumStrip,
        note_core::drum_machine::StripChange,
        note_core::drum_machine::PadSample,
        note_core::drum_machine::KitVoice,
        note_core::drum_machine::KitSound,
        note_core::drum_machine::KitSource,
        note_core::drum_machine::DrumMachine,
        note_core::drum_machine::DrumView,
        note_core::drum_machine::HitSound,
        note_core::drum_machine::Quantize,
        note_core::drum_machine::StepChange,
        note_core::drum_machine::VoiceChange,
        note_core::drum_machine::LaneChange,
        note_core::drum_machine::PatternChange,
        note_core::drum_machine::DrumEdit,
        note_core::loop_format::LoopData,
        DrawnNote,
        Region,
        note_core::looper::Take,
        TakeGroup,
        note_core::recall::RecallRange,
        note_core::recall::RecallAction,
        note_core::recall::RecallView,
        Message,
        EditNote,
        note_core::looper::ClipNote,
        TimelineAction,
        EditRefusal,
        EditReceipt,
        LoopCapture,
        MusicCapture,
        LoopLoadGuard,
        LoopLoadReceipt,
        CommandReply,
        SessionPhase,
        Health,
        AudioPressure,
        AudioClock,
        EventKind,
        Event,
        EventReceipts,
        Events,
        Configuration,
        OutputState,
        PianoState,
        MusicState,
        ClickMode,
        ClickState,
        LoopData,
        TransportState,
        StorageState,
        StateChange,
        StateDelta,
        MeterReading,
        Meters,
        SpectrumReading,
        SharedMeterReading,
        LoudnessReading,
        AudioSource,
        AudioPeaks,
        AudioTrackState,
        AudioInputDevice,
        AudioInputState,
        AudioLatency,
        AudioTakeState,
        AudioTake,
        AudioRecoveredTake,
        AudioImport,
        AudioTempoOffer,
        AudioTempoAnswer,
        AudioState,
        sound::SoundField,
        sound::SoundAction,
        sound::SoundCharacter,
        sound::SoundPoles,
        sound::InstrumentFields,
        sound::SoundState,
        sound::SoundFieldView,
        sound::SoundParameter,
        sound::SoundDescription,
        LibraryStatus,
        ExportKind,
        ExportRequest,
        FilmOptions,
        FilmJob,
        ExportReceipt,
        LibraryIssue,
        ControlReadout,
        InstrumentControl,
        LibraryInstrument,
        LibraryCharacter,
        LibraryNotice,
        LibraryState,
        InstrumentCapture,
        CaptureStep,
        CaptureOutcome,
        SongStep,
        SongOpening,
        ExportPhase,
        ExportRenders,
        ExportProgress,
        ExportFinish,
        ExportListen,
        ListenRequest,
        ExportOutcome,
        ExportEnded,
        SongsState,
        SongFileSource,
        SongFileSaved,
        SongFileOpened,
        MidiImported,
        InstrumentFileSaved,
        InstrumentFileImported,
        InstrumentDeleted,
        InstrumentDeleteQuestion,
        DrumReceipt,
        DrumState,
        DrumKit,
        DrumSampleAction,
        DrumSampleReceipt,
        DrumPadSource,
        DrumSamplesState,
        LibraryFileKind,
        LibraryFileImported
    );
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn message(json: Value) -> Message {
        serde_json::from_value(json).unwrap()
    }
    #[test]
    fn recall_keeps_only_the_review_the_engine_issued() {
        use note_core::recall::RecallAction;
        use serde_json::json;
        let msg = message(json!({"type":"recall", "action":{"kind":"keep","token":4}}));
        assert!(matches!(msg, Message::Recall { action: RecallAction::Keep { token: 4 } }));
        for extra in [json!({"track":0}), json!({"notes":[]}), json!({"at":0})] {
            let mut action = json!({"kind":"keep", "token":4});
            action.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert!(serde_json::from_value::<Message>(json!({"type":"recall", "action":action})).is_err());
        }
    }
    /// A key and a live pad say how long ago they were played (version 42 for
    /// the pad): the engine records them that much earlier, at most a second.
    #[test]
    fn a_played_input_carries_its_age() {
        let ms = Duration::from_millis;
        let pad = |age: Value| message(serde_json::json!({"type": "drumHit", "pad": 38, "velocity": 0.9, "age": age}));
        assert_eq!(pad(30.0.into()).played_age(), ms(30));
        assert_eq!(pad(9000.0.into()).played_age(), ms(1000), "held to a second");
        assert_eq!(pad(Value::Null).played_age(), Duration::ZERO);
        assert_eq!(pad((-5.0).into()).played_age(), Duration::ZERO);
        assert_eq!(message(serde_json::json!({"type": "drumHit", "pad": 38, "velocity": 0.9})).played_age(), Duration::ZERO);
        let on = message(serde_json::json!({"type": "on", "midi": 60, "velocity": 0.7, "age": 25.0}));
        assert_eq!(on.played_age(), ms(25));
        assert_eq!(message(serde_json::json!({"type": "off", "midi": 60, "age": 40.0})).played_age(), ms(40));
        assert_eq!(message(serde_json::json!({"type": "release"})).played_age(), Duration::ZERO);
    }
}
