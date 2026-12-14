//! How a note arrives (ATTACK.md): the order and pace of its first
//! milliseconds.
//!
//! A bass string struck by its hammer is heard first as a light, bright
//! front: the high partials of a stiff string travel faster than the low
//! ones and reach the bridge first, ahead of the fundamental's wave (about
//! `0.44 / f0` after the strike), and only then does the note's body (the
//! low partials and the board's thump) arrive. These readings put that in
//! numbers for a recording and a render alike, on both channels' mean
//! power:
//!
//! - **main**: the first 1 ms frame at -10 dB re the loudest over the
//!   first 300 ms (searched from 40 ms before the analysis' onset);
//! - **build**: main minus the first frame at -30 dB, ms: how long the note
//!   takes from its first sound to its body;
//! - **band leads**: per octave band (1, 2, 4 and 8 kHz), when it first
//!   reaches 6 dB under its own loudest within main -25..+40 ms (128-frame
//!   Hann frames every 24 frames), minus main, ms (negative: ahead);
//! - **lead-in**: the 7 ms before main against the 8 ms from main, dB,
//!   under 500 Hz and over 2 kHz (floored at -40 dB);
//! - **crest**: peak over RMS, 40 Hz-6 kHz, main +20..+120 ms, dB, the
//!   mean of the channels (a phase-locked pulse train reads high).
use super::{db, onset, Signal};
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;

/// The lead-in is read no lower than this, dB re the body.
pub const LEAD_IN_FLOOR_DB: f64 = -40.0;

/// The octave bands whose arrival is read, Hz.
pub const BANDS: [f64; 4] = [1000.0, 2000.0, 4000.0, 8000.0];

/// One take's front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    /// Main's frame (1 ms frames from the analysis' onset minus 40 ms),
    /// as seconds from the analysis' onset.
    pub main_s: f64,
    pub build_ms: f64,
    pub band_lead_ms: [f64; 4],
    pub lead_low_db: f64,
    pub lead_high_db: f64,
    pub crest_db: f64,
}

impl Default for Front {
    fn default() -> Self {
        Self::none()
    }
}

impl Front {
    /// NaN everywhere: no reading.
    pub fn none() -> Self {
        Self {
            main_s: f64::NAN,
            build_ms: f64::NAN,
            band_lead_ms: [f64::NAN; 4],
            lead_low_db: f64::NAN,
            lead_high_db: f64::NAN,
            crest_db: f64::NAN,
        }
    }
}

/// The mean power of both channels in 1 ms frames from `from`.
fn frames(sig: &Signal, from: usize, count: usize) -> Vec<f64> {
    let ms = (0.001 * sig.rate) as usize;
    (0..count)
        .map(|k| db(sig.power(from + k * ms, from + (k + 1) * ms)))
        .collect()
}

/// Both channels' power spectrum of frames `from..to` (Hann), with the
/// bin width.
fn spectrum(sig: &Signal, from: usize, to: usize, len: usize) -> (Vec<f64>, f64) {
    let n = to.saturating_sub(from).min(len);
    let mut p = vec![0.0; len / 2 + 1];
    if n == 0 {
        return (p, sig.rate / len as f64);
    }
    let fft = FftPlanner::new().plan_fft_forward(len);
    for ch in [&sig.left, &sig.right] {
        let mut buf = vec![Complex::new(0.0, 0.0); len];
        for (i, b) in buf.iter_mut().enumerate().take(n) {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 0.5) / n as f64).cos();
            b.re = ch.get(from + i).copied().unwrap_or(0.0) * w;
        }
        fft.process(&mut buf);
        for (k, v) in p.iter_mut().enumerate() {
            *v += buf[k].norm_sqr();
        }
    }
    (p, sig.rate / len as f64)
}

fn band(p: &[f64], bin: f64, lo: f64, hi: f64) -> f64 {
    p.iter()
        .enumerate()
        .filter(|(k, _)| {
            let f = *k as f64 * bin;
            f >= lo && f < hi
        })
        .map(|(_, v)| v)
        .sum()
}

/// `sig`'s first sound and main, as frames: the first 1 ms frame of both
/// channels' power at -30 dB and at -10 dB re the loudest over 300 ms,
/// searched from 40 ms before the analysis' onset (what [`read`] and
/// [`shape`] align on).
pub fn first_and_main(sig: &Signal) -> Option<(usize, usize)> {
    let ms = (0.001 * sig.rate) as usize;
    if ms == 0 || sig.len() < 400 * ms {
        return None;
    }
    let from = onset(sig).saturating_sub(40 * ms);
    let env = frames(sig, from, 340);
    let top = env.iter().cloned().fold(-300.0, f64::max);
    let main = env.iter().position(|&v| v >= top - 10.0)?;
    let first = env.iter().position(|&v| v >= top - 30.0).unwrap_or(main);
    Some((from + first * ms, from + main * ms))
}

