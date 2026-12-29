//! Ordinary control thread. Neither the GUI nor the audio callback owns domain state.
use crate::persistence::{Persistence, RecordKind, StorageStatus};
use crate::store_host::{NativeSessionStore, ReadoutPatch, SessionPatch, SessionSnapshot};
use note_core::demo;
use note_native_audio::{
    lifecycle::{Lifecycle, Phase},
    control::{
        Choice, Host, Instruments, OrganSettings, Snapshot, SoundSettings, VisualEvent,
        VisualEventKind,
    },
    device::{Capture, DeviceSession},
    library::Library,
};
use serde_json::{json, Value};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const COMMAND_CAPACITY: usize = 128;
/// How long an ordinary command waits for room in a full queue (the control
/// thread is busy for a moment: a device opening, a take starting). Gestures
/// do not wait: they are skipped, and note-offs use the release lane.
const BACKPRESSURE_WAIT: Duration = Duration::from_millis(750);
/// Storage's last writes after the device has closed, when nobody is left
/// to answer a save decision (a forced close).
const STORAGE_CLOSE_SECONDS: f64 = 3.0;
/// The worker's join waits for the sum of the shutdown stages (see
/// `note_native_audio::lifecycle`), plus a second for the control thread's
/// own turns, so no stage can outlive it.
pub const JOIN_BUDGET: Duration = Duration::from_millis(
    ((note_native_audio::control::FINISH_TAKES_SECONDS
        + note_native_audio::render::DRAIN_SECONDS
        + note_native_audio::control::PIANO_RELEASE_SECONDS
        + STORAGE_CLOSE_SECONDS
        + 1.0)
        * 1000.0) as u64,
);
/// Finite audition bound, not a new production capacity claim. No callback uses it.
const VISUAL_EVENT_CAPACITY: usize = 4096;
#[derive(Clone, Debug, Default)]
pub struct VisualReceipts {
    pub resets: u64,
    pub dropped: u64,
    pub total: u64,
    pub voice_on: u64,
    pub voice_off: u64,
    pub light_on: u64,
    pub light_off: u64,
    pub moves: u64,
    pub last_sequence: u64,
    pub last_audio_frame: Option<u64>,
    pub last_control_seconds: Option<f64>,
    pub closed: bool,
    pub fault: Option<String>,
}
impl VisualReceipts {
    pub fn value(&self) -> Value {
        json!({"resets":self.resets,"dropped":self.dropped,"received":self.total,"voiceOn":self.voice_on,"voiceOff":self.voice_off,
            "lightOn":self.light_on,"lightOff":self.light_off,"moves":self.moves,
            "lastSequence":self.last_sequence,"lastAudioFrame":self.last_audio_frame,
            "lastControlSeconds":self.last_control_seconds,"producerClosed":self.closed,"fault":self.fault})
    }
}
pub struct VisualBatch {
    pub events: Vec<VisualEvent>,
    pub receipts: VisualReceipts,
}
struct VisualInbox {
    receiver: Receiver<VisualEvent>,
    receipts: VisualReceipts,
}
impl VisualInbox {
    fn drain(&mut self) -> VisualBatch {
        let mut events = Vec::new();
        if self.receipts.fault.is_none() {
            for _ in 0..VISUAL_EVENT_CAPACITY {
                let event = match self.receiver.try_recv() {
                    Ok(event) => event,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.receipts.closed = true;
                        break;
                    }
                };
                if self.receipts.last_sequence.checked_add(1) != Some(event.sequence)
                    || !(8000..=192000).contains(&event.sample_rate)
                    || !event.control_seconds.is_finite()
                    || self
                        .receipts
                        .last_audio_frame
                        .is_some_and(|previous| event.audio_frame < previous)
                    || self
                        .receipts
                        .last_control_seconds
                        .is_some_and(|previous| event.control_seconds < previous)
                {
                    self.receipts.fault = Some(format!(
                        "Invalid native visual event ordering at sequence {}.",
                        event.sequence
                    ));
                    break;
                }
                self.receipts.last_sequence = event.sequence;
                self.receipts.last_audio_frame = Some(event.audio_frame);
                self.receipts.last_control_seconds = Some(event.control_seconds);
                // Sequence bounds the sum and every component; never wraps.
                self.receipts.total = event.sequence;
                match event.kind {
                    VisualEventKind::Reset { dropped } => {
                        self.receipts.resets += 1;
                        self.receipts.dropped = dropped;
                    }
                    VisualEventKind::VoiceOn { .. } => self.receipts.voice_on += 1,
                    VisualEventKind::VoiceOff { .. } => self.receipts.voice_off += 1,
                    VisualEventKind::LightOn { .. } => self.receipts.light_on += 1,
                    VisualEventKind::LightOff { .. } => self.receipts.light_off += 1,
                    VisualEventKind::Move { .. } => self.receipts.moves += 1,
                    VisualEventKind::Midi(..)
                    | VisualEventKind::VoiceRefused { .. }
                    | VisualEventKind::Hit { .. }
                    | VisualEventKind::Chord(_) => {}
                }
                events.push(event);
            }
        }
        VisualBatch {
            events,
            receipts: self.receipts.clone(),
        }
    }
}
fn visual_channel() -> (SyncSender<VisualEvent>, Arc<Mutex<VisualInbox>>) {
    let (sender, receiver) = mpsc::sync_channel(VISUAL_EVENT_CAPACITY);
    (
        sender,
        Arc::new(Mutex::new(VisualInbox {
            receiver,
            receipts: VisualReceipts::default(),
        })),
    )
}
/// Every output is session-only. Reading status or synchronising clocks
/// must never open a MIDI port or opt the musician into sharing sound.
#[derive(Clone, Copy, Debug)]
pub enum LinkSetting {
    Status,
    Clock { enabled: bool, sync_start_stop: bool },
    Audio(bool),
    Midi(bool),
}

/// What is asked of Listen…'s excerpts (note_native_audio::preview).
#[derive(Clone, Debug)]
pub enum PreviewAction {
    Load(note_native_audio::bounce::Excerpts),
    Play(usize),
    Stop,
    Close,
}

