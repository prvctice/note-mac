//! Audio that follows the song's tempo at its own pitch: which file a part
//! plays at a tempo, where in it, and the stretched files themselves.
//!
//! A song names the take as it was recorded or brought in, never a stretched
//! one. The part counts the take's beats at a tempo (its own, or the one the
//! part says: `AudioClip::tempo`), so at another song tempo it plays the take
//! made faster or slower by the one over the other. Those files are versions:
//! made from the take when a tempo needs them, kept in a folder beside the
//! takes, thrown away when they have not been used for a while, and made
//! again when missing. Nothing but this file knows their names.
use crate::audio_import::{self, ImportError, Progress, MAX_SPEED, MIN_SPEED};
use crate::control::audio_tracks::{sidecar_path, take_path, TakeSource};
use note_core::looper::ClipCount;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// Speeds are told apart to this many parts of the take's own: over the
/// longest take, less than a tenth of a millisecond.
const OWN_SPEED: u64 = 10_000_000;
/// A song closer than this to the tempo a part counts at is at that tempo:
/// a Link session says its own to the microsecond a beat. Over ten minutes
/// that is a millisecond.
const SAME: f64 = 2e-6;
/// The folder of versions, in the audio folder.
const FOLDER: &str = "versions";
/// Versions of one take that stay when nothing uses them: enough to go back
/// and forth between tempos. Each is as large as the take.
const SPARE_VERSIONS: usize = 2;
/// A version nothing has played for this long goes when the app starts.
const FORGOTTEN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A version unfinished for this long was left by an app that quit.
const ABANDONED: Duration = Duration::from_secs(60 * 60);

/// One sound file of a take: the take itself, or a version of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Sound {
    pub take: String,
    /// How fast it plays, in parts of [`OWN_SPEED`].
    speed: u64,
}
impl Sound {
    pub fn own(take: &str) -> Self {
        Self::at(take, 1.0)
    }
    fn at(take: &str, speed: f64) -> Self {
        Self {
            take: take.to_owned(),
            speed: (speed * OWN_SPEED as f64).round() as u64,
        }
    }
    /// The take as it is, not a version.
    pub fn is_own(&self) -> bool {
        self.speed == OWN_SPEED
    }
    pub fn speed(&self) -> f64 {
        self.speed as f64 / OWN_SPEED as f64
    }
    fn name(&self) -> String {
        format!("{}-x{}", self.take, self.speed)
    }
    /// Its file and the notes beside it, in audio folder `dir`.
    pub fn files(&self, dir: &Path) -> (PathBuf, PathBuf) {
        if self.is_own() {
            return (take_path(dir, &self.take), sidecar_path(dir, &self.take));
        }
        let (folder, name) = (folder(dir), self.name());
        (take_path(&folder, &name), sidecar_path(&folder, &name))
    }
}
/// Where versions of the takes in `dir` are kept.
pub(crate) fn folder(dir: &Path) -> PathBuf {
    dir.join(FOLDER)
}

/// What a part does at the song's tempo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pace {
    /// It keeps the take's own speed: it was told to, or the take's tempo
    /// is not known.
    Own,
    /// It follows, its beats counted at this tempo.
    Follows(f64),
    /// It would follow, but the song is too far from this tempo: the take's
    /// own speed, from where the part starts.
    TooFar(f64),
}
/// The file a part plays at a song tempo, and how.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    pub sound: Sound,
    pub pace: Pace,
    /// How fast the part's take is, of the take its versions are made from
    /// (1 but for a take stretched by an earlier build).
    base: f64,
}

/// The tempo a part's beats are counted at, if it follows: what the part
/// says, else the take's own.
pub(crate) fn counted(source: &TakeSource, tempo: Option<f64>) -> Option<f64> {
    tempo.or(source.tempo).filter(|&t| t > 0.0)
}

/// See `TakeSource::reach`.
pub(crate) fn reach(source: &TakeSource) -> [f64; 2] {
    let base = source.speed.filter(|_| source.from.is_some()).unwrap_or(1.0);
    [(MIN_SPEED - 1e-9) / base, (MAX_SPEED + 1e-9) / base]
}

