//! The noise floor: the quietest 43 ms frames (within 3 dB of the 2nd
//! percentile, digital silence excluded) give the level and spectrum; a
//! long Welch spectrum over the quiet stretches finds mains hum (50 or 60 Hz
//! and harmonics, chosen by the harmonics only one family has); the rest is
//! hiss, with its spectral tilt and colour. Crackle is counted separately as
//! isolated impulses in the high band, away from note attacks. Levels are
//! mean-square averages over both channels within 20 Hz - 20 kHz (or the
//! file's Nyquist), so they do not depend on the sample rate.
use super::dsp::{db, hann, median, quantile, Biquad, Fft};
use super::onsets::Event;
use super::{Issue, Signal};

pub const FRAME: usize = 2048;
pub const HOP: usize = 1024;

#[derive(Clone, Debug)]
pub struct Hum {
    pub mains_hz: f64,
    pub fundamental_hz: f64,
    pub level_db: f64,
    /// The lines' mean height over the noise between them (dB).
    pub prominence_db: f64,
    /// (harmonic number, Hz, level dBFS)
    pub harmonics: Vec<(usize, f64, f64)>,
}
#[derive(Clone, Debug)]
pub struct Hiss {
    pub present: bool,
    pub level_db: f64,
    /// PSD slope (dB per octave): white 0, pink -3.
    pub tilt_db_per_octave: f64,
    pub color: &'static str,
}
#[derive(Clone, Debug, Default)]
pub struct Crackle {
    pub present: bool,
    pub count: usize,
    pub per_second: f64,
    pub level_db: f64,
}
#[derive(Clone, Debug)]
pub struct NoiseFloor {
    pub measured: bool,
    /// The quiet frames are noise, not music (no tonal peaks beyond hum).
    pub clean: bool,
    pub seconds: f64,
    pub level_db: f64,
    pub quiet: Vec<(f64, f64)>,
    /// 1/3-octave bands: (centre Hz, band level dBFS).
    pub bands: Vec<(f64, f64)>,
    /// Mean-square power per bin of a 2048-point Hann frame (one-sided),
    /// each bin's median over the quiet frames (corrected to a mean).
    pub psd: Vec<f64>,
    pub hiss: Hiss,
    pub hum: Option<Hum>,
    pub crackle: Crackle,
    pub digital_silence_seconds: f64,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}
impl NoiseFloor {
    /// The noise power within `[lo, hi]` Hz (mean square).
    pub fn band_power(&self, rate: f64, lo: f64, hi: f64) -> f64 {
        let bin = rate / FRAME as f64;
        self.psd
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                let f = *k as f64 * bin;
                f >= lo && f < hi
            })
            .map(|(_, p)| p)
            .sum()
    }
}

/// Third-octave centres from 25 Hz to 20 kHz.
pub fn third_octaves() -> Vec<f64> {
    (-16..=13)
        .map(|i| 1000.0 * 2f64.powf(i as f64 / 3.0))
        .collect()
}

/// One-sided mean-square power per bin of `x` (Hann, `n` points).
fn frame_power(fft: &Fft, w: &[f64], wsum2: f64, x: &[f64]) -> Vec<f64> {
    let n = fft.len();
    let p = fft.power(x, w);
    p.iter()
        .enumerate()
        .map(|(k, v)| v * if k == 0 || k == n / 2 { 1.0 } else { 2.0 } / (n as f64 * wsum2))
        .collect()
}

