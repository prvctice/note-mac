//! Ordered native loop persistence. The music thread owns policy/admission;
//! a single storage thread validates, encodes and performs atomic file I/O.
mod files;
#[cfg(test)]
mod tests;
use note_core::{
    loop_persistence::{Change, LoopPersistence},
    looper,
};
use note_native_audio::control::{Host, LoopSnapshot};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

const DELAY: f64 = 0.4;
/// How often a running pass is copied for recovery while it gains notes.
const PASS_EVERY: f64 = 2.0;
const MAX_PENDING: usize = 8;
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const FILE_NAME: &str = files::FILE_NAME;
pub const SETTINGS_FILE_NAME: &str = files::SETTINGS_FILE_NAME;
/// `current-loop.json` has two writers: this module's storage thread (every
/// save) and the songs ([`crate::songs`], which move it when another song
/// opens). Each holds this lock around its own look-then-write, so neither
/// acts on what it saw a moment before the other replaced it. Never held
/// while waiting on the session.
pub fn loop_file_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOOP_FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOOP_FILE.lock().unwrap_or_else(|e| e.into_inner())
}
/// The same public loop document used by native files and the retained UI.
/// Internal UTF-16 instrument identities never cross this boundary as arrays.
pub fn public_loop_document(
    document: &looper::Document,
) -> Result<note_core::loop_format::LoopData, String> {
    files::public_document(document)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Loop,
    Preferences,
}
enum Stored {
    Loop(files::StoredLoop),
    Preferences(Value),
}
pub fn default_directory() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    return std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/NOTE Native Preview"));
    #[cfg(target_os = "windows")]
    return std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("NOTE Native Preview"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|base| base.join("note-native-preview"));
}
#[derive(Clone, Debug)]
pub struct StorageStatus {
    pub label: &'static str,
    pub error: Option<String>,
    pub loading: bool,
    pub pending: bool,
    pub needs_decision: bool,
    pub can_retry: bool,
    /// Preferences that went back to their defaults as they were read (said
    /// once, in plain words).
    pub notice: Option<String>,
}
impl Default for StorageStatus {
    fn default() -> Self {
        Self {
            label: "Session only",
            error: None,
            notice: None,
            loading: false,
            pending: false,
            needs_decision: false,
            can_retry: false,
        }
    }
}
/// What a save is of: the loop's revision, its tempo and (the song file
/// only) its mix, each as it was when read. A save is due when it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    revision: u64,
    tempo: u64,
    /// The player's changes to the song's mix (`Host::song_mix_edits`): a
    /// fader, a sound control, the organ or a chosen scene makes the song's
    /// file due too, not only its music. A restore or a song opening with
    /// its own mix is no edit (an opened song is not written for being
    /// opened). 0 for an empty song (nothing to keep it with) and for the
    /// preferences record.
    mix: u64,
}
struct Preferences {
    music: note_core::music_settings::MusicSettings,
    positions: Vec<note_core::loop_format::TrackControls>,
    selected: Option<String>,
}

