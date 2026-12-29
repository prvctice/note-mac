//! Audio tracks on the control thread: the input device, recording takes to
//! disk, loading them, and playing the clips the shared Looper schedules.
//! The Looper owns the document, takes and transport; this host owns files,
//! the input stream and the renderer's clip voices. Nothing here runs on an
//! audio callback.
use super::*;
use crate::audio_follow::Sound;
use crate::audio_input::{
    self, mono_ns, ns_at, ClipHandle, PlayRequest, RateEstimator, Shape, Recorder, RecorderCommand,
    RecorderEvent, Refusal, Source, TakeReport, TakeSpec,
};
use crate::device::timing;
use crate::render::{AudioRoute, TrackPort};
use note_core::loop_format::TrackKind;
use note_core::looper::{self, ClipCount};
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64},
    mpsc, Arc,
};
#[cfg(test)]
#[path = "audio_tracks_e2e.rs"]
mod e2e;
#[path = "audio_tracks_follow.rs"]
mod follow;
#[path = "audio_tracks_import.rs"]
mod import;
pub use import::{ImportView, TempoAnswer, TempoOffer};
#[path = "audio_tracks_recovery.rs"]
mod recovery;
pub(super) use recovery::first_sample_at;

const TRACKS: usize = crate::render::TRACKS as usize;
/// Peaks overview resolution.
pub const PEAK_BUCKETS_PER_SECOND: f64 = 200.0;
/// Margin for a clip that must start "now": the next pulls.
const START_MARGIN_FRAMES: u64 = 512;
/// Measured drift below this is clock noise; the take plays bit-exactly.
const DRIFT_FLOOR: f64 = 2e-6;
/// An open input that delivers only exact zeros this long is not hearing
/// anything: on macOS, what a denied microphone permission sounds like.
const SILENT_SECONDS: f64 = 2.0;
/// A take the looper no longer records was stopped.
const ORPHAN: &str = "Recording stopped after a problem. The take so far was kept.";
const SILENT: &str = "NOTE hears only silence from this input. If microphone access was denied, allow it in System Settings, Privacy & Security, Microphone.";
/// The input peak hold: the highest peak stays this long, then falls
/// with the level.
pub const PEAK_HOLD_SECONDS: f64 = 1.5;
/// An input peak at or above this (dBFS) sets the track's clip latch.
pub const CLIP_DBFS: f64 = -0.1;
/// Levels below this (dB) read as silence.
const LEVEL_FLOOR_DB: f64 = -120.0;
const EMPTY_TAKE: &str = "A recording in this song is empty, so it plays nothing.";
const NO_ROOM: &str =
    "There is too much recorded audio loaded to play every take. Remove some takes to make room.";

