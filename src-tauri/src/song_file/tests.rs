//! The command layer's own logic, against real data folders on disk: a
//! song packed in one, opened into another (kept as a new song, then
//! reopened as the same song), a damaged file refused in words with nothing
//! added, and a take carried across under a new name.
use super::*;
use note_native_window::songs::Guard;
use serde_json::{json, Value};
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new(what: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("note-song-file-{what}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The session as an open drives it: it takes every load.
#[derive(Default)]
struct Takes {
    loaded: Vec<Option<Value>>,
}
impl Engine for Takes {
    fn capture(&mut self) -> Result<Guard, String> {
        Ok(Guard { revision: self.loaded.len() as u64, settings_revision: 0, tempo: 120.0 })
    }
    fn save(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn load(&mut self, document: Option<&Value>, _tempo: f64, _guard: Guard) -> Result<u64, String> {
        self.loaded.push(document.cloned());
        Ok(self.loaded.len() as u64 + 100)
    }
}

/// A 16-bit mono WAV of `frames` frames.
fn wav(frames: usize) -> Vec<u8> {
    let data = (frames * 2) as u32;
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for n in [16u32] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    for n in [1u16, 1] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&44_100u32.to_le_bytes());
    out.extend_from_slice(&88_200u32.to_le_bytes());
    for n in [2u16, 16] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        out.extend_from_slice(&(((i % 100) as i16 - 50) * 300).to_le_bytes());
    }
    out
}

/// A saved song with one note, and an audio take on track 2.
fn song(midi: f64, take: &str) -> Value {
    json!({"version":3,"length":4,"kinds":["midi","audio"],
        "layers":[{"track":0,"notes":[{"id":1,"midi":midi,"velocity":0.7,"beat":0,"duration":1}]},
                  {"track":1,"notes":[],"span":[0,4],"audio":{"id":take,"at":0}}],
        "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"],"bpm":96,"savedAt":1})
}

/// Pack `document` from data folder `from` into a song file in `out`.
fn pack(from: &Path, document: &Value, out: &Path) -> PathBuf {
    let file = out.join(file_name("Night drive"));
    let about = About { title: "Night drive".into(), app_version: "test".into() };
    let mut left_out = None;
    save::write_replacing(&file, |w| {
        left_out = Some(note_file::pack_song(document, &store(from), &about, w)?.left_out);
        Ok::<(), note_file::Error>(())
    })
    .unwrap();
    assert_eq!(left_out, Some(vec![]));
    file
}

/// A song saved in one data folder opens in another as a new song, named
/// by its title, with its take carried under a new name; opening the same
/// file again opens that song, adding nothing.
#[test]
fn a_song_file_opens_as_a_new_song_then_as_the_same_song() {
    let (a, b, files) = (Temp::new("a"), Temp::new("b"), Temp::new("files"));
    fs::create_dir_all(a.0.join("audio")).unwrap();
    fs::write(a.0.join("audio/take-1.wav"), wav(4410)).unwrap();
    let file = pack(&a.0, &song(64.0, "take-1"), &files.0);
    assert!(waiting::is_song_file(&file));

    let mut songs = Songs::open(&b.0).unwrap();
    let before = songs.list().len();
    let mut engine = Takes::default();
    let imported = open::import(&file, &mut store(&b.0)).unwrap();
    let opened = open_imported(&mut songs, &mut engine, imported).unwrap();
    assert!(!opened.existing);
    assert_eq!(opened.title, "Night drive");
    assert_eq!(songs.current(), opened.song, "it is the open song");
    assert_eq!(opened.revision, Some(101));
    assert_eq!(songs.list().len(), before + 1);
    let listed = songs.list().into_iter().find(|l| l.entry.id == opened.song).unwrap();
    assert_eq!(listed.entry.name.as_deref(), Some("Night drive"));
    // The looper got the song, its take renamed to its content and on disk.
    let loaded = engine.loaded[0].clone().unwrap();
    assert_eq!(loaded["layers"][0]["notes"][0]["midi"], json!(64.0));
    let take = loaded["layers"][1]["audio"]["id"].as_str().unwrap().to_owned();
    assert!(take.starts_with('h') && take != "take-1", "{take}");
    assert_eq!(fs::read(b.0.join(format!("audio/{take}.wav"))).unwrap(), wav(4410));

    // Opened again while it is open: nothing is added, nothing reloads.
    // (The session saves the open song as current-loop.json: as it would.)
    fs::write(b.0.join("current-loop.json"), serde_json::to_vec(&loaded).unwrap()).unwrap();
    let again = open_imported(&mut songs, &mut engine, open::import(&file, &mut store(&b.0)).unwrap()).unwrap();
    assert_eq!((again.existing, again.song.as_str(), again.revision), (true, opened.song.as_str(), None));
    assert_eq!(songs.list().len(), before + 1, "nothing added");
    assert_eq!(engine.loaded.len(), 1);
}

/// A damaged file is refused in one sentence and the Library is as it was.
#[test]
fn a_damaged_song_file_is_refused_and_adds_nothing() {
    let (a, b, files) = (Temp::new("a"), Temp::new("b"), Temp::new("files"));
    fs::create_dir_all(a.0.join("audio")).unwrap();
    fs::write(a.0.join("audio/take-1.wav"), wav(4410)).unwrap();
    let file = pack(&a.0, &song(60.0, "take-1"), &files.0);
    // Flip a byte inside the take's audio (the end of the file is the
    // directory; the take sits before it).
    let mut bytes = fs::read(&file).unwrap();
    let at = bytes.windows(4).position(|w| w == b"data").unwrap() + 400;
    bytes[at] ^= 0x55;
    fs::write(&file, &bytes).unwrap();
    let songs = Songs::open(&b.0).unwrap();
    let before = songs.list();
    let error = open::import(&file, &mut store(&b.0)).unwrap_err();
    assert!(error.starts_with("This file can't be opened: "), "{error}");
    assert_eq!(songs.list(), before);
    assert!(!b.0.join("audio").exists() || fs::read_dir(b.0.join("audio")).unwrap().flatten().all(|e| e.file_name().to_string_lossy().starts_with('.')));
    // Not a song file at all.
    let text = files.0.join("notes.notesong");
    fs::write(&text, b"hello").unwrap();
    assert!(open::import(&text, &mut store(&b.0)).unwrap_err().starts_with("This file can't be opened: "));
}

#[test]
fn the_file_takes_the_songs_name() {
    assert_eq!(file_name("Night drive"), "Night drive.notesong");
    assert_eq!(file_name("a/b:c"), "a b c.notesong");
    assert_eq!(file_name("  "), "Song.notesong");
}
