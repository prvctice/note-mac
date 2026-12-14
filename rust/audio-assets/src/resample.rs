//! Offline, zero-padded windowed-sinc preparation. The original browser decode
//! path uses 32 taps, 32 fractional phases, a Blackman window and a 0.9 cutoff.
//! See THIRD-PARTY.md for the Chromium algorithm reference and license.
use crate::{output_frames, Error};

const TAPS: usize = 32;
const PHASES: usize = 32;

pub fn channel(input: &[f32], ratio: f64) -> Result<Vec<f32>, Error> {
    let count = output_frames(input.len(), ratio)?;
    let cutoff = 0.9 / ratio.max(1.0);
    let kernels: [[f32; TAPS]; PHASES + 1] = std::array::from_fn(|phase| {
        let offset = phase as f32 / PHASES as f32;
        std::array::from_fn(|tap| {
            let angle = std::f32::consts::PI * (tap as f32 - TAPS as f32 / 2.0 - offset);
            let x = f64::from((tap as f32 - offset) / TAPS as f32);
            let window = (0.42 - 0.5 * (std::f64::consts::TAU * x).cos()
                + 0.08 * (2.0 * std::f64::consts::TAU * x).cos()) as f32;
            (f64::from(window)
                * if angle == 0.0 {
                    cutoff
                } else {
                    (cutoff * f64::from(angle)).sin() / f64::from(angle)
                }) as f32
        })
    });
    let mut output = Vec::with_capacity(count);
    // Keep the browser's bounded phase accumulation: the first input region
    // spans 48 frames and later regions 64. A global frame*ratio drifts at
    // fractional rates over long recordings.
    let mut phase = 0.0_f64;
    let mut origin = 0_i64;
    let mut region = 48.0;
    for _ in 0..count {
        while phase >= region {
            phase -= region;
            origin += region as i64;
            region = 64.0;
        }
        let whole = phase as i64;
        let position = (phase - whole as f64) * PHASES as f64;
        let lower = position as usize;
        let blend = position - lower as f64;
        let mut sum = [0.0_f32; 2];
        for (tap, (&first, &second)) in kernels[lower].iter().zip(&kernels[lower + 1]).enumerate() {
            let at = origin + whole + tap as i64 - (TAPS / 2) as i64;
            let value = if at >= 0 {
                input.get(at as usize).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            sum[0] += value * first;
            sum[1] += value * second;
        }
        output.push(((1.0 - blend) * f64::from(sum[0]) + blend * f64::from(sum[1])) as f32);
        phase += ratio;
    }
    Ok(output)
}
