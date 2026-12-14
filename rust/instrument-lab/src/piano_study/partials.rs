//! The partial series of a struck string and each partial's life.
//!
//! **Series.** One long Hann window (up to 1.37 s, starting 30 ms after
//! the onset, zero-padded 4x, both channels' powers summed so an
//! out-of-phase pair does not cancel) is searched for peaks along
//! `f_n = n f0 sqrt(1 + B n^2)`. The search starts at the equal-tempered
//! pitch with a typical B for the key, takes partials 1-6, fits, and widens
//! (12, 20, 32 ... 100 partials) while partials keep being found, refitting
//! each time; a peak counts when it stands 10 dB over the median of its
//! surroundings, and a fitted outlier (over 3 MADs) is dropped. The fit is
//! a Gauss-Newton least squares in cents on (f0, B), each peak weighted by
//! its strength (full weight within 40 dB of the strongest). B counts as
//! measured with five or more partials within 50 dB of the strongest.
//!
//! **Envelopes.** An STFT long enough to split neighbouring partials
//! (window `max(1024, 4 fs / f0)` samples, 5 ms hop) reads each partial's
//! level frame by frame at its measured frequency. Each envelope is fitted,
//! on 20 ms points from its peak to where it is last 10 dB above its own
//! minimum (the noise, or the file's end), by one line and by two joined
//! lines (a grid of knees); two-stage when the two lines leave under 60 %
//! of the one line's error, the first is at least 1.5x steeper, the first
//! stage drops 6 dB or more and the second lasts 0.5 s or more. What the
//! decay fit leaves is searched for one sinusoid (0.1-10 Hz, at least 1.5
//! cycles in the span): a beat when it explains a quarter of the residual's
//! variance and swings 3 dB or more peak to peak.
use super::{db, median, nominal_hz, peak, Signal, Stft};
use rustfft::num_complex::Complex;

/// A partial found in the long spectrum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub n: usize,
    pub hz: f64,
    /// Power re a full-scale sinusoid, dB.
    pub db: f64,
    /// Distance from the fitted series, cents.
    pub cents: f64,
    /// Whether the fit used it (outliers, over 3 MADs and 3 cents off the
    /// series, are measured and subtracted but not fitted).
    pub used: bool,
}

/// The fitted series.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub f0: f64,
    pub b: f64,
    /// f0 against equal temperament (A4 = 440), cents.
    pub cents_vs_et: f64,
    pub peaks: Vec<Peak>,
    /// RMS distance of the used peaks from the fit, cents.
    pub rms_cents: f64,
    /// Highest partial number searched.
    pub searched: usize,
    /// Whether B is measured: at least 5 used partials within 50 dB of the
    /// strongest. Under that (the top octave and a half) the fitted B is
    /// the prior bent by two or three partials, and is not reported.
    pub b_measured: bool,
}
impl Series {
    pub fn hz(&self, n: usize) -> f64 {
        let n = n as f64;
        n * self.f0 * (1.0 + self.b * n * n).sqrt()
    }
    /// The measured frequency of partial `n` if it was found, else the fit's.
    pub fn measured_hz(&self, n: usize) -> f64 {
        self.peaks
            .iter()
            .find(|p| p.n == n)
            .map_or_else(|| self.hz(n), |p| p.hz)
    }
}

/// A typical B for a key (published grand-piano curves), for the first
/// search only: about 2.5e-4 at A0, 1e-4 near E2, rising to 1.5e-2 at C8.
pub fn prior_b(midi: f64) -> f64 {
    let points = [
        (21.0, 2.5e-4),
        (40.0, 1.0e-4),
        (60.0, 3.0e-4),
        (72.0, 8.0e-4),
        (84.0, 2.7e-3),
        (96.0, 6.0e-3),
        (108.0, 1.5e-2),
    ];
    if midi <= points[0].0 {
        return points[0].1;
    }
    for w in points.windows(2) {
        let ((m0, b0), (m1, b1)): ((f64, f64), (f64, f64)) = (w[0], w[1]);
        if midi <= m1 {
            let t = (midi - m0) / (m1 - m0);
            return (b0.ln() + t * (b1.ln() - b0.ln())).exp();
        }
    }
    points[points.len() - 1].1
}

