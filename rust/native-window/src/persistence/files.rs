//! File and format services, called exclusively by the storage worker.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
};

pub(super) const FILE_NAME: &str = "current-loop.json";
pub(super) const SETTINGS_FILE_NAME: &str = "settings.json";
pub(super) struct StoredLoop {
    /// Schema and native instrument compatibility are checked by this worker,
    /// including when a user edit makes restoration ineligible later.
    pub data: looper::Document,
    pub bpm: Option<f64>,
    /// The song's mix as stored (`note_core::song_mix`; None: an older song).
    pub mix: Option<Value>,
}
/// Why a saved file was not read. Only what is wrong with the file itself may
/// move it; a failure to get at it says nothing about what it holds.
#[derive(Debug)]
pub(super) enum ReadError {
    /// Damaged, or holding what this NOTE cannot open.
    Damaged(String),
    /// Written by a newer NOTE.
    Newer,
    /// Permission or I/O: the same file may read fine a moment later.
    Unreadable(String),
}
pub(super) struct Files {
    dir: PathBuf,
    _lock: File,
    name: &'static str,
    staging: &'static str,
}
impl Files {
    #[cfg(test)]
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        Self::open_record(dir, RecordKind::Loop)
    }
    pub fn open_record(dir: PathBuf, kind: RecordKind) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let (name, staging, lock_name) = match kind {
            RecordKind::Loop => (FILE_NAME, "current-loop", "current-loop.lock"),
            RecordKind::Preferences => (SETTINGS_FILE_NAME, "settings", "settings.lock"),
        };
        let lock_path = dir.join(lock_name);
        if fs::symlink_metadata(&lock_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("Loop storage lock is a symbolic link.".into());
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|e| format!("Loop storage is already open or unavailable: {e}"))?;
        Ok(Self {
            dir,
            _lock: lock,
            name,
            staging,
        })
    }
    fn target(&self) -> PathBuf {
        self.dir.join(self.name)
    }
    fn check_target(&self) -> Result<(), String> {
        match fs::symlink_metadata(self.target()) {
            Ok(m) if m.file_type().is_symlink() || !m.is_file() => Err(format!(
                "The saved {} path is not a regular file.",
                self.name
            )),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn read(&self) -> Result<Option<StoredLoop>, ReadError> {
        let Some(value) = self.read_value()? else {
            return Ok(None);
        };
        if value["version"]
            .as_f64()
            .is_some_and(|v| v > f64::from(note_core::loop_format::LATEST_VERSION))
        {
            return Err(ReadError::Newer);
        }
        let data: looper::Document =
            note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
                .ok_or_else(|| ReadError::Damaged("The saved loop has an invalid format.".into()))?
                .into();
        Host::validate_loop_document(&data).map_err(ReadError::Damaged)?;
        let bpm = value["bpm"]
            .as_f64()
            .filter(|n| n.is_finite() && (40.0..=220.0).contains(n));
        let mix = value.get("mix").filter(|m| m.is_object()).cloned();
        Ok(Some(StoredLoop { data, bpm, mix }))
    }
    pub fn read_value(&self) -> Result<Option<Value>, ReadError> {
        let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        match fs::symlink_metadata(self.target()) {
            Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
                return Err(ReadError::Damaged(format!(
                    "The saved {} path is not a regular file.",
                    self.name
                )))
            }
            Ok(_) => (),
            Err(e) if gone(&e) => return Ok(None),
            Err(e) => return Err(ReadError::Unreadable(e.to_string())),
        }
        let file = match File::open(self.target()) {
            Ok(file) => file,
            Err(e) if gone(&e) => return Ok(None),
            Err(e) => return Err(ReadError::Unreadable(e.to_string())),
        };
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| ReadError::Unreadable(e.to_string()))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(ReadError::Damaged(format!(
                "The saved {} exceeds the native file size limit.",
                self.name
            )));
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|e| {
            ReadError::Damaged(format!("The saved {} could not be read: {e}", self.name))
        })?;
        Ok(Some(value))
    }
    pub fn commit(&self, bytes: Option<&[u8]>, ticket: u32) -> Result<Option<String>, String> {
        // The loop file's other writer (the songs) moves it under the same lock.
        let _files = (self.name == FILE_NAME).then(super::loop_file_lock);
        self.check_target()?;
        // A version folder problem must not prevent the primary save.
        let history = if self.name == FILE_NAME {
            crate::songs::history::checkpoint(&self.dir, bytes)
        } else {
            Ok(None)
        };
        let save = || -> Result<(), String> {
            let Some(bytes) = bytes else {
                // An emptied loop (Clear all) never deletes the song's file: it
                // moves aside under songs/cleared/, recoverable.
                return self.move_aside(crate::songs::CLEARED, &ticket.to_string());
            };
            let staging = self.dir.join(format!(
                ".{}.{}.{}.tmp",
                self.staging,
                std::process::id(),
                ticket
            ));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            // A collision is preserved; only a file this call created is cleaned up.
            let mut file = options.open(&staging).map_err(|e| e.to_string())?;
            let prepared = file.write_all(bytes).and_then(|_| file.sync_all());
            drop(file);
            let result = prepared.and_then(|_| fs::rename(&staging, self.target()));
            if result.is_err() {
                let _ = fs::remove_file(&staging);
            }
            result.map_err(|e| e.to_string())
        };
        save()?;
        if let Ok(dir) = File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        let recorded = history.and_then(|v| v.map_or(Ok(()), |snapshot| snapshot.published()));
        Ok(recorded
            .err()
            .map(|error| format!("Song saved. Version history could not be updated. {error}")))
    }
}

