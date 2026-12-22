//! The desktop library folder, the seam with the app (capture plan,
//! decision 7). The layout and every rule about it are the library's own
//! (`note_instrument::library`), shared with the app's loader and the
//! capture fitter:
//!
//! ```text
//! <root>/instruments/<id>/definition.json      note.instrument/1
//!                        /samples/*.wav         file zones
//!                        /capture.json          the capture and fit report
//!                        /attitude.json         note.character/1, replaces the field
//!                        /environment.json      note.character/1, replaces the field
//!                        /<impulses>.wav        impulse files the chain names
//! <root>/characters/<id>.json                   standalone note.character/1
//! ```
//!
//! - **Playable**: what the server writes is checked first with the app's
//!   own check (`library::check`), on the documents and recordings it is
//!   about to write; every instrument it reads is checked the same way
//!   (`check_folder`). So a tool never reports success for a folder the
//!   app refuses, and the errors are the app's, with their JSON paths.
//! - **Writes** are atomic: bytes go to a hidden `.<name>.note-mcp-*.tmp`
//!   beside the target (the app's watcher skips dot files and `.tmp`), are
//!   synced, then renamed over the target, so a reader never sees half a
//!   file. Recordings are written first, `definition.json` last.
//! - **Links** follow the library's rule: the root, `instruments/`,
//!   `characters/` and each `instruments/<id>/` may be symbolic links (a
//!   library or an instrument on an external drive) and are followed;
//!   inside an instrument folder links are refused, for reads and writes.
//!   Ids follow the format's rule and file names come from a validated
//!   definition, so nothing names a path outside the library.
//! - **Removed and replaced** things go to the Mac's Trash (`discard`): an
//!   instrument's folder, a chain or a character another takes the id of,
//!   and an instrument as it was before the first change in place this
//!   server makes to it (`keep_instrument`).
//! - **Staging** (a capture's folder before it is published) lives in
//!   `instruments/.note-mcp-staging/<pid>-<n>/`, each holding a lock its
//!   server keeps while it runs, so one server never removes another live
//!   server's staging folder.
use crate::error::{ToolError, ToolResult};
use note_instrument::library::{self as shared, Candidate, Limits, Memory, Rejection};
pub use note_instrument::library::{field_file, ATTITUDE, CAPTURE, DEFINITION, ENVIRONMENT};
use note_instrument::{compile, compile_character};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
/// A hidden folder inside `instruments/` the app ignores.
pub const STAGING: &str = ".note-mcp-staging";
/// What a refused id says about replacing what has it.
pub const REPLACE: &str = "give overwrite true to replace it (the old one goes to the Mac's Trash), or use another id";

fn unique() -> String {
    shared::unique()
}

/// Names the app skips: dot files (AppleDouble, `.DS_Store`, a writer's
/// temporary files) and editor or writer leftovers.
pub fn hidden(name: &str) -> bool {
    shared::hidden_file(name)
}

/// The app's refusal as a tool error: the first problem's file, JSON path
/// and message, and every problem in the details.
pub fn refusal(r: &Rejection) -> ToolError {
    let first = r.first();
    let mut e = ToolError::new(first.message.clone());
    e.path = first.path.clone();
    e.document = Some(first.file.clone());
    e.with(json!({
        "app_refuses": true,
        "issues": r.issues.iter().map(|i| json!({"in": i.file, "path": i.path, "message": i.message})).collect::<Vec<_>>(),
    }))
}

/// A held staging folder: its lock is released when this drops (the
/// owner removes the folder).
#[derive(Debug)]
pub struct Staging {
    pub dir: PathBuf,
    lock: std::fs::File,
}
impl Drop for Staging {
    fn drop(&mut self) {
        // A duplicate descriptor (e.g. during a concurrent fork) may outlive
        // this object. Release the lock when our capture ends, not on last close.
        let _ = self.lock.unlock();
    }
}
const STAGING_LOCK: &str = ".lock";

/// What an instrument id names.
#[derive(Clone, Debug)]
pub enum Resolved {
    /// Read-only: one of the nine built-ins, or (`stock`) one of the stock
    /// suite the app's Sound panel shows under System (`note-piano`, ...),
    /// which the app plays as a definition (a live plan), not a built-in
    /// voice.
    Builtin {
        source: &'static str,
        stock: bool,
    },
    Library {
        folder: PathBuf,
        /// `definition.json` as written.
        source: String,
        /// What the app plays: the definition with the folder's
        /// `attitude.json` / `environment.json` applied.
        effective: String,
    },
}
impl Resolved {
    pub fn effective(&self) -> &str {
        match self {
            Self::Builtin { source, .. } => source,
            Self::Library { effective, .. } => effective,
        }
    }
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::Builtin { .. } => None,
            Self::Library { folder, .. } => Some(folder),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Library {
    pub root: PathBuf,
    pub instruments: PathBuf,
    pub characters: PathBuf,
    json_bytes: usize,
    /// A folder that stands in for the Mac's Trash (tests).
    trash: Option<PathBuf>,
    /// The instruments whose version from before this server's first change
    /// is in the Trash, or that it made itself.
    kept: Arc<Mutex<HashSet<String>>>,
}

impl Library {
    pub fn new(root: &Path, json_bytes: usize, trash: Option<PathBuf>) -> Self {
        // Writes are checked against the root itself; a root given as a
        // link (the user's choice) is followed once, here.
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        Self {
            instruments: root.join("instruments"),
            characters: root.join("characters"),
            root,
            json_bytes,
            trash,
            kept: Arc::default(),
        }
    }