/// Read `sig`'s front.
pub fn read(sig: &Signal) -> Front {
    let rate = sig.rate;
    let ms = (0.001 * rate) as usize;
    if ms == 0 || sig.len() < 400 * ms {
        return Front::none();
    }
    let from = onset(sig).saturating_sub(40 * ms);
    let env = frames(sig, from, 340);
    let top = env.iter().cloned().fold(-300.0, f64::max);
    let Some(main) = env.iter().position(|&v| v >= top - 10.0) else {
        return Front::none();
    };
    let first = env.iter().position(|&v| v >= top - 30.0).unwrap_or(main);
    let main_frame = from + main * ms;
    // The bands' arrival.
    let (len, hop) = (128usize, 24usize);
    let lo = main_frame.saturating_sub(25 * ms);
    let hi = main_frame + 40 * ms;
    let mut times = Vec::new();
    let mut levels: Vec<[f64; 4]> = Vec::new();
    let mut c = lo;
    while c < hi {
        let s = c.saturating_sub(len / 2);
        let (p, bin) = spectrum(sig, s, s + len, len);
        let mut row = [0.0; 4];
        for (j, &f) in BANDS.iter().enumerate() {
            row[j] = db(band(&p, bin, f / 2f64.sqrt(), f * 2f64.sqrt()));
        }
        times.push(c as f64);
        levels.push(row);
        c += hop;
    }
    let mut band_lead_ms = [f64::NAN; 4];
    for j in 0..4 {
        let top = levels.iter().map(|r| r[j]).fold(-300.0, f64::max);
        if let Some(i) = levels.iter().position(|r| r[j] >= top - 6.0) {
            band_lead_ms[j] = (times[i] - main_frame as f64) / rate * 1000.0;
        }
    }
    // The lead-in against the body.
    let fft_len = 1024;
    let (pa, bin) = spectrum(
        sig,
        main_frame.saturating_sub(8 * ms),
        main_frame.saturating_sub(ms),
        fft_len,
    );
    let (pb, _) = spectrum(sig, main_frame, main_frame + 8 * ms, fft_len);
    let ratio = |lo: f64, hi: f64| db(band(&pa, bin, lo, hi)) - db(band(&pb, bin, lo, hi));
    // Floored: under it a render's silence and a recording's room read
    // alike.
    let lead_low_db = ratio(20.0, 500.0).max(LEAD_IN_FLOOR_DB);
    let lead_high_db = ratio(2000.0, 16000.0).max(LEAD_IN_FLOOR_DB);
    // Crest over main +20..+120 ms, 40 Hz-6 kHz.
    let crest_db = {
        let n = 8192usize;
        let start = main_frame;
        let fft = FftPlanner::new().plan_fft_forward(n);
        let ifft = FftPlanner::new().plan_fft_inverse(n);
        let mut acc = 0.0;
        for ch in [&sig.left, &sig.right] {
            let mut buf: Vec<Complex<f64>> = (0..n)
                .map(|i| Complex::new(ch.get(start + i).copied().unwrap_or(0.0), 0.0))
                .collect();
            fft.process(&mut buf);
            let bin = rate / n as f64;
            for (k, b) in buf.iter_mut().enumerate() {
                let f = (k.min(n - k)) as f64 * bin;
                if !(40.0..=6000.0).contains(&f) {
                    *b = Complex::new(0.0, 0.0);
                }
            }
            ifft.process(&mut buf);
            let seg: Vec<f64> = buf[20 * ms..120 * ms].iter().map(|z| z.re).collect();
            let peak = seg.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let rms = (seg.iter().map(|v| v * v).sum::<f64>() / seg.len() as f64).sqrt();
            acc += 20.0 * (peak.max(1e-20) / rms.max(1e-20)).log10();
        }
        acc / 2.0
    };
    Front {
        main_s: (main_frame as f64 - onset(sig) as f64) / rate,
        build_ms: (main - first) as f64,
        band_lead_ms,
        lead_low_db,
        lead_high_db,
        crest_db,
    }
}

/// The bands of [`Shape`]: under 500 Hz, 500 Hz-2 kHz, over 2 kHz.
pub const SHAPE_BANDS: [(f64, f64); 3] = [(20.0, 500.0), (500.0, 2000.0), (2000.0, 16000.0)];
/// [`Shape`]'s span: from 5 ms before the first sound, 70 ms.
pub const SHAPE_FROM_MS: usize = 5;
pub const SHAPE_MS: usize = 70;
/// Its floor, dB re the take's loudest frame in any band.
pub const SHAPE_FLOOR_DB: f64 = -50.0;

/// How a take's three bands grow from its first sound (the first 1 ms
/// frame of both channels' power at -30 dB re the loudest over 300 ms,
/// from 40 ms before the analysis' onset): each band's 1 ms envelope, dB
/// re the loudest frame of any band, floored at [`SHAPE_FLOOR_DB`]. Aligned
/// on the first sound, not on a threshold the lead-in may or may not
/// cross, so two takes whose lead-ins differ in level still line up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub env: [Vec<f64>; 3],
}

