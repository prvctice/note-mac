//! The offline windowed-sinc resampler: the app converts a library
//! instrument's recordings to the engine rate with it, and so does the plug-in.

/// Offline resampler: 32 zero crossings each side, Kaiser window.
const ZEROS: f64 = 32.0;
const KAISER_BETA: f64 = 9.0;
/// Cutoff relative to the lower Nyquist, leaving room for the transition band.
const ROLLOFF: f64 = 0.97;
/// Kernel phases per input sample; weights are linearly interpolated between them.
const PHASES: usize = 1024;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..200 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a8, a_tail) = a.as_chunks::<8>();
    let (b8, b_tail) = b.as_chunks::<8>();
    let mut acc = [0.0f32; 8];
    for (x, y) in a8.iter().zip(b8) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let tail: f32 = a_tail.iter().zip(b_tail).map(|(x, y)| x * y).sum();
    acc.iter().sum::<f32>() + tail
}

/// Ordinary thread only. `ratio` = output frames per input frame. Output has
/// `round(frames · ratio)` frames; output frame j samples input position j/ratio.
/// `ratio == 1.0` returns a bit-identical copy.
pub fn resample_offline(interleaved: &[f32], channels: usize, ratio: f64) -> Vec<f32> {
    if ratio == 1.0 {
        return interleaved.to_vec();
    }
    if channels == 0 || !ratio.is_finite() || ratio <= 0.0 {
        return Vec::new();
    }
    let frames = interleaved.len() / channels;
    let fc = ROLLOFF * ratio.min(1.0);
    let half = (ZEROS / fc).ceil() as usize;
    let taps = 2 * half;
    let i0_beta = bessel_i0(KAISER_BETA);
    // bank[p][m] = h(p/PHASES + half - 1 - m), each row normalized to unity DC gain.
    let mut bank = vec![0.0f32; (PHASES + 1) * taps];
    let mut row = vec![0.0f64; taps];
    for p in 0..=PHASES {
        let frac = p as f64 / PHASES as f64;
        for (m, w) in row.iter_mut().enumerate() {
            let t = frac + half as f64 - 1.0 - m as f64;
            let u = (t / half as f64).clamp(-1.0, 1.0);
            let window = bessel_i0(KAISER_BETA * (1.0 - u * u).sqrt()) / i0_beta;
            *w = fc * sinc(fc * t) * window;
        }
        let sum: f64 = row.iter().sum();
        for (dst, w) in bank[p * taps..(p + 1) * taps].iter_mut().zip(&row) {
            *dst = (w / sum) as f32;
        }
    }
    let planes: Vec<Vec<f32>> = (0..channels)
        .map(|c| {
            interleaved[..frames * channels]
                .iter()
                .skip(c)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect();
    let out_frames = (frames as f64 * ratio).round() as usize;
    let mut out = vec![0.0f32; out_frames * channels];
    let mut weights = vec![0.0f32; taps];
    for j in 0..out_frames {
        let x = j as f64 / ratio;
        let base = x.floor();
        let fp = (x - base) * PHASES as f64;
        let p = (fp as usize).min(PHASES - 1);
        let a = (fp - p as f64) as f32;
        let (b0, b1) = (
            &bank[p * taps..(p + 1) * taps],
            &bank[(p + 1) * taps..(p + 2) * taps],
        );
        for ((w, &lo), &hi) in weights.iter_mut().zip(b0).zip(b1) {
            *w = lo + a * (hi - lo);
        }
        let first = base as i64 - half as i64 + 1;
        let frame = &mut out[j * channels..(j + 1) * channels];
        if first >= 0 && first as usize + taps <= frames {
            let first = first as usize;
            for (dst, plane) in frame.iter_mut().zip(&planes) {
                *dst = dot(&plane[first..first + taps], &weights);
            }
        } else {
            for (dst, plane) in frame.iter_mut().zip(&planes) {
                let mut acc = 0.0f32;
                for (m, w) in weights.iter().enumerate() {
                    let i = first + m as i64;
                    if i >= 0 && (i as usize) < frames {
                        acc += plane[i as usize] * w;
                    }
                }
                *dst = acc;
            }
        }
    }
    out
}
