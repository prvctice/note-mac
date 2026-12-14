mod common;
use note_file::{browser, inspect};
use serde_json::json;
use std::io::Cursor;

#[test]
fn a_browser_edit_preserves_the_desktop_song_and_its_assets() {
    let original = common::packed();
    let (_, mut song) = browser::read_song(&original).unwrap();
    assert_eq!(song, common::song());
    song["layers"][0]["notes"][0]["midi"] = json!(72);
    let written = browser::write_song(&song, "Browser edit", Some(&original)).unwrap();
    let (title, reopened) = browser::read_song(&written).unwrap();
    assert_eq!(title, "Browser edit");
    assert_eq!(reopened, song);
    let before = inspect(Cursor::new(original)).unwrap();
    let mut after = inspect(Cursor::new(written)).unwrap();
    assert_eq!(after.manifest.assets, before.manifest.assets);
    assert_eq!(after.verify().unwrap(), before.manifest.assets.len());
}

#[test]
fn corrupt_audio_is_rejected_on_open_and_save() {
    let mut original = common::packed();
    let (_, song) = browser::read_song(&original).unwrap();
    let wav = original
        .windows(4)
        .position(|window| window == b"RIFF")
        .unwrap();
    original[wav + 44] ^= 1;
    assert!(browser::read_song(&original).is_err());
    assert!(browser::write_song(&song, "Damaged", Some(&original)).is_err());
}

#[test]
fn new_browser_song_opens_with_the_desktop_reader() {
    let song = json!({"version":5, "length":4, "bpm":99, "layers":[{"track":0,"notes":[{"id":1,"midi":60,"beat":0,"duration":0.5,"velocity":0.8}]}], "instruments":["note-keys"]});
    let written = browser::write_song(&song, "New song", None).unwrap();
    let mut file = inspect(Cursor::new(written)).unwrap();
    assert_eq!(file.document, song);
    assert_eq!(file.manifest.title, "New song");
    assert_eq!(file.verify().unwrap(), 0);
}
