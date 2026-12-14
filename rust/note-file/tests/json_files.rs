//! Saved rack chains (`.notechain`) and characters (`.notecharacter`):
//! plain JSON files, read with the engine's own checks, added to the
//! library without overwriting anything, the same file twice the one
//! already there.
use note_file::kinds::{chain, character};
use note_instrument::rack;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "note-file-json-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Every visible file in `dir` with its bytes.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.'))
        .map(|(n, p)| (n, std::fs::read(p).unwrap()))
        .collect();
    out.sort();
    out
}

/// A chain of the person's: a phaser then a plate.
fn late_night(id: &str, name: &str, rate: f64) -> Value {
    let mut phaser = rack::rack_default("phaser").unwrap();
    phaser["rate"] = json!(rate);
    json!({"format": "note.chain/1", "id": id, "name": name, "units": [
        phaser, rack::rack_default("plate").unwrap()
    ]})
}
fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap()
}

#[test]
fn a_chain_file_round_trips_and_never_overwrites() {
    let temp = Temp::new("chain");
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    // Saved in A as the app saves one, exported, imported into B.
    let doc = chain::read(&bytes(&late_night("late-night", "Late night", 0.4))).unwrap();
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("late-night.json"), chain::file_bytes(&doc)).unwrap();
    let exported = chain::file_bytes(&chain::get(&a, "late-night").unwrap());
    let first = chain::import(&exported, &b).unwrap();
    assert_eq!(
        first,
        chain::Imported { id: "late-night".into(), name: "Late night".into(), existing: false }
    );
    assert_eq!(files(&b), files(&a), "the same file in B");
    // The same file again: the one there, nothing written.
    let before = files(&b);
    assert!(chain::import(&exported, &b).unwrap().existing);
    assert_eq!(files(&b), before);
    // Another chain under the same id and name arrives renamed; B's stays.
    let other = bytes(&late_night("late-night", "Late night", 1.5));
    let second = chain::import(&other, &b).unwrap();
    assert_eq!(
        second,
        chain::Imported { id: "late-night-2".into(), name: "Late night 2".into(), existing: false }
    );
    assert_eq!(std::fs::read(b.join("late-night.json")).unwrap(), before[0].1, "untouched");
    assert_eq!(chain::own(&b).len(), 2);
    // A shipped chain's id is never taken.
    let shipped = &rack::shipped_chains()[0];
    let mine = bytes(&late_night(&shipped.id, "Mine", 0.7));
    let third = chain::import(&mine, &b).unwrap();
    assert_eq!(third.id, format!("{}-2", shipped.id));
    assert!(!b.join(format!("{}.json", shipped.id)).exists());
}

#[test]
fn a_chain_is_checked_by_the_engine_and_a_newer_one_refused() {
    let temp = Temp::new("chain-refused");
    let said = |bytes: &[u8]| chain::import(bytes, &temp.0).unwrap_err();
    let one_sentence = |s: &str| s.ends_with('.') && !s.contains('\n');
    for (bad, why) in [
        (b"not json".to_vec(), "isn't a saved chain"),
        (bytes(&json!({"format": "note.character/1", "id": "x"})), "isn't a saved chain"),
        (bytes(&json!({"format": "note.chain/2", "id": "x", "name": "X", "units": []})), "newer NOTE"),
        (bytes(&json!({"format": "note.chain/1", "id": "../x", "name": "X", "units": []})), "can't be used"),
    ] {
        let s = said(&bad);
        assert!(s.contains(why) && one_sentence(&s), "{s}");
    }
    // Nine units: more than a strip holds.
    let nine: Vec<Value> = (0..9).map(|_| rack::rack_default("width").unwrap()).collect();
    let s = said(&bytes(&json!({"format": "note.chain/1", "id": "nine", "name": "Nine", "units": nine})));
    assert!(s.contains("8 effects"), "{s}");
    // Over one strip's budget: five amps.
    let heavy: Vec<Value> = (0..5).map(|_| rack::rack_default("amp").unwrap()).collect();
    let s = said(&bytes(&json!({"format": "note.chain/1", "id": "heavy", "name": "Heavy", "units": heavy})));
    assert!(s.contains("one strip can run"), "{s}");
    // Too large to read.
    let big = vec![b' '; note_file::limits::MAX_JSON as usize + 1];
    assert!(said(&big).contains("too large"));
    assert!(files(&temp.0).is_empty(), "nothing was written");
}

