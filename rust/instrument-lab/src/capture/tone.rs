//! Tone: the long-term average spectrum of the sounding parts (Welch, 8192
//! Hann, both channels), in 1/6-octave bands as power density. The tilt is a
//! robust (Huber) line through it in dB per octave over the passband (white
//! is 0, pink is -3); the band edges are where the tilt-corrected spectrum
//! falls 3 and 12 dB below its 250 Hz - 2 kHz level for good (a low edge
//! also needs the spectrum itself to fall under its own midrange within 1.5
//! octaves of it, so a dark source's tilt extrapolated down does not invent
//! a bottom); resonances and
//! a head bump are local peaks of the tilt-corrected spectrum against its
//! flanks 1.5 octaves away, away from every partial the notes play. A low
//! edge less than an octave above the lowest note's fundamental is that
//! note's range, not a cut, and is not reported. An edge the hiss shares is
//! the recording chain's (higher confidence); one only the music has may be
//! the instrument's own darkness. The confidence follows the seconds of
//! sound, the tilt fit's residual and whether the hiss confirms the edge.
use super::dsp::{db, hann, line_fit, median, Fft};
use super::noise::NoiseFloor;
use super::{Issue, Signal};

#[derive(Clone, Debug)]
pub struct Resonance {
    pub hz: f64,
    pub gain_db: f64,
    pub q: f64,
    pub kind: &'static str,
}
#[derive(Clone, Debug)]
pub struct Tone {
    /// (centre Hz, power density dB re full scale per Hz), 1/6 octave.
    pub ltas: Vec<(f64, f64)>,
    pub tilt_db_per_octave: f64,
    pub low_3db: Option<f64>,
    pub low_12db: Option<f64>,
    pub high_3db: Option<f64>,
    pub high_12db: Option<f64>,
    /// The top of the spectrum is the file's Nyquist, not a filter.
    pub limited_by_rate: bool,
    /// The hiss shows the same high edge (within 1/3 octave).
    pub edge_in_noise: bool,
    pub resonances: Vec<Resonance>,
    pub centroid_hz: f64,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}

const SIXTH: f64 = 1.122_462_048_309_373; // 2^(1/6)

fn bands(psd: &[f64], bin: f64, top: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut c = 20.0 * SIXTH.sqrt();
    while c * SIXTH.sqrt() <= top {
        let (lo, hi) = (c / SIXTH.sqrt(), c * SIXTH.sqrt());
        let ks: Vec<usize> = (0..psd.len())
            .filter(|k| {
                let f = *k as f64 * bin;
                f >= lo && f < hi
            })
            .collect();
        let v = if ks.is_empty() {
            psd[((c / bin).round() as usize).min(psd.len() - 1)]
        } else {
            ks.iter().map(|&k| psd[k]).sum::<f64>() / ks.len() as f64
        };
        out.push((c, db(v / bin)));
        c *= SIXTH;
    }
    out
}

/// Robust line through (log2 f, dB) for bands within [lo, hi].
fn tilt_fit(b: &[(f64, f64)], lo: f64, hi: f64) -> (f64, f64) {
    let pts: Vec<(f64, f64)> = b
        .iter()
        .filter(|(f, _)| *f >= lo && *f <= hi)
        .map(|(f, v)| ((f / 1000.0).log2(), *v))
        .collect();
    if pts.len() < 3 {
        return (f64::NAN, f64::NAN);
    }
    let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
    let (mut m, mut c, _) = line_fit(&xs, &ys);
    for _ in 0..6 {
        // Huber weights at 3 dB.
        let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (x, y) in &pts {
            let r = (y - (m * x + c)).abs();
            let w = if r <= 3.0 { 1.0 } else { 3.0 / r };
            sw += w;
            sx += w * x;
            sy += w * y;
            sxx += w * x * x;
            sxy += w * x * y;
        }
        let d = sw * sxx - sx * sx;
        if d.abs() < 1e-12 {
            break;
        }
        m = (sw * sxy - sx * sy) / d;
        c = (sy - m * sx) / sw;
    }
    (m, c)
}

/// The final crossings of `ref - drop` from the top and the bottom.
fn edges(res: &[(f64, f64)], reference: f64, drop: f64) -> (Option<f64>, Option<f64>) {
    let target = reference - drop;
    let cross = |a: (f64, f64), b: (f64, f64)| {
        // Log-frequency interpolation of where the level crosses target.
        let t = ((target - a.1) / (b.1 - a.1)).clamp(0.0, 1.0);
        (a.0.ln() + t * (b.0.ln() - a.0.ln())).exp()
    };
    let mid = res
        .iter()
        .position(|(f, _)| *f >= 1000.0)
        .unwrap_or(res.len() / 2);
    let high = (mid..res.len())
        .rev()
        .find(|&i| res[i].1 >= target)
        .and_then(|i| (i + 1 < res.len()).then(|| cross(res[i], res[i + 1])));
    let low = (0..=mid)
        .find(|&i| res[i].1 >= target)
        .and_then(|i| (i > 0).then(|| cross(res[i], res[i - 1])));
    (low, high)
}

