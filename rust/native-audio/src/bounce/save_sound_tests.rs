//! "Save sound as instrument…" (`Host::saved_sound`,
//! `crate::saved_instrument::install`): the track's sound at the moment of
//! saving, played by a track on the saved instrument at rest, through the
//! app's own path (a session opened as the app opens one, played and
//! rendered as the device would).
//!
//! - Where the instrument's chain has no random processes, the saved
//!   instrument is the track to single-precision rounding (largest
//!   difference under 2e-6, the residue under -115 dB) once the track's own
//!   chain has settled: when the song starts, the track's chain is still
//!   gliding from the instrument's resting values to the track's (the
//!   engine's parameter glide), while the saved instrument starts there, so
//!   the first 0.75 s differ by less than -80 dB. Measured: -91, -97 and
//!   -99 dB over the whole render; -124 to -147 dB after the start. With
//!   only the pad and knobs moved, with a chosen character (its axes moved
//!   and a knob turned), and with the instrument's own attitude moved.
//! - A stock instrument (the Electric piano: tape and a room, whose wow and
//!   modulation are seeded by the instrument's id) saved with a chosen
//!   attitude and environment sounds the same: the level within 0.5 dB and
//!   every octave band within 1.5 dB (measured: 0.04 dB and 0.18 dB).
//! - The track itself is not changed, and nothing in the library is
//!   written over.
use super::live_tests::{bands, live_session, player_preferences, render_all, scratch};
use super::tests::RATE;
use crate::library::{
    self,
    tests::{definition, tone, wav, write, Format},
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const REED: &str = "save-reed";

/// A library instrument with a pad, a knob and an attitude of its own that
/// reads them, and no random process anywhere.
fn reed(root: &Path) {
    let mut doc = definition(REED, &[("samples/a4.wav", 69, 0, 127)]);
    doc["name"] = json!("Save reed");
    doc["macros"] = json!([
        {"name": "pad_x", "label": "Soft to bright", "default": 0.5},
        {"name": "pad_y", "label": "Clean to pushed", "default": 0.5},
        {"name": "k1", "label": "Level", "default": 0.5}
    ]);
    doc["attitude"] = json!({
        "name": "Desk", "description": "A desk's tone, a little drive and glue.", "words": ["warm", "desk"],
        "axes": {"x": 0.5, "y": 0.5},
        "chain": [
            {"type": "eq", "id": "tone", "bands": [{"shape": "high_shelf", "frequency": 4000, "q": 0.7, "gain_db": "lerp(-6, 6, pad_x)"}]},
            {"type": "saturation", "id": "drive", "curve": "tape", "oversampling": 2, "drive_db": "2 + 8 * y + 6 * pad_y", "bias": 0, "tone": 18000, "output_db": -2},
            {"type": "compressor", "id": "glue", "detector": "rms", "threshold_db": "-12 - 10 * x", "ratio": 2, "knee_db": 6, "attack": 0.01, "release": 0.2, "makeup_db": 0},
            {"type": "gain", "id": "level", "gain_db": "lerp(-6, 0, k1)"}
        ]
    });
    if let Some(o) = doc.as_object_mut() {
        o.remove("environment");
    }
    write(
        root,
        REED,
        &[
            ("definition.json", serde_json::to_vec_pretty(&doc).unwrap()),
            ("samples/a4.wav", wav(RATE, 1, Format::I16, &tone(RATE, 1, 440.0, 1.5, 0.6))),
        ],
    );
}
/// A short phrase on track 0 playing `id`, with `track` as its sound.
fn song(id: &str, track: Value) -> Value {
    let notes: Vec<Value> = [57, 60, 64, 69, 72, 64, 60, 57]
        .iter()
        .enumerate()
        .map(|(i, m)| json!({"id": i + 1, "beat": i as f64 * 0.5, "duration": 0.45, "midi": m, "velocity": 0.75}))
        .collect();
    json!({
        "version": 3, "length": 4.0, "bpm": 114.0,
        "muted": [false, false], "soloed": [false, false], "quantize": [0.0, 0.0],
        "instruments": [id, id],
        "layers": [{"track": 0.0, "span": [0.0, 4.0], "notes": notes}],
        "sound": {"tracks": [track, {}]}
    })
}
/// The track as it was, and a track on the saved instrument at rest.
struct Heard {
    heard: Vec<[f32; 2]>,
    copy: Vec<[f32; 2]>,
    /// The song's own frames (the tail follows).
    song: usize,
}
/// Track 0's sound in `dir` saved as an instrument called `name`, then the
/// song rendered as it was and again on the saved instrument at rest.
fn saved_and_heard(dir: &Path, id: &str, track: Value, name: &str) -> (Heard, String) {
    let original = song(id, track);
    let mut live = live_session(dir, &player_preferences(), &original, 0);
    let before = live.bounce.host.sound_snapshot().song;
    let saved = live.bounce.host.saved_sound(0).unwrap();
    assert_eq!(live.bounce.host.sound_snapshot().song, before, "the track is not changed");
    let folder = dir.join("instruments").join(&saved.from);
    let made = crate::saved_instrument::install(
        &library::Paths::at(dir),
        saved.definition,
        name,
        saved.library.then_some(folder.as_path()),
    )
    .unwrap();
    let super::live_tests::Live { bounce, library, .. } = live;
    let (heard, rendered) = render_all(bounce);
    drop(library);
    let again = live_session(dir, &player_preferences(), &song(&made.id, json!({})), 0);
    let super::live_tests::Live { bounce, library, .. } = again;
    let (copy, copied) = render_all(bounce);
    drop(library);
    assert_eq!(rendered.song_frames, copied.song_frames);
    (
        Heard { heard, copy, song: rendered.song_frames as usize },
        made.id,
    )
}

/// The difference between two renders against the first (dB): over all
/// of it, over its first `settle` frames, and after them (with the largest
/// single difference after them).
fn residue(a: &[[f32; 2]], b: &[[f32; 2]], settle: usize) -> (f64, f64, f64, f32) {
    let db = |lo: usize, hi: usize| {
        let (mut d, mut e) = (0.0f64, 0.0f64);
        for i in lo..hi {
            for c in 0..2 {
                d += (f64::from(a[i][c]) - f64::from(b[i][c])).powi(2);
                e += f64::from(a[i][c]).powi(2);
            }
        }
        10.0 * (d / e.max(1e-30) + 1e-30).log10()
    };
    let n = a.len().min(b.len());
    let largest = (settle..n)
        .flat_map(|i| [(a[i][0] - b[i][0]).abs(), (a[i][1] - b[i][1]).abs()])
        .fold(0f32, f32::max);
    (db(0, n), db(0, settle), db(settle, n), largest)
}

#[test]
fn a_saved_sound_is_the_track() {
    for (case, track) in [
        // The pad and the knob only: the instrument's own attitude.
        ("controls", json!({"controls": {"instrument": REED, "values": {"pad_x": 0.85, "pad_y": 0.15, "k1": 0.7}}})),
        // A chosen attitude, its square moved and one knob turned.
        ("character", json!({
            "attitude": {"character": "phased-seventies", "axes": [0.7, 0.2], "parameters": {"attitude.phaser.mix": 0.6}},
            "controls": {"instrument": REED, "values": {"pad_x": 0.2, "k1": 0.9}}
        })),
        // The instrument's own attitude, its square moved and a knob turned.
        ("own", json!({
            "attitude": {"character": REED, "axes": [0.15, 0.9], "own": true, "parameters": {"attitude.glue.ratio": 4.0}},
            "controls": {"instrument": REED, "values": {"pad_y": 0.6}}
        })),
    ] {
        let dir = scratch(&format!("save-sound-{case}"));
        reed(&dir);
        let theirs = fs::read(dir.join("instruments").join(REED).join("definition.json")).unwrap();
        let (r, id) = saved_and_heard(&dir, REED, track, "My reed sound");
        assert_eq!(id, "my-reed-sound", "{case}");
        assert!(r.heard.iter().any(|f| f[0].abs() > 1e-3), "{case}: it sounds");
        assert_eq!(r.heard.len(), r.copy.len(), "{case}: the same length");
        // The same, but for the first moments: the track's chain glides
        // from the instrument's resting values to the track's when the
        // song starts, while the saved instrument starts there. After that
        // they differ by single-precision rounding alone.
        let (whole, start, rest, largest) = residue(&r.heard, &r.copy, RATE as usize * 3 / 4);
        eprintln!("{case}: residue {whole:.1} dB (first 0.75 s {start:.1} dB, after {rest:.1} dB, largest difference after {largest:e})");
        assert!(whole < -80.0 && start < -80.0, "{case}: {whole} dB, {start} dB at the start");
        assert!(rest < -115.0 && largest < 2e-6, "{case}: {rest} dB, {largest} after the start");
        // Its recording travelled; the instrument it came from is untouched.
        let ours = dir.join("instruments").join(&id);
        assert_eq!(
            fs::read(ours.join("samples/a4.wav")).unwrap(),
            fs::read(dir.join("instruments").join(REED).join("samples/a4.wav")).unwrap()
        );
        assert_eq!(fs::read(dir.join("instruments").join(REED).join("definition.json")).unwrap(), theirs);
        let doc: Value = serde_json::from_slice(&fs::read(ours.join("definition.json")).unwrap()).unwrap();
        assert_eq!((doc["name"].as_str(), doc.get("origin")), (Some("My reed sound"), None), "{case}: in Custom");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_stock_sound_saved_with_its_fields_sounds_the_same() {
    let dir = scratch("save-sound-stock");
    let track = json!({
        "attitude": {"character": "worn-cassette", "axes": [0.3, 0.6], "parameters": {"attitude.glue.ratio": 2.5}},
        "environment": {"character": "small-wood-room", "axes": [0.6, 0.3]},
        "controls": {"instrument": "note-electric-piano", "values": {"pad_x": 0.8, "pad_y": 0.1, "k1": 0.4, "k2": 0.7, "k3": 0.2}}
    });
    // A library instrument already called "Electric piano 2" keeps its place.
    let mut theirs: Value = serde_json::from_str(note_instrument::suite("note-electric-piano").unwrap()).unwrap();
    theirs["id"] = json!("electric-piano-2");
    theirs["name"] = json!("Electric piano 2");
    write(&dir, "electric-piano-2", &[("definition.json", serde_json::to_vec_pretty(&theirs).unwrap())]);
    let (r, id) = saved_and_heard(&dir, "note-electric-piano", track, "Electric piano");
    let doc: Value =
        serde_json::from_slice(&fs::read(dir.join("instruments").join(&id).join("definition.json")).unwrap()).unwrap();
    assert_eq!(doc["name"], "Electric piano 3", "a free name: the stock one and theirs are taken");
    assert_eq!(id, "electric-piano-3");
    assert_eq!(doc["attitude"]["character"], "worn-cassette");
    assert_eq!(doc["attitude"]["axes"], json!({"x": 0.3, "y": 0.6}));
    assert_eq!(doc["environment"]["character"], "small-wood-room");
    let level = |x: &[[f32; 2]]| {
        let sum: f64 = x.iter().map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)).sum();
        10.0 * (sum / x.len() as f64).log10()
    };
    let n = r.song;
    let (a, b) = (&r.heard[..n], &r.copy[..n]);
    assert!((level(a) - level(b)).abs() < 0.5, "level {} vs {} dB", level(a), level(b));
    for (i, (x, y)) in bands(a).iter().zip(bands(b)).enumerate() {
        assert!((x - y).abs() < 1.5, "band {i}: {x} vs {y} dB");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_saved_sound_never_takes_a_place_that_is_taken() {
    let dir = scratch("save-sound-names");
    let paths = library::Paths::at(&dir);
    let definition = |id: &str| {
        let mut d: Value = serde_json::from_str(note_instrument::suite("note-bells").unwrap()).unwrap();
        d["id"] = json!(id);
        d
    };
    let a = crate::saved_instrument::install(&paths, definition("note-bells"), "  My   bells ", None).unwrap();
    assert_eq!((a.id.as_str(), a.name.as_str()), ("my-bells", "My bells"));
    let b = crate::saved_instrument::install(&paths, definition("note-bells"), "My bells", None).unwrap();
    assert_eq!((b.id.as_str(), b.name.as_str()), ("my-bells-2", "My bells 2"));
    // A stock id is never used, nor an empty name.
    let c = crate::saved_instrument::install(&paths, definition("note-bells"), "Note piano", None).unwrap();
    assert_ne!(c.id, "note-piano");
    assert!(crate::saved_instrument::install(&paths, definition("note-bells"), "   ", None).is_err());
    // Nothing is left out of sight.
    let hidden: Vec<_> = fs::read_dir(&paths.instruments)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".note-save"))
        .collect();
    assert!(hidden.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
