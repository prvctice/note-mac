//! Audio parts following the song's tempo (`crate::audio_follow` says which
//! file a part plays; this gets it there while the song plays).
//!
//! - The tempo is read each pump. Parts that sound go on as they were, their
//!   ends moved to the beats they end on. Once the tempo has rested for
//!   [`SETTLE`], the files for it are made (on the import's worker thread),
//!   loaded, and take over where the song then is.
//! - A recording holds all of that until it ends.
//! - A file nothing plays any more leaves memory; on disk a few stay.
use super::*;
use crate::audio_follow::{self, counted, Pace, Plan, Sound};
use crate::audio_import::ImportError;
use crate::control::loop_host::TEMPO_NOTICE;
use note_core::looper::{ClipCount, Command, Retime};

/// How long (`pump` seconds) the tempo rests before files are made for it: a
/// drag or a tap makes them once.
const SETTLE: f64 = 0.3;
/// Sounding clips are given their new ends at most this often (seconds)
/// while the tempo moves: each time takes the clip player a voice a clip.
const MOVES: f64 = 0.04;
/// How long one file of a take gives way to another.
const HANDOVER_SECONDS: f64 = 0.015;
/// Memory is looked over for files nothing plays every this many pumps.
const TIDY_PUMPS: u64 = 32;
/// A tempo that moved less than this (of itself) while recording did not
/// change: a Link session's drifts by less.
const STEADY: f64 = 1e-3;
const NO_DISK: &str =
    "There isn't enough free disk space for audio to follow the tempo, so it keeps its own.";
const NOT_MADE: &str = "NOTE couldn't fit a take to the song's tempo, so it keeps its own.";

