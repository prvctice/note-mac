//! Deterministic signal analysis for instrument renders and reference clips:
//! loudness (ITU-R BS.1770-4: K-weighting, gated integrated loudness, true
//! peak by 4x oversampling), RMS and spectral centroid over time, and per
//! note: onset and attack, decay times and the strongest partials with their
//! ratios to the fundamental. Pure functions of the samples: the same input
//! always gives the same numbers.
use std::f64::consts::PI;

/// Hop of the RMS and centroid series, seconds.
pub const HOP_SECONDS: f64 = 0.05;
/// Below this level (dBFS) a series frame counts as silence.
pub const SILENCE_DB: f64 = -90.0;
/// How many partials a note reports.
pub const PARTIALS: usize = 8;

pub use note_dsp::loudness::db_power;
pub use note_dsp::loudness::db_amplitude;

// ---------------------------------------------------------------- FFT

/// In-place radix-2 complex FFT (`re.len()` a power of two).
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (angle * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}
fn hann(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
        .collect()
}
/// The 4-term Blackman-Harris window (sidelobes below -92 dB): partials
/// read without the window's own sidelobes.
fn blackman_harris(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let p = 2.0 * PI * i as f64 / n as f64;
            0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos()
        })
        .collect()
}
/// Magnitude spectrum (bins 0..=n/2) of `x` under window `w`, zero-padded
/// to `size`; amplitudes scaled so a sine of amplitude A peaks at A.
fn spectrum_with(x: &[f64], w: &[f64], size: usize) -> Vec<f64> {
    let gain: f64 = w.iter().sum::<f64>() / 2.0;
    let mut re = vec![0.0; size];
    let mut im = vec![0.0; size];
    for (i, (s, w)) in x.iter().zip(w).enumerate() {
        re[i] = s * w;
    }
    fft(&mut re, &mut im);
    (0..=size / 2)
        .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() / gain)
        .collect()
}
/// [`spectrum_with`] under a Hann window.
fn spectrum(x: &[f64], size: usize) -> Vec<f64> {
    spectrum_with(x, &hann(x.len()), size)
}
fn mono(left: &[f32], right: &[f32]) -> Vec<f64> {
    left.iter()
        .zip(right)
        .map(|(l, r)| (f64::from(*l) + f64::from(*r)) * 0.5)
        .collect()
}

// ------------------------------------------------------------ Loudness

// The BS.1770 loudness and true-peak meters live in note-dsp
// (`note_dsp::loudness`), where the app's export reads them too.
pub(crate) use note_dsp::loudness::k_weighting;
pub use note_dsp::loudness::{integrated_loudness, true_peak_db};
/// Largest absolute sample, dBFS.
pub fn sample_peak_db(left: &[f32], right: &[f32]) -> f64 {
    let peak = left
        .iter()
        .chain(right)
        .fold(0.0f64, |p, s| p.max(f64::from(s.abs())));
    db_amplitude(peak)
}
// -------------------------------------------------------- Time series

/// RMS level (dBFS, both channels' mean power) of consecutive `hop`
/// windows.
pub fn rms_series(left: &[f32], right: &[f32], rate: f64, hop: f64) -> Vec<f64> {
    let n = ((hop * rate).round() as usize).max(1);
    left.chunks(n)
        .zip(right.chunks(n))
        .map(|(l, r)| {
            let power: f64 = l
                .iter()
                .zip(r)
                .map(|(a, b)| (f64::from(*a).powi(2) + f64::from(*b).powi(2)) * 0.5)
                .sum::<f64>()
                / l.len() as f64;
            db_power(power)
        })
        .collect()
}
/// Spectral centroid (Hz, magnitude-weighted) of the mono mix in Hann
/// windows of about 43 ms (the power of two nearest `rate / 23.4`) every
/// `hop` seconds, each window centred on its hop; `None` where the window is
/// below [`SILENCE_DB`].
pub fn centroid_series(left: &[f32], right: &[f32], rate: f64, hop: f64) -> Vec<Option<f64>> {
    let x = mono(left, right);
    let size = window_size(rate);
    let n = ((hop * rate).round() as usize).max(1);
    (0..x.len().div_ceil(n))
        .map(|j| {
            let centre = j * n + n / 2;
            let start = centre.saturating_sub(size / 2);
            let end = (start + size).min(x.len());
            let frame = &x[start..end];
            let power = frame.iter().map(|s| s * s).sum::<f64>() / size as f64;
            if db_power(power) < SILENCE_DB {
                return None;
            }
            let mut padded = frame.to_vec();
            padded.resize(size, 0.0);
            centroid(&spectrum(&padded, size), rate, size)
        })
        .collect()
}
fn window_size(rate: f64) -> usize {
    ((rate / 23.4).round() as usize)
        .next_power_of_two()
        .max(256)
}
fn centroid(magnitudes: &[f64], rate: f64, size: usize) -> Option<f64> {
    let (mut weighted, mut total) = (0.0, 0.0);
    for (k, m) in magnitudes.iter().enumerate().skip(1) {
        weighted += k as f64 * rate / size as f64 * m;
        total += m;
    }
    (total > 0.0).then(|| weighted / total)
}

