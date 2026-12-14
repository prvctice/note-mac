//! The stock Piano's room at rest, as an impulse response (docs/piano/LIVE.md,
//! pass 9): the `reverb` block with the suite definition's environment at
//! pad (0.5, 0.5) (size 0.38, decay 1.5 s, predelay 13 ms, early 0.65,
//! diffusion 0.8, damping 0.55 at 4 kHz, modulation 0.3, low cut 250 Hz, high
//! cut 8.75 kHz, width 0.85), fed one unit sample in both channels. Writes
//! raw stereo f32 frames: `<out-wet.f32>` at mix 1 (the room's sound alone)
//! and `<out-mix.f32>` at the rest's mix 0.28 (dry and room as the app
//! hears them). No device. usage: room-ir <out-wet.f32> <out-mix.f32> [seconds]
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Keys, Kind};
use std::{env, fs};
fn render(mix: f64, seconds: f64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let rate = 48_000.0;
    let mut block = BlockSpec::new(Kind::Reverb, Field::Environment);
    for (name, value) in [
        ("size", 0.38),
        ("decay", 1.5),
        ("predelay", 0.0125),
        ("early", 0.65),
        ("diffusion", 0.8),
        ("damping", 0.55),
        ("damping_hz", 4000.0),
        ("modulation", 0.3),
        ("low_cut", 250.0),
        ("high_cut", 8750.0),
        ("mix", mix),
        ("width", 0.85),
    ] {
        block = block.with(name, None, value).map_err(|e| format!("{name}: {e}"))?;
    }
    let spec = ChainSpec { blocks: vec![block], seed: 7 };
    let mut chain = Chain::prepare(&spec, rate)?;
    // let the parameters settle before the impulse
    for _ in 0..(rate as usize) {
        chain.process([0.0, 0.0], &Keys::NONE);
    }
    let n = (seconds * rate) as usize;
    let mut out = Vec::with_capacity(n * 8);
    for i in 0..n {
        let x = if i == 0 { 1.0 } else { 0.0 };
        let y = chain.process([x, x], &Keys::NONE);
        out.extend_from_slice(&y[0].to_le_bytes());
        out.extend_from_slice(&y[1].to_le_bytes());
    }
    Ok(out)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        return Err("usage: room-ir <out-wet.f32> <out-mix.f32> [seconds]".into());
    }
    let seconds = args.get(2).map_or(Ok(4.0), |s| s.parse())?;
    fs::write(&args[0], render(1.0, seconds)?)?;
    fs::write(&args[1], render(0.28, seconds)?)?;
    Ok(())
}