    // ------------------------------------------------------------ paths

    /// A library instrument id: the format's rule, and not a built-in's.
    pub fn check_instrument_id(id: &str, argument: &str) -> ToolResult<()> {
        if !note_instrument::set::valid_id(id) {
            return Err(ToolError::arg(
                argument,
                format!(
                    "'{id}' is not an instrument id (1-64 characters of a-z, 0-9, _ and -, \
                     starting with a letter)"
                ),
            ));
        }
        if note_instrument::set::is_builtin(id) || note_instrument::is_suite_id(id) {
            return Err(ToolError::arg(
                argument,
                format!("'{id}' is a built-in instrument; library instruments take another id"),
            ));
        }
        Ok(())
    }
    pub fn instrument_dir(&self, id: &str) -> PathBuf {
        self.instruments.join(id)
    }

    /// `dir` (under the root), created if missing. The library's link
    /// rule: `instruments/`, `characters/` and `instruments/<id>/` may be
    /// links (followed); every other component must be a real directory.
    pub fn ensure_dir(&self, dir: &Path) -> ToolResult<PathBuf> {
        let rel = dir.strip_prefix(&self.root).map_err(|_| {
            ToolError::new(format!(
                "{} is outside the library {}",
                dir.display(),
                self.root.display()
            ))
        })?;
        std::fs::create_dir_all(&self.root)
            .map_err(|e| ToolError::new(format!("{}: {e}", self.root.display())))?;
        let mut path = self.root.clone();
        let parts: Vec<Component> = rel.components().collect();
        for (depth, part) in parts.iter().enumerate() {
            let Component::Normal(name) = part else {
                return Err(ToolError::new(format!(
                    "{} is not a plain path inside the library",
                    dir.display()
                )));
            };
            path.push(name);
            let linkable = depth == 0
                || (depth == 1 && parts[0] == Component::Normal(shared::INSTRUMENTS.as_ref()));
            match std::fs::symlink_metadata(&path) {
                Ok(m) if m.file_type().is_symlink() && !linkable => {
                    return Err(ToolError::new(format!(
                        "{} is a symbolic link; inside an instrument folder the server does not \
                         write through links (link the whole instrument folder instead)",
                        path.display()
                    )))
                }
                Ok(m) if m.file_type().is_symlink() && !path.is_dir() => {
                    return Err(ToolError::new(format!(
                        "{} is a link to something that is not a folder",
                        path.display()
                    )))
                }
                Ok(m) if !m.is_dir() && !m.file_type().is_symlink() => {
                    return Err(ToolError::new(format!(
                        "{} is a file, not a folder",
                        path.display()
                    )))
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::create_dir(&path)
                        .or_else(|e| {
                            if e.kind() == std::io::ErrorKind::AlreadyExists {
                                Ok(())
                            } else {
                                Err(e)
                            }
                        })
                        .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?;
                }
                Err(e) => return Err(ToolError::new(format!("{}: {e}", path.display()))),
            }
        }
        Ok(path)
    }

    fn refuse_link(path: &Path) -> ToolResult<()> {
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(ToolError::new(format!(
                "{} is a symbolic link; the server does not read or write through links",
                path.display()
            )));
        }
        Ok(())
    }

    /// Write `bytes` to `dir/rel` atomically (temporary file, sync,
    /// rename). `rel` is relative and plain (`samples/c4.wav`).
    pub fn write_atomic(&self, dir: &Path, rel: &str, bytes: &[u8]) -> ToolResult<PathBuf> {
        self.write(dir, rel, bytes, |_| Ok(()))
    }
    /// As `write_atomic`, and a file it replaces goes to the Trash. When it
    /// cannot, nothing is written.
    pub fn write_replacing(&self, dir: &Path, rel: &str, bytes: &[u8]) -> ToolResult<PathBuf> {
        self.write(dir, rel, bytes, |old| if old.exists() { self.discard(old) } else { Ok(()) })
    }
    fn write(
        &self,
        dir: &Path,
        rel: &str,
        bytes: &[u8],
        make_way: impl FnOnce(&Path) -> ToolResult<()>,
    ) -> ToolResult<PathBuf> {
        let rel_path = Path::new(rel);
        if rel.is_empty()
            || rel_path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || rel.split('/').any(hidden)
        {
            return Err(ToolError::new(format!(
                "'{rel}' is not a plain relative file name (no '..', no leading '/', no hidden \
                 names)"
            )));
        }
        let target = dir.join(rel_path);
        let parent = self.ensure_dir(target.parent().expect("a file has a parent"))?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .expect("checked name");
        let target = parent.join(name);
        Self::refuse_link(&target)?;
        let temp = parent.join(format!(".{name}.note-mcp-{}.tmp", unique()));
        let io = |e: std::io::Error| ToolError::new(format!("{}: {e}", target.display()));
        let result = (|| -> ToolResult<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&temp).map_err(io)?;
            f.write_all(bytes).and_then(|()| f.sync_all()).map_err(io)?;
            drop(f);
            make_way(&target)?;
            std::fs::rename(&temp, &target).map_err(io)
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
        Ok(target)
    }

