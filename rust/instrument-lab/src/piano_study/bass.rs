//! What a note holds besides its transverse partials (BASS.md).
//!
//! The resonator voice plays a key's transverse string partials, its body
//! ring and its knock. A real bass note also holds the strings' longitudinal
//! modes and the phantom partials they lift (at sums of transverse
//! frequencies), energy above the voice's highest partial, the halo of
//! other strings ringing through the bridge, and a pitch that glides as a
//! loud strike's tension relaxes. These readings put each in numbers, for
//! a recording and a render alike, so the two can be ranked.
//!
//! Every spectrum here is a 4-term Blackman-Harris window (sidelobes under
//! -92 dB), so a partial's skirt does not read as energy between partials:
//! its main lobe is +-4 bins of the window's length, and that is what the
//! mask around each partial covers.
use super::{db, onset, Signal};
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde_json::{json, Value};

/// A power spectrum of both channels, scaled so a sinusoid of amplitude A
/// in both channels reads A^2 at its peak bin.
pub struct Spectrum {
    pub p: Vec<f64>,
    pub bin_hz: f64,
    /// The window's main lobe half-width, Hz.
    pub lobe_hz: f64,
}

fn blackman_harris(n: usize) -> Vec<f64> {
    let (a0, a1, a2, a3) = (0.35875, 0.48829, 0.14128, 0.01168);
    (0..n)
        .map(|i| {
            let x = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64;
            a0 - a1 * x.cos() + a2 * (2.0 * x).cos() - a3 * (3.0 * x).cos()
        })
        .collect()
}

/// The spectrum of `sig` from `from` to `to` seconds after frame `on`,
/// zero-padded `pad` times (rounded up to a power of two).
pub fn spectrum(sig: &Signal, on: usize, from: f64, to: f64, pad: usize) -> Spectrum {
    let rate = sig.rate;
    let start = on + (from * rate) as usize;
    let n = ((to - from) * rate) as usize;
    let w = blackman_harris(n);
    let sum: f64 = w.iter().sum();
    let len = (n * pad.max(1)).next_power_of_two();
    let fft = FftPlanner::new().plan_fft_forward(len);
    let mut p = vec![0.0; len / 2 + 1];
    for ch in [&sig.left, &sig.right] {
        let mut buf = vec![Complex::new(0.0, 0.0); len];
        for i in 0..n {
            if let Some(x) = ch.get(start + i) {
                buf[i].re = x * w[i];
            }
        }
        fft.process(&mut buf);
        let scale = (2.0 / sum).powi(2) * 0.5;
        for (k, v) in p.iter_mut().enumerate() {
            *v += buf[k].norm_sqr() * scale;
        }
    }
    Spectrum {
        p,
        bin_hz: rate / len as f64,
        lobe_hz: 4.0 * rate / n as f64,
    }
}

impl Spectrum {
    fn bin(&self, hz: f64) -> usize {
        ((hz / self.bin_hz).round() as usize).min(self.p.len() - 1)
    }
    /// Which bins are within `half` Hz of any of `hz`.
    pub fn mask(&self, hz: &[f64], half: f64) -> Vec<bool> {
        let mut m = vec![false; self.p.len()];
        for &f in hz {
            let lo = self.bin((f - half).max(0.0));
            let hi = self.bin(f + half);
            for b in &mut m[lo..=hi] {
                *b = true;
            }
        }
        m
    }
    /// Total power from `lo` to `hi` Hz, the bins in or out of `mask`.
    /// Each sinusoid spreads over its main lobe; dividing by the window's
    /// equivalent noise bandwidth in bins (2.0 for Blackman-Harris, times
    /// the padding) makes a sum of bins read the sinusoids' powers.
    pub fn band(&self, lo: f64, hi: f64, mask: Option<(&[bool], bool)>) -> f64 {
        let (a, b) = (self.bin(lo), self.bin(hi));
        let enbw_bins = 2.004 * self.lobe_hz / 4.0 / self.bin_hz;
        let mut s = 0.0;
        for k in a..=b {
            if mask.is_none_or(|(m, keep)| m[k] == keep) {
                s += self.p[k];
            }
        }
        s / enbw_bins
    }
}

/// Octave band edges used by the readings: 31.5 Hz to 16 kHz centres.
pub fn octave_edges() -> Vec<(f64, f64, f64)> {
    (-5..=4)
        .map(|i| {
            let c = 1000.0 * 2f64.powi(i);
            (c, c / 2f64.sqrt(), c * 2f64.sqrt())
        })
        .collect()
}

