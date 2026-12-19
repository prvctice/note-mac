//! The desktop instrument library: a folder of instruments the running app
//! loads, watches and plays live (capture plan, decision 7). The folder is
//! the seam: the capture fitter and the MCP server write instruments into
//! it, and the app picks them up.
//!
//! ```text
//! <root>/instruments/<id>/definition.json      note.instrument/1
//!                        /samples/*.wav         file zones (any rate, mono or stereo)
//!                        /capture.json          optional capture report
//!                        /attitude.json         optional note.character/1 (replaces the field)
//!                        /environment.json      optional note.character/1
//!                        /<impulses>.wav        impulse files the chain names by path
//! <root>/characters/<id>.json                   standalone note.character/1 documents
//! ```
//!
//! `<root>` is the app's data folder (`~/Library/Application Support/NOTE`)
//! unless `NOTE_LIBRARY_DIR` names another; tests always pass their own
//! ([`Paths::at`]).
//!
//! Threads: a watcher thread (`note-library`) polls the folder, waits until
//! an instrument's files stop changing (debounce; half-written files are
//! retried quietly for a while), loads it off the audio and control
//! threads ([`load_instrument`]: validation, WAV decoding, resampling to
//! the engine rate, impulse files) and sends the result to the control
//! thread. The control thread's [`Library::pump`] installs it through the
//! host's live swap ([`crate::control::Host::put_library`]), removes
//! deleted instruments, and keeps the shared [`Catalog`] the frontend
//! reads. Nothing here ever fails the music session: every problem is an
//! entry's error.
mod load;
pub use load::{
    family_name, fnv1a, info, load_bundled, load_character, load_definition, load_instrument, mib,
    plain_path,
    Budget, CharacterInfo, Failure, FileIdentity, Info, Issue, Prepared, PreparedImpulses,
    PreparedZone, ATTITUDE, CAPTURE, DEFINITION, ENVIRONMENT, MAX_JSON_BYTES, MAX_WAV_BYTES,
};

use crate::control::{Host, LibraryOutcome, PutError};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Names another library root (tests, QA and power users).
pub const ENV_DIR: &str = "NOTE_LIBRARY_DIR";

/// Where the library lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
    pub instruments: PathBuf,
    pub characters: PathBuf,
}
impl Paths {
    /// The library under `root` (`root/instruments`, `root/characters`).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            instruments: root.join("instruments"),
            characters: root.join("characters"),
            root,
        }
    }
    /// `NOTE_LIBRARY_DIR` when set, else the app's data folder.
    pub fn resolve(data_dir: &Path) -> Self {
        match std::env::var_os(ENV_DIR) {
            Some(dir) if !dir.is_empty() => Self::at(PathBuf::from(dir)),
            _ => Self::at(data_dir),
        }
    }
}

/// Watcher timing. The defaults suit a person or a tool writing files;
/// tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// How often the folder is read.
    pub poll: Duration,
    /// How long an instrument's files must stay unchanged before it loads.
    pub settle: Duration,
    /// How long a truncated file (a writer still at work) is retried
    /// quietly before it is reported.
    pub grace: Duration,
}
impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(200),
            settle: Duration::from_millis(350),
            grace: Duration::from_secs(4),
        }
    }
}

/// An entry's state, as the frontend shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// On disk; being read or installed. Not playable yet.
    Loading,
    /// Playable: the current version is bound.
    Ready,
    /// Something is wrong (see `errors`). `playing` says whether an earlier
    /// version still plays.
    Error,
}
impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Ready => "ready",
            Self::Error => "error",
        }
    }
}

/// One library instrument, as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub family: String,
    pub status: Status,
    /// A version of it plays now (a ready one, or the previous good version
    /// while a new one failed or installs).
    pub playing: bool,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// The installed generation (the live swap's version number).
    pub generation: Option<u64>,
    pub zones: usize,
    /// Recording memory at the engine rate.
    pub bytes: usize,
    /// How long the last load took (reading, decoding, resampling).
    pub load_seconds: Option<f64>,
    /// A suite instrument that ships with the app (read-only: no folder,
    /// never removed, its id reserved in the user's folder).
    pub bundled: bool,
    /// Its player controls (the pad and three knobs), with their labels,
    /// pole words, readouts and resting position; empty for a capture.
    pub controls: Vec<crate::control::player_controls::PlayerControl>,
    /// Who made it: `recording` (the app's maker), `builder` (note-mcp) or
    /// `import` (anything else, and every definition without `origin`).
    pub origin: &'static str,
    /// Loaded in the engine now (something uses it): its plan bound and its
    /// recordings held. A ready one that is not loaded is parked: checked,
    /// holding nothing, it loads when a track or the player uses it.
    pub loaded: bool,
}
impl Entry {
    fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            words: Vec::new(),
            family: String::new(),
            status: Status::Loading,
            playing: false,
            errors: Vec::new(),
            warnings: Vec::new(),
            generation: None,
            zones: 0,
            bytes: 0,
            load_seconds: None,
            bundled: false,
            controls: Vec::new(),
            origin: "import",
            loaded: false,
        }
    }
    fn describe(&mut self, info: &Info) {
        self.name = info.name.clone();
        self.description = info.description.clone();
        self.words = info.words.clone();
        self.family = info.family.into();
        self.controls = info.controls.clone();
        self.origin = info.origin;
    }
}
/// One standalone character, as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterEntry {
    pub id: String,
    pub field: String,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub errors: Vec<Issue>,
}

