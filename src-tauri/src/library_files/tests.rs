//! The file work of kit, chain and character files (the session's part, adopting a kit and reading the chains
//! again, is `rust/native-audio`'s tests): exported in one data folder, imported in another, nothing overwritten, the
//! same file twice the one already there, refusals in one sentence, a deleted chain in a scratch Trash (never the
//! person's).
use super::*;
use note_native_audio::drum_sample::Kits;
use serde_json::{json, Value};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("note-library-files-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn one_sentence(s: &str) -> bool {
    s.ends_with('.') && !s.contains('\n')
}
/// A 16-bit mono WAV of a short decaying tone.
fn wav(hz: f64) -> Vec<u8> {
    let rate = 44100u32;
    let frames = 4410usize;
    let data = (frames * 2) as u32;
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for v in [16u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let t = i as f64 / f64::from(rate);
        let x = 0.6 * (-t * 9.0).exp() * (std::f64::consts::TAU * hz * t).sin();
        out.extend_from_slice(&((x * 32767.0) as i16).to_le_bytes());
    }
    out
}
/// A kit of the person's in data folder `data` whose snare pad plays a sample of its own.
fn kit(data: &Path, name: &str, hz: f64) -> (String, String) {
    let bytes = wav(hz);
    let hash = note_file::hash::sha256(&bytes);
    let store = data.join("audio/samples");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(note_native_audio::drum_sample::stored_path(&store, &hash), bytes).unwrap();
    let mut sound = note_core::drum_machine::DrumMachine::default().kit_sound();
    sound.voices[2].sample = note_core::drum_machine::PadSample::new(&hash, "Snare.wav");
    let kept = Kits::new(data.join("drum-kits")).save(name, sound).unwrap();
    (kept.id, hash)
}

#[test]
fn a_kit_exports_with_its_samples_and_imports_without_overwriting() {
    let temp = Temp::new("kit");
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    let (id, hash) = kit(&a, "Basement samples", 220.0);
    let file = temp.0.join(file_name("Basement samples", KIT_FILE_EXTENSION));
    assert!(file.ends_with("Basement samples.notekit"));
    let bytes = export_kit(&id, &a, &file, "test").unwrap();
    assert_eq!(bytes, std::fs::metadata(&file).unwrap().len());
    // B keeps a kit of that name with another sound.
    kit(&b, "Basement samples", 440.0);
    let theirs = std::fs::read(b.join("drum-kits/user-1.json")).unwrap();
    let carried = import_kit_samples(&file, &b).unwrap();
    assert_eq!(carried.sound, Kits::new(a.join("drum-kits")).get(&id).unwrap().sound);
    assert_eq!(
        std::fs::read(note_native_audio::drum_sample::stored_path(&b.join("audio/samples"), &hash)).unwrap(),
        std::fs::read(note_native_audio::drum_sample::stored_path(&a.join("audio/samples"), &hash)).unwrap()
    );
    // What the session then does (DrumSampleAction::AdoptKit).
    let kits = Kits::new(b.join("drum-kits"));
    let (adopted, existed) = kits.adopt(&carried.name, carried.sound.clone()).unwrap();
    assert_eq!((adopted.name.as_str(), existed), ("Basement samples 2", false));
    assert_eq!(std::fs::read(b.join("drum-kits/user-1.json")).unwrap(), theirs, "theirs untouched");
    let again = import_kit_samples(&file, &b).unwrap();
    assert!(kits.adopt(&again.name, again.sound).unwrap().1, "the same file twice: the kit already there");
    assert_eq!(kits.list().len(), 2);
    // Deleted: to a scratch Trash, whole.
    let bin = temp.0.join("Trash");
    delete_kit("user-1", &b, Some(&bin)).unwrap();
    assert_eq!(std::fs::read(bin.join("user-1.json")).unwrap(), theirs);
    assert!(one_sentence(&delete_kit("user-1", &b, Some(&bin)).unwrap_err()), "already gone");
    // A built-in kit is no kit of the person's: nothing to export.
    let error = export_kit("note-kit-dust", &a, &temp.0.join("Dust.notekit"), "test").unwrap_err();
    assert!(one_sentence(&error) && !temp.0.join("Dust.notekit").exists(), "{error}");
    // Not a kit file: refused in one sentence, nothing written.
    let junk = temp.0.join("junk.notekit");
    std::fs::write(&junk, b"not a NOTE file").unwrap();
    let c = temp.0.join("c");
    let said = import_kit_samples(&junk, &c).unwrap_err();
    assert!(said.starts_with("This file can't be imported: ") && one_sentence(&said), "{said}");
    assert!(!c.join("audio").exists());
}

