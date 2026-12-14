//! A `reverb` block's impulse response at any parameter values
//! (docs/piano/LIVE.md, 13. The room): one unit sample in both channels,
//! after a second for the parameters to settle. Writes raw stereo f32
//! frames: `<out-wet.f32>` at mix 1 (the room alone) and `<out-mix.f32>` at
//! the given `mix` (dry and room as the app hears them). No device.
//! usage: room-ir-params <out-wet.f32> <out-mix.f32> <seconds> name=value ...
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Keys, Kind};
use std::{env, fs};
fn render(values: &[(String, f64)], mix: f64, seconds: f64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let rate = 48_000.0;
    let mut block = BlockSpec::new(Kind::Reverb, Field::Environment);
    for (name, value) in values.iter().filter(|(n, _)| n != "mix") {
        block = block.with(name, None, *value).map_err(|e| format!("{name}: {e}"))?;
    }
    block = block.with("mix", None, mix).map_err(|e| format!("mix: {e}"))?;
    let spec = ChainSpec { blocks: vec![block], seed: 7 };
    let mut chain = Chain::prepare(&spec, rate)?;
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
    if args.len() < 3 {
        return Err("usage: room-ir-params <out-wet.f32> <out-mix.f32> <seconds> name=value ...".into());
    }
    let seconds: f64 = args[2].parse()?;
    let values: Vec<(String, f64)> = args[3..]
        .iter()
        .map(|a| {
            let (n, v) = a.split_once('=').expect("name=value");
            (n.to_owned(), v.parse().expect("a number"))
        })
        .collect();
    let mix = values.iter().find(|(n, _)| n == "mix").map_or(0.25, |(_, v)| *v);
    fs::write(&args[0], render(&values, 1.0, seconds)?)?;
    fs::write(&args[1], render(&values, mix, seconds)?)?;
    Ok(())
}
