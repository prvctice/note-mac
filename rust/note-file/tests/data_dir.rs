//! The real data folder: a song packed from one folder on disk imports
//! into another, every file where the app looks for it, nothing staged
//! left behind, a stopped import's leftovers cleared, and the song found
//! again when it is kept.
mod common;
use common::*;
use note_file::{apply_import, inspect, pack_song, plan_import, DataDir, Place, SongAction, Store};
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-file-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}
/// Folder A on disk: what `folder_a()` holds in memory.
fn folder(root: &Path) {
    for (key, bytes) in folder_a().files {
        put(root, &key, &bytes);
    }
}
/// Names in `dir` other than macOS's `._` sidecars.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.retain(|n| !n.starts_with("._"));
    names.sort();
    names
}

#[test]
fn a_song_moves_from_one_data_folder_to_another() {
    let root = scratch("move");
    let (a, b) = (root.join("a"), root.join("b"));
    folder(&a);
    let file = root.join("Night bus.notesong");
    let mut out = fs::File::create(&file).unwrap();
    let result = pack_song(&song(), &DataDir::new(&a), &about(), &mut out).unwrap();
    drop(out);
    assert!(result.left_out.is_empty());
    assert_eq!(
        fs::read(&file).unwrap(),
        packed(),
        "disk and memory pack alike"
    );

    // Leftovers of an import that stopped: cleared by the next one.
    put(&b, "audio/.import-old/take.wav", b"half");
    let mut store = DataDir::new(&b);
    let mut song_file = inspect(fs::File::open(&file).unwrap()).unwrap();
    let plan = plan_import(&song_file, &store).unwrap();
    let imported = apply_import(&mut song_file, &plan, &mut store).unwrap();
    assert_eq!(
        imported.installed, 5,
        "sample, notes, take, character, instrument folder"
    );
    let take = format!("h{}", &note_file::hash::sha256(&take())[..16]);
    assert_eq!(
        names(&b.join("audio")),
        [
            format!("{take}.json"),
            format!("{take}.wav"),
            "samples".into()
        ]
    );
    assert_eq!(
        names(&b.join("audio/samples")),
        [format!("{}.wav", sample_hash())]
    );
    assert_eq!(names(&b.join("instruments")), [INSTRUMENT]);
    assert_eq!(
        names(&b.join("instruments").join(INSTRUMENT)),
        ["definition.json", "samples"]
    );
    assert_eq!(names(&b.join("characters")), [format!("{CHARACTER}.json")]);
    assert_eq!(
        fs::read(b.join(format!("audio/{take}.wav"))).unwrap(),
        common::take()
    );

    // Kept as a song by the app, the same file opens it again.
    put(
        &b,
        "songs/index.json",
        br#"{"version":1,"current":"song-1","songs":[]}"#,
    );
    let mut kept = imported.document.clone();
    kept["savedAt"] = serde_json::json!(99);
    put(&b, "songs/song-2.json", &serde_json::to_vec(&kept).unwrap());
    let again = plan_import(&inspect(fs::File::open(&file).unwrap()).unwrap(), &store).unwrap();
    assert!(again.reuses_everything());
    assert_eq!(again.song, SongAction::Existing("song-2".into()));
    put(&b, "current-loop.json", &serde_json::to_vec(&kept).unwrap());
    assert_eq!(
        store.find_song(&imported.document).unwrap(),
        Some("song-1".into()),
        "the open song first"
    );

    // Nothing is ever replaced: an install into a taken place is refused.
    store.begin().unwrap();
    let place = Place::Take(take.clone());
    store
        .stage(&place, &mut |out: &mut dyn std::io::Write| {
            out.write_all(b"other")
                .map_err(|e| note_file::Error::io("t", e))
        })
        .unwrap();
    assert!(store.install(&place).is_err());
    store.finish().unwrap();
    assert_eq!(
        fs::read(b.join(format!("audio/{take}.wav"))).unwrap(),
        common::take()
    );
    assert_eq!(
        names(&b.join("audio"))
            .iter()
            .filter(|n| n.starts_with('.'))
            .count(),
        0
    );
}
