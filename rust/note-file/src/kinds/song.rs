//! A song document (`song.json`: the stored song exactly as the app saves
//! it, `mix` and all) and what it names outside itself:
//!
//! - recorded takes: `layers[].audio.id`;
//! - drum pad samples: `drums.samples[].hash`;
//! - instruments: `instruments[]`, each track's `sound.tracks[].controls.instrument`,
//!   and a sound field that is its instrument's own (`own: true`, whose
//!   `character` names the instrument);
//! - characters: every other sound field's `character`
//!   (`sound.environment`, `sound.tracks[].attitude` / `.environment`).
//!
//! Which of those are packed is the store's answer: only what the data
//! folder holds (a library instrument, a library character); built-ins,
//! the stock suite and shipped characters are part of every NOTE and are
//! never packed. An import renames some of them ([`Remap`]) and
//! [`rewrite`] carries that into the document.
use crate::error::{Error, Result};
use note_core::loop_format::{sanitize_audio, LATEST_VERSION};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const DOCUMENT: &str = "song.json";

/// Everything a song names outside itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct References {
    pub takes: BTreeSet<String>,
    pub samples: BTreeSet<String>,
    pub instruments: BTreeSet<String>,
    pub characters: BTreeSet<String>,
}

/// New names an import gives (old id to new id); what is not listed keeps
/// its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remap {
    pub takes: BTreeMap<String, String>,
    pub instruments: BTreeMap<String, String>,
    pub characters: BTreeMap<String, String>,
}

