//! Engineering file driver. JSON/I/O belong outside the shared audio processor.
use note_dsp::{
    biquad::Kind,
    convolver::{Convolver, Impulse, Prepared},
    instrument::Instrument,
    mixer::{Configuration, Mixer, Monitor},
    strip::{Band, Field, Parameters},
};
use serde_json::Value;
use std::{env, fs};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| "Expected finite number".into())
}
fn index(v: &Value) -> Result<usize> {
    Ok(usize::try_from(v.as_u64().ok_or("Expected integer")?)?)
}
fn parameters(v: &Value) -> Result<Parameters> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 5)
        .ok_or("Expected five strip controls")?;
    Ok(Parameters {
        gain: number(&a[0])?,
        pan: number(&a[1])?,
        eq: [number(&a[2])?, number(&a[3])?, number(&a[4])?],
        cut: 0.0,
    })
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 3 {
        return Err("config.json input.f32 output.f32".into());
    }
    let config: Value = serde_json::from_slice(&fs::read(&args[0])?)?;
    let rate = number(&config["rate"])?;
    let b = config["bands"]
        .as_array()
        .filter(|b| b.len() == 4)
        .ok_or("Expected lowHz midHz midQ highHz")?;
    let bands = [
        Band {
            kind: Kind::Lowshelf,
            frequency: number(&b[0])?,
            q: 1.0,
        },
        Band {
            kind: Kind::Peaking,
            frequency: number(&b[1])?,
            q: number(&b[2])?,
        },
        Band {
            kind: Kind::Highshelf,
            frequency: number(&b[3])?,
            q: 1.0,
        },
    ];
    let tracks = config["parameters"]
        .as_array()
        .ok_or("Missing track parameters")?
        .iter()
        .map(parameters)
        .collect::<Result<Vec<_>>>()?;
    let room = Convolver::new(Prepared::new(Impulse::room(rate, true)?)?)?;
    let mut graph = Mixer::new(
        Configuration {
            rate,
            frame: 0,
            bands,
            tracks: &tracks,
            master: parameters(&config["master"])?,
            reverb: number(&config["reverb"])?,
            monitor: Monitor {
                volume: number(&config["volume"])?,
                muted: config["muted"].as_bool().ok_or("Expected mute flag")?,
            },
        },
        room,
    )?;
    let slots = config["slots"]
        .as_array()
        .ok_or("Missing slots")?
        .iter()
        .map(|s| {
            Ok((
                index(&s["destination"])?,
                Instrument::from_code(index(&s["instrument"])? as u32)
                    .ok_or("Unknown instrument")?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let actions = config["actions"].as_array().ok_or("Missing actions")?;
    let mut previous = 0;
    for action in actions {
        let frame = index(&action["frame"])?;
        if frame < previous {
            return Err("Unordered actions".into());
        }
        previous = frame;
    }
    let input = fs::read(&args[1])?;
    let stride = slots.len() * 2 + 4;
    if !input.len().is_multiple_of(stride * 4) {
        return Err("Partial input frame".into());
    }
    let frames = input.len() / (stride * 4);
    let mut output = Vec::with_capacity(frames * 24);
    let mut active = vec![false; slots.len()];
    let mut action = 0;
    for (frame, bytes) in input.chunks_exact(stride * 4).enumerate() {
        while actions
            .get(action)
            .is_some_and(|a| a["frame"].as_u64() == Some(frame as u64))
        {
            let a = &actions[action];
            match a["kind"].as_str().ok_or("Missing action kind")? {
                "activate" => {
                    let slot = index(&a["slot"])?;
                    let (destination, instrument) = *slots.get(slot).ok_or("Unknown slot")?;
                    graph.activate(destination, instrument)?;
                    active[slot] = true;
                }
                "strip" => graph.set_strip(
                    index(&a["strip"])?,
                    Field::from_code(index(&a["field"])? as u32).ok_or("Unknown strip field")?,
                    number(&a["value"])?,
                    number(&a["tau"])?,
                )?,
                "reverb" => graph.set_reverb(number(&a["value"])?)?,
                "volume" => graph.set_volume(number(&a["value"])?)?,
                "mute" => graph.set_muted(a["value"].as_bool().ok_or("Expected mute flag")?),
                _ => return Err("Unknown graph action".into()),
            }
            action += 1;
        }
        let sample = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        for (i, (destination, instrument)) in slots.iter().copied().enumerate() {
            let pair = [sample(i * 2), sample(i * 2 + 1)];
            if active[i] {
                graph.add(destination, instrument, pair)?;
            } else if pair.iter().any(|s| *s != 0.0) {
                return Err("Input precedes slot activation".into());
            }
        }
        let start = slots.len() * 2;
        let taps = graph.process(
            [sample(start), sample(start + 1)],
            [sample(start + 2), sample(start + 3)],
        )?;
        for sample in taps
            .pre_master
            .into_iter()
            .chain(taps.monitor)
            .chain(taps.master_strip)
        {
            output.extend_from_slice(&sample.to_le_bytes());
        }
    }
    if action != actions.len() {
        return Err("Actions outside rendered input".into());
    }
    fs::write(&args[2], output)?;
    println!("frames={} outputs=6", graph.frame());
    Ok(())
}
