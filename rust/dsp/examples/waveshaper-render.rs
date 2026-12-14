//! Offline primitive driver; file I/O is outside the reusable sample processor.
use note_dsp::waveshaper::{Curve, Kernel2x, Shaper2x, Shaper4x};
use std::{
    env, fs,
    io::{BufWriter, Write},
};
fn floats(path: &str) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let bytes = fs::read(path)?;
    let (values, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() {
        return Err("partial float input".into());
    }
    Ok(values.iter().map(|v| f32::from_le_bytes(*v)).collect())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if !(5..=7).contains(&args.len()) {
        return Err(
            "mode curve-or-@tape-or-@rhodes-or-@guard input.f32 output.f32 curve-output.f32 [reset-frame|-] [channels=1]"
                .into(),
        );
    }
    let mode: u32 = args[0].parse()?;
    if mode > 2 {
        return Err("unsupported oversampling mode".into());
    }
    let curve = match args[1].as_str() {
        "@tape" => Curve::tape(),
        "@rhodes" => Curve::rhodes(),
        "@guard" => Curve::output_guard(),
        path => Curve::new(floats(path)?)?,
    };
    let mut curve_output = BufWriter::new(fs::File::create(&args[4])?);
    for sample in curve.values() {
        curve_output.write_all(&sample.to_le_bytes())?;
    }
    curve_output.flush()?;
    let reset: Option<usize> = args
        .get(5)
        .filter(|s| s.as_str() != "-")
        .map(|s| s.parse())
        .transpose()?;
    let channels: usize = args.get(6).map(|s| s.parse()).transpose()?.unwrap_or(1);
    if !(1..=2).contains(&channels) {
        return Err("Expected one or two channels".into());
    }
    let input = floats(&args[2])?;
    if !input.len().is_multiple_of(channels) {
        return Err("Partial input frame".into());
    }
    let mut output = BufWriter::new(fs::File::create(&args[3])?);
    let mut state = [Shaper2x::new(); 2];
    let mut state4 = [Shaper4x::new(); 2];
    let kernel = Kernel2x::new();
    for (frame, samples) in input.chunks_exact(channels).enumerate() {
        if Some(frame) == reset {
            state.iter_mut().for_each(Shaper2x::reset);
            state4.iter_mut().for_each(Shaper4x::reset);
        }
        for (ch, sample) in samples.iter().copied().enumerate() {
            if !sample.is_finite() {
                return Err("nonfinite sample".into());
            }
            let value = if mode == 0 {
                curve.process(sample)
            } else if mode == 1 {
                state[ch].process(sample, &curve, &kernel)
            } else {
                state4[ch].process(sample, &curve, &kernel)
            };
            output.write_all(&value.to_le_bytes())?;
        }
    }
    output.flush()?;
    Ok(())
}
