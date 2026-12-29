//! The desktop's songs: every song the player keeps, beside the one autosave.
//!
//! The open song is still `current-loop.json`, written only by the loop
//! persistence ([`crate::persistence`]) in its unchanged format. Every other
//! song is a file of that same format under `songs/` (`songs/<id>.json`; no
//! file means the song is empty). `songs/index.json` names the songs, which
//! one is open, the deleted ones (recoverable) and an open in progress.
//!
//! On disk (beside `current-loop.json` and `settings.json`):
//!
//! ```text
//! current-loop.json        the open song (absent: it is empty)
//! songs/index.json         the list, the open song, the deleted songs, an open in progress
//! songs/<id>.json          each other song (absent: it is empty)
//! songs/trash/<id>.json    a recently deleted song, then in the Mac's Trash (see `let_go`)
//! songs/cleared/*.json     what Clear all emptied (the persistence moves it here)
//! audio/take-<n>.wav       every song's audio takes, by unique id
//! ```
//!
//! Audio takes stay in the one `audio/` folder: a song's document names its
//! takes by id (`layers[].audio.id`), ids are never reused
//! (`AudioTracks::set_directory` skips every number on disk) and nothing here
//! or in the engine removes a take. So a song's takes stay with it when other
//! songs open, close, are deleted or restored.
//!
//! Opening another song is one transaction ([`Songs::open_song`]) that this
//! module runs from start to end, with each step written to the journal
//! (`songs/index.json`'s `opening`, with its [`OpenPhase`]) before the next
//! begins:
//!
//! 1. prepare: the looper's revisions are read, then the open song is saved
//!    (the engine's save barrier), so nothing the player does after this can
//!    reach the looper unnoticed; the journal names the open ([`OpenPhase::Prepared`]);
//! 2. swap: `current-loop.json` moves to `songs/<from>.json` ([`OpenPhase::Swapped`]);
//! 3. load: the target's document goes to the looper with those revisions as
//!    its guard ([`OpenPhase::Loading`]); only the looper's own receipt for
//!    that document makes it [`OpenPhase::Loaded`];
//! 4. commit: the target is the open song, the journal is cleared and its
//!    now-duplicated `songs/<to>.json` removed. Before the load is received,
//!    every failure rolls back instead: the previous song's file goes back
//!    to `current-loop.json` and it stays open. After it, the open always
//!    commits (the looper holds the target's music, so its autosave is the
//!    target's).
//!
//! A journal left behind (a crash, or a rollback whose files could not be
//! written) is resolved by its phase: at the next start ([`Songs::open`]),
//! before the next song action and on a page reload ([`Songs::reconcile`]).
//! The phase is published ([`Published`]) so the page and the transport read
//! it instead of keeping their own.
//!
//! Nothing here deletes a song's only copy: Delete moves the file to
//! `songs/trash/`, where it stays restorable ("Recently deleted") until the
//! player removes it or [`KEEP_DELETED_MS`] pass; either way
//! [`Songs::let_go`] hands it to the Mac's Trash. Every other removal is of a
//! byte-identical duplicate. A list that is damaged is kept under
//! `songs/unreadable/` and rebuilt from the song files.
//! The storage thread is the other writer of `current-loop.json`; both take
//! [`crate::persistence::loop_file_lock`] around every look-then-move.
pub(crate) mod history;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