pub fn measure(sig: &Signal) -> NoiseFloor {
    let rate = sig.rate;
    let fft = Fft::new(FRAME);
    let w = hann(FRAME);
    let wsum2: f64 = w.iter().map(|v| v * v).sum();
    let bin = rate / FRAME as f64;
    let top = sig.nyquist.min(20000.0);
    let (k_lo, k_hi) = ((20.0 / bin).ceil() as usize, (top / bin).floor() as usize);
    let frames = if sig.mono.len() >= FRAME {
        (sig.mono.len() - FRAME) / HOP + 1
    } else {
        0
    };
    let spectrum = |n: usize| -> Vec<f64> {
        let a = n * HOP;
        let pl = frame_power(&fft, &w, wsum2, &sig.left[a..a + FRAME]);
        if !sig.stereo {
            return pl;
        }
        let pr = frame_power(&fft, &w, wsum2, &sig.right[a..a + FRAME]);
        pl.iter().zip(&pr).map(|(a, b)| 0.5 * (a + b)).collect()
    };
    let powers: Vec<f64> = (0..frames)
        .map(|n| {
            let p = spectrum(n);
            p[k_lo..=k_hi.min(p.len() - 1)].iter().sum::<f64>()
        })
        .collect();
    let silent = powers.iter().filter(|p| **p < 1e-15).count();
    let digital_silence_seconds = silent as f64 * HOP as f64 / rate;
    let live: Vec<f64> = powers.iter().copied().filter(|p| *p >= 1e-15).collect();
    let mut issues = Vec::new();
    let empty = || Hiss {
        present: false,
        level_db: f64::NEG_INFINITY,
        tilt_db_per_octave: f64::NAN,
        color: "none",
    };
    let unmeasured = |why: &str| NoiseFloor {
        measured: false,
        clean: false,
        seconds: 0.0,
        level_db: f64::NEG_INFINITY,
        quiet: Vec::new(),
        bands: Vec::new(),
        psd: vec![0.0; FRAME / 2 + 1],
        hiss: empty(),
        hum: None,
        crackle: Crackle::default(),
        digital_silence_seconds,
        confidence: 0.0,
        issues: vec![Issue::new("noise_floor", why)],
    };
    if live.len() < 8 {
        return unmeasured(if frames >= 8 {
            "the recording is digital silence between sounds, so it has no noise floor"
        } else {
            "the recording is too short to find a quiet stretch"
        });
    }
    // The quietest 2 % sets the reference (a short silence in a long
    // take is enough), and every frame within 3 dB of it counts; at least
    // the eight quietest frames.
    let q = quantile(&live, 0.02);
    let mut chosen: Vec<usize> = (0..frames)
        .filter(|&n| powers[n] >= 1e-15 && powers[n] <= 2.0 * q)
        .collect();
    if chosen.len() < 8 {
        let mut order: Vec<usize> = (0..frames).filter(|&n| powers[n] >= 1e-15).collect();
        order.sort_by(|&a, &b| powers[a].total_cmp(&powers[b]));
        order.truncate(8);
        order.sort();
        chosen = order;
    }
    let mut psd = vec![0.0; FRAME / 2 + 1];
    let spectra: Vec<Vec<f64>> = chosen.iter().map(|&n| spectrum(n)).collect();
    for sp in &spectra {
        for (a, b) in psd.iter_mut().zip(sp) {
            *a += b / chosen.len() as f64;
        }
    }
    // The hiss, robust to clicks and lines: each bin's median over the
    // frames (a noise bin's power is exponential, median = ln 2 x mean),
    // then a running median over +-12 bins.
    let per_bin: Vec<f64> = (0..psd.len())
        .map(|k| {
            median(&spectra.iter().map(|sp| sp[k]).collect::<Vec<_>>()) / std::f64::consts::LN_2
        })
        .collect();
    let smooth_hiss: Vec<f64> = (0..per_bin.len())
        .map(|k| median(&per_bin[k.saturating_sub(12)..(k + 13).min(per_bin.len())]))
        .collect();
    let level = psd[k_lo..=k_hi.min(psd.len() - 1)].iter().sum::<f64>();
    // Quiet intervals (seconds) from contiguous chosen frames.
    let mut quiet: Vec<(f64, f64)> = Vec::new();
    for &n in &chosen {
        let (a, b) = ((n * HOP) as f64 / rate, (n * HOP + FRAME) as f64 / rate);
        match quiet.last_mut() {
            Some(last) if a <= last.1 => last.1 = b,
            _ => quiet.push((a, b)),
        }
    }
    let seconds = chosen.len() as f64 * HOP as f64 / rate;
    // A digitally padded note can leave *only* sounding frames once
    // exact zeros have been excluded. With no stable bed to establish
    // noise, a loud group of short frames from a falling note can pass
    // as mains harmonics. Using it would both cut the sample prematurely
    // and synthesize the note's partials again as hiss and hum.
    let loudest = live.iter().copied().fold(0.0, f64::max);
    if digital_silence_seconds >= 0.1 && seconds < 0.3 && db(loudest) - db(level) < 24.0 {
        return unmeasured("the short quiet passages outside digital silence are too close to the music's level to isolate a noise floor");
    }
    let bands: Vec<(f64, f64)> = third_octaves()
        .into_iter()
        .filter(|c| c * 2f64.powf(1.0 / 6.0) <= top)
        .map(|c| {
            let (lo, hi) = (c / 2f64.powf(1.0 / 6.0), c * 2f64.powf(1.0 / 6.0));
            let p: f64 = per_bin
                .iter()
                .enumerate()
                .filter(|(k, _)| {
                    let f = *k as f64 * bin;
                    f >= lo && f < hi
                })
                .map(|(_, v)| v)
                .sum();
            (c, db(p))
        })
        .collect();
    let hum = find_hum(sig, &quiet);
    // Below 1 kHz hum harmonics crowd the bins, so the hiss there follows
    // the line through 1-10 kHz.
    let (fx, fy): (Vec<f64>, Vec<f64>) = (0..smooth_hiss.len())
        .filter(|&k| {
            let f = k as f64 * bin;
            f >= 1000.0 && f <= (0.8 * sig.nyquist).min(10000.0)
        })
        .map(|k| ((k as f64 * bin / 1000.0).log2(), db(smooth_hiss[k])))
        .unzip();
    let (m, c, _) = super::dsp::line_fit(&fx, &fy);
    let hiss_power = (k_lo..=k_hi.min(smooth_hiss.len() - 1))
        .map(|k| {
            let f = k as f64 * bin;
            if f < 1000.0 && m.is_finite() {
                10f64.powf((m * (f / 1000.0).log2() + c) / 10.0)
            } else {
                smooth_hiss[k]
            }
        })
        .sum::<f64>()
        .min(level);
    // Tonal content beyond hum: power in narrow peaks of the 2048 spectrum.
    let psd_db: Vec<f64> = psd.iter().map(|v| db(*v)).collect();
    let hum_bin = |k: usize| {
        hum.as_ref().is_some_and(|h| {
            h.harmonics
                .iter()
                .any(|(_, hz, _)| ((k as f64 * bin) - hz).abs() < 3.0 * bin)
        })
    };
    let k_tonal_lo = ((60.0 / bin) as usize).max(k_lo);
    let mut tonal = 0.0;
    for k in k_tonal_lo..k_hi.min(psd.len() - 21) {
        let around = median(&psd_db[k.saturating_sub(20)..k + 21]);
        if psd_db[k] > around + 15.0 && !hum_bin(k) {
            tonal += psd[k];
        }
    }
    // Noise holds its level; a note's tail keeps falling. The longest quiet
    // stretch must not fall faster than 4 dB per second.
    let steady = quiet
        .iter()
        .filter(|(a, b)| b - a >= 0.3)
        .max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))
        .is_none_or(|&(a, b)| {
            let (xs, ys): (Vec<f64>, Vec<f64>) = chosen
                .iter()
                .map(|&n| ((n * HOP) as f64 / rate, db(powers[n])))
                .filter(|(t, _)| *t >= a && *t + FRAME as f64 / rate <= b + 1e-9)
                .unzip();
            xs.len() < 5 || super::dsp::line_fit(&xs, &ys).0.abs() <= 4.0
        });
    let clean = tonal < 0.25 * hiss_power && steady;
    // Hum read on a note's tail may be the note's own partials.
    let hum = if clean { hum } else { None };
    // PSD tilt from third-octave band densities.
    let fit_lo = if hum.is_some() { 1000.0 } else { 200.0 };
    let fit_hi = (0.8 * sig.nyquist).min(10000.0);
    let (xs, ys): (Vec<f64>, Vec<f64>) = bands
        .iter()
        .filter(|(c, _)| *c >= fit_lo && *c <= fit_hi)
        .map(|(c, l)| {
            let width = c * (2f64.powf(1.0 / 6.0) - 2f64.powf(-1.0 / 6.0));
            ((c / 1000.0).log2(), l - 10.0 * width.log10())
        })
        .unzip();
    let tilt = super::dsp::line_fit(&xs, &ys).0;
    let color = if !tilt.is_finite() {
        "unknown"
    } else if tilt > 1.25 {
        "bright"
    } else if tilt > -1.25 {
        "white"
    } else if tilt > -4.75 {
        "pink"
    } else {
        "dark"
    };
    let hiss_db = db(hiss_power);
    if !clean {
        issues.push(Issue::new(
            "noise_floor",
            "no stretch of the recording is free of notes, so the noise floor is an upper bound",
        ));
    }
    if seconds < 0.3 {
        issues.push(Issue::new(
            "noise_floor",
            "less than 0.3 s of quiet: the noise floor estimate is rough",
        ));
    }
    let confidence = (if clean { 0.9 } else { 0.35 }) * (seconds / 0.5).min(1.0);
    NoiseFloor {
        measured: true,
        clean,
        seconds,
        level_db: db(level),
        quiet,
        bands,
        // Per-bin medians: clicks do not lift the spectrum.
        psd: per_bin,
        hiss: Hiss {
            present: hiss_db > -100.0,
            level_db: hiss_db,
            tilt_db_per_octave: tilt,
            color,
        },
        hum,
        crackle: Crackle::default(),
        digital_silence_seconds,
        confidence,
        issues,
    }
}

