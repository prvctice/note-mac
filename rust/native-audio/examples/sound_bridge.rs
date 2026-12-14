//! A development bridge to the real sound fields, for the frontend's dev page
//! and the concept screenshots (scripts/sound-ui-shots.mjs): a native host on
//! a simulated clock (no device opens; nothing plays aloud) answering JSON
//! lines on stdin with JSON lines on stdout, through the same wire mapping the
//! desktop app uses (src-tauri/src/sound.rs).
//!
//! In:  {"id":1,"action":{"kind":"axes","track":0,"field":"attitude","x":0.7,"y":0.4}}
//!      {"id":2,"state":true}
//!      {"id":3,"trackKind":{"track":1,"kind":"audio"}}
//!      {"id":4,"instrument":{"track":0,"id":"piano"}}   (a built-in, or a suite id)
//!      {"id":5,"library":true}
//! Out: {"id":1,"reply":<SoundDescription>} · {"id":2,"state":<SoundState>} ·
//!      {"id":5,"library":<LibraryState>} (the stock suite, installed here as the app's library installs it) ·
//!      {"id":n,"ok":true} · {"id":n,"error":"..."}
use note_native_audio::control::player_controls::player_controls;
use note_native_audio::control::{Choice, Host};
use note_native_audio::render::{Renderer, BLOCK};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

#[path = "../../../src-tauri/src/sound.rs"]
#[allow(dead_code)]
mod sound;
// The app's library wire mapping (compiled here so its player controls are
// the ones the app sends).
#[path = "../../../src-tauri/src/library.rs"]
#[allow(dead_code)]
mod library;

/// The suite as the library lists it (src-tauri/src/library.rs's wire form).
fn suite_listing() -> serde_json::Value {
    let instruments: Vec<serde_json::Value> = note_instrument::SUITE
        .iter()
        .map(|(id, json)| {
            let compiled = note_instrument::compile(json).expect("suite definition");
            let controls: Vec<note_desktop_protocol::InstrumentControl> = player_controls(&compiled)
                .iter()
                .map(library::control)
                .collect();
            let meta = compiled.metadata();
            json!({"id": id, "name": meta.name, "description": meta.description, "words": meta.tags,
                   "family": format!("{:?}", compiled.family()).to_lowercase(), "status": "ready", "playing": true,
                   "errors": [], "warnings": [], "generation": 1, "zones": 0, "bytes": 0, "loadSeconds": 0.0,
                   "bundled": true, "controls": controls})
        })
        .collect();
    json!({"revision": 1, "root": "/tmp/note-shots/instruments", "characters": [], "bytes": 0,
           "instrumentBudget": 1, "libraryBudget": 1, "instruments": instruments})
}

fn step(renderer: &mut Renderer, host: &mut Host, blocks: usize) -> Result<(), String> {
    let mut output = [0.0f32; BLOCK * 2];
    for _ in 0..blocks {
        renderer.output(&mut output, 2, false);
        host.pump(host.now())?;
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let (mut renderer, port) = Renderer::new(48000)?;
    let mut host = Host::interactive(port, 48000, None)?;
    // The stock suite, as the app's library installs it.
    for (id, json) in note_instrument::SUITE {
        host.put_instrument(id, json)?;
    }
    step(&mut renderer, &mut host, 8)?;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = request["id"].clone();
        let answer: Result<Value, String> = (|| {
            if let Some(action) = request.get("action") {
                let action = serde_json::from_value(action.clone()).map_err(|e| e.to_string())?;
                let view = host.sound(sound::action(action)?)?;
                step(&mut renderer, &mut host, 4)?;
                return Ok(json!({"reply": sound::description(view)}));
            }
            if let Some(kind) = request.get("trackKind") {
                let track = kind["track"].as_u64().ok_or("track")? as usize;
                let kind =
                    serde_json::from_value(kind["kind"].clone()).map_err(|e| e.to_string())?;
                host.set_track_kind(track, kind)?;
                step(&mut renderer, &mut host, 4)?;
                return Ok(json!({"ok": true}));
            }
            if let Some(choice) = request.get("instrument") {
                let track = choice["track"].as_u64().ok_or("track")? as usize;
                let instrument = Choice::from_id(choice["id"].as_str().unwrap_or_default())
                    .ok_or("Unknown instrument")?;
                host.set_track_instrument(track, instrument.clone())?;
                if track == 0 {
                    host.select_instrument(instrument)?;
                }
                step(&mut renderer, &mut host, 4)?;
                return Ok(json!({"ok": true}));
            }
            if request.get("library").is_some() {
                return Ok(json!({"library": suite_listing()}));
            }
            step(&mut renderer, &mut host, 2)?;
            Ok(json!({"state": sound::state(&host.sound_snapshot())}))
        })();
        let mut reply = answer.unwrap_or_else(|error| json!({"error": error}));
        reply["id"] = id;
        writeln!(out, "{reply}").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
    host.stop("bridge closed")?;
    Ok(())
}