impl Plan {
    /// Take `take` in a part that counts at `tempo`, in a song at `song`.
    pub fn new(take: &str, source: &TakeSource, tempo: Option<f64>, song: f64) -> Self {
        let own = |pace| Self {
            sound: Sound::own(take),
            pace,
            base: 1.0,
        };
        let Some(count) = counted(source, tempo).filter(|_| song > 0.0) else {
            return own(Pace::Own);
        };
        let from = source.from.as_deref().zip(source.speed);
        let (original, base) = from.unwrap_or((take, 1.0));
        let faster = song / count;
        let speed = faster * base;
        let [slowest, fastest] = reach(source);
        if !(slowest..=fastest).contains(&faster) {
            return own(Pace::TooFar(count));
        }
        let same = |speed: f64| (speed - 1.0).abs() < SAME;
        let sound = if same(faster) {
            Sound::own(take)
        } else if same(speed) {
            Sound::own(original)
        } else {
            Sound::at(original, speed)
        };
        Self {
            sound,
            pace: Pace::Follows(count),
            base,
        }
    }
    /// The same part when its version cannot be made: as if too far.
    pub fn without_version(self, take: &str) -> Self {
        Self {
            sound: Sound::own(take),
            pace: match self.pace {
                Pace::Follows(count) => Pace::TooFar(count),
                pace => pace,
            },
            base: self.base,
        }
    }
    /// Seconds into file `sound` of the part's take where a clip starts.
    /// `take` is the take the song names; `offset` is where the clip starts
    /// in a file that lasts as long as the part's beats do at `song`.
    pub fn seconds(&self, take: &str, sound: &Sound, count: ClipCount, offset: f64, song: f64) -> f64 {
        match self.pace {
            Pace::Own => offset,
            Pace::Follows(_) if *sound == self.sound => offset,
            // Another version (the one that played before): the same beat of
            // the take, which it reaches sooner or later than this one.
            Pace::Follows(tempo) => {
                let speed = if *sound == Sound::own(take) {
                    1.0
                } else {
                    sound.speed() / self.base
                };
                count.beat * 60.0 / tempo / speed
            }
            Pace::TooFar(tempo) => {
                count.lead * 60.0 / tempo + (count.beat - count.lead) * 60.0 / song
            }
        }
    }
}

impl Plan {
    /// The song beat where the first sample of the file it plays sits, for a
    /// part from `begins` whose take is counted from beat `at`.
    pub fn first_sample(&self, at: f64, begins: f64, song: f64) -> f64 {
        match self.pace {
            Pace::TooFar(tempo) => begins - (begins - at) * song / tempo,
            _ => at,
        }
    }
}

/// Make version `sound` in `dir` from its take, unless it is there. Two
/// hosts may make one at the same time (the app and a bounce): each writes
/// its own file, and the last one done stands.
pub(crate) fn make(dir: &Path, sound: &Sound, progress: Progress<'_>) -> Result<(), ImportError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let (wav, sidecar) = sound.files(dir);
    if wav.exists() {
        return Ok(());
    }
    let folder = folder(dir);
    let failed = |_| ImportError::Refused("NOTE couldn't write the new take.".into());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let name = format!(
        "{}-{}-{}",
        sound.name(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let source = take_path(dir, &sound.take);
    audio_import::stretch_take(&source, &folder, &name, sound.speed(), progress)?;
    let renamed = std::fs::rename(sidecar_path(&folder, &name), sidecar)
        .and_then(|()| std::fs::rename(take_path(&folder, &name), wav));
    if renamed.is_err() {
        let _ = std::fs::remove_file(sidecar_path(&folder, &name));
        let _ = std::fs::remove_file(take_path(&folder, &name));
    }
    renamed.map_err(failed)
}
/// `sound` plays now: it is the last of its take to go.
pub(crate) fn used(dir: &Path, sound: &Sound) {
    if !sound.is_own() {
        let file = std::fs::File::options()
            .append(true)
            .open(sound.files(dir).0);
        if let Ok(file) = file {
            let _ = file.set_modified(SystemTime::now());
        }
    }
}
/// The versions in `dir`: each one's name without its end, and how long ago
/// it last played.
fn versions(dir: &Path) -> Vec<(String, Duration)> {
    let now = SystemTime::now();
    std::fs::read_dir(folder(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.strip_suffix(".wav")?.to_owned();
            let used = entry.metadata().ok()?.modified().ok()?;
            Some((name, now.duration_since(used).unwrap_or_default()))
        })
        .collect()
}
fn remove(dir: &Path, name: &str) {
    let folder = folder(dir);
    let _ = std::fs::remove_file(take_path(&folder, name));
    let _ = std::fs::remove_file(sidecar_path(&folder, name));
}
/// Keep the versions of `take` in `keep` and the few played last.
pub(crate) fn prune(dir: &Path, take: &str, keep: &[Sound]) {
    let keep: Vec<String> = keep.iter().map(Sound::name).collect();
    let own = format!("{take}-x");
    let mut spare: Vec<(String, Duration)> = versions(dir)
        .into_iter()
        .filter(|(name, _)| {
            // The part after it is the speed alone: a name still being
            // written says more.
            name.strip_prefix(&own)
                .is_some_and(|speed| speed.bytes().all(|b| b.is_ascii_digit()))
                && !keep.contains(name)
        })
        .collect();
    spare.sort_by_key(|(_, idle)| *idle);
    for (name, _) in spare.iter().skip(SPARE_VERSIONS) {
        remove(dir, name);
    }
}
/// Remove what no launch needs: versions long unplayed or of a take that is
/// gone, and files an app that quit left unfinished. A folder that is a link
/// (a bounce reads the app's own) is left to its owner.
pub(crate) fn sweep(dir: &Path) {
    let folder = folder(dir);
    if std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_symlink()) {
        return;
    }
    for (name, idle) in versions(dir) {
        let take = name.rsplit_once("-x").map_or(name.as_str(), |(take, _)| take);
        if idle > FORGOTTEN || !take_path(dir, take).exists() {
            remove(dir, &name);
        }
    }
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|m| m.elapsed().is_ok_and(|age| age > ABANDONED));
        let stem = name.strip_suffix(".json");
        let orphan = stem.is_some_and(|stem| !take_path(&folder, stem).exists());
        if old && (name.ends_with(".wav.import") || orphan) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What a take's sidecar says about its sound. A take an earlier build made
/// by stretching another, which is gone, cannot be made again at another
/// speed: its tempo reads as unknown and it keeps its own.
pub(crate) fn source_of(dir: &Path, id: &str) -> TakeSource {
    let mut source = std::fs::read(sidecar_path(dir, id))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|notes| TakeSource::read(&notes))
        .unwrap_or_default();
    if source.from.as_ref().is_some_and(|from| !take_path(dir, from).exists()) {
        source.tempo = None;
        source.from = None;
        source.speed = None;
    }
    source
}