/// Every sound field of a song (the song's environment, then each
/// track's attitude and environment).
fn fields(document: &Value) -> impl Iterator<Item = &Value> {
    let sound = &document["sound"];
    let tracks = sound["tracks"].as_array().into_iter().flatten();
    std::iter::once(&sound["environment"])
        .chain(tracks.flat_map(|t| [&t["attitude"], &t["environment"]]))
        .filter(|f| f.is_object())
}
fn fields_mut(document: &mut Value) -> Vec<&mut Value> {
    let sound = &mut document["sound"];
    let Some(sound) = sound.as_object_mut() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, value) in sound.iter_mut() {
        match (key.as_str(), value) {
            ("environment", field @ Value::Object(_)) => out.push(field),
            ("tracks", Value::Array(tracks)) => {
                for track in tracks.iter_mut().filter_map(Value::as_object_mut) {
                    for (name, field) in track.iter_mut() {
                        if (name == "attitude" || name == "environment") && field.is_object() {
                            out.push(field);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}
fn own(field: &Value) -> bool {
    field["own"] == Value::Bool(true)
}

/// The take a stretched take's sidecar (`notes`) says it was made from.
/// A song keeps that original beside it, so the part can go back to it.
pub fn source_take(notes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(notes).ok()?;
    let from = value["from"].as_str()?;
    note_core::loop_format::valid_audio_id(from).then(|| from.to_owned())
}

/// What `document` names outside itself.
pub fn references(document: &Value) -> References {
    let mut refs = References::default();
    let strings = |v: &Value| v.as_str().map(str::to_owned);
    for layer in document["layers"].as_array().into_iter().flatten() {
        refs.takes.extend(strings(&layer["audio"]["id"]));
    }
    for sample in document["drums"]["samples"]
        .as_array()
        .into_iter()
        .flatten()
    {
        refs.samples.extend(strings(&sample["hash"]));
    }
    for id in document["instruments"].as_array().into_iter().flatten() {
        refs.instruments.extend(strings(id));
    }
    for track in document["sound"]["tracks"].as_array().into_iter().flatten() {
        refs.instruments
            .extend(strings(&track["controls"]["instrument"]));
    }
    for field in fields(document) {
        let target = if own(field) {
            &mut refs.instruments
        } else {
            &mut refs.characters
        };
        target.extend(strings(&field["character"]));
    }
    refs
}

/// `document` with every reference `remap` renames renamed.
pub fn rewrite(document: &Value, remap: &Remap) -> Value {
    let mut out = document.clone();
    let rename = |value: &mut Value, map: &BTreeMap<String, String>| {
        if let Some(new) = value.as_str().and_then(|old| map.get(old)) {
            *value = Value::String(new.clone());
        }
    };
    for layer in out["layers"].as_array_mut().into_iter().flatten() {
        if layer["audio"].is_object() {
            rename(&mut layer["audio"]["id"], &remap.takes);
        }
    }
    for id in out["instruments"].as_array_mut().into_iter().flatten() {
        rename(id, &remap.instruments);
    }
    // Envelopes are keyed by portable instrument ID. Keep the setting with
    // its instrument when desktop import installs a renamed library copy.
    if let Some(sounds) = out
        .pointer_mut("/mix/sounds")
        .and_then(Value::as_object_mut)
    {
        for (old, new) in &remap.instruments {
            if let Some(sound) = sounds.remove(old) {
                sounds.insert(new.clone(), sound);
            }
        }
    }
    for track in out["sound"]["tracks"].as_array_mut().into_iter().flatten() {
        if track["controls"].is_object() {
            rename(&mut track["controls"]["instrument"], &remap.instruments);
        }
    }
    for field in fields_mut(&mut out) {
        let map = if own(field) {
            &remap.instruments
        } else {
            &remap.characters
        };
        rename(&mut field["character"], map);
    }
    out
}

/// Read a song document: a song this NOTE opens (its version not newer),
/// as the value it is stored as.
pub fn read(bytes: &[u8]) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::refused(DOCUMENT, format!("is not valid JSON ({e})")))?;
    check(&value)?;
    Ok(value)
}
/// `document` is a song this NOTE opens: its version.
pub fn check(document: &Value) -> Result<u64> {
    let version = document["version"]
        .as_u64()
        .ok_or_else(|| Error::refused(DOCUMENT, "is not a song"))?;
    if version > u64::from(LATEST_VERSION) {
        return Err(Error::Newer {
            what: "song".into(),
        });
    }
    if !document["racks"].is_null()
        && (version < 7 || !note_core::loop_format::SongRacks::valid_for_import(
            &document["racks"], note_core::config::TRACK_COUNT,
        ))
    {
        return Err(Error::refused(DOCUMENT, "contains invalid effects or volume automation"));
    }
    if sanitize_audio(document, note_core::config::TRACK_COUNT).is_none() {
        return Err(Error::refused(DOCUMENT, "is not a song this NOTE can open"));
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn malformed_racks_are_refused_before_import() {
        let mut value = song();
        value["version"] = json!(8);
        value["racks"] = json!({"volume":{"master":[[0,0],[4,1]]}});
        assert!(check(&value).is_ok());
        for bad in [json!([[4,0.5],[5]]), json!([[2,2]]), json!([[1,0],[0,1]])] {
            value["racks"]["volume"]["drums"] = bad;
            assert!(check(&value).unwrap_err().to_string().contains("automation"));
        }
        value["racks"] = json!({"master":{"units":[{"type":"phaser","id":"p","values":{"rate":"fast"}}]}});
        assert!(check(&value).unwrap_err().to_string().contains("effects"));
    }

    fn song() -> Value {
        json!({
            "version": 4, "length": 8, "bpm": 96,
            "instruments": ["my-reed", "glass", null],
            "kinds": ["midi", "midi", "audio"],
            "layers": [
                {"track": 0, "notes": [{"id": 1, "midi": 60, "beat": 0, "duration": 1, "velocity": 0.8}]},
                {"track": 2, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
            ],
            "sound": {
                "environment": {"character": "my-room", "axes": [0.5, 0.5]},
                "tracks": [
                    {"attitude": {"character": "my-reed", "axes": [0.2, 0.3], "own": true},
                     "controls": {"instrument": "my-reed", "values": {"pad_x": 0.4}}},
                    {"attitude": {"character": "worn-cassette", "axes": [0.5, 0.5]}}
                ]
            },
            "drums": {"samples": [{"hash": "ab".repeat(32), "name": "Kick"}]},
            "mix": {"scene": {"keep": true}}
        })
    }

    #[test]
    fn every_reference_is_found() {
        let refs = references(&song());
        assert_eq!(refs.takes, BTreeSet::from(["take-1".to_owned()]));
        assert_eq!(refs.samples, BTreeSet::from(["ab".repeat(32)]));
        assert_eq!(
            refs.instruments,
            BTreeSet::from(["my-reed".to_owned(), "glass".to_owned()])
        );
        assert_eq!(
            refs.characters,
            BTreeSet::from(["my-room".to_owned(), "worn-cassette".to_owned()])
        );
    }

    #[test]
    fn a_remap_renames_every_reference_and_nothing_else() {
        let remap = Remap {
            takes: BTreeMap::from([("take-1".into(), "h0123456789abcdef".into())]),
            instruments: BTreeMap::from([("my-reed".into(), "my-reed-2".into())]),
            characters: BTreeMap::from([("my-room".into(), "my-room-2".into())]),
        };
        let out = rewrite(&song(), &remap);
        assert_eq!(out["layers"][1]["audio"]["id"], "h0123456789abcdef");
        assert_eq!(out["instruments"], json!(["my-reed-2", "glass", null]));
        assert_eq!(
            out["sound"]["tracks"][0]["attitude"]["character"],
            "my-reed-2"
        );
        assert_eq!(
            out["sound"]["tracks"][0]["controls"]["instrument"],
            "my-reed-2"
        );
        assert_eq!(out["sound"]["environment"]["character"], "my-room-2");
        assert_eq!(
            out["sound"]["tracks"][1]["attitude"]["character"],
            "worn-cassette"
        );
        assert_eq!(
            (&out["bpm"], &out["mix"]),
            (&json!(96), &json!({"scene": {"keep": true}}))
        );
        let refs = references(&out);
        assert!(refs.instruments.contains("my-reed-2") && !refs.instruments.contains("my-reed"));
    }

    #[test]
    fn a_newer_song_is_refused_as_newer() {
        let mut newer = song();
        newer["version"] = json!(LATEST_VERSION + 1);
        assert_eq!(
            check(&newer),
            Err(Error::Newer {
                what: "song".into()
            })
        );
        assert!(matches!(
            read(b"{\"version\": 2}"),
            Err(Error::Refused { .. })
        ));
        assert_eq!(check(&song()), Ok(4));
    }
}