#[derive(Clone)]
struct Latest {
    key: Key,
    tempo: f64,
    document: Arc<Option<looper::Document>>,
    preferences: Option<Arc<Preferences>>,
    /// The song's mix as it is stored (`mix`, beside `bpm`), and the host's
    /// mix revision it was read at: it is read again only when that moves.
    mix: Option<(Arc<Value>, (u64, u64))>,
}
impl Latest {
    fn from(view: &LoopSnapshot) -> Self {
        Self {
            key: Key {
                revision: view.revision,
                tempo: if view.document.is_some() {
                    view.tempo.to_bits()
                } else {
                    0
                },
                mix: 0,
            },
            tempo: view.tempo,
            document: view.document.clone(),
            preferences: None,
            mix: None,
        }
    }
    fn from_host(host: &Host, kind: RecordKind, previous: Option<&Self>) -> Self {
        if kind == RecordKind::Loop {
            let mut latest = Self::from(host.loop_snapshot().expect("interactive loop host"));
            // The mix is read only when the host's mix revision moved (a
            // settings change or the scene), not on every pump.
            let revision = host.song_mix_revision();
            let mix = previous
                .and_then(|p| p.mix.clone())
                .filter(|(_, at)| *at == revision)
                .unwrap_or_else(|| (Arc::new(host.song_mix().to_value()), revision));
            if latest.document.is_some() {
                latest.key.mix = host.song_mix_edits();
            }
            latest.mix = Some(mix);
            return latest;
        }
        if let Some(previous) = previous.filter(|p| p.key.revision == host.settings_revision()) {
            return previous.clone();
        }
        Self {
            key: Key {
                revision: host.settings_revision(),
                tempo: 0,
                mix: 0,
            },
            tempo: 0.0,
            document: Arc::new(None),
            preferences: Some(Arc::new(Preferences {
                music: host.music_settings(),
                positions: host.empty_positions().cloned().collect(),
                selected: Persistence::looper_free(host).then(|| host.selected_choice().id().to_owned()),
            })),
            mix: None,
        }
    }
}
#[derive(Clone)]
struct Capture {
    id: u32,
    key: Key,
    tempo: f64,
    saved_at: u64,
    document: Arc<Option<looper::Document>>,
    preferences: Option<Arc<Preferences>>,
    /// The song's mix, stored beside `bpm` (None: the preferences record).
    mix: Option<Arc<Value>>,
}
#[derive(Clone, Copy)]
struct Pending {
    id: u32,
    key: Key,
    has_record: bool,
}
struct Writing {
    pending: Pending,
    ticket: u32,
    sent: bool,
}
enum Work {
    Prepare(Capture),
    Commit { id: u32, ticket: u32 },
    /// The recovery copy of a pass still being recorded (none: the pass is
    /// over and saved). Best effort and unanswered: a disk that refuses it
    /// refuses the next save too, and that one is reported.
    Pass(Option<Capture>),
    /// The player kept what they played over a held saved loop: its file
    /// moves under `songs/cleared/` before anything is written over it.
    SetAside,
    /// The saved file could not be read just now: read it again.
    Reread,
    /// The file read, but its music would not load: move it out of the way.
    Refuse,
    /// Keep a copy of the file before a save replaces it, then say what could
    /// not be restored and where the copy is.
    KeepCopy(&'static str),
    Shutdown,
}
enum Reply {
    /// Err: the file could not be got at. It is untouched.
    Read(Result<Option<Stored>, String>),
    Notice(String),
    SetAside(Result<(), String>),
    Refused(Result<(), String>),
    Prepared {
        id: u32,
        result: Result<(), String>,
    },
    Committed {
        id: u32,
        ticket: u32,
        result: Result<Option<String>, String>,
    },
    Stopped,
}
/// The saved record's way into the session. Autosave waits until it is
/// [`Restore::Done`] (the shared model stays not ready until then).
enum Restore {
    /// The file is being read. The session refuses record and play meanwhile.
    Reading,
    /// A saved loop that landed while the looper was not free (it held music
    /// or a pass of its own, or NOTE was closing). Never skipped: it restores
    /// as soon as the looper is free (empty, no pass), and nothing is saved
    /// over it until then, or until the player keeps what they played
    /// ([`Persistence::retry`]), which first sets the saved file aside.
    Held(Stored),
    /// Setting the held loop's file aside, as the player chose.
    SettingAside(Stored),
    /// The file could not be got at (permission, I/O). It is left exactly as
    /// it is, nothing is saved over it, and it is read again.
    Unread,
    /// Moving a file whose music would not load out of the way.
    Refused,
    /// Restored, nothing saved, set aside, or unreadable (`read_error`).
    Done { restored: bool },
}
/// What the player is told while a saved loop is held.
const HELD: &str = "Your saved song is waiting: NOTE had music before it loaded. Clear all to load it; nothing is saved until then.";
/// How long until a file that could not be got at is read again.
const REREAD_EVERY: f64 = 5.0;
/// The status label while a saved file cannot be got at: the page offers Try
/// again with it (src/ui/storage-retry.ts).
pub const NOT_READ: &str = "Not read";
/// Where the person finds a file that was set aside (Settings → General →
/// Songs → Show in Finder opens the songs folder).
const WHERE: &str = "in the songs folder, under “unreadable”";
const SONG_DAMAGED: &str = "Your open song could not be read, so this one starts empty.";
const SONG_NEWER: &str = "Your open song is from a newer NOTE, so this one starts empty. Open it with that newer NOTE.";
const SONG_PARTLY: &str = "Your song opened, but its mix or tempo could not be restored.";
const SETTINGS_DAMAGED: &str = "Your settings could not be read, so they are back to the defaults.";
const SETTINGS_NEWER: &str = "Your settings are from a newer NOTE, so this one starts with the defaults.";
const SETTINGS_PARTLY: &str = "Some saved settings could not be restored.";
fn kept(what: &str, file: &str) -> String {
    format!("{what} {file} is kept {WHERE}.")
}
/// The storage thread's own life. Whether the session is closing, and
/// whether the player chose to close without saving, are the session
/// lifecycle's (`Persistence::session`), read where they matter, never
/// copied here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Thread {
    Running,
    /// Asked to stop once nothing is left to save.
    Stopping,
    Joined,
}
/// Saved preferences as the native session restores them: one field that
/// cannot be used (missing, the wrong type, out of range) goes back to its
/// default on its own, the others are kept; a stock-suite instrument id
/// stands for the built-in it took over from (the selection opens as the
/// suite instrument again once the suite is adopted), and an instrument the
/// native renderer cannot play goes back to the default. The notice says,
/// once, which preferences went back. Only a document that is not an object,
/// or is from a newer schema, is an error.
pub fn read_preferences(
    value: &Value,
    defaults: &note_core::music_settings::MusicSettings,
) -> Result<(note_core::music_settings::MusicSettings, Option<String>), String> {
    use note_native_audio::control::AVAILABLE_INSTRUMENTS;
    let playable = |id: &str| AVAILABLE_INSTRUMENTS.iter().any(|i| i.id() == id);
    // A stock suite id reads as the built-in it opens from with no pad move
    // (`note-piano`: the Grand, not the Felt, which would reopen the Piano
    // at the Felt's pad position), else the first playable one.
    let builtin = |id: &str| {
        let from = || {
            note_native_audio::note_instrument::MIGRATIONS
                .iter()
                .filter(move |m| m.to == id && playable(m.from))
        };
        from()
            .find(|m| m.controls.is_empty())
            .or_else(|| from().next())
            .map(|m| m.from.to_owned())
    };
    let mut read = note_core::music_settings::MusicSettings::read_with(value, defaults, &builtin)?;
    if !playable(&read.settings.instrument) {
        read.settings.instrument = defaults.instrument.clone();
        if !read.defaulted.contains(&"instrument") {
            read.defaulted.push("instrument");
        }
    }
    let notice = read.notice();
    Ok((read.settings, notice))
}

