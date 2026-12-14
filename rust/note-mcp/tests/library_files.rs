//! What the app does to saved chains and characters as files (import,
//! rename, delete: `note_file::kinds::{chain, character}`, the same
//! functions `src-tauri/src/library_files.rs` calls) is what the server's
//! existing tools then read: listed, read back, gone when deleted. No tool
//! is added; nothing here writes notes or parts.
mod common;
use common::Server;
use note_file::kinds::{chain, character};
use serde_json::{json, Value};

fn chains(s: &mut Server) -> Vec<(String, String)> {
    let l = s.ok("list_chains", json!({}));
    l["chains"].as_array().unwrap().iter().filter(|c| c["origin"] == "library")
        .map(|c| (c["id"].as_str().unwrap().to_owned(), c["name"].as_str().unwrap().to_owned())).collect()
}

#[test]
fn chains_the_app_imports_renames_and_deletes_are_what_the_server_lists() {
    let mut s = Server::ready("app-chains", &[]);
    let dir = s.lib().join("chains");
    let doc = json!({"format": "note.chain/1", "id": "late-night", "name": "Late night", "units": [
        note_instrument_rack_default("phaser"), note_instrument_rack_default("plate")]});
    let file = serde_json::to_vec(&doc).unwrap();
    // Imported (File → Import chain…).
    assert!(!chain::import(&file, &dir).unwrap().existing);
    assert_eq!(chains(&mut s), [("late-night".to_owned(), "Late night".to_owned())]);
    let g = s.ok("get_chain", json!({"id": "late-night"}));
    assert_eq!(g["chain"]["units"].as_array().unwrap().len(), 2);
    // A second, clashing one arrives renamed and is listed beside it.
    let mut other = doc.clone();
    other["units"][0]["rate"] = json!(1.5);
    let second = chain::import(&serde_json::to_vec(&other).unwrap(), &dir).unwrap();
    assert_eq!((second.id.as_str(), second.name.as_str()), ("late-night-2", "Late night 2"));
    assert_eq!(chains(&mut s).len(), 2);
    // Renamed (its Menu's Rename…): the same id, the new name.
    chain::rename(&dir, "late-night", "Small hours").unwrap();
    assert!(chains(&mut s).contains(&("late-night".to_owned(), "Small hours".to_owned())));
    assert_eq!(s.ok("get_chain", json!({"id": "late-night"}))["chain"]["name"], "Small hours");
    // Exported, then deleted (to the Trash: out of the folder): gone from the list; the file brings it back.
    let exported = chain::file_bytes(&chain::get(&dir, "late-night").unwrap());
    std::fs::remove_file(dir.join("late-night.json")).unwrap();
    assert!(!chains(&mut s).iter().any(|(id, _)| id == "late-night"));
    s.fails("get_chain", json!({"id": "late-night"}));
    chain::import(&exported, &dir).unwrap();
    assert!(chains(&mut s).contains(&("late-night".to_owned(), "Small hours".to_owned())));
    // A chain the server writes the app reads the same way.
    s.ok("put_chain", json!({"chain": {"format": "note.chain/1", "id": "from-claude", "name": "From Claude", "units": [note_instrument_rack_default("tremolo")]}}));
    assert_eq!(chain::get(&dir, "from-claude").unwrap().name, "From Claude");
    s.close();
}

/// A rack unit as the Add menu makes it.
fn note_instrument_rack_default(kind: &str) -> Value {
    note_instrument::rack::rack_default(kind).unwrap()
}

#[test]
fn a_character_the_app_imports_is_what_the_server_lists_and_reads() {
    let mut s = Server::ready("app-characters", &[]);
    let dir = s.lib().join("characters");
    let mut plate: Value = serde_json::from_str(note_instrument::chain::character("seventies-plate").unwrap()).unwrap();
    plate["id"] = json!("pine-plate");
    plate["name"] = json!("Pine plate");
    let first = character::import(&serde_json::to_vec(&plate).unwrap(), &dir).unwrap();
    assert_eq!((first.id.as_str(), first.existing), ("pine-plate", false));
    let listed = s.ok("list_characters", json!({"field": "environment"}));
    let text = listed.to_string();
    assert!(text.contains("pine-plate") && text.contains("Pine plate"), "{text}");
    assert_eq!(s.ok("get_character", json!({"id": "pine-plate"}))["character"]["name"], "Pine plate");
    // A clashing one arrives renamed; the server reads both.
    plate["name"] = json!("Another plate");
    let second = character::import(&serde_json::to_vec(&plate).unwrap(), &dir).unwrap();
    assert_eq!(second.id, "pine-plate-2");
    assert_eq!(s.ok("get_character", json!({"id": "pine-plate-2"}))["character"]["id"], "pine-plate-2");
    s.close();
}