    /// Move `path` to the Mac's Trash.
    fn discard(&self, path: &Path) -> ToolResult<()> {
        note_native_audio::trash::move_to_trash(path, self.trash.as_deref()).map_err(|e| {
            ToolError::new(format!("{} was not changed: it could not go to the Trash ({e})", path.display()))
        })
    }
    /// Put a copy of library instrument `id` as it is into the Trash, before
    /// it is replaced: its own folder never leaves its place, so the app goes
    /// on playing it. Nothing to do for an id that is free.
    pub fn keep_instrument(&self, id: &str) -> ToolResult<()> {
        let folder = self.instrument_dir(id);
        if folder.join(DEFINITION).is_file() {
            let staging = self.staging()?;
            let copy = staging.dir.join(id);
            let kept = Self::files(&folder)
                .iter()
                .try_for_each(|(rel, _)| {
                    let to = copy.join(rel);
                    std::fs::create_dir_all(to.parent().expect("a file has a parent"))?;
                    std::fs::copy(folder.join(rel), to).map(|_| ())
                })
                .map_err(|e| ToolError::new(format!("{}: {e}", folder.display())))
                .and_then(|()| self.discard(&copy));
            let _ = std::fs::remove_dir_all(&staging.dir);
            kept?;
        }
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned());
        Ok(())
    }
    /// `keep_instrument`, before the first change in place only: later ones
    /// are steps of the same work.
    pub fn keep_instrument_once(&self, id: &str) -> ToolResult<()> {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner()).contains(id);
        if kept { Ok(()) } else { self.keep_instrument(id) }
    }

    /// Read a library text file (a definition or a character) of at most
    /// the JSON limit; `None` when it does not exist.
    pub fn read_text(&self, path: &Path) -> ToolResult<Option<String>> {
        Self::refuse_link(path)?;
        let meta = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(ToolError::new(format!("{}: {e}", path.display()))),
        };
        if meta.len() > self.json_bytes as u64 {
            return Err(ToolError::new(format!(
                "{} is {} bytes; documents are read up to {} bytes",
                path.display(),
                meta.len(),
                self.json_bytes
            )));
        }
        std::fs::read_to_string(path)
            .map(Some)
            .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))
    }

    /// The files in a folder (relative paths, sizes) as the app sees them:
    /// hidden names and links skipped, as deep as a definition's paths go,
    /// sorted.
    pub fn files(dir: &Path) -> Vec<(String, u64)> {
        shared::walk(dir)
            .into_iter()
            .map(|f| (f.path, f.bytes))
            .collect()
    }

    // ------------------------------------------------------ instruments

    /// The folder characters as written: `attitude.json`, `environment.json`
    /// (links refused).
    pub fn folder_characters(folder: &Path) -> ToolResult<(Option<String>, Option<String>)> {
        let read = |file: &str| shared::read_json(folder, file).map_err(|r| refusal(&r));
        Ok((read(ATTITUDE)?, read(ENVIRONMENT)?))
    }

    /// Would the app play `candidate` in `folder`, with the recordings in
    /// `uploads` over what the folder holds? The app's own check, run
    /// before anything is written.
    pub fn check_candidate(
        folder: &Path,
        candidate: &Candidate,
        uploads: &[(&str, &[u8])],
    ) -> ToolResult<shared::Playable> {
        let disk = shared::Disk(folder);
        let files = Memory {
            files: uploads.to_vec(),
            base: Some(&disk),
        };
        shared::check(candidate, &files, Limits::DEFAULT).map_err(|r| refusal(&r))
    }

    /// A built-in or library instrument by id. A library instrument is
    /// checked as the app checks it, so what resolves is what plays.
    pub fn resolve(&self, id: &str, argument: &str) -> ToolResult<Resolved> {
        if let Some(source) = note_instrument::bundled(id) {
            return Ok(Resolved::Builtin { source, stock: false });
        }
        if let Some(source) = note_instrument::suite(id) {
            return Ok(Resolved::Builtin { source, stock: true });
        }
        Self::check_instrument_id(id, argument)?;
        let folder = self.instrument_dir(id);
        if !folder.is_dir() {
            return Err(ToolError::arg(
                argument,
                format!(
                    "no instrument '{id}': not a built-in and not in the library ({})",
                    self.instruments.display()
                ),
            ));
        }
        let playable = shared::check_folder(&folder, Limits::DEFAULT).map_err(|r| refusal(&r))?;
        Ok(Resolved::Library {
            folder,
            source: playable.source,
            effective: playable.effective,
        })
    }

    /// Every library instrument folder, valid or not, as listed.
    pub fn list_instruments(&self) -> Vec<Value> {
        shared::instrument_folders(&self.instruments)
            .into_iter()
            .map(|(id, _)| id)
            .map(|id| match self.resolve(&id, "id") {
                Ok(r) => {
                    let compiled = compile(r.effective()).expect("resolved definitions compile");
                    let folder = r.folder().expect("library").to_path_buf();
                    let files = Self::files(&folder);
                    let mut v = info(&compiled, false);
                    v["status"] = json!("valid");
                    v["linked"] = json!(std::fs::symlink_metadata(&folder)
                        .is_ok_and(|m| m.file_type().is_symlink()));
                    v["folder"] = json!(folder.display().to_string());
                    v["files"] = json!(files.len());
                    v["bytes"] = json!(files.iter().map(|f| f.1).sum::<u64>());
                    v["captured"] = json!(folder.join(CAPTURE).is_file());
                    v["folder_characters"] = json!([ATTITUDE, ENVIRONMENT]
                        .iter()
                        .filter(|f| folder.join(f).is_file())
                        .collect::<Vec<_>>());
                    v["app"] = library_listing(&compiled);
                    v["live"] = live_status(&self.root, &id);
                    v
                }
                Err(e) => json!({
                    "id": id,
                    "builtin": false,
                    "status": "invalid",
                    "folder": self.instrument_dir(&id).display().to_string(),
                    "problem": e.to_json()["error"],
                }),
            })
            .collect()
    }

    /// Move an instrument's folder to the Trash.
    pub fn remove_instrument(&self, id: &str) -> ToolResult<()> {
        Self::check_instrument_id(id, "id")?;
        let folder = self.instrument_dir(id);
        // A linked instrument folder (an instrument on another drive) moves
        // as the link: its files stay where they are.
        match std::fs::symlink_metadata(&folder) {
            Ok(m) if m.is_dir() || (m.file_type().is_symlink() && folder.is_dir()) => {}
            _ => {
                return Err(ToolError::arg(
                    "id",
                    format!("no library instrument '{id}'"),
                ))
            }
        }
        self.discard(&folder)
    }

    /// A fresh hidden staging folder inside `instruments/` (same volume,
    /// so its files rename into place), locked for as long as the returned
    /// [`Staging`] lives.
    pub fn staging(&self) -> ToolResult<Staging> {
        let dir = self.ensure_dir(&self.instruments.join(STAGING).join(unique()))?;
        // Publish the lock only after we hold it. Until then a new folder
        // follows the grace period for folders without a lock.
        let pending = dir.join(".lock-pending");
        let lock = std::fs::File::create_new(&pending)
            .map_err(|e| ToolError::new(format!("{}: {e}", dir.display())))?;
        lock.try_lock()
            .map_err(|e| ToolError::new(format!("{}: cannot lock: {e}", dir.display())))?;
        std::fs::rename(&pending, dir.join(STAGING_LOCK))
            .map_err(|e| ToolError::new(format!("{}: {e}", dir.display())))?;
        Ok(Staging { dir, lock })
    }
    /// Remove staging folders no live server holds: a folder whose lock
    /// can be taken was left by a server that is gone. A folder without a
    /// lock (one being created, or an older server's) goes after an hour.
    pub fn clean_staging(&self) {
        let root = self.instruments.join(STAGING);
        let Ok(entries) = std::fs::read_dir(&root) else {
            return;
        };
        let hour = std::time::Duration::from_secs(3600);
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            let old = meta
                .modified()
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|age| age > hour);
            if !meta.is_dir() {
                if old {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            let _guard = match std::fs::File::open(path.join(STAGING_LOCK)) {
                Ok(lock) if lock.try_lock().is_ok() => Some(lock),
                Err(e) if old && e.kind() == std::io::ErrorKind::NotFound => None,
                _ => continue,
            };
            let _ = std::fs::remove_dir_all(&path);
        }
    }

    /// Move a staged instrument folder (`staged`, as the capture fitter
    /// wrote it, named for `id`) into `instruments/<id>/`. The staged folder
    /// is checked as the app checks it first. Files move by rename,
    /// `definition.json` last; each file it replaces is moved aside first,
    /// so when a move fails every new file is taken out and every old one
    /// put back: the previous version stays whole. Old recordings and
    /// capture files the new version no longer has are removed once it is
    /// in place.
    pub fn publish(&self, staged: &Path, id: &str) -> ToolResult<Vec<String>> {
        shared::check_folder(staged, Limits::DEFAULT).map_err(|r| refusal(&r))?;
        let target = self.ensure_dir(&self.instrument_dir(id))?;
        let before: Vec<String> = Self::files(&target).into_iter().map(|f| f.0).collect();
        let mut files: Vec<String> = Self::files(staged).into_iter().map(|f| f.0).collect();
        files.sort_by_key(|f| f == DEFINITION);
        // Hidden and in the target folder: the app skips it, and it is on
        // the target's volume (which may be another drive).
        let aside = target.join(format!(".note-mcp-previous-{}", unique()));
        let mut moved: Vec<&String> = Vec::new();
        let mut placed: Vec<&String> = Vec::new();
        let result = (|| -> ToolResult<()> {
            for rel in &files {
                let to = target.join(rel);
                self.ensure_dir(to.parent().expect("a file has a parent"))?;
                Self::refuse_link(&to)?;
                let io = |e: std::io::Error| ToolError::new(format!("{}: {e}", to.display()));
                if to.is_file() {
                    let keep = aside.join(rel);
                    std::fs::create_dir_all(keep.parent().expect("a file has a parent"))
                        .map_err(io)?;
                    std::fs::rename(&to, &keep).map_err(io)?;
                    moved.push(rel);
                }
                shared::move_file(&staged.join(rel), &to).map_err(io)?;
                placed.push(rel);
            }
            Ok(())
        })();
        if let Err(e) = result {
            for rel in placed.iter().rev() {
                let _ = std::fs::remove_file(target.join(rel));
            }
            for rel in moved {
                let _ = std::fs::rename(aside.join(rel), target.join(rel));
            }
            let _ = std::fs::remove_dir_all(&aside);
            return Err(e.with(json!({"previous_version": "kept"})));
        }
        let _ = std::fs::remove_dir_all(&aside);
        for old in before.iter().filter(|f| !files.contains(f)) {
            let ours = old.starts_with("samples/")
                || [ATTITUDE, ENVIRONMENT, CAPTURE, "summary.txt", "room-ir.wav"]
                    .contains(&old.as_str());
            if ours {
                let _ = std::fs::remove_file(target.join(old));
            }
        }
        Ok(files)
    }

    /// Copy a library instrument's files (all but `skip`) into another
    /// instrument folder, atomically per file.
    pub fn copy_files(&self, from: &Path, to: &Path, skip: &[&str]) -> ToolResult<Vec<String>> {
        let mut copied = Vec::new();
        for (rel, _) in Self::files(from) {
            if skip.contains(&rel.as_str()) {
                continue;
            }
            let bytes = std::fs::read(from.join(&rel))
                .map_err(|e| ToolError::new(format!("{}: {e}", from.join(&rel).display())))?;
            self.write_atomic(to, &rel, &bytes)?;
            copied.push(rel);
        }
        Ok(copied)
    }

    // ------------------------------------------------------- characters

    pub fn character_path(&self, id: &str) -> PathBuf {
        self.characters.join(format!("{id}.json"))
    }
    /// A shipped or library character's JSON and where it came from.
    pub fn character(&self, id: &str, argument: &str) -> ToolResult<(String, &'static str)> {
        if let Some(source) = note_instrument::chain::character(id) {
            return Ok((source.to_owned(), "shipped"));
        }
        if !note_instrument::set::valid_id(id) {
            return Err(ToolError::arg(
                argument,
                format!("'{id}' is not a character id"),
            ));
        }
        match self.read_text(&self.character_path(id))? {
            Some(text) => Ok((text, "library")),
            None => Err(ToolError::arg(
                argument,
                format!(
                    "no character '{id}' (shipped or in {})",
                    self.characters.display()
                ),
            )),
        }
    }
    pub fn list_characters(&self) -> Vec<Value> {
        let mut out: Vec<Value> = note_instrument::chain::CHARACTERS
            .iter()
            .map(|(_, source)| character_info(source, "shipped"))
            .collect();
        let mut names: Vec<String> = std::fs::read_dir(&self.characters)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !hidden(n) && n.ends_with(".json"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            let id = name.trim_end_matches(".json");
            match self.read_text(&self.characters.join(&name)) {
                // The app's rule for a standalone character.
                Ok(Some(text)) => match shared::check_character(&name, &text) {
                    Ok(_) => out.push(character_info(&text, "library")),
                    Err(issue) => out.push(json!({"id": id, "origin": "library", "status": "invalid",
                        "problem": {"message": issue.message, "path": issue.path, "in": issue.file}})),
                },
                Ok(None) => {}
                Err(e) => out.push(json!({"id": id, "origin": "library", "status": "invalid",
                                          "problem": e.to_json()["error"]})),
            }
        }
        out
    }
}

