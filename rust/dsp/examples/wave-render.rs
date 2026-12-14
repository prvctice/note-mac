//! Offline primitive comparison driver; not an application audio host.
use note_dsp::waveform::{Oscillator, WaveTable, Waveform};
use std::{env, fs::File, io::Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 8 {
        return Err("shape rate frequency detune start frames output metadata".into());
    }
    let shape = match args[0].as_str() {
        "sine" => Waveform::Sine,
        "square" => Waveform::Square,
        "sawtooth" => Waveform::Sawtooth,
        "triangle" => Waveform::Triangle,
        _ => return Err("unknown shape".into()),
    };
    let rate: f64 = args[1].parse()?;
    let hz: f32 = args[2].parse()?;
    let detune: f32 = args[3].parse()?;
    let start: f64 = args[4].parse()?;
    let frames: usize = args[5].parse()?;
    if !hz.is_finite() || !detune.is_finite() || !start.is_finite() || start < 0.0 {
        return Err("invalid source parameters".into());
    }
    let table = WaveTable::new(shape, rate)?;
    let hz = (hz * (detune / 1200.0).exp2()).clamp(-rate as f32 / 2.0, rate as f32 / 2.0);
    let first = ((start * rate * 1024.0).round() / 1024.0).ceil() as usize;
    let offset = start * rate - first as f64;
    let onset = first + usize::from(offset > 0.0);
    // SetValue events at frame zero make the first parameter quantum audio-rate.
    // Like the production source, that initialization starts at phase zero even
    // for a fractional onset; later k-rate starts retain their fractional phase.
    let phase = if onset < 128 {
        0.0
    } else {
        let fraction = if offset > 0.0 { 1.0 - offset } else { -offset };
        fraction * hz as f64 * table.rate_scale() as f64
    };
    let mut pcm = vec![0.0; frames];
    let mut oscillator = Oscillator::new(phase);
    for (frame, sample) in pcm.iter_mut().enumerate().skip(onset) {
        // The oracle assigns frequency/detune at context frame zero. Those
        // SetValue events keep its first parameter quantum at audio rate.
        *sample = oscillator.next(&table, frame as u64, hz, frame < 128);
    }
    let mut file = File::create(&args[6])?;
    for sample in pcm {
        file.write_all(&sample.to_le_bytes())?;
    }
    std::fs::write(
        &args[7],
        format!(
            "{{\"size\":{},\"storageBytes\":{},\"frames\":{},\"onset\":{}}}\n",
            table.size(),
            table.storage_bytes(),
            frames,
            onset
        ),
    )?;
    Ok(())
}