pub const DIR: &str = "songs";
pub const INDEX: &str = "index.json";
pub const TRASH: &str = "trash";
/// Where the loop persistence moves the open song's file when it is emptied.
pub const CLEARED: &str = "cleared";
/// Where a saved file that cannot be used is kept, for the person to find.
pub const UNREADABLE: &str = "unreadable";
const LOCK: &str = "index.lock";
const VERSION: u64 = 1;
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_NAME_CHARS: usize = 80;
/// How long a deleted song stays in Recently deleted.
pub const KEEP_DELETED_MS: u64 = 30 * 86_400_000;
const REBUILT: &str = "The list of your songs was damaged, so NOTE rebuilt it from your song files. Some names or dates may have changed. The old list is kept in the songs folder, under “unreadable”.";

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}
fn ms(time: std::io::Result<SystemTime>) -> Option<u64> {
    time.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64)
}
/// A song id is a plain file stem: letters, digits and '-'.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
/// A song's name as the player typed it: trimmed, inner whitespace collapsed,
/// at most [`MAX_NAME_CHARS`] characters. Empty means the default name.
pub fn clean_name(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let name: String = words
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// None: the default name ("Song" and the date of its first take, or of
    /// its making while it has none), which the page words.
    pub name: Option<String>,
    pub created: u64,
    /// The last change the list knows of (a file's own time is newer while
    /// the song is open; see [`Songs::list`]).
    pub modified: u64,
    pub first_take: Option<u64>,
}
impl Entry {
    fn value(&self) -> Value {
        json!({"id":self.id,"name":self.name,"created":self.created,"modified":self.modified,"firstTake":self.first_take})
    }
    fn read(value: &Value) -> Option<Self> {
        let id = value["id"].as_str().filter(|id| valid_id(id))?.to_owned();
        Some(Self {
            id,
            name: value["name"].as_str().and_then(clean_name),
            created: value["created"].as_u64()?,
            modified: value["modified"].as_u64().unwrap_or(0),
            first_take: value["firstTake"].as_u64(),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Trashed {
    pub entry: Entry,
    pub deleted: u64,
}
impl Trashed {
    /// As the list file and the Library read it.
    pub fn value(&self) -> Value {
        let mut v = self.entry.value();
        v["deleted"] = json!(self.deleted);
        v
    }
}
/// The steps of an open, as the journal names them. Each is written before
/// the step it names begins, so a journal found later says how far the open
/// got and which way it resolves (see [`Songs::open_song`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPhase {
    /// The open song was saved and the open is journaled; `current-loop.json`
    /// may or may not have moved yet. Resolves by rolling back.
    Prepared,
    /// The open song's file is in `songs/<from>.json`; the looper still holds
    /// the open song. Resolves by rolling back.
    Swapped,
    /// The target's document was sent to the looper. In this process the
    /// looper's answer settles it; after a crash the files do (see
    /// [`Songs::recover`]).
    Loading,
    /// The looper took the target's document: it holds the target's music,
    /// so the open commits however it ends.
    Loaded,
}
impl OpenPhase {
    fn word(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Swapped => "swapped",
            Self::Loading => "loading",
            Self::Loaded => "loaded",
        }
    }
    fn read(word: &str) -> Option<Self> {
        [Self::Prepared, Self::Swapped, Self::Loading, Self::Loaded]
            .into_iter()
            .find(|phase| phase.word() == word)
    }
}
#[derive(Clone, Debug, PartialEq)]
struct Opening {
    from: String,
    to: String,
    /// The song being left had no music (no current-loop.json to move), so
    /// a loop file found after a crash can only be the target's. Journals
    /// from before this field read as false.
    from_empty: bool,
    /// None: a journal written by an older NOTE, which had no phases (its
    /// interrupted open resolves as that NOTE resolved it).
    phase: Option<OpenPhase>,
}
#[derive(Clone, Debug, PartialEq)]
struct Index {
    current: String,
    songs: Vec<Entry>,
    trash: Vec<Trashed>,
    opening: Option<Opening>,
}
impl Index {
    fn value(&self) -> Value {
        json!({
            "version": VERSION,
            "current": self.current,
            "songs": self.songs.iter().map(Entry::value).collect::<Vec<_>>(),
            "trash": self.trash.iter().map(Trashed::value).collect::<Vec<_>>(),
            "opening": self.opening.as_ref().map(|o| {
                let mut v = json!({"from": o.from, "to": o.to, "fromEmpty": o.from_empty});
                if let Some(phase) = o.phase { v["phase"] = json!(phase.word()); }
                v
            }),
        })
    }
    fn read(value: &Value) -> Result<Self, String> {
        if value["version"].as_u64() != Some(VERSION) {
            return Err("The song list was written by a newer NOTE.".into());
        }
        let list = |key: &str| value[key].as_array().cloned().unwrap_or_default();
        let songs: Vec<Entry> = list("songs").iter().filter_map(Entry::read).collect();
        let trash = list("trash")
            .iter()
            .filter_map(|v| {
                Some(Trashed {
                    entry: Entry::read(v)?,
                    deleted: v["deleted"].as_u64().unwrap_or(0),
                })
            })
            .collect();
        let current = value["current"].as_str().unwrap_or_default().to_owned();
        if !songs.iter().any(|s| s.id == current) {
            return Err("The song list does not name its open song.".into());
        }
        let opening = value["opening"].as_object().and_then(|o| {
            let from = o
                .get("from")?
                .as_str()
                .filter(|id| valid_id(id))?
                .to_owned();
            let to = o.get("to")?.as_str().filter(|id| valid_id(id))?.to_owned();
            let from_empty = o.get("fromEmpty").and_then(Value::as_bool).unwrap_or(false);
            let phase = o.get("phase").and_then(Value::as_str).and_then(OpenPhase::read);
            Some(Opening {
                from,
                to,
                from_empty,
                phase,
            })
        });
        Ok(Self {
            current,
            songs,
            trash,
            opening,
        })
    }
}

/// One song as the Library lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub entry: Entry,
    pub current: bool,
    /// It has no saved music (no file).
    pub empty: bool,
}
impl Listed {
    pub fn value(&self) -> Value {
        let mut v = self.entry.value();
        v["current"] = json!(self.current);
        v["empty"] = json!(self.empty);
        v
    }
}

/// What the songs are doing, as the page and the transport read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// A song is opening, from `from` to `to`. `step` is None while the open
    /// song is still being saved (nothing is journaled yet), else the step
    /// the journal names. An open whose rollback could not be written stays
    /// here until it is resolved ([`Songs::reconcile`]).
    Opening {
        from: String,
        to: String,
        step: Option<OpenPhase>,
    },
}
impl Phase {
    /// The looper may be about to take another song's music: record, a
    /// loop load and an export wait. Once the target is loaded the looper
    /// is the target's, whatever is left to write.
    pub fn holds_the_looper(&self) -> bool {
        matches!(self, Self::Opening { step, .. } if *step != Some(OpenPhase::Loaded))
    }
}
/// The songs' phase, readable without the song list's lock (the list's file
/// work can take a moment; the transport asks on every record).
#[derive(Clone, Default)]
pub struct Published(Arc<Mutex<(Phase, Option<String>)>>);
impl Published {
    pub fn get(&self) -> Phase {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
    }
    /// Only a stable song can own a recording. During a swap the autosave
    /// and looper may temporarily be different songs.
    pub(crate) fn recording_song(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).1.clone()
    }
    fn set(&self, phase: Phase, current: &str) {
        let owner = match &phase {
            Phase::Idle => Some(current.to_owned()),
            Phase::Opening { step: Some(OpenPhase::Loaded), to, .. } => Some(to.clone()),
            Phase::Opening { .. } => None,
        };
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = (phase, owner);
    }
}

/// What may start while the songs or the looper are busy: one rule for the
/// song actions, export, the page's loop loads and the transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Open, New song, deleting the open song, an undone delete that reopens.
    Open,
    /// Reading a song's music for an export.
    Export,
    /// The page replacing the looper's music (an arrangement).
    LoadLoop,
    /// Record or Clear all on the looper.
    Record,
}
/// `passing`: the looper records, counts in or waits for a first note.
pub fn admit(act: Act, phase: &Phase, passing: bool) -> Result<(), &'static str> {
    let opening = !matches!(phase, Phase::Idle);
    match act {
        Act::Open if opening => Err("One moment: a song is still opening."),
        Act::Open if passing => Err("Stop recording first."),
        Act::Export if opening => Err("One moment: a song is still opening."),
        Act::Export if passing => Err("Stop recording before exporting."),
        Act::LoadLoop | Act::Record if phase.holds_the_looper() => {
            Err("One moment: a song is opening.")
        }
        _ => Ok(()),
    }
}

/// The looper's revisions when an open began, and its tempo then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guard {
    pub revision: u64,
    pub settings_revision: u64,
    pub tempo: f64,
}
/// The session as an open drives it.
pub trait Engine {
    /// The looper's revisions now, after every command it admitted so far.
    /// Refused while it records.
    fn capture(&mut self) -> Result<Guard, String>;
    /// Every admitted change is on disk.
    fn save(&mut self) -> Result<(), String>;
    /// Replace the looper's song with `document` (None: empty it) at `tempo`,
    /// only while its revisions are still `guard`'s. Ok only with the
    /// looper's own receipt for this document (its revision); Err: the looper
    /// did not take it (definitely: an answer that is late is waited for,
    /// not guessed).
    fn load(&mut self, document: Option<&Value>, tempo: f64, guard: Guard) -> Result<u64, String>;
}

