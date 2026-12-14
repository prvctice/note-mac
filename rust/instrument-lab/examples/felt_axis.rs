//! The stock Piano's loudness along the pad's felt-to-bright axis
//! (docs/piano/LIVE.md, pass 10, `piano_felt`): every standard phrase
//! (`piano_app::phrases`) rendered through the app's engine path at a row of
//! pad x positions, the other controls at rest; prints the integrated
//! loudness (LUFS, BS.1770) and the master's sample peak. Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example felt_axis -- \
//!   [definition.json] [--flat]
//! ```
//! `--flat` sets the voice's envelope level to 1 (the pad's level terms
//! taken out), so the loudness the axis gives on its own is measured.
use note_instrument_lab::analysis::integrated_loudness;
use note_instrument_lab::piano_app::{app, phrases};
use note_instrument_lab::Options;
use serde_json::Value;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flat = args.iter().any(|a| a == "--flat");
    let mut definition = match args.iter().find(|a| !a.starts_with("--")) {
        Some(p) => std::fs::read_to_string(p).map_err(|e| e.to_string())?,
        None => note_instrument::suite("note-piano").ok_or("no suite piano")?.to_owned(),
    };
    if flat {
        let mut v: Value = serde_json::from_str(&definition).map_err(|e| e.to_string())?;
        v["voice"]["envelope"]["level"] = Value::from("1");
        definition = v.to_string();
    }
    let def: Value = serde_json::from_str(&definition).map_err(|e| e.to_string())?;
    let rest = |name: &str| -> f64 {
        def["macros"]
            .as_array()
            .and_then(|m| m.iter().find(|x| x["name"].as_str() == Some(name)))
            .and_then(|x| x["default"].as_f64())
            .unwrap_or(0.5)
    };
    let xs = [0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.75, 0.9, 1.0];
    println!("pad_x {}", xs.map(|x| format!("{x:.2}")).join(" "));
    for music in phrases() {
        let mut row = Vec::new();
        for &x in &xs {
            let macros: Vec<(&str, f64)> = ["pad_x", "pad_y", "k1", "k2", "k3"]
                .iter()
                .map(|n| (*n, if *n == "pad_x" { x } else { rest(n) }))
                .collect();
            let s = app(&definition, &music, &macros, &Options::default())?;
            let l: Vec<f32> = s.left.iter().map(|v| *v as f32).collect();
            let r: Vec<f32> = s.right.iter().map(|v| *v as f32).collect();
            let lufs = integrated_loudness(&l, &r, 48000.0).unwrap_or(f64::NAN);
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            row.push(format!("{lufs:.2}/{:.1}", 20.0 * f64::from(peak).log10()));
        }
        println!("{} {}", music.id, row.join(" "));
    }
    Ok(())
}