impl Files {
    /// A saved loop the player chose not to restore (it was held while they
    /// played): kept under songs/cleared/, never removed.
    pub fn set_aside(&self) -> Result<(), String> {
        let _files = (self.name == FILE_NAME).then(super::loop_file_lock);
        self.check_target()?;
        self.move_aside(crate::songs::CLEARED, "unrestored")
    }
    /// A file that cannot be used, moved out of the way of the next save and
    /// kept under songs/unreadable/ (whatever it is, a link included).
    pub fn set_unusable_aside(&self) -> Result<(), String> {
        let _files = (self.name == FILE_NAME).then(super::loop_file_lock);
        self.move_aside(crate::songs::UNREADABLE, "kept")
    }
    /// A copy of the file as it is, before a save replaces what could not be
    /// restored from it.
    pub fn keep_copy(&self) -> Result<(), String> {
        let _files = (self.name == FILE_NAME).then(super::loop_file_lock);
        self.check_target()?;
        if !self.target().exists() {
            return Ok(());
        }
        let to = self.aside_path(crate::songs::UNREADABLE, "as-it-was")?;
        fs::copy(self.target(), to).map(|_| ()).map_err(|e| e.to_string())
    }
    fn aside_path(&self, folder: &str, tag: &str) -> Result<PathBuf, String> {
        let aside = self.dir.join(crate::songs::DIR).join(folder);
        fs::create_dir_all(&aside).map_err(|e| e.to_string())?;
        Ok(aside.join(format!(
            "{}-{}-{tag}.json",
            self.staging,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        )))
    }
    /// Move the file under songs/`folder`/ (call with the loop file's lock).
    fn move_aside(&self, folder: &str, tag: &str) -> Result<(), String> {
        if fs::symlink_metadata(self.target()).is_err() {
            return Ok(());
        }
        let to = self.aside_path(folder, tag)?;
        match fs::rename(self.target(), to) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The song as it is saved and as the page reads it: the shared rule
/// (`note_core::song_control::public_document`), which the browser's song
/// control uses too.
pub(super) fn public_document(
    doc: &looper::Document,
) -> Result<note_core::loop_format::LoopData, String> {
    note_core::song_control::public_document(doc)
}
/// A save the writer refuses, in the player's words: what happened, that
/// the song on disk is the last good one, and what happens next. (The
/// looper never holds a song the reader refuses: a refusal here is a bug
/// and the property tests in `looper/track_count_tests.rs` keep the two
/// agreeing; the player is still told plainly, once.)
pub(super) const UNSAVABLE: &str = "Your latest change could not be saved. Your song is safe as it was last saved, and NOTE tries again with your next change.";
pub(super) const TOO_BIG: &str = "Your song is too big to save. It is safe as it was last saved; remove some parts or takes and NOTE saves it again.";
pub(super) fn prepare(capture: &Capture) -> Result<Option<Vec<u8>>, String> {
    let Some(doc) = capture.document.as_ref() else {
        return Ok(None);
    };
    let mut value = serde_json::to_value(public_document(doc)?).map_err(|e| e.to_string())?;
    value["bpm"] = json!(capture.tempo);
    // The song's mix travels with it (beside `bpm`, outside the undoable
    // document): older builds ignore it.
    if let Some(mix) = &capture.mix {
        value["mix"] = (**mix).clone();
    }
    value["savedAt"] = json!(capture.saved_at);
    if note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT).is_none() {
        return Err(UNSAVABLE.into());
    }
    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(TOO_BIG.into());
    }
    Ok(Some(bytes))
}
pub(super) fn prepare_preferences(
    settings: &Preferences,
    base: &Value,
) -> Result<(Vec<u8>, Value), String> {
    let mut value = settings.music.merge(base.clone())?;
    if !settings.positions.is_empty() {
        value["instrumentPositions"] = json!(settings.positions);
    }
    // The shared preferences store a legacy built-in id. Remember a
    // desktop suite selection even if none of its controls have moved.
    if let Some(selected) = &settings.selected {
        if !settings.positions.is_empty() || note_native_audio::note_instrument::is_suite_id(selected) {
            value["positionInstrument"] = json!(selected);
        }
    }
    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("Preferences exceed the native file size limit.".into());
    }
    Ok((bytes, value))
}
