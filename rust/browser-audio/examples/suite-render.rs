//! The native side of the suite engine's tests (feature `desktop`): plays a
//! script through `note_browser_audio::suite` natively, as the WebAssembly
//! build plays it in Node and in the AudioWorklet. Nothing is played.
//!
//! `suite-render <script.json> [<output.f32>]`: the script is
//! `{"rate", "seed", "instrument", "frames", "events": [{"kind": "on", "at",
//! "note", "key", "velocity"} | {"kind": "off", "at", "note"} | {"kind":
//! "pedal", "at", "down"}], "quantum"?}` (frames per step, default the
//! renderer's block; the AudioWorklet's is 128), frames counted from the first frame after the
//! instrument binds. Prints one JSON line: the output's FNV-1a hash, frames,
//! and the wall time of preparation (install and bind) and of the render.
//! Writes the device output (interleaved stereo f32 little endian) when a
//! file is given.
use note_browser_audio::suite::{prepare, Event, SuiteEngine};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let script: serde_json::Value = serde_json::from_slice(&std::fs::read(&args[0])?)?;
    let rate = script["rate"].as_u64().ok_or("rate")? as u32;
    let seed = script["seed"].as_u64().ok_or("seed")?;
    let instrument = script["instrument"].as_u64().ok_or("instrument")? as usize;
    let frames = script["frames"].as_u64().ok_or("frames")?;
    // Frames per step (default the renderer's block); an AudioWorklet's is 128.
    let block = script["quantum"]
        .as_u64()
        .map_or(note_audio_render::BLOCK, |q| q as usize);
    let events: Vec<Event> = script["events"]
        .as_array()
        .ok_or("events")?
        .iter()
        .map(|e| {
            let at = e["at"].as_u64().unwrap();
            let note = e["note"].as_u64().unwrap_or(0) as usize;
            match e["kind"].as_str().unwrap() {
                "on" => Event::On {
                    at,
                    note,
                    key: e["key"].as_f64().unwrap(),
                    velocity: e["velocity"].as_f64().unwrap(),
                },
                "off" => Event::Off { at, note },
                "control" => Event::Control {
                    at,
                    control: e["control"].as_u64().unwrap() as usize,
                    value: e["value"].as_f64().unwrap(),
                },
                "square" => Event::Square {
                    at,
                    x: e["x"].as_f64().unwrap(),
                    y: e["y"].as_f64().unwrap(),
                },
                "volume" => Event::Volume {
                    at,
                    value: e["value"].as_f64().unwrap(),
                },
                _ => Event::Pedal {
                    at,
                    down: e["down"].as_bool().unwrap(),
                },
            }
        })
        .collect();
    let started = Instant::now();
    let mut engine = SuiteEngine::new(rate, 0, seed)?;
    let origin = prepare(&mut engine, instrument)?;
    // Control moves the instrument does not declare are left out, as the
    // JavaScript side leaves them out (`suite-engine.js`).
    let declared = engine.declared_mask(instrument);
    let events: Vec<Event> = events
        .into_iter()
        .filter(|e| !matches!(e, Event::Control { control, .. } if declared & 1 << control == 0))
        .collect();
    let prepared = started.elapsed();
    engine.set_script(0, events.iter().map(|e| e.shifted(origin)).collect());
    let mut out = Vec::with_capacity(frames as usize * 2);
    let started = Instant::now();
    while (out.len() as u64) < frames * 2 {
        let code = engine.step(block);
        if code != 0 {
            return Err(format!("step failed ({code})").into());
        }
        out.extend_from_slice(&engine.output[..block * 2]);
    }
    let rendered = started.elapsed();
    out.truncate(frames as usize * 2);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for s in &out {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    if let Some(file) = args.get(1) {
        let bytes: Vec<u8> = out.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(file, bytes)?;
    }
    println!(
        "{{\"hash\":\"{hash:016x}\",\"frames\":{frames},\"prepareMs\":{:.3},\"renderMs\":{:.3}}}",
        prepared.as_secs_f64() * 1000.0,
        rendered.as_secs_f64() * 1000.0
    );
    Ok(())
}
