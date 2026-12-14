//! [`DataDir`]: the data folder on disk (see the module notes of
//! [`crate::store`] for where each place lives and how an import stages).
use super::{same_song, Place, Store};
use crate::error::{Error, Result};
use note_instrument::library::{folder_file, plain_path, walk};
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The real data folder.
pub struct DataDir {
    data: PathBuf,
    library: PathBuf,
    import: Option<Import>,
}
struct Import {
    _lock: File,
    name: String,
}
const LOCK: &str = ".import.lock";
const STAGING: &str = ".import-";
/// The largest song file read when looking for an identical song.
const MAX_SONG_FILE: u64 = crate::limits::MAX_SONG_BYTES;

impl DataDir {
    /// The data folder at `data`, its library inside it.
    pub fn new(data: impl Into<PathBuf>) -> Self {
        let data = data.into();
        Self {
            library: data.clone(),
            data,
            import: None,
        }
    }
    /// The data folder at `data` with its library at `library`.
    pub fn with_library(data: impl Into<PathBuf>, library: impl Into<PathBuf>) -> Self {
        Self {
            data: data.into(),
            library: library.into(),
            import: None,
        }
    }
    fn folder(&self, place: &Place) -> PathBuf {
        match place {
            Place::Take(_) | Place::TakeNotes(_) => self.data.join("audio"),
            Place::Sample(_) => self.data.join("audio").join("samples"),
            Place::Instrument { .. } => self.library.join("instruments"),
            Place::Character(_) => self.library.join("characters"),
        }
    }
    /// Its path in the folder it belongs to.
    fn name(place: &Place) -> String {
        match place {
            Place::Instrument { id, file } => format!("{id}/{file}"),
            other => other
                .key()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
        }
    }
    fn target(&self, place: &Place) -> Result<PathBuf> {
        match place {
            Place::Instrument { id, file } => folder_file(&self.folder(place).join(id), file)
                .map_err(|e| Error::io(place.key(), e)),
            _ => Ok(self.folder(place).join(Self::name(place))),
        }
    }
    fn staging(&self, folder: &Path) -> Result<PathBuf> {
        let import = self
            .import
            .as_ref()
            .ok_or_else(|| Error::io("import", "has not begun"))?;
        Ok(folder.join(format!("{STAGING}{}", import.name)))
    }
    fn staged_path(&self, place: &Place) -> Result<PathBuf> {
        Ok(self.staging(&self.folder(place))?.join(Self::name(place)))
    }
    /// Every folder an import stages in.
    fn staging_parents(&self) -> [PathBuf; 4] {
        [
            self.data.join("audio"),
            self.data.join("audio").join("samples"),
            self.library.join("instruments"),
            self.library.join("characters"),
        ]
    }
    fn read_song(path: &Path) -> Option<Value> {
        let file = File::open(path).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SONG_FILE + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX_SONG_FILE).then(|| serde_json::from_slice(&bytes).ok())?
    }
}
fn missing(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound
}
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

impl Store for DataDir {
    fn open(&self, place: &Place) -> Result<Option<Box<dyn Read + '_>>> {
        let path = self.target(place)?;
        match File::open(&path) {
            Ok(file) if file.metadata().is_ok_and(|m| m.is_file()) => Ok(Some(Box::new(file))),
            Ok(_) => Err(Error::io(place.key(), "is not a file")),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(Error::io(place.key(), e)),
        }
    }
    fn instrument_files(&self, id: &str) -> Result<Option<Vec<String>>> {
        let dir = self.library.join("instruments").join(id);
        if !dir.is_dir() {
            return Ok(None);
        }
        let files = walk(&dir)
            .into_iter()
            .map(|found| found.path)
            .filter(|p| plain_path(p) && (p.ends_with(".json") || crate::limits::is_wav(p)))
            .collect();
        Ok(Some(files))
    }
    fn find_song(&self, document: &Value) -> Result<Option<String>> {
        let songs = self.data.join("songs");
        let index = Self::read_song(&songs.join("index.json"));
        if let Some(current) = index.as_ref().and_then(|i| i["current"].as_str()) {
            let open = Self::read_song(&self.data.join("current-loop.json"));
            if open.is_some_and(|song| same_song(&song, document)) {
                return Ok(Some(current.to_owned()));
            }
        }
        let entries = match fs::read_dir(&songs) {
            Ok(entries) => entries,
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return Err(Error::io("songs", e)),
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.') && n != "index.json")
            .collect();
        names.sort();
        for name in names {
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            if Self::read_song(&songs.join(&name)).is_some_and(|song| same_song(&song, document)) {
                return Ok(Some(id.to_owned()));
            }
        }
        Ok(None)
    }

    fn begin(&mut self) -> Result<()> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        fs::create_dir_all(&self.data).map_err(|e| Error::io("data folder", e))?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.data.join(LOCK))
            .map_err(|e| Error::io(LOCK, e))?;
        lock.try_lock().map_err(|_| {
            Error::io(
                "import",
                "another import is running; try again when it ends",
            )
        })?;
        // What an import that stopped (a crash) left staged: never
        // installed, so nothing uses it.
        for parent in self.staging_parents() {
            for entry in fs::read_dir(&parent).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().starts_with(STAGING) {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.import = Some(Import {
            _lock: lock,
            name: format!("{}-{n}", std::process::id()),
        });
        Ok(())
    }
    fn stage(
        &mut self,
        place: &Place,
        fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>,
    ) -> Result<()> {
        let path = self.staged_path(place)?;
        let io = |e: io::Error| Error::io(place.key(), e);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        fill(&mut file)?;
        file.sync_all().map_err(io)
    }
    fn staged(&self, place: &Place) -> Result<Option<Vec<u8>>> {
        match fs::read(self.staged_path(place)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(Error::io(place.key(), e)),
        }
    }
    fn install(&mut self, place: &Place) -> Result<()> {
        let (from, to) = (self.staged_path(place)?, self.target(place)?);
        if exists(&to) {
            return Err(Error::io(
                place.key(),
                "already exists; nothing was replaced",
            ));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(place.key(), e))?;
        }
        fs::rename(from, to).map_err(|e| Error::io(place.key(), e))
    }
    fn install_instrument(&mut self, id: &str) -> Result<()> {
        let folder = self.library.join("instruments");
        let (from, to) = (self.staging(&folder)?.join(id), folder.join(id));
        if exists(&to) {
            return Err(Error::io(
                format!("instruments/{id}"),
                "already exists; nothing was replaced",
            ));
        }
        fs::rename(from, to).map_err(|e| Error::io(format!("instruments/{id}"), e))
    }
    fn finish(&mut self) -> Result<()> {
        let mut result = Ok(());
        for parent in self.staging_parents() {
            let staging = self.staging(&parent)?;
            match fs::remove_dir_all(&staging) {
                Err(e) if !missing(&e) => result = Err(Error::io(staging.display().to_string(), e)),
                _ => {}
            }
        }
        self.import = None;
        result
    }
}
