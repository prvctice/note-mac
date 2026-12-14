//! Offline native renderer for comparison traces. This is a test/engineering
//! host for the shared DSP, not a new user-facing session or project format.
use note_dsp::{instrument::Instrument, Command, GlassEngine, GlassParams, VoiceId};
use std::{
    env,
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::Path,
};

#[derive(Clone, Copy)]
enum TraceCommand {
    Voice(Command),
    PianoReady(VoiceId),
}
struct Event {
    frame: u64,
    command: TraceCommand,
}
impl Event {
    fn voice_command(&self) -> Option<Command> {
        match self.command {
            TraceCommand::Voice(command) => Some(command),
            _ => None,
        }
    }
}
fn push_event(
    events: &mut Vec<Event>,
    frame: u64,
    command: TraceCommand,
    line: usize,
) -> Result<(), String> {
    if events.last().is_some_and(|event| event.frame > frame) {
        return Err(format!("line {line}: events must be in clock order"));
    }
    events.push(Event { frame, command });
    Ok(())
}
struct Trace {
    rate: u32,
    frames: u64,
    events: Vec<Event>,
}
fn value<T: std::str::FromStr>(fields: &[&str], i: usize, line: usize) -> Result<T, String> {
    fields
        .get(i)
        .ok_or_else(|| format!("line {line}: missing field {i}"))?
        .parse()
        .map_err(|_| format!("line {line}: invalid field {i}"))
}
fn trace(source: &str) -> Result<Trace, String> {
    let mut rate = None;
    let mut frames = None;
    let mut events = Vec::new();
    for (line, text) in source.lines().enumerate() {
        let line = line + 1;
        let fields = text
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>();
        if fields.is_empty() {
            continue;
        }
        if fields[0] == "note-glass-dsp-v1" {
            if rate.is_some() || fields.len() != 3 {
                return Err(format!("line {line}: invalid/duplicate trace header"));
            }
            rate = Some(value(&fields, 1, line)?);
            frames = Some(value(&fields, 2, line)?);
            continue;
        }
        if rate.is_none() {
            return Err(format!("line {line}: trace header required"));
        }
        let frame = value(&fields, 0, line)?;
        let id = VoiceId(value(&fields, 2, line)?);
        if fields.get(1) == Some(&"ready") {
            if fields.len() != 3 {
                return Err(format!("line {line}: unexpected ready fields"));
            }
            push_event(&mut events, frame, TraceCommand::PianoReady(id), line)?;
            continue;
        }
        let (length, command) = match fields.get(1).copied() {
            Some(
                kind @ ("on" | "on:glass" | "on:wurlitzer" | "on:vibraphone" | "on:waves"
                | "on:ice" | "on:rhodes" | "on:organ" | "on:piano" | "on:lofi"
                | "pending:piano" | "pending:lofi"),
            ) => {
                let params = GlassParams {
                    midi: value(&fields, 3, line)?,
                    velocity: value(&fields, 4, line)?,
                    start_time: value(&fields, 5, line)?,
                    release: value(&fields, 6, line)?,
                    brightness: value(&fields, 7, line)?,
                    volume: value(&fields, 8, line)?,
                    attack: if fields.len() >= 10 {
                        value(&fields, 9, line)?
                    } else {
                        0.016
                    },
                };
                (
                    if kind == "on:organ" {
                        13
                    } else if fields.len() == 10 {
                        10
                    } else {
                        9
                    },
                    if kind == "on:organ" {
                        let percussion: u32 = value(&fields, 11, line)?;
                        if percussion > 1 {
                            return Err(format!("line {line}: invalid percussion"));
                        }
                        Command::StartOrgan {
                            id,
                            params,
                            options: note_dsp::organ::Options {
                                registration: note_dsp::organ::Registration::from_code(value(
                                    &fields, 10, line,
                                )?)
                                .ok_or_else(|| format!("line {line}: invalid registration"))?,
                                percussion: percussion == 1,
                            },
                            destination: {
                                let index: u32 = value(&fields, 12, line)?;
                                (index != u32::MAX).then_some(index as usize)
                            },
                        }
                    } else if let Some(name) = kind.strip_prefix("pending:") {
                        Command::StartPendingPiano {
                            id,
                            params,
                            instrument: Instrument::from_id(name).unwrap(),
                        }
                    } else if kind == "on" {
                        Command::Start { id, params }
                    } else {
                        Command::StartInstrument {
                            id,
                            params,
                            instrument: Instrument::from_id(&kind[3..])
                                .expect("checked instrument"),
                        }
                    },
                )
            }
            Some("release") => (
                4,
                Command::Release {
                    id,
                    at: if fields.get(3) == Some(&"now") {
                        None
                    } else {
                        Some(value(&fields, 3, line)?)
                    },
                },
            ),
            Some("rotary") => (
                4,
                Command::OrganSpeed {
                    speed: note_dsp::organ_cabinet::Speed::from_code(value(&fields, 3, line)?)
                        .ok_or_else(|| format!("line {line}: invalid rotary speed"))?,
                },
            ),
            Some("chorus") => (
                4,
                Command::OrganChorus {
                    chorus: note_dsp::organ_cabinet::Chorus::from_code(value(&fields, 3, line)?)
                        .ok_or_else(|| format!("line {line}: invalid chorus"))?,
                },
            ),
            Some("stop") => (3, Command::Stop { id }),
            Some("clean") => (3, Command::Clean { id }),
            Some("bend") => (
                4,
                Command::PitchBend {
                    id,
                    semitones: value(&fields, 3, line)?,
                },
            ),
            Some("volume") => (
                4,
                Command::Volume {
                    id,
                    value: value(&fields, 3, line)?,
                },
            ),
            _ => return Err(format!("line {line}: unknown command")),
        };
        if fields.len() != length {
            return Err(format!("line {line}: unexpected fields"));
        }
        push_event(&mut events, frame, TraceCommand::Voice(command), line)?;
    }
    let rate = rate.ok_or("trace header required")?;
    let frames = frames.ok_or("frame count required")?;
    if rate == 0 || rate > u32::MAX / 8 || frames == 0 || frames > (u32::MAX as u64 - 50) / 8 {
        return Err("unsupported WAV dimensions".into());
    }
    if events.last().is_some_and(|e| e.frame >= frames) {
        return Err("event is beyond rendered frames".into());
    }
    Ok(Trace {
        rate,
        frames,
        events,
    })
}
fn wav_header(out: &mut impl Write, rate: u32, frames: u32) -> io::Result<()> {
    let data = frames * 8;
    out.write_all(b"RIFF")?;
    out.write_all(&(data + 50).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&18u32.to_le_bytes())?;
    out.write_all(&3u16.to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?;
    out.write_all(&8u16.to_le_bytes())?;
    out.write_all(&32u16.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(b"fact")?;
    out.write_all(&4u32.to_le_bytes())?;
    out.write_all(&frames.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data.to_le_bytes())
}
fn render(
    trace: Trace,
    path: &Path,
    samples: Vec<(note_dsp::piano::Key, note_dsp::sample::Pcm)>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = GlassEngine::<64>::new(trace.rate as f64)?;
    for (key, pcm) in samples {
        engine.prepare_piano_sample(key, pcm)?;
    }
    let destinations = trace
        .events
        .iter()
        .filter_map(Event::voice_command)
        .filter_map(|command| match command {
            Command::StartOrgan { destination, .. } => destination,
            _ => None,
        })
        .max()
        .map(|i| i + 1);
    if let Some(count) = destinations {
        engine.prepare_organ_destinations(count)?;
    }
    if trace
        .events
        .iter()
        .filter_map(Event::voice_command)
        .any(|command| {
            matches!(
                command,
                Command::StartOrgan { .. }
                    | Command::StartInstrument {
                        instrument: Instrument::Organ,
                        ..
                    }
            )
        })
    {
        engine.prepare_organ()?;
    }
    if trace
        .events
        .iter()
        .filter_map(Event::voice_command)
        .any(|command| {
            matches!(
                command,
                Command::StartInstrument {
                    instrument: Instrument::Rhodes,
                    ..
                }
            )
        })
    {
        let mut seed = 127u32;
        let noise = (0..(trace.rate as f64 * 0.06).floor() as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as f64 / 4294967296.0
            })
            .collect::<Vec<_>>();
        engine.prepare_rhodes(&noise)?;
    }
    if trace
        .events
        .iter()
        .filter_map(Event::voice_command)
        .any(|command| {
            matches!(
                command,
                Command::StartInstrument {
                    instrument: Instrument::Waves | Instrument::Ice,
                    ..
                }
            )
        })
    {
        engine.prepare_waveforms()?;
    }
    if trace
        .events
        .iter()
        .filter_map(Event::voice_command)
        .any(|command| {
            matches!(
                command,
                Command::StartInstrument {
                    instrument: Instrument::Ice,
                    ..
                }
            )
        })
    {
        engine.prepare_ice()?;
    }
    let mut out = BufWriter::new(File::create(path)?);
    wav_header(&mut out, trace.rate, trace.frames as u32)?;
    let mut left = [0.0; 1024];
    let mut right = [0.0; 1024];
    let mut bytes = [0u8; 8192];
    let mut cursor = 0;
    while engine.frame() < trace.frames {
        while cursor < trace.events.len() && trace.events[cursor].frame == engine.frame() {
            match trace.events[cursor].command {
                TraceCommand::Voice(command) => engine.command(command)?,
                TraceCommand::PianoReady(id) => {
                    engine.attach_cached_piano_sources(id)?;
                }
            }
            cursor += 1;
        }
        let until = trace.events.get(cursor).map_or(trace.frames, |e| e.frame);
        let count = (until - engine.frame()).min(1024) as usize;
        engine.process(&mut left[..count], &mut right[..count])?;
        for i in 0..count {
            bytes[i * 8..i * 8 + 4].copy_from_slice(&left[i].to_le_bytes());
            bytes[i * 8 + 4..i * 8 + 8].copy_from_slice(&right[i].to_le_bytes());
        }
        out.write_all(&bytes[..count * 8])?;
    }
    out.flush()?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() < 3 || !(args.len() - 3).is_multiple_of(6) {
        return Err("usage: note-glass-render <trace.txt|-> <output.wav> [--sample root layer rate channels input.f32]...".into());
    }
    let mut samples = Vec::new();
    for group in args[3..].as_chunks::<6>().0 {
        if group[0] != "--sample" {
            return Err("Unknown sample proof option".into());
        }
        let key = note_dsp::piano::Key {
            root: group[1].parse()?,
            layer: group[2].parse()?,
        };
        let rate: f64 = group[3].parse()?;
        let channels: usize = group[4].parse()?;
        if !(1..=2).contains(&channels) {
            return Err("Invalid sample channels".into());
        }
        let bytes = std::fs::read(&group[5])?;
        if !bytes.len().is_multiple_of(4 * channels) {
            return Err("Invalid sample PCM geometry".into());
        }
        let floats = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        let left = floats
            .iter()
            .step_by(channels)
            .copied()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let right = (channels == 2).then(|| {
            floats
                .iter()
                .skip(1)
                .step_by(2)
                .copied()
                .collect::<Vec<_>>()
                .into_boxed_slice()
        });
        samples.push((key, note_dsp::sample::Pcm::new(rate, left, right)?));
    }
    let mut source = String::new();
    if args[1] == "-" {
        io::stdin().read_to_string(&mut source)?;
    } else {
        File::open(&args[1])?.read_to_string(&mut source)?;
    }
    let parsed =
        trace(&source).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    render(parsed, Path::new(&args[2]), samples)
}
