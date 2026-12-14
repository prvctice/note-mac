//! A saved sound becomes a library instrument (`control::SavedSound`, the
//! track ⋯ Menu's "Save sound as instrument…"): a new folder in
//! `<library>/instruments/<id>/` holding the definition and, for a sound
//! saved from a library instrument, that instrument's recordings and
//! impulse files (the WAV files its definition names by path). The library
//! watcher then lists it in the Sound panel's Custom folder like any new
//! folder, where it exports as a `.noteinstrument` like any other.
//!
//! Never over anything: the id comes from the name (`my-sound`, else
//! `my-sound-2` …, never a stock, built-in or signature id), the name is
//! made unique among the library's and the stock instruments' names
//! (`Electric piano 2`), the folder is written whole out of sight
//! (`instruments/.note-save-<n>/`), checked by the library's own rule
//! (`note_instrument::library::check_folder`), and moved into place in one
//! rename that is refused if the place is taken.
use crate::library::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The longest instrument name a saved sound takes.
pub const MAX_NAME: usize = 48;
/// The longest id base (room for `-<n>` and a character suffix).
const MAX_ID: usize = 48;

/// A saved instrument: its id and name in the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub id: String,
    pub name: String,
}

/// A name as kept: control characters and runs of spaces gone, trimmed, at
/// most [`MAX_NAME`] characters.
pub fn clean_name(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ").chars().take(MAX_NAME).collect::<String>().trim_end().to_owned()
}
/// The id for `name`: lowercase letters, digits and `-`, starting with a
/// letter.
pub fn id_for(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let mut id = id.trim_matches('-').to_owned();
    if !id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id = if id.is_empty() { "my-sound".into() } else { format!("my-{id}") };
    }
    id.truncate(MAX_ID);
    id.trim_end_matches('-').to_owned()
}
/// Whether the library may hold an instrument called `id`.
fn reserved(id: &str) -> bool {
    !note_instrument::set::valid_id(id)
        || note_instrument::set::is_builtin(id)
        || note_instrument::suite(id).is_some()
        || note_instrument::signature(id).is_some()
        || note_instrument::is_signature_id(id)
}
/// The names of the instruments in `instruments` (each folder's
/// definition) and the stock suite's.
fn names(instruments: &Path) -> Vec<String> {
    let mut out: Vec<String> = note_instrument::SUITE
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<Value>(json).ok())
        .filter_map(|v| v["name"].as_str().map(str::to_owned))
        .collect();
    for entry in std::fs::read_dir(instruments).into_iter().flatten().flatten() {
        let definition = entry.path().join("definition.json");
        if let Some(name) = std::fs::read(definition)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v["name"].as_str().map(str::to_owned))
        {
            out.push(name);
        }
    }
    out
}
/// Every WAV file under `folder` (relative paths, plain names only, no
/// hidden files): the recordings and impulse files a definition names.
fn wavs(folder: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 4 {
            return;
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                walk(root, &path, depth + 1, out);
            } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".wav") {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, folder, 0, &mut out);
    out.sort();
    out
}
struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Install `definition` (a saved sound) as a new library instrument called
/// `name` in `paths`, with the WAV files of `from` (the library folder it
/// was saved from, if any). See the module notes.
pub fn install(paths: &Paths, mut definition: Value, name: &str, from: Option<&Path>) -> Result<Saved, String> {
    let wanted = clean_name(name);
    if wanted.is_empty() {
        return Err("Give the instrument a name.".into());
    }
    let instruments = &paths.instruments;
    std::fs::create_dir_all(instruments).map_err(|e| format!("The instrument couldn't be saved ({e})."))?;
    let taken_names = names(instruments);
    let name = std::iter::once(wanted.clone())
        .chain((2..1000).map(|n| {
            let suffix = format!(" {n}");
            let room = MAX_NAME - suffix.chars().count();
            format!("{}{suffix}", wanted.chars().take(room).collect::<String>().trim_end())
        }))
        .find(|n| !taken_names.iter().any(|t| t == n))
        .ok_or("You have too many instruments with this name already.")?;
    let base = id_for(&name);
    let staging = instruments.join(format!(".note-save-{}", note_instrument::library::unique()));
    let _cleanup = Cleanup(staging.clone());
    for id in std::iter::once(base.clone()).chain((2..1000).map(|n| format!("{base}-{n}"))) {
        if reserved(&id) || std::fs::symlink_metadata(instruments.join(&id)).is_ok() {
            continue;
        }
        definition["id"] = json!(id);
        definition["name"] = json!(name);
        let folder = staging.join(&id);
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&folder).map_err(|e| format!("The instrument couldn't be saved ({e})."))?;
        let mut text = serde_json::to_string_pretty(&definition).map_err(|e| e.to_string())?;
        text.push('\n');
        std::fs::write(folder.join("definition.json"), text)
            .map_err(|e| format!("The instrument couldn't be saved ({e})."))?;
        if let Some(from) = from {
            for rel in wavs(from) {
                let to = folder.join(&rel);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("The instrument couldn't be saved ({e})."))?;
                }
                std::fs::copy(from.join(&rel), &to)
                    .map_err(|e| format!("The instrument's recordings couldn't be copied ({e})."))?;
            }
        }
        note_instrument::library::check_folder(&folder, note_instrument::library::Limits::DEFAULT)
            .map_err(|r| format!("This sound can't be saved as an instrument: {}.", r.first()))?;
        if std::fs::symlink_metadata(instruments.join(&id)).is_ok() {
            continue;
        }
        std::fs::rename(&folder, instruments.join(&id))
            .map_err(|e| format!("The instrument couldn't be saved ({e})."))?;
        return Ok(Saved { id, name });
    }
    Err("You have too many instruments with this name already.".into())
}
