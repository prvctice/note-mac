//! The take writer: places captured blocks on the musical timeline and streams
//! them to disk. `TakeWriter` is pure logic; `Recorder` runs it on a thread.
use super::capture::{Block, InputShared, RecordConsumer, BLOCK_FRAMES};
use super::clock::RateEstimator;
use super::wav::WavWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

/// Which device channels a take keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// One channel: 0 = first device channel, 1 = second.
    Mono(u8),
    Stereo,
}

impl Source {
    pub fn channels(self) -> u16 {
        match self {
            Source::Mono(_) => 1,
            Source::Stereo => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeSpec {
    pub id: String,
    pub path: PathBuf,
    /// Host ns that must become file sample 0.
    pub start_ns: i128,
    pub channels: Source,
    /// Manual latency trim: positive = audio is shifted earlier.
    pub offset_ns: i64,
    /// The audio track it records: its input gain
    /// (`InputShared::gain`) is applied to every sample before it is written.
    pub track: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TakeReport {
    pub id: String,
    pub path: PathBuf,
    pub frames: u64,
    pub rate: u32,
    pub channels: u16,
    /// Leading zeros: capture began after the take's start.
    pub padded: u64,
    /// Zeros inserted for frames the record ring dropped.
    pub gap_frames: u64,
    /// Input clock rate fitted from block timestamps (needs ≥ 1 s).
    pub measured_rate: Option<f64>,
    /// Capture time of the first real input sample in the file.
    pub first_capture_ns: Option<u64>,
    /// The device disconnected or the input stream changed mid-take; the
    /// file holds everything recorded before that.
    pub disconnected: bool,
    /// The take ended early: the disk stopped taking writes (`error` says
    /// why) or it was recovered after the app closed mid-take. The file
    /// holds everything up to the last good frame.
    pub truncated: bool,
    pub error: Option<String>,
}

/// Pure placement state machine. Feed it blocks in ring order; drain the
/// interleaved output with `pending`/`clear_pending`.
pub struct TakeWriter {
    spec: TakeSpec,
    rate: u32,
    stream: Option<u32>,
    /// Input index that lands at file frame 0, once a block reached the start.
    origin: Option<i128>,
    /// File frames emitted so far (padding and gaps included).
    frames: u64,
    end_ns: Option<i128>,
    end_frames: Option<u64>,
    truncate: Option<u64>,
    pending: Vec<f32>,
    padded: u64,
    gap_frames: u64,
    estimator: RateEstimator,
    first_capture_ns: Option<u64>,
    interrupted: bool,
    done: bool,
}

impl TakeWriter {
    pub fn new(spec: TakeSpec) -> Self {
        Self {
            spec,
            rate: 0,
            stream: None,
            origin: None,
            frames: 0,
            end_ns: None,
            end_frames: None,
            truncate: None,
            pending: Vec::new(),
            padded: 0,
            gap_frames: 0,
            estimator: RateEstimator::new(),
            first_capture_ns: None,
            interrupted: false,
            done: false,
        }
    }

    pub fn spec(&self) -> &TakeSpec {
        &self.spec
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn frames(&self) -> u64 {
        self.frames
    }
    pub fn end_frames(&self) -> Option<u64> {
        self.end_frames
    }
    pub fn is_anchored(&self) -> bool {
        self.origin.is_some()
    }
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// Zeros written for frames the record ring dropped, so far.
    pub fn gap_frames(&self) -> u64 {
        self.gap_frames
    }
    pub fn pending(&self) -> &[f32] {
        &self.pending
    }
    pub fn clear_pending(&mut self) {
        self.pending.clear();
    }
    /// Frames the file must be cut back to (a stop that arrived after its
    /// end had already been written). Taken once.
    pub fn take_truncation(&mut self) -> Option<u64> {
        self.truncate.take()
    }

    fn ns_to_frames(&self, ns: i128) -> i128 {
        (ns as f64 * self.rate as f64 / 1e9).round() as i128
    }

    fn update_end(&mut self) {
        let Some(end_ns) = self.end_ns else { return };
        if self.rate == 0 {
            return;
        }
        let end = self.ns_to_frames(end_ns - self.spec.start_ns).max(0) as u64;
        self.end_frames = Some(end);
        if self.frames >= end {
            let excess = (self.frames - end) as usize * self.spec.channels.channels() as usize;
            if excess <= self.pending.len() {
                self.pending.truncate(self.pending.len() - excess);
            } else {
                self.truncate = Some(end);
                self.pending.clear();
            }
            self.frames = end;
            self.done = true;
        }
    }

    fn emit_zeros(&mut self, frames: u64) -> u64 {
        let frames = match self.end_frames {
            Some(end) => frames.min(end.saturating_sub(self.frames)),
            None => frames,
        };
        let samples = frames as usize * self.spec.channels.channels() as usize;
        self.pending.resize(self.pending.len() + samples, 0.0);
        self.frames += frames;
        frames
    }

    /// Feed the next block from the record ring, captured at `rate`.
    pub fn push(&mut self, block: &Block, rate: u32) {
        let samples = block.frames();
        if self.done || rate == 0 || samples.is_empty() {
            return;
        }
        match self.stream {
            Some(stream) if stream != block.stream || rate != self.rate => {
                // A different input stream: its index and clock do not continue ours.
                self.interrupted = true;
                self.done = true;
                return;
            }
            None => {
                self.stream = Some(block.stream);
                self.rate = rate;
                self.update_end();
                if self.done {
                    return;
                }
            }
            _ => {}
        }
        self.estimator.push(block.index, block.capture_ns);
        let n = samples.len() as i128;
        let origin = match self.origin {
            Some(origin) => origin,
            None => {
                // File sample 0 is the input sample captured at start + offset.
                let zero_ns = self.spec.start_ns + self.spec.offset_ns as i128;
                let k0 = self.ns_to_frames(zero_ns - block.capture_ns as i128);
                if k0 >= n {
                    return; // Entirely before the take starts.
                }
                let origin = block.index as i128 + k0;
                self.origin = Some(origin);
                if k0 < 0 {
                    self.padded = self.emit_zeros((-k0) as u64);
                }
                origin
            }
        };
        let channels = self.spec.channels;
        for (k, frame) in samples.iter().enumerate() {
            if self.end_frames.is_some_and(|end| self.frames >= end) {
                break;
            }
            let position = block.index as i128 + k as i128 - origin;
            if position < self.frames as i128 {
                continue; // Before file sample 0, or already written.
            }
            let gap = (position - self.frames as i128) as u64;
            if gap > 0 {
                self.gap_frames += self.emit_zeros(gap);
                if self.end_frames.is_some_and(|end| self.frames >= end) {
                    break;
                }
            }
            if self.first_capture_ns.is_none() {
                self.first_capture_ns =
                    Some(block.capture_ns + (k as u64 * 1_000_000_000) / rate as u64);
            }
            match channels {
                Source::Mono(c) => self.pending.push(frame[(c as usize).min(1)]),
                Source::Stereo => self.pending.extend_from_slice(frame),
            }
            self.frames += 1;
        }
        if self.end_frames.is_some_and(|end| self.frames >= end) {
            self.done = true;
        }
    }

    /// Keep writing until the sample at `end_ns + offset_ns`, exclusive: the
    /// file is `round((end_ns - start_ns) · rate)` frames long.
    pub fn stop_at(&mut self, end_ns: i128) {
        self.end_ns = Some(end_ns);
        self.update_end();
    }

    /// End the take now with what has been written (device gone).
    pub fn interrupt(&mut self) {
        self.interrupted = true;
        self.done = true;
    }

    pub fn finish(self) -> TakeReport {
        TakeReport {
            id: self.spec.id,
            path: self.spec.path,
            frames: self.frames,
            rate: self.rate,
            channels: self.spec.channels.channels(),
            padded: self.padded,
            gap_frames: self.gap_frames,
            measured_rate: self.estimator.frames_per_second(),
            first_capture_ns: self.first_capture_ns,
            disconnected: self.interrupted,
            truncated: false,
            error: None,
        }
    }
}

/// A partial file this young may still be written by a live recorder.
const PARTIAL_QUIET: Duration = Duration::from_secs(3);

/// Seam C: find takes a recorder left behind in `dir` (the app closed or
/// crashed mid-take), keep each byte-exact up to its last header patch,
/// rename it to its take name (`take-N.wav`), write its sidecar and report
/// it (`truncated: true`). Partials with no frames, written in the last few
/// seconds, or of a take a recorder is writing now (`live`) are left alone.
/// One whose finished take of the same name already holds at least as much
/// is a leftover of a finish that renamed a copy: it is deleted
/// so it neither leaks nor blocks that take id again.
pub fn recover_partials(dir: &Path, live: &[&str]) -> Vec<TakeReport> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".wav.partial") && !n.starts_with("._"))
        })
        .collect();
    found.sort();
    let mut out = Vec::new();
    for partial in found {
        let written = std::fs::metadata(&partial).and_then(|m| m.modified()).ok();
        let quiet = written
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= PARTIAL_QUIET);
        let target = partial.with_extension("");
        let Some(id) = target
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        if live.contains(&id.as_str()) || !quiet {
            continue;
        }
        if let Ok(finished) = std::fs::metadata(&target) {
            let left = std::fs::metadata(&partial).map_or(u64::MAX, |m| m.len());
            if finished.len() >= left {
                let _ = std::fs::remove_file(&partial);
            }
            continue;
        }
        let Ok(Some(got)) = super::wav::recover(&partial, &target) else {
            continue;
        };
        // The take keeps the time it was last written (when it was sung),
        // not the time it was recovered: the notice and the folder say it.
        if let Some(t) = written {
            let _ = std::fs::File::options()
                .write(true)
                .open(&target)
                .and_then(|f| f.set_modified(t));
        }
        let recorded_ms = written
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64);
        let sidecar = target.with_extension("json");
        if !sidecar.exists() {
            let notes = serde_json::json!({"version":1,"id":id,"rate":got.rate,
                "channels":got.channels,"frames":got.frames,"drift":1.0,
                "recovered":true,"truncated":true,"recordedMs":recorded_ms});
            let _ = std::fs::write(
                &sidecar,
                serde_json::to_vec_pretty(&notes).unwrap_or_default(),
            );
        }
        out.push(TakeReport {
            id,
            path: target,
            frames: got.frames,
            rate: got.rate,
            channels: got.channels,
            padded: 0,
            gap_frames: 0,
            measured_rate: None,
            first_capture_ns: None,
            disconnected: false,
            truncated: true,
            error: None,
        });
    }
    out
}

