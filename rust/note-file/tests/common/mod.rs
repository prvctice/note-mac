//! A song that uses one of everything a song file packs, and the data
//! folder it lives in (in memory, or on disk).
#![allow(dead_code)]
use note_core::drum_machine::{DrumEdit, DrumMachine};
use note_file::{Memory, Place};
use serde_json::{json, Value};

pub const INSTRUMENT: &str = "my-reed";
pub const CHARACTER: &str = "my-plate";
pub const TAKE: &str = "take-1";

/// A 16-bit mono WAV: a decaying `hz` tone, `frames` long.
pub fn wav(rate: u32, frames: usize, hz: f64) -> Vec<u8> {
    let data = (frames * 2) as u32;
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let t = i as f64 / f64::from(rate);
        let x = 0.6 * (-t * 6.0).exp() * (std::f64::consts::TAU * hz * t).sin();
        out.extend_from_slice(&((x * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// A library instrument that plays one recording of its own.
pub fn definition(id: &str) -> Vec<u8> {
    let mut doc: Value = serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
    doc["id"] = json!(id);
    doc["name"] = json!(format!("Test {id}"));
    doc["description"] = json!("A test recording played from its own file.");
    doc["license"] = json!("Generated in the test.");
    doc["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": [{"file": "samples/a4.wav", "root_key": 69, "keys": {"lowest": 0, "highest": 127}}]
    }]);
    doc["voice"]["chain"] = json!([]);
    serde_json::to_vec_pretty(&doc).unwrap()
}
/// A library character: the shipped plate under its own id.
pub fn character(id: &str, mix: f64) -> Vec<u8> {
    let mut doc: Value =
        serde_json::from_str(note_instrument::chain::character("seventies-plate").unwrap())
            .unwrap();
    doc["id"] = json!(id);
    doc["name"] = json!(format!("Plate {mix}"));
    serde_json::to_vec_pretty(&doc).unwrap()
}
pub fn sample() -> Vec<u8> {
    wav(44100, 4410, 90.0)
}
pub fn sample_hash() -> String {
    note_file::hash::sha256(&sample())
}
pub fn take() -> Vec<u8> {
    wav(48000, 48000, 330.0)
}
pub fn take_notes(id: &str) -> Vec<u8> {
    serde_json::to_vec_pretty(
        &json!({"version": 1, "id": id, "rate": 48000, "channels": 1, "drift": 1.0}),
    )
    .unwrap()
}

/// The song: the library instrument on track 1 (its own attitude, its
/// controls), a take on track 2, the library character as the room and a
/// kick on a sampled pad.
pub fn song() -> Value {
    let mut drums = DrumMachine::default();
    for step in [0, 4, 8, 12] {
        drums
            .apply(&DrumEdit::Toggle {
                pattern: 0,
                voice: 0,
                step,
            })
            .unwrap();
    }
    let mut drums = serde_json::to_value(&drums).unwrap();
    drums["voices"][0]["sample"] = json!(0);
    drums["samples"] = json!([{"hash": sample_hash(), "name": "Kick.wav"}]);
    let notes: Vec<Value> = (0..8)
        .map(|i| json!({"id": i + 1, "midi": 60 + i % 5, "beat": i, "duration": 0.5, "velocity": 0.7}))
        .collect();
    json!({
        "version": 5, "length": 8, "bpm": 120, "savedAt": 1,
        "instruments": [INSTRUMENT, null],
        "kinds": ["midi", "audio"],
        "layers": [
            {"track": 0, "notes": notes},
            {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": TAKE, "at": 0}}
        ],
        "sound": {
            "environment": {"character": CHARACTER, "axes": [0.4, 0.6]},
            "tracks": [
                {"attitude": {"character": INSTRUMENT, "axes": [0.5, 0.5], "own": true},
                 "controls": {"instrument": INSTRUMENT, "values": {"pad_x": 0.3}}},
                {"attitude": {"character": "worn-cassette", "axes": [0.5, 0.5]}}
            ]
        },
        "drums": drums
    })
}

pub fn instrument_place(id: &str, file: &str) -> Place {
    Place::Instrument {
        id: id.into(),
        file: file.into(),
    }
}
/// Data folder A: everything the song uses.
pub fn folder_a() -> Memory {
    let mut a = Memory::default();
    a.put(
        &instrument_place(INSTRUMENT, "definition.json"),
        definition(INSTRUMENT),
    );
    a.put(
        &instrument_place(INSTRUMENT, "samples/a4.wav"),
        wav(48000, 24000, 440.0),
    );
    a.put(
        &Place::Character(CHARACTER.into()),
        character(CHARACTER, 0.5),
    );
    a.put(&Place::Take(TAKE.into()), take());
    a.put(&Place::TakeNotes(TAKE.into()), take_notes(TAKE));
    a.put(&Place::Sample(sample_hash()), sample());
    a
}
pub fn about() -> note_file::About {
    note_file::About {
        title: "Night bus".into(),
        app_version: "test".into(),
    }
}
/// The song packed from folder A.
pub fn packed() -> Vec<u8> {
    let mut out = Vec::new();
    note_file::pack_song(&song(), &folder_a(), &about(), &mut out).unwrap();
    out
}