/// Say in take `id`'s sidecar that its beats are counted at `tempo`.
pub(crate) fn count_at(dir: &Path, id: &str, tempo: f64) {
    let sidecar = sidecar_path(dir, id);
    let notes = std::fs::read(&sidecar)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(mut notes) = notes.filter(Value::is_object) {
        notes["tempo"] = serde_json::json!(tempo);
        // Whole at every moment: a loader may be reading it.
        let new = sidecar.with_extension("json.new");
        let written = std::fs::write(&new, serde_json::to_vec_pretty(&notes).unwrap_or_default());
        if written.and_then(|()| std::fs::rename(&new, &sidecar)).is_err() {
            let _ = std::fs::remove_file(&new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_input::wav::tests::TempDir;

    fn take(tempo: Option<f64>) -> TakeSource {
        TakeSource {
            tempo,
            ..TakeSource::default()
        }
    }
    fn count(beat: f64, lead: f64) -> ClipCount {
        ClipCount {
            tempo: None,
            beat,
            lead,
            envelope: Default::default(),
        }
    }

    #[test]
    fn a_part_plays_its_take_at_the_songs_tempo_within_reach() {
        let plan = |tempo, part, song| Plan::new("take-1", &take(tempo), part, song);
        let own = Sound::own("take-1");
        // At its own tempo, the take itself.
        let at_home = plan(Some(120.0), None, 120.0);
        assert_eq!((at_home.sound, at_home.pace), (own.clone(), Pace::Follows(120.0)));
        let faster = plan(Some(120.0), None, 150.0);
        assert_eq!(faster.sound.speed(), 1.25);
        assert_eq!(faster.sound.take, "take-1");
        // As Link says 117: a whole number of microseconds a beat.
        assert_eq!(plan(Some(117.0), None, 60e6 / 512_821.0).sound, own);
        // Counted at another tempo; told to keep its speed; tempo unknown.
        assert_eq!(plan(Some(60.0), Some(120.0), 120.0).sound, own);
        assert_eq!(plan(Some(120.0), Some(0.0), 150.0).pace, Pace::Own);
        assert_eq!(plan(None, None, 150.0).pace, Pace::Own);
        assert_eq!(plan(None, Some(120.0), 150.0).pace, Pace::Follows(120.0));
        // The ends of the range, and past them.
        assert_eq!(plan(Some(120.0), None, 160.0).pace, Pace::Follows(120.0));
        assert_eq!(plan(Some(120.0), None, 90.0).pace, Pace::Follows(120.0));
        for song in [161.0, 89.0] {
            let far = plan(Some(120.0), None, song);
            assert_eq!((far.sound, far.pace), (own.clone(), Pace::TooFar(120.0)));
        }
    }

    #[test]
    fn a_clip_starts_at_the_same_beat_of_the_take_in_every_file() {
        // Six beats into a take of 120, in a song at 150.
        let plan = Plan::new("take-1", &take(Some(120.0)), None, 150.0);
        let offset = 6.0 * 60.0 / 150.0;
        let at = |sound: &Sound| plan.seconds("take-1", sound, count(6.0, 4.0), offset, 150.0);
        assert_eq!(at(&plan.sound), offset);
        assert!((at(&Sound::own("take-1")) - 3.0).abs() < 1e-12);
        // The version for 100 plays that beat at 3.6 s.
        let slower = Sound::at("take-1", 100.0 / 120.0);
        assert!((at(&slower) - 3.6).abs() < 1e-6);
        // Too far: the part starts where it does (4 beats, 2 s), then runs
        // at the take's own speed.
        let far = Plan::new("take-1", &take(Some(120.0)), None, 240.0);
        let seconds = far.seconds("take-1", &far.sound, count(6.0, 4.0), 1.5, 240.0);
        assert_eq!(seconds, 2.0 + 0.5);
    }

    #[test]
    fn a_take_an_earlier_build_stretched_goes_back_to_its_original() {
        let stretched = TakeSource {
            tempo: Some(100.0),
            from: Some("take-1".into()),
            speed: Some(1.25),
            ..TakeSource::default()
        };
        let plan = |song| Plan::new("take-2", &stretched, None, song);
        assert_eq!(plan(100.0).sound, Sound::own("take-2"));
        assert_eq!(plan(80.0).sound, Sound::own("take-1"));
        assert_eq!(plan(90.0).sound, Sound::at("take-1", 1.125));
        // Two seconds into the stretched take are two and a half of the
        // original.
        let sounds = plan(90.0);
        let beat = 2.0 * 100.0 / 60.0;
        let at = |s: &Sound| sounds.seconds("take-2", s, count(beat, 0.0), 0.0, 90.0);
        assert!((at(&Sound::own("take-2")) - 2.0).abs() < 1e-9);
        assert!((at(&Sound::own("take-1")) - 2.5).abs() < 1e-9);
    }

    #[test]
    fn only_a_few_versions_stay_and_a_sweep_clears_the_rest() {
        let dir = TempDir::new("follow-prune");
        std::fs::create_dir_all(folder(&dir.0)).unwrap();
        let touch = |path: PathBuf, days: u64| {
            std::fs::write(&path, b"x").unwrap();
            let file = std::fs::File::options().append(true).open(&path).unwrap();
            let day = Duration::from_secs(24 * 60 * 60);
            file.set_modified(SystemTime::now() - day * days as u32).unwrap();
        };
        touch(take_path(&dir.0, "take-1"), 0);
        let sound = |n: u64| Sound::at("take-1", 1.0 + n as f64 / 100.0);
        for n in 1..=8 {
            touch(sound(n).files(&dir.0).0, n);
            touch(sound(n).files(&dir.0).1, n);
        }
        touch(Sound::at("take-12", 1.1).files(&dir.0).0, 9);
        let left = || {
            let mut left: Vec<u64> = (1..=8).filter(|&n| sound(n).files(&dir.0).0.exists()).collect();
            left.sort();
            left
        };
        // The oldest is in use; two others stay, and so does another take's.
        prune(&dir.0, "take-1", &[sound(8)]);
        assert_eq!(left(), [1, 2, 8]);
        assert!(!sound(3).files(&dir.0).1.exists());
        assert!(Sound::at("take-12", 1.1).files(&dir.0).0.exists());
        // Playing one brings it to the front.
        touch(sound(3).files(&dir.0).0, 3);
        used(&dir.0, &sound(3));
        prune(&dir.0, "take-1", &[sound(8)]);
        assert_eq!(left(), [1, 3, 8]);
        touch(sound(1).files(&dir.0).0, 40);
        let unfinished = folder(&dir.0).join("take-1-x9-1-1.wav.import");
        touch(unfinished.clone(), 1);
        sweep(&dir.0);
        assert_eq!(left(), [3, 8]);
        // Its take is gone; the unfinished file is too old to be written.
        assert!(!Sound::at("take-12", 1.1).files(&dir.0).0.exists());
        assert!(!unfinished.exists());
    }
}