/// Bytes a take of `channels` at `rate` writes per minute (float32).
pub fn bytes_per_minute(rate: u32, channels: u16) -> u64 {
    u64::from(rate) * u64::from(channels) * 4 * 60
}

/// Free bytes on the volume holding `dir`, if the system says.
pub fn free_bytes(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: a valid NUL-terminated path and a zeroed out-struct.
        if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
            return None;
        }
        Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// Recording needs room for at least this much audio, plus a margin.
pub const PREFLIGHT_MINUTES: f64 = 1.0;
const PREFLIGHT_MARGIN_BYTES: u64 = 64 << 20;

/// Disk-space preflight before Record: refuses when `free` bytes (from
/// [`free_bytes`]; `None` means unknown and passes) cannot hold
/// [`PREFLIGHT_MINUTES`] of `channels` at `rate` plus a margin. `Ok` holds
/// the minutes of audio the disk can take.
pub fn preflight(free: Option<u64>, rate: u32, channels: u16) -> Result<Option<f64>> {
    let Some(free) = free else {
        return Ok(None);
    };
    let per_minute = bytes_per_minute(rate, channels).max(1);
    let minutes = free.saturating_sub(PREFLIGHT_MARGIN_BYTES) as f64 / per_minute as f64;
    if minutes < PREFLIGHT_MINUTES {
        return Err(
            "The disk is too full to record. Free some space and press Record again.".into(),
        );
    }
    Ok(Some(minutes))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecorderCommand {
    Begin(TakeSpec),
    StopAt(i128),
    Abort,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecorderEvent {
    Started {
        id: String,
    },
    Progress {
        id: String,
        frames: u64,
    },
    /// The record ring overflowed (the writer fell behind the input):
    /// `frames` more frames of the take are silence, `total` so far.
    Overflow {
        id: String,
        frames: u64,
        total: u64,
    },
    Finished(TakeReport),
    Failed {
        id: String,
        error: String,
    },
}

/// Owns the record ring's consumer on the `note-audio-takes` thread.
pub struct Recorder {
    commands: Sender<RecorderCommand>,
    events: Receiver<RecorderEvent>,
    thread: Option<JoinHandle<RecordConsumer>>,
}

const POLL: Duration = Duration::from_millis(3);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// After a stop, give up waiting for input that never arrives.
const STOP_GRACE: Duration = Duration::from_secs(1);

struct Active {
    writer: TakeWriter,
    wav: WavWriter,
    partial: PathBuf,
    stopping_since: Option<Instant>,
    last_progress: Instant,
    /// Gap frames already reported as overflow.
    reported_gaps: u64,
    /// The file on its way to the drive, on a thread of its own: a stalled
    /// drive never keeps this one from the record ring. True: the start note
    /// is there too.
    syncing: Option<JoinHandle<bool>>,
    note_synced: bool,
    /// The take's input gain as it glides to the track's (`gain::Ramp`).
    gain: super::gain::Ramp,
}

fn partial_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_owned();
    os.push(".partial");
    PathBuf::from(os)
}

struct Worker {
    input: RecordConsumer,
    shared: Arc<InputShared>,
    events: Sender<RecorderEvent>,
    /// The takes being written, oldest first. A take begun before the last
    /// one's stop has been captured (Arm moving the take to another track,
    /// Record right after Stop: the stop lies the output latency ahead) is
    /// written alongside it. Every block goes to each, and each keeps only
    /// its own span, so neither loses a frame to the other.
    active: Vec<Active>,
}

/// Marks a take start answered when `begin` returns, on every path.
struct Answer(Arc<InputShared>);
impl Drop for Answer {
    fn drop(&mut self) {
        self.0.answer_begin();
    }
}
impl Worker {
    fn send(&self, event: RecorderEvent) {
        let _ = self.events.send(event);
    }

    /// No take is left: blocks stop going to the record ring.
    fn release(&self) {
        if self.active.is_empty() {
            self.shared.takes_active.store(false, Ordering::Release);
        }
    }

    fn begin(&mut self, spec: TakeSpec) {
        // Answered whatever happens below, after `takes_active` is set.
        let _answer = Answer(self.shared.clone());
        if self.active.iter().any(|a| a.writer.spec().id == spec.id) {
            return self.send(RecorderEvent::Failed {
                id: spec.id,
                error: "That take is already recording.".into(),
            });
        }
        if spec.path.exists() {
            self.release();
            return self.send(RecorderEvent::Failed {
                error: format!("{} already exists.", spec.path.display()),
                id: spec.id,
            });
        }
        let partial = partial_path(&spec.path);
        let rate = self.shared.rate.load(Ordering::Acquire);
        match WavWriter::create(&partial, rate, spec.channels.channels()) {
            Ok(wav) => {
                let id = spec.id.clone();
                let gain = super::gain::Ramp::at(self.shared.gain.get(spec.track));
                self.active.push(Active {
                    writer: TakeWriter::new(spec),
                    wav,
                    partial,
                    stopping_since: None,
                    last_progress: Instant::now(),
                    reported_gaps: 0,
                    syncing: None,
                    note_synced: false,
                    gain,
                });
                self.shared.takes_active.store(true, Ordering::Release);
                self.send(RecorderEvent::Started { id });
            }
            Err(error) => {
                self.release();
                self.send(RecorderEvent::Failed { id: spec.id, error })
            }
        }
    }

    /// A write failed (a full disk, a removed drive): finish take `at` with
    /// every frame that reached the file. Only a take with nothing kept
    /// fails; its partial file stays on disk for recovery.
    fn salvage(&mut self, at: usize, error: String) {
        let active = self.active.remove(at);
        self.release();
        let mut report = active.writer.finish();
        let kept = active.wav.salvage().and_then(|frames| {
            if frames == 0 {
                return Err(error.clone());
            }
            if report.path.exists() {
                return Err(format!("{} already exists.", report.path.display()));
            }
            std::fs::rename(&active.partial, &report.path)
                .map_err(|e| format!("Rename {}: {e}", active.partial.display()))?;
            Ok(frames)
        });
        match kept {
            Ok(frames) => {
                report.frames = frames;
                report.truncated = true;
                report.error = Some(error);
                self.send(RecorderEvent::Finished(report));
            }
            Err(e) => self.send(RecorderEvent::Failed {
                id: report.id,
                error: if e == error {
                    e
                } else {
                    format!("{error} ({e})")
                },
            }),
        }
    }

    fn abort(&mut self) {
        // (A sync under way ends by itself, on the file as it goes.)
        for active in std::mem::take(&mut self.active) {
            let id = active.writer.spec().id.clone();
            drop(active.wav);
            let _ = std::fs::remove_file(&active.partial);
            self.send(RecorderEvent::Failed {
                id,
                error: "Take aborted.".into(),
            });
        }
        self.release();
    }

    /// Finish take `at`: what is pending goes to its file, which takes its
    /// name.
    fn finish(&mut self, at: usize) {
        self.active[at].synced();
        if let Err(error) = flush(&mut self.active[at]) {
            return self.salvage(at, error);
        }
        let active = self.active.remove(at);
        self.release();
        let report = active.writer.finish();
        let result = active.wav.finish().and_then(|_| {
            if report.path.exists() {
                return Err(format!("{} already exists.", report.path.display()));
            }
            std::fs::rename(&active.partial, &report.path)
                .map_err(|e| format!("Rename {}: {e}", active.partial.display()))
        });
        match result {
            Ok(()) => self.send(RecorderEvent::Finished(report)),
            Err(error) => self.send(RecorderEvent::Failed {
                id: report.id,
                error,
            }),
        }
    }

    fn finish_all(&mut self) {
        while !self.active.is_empty() {
            self.finish(0);
        }
        self.release();
    }

    fn command(&mut self, command: RecorderCommand) -> bool {
        match command {
            RecorderCommand::Begin(spec) => self.begin(spec),
            RecorderCommand::StopAt(end_ns) => {
                // The newest take not yet stopping: an older one is ending
                // at its own stop already.
                if let Some(active) = self
                    .active
                    .iter_mut()
                    .rev()
                    .find(|a| a.stopping_since.is_none())
                {
                    active.writer.stop_at(end_ns);
                    active.stopping_since = Some(Instant::now());
                }
            }
            RecorderCommand::Abort => self.abort(),
            RecorderCommand::Shutdown => {
                self.finish_all();
                return false;
            }
        }
        true
    }

    fn drain(&mut self) {
        // The control thread raises `recording` before its Begin arrives:
        // keep those blocks for the take instead of discarding them.
        if self.active.is_empty() && self.shared.begin_pending() {
            return;
        }
        let generation = self.shared.generation() as u32;
        let rate = self.shared.rate.load(Ordering::Acquire);
        while let Some(block) = self.input.pop() {
            // No take: blocks are discarded.
            for active in &mut self.active {
                if !active.writer.is_anchored() && block.stream != generation {
                    continue; // Left over from a previous input stream.
                }
                if active.writer.is_done() {
                    continue;
                }
                // The track's input gain, before the take is written. Float
                // takes keep a gained sample over full scale as it is (the
                // clip latch says so; the track's fader can bring it down).
                let target = self.shared.gain.get(active.writer.spec().track);
                let mut gained = block;
                if target != 1.0 || active.gain.now() != 1.0 {
                    let len = (gained.frames as usize).min(BLOCK_FRAMES);
                    for frame in gained.samples[..len].iter_mut() {
                        let g = active.gain.next(target, rate);
                        *frame = [frame[0] * g, frame[1] * g];
                    }
                }
                active.writer.push(&gained, rate);
                if active.stopping_since.is_some() {
                    active.stopping_since = Some(Instant::now());
                }
            }
        }
    }

    fn tick(&mut self) {
        let disconnected = self.shared.disconnected.load(Ordering::Acquire);
        self.drain();
        let mut at = 0;
        let mut waiting = false;
        while at < self.active.len() {
            if let Err(error) = flush(&mut self.active[at]) {
                self.salvage(at, error);
                continue;
            }
            let active = &mut self.active[at];
            let gaps = active.writer.gap_frames();
            if gaps > active.reported_gaps {
                let event = RecorderEvent::Overflow {
                    id: active.writer.spec().id.clone(),
                    frames: gaps - active.reported_gaps,
                    total: gaps,
                };
                active.reported_gaps = gaps;
                self.send(event);
            }
            let active = &mut self.active[at];
            if disconnected {
                active.writer.interrupt();
            }
            let stalled = active
                .stopping_since
                .is_some_and(|since| since.elapsed() > STOP_GRACE);
            if active.writer.is_done() || stalled {
                // Not while its file is on its way to the drive (another take
                // may be recording), nor before an older one.
                waiting |= active.is_syncing();
                if waiting {
                    at += 1;
                } else {
                    self.finish(at);
                }
                continue;
            }
            active.sync_if_due();
            if active.last_progress.elapsed() >= PROGRESS_EVERY {
                active.last_progress = Instant::now();
                let event = RecorderEvent::Progress {
                    id: active.writer.spec().id.clone(),
                    frames: active.writer.frames(),
                };
                self.send(event);
            }
            at += 1;
        }
    }
}

impl Active {
    fn is_syncing(&self) -> bool {
        self.syncing.as_ref().is_some_and(|s| !s.is_finished())
    }
    /// Wait for the sync under way, if any.
    fn synced(&mut self) {
        if let Some(sync) = self.syncing.take() {
            self.note_synced |= sync.join().unwrap_or(false);
        }
    }
    /// Start putting the take on the drive when enough of it is new: one
    /// sync at a time.
    fn sync_if_due(&mut self) {
        if self.is_syncing() || !self.wav.sync_due() {
            return;
        }
        self.synced();
        let note = (!self.note_synced).then(|| self.writer.spec().path.clone());
        let started = self.wav.begin_sync().and_then(|file| {
            std::thread::Builder::new()
                .name("note-audio-sync".into())
                .spawn(move || {
                    crate::thread_class::enter(crate::thread_class::ThreadClass::Initiated);
                    // A drive that will not sync is still written to: a real
                    // fault shows at the next write.
                    if let Err(error) = file.run() {
                        crate::report!("NOTE take: {error}");
                    }
                    note.is_some_and(|take| sync_start_note(&take))
                })
                .map_err(|e| format!("Start take sync: {e}"))
        });
        match started {
            Ok(sync) => self.syncing = Some(sync),
            Err(error) => crate::report!("NOTE take: {error}"),
        }
    }
}

/// What the take has pending goes to its file, or stays pending while the
/// file is on its way to the drive (`WavWriter::begin_sync`).
fn flush(active: &mut Active) -> Result<()> {
    if active.is_syncing() {
        return Ok(());
    }
    let rate = active.writer.rate();
    if rate != 0 && rate != active.wav.rate() {
        active.wav.set_rate(rate)?;
    }
    if let Some(frames) = active.writer.take_truncation() {
        active.wav.truncate(frames)?;
    }
    if !active.writer.pending().is_empty() {
        active.wav.write_frames(active.writer.pending())?;
        active.writer.clear_pending();
    }
    Ok(())
}

/// The take's start note (control/audio_tracks_recovery.rs) and the folder
/// that names both files, put on the drive from the sync's thread so the music
/// thread never waits for it. True once done.
fn sync_start_note(take: &std::path::Path) -> bool {
    let note = take.with_extension("start.json");
    let synced = std::fs::File::open(&note).and_then(|f| f.sync_all());
    if let Some(Ok(folder)) = take.parent().map(std::fs::File::open) {
        let _ = folder.sync_all();
    }
    synced.is_ok()
}

impl Recorder {
    pub fn spawn(input: RecordConsumer, shared: Arc<InputShared>) -> Result<Self> {
        let (commands, command_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let mut worker = Worker {
            input,
            shared,
            events: event_tx,
            active: Vec::new(),
        };
        let thread = std::thread::Builder::new()
            .name("note-audio-takes".into())
            .spawn(move || {
                // Below the control thread, never I/O-throttled
                // (`thread_class`).
                crate::thread_class::enter(crate::thread_class::ThreadClass::Initiated);
                'run: loop {
                    loop {
                        match command_rx.try_recv() {
                            Ok(command) => {
                                if !worker.command(command) {
                                    break 'run;
                                }
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                worker.finish_all();
                                break 'run;
                            }
                        }
                    }
                    worker.tick();
                    std::thread::sleep(POLL);
                }
                worker.input
            })
            .map_err(|e| format!("Start take writer: {e}"))?;
        Ok(Self {
            commands,
            events,
            thread: Some(thread),
        })
    }

    /// Tests: a recorder whose thread has gone, so every command fails.
    #[cfg(test)]
    pub(crate) fn stopped() -> Self {
        let (commands, _) = mpsc::channel();
        let (_, events) = mpsc::channel();
        Self {
            commands,
            events,
            thread: None,
        }
    }
    pub fn send(&self, command: RecorderCommand) -> Result<()> {
        self.commands
            .send(command)
            .map_err(|_| "The take writer has stopped.".to_string())
    }
    pub fn try_event(&self) -> Option<RecorderEvent> {
        self.events.try_recv().ok()
    }
    pub fn recv_timeout(&self, timeout: Duration) -> Option<RecorderEvent> {
        self.events.recv_timeout(timeout).ok()
    }
    /// Finishes any active take, joins the thread and returns the ring consumer.
    pub fn shutdown(mut self) -> Result<RecordConsumer> {
        let _ = self.commands.send(RecorderCommand::Shutdown);
        self.thread
            .take()
            .ok_or("The take writer was already stopped.")?
            .join()
            .map_err(|_| "The take writer panicked.".to_string())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.commands.send(RecorderCommand::Shutdown);
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::capture::{input_rings, BLOCK_FRAMES, RECORD_BLOCKS};
    use super::super::wav::{read_wav, tests::TempDir};
    use super::*;

    const RATE: u32 = 48000;

    fn spec(start_ns: i128, channels: Source, offset_ns: i64) -> TakeSpec {
        TakeSpec {
            id: "t1".into(),
            path: PathBuf::from("unused.wav"),
            start_ns,
            channels,
            offset_ns,
            track: 0,
        }
    }

    /// Blocks whose input sample i has value i + 1 (left) and -(i + 1) (right),
    /// first captured at `capture0`, on a clock of `rate`.
    fn blocks(count: usize, capture0: u64, first_index: u64) -> Vec<Block> {
        (0..count)
            .map(|b| {
                let mut block = Block::empty();
                block.index = first_index + (b * BLOCK_FRAMES) as u64;
                block.capture_ns =
                    capture0 + (b * BLOCK_FRAMES) as u64 * 1_000_000_000 / RATE as u64;
                block.frames = BLOCK_FRAMES as u16;
                for k in 0..BLOCK_FRAMES {
                    let v = (block.index + k as u64 + 1) as f32;
                    block.samples[k] = [v, -v];
                }
                block
            })
            .collect()
    }

    fn run(writer: &mut TakeWriter, blocks: &[Block]) -> Vec<f32> {
        let mut out = Vec::new();
        for b in blocks {
            writer.push(b, RATE);
            out.extend_from_slice(writer.pending());
            writer.clear_pending();
        }
        out
    }

    #[test]
    fn audio_input_take_pads_when_capture_starts_late() {
        let start = 10_000_000_000i128;
        let mut w = TakeWriter::new(spec(start, Source::Stereo, 0));
        let out = run(&mut w, &blocks(4, (start + 7_300_000) as u64, 0));
        let pad = (0.0073f64 * RATE as f64).round() as usize;
        assert_eq!(pad, 350);
        assert!(out[..pad * 2].iter().all(|&x| x == 0.0));
        assert_eq!(&out[pad * 2..pad * 2 + 4], &[1.0, -1.0, 2.0, -2.0]);
        let r = w.finish();
        assert_eq!(r.padded, pad as u64);
        assert_eq!(r.frames as usize, pad + 4 * BLOCK_FRAMES);
        assert_eq!(r.first_capture_ns, Some((start + 7_300_000) as u64));
        assert_eq!(r.gap_frames, 0);
    }

    #[test]
    fn audio_input_take_skips_input_captured_before_the_start() {
        let start = 10_000_000_000i128;
        // Capture began 21.3 ms before the start.
        let early_ns = 21_300_000u64;
        let mut w = TakeWriter::new(spec(start, Source::Mono(1), 0));
        let out = run(&mut w, &blocks(8, start as u64 - early_ns, 5000));
        let skip = (early_ns as f64 * 1e-9 * RATE as f64).round() as u64; // 1022
        assert_eq!(
            out[0],
            -((5000 + skip + 1) as f32),
            "first written is input {skip}"
        );
        assert_eq!(out[1], out[0] - 1.0);
        let r = w.finish();
        assert_eq!((r.padded, r.channels), (0, 1));
        assert_eq!(r.frames, 8 * BLOCK_FRAMES as u64 - skip);
    }

    #[test]
    fn audio_input_take_offset_shifts_audio_earlier() {
        let start = 10_000_000_000i128;
        let capture0 = start as u64 + 2_000_000; // 96 frames late
        let mut plain = TakeWriter::new(spec(start, Source::Mono(0), 0));
        let a = run(&mut plain, &blocks(2, capture0, 0));
        // +1 ms offset: file 0 is the sample captured at start + 1 ms.
        let mut trimmed = TakeWriter::new(spec(start, Source::Mono(0), 1_000_000));
        let b = run(&mut trimmed, &blocks(2, capture0, 0));
        assert_eq!(plain.finish().padded, 96);
        assert_eq!(trimmed.finish().padded, 48);
        assert_eq!(a[96], 1.0);
        assert_eq!(b[48], 1.0);
        // -1 ms: shifted later.
        let mut later = TakeWriter::new(spec(start, Source::Mono(0), -1_000_000));
        let c = run(&mut later, &blocks(2, capture0, 0));
        assert_eq!(c[144], 1.0);
    }

    #[test]
    fn audio_input_take_fills_dropped_blocks_with_zeros() {
        let start = 1_000_000_000i128;
        let mut all = blocks(6, start as u64, 0);
        all.remove(2);
        all.remove(2); // indices 512..1024 missing
        let mut w = TakeWriter::new(spec(start, Source::Mono(0), 0));
        let out = run(&mut w, &all);
        assert_eq!(out.len(), 6 * BLOCK_FRAMES);
        assert_eq!(out[511], 512.0);
        assert!(out[512..1024].iter().all(|&x| x == 0.0));
        assert_eq!(out[1024], 1025.0);
        assert_eq!(w.finish().gap_frames, 512);
    }

    #[test]
    fn audio_input_take_stop_truncates_at_the_right_frame() {
        let start = 1_000_000_000i128;
        let mut w = TakeWriter::new(spec(start, Source::Stereo, 0));
        w.stop_at(start + 10_000_000); // 480 frames
        let out = run(&mut w, &blocks(4, start as u64, 0));
        assert!(w.is_done());
        assert_eq!(out.len(), 480 * 2);
        assert_eq!(out[479 * 2], 480.0);
        // A stop that arrives after more has been written cuts back.
        let mut late = TakeWriter::new(spec(start, Source::Mono(0), 0));
        late.push(&blocks(1, start as u64, 0)[0], RATE);
        late.stop_at(start + 2_000_000); // 96 frames
        assert_eq!(late.pending().len(), 96);
        assert_eq!(late.take_truncation(), None, "excess was still pending");
        let mut later = TakeWriter::new(spec(start, Source::Mono(0), 0));
        later.push(&blocks(1, start as u64, 0)[0], RATE);
        later.clear_pending();
        later.stop_at(start + 2_000_000);
        assert_eq!(later.take_truncation(), Some(96));
        assert_eq!(later.finish().frames, 96);
    }

    #[test]
    fn audio_input_take_reports_measured_rate_and_stream_changes() {
        let start = 1_000_000_000i128;
        let mut w = TakeWriter::new(spec(start, Source::Stereo, 0));
        let all = blocks(400, start as u64, 0); // 2.13 s
        run(&mut w, &all);
        let mut other = Block::empty();
        other.stream = 9;
        other.frames = 4;
        other.index = 400 * BLOCK_FRAMES as u64;
        w.push(&other, RATE);
        assert!(w.is_done());
        let r = w.finish();
        assert!(r.disconnected);
        assert!((r.measured_rate.unwrap() - RATE as f64).abs() < 0.5);
        assert_eq!(r.frames, 400 * BLOCK_FRAMES as u64);
    }

    fn wait_for(recorder: &Recorder, want: impl Fn(&RecorderEvent) -> bool) -> RecorderEvent {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(e) = recorder.recv_timeout(Duration::from_millis(50)) {
                if want(&e) {
                    return e;
                }
                if let RecorderEvent::Failed { error, .. } = &e {
                    panic!("take failed: {error}");
                }
            }
        }
        panic!("no matching recorder event");
    }

    fn feed(
        p: &mut super::super::capture::InputProcessor,
        from: usize,
        frames: usize,
        capture0: u64,
    ) {
        let data: Vec<f32> = (from..from + frames)
            .flat_map(|i| [i as f32 * 1e-5, -(i as f32) * 1e-5])
            .collect();
        p.process(
            &data,
            2,
            capture0 + (from as u64 * 1_000_000_000) / RATE as u64,
        );
    }

    /// A take that finishes while the next one's start is
    /// on its way never switches recording off for it: the control thread
    /// and the recorder each write their own fact.
    #[test]
    fn audio_input_a_finishing_take_never_stops_the_next_ones_blocks() {
        let (_p, _rec, _mon, shared) = input_rings();
        // The recorder has a take; the control thread sends the next Begin.
        shared.takes_active.store(true, Ordering::Release);
        shared.send_begin();
        // The old take finishes first: the recorder has none left.
        shared.takes_active.store(false, Ordering::Release);
        assert!(shared.recording(), "the coming take's blocks are kept");
        // The recorder answers the Begin (here: a failed start).
        shared.answer_begin();
        assert!(!shared.recording());
        assert!(!shared.begin_pending());
    }
    #[test]
    fn audio_input_recorder_writes_a_placed_take_to_disk() {
        let dir = TempDir::new("recorder");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let path = dir.path("take.wav");
        let start = 5_000_000_000i128;
        let capture0 = start as u64 - 50_000_000; // 2400 frames before start
        recorder
            .send(RecorderCommand::Begin(TakeSpec {
                id: "a".into(),
                path: path.clone(),
                start_ns: start,
                channels: Source::Stereo,
                offset_ns: 0,
                track: 0,
            }))
            .unwrap();
        assert_eq!(
            wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. })),
            RecorderEvent::Started { id: "a".into() }
        );
        assert!(shared.recording());
        for i in 0..40 {
            feed(&mut p, i * 480, 480, capture0);
        }
        recorder
            .send(RecorderCommand::StopAt(start + 200_000_000))
            .unwrap();
        for i in 40..80 {
            feed(&mut p, i * 480, 480, capture0);
        }
        let RecorderEvent::Finished(report) =
            wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
        else {
            unreachable!()
        };
        assert_eq!(report.frames, 9600);
        assert_eq!(report.path, path);
        assert!(!report.disconnected);
        assert!(!shared.recording());
        assert!(!partial_path(&path).exists());
        let wav = read_wav(&path).unwrap();
        assert_eq!((wav.rate, wav.channels, wav.frames), (RATE, 2, 9600));
        for (n, frame) in wav.samples.chunks(2).enumerate() {
            let i = (2400 + n) as f32 * 1e-5;
            assert_eq!(frame, [i, -i], "frame {n}");
        }
        // The same path is never overwritten.
        recorder
            .send(RecorderCommand::Begin(TakeSpec {
                id: "b".into(),
                path: path.clone(),
                start_ns: 0,
                channels: Source::Stereo,
                offset_ns: 0,
                track: 0,
            }))
            .unwrap();
        let e = recorder.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(e, RecorderEvent::Failed { id, .. } if id == "b"));
        recorder.shutdown().unwrap();
    }

    #[test]
    fn audio_input_recorder_writes_a_take_begun_before_the_last_one_stops() {
        let dir = TempDir::new("overlap");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let start = 5_000_000_000i128;
        let half = start + 500_000_000;
        shared.takes_active.store(true, Ordering::Release);
        begin(
            &recorder,
            "take-1",
            &dir.path("take-1.wav"),
            start,
            Source::Mono(0),
        );
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        // Stopped half a second in, and the next take begins there, before
        // any of it has been captured: both record.
        recorder.send(RecorderCommand::StopAt(half)).unwrap();
        begin(
            &recorder,
            "take-2",
            &dir.path("take-2.wav"),
            half,
            Source::Mono(0),
        );
        assert_eq!(
            wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. })),
            RecorderEvent::Started {
                id: "take-2".into()
            }
        );
        recorder
            .send(RecorderCommand::StopAt(start + 900_000_000))
            .unwrap();
        for i in 0..100 {
            feed(&mut p, i * 480, 480, start as u64);
        }
        let mut finished = Vec::new();
        while finished.len() < 2 {
            if let RecorderEvent::Finished(report) =
                wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
            {
                finished.push(report);
            }
        }
        let frames: Vec<(&str, u64)> = finished.iter().map(|r| (r.id.as_str(), r.frames)).collect();
        assert_eq!(frames, [("take-1", 24000), ("take-2", 19200)]);
        // One continuous input, cut where one take ends and the next begins.
        let mut joined = read_wav(&dir.path("take-1.wav")).unwrap().samples;
        joined.extend(read_wav(&dir.path("take-2.wav")).unwrap().samples);
        assert_eq!(joined.len(), 43200);
        for (i, x) in joined.iter().enumerate() {
            assert!((x - i as f32 * 1e-5).abs() < 1e-6, "frame {i}: {x}");
        }
        assert!(!shared.recording(), "no take left");
    }

    #[test]
    fn audio_input_recorder_keeps_the_take_when_the_device_disconnects() {
        let dir = TempDir::new("recorder-disconnect");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let path = dir.path("cut.wav");
        let start = 1_000_000_000i128;
        recorder
            .send(RecorderCommand::Begin(TakeSpec {
                id: "d".into(),
                path: path.clone(),
                start_ns: start,
                channels: Source::Mono(0),
                offset_ns: 0,
                track: 0,
            }))
            .unwrap();
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        for i in 0..10 {
            feed(&mut p, i * 480, 480, start as u64);
        }
        std::thread::sleep(Duration::from_millis(30));
        shared.note_disconnected();
        let RecorderEvent::Finished(report) =
            wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
        else {
            unreachable!()
        };
        assert!(report.disconnected);
        assert_eq!(report.frames, 4800);
        let wav = read_wav(&path).unwrap();
        assert_eq!((wav.channels, wav.frames), (1, 4800));
        assert_eq!(wav.samples[4799], 4799.0 * 1e-5);
        // Abort removes the partial file and reports it.
        p.attach(RATE, 2);
        let aborted = dir.path("aborted.wav");
        recorder
            .send(RecorderCommand::Begin(TakeSpec {
                id: "x".into(),
                path: aborted.clone(),
                start_ns: 0,
                channels: Source::Stereo,
                offset_ns: 0,
                track: 0,
            }))
            .unwrap();
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        recorder.send(RecorderCommand::Abort).unwrap();
        let failed = loop {
            match recorder.recv_timeout(Duration::from_secs(2)).unwrap() {
                RecorderEvent::Progress { .. } => continue,
                other => break other,
            }
        };
        assert!(
            matches!(failed, RecorderEvent::Failed { ref id, .. } if id == "x"),
            "{failed:?}"
        );
        assert!(!aborted.exists() && !partial_path(&aborted).exists());
        recorder.shutdown().unwrap();
    }

    fn begin(recorder: &Recorder, id: &str, path: &Path, start_ns: i128, channels: Source) {
        recorder
            .send(RecorderCommand::Begin(TakeSpec {
                id: id.into(),
                path: path.to_path_buf(),
                start_ns,
                channels,
                offset_ns: 0,
                track: 0,
            }))
            .unwrap();
    }

    #[test]
    fn audio_input_recorder_keeps_the_take_up_to_a_failed_write() {
        let dir = TempDir::new("recorder-full");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let path = dir.path("full.wav");
        // The disk fills 3 s into the take.
        super::super::wav::tests::fail_writes_after(&partial_path(&path), 3 * RATE as u64);
        let start = 2_000_000_000i128;
        begin(&recorder, "f", &path, start, Source::Stereo);
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        let report = 'done: {
            for i in 0..(5 * RATE as usize / 480) {
                feed(&mut p, i * 480, 480, start as u64);
                if i % 50 == 0 {
                    std::thread::sleep(Duration::from_millis(4));
                }
                while let Some(e) = recorder.try_event() {
                    if let RecorderEvent::Finished(r) = e {
                        break 'done r;
                    }
                    assert!(!matches!(e, RecorderEvent::Failed { .. }), "{e:?}");
                }
            }
            let RecorderEvent::Finished(r) =
                wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
            else {
                unreachable!()
            };
            r
        };
        assert!(report.truncated, "{report:?}");
        assert!(report.error.as_deref().unwrap().contains("No space"));
        assert_eq!(report.frames, 3 * RATE as u64);
        assert!(!shared.recording());
        assert!(!partial_path(&path).exists());
        // A playable 3 s take holding exactly what was recorded.
        let wav = read_wav(&path).unwrap();
        assert_eq!(
            (wav.rate, wav.channels, wav.frames),
            (RATE, 2, 3 * RATE as usize)
        );
        for (n, frame) in wav.samples.chunks(2).enumerate() {
            let i = n as f32 * 1e-5;
            assert_eq!(frame, [i, -i], "frame {n}");
        }
        recorder.shutdown().unwrap();
    }

    #[test]
    fn audio_input_recorder_reports_record_ring_overflow() {
        let dir = TempDir::new("recorder-overflow");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 1);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let path = dir.path("slow.wav");
        let start = 1_000_000_000i128;
        // As the control thread does before Begin: blocks are kept, but
        // nothing drains them yet, so the ring fills and then drops.
        shared.send_begin();
        let kept = RECORD_BLOCKS * BLOCK_FRAMES;
        let dropped = 10 * BLOCK_FRAMES;
        let data: Vec<f32> = (0..kept + dropped)
            .map(|i| (i % 1000) as f32 * 1e-4)
            .collect();
        p.process(&data, 1, start as u64);
        assert_eq!(
            shared.dropped_frames.load(Ordering::Relaxed),
            dropped as u64
        );
        begin(&recorder, "o", &path, start, Source::Mono(0));
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        // Once the writer catches up, the next block shows the gap.
        std::thread::sleep(Duration::from_millis(100));
        let more: Vec<f32> = vec![0.5; 20 * BLOCK_FRAMES];
        let at = start as u64 + ((kept + dropped) as u64 * 1_000_000_000) / RATE as u64;
        p.process(&more, 1, at);
        assert_eq!(
            shared.dropped_frames.load(Ordering::Relaxed),
            dropped as u64
        );
        let overflow = wait_for(&recorder, |e| matches!(e, RecorderEvent::Overflow { .. }));
        assert_eq!(
            overflow,
            RecorderEvent::Overflow {
                id: "o".into(),
                frames: dropped as u64,
                total: dropped as u64,
            }
        );
        recorder
            .send(RecorderCommand::StopAt(
                start
                    + ((kept + dropped + 20 * BLOCK_FRAMES) as i128 * 1_000_000_000) / RATE as i128,
            ))
            .unwrap();
        let RecorderEvent::Finished(report) =
            wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
        else {
            unreachable!()
        };
        assert_eq!(report.gap_frames, dropped as u64);
        let wav = read_wav(&path).unwrap();
        assert!(wav.samples[kept..kept + dropped].iter().all(|x| *x == 0.0));
        assert_eq!(wav.samples[kept + dropped], 0.5);
        recorder.shutdown().unwrap();
    }

    /// A drive that stalls while a take is put on it: the record ring is
    /// still emptied, a take cut there is recovered up to its header, and the
    /// finished one holds every frame. A take begun meanwhile loses none.
    #[test]
    fn audio_input_a_stalled_drive_loses_no_frames() {
        let dir = TempDir::new("recorder-stalled");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let (path, next) = (dir.path("take-1.wav"), dir.path("take-2.wav"));
        let partial = partial_path(&path);
        super::super::wav::tests::stall_syncs(&partial);
        let start = 1_000_000_000i128;
        begin(&recorder, "take-1", &path, start, Source::Stereo);
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        // Three rings of audio, each piece once the last ones were taken.
        let chunks = 3 * RECORD_BLOCKS * BLOCK_FRAMES / 480;
        let mut feed_paced = |chunks: std::ops::Range<usize>| {
            for i in chunks {
                let deadline = Instant::now() + Duration::from_secs(5);
                while p.record_room() < RECORD_BLOCKS - 64 {
                    assert!(Instant::now() < deadline, "the record ring is not emptied");
                    std::thread::sleep(Duration::from_millis(1));
                }
                feed(&mut p, i * 480, 480, start as u64);
            }
        };
        feed_paced(0..chunks);
        // The first sync, after a second, is still waiting.
        let snapshot = std::fs::read(&partial).unwrap();
        let declared = u32::from_le_bytes(snapshot[52..56].try_into().unwrap()) as usize / 8;
        assert!((RATE as usize..chunks * 480).contains(&declared), "{declared}");
        assert_eq!(snapshot.len(), 56 + declared * 8, "no more in the file than its header says");
        let cut = dir.path("cut.wav.partial");
        std::fs::write(&cut, &snapshot).unwrap();
        let got = super::super::wav::recover(&cut, &dir.path("cut.wav")).unwrap().unwrap();
        assert_eq!(got.frames as usize, declared);
        // It stops, and the next begins there, with the drive still stalled.
        let at = |chunk: usize| start + (chunk * 480) as i128 * 1_000_000_000 / RATE as i128;
        recorder.send(RecorderCommand::StopAt(at(chunks))).unwrap();
        begin(&recorder, "take-2", &next, at(chunks), Source::Stereo);
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        feed_paced(chunks..chunks + 400);
        assert!(!path.exists(), "not finished before it is on the drive");
        super::super::wav::tests::release_syncs(&partial);
        recorder.send(RecorderCommand::StopAt(at(chunks + 400))).unwrap();
        feed_paced(chunks + 400..chunks + 410);
        for (path, first, frames) in [(&path, 0, chunks * 480), (&next, chunks * 480, 400 * 480)] {
            let RecorderEvent::Finished(report) =
                wait_for(&recorder, |e| matches!(e, RecorderEvent::Finished(_)))
            else {
                unreachable!()
            };
            assert_eq!((&report.path, report.frames, report.gap_frames), (path, frames as u64, 0));
            let wav = read_wav(path).unwrap();
            assert_eq!(wav.frames, frames);
            for (n, frame) in wav.samples.chunks(2).enumerate() {
                let i = (first + n) as f32 * 1e-5;
                assert_eq!(frame, [i, -i], "frame {n}");
            }
        }
        assert_eq!(shared.dropped_frames.load(Ordering::Relaxed), 0);
        assert!(!partial.exists());
        recorder.shutdown().unwrap();
    }

    #[test]
    fn audio_input_partials_left_by_a_killed_recorder_are_recovered() {
        let dir = TempDir::new("recover-partials");
        let (mut p, rec, _mon, shared) = input_rings();
        p.attach(RATE, 2);
        let recorder = Recorder::spawn(rec, shared.clone()).unwrap();
        let path = dir.path("take-4.wav");
        let start = 1_000_000_000i128;
        begin(&recorder, "take-4", &path, start, Source::Stereo);
        wait_for(&recorder, |e| matches!(e, RecorderEvent::Started { .. }));
        for i in 0..250 {
            feed(&mut p, i * 480, 480, start as u64);
        }
        // 2.5 s in, the app dies: the thread stops without finishing (the
        // header was last patched near 2 s).
        let partial = partial_path(&path);
        let deadline = Instant::now() + Duration::from_secs(5);
        while std::fs::metadata(&partial).map_or(0, |m| m.len()) < 56 + 2 * RATE as u64 * 8 {
            assert!(Instant::now() < deadline, "the take never reached 2 s");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        let snapshot = std::fs::read(&partial).unwrap();
        std::mem::forget(recorder);
        let killed = dir.path("killed");
        std::fs::create_dir_all(&killed).unwrap();
        let left = killed.join("take-4.wav.partial");
        std::fs::write(&left, &snapshot).unwrap();
        // A partial still being written is never touched.
        assert!(recover_partials(&killed, &[]).is_empty());
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&left)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let declared = u32::from_le_bytes(snapshot[52..56].try_into().unwrap()) as usize;
        assert!(declared >= RATE as usize * 8, "patched at least once");
        // Nor is a quiet one a recorder still owns (a stalled live take).
        assert!(recover_partials(&killed, &["take-4"]).is_empty());
        assert!(left.exists());
        let reports = recover_partials(&killed, &[]);
        assert_eq!(reports.len(), 1, "{reports:?}");
        let r = &reports[0];
        assert_eq!(r.id, "take-4");
        assert!(r.truncated);
        assert_eq!(r.frames as usize, declared / 8);
        assert_eq!(r.path, killed.join("take-4.wav"));
        assert!(!left.exists());
        // Byte-exact up to the last header patch, and readable.
        assert_eq!(
            std::fs::read(&r.path).unwrap(),
            snapshot[..56 + declared].to_vec()
        );
        let wav = read_wav(&r.path).unwrap();
        assert_eq!(wav.frames, declared / 8);
        assert_eq!(wav.samples[2], 1e-5);
        let notes: serde_json::Value =
            serde_json::from_slice(&std::fs::read(killed.join("take-4.json")).unwrap()).unwrap();
        assert_eq!(notes["recovered"], true);
        assert_eq!(notes["frames"], r.frames);
        // It keeps the time it was last written, in the file and its notes.
        let kept = std::fs::metadata(&r.path).unwrap().modified().unwrap();
        let ms = |t: std::time::SystemTime| {
            t.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
        };
        assert_eq!(ms(kept), ms(old));
        assert_eq!(notes["recordedMs"], ms(old));
        assert!(recover_partials(&killed, &[]).is_empty(), "nothing left");
        // A leftover partial beside its finished take goes; one holding more
        // than the finished take is kept for a person to look at.
        let leftover = killed.join("take-4.wav.partial");
        std::fs::write(&leftover, &snapshot[..56]).unwrap();
        let fresh = std::fs::File::options()
            .write(true)
            .open(&leftover)
            .unwrap();
        fresh.set_modified(old).unwrap();
        drop(fresh);
        assert!(recover_partials(&killed, &[]).is_empty());
        assert!(!leftover.exists(), "a stale partial is deleted");
        let bigger = killed.join("take-4.wav.partial");
        std::fs::write(&bigger, vec![0u8; snapshot.len() + 4096]).unwrap();
        let f = std::fs::File::options().write(true).open(&bigger).unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        assert!(recover_partials(&killed, &[]).is_empty());
        assert!(bigger.exists(), "a partial holding more is kept");
    }

    #[test]
    fn audio_input_disk_preflight_needs_a_minute_of_room() {
        assert_eq!(bytes_per_minute(48000, 2), 23_040_000);
        assert_eq!(bytes_per_minute(44100, 1), 10_584_000);
        let margin = 64u64 << 20;
        assert!(preflight(Some(margin + 23_000_000), 48000, 2).is_err());
        let ok = preflight(Some(margin + 10 * 23_040_000), 48000, 2).unwrap();
        assert!((ok.unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(preflight(None, 48000, 2), Ok(None), "unknown passes");
        let dir = TempDir::new("preflight");
        assert!(free_bytes(&dir.0).is_some_and(|b| b > 0));
        assert!(free_bytes(Path::new("/no/such/folder")).is_none());
    }
}