/// What an instrument says about itself, in the three fields.
/// Where the app shows the built-in or stock instrument `id`, by the name
/// it shows it under, read from the suite (`note_instrument::SUITE`, the
/// Sound panel's System folder on the desktop, in its order) and the
/// old-id table (`note_instrument::MIGRATIONS`: an old built-in is not
/// shown; a song or a pick naming it opens on a stock instrument at a
/// pad position).
pub fn app_listing(id: &str) -> Value {
    let stock_name = |id: &str| {
        note_instrument::suite(id)
            .and_then(|s| compile(s).ok())
            .map(|c| c.metadata().name.clone())
    };
    if let Some(position) = note_instrument::suite_position(id) {
        return json!({
            "shown": true,
            "name": stock_name(id),
            "where": "the Sound panel's System folder (the stock instruments), desktop app",
            "position": position + 1,
        });
    }
    if note_instrument::bundled(id).is_some() {
        let opens = note_instrument::MIGRATIONS.iter().find(|m| m.from == id).map(|m| {
            json!({
                "id": m.to,
                "name": stock_name(m.to),
                "pad": m.controls.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(),
            })
        });
        return json!({
            "shown": false,
            "name": Value::Null,
            "note": match &opens {
                Some(o) => format!(
                    "not in the desktop app's Sound panel: anything naming '{id}' opens on the stock {} ({}) near its sound; tell the person to pick {}",
                    o["name"].as_str().unwrap_or("?"), o["id"].as_str().unwrap_or("?"), o["name"].as_str().unwrap_or("?")
                ),
                None => format!("not in the desktop app's Sound panel; it still plays wherever something names '{id}'"),
            },
            "opens_as": opens,
        });
    }
    Value::Null
}