/// The library as the frontend sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Bumps on every change (the frontend's change events).
    pub revision: u64,
    pub root: PathBuf,
    pub instruments: Vec<Entry>,
    pub characters: Vec<CharacterEntry>,
    /// Recording memory of every installed instrument.
    pub bytes: usize,
    pub budget: Option<Budget>,
    /// The latest "it is gone, so its tracks play the Piano" (an
    /// instrument deleted or removed in Finder, an undo that named one, a
    /// song restored at launch): said once by the main window. `serial`
    /// moves with each new one.
    pub notice: Option<Notice>,
}
/// A plain sentence the main window says once (a toast).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub serial: u64,
    pub text: String,
}
impl State {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.instruments.iter().find(|e| e.id == id)
    }
}

/// The shared listing (ordinary threads only; clones share it).
#[derive(Clone, Debug, Default)]
pub struct Catalog(Arc<Mutex<State>>);
impl Catalog {
    pub fn snapshot(&self) -> State {
        self.lock().clone()
    }
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Change the state; the revision moves only when something changed.
    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        let before = state.clone();
        change(&mut state);
        // The suite first, in its own order; then the player's, by id.
        state.instruments.sort_by_cached_key(|e| {
            (
                note_instrument::suite_position(&e.id).unwrap_or(usize::MAX),
                e.id.clone(),
            )
        });
        state.bytes = state.instruments.iter().map(|e| e.bytes).sum();
        if *state != before {
            state.revision = before.revision + 1;
        }
    }
    fn entry(&self, id: &str, change: impl FnOnce(&mut Entry)) {
        self.update(|state| {
            let index = match state.instruments.iter().position(|e| e.id == id) {
                Some(index) => index,
                None => {
                    state.instruments.push(Entry::new(id));
                    state.instruments.len() - 1
                }
            };
            change(&mut state.instruments[index]);
        });
    }
}

/// What the watcher found.
#[derive(Debug)]
enum Update {
    /// An instrument folder appeared or changed and is being read.
    Loading { id: String },
    /// Loaded: install it.
    Put(Box<Prepared>),
    /// It did not load (the previous version, if any, keeps playing).
    Failed { id: String, failure: Failure },
    /// Its folder is gone.
    Removed(String),
    /// The standalone characters changed: the listing, and the documents
    /// that read (for the sound fields' character list).
    Characters(Vec<CharacterEntry>, Vec<serde_json::Value>),
    /// The saved chains' folder (`<root>/chains`) changed: the session
    /// reads it again, so a chain written by the assistant (note-mcp
    /// `put_chain`) or another copy reaches the Mixer's list (E2).
    Chains,
}

struct Shared {
    stop: AtomicBool,
    /// The engine rate recordings convert to (0: no engine yet).
    rate: AtomicU32,
    /// Bumped to make the watcher load everything again (a new host).
    epoch: AtomicU64,
    /// Ids to load again even though their files did not change.
    reload: Mutex<BTreeSet<String>>,
    /// Recording memory per installed instrument (for the library budget).
    bytes: Mutex<BTreeMap<String, usize>>,
    /// The instruments the host uses now: the watcher reads these in full
    /// (recordings, impulse files) and every other one for its listing
    /// only ([`load_definition`]), so the library's size costs nothing
    /// until an instrument is used.
    used: Mutex<BTreeSet<String>>,
}

