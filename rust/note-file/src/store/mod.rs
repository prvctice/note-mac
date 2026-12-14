//! The data folder as packing and importing see it: a [`Store`] of the
//! things a song uses, each at a [`Place`]. [`DataDir`] is the real one;
//! [`Memory`] holds everything in memory, for tests (it can also fail on
//! purpose at any step, to prove an import that stops halfway harms
//! nothing).
//!
//! Where each place lives in a data folder (`<library>` is the data folder
//! unless the library was moved, `NOTE_LIBRARY_DIR`):
//!
//! ```text
//! <data>/audio/<id>.wav                   a recorded take
//! <data>/audio/<id>.json                  its notes (rate, drift: the recorder's sidecar)
//! <data>/audio/samples/<sha256>.wav       a drum pad's sample, named by its hash
//! <library>/instruments/<id>/<file>       a library instrument's files
//! <library>/characters/<id>.json          a library character
//! <data>/current-loop.json, songs/*.json  the songs (read only: the app adds songs)
//! ```
//!
//! An import writes in two moves. First every new file is *staged*: written
//! whole into a hidden `.import-<n>` folder beside where it belongs (the
//! library's readers skip hidden folders). Then each is *installed*: one
//! rename into its place, which is refused if anything is already there.
//! Nothing that exists is ever written over.
use crate::error::{Error, Result};
use serde_json::Value;
use std::io::{Read, Write};

mod data_dir;
mod memory;
pub use data_dir::DataDir;
pub use memory::Memory;

/// Where one thing a song uses lives.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Take(String),
    TakeNotes(String),
    Sample(String),
    Instrument { id: String, file: String },
    Character(String),
}
impl Place {
    /// Its path relative to the data folder (the library inside it).
    pub fn key(&self) -> String {
        match self {
            Self::Take(id) => format!("audio/{id}.wav"),
            Self::TakeNotes(id) => format!("audio/{id}.json"),
            Self::Sample(hash) => format!("audio/samples/{hash}.wav"),
            Self::Instrument { id, file } => format!("instruments/{id}/{file}"),
            Self::Character(id) => format!("characters/{id}.json"),
        }
    }
}

/// A data folder, read for packing and written by an import.
pub trait Store {
    /// The file at `place`, if there is one.
    fn open(&self, place: &Place) -> Result<Option<Box<dyn Read + '_>>>;
    /// The files of library instrument `id` (the JSON and WAV files its
    /// folder holds, as the library walks it), or `None` without one.
    fn instrument_files(&self, id: &str) -> Result<Option<Vec<String>>>;
    /// The id of a song already kept whose saved document is `document`
    /// (apart from when it was saved).
    fn find_song(&self, document: &Value) -> Result<Option<String>>;

    /// Start an import: a fresh staging area (one import at a time).
    fn begin(&mut self) -> Result<()>;
    /// Stage the file for `place`: `fill` writes its content.
    fn stage(
        &mut self,
        place: &Place,
        fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>,
    ) -> Result<()>;
    /// A staged file's content (to check it before it is installed), or
    /// `None` when nothing is staged for `place`.
    fn staged(&self, place: &Place) -> Result<Option<Vec<u8>>>;
    /// Move a staged file into its place; refused if one is there.
    fn install(&mut self, place: &Place) -> Result<()>;
    /// Move a staged instrument folder into the library; refused if the
    /// library has one by that id.
    fn install_instrument(&mut self, id: &str) -> Result<()>;
    /// End the import, removing what is left staged.
    fn finish(&mut self) -> Result<()>;
}

/// A file's whole content through `store` (`None`: there is none).
pub fn read_all(store: &dyn Store, place: &Place, cap: u64) -> Result<Option<Vec<u8>>> {
    let Some(reader) = store.open(place)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    reader
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::io(place.key(), e))?;
    if bytes.len() as u64 > cap {
        return Err(Error::io(
            place.key(),
            format!("is larger than {cap} bytes"),
        ));
    }
    Ok(Some(bytes))
}
/// Two saved songs are the same song when they differ only in when they
/// were saved.
pub fn same_song(a: &Value, b: &Value) -> bool {
    let strip = |v: &Value| {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("savedAt");
        }
        v
    };
    strip(a) == strip(b)
}