// --------------------------------------------------------------- Notes

/// One partial of a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partial {
    pub hz: f64,
    /// `hz` over the note's nominal fundamental.
    pub ratio: f64,
    /// Amplitude, dBFS (a sine of amplitude A reads 20·log10 A).
    pub level_db: f64,
    /// Level relative to the note's strongest partial, dB.
    pub relative_db: f64,
}
/// Onset and attack of a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Onset {
    /// From the scheduled start to the envelope reaching 20 dB below its
    /// peak, ms.
    pub delay_ms: f64,
    /// From 10 % to 90 % of the peak amplitude (1 ms envelope), ms.
    pub attack_ms: f64,
    /// From the scheduled start to the peak, ms.
    pub peak_ms: f64,
    /// Envelope peak, dBFS.
    pub peak_db: f64,
}
/// Decay of a note from its envelope peak (10 ms RMS windows).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Decay {
    /// Time from the peak to 20, 40 and 60 dB below it, ms; `None` when the
    /// segment ends first.
    pub drop_20_ms: Option<f64>,
    pub drop_40_ms: Option<f64>,
    pub drop_60_ms: Option<f64>,
    /// T60 extrapolated from a least-squares line through the envelope from
    /// 5 to 25 dB below the peak (the T20 method), ms.
    pub t60_ms: Option<f64>,
}
/// Everything measured for one note.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteAnalysis {
    pub onset: Option<Onset>,
    pub decay: Decay,
    pub partials: Vec<Partial>,
    /// The partial nearest the nominal fundamental (within a semitone).
    pub fundamental_hz: Option<f64>,
    /// Its offset from the nominal fundamental, cents.
    pub fundamental_cents: Option<f64>,
}