#[derive(Clone, Debug, PartialEq)]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub system_default: bool,
    /// Input channels of its default configuration, when the listing could
    /// read it (reading it opens nothing).
    pub channels: Option<u16>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackAudio {
    pub source: Source,
    pub monitor: bool,
    /// First device channel (0-based) of the pair this track records:
    /// `source` picks from that pair. 0 is inputs 1/2, 2 is inputs 3/4.
    /// The input follows the record target's pair while no take records.
    pub first_channel: u32,
    /// Input gain, dB (`audio_input::gain`: −24 to +24): applied before the
    /// take is written and before monitoring; the meter reads after it.
    pub gain_db: f64,
}
impl Default for TrackAudio {
    fn default() -> Self {
        Self {
            source: Source::Mono(0),
            monitor: false,
            first_channel: 0,
            gain_db: 0.0,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeState {
    Recording,
    Loading,
    Ready,
    Missing,
}
#[derive(Clone, Debug)]
pub struct Peaks {
    pub buckets_per_second: f64,
    pub seconds: f64,
    pub min: Arc<[f32]>,
    pub max: Arc<[f32]>,
}
#[derive(Clone, Debug)]
pub struct TakeView {
    pub id: String,
    pub state: TakeState,
    pub seconds: f64,
    pub rate: u32,
    pub channels: u16,
    pub peaks_revision: u64,
    /// The audio its parts play at the song's tempo is in memory. A `Ready`
    /// take that is not loaded (an alternative the song does not play,
    /// unloaded to make room) is loaded again when it is chosen.
    pub loaded: bool,
    /// The recorder stopped early (the disk refused audio): the take holds
    /// what was written before that. The UI words it (no notice).
    pub truncated: bool,
    /// Why it stopped early.
    pub error: Option<String>,
    /// It could not load for lack of room (the take budget is full of
    /// takes the song plays); it loads once room comes back.
    pub no_room: bool,
    /// Where its sound came from and at what tempo.
    pub source: TakeSource,
}
/// What a take's sidecar says about its sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeSource {
    /// It was brought in from a file.
    pub imported: bool,
    /// That file's name.
    pub name: Option<String>,
    /// The tempo its beats are counted at: the song's when it was recorded,
    /// or the imported file's own; absent when unknown.
    pub tempo: Option<f64>,
    /// A take an earlier build made by stretching another: that one, and how
    /// much faster this plays.
    pub from: Option<String>,
    pub speed: Option<f64>,
}
impl TakeSource {
    /// How slow and how fast the take can follow a song: the song's tempo
    /// over the one its beats are counted at.
    pub fn reach(&self) -> [f64; 2] {
        crate::audio_follow::reach(self)
    }
    pub(crate) fn read(notes: &Value) -> Self {
        Self {
            imported: !notes["imported"].is_null(),
            name: notes["imported"]["name"].as_str().map(str::to_owned),
            tempo: notes["tempo"].as_f64().filter(|b| b.is_finite() && *b > 0.0),
            from: notes["from"].as_str().map(str::to_owned),
            speed: notes["speed"].as_f64().filter(|s| s.is_finite() && *s > 0.0),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct RecoveredTake {
    pub id: String,
    pub seconds: f64,
    /// When the take was last written (Unix ms): when it was recorded.
    pub recorded_ms: Option<f64>,
    /// The track of the open song it is on: already named by the song (a
    /// cycle pass that was kept), or put back where it was recorded
    /// (`Host::place_recovered_takes`). None: in no song, only in the
    /// audio folder.
    pub track: Option<usize>,
    /// Where it began, from its start note (recovery.rs): track, song beat
    /// of its first sample and tempo.
    start: Option<recovery::Start>,
    /// Placement has run for it (only settled takes are published).
    pub(super) settled: bool,
}
/// Owned ordinary-thread view for the session and the UI.
#[derive(Clone, Debug, Default)]
pub struct AudioTracksSnapshot {
    pub kinds: [TrackKind; TRACKS],
    pub tracks: [TrackAudio; TRACKS],
    pub devices: Vec<InputDevice>,
    pub selected: Option<String>,
    pub armed: bool,
    pub open: bool,
    pub name: Option<String>,
    pub rate: Option<u32>,
    pub channels: Option<u16>,
    pub simulated: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub xruns: u64,
    pub dropped_frames: u64,
    /// The device channels (0-based) in use as the pair while the input is
    /// open (`InputShared::pair`).
    pub input_pair: Option<[u32; 2]>,
    /// Input overs since the session began (`InputShared::overs`): runs of
    /// frames of the pair at full scale, each counted once.
    pub overs: u64,
    pub input_ms: Option<f64>,
    pub output_ms: Option<f64>,
    pub mixer_ms: f64,
    pub offset_ms: f64,
    pub takes: Vec<TakeView>,
    pub recording: Option<String>,
    /// Peak input level (dB) per track while the input is open: the peak
    /// since the last poll, falling 1.5 dB per pump. `-inf` is silence, or
    /// a track that records a pair the input is not capturing (no level).
    pub levels: Option<[f64; TRACKS]>,
    /// Peak hold (dB) per track while the input is open: the highest input
    /// peak of the last [`PEAK_HOLD_SECONDS`], then falling with `levels`.
    pub holds: Option<[f64; TRACKS]>,
    /// Clip latch per track: the input after the track's gain reached
    /// [`CLIP_DBFS`], or the raw input did. Set whether or not the input is
    /// published; cleared when a take starts on that track or by
    /// `Host::clear_audio_clip`.
    pub clipped: [bool; TRACKS],
    /// Of those, the raw input from the device was itself at full scale:
    /// clipped at the converter, which no gain here can undo (turn the
    /// interface's own gain down). Latched and cleared with `clipped`.
    pub input_clipped: [bool; TRACKS],
    /// The Buffer step the input opens with (`device::BUFFER_STEPS`).
    pub buffer: u32,
    pub attitudes: [Option<String>; TRACKS],
    pub environments: [Option<String>; TRACKS],
    /// Take audio in memory, and the most it may hold (bytes).
    pub loaded_bytes: u64,
    pub budget_bytes: u64,
    /// Takes recovered from files a recorder left behind when the app
    /// closed or crashed mid-take (found when the take folder was set).
    /// Each is a playable `take-N.wav`; a song that references it plays it.
    pub recovered: Vec<RecoveredTake>,
    /// Files coming in, and parts catching up with the song's tempo.
    pub imports: Vec<ImportView>,
    /// The question about an imported file's tempo, while it can be asked.
    pub tempo_offer: Option<TempoOffer>,
    pub revision: u64,
}

/// Where a take's audio is: one value, so that no reader has to re-derive it
/// from separate fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Residence {
    /// Not in memory: not loaded yet, or unloaded to make room.
    Unloaded,
    /// A load is on the loader thread.
    Loading,
    /// In the clip player.
    Loaded(ClipHandle),
    /// Refused for memory: not loaded again until memory frees or it is
    /// asked to play.
    Blocked,
    /// Its file holds no sound: there is nothing to load.
    Empty,
}
impl Residence {
    fn handle(self) -> Option<ClipHandle> {
        match self {
            Self::Loaded(handle) => Some(handle),
            _ => None,
        }
    }
}
struct Take {
    state: TakeState,
    residence: Residence,
    rate: u32,
    channels: u16,
    frames: u64,
    peaks: Option<Peaks>,
    peaks_revision: u64,
    /// Pump count when a clip of it last started (unloading order).
    used: u64,
    truncated: bool,
    error: Option<String>,
    source: TakeSource,
}
impl Take {
    fn new(state: TakeState, rate: u32, channels: u16) -> Self {
        Self {
            state,
            residence: Residence::Unloaded,
            rate,
            channels,
            frames: 0,
            peaks: None,
            peaks_revision: 0,
            used: 0,
            truncated: false,
            error: None,
            source: TakeSource::default(),
        }
    }
}
#[derive(Clone, Debug)]
struct Voice {
    key: u64,
    track: usize,
    /// The take its part names, the tempo that part counts at, and the file
    /// that sounds.
    id: String,
    tempo: Option<f64>,
    sound: Sound,
    origin: i64,
    start: u64,
    end: u64,
    stopping: Option<u64>,
    /// Frames it fades in over, and out over when it stops (0: the usual).
    fade_in: u64,
    fade_out: u64,
    shape: Shape,
}
/// The same volume and fades, within the frame that rounding may move them.
fn near(a: Shape, b: Shape) -> bool {
    a.gain == b.gain
        && a.fade_in.iter().chain(&a.fade_out).zip(b.fade_in.iter().chain(&b.fade_out)).all(|(x, y)| x.abs_diff(*y) <= 1)
}
#[derive(Clone, Debug)]
struct Waiting {
    track: usize,
    id: String,
    tempo: Option<f64>,
    sound: Sound,
    origin: i64,
    start: u64,
    end: u64,
    /// Frames it fades in over where it cuts into the file (0: the usual).
    fade_in: u64,
    shape: Shape,
}
/// A loaded take: playback PCM at the output rate (when it was asked for),
/// channels, file rate, file frames, the overview, and its sidecar's word on
/// whether the take stopped early (recovered from a crash, or the disk
/// refused audio) and why.
type LoadedTake = (
    Option<Box<[f32]>>,
    u16,
    u32,
    u64,
    Peaks,
    (bool, Option<String>, TakeSource),
);
/// A file to read. Without `audio`, only for its overview and length.
struct LoadOrder {
    sound: Sound,
    wav: PathBuf,
    sidecar: PathBuf,
    rate: u32,
    audio: bool,
    /// Kept as a version (`follow`), not as a take of the song.
    version: bool,
}
type LoadRequests = mpsc::Sender<LoadOrder>;
struct Loaded {
    sound: Sound,
    version: bool,
    result: std::result::Result<LoadedTake, String>,
}
enum Stream {
    Device(cpal::Stream),
    Virtual(audio_input::VirtualHandle),
    /// A caller drives the input lease itself (tests, other drivers).
    External,
}
impl Stream {
    fn close(self) {
        match self {
            Self::Device(stream) => drop(stream),
            Self::Virtual(handle) => drop(handle.stop()),
            Self::External => {}
        }
    }
}
/// An input that runs.
struct OpenInput {
    stream: Stream,
    /// Hands the processor back once the stream is gone.
    returned: audio_input::InputReturned,
    name: String,
    rate: u32,
    channels: u16,
}
/// An input that did not open: why, and where its processor is.
type Opened = std::result::Result<OpenInput, (String, Option<Home>)>;
/// Where the input's processor is while no stream runs.
enum Home {
    Here(Box<audio_input::InputProcessor>),
    /// A closed stream is still handing it back.
    Returning(audio_input::InputReturned),
    /// An opening that was called off has it, until the device answers.
    Opening(mpsc::Receiver<Opened>),
}
impl Home {
    /// The opening thread's: wait for the processor as long as it takes, or
    /// until this opening is called off too.
    fn reclaim(
        self,
        cancelled: &AtomicBool,
    ) -> std::result::Result<audio_input::InputProcessor, (String, Option<Self>)> {
        match self {
            Self::Here(processor) => Ok(*processor),
            Self::Returning(mut returned) => returned
                .reclaim_within(RETURN_WAIT)
                .map_err(|e| (e, Some(Self::Returning(returned)))),
            Self::Opening(opened) => loop {
                if cancelled.load(Ordering::Acquire) {
                    return Err((CALLED_OFF.into(), Some(Self::Opening(opened))));
                }
                match opened.recv_timeout(std::time::Duration::from_millis(20)) {
                    Ok(result) => {
                        break Self::called_off(result)
                            .ok_or((LOST_INPUT.into(), None))?
                            .reclaim(cancelled)
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err((LOST_INPUT.into(), None))
                    }
                }
            },
        }
    }
    /// What an opening nobody wants any more leaves: its stream closes.
    fn called_off(result: Opened) -> Option<Self> {
        match result {
            Ok(OpenInput { stream, returned, .. }) => {
                stream.close();
                Some(Self::Returning(returned))
            }
            Err((_, home)) => home,
        }
    }
}
const CALLED_OFF: &str = "The audio input was turned off.";
const LOST_INPUT: &str = "The audio input is not available. Restart NOTE to use it.";
/// The input being opened, on its own thread. A device may take seconds to
/// start (Bluetooth; macOS asking for microphone access), and the control
/// thread plays the song meanwhile.
struct Opening {
    opened: mpsc::Receiver<Opened>,
    cancelled: Arc<AtomicBool>,
    /// The input that worked, when this one replaces it: it comes back if
    /// this one does not open.
    fallback: Option<Option<String>>,
}
/// What an input opens with, away from the control thread.
struct Request {
    simulated: bool,
    device: Option<String>,
    buffer: u32,
    input: Arc<audio_input::InputShared>,
    anchor: Arc<audio_input::AnchorCell>,
    #[cfg(test)]
    opener: Option<Opener>,
}
/// Tests: a device that opens as they say.
#[cfg(test)]
type Opener = Arc<dyn Fn(audio_input::InputProcessor) -> Opened + Send + Sync>;
/// How long a Record waits for its input: later it would start a take
/// nobody expects any more.
const RECORD_WAIT: std::time::Duration = std::time::Duration::from_secs(8);
/// The audio tracks' one notice. Each kind has its own
/// rule for when it goes, instead of one string slot and a sentinel.
#[derive(Clone, Debug, Default, PartialEq)]
enum Notice {
    #[default]
    None,
    /// A control that could not apply now: it goes when the take recording
    /// at the time ends (`during`), or when the next take begins.
    Refused {
        text: String,
        during: Option<String>,
    },
    /// Something about a take or the input: it stays until the next take
    /// begins.
    Said(String),
    /// Only digital silence from the input: it goes when sound arrives or
    /// the input closes, and never hides behind an older notice.
    Silent,
}
impl Notice {
    fn text(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Refused { text, .. } | Self::Said(text) => Some(text.clone()),
            Self::Silent => Some(SILENT.into()),
        }
    }
}
struct Recording {
    id: String,
    /// The song's tempo when it began (0: not told).
    bpm: f64,
    output: RateEstimator,
    /// The output anchor last pushed, and how far the output has jumped
    /// since the take began (see [`Recording::heard`]).
    last: Option<audio_input::Anchor>,
    jumped_ns: f64,
    /// Its stop was sent: the recorder writes until the stop is captured.
    stopped: bool,
}
/// An output that moves this far from its own clock between two pumps has
/// changed its route or latency; no clock drifts so fast.
const OUTPUT_JUMP_NS: f64 = 1e6;
impl Recording {
    /// Measure the output's clock for the take's drift. A jump (headphones
    /// with another latency, a device opened again) is not drift, which
    /// would stretch the take: it is taken out.
    fn heard(&mut self, anchor: audio_input::OutputAnchor) {
        let heard = anchor.playback();
        if let Some(last) = self.last.replace(heard) {
            let jump = heard.ns as f64 - ns_at(last, f64::from(anchor.rate), heard.frame as f64);
            if jump.abs() > OUTPUT_JUMP_NS {
                self.jumped_ns += jump;
            }
        }
        let ns = (heard.ns as f64 - self.jumped_ns).max(0.0);
        self.output.push(heard.frame, ns as u64);
    }
}
/// How long a take start waits for the recorder to open its file: a take
/// it cannot open never becomes a layer.
/// It stays under the shell's 750 ms backpressure wait, so no command queued
/// meanwhile is lost (the control thread blocks inline only
/// this long).
const START_WAIT: std::time::Duration = std::time::Duration::from_millis(250);
/// How long opening the input waits for a closed stream to hand its
/// processor back, on the opening thread.
const RETURN_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

pub struct AudioTracks {
    clips: audio_input::ClipControl,
    anchor: Arc<audio_input::AnchorCell>,
    routes: Arc<crate::render::MonitorRoutes>,
    input: Arc<audio_input::InputShared>,
    rate: u32,
    /// While closed: where the processor is.
    home: Option<Home>,
    opening: Option<Opening>,
    /// A command that begins a take, waiting for the input it opened.
    pending: Option<(looper::Command, std::time::Instant)>,
    /// While open.
    stream: Option<Stream>,
    returned: Option<audio_input::InputReturned>,
    #[cfg(test)]
    opener: Option<Opener>,
    recorder: Recorder,
    tracks: [TrackAudio; TRACKS],
    kinds: [TrackKind; TRACKS],
    routed: [bool; TRACKS],
    audible: [bool; TRACKS],
    /// The Looper's record target and whether it is recording (or counting
    /// in): the input opens only for an audio target.
    target: usize,
    looping: bool,
    /// Arm: the performer asked for the input on the audio target.
    armed: bool,
    /// The input went away since the host last asked (`take_lost`).
    lost: bool,
    imports: import::Importer,
    follow: follow::Follower,
    /// Input frames delivered when the input opened, until a non-zero
    /// sample is heard (digital silence: microphone access may be denied).
    silent_since: Option<u64>,
    device: Option<String>,
    devices: Vec<InputDevice>,
    open_name: Option<String>,
    open_rate: Option<u32>,
    open_channels: Option<u16>,
    simulated: bool,
    error: Option<String>,
    notice: Notice,
    offset_ms: f64,
    dir: Option<PathBuf>,
    scratch: Option<PathBuf>,
    next_take: u64,
    takes: BTreeMap<String, Take>,
    voices: Vec<Voice>,
    waiting: Vec<Waiting>,
    next_key: u64,
    recording: Option<Recording>,
    /// Earlier takes still being written: stopped, their stop not yet
    /// captured (a take begun at once records alongside them).
    closing: Vec<Recording>,
    /// Recorder events that arrived while a take start waited.
    held: VecDeque<RecorderEvent>,
    /// The renderer's shared state: its live `monitor_latency` (seam B).
    shared: Arc<crate::render::Shared>,
    loads: LoadRequests,
    loaded: mpsc::Receiver<Loaded>,
    /// Loaded takes waiting for room in the clip player.
    arrived: VecDeque<Loaded>,
    /// Takes the song plays now (active layers); others may be unloaded
    /// to make room.
    playing: BTreeSet<String>,
    /// Clip unloads the command ring could not take yet.
    unloads: Vec<ClipHandle>,
    pumps: u64,
    recovered: Vec<RecoveredTake>,
    /// Desktop Library identity, queried only on the control thread.
    song_source: Option<Box<dyn Fn() -> Option<String> + Send + Sync>>,
    startup_song: Option<String>,
    /// When a second recovery pass runs (recovery.rs): partials too fresh
    /// at `set_directory` (a relaunch moments after a crash).
    late_recovery: Option<std::time::Instant>,
    levels: [f64; TRACKS],
    holds: [f64; TRACKS],
    /// When (`pump` seconds) each hold was set.
    held_at: [f64; TRACKS],
    clipped: [bool; TRACKS],
    input_clipped: [bool; TRACKS],
    /// The tracks the song uses (the looper's `tracks_in_use`): only they
    /// meter their input and latch its clips; the others read silent.
    in_use: usize,
    /// The Buffer step the input asks its device for (the output's).
    buffer: u32,
    /// The attitude chain each track's input bus runs (by name).
    attitudes: [Option<String>; TRACKS],
    /// Each track's environment override (`None`: the song environment).
    environments: [Option<String>; TRACKS],
    revision: u64,
    /// Load only the takes the song plays, never its other alternatives
    /// (a bounce: nothing chooses another take while it renders).
    playing_only: bool,
    /// Tests: the free bytes the disk reports.
    #[cfg(test)]
    pub(super) disk_free: Option<u64>,
}

fn db(x: f32) -> f64 {
    if x > 0.0 {
        20.0 * f64::from(x).log10()
    } else {
        f64::NEG_INFINITY
    }
}
fn source_route(source: Source) -> AudioRoute {
    match source {
        Source::Mono(0) => AudioRoute::Mono1,
        Source::Mono(_) => AudioRoute::Mono2,
        Source::Stereo => AudioRoute::Stereo,
    }
}
/// The take file and its metadata sidecar.
pub fn take_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.wav"))
}
pub(crate) fn sidecar_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}
/// Output frames per input frame for a take recorded with `drift` (the
/// output device's rate relative to the input device's, measured against
/// the host clock while recording), played at `out_rate`.
pub fn playback_ratio(in_rate: u32, out_rate: u32, drift: f64) -> f64 {
    let drift =
        if drift.is_finite() && (drift - 1.0).abs() > DRIFT_FLOOR && (drift - 1.0).abs() < 1e-3 {
            drift
        } else {
            1.0
        };
    if in_rate == out_rate && drift == 1.0 {
        1.0
    } else {
        f64::from(out_rate) / f64::from(in_rate) * drift
    }
}
/// A mono min/max overview of interleaved audio.
pub fn peaks(samples: &[f32], channels: usize, rate: u32) -> Peaks {
    let channels = channels.max(1);
    let frames = samples.len() / channels;
    let per = (f64::from(rate) / PEAK_BUCKETS_PER_SECOND).max(1.0);
    let buckets = (frames as f64 / per).ceil() as usize;
    let mut min = vec![0.0f32; buckets];
    let mut max = vec![0.0f32; buckets];
    for (frame, chunk) in samples.chunks_exact(channels).enumerate() {
        let x = chunk.iter().sum::<f32>() / channels as f32;
        let b = ((frame as f64 / per) as usize).min(buckets - 1);
        min[b] = min[b].min(x);
        max[b] = max[b].max(x);
    }
    Peaks {
        buckets_per_second: f64::from(rate) / per,
        seconds: frames as f64 / f64::from(rate),
        min: min.into(),
        max: max.into(),
    }
}
/// Read, resample and summarize one take (ordinary loader thread).
fn load_take(
    path: &Path,
    sidecar: &Path,
    out_rate: u32,
    audio: bool,
) -> std::result::Result<LoadedTake, String> {
    let wav = audio_input::read_wav(path)?;
    if !(1..=2).contains(&wav.channels) {
        return Err("Audio takes are mono or stereo.".into());
    }
    let notes = std::fs::read(sidecar)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null);
    let drift = notes["drift"].as_f64().unwrap_or(1.0);
    let ended = (
        notes["truncated"].as_bool().unwrap_or(false),
        notes["error"].as_str().map(str::to_owned),
        TakeSource::read(&notes),
    );
    let summary = peaks(&wav.samples, wav.channels as usize, wav.rate);
    let ratio = playback_ratio(wav.rate, out_rate, drift);
    let pcm = if !audio {
        None
    } else if ratio == 1.0 {
        Some(wav.samples)
    } else {
        let resampled = audio_input::resample_offline(&wav.samples, wav.channels as usize, ratio);
        Some(resampled)
    };
    Ok((
        pcm.map(Vec::into_boxed_slice),
        wav.channels,
        wav.rate,
        wav.frames as u64,
        summary,
        ended,
    ))
}
fn spawn_loader() -> Result<(LoadRequests, mpsc::Receiver<Loaded>)> {
    let (requests, incoming) = mpsc::channel::<LoadOrder>();
    let (results, loaded) = mpsc::channel();
    std::thread::Builder::new()
        .name("note-audio-load".into())
        .spawn(move || {
            while let Ok(order) = incoming.recv() {
                let result = load_take(&order.wav, &order.sidecar, order.rate, order.audio);
                let (sound, version) = (order.sound, order.version);
                let loaded = Loaded {
                    sound,
                    version,
                    result,
                };
                if results.send(loaded).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| format!("Audio take loader: {e}"))?;
    Ok((requests, loaded))
}

impl AudioTracks {
    pub(super) fn new(port: TrackPort) -> Result<Self> {
        let TrackPort {
            clips,
            anchor,
            routes,
            processor,
            record,
            input,
            shared,
            rate,
        } = port;
        let recorder = Recorder::spawn(record, input.clone())?;
        let (loads, loaded) = spawn_loader()?;
        Ok(Self {
            clips,
            anchor,
            routes,
            input,
            rate,
            home: Some(Home::Here(Box::new(processor))),
            opening: None,
            pending: None,
            stream: None,
            returned: None,
            #[cfg(test)]
            opener: None,
            recorder,
            tracks: [TrackAudio::default(); TRACKS],
            kinds: [TrackKind::Midi; TRACKS],
            routed: [false; TRACKS],
            audible: [true; TRACKS],
            target: 0,
            looping: false,
            armed: false,
            lost: false,
            imports: Default::default(),
            follow: Default::default(),
            silent_since: None,
            device: None,
            devices: Vec::new(),
            open_name: None,
            open_rate: None,
            open_channels: None,
            simulated: std::env::var_os("NOTE_DESKTOP_INPUT_FILE").is_some(),
            error: None,
            notice: Notice::None,
            offset_ms: 0.0,
            dir: None,
            scratch: None,
            next_take: 1,
            takes: BTreeMap::new(),
            voices: Vec::new(),
            waiting: Vec::new(),
            next_key: 1,
            recording: None,
            closing: Vec::new(),
            held: VecDeque::new(),
            shared,
            loads,
            loaded,
            arrived: VecDeque::new(),
            playing: BTreeSet::new(),
            unloads: Vec::new(),
            pumps: 0,
            recovered: Vec::new(),
            song_source: None,
            startup_song: None,
            late_recovery: None,
            levels: [f64::NEG_INFINITY; TRACKS],
            holds: [f64::NEG_INFINITY; TRACKS],
            held_at: [0.0; TRACKS],
            clipped: [false; TRACKS],
            input_clipped: [false; TRACKS],
            in_use: TRACKS,
            buffer: crate::device::DEFAULT_BUFFER,
            attitudes: Default::default(),
            environments: Default::default(),
            revision: 1,
            playing_only: false,
            #[cfg(test)]
            disk_free: None,
        })
    }
    fn changed(&mut self) {
        self.revision += 1;
    }
    /// Frames from a music frame to what the performer hears (seam B): the
    /// renderer's live monitor latency, where the click, every instrument
    /// and every running input bus meet. It rises while a chain's latency
    /// exceeds the instrument look-ahead, so it is read at every use, never
    /// kept. Before the renderer publishes one, the rate's default.
    fn bus_latency(&self) -> u64 {
        match self.shared.monitor_latency.load(Ordering::Acquire) {
            0 => note_audio_render::monitor_latency_frames(self.rate),
            frames => frames,
        }
    }
    /// A take records or is still being written.
    fn busy(&self) -> bool {
        self.recording.is_some() || !self.closing.is_empty()
    }
    /// The input follows the record target's chosen pair, except while a
    /// take records (its channels never change under it).
    fn apply_pair(&mut self) {
        if !self.busy() {
            self.input
                .set_first_channel(self.tracks[self.target].first_channel);
        }
    }
    /// A control that cannot apply now: the performer is told why and the
    /// session carries on.
    pub(super) fn refuse(&mut self, text: impl Into<String>) -> Result<()> {
        self.notice = Notice::Refused {
            text: text.into(),
            during: self.recording.as_ref().map(|r| r.id.clone()),
        };
        self.changed();
        Ok(())
    }
    fn target_is_audio(&self) -> bool {
        self.kinds[self.target].is_audio()
    }
    /// The input is open only while a take records, or while the record
    /// target is an audio track that is armed or recording, or a take waits
    /// for it.
    fn wanted(&self) -> bool {
        self.busy()
            || self.pending.is_some()
            || (self.target_is_audio() && (self.armed || self.looping))
    }
    /// Close the input as soon as nothing wants it (the target moved to a
    /// MIDI track, became MIDI, or a take Record opened has finished).
    fn settle(&mut self) {
        if !self.busy() && self.armed && !self.target_is_audio() {
            self.armed = false;
            self.changed();
        }
        if (self.stream.is_some() || self.opening.is_some()) && !self.wanted() {
            self.close();
            self.changed();
        }
    }
    /// The characters on a track's sound slot (published per track).
    pub(super) fn set_sound_names(
        &mut self,
        track: usize,
        attitude: Option<String>,
        environment: Option<String>,
    ) {
        if self.attitudes[track] != attitude || self.environments[track] != environment {
            self.attitudes[track] = attitude;
            self.environments[track] = environment;
            self.changed();
        }
    }
    fn now_frame(&self, now: f64) -> u64 {
        (now * f64::from(self.rate)).round().max(0.0) as u64
    }
    /// The directory takes are written to and loaded from.
    fn store(&mut self) -> Result<PathBuf> {
        if let Some(dir) = &self.dir {
            return Ok(dir.clone());
        }
        if self.scratch.is_none() {
            let dir = std::env::temp_dir().join(format!("note-audio-{}", std::process::id()));
            std::fs::create_dir_all(&dir).map_err(|e| format!("Audio take folder: {e}"))?;
            self.scratch = Some(dir);
        }
        Ok(self.scratch.clone().unwrap())
    }
    pub(super) fn set_directory(&mut self, dir: PathBuf) -> Result<()> {
        std::fs::create_dir_all(&dir).map_err(|e| format!("Audio take folder: {e}"))?;
        // Takes left mid-recording by a crash become playable takes first
        // (recovery.rs); `recovered` carries them once placed, and the UI
        // words the one notice.
        self.recover_from(&dir);
        crate::audio_follow::sweep(&dir);
        self.late_recovery = Some(std::time::Instant::now());
        // Never reuse a take number already on disk.
        for entry in std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
        {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(n) = name
                .strip_prefix("take-")
                .and_then(|rest| rest.split('.').next())
                .and_then(|n| n.parse::<u64>().ok())
            {
                self.next_take = self.next_take.max(n + 1);
            }
        }
        self.dir = Some(dir);
        Ok(())
    }
    /// Host time (ns) at which renderer frame `frame` is heard.
    fn host_ns_of(&self, frame: f64) -> Result<i128> {
        let anchor = self
            .anchor
            .read()
            .ok_or("The audio output has not started yet.")?;
        Ok(ns_at(anchor.playback(), f64::from(self.rate), frame).round() as i128)
    }
    // ---- Looper effects -------------------------------------------------
    /// Begin a take on `track` at renderer time `when`; its number, or 0
    /// when it cannot start. A take that cannot start is a notice, never an
    /// error (that would end the session), and the Looper records on
    /// without it, so it never becomes a layer that covers older audio.
    pub(super) fn record(&mut self, track: usize, when: f64) -> Result<f64> {
        match self.begin_take(track, when) {
            Ok(number) => Ok(number),
            Err(error) => {
                // The Looper records on, so the words say this take has no
                // sound of its own.
                let said = error.starts_with("The take could not be recorded");
                self.notice = Notice::Said(if said {
                    error
                } else {
                    format!("This take is not being recorded. {error}")
                });
                self.settle();
                self.changed();
                Ok(0.0)
            }
        }
    }
    fn begin_take(&mut self, track: usize, when: f64) -> Result<f64> {
        if track >= TRACKS {
            return Err("Invalid audio track.".into());
        }
        // The same checks as Record, for a take an Arm begins too: the
        // input is open (see `await_input`; it closes again after the take
        // unless the track is armed) and the disk has room.
        if let Err(why) = self.ready_for(track) {
            return Err(why.unwrap_or_else(|| {
                self.error
                    .clone()
                    .unwrap_or("The audio input is not available.".into())
            }));
        }
        let dir = self.store()?;
        // File sample 0 is what the performer heard with renderer frame
        // `when`: instruments reach the speaker after the bus look-ahead.
        let start_ns = self.host_ns_of(when * f64::from(self.rate) + self.bus_latency() as f64)?;
        let offset_ns = (self.offset_ms * 1e6).round() as i64;
        // Never a number a file already has.
        let (number, id) = loop {
            let number = self.next_take;
            self.next_take += 1;
            let id = format!("take-{number}");
            let path = take_path(&dir, &id);
            if !path.exists() && !dir.join(format!("{id}.wav.partial")).exists() {
                break (number, id);
            }
        };
        // A take still recording ends where this one begins; it is written
        // alongside this one until its stop has been captured.
        if let Some(mut previous) = self.recording.take() {
            if !previous.stopped {
                previous.stopped = true;
                self.recorder
                    .send(RecorderCommand::StopAt(start_ns))
                    .map_err(|e| format!("Audio recorder: {e}"))?;
            }
            self.closing.push(previous);
        }
        // The take records its own track's pair: from its first sample on,
        // when an earlier take is still being written on the pair before.
        let first = self.tracks[track].first_channel;
        if self.closing.is_empty() {
            self.input.set_first_channel(first);
        } else {
            let at = (start_ns + i128::from(offset_ns)).max(0);
            self.input
                .set_first_channel_at(first, u64::try_from(at).unwrap_or(u64::MAX));
        }
        // Blocks from now on are kept for this take (the recorder thread
        // picks up Begin a moment later). A Begin that never reaches the
        // recorder is never answered, so its announcement is withdrawn:
        // otherwise the input would keep filling the record ring forever.
        self.input.send_begin();
        if let Err(e) = self.recorder.send(RecorderCommand::Begin(TakeSpec {
            id: id.clone(),
            path: take_path(&dir, &id),
            start_ns,
            channels: self.tracks[track].source,
            offset_ns,
            track,
        })) {
            self.input.withdraw_begin();
            return Err(format!("Audio recorder: {e}"));
        }
        self.wait_started(&id)?;
        self.takes.insert(
            id.clone(),
            Take::new(
                TakeState::Recording,
                self.open_rate.unwrap_or(self.rate),
                self.tracks[track].source.channels(),
            ),
        );
        self.recording = Some(Recording {
            bpm: 0.0,
            id,
            output: RateEstimator::new(),
            last: None,
            jumped_ns: 0.0,
            stopped: false,
        });
        // The clip latch now speaks for this take.
        self.clipped[track] = false;
        self.input_clipped[track] = false;
        self.notice = Notice::None;
        self.changed();
        Ok(number as f64)
    }
    /// Wait (bounded) until the recorder has opened take `id`'s file. Other
    /// events are kept for the next pump. A recorder slower than the wait
    /// is taken at its word: a later failure is a notice.
    fn wait_started(&mut self, id: &str) -> Result<()> {
        let deadline = std::time::Instant::now() + START_WAIT;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            match self.recorder.recv_timeout(left) {
                Some(RecorderEvent::Started { id: started }) if started == id => return Ok(()),
                Some(RecorderEvent::Failed { id: failed, error }) if failed == id => {
                    return Err(format!("The take could not be recorded: {error}"));
                }
                Some(other) => self.held.push_back(other),
                None => return Ok(()),
            }
        }
    }
    /// The Looper's open take is the one truth of what records: a take of ours
    /// it does not name (its operation failed after the take began, or it
    /// dropped the recording) is stopped now and kept, never left running.
    pub(super) fn follow_take(&mut self, take: Option<&str>, when: f64) -> Result<()> {
        let orphan = self
            .recording
            .as_ref()
            .is_some_and(|r| !r.stopped && take != Some(r.id.as_str()));
        if !orphan {
            return Ok(());
        }
        self.stop(when);
        self.notice = Notice::Said(ORPHAN.into());
        self.changed();
        Ok(())
    }
    /// True once after the input went away: the host ends a pass that has
    /// nothing left to record.
    pub(super) fn take_lost(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }
    /// End the running take at renderer time `when`. A recorder that cannot
    /// take the stop has failed with the take: a notice, and the session
    /// goes on.
    pub(super) fn stop(&mut self, when: f64) {
        let Some(recording) = self.recording.as_ref().filter(|r| !r.stopped) else {
            return;
        };
        let id = recording.id.clone();
        let frame = when * f64::from(self.rate) + self.bus_latency() as f64;
        // An output that has just been opened again has no time of its own
        // yet: the last one's says when that frame was to be heard.
        let last = || {
            let heard = recording.last?;
            Some(ns_at(heard, f64::from(self.rate), frame).round() as i128)
        };
        let end = self.host_ns_of(frame).ok().or_else(last).unwrap_or(0);
        if let Err(error) = self.recorder.send(RecorderCommand::StopAt(end)) {
            return self.take_failed(&id, &error.to_string());
        }
        if let Some(recording) = self.recording.as_mut() {
            recording.stopped = true;
        }
        self.changed();
    }
    /// Take `id` was not written: said, and nothing waits for it.
    fn take_failed(&mut self, id: &str, error: &str) {
        if let Some(take) = self.takes.get_mut(id) {
            take.state = TakeState::Missing;
        }
        self.written(id);
        self.notice = Notice::Said(format!("The take could not be recorded: {error}"));
        self.settle();
        self.changed();
    }
    pub(super) fn clip(
        &mut self,
        track: usize,
        id: String,
        when: f64,
        offset: f64,
        until: f64,
        count: ClipCount,
    ) -> Result<()> {
        if track >= TRACKS || ![when, offset, until].iter().all(|v| v.is_finite()) {
            return Err("Invalid audio clip.".into());
        }
        let rate = f64::from(self.rate);
        let start = (when * rate).round().max(0.0) as u64;
        let end = (until * rate).round().max(0.0) as u64;
        if end <= start {
            return Ok(());
        }
        // The fades as output frames, measured from `when` like the clip.
        let frames = |r: Option<[f64; 2]>| {
            r.map_or([0, 0], |r| r.map(|s| ((when + s) * rate).round() as i64))
        };
        let shape = Shape {
            gain: count.envelope.gain as f32,
            fade_in: frames(count.envelope.fade_in),
            fade_out: frames(count.envelope.fade_out),
        };
        let (sound, origin) = match self.carried(track, &id, count.tempo, start) {
            Some(carried) => carried,
            None => match self.sound_for(track, &id, offset, count) {
                Some((sound, seconds)) => (sound, ((when - seconds) * rate).round() as i64),
                None => return Ok(()),
            },
        };
        if let Some(voice) = self.voices.iter_mut().find(|v| {
            v.track == track
                && v.id == id
                && v.sound == sound
                && (v.origin - origin).abs() <= 1
                && v.end.abs_diff(end) <= 1
                && near(v.shape, shape)
        }) {
            // Asked for again by the same operation: keep it sounding.
            voice.stopping = None;
            return Ok(());
        }
        let mut clip = Waiting {
            track,
            id,
            tempo: count.tempo,
            sound,
            origin,
            start,
            end,
            fade_in: 0,
            shape,
        };
        if self.follow.carry != follow::Carry::None {
            // It takes over from the clip that sounds, far enough ahead that
            // both change on the same frame.
            clip.start = start + self.ahead();
            let handover = self.handover();
            if let Some(voice) = self.sounding(track, &clip.id, start) {
                let voice = &mut self.voices[voice];
                if voice.start > start {
                    // The one it replaces was about to take over itself.
                    clip.start = voice.start;
                    clip.fade_in = voice.fade_in;
                } else if clip.end <= clip.start {
                    voice.stopping = Some(clip.end);
                    return Ok(());
                } else {
                    let same = voice.sound == clip.sound && (voice.origin - origin).abs() <= 1;
                    clip.fade_in = if same { 0 } else { handover };
                    voice.fade_out = clip.fade_in;
                }
                voice.stopping = Some(clip.start);
            }
            if clip.start >= clip.end {
                return Ok(());
            }
        }
        self.start_clip(clip)
    }
    /// Start a clip now, or once its take has loaded. Never fails: a take
    /// that cannot play is silent and the notice says why.
    fn start_clip(&mut self, clip: Waiting) -> Result<()> {
        let pumps = self.pumps;
        let ready = self.handle_of(&clip.sound);
        let handle = match self.takes.get_mut(&clip.id) {
            // A missing take plays silence, and so does an empty one.
            Some(take) if take.state == TakeState::Missing => return Ok(()),
            Some(take) if take.residence == Residence::Empty => return Ok(()),
            // Still being written: its file is not there yet. The clip waits
            // and starts once the finished take loads.
            Some(take) if take.state == TakeState::Recording => {
                self.waiting.push(clip);
                return Ok(());
            }
            Some(take) if ready.is_some() => {
                take.used = pumps;
                ready.unwrap()
            }
            Some(take) => {
                if take.residence != Residence::Loading {
                    // Unloaded to make room, or refused for memory: asked
                    // to play, it tries again.
                    self.load_audio(&clip.id);
                }
                self.waiting.push(clip);
                return Ok(());
            }
            None => {
                self.request_load(&clip.id);
                self.waiting.push(clip);
                return Ok(());
            }
        };
        let key = self.next_key;
        self.next_key += 1;
        if let Err(e) = self.clips.play(PlayRequest {
            key,
            handle,
            track: clip.track,
            origin_frame: clip.origin,
            start_frame: clip.start,
            end_frame: clip.end,
            fade_in: clip.fade_in,
            shape: clip.shape,
        }) {
            self.notice = Notice::Said(format!("A take could not start: {e}"));
            self.changed();
            return Ok(());
        }
        self.voices.push(Voice {
            key,
            track: clip.track,
            id: clip.id,
            tempo: clip.tempo,
            sound: clip.sound,
            origin: clip.origin,
            start: clip.start,
            end: clip.end,
            stopping: None,
            fade_in: clip.fade_in,
            fade_out: 0,
            shape: clip.shape,
        });
        Ok(())
    }
    /// The Looper withdrew everything after `now`: unstarted clips are
    /// cancelled; sounding ones stop at the end of this operation unless it
    /// asks for them again.
    pub(super) fn cancel(&mut self, now: f64) -> Result<()> {
        let frame = self.now_frame(now);
        self.waiting.clear();
        for voice in &mut self.voices {
            if voice.start > frame {
                voice.stopping = Some(voice.start);
            } else if voice.end > frame {
                voice.stopping = Some(frame);
            }
        }
        Ok(())
    }
    pub(super) fn flush(&mut self) -> Result<()> {
        let clips = &mut self.clips;
        let mut stopped = Vec::new();
        // A stop the command ring cannot take yet is sent again next time.
        self.voices.retain(|voice| match voice.stopping {
            Some(at) => {
                let kept = clips.stop_over(voice.key, at, voice.fade_out).is_err();
                if !kept {
                    stopped.push((voice.sound.clone(), at));
                }
                kept
            }
            None => true,
        });
        // Its file stays until the fade is over, however late it begins.
        let tail = u64::from(self.rate) / 5;
        for (sound, at) in stopped {
            self.fades(sound, at + tail);
        }
        Ok(())
    }
    // ---- Controls -------------------------------------------------------
    /// Follow the Looper: track kinds, mute/solo, the record target and
    /// whether it records.
    pub(super) fn follow(
        &mut self,
        kinds: [TrackKind; TRACKS],
        audible: [bool; TRACKS],
        target: usize,
        looping: bool,
    ) -> bool {
        let target = target.min(TRACKS - 1);
        let changed = self.kinds != kinds
            || self.audible != audible
            || self.target != target
            || self.looping != looping;
        self.kinds = kinds;
        self.audible = audible;
        self.target = target;
        self.looping = looping;
        if changed {
            self.update_routes();
            self.changed();
        }
        self.settle();
        changed
    }
    /// Track `track` left the song (`looper::Command::RemoveTrack`): its
    /// input settings go back to a new track's (no monitoring, input 1, the
    /// first pair) and its clip latch clears. Its takes stay on disk: an
    /// undo brings its parts back.
    pub(super) fn forget_track(&mut self, track: usize) {
        if track >= TRACKS {
            return;
        }
        self.apply_track(track, TrackAudio::default());
        self.clipped[track] = false;
        self.input_clipped[track] = false;
        self.update_routes();
        self.changed();
    }
    /// The one writer of a track place's input settings: the shown value
    /// (`tracks[track]`) and the gain the capture and monitor apply
    /// (`input.gain`) change together, so the take is recorded at the
    /// gain the person sees.
    fn apply_track(&mut self, track: usize, settings: TrackAudio) {
        self.input.gain.set_db(track, settings.gain_db);
        self.tracks[track] = settings;
    }
    /// Track `track`'s input settings (a track place's, moved with its
    /// track: `loop_host.rs` follow_track_moves).
    pub(super) fn track_settings(&self, track: usize) -> Option<TrackAudio> {
        self.tracks.get(track).copied()
    }
    /// Give track `track` the input settings `settings` (its track moved
    /// here); its clip latch clears.
    pub(super) fn set_track_settings(&mut self, track: usize, settings: TrackAudio) {
        if track >= TRACKS || self.tracks[track] == settings {
            return;
        }
        self.apply_track(track, settings);
        self.clipped[track] = false;
        self.input_clipped[track] = false;
        self.update_routes();
        self.changed();
    }
    /// The song uses `n` tracks (the looper's `tracks_in_use`; at least
    /// one): the tracks past it stop metering, and keep no clip latch.
    pub(super) fn set_in_use(&mut self, n: usize) {
        let n = n.clamp(1, TRACKS);
        if n == self.in_use {
            return;
        }
        self.in_use = n;
        for t in n..TRACKS {
            self.levels[t] = f64::NEG_INFINITY;
            self.holds[t] = f64::NEG_INFINITY;
            self.clipped[t] = false;
            self.input_clipped[t] = false;
        }
        self.changed();
    }
    /// Tracks that became audio and still need their mixer route.
    pub(super) fn unrouted(&mut self) -> Vec<usize> {
        let mut out = Vec::new();
        for track in 0..TRACKS {
            if self.kinds[track].is_audio() && !self.routed[track] {
                self.routed[track] = true;
                out.push(track);
            }
        }
        out
    }
    pub(super) fn set_input(
        &mut self,
        track: usize,
        source: Option<Source>,
        monitor: Option<bool>,
    ) -> Result<()> {
        let config = self.tracks.get_mut(track).ok_or("Invalid audio track.")?;
        if let Some(source) = source {
            config.source = source;
        }
        if let Some(monitor) = monitor {
            config.monitor = monitor;
        }
        self.update_routes();
        self.changed();
        Ok(())
    }
    fn update_routes(&mut self) {
        let mut any = false;
        for track in 0..TRACKS {
            let on = self.kinds[track].is_audio()
                && self.tracks[track].monitor
                && self.audible[track]
                && self.stream.is_some();
            let route = if on {
                any = true;
                source_route(self.tracks[track].source)
            } else {
                AudioRoute::Off
            };
            self.routes[track].store(route as u8, Ordering::Release);
        }
        self.input.monitoring.store(any, Ordering::Release);
        self.apply_pair();
    }
    /// Choose the device pair track `track` records: `first` is its first
    /// channel (0-based; 0 is inputs 1/2, 2 is inputs 3/4). Refused while a
    /// take records.
    pub(super) fn set_input_pair(&mut self, track: usize, first: u32) -> Result<()> {
        if track >= TRACKS || first >= 64 {
            return Err("Invalid audio input channels.".into());
        }
        if self.tracks[track].first_channel == first {
            return Ok(());
        }
        if self.busy() {
            return self.refuse("Finish recording before changing the input channels.");
        }
        self.tracks[track].first_channel = first;
        self.update_routes();
        self.changed();
        Ok(())
    }
    /// Clear the clip latch of one track, or of every track.
    pub(super) fn clear_clip(&mut self, track: Option<usize>) -> Result<()> {
        match track {
            Some(t) if t >= TRACKS => return Err("Invalid audio track.".into()),
            Some(t) => {
                self.clipped[t] = false;
                self.input_clipped[t] = false;
            }
            None => {
                self.clipped = [false; TRACKS];
                self.input_clipped = [false; TRACKS];
            }
        }
        self.changed();
        Ok(())
    }
    /// Track `track`'s input gain in dB (−24 to +24): applied from the next
    /// sample, gliding (`audio_input::gain::Ramp`), to the take being
    /// written and the monitor alike. Allowed while recording: riding the
    /// level is part of recording.
    pub(super) fn set_gain(&mut self, track: usize, db: f64) -> Result<()> {
        if track >= TRACKS {
            return Err("Invalid audio track.".into());
        }
        if !audio_input::gain::valid_db(db) {
            return Err("The input gain is between -24 and +24 dB.".into());
        }
        self.apply_track(track, TrackAudio { gain_db: db, ..self.tracks[track] });
        self.changed();
        Ok(())
    }
    /// The Buffer step the input asks its device for: an open input
    /// reopens with it (refused while a take records).
    pub(super) fn set_buffer(&mut self, step: u32) -> Result<()> {
        if !crate::device::valid_buffer(step) {
            return Err("Choose a buffer of 128, 256, 512 or 1024.".into());
        }
        if step == self.buffer {
            return Ok(());
        }
        if self.busy() {
            return self.refuse("Finish recording before changing the buffer.");
        }
        self.buffer = step;
        if self.opening.is_some() || matches!(self.stream, Some(Stream::Device(_))) {
            self.close();
            self.open();
        }
        self.changed();
        Ok(())
    }
    pub(super) fn set_offset(&mut self, ms: f64) -> Result<()> {
        if !ms.is_finite() || ms.abs() > 250.0 {
            return Err("The latency trim is between -250 and 250 ms.".into());
        }
        self.offset_ms = ms;
        self.changed();
        Ok(())
    }
    pub(super) fn select_device(&mut self, id: Option<String>) -> Result<()> {
        if id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 1024)
        {
            return self.refuse("That audio input is not available.");
        }
        if self.busy() {
            return self.refuse("Finish recording before changing the audio input.");
        }
        let previous = std::mem::replace(&mut self.device, id);
        if self.stream.is_some() || self.opening.is_some() {
            // If the new input does not open, the one that worked comes back
            // and a notice says why.
            let worked = match &mut self.opening {
                Some(opening) => opening.fallback.take(),
                None => Some(previous),
            };
            self.close();
            self.open();
            if let Some(opening) = &mut self.opening {
                opening.fallback = worked;
            }
        }
        self.changed();
        Ok(())
    }
    pub(super) fn refresh_devices(&mut self) {
        self.devices = if self.simulated {
            vec![InputDevice {
                id: "test-input".into(),
                name: "Test input".into(),
                system_default: true,
                channels: None,
            }]
        } else {
            input_devices().unwrap_or_else(|e| {
                self.error = Some(e);
                Vec::new()
            })
        };
        self.changed();
    }
    /// Arm (or disarm) the audio record target: open (or close) the input.
    /// Opening a real device is when macOS asks for microphone access;
    /// nothing is recorded until a take begins. Refusals are notices.
    pub(super) fn arm(&mut self, enabled: bool) -> Result<()> {
        if !enabled {
            if self.busy() {
                return self.refuse("Finish recording before turning the input off.");
            }
            self.armed = false;
            self.pending = None;
            self.settle();
            self.changed();
            return Ok(());
        }
        if !self.target_is_audio() {
            return self.refuse("Choose an audio track to open the input.");
        }
        self.armed = true;
        self.open();
        self.changed();
        Ok(())
    }
    /// A command that begins a take on audio track `begins` opens its input
    /// first, so a missing or refused input is a notice, never a failed take.
    /// The command to run now; None: it waits for the input (the song plays
    /// on, `ready_command` hands it back) or is refused. Any other command
    /// about recording calls a waiting one off, Record itself included.
    pub(super) fn await_input(
        &mut self,
        command: looper::Command,
        begins: Option<usize>,
    ) -> Option<looper::Command> {
        use looper::Command::*;
        if matches!(
            command,
            Record | Stop(_) | Arm(_) | RecordTargets { .. } | Load(..) | Clear
        ) {
            if let Some((waiting, _)) = self.pending.take() {
                self.settle();
                self.changed();
                if matches!((waiting, &command), (Record, Record)) {
                    return None;
                }
            }
        }
        let Some(track) = begins else {
            return Some(command);
        };
        if self.stream.is_none() {
            self.open();
            self.pending = Some((command, std::time::Instant::now()));
            self.changed();
            return None;
        }
        if matches!(command, Record) {
            if let Err(why) = self.ready_for(track) {
                // The input's error says why when it has one.
                if let Some(why) = why {
                    let _ = self.refuse(why);
                }
                self.settle();
                return None;
            }
        }
        Some(command)
    }
    /// The command that waited for the input, once the input has answered.
    /// Record does not start without it; an Arm still moves the target.
    pub(super) fn ready_command(&mut self) -> Option<looper::Command> {
        let (command, since) = self.pending.as_ref()?;
        let record = matches!(command, looper::Command::Record);
        let late = record && since.elapsed() > RECORD_WAIT;
        if self.opening.is_some() && !late {
            return None;
        }
        let (command, _) = self.pending.take()?;
        if record && (late || self.stream.is_none()) {
            if late {
                let _ = self.refuse("The audio input took too long to open. Press Record again.");
            }
            self.settle();
            self.changed();
            return None;
        }
        Some(command)
    }
    /// Before any take starts on `track` (Record, or an Arm that moves the
    /// take): the input is open and the disk has room. Why not otherwise
    /// (`None`: the input's error says).
    fn ready_for(&mut self, track: usize) -> std::result::Result<(), Option<String>> {
        if self.stream.is_none() {
            return Err(None);
        }
        let rate = self.open_rate.unwrap_or(self.rate);
        let channels = self.tracks[track].source.channels();
        let free = self.free_bytes();
        audio_input::preflight(free, rate, channels).map_err(Some)?;
        Ok(())
    }
    /// Free bytes where takes are written (a test may say the disk is full).
    fn free_bytes(&mut self) -> Option<u64> {
        #[cfg(test)]
        if let Some(free) = self.disk_free {
            return Some(free);
        }
        self.store()
            .ok()
            .and_then(|dir| audio_input::free_bytes(&dir))
    }
    /// Begin opening the input device, on its own thread (no-op when open or
    /// opening); `opened` takes it in. A failure is the input's error, shown
    /// with the input.
    fn open(&mut self) {
        if self.stream.is_some() || self.opening.is_some() {
            return;
        }
        self.changed();
        let Some(home) = self.home.take() else {
            self.error = Some(LOST_INPUT.into());
            return;
        };
        let request = Request {
            simulated: self.simulated,
            device: self.device.clone(),
            buffer: self.buffer,
            input: self.input.clone(),
            anchor: self.anchor.clone(),
            #[cfg(test)]
            opener: self.opener.clone(),
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, opened) = mpsc::sync_channel(1);
        let off = cancelled.clone();
        let thread = std::thread::Builder::new()
            .name("note-audio-input-open".into())
            .spawn(move || {
                let mut result = home.reclaim(&off).and_then(|processor| {
                    if off.load(Ordering::Acquire) {
                        return Err((CALLED_OFF.into(), Some(Home::Here(Box::new(processor)))));
                    }
                    request.open(processor)
                });
                if off.load(Ordering::Acquire) {
                    result = Err((CALLED_OFF.into(), Home::called_off(result)));
                }
                // The session ended meanwhile: the stream closes here.
                let _ = sender.send(result);
            });
        match thread {
            Ok(_) => {
                self.error = None;
                self.opening = Some(Opening {
                    opened,
                    cancelled,
                    fallback: None,
                });
            }
            Err(e) => self.error = Some(format!("Open audio input: {e}")),
        }
    }
    /// Take in what the opening thread answered, if it has.
    fn opened(&mut self) {
        // One called off after its last look at `cancelled` left a stream.
        if let Some(Home::Opening(opened)) = &self.home {
            if let Ok(result) = opened.try_recv() {
                self.home = Home::called_off(result);
            }
        }
        let Some(opening) = &self.opening else {
            return;
        };
        let result = match opening.opened.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err((LOST_INPUT.into(), None)),
        };
        let fallback = self.opening.take().and_then(|o| o.fallback);
        match result {
            Ok(input) => {
                self.stream = Some(input.stream);
                self.returned = Some(input.returned);
                self.open_name = Some(input.name);
                self.open_rate = Some(input.rate);
                self.open_channels = Some(input.channels);
                self.error = None;
                self.silent_since = Some(self.input.frames.load(Ordering::Acquire));
            }
            Err((error, home)) => {
                self.home = home;
                if let Some(device) = fallback {
                    self.device = device;
                    self.notice = Notice::Said(error);
                    self.open();
                } else {
                    self.error = Some(error);
                }
            }
        }
        self.update_routes();
        self.settle();
        self.changed();
    }
    fn close(&mut self) {
        // One still opening is called off: its thread closes what it opens.
        if let Some(opening) = self.opening.take() {
            opening.cancelled.store(true, Ordering::Release);
            self.home = Some(Home::Opening(opening.opened));
        }
        if let Some(stream) = self.stream.take() {
            stream.close();
        }
        // Closing never waits for the stream to hand the processor back:
        // it is taken now if it is already home, else by
        // the next open, whose thread waits for it at most RETURN_WAIT.
        if let Some(mut returned) = self.returned.take() {
            self.home = Some(match returned.take() {
                Some(p) => Home::Here(Box::new(p)),
                None => Home::Returning(returned),
            });
        }
        self.open_name = None;
        self.open_rate = None;
        self.open_channels = None;
        self.silent_since = None;
        self.levels = [f64::NEG_INFINITY; TRACKS];
        self.holds = [f64::NEG_INFINITY; TRACKS];
        if self.notice == Notice::Silent {
            self.notice = Notice::None;
        }
        self.update_routes();
    }
    // ---- Loading ----------------------------------------------------------
    /// Load (or load again) a take. A take that cannot be asked for is
    /// `Missing`; the session carries on.
    fn request_load(&mut self, id: &str) {
        let audio = self.needs_audio(id);
        self.request(id, audio);
    }
    /// `request_load` when the take itself is to play.
    fn load_audio(&mut self, id: &str) {
        self.request(id, true);
    }
    fn request(&mut self, id: &str, audio: bool) {
        let rate = self.rate;
        let take = self
            .takes
            .entry(id.to_owned())
            .or_insert_with(|| Take::new(TakeState::Loading, rate, 1));
        if take.residence == Residence::Empty {
            return;
        }
        if take.residence == Residence::Blocked {
            take.residence = Residence::Unloaded;
        }
        if !note_core::loop_format::valid_audio_id(id) {
            take.state = TakeState::Missing;
            self.changed();
            return;
        }
        let sent = self.store().and_then(|dir| {
            self.loads
                .send(LoadOrder {
                    sound: Sound::own(id),
                    wav: take_path(&dir, id),
                    sidecar: sidecar_path(&dir, id),
                    rate,
                    audio,
                    version: false,
                })
                .map_err(|_| "The audio take loader stopped.".to_owned())
        });
        let take = self.takes.get_mut(id).unwrap();
        match sent {
            // A loaded take keeps playing until the new audio replaces it.
            Ok(()) if take.residence.handle().is_none() => take.residence = Residence::Loading,
            Ok(()) => {}
            Err(e) => {
                take.state = TakeState::Missing;
                self.notice = Notice::Said(format!("A take could not be loaded: {e}"));
            }
        }
        self.changed();
    }
    /// Follow the song: `known` are the takes its layers reference and
    /// `playing` those it plays (alternatives it does not play are known,
    /// not playing). Takes it no longer references are unloaded and
    /// forgotten (their files stay on disk, so undo can bring them back);
    /// takes it references are loaded, except alternatives that were
    /// unloaded to make room.
    pub(super) fn follow_document(&mut self, playing: BTreeSet<String>, known: BTreeSet<String>) {
        let gone: Vec<String> = self
            .takes
            .iter()
            .filter(|(id, take)| {
                !known.contains(*id) && take.state != TakeState::Recording && !self.writing(id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            if let Some(handle) = self.takes.remove(id).and_then(|t| t.residence.handle()) {
                self.release(handle);
            }
            self.waiting.retain(|w| &w.id != id);
            self.arrived.retain(|l| l.version || &l.sound.take != id);
        }
        if !gone.is_empty() || playing != self.playing {
            // Memory came back, or other takes play now and the rest may
            // make room: takes refused for memory may load now.
            for take in self.takes.values_mut() {
                if take.residence == Residence::Blocked {
                    take.residence = Residence::Unloaded;
                }
            }
            self.unblock_versions();
            self.changed();
        }
        for id in &known {
            if !self.takes.contains_key(id) {
                self.know(id);
            }
        }
        for id in &known {
            let load = match self.takes.get(id) {
                None => false,
                Some(take) if take.state == TakeState::Loading => {
                    take.residence == Residence::Unloaded
                        && (!self.playing_only || playing.contains(id))
                }
                Some(take) => {
                    playing.contains(id)
                        && take.state == TakeState::Ready
                        && take.residence == Residence::Unloaded
                        && self.wants_own(id)
                }
            };
            if load {
                self.request_load(id);
            }
        }
        self.playing = playing;
    }
    /// Unload a clip now, or as soon as the command ring has room.
    fn release(&mut self, handle: ClipHandle) {
        if self.clips.is_loaded(handle) && self.clips.unload(handle).is_err() {
            self.unloads.push(handle);
        }
    }
    /// Make room for `samples` of audio for take `id`. `Ok(true)`: install
    /// now; `Ok(false)`: room is coming back (try after the next render);
    /// `Err`: no room without unloading what the song plays.
    fn make_room(&mut self, id: &str, samples: usize) -> std::result::Result<bool, Refusal> {
        let refusal = match self.clips.refusal(samples) {
            None => return Ok(true),
            Some(Refusal::Busy) => return Ok(false),
            Some(refusal) => refusal,
        };
        let (returning_slots, mut returning_bytes) = self.clips.returning();
        let over = (self.clips.loaded_bytes() + samples * 4).saturating_sub(self.clips.budget());
        let enough = |slots: usize, bytes: usize| match refusal {
            Refusal::Slots => slots > 0,
            _ => bytes >= over,
        };
        if enough(returning_slots, returning_bytes) {
            return Ok(false);
        }
        // Unload takes the song does not play, least recently played first.
        let mut candidates: Vec<(u64, String)> = self
            .takes
            .iter()
            .filter(|(other, take)| {
                other.as_str() != id
                    && take.residence.handle().is_some()
                    && !(self.playing.contains(*other) && self.plays_own(other))
                    && !self.voices.iter().any(|v| v.sound == Sound::own(other))
                    && !self.waiting.iter().any(|w| &w.id == *other)
            })
            .map(|(other, take)| (take.used, other.clone()))
            .collect();
        candidates.sort();
        let mut slots = returning_slots;
        for (_, other) in candidates {
            let take = self.takes.get_mut(&other).unwrap();
            let handle = take.residence.handle().unwrap();
            take.residence = Residence::Unloaded;
            returning_bytes += take.frames as usize * take.channels as usize * 4;
            slots += 1;
            self.release(handle);
            if enough(slots, returning_bytes) {
                return Ok(false);
            }
        }
        Err(refusal)
    }
    /// Put a loaded take in the clip player and start the clips that were
    /// waiting for it. Returns the result when it must wait for room.
    fn install(&mut self, loaded: Loaded, frame: u64) -> Option<Loaded> {
        if loaded.version {
            return self.install_version(loaded);
        }
        let id = loaded.sound.take.clone();
        let Some(take) = self.takes.get_mut(&id) else {
            return None; // Forgotten while loading.
        };
        let samples = match &loaded.result {
            Ok((pcm, ..)) => pcm.as_ref().map(|pcm| pcm.len()),
            Err(_) => None,
        };
        match &loaded.result {
            Err(_) => {
                if take.residence == Residence::Loading {
                    take.residence = Residence::Unloaded;
                }
                take.state = TakeState::Missing;
            }
            Ok(_) => match samples.map_or(Ok(true), |n| self.make_room(&id, n)) {
                Ok(false) => return Some(loaded),
                Ok(true) | Err(_) => {
                    let room = samples.is_none_or(|n| self.clips.fits(n));
                    let Ok((pcm, channels, rate, frames, peaks, (truncated, error, source))) =
                        loaded.result
                    else {
                        unreachable!()
                    };
                    let take = self.takes.get_mut(&id).unwrap();
                    take.state = TakeState::Ready;
                    take.channels = channels;
                    take.rate = rate;
                    take.frames = frames;
                    // Read again for its audio alone, it looks the same.
                    let same = take.peaks.as_ref().is_some_and(|p| {
                        p.seconds == peaks.seconds && p.min == peaks.min && p.max == peaks.max
                    });
                    if !same {
                        take.peaks = Some(peaks);
                        take.peaks_revision += 1;
                    }
                    take.truncated = truncated;
                    take.error = error;
                    // What is known of it already stands: its tempo may have
                    // been settled since this was read (`count_take_at`).
                    if take.source == TakeSource::default() && source.from.is_none() {
                        take.source = source;
                    }
                    let old = take.residence.handle();
                    take.residence = Residence::Unloaded;
                    if pcm.is_none() {
                        // Only looked at: a version of it plays.
                        if let Some(old) = old {
                            take.residence = Residence::Loaded(old);
                        }
                        self.follow_again();
                        self.changed();
                        return None;
                    }
                    let pcm = pcm.unwrap_or_default();
                    if pcm.is_empty() {
                        // A file with no sound in it: nothing to play, and
                        // nothing wrong with NOTE.
                        self.takes.get_mut(&id).unwrap().residence = Residence::Empty;
                        self.notice = Notice::Said(EMPTY_TAKE.into());
                    } else if room {
                        match self.clips.install(pcm, channels) {
                            Ok(handle) => {
                                self.takes.get_mut(&id).unwrap().residence =
                                    Residence::Loaded(handle)
                            }
                            Err(e) => {
                                self.notice = Notice::Said(format!("A take could not load: {e}"))
                            }
                        }
                    } else {
                        self.takes.get_mut(&id).unwrap().residence = Residence::Blocked;
                        self.notice = Notice::Said(NO_ROOM.into());
                    }
                    if let Some(old) = old {
                        self.release(old);
                    }
                }
            },
        }
        self.changed();
        self.follow_again();
        // Clips that were asked for while loading start now if they are
        // still due.
        let mut later = Vec::new();
        for mut clip in std::mem::take(&mut self.waiting) {
            if clip.id != id {
                later.push(clip);
                continue;
            }
            if self.takes[&id].residence.handle().is_none()
                || clip.end <= frame + START_MARGIN_FRAMES
            {
                continue;
            }
            clip.start = clip.start.max(frame + START_MARGIN_FRAMES);
            let _ = self.start_clip(clip);
        }
        self.waiting.extend(later);
        None
    }
    pub fn peaks(&self, id: &str) -> Option<Peaks> {
        self.takes.get(id).and_then(|t| t.peaks.clone())
    }
    fn finished(&mut self, report: TakeReport) -> Result<()> {
        let dir = report
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let output = self
            .recording
            .iter()
            .chain(&self.closing)
            .find(|r| r.id == report.id)
            .and_then(|r| r.output.frames_per_second());
        let bpm = self
            .recording
            .iter()
            .chain(&self.closing)
            .find(|r| r.id == report.id)
            .map_or(0.0, |r| r.bpm);
        // A refusal goes with the take it was refused during, never with an
        // older one finishing late.
        if matches!(&self.notice, Notice::Refused { during: Some(id), .. } if *id == report.id) {
            self.notice = Notice::None;
        }
        // Output frames per input frame, against the host clock, relative
        // to nominal: 1 when both devices share a clock.
        let drift = match (output, report.measured_rate) {
            (Some(out), Some(input)) if out > 0.0 && input > 0.0 => {
                (out / f64::from(self.rate)) / (input / f64::from(report.rate))
            }
            _ => 1.0,
        };
        let mut sidecar = json!({"version":1,"id":report.id,"rate":report.rate,"channels":report.channels,
            "frames":report.frames,"outputRate":self.rate,"drift":drift,"measuredInputRate":report.measured_rate,
            "measuredOutputRate":output,"padded":report.padded,"gapFrames":report.gap_frames,
            "disconnected":report.disconnected,"truncated":report.truncated,"error":report.error,"offsetMs":self.offset_ms});
        if bpm > 0.0 {
            sidecar["tempo"] = json!(bpm);
        }
        if let Err(e) = std::fs::write(
            sidecar_path(&dir, &report.id),
            serde_json::to_vec_pretty(&sidecar).unwrap_or_default(),
        ) {
            self.notice = Notice::Said(format!("The take's timing notes could not be saved: {e}"));
        }
        if report.disconnected {
            self.notice = Notice::Said("The audio input disconnected. The take was kept.".into());
        }
        self.written(&report.id);
        if let Some(take) = self.takes.get_mut(&report.id) {
            take.state = TakeState::Loading;
            take.truncated = report.truncated;
            take.error = report.error.clone();
            take.source = TakeSource {
                tempo: (bpm > 0.0).then_some(bpm),
                ..TakeSource::default()
            };
            take.frames = report.frames;
            take.rate = report.rate;
            take.channels = report.channels;
            take.residence = Residence::Loading;
        }
        self.settle();
        let id = &report.id;
        let order = LoadOrder {
            sound: Sound::own(id),
            wav: take_path(&dir, id),
            sidecar: sidecar_path(&dir, id),
            rate: self.rate,
            audio: true,
            version: false,
        };
        if self.loads.send(order).is_err() {
            if let Some(take) = self.takes.get_mut(&report.id) {
                take.residence = Residence::Unloaded;
                take.state = TakeState::Missing;
            }
            self.notice =
                Notice::Said("The take was saved, but the audio take loader stopped.".into());
        }
        self.changed();
        Ok(())
    }
    // ---- Pump -------------------------------------------------------------
    /// Never fails: anything that goes wrong with a take is a notice, and
    /// the session carries on.
    pub(super) fn pump(&mut self, now: f64) -> Result<()> {
        self.pumps += 1;
        self.opened();
        let frame = self.now_frame(now);
        self.clips.collect();
        let clips = &mut self.clips;
        self.unloads
            .retain(|h| clips.is_loaded(*h) && clips.unload(*h).is_err());
        self.voices
            .retain(|v| v.end > frame || v.stopping.is_some());
        self.waiting.retain(|w| w.end > frame);
        if let Some(anchor) = self.anchor.read() {
            for recording in self.recording.iter_mut().chain(&mut self.closing) {
                recording.heard(anchor);
            }
        }
        while let Some(event) = self.held.pop_front().or_else(|| self.recorder.try_event()) {
            match event {
                RecorderEvent::Started { .. } => {}
                RecorderEvent::Progress { id, frames } => {
                    if let Some(take) = self.takes.get_mut(&id) {
                        take.frames = frames;
                    }
                }
                RecorderEvent::Overflow { total, .. } => {
                    let ms = total as f64 / f64::from(self.open_rate.unwrap_or(self.rate)) * 1e3;
                    self.notice = Notice::Said(format!(
                        "The disk fell behind while recording: {ms:.0} ms of this take are silence."
                    ));
                    self.changed();
                }
                RecorderEvent::Finished(report) => {
                    let _ = self.finished(report);
                }
                RecorderEvent::Failed { id, error } => self.take_failed(&id, &error),
            }
        }
        while let Ok(loaded) = self.loaded.try_recv() {
            self.arrived.push_back(loaded);
        }
        while let Some(loaded) = self.arrived.pop_front() {
            if let Some(back) = self.install(loaded, frame) {
                self.arrived.push_front(back);
                break;
            }
        }
        if self.input.disconnected.load(Ordering::Acquire) && self.stream.is_some() {
            self.close();
            self.armed = false;
            self.lost = true;
            if matches!(self.notice, Notice::None | Notice::Silent) {
                self.notice = Notice::Said("The audio input disconnected.".into());
            }
            self.changed();
        }
        let peaks = self.input.take_peaks();
        if let Some(since) = self.silent_since {
            let frames = self.input.frames.load(Ordering::Acquire);
            let rate = f64::from(self.open_rate.unwrap_or(self.rate));
            if peaks[0] > 0.0 || peaks[1] > 0.0 {
                self.silent_since = None;
                if self.notice == Notice::Silent {
                    self.notice = Notice::None;
                    self.changed();
                }
            } else if frames.saturating_sub(since) as f64 >= SILENT_SECONDS * rate
                && matches!(self.notice, Notice::None | Notice::Said(_))
            {
                // Said once (an older take's words give way to it; a fresh
                // refusal does not); sound arriving later takes it back.
                self.notice = Notice::Silent;
                self.changed();
            }
        }
        // The input captures one pair (the target's, or a take's): a track
        // that records another pair hears nothing of it, so it shows no
        // level (`-inf`, the wire's null) and its hold and clip latch stay.
        let channels = self.input.channels.load(Ordering::Acquire);
        let open_pair = self.input.pair();
        for track in 0..TRACKS {
            let pair = audio_input::capture::input_pair(self.tracks[track].first_channel, channels);
            // A track the song does not use hears nothing.
            if pair != open_pair || track >= self.in_use {
                self.levels[track] = f64::NEG_INFINITY;
                self.holds[track] = f64::NEG_INFINITY;
                continue;
            }
            let raw = match self.tracks[track].source {
                Source::Mono(0) => peaks[0],
                Source::Mono(_) => peaks[1],
                Source::Stereo => peaks[0].max(peaks[1]),
            };
            // The meter reads after the track's gain: what is recorded.
            let level = raw * self.input.gain.get(track);
            // Hold the peak briefly so the UI's polls see it.
            let peak = db(level);
            let fallen = peak.max(self.levels[track] - 1.5);
            self.levels[track] = if fallen < LEVEL_FLOOR_DB {
                f64::NEG_INFINITY
            } else {
                fallen
            };
            if peak >= self.holds[track] {
                self.holds[track] = peak;
                self.held_at[track] = now;
            } else if now - self.held_at[track] >= PEAK_HOLD_SECONDS {
                self.holds[track] = self.levels[track];
            }
            // Two clips: the gained signal reached full scale (turn Gain
            // down), or the device delivered full scale already (clipped at
            // the converter: no gain here can fix it).
            let at_converter = db(raw) >= CLIP_DBFS;
            if (peak >= CLIP_DBFS || at_converter) && !self.clipped[track] {
                self.clipped[track] = true;
                self.changed();
            }
            if at_converter && !self.input_clipped[track] {
                self.input_clipped[track] = true;
                self.changed();
            }
        }
        Ok(())
    }
    pub fn recording(&self) -> bool {
        self.busy()
    }
    /// Take `id` is recording or still being written.
    fn writing(&self, id: &str) -> bool {
        self.recording
            .iter()
            .chain(&self.closing)
            .any(|r| r.id == id)
    }
    /// The recorder is done with take `id` (finished or failed).
    fn written(&mut self, id: &str) {
        if self.recording.as_ref().is_some_and(|r| r.id == id) {
            self.recording = None;
        }
        self.closing.retain(|r| r.id != id);
    }
    pub fn snapshot(&self) -> AudioTracksSnapshot {
        let latency = |anchor: Option<audio_input::OutputAnchor>| {
            anchor.map(|a| (a.playback_ns.saturating_sub(a.callback_ns)) as f64 / 1e6)
        };
        let output = self.anchor.read();
        let input_ms = match (self.input.anchor(), output) {
            (Some(input), Some(out)) if self.stream.is_some() && input.rate > 0 => {
                let delivered = out.host_now_ns(input.mono_ns) as f64;
                let captured_end =
                    input.capture_ns as f64 + f64::from(input.frames) / f64::from(input.rate) * 1e9;
                Some(((delivered - captured_end) / 1e6).max(0.0))
            }
            _ => None,
        };
        AudioTracksSnapshot {
            kinds: self.kinds,
            tracks: self.tracks,
            devices: self.devices.clone(),
            selected: self.device.clone(),
            armed: self.armed,
            open: self.stream.is_some(),
            name: self.open_name.clone(),
            rate: self.open_rate,
            channels: self.open_channels,
            simulated: self.simulated,
            error: self.error.clone(),
            notice: self.notice.text(),
            xruns: self.input.xruns.load(Ordering::Relaxed),
            dropped_frames: self.input.dropped_frames.load(Ordering::Relaxed),
            input_pair: self.stream.is_some().then(|| self.input.pair()),
            overs: self.input.overs.load(Ordering::Acquire),
            input_ms,
            output_ms: latency(output),
            mixer_ms: self.bus_latency() as f64 / f64::from(self.rate) * 1000.0,
            offset_ms: self.offset_ms,
            takes: self
                .takes
                .iter()
                .map(|(id, t)| TakeView {
                    id: id.clone(),
                    state: t.state,
                    seconds: t.frames as f64 / f64::from(t.rate.max(1)),
                    rate: t.rate,
                    channels: t.channels,
                    peaks_revision: t.peaks_revision,
                    loaded: self.in_memory(id),
                    no_room: t.residence == Residence::Blocked || self.version_blocked(id),
                    truncated: t.truncated,
                    source: t.source.clone(),
                    error: t.error.clone(),
                })
                .collect(),
            // The newest take still being written.
            recording: self
                .recording
                .as_ref()
                .or(self.closing.last())
                .map(|r| r.id.clone()),
            levels: self.stream.is_some().then_some(self.levels),
            holds: self.stream.is_some().then_some(self.holds),
            clipped: self.clipped,
            input_clipped: self.input_clipped,
            buffer: self.buffer,
            attitudes: self.attitudes.clone(),
            environments: self.environments.clone(),
            loaded_bytes: self.clips.loaded_bytes() as u64,
            budget_bytes: self.clips.budget() as u64,
            recovered: self
                .recovered
                .iter()
                .filter(|r| r.settled)
                .cloned()
                .collect(),
            imports: self.imports.views.clone(),
            tempo_offer: self.imports.offer.clone(),
            revision: self.revision,
        }
    }
    /// Wait (bounded) for the current take to be written, input still open.
    pub(super) fn finish_takes(&mut self, timeout: std::time::Duration) {
        let deadline = std::time::Instant::now() + timeout;
        while self.busy() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            let event = self.held.pop_front().or_else(|| {
                self.recorder
                    .recv_timeout(left.min(std::time::Duration::from_millis(50)))
            });
            match event {
                Some(RecorderEvent::Finished(report)) => {
                    let _ = self.finished(report);
                }
                Some(RecorderEvent::Failed { id, .. }) if self.writing(&id) => {
                    self.written(&id);
                    self.settle();
                }
                _ => {}
            }
        }
    }
    /// Close the input and finish any take (session end).
    pub(super) fn shutdown(&mut self) {
        let _ = self.clips.stop_all(0);
        self.pending = None;
        self.close();
    }
    /// Open the input with a caller-driven lease instead of a device: the
    /// caller delivers device buffers through the lease (`process`) and
    /// drops it before the input closes.
    pub(super) fn arm_external(
        &mut self,
        rate: u32,
        channels: usize,
    ) -> Result<audio_input::InputLease> {
        if self.stream.is_some() {
            return Err("The audio input is already open.".into());
        }
        let home = self.home.take().ok_or("The audio input is still opening.")?;
        let mut processor = home
            .reclaim(&AtomicBool::new(false))
            .map_err(|(error, home)| {
                self.home = home;
                error
            })?;
        processor.attach(rate, channels);
        let (lease, returned) = audio_input::lend(processor);
        self.stream = Some(Stream::External);
        self.returned = Some(returned);
        self.armed = true;
        self.silent_since = Some(self.input.frames.load(Ordering::Acquire));
        self.open_name = Some("External input".into());
        self.open_rate = Some(rate);
        self.open_channels = Some(channels as u16);
        self.error = None;
        self.update_routes();
        self.changed();
        Ok(lease)
    }
}
impl Request {
    fn open(&self, processor: audio_input::InputProcessor) -> Opened {
        #[cfg(test)]
        if let Some(opener) = &self.opener {
            return opener(processor);
        }
        if self.simulated {
            self.virtual_input(processor)
        } else {
            self.device_input(processor)
        }
    }
    fn virtual_input(&self, mut processor: audio_input::InputProcessor) -> Opened {
        let back = |processor| Some(Home::Here(Box::new(processor)));
        let path = std::env::var_os("NOTE_DESKTOP_INPUT_FILE").map(PathBuf::from);
        let wav = match path.as_deref().map(audio_input::read_wav) {
            Some(Ok(wav)) => wav,
            Some(Err(e)) => return Err((format!("Test input: {e}"), back(processor))),
            None => return Err(("No test input file.".into(), back(processor))),
        };
        let env = |key: &str, fallback: f64| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(fallback)
        };
        let options = audio_input::VirtualOptions {
            latency_ns: (env("NOTE_DESKTOP_INPUT_LATENCY_MS", 5.0).clamp(0.0, 500.0) * 1e6) as u64,
            ppm: env("NOTE_DESKTOP_INPUT_PPM", 0.0).clamp(-1000.0, 1000.0),
            ..Default::default()
        };
        let source = match audio_input::VirtualInput::new(wav, options) {
            Ok(s) => s,
            Err(e) => return Err((e, back(processor))),
        };
        let (rate, channels) = (source.rate(), source.channels());
        processor.attach(rate, channels);
        let (lease, returned) = audio_input::lend(processor);
        let anchor = self.anchor.clone();
        let clock = move || anchor.read().map(|a| a.host_now_ns(mono_ns()));
        match audio_input::spawn_virtual_input(source, lease, clock) {
            Ok(handle) => Ok(OpenInput {
                stream: Stream::Virtual(handle),
                returned,
                name: "Test input".into(),
                rate,
                channels: channels as u16,
            }),
            Err(e) => Err((e, Some(Home::Returning(returned)))),
        }
    }
    fn device_input(&self, processor: audio_input::InputProcessor) -> Opened {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let back = |processor| Some(Home::Here(Box::new(processor)));
        if cfg!(test) {
            // Unit tests never open a real microphone: they lend the input
            // (`arm_external`) or simulate one.
            return Err((
                "Tests never open a real audio input.".into(),
                back(processor),
            ));
        }
        let host = cpal::default_host();
        let device = match &self.device {
            Some(id) => id.parse().ok().and_then(|id| host.device_by_id(&id)),
            None => host.default_input_device(),
        };
        let Some(device) = device else {
            return Err((
                "No audio input is connected.".into(),
                back(processor),
            ));
        };
        let config = match device.default_input_config() {
            Ok(c) => c,
            Err(e) => {
                return Err((
                    format!("Audio input configuration: {e}"),
                    back(processor),
                ))
            }
        };
        let rate = config.sample_rate();
        let format = config.sample_format();
        let mut stream_config = config.config();
        let channels = stream_config.channels as usize;
        if channels == 0
            || channels > 64
            || !(8000..=384000).contains(&rate)
            || !matches!(
                format,
                cpal::SampleFormat::F32
                    | cpal::SampleFormat::I16
                    | cpal::SampleFormat::I32
                    | cpal::SampleFormat::U16
            )
        {
            return Err((
                "This audio input's format is not supported.".into(),
                back(processor),
            ));
        }
        // Taken off every capture time. Read again once the stream runs
        // (opening it may settle the device's rate); a rate, buffer or device
        // change closes the input, and the next open reads it afresh.
        let read_latency = || timing::latency_ns(&device, timing::Side::Input);
        let latency = Arc::new(AtomicU64::new(read_latency()));
        // The output's Buffer step (`device::buffer_frames_for`, the same
        // milliseconds) when the device supports it, else its default; a
        // device that refuses the size when the stream opens gets its
        // default. Each try lends the processor; a refused stream drops its
        // callback, which returns it for the next. Nothing downstream
        // assumes the size: takes are placed by capture timestamps, and the
        // monitor sizes its fill from the callbacks it sees.
        let preferred = crate::device::buffer_size_for(config.buffer_size(), self.buffer, rate);
        let mut sizes = vec![preferred];
        if preferred != cpal::BufferSize::Default {
            sizes.push(cpal::BufferSize::Default);
        }
        let mut processor = Some(processor);
        let mut stream = Err(String::new());
        let mut returned: Option<audio_input::InputReturned> = None;
        for size in sizes {
            let mut lent = match processor.take() {
                Some(p) => p,
                None => match returned.as_mut().map(audio_input::InputReturned::reclaim) {
                    Some(Ok(p)) => p,
                    Some(Err(e)) => return Err((e, returned.map(Home::Returning))),
                    None => break,
                },
            };
            lent.attach(rate, channels);
            let (lease, back) = audio_input::lend(lent);
            returned = Some(back);
            stream_config.buffer_size = size;
            let shared = self.input.clone();
            let errors = move |error: cpal::Error| match error.kind() {
                cpal::ErrorKind::Xrun => shared.note_xrun(),
                cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied => {}
                _ => shared.note_disconnected(),
            };
            let latency = latency.clone();
            macro_rules! build {
                ($t:ty) => {{
                    let mut lease = lease;
                    device.build_input_stream::<$t, _, _>(
                        stream_config.clone(),
                        move |data: &[$t], info: &cpal::InputCallbackInfo| {
                            let latency = latency.load(Ordering::Relaxed);
                            lease.process(data, channels, timing::input_stamp(info.timestamp(), latency))
                        },
                        errors,
                        None,
                    )
                }};
            }
            let built = match format {
                cpal::SampleFormat::F32 => build!(f32),
                cpal::SampleFormat::I16 => build!(i16),
                cpal::SampleFormat::I32 => build!(i32),
                _ => build!(u16),
            };
            stream = built.map_err(|e| e.to_string()).and_then(|s| {
                s.play().map_err(|e| e.to_string())?;
                Ok(s)
            });
            if stream.is_ok() {
                break;
            }
        }
        let Some(returned) = returned else {
            return Err((
                "The audio input is not available.".into(),
                processor.and_then(back),
            ));
        };
        match stream {
            Ok(stream) => {
                latency.store(read_latency(), Ordering::Relaxed);
                Ok(OpenInput {
                    stream: Stream::Device(stream),
                    returned,
                    name: device.to_string(),
                    rate,
                    channels: channels as u16,
                })
            }
            Err(e) => {
                let message = if e.to_lowercase().contains("permission") {
                    "NOTE needs microphone access. Allow it in System Settings, Privacy & Security, Microphone.".to_owned()
                } else {
                    format!("Open audio input: {e}")
                };
                Err((message, Some(Home::Returning(returned))))
            }
        }
    }
}
impl Drop for AudioTracks {
    fn drop(&mut self) {
        self.close();
    }
}
/// Input device enumeration: an ordinary background operation.
pub fn input_devices() -> Result<Vec<InputDevice>> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.id().ok());
    let devices = host
        .input_devices()
        .map_err(|e| format!("List audio inputs: {e}"))?;
    Ok(devices
        .take(128)
        .filter_map(|device| {
            let id = device.id().ok()?;
            let text = id.to_string();
            if text.is_empty() || text.len() > 1024 {
                return None;
            }
            Some(InputDevice {
                system_default: default.as_ref() == Some(&id),
                id: text,
                name: device.to_string(),
                channels: device.default_input_config().ok().map(|c| c.channels()),
            })
        })
        .collect())
}

