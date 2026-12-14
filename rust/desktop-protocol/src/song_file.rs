//! Song files on the wire (desktop only): a song saved to a `.notesong` file
//! of its own and opened from one (`rust/note-file` is the format; the
//! commands are `src-tauri/src/song_file/`).
//!
//! - `desktop_song_file_save` packs the open song into a file NOTE asks for
//!   (File → Save song as file… ⇧⌘S, and the song's ⋯ menu) and answers a
//!   [`SongFileSaved`] (`null`: the save sheet was cancelled).
//! - `desktop_song_file_open` opens one ([`SongFileSource`]): the file NOTE
//!   asks for (File → Open song file… ⌘O, the Home plate's key), or the next
//!   of the files that came from Finder (a double-click, a drop on the Dock
//!   icon or on the window), which wait for the page on the state lane
//!   (`SongsState::files_waiting`). It answers a [`SongFileOpened`]
//!   (`null`: the sheet was cancelled, or no file was waiting).
//!
//! - `desktop_midi_import` makes a new song from a Standard MIDI File
//!   (File → Import MIDI file…) and answers a [`MidiImported`] (`null`: the
//!   sheet was cancelled).
//!
//! Instrument files (`.noteinstrument`, desktop only; the commands are
//! `src-tauri/src/instrument_file.rs`): one library instrument as a file.
//!
//! - `desktop_instrument_file_export` writes library instrument `id` to a
//!   file NOTE asks for (its row's Menu: Export as file…) and answers an
//!   [`InstrumentFileSaved`] (`null`: the save sheet was cancelled).
//! - `desktop_instrument_file_import` adds one to the library (File →
//!   Import instrument file…; [`SongFileSource::Choose`]), or the next of
//!   those that came from Finder ([`SongFileSource::Waiting`];
//!   `SongsState::instruments_waiting`). It answers an
//!   [`InstrumentFileImported`] (`null`: cancelled, or none was waiting).
//!   An import never overwrites: the same file twice gives the one already
//!   there.
//! - `desktop_instrument_delete` deletes library instrument `id` (its row's
//!   Menu: Delete…, after the page's confirmation): its folder goes to the
//!   macOS Trash, the tracks that played it play the stock Piano. It answers
//!   an [`InstrumentDeleted`].
//!
//! Kit, chain and character files and saved sounds (desktop only; the
//! commands are `src-tauri/src/library_files.rs`, the formats
//! `note_file::kinds::{kit, chain, character}`):
//!
//! - `desktop_kit_file_export` writes one of the person's drum kits with its
//!   samples to a `.notekit` NOTE asks for (the kit's Menu: Export kit…);
//!   `desktop_kit_file_import` adds one (File → Import kit…, the kit Menu's
//!   Import kit…). The kit already kept with the same sound is the answer;
//!   otherwise a new kit, its name made unique.
//! - `desktop_chain_file_export` / `desktop_chain_file_import` do the same
//!   for the person's saved rack chains (`.notechain`, plain JSON);
//!   `desktop_chain_rename` and `desktop_chain_delete` (its Menu: Rename…,
//!   Delete…, after the page's confirmation: the file goes to the macOS
//!   Trash) manage one. A strip that loaded a chain keeps its own units.
//! - `desktop_character_file_export` / `desktop_character_file_import`:
//!   characters (`.notecharacter`, plain JSON), where the pro view lists
//!   them.
//! - `desktop_track_save_instrument` saves a track's sound (its instrument
//!   at its pad, knobs and fields) as a new library instrument named by the
//!   person (a track's ⋯ Menu: Save sound as instrument…).
//! - `desktop_library_file_import` adds the next library file that came
//!   from Finder (an instrument, kit or chain file; they wait together,
//!   `SongsState::instruments_waiting` counts them).
//!
//! Each import answers a [`LibraryFileImported`] (`null`: cancelled, or none
//! was waiting); each export an [`InstrumentFileSaved`] (`null`: the save
//! sheet was cancelled).
//!
//! Every refusal is one plain sentence (the command's error).
use serde::{Deserialize, Serialize};

/// A song file's extension (`note_file::Kind::Song`).
pub const SONG_FILE_EXTENSION: &str = "notesong";
/// An instrument file's extension (`note_file::Kind::Instrument`).
pub const INSTRUMENT_FILE_EXTENSION: &str = "noteinstrument";
/// A drum kit file's extension (`note_file::Kind::Kit`).
pub const KIT_FILE_EXTENSION: &str = "notekit";
/// A saved rack chain file's extension (`note_file::kinds::chain`).
pub const CHAIN_FILE_EXTENSION: &str = "notechain";
/// A character file's extension (`note_file::kinds::character`).
pub const CHARACTER_FILE_EXTENSION: &str = "notecharacter";

/// What a library file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum LibraryFileKind {
    Instrument,
    Kit,
    Chain,
    Character,
}

/// Something added to the library: from a file (an instrument, a kit, a
/// chain, a character), or a saved sound (an instrument).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LibraryFileImported {
    pub kind: LibraryFileKind,
    /// Its id where it is kept (an instrument's or chain's id, `user-<n>`
    /// for a kit).
    pub id: String,
    /// Its name.
    pub name: String,
    /// It was there already: nothing was added.
    pub existing: bool,
}