fn fit(peaks: &[Peak], f0: f64, b: f64) -> (f64, f64) {
    // Gauss-Newton on r_n = 1200 log2(f_n / (n f0 sqrt(1 + B n^2))).
    let k = 1200.0 / std::f64::consts::LN_2;
    let (mut lf, mut b) = (f0.ln(), b.max(0.0));
    for _ in 0..8 {
        let (mut a11, mut a12, mut a22, mut g1, mut g2) = (0.0, 0.0, 0.0, 0.0, 0.0);
        // Weights: a peak's frequency is as precise as it is strong; peaks
        // more than 40 dB under the strongest count less, in proportion.
        let top = peaks.iter().map(|p| p.db).fold(f64::NEG_INFINITY, f64::max);
        for p in peaks {
            let w = 10f64.powf(((p.db - top + 40.0).min(0.0)) / 20.0);
            let n = p.n as f64;
            let model = lf + n.ln() + 0.5 * (1.0 + b * n * n).ln();
            let r = k * (p.hz.ln() - model);
            let j1 = -k;
            let j2 = -k * 0.5 * n * n / (1.0 + b * n * n);
            a11 += w * j1 * j1;
            a12 += w * j1 * j2;
            a22 += w * j2 * j2;
            g1 += w * j1 * r;
            g2 += w * j2 * r;
        }
        let det = a11 * a22 - a12 * a12;
        if det.abs() < 1e-30 {
            // One partial: f0 only.
            if a11 > 0.0 {
                lf -= g1 / a11;
            }
            break;
        }
        let d1 = (a22 * g1 - a12 * g2) / det;
        let d2 = (a11 * g2 - a12 * g1) / det;
        lf -= d1;
        b = (b - d2).max(0.0);
        if d1.abs() < 1e-9 && d2.abs() < 1e-12 {
            break;
        }
    }
    (lf.exp(), b)
}

fn cents(hz: f64, model: f64) -> f64 {
    1200.0 * (hz / model).log2()
}

/// Fit the partial series of the take.
pub fn series(sig: &Signal, onset: usize, end: usize, midi: f64) -> Series {
    let rate = sig.rate;
    let start = onset + (0.03 * rate) as usize;
    let available = end.saturating_sub(start);
    let mut n = 65536usize;
    while n > 4096 && n > available {
        n /= 2;
    }
    let stft = Stft::new(n, 4 * n);
    let (mut a, mut bb) = (Vec::new(), Vec::new());
    let p = stft.power(sig, start as isize, &mut a, &mut bb);
    let bin = stft.bin_hz(rate);
    let fmax = (0.45 * rate).min(20000.0);

    let nominal = nominal_hz(midi);
    let mut b = prior_b(midi);
    // Pitch first: the candidate within +-150 cents of the nominal pitch
    // whose first six predicted partials carry the most power.
    let mut f0 = nominal;
    let mut best = f64::NEG_INFINITY;
    for c in -150..=150 {
        let cand = nominal * 2f64.powf(f64::from(c) / 1200.0);
        let mut score = 0.0;
        for k in 1..=6usize {
            let hz = k as f64 * cand * (1.0 + b * (k * k) as f64).sqrt();
            if hz > fmax {
                break;
            }
            let centre = (hz / bin).round() as usize;
            let lo = centre.saturating_sub(2).max(1);
            let hi = (centre + 2).min(p.len() - 1);
            score += p[lo..=hi].iter().cloned().fold(0.0, f64::max);
        }
        if score > best {
            best = score;
            f0 = cand;
        }
    }
    let mut kept: Vec<Peak> = Vec::new();
    let mut searched = 0;
    for &limit in &[6usize, 12, 20, 32, 48, 64, 80, 100] {
        let mut found = Vec::new();
        let mut tried = 0;
        let mut new_found = 0;
        for k in 1..=limit {
            let predicted = k as f64 * f0 * (1.0 + b * (k * k) as f64).sqrt();
            if predicted > fmax {
                break;
            }
            tried += 1;
            let half = 0.15 * f0 + 3.0 * bin;
            let lo = ((predicted - half) / bin).floor().max(1.0) as usize;
            let hi = ((predicted + half) / bin).ceil() as usize;
            let Some((pos, power)) = peak(&p, lo, hi) else {
                continue;
            };
            // Surroundings: half a partial spacing either side.
            let slo = ((predicted - 0.5 * f0) / bin).floor().max(1.0) as usize;
            let shi = (((predicted + 0.5 * f0) / bin).ceil() as usize).min(p.len() - 1);
            let floor = median(&p[slo..=shi]);
            if db(power) - db(floor) < 10.0 {
                continue;
            }
            found.push(Peak {
                n: k,
                hz: pos * bin,
                db: db(power),
                cents: 0.0,
                used: true,
            });
            if k > searched {
                new_found += 1;
            }
        }
        let prev_searched = searched;
        searched = searched.max(limit.min(tried));
        if found.len() >= 2 {
            let (nf0, nb) = fit(&found, f0, b);
            // Outliers: over 3 MADs (and 3 cents) from the fit.
            let resid: Vec<f64> = found
                .iter()
                .map(|q| {
                    cents(
                        q.hz,
                        q.n as f64 * nf0 * (1.0 + nb * (q.n * q.n) as f64).sqrt(),
                    )
                })
                .collect();
            let abs: Vec<f64> = resid.iter().map(|r| r.abs()).collect();
            let mad = median(&abs).max(1.0);
            for (q, r) in found.iter_mut().zip(&resid) {
                q.used = r.abs() <= (3.0 * mad).max(3.0);
            }
            let clean: Vec<Peak> = found.iter().filter(|q| q.used).copied().collect();
            let (cf0, cb) = if clean.len() >= 2 {
                fit(&clean, nf0, nb)
            } else {
                (nf0, nb)
            };
            f0 = cf0;
            b = cb;
        }
        kept = found;
        let new_range = searched.saturating_sub(prev_searched).max(1);
        if prev_searched > 0 && (new_found as f64) < 0.3 * new_range as f64 {
            break;
        }
        if tried < limit {
            break; // reached the top of the band
        }
    }
    let (mut rss, mut used) = (0.0, 0usize);
    for q in &mut kept {
        let model = q.n as f64 * f0 * (1.0 + b * (q.n * q.n) as f64).sqrt();
        q.cents = cents(q.hz, model);
        if q.used {
            rss += q.cents * q.cents;
            used += 1;
        }
    }
    let rms_cents = if used == 0 {
        f64::NAN
    } else {
        (rss / used as f64).sqrt()
    };
    let top = kept.iter().map(|q| q.db).fold(f64::NEG_INFINITY, f64::max);
    let strong = kept.iter().filter(|q| q.used && q.db >= top - 50.0).count();
    Series {
        f0,
        b,
        cents_vs_et: cents(f0, nominal),
        peaks: kept,
        rms_cents,
        searched,
        b_measured: strong >= 5,
    }
}