impl Host {
    /// Give this host the renderer's audio-track port (before the renderer
    /// is lent to a stream). Interactive hosts only.
    pub fn attach_audio_tracks(&mut self, port: TrackPort) -> Result<()> {
        if !self.interactive || self.audio.is_some() {
            return Err("Audio tracks need one interactive host.".into());
        }
        self.audio = Some(Box::new(AudioTracks::new(port)?));
        self.sync_audio_tracks()
    }
    fn audio_tracks(&mut self) -> Result<&mut AudioTracks> {
        self.audio
            .as_deref_mut()
            .ok_or_else(|| "Audio tracks are not available here.".to_owned())
    }
    /// Where takes are stored: the app's data folder, next to the autosave.
    pub fn set_audio_directory(&mut self, dir: PathBuf) -> Result<()> {
        self.audio_tracks()?.set_directory(dir)
    }
    /// Make `track` record notes or audio (the Looper decides whether the
    /// track may change). Returns whether the track now has `kind`.
    pub fn set_track_kind(&mut self, track: usize, kind: TrackKind) -> Result<bool> {
        let response =
            self.loop_command(note_core::looper::Command::SetKind(track as f64, kind))?;
        Ok(matches!(response, note_core::looper::Response::Bool(true)))
    }
    pub fn set_audio_input(
        &mut self,
        track: usize,
        source: Option<Source>,
        monitor: Option<bool>,
    ) -> Result<()> {
        self.audio_tracks()?.set_input(track, source, monitor)
    }
    /// A refused audio-track control (a performer's request that cannot
    /// apply now) becomes the audio tracks' notice; the session carries on.
    pub fn refuse_audio(&mut self, text: impl Into<String>) {
        if let Some(audio) = self.audio.as_mut() {
            let _ = audio.refuse(text);
        }
    }
    pub fn arm_audio(&mut self, enabled: bool) -> Result<()> {
        self.audio_tracks()?.arm(enabled)
    }
    /// Open the audio input with a caller-driven lease (see
    /// `AudioTracks::arm_external`).
    pub fn arm_audio_external(
        &mut self,
        rate: u32,
        channels: usize,
    ) -> Result<audio_input::InputLease> {
        self.audio_tracks()?.arm_external(rate, channels)
    }
    /// Choose the device channel pair `track` records (`first`: its first
    /// channel, 0-based).
    pub fn set_audio_input_pair(&mut self, track: usize, first: u32) -> Result<()> {
        self.audio_tracks()?.set_input_pair(track, first)
    }
    pub fn select_audio_input(&mut self, id: Option<String>) -> Result<()> {
        self.audio_tracks()?.select_device(id)
    }
    pub fn refresh_audio_inputs(&mut self) -> Result<()> {
        self.audio_tracks()?.refresh_devices();
        Ok(())
    }
    /// Clear a track's input clip latch (`None`: every track's).
    pub fn clear_audio_clip(&mut self, track: Option<usize>) -> Result<()> {
        self.audio_tracks()?.clear_clip(track)
    }
    /// Load only the takes the song plays (a bounce), never alternatives
    /// it does not play.
    pub fn load_only_playing_takes(&mut self) -> Result<()> {
        self.audio_tracks()?.playing_only = true;
        Ok(())
    }
    /// The most take audio this host may hold in memory (bytes); clips
    /// already loaded stay.
    pub fn set_audio_clip_budget(&mut self, bytes: usize) -> Result<()> {
        self.audio_tracks()?.clips.set_budget(bytes);
        Ok(())
    }
    /// Track `track`'s input gain, dB (−24 to +24).
    pub fn set_audio_gain(&mut self, track: usize, db: f64) -> Result<()> {
        self.audio_tracks()?.set_gain(track, db)
    }
    /// The Buffer step the audio input opens with (the output's; a session
    /// without audio tracks has nothing to reopen).
    pub fn set_audio_buffer(&mut self, step: u32) -> Result<()> {
        match self.audio.as_mut() {
            Some(audio) => audio.set_buffer(step),
            None => Ok(()),
        }
    }
    pub fn set_audio_offset(&mut self, ms: f64) -> Result<()> {
        self.audio_tracks()?.set_offset(ms)
    }
    /// Give track `track` its sound: an attitude character and an
    /// environment override (`None`: the song's shared environment), by
    /// character id, at the characters' own axes. The sound fields own it
    /// (`control::sound`): both become one chain on the track's sound slot,
    /// whatever the track's kind, and the song keeps it.
    pub fn set_track_sound(
        &mut self,
        track: usize,
        attitude: Option<&str>,
        environment: Option<&str>,
    ) -> Result<()> {
        self.choose_track_sound(track, attitude, environment)
    }
    pub fn audio_peaks(&self, id: &str) -> Option<Peaks> {
        self.audio.as_ref()?.peaks(id)
    }
    pub fn audio_snapshot(&self) -> Option<AudioTracksSnapshot> {
        self.audio.as_deref().map(AudioTracks::snapshot)
    }
    /// Input overruns (the input device missed a deadline) since the
    /// session began: counted, never a loss (one relaxed load, no snapshot).
    pub fn audio_input_overruns(&self) -> u64 {
        self.audio
            .as_deref()
            .map_or(0, |audio| audio.input.xruns.load(Ordering::Relaxed))
    }
    /// An audio take is still being written (its file is a `.partial`
    /// until the recorder finishes it).
    pub fn audio_takes_writing(&self) -> bool {
        self.audio.as_deref().is_some_and(AudioTracks::recording)
    }
    /// Follow the Looper's track kinds, mute/solo and document: route new
    /// audio tracks into the mixer and load the takes the document plays.
    pub(super) fn sync_audio_tracks(&mut self) -> Result<()> {
        let Some(view) = self.looping.as_ref().and_then(|l| l.snapshot.clone()) else {
            return Ok(());
        };
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        let tracks = &view.state.tracks;
        let soloing = tracks.iter().any(|t| t.soloed);
        let kinds = std::array::from_fn(|t| tracks.get(t).map(|i| i.kind).unwrap_or_default());
        let audible = std::array::from_fn(|t| {
            tracks
                .get(t)
                .is_some_and(|i| !i.muted && (!soloing || i.soloed))
        });
        let looping = view.state.phase.in_pass();
        // The audio target: the armed audio track, or the audio track
        // recording alongside the armed MIDI track.
        let target = view.state.with_audio.unwrap_or(view.state.armed);
        audio.set_in_use(view.state.tracks_in_use.unwrap_or(TRACKS));
        audio.follow(kinds, audible, target, looping);
        let routes = audio.unrouted();
        // The first audio track lists the inputs (listing opens nothing).
        if !routes.is_empty() && audio.devices.is_empty() {
            audio.refresh_devices();
        }
        let mut playing = BTreeSet::new();
        let mut known = BTreeSet::new();
        let mut parts = Vec::new();
        for layer in view.document.as_ref().iter().flat_map(|d| &d.layers) {
            if let Some(clip) = &layer.audio {
                let active = layer.active != Some(false);
                if active {
                    playing.insert(clip.id.clone());
                }
                known.insert(clip.id.clone());
                parts.push(follow::Part {
                    take: clip.id.clone(),
                    tempo: clip.tempo,
                    track: layer.track as usize,
                    start: layer.span.map_or(clip.at, |span| span[0]).max(0.0),
                    active,
                });
            }
        }
        audio.follow_parts(parts);
        audio.follow_document(playing, known);
        for track in routes {
            self.send_mixer(crate::render::MixerControl::Input { track })?;
        }
        Ok(())
    }
}
