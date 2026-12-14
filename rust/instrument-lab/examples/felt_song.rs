//! The synthetic low-register study (`piano_felt::song`, the `piano_felt`
//! test's music) through the app's engine path at its fixed controls, stage
//! by stage (`piano_app::stages`), written as WAVs for measuring
//! (docs/piano/LIVE.md, pass 10). Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example felt_song -- <out-dir> [definition.json] [name=value ...]
//! ```
//! name=value overrides a saved control (e.g. pad_x=0.5); the whole app's
//! `piano_felt::song_measure` (master peak, the output guard) is printed.
//! ```text
//! ```
use note_instrument_lab::piano::DEFINITION;
use note_instrument_lab::piano_app::{app, stages, write};
use note_instrument_lab::piano_felt::{song, song_measure};
use note_instrument_lab::Options;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = Path::new(args.first().ok_or("usage: felt_song <out-dir> [definition.json]")?);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let definition = match args.get(1).filter(|a| !a.contains('=')) {
        Some(p) => std::fs::read_to_string(p).map_err(|e| e.to_string())?,
        None => DEFINITION.to_owned(),
    };
    let (music, mut macros) = song(5);
    for a in args.iter().skip(1).filter(|a| a.contains('=')) {
        let (n, v) = a.split_once('=').unwrap();
        let v: f64 = v.parse().map_err(|_| format!("{a}: not a number"))?;
        for m in macros.iter_mut() {
            if m.0 == n {
                m.1 = v;
            }
        }
    }
    eprintln!("controls {macros:?}");
    let whole = app(&definition, &music, &macros, &Options::default())?;
    println!("{}", song_measure(&whole));
    if std::env::var("MEASURE_ONLY").is_ok() {
        return Ok(());
    }
    for (i, (name, json)) in stages(&definition).iter().enumerate() {
        eprintln!("stage {i}: {name}");
        write(&out.join(format!("stage-{i}.wav")), &app(json, &music, &macros, &Options::default())?)?;
    }
    Ok(())
}
