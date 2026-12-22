//! Audio files brought onto tracks, and whether they follow the song's tempo.
//!
//! - The reading ([`crate::audio_import`]) runs on one worker thread, a file
//!   at a time; so does making the versions parts play at other tempos
//!   (`follow`), which wait while a take records. The control thread only
//!   hands work over and collects what is done; progress and cancel are
//!   atomics.
//! - The files of one import are placed together, as one undo step, once
//!   every one is in. A recording pass under way puts that off until it
//!   ends, so the pass and the import stay separate steps.
//! - Loading or clearing a song cancels what is running and removes what it
//!   made. A quit mid-way leaves a `.wav.import` the next launch sweeps.
//! - A file at the song's tempo follows it from then on. One whose tempo
//!   differs keeps its own speed and raises one question, held while the
//!   transport moves; the answer says whether it follows.
use super::*;
use crate::audio_follow::{self, Sound};
use crate::audio_import::{self, ImportError, MAX_SPEED, MIN_SPEED};
use note_core::looper::{self, Change, Command, ImportedPart, Response, Retime, Setting};
use std::sync::atomic::{AtomicBool, AtomicU32};

/// Tempos closer than this (of the song's) are the same tempo.
const SAME_TEMPO: f64 = 0.01;
/// The instrument a track an import adds starts on, as an added track does.
const NEW_TRACK_INSTRUMENT: &str = "note-overtone";
pub(super) const TOO_FAR: &str = "That tempo is too far from the take's own to follow.";

/// Work on a lane: a file coming in, or a part catching up with the tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportView {
    pub id: u64,
    pub track: usize,
    /// The song beat it lands at.
    pub at: f64,
    /// The file's name; empty for a part that was recorded.
    pub name: String,
    pub progress: f64,
    pub matching: bool,
}
/// The question about tempo, while it can be asked.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoOffer {
    /// Each file's own tempo, in the order placed.
    pub files: Vec<f64>,
    pub song: f64,
    /// Nothing but these files is in the song: it can take their tempo.
    pub can_use: bool,
}
/// The person's answer to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoAnswer {
    Match,
    Keep,
    Use,
}

/// A file's tempo counted at half or double time, whichever is nearest `song`.
pub(super) fn folded(mut file: f64, song: f64) -> f64 {
    let reach = std::f64::consts::SQRT_2;
    while file > 0.0 && song / file > reach {
        file *= 2.0;
    }
    while song > 0.0 && song / file < 1.0 / reach {
        file /= 2.0;
    }
    file
}
/// How much faster than its own tempo (`file`) a take must play to match
/// `song`, when a stretch can do it.
fn matching_speed(file: f64, song: f64) -> Option<f64> {
    let speed = song / folded(file, song);
    (MIN_SPEED..=MAX_SPEED).contains(&speed).then_some(speed)
}
fn differs(a: f64, b: f64) -> bool {
    (a / b - 1.0).abs() > SAME_TEMPO
}

enum Work {
    Import {
        source: PathBuf,
        rate: u32,
        song_bpm: Option<f64>,
    },
    /// The take named, at another speed.
    Version(Sound),
}
struct Order {
    job: u64,
    work: Work,
    dir: PathBuf,
    take: String,
    cancel: Arc<AtomicBool>,
    /// Per thousand.
    progress: Arc<AtomicU32>,
}
#[derive(Clone, Copy, Default)]
struct Made {
    frames: u64,
    rate: u32,
    tempo: Option<f64>,
}
struct Job {
    id: u64,
    batch: u64,
    track: usize,
    at: f64,
    name: String,
    take: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    result: Option<std::result::Result<Made, ImportError>>,
}
/// A version being made.
struct Making {
    id: u64,
    sound: Sound,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    result: Option<std::result::Result<(), ImportError>>,
}
/// A part the question is about.
#[derive(Clone)]
struct Offered {
    take: String,
    tempo: f64,
}