/// The library owner: the watcher thread and the control-thread pump.
pub struct Library {
    paths: Paths,
    catalog: Catalog,
    shared: Arc<Shared>,
    updates: Receiver<Update>,
    thread: Option<JoinHandle<()>>,
    /// Puts waiting for their binding: id -> generation.
    awaiting: BTreeMap<String, u64>,
    /// Ids refused because every custom slot is taken (retried when one
    /// frees).
    full: BTreeSet<String>,
    /// Folders gone whose removal the host could not publish yet (a full
    /// command queue): retried every pump.
    removals: BTreeSet<String>,
    /// Signature instruments still to install for the attached host.
    bundled: BTreeSet<String>,
    /// Parked instruments whose files the watcher is reading again (the
    /// host uses them now).
    reloading: BTreeSet<String>,
    /// The live state last written for the MCP ([`Self::write_status`]).
    status_written: Option<u64>,
    /// The user's standalone character documents (the signature
    /// instruments' characters are listed ahead of them).
    user_characters: Vec<serde_json::Value>,
    /// The names of instruments that left the listing, for a later notice
    /// (an undo that names one after it went).
    names: BTreeMap<String, String>,
    /// What the gone-instrument check last looked at: the instruments in
    /// use and the listing's revision (it runs again when either moves).
    checked: Option<(BTreeSet<String>, u64)>,
}
impl Library {
    /// Start watching `paths` (the folders need not exist yet). Recordings
    /// load once an engine rate is known ([`Self::attach`]).
    pub fn start(paths: Paths, budget: Budget, timing: Timing) -> std::io::Result<Self> {
        let catalog = Catalog::default();
        catalog.update(|state| {
            state.root = paths.root.clone();
            state.budget = Some(budget);
        });
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            rate: AtomicU32::new(0),
            epoch: AtomicU64::new(0),
            reload: Mutex::new(BTreeSet::new()),
            bytes: Mutex::new(BTreeMap::new()),
            used: Mutex::new(BTreeSet::new()),
        });
        let (sender, updates) = mpsc::sync_channel(2);
        let watcher = Watcher {
            paths: paths.clone(),
            budget,
            timing,
            shared: shared.clone(),
            sender,
            watched: BTreeMap::new(),
            characters: None,
            chains: None,
            epoch: 0,
        };
        let thread = std::thread::Builder::new()
            .name("note-library".into())
            .spawn(move || {
                // Below the control thread; not utility, which starved it
                // for seconds under load (`thread_class`).
                crate::thread_class::enter(crate::thread_class::ThreadClass::Initiated);
                watcher.run()
            })?;
        Ok(Self {
            paths,
            catalog,
            shared,
            updates,
            thread: Some(thread),
            awaiting: BTreeMap::new(),
            full: BTreeSet::new(),
            removals: BTreeSet::new(),
            bundled: BTreeSet::new(),
            reloading: BTreeSet::new(),
            status_written: None,
            user_characters: Vec::new(),
            names: BTreeMap::new(),
            checked: None,
        })
    }
    pub fn paths(&self) -> &Paths {
        &self.paths
    }
    /// The shared listing (clone it for the frontend's thread).
    pub fn catalog(&self) -> Catalog {
        self.catalog.clone()
    }
    /// A host at `rate` will play the library: load everything (again) for
    /// it. Call once per host (a new session, another device rate).
    pub fn attach(&mut self, rate: u32) {
        self.awaiting.clear();
        self.full.clear();
        // The stock suite installs for every host, ahead of the folder (it
        // is what a first launch has). The signature instruments of
        // capture/main no longer install: their ids open on the suite
        // (`note_instrument::migrate`).
        self.bundled = note_instrument::SUITE
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .collect();
        self.shared.rate.store(rate, Ordering::Release);
        self.shared.epoch.fetch_add(1, Ordering::AcqRel);
        self.shared
            .bytes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    /// Apply what the watcher found to `host` and refresh the listing.
    /// Never fails the session: problems become entry errors.
    pub fn pump(&mut self, host: &mut Host) {
        // The host takes a library instrument whose folder is gone for
        // gone (Host::fall_back_missing).
        if host.library_folder() != Some(self.paths.instruments.as_path()) {
            host.set_library_folder(Some(self.paths.instruments.clone()));
        }
        // What the host uses, for the watcher; parked instruments it now
        // uses are read again in full.
        let used = host.used_instruments();
        {
            let mut shared = self.shared.used.lock().unwrap_or_else(|e| e.into_inner());
            if *shared != used {
                *shared = used;
            }
        }
        for id in host.library_reload_requests() {
            if self.reloading.insert(id.clone()) {
                self.request_reload(&id);
                // Chosen, its files being read: its row says Loading (keys
                // pressed meanwhile wait for it) until it is bound.
                self.catalog.entry(&id, |entry| {
                    if entry.status == Status::Ready {
                        entry.status = Status::Loading;
                        entry.playing = false;
                    }
                });
            }
        }
        self.install_bundled(host);
        for id in std::mem::take(&mut self.removals) {
            self.apply(host, Update::Removed(id));
        }
        for _ in 0..8 {
            match self.updates.try_recv() {
                Ok(update) => self.apply(host, update),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        self.settle(host);
        self.follow_loaded(host);
        self.keep_off_gone(host);
        self.write_status();
        // Once the suite is in: an old song and selection open on it.
        if let Err(error) = host.adopt_suite() {
            eprintln!("NOTE library: the suite could not take over the old selection: {error}");
        }
    }
    /// Install the signature instruments the attached host does not have
    /// yet (a busy queue retries next pump), and list their characters.
    fn install_bundled(&mut self, host: &mut Host) {
        let rate = self.shared.rate.load(Ordering::Acquire);
        if rate == 0 || self.bundled.is_empty() {
            return;
        }
        let first = self.bundled.len() == note_instrument::SUITE.len();
        for id in std::mem::take(&mut self.bundled) {
            let json = note_instrument::suite(&id).expect("a suite id");
            let prepared = match load_bundled(&id, json, rate) {
                Ok(prepared) => prepared,
                Err(failure) => {
                    self.catalog.entry(&id, |entry| {
                        entry.bundled = true;
                        entry.status = Status::Error;
                        entry.errors = failure.issues.clone();
                    });
                    continue;
                }
            };
            let info = prepared.info.clone();
            // Loaded only when used (residency.rs); parked otherwise.
            let mut prepared = prepared;
            prepared.parked = !host.used_instruments().contains(&id);
            match host.put_library(prepared) {
                Ok(generation) => {
                    self.awaiting.insert(id.clone(), generation);
                    self.catalog.entry(&id, |entry| {
                        entry.describe(&info);
                        entry.bundled = true;
                        entry.status = Status::Loading;
                        entry.errors.clear();
                    });
                }
                Err(PutError::Busy(_)) => {
                    self.bundled.insert(id);
                }
                Err(error) => self.catalog.entry(&id, |entry| {
                    entry.describe(&info);
                    entry.bundled = true;
                    entry.status = Status::Error;
                    entry.errors = vec![Issue::new(DEFINITION, None, error.to_string())];
                }),
            }
        }
        if first {
            self.publish_characters(host, &mut Vec::new());
            // The owner's saved rack chains (`<library>/chains`).
            host.set_rack_folder(Some(self.paths.root.join("chains")));
        }
    }
    /// Hand the sound fields every library character: the signature
    /// instruments' own fields, then the user's standalone documents.
    fn publish_characters(&mut self, host: &mut Host, entries: &mut [CharacterEntry]) {
        let documents: Vec<serde_json::Value> = note_instrument::signature_characters()
            .into_iter()
            .chain(self.user_characters.iter().cloned())
            .collect();
        if let Err(error) = host.set_library_characters(documents) {
            for entry in entries.iter_mut() {
                entry.errors.push(Issue::new(
                    format!("{}.json", entry.id),
                    None,
                    error.clone(),
                ));
            }
        }
    }
    fn apply(&mut self, host: &mut Host, update: Update) {
        // A user folder named for a signature instrument is refused by the
        // shared check; it never touches the bundled entry beyond a warning.
        let reserved = match &update {
            Update::Loading { id } | Update::Failed { id, .. } | Update::Removed(id) => {
                note_instrument::is_signature_id(id).then(|| id.clone())
            }
            Update::Put(prepared) => {
                note_instrument::is_signature_id(&prepared.id).then(|| prepared.id.clone())
            }
            Update::Characters(..) | Update::Chains => None,
        };
        if let Some(id) = reserved {
            if let Update::Failed { failure, .. } = &update {
                self.catalog.entry(&id, |entry| {
                    for issue in &failure.issues {
                        if !entry.warnings.contains(issue) {
                            entry.warnings.push(issue.clone());
                        }
                    }
                });
            }
            return;
        }
        match update {
            Update::Loading { id } => self.catalog.entry(&id, |entry| {
                if entry.status != Status::Ready {
                    entry.status = Status::Loading;
                }
            }),
            Update::Put(prepared) => {
                let id = prepared.id.clone();
                // The folder came back before its removal was published.
                self.removals.remove(&id);
                let info = prepared.info.clone();
                let warnings = prepared.warnings.clone();
                let zones = prepared.zones.len();
                let seconds = prepared.load_seconds;
                match host.put_library(*prepared) {
                    Ok(generation) => {
                        self.full.remove(&id);
                        self.awaiting.insert(id.clone(), generation);
                        self.catalog.entry(&id, |entry| {
                            entry.describe(&info);
                            entry.status = Status::Loading;
                            entry.errors.clear();
                            entry.warnings = warnings;
                            entry.zones = zones;
                            entry.load_seconds = Some(seconds);
                        });
                    }
                    Err(error) => {
                        let busy = matches!(error, PutError::Busy(_));
                        if busy {
                            self.request_reload(&id);
                        }
                        // Every plan slot holds an instrument in use (only
                        // used ones load: far past ordinary use).
                        let full = !busy
                            && host.instruments().read(|set| {
                                set.loaded_count() >= note_instrument::live::SLOTS
                            });
                        if full {
                            self.full.insert(id.clone());
                        }
                        let playing = host.library_playing(&id);
                        let message = if full {
                            format!(
                                "NOTE plays up to {} instruments at once and that many are in use \
                                 now (tracks, the selection, the drum kit); this one loads as soon \
                                 as one of them is no longer used.",
                                note_instrument::live::SLOTS
                            )
                        } else {
                            error.to_string()
                        };
                        self.catalog.entry(&id, |entry| {
                            entry.describe(&info);
                            entry.status = if busy { Status::Loading } else { Status::Error };
                            entry.playing = playing;
                            entry.errors = if busy {
                                Vec::new()
                            } else {
                                vec![Issue::new(DEFINITION, None, message)]
                            };
                            entry.warnings = warnings;
                        });
                    }
                }
            }
            Update::Failed { id, failure } => {
                let playing = host.library_playing(&id);
                self.catalog.entry(&id, |entry| {
                    if let Some(info) = &failure.info {
                        entry.describe(info);
                    }
                    entry.status = Status::Error;
                    entry.playing = playing;
                    entry.errors = failure.issues.clone();
                });
            }
            Update::Removed(id) => {
                self.awaiting.remove(&id);
                self.full.remove(&id);
                if let Some(entry) = self.catalog.snapshot().entry(&id) {
                    self.names.insert(id.clone(), entry.name.clone());
                }
                // Its folder is gone (deleted, or removed in Finder): the
                // tracks and the selection that play it move to the Piano
                // before it is released, so the audio never stops.
                if let Err(error) = host.fall_back_missing() {
                    eprintln!("NOTE library: {error}");
                }
                // A full queue: try the removal again next pump.
                if host.library_ids().contains(&id) && host.remove_library(&id).is_err() {
                    self.removals.insert(id);
                    return;
                }
                self.shared
                    .bytes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                self.catalog
                    .update(|state| state.instruments.retain(|e| e.id != id));
                // A slot freed: instruments refused for lack of one load again.
                for id in std::mem::take(&mut self.full) {
                    self.request_reload(&id);
                }
            }
            Update::Characters(mut characters, documents) => {
                // The sound fields list them after the shipped characters
                // and the signature instruments' own.
                self.user_characters = documents;
                self.publish_characters(host, &mut characters);
                self.catalog.update(|state| state.characters = characters);
            }
            Update::Chains => host.reread_chains(),
        }
    }
    /// Nothing plays a library instrument that is gone: whenever what is
    /// used or the listing changes, the host moves the tracks and the
    /// selection that name one to the Piano ([`Host::fall_back_missing`];
    /// an undo and a song's load do it themselves at once). What fell back
    /// is said once, by name.
    fn keep_off_gone(&mut self, host: &mut Host) {
        let key = (host.used_instruments(), self.catalog.revision());
        if self.checked.as_ref() != Some(&key) {
            if let Err(error) = host.fall_back_missing() {
                eprintln!("NOTE library: {error}");
            }
            self.checked = Some((host.used_instruments(), self.catalog.revision()));
        }
        let fallen = host.take_fallen();
        if fallen.is_empty() {
            return;
        }
        let listing = self.catalog.snapshot();
        let names: Vec<String> = fallen
            .iter()
            .map(|id| {
                listing
                    .entry(id)
                    .map(|e| e.name.clone())
                    .filter(|n| !n.is_empty())
                    .or_else(|| self.names.get(id).cloned())
                    .unwrap_or_else(|| id.clone())
            })
            .collect();
        if let Some(text) = missing_notice(&names) {
            self.catalog.update(|state| {
                let serial = state.notice.as_ref().map_or(1, |n| n.serial + 1);
                state.notice = Some(Notice { serial, text });
            });
        }
    }
    /// Follow puts until they bind (or are refused).
    fn settle(&mut self, host: &mut Host) {
        let mut done = Vec::new();
        for (id, generation) in &self.awaiting {
            let outcome = host.library_outcome(id);
            let bytes = host.library_bytes(id);
            match outcome {
                LibraryOutcome::Ready { generation: g, .. } if g == *generation => {
                    self.catalog.entry(id, |entry| {
                        entry.status = Status::Ready;
                        entry.playing = true;
                        entry.errors.clear();
                        entry.generation = Some(g);
                        entry.bytes = bytes;
                    });
                    done.push(id.clone());
                }
                LibraryOutcome::Refused {
                    error, restored, ..
                } => {
                    self.catalog.entry(id, |entry| {
                        entry.status = Status::Error;
                        entry.playing = restored.is_some();
                        entry.generation = restored;
                        entry.bytes = if restored.is_some() { bytes } else { 0 };
                        entry.errors = vec![Issue::new(
                            DEFINITION,
                            None,
                            match restored {
                                Some(_) => format!(
                                    "the new version was refused: {error}; the previous version \
                                     still plays"
                                ),
                                None => format!("it was refused: {error}"),
                            },
                        )];
                    });
                    done.push(id.clone());
                }
                LibraryOutcome::Parked { generation: g } if g == *generation => {
                    self.catalog.entry(id, |entry| {
                        entry.status = Status::Ready;
                        entry.playing = true;
                        entry.errors.clear();
                        entry.generation = Some(g);
                        entry.bytes = 0;
                    });
                    done.push(id.clone());
                }
                LibraryOutcome::Parked { .. } => done.push(id.clone()),
                LibraryOutcome::Absent => done.push(id.clone()),
                LibraryOutcome::Ready { .. } | LibraryOutcome::Waiting { .. } => {}
            }
            self.shared
                .bytes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), bytes);
        }
        for id in done {
            self.awaiting.remove(&id);
        }
    }
    /// Each entry says whether it is loaded now; a reload that landed
    /// (or whose instrument is no longer used) is done.
    fn follow_loaded(&mut self, host: &Host) {
        let loaded: Vec<(String, bool)> = self
            .catalog
            .snapshot()
            .instruments
            .iter()
            .map(|e| (e.id.clone(), host.library_loaded(&e.id)))
            .collect();
        for (id, now) in loaded {
            self.catalog.entry(&id, |entry| entry.loaded = now);
            if now {
                self.reloading.remove(&id);
            }
        }
        let wanted = host.library_reload_requests();
        self.reloading.retain(|id| wanted.contains(id));
    }
    /// Keep `<root>/library-status.json` (docs/library/LIVE-STATUS.md)
    /// equal to the listing: what the running app made of each instrument
    /// folder, for the MCP server, which cannot see the engine.
    fn write_status(&mut self) {
        let state = self.catalog.snapshot();
        if self.status_written == Some(state.revision) {
            return;
        }
        let value = status_document(&state);
        let file = self.paths.root.join(STATUS_FILE);
        let temporary = self.paths.root.join(format!(".{STATUS_FILE}.tmp"));
        let written = std::fs::create_dir_all(&self.paths.root)
            .and_then(|()| std::fs::write(&temporary, serde_json::to_vec_pretty(&value).unwrap_or_default()))
            .and_then(|()| std::fs::rename(&temporary, &file));
        if written.is_ok() {
            self.status_written = Some(state.revision);
        }
    }
    fn request_reload(&self, id: &str) {
        self.shared
            .reload
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.into());
    }
    /// Stop the watcher (the host keeps what it installed until it stops).
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Keep the original Piano as the recovery sound for existing songs,
/// independently of the starting instrument for newly added tracks.
pub(crate) const MISSING_INSTRUMENT_FALLBACK: &str = "note-piano";