/// `sig`'s [`Shape`]: 2.67 ms Hann frames (128 at 48 kHz) every 1 ms.
pub fn shape(sig: &Signal) -> Shape {
    let rate = sig.rate;
    let ms = (0.001 * rate) as usize;
    if ms == 0 || sig.len() < 400 * ms {
        return Shape::default();
    }
    let from = onset(sig).saturating_sub(40 * ms);
    let env = frames(sig, from, 340);
    let top = env.iter().cloned().fold(-300.0, f64::max);
    let first = env.iter().position(|&v| v >= top - 30.0).unwrap_or(0);
    let start = (from + first * ms).saturating_sub(SHAPE_FROM_MS * ms);
    let len = 128usize;
    let mut out: [Vec<f64>; 3] = Default::default();
    for k in 0..SHAPE_MS {
        let c = start + k * ms;
        let s = c.saturating_sub(len / 2);
        let (p, bin) = spectrum(sig, s, s + len, len);
        for (j, &(lo, hi)) in SHAPE_BANDS.iter().enumerate() {
            out[j].push(db(band(&p, bin, lo, hi)));
        }
    }
    let top = out
        .iter()
        .flatten()
        .cloned()
        .fold(f64::NEG_INFINITY, f64::max);
    for b in &mut out {
        for v in b.iter_mut() {
            *v = (*v - top).max(SHAPE_FLOOR_DB);
        }
    }
    Shape { env: out }
}

/// The RMS dB difference of two shapes over their bands and frames (NaN
/// when either is empty).
pub fn shape_distance(a: &Shape, b: &Shape) -> f64 {
    let mut acc = (0.0, 0usize);
    for (x, y) in a.env.iter().zip(&b.env) {
        for (u, v) in x.iter().zip(y) {
            acc.0 += (u - v) * (u - v);
            acc.1 += 1;
        }
    }
    if acc.1 == 0 {
        f64::NAN
    } else {
        (acc.0 / acc.1 as f64).sqrt()
    }
}

/// The front's errors, render against recording: |build| ms, mean |band
/// lead| ms over the bands both read, |lead-in low| and |lead-in high| dB.
pub fn errors(render: &Front, rec: &Front) -> (f64, f64, f64, f64) {
    let leads: Vec<f64> = render
        .band_lead_ms
        .iter()
        .zip(&rec.band_lead_ms)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (a - b).abs())
        .collect();
    (
        (render.build_ms - rec.build_ms).abs(),
        if leads.is_empty() {
            f64::NAN
        } else {
            leads.iter().sum::<f64>() / leads.len() as f64
        },
        (render.lead_low_db - rec.lead_low_db).abs(),
        (render.lead_high_db - rec.lead_high_db).abs(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, parts: &[(f64, f64, f64)], seconds: f64) -> Signal {
        // (hz, amplitude, start seconds)
        let n = (seconds * rate) as usize;
        let mut x = vec![0.0; n];
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f64 / rate;
            for &(f, a, s) in parts {
                if t >= s {
                    *v += a * (std::f64::consts::TAU * f * (t - s)).sin() * (-(t - s) / 0.5).exp();
                }
            }
        }
        Signal {
            rate,
            left: x.clone(),
            right: x,
        }
    }

    #[test]
    fn a_bright_front_ahead_of_the_body_reads_as_a_lead() {
        let rate = 48000.0;
        // Highs at 50 ms, the body (two low partials) at 62 ms.
        let sig = tone(
            rate,
            &[
                (4000.0, 0.05, 0.05),
                (8000.0, 0.05, 0.05),
                (80.0, 0.5, 0.062),
                (160.0, 0.3, 0.062),
            ],
            0.6,
        );
        let f = read(&sig);
        assert!(f.build_ms >= 10.0 && f.build_ms <= 13.0, "{f:?}");
        assert!(
            f.band_lead_ms[2] < -9.0 && f.band_lead_ms[3] < -9.0,
            "{f:?}"
        );
        assert!(f.lead_high_db > -3.0 && f.lead_low_db < -20.0, "{f:?}");
        // All at once: no lead.
        let flat = tone(
            rate,
            &[
                (4000.0, 0.02, 0.05),
                (8000.0, 0.02, 0.05),
                (80.0, 0.5, 0.05),
                (160.0, 0.3, 0.05),
            ],
            0.6,
        );
        let g = read(&flat);
        assert!(g.build_ms <= 1.0, "{g:?}");
        assert!(g.band_lead_ms[2].abs() <= 2.0, "{g:?}");
        let (b, l, _, _) = errors(&g, &f);
        assert!(b >= 9.0 && l >= 7.0, "{b} {l}");
    }
}