fn late_night(id: &str, name: &str) -> Value {
    json!({"format": "note.chain/1", "id": id, "name": name, "units": [
        note_instrument::rack::rack_default("phaser").unwrap(), note_instrument::rack::rack_default("plate").unwrap()
    ]})
}

#[test]
fn a_chain_exports_imports_renames_and_goes_to_the_trash() {
    let temp = Temp::new("chain");
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    std::fs::create_dir_all(chains_dir(&a)).unwrap();
    std::fs::write(chains_dir(&a).join("late-night.json"), serde_json::to_vec_pretty(&late_night("late-night", "Late night")).unwrap()).unwrap();
    let file = temp.0.join(file_name("Late night", CHAIN_FILE_EXTENSION));
    assert!(file.ends_with("Late night.notechain"));
    export_chain("late-night", &a, &file).unwrap();
    // Plain JSON: the chain's own document.
    let doc: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((doc["format"].as_str(), doc["name"].as_str()), (Some("note.chain/1"), Some("Late night")));
    let first = import_chain(&file, &b).unwrap();
    assert_eq!(first, LibraryFileImported { kind: LibraryFileKind::Chain, id: "late-night".into(), name: "Late night".into(), existing: false });
    assert!(import_chain(&file, &b).unwrap().existing, "the same file twice");
    // A shipped chain is never exported, renamed or deleted here.
    let shipped = &note_instrument::rack::shipped_chains()[0].id;
    assert!(one_sentence(&export_chain(shipped, &a, &temp.0.join("x.notechain")).unwrap_err()));
    assert!(chain::rename(&chains_dir(&b), shipped, "Mine").is_err());
    assert!(one_sentence(&delete_chain(shipped, &b, Some(&temp.0.join("Trash"))).unwrap_err()));
    // Renamed: its id stays.
    chain::rename(&chains_dir(&b), "late-night", "Small hours").unwrap();
    assert_eq!(chain::get(&chains_dir(&b), "late-night").unwrap().name, "Small hours");
    // Deleted: to a scratch Trash, whole.
    let bin = temp.0.join("Trash");
    assert_eq!(delete_chain("late-night", &b, Some(&bin)).unwrap(), "Small hours");
    assert!(!chains_dir(&b).join("late-night.json").exists());
    assert!(bin.join("late-night.json").is_file());
    assert!(one_sentence(&delete_chain("late-night", &b, Some(&bin)).unwrap_err()), "already gone");
    // A chain over a strip's limits is refused in one sentence, nothing written.
    let heavy: Vec<Value> = (0..5).map(|_| note_instrument::rack::rack_default("amp").unwrap()).collect();
    let big = temp.0.join("big.notechain");
    std::fs::write(&big, serde_json::to_vec(&json!({"format": "note.chain/1", "id": "big", "name": "Big", "units": heavy})).unwrap()).unwrap();
    let said = import_chain(&big, &b).unwrap_err();
    assert!(one_sentence(&said) && said.contains("one strip"), "{said}");
    assert!(!chains_dir(&b).join("big.json").exists());
}

#[test]
fn a_character_exports_and_imports_without_overwriting() {
    let temp = Temp::new("character");
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    let mut plate: Value = serde_json::from_str(note_instrument::chain::character("seventies-plate").unwrap()).unwrap();
    plate["id"] = json!("my-plate");
    plate["name"] = json!("My plate");
    let characters = paths(&a).characters;
    std::fs::create_dir_all(&characters).unwrap();
    std::fs::write(characters.join("my-plate.json"), serde_json::to_vec_pretty(&plate).unwrap()).unwrap();
    let file = temp.0.join(file_name("my-plate", CHARACTER_FILE_EXTENSION));
    export_character("my-plate", &a, &file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), std::fs::read(characters.join("my-plate.json")).unwrap(), "its document as kept");
    let first = import_character(&file, &b).unwrap();
    assert_eq!((first.kind, first.id.as_str(), first.existing), (LibraryFileKind::Character, "my-plate", false));
    assert!(import_character(&file, &b).unwrap().existing);
    // A shipped character is not in the library: nothing to export.
    assert!(one_sentence(&export_character("seventies-plate", &a, &temp.0.join("p.notecharacter")).unwrap_err()));
    assert!(export_character("../x", &a, &temp.0.join("p.notecharacter")).is_err());
}