pub struct Songs {
    /// The data directory (`current-loop.json`'s).
    dir: PathBuf,
    _lock: File,
    index: Index,
    /// Said once to the page: the list was rebuilt.
    notice: Option<String>,
    /// The song deleted last since NOTE started, while it can still be undone.
    deleted: Option<String>,
    next: u32,
    published: Published,
    /// Tests: which index writes fail (counted from the first).
    #[cfg(test)]
    faults: std::cell::RefCell<(usize, Vec<usize>)>,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("A song file has no folder.")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let staging = parent.join(format!(
        ".{}.{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("song"),
        std::process::id(),
        now_ms()
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&staging).map_err(|e| e.to_string())?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result.map_err(|e| e.to_string())
}
fn regular(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
            Err(format!("{} is not a regular file.", path.display()))
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
/// Move `from` to `to` (replacing it). Ok(false): there was nothing to move.
fn move_file(from: &Path, to: &Path) -> Result<bool, String> {
    if !regular(from)? {
        return Ok(false);
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::rename(from, to).map_err(|e| e.to_string())?;
    Ok(true)
}
/// The same song's music: equal documents apart from when each was saved.
fn same_song(a: &Path, b: &Path) -> bool {
    let read = |path: &Path| {
        let mut value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        value.as_object_mut()?.remove("savedAt");
        Some(value)
    };
    matches!((read(a), read(b)), (Some(a), Some(b)) if a == b)
}
/// A file that must not be lost but is no longer anyone's: kept under `cleared/`.
fn keep_aside(dir: &Path, file: &Path, what: &str) -> Result<(), String> {
    let to = dir
        .join(DIR)
        .join(CLEARED)
        .join(format!("{what}-{}.json", now_ms()));
    move_file(file, &to).map(|_| ())
}
fn read_json(path: &Path, limit: u64) -> Result<Option<Value>, String> {
    if !regular(path)? {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is too large.", path.display()));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| format!("{} could not be read: {e}", path.display()))
}
/// When a saved loop's music was first recorded, as well as the files tell:
/// its earliest audio take's file time, else the save's own time.
fn first_take_guess(dir: &Path, loop_file: &Path) -> Option<u64> {
    let saved = fs::metadata(loop_file).ok().and_then(|m| ms(m.modified()));
    let value = read_json(loop_file, crate::persistence::MAX_FILE_BYTES)
        .ok()
        .flatten();
    let takes = value
        .as_ref()
        .and_then(|v| v["layers"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|layer| layer["audio"]["id"].as_str())
        .filter(|id| note_core::loop_format::valid_audio_id(id))
        .filter_map(|id| {
            let m = fs::metadata(dir.join("audio").join(format!("{id}.wav"))).ok()?;
            ms(m.created()).or_else(|| ms(m.modified()))
        })
        .min();
    match (takes, saved) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The ids of the song files in `folder` (the list itself is not one).
fn song_ids(folder: &Path) -> Vec<String> {
    let mut ids: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|e| {
            let id = e.file_name().to_str()?.strip_suffix(".json")?.to_owned();
            (valid_id(&id) && id != "index").then_some(id)
        })
        .collect();
    ids.sort();
    ids
}

/// Every entry still readable in a damaged list, wherever the damage is: each
/// object that parses on its own and names a song.
fn salvage(text: &str) -> std::collections::BTreeMap<String, (Entry, Option<u64>)> {
    text.match_indices('{')
        .filter_map(|(at, _)| {
            let value = serde_json::Deserializer::from_str(&text[at..])
                .into_iter::<Value>()
                .next()?
                .ok()?;
            let entry = Entry::read(&value)?;
            Some((entry.id.clone(), (entry, value["deleted"].as_u64())))
        })
        .collect()
}
/// The open song a damaged list named, if that much of it is left.
fn salvaged_current(text: &str) -> Option<String> {
    let rest = text.split_once("\"current\"")?.1.trim_start().strip_prefix(':')?;
    let id = rest.trim_start().strip_prefix('"')?.split_once('"')?.0;
    valid_id(id).then(|| id.to_owned())
}
/// An entry for a song only its file tells of: no name (the page words one
/// from the date), made when its id says, else when its file does.
fn found(dir: &Path, id: &str, file: &Path) -> Entry {
    let modified = fs::metadata(file)
        .ok()
        .and_then(|m| ms(m.modified()))
        .unwrap_or_else(now_ms);
    let made = id
        .strip_prefix("song-")
        .and_then(|rest| u64::from_str_radix(rest.split('-').next()?, 16).ok())
        // A time that could be a date of this century.
        .filter(|at| (946_684_800_000..4_102_444_800_000).contains(at));
    let first = first_take_guess(dir, file);
    Entry {
        id: id.to_owned(),
        name: None,
        created: made.or(first).unwrap_or(modified),
        modified,
        first_take: first,
    }
}
/// The list again, from the song files and what `text` (the damaged list)
/// still says. Every file gets a row; the autosave is the open song.
fn rebuild(dir: &Path, text: &str) -> Index {
    let songs_dir = dir.join(DIR);
    let trash_dir = songs_dir.join(TRASH);
    let mut known = salvage(text);
    let files = song_ids(&songs_dir);
    let deleted: Vec<String> = song_ids(&trash_dir)
        .into_iter()
        .filter(|id| !files.contains(id))
        .collect();
    let loop_file = dir.join(crate::persistence::FILE_NAME);
    let has_loop = regular(&loop_file).unwrap_or(false);
    // The autosave is the song the list named, unless that song has a file of
    // its own saying otherwise; else the one whose history holds this music;
    // else a song of its own, so nothing is taken for another's.
    let may = |id: &str| {
        !deleted.iter().any(|d| d == id)
            && (!has_loop
                || !files.iter().any(|f| f == id)
                || same_song(&songs_dir.join(format!("{id}.json")), &loop_file))
    };
    let current = salvaged_current(text)
        .filter(|id| may(id))
        .or_else(|| {
            let bytes = has_loop.then(|| fs::read(&loop_file).ok()).flatten()?;
            history::song_with(dir, &bytes, may)
        })
        .unwrap_or_else(|| Songs::make_id(now_ms(), 0));
    let mut songs = vec![];
    let mut trash = vec![];
    for id in &files {
        let entry = known.remove(id).map(|(entry, _)| entry);
        songs.push(entry.unwrap_or_else(|| found(dir, id, &songs_dir.join(format!("{id}.json")))));
    }
    for id in &deleted {
        let (entry, at) = known.remove(id).unwrap_or_else(|| {
            (found(dir, id, &trash_dir.join(format!("{id}.json"))), None)
        });
        // An unknown day counts from now: nothing leaves early.
        trash.push(Trashed { entry, deleted: at.unwrap_or_else(now_ms) });
    }
    if !songs.iter().any(|s| s.id == current) {
        let entry = known.remove(&current).map(|(entry, _)| entry);
        songs.push(entry.unwrap_or_else(|| found(dir, &current, &loop_file)));
    }
    // Songs without music have no file: only the old list knows of them.
    for (_, (entry, at)) in known {
        match at {
            Some(deleted) => trash.push(Trashed { entry, deleted }),
            None => songs.push(entry),
        }
    }
    Index { current, songs, trash, opening: None }
}

/// How a journal in [`OpenPhase::Loading`] found at start-up resolves: the
/// files say whether the looper took the target before NOTE stopped.
enum Interrupted {
    Commit,
    RollBack,
    /// `current-loop.json` is neither song's saved music: it could be either
    /// (the previous song edited, or the target edited after it loaded), so
    /// it is kept under `songs/cleared/` and the previous song stays open.
    KeepAsideAndRollBack,
}

impl Songs {
    /// Open the song list in `dir` (the data directory), making it on first
    /// use: an existing autosave becomes the first song. Resolves an open a
    /// crash interrupted. Call before the loop persistence reads
    /// `current-loop.json`. One NOTE at a time (an exclusive lock).
    pub fn open(dir: &Path) -> Result<Self, String> {
        let songs = dir.join(DIR);
        fs::create_dir_all(&songs).map_err(|e| e.to_string())?;
        let lock_path = songs.join(LOCK);
        if fs::symlink_metadata(&lock_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("The song list lock is a symbolic link.".into());
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|e| format!("The song list is open in another NOTE: {e}"))?;
        let (index, notice) = Self::read_or_rebuild(dir)?;
        let mut store = Self {
            dir: dir.to_path_buf(),
            _lock: lock,
            index,
            notice,
            deleted: None,
            next: 1,
            published: Published::default(),
            #[cfg(test)]
            faults: Default::default(),
        };
        store.recover()?;
        store.write_index(&store.index)?;
        store.publish();
        Ok(store)
    }
    /// The list as it is on disk. One that is damaged, or missing beside
    /// songs, is rebuilt (the damaged one is copied aside first, so a stop
    /// before the new list lands changes nothing). One from a newer NOTE, or
    /// one that cannot be got at, is left alone and the songs wait.
    fn read_or_rebuild(dir: &Path) -> Result<(Index, Option<String>), String> {
        let songs = dir.join(DIR);
        let path = songs.join(INDEX);
        if !regular(&path)? {
            if !song_ids(&songs).is_empty() || !song_ids(&songs.join(TRASH)).is_empty() {
                return Ok((rebuild(dir, ""), Some(REBUILT.into())));
            }
            return Ok((Self::first_index(dir)?, None));
        }
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        let value: Option<Value> = (bytes.len() as u64 <= MAX_INDEX_BYTES)
            .then(|| serde_json::from_slice(&bytes).ok())
            .flatten();
        if let Some(value) = &value {
            match Index::read(value) {
                Ok(index) => return Ok((index, None)),
                Err(error) if value["version"].as_u64().is_some_and(|v| v > VERSION) => {
                    return Err(error)
                }
                Err(_) => {}
            }
        }
        let aside = songs.join(UNREADABLE).join(format!("index-{}.json", now_ms()));
        write_atomic(&aside, &bytes)?;
        Ok((rebuild(dir, &String::from_utf8_lossy(&bytes)), Some(REBUILT.into())))
    }
    /// First use: the one autosave (if any) is the first song.
    fn first_index(dir: &Path) -> Result<Index, String> {
        let loop_file = dir.join(crate::persistence::FILE_NAME);
        let now = now_ms();
        let entry = if regular(&loop_file)? {
            let modified = fs::metadata(&loop_file)
                .ok()
                .and_then(|m| ms(m.modified()))
                .unwrap_or(now);
            let first = first_take_guess(dir, &loop_file);
            Entry {
                id: Self::make_id(now, 0),
                name: None,
                created: first.unwrap_or(modified),
                modified,
                first_take: first,
            }
        } else {
            Entry {
                id: Self::make_id(now, 0),
                name: None,
                created: now,
                modified: now,
                first_take: None,
            }
        };
        Ok(Index {
            current: entry.id.clone(),
            songs: vec![entry],
            trash: vec![],
            opening: None,
        })
    }
    /// Something else to tell the person with the list, once.
    pub fn say(&mut self, words: String) {
        self.notice = Some(match self.notice.take() {
            Some(said) => format!("{said}\n{words}"),
            None => words,
        });
    }
    /// What happened to the list as it was read, told once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
    fn make_id(now: u64, n: u32) -> String {
        format!("song-{now:x}-{n:x}")
    }
    fn loop_file(&self) -> PathBuf {
        self.dir.join(crate::persistence::FILE_NAME)
    }
    fn song_file(&self, id: &str) -> PathBuf {
        self.dir.join(DIR).join(format!("{id}.json"))
    }
    fn trash_file(&self, id: &str) -> PathBuf {
        self.dir.join(DIR).join(TRASH).join(format!("{id}.json"))
    }
    fn known(&self, id: &str) -> bool {
        self.index.songs.iter().any(|s| s.id == id)
    }
    /// Tests: the next index writes numbered in `which` (1: the next) fail.
    #[cfg(test)]
    fn fail_index_writes(&self, which: &[usize]) {
        let mut faults = self.faults.borrow_mut();
        let done = faults.0;
        faults.1 = which.iter().map(|n| done + n).collect();
    }
    fn write_index(&self, index: &Index) -> Result<(), String> {
        #[cfg(test)]
        {
            let mut faults = self.faults.borrow_mut();
            faults.0 += 1;
            if faults.1.contains(&faults.0) {
                return Err("The song list could not be written (a test fault).".into());
            }
        }
        let bytes = serde_json::to_vec_pretty(&index.value()).map_err(|e| e.to_string())?;
        write_atomic(&self.dir.join(DIR).join(INDEX), &bytes)
    }
    /// The one way the list changes: `next` is written first and becomes the
    /// list only once it is on disk (a failed write changes nothing).
    fn store(&mut self, next: Index) -> Result<(), String> {
        self.write_index(&next)?;
        self.index = next;
        self.publish();
        Ok(())
    }
    fn change(&mut self, edit: impl FnOnce(&mut Index) -> Result<(), String>) -> Result<(), String> {
        let mut next = self.index.clone();
        edit(&mut next)?;
        self.store(next)
    }
    fn publish(&self) {
        self.published.set(self.phase(), self.current());
    }
    /// What the songs are doing (the journal's open, if any).
    pub fn phase(&self) -> Phase {
        match &self.index.opening {
            None => Phase::Idle,
            Some(o) => Phase::Opening {
                from: o.from.clone(),
                to: o.to.clone(),
                step: o.phase,
            },
        }
    }
    /// The phase as the page and the transport read it, without this list.
    pub fn published(&self) -> Published {
        self.published.clone()
    }
    /// Resolve an open a crash interrupted, by the step its journal names,
    /// and drop a duplicate a finished open left. Keeps every song's only copy.
    fn recover(&mut self) -> Result<(), String> {
        if let Some(opening) = self.index.opening.clone() {
            let target = self.known(&opening.to);
            match opening.phase {
                None => self.recover_legacy(opening)?,
                Some(OpenPhase::Loaded) if target => self.commit()?,
                Some(OpenPhase::Loading) if target => match self.interrupted(&opening)? {
                    Interrupted::Commit => self.commit()?,
                    Interrupted::RollBack => self.roll_back()?,
                    Interrupted::KeepAsideAndRollBack => {
                        {
                            let _files = crate::persistence::loop_file_lock();
                            keep_aside(&self.dir, &self.loop_file(), "interrupted")?;
                        }
                        self.roll_back()?
                    }
                },
                _ => self.roll_back()?,
            }
        }
        // The open song lives in current-loop.json; an older songs/<current>.json
        // (a finished open's duplicate) is set aside, never trusted.
        let stale = self.song_file(&self.index.current);
        if regular(&stale)? {
            if regular(&self.loop_file())? && !same_song(&stale, &self.loop_file()) {
                keep_aside(&self.dir, &stale, "superseded")?;
            } else if !regular(&self.loop_file())? {
                // The open song's music is only there: put it back where it opens.
                move_file(&stale, &self.loop_file())?;
            } else {
                fs::remove_file(&stale).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    /// A crash while the target's document was with the looper: whose music
    /// is in `current-loop.json` says whether it loaded (and was saved).
    fn interrupted(&self, opening: &Opening) -> Result<Interrupted, String> {
        let (loop_file, from_file, to_file) = (
            self.loop_file(),
            self.song_file(&opening.from),
            self.song_file(&opening.to),
        );
        Ok(if !regular(&loop_file)? {
            // Nothing saved since the swap: the previous song's file goes back.
            Interrupted::RollBack
        } else if regular(&to_file)? && same_song(&loop_file, &to_file) {
            Interrupted::Commit
        } else if regular(&from_file)? && same_song(&loop_file, &from_file) {
            Interrupted::RollBack
        } else {
            Interrupted::KeepAsideAndRollBack
        })
    }
    /// A journal from a NOTE without phases: resolved exactly as it did.
    fn recover_legacy(&mut self, opening: Opening) -> Result<(), String> {
        let Opening {
            from,
            to,
            from_empty,
            ..
        } = opening;
        let (loop_file, from_file, to_file) =
            (self.loop_file(), self.song_file(&from), self.song_file(&to));
        let mut next = self.index.clone();
        // A loop file with no songs/<from>.json is the previous song's,
        // never moved; unless that song was empty, when it can only be
        // the target's, loaded and saved before the crash.
        if regular(&loop_file)? && !regular(&from_file)? && !from_empty || !self.known(&to) {
            // The previous song never left current-loop.json: it stays open.
            if self.known(&from) {
                next.current = from;
            }
        } else {
            // The previous song is safe in songs/<from>.json: open the target.
            if regular(&to_file)? {
                if regular(&loop_file)? && !same_song(&loop_file, &to_file) {
                    keep_aside(&self.dir, &loop_file, "interrupted")?;
                }
                let bytes = fs::read(&to_file).map_err(|e| e.to_string())?;
                write_atomic(&loop_file, &bytes)?;
            } else if regular(&loop_file)? {
                // An empty target: whatever is there is no song's.
                keep_aside(&self.dir, &loop_file, "interrupted")?;
            }
            next.current = to;
        }
        next.opening = None;
        self.store(next)
    }
    /// Resolve an open left in the journal while no open runs (its rollback
    /// could not be written): one the looper took commits, any other rolls
    /// back. Runs before every song action and on a page reload.
    pub fn reconcile(&mut self) -> Result<(), String> {
        let Some(opening) = &self.index.opening else {
            return Ok(());
        };
        let result = if opening.phase == Some(OpenPhase::Loaded) {
            self.commit()
        } else {
            self.roll_back()
        };
        self.publish();
        result.map_err(|e| format!("The last song open could not be finished: {e}"))
    }
    pub fn current(&self) -> &str {
        &self.index.current
    }
    /// Whether an open is in progress or unresolved (its journal is set).
    pub fn opening(&self) -> bool {
        self.index.opening.is_some()
    }
    /// A song's saved music, read without opening it (None: it is empty),
    /// for an export. The open song's music is the session's (it may be
    /// newer than its file): ask the session for that one.
    pub fn read_song(&self, id: &str) -> Result<Option<Value>, String> {
        if self.opening() {
            return Err("A song is still opening. Try again in a moment.".into());
        }
        if id == self.index.current {
            return Err("That song is open: its music is the session's.".into());
        }
        if !self.known(id) {
            return Err("That song is not in the list.".into());
        }
        read_json(&self.song_file(id), crate::persistence::MAX_FILE_BYTES)
    }
    /// The open song as it is saved, for a song file (`note_file`): every
    /// change the session admitted is saved first (the engine's save
    /// barrier), then `current-loop.json` is read as it now is (None: the
    /// song is empty). Not while an open runs.
    pub fn save_open_song(&mut self, engine: &mut dyn Engine) -> Result<Option<Value>, String> {
        self.reconcile()?;
        if self.opening() {
            return Err("A song is still opening. Try again in a moment.".into());
        }
        engine.save()?;
        let _files = crate::persistence::loop_file_lock();
        read_json(&self.loop_file(), crate::persistence::MAX_FILE_BYTES)
    }
    /// The open song first, then the others, most recently changed first.
    pub fn list(&self) -> Vec<Listed> {
        let file_time = |path: &Path| {
            fs::metadata(path)
                .ok()
                .filter(|m| m.is_file())
                .and_then(|m| ms(m.modified()))
        };
        let mut list: Vec<Listed> = self
            .index
            .songs
            .iter()
            .map(|entry| {
                let current = entry.id == self.index.current;
                let file = if current {
                    self.loop_file()
                } else {
                    self.song_file(&entry.id)
                };
                let time = file_time(&file);
                let mut entry = entry.clone();
                entry.modified = entry.modified.max(time.unwrap_or(0));
                Listed {
                    entry,
                    current,
                    empty: time.is_none(),
                }
            })
            .collect();
        list.sort_by(|a, b| {
            b.current
                .cmp(&a.current)
                .then(b.entry.modified.cmp(&a.entry.modified))
                .then(b.entry.created.cmp(&a.entry.created))
        });
        list
    }
    /// Recently deleted, the latest first.
    pub fn trashed(&self) -> Vec<&Trashed> {
        let mut trash: Vec<&Trashed> = self.index.trash.iter().collect();
        trash.sort_by_key(|t| std::cmp::Reverse(t.deleted));
        trash
    }
    /// The deleted song the Library's Undo brings back. It stands until the
    /// next deletion or until NOTE quits.
    pub fn undoable(&self) -> Option<&str> {
        self.deleted.as_deref()
    }
    /// Deleted song `id` leaves Recently deleted: `trash` takes its file (and
    /// its version history) to the Mac's Trash and the list forgets it. When
    /// `trash` fails on the file, it and its entry stay.
    pub fn let_go(
        &mut self,
        id: &str,
        mut trash: impl FnMut(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.index.trash.iter().any(|t| t.entry.id == id) {
            return Err("That song is not in Recently deleted.".into());
        }
        self.deleted.take_if(|deleted| deleted == id);
        let file = self.trash_file(id);
        if regular(&file)? {
            trash(&file)?;
        }
        let history = history::folder(&self.dir, id);
        if history.is_some_and(|folder| trash(&folder).is_err()) {
            note_native_audio::report!("NOTE songs: a removed song's version history stays in songs/history.");
        }
        self.change(|next| {
            next.trash.retain(|t| t.entry.id != id);
            Ok(())
        })
    }
    /// Let go of every song deleted [`KEEP_DELETED_MS`] before `now`. One
    /// that cannot go stays listed and is tried again.
    pub fn expire(&mut self, now: u64, mut trash: impl FnMut(&Path) -> Result<(), String>) {
        let due: Vec<String> = self
            .index
            .trash
            .iter()
            .filter(|t| now.saturating_sub(t.deleted) >= KEEP_DELETED_MS)
            .map(|t| t.entry.id.clone())
            .collect();
        for id in due {
            if let Err(error) = self.let_go(&id, &mut trash) {
                note_native_audio::report!("NOTE songs: a deleted song stays in songs/trash: {error}");
            }
        }
    }
    /// An id no song, kept or deleted, has.
    fn fresh_id(&mut self, now: u64) -> String {
        loop {
            let id = Self::make_id(now, self.next);
            self.next = self.next.wrapping_add(1);
            if !self
                .index
                .songs
                .iter()
                .chain(self.index.trash.iter().map(|t| &t.entry))
                .any(|s| s.id == id)
            {
                return id;
            }
        }
    }
    /// Make a new empty song (not yet open) and return its id.
    pub fn create(&mut self) -> Result<String, String> {
        self.create_empty(None)
    }
    fn create_empty(&mut self, name: Option<String>) -> Result<String, String> {
        let now = now_ms();
        let id = self.fresh_id(now);
        let entry = Entry {
            id: id.clone(),
            name,
            created: now,
            modified: now,
            first_take: None,
        };
        self.change(|next| {
            next.songs.push(entry);
            Ok(())
        })?;
        Ok(id)
    }
    /// Keep `document` (a stored song an import made, `note_file`) as a
    /// new song called `name`, not opened: its id. Its file is written
    /// first, then the list names it, so a stop between the two leaves an
    /// unlisted file, never a listed song without its music.
    pub fn adopt(&mut self, document: &Value, name: Option<&str>) -> Result<String, String> {
        self.reconcile()?;
        let tracks = note_core::config::TRACK_COUNT;
        if !note_core::loop_format::SongRacks::valid_for_import(&document["racks"], tracks) {
            return Err("That song contains invalid effects or volume automation.".into());
        }
        if note_core::loop_format::sanitize_audio(document, tracks).is_none() {
            return Err("That song can't be opened: its music is invalid or from a newer NOTE.".into());
        }
        let bytes = serde_json::to_vec(document).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > crate::persistence::MAX_FILE_BYTES {
            return Err("That song is too big to keep.".into());
        }
        let now = now_ms();
        let id = self.fresh_id(now);
        let file = self.song_file(&id);
        if regular(&file)? {
            return Err("A song file is already there; nothing was replaced.".into());
        }
        write_atomic(&file, &bytes)?;
        let entry = Entry {
            id: id.clone(),
            name: name.and_then(clean_name),
            created: now,
            modified: now,
            first_take: None,
        };
        if let Err(error) = self.change(|next| {
            next.songs.push(entry);
            Ok(())
        }) {
            let _ = fs::remove_file(&file);
            return Err(error);
        }
        Ok(id)
    }
    fn copy_name(&self, id: &str, display_name: &str, tag: &str) -> Result<String, String> {
        let source = self.index.songs.iter().find(|entry| entry.id == id)
            .ok_or("That song is not in the list.")?;
        let base = source.name.clone().or_else(|| clean_name(display_name))
            .unwrap_or_else(|| "Song".to_owned());
        let names: std::collections::HashSet<_> = self.index.songs.iter()
            .filter_map(|entry| entry.name.as_deref()).collect();
        let mut n = 1;
        loop {
            let suffix = if n == 1 { format!(" {tag}") } else { format!(" {tag} {n}") };
            let stem: String = base.chars().take(MAX_NAME_CHARS - suffix.len()).collect();
            let candidate = format!("{}{suffix}", stem.trim_end());
            if !names.contains(candidate.as_str()) {
                return Ok(candidate);
            }
            n += 1;
        }
    }
    /// A copy has its own document and Library entry. The shared audio
    /// files are immutable, so each song can independently trim, move,
    /// replace or remove its clips without duplicating the underlying WAVs.
    /// Never load the copy or change the open song's transport or undo.
    pub fn duplicate(
        &mut self,
        id: &str,
        display_name: &str,
        engine: &mut dyn Engine,
    ) -> Result<String, String> {
        self.reconcile()?;
        let name = self.copy_name(id, display_name, "copy")?;
        let document = if id == self.current() {
            // Save only after prior edits and closing audio takes have landed.
            engine.capture()?;
            self.save_open_song(engine)?
        } else {
            self.read_song(id)?
        };
        match document {
            Some(song) => self.adopt(&song, Some(&name)),
            None => self.create_empty(Some(name)),
        }
    }

    /// New song: a fresh empty song opens and the open one is kept. A refused
    /// open takes the new row back (it has no file, so no music). Ok: its id
    /// and the looper's revision once it holds it.
    pub fn new_song(&mut self, engine: &mut dyn Engine) -> Result<(String, u64), String> {
        self.reconcile()?;
        let id = self.create()?;
        let revision = match self.open_song(&id, engine) {
            Ok(revision) => revision,
            Err(error) => {
                if self.index.current != id && !self.opening() && !regular(&self.song_file(&id))? {
                    let _ = self.change(|next| {
                        next.songs.retain(|s| s.id != id);
                        Ok(())
                    });
                }
                return Err(error);
            }
        };
        Ok((id, revision))
    }
    /// Open song `id`: the whole transaction (see the module notes). Ok: it
    /// is the open song, and the looper's revision once it held it (the
    /// page's view waits for it). Err before the looper took it: the song
    /// you were in is still open, its file back in place.
    pub fn open_song(&mut self, id: &str, engine: &mut dyn Engine) -> Result<u64, String> {
        self.reconcile()?;
        if id == self.index.current {
            return Err("That song is already open.".into());
        }
        if !self.known(id) {
            return Err("That song is not in the list.".into());
        }
        let document = read_json(&self.song_file(id), crate::persistence::MAX_FILE_BYTES)?;
        let from = self.index.current.clone();
        self.published.set(Phase::Opening {
            from: from.clone(),
            to: id.to_owned(),
            step: None,
        }, &from);
        let result = self.transact(&from, id, document, engine);
        self.publish();
        result
    }
    fn transact(
        &mut self,
        from: &str,
        to: &str,
        document: Option<Value>,
        engine: &mut dyn Engine,
    ) -> Result<u64, String> {
        // Prepare. The revisions come first, the save second: whatever the
        // player changes after them makes the looper refuse the load below.
        // Nothing is journaled or moved yet, so a failure needs no undoing.
        let guard = engine.capture()?;
        engine.save()?;
        let from_empty = {
            let _files = crate::persistence::loop_file_lock();
            !regular(&self.loop_file())?
        };
        self.change(|next| {
            next.opening = Some(Opening {
                from: from.to_owned(),
                to: to.to_owned(),
                from_empty,
                phase: Some(OpenPhase::Prepared),
            });
            Ok(())
        })?;
        // Swap.
        if let Err(error) = self.swap(from) {
            return Err(self.roll_back_after(error));
        }
        // Load.
        if let Err(error) = self.step(OpenPhase::Loading) {
            return Err(self.roll_back_after(error));
        }
        let tempo = document
            .as_ref()
            .and_then(|d| d["bpm"].as_f64())
            .filter(|n| n.is_finite())
            .unwrap_or(guard.tempo);
        let revision = match engine.load(document.as_ref(), tempo, guard) {
            Ok(revision) => revision,
            Err(error) => return Err(self.roll_back_after(error)),
        };
        // Loaded: the looper holds the target's music, so its autosave is the
        // target's from now on and the open commits whatever fails next. If
        // the journal cannot say so, the list does (the looper's truth) and
        // the commit writes it whole.
        if self.step(OpenPhase::Loaded).is_err() {
            if let Some(opening) = self.index.opening.as_mut() {
                opening.phase = Some(OpenPhase::Loaded);
            }
            self.publish();
        }
        // The target's first save; an error is the storage's to report and
        // retry (until it lands, the target's own file stays as its copy).
        let _ = engine.save();
        self.commit()
            .map_err(|e| format!("The song is open, but the song list could not be saved yet: {e}"))?;
        Ok(revision)
    }
    fn step(&mut self, phase: OpenPhase) -> Result<(), String> {
        self.change(|next| {
            next.opening
                .as_mut()
                .ok_or("No song is opening.")?
                .phase = Some(phase);
            Ok(())
        })
    }
    /// The open song's file moves to `songs/<from>.json`.
    fn swap(&mut self, from: &str) -> Result<(), String> {
        let modified = {
            let _files = crate::persistence::loop_file_lock();
            let loop_file = self.loop_file();
            let modified = fs::metadata(&loop_file).ok().and_then(|m| ms(m.modified()));
            move_file(&loop_file, &self.song_file(from))?;
            modified
        };
        self.change(|next| {
            if let Some(modified) = modified {
                let entry = next
                    .songs
                    .iter_mut()
                    .find(|s| s.id == from)
                    .ok_or("That song is not in the list.")?;
                entry.modified = entry.modified.max(modified);
            }
            next.opening
                .as_mut()
                .ok_or("No song is opening.")?
                .phase = Some(OpenPhase::Swapped);
            Ok(())
        })
    }
    /// The open before the looper took the target: the previous song's file
    /// goes back to `current-loop.json` and it stays open.
    fn roll_back(&mut self) -> Result<(), String> {
        let Some(opening) = self.index.opening.clone() else {
            return Ok(());
        };
        {
            let _files = crate::persistence::loop_file_lock();
            let (loop_file, from_file) = (self.loop_file(), self.song_file(&opening.from));
            if regular(&loop_file)? {
                // A save landed after the move: it is the newest of that song
                // (an identical copy is only a duplicate).
                if regular(&from_file)? {
                    if same_song(&from_file, &loop_file) {
                        fs::remove_file(&from_file).map_err(|e| e.to_string())?;
                    } else {
                        keep_aside(&self.dir, &from_file, "aborted")?;
                    }
                }
            } else {
                move_file(&from_file, &loop_file)?;
            }
        }
        let known = self.known(&opening.from);
        self.change(|next| {
            if known {
                next.current = opening.from;
            }
            next.opening = None;
            Ok(())
        })
    }
    fn roll_back_after(&mut self, error: String) -> String {
        match self.roll_back() {
            Ok(()) => error,
            Err(undo) => format!(
                "{error} The song you were in could not be put back yet ({undo}); NOTE tries again before your next song action."
            ),
        }
    }
    /// The target is the open song. Its own file is now a duplicate of
    /// current-loop.json (removed) or an older copy (kept aside); while its
    /// first save has not landed it is the target's copy on disk and stays
    /// (the next start puts it back or sets it aside).
    fn commit(&mut self) -> Result<(), String> {
        let Some(opening) = self.index.opening.clone() else {
            return Ok(());
        };
        self.change(|next| {
            next.current = opening.to.clone();
            next.opening = None;
            Ok(())
        })?;
        let _files = crate::persistence::loop_file_lock();
        let (own, loop_file) = (self.song_file(&opening.to), self.loop_file());
        if regular(&own).unwrap_or(false) && regular(&loop_file).unwrap_or(false) {
            let _ = if same_song(&own, &loop_file) {
                fs::remove_file(&own).map_err(|e| e.to_string())
            } else {
                keep_aside(&self.dir, &own, "opened")
            };
        }
        Ok(())
    }
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = clean_name(name);
        self.change(|next| {
            next.songs
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("That song is not in the list.")?
                .name = name;
            Ok(())
        })
    }
    /// The open song changed (its first take, or Clear all): its time is now.
    pub fn touch(&mut self, first_take: bool) -> Result<(), String> {
        let now = now_ms();
        self.change(|next| {
            let current = next.current.clone();
            let entry = next
                .songs
                .iter_mut()
                .find(|s| s.id == current)
                .ok_or("That song is not in the list.")?;
            entry.modified = now;
            if first_take && entry.first_take.is_none() {
                entry.first_take = Some(now);
            }
            Ok(())
        })
    }
    /// Delete a song, recoverably. The open song first gives way to the most
    /// recently changed other (a new empty song when it is the only one):
    /// then the looper's revision once it holds that one.
    pub fn delete_song(&mut self, id: &str, engine: &mut dyn Engine) -> Result<Option<u64>, String> {
        self.reconcile()?;
        let mut revision = None;
        if id == self.index.current {
            revision = Some(match self.list().into_iter().find(|l| !l.current) {
                Some(other) => self.open_song(&other.entry.id, engine)?,
                None => self.new_song(engine)?.1,
            });
        }
        self.delete(id)?;
        Ok(revision)
    }
    /// Move a song (not the open one) to the trash, recoverably.
    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        if id == self.index.current
            || self
                .index
                .opening
                .as_ref()
                .is_some_and(|o| o.to == id || o.from == id)
        {
            return Err("Open another song before deleting this one.".into());
        }
        if !self.known(id) {
            return Err("That song is not in the list.".into());
        }
        move_file(&self.song_file(id), &self.trash_file(id))?;
        let deleted = now_ms();
        let result = self.change(|next| {
            let at = next
                .songs
                .iter()
                .position(|s| s.id == id)
                .ok_or("That song is not in the list.")?;
            let entry = next.songs.remove(at);
            next.trash.retain(|t| t.entry.id != id);
            next.trash.push(Trashed { entry, deleted });
            Ok(())
        });
        if result.is_err() {
            // Keep the list and the files in step.
            let _ = move_file(&self.trash_file(id), &self.song_file(id));
        } else {
            self.deleted = Some(id.to_owned());
        }
        result
    }
    /// Bring a deleted song back into the list.
    pub fn restore(&mut self, id: &str) -> Result<(), String> {
        if !self.index.trash.iter().any(|t| t.entry.id == id) {
            return Err("That song is not in the trash.".into());
        }
        // A file already at the song's name (left by hand, or by an older
        // build) is not the trashed song: it is kept aside, never replaced.
        let leftover = self.song_file(id);
        if regular(&self.trash_file(id))? && regular(&leftover)? {
            let mut aside = leftover.with_extension("json.leftover");
            let mut n = 1;
            while aside.exists() {
                n += 1;
                aside = leftover.with_extension(format!("json.leftover-{n}"));
            }
            fs::rename(&leftover, &aside).map_err(|e| e.to_string())?;
        }
        move_file(&self.trash_file(id), &self.song_file(id))?;
        let result = self.change(|next| {
            let at = next
                .trash
                .iter()
                .position(|t| t.entry.id == id)
                .ok_or("That song is not in the trash.")?;
            let trashed = next.trash.remove(at);
            next.songs.push(trashed.entry);
            Ok(())
        });
        if result.is_err() {
            let _ = move_file(&self.song_file(id), &self.trash_file(id));
        } else {
            self.deleted.take_if(|deleted| deleted == id);
        }
        result
    }
    /// Undo a delete: the song comes back, and opens again when it was the
    /// open song. Repeatable: a song already back only opens.
    pub fn restore_song(
        &mut self,
        id: &str,
        open: bool,
        engine: &mut dyn Engine,
    ) -> Result<Option<u64>, String> {
        self.reconcile()?;
        if !self.known(id) {
            self.restore(id)?;
        }
        if open && id != self.index.current {
            return self.open_song(id, engine).map(Some);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