/// A stored song about to open (`instruments`: each track's instrument
/// id): a track that names a library instrument whose folder is gone (it
/// was deleted, here or in Finder) plays the stock Piano instead, keeping
/// its notes. Built-ins, the stock suite and the old ids that open on it
/// are never touched, nor is an instrument whose folder is there (a song
/// file that carried its own copy installed it before the open). Answers
/// the ids that were replaced, for the open's notice.
pub fn fallback_missing(document: &mut serde_json::Value, paths: &Paths) -> Vec<String> {
    let mut replaced = Vec::new();
    let Some(ids) = document
        .get_mut("instruments")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return replaced;
    };
    for slot in ids.iter_mut() {
        let Some(id) = slot.as_str() else { continue };
        let library = match crate::control::Choice::from_id(id) {
            Some(crate::control::Choice::Custom(id)) => id,
            _ => continue,
        };
        if shipped(&library) || !folder_gone(&paths.instruments, &library) {
            continue;
        }
        if !replaced.contains(&library) {
            replaced.push(library);
        }
        *slot = serde_json::Value::String(MISSING_INSTRUMENT_FALLBACK.into());
    }
    replaced
}

/// Whether custom instrument `id` ships with NOTE (the stock suite, a
/// signature instrument, an old id that opens on the suite): never taken
/// for a library instrument that is gone.
pub fn shipped(id: &str) -> bool {
    note_instrument::suite(id).is_some()
        || note_instrument::is_signature_id(id)
        || note_instrument::migrate(id).is_some()
}
/// Whether library instrument `id`'s folder is gone from `instruments`
/// (the library's instruments folder). A library that is not there at all
/// (a drive not mounted, a first launch) takes nothing for gone.
pub fn folder_gone(instruments: &Path, id: &str) -> bool {
    instruments.is_dir() && !instruments.join(id).exists()
}
/// What NOTE says when library instruments a song named are gone and
/// their tracks play the Piano (names as the person knows them), or None.
pub fn missing_notice(names: &[String]) -> Option<String> {
    let names: Vec<String> = names.iter().map(|n| format!("“{n}”")).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some(format!("{one} is no longer in your instruments, so its tracks play the Piano.")),
        many => Some(format!(
            "{} are no longer in your instruments, so their tracks play the Piano.",
            many.join(", ")
        )),
    }
}