/// Where the app lists a library instrument: by its own name, in the
/// Sound panel's Builder folder (what an assistant builds: `origin`
/// builder) or Custom (recordings and imports).
pub fn library_listing(compiled: &note_instrument::CompiledInstrument) -> Value {
    let builder = compiled.metadata().origin == note_instrument::Origin::Builder;
    json!({
        "shown": true,
        "name": compiled.metadata().name,
        "where": if builder { "the Sound panel's Builder folder, desktop app" } else { "the Sound panel's Custom folder, desktop app" },
    })
}

/// The running app's live state file in the library root (the desktop
/// app writes it: docs/library/LIVE-STATUS.md).
pub const LIVE_STATUS_FILE: &str = "library-status.json";

/// What the running app made of library instrument `id`, from the live
/// state file it keeps in the library root `root` (docs/library/
/// LIVE-STATUS.md): `known` with its `state` (`playing`, `parked`,
/// `loading`, `last-good`, `refused`), whether it is loaded, the app's own
/// `reason` for a refusal, and when the app wrote it; `known: false` with
/// a plain note when the app has not written one (not run with this
/// version) or has not read this instrument yet. Every caller
/// (list_instruments, get_instrument, put_instrument, patch_instrument)
/// reports this as `live`.
pub fn live_status(root: &Path, id: &str) -> Value {
    let unknown = |note: &str| json!({"known": false, "note": note});
    let Ok(bytes) = std::fs::read(root.join(LIVE_STATUS_FILE)) else {
        return unknown("the app has not written its live state here (it has not run with this version, or it uses another library folder). Do not tell the person it is playing: ask them to look for it in the Sound panel, where one that cannot play says why");
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
        return unknown("the app's live state file could not be read just now; try again in a moment");
    };
    if doc["format"] != "note.library-status/1" {
        return unknown("the app's live state is in a format this server does not read");
    }
    let Some(entry) = doc["instruments"]
        .as_array()
        .and_then(|list| list.iter().find(|e| e["id"] == id))
    else {
        return unknown("the app has not read this instrument yet (while it runs it reads a new or changed folder within a second or two); ask again shortly");
    };
    let state = entry["state"].as_str().unwrap_or("unknown");
    let meaning = match state {
        "playing" => "loaded and playing in the app now",
        "parked" => "ready: the app checked it and loads it when a track or the player uses it (only instruments in use are loaded)",
        "loading" => "the app is reading or installing it",
        "last-good" => "the app refused its latest files; the previous good version still plays (see reason)",
        "refused" => "the app cannot play it (see reason)",
        _ => "the app reported a state this server does not know",
    };
    json!({
        "known": true,
        "state": state,
        "meaning": meaning,
        "loaded": entry["loaded"],
        "reason": entry["reason"],
        "errors": entry["errors"],
        "written": doc["written"],
        "note": "as of when the app last wrote it ('written', ms since 1970); if the app is not running it may be out of date",
    })
}