/// One partial's level over time.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub n: usize,
    pub hz: f64,
    /// Level (dB re a full-scale sinusoid) per frame.
    pub db: Vec<f64>,
}

/// The STFT frames of the envelopes: centre times from the onset.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelopes {
    pub hop_seconds: f64,
    pub window: usize,
    pub partials: Vec<Envelope>,
}

/// Window used for partial envelopes at f0.
pub fn envelope_window(rate: f64, f0: f64) -> usize {
    let need = (4.0 * rate / f0).ceil() as usize;
    need.next_power_of_two().clamp(1024, 16384)
}

/// Track partials `ns` of `series` from the onset to `end`.
pub fn track(sig: &Signal, onset: usize, end: usize, series: &Series, ns: &[usize]) -> Envelopes {
    let rate = sig.rate;
    let n = envelope_window(rate, series.f0);
    let stft = Stft::new(n, n);
    let hop = (0.005 * rate).round() as usize;
    let bin = stft.bin_hz(rate);
    let frames = (end.saturating_sub(onset)) / hop + 1;
    let mut partials: Vec<Envelope> = ns
        .iter()
        .map(|&k| Envelope {
            n: k,
            hz: series.measured_hz(k),
            db: Vec::with_capacity(frames),
        })
        .collect();
    let (mut a, mut b): (Vec<Complex<f64>>, Vec<Complex<f64>>) = (Vec::new(), Vec::new());
    for f in 0..frames {
        let centre = onset + f * hop;
        let start = centre as isize - (n / 2) as isize;
        let p = stft.power(sig, start, &mut a, &mut b);
        for env in &mut partials {
            let half = (0.25 * series.f0).max(1.5 * bin);
            let lo = ((env.hz - half) / bin).floor().max(1.0) as usize;
            let hi = ((env.hz + half) / bin).ceil() as usize;
            let level = peak(&p, lo, hi).map_or(-200.0, |(_, pw)| db(pw));
            env.db.push(level);
        }
    }
    Envelopes {
        hop_seconds: hop as f64 / rate,
        window: n,
        partials,
    }
}

