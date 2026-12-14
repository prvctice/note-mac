//! The room on the owner's song (docs/piano/LIVE.md, 13. The room): a saved
//! song's piano track through the app's engine path at its saved controls
//! with the room axis (pad y) at several positions, and with the room
//! removed (the definition without its environment), the same at the rest
//! controls. Reads the song file, never writes it. Nothing is played.
//! usage: room_song <song.json> <out-dir> [definition.json]
//! Writes `his-noroom.wav`, `his-y<y>.wav` (y = his own, 0, 0.25, 0.5, 0.75,
//! 1), `rest-noroom.wav`, `rest.wav`. `PAD_X=<x>` replaces his pad x (0.5: the
//! bare piano, the felt strip out); `YS=0.5,0.6` the room positions.
//!
//!
use note_instrument_lab::piano_app::{app, write, Music};
use note_instrument_lab::Options;
use serde_json::Value;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        return Err("usage: room_song <song.json> <out-dir> [definition.json]".into());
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
    // PAD_X in the environment replaces his pad x (the bare piano: PAD_X=0.5)
    let pad_x: Option<f64> = std::env::var("PAD_X").ok().and_then(|v| v.parse().ok());
    let his: Vec<(&str, f64)> = names
        .iter()
        .map(|n| (*n, if *n == "pad_x" && pad_x.is_some() { pad_x.unwrap() } else { saved[*n].as_f64().unwrap_or_else(|| rest_of(n)) }))
        .collect();
    let rest: Vec<(&str, f64)> = names.iter().map(|n| (*n, rest_of(n))).collect();
    let o = Options::default();
    let mut dry: Value = def.clone();
    dry.as_object_mut().ok_or("definition")?.remove("environment");
    let dry = dry.to_string();
    write(&out.join("his-noroom.wav"), &app(&dry, &music, &his, &o)?)?;
    write(&out.join("rest-noroom.wav"), &app(&dry, &music, &rest, &o)?)?;
    write(&out.join("rest.wav"), &app(&definition, &music, &rest, &o)?)?;
    let own = his[1].1;
    // YS (comma-separated) replaces the list of room positions.
    let ys: Vec<f64> = match std::env::var("YS") {
        Ok(v) => v.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
        Err(_) => vec![own, 0.0, 0.25, 0.5, 0.75, 1.0],
    };
    for y in ys {
        let v: Vec<(&str, f64)> = his.iter().map(|&(n, x)| (n, if n == "pad_y" { y } else { x })).collect();
        write(&out.join(format!("his-y{y}.wav")), &app(&definition, &music, &v, &o)?)?;
    }
    Ok(())
}
