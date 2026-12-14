//! An instrument file (`.noteinstrument`): one library instrument, its
//! folder whole (its definition, recordings, impulse files and its own
//! characters), so it opens the same in another NOTE. The document,
//! `instrument.json`, only names the instrument the file carries:
//!
//! ```json
//! {"format": "note.instrument-file", "version": 1, "id": "phase-77"}
//! ```
//!
//! Its folder's files are the assets, `instruments/<id>/<file>` with the
//! role `instrument`, packed and imported exactly as a song file packs and
//! imports the instruments it plays: checked by the library's own rules,
//! never overwriting (the same id with other content imports as `<id>-2`).
use crate::error::{Error, Result};
use serde_json::{json, Value};

/// The newest document version this NOTE writes and reads.
pub const VERSION: u64 = 1;
const DOCUMENT: &str = "instrument.json";

/// The document naming instrument `id`.
pub fn document(id: &str) -> Value {
    json!({"format": "note.instrument-file", "version": VERSION, "id": id})
}
/// The instrument id an instrument file's document names.
pub fn read(bytes: &[u8]) -> Result<String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::refused(DOCUMENT, format!("is not valid JSON ({e})")))?;
    if value["format"] != "note.instrument-file" {
        return Err(Error::refused(
            DOCUMENT,
            "is not an instrument file's document",
        ));
    }
    let version = value["version"]
        .as_u64()
        .ok_or_else(|| Error::refused(DOCUMENT, "does not say its version"))?;
    if version > VERSION {
        return Err(Error::Newer {
            what: "instrument".into(),
        });
    }
    let id = value["id"].as_str().unwrap_or_default();
    if !note_instrument::set::valid_id(id) {
        return Err(Error::refused(
            DOCUMENT,
            "does not name a valid instrument id",
        ));
    }
    Ok(id.to_owned())
}
/// A song document that plays only instrument `id`: how an instrument
/// file goes through the song file's import (its plan names the
/// instrument's install, under a new id when its own is taken).
pub(crate) fn carrier(id: &str) -> Value {
    json!({"version": note_core::loop_format::LATEST_VERSION, "length": 0, "layers": [], "instruments": [id]})
}