/// `partial_hz`: every partial the notes play; `lowest_hz`: the lowest
/// fundamental (infinite when there are no notes).
pub fn analyze(sig: &Signal, noise: &NoiseFloor, partial_hz: &[f64], lowest_hz: f64) -> Tone {
    let rate = sig.rate;
    let n = 8192;
    let fft = Fft::new(n);
    let w = hann(n);
    let wsum2: f64 = w.iter().map(|v| v * v).sum();
    let floor = if noise.measured {
        10f64.powf((noise.level_db + 10.0) / 10.0)
    } else {
        0.0
    };
    let mut psd = vec![0.0; n / 2 + 1];
    let mut count = 0;
    let mut s = 0;
    while s + n <= sig.mono.len() {
        let mut frame = vec![0.0; n / 2 + 1];
        let mut power = 0.0;
        for ch in [&sig.left, &sig.right] {
            let p = fft.power(&ch[s..s + n], &w);
            for (k, v) in p.iter().enumerate() {
                let ms = 2.0 * v / (n as f64 * wsum2) * 0.5;
                frame[k] += ms;
                power += ms;
            }
        }
        if power > floor {
            for (a, b) in psd.iter_mut().zip(&frame) {
                *a += b;
            }
            count += 1;
        }
        s += n / 2;
    }
    let mut issues = Vec::new();
    let top = (0.95 * sig.nyquist).min(20000.0);
    if count == 0 {
        issues.push(Issue::new(
            "attitude.tone",
            "the recording is too short or too quiet for a long-term spectrum",
        ));
        return Tone {
            ltas: Vec::new(),
            tilt_db_per_octave: f64::NAN,
            low_3db: None,
            low_12db: None,
            high_3db: None,
            high_12db: None,
            limited_by_rate: false,
            edge_in_noise: false,
            resonances: Vec::new(),
            centroid_hz: f64::NAN,
            confidence: 0.0,
            issues,
        };
    }
    for v in psd.iter_mut() {
        *v /= count as f64;
    }
    let bin = rate / n as f64;
    let ltas = bands(&psd, bin, top);
    let centroid = {
        let (mut a, mut b) = (0.0, 0.0);
        for (k, v) in psd.iter().enumerate() {
            a += k as f64 * bin * v;
            b += v;
        }
        a / b.max(1e-300)
    };
    let (mut lo, mut hi) = (150.0, 5000.0f64.min(top));
    let mut fit = tilt_fit(&ltas, lo, hi);
    let mut res: Vec<(f64, f64)> = Vec::new();
    let mut reference = 0.0;
    let mut e3 = (None, None);
    for _ in 0..3 {
        res = ltas
            .iter()
            .map(|(f, v)| (*f, v - (fit.0 * (f / 1000.0).log2() + fit.1)))
            .collect();
        let mids: Vec<f64> = res
            .iter()
            .filter(|(f, _)| (250.0..=2000.0).contains(f))
            .map(|r| r.1)
            .collect();
        reference = median(&mids);
        e3 = edges(&res, reference, 3.0);
        lo = e3.0.map_or(150.0, |f| (2.0 * f).max(150.0));
        hi = e3.1.map_or(5000.0f64.min(top), |f| (f / 1.5).min(5000.0));
        if hi <= lo * 2.0 {
            break;
        }
        fit = tilt_fit(&ltas, lo, hi);
    }
    let mut e12 = edges(&res, reference, 12.0);
    // A cut takes level away: the spectrum itself must fall 3 dB under its
    // own midrange near the edge, within an octave and a half (a pink
    // tilt moves a 12 dB/octave cut's raw drop about an octave down), not
    // only under a tilt
    // line extrapolated down (a dark source's bass stands above its
    // midrange however steep its tilt).
    let raw_reference = median(
        &ltas
            .iter()
            .filter(|(f, _)| (250.0..=2000.0).contains(f))
            .map(|r| r.1)
            .collect::<Vec<_>>(),
    );
    if let Some(l) = e3.0 {
        let raw = edges(&ltas, raw_reference, 3.0).0;
        if raw.is_none_or(|r| (l / r).log2().abs() > 1.5) {
            issues.push(Issue::new(
                "attitude.tone.low_edge",
                format!(
                    "the bottom falls from {l:.0} Hz only against the tilt, not under the midrange's own level: no low cut"
                ),
            ));
            e3.0 = None;
            e12.0 = None;
        }
    }
    // A low edge within an octave of the lowest note is that note's own
    // range (its fundamental, or a weak one under its harmonics).
    if lowest_hz.is_finite() && e3.0.is_some_and(|l| l < 2.0 * lowest_hz) {
        issues.push(Issue::new(
            "attitude.tone.low_edge",
            format!(
                "the lowest note is {lowest_hz:.0} Hz, so the music has nothing far enough below its own range to show a low cut"
            ),
        ));
        e3.0 = None;
        e12.0 = None;
    }
    let limited_by_rate = e3.1.is_none() && sig.nyquist < 20000.0;
    // The hiss's own high edge.
    let edge_in_noise = noise.measured && noise.clean && noise.hiss.present && {
        let nb = bands(&noise.psd, rate / super::noise::FRAME as f64, top);
        let nfit = tilt_fit(&nb, 300.0, 3000.0);
        let nres: Vec<(f64, f64)> = nb
            .iter()
            .map(|(f, v)| (*f, v - (nfit.0 * (f / 1000.0).log2() + nfit.1)))
            .collect();
        let nref = median(
            &nres
                .iter()
                .filter(|(f, _)| (300.0..=3000.0).contains(f))
                .map(|r| r.1)
                .collect::<Vec<_>>(),
        );
        match (edges(&nres, nref, 3.0).1, e3.1) {
            (Some(a), Some(b)) => (a / b).log2().abs() < 1.0 / 3.0,
            _ => false,
        }
    };
    // Resonances.
    let level_at = |f: f64| -> f64 {
        let i = res
            .iter()
            .position(|(c, _)| *c >= f)
            .unwrap_or(res.len() - 1);
        if i == 0 {
            return res[0].1;
        }
        let (a, b) = (res[i - 1], res[i]);
        let t = ((f.ln() - a.0.ln()) / (b.0.ln() - a.0.ln())).clamp(0.0, 1.0);
        a.1 + t * (b.1 - a.1)
    };
    let mut resonances = Vec::new();
    for i in 2..res.len().saturating_sub(2) {
        let (f, v) = res[i];
        if f < 30.0 || f > top / 2.0 {
            continue;
        }
        if v < res[i - 1].1 || v < res[i + 1].1 {
            continue;
        }
        // A band holding a played partial peaks with it: not a resonance.
        if partial_hz.iter().any(|p| (f / p).log2().abs() < 1.0 / 6.0) {
            continue;
        }
        let flank = 0.5 * (level_at(f / 2f64.powf(1.5)) + level_at(f * 2f64.powf(1.5)));
        let gain = v - flank;
        if gain < 2.5 {
            continue;
        }
        // Half-gain width.
        let half = flank + gain / 2.0;
        let mut a = f;
        while a > 20.0 && level_at(a) > half {
            a /= 2f64.powf(1.0 / 48.0);
        }
        let mut b = f;
        while b < top && level_at(b) > half {
            b *= 2f64.powf(1.0 / 48.0);
        }
        let octaves = (b / a).log2().max(0.05);
        let q = 2f64.powf(octaves).sqrt() / (2f64.powf(octaves) - 1.0);
        resonances.push(Resonance {
            hz: f,
            gain_db: gain,
            q,
            kind: if f <= 200.0 { "head_bump" } else { "resonance" },
        });
    }
    resonances.sort_by(|a, b| b.gain_db.total_cmp(&a.gain_db));
    resonances.truncate(4);
    // How sure: the long-term spectrum settles over some seconds of sound
    // (8192-point frames at half overlap), the tilt line fits it within a
    // few dB, and an edge the hiss shares is the chain's.
    let seconds = count as f64 * (n / 2) as f64 / rate;
    let scatter = {
        let pts: Vec<f64> = ltas
            .iter()
            .filter(|(f, _)| *f >= lo && *f <= hi)
            .map(|(f, v)| v - (fit.0 * (f / 1000.0).log2() + fit.1))
            .collect();
        if pts.is_empty() {
            f64::INFINITY
        } else {
            (pts.iter().map(|r| r * r).sum::<f64>() / pts.len() as f64).sqrt()
        }
    };
    let confidence = ((seconds / 5.0).min(1.0)
        * (1.0 - scatter / 10.0).clamp(0.0, 1.0)
        * if edge_in_noise { 0.95 } else { 0.75 })
    .clamp(0.0, 0.95);
    Tone {
        ltas,
        tilt_db_per_octave: fit.0,
        low_3db: e3.0,
        low_12db: e12.0,
        high_3db: e3.1,
        high_12db: e12.1,
        limited_by_rate,
        edge_in_noise,
        resonances,
        centroid_hz: centroid,
        confidence,
        issues,
    }
}