/// What a partial's envelope says.
#[derive(Clone, Debug, PartialEq)]
pub struct Life {
    pub n: usize,
    pub hz: f64,
    /// Highest level in the first 150 ms, dB re full-scale sinusoid.
    pub initial_db: f64,
    /// When the envelope peaks, seconds after the onset.
    pub peak_seconds: f64,
    /// Seconds the decay could be read over.
    pub span_seconds: f64,
    /// One-line decay, dB/s (negative), and its T60.
    pub slope: Option<f64>,
    pub t60: Option<f64>,
    /// Early decay: a line over the first second from the peak (the
    /// prompt sound as heard), and late decay: a line from 2 s after the
    /// peak to the end of the readable span (1 s at least), dB/s.
    pub early_slope: Option<f64>,
    pub late_slope: Option<f64>,
    /// Two-stage decay, when it is one.
    pub two_stage: Option<TwoStage>,
    /// Beating, when there is one.
    pub beat: Option<Beat>,
    /// Peak-to-peak of what the decay fit leaves (5th-95th percentile), dB.
    pub wobble_db: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoStage {
    /// Prompt and aftersound slopes, dB/s.
    pub prompt: f64,
    pub after: f64,
    /// Knee, seconds after the onset, and the drop to it from the peak, dB.
    pub knee_seconds: f64,
    pub knee_drop_db: f64,
}
impl TwoStage {
    pub fn prompt_t60(&self) -> f64 {
        -60.0 / self.prompt
    }
    /// Infinite when the aftersound does not fall.
    pub fn after_t60(&self) -> f64 {
        if self.after < 0.0 {
            -60.0 / self.after
        } else {
            f64::INFINITY
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub hz: f64,
    /// Peak to peak of the fitted sinusoid, dB.
    pub depth_db: f64,
    /// Share of the residual's variance it explains.
    pub share: f64,
}

fn line_fit(t: &[f64], y: &[f64]) -> (f64, f64, f64) {
    let m = t.len() as f64;
    let (st, sy) = (t.iter().sum::<f64>(), y.iter().sum::<f64>());
    let (mt, my) = (st / m, sy / m);
    let (mut stt, mut sty) = (0.0, 0.0);
    for (a, b) in t.iter().zip(y) {
        stt += (a - mt) * (a - mt);
        sty += (a - mt) * (b - my);
    }
    let slope = if stt > 0.0 { sty / stt } else { 0.0 };
    let icpt = my - slope * mt;
    let rss = t
        .iter()
        .zip(y)
        .map(|(a, b)| (b - icpt - slope * a).powi(2))
        .sum();
    (icpt, slope, rss)
}

/// Least squares on [1, t, max(0, t - knee)]: (a, s1, s2, rss).
fn hinge_fit(t: &[f64], y: &[f64], knee: f64) -> Option<(f64, f64, f64, f64)> {
    let mut m = [[0.0f64; 3]; 3];
    let mut v = [0.0f64; 3];
    for (&ti, &yi) in t.iter().zip(y) {
        let x = [1.0, ti, (ti - knee).max(0.0)];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += x[i] * x[j];
            }
            v[i] += x[i] * yi;
        }
    }
    let c = solve3(m, v)?;
    let rss = t
        .iter()
        .zip(y)
        .map(|(&ti, &yi)| (yi - c[0] - c[1] * ti - c[2] * (ti - knee).max(0.0)).powi(2))
        .sum();
    Some((c[0], c[1], c[1] + c[2], rss))
}

#[allow(clippy::needless_range_loop)] // a 3 x 3 elimination by index
fn solve3(mut m: [[f64; 3]; 3], mut v: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        v.swap(col, pivot);
        for row in 0..3 {
            if row != col {
                let f = m[row][col] / m[col][col];
                for k in 0..3 {
                    m[row][k] -= f * m[col][k];
                }
                v[row] -= f * v[col];
            }
        }
    }
    Some([v[0] / m[0][0], v[1] / m[1][1], v[2] / m[2][2]])
}

/// How far over its own floor an envelope must stand for
/// [`late_above_floor`] to read it, dB. Noise 20 dB under a partial moves
/// its level by 0.04 dB, so the line is the string's, not the room's.
pub const FLOOR_MARGIN_DB: f64 = 20.0;