/// Peaks of the spectrum outside `mask`: local maxima over the main lobe
/// standing `prominence_db` over the median of the unmasked bins within
/// `around` Hz. Returns (Hz, power) from strongest.
pub fn loose_peaks(
    s: &Spectrum,
    mask: &[bool],
    lo: f64,
    hi: f64,
    around: f64,
    prominence_db: f64,
) -> Vec<(f64, f64)> {
    let lobe = (s.lobe_hz / s.bin_hz).ceil() as usize;
    let span = (around / s.bin_hz).ceil() as usize;
    let (a, b) = (s.bin(lo).max(lobe + 1), s.bin(hi).min(s.p.len() - lobe - 2));
    let mut out = Vec::new();
    for k in a..=b {
        if mask[k] {
            continue;
        }
        let v = s.p[k];
        if (k - lobe..=k + lobe).any(|j| j != k && (s.p[j] > v || (s.p[j] == v && j < k))) {
            continue;
        }
        let mut near: Vec<f64> = (k.saturating_sub(span)..=(k + span).min(s.p.len() - 1))
            .filter(|&j| !mask[j])
            .map(|j| s.p[j])
            .collect();
        if near.len() < 8 {
            continue;
        }
        near.sort_by(|x, y| x.total_cmp(y));
        let med = near[near.len() / 2];
        if db(v) - db(med) >= prominence_db {
            let (bin, pow) = super::peak(&s.p, k - 1, k + 1).unwrap_or((k as f64, v));
            out.push((bin * s.bin_hz, pow));
        }
    }
    out.sort_by(|x, y| y.1.total_cmp(&x.1));
    out
}

/// The frequency of the strongest peak within `hz +- half` in a short
/// spectrum (Hann, `seconds` long) starting `at` seconds after `on`.
pub fn track_peak(
    sig: &Signal,
    on: usize,
    at: f64,
    seconds: f64,
    hz: f64,
    half: f64,
) -> Option<(f64, f64)> {
    let s = spectrum(sig, on, at, at + seconds, 8);
    let lo = ((hz - half).max(1.0) / s.bin_hz) as usize;
    let hi = ((hz + half) / s.bin_hz) as usize;
    super::peak(&s.p, lo, hi).map(|(b, p)| (b * s.bin_hz, p))
}

/// The readings of one take, against its own transverse partials `hz`
/// (every partial and unison mode the take plays, Hz) and the highest
/// partial the voice plays, `top_hz`.
pub fn readings(sig: &Signal, hz: &[f64], series: &[f64], top_hz: f64, f0: f64) -> Value {
    let on = onset(sig);
    let windows = [(0.0, 0.05), (0.05, 0.55), (0.3, 1.3), (1.0, 3.0)];
    let mut out = Vec::new();
    for &(a, b) in &windows {
        let s = spectrum(sig, on, a, b, 2);
        let half = s.lobe_hz.max(1.0) * 1.1;
        let mask = s.mask(hz, half);
        let total = s.band(20.0, 20000.0, None);
        let above = s.band(top_hz * 1.02, 20000.0, None);
        let mut bands = Vec::new();
        for (c, lo, hi) in octave_edges() {
            let all = s.band(lo, hi, None);
            let between = s.band(lo, hi, Some((&mask, false)));
            bands.push(json!({
                "hz": c,
                "all_db": db(all) - db(total),
                "between_db": db(between) - db(total),
            }));
        }
        // Spacing-aware neighbourhood for the loose peaks.
        let peaks = if b - a >= 0.4 {
            loose_peaks(&s, &mask, 60.0, 12000.0, (3.0 * f0).max(60.0), 10.0)
                .into_iter()
                .take(40)
                .map(|(f, p)| json!([super::r(f, 2), super::r(db(p) - db(total), 1)]))
                .collect()
        } else {
            Vec::new()
        };
        // The low end, bin by bin (dB re total), for inspection.
        let low: Vec<Value> = (1..s.bin(400.0))
            .map(|k| {
                json!([
                    super::r(k as f64 * s.bin_hz, 2),
                    super::r(db(s.p[k]) - db(total), 1)
                ])
            })
            .collect();
        out.push(json!({
            "from": a, "to": b,
            "low": low,
            "total_db": db(total),
            "above_top_db": db(above) - db(total),
            "between_db": db(s.band(20.0, 20000.0, Some((&mask, false)))) - db(total),
            "bands": bands,
            "loose_peaks": peaks,
            // Each partial's peak level in this window, dB re a full-scale
            // sinusoid (the strongest bin within a third of the spacing).
            "partials": series.iter().map(|&f| {
                let half = (0.3 * f0).max(s.lobe_hz);
                let lo = s.bin(f - half);
                let hi = s.bin(f + half);
                let m = s.p[lo..=hi].iter().fold(0.0f64, |m, v| m.max(*v));
                super::r(db(m), 1)
            }).collect::<Vec<_>>(),
        }));
    }
    // The glide: partials 1-12 over time, cents re their frequency at 1.5 s.
    let mut glide = Vec::new();
    for n in 1..=12usize {
        let Some(&f) = hz
            .iter()
            .filter(|&&f| (f / f0 - n as f64).abs() < 0.3)
            .min_by(|a, b| {
                (*a / f0 - n as f64)
                    .abs()
                    .total_cmp(&(*b / f0 - n as f64).abs())
            })
        else {
            continue;
        };
        let half = 0.35 * f0;
        let late = track_peak(sig, on, 1.5, 0.3, f, half);
        let mut row = Vec::new();
        for at in [0.01, 0.05, 0.1, 0.2, 0.4, 0.8] {
            if let (Some((x, _)), Some((y, _))) = (track_peak(sig, on, at, 0.3, f, half), late) {
                row.push(super::r(1200.0 * (x / y).log2(), 2));
            }
        }
        glide.push(json!({"n": n, "cents": row}));
    }
    json!({ "windows": out, "glide": glide })
}

