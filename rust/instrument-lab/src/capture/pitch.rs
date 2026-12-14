//! Pitch: YIN (cumulative mean normalized difference, absolute threshold,
//! parabolic interpolation) computed through FFT cross-correlation, with an
//! octave-down check (a period twice as long that fits much better wins,
//! for tones with weak odd harmonics); and partial tracking on a long
//! Blackman-Harris spectrum, which refines the fundamental to a fraction of a
//! cent and fits the inharmonicity coefficient B (f_k = k f0 sqrt(1 + B k^2)).
use super::dsp::{blackman_harris, db, parabolic, Fft};

/// YIN's integration window at the analysis rate.
const WINDOW: usize = 2048;
const THRESHOLD: f64 = 0.12;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Frame centre (seconds).
    pub t: f64,
    /// Fundamental (Hz); NaN when the frame has no periodicity.
    pub hz: f64,
    /// The normalized difference at the chosen period (0 = perfectly
    /// periodic, about 1 = noise).
    pub aperiodicity: f64,
}

pub struct Yin {
    rate: f64,
    min_lag: usize,
    max_lag: usize,
    fft: Fft,
}
impl Yin {
    pub fn new(rate: f64, min_hz: f64, max_hz: f64) -> Self {
        let max_lag = (rate / min_hz).ceil() as usize;
        let min_lag = ((rate / max_hz).floor() as usize).max(2);
        let fft = Fft::new((WINDOW + max_lag + 1).next_power_of_two());
        Self {
            rate,
            min_lag,
            max_lag,
            fft,
        }
    }
    /// One frame starting at sample `start` of `x`.
    pub fn frame(&self, x: &[f64], start: usize) -> Frame {
        let n = self.fft.len();
        let span = WINDOW + self.max_lag + 1;
        let t = (start + WINDOW / 2) as f64 / self.rate;
        if start + span > x.len() {
            return Frame {
                t,
                hz: f64::NAN,
                aperiodicity: 1.0,
            };
        }
        let seg = &x[start..start + span];
        let (mut ar, mut ai) = (vec![0.0; n], vec![0.0; n]);
        let (mut br, mut bi) = (vec![0.0; n], vec![0.0; n]);
        ar[..WINDOW].copy_from_slice(&seg[..WINDOW]);
        br[..span].copy_from_slice(seg);
        self.fft.forward(&mut ar, &mut ai);
        self.fft.forward(&mut br, &mut bi);
        // conj(A) * B
        for k in 0..n {
            let (r, i) = (ar[k] * br[k] + ai[k] * bi[k], ar[k] * bi[k] - ai[k] * br[k]);
            br[k] = r;
            bi[k] = i;
        }
        self.fft.inverse(&mut br, &mut bi);
        let mut prefix = vec![0.0; span + 1];
        for i in 0..span {
            prefix[i + 1] = prefix[i] + seg[i] * seg[i];
        }
        let e0 = prefix[WINDOW];
        if e0 < 1e-12 {
            return Frame {
                t,
                hz: f64::NAN,
                aperiodicity: 1.0,
            };
        }
        let max = self.max_lag;
        let mut d = vec![0.0; max + 1];
        for tau in 1..=max {
            let et = prefix[tau + WINDOW] - prefix[tau];
            d[tau] = (e0 + et - 2.0 * br[tau]).max(0.0);
        }
        let mut cm = vec![1.0; max + 1];
        let mut sum = 0.0;
        for tau in 1..=max {
            sum += d[tau];
            cm[tau] = if sum > 0.0 {
                d[tau] * tau as f64 / sum
            } else {
                1.0
            };
        }
        let pick = |from: usize| -> usize {
            let mut tau = from;
            while tau < max {
                if cm[tau] < THRESHOLD {
                    while tau + 1 < max && cm[tau + 1] < cm[tau] {
                        tau += 1;
                    }
                    return tau;
                }
                tau += 1;
            }
            (from..max)
                .min_by(|&a, &b| cm[a].total_cmp(&cm[b]))
                .unwrap_or(from)
        };
        let mut tau = pick(self.min_lag);
        // Octave down: a period twice as long that fits far better.
        let double = 2 * tau;
        if double + 1 < max {
            let lo = double.saturating_sub(2).max(1);
            let best = (lo..=double + 2)
                .min_by(|&a, &b| cm[a].total_cmp(&cm[b]))
                .unwrap();
            if cm[tau] > 0.03 && cm[best] < 0.5 * cm[tau] {
                tau = best;
            }
        }
        let ap = cm[tau];
        let refined = if tau > 1 && tau < max {
            let (a, b, c) = (d[tau - 1], d[tau], d[tau + 1]);
            let den = a - 2.0 * b + c;
            if den.abs() > 1e-300 {
                tau as f64 + (0.5 * (a - c) / den).clamp(-1.0, 1.0)
            } else {
                tau as f64
            }
        } else {
            tau as f64
        };
        Frame {
            t,
            hz: self.rate / refined,
            aperiodicity: ap,
        }
    }
    /// Frames every `hop` samples with centres in `[from, to)` seconds.
    pub fn track(&self, x: &[f64], from: f64, to: f64, hop: f64) -> Vec<Frame> {
        let mut out = Vec::new();
        let mut c = from;
        while c < to {
            let start = (c * self.rate) as isize - (WINDOW / 2) as isize;
            if start >= 0 {
                out.push(self.frame(x, start as usize));
            }
            c += hop;
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partial {
    pub k: usize,
    pub hz: f64,
    /// Amplitude in dBFS (a full-scale sine is 0 dB).
    pub db: f64,
}

/// A long-window spectrum of a segment, ready for peak reading.
pub struct Spectrum {
    pub db: Vec<f64>,
    pub bin_hz: f64,
    /// Correction from |X| to sinusoid amplitude, as dB.
    pub gain_db: f64,
}
impl Spectrum {
    pub fn new(x: &[f64], rate: f64, max_len: usize, pad: usize) -> Self {
        let len = x.len().min(max_len).max(16);
        let w = blackman_harris(len);
        let size = (len * pad).next_power_of_two();
        let fft = Fft::new(size);
        let mut seg = x[..len.min(x.len())].to_vec();
        seg.resize(len, 0.0);
        let p = fft.power(&seg, &w);
        let sum: f64 = w.iter().sum();
        Self {
            db: p.iter().map(|v| db(*v)).collect(),
            bin_hz: rate / size as f64,
            gain_db: 20.0 * (2.0 / sum).log10(),
        }
    }
    /// The strongest peak within `[lo, hi]` Hz, interpolated: (Hz, dBFS).
    pub fn peak(&self, lo: f64, hi: f64) -> Option<(f64, f64)> {
        let a = ((lo / self.bin_hz).floor().max(1.0)) as usize;
        let b = ((hi / self.bin_hz).ceil() as usize).min(self.db.len() - 2);
        if a > b {
            return None;
        }
        let k = (a..=b).max_by(|&i, &j| self.db[i].total_cmp(&self.db[j]))?;
        if k == a || k == b {
            // Only a true local maximum counts.
            if self.db[k] <= self.db[k - 1] || self.db[k] <= self.db[k + 1] {
                return None;
            }
        }
        let (p, level) = parabolic(&self.db, k);
        Some(((k as f64 + p) * self.bin_hz, level + self.gain_db))
    }
    /// The level (dBFS amplitude scale) at `hz`.
    pub fn level(&self, hz: f64) -> f64 {
        let k = ((hz / self.bin_hz).round() as usize).min(self.db.len() - 1);
        self.db[k] + self.gain_db
    }
}

/// Track the partials of a note near `f0` (from YIN) on `spectrum`: each
/// harmonic is searched around its prediction under the inharmonicity fitted
/// so far. Returns the refined fundamental, B and the partials found (those
/// standing at least 6 dB above their surroundings).
pub fn partials(
    spectrum: &Spectrum,
    f0: f64,
    max_k: usize,
    nyquist: f64,
) -> (f64, f64, Vec<Partial>) {
    let mut found: Vec<Partial> = Vec::new();
    let mut b = 0.0f64;
    let mut f1 = f0;
    for k in 1..=max_k {
        let kf = k as f64;
        let predicted = kf * f1 * (1.0 + b * kf * kf).sqrt();
        if predicted > nyquist * 0.95 {
            break;
        }
        let tol = (0.03 * f1 + 0.004 * predicted).min(0.4 * f1);
        let Some((hz, level)) = spectrum.peak(predicted - tol, predicted + tol) else {
            continue;
        };
        let around = 0.5 * (spectrum.level(hz - 0.5 * f1) + spectrum.level(hz + 0.5 * f1));
        if level < around + 6.0 {
            continue;
        }
        found.push(Partial { k, hz, db: level });
        if k == 1 {
            f1 = hz;
        }
        // Fit f_k^2 / k^2 = f1^2 + f1^2 B k^2 over the partials so far.
        if found.len() >= 3 {
            let xs: Vec<f64> = found.iter().map(|p| (p.k * p.k) as f64).collect();
            let ys: Vec<f64> = found.iter().map(|p| (p.hz / p.k as f64).powi(2)).collect();
            let (slope, intercept, _) = super::dsp::line_fit(&xs, &ys);
            if intercept > 0.0 && slope.is_finite() {
                b = (slope / intercept).clamp(0.0, 0.002);
                if !found.iter().any(|p| p.k == 1) {
                    f1 = intercept.sqrt();
                }
            }
        }
    }
    if !found.iter().any(|p| p.k == 1) && !found.is_empty() {
        // No fundamental peak: from the lowest partials and B.
        let p = found[0];
        let kf = p.k as f64;
        f1 = p.hz / (kf * (1.0 + b * kf * kf).sqrt());
    }
    (f1, b, found)
}