/// The 20 ms points [`life`] reads (power means of `hop` frames from the
/// envelope's peak in the first 150 ms), times in seconds after the onset.
fn points(env: &Envelope, hop: f64) -> (Vec<f64>, Vec<f64>) {
    let frames = env.db.len();
    let first = ((0.15 / hop) as usize).min(frames);
    let (mut initial, mut peak_i) = (-200.0, 0);
    for (i, &v) in env.db.iter().enumerate().take(first.max(1)) {
        if v > initial {
            initial = v;
            peak_i = i;
        }
    }
    let group = ((0.02 / hop).round() as usize).max(1);
    let (mut t, mut y) = (Vec::new(), Vec::new());
    let mut i = peak_i;
    while i + group <= frames {
        let pw: f64 = env.db[i..i + group]
            .iter()
            .map(|d| 10f64.powf(d / 10.0))
            .sum::<f64>()
            / group as f64;
        t.push((i as f64 + 0.5 * (group - 1) as f64) * hop);
        y.push(db(pw));
        i += group;
    }
    (t, y)
}

/// The late decay read above the recording's floor (M3, beside
/// [`Life::late_slope`], which reads to 10 dB over the envelope's minimum
/// and so bends into the room's noise on weak or long partials): a line
/// from 2 s after the peak to the last point standing [`FLOOR_MARGIN_DB`]
/// over the minimum of the 60 ms-smoothed points, at least 1 s and eight
/// points. Returns (dB/s, from, to), times in seconds after the onset.
pub fn late_above_floor(env: &Envelope, hop: f64) -> Option<(f64, f64, f64)> {
    let (t, y) = points(env, hop);
    if y.len() < 8 {
        return None;
    }
    let smooth: Vec<f64> = (0..y.len())
        .map(|k| {
            let lo = k.saturating_sub(1);
            let hi = (k + 2).min(y.len());
            y[lo..hi].iter().sum::<f64>() / (hi - lo) as f64
        })
        .collect();
    let min = smooth.iter().cloned().fold(f64::INFINITY, f64::min);
    let last = (0..smooth.len())
        .rev()
        .find(|&k| smooth[k] >= min + FLOOR_MARGIN_DB)?;
    let from = t[0] + 2.0;
    let late = t.iter().position(|&ti| ti >= from)?;
    if last < late + 8 || t[last] - t[late] < 1.0 {
        return None;
    }
    let (_, slope, _) = line_fit(&t[late..=last], &y[late..=last]);
    Some((slope, t[late], t[last]))
}

/// A line's slope (dB/s) through the envelope's 20 ms points between
/// `from` and `to` seconds after the onset (eight points at least): how a
/// render is read over the span its recording was read over.
pub fn slope_over(env: &Envelope, hop: f64, from: f64, to: f64) -> Option<f64> {
    let (t, y) = points(env, hop);
    let idx: Vec<usize> = (0..t.len())
        .filter(|&k| t[k] >= from - 1e-9 && t[k] <= to + 1e-9)
        .collect();
    if idx.len() < 8 {
        return None;
    }
    let tt: Vec<f64> = idx.iter().map(|&k| t[k]).collect();
    let yy: Vec<f64> = idx.iter().map(|&k| y[k]).collect();
    Some(line_fit(&tt, &yy).1)
}

