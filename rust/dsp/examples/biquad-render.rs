//! Engineering PCM comparison driver. No device, app host or saved format.
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use std::{env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 7 && args.len() != 9 {
        return Err(
            "kind rate frequency Q gain input.f32 output.f32 [end-frequency duration]".into(),
        );
    }
    let kind = Kind::from_code(args[0].parse()?).ok_or("unknown filter kind")?;
    let rate: f64 = args[1].parse()?;
    let frequency: f64 = args[2].parse()?;
    let q: f64 = args[3].parse()?;
    let gain: f64 = args[4].parse()?;
    let mut filter = Biquad::new(Coefficients::new(kind, rate, frequency, q, gain)?);
    let sweep = if args.len() == 9 {
        let end: f64 = args[7].parse()?;
        let duration: f64 = args[8].parse()?;
        if !end.is_finite()
            || end <= 0.0
            || !duration.is_finite()
            || duration <= 0.0
            || frequency <= 0.0
        {
            return Err("invalid sweep".into());
        }
        Some((frequency as f32 as f64, end as f32 as f64, duration))
    } else {
        None
    };
    let input = fs::read(&args[5])?;
    if input.len() % 4 != 0 {
        return Err("partial float input".into());
    }
    let mut output = Vec::with_capacity(input.len());
    for (frame, bytes) in input.as_chunks::<4>().0.iter().enumerate() {
        if let Some((start, end, duration)) = sweep {
            let t = frame as f64 / rate;
            let frequency = if t >= duration {
                end
            } else {
                start * (end / start).powf(t / duration)
            };
            filter.retune(Coefficients::new(kind, rate, frequency, q, gain)?);
        }
        let sample = f32::from_le_bytes(*bytes);
        if !sample.is_finite() {
            return Err("nonfinite input".into());
        }
        output.extend_from_slice(&filter.process(sample).to_le_bytes());
    }
    fs::write(&args[6], output)?;
    Ok(())
}
