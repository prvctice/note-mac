//! A drum kit file (`.notekit`): one of the person's own drum kits (its
//! name and its sound: the stock kit under it, every voice's controls,
//! choke group and sample) with the samples its pads play, so it opens the
//! same in another NOTE. The document, `kit.json`:
//!
//! ```json
//! {"format": "note.kit-file", "version": 1, "name": "Basement kit",
//!  "sound": {"kit": "…", "voices": [{"level": 0.8, …, "sample": {"hash": "…", "name": "Kick.wav"}}, …]}}
//! ```
//!
//! The samples are the assets, `samples/<sha256>.wav` with the role
//! `sample`, packed and imported exactly as a song file packs and imports
//! the samples its pads play: named by their hash, so a sample the data
//! folder holds already (from a song file, or the same kit before) is
//! reused, never copied twice. The kit itself is the caller's to add
//! ([`crate::kit_of`]): the app adds it as a new kit of the person's own,
//! or answers the one it has already with the same sound.
use crate::error::{Error, Result};
use note_core::drum_machine::{sanitize_name, KitSound};
use serde_json::{json, Value};

/// The newest document version this NOTE writes and reads.
pub const VERSION: u64 = 1;
const DOCUMENT: &str = "kit.json";
const FORMAT: &str = "note.kit-file";

/// A kit as a kit file carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kit {
    pub name: String,
    pub sound: KitSound,
}

/// The document for kit `name` playing `sound`.
pub fn document(name: &str, sound: &KitSound) -> Value {
    json!({"format": FORMAT, "version": VERSION, "name": name, "sound": sound})
}

/// Read a kit file's document: its name (as the app shows names) and its
/// sound (read as the app reads a kept kit).
pub fn read(bytes: &[u8]) -> Result<Kit> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::refused(DOCUMENT, format!("is not valid JSON ({e})")))?;
    if value["format"] != FORMAT {
        return Err(Error::refused(DOCUMENT, "is not a drum kit file's document"));
    }
    let version = value["version"]
        .as_u64()
        .ok_or_else(|| Error::refused(DOCUMENT, "does not say its version"))?;
    if version > VERSION {
        return Err(Error::Newer { what: "kit".into() });
    }
    let name = value["name"]
        .as_str()
        .and_then(sanitize_name)
        .ok_or_else(|| Error::refused(DOCUMENT, "does not name the kit"))?;
    if !value["sound"]["voices"].is_array() {
        return Err(Error::refused(DOCUMENT, "does not hold the kit's sound"));
    }
    let sound = KitSound::read(&value["sound"])
        .ok_or_else(|| Error::refused(DOCUMENT, "does not hold the kit's sound"))?;
    Ok(Kit { name, sound })
}

/// A song document whose pads play only `sound`'s samples: how a kit file
/// goes through the song file's import (its plan reuses or installs each
/// sample by its hash).
pub(crate) fn carrier(sound: &KitSound) -> Value {
    let samples: Vec<Value> = sound
        .voices
        .iter()
        .filter_map(|v| v.sample.as_ref())
        .map(|s| json!({"hash": s.hash, "name": s.name}))
        .collect();
    json!({
        "version": note_core::loop_format::LATEST_VERSION,
        "length": 0,
        "layers": [],
        "drums": {"samples": samples},
    })
}