/// Read a partial's envelope (frames `hop` seconds apart, the first at the
/// onset). `analysis_window` is the STFT window in seconds: beats faster
/// than a quarter of its inverse are not trusted.
pub fn life(env: &Envelope, hop: f64, analysis_window: f64) -> Life {
    let frames = env.db.len();
    let first = ((0.15 / hop) as usize).min(frames);
    let (mut initial, mut peak_i) = (-200.0, 0);
    for (i, &v) in env.db.iter().enumerate().take(first.max(1)) {
        if v > initial {
            initial = v;
            peak_i = i;
        }
    }
    // 20 ms points: power mean of four frames.
    let group = ((0.02 / hop).round() as usize).max(1);
    let mut t = Vec::new();
    let mut y = Vec::new();
    let mut i = peak_i;
    while i + group <= frames {
        let pw: f64 = env.db[i..i + group]
            .iter()
            .map(|d| 10f64.powf(d / 10.0))
            .sum::<f64>()
            / group as f64;
        t.push((i as f64 + 0.5 * (group - 1) as f64) * hop);
        y.push(db(pw));
        i += group;
    }
    let mut out = Life {
        n: env.n,
        hz: env.hz,
        initial_db: initial,
        peak_seconds: peak_i as f64 * hop,
        span_seconds: 0.0,
        slope: None,
        t60: None,
        early_slope: None,
        late_slope: None,
        two_stage: None,
        beat: None,
        wobble_db: None,
    };
    if y.len() < 8 {
        return out;
    }
    // Readable span: to the last point 10 dB over the envelope's minimum
    // (smoothed over 60 ms).
    let smooth: Vec<f64> = (0..y.len())
        .map(|k| {
            let lo = k.saturating_sub(1);
            let hi = (k + 2).min(y.len());
            y[lo..hi].iter().sum::<f64>() / (hi - lo) as f64
        })
        .collect();
    let min = smooth.iter().cloned().fold(f64::INFINITY, f64::min);
    let last = (0..smooth.len())
        .rev()
        .find(|&k| smooth[k] >= min + 10.0)
        .unwrap_or(0);
    if last < 8 {
        return out;
    }
    let (t, y) = (&t[..=last], &y[..=last]);
    let span = t[t.len() - 1] - t[0];
    out.span_seconds = span;
    if span < 0.3 {
        return out;
    }
    let (icpt, slope, rss1) = line_fit(t, y);
    out.slope = Some(slope);
    let early = t.iter().take_while(|&&ti| ti <= t[0] + 1.0).count();
    if early >= 8 {
        out.early_slope = Some(line_fit(&t[..early], &y[..early]).1);
    }
    let late = t.iter().position(|&ti| ti >= t[0] + 2.0).unwrap_or(t.len());
    if t.len() > late + 8 && t[t.len() - 1] - t[late] >= 1.0 {
        out.late_slope = Some(line_fit(&t[late..], &y[late..]).1);
    }
    out.t60 = (slope < 0.0).then(|| -60.0 / slope);
    let mut fitted: Vec<f64> = t.iter().map(|ti| icpt + slope * ti).collect();
    // Two stages: knees on a grid, at least 0.15 s in and 0.5 s before the end.
    let (t0, t1) = (t[0], t[t.len() - 1]);
    let mut best: Option<(f64, f64, f64, f64, f64)> = None;
    let steps = 60;
    for s in 0..=steps {
        let knee = t0 + 0.15 + (t1 - 0.5 - t0 - 0.15) * s as f64 / steps as f64;
        if knee >= t1 - 0.5 || knee <= t0 + 0.15 {
            continue;
        }
        if let Some((a, s1, s2, rss)) = hinge_fit(t, y, knee) {
            if best.is_none_or(|b| rss < b.4) {
                best = Some((knee, a, s1, s2, rss));
            }
        }
    }
    if let Some((knee, a, s1, s2, rss2)) = best {
        let drop = -(s1 * (knee - t0));
        let steeper = s1 < 0.0 && (s2 >= 0.0 || s1 < 1.5 * s2);
        if rss2 < 0.6 * rss1 && steeper && drop >= 6.0 {
            out.two_stage = Some(TwoStage {
                prompt: s1,
                after: s2,
                knee_seconds: knee,
                knee_drop_db: drop,
            });
            fitted = t
                .iter()
                .map(|&ti| a + s1 * ti + (s2 - s1) * (ti - knee).max(0.0))
                .collect();
        }
    }
    let resid: Vec<f64> = y.iter().zip(&fitted).map(|(a, b)| a - b).collect();
    out.wobble_db = Some(super::percentile(&resid, 95.0) - super::percentile(&resid, 5.0));
    // Beat: the strongest sinusoid in the residual.
    let var = resid.iter().map(|r| r * r).sum::<f64>() / resid.len() as f64;
    let fmin = (1.5 / span).max(0.1);
    let fmax = (0.25 / analysis_window).min(10.0);
    if var > 0.0 && fmax > fmin {
        let mut best = (0.0, 0.0);
        let mut f = fmin;
        while f <= fmax {
            let (mut c, mut s) = (0.0, 0.0);
            for (ti, r) in t.iter().zip(&resid) {
                let ph = 2.0 * std::f64::consts::PI * f * ti;
                c += r * ph.cos();
                s += r * ph.sin();
            }
            let amp = 2.0 * (c * c + s * s).sqrt() / resid.len() as f64;
            if amp > best.1 {
                best = (f, amp);
            }
            f += 0.02;
        }
        let share = (0.5 * best.1 * best.1) / var;
        if 2.0 * best.1 >= 3.0 && share >= 0.25 {
            out.beat = Some(Beat {
                hz: best.0,
                depth_db: 2.0 * best.1,
                share,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(f0: f64, b: f64, seconds: f64, decay: impl Fn(usize, f64) -> f64) -> Signal {
        let rate = 48000.0;
        let len = (seconds * rate) as usize;
        let mut left = vec![0.0; len];
        for n in 1..=30usize {
            let f = n as f64 * f0 * (1.0 + b * (n * n) as f64).sqrt();
            if f > 20000.0 {
                break;
            }
            let a = 0.1 / n as f64;
            for (i, v) in left.iter_mut().enumerate() {
                let t = i as f64 / rate;
                *v += a * decay(n, t) * (2.0 * std::f64::consts::PI * f * t).sin();
            }
        }
        Signal {
            rate,
            right: left.clone(),
            left,
        }
    }

    #[test]
    fn known_series_comes_back() {
        let sig = synth(130.0, 4e-4, 3.0, |_, t| (-t / 2.0).exp());
        let s = series(&sig, 0, sig.len(), 48.0);
        assert!((s.f0 - 130.0).abs() < 0.05, "f0 {}", s.f0);
        assert!((s.b / 4e-4 - 1.0).abs() < 0.03, "B {}", s.b);
        assert!(s.peaks.len() >= 25, "{} peaks", s.peaks.len());
    }

    #[test]
    fn two_stage_and_beat_come_back() {
        // 30 dB/s for 1 s, then 4 dB/s; partial 1 also beats at 1.5 Hz, +-3 dB.
        let decay = |n: usize, t: f64| {
            let base = if t < 1.0 {
                -30.0 * t
            } else {
                -30.0 - 4.0 * (t - 1.0)
            };
            let beat = if n == 1 {
                3.0 * (2.0 * std::f64::consts::PI * 1.5 * t).sin()
            } else {
                0.0
            };
            10f64.powf((base + beat) / 20.0)
        };
        let sig = synth(220.0, 3e-4, 6.0, decay);
        let s = series(&sig, 0, sig.len(), 57.0);
        let env = track(&sig, 0, sig.len(), &s, &[1, 2]);
        let win = env.window as f64 / sig.rate;
        let l1 = life(&env.partials[0], env.hop_seconds, win);
        // A beat inside the prompt stage biases its slope: loose bounds.
        let two = l1.two_stage.expect("two stages");
        assert!((two.prompt + 30.0).abs() < 8.0, "prompt {}", two.prompt);
        assert!((two.after + 4.0).abs() < 1.5, "after {}", two.after);
        let beat = l1.beat.expect("beat");
        assert!((beat.hz - 1.5).abs() < 0.1, "beat {}", beat.hz);
        assert!((beat.depth_db - 6.0).abs() < 2.0, "depth {}", beat.depth_db);
        let l2 = life(&env.partials[1], env.hop_seconds, win);
        assert!(l2.beat.is_none());
        let two = l2.two_stage.expect("two stages");
        assert!((two.prompt + 30.0).abs() < 3.0, "prompt {}", two.prompt);
        assert!((two.after + 4.0).abs() < 0.5, "after {}", two.after);
        assert!(
            (two.knee_seconds - 1.0).abs() < 0.1,
            "knee {}",
            two.knee_seconds
        );
    }

    #[test]
    fn the_late_decay_above_the_floor_ignores_the_noise() {
        // 20 dB/s from 0 dB on a wavering floor near -110 dB: read from 2 s
        // to where the partial stands 20 dB over the floor, at its own slope.
        let hop = 0.005;
        let db: Vec<f64> = (0..2400)
            .map(|i| {
                let t = i as f64 * hop;
                let noise = -110.0 + 4.0 * (i as f64 * 1.7).sin();
                10.0 * (10f64.powf(-20.0 * t / 10.0) + 10f64.powf(noise / 10.0)).log10()
            })
            .collect();
        let env = Envelope {
            n: 1,
            hz: 100.0,
            db,
        };
        let (slope, from, to) = late_above_floor(&env, hop).unwrap();
        assert!((slope + 20.0).abs() < 0.2, "{slope}");
        assert!(
            (from - 2.0).abs() < 0.05 && to > 3.0 && to < 4.6,
            "{from} {to}"
        );
        assert!((slope_over(&env, hop, from, to).unwrap() - slope).abs() < 1e-9);
    }
}
