//! Offline meter comparison. No device, clocks or platform analyser involved.
use note_dsp::meter::Meter;
use serde_json::{json, Value};
use std::{env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 {
        return Err("meter-render <config.json> <stereo.f32> <readings.json>".into());
    }
    let config: Value = serde_json::from_slice(&fs::read(&args[0])?)?;
    let enable = config["enable"].as_u64().ok_or("missing enable frame")? as usize;
    let snapshots = config["snapshots"]
        .as_array()
        .ok_or("missing snapshots")?
        .iter()
        .map(|v| v.as_u64().map(|x| x as usize).ok_or("invalid snapshot"))
        .collect::<Result<Vec<_>, _>>()?;
    let input = fs::read(&args[1])?;
    if !input.len().is_multiple_of(8)
        || snapshots.windows(2).any(|p| p[0] >= p[1])
        || snapshots.last().is_none_or(|f| *f > input.len() / 8)
    {
        return Err("invalid meter input/snapshot geometry".into());
    }
    let samples = input
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect::<Vec<_>>();
    if !samples.iter().all(|v| v.is_finite()) {
        return Err("nonfinite meter input".into());
    }
    let mut meter = Meter::default();
    let mut rows = Vec::new();
    let mut read = 0;
    for frame in 0..=samples.len() / 2 {
        if frame == enable {
            meter.enable();
        }
        if snapshots.get(read) == Some(&frame) {
            let r = meter.read();
            rows.push(json!({"frame":frame,"peak":r.peak,"rms":r.rms,"bits":[format!("{:016x}",r.peak.to_bits()),format!("{:016x}",r.rms.to_bits())]}));
            read += 1;
        }
        if frame < samples.len() / 2 {
            meter.process([samples[frame * 2], samples[frame * 2 + 1]]);
        }
    }
    fs::write(&args[2], serde_json::to_vec(&rows)?)?;
    Ok(())
}
