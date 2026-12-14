//! Song files that come from Finder rather than from NOTE's own open sheet:
//! a double-click on a `.notesong` or one dropped on the Dock icon
//! (`tauri::RunEvent::Opened`), and one dropped on the window (drop.rs
//! `Route::SongFile`). They can arrive before the page or the session is up
//! (a double-click launches NOTE), so they wait here, in order, and the
//! state lane says how many (`SongsState::files_waiting`). The page opens
//! them one at a time, once the session runs and nothing is recording,
//! through the same open as File → Open song file…
//! (`desktop_song_file_open` with `SongFileSource::Waiting`). The page never
//! sees a path.
use note_desktop_protocol::{CHAIN_FILE_EXTENSION, INSTRUMENT_FILE_EXTENSION, KIT_FILE_EXTENSION, SONG_FILE_EXTENSION};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// At most this many files wait (a drop of a whole folder's songs opens the
/// first ones; the rest are not kept).
pub const MAX_WAITING: usize = 16;

/// The files of one kind waiting for the page, oldest first: song files
/// (the default), or library files ([`Waiting::instruments`]: instrument,
/// kit and chain files, imported by `crate::library_files` the same way).
#[derive(Clone)]
pub struct Waiting(Arc<Mutex<VecDeque<PathBuf>>>, &'static [&'static str]);
impl Default for Waiting {
    fn default() -> Self {
        Self(Arc::default(), &[SONG_FILE_EXTENSION])
    }
}
/// The files the library takes from Finder.
const LIBRARY: [&str; 3] = [INSTRUMENT_FILE_EXTENSION, KIT_FILE_EXTENSION, CHAIN_FILE_EXTENSION];

impl Waiting {
    /// The library files' queue (`.noteinstrument`, `.notekit`,
    /// `.notechain`; `SongsState::instruments_waiting` counts them).
    pub fn instruments() -> Self {
        Self(Arc::default(), &LIBRARY)
    }
    /// Keep the files of this queue's kind among `paths` (others are not
    /// its own). Answers how many were kept.
    pub fn add(&self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let mut queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = 0;
        for path in paths.into_iter().filter(|p| self.1.iter().any(|e| has_extension(p, e))) {
            if queue.len() >= MAX_WAITING || queue.contains(&path) {
                continue;
            }
            queue.push_back(path);
            kept += 1;
        }
        kept
    }
    /// The next file to open, taken off the queue.
    pub fn next(&self) -> Option<PathBuf> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
    }
    pub fn count(&self) -> u32 {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).len() as u32
    }
}

/// A `.notesong` by its name (its content is checked when it opens).
pub fn is_song_file(path: &Path) -> bool {
    has_extension(path, SONG_FILE_EXTENSION)
}
/// A `.noteinstrument` by its name (its content is checked on import).
pub fn is_instrument_file(path: &Path) -> bool {
    has_extension(path, INSTRUMENT_FILE_EXTENSION)
}
/// A `.notekit` by its name.
pub fn is_kit_file(path: &Path) -> bool {
    has_extension(path, KIT_FILE_EXTENSION)
}
/// A `.notechain` by its name.
pub fn is_chain_file(path: &Path) -> bool {
    has_extension(path, CHAIN_FILE_EXTENSION)
}
/// A file the library takes from Finder: an instrument, kit or chain file.
pub fn is_library_file(path: &Path) -> bool {
    LIBRARY.iter().any(|e| has_extension(path, e))
}
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// The song and library files among the URLs Finder handed over
/// (`RunEvent::Opened`): local files only.
pub fn from_urls<'a>(urls: impl IntoIterator<Item = &'a tauri::Url>) -> Vec<PathBuf> {
    urls.into_iter()
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| url.to_file_path().ok())
        .filter(|path| is_song_file(path) || is_library_file(path))
        .collect()
}