pub struct Persistence {
    kind: RecordKind,
    model: LoopPersistence,
    tx: Option<SyncSender<Work>>,
    rx: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
    latest: Latest,
    saved: Option<Key>,
    restore: Restore,
    read_error: Option<String>,
    /// A read again is asked and not yet answered, and when the next may be.
    rereading: bool,
    reread_at: f64,
    /// The file was not readable at first: what it holds arrives late.
    late: bool,
    write_error: Option<String>,
    /// What the preferences' read gave back to its defaults (read_preferences).
    notice: Option<String>,
    changed_since_start: bool,
    deadline: Option<f64>,
    next_capture: u32,
    captures: VecDeque<Capture>,
    preparing: Option<Pending>,
    admitted: VecDeque<(Pending, u32)>,
    writing: Option<Writing>,
    /// What the recovery copy of the running pass holds (the song under it,
    /// its notes and its keys still down), and when the next one may follow.
    pass: Option<(Key, usize, usize, usize)>,
    pass_due: f64,
    thread_life: Thread,
    /// The session's one lifecycle: closing and discarded are its.
    session: note_native_audio::lifecycle::Lifecycle,
    prepared: u64,
    written: u64,
    removed: u64,
    failures: u64,
}
impl Persistence {
    pub fn start(dir: PathBuf, host: &Host) -> Self {
        Self::start_record(dir, host, RecordKind::Loop)
    }
    pub fn start_settings(dir: PathBuf, host: &Host) -> Self {
        Self::start_record(dir, host, RecordKind::Preferences)
    }
    pub fn kind(&self) -> RecordKind {
        self.kind
    }
    fn start_record(dir: PathBuf, host: &Host, kind: RecordKind) -> Self {
        let latest = Latest::from_host(host, kind, None);
        let defaults = latest.preferences.clone();
        let (tx, requests) = mpsc::sync_channel(2);
        let (replies, rx) = mpsc::channel();
        let failed = replies.clone();
        let thread = thread::Builder::new()
            .name(
                if kind == RecordKind::Loop {
                    "note-loop-files"
                } else {
                    "note-preference-files"
                }
                .into(),
            )
            .spawn(move || file_worker(dir, requests, replies, kind, defaults));
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(error) => {
                let _ = failed.send(Reply::Read(Err(error.to_string())));
                None
            }
        };
        Self {
            kind,
            model: LoopPersistence::default(),
            tx: Some(tx),
            rx,
            thread,
            latest,
            saved: None,
            restore: Restore::Reading,
            read_error: None,
            rereading: false,
            reread_at: 0.0,
            late: false,
            write_error: None,
            notice: None,
            changed_since_start: false,
            deadline: None,
            next_capture: 0,
            captures: VecDeque::new(),
            preparing: None,
            admitted: VecDeque::new(),
            writing: None,
            pass: None,
            pass_due: 0.0,
            thread_life: Thread::Running,
            // A record on its own (tests, tools) has a lifecycle of its own;
            // the session gives it the session's (`with_session`).
            session: note_native_audio::lifecycle::Lifecycle::default(),
            prepared: 0,
            written: 0,
            removed: 0,
            failures: 0,
        }
    }
    /// Read closing and discarded from the session's lifecycle.
    pub fn with_session(mut self, session: note_native_audio::lifecycle::Lifecycle) -> Self {
        self.session = session;
        self
    }
    fn observe(&mut self, host: &Host, wall: f64) {
        let latest = Latest::from_host(host, self.kind, Some(&self.latest));
        if latest.key != self.latest.key {
            self.latest = latest;
            self.changed_since_start = true;
            self.changed(wall);
        }
    }
    fn reading(&self) -> bool {
        matches!(self.restore, Restore::Reading)
    }
    fn restored(&self) -> bool {
        matches!(self.restore, Restore::Done { restored: true })
    }
    /// The session is closing: everything left saves now.
    fn closing(&self) -> bool {
        self.session.phase().ended()
    }
    /// The player chose to close without saving.
    fn discarded(&self) -> bool {
        self.closing() && self.session.discarded()
    }
    #[cfg(test)]
    fn joined(&self) -> bool {
        self.thread_life == Thread::Joined
    }
    fn changed(&mut self, wall: f64) {
        if self.discarded() || self.thread_life != Thread::Running {
            return;
        }
        if self.model.changed() == Change::Schedule {
            self.deadline = Some(wall + DELAY);
            self.model.timer_installed(true);
        }
    }
    pub fn pump(&mut self, host: &mut Host, wall: f64) {
        self.update(Some(host), wall);
    }
    /// Finish admitted saves after the audio device and its host have closed.
    pub fn pump_closed(&mut self, wall: f64) {
        debug_assert!(self.closing());
        self.update(None, wall);
    }
    fn update(&mut self, mut host: Option<&mut Host>, wall: f64) {
        if let Some(host) = host.as_deref() {
            self.observe(host, wall);
        }
        while let Ok(reply) = self.rx.try_recv() {
            match reply {
                Reply::Read(result) => {
                    self.rereading = false;
                    self.restore = Restore::Done { restored: false };
                    match result {
                        // A saved loop is never skipped: held until the looper
                        // is free (below), autosave waiting meanwhile.
                        Ok(Some(record)) if self.kind == RecordKind::Loop => {
                            self.read_error = None;
                            self.restore = Restore::Held(record);
                        }
                        // Saved preferences yield to a choice the player made
                        // before they were read, as they always have. Ones
                        // that could only be read later still apply, or are
                        // copied before anything replaces them.
                        Ok(Some(record)) => {
                            self.read_error = None;
                            if !self.closing()
                                && (self.late || self.model.restore_can_read_state(true))
                                && host.as_deref().is_some_and(|host| {
                                    host.loop_snapshot()
                                        .is_some_and(|s| s.state.state == looper::Mode::Empty)
                                })
                            {
                                let host =
                                    host.as_deref_mut().expect("restore has a live music host");
                                self.restore_now(host, record, wall);
                            } else if self.late {
                                self.keep_copy(SETTINGS_PARTLY);
                            }
                        }
                        Ok(None) => {
                            self.read_error = None;
                            if !self.changed_since_start {
                                self.saved = Some(self.latest.key);
                            }
                        }
                        Err(error) => self.unread(error, wall),
                    }
                    if matches!(self.restore, Restore::Done { .. }) && self.model.restore_finished() {
                        self.changed(wall);
                    }
                }
                Reply::Notice(text) => self.say(text),
                Reply::Refused(result) => {
                    self.restore = Restore::Done { restored: false };
                    match result {
                        Ok(()) => {
                            self.say(match self.kind {
                                RecordKind::Loop => kept(SONG_DAMAGED, "The file"),
                                RecordKind::Preferences => kept(SETTINGS_DAMAGED, "The file"),
                            });
                            if !self.changed_since_start {
                                self.saved = Some(self.latest.key);
                            }
                            if self.model.restore_finished() {
                                self.changed(wall);
                            }
                        }
                        Err(error) => self.read_failed(format!(
                            "Your saved song would not load and could not be moved aside ({error}). It has not been touched."
                        )),
                    }
                }
                Reply::SetAside(result) => {
                    match (std::mem::replace(&mut self.restore, Restore::Done { restored: false }), result) {
                        (Restore::SettingAside(_), Ok(())) => {
                            self.model.restore_finished();
                            self.changed(wall);
                        }
                        (Restore::SettingAside(record), Err(error)) => {
                            self.restore = Restore::Held(record);
                            self.write_failed(format!("Your saved song could not be set aside: {error}"));
                        }
                        (other, _) => {
                            self.restore = other;
                            self.write_failed("The loop storage answered out of order.".into());
                        }
                    }
                }
                Reply::Prepared { id, result } => {
                    let Some(pending) = self.preparing.take_if(|p| p.id == id) else {
                        self.write_failed("The loop storage answered out of order.".into());
                        continue;
                    };
                    if self.discarded() {
                        continue;
                    }
                    let admitted = self.model.admit_write(pending.has_record, result.is_ok());
                    match (result, admitted) {
                        (Ok(()), Ok(write)) => {
                            self.prepared += 1;
                            self.admitted.push_back((pending, write.ticket));
                        }
                        (Err(error), _) => self.write_failed(error),
                        (_, Err(error)) => {
                            self.write_failed(format!("Loop save admission failed: {error:?}"))
                        }
                    }
                }
                Reply::Committed { id, ticket, result } => {
                    let Some(writing) = self
                        .writing
                        .take_if(|w| (w.pending.id, w.ticket) == (id, ticket))
                    else {
                        self.write_failed("The loop storage answered out of order.".into());
                        continue;
                    };
                    match result {
                        Ok(warning) => {
                            if warning.is_some() { self.notice = warning; }
                            self.saved = Some(writing.pending.key);
                            self.write_error = None;
                            if writing.pending.has_record {
                                self.written += 1;
                            } else {
                                self.removed += 1;
                            }
                        }
                        Err(error) => self.write_failed(error),
                    }
                }
                Reply::Stopped => {
                    if let Some(thread) = self.thread.take() {
                        if thread.join().is_err() {
                            self.write_failed("The loop storage thread failed.".into());
                        }
                    }
                    self.thread_life = Thread::Joined;
                    self.tx = None;
                }
            }
        }
        if self.thread_life != Thread::Running {
            return;
        }
        // The player chose to close without saving (whoever asked): drop
        // what was waiting to be written.
        if self.discarded() {
            self.drop_unsaved();
        }
        if matches!(self.restore, Restore::Unread) && !self.closing() && wall >= self.reread_at {
            self.reread();
        }
        self.try_restore(host.as_deref_mut(), wall);
        if self.deadline.is_some_and(|at| self.closing() || wall >= at)
            && self.captures.len()
                + usize::from(self.preparing.is_some())
                + self.admitted.len()
                + usize::from(self.writing.is_some())
                < MAX_PENDING
        {
            self.deadline = None;
            if self.model.begin_write() {
                if let Some(id) = self.next_capture.checked_add(1) {
                    self.next_capture = id;
                    let capture = self.capture(id, self.latest.document.clone());
                    self.captures.push_back(capture);
                } else {
                    self.write_failed("Loop save identifiers are exhausted.".into());
                }
            }
        }
        if self.writing.is_none() {
            if let Some((pending, ticket)) = self.admitted.pop_front() {
                match self.model.start_write(ticket) {
                    Ok(_) => {
                        self.writing = Some(Writing {
                            pending,
                            ticket,
                            sent: false,
                        })
                    }
                    Err(error) => {
                        self.write_failed(format!("Loop save order failed: {error:?}"))
                    }
                }
            }
        }
        if let Some(writing) = self.writing.as_mut().filter(|w| !w.sent) {
            if self.tx.as_ref().is_some_and(|tx| {
                tx.try_send(Work::Commit {
                    id: writing.pending.id,
                    ticket: writing.ticket,
                })
                .is_ok()
            }) {
                writing.sent = true;
            }
        }
        if self.preparing.is_none() {
            if let Some(capture) = self.captures.pop_front_if(|capture| {
                self.tx
                    .as_ref()
                    .is_some_and(|tx| tx.try_send(Work::Prepare(capture.clone())).is_ok())
            }) {
                self.preparing = Some(Pending {
                    id: capture.id,
                    key: capture.key,
                    has_record: capture.document.is_some() || capture.preferences.is_some(),
                });
            }
        }
        self.keep_pass(host, wall);
    }
    /// A pass is not in the song until it stops, so a crash would lose it:
    /// keep a copy among the song's versions meanwhile. It waits for the
    /// song's own saves, which are always the newer version once written.
    fn keep_pass(&mut self, host: Option<&mut Host>, wall: f64) {
        if self.kind != RecordKind::Loop
            || !matches!(self.restore, Restore::Done { .. })
            || self.pending()
        {
            return;
        }
        let host = host.filter(|_| !self.closing());
        let notes = host
            .as_ref()
            .and_then(|h| h.loop_snapshot().map(|s| (h, s)))
            .map(|(h, s)| {
                let held = s.pass.iter().filter(|n| n.open == Some(true)).count();
                (self.latest.key, s.pass.len(), held, h.pass_movement())
            });
        // Knob movement is recorded work too, with or without a note.
        if let Some(notes) = notes.filter(|n| n.1 > 0 || n.3 > 0) {
            if self.pass == Some(notes) || wall < self.pass_due {
                return;
            }
            let Some(document) = host.and_then(|host| host.pass_document()) else {
                return;
            };
            let copy = self.capture(0, Arc::new(Some(document)));
            if self.send(Work::Pass(Some(copy))) {
                self.pass = Some(notes);
                self.pass_due = wall + PASS_EVERY;
            }
        } else if self.pass.is_some()
            && (self.saved == Some(self.latest.key) || self.discarded())
            && self.send(Work::Pass(None))
        {
            self.pass = None;
        }
    }
    fn send(&self, work: Work) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.try_send(work).is_ok())
    }
    fn capture(&self, id: u32, document: Arc<Option<looper::Document>>) -> Capture {
        let saved_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        Capture {
            id,
            key: self.latest.key,
            tempo: self.latest.tempo,
            saved_at,
            document,
            preferences: self.latest.preferences.clone(),
            mix: self.latest.mix.as_ref().map(|(mix, _)| mix.clone()),
        }
    }
    /// Whether the looper can take a saved loop without losing anything:
    /// it holds no music and no pass.
    fn looper_free(host: &Host) -> bool {
        host.loop_snapshot()
            .is_some_and(|s| s.document.is_none() && !s.state.phase.in_pass())
    }
    /// A held loop restores once the looper is free; autosave starts after.
    fn try_restore(&mut self, host: Option<&mut Host>, wall: f64) {
        if !matches!(self.restore, Restore::Held(_)) || self.closing() {
            return;
        }
        let Some(host) = host.filter(|host| Self::looper_free(host)) else {
            return;
        };
        let Restore::Held(record) =
            std::mem::replace(&mut self.restore, Restore::Done { restored: false })
        else {
            unreachable!()
        };
        self.restore_now(host, record, wall);
        if matches!(self.restore, Restore::Done { .. }) && self.model.restore_finished() {
            self.changed(wall);
        }
    }
    fn restore_now(&mut self, host: &mut Host, record: Stored, wall: f64) {
        self.model.load_started();
        // Err: nothing loaded. Ok(Some): it loaded, but not all of it.
        let result: Result<Option<String>, String> = (|| match record {
            Stored::Preferences(value) => {
                let restored = read_preferences(&value, &host.music_settings()).and_then(
                    |(settings, notice)| {
                        self.notice = notice.or(self.notice.take());
                        host.restore_music_settings(settings)?;
                        let positions = value["instrumentPositions"].as_array().into_iter().flatten()
                            .filter_map(|v| serde_json::from_value(v.clone()).ok());
                        host.restore_empty_positions(positions, value["positionInstrument"].as_str());
                        Ok(())
                    },
                );
                Ok(restored.err())
            }
            Stored::Loop(record) => {
                match host.loop_command(looper::Command::Load(record.data, String::new()))? {
                    looper::Response::Bool(true) => {}
                    _ => return Err("The saved loop could not be restored.".into()),
                }
                // The music is in. A tempo or mix that will not go on is
                // never a reason to lose it.
                let tempo = record.bpm.map_or(Ok(()), |bpm| host.set_loop_tempo(bpm));
                let mix = record.mix.as_ref().map_or(Ok(()), |mix| host.restore_startup_mix(mix));
                Ok(tempo.and(mix).err())
            }
        })();
        self.observe(host, wall); // load-triggered changes are suppressed by shared policy
        self.model.load_finished();
        match result {
            Ok(partly) => {
                self.restore = Restore::Done { restored: true };
                self.saved = Some(self.latest.key);
                self.changed_since_start = false;
                if let Some(error) = partly {
                    note_native_audio::report!("NOTE restore: {error}");
                    self.keep_copy(match self.kind {
                        RecordKind::Loop => SONG_PARTLY,
                        RecordKind::Preferences => SETTINGS_PARTLY,
                    });
                }
            }
            Err(error) => {
                note_native_audio::report!("NOTE restore: {error}");
                self.failures += 1;
                if self.send(Work::Refuse) {
                    self.restore = Restore::Refused;
                } else {
                    self.read_failed(error);
                }
            }
        }
    }
    fn keep_copy(&mut self, what: &'static str) {
        if !self.send(Work::KeepCopy(what)) {
            self.say(what.into());
        }
    }
    /// Said once, in the one voice, beside whatever was already said.
    fn say(&mut self, text: String) {
        match &mut self.notice {
            Some(said) if said.contains(&text) => {}
            Some(said) => {
                said.push('\n');
                said.push_str(&text);
            }
            None => self.notice = Some(text),
        }
    }
    /// The file could not be got at: it stays as it is, the shared model stays
    /// not ready (so nothing is written), and it is read again.
    fn unread(&mut self, error: String, wall: f64) {
        self.restore = Restore::Unread;
        self.late = true;
        self.reread_at = wall + REREAD_EVERY;
        if self.read_error.as_ref() != Some(&error) {
            self.failures += 1;
        }
        self.read_error = Some(error);
    }
    fn reread(&mut self) {
        if !self.rereading && self.send(Work::Reread) {
            self.rereading = true;
        }
    }
    /// The file can be neither used nor moved: protected for this run.
    fn read_failed(&mut self, error: String) {
        self.model.restore_failed();
        self.read_error = Some(error);
        self.failures += 1;
    }
    fn write_failed(&mut self, error: String) {
        self.write_error = Some(error);
        self.failures += 1;
    }
    /// The session is closing: save everything left. (The session's
    /// lifecycle has ended by then; a record on its own closes its own.)
    pub fn flush(&mut self, host: &Host, wall: f64) {
        self.session.close();
        self.observe(host, wall);
    }
    /// Save admitted changes now while keeping this owner open for later edits.
    pub fn save(&mut self, host: &Host, wall: f64) {
        self.observe(host, wall);
        // A held loop is set aside only when the player asks (retry).
        let held = matches!(self.restore, Restore::Held(_) | Restore::SettingAside(_));
        if matches!(self.restore, Restore::Unread)
            || (self.write_error.is_some() && self.read_error.is_none() && !held)
        {
            self.retry(wall);
        }
        if self.deadline.is_some() {
            self.deadline = Some(wall);
        }
    }
    /// Retry saving. Over a held loop this is the player keeping what they
    /// played: the saved file is set aside first, then autosave runs.
    pub fn retry(&mut self, wall: f64) {
        if self.discarded() || self.thread_life != Thread::Running {
            return;
        }
        if matches!(self.restore, Restore::Held(_)) {
            if self
                .tx
                .as_ref()
                .is_some_and(|tx| tx.try_send(Work::SetAside).is_ok())
            {
                self.write_error = None;
                let Restore::Held(record) =
                    std::mem::replace(&mut self.restore, Restore::Done { restored: false })
                else {
                    unreachable!()
                };
                self.restore = Restore::SettingAside(record);
            }
            return;
        }
        if matches!(self.restore, Restore::Unread) {
            self.reread();
            return;
        }
        if self.read_error.is_none() {
            self.write_error = None;
            self.changed(wall);
            self.deadline = Some(wall);
        }
    }
    /// Close without saving: the session lifecycle's one discard (every
    /// record of the session reads it), and this record drops what waits.
    pub fn discard(&mut self) {
        if self.thread_life == Thread::Running {
            self.session.discard_unsaved();
        }
        self.drop_unsaved();
    }
    fn drop_unsaved(&mut self) {
        self.deadline = None;
        self.model.timer_installed(false);
        self.captures.clear();
    }
    fn pending(&self) -> bool {
        matches!(self.restore, Restore::Reading | Restore::SettingAside(_) | Restore::Refused)
            || self.rereading
            || self.deadline.is_some()
            || !self.captures.is_empty()
            || self.preparing.is_some()
            || !self.admitted.is_empty()
            || self.writing.is_some()
    }
    pub fn status(&self) -> StorageStatus {
        let error = self
            .read_error
            .clone()
            .or_else(|| self.write_error.clone())
            .or_else(|| matches!(self.restore, Restore::Held(_)).then(|| HELD.to_owned()));
        let pending = self.pending();
        let unsaved = self.changed_since_start && self.saved != Some(self.latest.key);
        StorageStatus {
            label: if matches!(self.restore, Restore::Unread) {
                NOT_READ
            } else if error.is_some() {
                "Not saved"
            } else if self.reading() {
                if self.kind == RecordKind::Loop {
                    "Loading loop…"
                } else {
                    "Loading preferences…"
                }
            } else if pending {
                "Saving…"
            } else if self.restored() || self.written > 0 {
                "Saved locally"
            } else {
                "Autosave on"
            },
            error,
            notice: self.notice.clone(),
            loading: self.reading(),
            pending,
            needs_decision: self.closing()
                && !self.discarded()
                && self.thread_life == Thread::Running
                && unsaved
                && !pending,
            can_retry: self.read_error.is_none() || matches!(self.restore, Restore::Unread),
        }
    }
    /// One turn of the session's saved records: preferences first, the
    /// loop once they have loaded (a song restores over its preferences).
    pub fn pump_records(records: &mut [Self], host: &mut Host, wall: f64) {
        let mut preferences_loading = false;
        for storage in records {
            if storage.kind == RecordKind::Loop && preferences_loading {
                continue;
            }
            storage.pump(host, wall);
            if storage.kind == RecordKind::Preferences {
                preferences_loading = storage.status().loading;
            }
        }
    }
    /// Let the stock suite take over the old selection and song
    /// ([`Host::adopt_suite`], on the library's next pump) once every saved
    /// record has been read and restored. Adopting earlier changes the
    /// selection before the preferences are read, which their restore must
    /// treat as the player's own early edit: it refuses the saved
    /// preferences and then saves the defaults over them. Returns whether
    /// the takeover is now admitted.
    pub fn admit_suite_adoption(records: &[Self], host: &mut Host) -> bool {
        if Self::combined_status(records).loading {
            return false;
        }
        host.enable_suite_adoption();
        true
    }
    pub fn combined_status(records: &[Self]) -> StorageStatus {
        if records.is_empty() {
            return StorageStatus::default();
        }
        let mut combined = StorageStatus {
            label: "Autosave on",
            error: None,
            notice: None,
            loading: false,
            pending: false,
            needs_decision: false,
            can_retry: false,
        };
        let mut saved = false;
        for record in records {
            let status = record.status();
            combined.loading |= status.loading;
            combined.pending |= status.pending;
            combined.needs_decision |= status.needs_decision;
            combined.can_retry |= status.error.is_some() && status.can_retry;
            combined.notice = match (combined.notice.take(), status.notice) {
                (Some(said), Some(more)) => Some(format!("{said}\n{more}")),
                (said, more) => said.or(more),
            };
            if let Some(error) = status.error {
                // A message in the player's words ("Your song …") says
                // which record it is about; any other names its record.
                let named = if error.starts_with("Your ") {
                    error
                } else {
                    format!(
                        "{}: {error}",
                        if record.kind == RecordKind::Loop {
                            "Song"
                        } else {
                            "Preferences"
                        }
                    )
                };
                combined.error = Some(match combined.error.take() {
                    Some(existing) => format!("{existing}\n{named}"),
                    None => named,
                });
            }
            saved |= record.restored() || record.written > 0;
        }
        combined.label = if records.iter().any(|r| matches!(r.restore, Restore::Unread)) {
            NOT_READ
        } else if combined.error.is_some() {
            "Not saved"
        } else if combined.loading {
            "Loading session…"
        } else if combined.pending {
            "Saving…"
        } else if saved {
            "Saved locally"
        } else {
            "Autosave on"
        };
        combined
    }
    pub fn close_if_ready(&mut self) -> bool {
        if self.pending() || self.status().needs_decision {
            return false;
        }
        if self.thread_life == Thread::Joined {
            return true;
        }
        if self.thread.is_none() {
            self.tx = None;
            self.thread_life = Thread::Joined;
            return true;
        }
        // The session is over: nothing is left for a recovery copy to protect.
        if self.thread_life == Thread::Running && self.pass.is_some() {
            if !self.send(Work::Pass(None)) {
                return false;
            }
            self.pass = None;
        }
        if self.thread_life == Thread::Running
            && self
                .tx
                .as_ref()
                .is_some_and(|tx| tx.try_send(Work::Shutdown).is_ok())
        {
            self.thread_life = Thread::Stopping;
        }
        false
    }
    pub fn report(&self) -> Value {
        json!({"enabled":true,"restored":self.restored(),"prepared":self.prepared,"written":self.written,"removed":self.removed,"failures":self.failures,"discarded":self.discarded(),
            "held":matches!(self.restore, Restore::Held(_) | Restore::SettingAside(_)),
            "pending":self.pending(),"queuedTickets":self.model.queued_writes(),"threadJoined":self.thread_life == Thread::Joined,"readError":self.read_error,"writeError":self.write_error,"savedLatest":self.saved==Some(self.latest.key)})
    }
}
impl Drop for Persistence {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn file_worker(
    dir: PathBuf,
    requests: Receiver<Work>,
    replies: mpsc::Sender<Reply>,
    kind: RecordKind,
    defaults: Option<Arc<Preferences>>,
) {
    let mut backend = files::Files::open_record(dir.clone(), kind);
    if kind == RecordKind::Loop && backend.is_ok() && crate::songs::history::interrupted(&dir) {
        let _ = replies.send(Reply::Notice("An interrupted save is available. In Library, choose Version history to restore a copy.".into()));
    }
    let mut base = json!({});
    if !read_record(&backend, kind, defaults.as_deref(), &mut base, &replies) {
        return;
    }
    let mut prepared = BTreeMap::new();
    let mut pass: Option<PathBuf> = None;
    while let Ok(work) = requests.recv() {
        let reply = match work {
            Work::Prepare(capture) => {
                let result = (match &capture.preferences {
                    Some(settings) => files::prepare_preferences(settings, &base)
                        .map(|(bytes, value)| (Some(bytes), Some(value))),
                    None => files::prepare(&capture).map(|bytes| (bytes, None)),
                })
                .map(|save| {
                    prepared.insert(capture.id, save);
                });
                Reply::Prepared {
                    id: capture.id,
                    result,
                }
            }
            Work::Commit { id, ticket } => {
                let result = match prepared.remove(&id) {
                    Some((bytes, preferences)) => backend
                        .as_ref()
                        .map_err(Clone::clone)
                        .and_then(|files| files.commit(bytes.as_deref(), ticket))
                        .inspect(|_| {
                            // Song edits omit the empty-project selection. Merge
                            // them over the last successful save, even if the
                            // player changed instruments since startup.
                            if let Some(value) = preferences {
                                base = value;
                            }
                        }),
                    None => Err("The loop storage lost a prepared save.".into()),
                };
                Reply::Committed { id, ticket, result }
            }
            Work::Pass(copy) => {
                let bytes = copy.map_or(Ok(None), |copy| files::prepare(&copy));
                let kept = bytes.and_then(|bytes| {
                    crate::songs::history::running_pass(&dir, pass.as_deref(), bytes.as_deref())
                });
                if let Ok(kept) = kept {
                    pass = kept;
                }
                continue;
            }
            Work::SetAside => Reply::SetAside(
                backend
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|files| files.set_aside()),
            ),
            Work::Reread => {
                if backend.is_err() {
                    backend = files::Files::open_record(dir.clone(), kind);
                }
                if !read_record(&backend, kind, defaults.as_deref(), &mut base, &replies) {
                    return;
                }
                continue;
            }
            Work::Refuse => Reply::Refused(
                backend
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|files| files.set_unusable_aside()),
            ),
            Work::KeepCopy(what) => {
                match backend.as_ref().map_err(Clone::clone).and_then(|files| files.keep_copy()) {
                    Ok(()) => Reply::Notice(kept(what, "A copy of the file as it was")),
                    Err(error) => {
                        note_native_audio::report!("NOTE could not keep a copy: {error}");
                        Reply::Notice(what.into())
                    }
                }
            }
            Work::Shutdown => {
                let _ = replies.send(Reply::Stopped);
                return;
            }
        };
        if replies.send(reply).is_err() {
            return;
        }
    }
}
/// Read the record and answer. A file that cannot be used is moved aside,
/// so NOTE starts with a working one and saving on; a file that cannot be got
/// at is left alone. False: nobody is listening.
fn read_record(
    backend: &Result<files::Files, String>,
    kind: RecordKind,
    defaults: Option<&Preferences>,
    base: &mut Value,
    replies: &mpsc::Sender<Reply>,
) -> bool {
    use files::ReadError;
    let what = match kind {
        RecordKind::Loop => "Your saved song",
        RecordKind::Preferences => "Your settings",
    };
    let not_now = |error: &str| {
        format!("{what} could not be read just now ({error}). The file has not been touched, nothing is saved over it, and NOTE keeps trying.")
    };
    let read = backend
        .as_ref()
        .map_err(|e| ReadError::Unreadable(e.clone()))
        .and_then(|files| match kind {
            RecordKind::Loop => files.read().map(|r| r.map(Stored::Loop)),
            RecordKind::Preferences => files.read_value().and_then(|record| {
                if let Some(value) = &record {
                    // Only a document that cannot be preferences is refused; a
                    // field that cannot be used goes back to its default.
                    read_preferences(value, &defaults.expect("preference defaults").music).map_err(|error| {
                        if value["schemaVersion"].as_u64().is_some_and(|v| v > note_core::settings::schema_version() as u64) {
                            ReadError::Newer
                        } else {
                            ReadError::Damaged(error)
                        }
                    })?;
                }
                Ok(record.map(Stored::Preferences))
            }),
        });
    let (result, notice) = match read {
        Ok(record) => (Ok(record), None),
        Err(ReadError::Unreadable(error)) => (Err(not_now(&error)), None),
        Err(unusable) => {
            let newer = matches!(unusable, ReadError::Newer);
            if let ReadError::Damaged(why) = &unusable {
                note_native_audio::report!("NOTE set a file aside: {why}");
            }
            let words = match (kind, newer) {
                (RecordKind::Loop, false) => SONG_DAMAGED,
                (RecordKind::Loop, true) => SONG_NEWER,
                (RecordKind::Preferences, false) => SETTINGS_DAMAGED,
                (RecordKind::Preferences, true) => SETTINGS_NEWER,
            };
            match backend.as_ref().map_err(Clone::clone).and_then(|files| files.set_unusable_aside()) {
                Ok(()) => (Ok(None), Some(kept(words, "The file"))),
                Err(error) => (Err(not_now(&error)), None),
            }
        }
    };
    if let Some(notice) = notice {
        if replies.send(Reply::Notice(notice)).is_err() {
            return false;
        }
    }
    if let Ok(Some(Stored::Preferences(value))) = &result {
        *base = value.clone();
    }
    replies.send(Reply::Read(result)).is_ok()
}