/// What a song's audio part says about how it plays.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub take: String,
    pub tempo: Option<f64>,
    pub track: usize,
    pub start: f64,
    /// It sounds: not a take left aside for another.
    pub active: bool,
}
/// A version in memory, or on its way there. The original of a take an
/// earlier build stretched is one too: the song does not name it.
struct Version {
    residence: Residence,
}
/// How sounding clips go on when the looper asks for them again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Carry {
    /// Where the song is now, as after an edit.
    #[default]
    None,
    /// The tempo changed: every clip from where it is in its file.
    All,
    /// Other files play now: clips with no file for the tempo go on, the
    /// others start where the song is.
    Others,
}
#[derive(Default)]
pub(super) struct Follower {
    /// The song's tempo as of the last pump (0: not told).
    song: f64,
    /// A song was just opened: its tempo is not a change.
    opened: bool,
    /// When the tempo will have settled.
    settles: Option<f64>,
    /// When the clips that sound are to hear of the tempo it moved to, and
    /// when they last did.
    moves: Option<f64>,
    moved: f64,
    recording: bool,
    parts: Vec<Part>,
    versions: BTreeMap<Sound, Version>,
    /// Versions that could not be made at this tempo.
    failed: Vec<(Sound, &'static str)>,
    /// Files whose last clip fades until this frame.
    fading: Vec<(Sound, u64)>,
    /// Takes asked to play while no file of theirs was in memory.
    missed: BTreeSet<String>,
    /// Something changed what should play.
    due: bool,
    pub(super) carry: Carry,
}

impl AudioTracks {
    fn source(&self, take: &str) -> Option<&TakeSource> {
        self.takes.get(take).map(|t| &t.source)
    }
    /// What a part playing `take`, counting at `tempo`, plays now.
    pub(super) fn plan(&self, take: &str, tempo: Option<f64>) -> Plan {
        let none = TakeSource::default();
        let source = self.source(take).unwrap_or(&none);
        let plan = Plan::new(take, source, tempo, self.follow.song);
        if self.follow.failed.iter().any(|(sound, _)| *sound == plan.sound) {
            plan.without_version(take)
        } else {
            plan
        }
    }
    pub(super) fn handle_of(&self, sound: &Sound) -> Option<ClipHandle> {
        let own = || self.takes.get(&sound.take)?.residence.handle();
        let version = || self.follow.versions.get(sound)?.residence.handle();
        sound.is_own().then(own).flatten().or_else(version)
    }
    /// A file of `take` in memory that can stand in until its own comes: the
    /// one that sounds on `track`, else any.
    fn stand_in(&self, take: &str, track: usize) -> Option<Sound> {
        let sounding = self
            .voices
            .iter()
            .filter(|v| v.track == track && v.id == take)
            .map(|v| &v.sound);
        let original = self.source(take).and_then(|s| s.from.as_deref()).unwrap_or(take);
        let own = Sound::own(take);
        let versions = self.follow.versions.keys().filter(|s| s.take == original);
        let found = sounding
            .chain(versions)
            .chain([&own])
            .find(|s| self.handle_of(s).is_some());
        found.cloned()
    }
    /// The file a clip plays now and the seconds into it; `None`: nothing of
    /// its take is in memory (it is asked for again once something is).
    pub(super) fn sound_for(
        &mut self,
        track: usize,
        take: &str,
        offset: f64,
        count: ClipCount,
    ) -> Option<(Sound, f64)> {
        let plan = self.plan(take, count.tempo);
        let sound = if self.handle_of(&plan.sound).is_some() {
            plan.sound.clone()
        } else if matches!(plan.pace, Pace::Own) || self.source(take).is_none() {
            // The take itself: it waits for its load (`start_clip`).
            Sound::own(take)
        } else {
            match self.stand_in(take, track) {
                Some(sound) => sound,
                None if plan.sound == Sound::own(take) => plan.sound.clone(),
                None => {
                    self.follow.missed.insert(take.to_owned());
                    return None;
                }
            }
        };
        let seconds = plan.seconds(take, &sound, count, offset, self.follow.song);
        Some((sound, seconds))
    }
    /// The clip sounding on `track` at `frame` that a clip of `take` asked
    /// for again goes on from, if it does.
    pub(super) fn carried(
        &self,
        track: usize,
        take: &str,
        tempo: Option<f64>,
        frame: u64,
    ) -> Option<(Sound, i64)> {
        if self.follow.carry == Carry::None {
            return None;
        }
        let voice = &self.voices[self.sounding(track, take, frame)?];
        if voice.tempo != tempo {
            return None;
        }
        let plan = self.plan(take, tempo);
        let follows = matches!(plan.pace, Pace::Follows(_));
        let stays = match self.follow.carry {
            Carry::Others if follows => {
                plan.sound != voice.sound && self.handle_of(&plan.sound).is_none()
            }
            Carry::Others => plan.sound == voice.sound,
            _ => true,
        };
        stays.then(|| (voice.sound.clone(), voice.origin))
    }
    /// The clip of `take` that sounds on `track` at `frame`, or that is about
    /// to take over there.
    pub(super) fn sounding(&self, track: usize, take: &str, frame: u64) -> Option<usize> {
        let at = |from: u64| {
            self.voices.iter().position(|v| {
                v.track == track && v.id == take && v.start <= from && v.end > frame
            })
        };
        at(frame).or_else(|| at(frame + self.ahead()))
    }
    /// How many frames ahead one clip takes over from another: past what the
    /// callback in use may have rendered by the time it hears of it.
    pub(super) fn ahead(&self) -> u64 {
        let callback = u64::from(self.shared.callback_frames.load(Ordering::Relaxed));
        START_MARGIN_FRAMES.max(callback + crate::render::BLOCK as u64)
    }
    /// Frames a handover lasts.
    pub(super) fn handover(&self) -> u64 {
        (HANDOVER_SECONDS * f64::from(self.rate)).round() as u64
    }
    /// `sound` fades until `frame`: it stays in memory that long.
    pub(super) fn fades(&mut self, sound: Sound, frame: u64) {
        self.follow.fading.push((sound, frame));
    }
    /// The song's audio parts are these now.
    pub(super) fn follow_parts(&mut self, parts: Vec<Part>) {
        if parts != self.follow.parts {
            self.follow.parts = parts;
            self.follow.due = true;
        }
    }
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.follow.settles.is_none() && !self.follow.due
    }
    /// Look again at what should play (a take arrived).
    pub(super) fn follow_again(&mut self) {
        self.follow.due = true;
    }
    pub(in crate::control) fn song_opened(&mut self) {
        self.follow.opened = true;
        self.follow.settles = None;
        self.follow.moves = None;
    }
    /// Take `id` is new in the song: what its sidecar says is needed before
    /// its audio is.
    pub(super) fn know(&mut self, id: &str) {
        let mut take = Take::new(TakeState::Loading, self.rate, 1);
        if let Ok(dir) = self.store() {
            take.source = audio_follow::source_of(&dir, id);
        }
        self.takes.insert(id.to_owned(), take);
    }
    /// Whether some part of the song plays `take` itself now.
    pub(super) fn wants_own(&self, take: &str) -> bool {
        let own = Sound::own(take);
        self.follow
            .parts
            .iter()
            .any(|p| p.active && p.take == take && self.plan(take, p.tempo).sound == own)
    }
    /// Whether `take` itself is what a part of the song plays now, or all
    /// there is to play until its version comes.
    pub(super) fn plays_own(&self, take: &str) -> bool {
        self.follow.parts.iter().filter(|p| p.active && p.take == take).any(|p| {
            let plan = self.plan(take, p.tempo);
            plan.sound == Sound::own(take) || self.handle_of(&plan.sound).is_none()
        })
    }
    /// Whether loading `take` needs its audio, not only its overview: some
    /// part plays the take itself, or nothing is known of what plays.
    pub(super) fn needs_audio(&mut self, take: &str) -> bool {
        let Ok(dir) = self.store() else { return true };
        let song = self.follow.song;
        let source = self.source(take).cloned().unwrap_or_default();
        let mut parts = self.follow.parts.iter().filter(|p| p.take == take).peekable();
        if parts.peek().is_none() || song <= 0.0 {
            return true;
        }
        parts.any(|p| {
            let plan = Plan::new(take, &source, p.tempo, song);
            // A bounce waits for the version; a song plays the take until then.
            let waits = !p.active || self.playing_only || plan.sound.files(&dir).0.exists();
            plan.sound == Sound::own(take) || !waits
        })
    }
    /// Every part of `take` has the file it plays in memory. Of a take the
    /// song does not play: the take itself.
    pub(super) fn in_memory(&self, take: &str) -> bool {
        let mut parts = self.follow.parts.iter().filter(|p| p.active && p.take == take).peekable();
        if parts.peek().is_none() {
            return self.handle_of(&Sound::own(take)).is_some();
        }
        parts.all(|p| self.handle_of(&self.plan(take, p.tempo).sound).is_some())
    }
    pub(super) fn version_blocked(&self, take: &str) -> bool {
        self.follow.parts.iter().filter(|p| p.active && p.take == take).any(|p| {
            let sound = self.plan(take, p.tempo).sound;
            self.follow.versions.get(&sound).is_some_and(|v| v.residence == Residence::Blocked)
        })
    }
    /// Memory came back: versions refused for it may load now.
    pub(super) fn unblock_versions(&mut self) {
        self.follow.versions.retain(|_, v| v.residence != Residence::Blocked);
        self.follow.due = true;
    }

