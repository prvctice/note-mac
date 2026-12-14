//! Gain staging survey (night/gain-staging): every stock instrument at its
//! resting controls on the synthetic low-register study,
//! the Piano also at the study pad, and each drum kit on a dense groove,
//! through the app's engine path. Prints, per case, the integrated
//! loudness, the true peak, the peak into the output guard under the reference
//! master (+2.5 dB and its EQ) and the guard's worst 50 ms of gain
//! reduction (`piano_felt::song_measure`). `TRIM_DB` (default 0) is added to
//! every definition's bus trim (`balance_db`) to model a suite-wide trim.
//! Nothing is played.
use note_instrument_lab::piano_app::{app, Music};
use note_instrument_lab::piano_felt::{song, song_measure};
use note_instrument_lab::Options;
use serde_json::Value;

/// `definition` with `trim` dB added to its bus trim.
fn trimmed(definition: &str, trim: f64) -> String {
    let mut v: Value = serde_json::from_str(definition).unwrap();
    for b in v["bus"].as_array_mut().unwrap() {
        if b["type"] == "trim" {
            let now = b["balance_db"].as_f64().unwrap();
            b["balance_db"] = (now + trim).into();
        }
    }
    v.to_string()
}

/// A dense groove: 16 bars at 120 bpm, kick on every beat and the "and"
/// of 3, snare on 2 and 4 with ghost notes, closed hats in sixteenths, an
/// open hat and a crash every four bars, toms filling every eighth bar.
fn groove() -> Music {
    let beat = 0.5;
    let mut notes = Vec::new();
    for bar in 0..16 {
        let t0 = bar as f64 * 4.0 * beat;
        for b in 0..4 {
            notes.push((36.0, 1.0, t0 + b as f64 * beat, 0.2));
        }
        notes.push((36.0, 0.8, t0 + 2.5 * beat, 0.2));
        for b in [1.0, 3.0] {
            notes.push((38.0, 1.0, t0 + b * beat, 0.2));
        }
        for g in [1.75, 3.25] {
            notes.push((38.0, 0.35, t0 + g * beat, 0.1));
        }
        for s in 0..16 {
            let v = if s % 2 == 0 { 0.8 } else { 0.55 };
            notes.push((42.0, v, t0 + s as f64 * beat / 4.0, 0.05));
        }
        notes.push((46.0, 0.7, t0 + 3.5 * beat, 0.25));
        if bar % 4 == 0 {
            notes.push((49.0, 1.0, t0, 1.0));
        }
        if bar % 8 == 7 {
            for (i, k) in [50.0, 48.0, 45.0, 43.0].iter().enumerate() {
                notes.push((*k, 0.95, t0 + (2.0 + i as f64 * 0.5) * beat, 0.2));
            }
        }
    }
    Music {
        id: "groove",
        label: "a dense groove",
        dynamic: "forte",
        notes,
        pedal: Vec::new(),
        tail: 3.0,
    }
}

fn main() {
    let trim: f64 = std::env::var("TRIM_DB").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let o = Options::default();
    let (_, controls) = song(5);
    let mut cases: Vec<(String, String, Music, Vec<(&str, f64)>)> = Vec::new();
    for (id, json) in note_instrument::SUITE.iter() {
        cases.push((format!("{id} at rest"), json.to_string(), song(5).0, Vec::new()));
        if *id == "note-piano" {
            cases.push(("note-piano at the study pad".into(), json.to_string(), song(5).0, controls.clone()));
            // Study knobs with the pad at rest (the felt strip out).
            let knobs: Vec<(&str, f64)> = controls.iter().copied().filter(|(n, _)| !n.starts_with("pad_")).collect();
            cases.push(("note-piano, pad at rest, study knobs".into(), json.to_string(), song(5).0, knobs));
            // The bare piano (felt strip out, x 0.5) in the study room (study y) with study knobs.
            let bare: Vec<(&str, f64)> = controls.iter().copied().map(|(n, v)| if n == "pad_x" { (n, 0.5) } else { (n, v) }).collect();
            cases.push(("note-piano, bare in the study room".into(), json.to_string(), song(5).0, bare));
        }
    }
    for (id, json) in note_instrument::KITS.iter() {
        cases.push((format!("{id} groove"), json.to_string(), groove(), Vec::new()));
    }
    // PIANO_CASES="pad_x=0.5,pad_y=0.8;k2=1" measures only the Piano at each
    // listed control set (unlisted controls at rest), for reconciling readings.
    if let Ok(list) = std::env::var("PIANO_CASES") {
        let piano = note_instrument::suite("note-piano").unwrap().to_owned();
        cases = list
            .split(';')
            .map(|set| {
                let macros: Vec<(&str, f64)> = set
                    .split(',')
                    .filter(|p| !p.is_empty())
                    .map(|p| {
                        let (n, v) = p.split_once('=').unwrap();
                        let n: &'static str = Box::leak(n.trim().to_owned().into_boxed_str());
                        (n, v.trim().parse().unwrap())
                    })
                    .collect();
                (format!("note-piano {set}"), piano.clone(), song(5).0, macros)
            })
            .collect();
    }
    println!("suite-wide trim {trim:+.2} dB");
    for (label, def, music, macros) in cases {
        let s = app(&trimmed(&def, trim), &music, &macros, &o).unwrap();
        let m = song_measure(&s);
        println!(
            "{label:32} {:>6.1} LUFS  true peak {:>6.1}  into guard {:>6.1} dBFS  guard worst {:>7.1} dB",
            m["lufs"].as_f64().unwrap_or(f64::NAN),
            m["true_peak_db"].as_f64().unwrap_or(f64::NAN),
            m["master_peak_db"].as_f64().unwrap_or(f64::NAN),
            m["guard_worst_50ms_db"].as_f64().unwrap_or(f64::NAN),
        );
    }
}
