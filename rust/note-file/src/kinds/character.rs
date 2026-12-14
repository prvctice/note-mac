//! A character (an attitude or an environment, `note.character/1`) as a
//! file of its own (`.notecharacter`): the JSON document exactly as the
//! library keeps it in `<library>/characters/<id>.json` (no assets, so no
//! container). The app exports and imports them where characters are
//! listed (the hidden pro view's sound page); the MCP server's
//! `list_characters` / `get_character` read the same files.
//!
//! - Read with the library's own check (`note_instrument::library::
//!   check_character`), at most the library's JSON size; a newer
//!   `note.character/<n>` is refused as made by a newer NOTE.
//! - Importing never overwrites: the same id with the same document is the
//!   answer, nothing written; the same id with another document (or a
//!   shipped or signature character's id) arrives as `<id>-2` …, its `id`
//!   rewritten.
use note_instrument::library::check_character;
use serde_json::Value;
use std::path::Path;

/// A character file's extension.
pub const EXTENSION: &str = "notecharacter";
const FAMILY: &str = "note.character";
const VERSION: u64 = 1;
const MAX_RENAMES: usize = 99;

/// What an import did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub id: String,
    pub name: String,
    /// `attitude` or `environment`.
    pub field: String,
    /// The library had this very character already: nothing was written.
    pub existing: bool,
}

/// Read character file bytes: the document, checked as the library checks
/// its own (under its own id), or why not in one plain sentence.
pub fn read(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() as u64 > crate::limits::MAX_JSON {
        return Err("This file is too large to be a character.".into());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| "This file isn't a character (it isn't readable JSON).".to_owned())?;
    let format = value["format"].as_str().unwrap_or_default();
    match format
        .strip_prefix(FAMILY)
        .and_then(|v| v.strip_prefix('/'))
        .and_then(|v| v.parse::<u64>().ok())
    {
        Some(v) if v > VERSION => {
            return Err(
                "This character was made with a newer NOTE. Update NOTE to import it.".into(),
            )
        }
        Some(_) => {}
        None => return Err("This file isn't a character.".into()),
    }
    let id = value["id"].as_str().unwrap_or_default();
    if !note_core::loop_format::valid_character_id(id) {
        return Err("This character's id isn't one NOTE can use.".into());
    }
    note_instrument::chain::compile_character_value(&value)
        .map_err(|e| format!("This character can't be used: {e}"))?;
    Ok(value)
}

/// Whether the library may keep a character under `id` (not a shipped or a
/// signature instrument's character).
fn free(id: &str) -> bool {
    note_core::loop_format::valid_character_id(id)
        && note_instrument::chain::character(id).is_none()
        && !note_instrument::is_signature_id(id)
}

/// Add the character file `bytes` to the library's `dir`
/// (`<library>/characters`): never over another character.
pub fn import(bytes: &[u8], dir: &Path) -> Result<Imported, String> {
    let incoming = read(bytes)?;
    let id = incoming["id"].as_str().unwrap_or_default().to_owned();
    let name = incoming["name"].as_str().unwrap_or_default().to_owned();
    let field = incoming["field"].as_str().unwrap_or_default().to_owned();
    let candidates = std::iter::once(id.clone()).chain((2..=MAX_RENAMES + 1).map(|n| {
        let suffix = format!("-{n}");
        let room: String = id.chars().take(64 - suffix.len()).collect();
        format!("{}{suffix}", room.trim_end_matches('-'))
    }));
    for to in candidates.filter(|c| free(c)) {
        let mut document = incoming.clone();
        document["id"] = Value::String(to.clone());
        let path = dir.join(format!("{to}.json"));
        if let Ok(there) = std::fs::read(&path) {
            if serde_json::from_slice::<Value>(&there).ok().as_ref() == Some(&document) {
                return Ok(Imported {
                    id: to,
                    name,
                    field,
                    existing: true,
                });
            }
            continue;
        }
        let mut text = serde_json::to_string_pretty(&document).expect("a character");
        text.push('\n');
        // The library's own verdict on the file as it will be kept.
        check_character(&format!("{to}.json"), &text)
            .map_err(|issue| format!("This character can't be used: {issue}"))?;
        match super::chain::write_new(&path, text.as_bytes()) {
            Ok(()) => {
                return Ok(Imported {
                    id: to,
                    name,
                    field,
                    existing: false,
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!("The character couldn't be added to your library ({e})."))
            }
        }
    }
    Err("You have too many characters with this id already.".into())
}