    /// Put a version that was read into the clip player. Returns it when it
    /// must wait for room.
    pub(super) fn install_version(&mut self, loaded: Loaded) -> Option<Loaded> {
        let sound = loaded.sound.clone();
        if !self.follow.versions.contains_key(&sound) {
            return None; // Nothing wants it any more.
        }
        self.follow.due = true;
        let Ok((Some(pcm), channels, ..)) = &loaded.result else {
            // Gone from disk since: it is made again.
            self.follow.versions.remove(&sound);
            return None;
        };
        let (samples, channels) = (pcm.len(), *channels);
        if let Ok(false) = self.make_room(&sound.take, samples) {
            return Some(loaded);
        }
        let residence = if self.clips.fits(samples) {
            let Ok((Some(pcm), ..)) = loaded.result else {
                unreachable!()
            };
            match self.clips.install(pcm, channels) {
                Ok(handle) => Residence::Loaded(handle),
                Err(_) => Residence::Unloaded,
            }
        } else {
            // Files that others took over from make room for it soon
            // (`let_go`).
            if self.superseded().is_empty() {
                self.notice = Notice::Said(NO_ROOM.into());
            }
            Residence::Blocked
        };
        self.follow.versions.insert(sound, Version { residence });
        self.changed();
        None
    }
    fn load_version(&mut self, sound: &Sound, dir: &Path) {
        let (wav, sidecar) = sound.files(dir);
        let order = LoadOrder {
            sound: sound.clone(),
            wav,
            sidecar,
            rate: self.rate,
            audio: true,
            version: true,
        };
        if self.loads.send(order).is_ok() {
            let version = Version {
                residence: Residence::Loading,
            };
            self.follow.versions.insert(sound.clone(), version);
            audio_follow::used(dir, sound);
        }
    }

