//! Render a saved NOTE song's piano track through the app's engine path
//! (docs/piano/LIVE.md, pass 10: the owner's "light, twangy" verdict), at
//! the song's own saved controls and variants of them. Reads the song file,
//! never writes it. Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example song_render -- \
//!   <song.json> <out-dir> [definition.json]
//! ```
//!
//! Writes into `out-dir` (24-bit WAV, 48 kHz):
//! - `his.wav`: the song at its saved controls, the whole definition;
//! - `rest.wav`: the same notes at the definition's rest controls;
//! - `his-stage-<i>.wav`: the definition built up in signal order at his
//!   controls (`piano_app::stages`: voice and bus, then each attitude block,
//!   then the room);
//! - `his-<macro>-rest.wav`: his controls with one macro put back to rest
//!   (pad_x: the felt side; k1: the Hammer; k3: the Tape; pad_y: the room).
//!
//! With ONLY_HIS_AND_REST set, only the first two.
use note_instrument_lab::piano_app::{app, stages, write, Music};
use note_instrument_lab::Options;
use serde_json::Value;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        return Err("usage: song_render <song.json> <out-dir> [definition.json]".into());
    }
    let song: Value = serde_json::from_str(&std::fs::read_to_string(&args[0]).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let out = Path::new(&args[1]);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let definition = match args.get(2) {
        Some(p) => std::fs::read_to_string(p).map_err(|e| e.to_string())?,
        None => note_instrument::suite("note-piano").ok_or("no suite piano")?.to_owned(),
    };
    let def: Value = serde_json::from_str(&definition).map_err(|e| e.to_string())?;
    let spb = 60.0 / song["bpm"].as_f64().ok_or("bpm")?;
    // the piano track: the layer on the track whose instrument is note-piano
    let tracks = song["sound"]["tracks"].as_array().ok_or("sound.tracks")?;
    let t = tracks
        .iter()
        .position(|t| t["controls"]["instrument"].as_str() == Some("note-piano"))
        .ok_or("no piano track")?;
    let mut notes = Vec::new();
    for layer in song["layers"].as_array().ok_or("layers")? {
        if layer["track"].as_f64().map(|x| x as usize) != Some(t) {
            continue;
        }
        for n in layer["notes"].as_array().ok_or("notes")? {
            notes.push((
                n["midi"].as_f64().ok_or("midi")?,
                n["velocity"].as_f64().ok_or("velocity")?,
                n["beat"].as_f64().ok_or("beat")? * spb,
                n["duration"].as_f64().ok_or("duration")? * spb,
            ));
        }
    }
    notes.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    let music = Music {
        id: "song",
        label: "a saved song",
        dynamic: "as saved",
        notes,
        pedal: Vec::new(),
        tail: 3.0,
    };
    let names = ["pad_x", "pad_y", "k1", "k2", "k3"];
    let saved = &tracks[t]["controls"]["values"];
    let rest_of = |name: &str| -> f64 {
        def["macros"]
            .as_array()
            .and_then(|m| m.iter().find(|x| x["name"].as_str() == Some(name)))
            .and_then(|x| x["default"].as_f64())
            .unwrap_or(0.5)
    };
    let his: Vec<(&str, f64)> = names.iter().map(|n| (*n, saved[*n].as_f64().unwrap_or_else(|| rest_of(n)))).collect();
    let rest: Vec<(&str, f64)> = names.iter().map(|n| (*n, rest_of(n))).collect();
    eprintln!("his controls {his:?}; rest {rest:?}; {} notes", music.notes.len());
    let o = Options::default();
    write(&out.join("his.wav"), &app(&definition, &music, &his, &o)?)?;
    write(&out.join("rest.wav"), &app(&definition, &music, &rest, &o)?)?;
    // LIVE.md pass 11: REST_Y=<list> renders the rest controls with the
    // room's y moved (rest-y<y>.wav: the weight index's last windows swing
    // with the room's exact timing); REST_STAGES=1 renders the definition
    // built up in signal order at the rest controls (rest-stage-<i>.wav).
    if let Ok(ys) = std::env::var("REST_Y") {
        for y in ys.split(',').filter_map(|x| x.trim().parse::<f64>().ok()) {
            let v: Vec<(&str, f64)> = rest.iter().map(|(n, x)| (*n, if *n == "pad_y" { y } else { *x })).collect();
            write(&out.join(format!("rest-y{y}.wav")), &app(&definition, &music, &v, &o)?)?;
        }
    }
    if std::env::var("REST_STAGES").is_ok() {
        for (i, (name, json)) in stages(&definition).iter().enumerate() {
            eprintln!("rest stage {i}: {name}");
            write(&out.join(format!("rest-stage-{i}.wav")), &app(json, &music, &rest, &o)?)?;
        }
    }
    if std::env::var("ONLY_HIS_AND_REST").is_ok() {
        return Ok(());
    }
    for (i, (name, json)) in stages(&definition).iter().enumerate() {
        eprintln!("stage {i}: {name}");
        write(&out.join(format!("his-stage-{i}.wav")), &app(json, &music, &his, &o)?)?;
    }
    for m in ["pad_x", "k1", "k3", "pad_y"] {
        let v: Vec<(&str, f64)> = his.iter().map(|(n, x)| (*n, if *n == m { rest_of(m) } else { *x })).collect();
        write(&out.join(format!("his-{m}-rest.wav")), &app(&definition, &music, &v, &o)?)?;
    }
    Ok(())
}