/// [`live_status`] just after this server wrote the instrument's files: the
/// app's file can only describe the version before (its watcher reads a new
/// or changed folder within a second or two), so the answer is "pending",
/// with what the app last made of the earlier version as `before` (a re-put must not be told its
/// new version played).
pub fn live_after_write(root: &Path, id: &str) -> Value {
    let before = live_status(root, id);
    if before["known"] != true {
        return before;
    }
    json!({
        "known": false,
        "state": "pending",
        "meaning": "just written: the running app reads a new or changed folder within a second or two; ask again (get_instrument) for what it made of this version",
        "before": before,
    })
}

pub fn info(compiled: &note_instrument::CompiledInstrument, builtin: bool) -> Value {
    let meta = compiled.metadata();
    let fields: Vec<Value> = compiled
        .chain()
        .map(|c| {
            c.fields()
                .iter()
                .map(|f| {
                    json!({
                        "field": f.field.name(),
                        "name": f.name,
                        "character": f.character,
                        "description": f.description,
                        "words": f.words,
                        "axes": {"x": f.axes[0], "y": f.axes[1]},
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut words: Vec<String> = Vec::new();
    for w in compiled
        .chain()
        .map(|c| {
            c.fields()
                .iter()
                .flat_map(|f| f.words.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .chain(meta.tags.iter().cloned())
    {
        let w = w.to_lowercase();
        if words.len() < 8 && !words.contains(&w) {
            words.push(w);
        }
    }
    json!({
        "id": compiled.id(),
        "name": meta.name,
        "builtin": builtin,
        "family": format!("{:?}", compiled.family()).to_lowercase(),
        "description": meta.description,
        "words": words,
        "fields": fields,
        "own_environment": compiled.chain().is_some_and(|c| c.has_environment()),
        "macros": compiled.macros().iter().map(|m| m.describe()).collect::<Vec<_>>(),
        "variations": compiled.variations().iter().map(|v| json!({"name": v.name, "label": v.label})).collect::<Vec<_>>(),
        "cost": {
            "voice_units": compiled.cost(),
            "voice_budget": note_instrument::cost::MAX_VOICE,
            "chain_units": compiled.chain().map(|c| c.cost()),
            "chain_budget": note_instrument::chain::bus_cost::MAX_BUS,
        },
    })
}

fn character_info(source: &str, origin: &str) -> Value {
    match compile_character(source) {
        Ok(c) => json!({
            "id": c.id,
            "origin": origin,
            "status": "valid",
            "field": c.field.name(),
            "name": c.info().name,
            "description": c.info().description,
            "words": c.info().words,
            "axes": {"x": c.info().axes[0], "y": c.info().axes[1]},
            "cost": c.chain().cost(),
            "impulse_files": c.chain().impulse_paths(),
        }),
        Err(e) => json!({"origin": origin, "status": "invalid",
                         "problem": ToolError::definition("character", &e).to_json()["error"]}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("note-mcp-lib-{name}-{}", unique()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_stay_inside_the_library_and_never_follow_links() {
        let dir = temp("links");
        let lib = Library::new(&dir, 1 << 20, Some(dir.join("trash")));
        let folder = lib.instrument_dir("plucked");
        lib.write_atomic(&folder, "samples/a.wav", b"RIFF").unwrap();
        assert_eq!(
            std::fs::read(folder.join("samples/a.wav")).unwrap(),
            b"RIFF"
        );
        for bad in [
            "../x.wav",
            "/etc/x.wav",
            "samples/../../x.wav",
            ".hidden.wav",
            "",
        ] {
            assert!(lib.write_atomic(&folder, bad, b"x").is_err(), "{bad}");
        }
        let outside = temp("outside");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, folder.join("linked")).unwrap();
            assert!(lib.write_atomic(&folder, "linked/x.wav", b"x").is_err());
            std::os::unix::fs::symlink(outside.join("t.wav"), folder.join("t.wav")).unwrap();
            assert!(lib.write_atomic(&folder, "t.wav", b"x").is_err());
            assert!(!outside.join("x.wav").exists() && !outside.join("t.wav").exists());
        }
        assert!(lib.ensure_dir(&outside).is_err());
        assert!(Library::check_instrument_id("piano", "id").is_err());
        assert!(Library::check_instrument_id("../x", "id").is_err());
        assert!(Library::check_instrument_id("Upper", "id").is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    /// The app's instrument files and Delete work on the folder alone: an
    /// imported instrument is a new folder (its id renamed when taken), a
    /// deleted one's folder is gone (moved to the Trash). The listing
    /// follows both with no tool of its own.
    #[test]
    fn imported_and_deleted_instruments_list_as_their_folders_are() {
        let dir = temp("files");
        let lib = Library::new(&dir, 1 << 20, Some(dir.join("trash")));
        let mut doc: Value = serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
        for id in ["my-tines", "my-tines-2"] {
            doc["id"] = json!(id);
            let folder = lib.instrument_dir(id);
            lib.write_atomic(&folder, "definition.json", &serde_json::to_vec(&doc).unwrap()).unwrap();
        }
        let ids = |lib: &Library| -> Vec<String> {
            lib.list_instruments().iter().map(|v| v["id"].as_str().unwrap_or_default().to_owned()).collect()
        };
        assert_eq!(ids(&lib), ["my-tines", "my-tines-2"]);
        assert!(lib.list_instruments().iter().all(|v| v["status"] == "valid"));
        let trash = temp("files-trash");
        std::fs::rename(lib.instrument_dir("my-tines"), trash.join("my-tines")).unwrap();
        assert_eq!(ids(&lib), ["my-tines-2"]);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// A 16-bit mono WAV of `frames` frames.
    fn wav(frames: usize, level: i16) -> Vec<u8> {
        let data: Vec<u8> = (0..frames)
            .flat_map(|i| (if i % 2 == 0 { level } else { -level }).to_le_bytes())
            .collect();
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&48000u32.to_le_bytes());
        b.extend_from_slice(&96000u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        b
    }
    fn zoned(id: &str, files: &[&str]) -> String {
        let mut d: Value =
            serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
        d["id"] = json!(id);
        let n = files.len();
        d["voice"]["sources"] = json!([{
            "type": "samples",
            "zones": files.iter().enumerate().map(|(i, file)| {
                let lo = i * 128 / n;
                let hi = (i + 1) * 128 / n - 1;
                json!({"file": file, "root_key": (lo + hi) / 2, "keys": {"lowest": lo, "highest": hi}})
            }).collect::<Vec<_>>()
        }]);
        d["voice"]["chain"] = json!([]);
        d.to_string()
    }
    fn stage(dir: &Path, id: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
        let folder = dir.join(id);
        for (rel, bytes) in files {
            let path = folder.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        folder
    }

    #[test]
    fn a_failed_publish_keeps_the_previous_version_whole() {
        let dir = temp("publish");
        let lib = Library::new(&dir.join("lib"), 1 << 20, Some(dir.join("trash")));
        let v1 = stage(
            &dir.join("v1"),
            "plucked",
            &[
                ("samples/1.wav", wav(4800, 100)),
                (
                    DEFINITION,
                    zoned("plucked", &["samples/1.wav"]).into_bytes(),
                ),
            ],
        );
        lib.publish(&v1, "plucked").unwrap();
        let target = lib.instrument_dir("plucked");
        let before = Library::files(&target);
        let old_sample = std::fs::read(target.join("samples/1.wav")).unwrap();
        // Version 2 replaces 1.wav and adds 2.wav, but 2.wav cannot be
        // placed (a folder is in the way): 1.wav was already replaced when
        // the move failed.
        let v2 = stage(
            &dir.join("v2"),
            "plucked",
            &[
                ("samples/1.wav", wav(4800, 200)),
                ("samples/2.wav", wav(4800, 300)),
                (
                    DEFINITION,
                    zoned("plucked", &["samples/1.wav", "samples/2.wav"]).into_bytes(),
                ),
            ],
        );
        std::fs::create_dir_all(target.join("samples/2.wav/blocker")).unwrap();
        let e = lib.publish(&v2, "plucked").unwrap_err();
        assert_eq!(
            e.details.as_ref().unwrap()["previous_version"],
            "kept",
            "{e:?}"
        );
        assert_eq!(
            std::fs::read(target.join("samples/1.wav")).unwrap(),
            old_sample
        );
        assert_eq!(Library::files(&target), before, "no new file is left");
        shared::check_folder(&target, Limits::DEFAULT).unwrap();
        // A staged folder the app would refuse is never published.
        let bad = stage(
            &dir.join("v3"),
            "plucked",
            &[(
                DEFINITION,
                zoned("plucked", &["samples/gone.wav"]).into_bytes(),
            )],
        );
        let e = lib.publish(&bad, "plucked").unwrap_err();
        assert_eq!(e.path.as_deref(), Some("$.voice.sources[0].zones[0].file"));
        assert_eq!(Library::files(&target), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_never_removes_a_live_servers_staging() {
        let dir = temp("staging");
        let a = Library::new(&dir, 1 << 20, Some(dir.join("trash")));
        let b = Library::new(&dir, 1 << 20, Some(dir.join("trash")));
        let live = a.staging().unwrap();
        std::fs::write(live.dir.join("work.wav"), b"x").unwrap();
        // Older than any age rule: only the lock says it is in use.
        let hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 3600);
        std::fs::File::open(&live.dir)
            .unwrap()
            .set_modified(hours_ago)
            .unwrap();
        b.clean_staging();
        assert!(
            live.dir.join("work.wav").is_file(),
            "a live server's folder stays"
        );
        // Once its server is gone (the lock released), it is removed at once.
        let path = live.dir.clone();
        // Model a forked process that has not closed its inherited descriptor yet.
        #[cfg(unix)]
        let _duplicate = live.lock.try_clone().unwrap();
        drop(live);
        b.clean_staging();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