/// Mains hum on a long Welch spectrum over the quiet stretches.
fn find_hum(sig: &Signal, quiet: &[(f64, f64)]) -> Option<Hum> {
    let rate = sig.rate;
    let longest = quiet
        .iter()
        .map(|(a, b)| ((b - a) * rate) as usize)
        .max()
        .unwrap_or(0);
    if longest < 8192 {
        return None;
    }
    let n = (1usize << (usize::BITS - 1 - longest.leading_zeros())).min(32768);
    let fft = Fft::new(n);
    let w = hann(n);
    let wsum2: f64 = w.iter().map(|v| v * v).sum();
    let mut psd = vec![0.0; n / 2 + 1];
    let mut count = 0usize;
    for (a, b) in quiet {
        let (a, b) = (
            (a * rate) as usize,
            ((b * rate) as usize).min(sig.mono.len()),
        );
        let mut s = a;
        while s + n <= b {
            for ch in [&sig.left, &sig.right] {
                let p = frame_power(&fft, &w, wsum2, &ch[s..s + n]);
                for (x, y) in psd.iter_mut().zip(&p) {
                    *x += y;
                }
                count += 1;
            }
            s += n / 2;
        }
    }
    if count == 0 {
        return None;
    }
    for v in psd.iter_mut() {
        *v /= count as f64;
    }
    let bin = rate / n as f64;
    let pdb: Vec<f64> = psd.iter().map(|v| db(*v)).collect();
    let line = |hz: f64| -> Option<(f64, f64, f64)> {
        // (Hz, prominence dB, line power)
        let lo = ((hz * 0.99 - 1.5 * bin) / bin).floor().max(1.0) as usize;
        let hi = (((hz * 1.01 + 1.5 * bin) / bin).ceil() as usize).min(psd.len() - 2);
        let k = (lo..=hi).max_by(|&i, &j| pdb[i].total_cmp(&pdb[j]))?;
        let reach = ((60.0 / bin) as usize).max(8);
        let around: Vec<f64> = (k.saturating_sub(reach)..(k + reach + 1).min(psd.len()))
            .filter(|&j| j + 4 < k || j > k + 4)
            .map(|j| psd[j])
            .collect();
        let base = median(&around);
        let prominence = pdb[k] - db(base);
        let (p, _) = super::dsp::parabolic(&pdb, k);
        let power: f64 = (k.saturating_sub(4)..=(k + 4).min(psd.len() - 1))
            .map(|j| psd[j] - base)
            .sum();
        Some(((k as f64 + p) * bin, prominence, power.max(0.0)))
    };
    let family = |f: f64| -> (usize, f64, Vec<(usize, f64, f64)>) {
        let mut unique = 0;
        let mut score = 0.0;
        let mut lines = Vec::new();
        for k in 1..=12 {
            let hz = k as f64 * f;
            if hz > sig.nyquist * 0.9 {
                break;
            }
            if let Some((at, prom, power)) = line(hz) {
                if prom >= 10.0 {
                    let shared = if f == 50.0 { k % 6 == 0 } else { k % 5 == 0 };
                    if !shared {
                        unique += 1;
                    }
                    score += prom;
                    lines.push((k, at, power));
                }
            }
        }
        (unique, score, lines)
    };
    let fifty = family(50.0);
    let sixty = family(60.0);
    let (mains, (unique, score, lines)) = if (sixty.0, sixty.1) > (fifty.0, fifty.1) {
        (60.0, sixty)
    } else {
        (50.0, fifty)
    };
    if unique == 0 || lines.len() < 2 && lines.iter().all(|l| db(l.2) < -90.0) {
        return None;
    }
    let total: f64 = lines.iter().map(|l| l.2).sum();
    let fundamental = lines
        .iter()
        .map(|(k, hz, p)| hz / *k as f64 * p)
        .sum::<f64>()
        / total.max(1e-300);
    Some(Hum {
        mains_hz: mains,
        fundamental_hz: fundamental,
        level_db: db(total),
        prominence_db: score / lines.len().max(1) as f64,
        harmonics: lines.iter().map(|(k, hz, p)| (*k, *hz, db(*p))).collect(),
    })
}