    /// Follow the song at `song`: called each pump. Returns how clips are to
    /// be asked for again when what sounds should change.
    fn follow_tempo(&mut self, song: f64, recording: bool, wall: f64, frame: u64) -> Option<Carry> {
        let opened = std::mem::take(&mut self.follow.opened) || self.follow.song <= 0.0;
        let mut ask = None;
        if song != self.follow.song {
            self.follow.song = song;
            self.follow.failed.clear();
            self.follow.due = true;
            self.changed();
            for take in self.recording.iter_mut().chain(&mut self.closing) {
                // Its seconds are not the same beats throughout.
                if take.bpm > 0.0 && !take.stopped && (song / take.bpm - 1.0).abs() > STEADY {
                    take.bpm = 0.0;
                }
            }
            if !opened {
                self.follow.settles = Some(wall + SETTLE);
                let next = (self.follow.moved + MOVES).max(wall);
                self.follow.moves.get_or_insert(next);
            }
        }
        if self.follow.moves.is_some_and(|at| wall >= at) {
            self.follow.moves = None;
            self.follow.moved = wall;
            ask = Some(Carry::All);
        }
        if recording != self.follow.recording {
            self.follow.recording = recording;
            self.follow.due = true;
            self.imports.hold_versions(recording);
        }
        self.collect_versions();
        self.follow.fading.retain(|(_, until)| *until > frame);
        if self.follow.settles.is_some_and(|at| wall >= at) && !recording {
            self.follow.settles = None;
            self.follow.due = true;
            ask = ask.or(Some(Carry::Others));
        }
        if self.follow.due {
            self.follow.due = false;
            let settled = self.follow.settles.is_none() && !recording;
            self.fetch(settled);
            if settled && self.outdated() {
                ask = ask.or(Some(Carry::Others));
            }
            // Something of a take that had nothing to play has come.
            let missed = std::mem::take(&mut self.follow.missed);
            let (come, missed): (BTreeSet<_>, _) =
                missed.into_iter().partition(|id| self.stand_in(id, TRACKS).is_some());
            self.follow.missed = missed;
            if !come.is_empty() {
                ask = ask.or(Some(Carry::Others));
            }
        }
        if self.follow.settles.is_none() && !recording && self.pumps.is_multiple_of(TIDY_PUMPS) {
            self.let_go();
        }
        let sounds = !self.voices.is_empty() || !self.waiting.is_empty();
        ask.filter(|_| sounds || !self.follow.parts.is_empty())
    }
    /// A clip sounds from one file while its part's own is in memory.
    fn outdated(&self) -> bool {
        self.voices.iter().any(|v| {
            let sound = self.plan(&v.id, v.tempo).sound;
            v.stopping.is_none() && sound != v.sound && self.handle_of(&sound).is_some()
        })
    }
    /// Get the files the song's parts play into memory: load the ones on
    /// disk and, once the tempo has settled, make the ones that are not.
    fn fetch(&mut self, settled: bool) {
        if self.follow.parts.is_empty() {
            self.imports.keep_versions(|_| false);
            return;
        }
        let Ok(dir) = self.store() else { return };
        let mut wanted: Vec<(Sound, Part)> = Vec::new();
        for part in &self.follow.parts {
            let ready = |t: &Take| t.state == TakeState::Ready;
            if !part.active || !self.takes.get(&part.take).is_some_and(ready) {
                continue;
            }
            let sound = self.plan(&part.take, part.tempo).sound;
            if !wanted.iter().any(|(s, _)| *s == sound) {
                wanted.push((sound, part.clone()));
            }
        }
        if settled {
            self.imports.keep_versions(|s| wanted.iter().any(|(w, _)| w == s));
        }
        for (sound, part) in wanted {
            if self.handle_of(&sound).is_some() {
                continue;
            }
            let own = Sound::own(&part.take);
            if sound != own && settled && !self.follow.versions.contains_key(&sound) {
                if sound.files(&dir).0.exists() {
                    self.load_version(&sound, &dir);
                } else if !self.imports.making(&sound) {
                    let _ = self.imports.make_version(&sound, &dir);
                }
            }
            // The take itself, when it is what plays, or until that comes.
            let coming = |v: &Version| v.residence == Residence::Loading;
            let alone = !self.playing_only
                && self.stand_in(&part.take, TRACKS).is_none()
                && !self.follow.versions.get(&sound).is_some_and(coming);
            let idle = |t: &Take| t.residence == Residence::Unloaded;
            if (sound == own || alone) && self.takes.get(&part.take).is_some_and(idle) {
                self.load_audio(&part.take);
            }
        }
    }
    /// Take in the versions that are made.
    fn collect_versions(&mut self) {
        let made = self.imports.made_versions();
        if made.is_empty() {
            return;
        }
        let Ok(dir) = self.store() else { return };
        for (sound, result) in made {
            self.follow.due = true;
            match result {
                Ok(()) => {
                    let mut keep: Vec<Sound> = self.follow.versions.keys().cloned().collect();
                    keep.push(sound.clone());
                    for part in &self.follow.parts {
                        keep.push(self.plan(&part.take, part.tempo).sound);
                    }
                    audio_follow::prune(&dir, &sound.take, &keep);
                }
                Err(ImportError::Cancelled) => {}
                Err(ImportError::Refused(why)) => {
                    let full = why.contains("disk space");
                    let why = if full { NO_DISK } else { NOT_MADE };
                    self.notice = Notice::Said(why.into());
                    self.follow.failed.push((sound, why));
                    self.changed();
                }
            }
        }
    }
    /// The files in memory no part plays. One that stands in for a file still
    /// to come is not among them.
    fn superseded(&self) -> Vec<Sound> {
        let playing: Vec<Sound> = self
            .follow
            .parts
            .iter()
            .filter(|p| p.active)
            .map(|p| self.plan(&p.take, p.tempo).sound)
            .collect();
        let short = |take: &str| {
            playing.iter().any(|s| s.take == take && self.handle_of(s).is_none())
        };
        // A take whose versions play is on disk for when it does again.
        let takes = self
            .takes
            .iter()
            .filter(|(id, take)| {
                take.residence.handle().is_some()
                    && self.playing.contains(*id)
                    && self.in_memory(id)
            })
            .map(|(id, _)| Sound::own(id));
        self.follow
            .versions
            .keys()
            .filter(|s| !short(&s.take))
            .cloned()
            .chain(takes)
            .filter(|s| !playing.contains(s))
            .collect()
    }
    /// Free the files nothing plays, once every part has its own.
    fn let_go(&mut self) {
        let sounds = |this: &Self, sound: &Sound| {
            this.voices.iter().any(|v| v.sound == *sound)
                || this.waiting.iter().any(|w| w.sound == *sound)
                || this.follow.fading.iter().any(|(s, _)| s == sound)
        };
        let mut freed = false;
        for sound in self.superseded() {
            if sounds(self, &sound) {
                continue;
            }
            let residence = match self.follow.versions.remove(&sound) {
                Some(version) => version.residence,
                None => match self.takes.get_mut(&sound.take) {
                    Some(t) => std::mem::replace(&mut t.residence, Residence::Unloaded),
                    None => continue,
                },
            };
            if let Some(handle) = residence.handle() {
                self.release(handle);
                self.changed();
                freed = true;
            }
        }
        if freed {
            self.unblock_versions();
        }
    }
    /// The parts whose file is being made, as the lanes show them.
    pub(super) fn catching_up(&self) -> Vec<ImportView> {
        let mut views: Vec<ImportView> = Vec::new();
        if !self.imports.makes_versions() {
            return views;
        }
        for part in self.follow.parts.iter().filter(|p| p.active) {
            let sound = self.plan(&part.take, part.tempo).sound;
            let Some((id, progress)) = self.imports.version_progress(&sound) else {
                continue;
            };
            if views.iter().any(|v| v.id == id && v.track == part.track) {
                continue;
            }
            let name = self.source(&part.take).and_then(|s| s.name.clone());
            views.push(ImportView {
                id,
                track: part.track,
                at: part.start,
                name: name.unwrap_or_default(),
                progress,
                matching: true,
            });
        }
        views
    }
    /// Whether a part keeps its own speed because the song's tempo is out of
    /// its reach or its take's is not known; not one told to keep it.
    fn left_behind(&self, song: f64) -> bool {
        self.follow.parts.iter().filter(|p| p.active).any(|p| {
            let source = self.source(&p.take).cloned().unwrap_or_default();
            match Plan::new(&p.take, &source, p.tempo, song).pace {
                Pace::TooFar(_) => true,
                Pace::Own => p.tempo.is_none(),
                Pace::Follows(_) => false,
            }
        })
    }
}