/// The live-state file beside the library (`<root>/library-status.json`):
/// what the running app made of each instrument (docs/library/LIVE-STATUS.md).
pub const STATUS_FILE: &str = "library-status.json";
/// The live-state document for `state` (docs/library/LIVE-STATUS.md).
pub fn status_document(state: &State) -> serde_json::Value {
    let issue = |i: &Issue| serde_json::json!({"file": i.file, "path": i.path, "message": i.message});
    serde_json::json!({
        "format": "note.library-status/1",
        "revision": state.revision,
        "written": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        "instruments": state.instruments.iter().map(|e| {
            let live = match e.status {
                Status::Loading => "loading",
                Status::Ready if e.loaded => "playing",
                Status::Ready => "parked",
                Status::Error if e.playing => "last-good",
                Status::Error => "refused",
            };
            serde_json::json!({
                "id": e.id,
                "name": e.name,
                "stock": e.bundled,
                "origin": e.origin,
                "state": live,
                "loaded": e.loaded,
                "generation": e.generation,
                "reason": e.errors.first().map(|i| i.message.clone()),
                "errors": e.errors.iter().map(issue).collect::<Vec<_>>(),
                "warnings": e.warnings.iter().map(issue).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    })
}

/// A folder's files: relative path, size and modification time.
type Fingerprint = Vec<(String, u64, u128)>;
/// The files every library reader sees ([`note_instrument::library::walk`]:
/// hidden names skipped, links inside an instrument folder not followed,
/// as deep as a definition's paths go).
fn fingerprint(dir: &Path) -> Fingerprint {
    note_instrument::library::walk(dir)
        .into_iter()
        .map(|f| (f.path, f.bytes, f.modified))
        .collect()
}
/// The instrument folders (a folder may be a link, e.g. to another drive).
fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    note_instrument::library::instrument_folders(dir)
}

struct Watched {
    fingerprint: Fingerprint,
    changed: Instant,
    /// What was last handed on (fingerprint, rate, epoch).
    done: Option<(Fingerprint, u32, u64)>,
    retry: Option<Instant>,
}
struct Watcher {
    paths: Paths,
    budget: Budget,
    timing: Timing,
    shared: Arc<Shared>,
    sender: SyncSender<Update>,
    watched: BTreeMap<String, Watched>,
    characters: Option<Fingerprint>,
    /// The chains folder as last seen (the first look only takes it: the
    /// session read the folder as it started).
    chains: Option<Fingerprint>,
    epoch: u64,
}
impl Watcher {
    fn run(mut self) {
        while !self.stopped() {
            self.poll();
            let until = Instant::now() + self.timing.poll;
            // A read asked for (an instrument just chosen) starts at once,
            // not at the next poll.
            while Instant::now() < until
                && !self.stopped()
                && self.shared.reload.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            {
                std::thread::sleep(Duration::from_millis(10).min(self.timing.poll));
            }
        }
    }
    fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::Acquire)
    }
    /// Hand an update to the control thread; false once stopping.
    fn send(&self, mut update: Update) -> bool {
        loop {
            match self.sender.try_send(update) {
                Ok(()) => return true,
                Err(TrySendError::Disconnected(_)) => return false,
                Err(TrySendError::Full(back)) => {
                    if self.stopped() {
                        return false;
                    }
                    update = back;
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
    fn poll(&mut self) {
        let now = Instant::now();
        let rate = self.shared.rate.load(Ordering::Acquire);
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        if epoch != self.epoch {
            self.epoch = epoch;
            for watched in self.watched.values_mut() {
                watched.done = None;
                watched.retry = None;
            }
        }
        let reload =
            std::mem::take(&mut *self.shared.reload.lock().unwrap_or_else(|e| e.into_inner()));
        let present = folders(&self.paths.instruments);
        for (id, dir) in &present {
            if self.stopped() {
                return;
            }
            let print = fingerprint(dir);
            let watched = match self.watched.get_mut(id) {
                Some(watched) => watched,
                None => {
                    self.watched.insert(
                        id.clone(),
                        Watched {
                            fingerprint: print,
                            changed: now,
                            done: None,
                            retry: None,
                        },
                    );
                    self.send(Update::Loading { id: id.clone() });
                    continue;
                }
            };
            if watched.fingerprint != print {
                watched.fingerprint = print;
                watched.changed = now;
                watched.retry = None;
                if !self.send(Update::Loading { id: id.clone() }) {
                    return;
                }
                continue;
            }
            if reload.contains(id) {
                watched.done = None;
            }
            let current = (watched.fingerprint.clone(), rate, epoch);
            if rate == 0
                || watched.done.as_ref() == Some(&current)
                || now.duration_since(watched.changed) < self.timing.settle
                || watched.retry.is_some_and(|at| now < at)
            {
                continue;
            }
            let others: usize = self
                .shared
                .bytes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|(other, _)| *other != id)
                .map(|(_, bytes)| *bytes)
                .sum();
            let left = self.budget.library_bytes.saturating_sub(others);
            // Read in full only what the host uses; everything else for its
            // listing (it loads, in full, once used).
            let used = self
                .shared
                .used
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(id);
            let result = if used {
                load_instrument(dir, rate, self.budget, left)
            } else {
                load_definition(dir, rate, self.budget)
            };
            // Files that changed while they were read load again later.
            let after = fingerprint(dir);
            let watched = self.watched.get_mut(id).unwrap();
            if after != watched.fingerprint {
                watched.fingerprint = after;
                watched.changed = Instant::now();
                continue;
            }
            let update = match result {
                Ok(prepared) => {
                    watched.done = Some(current);
                    watched.retry = None;
                    Update::Put(Box::new(prepared))
                }
                Err(failure)
                    if failure.incomplete
                        && now.duration_since(watched.changed) < self.timing.grace =>
                {
                    // Probably still being written: try again quietly.
                    watched.retry = Some(now + self.timing.settle);
                    continue;
                }
                Err(failure) => {
                    watched.done = Some(current);
                    watched.retry = None;
                    Update::Failed {
                        id: id.clone(),
                        failure,
                    }
                }
            };
            if !self.send(update) {
                return;
            }
        }
        let gone: Vec<String> = self
            .watched
            .keys()
            .filter(|id| !present.iter().any(|(p, _)| p == *id))
            .cloned()
            .collect();
        for id in gone {
            self.watched.remove(&id);
            if !self.send(Update::Removed(id)) {
                return;
            }
        }
        self.poll_characters();
        self.poll_chains();
    }
    fn poll_chains(&mut self) {
        let print: Fingerprint = fingerprint(&self.paths.root.join("chains"))
            .into_iter()
            .filter(|(path, ..)| !path.contains('/') && path.ends_with(".json"))
            .collect();
        match &self.chains {
            Some(seen) if *seen == print => {}
            None => self.chains = Some(print),
            Some(_) => {
                self.chains = Some(print);
                self.send(Update::Chains);
            }
        }
    }
    fn poll_characters(&mut self) {
        let dir = &self.paths.characters;
        let print: Fingerprint = fingerprint(dir)
            .into_iter()
            .filter(|(path, ..)| !path.contains('/') && path.ends_with(".json"))
            .collect();
        if self.characters.as_ref() == Some(&print) {
            return;
        }
        self.characters = Some(print.clone());
        let (list, documents) = read_characters(dir, print.iter().map(|(name, ..)| name));
        self.send(Update::Characters(list, documents));
    }
}
/// The standalone characters in `dir` (`names`, its `.json` files): their
/// listing and the documents that read, in that order.
fn read_characters<'a>(
    dir: &Path,
    names: impl Iterator<Item = &'a String>,
) -> (Vec<CharacterEntry>, Vec<serde_json::Value>) {
    let mut documents = Vec::new();
    let list = names
        .map(|name| {
            let id = name.trim_end_matches(".json").to_owned();
            match load_character(&dir.join(name)) {
                Ok(c) => {
                    if let Some(document) = std::fs::read_to_string(dir.join(name))
                        .ok()
                        .and_then(|text| serde_json::from_str(&text).ok())
                    {
                        documents.push(document);
                    }
                    CharacterEntry {
                        id: c.id,
                        field: c.field.into(),
                        name: c.name,
                        description: c.description,
                        words: c.words,
                        errors: Vec::new(),
                    }
                }
                Err(failure) => CharacterEntry {
                    id: id.clone(),
                    field: String::new(),
                    name: id,
                    description: String::new(),
                    words: Vec::new(),
                    errors: failure.issues,
                },
            }
        })
        .collect();
    (list, documents)
}
/// Every library character document a host's sound fields take, as the
/// library hands them over ([`Library::pump`]): the signature
/// instruments' own fields, then the user's standalone documents in
/// `paths.characters`. For a second host on the same library (an offline
/// bounce) that is not attached to the library itself.
pub fn character_documents(paths: &Paths) -> Vec<serde_json::Value> {
    let names: Vec<String> = fingerprint(&paths.characters)
        .into_iter()
        .map(|(path, ..)| path)
        .filter(|path| !path.contains('/') && path.ends_with(".json"))
        .collect();
    note_instrument::signature_characters()
        .into_iter()
        .chain(read_characters(&paths.characters, names.iter()).1)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod missing_tests;
#[cfg(test)]
mod piano_voice_tests;