/// What one window of a take holds besides its transverse partials: the
/// readings the bass fit and its scorecard columns share.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// Total power, 20 Hz-20 kHz, dB re a full-scale sinusoid.
    pub total_db: f64,
    /// Each asked-for partial's peak level, dB (the strongest bin within a
    /// third of the spacing).
    pub partial_db: Vec<f64>,
    /// Peaks off the partials above 300 Hz (10 dB over their unmasked
    /// surroundings): (Hz, dB re the total), strongest first.
    pub loose: Vec<(f64, f64)>,
    /// The energy off the partials per octave band ([`octave_edges`]),
    /// dB re full scale.
    pub between_db: Vec<f64>,
}

impl Window {
    /// The loose peaks' summed power within `lo..hi` Hz, dB re the total
    /// (-200 when there are none).
    pub fn loose_db(&self, lo: f64, hi: f64) -> f64 {
        let p: f64 = self
            .loose
            .iter()
            .filter(|(f, _)| *f >= lo && *f < hi)
            .map(|(_, d)| 10f64.powf(d / 10.0))
            .sum();
        if p > 0.0 {
            10.0 * p.log10()
        } else {
            -200.0
        }
    }
}

/// Read `from..to` seconds after frame `on`: `modes_hz` (every partial and
/// unison mode the take plays) masks the transverse partials, `partials_hz`
/// are the partials whose levels are read, `f0` the spacing.
pub fn window(
    sig: &Signal,
    on: usize,
    from: f64,
    to: f64,
    modes_hz: &[f64],
    partials_hz: &[f64],
    f0: f64,
) -> Window {
    let s = spectrum(sig, on, from, to, 2);
    let half = s.lobe_hz.max(1.0) * 1.1;
    let mask = s.mask(modes_hz, half);
    let total = s.band(20.0, 20000.0, None);
    let partial_db = partials_hz
        .iter()
        .map(|&f| {
            let h = (0.3 * f0).max(s.lobe_hz);
            let (lo, hi) = (s.bin((f - h).max(0.0)), s.bin(f + h));
            db(s.p[lo..=hi].iter().fold(0.0f64, |m, v| m.max(*v)))
        })
        .collect();
    let loose = loose_peaks(&s, &mask, 300.0, 12000.0, (3.0 * f0).max(60.0), 10.0)
        .into_iter()
        .map(|(f, p)| (f, db(p) - db(total)))
        .collect();
    let between_db = octave_edges()
        .iter()
        .map(|&(_, lo, hi)| db(s.band(lo, hi, Some((&mask, false)))))
        .collect();
    Window {
        total_db: db(total),
        partial_db,
        loose,
        between_db,
    }
}