#[derive(Clone, Debug)]
pub enum Command {
    Link {
        config: LinkSetting,
        reply: SyncSender<Result<Value, String>>,
    },
    OpenDevice,
    /// Turn MIDI on; the ports turned off, and the non-keyboards turned on.
    MidiConnect(Vec<note_core::midi_input::NativeDevice>, Vec<note_core::midi_input::NativeDevice>),
    MidiDisconnect,
    MidiRefresh,
    MidiSwitch(String, bool),
    MidiChannel(note_core::midi_input::NativeDevice, Option<u8>),
    MidiModulation(note_core::midi_input::NativeDevice, u16),
    MidiDisplay(note_core::midi_input::NativeDevice, bool, String),
    MidiVelocity(note_core::midi_input::NativeDevice, Vec<u8>),
    MidiConfigure(note_core::midi_input::NativeConfiguration),
    MidiPanic,
    MidiReset,
    Play,
    Stop,
    On(u8),
    NormalizedOn {
        midi: u8,
        velocity: f64,
    },
    Off(u8),
    /// Play → Chords and Key mode (note_core::chords).
    Chords(note_core::chords::Settings),
    /// A plate key down or up (`tap`: a pointer's press).
    ChordPlate {
        button: note_core::chords::Button,
        down: bool,
        tap: bool,
    },
    PositionedOn {
        midi: u8,
        velocity: f64,
        x: Option<f64>,
        y: Option<f64>,
    },
    Drag {
        midi: u8,
        x: f64,
        y: f64,
        bend: f64,
        voice: u32,
    },
    Bend(f64),
    ReleasePlayer,
    /// The note editor's audition (control/audition_host.rs).
    AuditionOn {
        track: usize,
        midi: u8,
        velocity: f64,
    },
    AuditionOff,
    InjectFault,
    SetMonitor(bool),
    SelectOutput {
        id: Option<String>,
        reply: note_native_audio::device::OutputReply,
    },
    /// Settings → Audio → Buffer (`DeviceSession::set_buffer`).
    SelectBuffer {
        step: u32,
        reply: note_native_audio::device::OutputReply,
    },
    TestOutputSound {
        reply: SyncSender<Result<(), String>>,
    },
    /// With the drag it belongs to, if any: one undo step.
    SetSound(SoundSettings, Option<u64>),
    InitializePreferences(Value),
    SetMixer {
        strip: usize,
        key: note_core::mixer::Key,
        value: f64,
        /// A drag still on the control: one undo step.
        gesture: Option<u64>,
    },
    ResetMixer(Option<usize>),
    SetMetering(bool),
    /// The Mixer display's live spectrum: the strip to analyse, or none.
    SetSpectrum(Option<usize>),
    SetOrgan(OrganSettings),
    /// The scene the page shows, kept with the open song's mix; `chosen`:
    /// the player chose it (an edit of the song), not the page's report of
    /// what it shows on loading or after a song opened with its own.
    SongScene { scene: Value, chosen: bool },
    /// A built-in or a library instrument (by id).
    SelectInstrument(Choice),
    TrackInstrument {
        track: usize,
        instrument: Choice,
    },
    ClickAction(note_core::click_controller::Command),
    Loop(note_core::looper::Command),
    /// The page's transport request: its looper command and its ticket, one
    /// command on the queue. The ticket is answered in the turn the session
    /// takes it, whether the command then runs or is refused there.
    LoopRequest(note_core::looper::Command, u32),
    EditLoop(note_core::timeline_notes::Commit),
    NoteAction {
        revision: u64,
        action: note_core::timeline_notes::NoteAction,
        reply: SyncSender<Result<note_native_audio::control::NoteActionResult, String>>,
    },
    Recall {
        action: note_core::recall::RecallAction,
        reply: SyncSender<Result<note_native_audio::control::RecallResult, String>>,
    },
    CaptureLoop {
        reply: SyncSender<Result<CapturedLoop, String>>,
    },
    CaptureMusic {
        reply: SyncSender<Result<CapturedMusic, String>>,
    },
    /// Listen…'s excerpts: load, sound one, stop or let go.
    Preview {
        action: PreviewAction,
        reply: SyncSender<Result<(), String>>,
    },
    LoadLoop(crate::loop_load::Request),
    /// With the drag it belongs to, if any: one undo step.
    Tempo(f64, Option<u64>),
    CountIn(u8),
    ClickVolume(u8),
    ClickTap,
    RetrySave,
    DiscardSaving,
    Save {
        closing: bool,
        reply: SyncSender<Result<(), String>>,
    },
    ExportMidi {
        revision: u64,
        reply: SyncSender<crate::export::Prepared>,
    },
    TrackKind {
        track: usize,
        kind: note_core::loop_format::TrackKind,
    },
    AudioInput {
        track: usize,
        source: Option<note_native_audio::audio_input::Source>,
        monitor: Option<bool>,
        /// The device pair the track records, by its first channel.
        first_channel: Option<u32>,
        /// Input gain, dB.
        gain_db: Option<f64>,
    },
    /// Clear a track's input clip latch (`None`: every track's).
    AudioClearClip(Option<usize>),
    AudioArm(bool),
    /// Bring audio files onto tracks (`Host::import_audio`).
    AudioImport {
        paths: Vec<std::path::PathBuf>,
        lane: Option<usize>,
        at: f64,
    },
    AudioImportCancel(u64),
    /// A part follows the song's tempo, or keeps its own speed
    /// (`Host::follow_audio_tempo`).
    AudioFollow(usize, bool),
    AudioTempoAnswer(note_native_audio::control::audio_tracks::TempoAnswer),
    AudioDevice(Option<String>),
    AudioRefresh,
    AudioOffset(f64),
    AudioPeaks {
        id: String,
        reply: SyncSender<Option<note_native_audio::control::audio_tracks::Peaks>>,
    },
    /// A library instrument is being deleted: the tracks that play it and
    /// the selection move to the stock Piano (`Host::leave_instrument`);
    /// the reply is the tracks that moved.
    LeaveInstrument {
        id: String,
        reply: SyncSender<Result<Vec<usize>, String>>,
    },
    /// A track's sound as a library definition ("Save sound as
    /// instrument…", `Host::saved_sound`); the track is not changed.
    SavedSound {
        track: usize,
        reply: SyncSender<Result<note_native_audio::control::sound::SavedSound, String>>,
    },
    /// A drum edit; the reply is the looper's answer (`None`: nothing
    /// changed, else the pattern slot or −1) and the loop revision.
    Drum {
        edit: note_core::drum_machine::DrumEdit,
        gesture: Option<u64>,
        expected_revision: Option<u64>,
        reply: SyncSender<Result<(Option<f64>, u64), String>>,
    },
    /// A sampler action (a pad's sample, a user kit); the reply is the
    /// loop revision that shows it and, for a saved kit, its id.
    DrumSample {
        action: note_native_audio::control::DrumSampleAction,
        reply: SyncSender<Result<note_native_audio::control::DrumSampleReceipt, String>>,
    },
    /// Hold or let go of the drum machine's Fill.
    DrumFill(bool),
    /// A Mixer rack edit; the reply is the racks afterwards.
    Rack {
        action: note_core::rack::RackAction,
        gesture: Option<u64>,
        reply: SyncSender<Result<std::sync::Arc<note_core::rack::RackState>, String>>,
    },
    /// A pad played live: it sounds at once and records while recording.
    DrumHit {
        pad: u8,
        velocity: f64,
        quantize: note_core::drum_machine::Quantize,
        strength: f64,
        erase: bool,
    },
    /// A sound-field action; the reply describes its chain afterwards.
    Sound {
        action: note_native_audio::control::sound::SoundAction,
        reply: SyncSender<Result<note_native_audio::control::sound::SoundView, String>>,
    },
}
impl Command {
    fn diagnostic(&self) -> String {
        match self {
            Self::InitializePreferences(_) => "InitializePreferences".into(),
            Self::Loop(note_core::looper::Command::Stop(_)) => "Loop(Stop)".into(),
            Self::Loop(
                command @ (note_core::looper::Command::Record
                | note_core::looper::Command::Play
                | note_core::looper::Command::Undo
                | note_core::looper::Command::Redo
                | note_core::looper::Command::Clear
                | note_core::looper::Command::NewSong
                | note_core::looper::Command::Arm(_)
                | note_core::looper::Command::Mute(_, _)
                | note_core::looper::Command::Solo(_, _)
                | note_core::looper::Command::SetLoop(_)),
            ) => format!("Loop({command:?})"),
            // Never expand imported documents or edit vectors on the music thread.
            Self::Loop(command) => format!("Loop({:?})", std::mem::discriminant(command)),
            Self::EditLoop(commit) => format!(
                "EditLoop(revision={}, notes={})",
                commit.revision,
                commit.edits.len()
            ),
            Self::NoteAction {
                revision, action, ..
            } => format!(
                "NoteAction(revision={}, notes={})",
                revision,
                action.count()
            ),
            Self::LoadLoop(_) => "LoadLoop".into(),
            Self::Drum { .. } => "Drum".into(),
            _ => format!("{self:?}"),
        }
    }
}
/// What a command does when the queue is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backpressure {
    /// Ends sound: the release lane does it without the queue.
    Release,
    /// A gesture whose moment has passed (a strike, a drag position, a
    /// fader move); the next one carries the current value.
    Skip,
    /// Everything else waits for room.
    Wait,
}
impl Backpressure {
    fn of(command: &Command) -> Self {
        match command {
            Command::Off(_) | Command::ReleasePlayer | Command::AuditionOff => Self::Release,
            Command::On(_)
            | Command::NormalizedOn { .. }
            | Command::AuditionOn { .. }
            | Command::PositionedOn { .. }
            | Command::DrumHit { .. }
            | Command::Drag { .. }
            | Command::Bend(_)
            | Command::SetMetering(_)
            | Command::SetSpectrum(_) => Self::Skip,
            _ => Self::Wait,
        }
    }
}
/// Answers a command the session will not run (still starting, closing, or
/// closed), so its caller gets the reason instead of a dropped reply.
fn refuse(command: Command, reason: &str) {
    match command {
        Command::Link { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::SelectOutput { reply, .. } | Command::SelectBuffer { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::TestOutputSound { reply } | Command::Save { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::NoteAction { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::Recall { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::CaptureLoop { reply } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::CaptureMusic { reply } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::Preview { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::Sound { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::Drum { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::DrumSample { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::Rack { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::LeaveInstrument { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::SavedSound { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        Command::LoadLoop(request) => {
            let _ = request.reply.try_send(Err(reason.to_owned()));
        }
        // A read with no error channel: an empty answer, at once.
        Command::AudioPeaks { reply, .. } => {
            let _ = reply.try_send(None);
        }
        Command::ExportMidi { reply, .. } => {
            let _ = reply.try_send(Err(reason.to_owned()));
        }
        _ => {}
    }
}
/// The page's saved preferences at startup (when the data folder's own did
/// not restore). They never stop the session: a field that cannot be used
/// goes back to its default alone, preferences refused whole leave the
/// session on the settings it has, and either is returned as a notice, not
/// a fault. A page saved since the stock suite took over names its
/// instrument by the suite's id (`note-piano`); it reads as the built-in it
/// opens from with no pad move (`persistence::read_preferences`), and the
/// suite takeover selects the suite instrument from it.
pub(crate) fn initialize_preferences(host: &mut Host, value: Value) -> Result<Option<String>, String> {
    // Reloaded frontend pages attach to the existing music owner. Initialization
    // cannot restore defaults over its live instruments, loop or edit history.
    if host.snapshot().settings_restored_at.is_some() {
        return Ok(None);
    }
    // One reader for the page's preferences and the data folder's
    // (`persistence::read_preferences`): a field it cannot use goes back to
    // its default alone, and a stock suite id reads as the built-in it opens
    // from. Anything it still refuses leaves the session's settings as they
    // are: a notice, never a fault.
    match crate::persistence::read_preferences(&value, &host.music_settings()) {
        Ok((settings, notice)) => host.initialize_music_settings(settings).map(|()| notice),
        Err(why) => Ok(Some(format!(
            "{why} NOTE kept its default musical settings; your songs and sounds are unchanged."
        ))),
    }
}
fn prepare_close(host: &mut Host) -> Result<(), String> {
    host.release_player()?;
    host.loop_command(note_core::looper::Command::Stop(String::new()))?;
    host.stop_playback()
}
#[derive(Clone, Debug)]
pub struct CapturedLoop {
    pub arrangement: note_native_audio::control::LoopSnapshot,
    pub settings_revision: u64,
}
#[derive(Clone, Debug)]
pub struct CapturedMusic {
    pub arrangement: CapturedLoop,
    pub preferences: note_core::music_settings::MusicSettings,
    pub song_mix: note_core::song_mix::SongMix,
    pub metronome_on: bool,
    pub muted: bool,
    pub hard_muted: bool,
}
fn capture_loop(host: &Host) -> Result<note_native_audio::control::LoopSnapshot, String> {
    let view = host
        .snapshot()
        .looper
        .ok_or("No native arrangement owner is available.")?;
    validate_capture(view)
}
fn validate_capture(
    view: note_native_audio::control::LoopSnapshot,
) -> Result<note_native_audio::control::LoopSnapshot, String> {
    if view.state.phase.in_pass() {
        return Err("Finish recording before capturing the arrangement.".into());
    }
    Ok(view)
}
fn apply_drum_command(
    host: &mut Host,
    edit: note_core::drum_machine::DrumEdit,
    gesture: Option<u64>,
    expected: Option<u64>,
    restoring: bool,
) -> Result<(Option<f64>, u64), String> {
    if let Some(revision) = expected {
        let current = capture_loop(host)?;
        if restoring || current.revision != revision {
            return Err("The song changed. Read its drums again before applying the pattern.".into());
        }
    }
    host.hand_drum(edit, gesture)
}
// The song open takes its revision here, before saving the outgoing song.
// Commit a coalesced move first so the guard, saved song and immediate
// export all describe the same edit. Refused captures leave a pass alone.
fn prepare_capture(host: &mut Host) -> Result<(), String> {
    if !host.stopped() && host.loop_snapshot().is_some_and(|s| !s.state.phase.in_pass()) {
        host.flush_sound_document()?;
    }
    Ok(())
}
fn capture_music(
    host: &mut Host,
    monitor_enabled: bool,
    hard_muted: bool,
) -> Result<CapturedMusic, String> {
    prepare_capture(host)?;
    let audio = host.snapshot();
    if audio.stopped {
        return Err("The native session is closed.".into());
    }
    let arrangement = validate_capture(
        audio
            .looper
            .ok_or("No native arrangement owner is available.")?,
    )?;
    Ok(CapturedMusic {
        arrangement: CapturedLoop {
            arrangement,
            settings_revision: audio.settings_revision,
        },
        preferences: audio.preferences,
        song_mix: host.song_mix(),
        metronome_on: audio.click.enabled,
        muted: hard_muted || !monitor_enabled,
        hard_muted,
    })
}
fn capture_receipt(host: &mut Host) -> Result<CapturedLoop, String> {
    prepare_capture(host)?;
    Ok(CapturedLoop {
        arrangement: capture_loop(host)?,
        settings_revision: host.settings_revision(),
    })
}
/// A command the session refuses while the saved song is still being read:
/// a take or a pass started then would put music in the looper before the
/// saved song, which the restore must then hold back.
/// How long a closing save waits for the audio take it ended to be written.
const TAKE_FINISH_WAIT: f64 = 1.5;
/// The closing saves due now: every one once no take is being written, and
/// each at its deadline otherwise (recovery places a take that missed it).
fn due_closing_saves<R>(pending: &mut Vec<(f64, R)>, writing: bool, wall: f64) -> Vec<R> {
    let mut due = Vec::new();
    let mut kept = Vec::new();
    for (deadline, reply) in pending.drain(..) {
        if !writing || wall >= deadline {
            due.push(reply);
        } else {
            kept.push((deadline, reply));
        }
    }
    *pending = kept;
    due
}
/// A page's transport request goes on as its plain looper command, with the
/// ticket to answer in this turn.
fn take_request(command: Command) -> (Command, Option<u32>) {
    match command {
        Command::LoopRequest(command, ticket) => (Command::Loop(command), Some(ticket)),
        other => (other, None),
    }
}
fn waits_for_the_saved_song(command: &Command) -> bool {
    matches!(
        command,
        Command::Loop(note_core::looper::Command::Record | note_core::looper::Command::Play)
            | Command::Recall { .. }
    )
}
/// In MIDI Only, Record belongs to the DAW. A Record press during an
/// existing NOTE take still finishes it, even after a monitoring change.
fn blocks_midi_only_take(
    command: &note_core::looper::Command,
    phase: note_core::looper::Phase,
    midi_out: bool,
    monitor: bool,
    link_audio: bool,
) -> bool {
    matches!(command, note_core::looper::Command::Record)
        && midi_out
        && !monitor
        && !link_audio
        && !phase.in_pass()
}
/// Only explicit tempo gestures may change another app's clock: one set or
/// tapped, a file's own taken, or a step of the history with one in it.
fn sets_tempo(command: &Command) -> bool {
    use note_core::looper::Command as Loop;
    matches!(
        command,
        Command::Tempo(..)
            | Command::ClickTap
            | Command::ClickAction(_)
            | Command::AudioTempoAnswer(_)
            | Command::Loop(Loop::Undo | Loop::Redo)
    )
}
/// Only a successful play request or a fresh strike can lift Stop. Editing
/// a pattern (including erasing a pad) must leave the device silent.
fn can_resume_output(command: &Command) -> bool {
    match command {
        Command::NormalizedOn { velocity, .. }
        | Command::PositionedOn { velocity, .. }
        | Command::AuditionOn { velocity, .. }
        | Command::DrumHit { velocity, erase: false, .. } => *velocity > 0.0,
        Command::Play | Command::On(_) | Command::ChordPlate { down: true, .. }
        | Command::Loop(note_core::looper::Command::Play | note_core::looper::Command::Record)
        | Command::ClickAction(note_core::click_controller::Command::Start)
        | Command::Recall { action: note_core::recall::RecallAction::Listen { .. }, .. } => true,
        _ => false,
    }
}
pub(crate) fn pump_midi_input(
    midi: &mut crate::midi::Midi,
    host: &mut Host,
    paused: bool,
    restoring: bool,
) -> Result<(), String> {
    midi.pump(host, paused || restoring)
}
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub ready: bool,
    /// The session is over (closed or failed): filled from the lifecycle by
    /// [`Handle::snapshot`], never written.
    pub done: bool,
    pub error: Option<String>,
    pub audio: Option<Snapshot>,
    pub session: Option<SessionSnapshot>,
    pub monitor_enabled: bool,
    pub monitor_locked: bool,
    pub midi_out_enabled: bool,
    pub link_audio_enabled: bool,
    pub storage: StorageStatus,
    pub midi: note_core::midi_input::NativeState,
    pub output: Option<note_native_audio::device::OutputStatus>,
    /// What went late or was dropped since the session began (atomic
    /// counters read at each publish; `None` before the session runs).
    pub audio_pressure: Option<note_native_audio::device::AudioPressure>,
    /// The Listen… excerpt sounding now (0 as is, 1 warm, 2 loud).
    pub listening: Option<usize>,
}
/// A command and when the session received it (`audio_input::mono_ns`):
/// a played note records at that moment ([`Host::struck`]), however long
/// it waits for the control thread's next turn.
pub(crate) struct Received {
    command: Command,
    at: u64,
}
/// The sending end of the session's command queue: every command is
/// stamped as it arrives, and wakes the control thread's turn.
#[derive(Clone)]
struct Commands(SyncSender<Received>, Waker);
/// Wakes the control thread when something for it arrives (a command, a MIDI
/// packet): between turns it waits for that, or 2 ms at most, instead of
/// sleeping 2 ms whatever comes. Unset until the control thread registers.
#[derive(Clone, Default)]
pub(crate) struct Waker(Arc<std::sync::OnceLock<thread::Thread>>);
impl Waker {
    /// The calling thread is the one woken from now on.
    fn register(&self) {
        let _ = self.0.set(thread::current());
    }
    /// Never blocks or allocates.
    pub(crate) fn wake(&self) {
        if let Some(thread) = self.0.get() {
            thread.unpark();
        }
    }
}
/// The queue is full (the command comes back) or the control thread has gone.
#[derive(Debug)]
enum Refused {
    Full(Command),
    Gone,
}
/// The oldest a played input's own moment may be (the page says how long ago
/// its key event was: see [`SessionHandle::try_send_played`]).
pub const MAX_INPUT_AGE: Duration = Duration::from_millis(1000);
impl Commands {
    fn try_send(&self, command: Command) -> Result<(), Refused> {
        self.try_send_aged(command, Duration::ZERO)
    }
    /// Stamped `age` before it arrived: when it was played, not when the
    /// page could send it (perf-1 F5).
    fn try_send_aged(&self, command: Command, age: Duration) -> Result<(), Refused> {
        let age = age.min(MAX_INPUT_AGE).as_nanos() as u64;
        let at = note_native_audio::audio_input::mono_ns().saturating_sub(age);
        self.0
            .try_send(Received { command, at })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(received) => Refused::Full(received.command),
                mpsc::TrySendError::Disconnected(_) => Refused::Gone,
            })?;
        self.1.wake();
        Ok(())
    }
}
/// The control thread's end of the command queue.
pub(crate) struct Inbox(Receiver<Received>, Waker);
impl Inbox {
    fn try_recv_received(&self) -> Result<Received, TryRecvError> {
        self.0.try_recv()
    }
    #[cfg(test)]
    pub(crate) fn recv(&self) -> Result<Command, mpsc::RecvError> {
        self.0.recv().map(|r| r.command)
    }
    pub(crate) fn try_recv(&self) -> Result<Command, TryRecvError> {
        self.0.try_recv().map(|r| r.command)
    }
    /// The window's tests read the queue this way.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn try_iter(&self) -> impl Iterator<Item = Command> + '_ {
        self.0.try_iter().map(|r| r.command)
    }
}
fn command_channel(capacity: usize) -> (Commands, Inbox) {
    let (sender, receiver) = mpsc::sync_channel(capacity);
    let waker = Waker::default();
    (Commands(sender, waker.clone()), Inbox(receiver, waker))
}
#[derive(Clone)]
pub struct Handle {
    commands: Commands,
    /// The session's one lifecycle (starting, ready, closing, ended); the
    /// shell's close gate, the output worker and the control thread all
    /// read and move this value.
    lifecycle: Lifecycle,
    /// Releases every held player note without using the command queue.
    release_requested: Arc<AtomicBool>,
    loop_load: Arc<Mutex<crate::loop_load::Control>>,
    status: Arc<Mutex<Status>>,
    visuals: Arc<Mutex<VisualInbox>>,
}
impl Handle {
    /// Why the session cannot play, change devices or load now.
    fn require_playing(&self) -> Result<(), String> {
        match self.lifecycle.phase() {
            phase if phase.plays() => Ok(()),
            Phase::Starting => Err("The native session is still starting.".into()),
            _ => Err("The native session is closing.".into()),
        }
    }
    fn require_open(&self) -> Result<(), String> {
        if self.lifecycle.phase().ended() {
            Err("The native session is closing.".into())
        } else {
            Ok(())
        }
    }
    pub fn lifecycle(&self) -> &Lifecycle {
        &self.lifecycle
    }
    /// Link settings live for this desktop session only. Reading status
    /// must never construct a Link instance or start network discovery.
    pub fn request_link(
        &self,
        config: LinkSetting,
    ) -> Result<Receiver<Result<Value, String>>, String> {
        self.require_playing()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands.try_send(Command::Link { config, reply })
            .map_err(|_| "The music session is busy or closed.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_output_test(&self) -> Result<Receiver<Result<(), String>>, String> {
        self.require_playing()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::TestOutputSound { reply })
            .map_err(|_| "The native session is busy or closed. Try testing again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_output_select(
        &self,
        id: Option<String>,
    ) -> Result<Receiver<Result<note_native_audio::device::OutputStatus, String>>, String> {
        self.require_playing()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::SelectOutput { id, reply })
            .map_err(|_| "The native session is busy or closed. Try choosing again.".to_owned())?;
        Ok(receiver)
    }
    /// Choose the Buffer step: answered once the output has reopened.
    pub fn request_output_buffer(
        &self,
        step: u32,
    ) -> Result<Receiver<Result<note_native_audio::device::OutputStatus, String>>, String> {
        self.require_playing()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::SelectBuffer { step, reply })
            .map_err(|_| "The native session is busy or closed. Try choosing again.".to_owned())?;
        Ok(receiver)
    }
    pub fn reserve_loop_load(&self, request_id: String) -> Result<u64, String> {
        let mut control = self
            .loop_load
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.require_playing()?;
        control.admit(request_id)
    }
    pub fn request_loop_load(
        &self,
        generation: u64,
        prepared: crate::loop_load::Prepared,
        guard: note_native_audio::control::LoopLoadGuard,
    ) -> Result<Receiver<Result<note_native_audio::control::LoopLoadReceipt, String>>, String> {
        let (reply, receiver) = mpsc::sync_channel(1);
        let control = self
            .loop_load
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if !control.is_current(generation) || !self.lifecycle.phase().plays() {
            return Err("This arrangement load was canceled, superseded or closed.".into());
        }
        self.commands
            .try_send(Command::LoadLoop(crate::loop_load::Request {
                prepared,
                guard,
                generation,
                reply,
            }))
            .map_err(|_| "The native session is busy or closed. Try opening again.".to_owned())?;
        Ok(receiver)
    }
    pub fn cancel_loop_load_generation(&self, generation: u64) {
        let mut control = self
            .loop_load
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if control.is_current(generation) {
            control.cancel(None);
        }
    }
    pub fn cancel_loop_load(&self, request_id: Option<&str>) -> bool {
        self.loop_load
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .cancel(request_id)
    }
    fn current_loop_load(&self, generation: u64) -> bool {
        self.loop_load
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_current(generation)
    }
    pub fn request_recall(
        &self,
        action: note_core::recall::RecallAction,
    ) -> Result<Receiver<Result<note_native_audio::control::RecallResult, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::Recall { action, reply })
            .map_err(|_| "The native session is busy or closed. Try Recall again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_loop_capture(&self) -> Result<Receiver<Result<CapturedLoop, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::CaptureLoop { reply })
            .map_err(|_| "The native session is busy or closed. Try capturing again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_audio_peaks(
        &self,
        id: String,
    ) -> Result<Receiver<Option<note_native_audio::control::audio_tracks::Peaks>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::AudioPeaks { id, reply })
            .map_err(|_| "The native session is busy. Try again.".to_owned())?;
        Ok(receiver)
    }
    /// Move every track that plays library instrument `id`, and the
    /// selection, to the stock Piano (it is being deleted). The receiver
    /// answers the tracks that moved.
    pub fn request_leave_instrument(&self, id: String) -> Result<Receiver<Result<Vec<usize>, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.admit(Command::LeaveInstrument { id, reply }, BACKPRESSURE_WAIT)
            .map_err(|_| "The native session is busy. Try again.".to_owned())?;
        Ok(receiver)
    }
    /// Track `track`'s sound as a library definition (`Host::saved_sound`).
    pub fn request_saved_sound(
        &self,
        track: usize,
    ) -> Result<Receiver<Result<note_native_audio::control::sound::SavedSound, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.admit(Command::SavedSound { track, reply }, BACKPRESSURE_WAIT)
            .map_err(|_| "The native session is busy. Try again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_sound(
        &self,
        action: note_native_audio::control::sound::SoundAction,
    ) -> Result<Receiver<Result<note_native_audio::control::sound::SoundView, String>>, String>
    {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::Sound { action, reply })
            .map_err(|_| "The native session is busy. Try again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_music_capture(&self) -> Result<Receiver<Result<CapturedMusic, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::CaptureMusic { reply })
            .map_err(|_| "The native session is busy or closed. Try capturing again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_preview(&self, action: PreviewAction) -> Result<Receiver<Result<(), String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::Preview { action, reply })
            .map_err(|_| "The native session is busy or closed. Try again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_drum(
        &self,
        edit: note_core::drum_machine::DrumEdit,
        gesture: Option<u64>,
    ) -> Result<Receiver<Result<(Option<f64>, u64), String>>, String> {
        self.request_drum_at(edit, gesture, None)
    }
    /// A revision-guarded edit is checked on the session thread alongside
    /// keyboard and timeline edits, after earlier commands in the queue.
    pub fn request_drum_at(
        &self,
        edit: note_core::drum_machine::DrumEdit,
        gesture: Option<u64>,
        expected_revision: Option<u64>,
    ) -> Result<Receiver<Result<(Option<f64>, u64), String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.admit(
            Command::Drum {
                edit,
                gesture,
                expected_revision,
                reply,
            },
            BACKPRESSURE_WAIT,
        )
        .map_err(|_| "The native session is busy or closed. Try that edit again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_rack(
        &self,
        action: note_core::rack::RackAction,
        gesture: Option<u64>,
    ) -> Result<Receiver<Result<std::sync::Arc<note_core::rack::RackState>, String>>, String> {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.admit(
            Command::Rack {
                action,
                gesture,
                reply,
            },
            BACKPRESSURE_WAIT,
        )
        .map_err(|_| "The native session is busy or closed. Try that edit again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_drum_sample(
        &self,
        action: note_native_audio::control::DrumSampleAction,
    ) -> Result<Receiver<Result<note_native_audio::control::DrumSampleReceipt, String>>, String>
    {
        self.require_open()?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.admit(Command::DrumSample { action, reply }, BACKPRESSURE_WAIT)
            .map_err(|_| "The native session is busy or closed. Try again.".to_owned())?;
        Ok(receiver)
    }
    pub fn request_audio_import(
        &self,
        paths: Vec<std::path::PathBuf>,
        lane: Option<usize>,
        at: f64,
    ) -> Result<(), String> {
        self.require_open()?;
        self.admit(Command::AudioImport { paths, lane, at }, BACKPRESSURE_WAIT)
            .map_err(|_| "The native session is busy or closed. Try again.".to_owned())
    }
    pub fn request_note_action(
        &self,
        revision: u64,
        action: note_core::timeline_notes::NoteAction,
    ) -> Result<Receiver<Result<note_native_audio::control::NoteActionResult, String>>, String>
    {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .try_send(Command::NoteAction {
                revision,
                action,
                reply,
            })
            .map_err(|_| "The native session is busy or closed. Try that edit again.".to_owned())?;
        Ok(receiver)
    }
    /// Ordered after admitted music commands, with completion after atomic I/O.
    pub fn request_save(&self) -> Result<Receiver<Result<(), String>>, String> {
        self.request_save_mode(false)
    }
    /// Finalize the recording before saving, without yet destroying the device.
    /// (The lifecycle is already Saving: live input is paused.)
    pub fn request_close_save(&self) -> Result<Receiver<Result<(), String>>, String> {
        self.request_save_mode(true)
    }
    fn request_save_mode(&self, closing: bool) -> Result<Receiver<Result<(), String>>, String> {
        let (reply, receiver) = mpsc::sync_channel(1);
        // A save waits for room like any ordinary command: a busy moment
        // must not turn a close into a failed save.
        self.admit(Command::Save { closing, reply }, BACKPRESSURE_WAIT)
            .map_err(|_| "The native session is busy or closed. Please retry saving.".to_owned())?;
        Ok(receiver)
    }
    pub(crate) fn request_export(&self, command: Command) -> Result<(), String> {
        self.commands
            .try_send(command)
            .map_err(|_| "The native session is busy or closed. Please retry export.".into())
    }
    #[cfg(test)]
    pub(crate) fn for_test(capacity: usize) -> (Self, Inbox) {
        let (commands, receiver) = command_channel(capacity);
        let (_visual_sender, visuals) = visual_channel();
        (
            Self {
                commands,
                lifecycle: Lifecycle::default(),
                release_requested: Arc::new(AtomicBool::new(false)),
                loop_load: Arc::new(Mutex::new(crate::loop_load::Control::default())),
                status: Arc::new(Mutex::new(Status::default())),
                visuals,
            },
            receiver,
        )
    }
    /// Fire and forget (the native window's own input): never waits, and a
    /// full queue never ends the session.
    pub fn send(&self, command: Command) {
        let _ = self.admit(command, Duration::ZERO);
    }
    /// The shell's admission receipt. A full queue is a busy moment, never
    /// the end of the session: ordinary commands wait for room (up to
    /// [`BACKPRESSURE_WAIT`]), gestures are skipped, and note-offs fall back
    /// to the release lane.
    pub fn try_send(&self, command: Command) -> Result<(), String> {
        self.try_send_played(command, Duration::ZERO)
    }
    /// [`Self::try_send`] for a played input the page sent `age` after its
    /// key or pointer event: it records where it was played (at most
    /// [`MAX_INPUT_AGE`] back). It sounds now, as any input.
    pub fn try_send_played(&self, command: Command, age: Duration) -> Result<(), String> {
        self.require_open()?;
        self.admit_aged(command, BACKPRESSURE_WAIT, age)
    }
    fn admit(&self, command: Command, wait: Duration) -> Result<(), String> {
        self.admit_aged(command, wait, Duration::ZERO)
    }
    fn admit_aged(&self, command: Command, wait: Duration, age: Duration) -> Result<(), String> {
        // Silence the device even if no command can be admitted right now.
        if matches!(&command, Command::Loop(note_core::looper::Command::Stop(_))
            | Command::LoopRequest(note_core::looper::Command::Stop(_), _)
            | Command::Stop | Command::MidiPanic) {
            self.lifecycle.cut_output();
        }
        let deadline = std::time::Instant::now() + wait;
        let mut command = command;
        loop {
            match self.commands.try_send_aged(command, age) {
                Ok(()) => return Ok(()),
                Err(Refused::Gone) => return Err("The native session has closed.".into()),
                Err(Refused::Full(back)) => match Backpressure::of(&back) {
                    // A note-off must never be lost: release every held
                    // player note through the independent lane instead.
                    Backpressure::Release => {
                        self.release_player();
                        return Ok(());
                    }
                    Backpressure::Skip => {
                        return Err("NOTE is busy for a moment; that gesture was skipped.".into())
                    }
                    Backpressure::Wait if std::time::Instant::now() < deadline => {
                        command = back;
                        thread::sleep(Duration::from_millis(1));
                    }
                    Backpressure::Wait => {
                        return Err("NOTE is busy for a moment. Try that again.".into())
                    }
                },
            }
        }
    }
    /// Ordinary UI consumption: each typed edge appears once, including a full
    /// on/off pair between repaints. No source timestamp is rewritten here.
    pub fn take_visual_events(&self) -> VisualBatch {
        let batch = self
            .visuals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain();
        if batch.receipts.fault.is_some() {
            self.lifecycle.fail();
        }
        batch
    }
    /// Release live input without terminating loop playback or using the input queue.
    pub fn release_player(&self) {
        self.release_requested.store(true, Ordering::Release);
    }
    /// Forced close, without the save gate (see `Lifecycle::close`).
    pub fn close(&self) {
        self.lifecycle.close();
    }
    pub fn snapshot(&self) -> Status {
        let mut status = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // "Is the session over" has one owner, the lifecycle: `done` is
        // read from it, never stored beside it.
        status.done = self.lifecycle.phase().finished();
        status
    }
}
/// The session as a song open drives it ([`crate::songs::Engine`]): the
/// ordered capture, the save barrier, and a guarded load whose answer is the
/// looper's own receipt for that document.
pub struct SongEngine {
    pub handle: Handle,
    pub instruments: note_native_audio::control::Instruments,
    /// The instrument library a song opens against: a track naming a
    /// library instrument whose folder is gone plays the stock Piano
    /// (`library::fallback_missing`). None: songs open as stored.
    pub library: Option<note_native_audio::library::Paths>,
    /// The library instruments the last load found gone and replaced
    /// with the Piano (their ids), for the open's notice.
    pub replaced: Vec<String>,
}
impl SongEngine {
    pub fn new(
        handle: Handle,
        instruments: note_native_audio::control::Instruments,
        library: Option<note_native_audio::library::Paths>,
    ) -> Self {
        Self { handle, instruments, library, replaced: Vec::new() }
    }
    /// The open's notice when instruments the song named were gone, else None.
    pub fn notice(&self) -> Option<String> {
        note_native_audio::library::missing_notice(&self.replaced)
    }
}
impl crate::songs::Engine for SongEngine {
    fn capture(&mut self) -> Result<crate::songs::Guard, String> {
        let captured = self
            .handle
            .request_loop_capture()?
            .recv_timeout(crate::waits::open::CAPTURE)
            .map_err(|_| "The session did not answer. Try opening the song again.".to_owned())??;
        Ok(crate::songs::Guard {
            revision: captured.arrangement.revision,
            settings_revision: captured.settings_revision,
            tempo: captured.arrangement.tempo,
        })
    }
    fn save(&mut self) -> Result<(), String> {
        self.handle
            .request_save()?
            .recv_timeout(crate::waits::open::SAVE)
            .map_err(|_| {
                "The native save did not complete. Your session is still open; retry saving."
                    .to_owned()
            })?
    }
    fn load(
        &mut self,
        document: Option<&Value>,
        tempo: f64,
        guard: crate::songs::Guard,
    ) -> Result<u64, String> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let audio = self
            .handle
            .snapshot()
            .audio
            .ok_or("The native music owner is unavailable.")?;
        // A track naming a library instrument whose folder is gone (it was
        // deleted) opens on the stock Piano.
        self.replaced.clear();
        let fallen;
        let document = match (document, &self.library) {
            (Some(document), Some(paths)) => {
                let mut copy = document.clone();
                self.replaced = note_native_audio::library::fallback_missing(&mut copy, paths);
                fallen = copy;
                Some(&fallen)
            }
            (document, _) => document,
        };
        let request = format!("song-open-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let generation = self.handle.reserve_loop_load(request)?;
        let sent = match document {
            Some(document) => crate::loop_load::Prepared::read(
                document,
                tempo,
                &audio.choice,
                audio.sample_rate,
                &self.instruments,
            )
            // The song's mix opens with it (an old song has none: the
            // session's stays).
            .map(|prepared| prepared.with_mix(document.get("mix"))),
            None => Ok(crate::loop_load::Prepared::empty()),
        }
        .and_then(|prepared| {
            self.handle.request_loop_load(
                generation,
                prepared,
                note_native_audio::control::LoopLoadGuard {
                    revision: guard.revision,
                    settings_revision: guard.settings_revision,
                },
            )
        });
        let receiver = match sent {
            Ok(receiver) => receiver,
            Err(error) => {
                self.handle.cancel_loop_load_generation(generation);
                return Err(error);
            }
        };
        match receiver.recv_timeout(crate::waits::open::LOAD) {
            Ok(Ok(receipt)) => Ok(receipt.revision),
            Ok(Err(error)) => {
                self.handle.cancel_loop_load_generation(generation);
                Err(error)
            }
            Err(_) => {
                // Cancelling takes the lock the looper applies a load under:
                // after it the load has either applied, its receipt already
                // sent, or never will. Read that answer; never guess.
                self.handle.cancel_loop_load_generation(generation);
                match receiver.try_recv() {
                    Ok(Ok(receipt)) => Ok(receipt.revision),
                    _ => Err("The song did not load in time. The song you were in is still open.".into()),
                }
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum SessionMode {
    Audition {
        max_seconds: f64,
    },
    Interactive {
        deadline: Option<f64>,
        record_seconds: Option<f64>,
        hard_muted: bool,
    },
}
impl SessionMode {
    fn interactive(self) -> bool {
        matches!(self, Self::Interactive { .. })
    }
    fn deadline(self) -> Option<f64> {
        match self {
            Self::Audition { max_seconds } => Some(max_seconds),
            Self::Interactive { deadline, .. } => deadline,
        }
    }
}
pub struct Worker {
    pub handle: Handle,
    thread: Option<JoinHandle<Result<Capture, String>>>,
}
pub struct Joined {
    pub joined: bool,
    pub result: Result<Capture, String>,
}
impl Worker {
    pub fn spawn(score: demo::Score, audible: bool, max_seconds: f64) -> Result<Self, String> {
        Self::spawn_mode(score, audible, SessionMode::Audition { max_seconds }, None)
    }
    pub fn spawn_interactive(
        score: demo::Score,
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
        deadline: Option<f64>,
        data_dir: Option<PathBuf>,
    ) -> Result<Self, String> {
        Self::spawn_mode(
            score,
            audible,
            SessionMode::Interactive {
                deadline,
                record_seconds,
                hard_muted,
            },
            data_dir,
        )
    }
    /// [`Self::spawn_interactive`] for the desktop app, which owns one
    /// custom instrument set (`instruments`, shared with the session's host
    /// and the library) and the instrument library, whose changes the
    /// control thread installs live.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_interactive_with_library(
        score: demo::Score,
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
        deadline: Option<f64>,
        data_dir: Option<PathBuf>,
        instruments: Instruments,
        library: Option<Library>,
        songs: crate::songs::Published,
    ) -> Result<Self, String> {
        Self::spawn_owned(
            score,
            audible,
            SessionMode::Interactive {
                deadline,
                record_seconds,
                hard_muted,
            },
            data_dir,
            instruments,
            library,
            Some(songs),
            AfterClose::Bounded,
        )
    }
    fn spawn_mode(
        score: demo::Score,
        audible: bool,
        mode: SessionMode,
        data_dir: Option<PathBuf>,
    ) -> Result<Self, String> {
        Self::spawn_owned(
            score,
            audible,
            mode,
            data_dir,
            Instruments::new(),
            None,
            None,
            AfterClose::WindowAsks,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn spawn_owned(
        score: demo::Score,
        audible: bool,
        mode: SessionMode,
        data_dir: Option<PathBuf>,
        instruments: Instruments,
        library: Option<Library>,
        songs: Option<crate::songs::Published>,
        after_close: AfterClose,
    ) -> Result<Self, String> {
        let (sender, receiver) = command_channel(COMMAND_CAPACITY);
        let (visual_sender, visuals) = visual_channel();
        let handle = Handle {
            commands: sender,
            lifecycle: Lifecycle::starting(),
            release_requested: Arc::new(AtomicBool::new(false)),
            loop_load: Arc::new(Mutex::new(crate::loop_load::Control::default())),
            status: Arc::new(Mutex::new(Status::default())),
            visuals,
        };
        let target = handle.clone();
        // CoreMIDI delivers setup changes on the run loop of the thread that
        // creates the first client. Use the app's event loop, since note-control
        // parks between turns. This opens no ports and leaves MIDI opt-in.
        let discovery = if cfg!(target_os = "macos") && mode.interactive() {
            midir::MidiInput::new("NOTE devices").ok()
        } else {
            None
        };
        let thread = thread::Builder::new().name("note-control".into()).spawn(move || {
            // Every live note start is timed from this thread with a short
            // lead: it is preempted less as user-interactive
            // (note_native_audio::thread_class).
            note_native_audio::thread_class::enter(note_native_audio::thread_class::ThreadClass::Interactive);
            let result = catch_unwind(AssertUnwindSafe(|| run(receiver, visual_sender, &target, score, audible, mode, data_dir, instruments, library, songs, after_close, discovery)))
                .unwrap_or_else(|_| Err("Native control thread panicked; device owner was dropped during unwinding.".into()));
            let mut status = target.status.lock().unwrap_or_else(|e| e.into_inner());
            status.monitor_enabled=false;
            status.output=None;
            if let Err(error) = &result {
                status.ready = false;
                status.audio = None;
                status.session = None;
                status.error = Some(error.clone());
            }
            // The last transition: Closed, or Failed when it ended on an error.
            // (A finite session that ran to its end without a close request
            // closes now, so its lifecycle, which `done` reads, ends too.)
            if result.as_ref().is_ok_and(|capture| capture.report["success"] == true) {
                target.lifecycle.close();
                target.lifecycle.closed();
            } else {
                target.lifecycle.fail();
            }
            drop(status);
            result
        }).map_err(|e| format!("Start control thread: {e}"))?;
        Ok(Self {
            handle,
            thread: Some(thread),
        })
    }
    pub fn join(mut self) -> Joined {
        self.handle.close();
        let Some(thread) = self.thread.take() else {
            return Joined {
                joined: false,
                result: Err("Control thread already joined.".into()),
            };
        };
        let deadline = Instant::now() + JOIN_BUDGET;
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                return Joined { joined: false, result: Err(format!("Control thread did not acknowledge shutdown within {} seconds; ownership is unconfirmed.", JOIN_BUDGET.as_secs())) };
            }
            thread::sleep(Duration::from_millis(2));
        }
        let mut result = thread
            .join()
            .unwrap_or_else(|_| Err("Control thread join failed.".into()));
        // The UI may already be gone. Preserve its post-window tail as receipts,
        // never claim those events were painted. The producer has now dropped.
        let tail = self.handle.take_visual_events();
        let confirmation = self.handle.take_visual_events();
        if let Ok(capture) = &mut result {
            capture.report["window"]["visualLane"] = confirmation.receipts.value();
            capture.report["window"]["visualLane"]["receivedAfterWindow"] =
                json!(tail.events.len() + confirmation.events.len());
            capture.report["window"]["visualLane"]["capacity"] = json!(VISUAL_EVENT_CAPACITY);
            let source_count = capture.report["cleanup"]["visualEvents"]["published"].as_u64();
            let reconciled =
                confirmation.receipts.closed && source_count == Some(confirmation.receipts.total);
            capture.report["window"]["visualLane"]["publishedCountReconciled"] = json!(reconciled);
            let error = confirmation.receipts.fault.as_deref().or(if reconciled {
                None
            } else {
                Some("Native visual queue did not reconcile after control-thread join.")
            });
            if let Some(error) = error {
                capture.report["success"] = json!(false);
                if capture.report["error"].is_null() {
                    capture.report["error"] = json!(error);
                }
            }
        }
        Joined {
            joined: true,
            result,
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.handle.close();
    }
}

/// The Starting phase: waits for the page's OpenDevice and keeps what came
/// before it, in order, to run once the device is open. Past the queue's own
/// capacity a command is refused with a reason rather than dropped.
fn wait_for_open(
    receiver: &Inbox,
    lifecycle: &Lifecycle,
    limit: Duration,
) -> Result<std::collections::VecDeque<Received>, String> {
    let opening = Instant::now();
    let mut early = std::collections::VecDeque::<Received>::new();
    loop {
        if lifecycle.phase().ended() {
            for received in early {
                refuse(received.command, "The native session closed before it started.");
            }
            return Err("Window closed before device startup.".into());
        }
        match receiver.0.recv_timeout(Duration::from_millis(2)) {
            Ok(Received {
                command: Command::OpenDevice,
                ..
            }) => return Ok(early),
            Ok(received) if early.len() < COMMAND_CAPACITY => early.push_back(received),
            Ok(received) => refuse(received.command, "The native session is still starting."),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Window input owner disappeared before startup.".into())
            }
        }
        if opening.elapsed() > limit {
            return Err("Native window did not initialize within thirty seconds.".into());
        }
    }
}
/// Who can answer a save decision once the device has closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterClose {
    /// The native window shows its own Retry / Close without saving dialog.
    WindowAsks,
    /// The desktop shell asked before the close (its gate saved first);
    /// nobody is left to answer, so storage gets a bounded last chance.
    Bounded,
}
#[allow(clippy::too_many_arguments)]
fn run(
    receiver: Inbox,
    visual_sender: SyncSender<VisualEvent>,
    target: &Handle,
    score: demo::Score,
    audible: bool,
    mode: SessionMode,
    data_dir: Option<PathBuf>,
    instruments: Instruments,
    mut library: Option<Library>,
    songs: Option<crate::songs::Published>,
    after_close: AfterClose,
    discovery: Option<midir::MidiInput>,
) -> Result<Capture, String> {
    // Commands that arrive before the page's OpenDevice keep their order and
    // run once the device is open, not dropped without a word.
    let mut early = wait_for_open(&receiver, &target.lifecycle, Duration::from_secs(30))?;
    let mut store = NativeSessionStore::new().map_err(|e| e.to_string())?;
    let interactive = mode.interactive();
    let max_seconds = mode.deadline();
    let mut device = match mode {
        SessionMode::Audition { max_seconds } => DeviceSession::open(audible, max_seconds, None)?,
        SessionMode::Interactive {
            record_seconds,
            hard_muted,
            ..
        } => DeviceSession::open_interactive_with_instruments(
            audible,
            hard_muted,
            record_seconds,
            target.lifecycle.clone(),
            instruments,
        )?,
    };
    // Starting -> Ready (refused if a close arrived while the device opened:
    // the loop then drains at once).
    target.lifecycle.opened();
    // The library loads its recordings at this host's rate.
    if let Some(library) = library.as_mut() {
        library.attach(device.host.snapshot().sample_rate);
    } else if !note_native_audio::control::recorded_piano_allowed() {
        // The standalone preview has no library worker to install stock definitions.
        let piano = note_native_audio::note_instrument::suite("note-piano").unwrap();
        device.host.put_instrument("note-piano", piano)?;
    }
    // Once the stock suite installs, old songs and the old selection open
    // on it (`Host::adopt_suite`), but only after the saved records have
    // restored (`Persistence::admit_suite_adoption`).
    let mut suite_admitted = library.is_none();
    device.host.attach_visual_events(visual_sender)?;
    let bpm = score.bpm;
    if interactive {
        device
            .host
            .set_loop_tempo(note_core::transport::clamp_tempo(bpm))?;
        device
            .host
            .set_count_in(note_core::app_settings::InstrumentDefaults::default().count_in as u8)?;
    }
    let mut score = Some(score);
    if interactive {
        if let Some(dir) = &data_dir {
            if let Some(songs) = songs {
                device.host.set_recording_song_source(move || songs.recording_song())?;
            }
            // Audio takes live next to the autosave, referenced by id.
            if let Err(e) = device.host.set_audio_directory(dir.join("audio")) {
                note_native_audio::report!("NOTE audio takes: {e}");
            }
            // Drum samples beside the takes (content-addressed), user kits
            // beside the songs.
            device.host.set_drum_sample_store(
                dir.join("audio")
                    .join(note_native_audio::drum_sample::SAMPLES_DIR),
            );
            device.host.set_drum_kit_directory(dir.join("drum-kits"));
        }
    }
    let mut persistence = data_dir.map_or_else(Vec::new, |dir| {
        // Both records read closing and discarded from the session's own
        // lifecycle: one owner, whichever dialog decides.
        vec![
            Persistence::start_settings(dir.clone(), &device.host)
                .with_session(target.lifecycle.clone()),
            Persistence::start(dir, &device.host).with_session(target.lifecycle.clone()),
        ]
    });
    // From here a command or a MIDI packet wakes this thread's wait between
    // turns (below).
    receiver.1.register();
    let mut midi = crate::midi::Midi::default().waking(receiver.1.clone(), discovery);
    midi.output_gate = Some(target.lifecycle.clone());
    let mut played = false;
    let mut stop_while_playing = 0;
    let mut input_rows = 0u64;
    let mut events: Vec<Value> = Vec::new();
    let mut error = None;
    // When the drain began (its deadline's clock). Whether the session is
    // draining is the lifecycle's phase, read where it matters.
    let mut drain_since: Option<f64> = None;
    let ended = || target.lifecycle.phase().ended();
    let mut notifications = 0;
    let mut last_publish = -1.0;
    let mut last_note = String::new();
    let mut last_state = None;
    let mut last_instrument = None;
    let mut last_sound = String::from("Glass");
    let mut last_bpm = None;
    let mut last_loading = None;
    let mut saves: Vec<SyncSender<Result<(), String>>> = Vec::new();
    let mut closing_saves: Vec<(f64, SyncSender<Result<(), String>>)> = Vec::new();
    let mut pending_preferences = None;
    let mut loop_loader = crate::loop_load::Loader::default();
    let mut link = crate::link::Link::default();
    let mut midi_out = crate::midi_out::MidiOut::default();
    store
        .update(SessionPatch {
            input_ready: Some(persistence.is_empty()),
            loading: Some(!persistence.is_empty()),
            readout: Some(ReadoutPatch {
                note: String::new(),
                bpm: Some(bpm),
                sound: "Glass".into(),
                key: "Chromatic".into(),
            }),
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
    loop {
        let wall = device.elapsed();
        if let Err(e) = device.pump() {
            error = Some(e);
            break;
        }
        // Library changes install through the live swap; their problems are
        // the library's entries, never this session's error.
        if !ended() {
            if let Some(library) = library.as_mut() {
                library.pump(&mut device.host);
            }
        }
        Persistence::pump_records(&mut persistence, &mut device.host, wall);
        let due = due_closing_saves(&mut closing_saves, device.host.audio_takes_writing(), wall);
        if !due.is_empty() {
            for storage in &mut persistence {
                storage.save(&device.host, wall);
            }
            saves.extend(due);
        }
        // A take left mid-recording by a crash goes back into the open song
        // once that song has loaded (native-audio recovery.rs).
        let storage = Persistence::combined_status(&persistence);
        if interactive && !storage.loading {
            if let Err(e) = device.host.place_recovered_takes_after_restore(storage.error.is_none()) {
                note_native_audio::report!("NOTE recovered takes: {e}");
            }
        }
        if !storage.loading {
            if let Some(value) = pending_preferences.take() {
                match initialize_preferences(&mut device.host, value) {
                    Ok(Some(notice)) => {
                        note_native_audio::report!("NOTE preferences: {notice}");
                        events.push(json!({"kind":"preferences-refused","notice":notice,"wall":wall}));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
        }
        if !suite_admitted {
            suite_admitted = Persistence::admit_suite_adoption(&persistence, &mut device.host);
        }
        let phase = target.lifecycle.phase();
        if phase.ended() && drain_since.is_none() {
            if phase == Phase::Failed {
                error=Some("Native visual event consumer fault; stopped through the independent lifecycle.".into());
            }
            // "Close without saving": storage stops writing now, before
            // anything else drains.
            if target.lifecycle.discarded() {
                for storage in &mut persistence {
                    storage.discard();
                }
            }
            midi_out.panic(&mut device.host);
            if let Err(e) = midi.disconnect(&mut device.host) {
                error.get_or_insert(e);
            }
            loop_loader.cancel(&mut device.host, "The native session is closing.")?;
            if interactive {
                device.fade_for_window_close();
            }
            if let Err(e) = device.host.stop("window-close") {
                error.get_or_insert(e);
                break;
            }
            drain_since = Some(wall);
            if !interactive || events.len() < 4096 {
                events.push(json!({"kind":"close-request","wall":wall,"phase":phase.name()}));
            }
        }
        // The saved song has not been restored yet: a take or a pass started
        // now would make the restore either replace it or be held back.
        let restoring = Persistence::combined_status(&persistence).loading;
        for _ in 0..COMMAND_CAPACITY {
            let next = early
                .pop_front()
                .map_or_else(|| receiver.try_recv_received(), Ok);
            let Received { command, at } = match next {
                Ok(received) => received,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    target.close();
                    break;
                }
            };
            input_rows += 1;
            let (command, ticket) = take_request(command);
            if let Some(ticket) = ticket {
                // Published with this turn's state: the page sees the answer
                // with what the command did (or did not do: refused below).
                device.host.answer_loop(ticket);
            }
            // A pending record request can outlive its window's monitoring
            // snapshot. Answer the ticket above, then refuse before touching
            // the looper, Link or the output gate.
            if let Command::Loop(cmd) = &command {
                if blocks_midi_only_take(
                    cmd,
                    device.host.loop_snapshot()
                        .map_or(note_core::looper::Phase::Empty, |s| s.state.phase),
                    midi_out.enabled(),
                    device.monitor_enabled(),
                    link.audio_enabled(),
                ) {
                    continue;
                }
            }
            if !device.output_available()
                && matches!(
                    &command,
                    Command::On(_)
                        | Command::NormalizedOn { .. }
                        | Command::PositionedOn { .. }
                        | Command::AuditionOn { .. }
                        | Command::DrumHit { .. }
                        | Command::Loop(
                            note_core::looper::Command::Record | note_core::looper::Command::Play
                        )
                )
            {
                // Recheck at the owner: an IPC input can have passed an older
                // availability snapshot just as a physical output disappeared.
                continue;
            }
            if restoring && waits_for_the_saved_song(&command) {
                // Refused at the owner: the page's input_ready says the same.
                refuse(command, "The saved song is still loading. Try again in a moment.");
                continue;
            }
            if let Command::SelectBuffer { step, reply } = command {
                if !target.lifecycle.phase().plays() {
                    let _ = reply.try_send(Err("The native session is closing.".into()));
                } else if let Err(error) = device.set_buffer(step, reply.clone()) {
                    let _ = reply.try_send(Err(error));
                }
                continue;
            }
            if let Command::SelectOutput { id, reply } = command {
                if !target.lifecycle.phase().plays() {
                    let _ = reply.try_send(Err("The native session is closing.".into()));
                } else if let Err(error) = device.select_output(id, reply.clone()) {
                    let _ = reply.try_send(Err(error));
                }
                continue;
            }
            if let Command::TestOutputSound { reply } = command {
                let result = if !target.lifecycle.phase().plays() {
                    Err("The native session is closing.".into())
                } else {
                    device.test_output_sound()
                };
                let _ = reply.try_send(result);
                continue;
            }
            if !interactive || events.len() < 4096 {
                events.push(json!({"kind":"input","command":command.diagnostic(),"wall":wall,"audioTime":device.host.now()}));
            }
            if matches!(command, Command::RetrySave | Command::DiscardSaving) {
                for storage in &mut persistence {
                    match command {
                        Command::RetrySave => storage.retry(wall),
                        Command::DiscardSaving => storage.discard(),
                        _ => unreachable!(),
                    }
                }
                continue;
            }
            if let Command::Save { closing, reply } = command {
                if ended() {
                    let _ = reply.try_send(Err("The native session is closing.".into()));
                } else if persistence.is_empty() {
                    let _ = reply.try_send(Err("Native storage is unavailable.".into()));
                } else {
                    if closing {
                        midi_out.panic(&mut device.host);
                        if let Err(error) = midi
                            .reset(&mut device.host)
                            .and_then(|_| prepare_close(&mut device.host))
                        {
                            let _ = reply.try_send(Err(error));
                            continue;
                        }
                        // The stop just sent ends the audio take, but its
                        // file is still a .partial until the recorder
                        // finishes it: the closing save waits for that
                        // (bounded), without blocking this thread, so the
                        // saved song never names a take not yet on disk.
                        if device.host.audio_takes_writing() {
                            closing_saves.push((wall + TAKE_FINISH_WAIT, reply));
                            continue;
                        }
                    } else if let Err(error) = device.host.flush_sound_document() {
                        let _ = reply.try_send(Err(error));
                        continue;
                    }
                    for storage in &mut persistence {
                        storage.save(&device.host, wall);
                    }
                    saves.push(reply);
                }
                continue;
            }
            if let Command::CaptureLoop { reply } = command {
                let result = if ended() {
                    Err("The native session is closing.".into())
                } else if Persistence::combined_status(&persistence).loading {
                    Err("Your session is still loading. Try capturing again.".into())
                } else {
                    capture_receipt(&mut device.host)
                };
                let _ = reply.try_send(result);
                continue;
            }
            if let Command::CaptureMusic { reply } = command {
                let result = if ended() {
                    Err("The native session is closing.".into())
                } else if Persistence::combined_status(&persistence).loading {
                    Err("Your session is still loading. Try capturing again.".into())
                } else {
                    let monitor = device.monitor_enabled();
                    let muted = device.hard_muted();
                    capture_music(&mut device.host, monitor, muted)
                };
                let _ = reply.try_send(result);
                continue;
            }
            if let Command::LoadLoop(request) = command {
                if ended() || Persistence::combined_status(&persistence).loading {
                    let _ = request
                        .reply
                        .try_send(Err("The native session is closing or restoring.".into()));
                } else {
                    let current = target.current_loop_load(request.generation);
                    loop_loader.begin(&mut device.host, request, wall, current)?;
                }
                continue;
            }
            // Draining is terminal. A later On cannot reopen a released
            // source or extend the shutdown deadline; a request still gets
            // its answer.
            if ended() {
                refuse(command, "The native session is closing.");
                continue;
            }
            let mut starts_audio = can_resume_output(&command);
            let tempo_edit = (link.enabled() && sets_tempo(&command))
                .then(|| crate::link::tempo(&device.host));
            // take_request has already unwrapped LoopRequest (including a ticketed Stop).
            if matches!(&command, Command::MidiPanic | Command::Stop
                | Command::Loop(note_core::looper::Command::Stop(_)))
            {
                midi_out.panic(&mut device.host);
            }
            let result = match command {
                Command::Link { config, reply } => {
                    // A refused route is a settings error, never a reason to end the music session.
                    let result = (|| -> Result<Value, String> {
                        let mut clock = None;
                        match config {
                            LinkSetting::Clock { enabled, sync_start_stop } => {
                                clock = Some((enabled, sync_start_stop));
                            }
                            LinkSetting::Audio(on) => {
                                if on && device.hard_muted() {
                                    return Err("Audio sharing is unavailable in silent mode.".into());
                                }
                                link.set_audio(&mut device.host, on)?;
                            }
                            LinkSetting::Midi(on) => {
                                midi_out.set(&mut device.host, on)?;
                            }
                            LinkSetting::Status => {}
                        }
                        let mut status = link.settings(&mut device.host, &target.lifecycle, clock)?;
                        status["midiOut"] = midi_out.status();
                        Ok(status)
                    })();
                    let _ = reply.try_send(result);
                    Ok(())
                }
                Command::MidiConnect(off, on) => midi.connect(&mut device.host, off, on),
                Command::MidiDisconnect => midi.disconnect(&mut device.host),
                Command::MidiRefresh => midi.rescan(&mut device.host),
                Command::MidiSwitch(id, on) => midi.switch(&mut device.host, &id, on),
                Command::MidiChannel(input, channel) => midi.channel(&mut device.host, &input, channel),
                Command::MidiConfigure(configuration) => {
                    midi.configure(&mut device.host, configuration)
                }
                Command::MidiModulation(input, channels) => {
                    midi.modulation(&input, channels);
                    Ok(())
                }
                Command::MidiDisplay(input, browsing, name) => {
                    midi.display(&input, browsing, &name);
                    Ok(())
                }
                Command::MidiVelocity(input, curve) => midi.velocity(&input, &curve),
                Command::MidiPanic => midi.panic(&mut device.host),
                Command::MidiReset => midi.reset(&mut device.host),
                Command::Play => {
                    if interactive {
                        if matches!(
                            device.host.snapshot().state,
                            demo::State::Playing | demo::State::Loading
                        ) {
                            Ok(())
                        } else {
                            played = true;
                            score
                                .as_ref()
                                .map_or(Ok(()), |score| device.host.start(score.clone()))
                        }
                    } else {
                        played = true;
                        score
                            .take()
                            .map_or(Ok(()), |score| device.host.start(score))
                    }
                }
                // Played notes record when they reached the session.
                Command::On(midi) => device
                    .host
                    .struck(Some(at), |host| host.player_on(midi, 0.72)),
                Command::NormalizedOn { midi, velocity } => device
                    .host
                    .struck(Some(at), |host| host.player_on_normalized(midi, velocity)),
                Command::Off(midi) => device.host.struck(Some(at), |host| host.player_off(midi)),
                Command::Chords(settings) => device.host.configure_chords(settings),
                Command::ChordPlate { button, down, tap } => device
                    .host
                    .struck(Some(at), |host| host.chord_plate(button, down, tap)),
                Command::PositionedOn {
                    midi,
                    velocity,
                    x,
                    y,
                } => device
                    .host
                    .struck(Some(at), |host| host.positioned_on(midi, velocity, x, y)),
                Command::Drag {
                    midi,
                    x,
                    y,
                    bend,
                    voice,
                } => device.host.player_drag(midi, x, y, bend, voice),
                Command::Bend(semitones) => device.host.player_bend(semitones),
                Command::AuditionOn {
                    track,
                    midi,
                    velocity,
                } => device.host.audition_on(track, midi, velocity),
                Command::AuditionOff => device.host.audition_off(),
                Command::ReleasePlayer => midi
                    .reset(&mut device.host)
                    .and_then(|_| device.host.struck(Some(at), |host| host.release_player())),
                Command::Stop => {
                    if interactive {
                        if device.host.snapshot().state == demo::State::Playing {
                            stop_while_playing += 1;
                        }
                        device.host.stop_playback()
                    } else {
                        target.lifecycle.close();
                        drain_since = Some(wall);
                        device.host.stop("user-stop")
                    }
                }
                Command::SetMonitor(enabled) => {
                    if interactive {
                        device.set_monitor(enabled);
                    }
                    Ok(())
                }
                Command::SetSound(settings, gesture) => device.host.hand_voice(settings, gesture),
                Command::InitializePreferences(value) => {
                    if Persistence::combined_status(&persistence).loading {
                        pending_preferences = Some(value);
                        Ok(())
                    } else {
                        initialize_preferences(&mut device.host, value).map(|notice| {
                            if let Some(notice) = notice {
                                note_native_audio::report!("NOTE preferences: {notice}");
                                events.push(json!({"kind":"preferences-refused","notice":notice,"wall":wall}));
                            }
                        })
                    }
                }
                Command::SetMixer {
                    strip,
                    key,
                    value,
                    gesture,
                } => device.host.hand_mixer(strip, key, value, gesture),
                Command::ResetMixer(strip) => device.host.hand_reset_mixer(strip),
                Command::SetMetering(on) => {
                    device.host.set_metering(on);
                    Ok(())
                }
                Command::SetSpectrum(strip) => {
                    device.host.set_spectrum(strip);
                    Ok(())
                }
                command @ (Command::TrackKind { .. }
                | Command::AudioInput { .. }
                | Command::AudioClearClip(_)
                | Command::AudioArm(_)
                | Command::AudioImport { .. }
                | Command::AudioImportCancel(_)
                | Command::AudioFollow(..)
                | Command::AudioTempoAnswer(_)
                | Command::AudioDevice(_)
                | Command::AudioRefresh
                | Command::AudioOffset(_)) => {
                    audio_control(&mut device.host, command);
                    Ok(())
                }
                Command::AudioPeaks { id, reply } => {
                    let _ = reply.try_send(device.host.audio_peaks(&id));
                    Ok(())
                }
                Command::LeaveInstrument { id, reply } => {
                    let _ = reply.try_send(device.host.leave_instrument(&id));
                    Ok(())
                }
                Command::SavedSound { track, reply } => {
                    let _ = reply.try_send(device.host.saved_sound(track));
                    Ok(())
                }
                // A refused action is the caller's answer, not a session fault.
                Command::Sound { action, reply } => {
                    let _ = reply.try_send(device.host.hand_sound(action));
                    Ok(())
                }
                Command::Preview { action, reply } => {
                    let _ = reply.try_send(match action {
                        PreviewAction::Load(excerpts) => device.host.preview_load(excerpts),
                        PreviewAction::Play(index) => device.host.preview_play(index),
                        PreviewAction::Stop => {
                            device.host.preview_stop();
                            Ok(())
                        }
                        PreviewAction::Close => {
                            device.host.preview_close();
                            Ok(())
                        }
                    });
                    Ok(())
                }
                // The player's changes to the mix make the open song's file
                // due (song_mix_host.rs edit_song_mix).
                Command::SetOrgan(settings) => device.host.edit_song_mix(|h| h.set_organ(settings)),
                Command::SongScene { scene, chosen: true } => {
                    device.host.edit_song_mix(|h| h.set_song_scene(&scene))
                }
                Command::SongScene { scene, chosen: false } => device.host.set_song_scene(&scene),
                Command::SelectInstrument(instrument) => device.host.hand_instrument(None, instrument),
                Command::TrackInstrument { track, instrument } => {
                    device.host.hand_instrument(Some(track), instrument)
                }
                Command::ClickAction(command) => device.host.hand_click(command),
                // Transport commands happen when they reached the session,
                // like keys: one that ends held notes (a new record target,
                // the end of a take, a locate) ends them there.
                Command::Loop(command) if link.enabled() => {
                    link.local(&mut device.host, command, at)
                }
                Command::Loop(command) | Command::LoopRequest(command, _) => device
                    .host
                    .struck(Some(at), |host| host.hand_loop(command))
                    .map(|_| ()),
                Command::EditLoop(commit) => device.host.edit_loop(commit).map(|_| ()),
                // A refused drum edit is the caller's answer, not a fault.
                Command::Drum {
                    edit,
                    gesture,
                    expected_revision,
                    reply,
                } => {
                    let result = apply_drum_command(&mut device.host, edit, gesture, expected_revision, restoring);
                    let _ = reply.try_send(result);
                    Ok(())
                }
                // A refused sampler action is the caller's answer too.
                Command::DrumSample { action, reply } => {
                    let _ = reply.try_send(device.host.drum_sample_action(action));
                    Ok(())
                }
                Command::DrumFill(on) => device.host.drum_fill(on),
                Command::Rack {
                    action,
                    gesture,
                    reply,
                } => {
                    let _ = reply.try_send(device.host.rack(action, gesture));
                    Ok(())
                }
                // A pad records where it was heard, like a key.
                Command::DrumHit {
                    pad,
                    velocity,
                    quantize,
                    strength,
                    erase,
                } => device.host.struck(Some(at), |host| {
                    host.drum_hit(pad, velocity, quantize, strength, erase)
                }),
                Command::NoteAction {
                    revision,
                    action,
                    reply,
                } => {
                    let result = device.host.apply_note_action(revision, action);
                    let _ = reply.try_send(result.clone());
                    // Expected edit/admission errors belong to the requester.
                    // Device faults are still detected by the music pump.
                    Ok(())
                }
                Command::Recall { action, reply } => {
                    let answer = device.host.recall(action);
                    // Recall reports refusals to the caller without failing
                    // the session. A stale Listen cannot unmute old tails.
                    starts_audio &= answer.is_ok();
                    let _ = reply.try_send(answer);
                    Ok(())
                }
                Command::ExportMidi { revision, reply } => {
                    let _ = reply.try_send(crate::export::prepare(&device.host, revision));
                    Ok(())
                }
                Command::Tempo(bpm, gesture) => device.host.hand_tempo(bpm, gesture),
                Command::CountIn(bars) => device.host.set_count_in(bars),
                Command::ClickVolume(percent) => device.host.set_click_volume(percent),
                Command::ClickTap => device
                    .host
                    .click_command(note_core::click_controller::Command::Tap)
                    .map(|_| ()),
                Command::RetrySave
                | Command::DiscardSaving
                | Command::Save { .. }
                | Command::LoadLoop(_)
                | Command::CaptureLoop { .. }
                | Command::SelectOutput { .. }
                | Command::SelectBuffer { .. }
                | Command::TestOutputSound { .. }
                | Command::CaptureMusic { .. } => {
                    unreachable!()
                }
                Command::OpenDevice => Ok(()),
                Command::InjectFault => {
                    device.host.port.shared.fail(note_native_audio::render::Fault::Device);
                    Ok(())
                }
            };
            if let Err(e) = result {
                error = Some(e);
                break;
            }
            if let Some(before) = tempo_edit {
                let after = crate::link::tempo(&device.host);
                if before != after {
                    link.local_tempo(after);
                }
            }
            if starts_audio {
                target.lifecycle.resume_output_after(at);
            }
        }
        if target.release_requested.swap(false, Ordering::AcqRel) && !ended() {
            let reset = midi.reset(&mut device.host);
            let release = device.host.release_player();
            if let Err(e) = reset.and(release) {
                error = Some(e);
            }
        }
        if !ended() {
            {
                // Cancellation/admission and final commitment share a short
                // ordinary-thread lock. Close cannot cancel between the final
                // generation check and applying the replacement document.
                let control = target
                    .loop_load
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                // Like every other failure here: end the loop, so the song
                // is still saved below.
                if let Err(e) = loop_loader.poll(&mut device.host, wall, |generation| {
                    control.is_current(generation)
                }) {
                    error = Some(e);
                }
            }
            let output_unavailable = !device.output_available();
            let ready = target.lifecycle.phase().plays() && !output_unavailable
                && !restoring && !loop_loader.loading();
            if link.enabled() {
                if let Err(e) = link.pump(&mut device.host, &target.lifecycle, ready) {
                    error = Some(e);
                }
            }
            if let Err(e) = pump_midi_input(
                &mut midi,
                &mut device.host,
                !target.lifecycle.phase().plays() || output_unavailable,
                Persistence::combined_status(&persistence).loading,
            ) {
                error = Some(e);
            }
            if ready {
                midi_out.pump(&mut device.host);
            } else {
                // A load or device handoff can span many turns. Discard
                // every turn's edges so none can burst out on resume.
                midi_out.panic(&mut device.host);
            }
        }
        if error.is_some() && drain_since.is_none() {
            break;
        }
        if max_seconds.is_some_and(|max| {
            wall >= max - note_native_audio::render::DRAIN_SECONDS.min(max - 1.0)
        }) && drain_since.is_none()
        {
            target.lifecycle.close();
            if let Err(e) = device.host.stop("deadline-stop") {
                error = Some(e);
                break;
            }
            drain_since = Some(wall);
        }
        // What it publishes names the instrument the player will hear: the
        // queued "follow the armed track" runs first.
        if let Err(e) = device.host.settle_selection() {
            error = Some(e);
            break;
        }
        // The full snapshot (mixer, organ, racks, sound fields…) is built
        // only when it is published, below; each turn reads just what it
        // compares (perf-prove 2a).
        let audio = device.host.turn_view();
        let storage_status = Persistence::combined_status(&persistence);
        if !storage_status.pending {
            let result = storage_status.error.clone().map_or(Ok(()), Err);
            for reply in saves.drain(..) {
                let _ = reply.try_send(result.clone());
            }
        }
        let state = if audio.stopped {
            "stopped"
        } else {
            match audio.state {
                demo::State::Idle => "idle",
                demo::State::Loading => "loading",
                demo::State::Playing => "playing",
                demo::State::Finished => "finished",
            }
        };
        let note = note_core::music::sounding_name(&audio.lit_notes).unwrap_or_default();
        let current_bpm = audio.tempo.unwrap_or(bpm);
        if last_state != Some(state)
            || last_note != note
            || last_instrument.as_ref() != Some(&audio.choice)
            || last_bpm != Some(current_bpm)
            || last_loading != Some(storage_status.loading)
        {
            let patch = SessionPatch {
                readout: Some(ReadoutPatch {
                    note: note.clone(),
                    bpm: Some(current_bpm),
                    key: "Chromatic".into(),
                    sound: device.host.choice_name(&audio.choice),
                }),
                played: Some(played),
                input_ready: Some(!audio.stopped && !storage_status.loading),
                loading: Some(storage_status.loading),
                record_status: Some(if drain_since.is_some() {
                    "Draining".into()
                } else {
                    String::new()
                }),
            };
            if let Err(e) = store.update(patch) {
                error = Some(e.to_string());
                break;
            }
            last_state = Some(state);
            last_note = note;
            last_instrument = Some(audio.choice.clone());
            last_sound = device.host.choice_name(&audio.choice);
            last_bpm = Some(current_bpm);
            last_loading = Some(storage_status.loading);
        }
        match store.flush_notifications() {
            Ok(updates) => notifications += updates.len(),
            Err(e) => {
                error = Some(e.to_string());
                break;
            }
        }
        if wall - last_publish >= 1.0 / 60.0 || audio.stopped {
            *target.status.lock().unwrap_or_else(|e| e.into_inner()) = Status {
                ready: true,
                done: false,
                error: error.clone(),
                audio: Some(device.host.snapshot()),
                session: Some(store.snapshot()),
                monitor_enabled: device.monitor_enabled(),
                monitor_locked: device.hard_muted(),
                midi_out_enabled: midi_out.enabled(),
                link_audio_enabled: link.audio_enabled(),
                storage: storage_status,
                midi: midi.snapshot(),
                output: Some(device.output_status()),
                audio_pressure: Some(device.audio_pressure()),
                listening: device.host.preview_playing(),
            };
            last_publish = wall;
        }
        let window_close = interactive && device.host.stop_reason() == "window-close";
        let drained = if window_close {
            device.window_close_drained()
        } else {
            device.host.drained()
        };
        if drained {
            break;
        }
        let overdue = drain_since
            .is_some_and(|start| wall > start + note_native_audio::render::DRAIN_SECONDS);
        // Only a chain's tail still rings (a cathedral, a vinyl surface that is
        // always on): everything else is drained, so the close cuts the tail.
        if !window_close && overdue && device.host.drained_but_tails() {
            break;
        }
        if max_seconds.is_some_and(|max| wall >= max) || overdue {
            error = Some("Native window resource drain exceeded its wall-clock deadline.".into());
            break;
        }
        // Wait for the next command or MIDI packet (it wakes this at once:
        // perf-prove 2a), or 2 ms at most for the clock-driven work. Under a
        // flood (commands left in `early`) the turn waits as it always did.
        if early.is_empty() {
            thread::park_timeout(Duration::from_millis(2));
        } else {
            thread::sleep(Duration::from_millis(2));
        }
    }
    // However the loop ended (a close, a deadline, an error), the session is
    // now draining: nothing new is admitted.
    target.lifecycle.close();
    drop(midi_out);
    drop(link);
    if let Err(e) = midi.disconnect(&mut device.host) {
        error.get_or_insert(e);
    }
    let midi_final = midi.snapshot();
    // Keep the audio-tail drain independent of file I/O. Stop commits any
    // held recording before the immutable final document leaves the audio host.
    if !persistence.is_empty() {
        if let Err(e) = device.host.stop("device-close") {
            error.get_or_insert(e);
        }
    }
    // The user chose "Close without saving" (Decision -> Draining).
    if target.lifecycle.discarded() {
        for storage in &mut persistence {
            storage.discard();
        }
    }
    for storage in &mut persistence {
        storage.flush(&device.host, device.elapsed());
    }
    let mut capture = device.finish(error)?;
    target.lifecycle.flushing();
    capture.report["midi"] = json!(midi_final);
    if !persistence.is_empty() {
        let closing = Instant::now();
        loop {
            let wall = closing.elapsed().as_secs_f64();
            // Nobody can answer a save decision once the device has closed
            // (the close gate saved, or the close was forced): storage gets
            // a bounded last chance, then the close goes ahead and says so.
            if after_close == AfterClose::Bounded && wall > STORAGE_CLOSE_SECONDS {
                let status = Persistence::combined_status(&persistence);
                capture.report["success"] = json!(false);
                capture.report["error"] = json!(format!(
                    "Unsaved changes could not be written before closing: {}",
                    status.error.as_deref().unwrap_or("storage did not finish")
                ));
                for reply in saves.drain(..) {
                    let _ = reply.try_send(Err("NOTE closed before this save finished.".into()));
                }
                break;
            }
            for _ in 0..COMMAND_CAPACITY {
                match receiver.try_recv() {
                    Ok(Command::RetrySave) => {
                        for storage in &mut persistence {
                            storage.retry(wall);
                        }
                    }
                    Ok(Command::DiscardSaving) => {
                        for storage in &mut persistence {
                            storage.discard();
                        }
                    }
                    Ok(Command::Save { reply, .. }) => {
                        for storage in &mut persistence {
                            storage.retry(wall);
                        }
                        saves.push(reply);
                    }
                    // Music input is terminal after the device closes; a
                    // request still gets its answer.
                    Ok(command) => refuse(command, "The native session has closed."),
                    Err(_) => break,
                }
            }
            for storage in &mut persistence {
                storage.pump_closed(wall);
            }
            let storage_status = Persistence::combined_status(&persistence);
            if !storage_status.pending {
                let result = storage_status.error.clone().map_or(Ok(()), Err);
                for reply in saves.drain(..) {
                    let _ = reply.try_send(result.clone());
                }
            }
            {
                let mut status = target.status.lock().unwrap_or_else(|e| e.into_inner());
                status.ready = false;
                status.monitor_enabled = false;
                status.storage = Persistence::combined_status(&persistence);
            }
            let mut all_closed = true;
            for storage in &mut persistence {
                // Poll every owner, including when an earlier one awaits I/O.
                all_closed &= storage.close_if_ready();
            }
            if all_closed {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        for storage in &persistence {
            capture.report[if storage.kind() == RecordKind::Loop {
                "persistence"
            } else {
                "settingsPersistence"
            }] = storage.report();
        }
    } else {
        capture.report["persistence"] = json!({"enabled":false});
        capture.report["settingsPersistence"] = json!({"enabled":false});
    }
    let failed = capture.report["success"] != true;
    capture.report["instruments"]["settingsPersistent"] = json!(
        capture.report["settingsPersistence"]["enabled"] == true
            && capture.report["settingsPersistence"]["savedLatest"] == true
            && capture.report["settingsPersistence"]["readError"].is_null()
            && capture.report["settingsPersistence"]["writeError"].is_null()
    );
    let final_update = store
        .update(SessionPatch {
            input_ready: Some(false),
            loading: Some(false),
            readout: Some(ReadoutPatch {
                note: String::new(),
                bpm: Some(last_bpm.unwrap_or(bpm)),
                key: "Chromatic".into(),
                sound: last_sound.clone(),
            }),
            record_status: Some(if failed { "Device failed" } else { "Finished" }.into()),
            ..Default::default()
        })
        .and_then(|_| store.flush_notifications());
    match final_update {
        Ok(updates) => notifications += updates.len(),
        Err(error) => {
            capture.report["success"] = json!(false);
            capture.report["error"] = json!(error.to_string());
        }
    }
    {
        let mut status = target.status.lock().unwrap_or_else(|e| e.into_inner());
        status.ready = false;
        status.session = Some(store.snapshot());
        if capture.report["success"] != true {
            status.audio = None;
        }
    }
    store.dispose();
    capture.report["kind"] = json!("note-native-window-audition");
    capture.report["scope"] = json!("finite native window; shared store, bus, sequencer, transport, expression, VoiceControl and dry Glass; no website changes");
    capture.report["window"] = json!({"inputEvents":events,"storeNotifications":notifications,"storeDisposed":true,"controlThreadJoined":false});
    if interactive {
        capture.report["kind"] = json!("note-native-window-interactive");
        capture.report["scope"]=json!("continuous native preview; shared music/store/instruments; bounded monitor and diagnostics; incomplete native product");
        capture.report["window"]["interactive"] = json!({"enabled":true,"stopWhilePlaying":stop_while_playing,"inputRows":input_rows,"retainedInputRows":capture.report["window"]["inputEvents"].as_array().map_or(0,Vec::len),"inputTraceLimit":4096,"deadline":max_seconds});
    }
    if capture.report["success"] != true {
        target
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .error = Some(
            capture.report["error"]
                .as_str()
                .unwrap_or("Device failed.")
                .into(),
        );
    }
    Ok(capture)
}

/// Audio-track controls: a refusal is a notice to the performer, never the
/// end of the session (device faults are still detected by the music pump).
fn audio_control(host: &mut Host, command: Command) {
    let result = match command {
        Command::TrackKind { track, kind } => host.set_track_kind(track, kind).map(|_| ()),
        Command::AudioInput {
            track,
            source,
            monitor,
            first_channel,
            gain_db,
        } => first_channel
            .map_or(Ok(()), |first| host.set_audio_input_pair(track, first))
            .and_then(|()| host.set_audio_input(track, source, monitor))
            .and_then(|()| gain_db.map_or(Ok(()), |db| host.set_audio_gain(track, db))),
        Command::AudioClearClip(track) => host.clear_audio_clip(track),
        Command::AudioArm(enabled) => host.arm_audio(enabled),
        Command::AudioImport { paths, lane, at } => host.import_audio(paths, lane, at),
        Command::AudioImportCancel(id) => host.cancel_import(id),
        Command::AudioFollow(index, on) => host.follow_audio_tempo(index, on),
        Command::AudioTempoAnswer(answer) => host.answer_tempo_offer(answer),
        Command::AudioDevice(id) => host.select_audio_input(id),
        Command::AudioRefresh => host.refresh_audio_inputs(),
        Command::AudioOffset(ms) => host.set_audio_offset(ms),
        _ => Ok(()),
    };
    if let Err(reason) = result {
        host.refuse_audio(reason);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_drum_write_cannot_replace_an_intervening_ui_edit() {
        use note_core::drum_machine::DrumEdit;
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let old = capture_loop(&host).unwrap().revision;
        let write = |step| DrumEdit::Toggle { pattern: 0, voice: 0, step };
        let (_, now) = apply_drum_command(&mut host, write(0), None, None, false).unwrap();
        assert!(now > old);
        assert!(apply_drum_command(&mut host, write(1), None, Some(old), false).is_err());
        assert_eq!(capture_loop(&host).unwrap().revision, now);
        assert!(apply_drum_command(&mut host, write(1), None, Some(now), true).is_err());
        assert_eq!(apply_drum_command(&mut host, write(1), None, Some(now), false).unwrap().0, Some(0.0));
        host.stop("guarded-drums-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    /// A refused audio-track control is a notice in the audio state; the
    /// session goes on.
    #[test]
    fn refused_audio_controls_are_notices_not_session_faults() {
        let (mut renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let tracks = renderer.take_tracks().unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.attach_audio_tracks(tracks).unwrap();
        let notice = |host: &Host| host.audio_snapshot().unwrap().notice.unwrap_or_default();
        audio_control(&mut host, Command::AudioOffset(1000.0));
        assert!(notice(&host).contains("latency trim"), "{}", notice(&host));
        audio_control(&mut host, Command::AudioDevice(Some(String::new())));
        assert!(notice(&host).contains("not available"), "{}", notice(&host));
        // Track 1 plays MIDI: no input opens for it.
        audio_control(&mut host, Command::AudioArm(true));
        assert!(notice(&host).contains("audio track"), "{}", notice(&host));
        let state = host.audio_snapshot().unwrap();
        assert!(!state.open && !state.armed);
        assert_eq!(host.port.shared.fault.load(Ordering::Acquire), 0);
        host.stop("audio-refusal-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn capture_keeps_a_pending_pad_move_on_the_outgoing_song() {
        use note_native_audio::control::{sound::{SoundAction, SoundTarget}, LoopLoadGuard};
        let (mut renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        for id in ["note-bells", "note-piano"] {
            host.put_instrument(id, note_native_audio::note_instrument::suite(id).unwrap()).unwrap();
        }
        let song = |id: &str, pad: f64| note_core::loop_format::sanitize_audio(&json!({
            "version":3, "length":4, "instruments":[id,"glass"],
            "layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]}],
            "sound":{"tracks":[{"controls":{"instrument":id,"values":{"pad_x":pad}}},{}]}
        }), note_core::config::TRACK_COUNT).unwrap().into();
        let pad = |capture: &CapturedLoop| {
            let doc = capture.arrangement.document.as_ref().as_ref().unwrap();
            let c = doc.sound.as_ref().unwrap().tracks[0].controls.as_ref().unwrap();
            (c.instrument.clone(), c.values["pad_x"])
        };
        let turn = |host: &mut Host, value| host.sound(SoundAction::Controls {
            target: SoundTarget::Track(0), values: vec![("pad_x".into(), value)],
        }).unwrap();
        let guard = |c: &CapturedLoop| LoopLoadGuard {
            revision: c.arrangement.revision, settings_revision: c.settings_revision,
        };
        host.loop_command(note_core::looper::Command::Load(song("note-bells", 0.20), String::new())).unwrap();
        let mut out = [0.0; 512];
        renderer.output(&mut out, 2, false);
        host.pump(host.now()).unwrap();
        turn(&mut host, 0.55);
        // Capture and open within the same turn, well inside the drag coalescing delay.
        let before = capture_receipt(&mut host).unwrap();
        host.open_song_document(Some(song("note-piano", 0.62)), 120., None, guard(&before)).unwrap();
        let after = capture_receipt(&mut host).unwrap();
        assert_eq!(pad(&after), ("note-piano".into(), 0.62));
        assert_eq!(pad(&before), ("note-bells".into(), 0.55));
        renderer.output(&mut out, 2, false);
        host.pump(host.now()).unwrap();
        turn(&mut host, 0.84);
        let export = capture_music(&mut host, true, true).unwrap();
        assert_eq!(pad(&export.arrangement), ("note-piano".into(), 0.84));
        // A later, genuine edit must still invalidate that guard.
        turn(&mut host, 0.46);
        assert!(host.open_song_document(None, 120., None, guard(&export.arrangement)).is_err());
        assert_eq!(pad(&capture_receipt(&mut host).unwrap()), ("note-piano".into(), 0.46));
        host.stop("pending-gesture-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn ordered_music_capture_retains_preferences_document_and_mute_together() {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        initialize_preferences(
            &mut host,
            json!({"instrument":"rhodes","bpm":137,"countIn":0,"volume":0.6}),
        )
        .unwrap();
        let document=note_core::loop_format::sanitize(&json!({"version":2,"length":4,"instruments":["rhodes","glass"],"layers":[
            {"track":0,"span":[0,4],"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]},
            {"track":1,"span":[0,4],"notes":[{"id":2,"midi":67,"velocity":0.6,"beat":1,"duration":1}]}]}),note_core::config::TRACK_COUNT).unwrap();
        host.loop_command(note_core::looper::Command::Load(
            document.into(),
            String::new(),
        ))
        .unwrap();
        host.set_mixer(0, note_core::mixer::Key::Level, -9.0)
            .unwrap();
        host.click_command(note_core::click_controller::Command::Set(true))
            .unwrap();
        let captured = capture_music(&mut host, false, true).unwrap();
        assert!(captured.metronome_on);
        let preferences = captured.preferences.merge(json!({})).unwrap();
        assert_eq!(preferences["metronomeOn"], json!(false));
        assert_eq!(preferences["bpm"].as_f64(), Some(137.0));
        assert_eq!(preferences["mixer"]["track0"]["level"].as_f64(), Some(-9.0));
        assert_eq!(captured.arrangement.arrangement.tempo, 137.0);
        assert_eq!(
            captured.arrangement.settings_revision,
            host.settings_revision()
        );
        assert!(captured.muted && captured.hard_muted);
        host.set_loop_tempo(151.0).unwrap();
        host.click_command(note_core::click_controller::Command::Set(false))
            .unwrap();
        assert!(captured.metronome_on);
        assert!(!capture_music(&mut host, false, true).unwrap().metronome_on);
        host.set_mixer(0, note_core::mixer::Key::Level, -6.0)
            .unwrap();
        host.loop_command(note_core::looper::Command::Clear)
            .unwrap();
        assert!(host.settings_revision() > captured.arrangement.settings_revision);
        assert_eq!(captured.preferences.merge(json!({})).unwrap(), preferences);
        assert_eq!(
            captured
                .arrangement
                .arrangement
                .document
                .as_ref()
                .as_ref()
                .unwrap()
                .layers
                .len(),
            2
        );
        let playing = capture_music(&mut host, true, false).unwrap();
        assert!(!playing.muted && !playing.hard_muted);
        assert!(
            capture_music(&mut host, true, true).unwrap().muted,
            "The hard-mute lock always wins"
        );
        host.stop("music-capture-test").unwrap();
        assert!(capture_music(&mut host, false, true).is_err());
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn music_capture_refuses_unfinished_recording_and_busy_or_closing_admission_without_panicking()
    {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_count_in(0).unwrap();
        host.loop_command(note_core::looper::Command::Record)
            .unwrap();
        let before = host.snapshot();
        assert!(capture_music(&mut host, false, true)
            .unwrap_err()
            .contains("Finish recording"));
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            before.looper.unwrap().state.state
        );
        host.stop("music-capture-refusal-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
        let (handle, receiver) = Handle::for_test(2);
        handle.try_send(Command::Tempo(137.0, None)).unwrap();
        let capture = handle.request_music_capture().unwrap();
        assert!(handle.request_music_capture().is_err());
        assert!(handle.lifecycle.phase().plays(), "a busy queue never ends the session");
        assert!(matches!(receiver.recv().unwrap(), Command::Tempo(137.0, None)));
        let Command::CaptureMusic { reply } = receiver.recv().unwrap() else {
            panic!("Expected ordered music capture")
        };
        reply.try_send(Err("capture reply".into())).unwrap();
        assert_eq!(capture.recv().unwrap().unwrap_err(), "capture reply");
        handle.close();
        assert!(handle.request_music_capture().is_err());
    }
    #[test]
    fn ordered_loop_capture_is_immutable_nonmutating_and_refuses_unfinished_takes() {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        assert!(capture_loop(&host).unwrap().document.is_none());
        let document = note_core::loop_format::sanitize(&json!({"version":2,"length":4,
            "layers":[{"track":0,"span":[0,4],"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]}]}), note_core::config::TRACK_COUNT).unwrap();
        host.loop_command(note_core::looper::Command::Load(
            document.into(),
            String::new(),
        ))
        .unwrap();
        host.set_loop_tempo(137.0).unwrap();
        let receipt = capture_receipt(&mut host).unwrap();
        host.set_loop_tempo(143.0).unwrap();
        assert_eq!(receipt.arrangement.tempo, 137.0);
        assert!(receipt.settings_revision < host.settings_revision());
        host.set_loop_tempo(137.0).unwrap();
        let captured = capture_loop(&host).unwrap();
        assert_eq!(captured.tempo, 137.0);
        assert_eq!(
            captured.document.as_ref().as_ref().unwrap().layers[0].notes[0].midi,
            60.0
        );
        host.apply_note_action(
            captured.revision,
            note_core::timeline_notes::NoteAction::Delete(vec![1.0]),
        )
        .unwrap();
        assert!(capture_loop(&host).unwrap().document.is_none());
        assert!(capture_loop(&host).unwrap().revision > captured.revision);
        assert_eq!(
            captured.document.as_ref().as_ref().unwrap().layers[0].notes[0].midi,
            60.0
        );
        host.set_count_in(0).unwrap();
        host.loop_command(note_core::looper::Command::Record)
            .unwrap();
        let before = host.snapshot();
        assert!(capture_loop(&host)
            .unwrap_err()
            .contains("Finish recording"));
        let after = host.snapshot();
        assert_eq!(
            after.looper.unwrap().state.state,
            before.looper.unwrap().state.state
        );
        assert_eq!(after.held, before.held);
        host.loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        assert!(
            capture_loop(&host).is_ok(),
            "A refused capture must not poison the owner"
        );
        host.stop("capture-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn capture_admission_is_fifo_bounded_and_does_not_panic_when_busy_or_closing() {
        let (handle, receiver) = Handle::for_test(2);
        handle.try_send(Command::Tempo(137.0, None)).unwrap();
        let capture = handle.request_loop_capture().unwrap();
        assert!(handle.request_loop_capture().is_err());
        assert!(handle.lifecycle.phase().plays(), "a busy queue never ends the session");
        assert!(matches!(receiver.recv().unwrap(), Command::Tempo(137.0, None)));
        let Command::CaptureLoop { reply } = receiver.recv().unwrap() else {
            panic!("Expected capture after tempo")
        };
        reply.try_send(Err("test reply".into())).unwrap();
        assert_eq!(capture.recv().unwrap().unwrap_err(), "test reply");
        handle.close();
        assert!(handle.request_loop_capture().is_err());
    }
    #[test]
    fn preparing_window_close_commits_a_held_recording_once_and_stays_recoverable() {
        use note_native_audio::render::{Renderer, BLOCK};
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_count_in(0).unwrap();
        host.loop_command(note_core::looper::Command::Record)
            .unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        for _ in 0..80 {
            renderer.output(&mut [0.0; BLOCK * 2], 2, false);
            host.pump(host.now()).unwrap();
        }
        prepare_close(&mut host).unwrap();
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.state.state, note_core::looper::Mode::Paused);
        assert_eq!(view.notes.len(), 1);
        assert!(view.notes[0].duration > 0.5);
        assert_eq!(host.snapshot().held, 0);
        prepare_close(&mut host).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 1);
        host.loop_command(note_core::looper::Command::Play).unwrap();
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            note_core::looper::Mode::Playing
        );
        host.stop("close-prepare-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    /// A page may save its instrument as the suite's
    /// `note-piano`; the shared reader admits built-in ids only, so the
    /// session would die at startup whenever the data folder's own settings had
    /// not restored ("Saved musical preferences are outside the supported
    /// controls"). A suite id reads as the built-in it opens from, and
    /// preferences still refused are a notice: the defaults stay, nothing
    /// stops.
    #[test]
    fn a_page_saved_on_the_suite_opens_and_refused_preferences_are_a_notice() {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let notice = initialize_preferences(
            &mut host,
            json!({"instrument":"note-piano","bpm":114,"instrumentSounds":{"piano":{"reverb":0.3}}}),
        )
        .unwrap();
        assert_eq!(notice, None);
        assert_eq!(host.music_settings().instrument, "piano");
        assert_eq!(host.music_settings().bpm, 114.0);
        host.stop("suite-preferences-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
        // Each suite id reads as the built-in it opens from with no pad move
        // (the Piano as the Grand, not the Felt), else the first.
        for (suite, builtin) in [
            ("note-piano", "piano"),
            ("note-electric-piano", "rhodes"),
            ("note-organ", "organ"),
            ("note-bells", "vibraphone"),
            ("note-waves", "waves"),
        ] {
            let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
            let mut host = Host::interactive(port, 48000, None).unwrap();
            assert_eq!(initialize_preferences(&mut host, json!({"instrument": suite})).unwrap(), None, "{suite}");
            assert_eq!(host.music_settings().instrument, builtin, "{suite}");
            host.stop("suite-preferences-test").unwrap();
            drop(renderer);
            host.after_device_drop().unwrap();
        }

        // An instrument it cannot use goes back to its default alone, with a
        // notice; the tempo is kept; the session goes on.
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let before = host.music_settings();
        let notice = initialize_preferences(&mut host, json!({"instrument":"theremin","bpm":114}))
            .expect("refused preferences are not a fault");
        assert!(notice.unwrap().contains("instrument"));
        assert_eq!(host.music_settings().instrument, before.instrument);
        assert_eq!(host.music_settings().bpm, 114.0);
        host.stop("refused-preferences-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn reloaded_frontend_initialization_preserves_an_existing_music_owner() {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        initialize_preferences(&mut host, json!({"instrument":"rhodes", "bpm":100})).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        initialize_preferences(&mut host, json!({"instrument":"piano", "bpm":200})).unwrap();
        assert_eq!(host.music_settings().instrument, "rhodes");
        assert_eq!(host.music_settings().bpm, 100.0);
        host.stop("reload-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    #[test]
    fn a_saved_arrangement_without_preferences_is_not_overwritten_by_web_defaults() {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let data = note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,
            "layers":[{"track":0,"notes":[{"midi":60,"velocity":0.7,"beat":0,"duration":1}]}]}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap();
        host.loop_command(note_core::looper::Command::Load(data.into(), String::new()))
            .unwrap();
        host.set_loop_tempo(137.0).unwrap();
        initialize_preferences(&mut host, json!({"instrument":"piano", "bpm":200})).unwrap();
        assert_eq!(host.music_settings().bpm, 137.0);
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 1);
        host.loop_command(note_core::looper::Command::Clear)
            .unwrap();
        assert!(
            host.snapshot().settings_restored_at.is_some(),
            "Clearing the song must not reset frontend initialization"
        );
        host.stop("bootstrap-arrangement-test").unwrap();
        drop(renderer);
        host.after_device_drop().unwrap();
    }
    /// What reaches Link: the tempo set by hand, and its Undo and Redo.
    #[test]
    fn an_undone_tempo_reaches_link_as_a_typed_one_does() {
        use note_core::looper::Command as Loop;
        for command in [
            Command::Tempo(120.0, None),
            Command::Loop(Loop::Undo),
            Command::Loop(Loop::Redo),
        ] {
            assert!(sets_tempo(&command));
        }
        assert!(!sets_tempo(&Command::Loop(Loop::Play)));
    }
    #[test]
    fn drum_erasure_and_zero_velocity_cannot_resume_output() {
        let pad = |erase, velocity| Command::DrumHit {
            pad: 36,
            velocity,
            quantize: note_core::drum_machine::Quantize::Sixteenth,
            strength: 1.0,
            erase,
        };
        assert!(can_resume_output(&pad(false, 0.8)));
        assert!(!can_resume_output(&pad(true, 0.8)));
        assert!(!can_resume_output(&pad(false, 0.0)));
        assert!(!can_resume_output(&Command::NormalizedOn { midi: 60, velocity: 0.0 }));
        assert!(!can_resume_output(&Command::SetMonitor(true)));
    }
    #[test]
    fn stop_cuts_output_before_queue_admission_and_rejects_stale_play() {
        use note_core::looper::Command as Loop;
        let (handle, inbox) = Handle::for_test(1);
        handle.try_send(Command::Loop(Loop::Play)).unwrap();
        handle.send(Command::LoopRequest(Loop::Stop(String::new()), 23));
        assert!(handle.lifecycle.output_cut());
        let old = inbox.try_recv_received().unwrap();
        handle.lifecycle.resume_output_after(old.at);
        assert!(handle.lifecycle.output_cut());
        handle.try_send(Command::Loop(Loop::Play)).unwrap();
        handle.lifecycle.resume_output_after(inbox.try_recv_received().unwrap().at);
        assert!(!handle.lifecycle.output_cut());
        handle.try_send(Command::Loop(Loop::Stop(String::new()))).unwrap();
        assert!(handle.lifecycle.output_cut());
    }
    #[test]
    fn midi_only_refuses_new_takes_and_overdubs() {
        use note_core::looper::{Command as Loop, Phase as P};
        let (command, ticket) = take_request(Command::LoopRequest(Loop::Record, 7));
        assert_eq!(ticket, Some(7));
        let Command::Loop(record) = command else {
            panic!("expected a looper command")
        };
        for phase in [P::Empty, P::Paused, P::Playing] {
            assert!(blocks_midi_only_take(&record, phase, true, false, false));
            // Local mute alone, NOTE + MIDI, and MIDI + Mix all permit takes.
            assert!(!blocks_midi_only_take(&record, phase, false, false, false));
            assert!(!blocks_midi_only_take(&record, phase, true, true, false));
            assert!(!blocks_midi_only_take(&record, phase, true, false, true));
        }
    }
    #[test]
    fn midi_only_preserves_active_takes_and_playback_controls() {
        use note_core::looper::{Command as Loop, Phase as P};
        for phase in [P::CountIn, P::Waiting, P::Recording, P::Overdubbing] {
            assert!(!blocks_midi_only_take(&Loop::Record, phase, true, false, false));
        }
        for command in [
            Loop::Play,
            Loop::PlayAt(1.0),
            Loop::Stop(String::new()),
            Loop::Finish(String::new()),
        ] {
            assert!(!blocks_midi_only_take(&command, P::Playing, true, false, false));
        }
    }
    #[test]
    fn record_and_play_wait_for_the_saved_song() {
        use note_core::looper::Command as Loop;
        assert!(waits_for_the_saved_song(&Command::Loop(Loop::Record)));
        // A closing save waits while the take it ended is
        // still being written, until it is written or its deadline passes.
        let mut pending = vec![(1.5, 'a'), (2.0, 'b')];
        assert!(due_closing_saves(&mut pending, true, 1.0).is_empty());
        assert_eq!(due_closing_saves(&mut pending, true, 1.6), ['a']);
        assert_eq!(due_closing_saves(&mut pending, false, 1.7), ['b']);
        assert!(pending.is_empty());
        assert!(waits_for_the_saved_song(&Command::Loop(Loop::Play)));
        for other in [Loop::Stop(String::new()), Loop::Clear, Loop::Undo] {
            assert!(!waits_for_the_saved_song(&Command::Loop(other)));
        }
        assert!(!waits_for_the_saved_song(&Command::Off(60)));
        // A page's request is refused there as its command is, and answered.
        let (command, ticket) = take_request(Command::LoopRequest(Loop::Record, 7));
        assert!(waits_for_the_saved_song(&command));
        assert_eq!(ticket, Some(7));
        assert_eq!(take_request(Command::Loop(Loop::Play)).1, None);
    }
    /// A played key the page sends late says how long ago it was played:
    /// it is stamped then (perf-1 F5), never more than a second back.
    #[test]
    fn a_played_note_is_stamped_when_its_key_was_pressed() {
        let (handle, inbox) = Handle::for_test(4);
        // The monotonic clock may be young in a test process: wait until a
        // second has passed on it, so the stamps below cannot go under 0.
        while note_native_audio::audio_input::mono_ns() < 1_200_000_000 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let ms = 1_000_000;
        let before = note_native_audio::audio_input::mono_ns();
        handle.try_send_played(Command::On(60), Duration::from_millis(30)).unwrap();
        let after = note_native_audio::audio_input::mono_ns();
        let Received { at, .. } = inbox.try_recv_received().unwrap();
        assert!((before - 30 * ms..=after - 30 * ms).contains(&at), "{before} {at} {after}");
        handle.try_send_played(Command::Off(60), Duration::from_secs(9)).unwrap();
        let now = note_native_audio::audio_input::mono_ns();
        let Received { at, .. } = inbox.try_recv_received().unwrap();
        assert!(now - at >= 1000 * ms && now - at < 1100 * ms, "clamped to a second: {}", now - at);
    }
    /// Keys are stamped as they reach the session, not when its control
    /// thread next looks (up to a poll and a pump later).
    #[test]
    fn commands_are_stamped_when_they_arrive() {
        let (handle, inbox) = Handle::for_test(4);
        let before = note_native_audio::audio_input::mono_ns();
        handle.send(Command::On(60));
        let after = note_native_audio::audio_input::mono_ns();
        std::thread::sleep(Duration::from_millis(5));
        let Received { command, at } = inbox.try_recv_received().unwrap();
        assert!(matches!(command, Command::On(60)));
        assert!(
            (before..=after).contains(&at),
            "{before} <= {at} <= {after}"
        );
        // A full queue still refuses.
        for _ in 0..4 {
            handle.commands.try_send(Command::Off(60)).unwrap();
        }
        assert!(handle.commands.try_send(Command::Off(61)).is_err());
    }
    /// A full queue (the control thread busy for a moment) does not end the
    /// session: note-offs go through the release lane, gestures are skipped
    /// with a reason, ordinary commands wait for room, and the session stays
    /// Ready.
    #[test]
    fn a_full_queue_is_a_busy_moment_not_the_end_of_the_session() {
        let (handle, inbox) = Handle::for_test(1);
        handle.try_send(Command::On(60)).unwrap();
        assert!(handle.try_send(Command::Off(60)).is_ok());
        assert!(
            handle.release_requested.load(Ordering::Acquire),
            "a note-off that cannot queue releases through the independent lane"
        );
        let skipped = handle.try_send(Command::On(64)).unwrap_err();
        assert!(skipped.contains("busy"), "{skipped}");
        handle.send(Command::Drag {
            midi: 60,
            x: 0.5,
            y: 0.5,
            bend: 0.0,
            voice: 1,
        });
        assert_eq!(handle.lifecycle.phase(), Phase::Ready);
        // The control thread frees a slot a moment later: an ordinary
        // command waits for it instead of failing.
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            let first = inbox.recv().unwrap();
            let second = inbox.recv().unwrap();
            (first, second, inbox)
        });
        handle.try_send(Command::Tempo(120.0, None)).unwrap();
        let (first, second, _inbox) = reader.join().unwrap();
        assert!(matches!(first, Command::On(60)));
        assert!(matches!(second, Command::Tempo(120.0, None)));
        assert_eq!(handle.lifecycle.phase(), Phase::Ready);
        assert!(handle.try_send(Command::On(67)).is_ok(), "input resumes");
        // With nobody reading, an ordinary command gives up with a reason.
        let started = Instant::now();
        let busy = handle.try_send(Command::Tempo(121.0, None)).unwrap_err();
        assert!(busy.contains("busy"), "{busy}");
        assert!(started.elapsed() >= BACKPRESSURE_WAIT);
        assert_eq!(handle.lifecycle.phase(), Phase::Ready);
    }
    #[test]
    fn lifecycle_release_has_capacity_independent_of_the_command_backlog() {
        let (handle, _receiver) = Handle::for_test(1);
        handle.send(Command::On(60));
        handle.release_player();
        assert!(handle.release_requested.load(Ordering::Acquire));
        assert_eq!(handle.lifecycle.phase(), Phase::Ready);
    }
    /// Commands sent before the page's OpenDevice run, in order, once the
    /// device is open; past the queue's capacity a request is refused with a
    /// reason.
    #[test]
    fn commands_before_open_device_keep_their_order() {
        let (handle, inbox) = Handle::for_test(COMMAND_CAPACITY + 8);
        handle.send(Command::InitializePreferences(json!({"bpm":90})));
        handle.send(Command::MidiRefresh);
        handle.send(Command::OpenDevice);
        handle.send(Command::Tempo(90.0, None));
        let early = wait_for_open(&inbox, &handle.lifecycle, Duration::from_secs(1)).unwrap();
        assert_eq!(early.len(), 2);
        assert!(matches!(early[0].command, Command::InitializePreferences(_)));
        assert!(matches!(early[1].command, Command::MidiRefresh));
        assert!(matches!(inbox.try_recv(), Ok(Command::Tempo(..))));
        for _ in 0..COMMAND_CAPACITY {
            handle.send(Command::MidiRefresh);
        }
        let (reply, answer) = mpsc::sync_channel(1);
        handle.send(Command::CaptureLoop { reply });
        handle.send(Command::OpenDevice);
        let early = wait_for_open(&inbox, &handle.lifecycle, Duration::from_secs(1)).unwrap();
        assert_eq!(early.len(), COMMAND_CAPACITY);
        assert!(answer.try_recv().unwrap().unwrap_err().contains("starting"));
        handle.close();
        assert!(wait_for_open(&inbox, &handle.lifecycle, Duration::from_secs(1)).is_err());
    }
    /// A request the session will not run (closing, closed) gets the reason,
    /// not a dropped reply that reads as "not acknowledged".
    #[test]
    fn refused_requests_are_answered_with_the_reason() {
        let (reply, answer) = mpsc::sync_channel(1);
        refuse(
            Command::NoteAction {
                revision: 1,
                action: note_core::timeline_notes::NoteAction::Delete(vec![1.0]),
                reply,
            },
            "The native session is closing.",
        );
        assert_eq!(
            answer.try_recv().unwrap().unwrap_err(),
            "The native session is closing."
        );
        let (reply, answer) = mpsc::sync_channel(1);
        refuse(Command::Save { closing: false, reply }, "closed");
        assert_eq!(answer.try_recv().unwrap().unwrap_err(), "closed");
        let (reply, answer) = mpsc::sync_channel(1);
        refuse(Command::AudioPeaks { id: "a".into(), reply }, "closed");
        assert!(answer.try_recv().unwrap().is_none());
    }
    /// The join waits as long as the stages can take: giving up sooner would
    /// report "unconfirmed" while the thread still holds the device.
    #[test]
    fn the_join_budget_outlasts_every_shutdown_stage() {
        let stages = note_native_audio::control::FINISH_TAKES_SECONDS
            + note_native_audio::render::DRAIN_SECONDS
            + note_native_audio::control::PIANO_RELEASE_SECONDS
            + STORAGE_CLOSE_SECONDS;
        assert!(JOIN_BUDGET.as_secs_f64() > stages, "{JOIN_BUDGET:?} vs {stages}");
    }
    fn event(sequence: u64, frame: u64, wall: f64) -> VisualEvent {
        VisualEvent {
            sample_rate: 48000,
            sequence,
            audio_frame: frame,
            control_seconds: wall,
            kind: VisualEventKind::LightOff {
                light: 1,
                midi: 60.0,
            },
        }
    }
    #[test]
    fn visual_inbox_keeps_each_edge_across_idle_and_producer_close() {
        let (sender, inbox) = visual_channel();
        assert!(inbox.lock().unwrap().drain().events.is_empty());
        sender.send(event(1, 128, 0.1)).unwrap();
        sender.send(event(2, 128, 0.1)).unwrap();
        let first = inbox.lock().unwrap().drain();
        assert_eq!(first.events.len(), 2);
        assert_eq!(first.events[0].audio_frame, 128);
        assert_eq!(first.receipts.last_sequence, 2);
        assert!(inbox.lock().unwrap().drain().events.is_empty());
        sender.send(event(3, 512, 0.4)).unwrap();
        drop(sender);
        let tail = inbox.lock().unwrap().drain();
        assert_eq!(tail.events.len(), 1);
        assert_eq!(tail.receipts.total, 3);
        assert!(tail.receipts.closed);
        assert!(tail.receipts.fault.is_none());
        assert!(inbox.lock().unwrap().drain().events.is_empty());
    }
    #[test]
    fn visual_inbox_returns_valid_prefix_then_faults_without_reconstruction() {
        let (sender, inbox) = visual_channel();
        sender.send(event(1, 256, 0.1)).unwrap();
        sender.send(event(3, 512, 0.2)).unwrap();
        let first = inbox.lock().unwrap().drain();
        assert_eq!(first.events.len(), 1);
        assert_eq!(first.receipts.last_sequence, 1);
        assert!(first.receipts.fault.is_some());
        sender.send(event(4, 640, 0.3)).unwrap();
        assert!(inbox.lock().unwrap().drain().events.is_empty());
    }
    #[test]
    fn visual_inbox_rejects_backward_source_clocks_and_drains_exact_capacity_tail() {
        for bad in [
            event(2, 127, 0.1),
            event(2, 128, 0.09),
            event(2, 128, f64::NAN),
        ] {
            let (sender, inbox) = visual_channel();
            sender.send(event(1, 128, 0.1)).unwrap();
            sender.send(bad).unwrap();
            assert!(inbox.lock().unwrap().drain().receipts.fault.is_some());
        }
        let (sender, inbox) = visual_channel();
        for i in 1..=VISUAL_EVENT_CAPACITY {
            sender.send(event(i as u64, 128, 0.1)).unwrap();
        }
        drop(sender);
        let full = inbox.lock().unwrap().drain();
        assert_eq!(full.events.len(), VISUAL_EVENT_CAPACITY);
        let terminal = inbox.lock().unwrap().drain();
        assert!(terminal.events.is_empty());
        assert!(terminal.receipts.closed);
        assert_eq!(terminal.receipts.total, VISUAL_EVENT_CAPACITY as u64);
    }

    #[test]
    fn visual_consumer_fault_fails_the_session_and_cannot_be_downgraded() {
        let (commands, _receiver) = command_channel(1);
        let (sender, visuals) = visual_channel();
        let handle = Handle {
            commands,
            lifecycle: Lifecycle::default(),
            release_requested: Arc::new(AtomicBool::new(false)),
            loop_load: Arc::new(Mutex::new(crate::loop_load::Control::default())),
            status: Arc::new(Mutex::new(Status::default())),
            visuals,
        };
        sender.send(event(2, 128, 0.1)).unwrap();
        assert!(handle.take_visual_events().receipts.fault.is_some());
        assert_eq!(handle.lifecycle.phase(), Phase::Failed);
        handle.send(Command::On(60));
        handle.send(Command::Off(60));
        handle.close();
        assert_eq!(handle.lifecycle.phase(), Phase::Failed);
        assert!(handle.try_send(Command::On(60)).is_err());
    }
    #[test]
    fn closing_admits_no_more_notes() {
        let (handle, _receiver) = Handle::for_test(4);
        assert!(handle.try_send(Command::On(60)).is_ok());
        handle.close();
        assert_eq!(handle.lifecycle.phase(), Phase::Draining);
        assert!(handle.try_send(Command::On(64)).is_err());
        assert!(handle.request_output_select(None).is_err());
        assert!(handle.reserve_loop_load("late".into()).is_err());
    }
}
