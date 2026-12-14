//! File → Import MIDI file…: a Standard MIDI File becomes a new song
//! (`note_core::midi_import::to_song`: its tempo, up to four parts on the
//! stock Piano, what was left out named) that is kept in the Library and
//! opened, as a song file's new song is.
use note_core::midi_import;
use note_desktop_protocol::MidiImported;
use note_native_window::songs::{Engine, Songs};
use std::path::Path;

/// The chooser's file types.
pub const EXTENSIONS: [&str; 3] = ["mid", "midi", "smf"];

/// The new song's name: the file's, without its extension.
pub fn title(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "MIDI song".into())
}

/// Read the file at `path` (within the import's size limit). File work:
/// call off the main thread.
pub fn read(path: &Path) -> Result<midi_import::MidiSong, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("This file couldn't be opened: {e}."))?;
    let mut bytes = Vec::new();
    file.take(midi_import::MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("This file couldn't be read: {e}."))?;
    midi_import::to_song(&bytes).map_err(|e| e.to_string())
}

/// Keep `song` as a new song called `title` and open it.
pub fn keep_and_open(songs: &mut Songs, engine: &mut dyn Engine, song: midi_import::MidiSong, title: &str) -> Result<MidiImported, String> {
    let id = songs.adopt(&song.document, Some(title))?;
    let revision = songs
        .open_song(&id, engine)
        .map_err(|error| format!("“{title}” was added to your songs, but it couldn't open yet: {error}"))?;
    Ok(MidiImported { song: id, title: title.to_owned(), bpm: song.bpm, tempo_changes: song.tempo_changes, left_out: song.left_out, revision })
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_native_window::songs::Guard;
    use serde_json::Value;

    struct Takes(Vec<Value>);
    impl Engine for Takes {
        fn capture(&mut self) -> Result<Guard, String> {
            Ok(Guard { revision: 0, settings_revision: 0, tempo: 120.0 })
        }
        fn save(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn load(&mut self, document: Option<&Value>, tempo: f64, _: Guard) -> Result<u64, String> {
            self.0.push(document.cloned().unwrap());
            assert_eq!(tempo, 90.0, "the song opens at the file's tempo");
            Ok(7)
        }
    }
    /// A one-track type 0 file at 90 BPM: C4 for a beat.
    fn file() -> Vec<u8> {
        let mut out = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0".to_vec();
        let track: &[u8] = &[0, 0xff, 0x51, 3, 0x0a, 0x2c, 0x2b, 0, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0, 0, 0xff, 0x2f, 0];
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(track.len() as u32).to_be_bytes());
        out.extend_from_slice(track);
        out
    }

    #[test]
    fn a_midi_file_becomes_an_open_song_named_by_the_file() {
        let dir = std::env::temp_dir().join(format!("note-midi-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Night bus.mid");
        std::fs::write(&path, file()).unwrap();
        assert_eq!(title(&path), "Night bus");
        let song = read(&path).unwrap();
        let mut songs = Songs::open(&dir).unwrap();
        let mut engine = Takes(Vec::new());
        let made = keep_and_open(&mut songs, &mut engine, song, &title(&path)).unwrap();
        assert_eq!((made.bpm, made.revision, made.left_out.len()), (90.0, 7, 0));
        assert_eq!(songs.current(), made.song);
        assert_eq!(songs.list().iter().find(|l| l.current).unwrap().entry.name.as_deref(), Some("Night bus"));
        assert_eq!(engine.0[0]["layers"][0]["notes"][0]["midi"], 60);
        // Not a MIDI file: the import's own sentence.
        std::fs::write(&path, b"hello").unwrap();
        assert_eq!(read(&path).unwrap_err(), "This MIDI file is damaged or unsupported.");
        drop(songs);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
