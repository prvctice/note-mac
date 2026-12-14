//! Engineering native PCM driver; no device, app activation or saved format.
use note_dsp::compressor::{Compressor, Parameters};
use std::{env, fs};
fn params(words: &[&str]) -> Result<Parameters, Box<dyn std::error::Error>> {
    if words.len() != 5 {
        return Err("Expected threshold knee ratio attack release".into());
    }
    Ok(Parameters {
        threshold: words[0].parse()?,
        knee: words[1].parse()?,
        ratio: words[2].parse()?,
        attack: words[3].parse()?,
        release: words[4].parse()?,
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 9 {
        return Err(
            "rate threshold knee ratio attack release input.f32 output.f32 changes.txt".into(),
        );
    }
    let words: Vec<_> = args[1..6].iter().map(String::as_str).collect();
    let mut c = Compressor::new(args[0].parse()?, params(&words)?)?;
    let mut changes = Vec::new();
    for line in fs::read_to_string(&args[8])?.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        if words.len() != 6 {
            return Err("Invalid parameter change row".into());
        }
        changes.push((words[0].parse::<usize>()?, params(&words[1..])?));
    }
    if changes.windows(2).any(|w| w[0].0 >= w[1].0) {
        return Err("Unordered parameter changes".into());
    }
    let input = fs::read(&args[6])?;
    if input.len() % 8 != 0 {
        return Err("Partial stereo frame".into());
    }
    let mut output = Vec::with_capacity(input.len());
    let mut change = 0;
    for (frame, bytes) in input.as_chunks::<8>().0.iter().enumerate() {
        if changes.get(change).is_some_and(|c| c.0 == frame) {
            c.set_parameters(changes[change].1)?;
            change += 1;
        }
        let pair = [
            f32::from_le_bytes(bytes[..4].try_into()?),
            f32::from_le_bytes(bytes[4..].try_into()?),
        ];
        if !pair.iter().all(|v| v.is_finite()) {
            return Err("Nonfinite input".into());
        }
        for sample in c.process(pair) {
            output.extend_from_slice(&sample.to_le_bytes());
        }
    }
    fs::write(&args[7], output)?;
    println!(
        "latency={} reduction={} frames={}",
        c.latency_frames(),
        c.reduction(),
        c.frame()
    );
    Ok(())
}
