//! A song exported as MIDI (File → Export MIDI…) and imported again (File →
//! Import MIDI file…: `note_core::midi_import::to_song`) is the same song:
//! its tempo, and every note's track, pitch, start, length and velocity
//! (within the file's own resolution).
use super::*;
use crate::control::Instruments;
use note_core::looper;
use serde_json::{json, Value};

#[test]
fn a_song_exported_as_midi_imports_as_the_same_song() {
    let stored = json!({"version": 2, "length": 8, "tracks": 3,
        "layers": [
            {"track": 0, "notes": [
                {"id": 1, "midi": 48, "velocity": 0.8, "beat": 0.0, "duration": 1.5},
                {"id": 2, "midi": 55, "velocity": 0.5, "beat": 2.25, "duration": 0.75}]},
            {"track": 1, "notes": [
                {"id": 3, "midi": 64, "velocity": 0.6, "beat": 1.0, "duration": 2.0},
                {"id": 4, "midi": 67, "velocity": 0.9, "beat": 5.5, "duration": 0.5}]},
            {"track": 2, "notes": [{"id": 5, "midi": 72, "velocity": 0.4, "beat": 4.0, "duration": 1.0}]}],
        "muted": [false, false, false], "soloed": [false, false, false], "quantize": [0, 0, 0],
        "instruments": ["note-piano", "note-electric-piano", "note-organ"]});
    let document: looper::Document = note_core::loop_format::sanitize(&stored, note_core::config::TRACK_COUNT).unwrap().into();
    let bytes = document_midi(&document, 104.0, &Instruments::new(), "Round trip").unwrap();
    let song = note_core::midi_import::to_song(&bytes).unwrap();
    assert_eq!(song.bpm, 104.0, "the tempo");
    assert!(song.left_out.is_empty(), "{:?}", song.left_out);
    let notes = |doc: &Value| {
        let mut all: Vec<(u64, u64, f64, f64, f64)> = doc["layers"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|layer| {
                let track = layer["track"].as_u64().unwrap();
                layer["notes"].as_array().unwrap().iter().map(move |n| {
                    (track, n["midi"].as_u64().unwrap(), n["beat"].as_f64().unwrap(), n["duration"].as_f64().unwrap(), n["velocity"].as_f64().unwrap())
                })
            })
            .collect();
        all.sort_by(|a, b| a.partial_cmp(b).unwrap());
        all
    };
    let (before, after) = (notes(&stored), notes(&song.document));
    assert_eq!(before.len(), after.len(), "{after:?}");
    for (a, b) in before.iter().zip(&after) {
        assert_eq!((a.0, a.1), (b.0, b.1), "track and pitch: {a:?} {b:?}");
        assert!((a.2 - b.2).abs() < 1e-3 && (a.3 - b.3).abs() < 1e-3, "start and length: {a:?} {b:?}");
        assert!((a.4 - b.4).abs() <= 1.0 / 127.0, "velocity: {a:?} {b:?}");
    }
    assert_eq!(song.document["length"], json!(8.0), "its bars");
}
