//! Opening a song file into the data folder: the file is checked whole
//! (`note_file::inspect`, then every byte: `verify`), the import is planned
//! against what the data folder holds and carried out (takes, samples,
//! library instruments and characters, each into a free place: nothing that
//! exists is written over; that is `note_file`'s guarantee, not this
//! module's). What is left is the song document, for the song list to keep
//! (`Songs::adopt`) or, when the Library keeps this very song already, its
//! id. A refusal is one plain sentence ([`sentence`]).
use note_file::{Error, SongAction, Store};
use serde_json::Value;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// What an import leaves for the song list.
#[derive(Debug)]
pub struct Imported {
    /// The song as it will be kept (its references renamed as installed).
    pub document: Value,
    /// Add it as a new song, or open the one kept already.
    pub song: SongAction,
    /// The song's title in the file.
    pub title: String,
}

/// A song file's failure in one sentence for the person.
pub fn sentence(error: &Error) -> String {
    match error {
        Error::Refused { entry, reason } if entry == "archive" => {
            format!("This file can't be opened: it {reason}.")
        }
        Error::Refused { entry, reason } => format!("This file can't be opened: {entry} {reason}."),
        Error::Newer { .. } => "This song was made with a newer NOTE. Update NOTE to open it.".into(),
        Error::Io { path, message } => format!("This file couldn't be opened ({path}: {message})."),
    }
}

/// Import the song file at `path` into `store`. File work: call off the
/// main thread.
pub fn import(path: &Path, store: &mut dyn Store) -> Result<Imported, String> {
    let file = File::open(path).map_err(|e| format!("This file couldn't be opened: {e}."))?;
    import_from(BufReader::new(file), store).map_err(|e| sentence(&e))
}

/// The import itself, over any readable source.
pub fn import_from<R: std::io::Read + std::io::Seek>(
    source: R,
    store: &mut dyn Store,
) -> Result<Imported, Error> {
    let mut song = note_file::inspect(source)?;
    song.verify()?;
    let plan = note_file::plan_import(&song, store)?;
    let done = note_file::apply_import(&mut song, &plan, store)?;
    Ok(Imported {
        document: done.document,
        song: done.song,
        title: song.manifest.title.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_is_one_plain_sentence() {
        assert_eq!(
            sentence(&Error::refused("audio/h0123.wav", "is damaged (its SHA-256 does not match)")),
            "This file can't be opened: audio/h0123.wav is damaged (its SHA-256 does not match)."
        );
        assert_eq!(
            sentence(&Error::refused("archive", "is not a ZIP file")),
            "This file can't be opened: it is not a ZIP file."
        );
        assert_eq!(
            sentence(&Error::Newer { what: "song".into() }),
            "This song was made with a newer NOTE. Update NOTE to open it."
        );
        let io = sentence(&Error::io("audio", "Permission denied"));
        assert!(io.starts_with("This file couldn't be opened") && io.ends_with('.'), "{io}");
    }

    /// Not a song file at all: refused in one sentence, nothing written.
    #[test]
    fn a_file_that_is_not_a_song_file_is_refused_in_words() {
        let mut store = note_file::Memory::default();
        let error = import_from(std::io::Cursor::new(b"just some text".to_vec()), &mut store).unwrap_err();
        let said = sentence(&error);
        assert!(said.starts_with("This file can't be opened: "), "{said}");
        assert!(said.ends_with('.') && !said.contains('\n'), "{said}");
    }
}