#[derive(Default)]
pub(super) struct Importer {
    orders: Option<mpsc::Sender<Order>>,
    done: Option<mpsc::Receiver<(u64, std::result::Result<Made, ImportError>)>>,
    worker: Option<std::thread::JoinHandle<()>>,
    jobs: Vec<Job>,
    versions: Vec<Making>,
    /// Versions wait: a take records.
    hold: Arc<AtomicBool>,
    next: u64,
    offered: Vec<Offered>,
    /// What is published of the above.
    pub(super) views: Vec<ImportView>,
    pub(super) offer: Option<TempoOffer>,
    #[cfg(test)]
    pub(super) held: Option<Arc<AtomicBool>>,
}

fn remove_take(dir: &Path, id: &str) {
    let _ = std::fs::remove_file(take_path(dir, id));
    let _ = std::fs::remove_file(sidecar_path(dir, id));
}

fn work(order: &Order, hold: &AtomicBool) -> std::result::Result<Made, ImportError> {
    let wait = |order: &Order| {
        while hold.load(Ordering::Acquire) && !order.cancel.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let version = matches!(order.work, Work::Version(_));
    let mut progress = |done: f32| {
        order
            .progress
            .store((done.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
        if version {
            wait(order);
        }
        !order.cancel.load(Ordering::Acquire)
    };
    if order.cancel.load(Ordering::Acquire) {
        return Err(ImportError::Cancelled);
    }
    match &order.work {
        Work::Import {
            source,
            rate,
            song_bpm,
        } => audio_import::import(source, &order.dir, &order.take, *rate, *song_bpm, &mut progress)
            .map(|i| Made {
                frames: i.frames,
                rate: i.rate,
                tempo: i.tempo.map(|t| t.bpm),
            }),
        Work::Version(sound) => {
            wait(order);
            audio_follow::make(&order.dir, sound, &mut progress).map(|()| Made::default())
        }
    }
}

impl Importer {
    fn start(&mut self) -> Result<mpsc::Sender<Order>> {
        if let Some(orders) = &self.orders {
            return Ok(orders.clone());
        }
        let (orders, incoming) = mpsc::channel::<Order>();
        let (results, done) = mpsc::channel();
        #[cfg(test)]
        let held = self.held.clone();
        let hold = self.hold.clone();
        let worker = std::thread::Builder::new()
            .name("note-audio-import".into())
            .spawn(move || {
                crate::thread_class::enter(crate::thread_class::ThreadClass::Utility);
                while let Ok(order) = incoming.recv() {
                    // Tests hold the worker here to look at a running job.
                    #[cfg(test)]
                    while held.as_ref().is_some_and(|h| h.load(Ordering::Acquire))
                        && !order.cancel.load(Ordering::Acquire)
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    if results.send((order.job, work(&order, &hold))).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("Audio import: {e}"))?;
        self.worker = Some(worker);
        self.done = Some(done);
        self.orders = Some(orders.clone());
        Ok(orders)
    }
    #[allow(clippy::too_many_arguments)]
    fn submit(
        &mut self,
        work: Work,
        dir: &Path,
        take: String,
        batch: u64,
        track: usize,
        at: f64,
        name: String,
    ) -> Result<()> {
        let orders = self.start()?;
        self.next += 1;
        let id = self.next;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        orders
            .send(Order {
                job: id,
                work,
                dir: dir.to_path_buf(),
                take: take.clone(),
                cancel: cancel.clone(),
                progress: progress.clone(),
            })
            .map_err(|_| "The audio importer stopped.".to_owned())?;
        self.jobs.push(Job {
            id,
            batch,
            track,
            at,
            name,
            take,
            cancel,
            progress,
            result: None,
        });
        Ok(())
    }
    /// Make `sound` of a take in `dir`.
    pub(super) fn make_version(&mut self, sound: &Sound, dir: &Path) -> Result<()> {
        let orders = self.start()?;
        self.next += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        orders
            .send(Order {
                job: self.next,
                work: Work::Version(sound.clone()),
                dir: dir.to_path_buf(),
                take: sound.take.clone(),
                cancel: cancel.clone(),
                progress: progress.clone(),
            })
            .map_err(|_| "The audio importer stopped.".to_owned())?;
        self.versions.push(Making {
            id: self.next,
            sound: sound.clone(),
            cancel,
            progress,
            result: None,
        });
        Ok(())
    }
    /// How many jobs it has ever been given.
    #[cfg(test)]
    pub(super) fn started(&self) -> u64 {
        self.next
    }
    pub(super) fn makes_versions(&self) -> bool {
        !self.versions.is_empty()
    }
    pub(super) fn making(&self, sound: &Sound) -> bool {
        self.version_progress(sound).is_some()
    }
    /// The number and progress (0 to 1) of the work making `sound`.
    pub(super) fn version_progress(&self, sound: &Sound) -> Option<(u64, f64)> {
        self.versions
            .iter()
            .find(|v| v.sound == *sound && !v.cancel.load(Ordering::Acquire))
            .map(|v| (v.id, f64::from(v.progress.load(Ordering::Relaxed)) / 1000.0))
    }
    /// Stop making the versions `keep` does not name.
    pub(super) fn keep_versions(&self, keep: impl Fn(&Sound) -> bool) {
        for version in self.versions.iter().filter(|v| !keep(&v.sound)) {
            version.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn hold_versions(&self, hold: bool) {
        self.hold.store(hold, Ordering::Release);
    }
    /// The versions that are made, or could not be.
    pub(super) fn made_versions(&mut self) -> Vec<(Sound, std::result::Result<(), ImportError>)> {
        self.collect();
        let (done, rest): (Vec<_>, _) = std::mem::take(&mut self.versions)
            .into_iter()
            .partition(|v| v.result.is_some());
        self.versions = rest;
        done.into_iter()
            .filter_map(|v| Some((v.sound, v.result?)))
            .collect()
    }
    fn collect(&mut self) {
        while let Some(Ok((id, result))) = self.done.as_ref().map(|d| d.try_recv()) {
            if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
                job.result = Some(result);
            } else if let Some(version) = self.versions.iter_mut().find(|v| v.id == id) {
                version.result = Some(result.map(|_| ()));
            }
        }
    }
    /// The oldest batch with every file in, taken off the list.
    fn ready(&mut self) -> Option<Vec<Job>> {
        let batch = self.jobs.first()?.batch;
        if self
            .jobs
            .iter()
            .any(|j| j.batch == batch && j.result.is_none())
        {
            return None;
        }
        let (ready, rest) = std::mem::take(&mut self.jobs)
            .into_iter()
            .partition(|j| j.batch == batch);
        self.jobs = rest;
        Some(ready)
    }
    pub(super) fn live(&self) -> impl Iterator<Item = &str> {
        self.jobs.iter().map(|j| j.take.as_str())
    }
    fn views_now(&self) -> Vec<ImportView> {
        self.jobs
            .iter()
            .filter(|j| !j.cancel.load(Ordering::Acquire))
            .map(|j| ImportView {
                id: j.id,
                track: j.track,
                at: j.at,
                name: j.name.clone(),
                progress: f64::from(j.progress.load(Ordering::Relaxed)) / 1000.0,
                matching: false,
            })
            .collect()
    }
    fn cancel(&mut self, id: u64) {
        if let Some(job) = self.jobs.iter().find(|j| j.id == id) {
            job.cancel.store(true, Ordering::Release);
        }
    }
    fn stop_all(&self) {
        let jobs = self.jobs.iter().map(|j| &j.cancel);
        for cancel in jobs.chain(self.versions.iter().map(|v| &v.cancel)) {
            cancel.store(true, Ordering::Release);
        }
    }
    /// Stop everything and remove what it made: the song it was for is gone.
    /// The files still coming in that nobody had cancelled.
    pub(super) fn abandon(&mut self, dir: Option<&Path>) -> Vec<String> {
        let coming = |j: &&Job| !j.cancel.load(Ordering::Acquire);
        let names = self.jobs.iter().filter(coming).map(|j| j.name.clone()).collect();
        self.stop_all();
        self.orders = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.collect();
        self.versions.clear();
        self.done = None;
        for job in std::mem::take(&mut self.jobs) {
            if let (Some(dir), Some(Ok(_))) = (dir, job.result) {
                remove_take(dir, &job.take);
            }
        }
        self.offered.clear();
        self.offer = None;
        self.views.clear();
        names
    }
}

impl AudioTracks {
    fn publish_imports(&mut self) {
        let mut views = self.imports.views_now();
        views.extend(self.catching_up());
        if views != self.imports.views {
            self.imports.views = views;
            self.changed();
        }
    }
    /// The next take name no file has.
    fn free_take(&mut self, dir: &Path) -> String {
        loop {
            let id = format!("take-{}", self.next_take);
            self.next_take += 1;
            let taken = ["wav", "wav.partial", "wav.import", "json"]
                .iter()
                .any(|end| dir.join(format!("{id}.{end}")).exists());
            if !taken {
                return id;
            }
        }
    }
    /// The beats of take `id` are counted at `tempo` from now on, by every
    /// part that does not say otherwise.
    pub(super) fn count_take_at(&mut self, dir: &Path, id: &str, tempo: f64) {
        audio_follow::count_at(dir, id, tempo);
        if let Some(take) = self.takes.get_mut(id) {
            take.source.tempo = Some(tempo);
            self.follow_again();
            self.changed();
        }
    }
    /// The song the files coming in were for is changing: they are left out,
    /// and a notice names them.
    pub(in crate::control) fn abandon_imports(&mut self) {
        let dir = self.dir.clone().or_else(|| self.scratch.clone());
        let any = !self.imports.views.is_empty() || self.imports.offer.is_some();
        let names = self.imports.abandon(dir.as_deref());
        if any {
            self.changed();
        }
        if !names.is_empty() {
            let were = if names.len() == 1 { "was" } else { "were" };
            let _ = self.refuse(format!(
                "{} {were} not added: the song changed.",
                names.join(", ")
            ));
        }
    }
}

impl Host {
    pub(super) fn song_tempo(&self) -> f64 {
        self.looping.as_ref().map_or(0.0, |l| l.tempo)
    }
    /// Bring files onto tracks, all starting at song beat `at`: the first
    /// on `lane` (the first empty track when there is none, or it holds
    /// notes), the others on the tracks below. Files with no track are named
    /// in a notice. They are placed once all are in (`follow_imports`).
    pub fn import_audio(
        &mut self,
        paths: Vec<PathBuf>,
        lane: Option<usize>,
        at: f64,
    ) -> Result<()> {
        if !at.is_finite() || !(0.0..note_core::loop_format::MAX_BEATS).contains(&at) {
            return Err("A file cannot start there.".into());
        }
        let song_bpm = Some(self.song_tempo()).filter(|&b| b > 0.0);
        let doc = self.snapshot().looper.and_then(|v| v.document.as_ref().clone());
        let layers = doc.iter().flat_map(|d| &d.layers);
        let holds_notes: [bool; TRACKS] = std::array::from_fn(|t| {
            layers
                .clone()
                .any(|l| l.track == t as f64 && l.audio.is_none())
        });
        let occupied: [bool; TRACKS] =
            std::array::from_fn(|t| layers.clone().any(|l| l.track == t as f64));
        let audio = self.audio_tracks()?;
        let coming: Vec<usize> = audio.imports.jobs.iter().map(|j| j.track).collect();
        let start = lane
            .filter(|&t| t < TRACKS && !holds_notes[t])
            .or_else(|| (0..TRACKS).find(|&t| !occupied[t] && !coming.contains(&t)));
        let dir = audio.store()?;
        let rate = audio.rate;
        audio.imports.next += 1;
        let batch = audio.imports.next;
        let many = paths.len() > 1;
        let mut next = start.unwrap_or(TRACKS);
        let mut left_out = Vec::new();
        for path in paths {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let Some(track) = (next..TRACKS).find(|&t| !holds_notes[t]) else {
                left_out.push(name);
                continue;
            };
            next = track + 1;
            let take = audio.free_take(&dir);
            let work = Work::Import {
                source: path,
                rate,
                song_bpm,
            };
            audio
                .imports
                .submit(work, &dir, take, batch, track, at, name)?;
        }
        if !left_out.is_empty() {
            let _ = audio.refuse(if many {
                format!("There's no empty track for {}.", left_out.join(", "))
            } else {
                "There's no empty track for that file.".to_owned()
            });
        }
        audio.publish_imports();
        Ok(())
    }
    pub fn cancel_import(&mut self, id: u64) -> Result<()> {
        let audio = self.audio_tracks()?;
        audio.imports.cancel(id);
        audio.publish_imports();
        Ok(())
    }
    /// The answer is one undo step: with [`TempoAnswer::Use`], the tempo and
    /// the parts' new lengths together.
    pub fn answer_tempo_offer(&mut self, answer: TempoAnswer) -> Result<()> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        let Some(offer) = audio.imports.offer.take() else {
            return Ok(());
        };
        let offered = std::mem::take(&mut audio.imports.offered);
        audio.changed();
        if answer == TempoAnswer::Keep {
            return Ok(());
        }
        let old = self.song_tempo();
        if old <= 0.0 {
            return Ok(());
        }
        let song = match answer {
            TempoAnswer::Use => {
                // As the tempo display writes it: to a tenth.
                let new = offer
                    .files
                    .first()
                    .map_or(old, |t| (t * 10.0).round() / 10.0);
                if !offer.can_use || self.set_loop_tempo(new).is_err() {
                    return Ok(());
                }
                new
            }
            _ => old,
        };
        let document = self.snapshot().looper.and_then(|v| v.document.as_ref().clone());
        let audio = self.audio_tracks()?;
        let dir = audio.store()?;
        let mut parts = Vec::new();
        let mut far = false;
        for (index, layer) in document.iter().flat_map(|d| &d.layers).enumerate() {
            let Some(clip) = &layer.audio else { continue };
            let Some(file) = offered.iter().find(|o| o.take == clip.id) else {
                continue;
            };
            // Its beats are counted once, here: half or double time never
            // changes under it when the tempo does.
            let beat = folded(file.tempo, song);
            let count = match answer {
                TempoAnswer::Use => (!differs(song, beat)).then_some(song),
                _ => matching_speed(file.tempo, song).map(|_| beat),
            };
            if let Some(count) = count {
                audio.count_take_at(&dir, &clip.id, count);
                parts.push(Retime {
                    index,
                    tempo: None,
                    scale: count / old,
                    beats: None,
                });
            } else if answer == TempoAnswer::Use {
                // The same seconds are a different number of beats now.
                parts.push(Retime {
                    index,
                    tempo: Some(0.0),
                    scale: song / old,
                    beats: None,
                });
            } else {
                far = true;
            }
        }
        if far {
            let _ = audio.refuse(TOO_FAR);
        }
        self.loop_command(Command::BatchBegin)?;
        let retimed = if parts.is_empty() {
            Ok(Response::Unit)
        } else {
            self.loop_command(Command::RetimeAudio { parts, step: true })
        };
        let kept = if song == old {
            Ok(Response::Unit)
        } else {
            let change = Change {
                track: None,
                before: Setting::Tempo(old),
                after: Setting::Tempo(song),
            };
            let at = self.wall;
            self.loop_command(Command::RememberSettings {
                changes: vec![change],
                gesture: None,
                at,
            })
        };
        self.loop_command(Command::BatchEnd)?;
        retimed.and(kept).map(|_| ())
    }

    /// Each pump: place what has come in, and keep the question current.
    pub(in crate::control) fn follow_imports(&mut self) -> Result<()> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        audio.imports.collect();
        let recording = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .is_some_and(|p| p.phase.in_pass());
        if !recording {
            while let Some(jobs) = self.audio.as_mut().and_then(|a| a.imports.ready()) {
                let placed = self.place(jobs);
                self.settled(placed)?;
            }
        }
        self.follow_offer();
        if let Some(audio) = self.audio.as_mut() {
            audio.publish_imports();
        }
        Ok(())
    }

    fn follow_offer(&mut self) {
        if self
            .audio
            .as_ref()
            .is_none_or(|a| a.imports.offered.is_empty() && a.imports.offer.is_none())
        {
            return;
        }
        let song = self.song_tempo();
        let Some(view) = self.snapshot().looper else {
            return;
        };
        let moving = view.state.phase.in_pass() || view.state.phase == looper::Phase::Playing;
        let doc = view.document.as_ref().clone();
        let takes: Vec<String> = doc
            .iter()
            .flat_map(|d| &d.layers)
            .filter_map(|l| l.audio.as_ref())
            .filter(|a| a.tempo == Some(0.0))
            .map(|a| a.id.clone())
            .collect();
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        // A part that is gone, or follows by now, takes its question with it.
        audio.imports.offered.retain(|o| takes.contains(&o.take));
        let offered = &audio.imports.offered;
        let offer = (!moving && offered.iter().any(|o| differs(song, folded(o.tempo, song)))).then(|| {
            let drums = doc
                .as_ref()
                .and_then(|d| d.drums.as_ref())
                .is_some_and(|d| d.step_count() > 0);
            let only = doc.iter().flat_map(|d| &d.layers).all(|l| {
                l.audio
                    .as_ref()
                    .is_some_and(|a| offered.iter().any(|o| o.take == a.id))
            });
            TempoOffer {
                files: offered.iter().map(|o| o.tempo).collect(),
                song,
                can_use: only && !drums,
            }
        });
        if offer != audio.imports.offer {
            audio.imports.offer = offer;
            audio.changed();
        }
    }

    fn place(&mut self, jobs: Vec<Job>) -> std::result::Result<(), Stopped> {
        let bpm = self.song_tempo();
        let dir = self.audio_tracks()?.store().map_err(Stopped::Declined)?;
        let many = jobs.len() > 1;
        let mut refused = Vec::new();
        let mut parts = Vec::new();
        let mut made = Vec::new();
        let mut at = 0.0;
        for job in jobs {
            let cancelled = job.cancel.load(Ordering::Acquire);
            match job.result {
                Some(Ok(_)) if cancelled => remove_take(&dir, &job.take),
                Some(Ok(take)) => {
                    let beats =
                        take.frames as f64 / f64::from(take.rate.max(1)) * bpm / 60.0;
                    at = job.at;
                    // At the song's tempo it follows from here on. At another
                    // it keeps its own speed, until the answer or its menu
                    // says otherwise.
                    let same = take.tempo.map(|t| !differs(bpm, folded(t, bpm)));
                    if same == Some(true) {
                        self.audio_tracks()?.count_take_at(&dir, &job.take, bpm);
                    }
                    parts.push(ImportedPart {
                        track: job.track,
                        take: job.take.clone(),
                        beats,
                        tempo: (same == Some(false)).then_some(0.0),
                    });
                    made.push((job.take, job.name, take.tempo));
                }
                Some(Err(ImportError::Refused(why))) => refused.push(if many {
                    format!("{}: {why}", job.name)
                } else {
                    why
                }),
                _ => {}
            }
        }
        if !parts.is_empty() {
            let used = self.tracks_in_use();
            self.loop_command(Command::ImportAudio { at, parts })?;
            // Tracks the import added start on an instrument as added ones
            // do; an instrument is no undo step of its own.
            if self.installed(NEW_TRACK_INSTRUMENT) {
                for track in used..self.tracks_in_use() {
                    self.loop_command(Command::SetInstrument(
                        track as f64,
                        Some(looper::InstrumentId::from(NEW_TRACK_INSTRUMENT)),
                    ))?;
                }
            }
        }
        // What the song did not take is not left on disk.
        let in_song: Vec<String> = self
            .snapshot()
            .looper
            .and_then(|v| v.document.as_ref().clone())
            .map(|d| {
                d.layers
                    .iter()
                    .filter_map(|l| l.audio.as_ref().map(|a| a.id.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for (take, name, tempo) in made {
            if !in_song.contains(&take) {
                remove_take(&dir, &take);
                refused.push(format!("There's no empty track for {name}."));
            } else if let Some(tempo) = tempo {
                if differs(bpm, folded(tempo, bpm)) && matching_speed(tempo, bpm).is_some() {
                    self.audio_tracks()?
                        .imports
                        .offered
                        .push(Offered { take, tempo });
                }
            }
        }
        if !refused.is_empty() {
            self.refuse_audio(refused.join(" "));
        }
        Ok(())
    }
}

impl Drop for Importer {
    fn drop(&mut self) {
        // A quit cancels what runs; the worker removes its unfinished file.
        self.stop_all();
        self.orders = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
