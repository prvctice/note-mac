//! Engineering room/convolution PCM driver. No device or app activation.
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use std::{env, fs, time::Instant};
fn read(path: &str) -> Result<Vec<[f32; 2]>, Box<dyn std::error::Error>> {
    let bytes = fs::read(path)?;
    if bytes.len() % 8 != 0 {
        return Err("Partial stereo frame".into());
    }
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| {
            let pair = [
                f32::from_le_bytes(b[..4].try_into()?),
                f32::from_le_bytes(b[4..].try_into()?),
            ];
            if !pair.iter().all(|s| s.is_finite()) {
                return Err("Nonfinite PCM".into());
            }
            Ok(pair)
        })
        .collect()
}
fn write(path: &str, frames: &[[f32; 2]]) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::with_capacity(frames.len() * 8);
    for frame in frames {
        for sample in frame {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
    }
    fs::write(path, bytes)?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 8 {
        return Err("rate normalize room|custom channels input.f32 output.f32 impulse-input.f32|- impulse-output.f32".into());
    }
    let rate = args[0].parse()?;
    let normalize = match args[1].as_str() {
        "0" => false,
        "1" => true,
        _ => return Err("Invalid normalization".into()),
    };
    let channels: u32 = args[3].parse()?;
    if !(1..=2).contains(&channels) {
        return Err("Invalid channels".into());
    }
    let impulse = match args[2].as_str() {
        "room" => Impulse::room(rate, normalize)?,
        "custom" => {
            let ir = read(&args[6])?;
            Impulse::new(
                rate,
                ir.iter().map(|p| p[0]).collect(),
                (channels == 2).then(|| ir.iter().map(|p| p[1]).collect()),
                normalize,
            )?
        }
        _ => return Err("Invalid impulse mode".into()),
    };
    write(&args[7], impulse.samples())?;
    let length = impulse.len();
    let scale = impulse.scale();
    let prepared = Prepared::new(impulse)?;
    let tail = prepared.tail_frames();
    let mut c = Convolver::new(prepared)?;
    let input = read(&args[4])?;
    let mut output = Vec::with_capacity(input.len());
    let mut max_quantum = 0_u128;
    let start = Instant::now();
    for quantum in input.chunks(128) {
        let before = Instant::now();
        for pair in quantum {
            output.push(c.process(*pair));
        }
        max_quantum = max_quantum.max(before.elapsed().as_nanos());
    }
    let elapsed = start.elapsed().as_nanos();
    write(&args[5], &output)?;
    println!(
        "frames={} impulse={} scale={} tail={} renderNs={} maxQuantumNs={}",
        c.frame(),
        length,
        scale,
        tail,
        elapsed,
        max_quantum
    );
    Ok(())
}