#[test]
fn renaming_keeps_the_id_and_refuses_a_shipped_chain_or_a_taken_name() {
    let temp = Temp::new("chain-rename");
    let dir = &temp.0;
    chain::import(&bytes(&late_night("late-night", "Late night", 0.4)), dir).unwrap();
    chain::import(&bytes(&late_night("dawn", "Dawn", 0.9)), dir).unwrap();
    let renamed = chain::rename(dir, "late-night", "  Small   hours ").unwrap();
    assert_eq!((renamed.id.as_str(), renamed.name.as_str()), ("late-night", "Small hours"));
    assert_eq!(chain::get(dir, "late-night").unwrap().name, "Small hours");
    assert!(chain::rename(dir, "late-night", "Dawn").unwrap_err().contains("already"));
    assert!(chain::rename(dir, "late-night", "").is_err());
    assert!(chain::rename(dir, "late-night", &"x".repeat(49)).is_err());
    let shipped = &rack::shipped_chains()[0].id;
    assert!(chain::rename(dir, shipped, "Mine").unwrap_err().contains("no longer"));
    assert!(chain::rename(dir, "gone", "Mine").is_err());
}

fn plate(id: &str, name: &str) -> Value {
    let mut doc: Value =
        serde_json::from_str(note_instrument::chain::character("seventies-plate").unwrap()).unwrap();
    doc["id"] = json!(id);
    doc["name"] = json!(name);
    doc
}

#[test]
fn a_character_file_round_trips_and_never_overwrites() {
    let temp = Temp::new("character");
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("my-plate.json"), bytes(&plate("my-plate", "My plate"))).unwrap();
    let exported = std::fs::read(a.join("my-plate.json")).unwrap();
    let first = character::import(&exported, &b).unwrap();
    assert_eq!(
        first,
        character::Imported {
            id: "my-plate".into(),
            name: "My plate".into(),
            field: "environment".into(),
            existing: false
        }
    );
    let kept: Value = serde_json::from_slice(&std::fs::read(b.join("my-plate.json")).unwrap()).unwrap();
    assert_eq!(kept, plate("my-plate", "My plate"));
    let before = files(&b);
    assert!(character::import(&exported, &b).unwrap().existing, "the same file twice");
    assert_eq!(files(&b), before);
    // Another character under that id: renamed, its id rewritten; B's own untouched.
    let theirs = character::import(&bytes(&plate("my-plate", "Their plate")), &b).unwrap();
    assert_eq!((theirs.id.as_str(), theirs.existing), ("my-plate-2", false));
    let renamed: Value = serde_json::from_slice(&std::fs::read(b.join("my-plate-2.json")).unwrap()).unwrap();
    assert_eq!(renamed["id"], "my-plate-2");
    assert_eq!(std::fs::read(b.join("my-plate.json")).unwrap(), before[0].1);
    // A shipped character's id is never taken.
    let shipped = character::import(&bytes(&plate("seventies-plate", "Mine")), &b).unwrap();
    assert_eq!(shipped.id, "seventies-plate-2");
}

#[test]
fn a_character_is_checked_and_a_newer_one_refused() {
    let temp = Temp::new("character-refused");
    let said = |bytes: &[u8]| character::import(bytes, &temp.0).unwrap_err();
    let mut newer = plate("x", "X");
    newer["format"] = json!("note.character/2");
    assert!(said(&bytes(&newer)).contains("newer NOTE"));
    assert!(said(b"{").contains("isn't a character"));
    let mut broken = plate("x", "X");
    broken["chain"] = json!([{"type": "no-such-block"}]);
    assert!(said(&bytes(&broken)).contains("can't be used"));
    let mut climbing = plate("x", "X");
    climbing["id"] = json!("../../x");
    assert!(said(&bytes(&climbing)).contains("id"));
    assert!(files(&temp.0).is_empty(), "nothing was written");
}