/// The app's events: a song file double-clicked in Finder or dropped on the
/// Dock icon (macOS hands it over as `RunEvent::Opened`, before the window
/// exists when it launched NOTE) waits for the page.
pub fn run_event(app: &tauri::AppHandle, event: &tauri::RunEvent) {
    #[cfg(target_os = "macos")]
    if let tauri::RunEvent::Opened { urls } = event {
        use tauri::Manager;
        let state = app.state::<crate::songs::State>();
        let files = from_urls(urls);
        state.files.add(files.iter().cloned());
        state.instruments.add(files);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, event);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that arrives before the page is ready waits, in order, until
    /// the page takes it; only song files wait, each once.
    #[test]
    fn song_files_wait_in_order_until_the_page_takes_them() {
        let waiting = Waiting::default();
        assert_eq!(waiting.count(), 0);
        assert_eq!(waiting.next(), None);
        let kept = waiting.add([
            PathBuf::from("/Users/me/Desktop/One.notesong"),
            PathBuf::from("/Users/me/Desktop/guitar.wav"),
            PathBuf::from("/Users/me/Desktop/Two.NOTESONG"),
            PathBuf::from("/Users/me/Desktop/One.notesong"),
        ]);
        assert_eq!(kept, 2, "the WAV is not a song file; One is already waiting");
        assert_eq!(waiting.count(), 2);
        // A clone is the same queue (the state lane and the command share it).
        let lane = waiting.clone();
        assert_eq!(lane.next(), Some(PathBuf::from("/Users/me/Desktop/One.notesong")));
        assert_eq!(waiting.count(), 1);
        assert_eq!(waiting.next(), Some(PathBuf::from("/Users/me/Desktop/Two.NOTESONG")));
        assert_eq!(waiting.next(), None);
    }

    #[test]
    fn at_most_a_few_files_wait() {
        let waiting = Waiting::default();
        let many = (0..40).map(|n| PathBuf::from(format!("/tmp/{n}.notesong")));
        assert_eq!(waiting.add(many), MAX_WAITING);
        assert_eq!(waiting.count() as usize, MAX_WAITING);
    }

    #[test]
    fn instrument_files_wait_in_their_own_queue() {
        let (songs, instruments) = (Waiting::default(), Waiting::instruments());
        let files = [
            PathBuf::from("/Users/me/Desktop/Reed.noteinstrument"),
            PathBuf::from("/Users/me/Desktop/One.notesong"),
            PathBuf::from("/Users/me/Desktop/Tines.NoteInstrument"),
        ];
        assert_eq!(songs.add(files.clone()), 1);
        assert_eq!(instruments.add(files), 2);
        assert_eq!(instruments.next(), Some(PathBuf::from("/Users/me/Desktop/Reed.noteinstrument")));
        assert!(is_instrument_file(Path::new("x.noteinstrument")) && !is_instrument_file(Path::new("x.notesong")));
    }

    /// Kit and chain files wait with the instrument files (the library's
    /// queue); a character file never comes from Finder (pro view only).
    #[test]
    fn kit_and_chain_files_wait_with_the_library_files() {
        let library = Waiting::instruments();
        let files = [
            PathBuf::from("/Users/me/Desktop/Basement.notekit"),
            PathBuf::from("/Users/me/Desktop/Late night.NOTECHAIN"),
            PathBuf::from("/Users/me/Desktop/Plate.notecharacter"),
            PathBuf::from("/Users/me/Desktop/One.notesong"),
        ];
        assert_eq!(library.add(files.clone()), 2);
        assert_eq!(Waiting::default().add(files), 1);
        assert!(is_kit_file(Path::new("a.notekit")) && is_chain_file(Path::new("a.notechain")));
        assert!(!is_library_file(Path::new("a.notecharacter")) && !is_library_file(Path::new("a.notesong")));
        let urls: Vec<tauri::Url> = ["file:///tmp/Kit.notekit", "file:///tmp/C.notechain", "file:///tmp/X.notecharacter"]
            .iter()
            .map(|u| tauri::Url::parse(u).unwrap())
            .collect();
        assert_eq!(from_urls(&urls), vec![PathBuf::from("/tmp/Kit.notekit"), PathBuf::from("/tmp/C.notechain")]);
    }

    #[test]
    fn finder_hands_over_local_song_files() {
        let urls: Vec<tauri::Url> = [
            "file:///Users/me/Music/Night%20drive.notesong",
            "file:///Users/me/Music/take.wav",
            "https://example.com/x.notesong",
            "file:///Users/me/Music/Reed.noteinstrument",
        ]
        .iter()
        .map(|u| tauri::Url::parse(u).unwrap())
        .collect();
        assert_eq!(
            from_urls(&urls),
            vec![PathBuf::from("/Users/me/Music/Night drive.notesong"), PathBuf::from("/Users/me/Music/Reed.noteinstrument")]
        );
        assert!(is_song_file(Path::new("a.notesong")) && !is_song_file(Path::new("a.notesong.zip")));
    }
}
