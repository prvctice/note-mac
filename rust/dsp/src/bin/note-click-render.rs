//! Isolated native click renderer for OfflineAudioContext / WASM comparisons.
use note_dsp::click::{ClickEngine, ClickId, ClickParams};
use std::{
    collections::BTreeSet,
    env,
    fs::File,
    io::{self, BufWriter, Read, Write},
};

#[derive(Clone, Copy)]
enum Command {
    Start(ClickId, ClickParams),
    Prepared(ClickId, ClickParams, u64, u32),
    Cancel(ClickId),
    CancelAll,
}
struct Event {
    frame: u64,
    command: Command,
}
fn value<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing trace field")?
        .parse()
        .map_err(|_| "invalid trace field".into())
}
fn render(input: &str, output: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut lines = input.lines().filter(|line| !line.trim().is_empty());
    let header: Vec<_> = lines
        .next()
        .ok_or("missing header")?
        .split_whitespace()
        .collect();
    if header.len() != 3 || header[0] != "note-click-dsp-v1" {
        return Err("invalid trace header".into());
    }
    let rate: u32 = value(&header, 1)?;
    let frames: u32 = value(&header, 2)?;
    if rate == 0 || rate > u32::MAX / 8 || frames == 0 || frames > (u32::MAX - 48) / 8 {
        return Err("invalid WAV dimensions".into());
    }
    let mut events = Vec::new();
    for line in lines {
        let fields: Vec<_> = line.split_whitespace().collect();
        let frame = value(&fields, 0)?;
        if frame >= frames as u64
            || events
                .last()
                .is_some_and(|event: &Event| event.frame > frame)
        {
            return Err("events must be ordered within the render".into());
        }
        let command = match fields.get(1).copied() {
            Some("start") if fields.len() == 5 => {
                let accent: u32 = value(&fields, 4)?;
                if accent > 1 {
                    return Err("accent must be 0 or 1".into());
                }
                Command::Start(
                    ClickId(value(&fields, 2)?),
                    ClickParams {
                        at: value(&fields, 3)?,
                        accent: accent != 0,
                    },
                )
            }
            Some("prepared") if fields.len() == 7 => {
                let accent: u32 = value(&fields, 4)?;
                let expected: u32 = value(&fields, 6)?;
                if accent > 1 || ![0, 8, 9].contains(&expected) {
                    return Err("invalid prepared accent or expected status".into());
                }
                Command::Prepared(
                    ClickId(value(&fields, 2)?),
                    ClickParams {
                        at: value(&fields, 3)?,
                        accent: accent != 0,
                    },
                    value(&fields, 5)?,
                    expected,
                )
            }
            Some("cancel") if fields.len() == 3 => Command::Cancel(ClickId(value(&fields, 2)?)),
            Some("cancel-all") if fields.len() == 2 => Command::CancelAll,
            _ => return Err("invalid trace command".into()),
        };
        events.push(Event { frame, command });
    }
    let mut engine = ClickEngine::<64>::new(rate as f64)?;
    let mut out = BufWriter::new(File::create(output)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(48 + frames * 8).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&3u16.to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?;
    out.write_all(&8u16.to_le_bytes())?;
    out.write_all(&32u16.to_le_bytes())?;
    out.write_all(b"fact")?;
    out.write_all(&4u32.to_le_bytes())?;
    out.write_all(&frames.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&(frames * 8).to_le_bytes())?;
    let mut left = [0.0f32; 1024];
    let mut right = left;
    let mut cursor = 0;
    let mut completed = BTreeSet::new();
    let mut ended = 0;
    let mut rejected = 0;
    while engine.frame() < frames as u64 {
        while cursor < events.len() && events[cursor].frame == engine.frame() {
            match events[cursor].command {
                Command::Start(id, params) => {
                    engine.start(id, params)?;
                    completed.remove(&id.0);
                }
                Command::Prepared(id, params, call_frame, expected) => {
                    let result = engine.start_prepared(id, params, call_frame);
                    let code = match result {
                        Ok(()) => 0,
                        Err(note_dsp::click::Error::MissedRenderDeadline) => 8,
                        Err(note_dsp::click::Error::FutureCallFrame) => 9,
                        Err(error) => return Err(error.into()),
                    };
                    if code != expected {
                        return Err("prepared result differs from expected status".into());
                    }
                    if code == 0 {
                        completed.remove(&id.0);
                    } else {
                        rejected += 1;
                    }
                }
                Command::Cancel(id) => {
                    if !completed.contains(&id.0) {
                        engine.cancel(id)?;
                    }
                }
                Command::CancelAll => engine.cancel_all(),
            }
            cursor += 1;
        }
        while let Some(completion) = engine.pop_ended() {
            completed.insert(completion.id.0);
            ended += 1;
        }
        let until = events
            .get(cursor)
            .map_or(frames as u64, |event| event.frame);
        let count = (until - engine.frame()).min(1024) as usize;
        engine.process(&mut left[..count], &mut right[..count])?;
        for i in 0..count {
            out.write_all(&left[i].to_le_bytes())?;
            out.write_all(&right[i].to_le_bytes())?;
        }
        while let Some(completion) = engine.pop_ended() {
            completed.insert(completion.id.0);
            ended += 1;
        }
    }
    out.flush()?;
    println!(
        "{{\"frames\":{},\"active\":{},\"retained\":{},\"ended\":{},\"rejected\":{}}}",
        engine.frame(),
        engine.active(),
        engine.retained(),
        ended,
        rejected
    );
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 3 {
        return Err("usage: note-click-render <trace.txt|-> <output.wav>".into());
    }
    let mut input = String::new();
    if args[1] == "-" {
        io::stdin().read_to_string(&mut input)?;
    } else {
        File::open(&args[1])?.read_to_string(&mut input)?;
    }
    render(&input, &args[2])
}