/// Where the song file to open comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SongFileSource {
    /// NOTE asks which file (an open sheet).
    Choose,
    /// The first file that came from Finder and waits.
    Waiting,
}

/// A song file written (`desktop_song_file_save`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SongFileSaved {
    pub path: String,
    /// The folder it went to, as Finder names it.
    pub folder: String,
    /// Its length in bytes.
    pub bytes: u64,
    /// The sounds the song uses that were left out because they do not
    /// play (a library instrument or character that fails the library's
    /// check), by name; empty when nothing was.
    pub left_out: Vec<String>,
}

/// A song file opened (`desktop_song_file_open`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SongFileOpened {
    /// The song's id in the Library: the open song now.
    pub song: String,
    /// The Library kept this very song already, and opened it: nothing was
    /// added.
    pub existing: bool,
    /// The song's title in the file.
    pub title: String,
    /// The looper's revision once it held the song (the page's view waits
    /// for it); `null`: the song was open already.
    pub revision: Option<u64>,
    /// Said when instruments the song plays were deleted from the library
    /// (their tracks play the stock Piano), else `null`.
    pub notice: Option<String>,
}

/// An instrument written to a file (`desktop_instrument_file_export`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentFileSaved {
    pub path: String,
    /// The folder it went to, as Finder names it.
    pub folder: String,
    pub bytes: u64,
}

/// An instrument file added to the library (`desktop_instrument_file_import`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentFileImported {
    /// Its id in the library (its own, or `<id>-2` … when that was taken by
    /// another instrument).
    pub id: String,
    /// Its name.
    pub name: String,
    /// The library had this very instrument already: nothing was added.
    pub existing: bool,
}

/// A library instrument deleted (`desktop_instrument_delete`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentDeleted {
    pub id: String,
    pub name: String,
    /// The open song's tracks (0-based) that played it and play the stock
    /// Piano now.
    pub tracks: Vec<u32>,
}

/// What Delete… asks before a library instrument goes
/// (`desktop_instrument_delete_question`), worded by the app from the
/// session itself, so every window (a popped-out Sound panel too) names
/// the tracks that play it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InstrumentDeleteQuestion {
    /// The question ("Delete the instrument “My reed”?").
    pub message: String,
    /// What follows from it: the tracks that will play the Piano, the Trash.
    pub detail: String,
    /// The open song's tracks (0-based) that play it.
    pub tracks: Vec<u32>,
}

/// A Standard MIDI File made into a new song and opened
/// (`desktop_midi_import`: File → Import MIDI file…).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MidiImported {
    /// The new song's id: the open song now.
    pub song: String,
    /// Its name (the file's, without the extension).
    pub title: String,
    /// The tempo it took (the file's first).
    pub bpm: f64,
    /// The file's tempo changed later on (the song keeps the first).
    pub tempo_changes: bool,
    /// What the song does not have, each in a few words (parts past the
    /// tracks, the drums); empty when nothing was left out.
    pub left_out: Vec<String>,
    /// The looper's revision once it held the song.
    pub revision: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// The page reads these as the generated types say: camelCase, the
    /// left-out sounds always a list, an open's revision `null` when the
    /// song was open already.
    #[test]
    fn song_file_answers_read_as_the_page_reads_them() {
        let saved = SongFileSaved {
            path: "/Users/me/Desktop/Night drive.notesong".into(),
            folder: "Desktop".into(),
            bytes: 1234,
            left_out: vec![],
        };
        assert_eq!(
            serde_json::to_value(&saved).unwrap(),
            json!({"path": "/Users/me/Desktop/Night drive.notesong", "folder": "Desktop", "bytes": 1234, "leftOut": []})
        );
        let opened = SongFileOpened { song: "s-1".into(), existing: true, title: "Night drive".into(), revision: None, notice: None };
        assert_eq!(
            serde_json::to_value(&opened).unwrap(),
            json!({"song": "s-1", "existing": true, "title": "Night drive", "revision": null, "notice": null})
        );
        let imported = InstrumentFileImported { id: "my-reed-2".into(), name: "My reed".into(), existing: false };
        assert_eq!(serde_json::to_value(&imported).unwrap(), json!({"id": "my-reed-2", "name": "My reed", "existing": false}));
        let deleted = InstrumentDeleted { id: "my-reed".into(), name: "My reed".into(), tracks: vec![0, 2] };
        assert_eq!(serde_json::to_value(&deleted).unwrap(), json!({"id": "my-reed", "name": "My reed", "tracks": [0, 2]}));
        for (source, word) in [(SongFileSource::Choose, "choose"), (SongFileSource::Waiting, "waiting")] {
            assert_eq!(serde_json::to_value(source).unwrap(), json!(word));
            assert_eq!(serde_json::from_value::<SongFileSource>(json!(word)).unwrap(), source);
        }
        assert!(serde_json::from_value::<SongFileSource>(json!("path")).is_err(), "the page never names a path");
    }
}