/// Count crackle: impulses in the band above 3 kHz that stand far above the
/// local level and last under 1.5 ms, at least 40 ms from any note attack.
pub fn crackle(sig: &Signal, events: &[Event]) -> Crackle {
    let rate = sig.rate;
    let hp = |x: &[f64]| {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let a = Biquad::highpass(rate, 3000.0, q).run(x);
        Biquad::highpass(rate, 3000.0, q).run(&a)
    };
    let l = hp(&sig.left);
    let r = if sig.stereo {
        hp(&sig.right)
    } else {
        l.clone()
    };
    let x: Vec<f64> = l
        .iter()
        .zip(&r)
        .map(|(a, b)| a.abs().max(b.abs()))
        .collect();
    let block = (0.002 * rate) as usize;
    let blocks = x.len() / block;
    if blocks < 30 {
        return Crackle::default();
    }
    let rms: Vec<f64> = (0..blocks)
        .map(|i| {
            let s = &x[i * block..(i + 1) * block];
            (s.iter().map(|v| v * v).sum::<f64>() / block as f64).sqrt()
        })
        .collect();
    let scale: Vec<f64> = (0..blocks)
        .map(|i| median(&rms[i.saturating_sub(10)..(i + 11).min(blocks)]).max(1e-9))
        .collect();
    let near_attack = |t: f64| {
        events
            .iter()
            .any(|e| t > e.rise - 0.04 && t < e.attacks.last().copied().unwrap_or(e.onset) + 0.06)
    };
    let mut clicks: Vec<f64> = Vec::new();
    let mut last = -1.0;
    let max_wide = (0.0015 * rate) as usize;
    let reach = (0.003 * rate) as usize;
    let mut i = 0;
    while i < blocks * block {
        let s = scale[i / block];
        if x[i] > 8.0 * s {
            let t = i as f64 / rate;
            let a = i.saturating_sub(reach);
            let b = (i + reach).min(x.len());
            let wide = x[a..b].iter().filter(|v| **v > 4.0 * s).count();
            let peak = x[a..b].iter().copied().fold(0.0, f64::max);
            if wide <= max_wide && !near_attack(t) && t - last > 0.005 {
                clicks.push(peak);
                last = t;
            }
            i = b;
            continue;
        }
        i += 1;
    }
    let seconds = sig.mono.len() as f64 / rate;
    let per_second = clicks.len() as f64 / seconds.max(1e-9);
    Crackle {
        present: clicks.len() >= 3 && per_second >= 0.3,
        count: clicks.len(),
        per_second,
        level_db: if clicks.is_empty() {
            f64::NEG_INFINITY
        } else {
            20.0 * median(&clicks).log10()
        },
    }
}