impl Host {
    /// Each pump: parts follow the song's tempo.
    pub(crate) fn follow_song_tempo(&mut self, wall: f64) -> Result<()> {
        let song = self.song_tempo();
        let recording = self.loop_in_pass();
        let frame = (self.now() * f64::from(self.rate)).round() as u64;
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        let Some(carry) = audio.follow_tempo(song, recording, wall, frame) else {
            return Ok(());
        };
        audio.follow.carry = carry;
        let asked = self.loop_command(Command::Resync);
        if let Some(audio) = self.audio.as_mut() {
            audio.follow.carry = Carry::None;
        }
        asked.map(|_| ())
    }
    /// The person changed the tempo: say so when a part cannot follow.
    pub(in crate::control) fn tell_of_tempo(&mut self) {
        let song = self.song_tempo();
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        if audio.left_behind(song) {
            self.refuse_audio(TEMPO_NOTICE);
        } else if audio.notice.text().as_deref() == Some(TEMPO_NOTICE) {
            audio.notice = Notice::None;
            audio.changed();
        }
    }
    /// How far the files the song's audio waits for are (0 to 1 each, added
    /// up), if any is being made.
    pub(crate) fn audio_catching_up(&self) -> Option<f64> {
        let views = self.audio.as_ref()?.catching_up();
        (!views.is_empty()).then(|| views.iter().map(|v| v.progress).sum())
    }
    /// A file for the song's tempo could not be made: why.
    pub(crate) fn audio_left_behind(&self) -> Option<&'static str> {
        Some(self.audio.as_ref()?.follow.failed.first()?.1)
    }
    /// Audio part `index` of the song (and the other takes of its group)
    /// follows the song's tempo, or keeps its own speed. One undo step.
    pub fn follow_audio_tempo(&mut self, index: usize, on: bool) -> Result<()> {
        let song = self.song_tempo();
        let document = self
            .snapshot()
            .looper
            .and_then(|l| l.document.as_ref().clone())
            .ok_or("That part is gone.")?;
        let layer = document.layers.get(index).ok_or("That part is gone.")?;
        if layer.audio.is_none() {
            return Err("That part holds notes.".into());
        }
        let group = layer.group.filter(|g| *g != 0.0);
        let audio = self.audio_tracks()?;
        let mut parts = Vec::new();
        let mut far = false;
        for (i, layer) in document.layers.iter().enumerate() {
            let Some(clip) = &layer.audio else { continue };
            if i != index && (group.is_none() || layer.group != group) {
                continue;
            }
            let Some(take) = audio.takes.get(&clip.id) else {
                continue;
            };
            match (counted(&take.source, clip.tempo), on) {
                // Beats of the song it lasts at its own speed.
                (Some(count), false) => parts.push(Retime {
                    index: i,
                    tempo: Some(0.0),
                    scale: song / count,
                    beats: None,
                }),
                (None, true) => {
                    let Some(own) = take.source.tempo else {
                        continue;
                    };
                    let count = import::folded(own, song);
                    let plan = Plan::new(&clip.id, &take.source, Some(count), song);
                    far |= matches!(plan.pace, Pace::TooFar(_));
                    let seconds = take.frames as f64 / f64::from(take.rate.max(1));
                    parts.push(Retime {
                        index: i,
                        tempo: (count != own).then_some(count),
                        scale: count / song,
                        beats: (seconds > 0.0).then_some(seconds * count / 60.0),
                    });
                }
                _ => {}
            }
        }
        if far {
            let _ = audio.refuse(import::TOO_FAR);
            return Ok(());
        }
        if !parts.is_empty() {
            self.loop_command(Command::RetimeAudio { parts, step: true })?;
        }
        Ok(())
    }
}