/// Analyze the note scheduled at `start` seconds with nominal fundamental
/// `hz`, over its segment `start..end` of the signal.
pub fn analyze_note(
    left: &[f32],
    right: &[f32],
    rate: f64,
    start: f64,
    end: f64,
    hz: f64,
) -> NoteAnalysis {
    let x = mono(left, right);
    let from = ((start * rate).round().max(0.0) as usize).min(x.len());
    let to = ((end * rate).round().max(0.0) as usize).clamp(from, x.len());
    let segment = &x[from..to];
    let onset = onset(segment, rate);
    let decay = decay(segment, rate);
    // Partials from a window after the attack: 30 ms past the peak (or the
    // start), up to 0.5 s and within the segment.
    let skip = onset.map_or(0.0, |o| o.peak_ms / 1000.0) + 0.03;
    let a = ((skip * rate) as usize).min(segment.len());
    let b = (a + (0.5 * rate) as usize).min(segment.len());
    let partials = if b - a >= (0.02 * rate) as usize {
        partials(&segment[a..b], rate, hz)
    } else {
        Vec::new()
    };
    let fundamental = partials
        .iter()
        .filter(|p| (1200.0 * (p.hz / hz).log2()).abs() <= 100.0)
        .max_by(|p, q| p.level_db.total_cmp(&q.level_db))
        .map(|p| p.hz);
    NoteAnalysis {
        onset,
        decay,
        partials,
        fundamental_hz: fundamental,
        fundamental_cents: fundamental.map(|f| 1200.0 * (f / hz).log2()),
    }
}
/// The first largest value and its index.
fn first_max(values: &[f64]) -> Option<(usize, f64)> {
    values
        .iter()
        .copied()
        .enumerate()
        .fold(None, |best, (i, v)| match best {
            Some((_, b)) if v <= b => best,
            _ => Some((i, v)),
        })
}
/// Short-window amplitude envelope: RMS of consecutive `window` blocks.
fn envelope(x: &[f64], window: usize) -> Vec<f64> {
    x.chunks(window)
        .map(|c| (c.iter().map(|s| s * s).sum::<f64>() / c.len() as f64).sqrt())
        .collect()
}
fn onset(segment: &[f64], rate: f64) -> Option<Onset> {
    let window = ((0.001 * rate).round() as usize).max(1);
    let env = envelope(segment, window);
    let (peak_index, peak) = first_max(&env)?;
    if db_amplitude(peak) < SILENCE_DB {
        return None;
    }
    let ms = |i: f64| i * window as f64 / rate * 1000.0;
    // First crossing of a fraction of the peak, interpolated between windows
    // (window centres).
    let crossing = |fraction: f64| -> f64 {
        let level = peak * fraction;
        for i in 0..=peak_index {
            if env[i] >= level {
                if i == 0 {
                    return 0.5;
                }
                let t = (level - env[i - 1]) / (env[i] - env[i - 1]);
                return i as f64 - 0.5 + t;
            }
        }
        peak_index as f64 + 0.5
    };
    Some(Onset {
        delay_ms: ms(crossing(0.1)),
        attack_ms: ms(crossing(0.9) - crossing(0.1)),
        peak_ms: ms(peak_index as f64 + 0.5),
        peak_db: db_amplitude(peak),
    })
}
fn decay(segment: &[f64], rate: f64) -> Decay {
    let window = ((0.01 * rate).round() as usize).max(1);
    let env: Vec<f64> = envelope(segment, window)
        .into_iter()
        .map(db_amplitude)
        .collect();
    let Some((peak_index, peak)) = first_max(&env) else {
        return Decay::default();
    };
    if peak < SILENCE_DB {
        return Decay::default();
    }
    let seconds = window as f64 / rate;
    let drop = |db: f64| -> Option<f64> {
        let level = peak - db;
        (peak_index + 1..env.len()).find_map(|i| {
            (env[i] <= level).then(|| {
                let t = (env[i - 1] - level) / (env[i - 1] - env[i]);
                ((i - 1 - peak_index) as f64 + t) * seconds * 1000.0
            })
        })
    };
    // Least squares through the envelope from -5 to -25 dB (first pass
    // below -25 ends the fit range).
    let first = (peak_index..env.len()).find(|i| env[*i] <= peak - 5.0);
    let last = (peak_index..env.len()).find(|i| env[*i] <= peak - 25.0);
    let t60 = match (first, last) {
        (Some(a), Some(b)) if b > a + 1 => {
            let points: Vec<(f64, f64)> = (a..=b).map(|i| (i as f64 * seconds, env[i])).collect();
            let n = points.len() as f64;
            let (sx, sy) = points
                .iter()
                .fold((0.0, 0.0), |(x, y), p| (x + p.0, y + p.1));
            let (mx, my) = (sx / n, sy / n);
            let (num, den) = points.iter().fold((0.0, 0.0), |(u, v), p| {
                (u + (p.0 - mx) * (p.1 - my), v + (p.0 - mx).powi(2))
            });
            let slope = num / den;
            (slope < 0.0).then(|| -60.0 / slope * 1000.0)
        }
        _ => None,
    };
    Decay {
        drop_20_ms: drop(20.0),
        drop_40_ms: drop(40.0),
        drop_60_ms: drop(60.0),
        t60_ms: t60,
    }
}
/// The strongest spectral peaks of `x` (Blackman-Harris window,
/// zero-padded 8x), parabolically interpolated on the dB spectrum; at most
/// [`PARTIALS`], within 60 dB of the strongest, strongest first.
fn partials(x: &[f64], rate: f64, hz: f64) -> Vec<Partial> {
    let size = (x.len() * 8).next_power_of_two();
    let magnitudes = spectrum_with(x, &blackman_harris(x.len()), size);
    let db: Vec<f64> = magnitudes.iter().map(|m| db_amplitude(*m)).collect();
    // Peaks closer than the window's main lobe (±4 bins) are one partial.
    let lobe = 4 * size / x.len();
    let mut peaks: Vec<(f64, f64)> = Vec::new();
    for k in 1..db.len() - 1 {
        if db[k] > db[k - 1] && db[k] >= db[k + 1] && db[k] > SILENCE_DB {
            let (a, b, c) = (db[k - 1], db[k], db[k + 1]);
            let p = 0.5 * (a - c) / (a - 2.0 * b + c);
            let bin = k as f64 + p;
            let level = b - 0.25 * (a - c) * p;
            peaks.push((bin * rate / size as f64, level));
        }
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<(f64, f64)> = Vec::new();
    let bin_hz = rate / size as f64;
    for (f, level) in peaks {
        if kept
            .iter()
            .all(|(g, _)| (f - g).abs() > lobe as f64 * bin_hz)
        {
            kept.push((f, level));
        }
        if kept.len() == PARTIALS {
            break;
        }
    }
    let strongest = kept.first().map_or(0.0, |p| p.1);
    kept.into_iter()
        .filter(|(_, level)| *level >= strongest - 60.0)
        .map(|(f, level)| Partial {
            hz: f,
            ratio: f / hz,
            level_db: level,
            relative_db: level - strongest,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fft_of_an_impulse_and_a_bin_centred_cosine() {
        let mut re = vec![0.0; 16];
        let mut im = vec![0.0; 16];
        re[0] = 1.0;
        fft(&mut re, &mut im);
        assert!(re.iter().all(|v| (v - 1.0).abs() < 1e-12) && im.iter().all(|v| v.abs() < 1e-12));
        let mut re: Vec<f64> = (0..64)
            .map(|i| (2.0 * PI * 5.0 * i as f64 / 64.0).cos())
            .collect();
        let mut im = vec![0.0; 64];
        fft(&mut re, &mut im);
        assert!((re[5] - 32.0).abs() < 1e-9 && (re[59] - 32.0).abs() < 1e-9);
    }
}
