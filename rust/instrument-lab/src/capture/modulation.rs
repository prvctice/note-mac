//! Pitch modulation of sustained notes: wow, flutter and vibrato.
//!
//! The pitch track is the instantaneous frequency of each note's strongest
//! harmonics (up to three; for a chord or a strum, its strongest isolated
//! partials, whatever string they belong to): each partial is isolated with
//! a narrow FFT band (half width min(0.4 f0, 35 Hz), so sidebands up to
//! about 30 Hz pass) as an analytic signal, and its phase advance over 2 ms
//! gives the frequency every 5 ms, in cents, weighted by the partials'
//! power, where they stand 20 dB above the noise. No analysis window
//! averages the modulation away.
//!
//! Vibrato and a tape's wow and flutter both move every partial by the same
//! ratio, so they are told apart by what they are, not by how deep they go:
//!
//! - **Vibrato** is the performer's: each note has its own, restarted with
//!   the note, at its own rate and phase.
//! - **Wow** (0.3-3 Hz) and **flutter** (3-20 Hz) are the tape's: one
//!   process running in absolute time through every note and every gap, so
//!   each note's own fit shows the same rate, the same depth and the phase
//!   the process carries to it.
//!
//! Each note's own strong periodic swing in the vibrato band (3.5-9 Hz) is
//! tested across the notes: it is one process (left for the flutter fit)
//! when every partial moves alike (a tape moves them all by one ratio, the
//! room it recorded included), the rates agree within their standard
//! errors, the depths within a third and the phases lie on one sinusoid in
//! absolute time, and that agreement outweighs how unlikely a transport is
//! to wobble so deep; otherwise it is each note's vibrato and is taken out
//! of that note. One note cannot show which, and is taken as vibrato at
//! half confidence (said in the issues). Wow and flutter
//! are then fitted as one sinusoid with one phase across every note (each
//! note keeps its own linear drift), and kept only when the notes' own fits
//! agree with it the same way; from a single note they are kept at half
//! confidence. Each fit reports depth (peak deviation in cents) and a
//! confidence from the depth against its standard error and the notes'
//! agreement.
use super::dsp::{median, Fft};
use super::notes::Note;
use super::{Issue, Signal};
use std::f64::consts::PI;

const STEP: f64 = 0.005;
/// Where a performer's vibrato lives (Hz).
const VIBRATO_BAND: (f64, f64) = (3.5, 9.0);
/// A note's own swing counts as a vibrato candidate this many standard
/// errors above nothing.
const SWING_Z: f64 = 8.0;

#[derive(Clone, Debug)]
pub struct Mod {
    pub rate_hz: f64,
    pub depth_cents: f64,
    pub confidence: f64,
    /// The sinusoid in absolute time (seconds from the recording's start):
    /// cents = sin * sin(2 pi f t) + cos * cos(2 pi f t). Zero for vibrato,
    /// whose phase is each note's own.
    pub sin: f64,
    pub cos: f64,
    /// Notes that carry it: for wow and flutter, the notes whose own fits
    /// agree with the one process; for vibrato, the notes with their own.
    pub notes: usize,
}
impl Mod {
    /// The deviation (cents) at time `t`.
    pub fn at(&self, t: f64) -> f64 {
        let p = 2.0 * PI * self.rate_hz * t;
        self.sin * p.sin() + self.cos * p.cos()
    }
}
#[derive(Clone, Debug)]
pub struct Modulation {
    pub wow: Option<Mod>,
    pub flutter: Option<Mod>,
    pub vibrato: Option<Mod>,
    /// Notes with vibrato (indices).
    pub vibrato_notes: Vec<usize>,
    /// The residual pitch noise (RMS cents) after the fits.
    pub residual_cents: f64,
    pub notes_used: usize,
    pub seconds_used: f64,
    /// Upper limits (cents) when nothing was found.
    pub wow_limit_cents: f64,
    pub flutter_limit_cents: f64,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}

/// A note's pitch deviation series: times (s, absolute) and cents, with
/// each partial's own track.
struct Series {
    index: usize,
    t: Vec<f64>,
    c: Vec<f64>,
    /// Each partial's track (cents, NaN where it is unusable), on `t`.
    parts: Vec<Vec<f64>>,
    /// The fastest modulation its bands hold (Hz).
    reach: f64,
}

/// A monophonic note's partials to track: the lowest strong harmonics
/// (within 20 dB of the strongest; their deviation in Hz is smallest, so
/// the band holds it best), each with its band's half width: the
/// deviation the pitch track's spread suggests, plus 25 Hz, at least 35 Hz,
/// under 0.45 f0.
fn harmonics(note: &Note, nyquist: f64) -> Option<(Vec<(f64, f64)>, f64)> {
    let pitch = note.pitch.as_ref()?;
    let timbre = note.timbre.as_ref()?;
    let f0 = pitch.hz;
    let deviation_cents = (pitch.spread_cents * 2.0).max(5.0);
    let half_for = |hz: f64| {
        (hz * (2f64.powf(deviation_cents / 1200.0) - 1.0) * 1.2 + 25.0)
            .clamp(35.0f64.min(0.45 * f0), 0.45 * f0)
    };
    let mut parts: Vec<_> = timbre
        .partials
        .iter()
        .filter(|p| p.k <= 8 && p.db >= -20.0 && p.hz + half_for(p.hz) < nyquist)
        .copied()
        .collect();
    parts.sort_by_key(|p| p.k);
    parts.truncate(3);
    (!parts.is_empty()).then(|| {
        (
            parts.iter().map(|p| (p.hz, half_for(p.hz))).collect(),
            (0.4 * f0).min(35.0),
        )
    })
}

/// A chord's or a strum's partials to track: its three strongest spectral
/// peaks from 60 Hz to 2 kHz that stand alone (nothing within 25 dB of
/// them closer than 45 Hz), whatever string each belongs to; tape moves
/// them all alike. Bands of 20 Hz either side.
fn isolated_partials(x: &[f64], rate: f64, nyquist: f64) -> Option<(Vec<(f64, f64)>, f64)> {
    const HALF: f64 = 20.0;
    let s = super::pitch::Spectrum::new(x, rate, x.len().min(1 << 17), 1);
    let lo = (60.0 / s.bin_hz).ceil() as usize;
    let hi = ((2000.0f64.min(0.9 * nyquist)) / s.bin_hz) as usize;
    let hi = hi.min(s.db.len().saturating_sub(2));
    if hi <= lo + 2 {
        return None;
    }
    let loudest = s.db[lo..hi].iter().copied().fold(f64::MIN, f64::max);
    let mainlobe = 5usize;
    let near = (45.0 / s.bin_hz).ceil() as usize;
    let mut peaks: Vec<(f64, f64)> = (lo..hi)
        .filter(|&k| s.db[k] > s.db[k - 1] && s.db[k] >= s.db[k + 1] && s.db[k] >= loudest - 30.0)
        .filter(|&k| {
            (k.saturating_sub(near)..=(k + near).min(s.db.len() - 1))
                .filter(|j| j.abs_diff(k) > mainlobe)
                .all(|j| s.db[j] < s.db[k] - 25.0)
        })
        .map(|k| {
            let (p, level) = super::dsp::parabolic(&s.db, k);
            ((k as f64 + p) * s.bin_hz, level)
        })
        .collect();
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    peaks.truncate(3);
    (!peaks.is_empty()).then(|| (peaks.iter().map(|p| (p.0, HALF)).collect(), 0.9 * HALF))
}

fn series(sig: &Signal, note: &Note, to: f64, noise_psd: &[f64], noise_bin: f64) -> Option<Series> {
    let rate = sig.rate;
    let from = note.event.peak + 0.08;
    if to - from < 0.8 {
        return None;
    }
    let a = (from * rate) as usize;
    let b = ((to * rate) as usize).min(sig.mono.len());
    if b <= a + 1024 {
        return None;
    }
    let len = b - a;
    let (lines, reach) = if note.polyphony.monophonic() {
        harmonics(note, sig.nyquist)?
    } else {
        isolated_partials(&sig.mono[a..b], rate, sig.nyquist)?
    };
    let size = len.next_power_of_two();
    let fft = Fft::new(size);
    let mut re = vec![0.0; size];
    let mut im = vec![0.0; size];
    re[..len].copy_from_slice(&sig.mono[a..b]);
    fft.forward(&mut re, &mut im);
    let d = (0.002 * rate) as usize;
    let step = (STEP * rate) as usize;
    let count = (len.saturating_sub(2 * d)) / step;
    let mut num = vec![0.0; count];
    let mut den = vec![0.0; count];
    let mut part_c = vec![vec![f64::NAN; count]; lines.len()];
    for (pi, &(hz, half)) in lines.iter().enumerate() {
        let bin = rate / size as f64;
        let (lo, hi) = (
            ((hz - half) / bin).floor().max(0.0) as usize,
            ((hz + half) / bin).ceil() as usize,
        );
        let (mut zr, mut zi) = (vec![0.0; size], vec![0.0; size]);
        for k in lo..=hi.min(size / 2) {
            let x = (k as f64 * bin - hz) / half; // -1..1
            let taper = if x.abs() <= 0.8 {
                1.0
            } else {
                0.5 + 0.5 * (PI * (x.abs() - 0.8) / 0.2).cos()
            };
            zr[k] = 2.0 * re[k] * taper;
            zi[k] = 2.0 * im[k] * taper;
        }
        fft.inverse(&mut zr, &mut zi);
        // Noise power in the band (mean square) against the partial's.
        let noise: f64 = noise_psd
            .iter()
            .enumerate()
            .filter(|(k, _)| ((*k as f64 * noise_bin) - hz).abs() <= half)
            .map(|(_, v)| v)
            .sum();
        let mut freqs = Vec::with_capacity(count);
        let mut amps = Vec::with_capacity(count);
        for n in 0..count {
            let i = d + n * step;
            // The phase advance over d samples, measured against the
            // partial's nominal frequency so it never wraps:
            // angle(b * conj(a) * e^(-i 2 pi f d / rate)).
            let (ar, ai) = (zr[i - d / 2], zi[i - d / 2]);
            let (br, bi) = (zr[i + d / 2], zi[i + d / 2]);
            let (pr, pi) = (br * ar + bi * ai, bi * ar - br * ai);
            let span = (d / 2 * 2) as f64 / rate;
            let (sin, cos) = (2.0 * PI * hz * span).sin_cos();
            let (qr, qi) = (pr * cos + pi * sin, pi * cos - pr * sin);
            let f = hz + qi.atan2(qr) / (2.0 * PI * span);
            freqs.push(f);
            amps.push(zr[i] * zr[i] + zi[i] * zi[i]);
        }
        let med_amp = median(&amps);
        let fmean = {
            let (s, w) = freqs
                .iter()
                .zip(&amps)
                .fold((0.0, 0.0), |acc, (f, a)| (acc.0 + f * a, acc.1 + a));
            s / w.max(1e-300)
        };
        for n in 0..count {
            // |z|^2 / 2 is the partial's mean square.
            let ok = amps[n] > 0.2 * med_amp && amps[n] * 0.5 > 100.0 * noise && freqs[n] > 0.0;
            if ok {
                let c = 1200.0 * (freqs[n] / fmean).log2();
                if c.abs() < 150.0 {
                    num[n] += c * amps[n];
                    den[n] += amps[n];
                    part_c[pi][n] = c;
                }
            }
        }
    }
    // The note sounds until it stops: its partials' power falls 12 dB
    // within 50 ms (a free decay falls a dB or two in that time). The track
    // ends 0.1 s before the stop, where the falling partials' phases start
    // to run wild.
    let trim = (0.1 / STEP) as usize;
    let lag = (0.05 / STEP) as usize;
    let sounding = (lag..count)
        .find(|&n| den[n - lag] > 0.0 && den[n] < den[n - lag] * 10f64.powf(-1.2))
        .unwrap_or(count);
    let (mut t, mut c) = (Vec::new(), Vec::new());
    let mut parts = vec![Vec::new(); lines.len()];
    for n in trim..count.min(sounding).saturating_sub(trim) {
        if den[n] > 0.0 {
            t.push((a + d + n * step) as f64 / rate);
            c.push(num[n] / den[n]);
            for (p, src) in parts.iter_mut().zip(&part_c) {
                p.push(src[n]);
            }
        }
    }
    // Drop spikes (where a partial's amplitude collapses, its phase runs
    // wild): points more than 6 MADs (plus a cent) from the median.
    if c.len() >= 10 {
        let m = median(&c);
        let mad = median(&c.iter().map(|v| (v - m).abs()).collect::<Vec<_>>());
        let keep: Vec<bool> = c
            .iter()
            .map(|v| (v - m).abs() <= 6.0 * 1.4826 * mad + 1.0)
            .collect();
        let retain = |x: &mut Vec<f64>| {
            let mut k = keep.iter();
            x.retain(|_| *k.next().unwrap());
        };
        retain(&mut t);
        retain(&mut c);
        for p in parts.iter_mut() {
            retain(p);
        }
    }
    (t.len() as f64 * STEP >= 0.6).then_some(Series {
        index: note.index,
        t,
        c,
        parts,
        reach,
    })
}

/// Remove a linear trend (per series) from `y` evaluated on `t`: a note's
/// slow drift, without swallowing a wow cycle a short note only half holds.
fn detrend(t: &[f64], y: &[f64]) -> Vec<f64> {
    let m = t.iter().sum::<f64>() / t.len() as f64;
    let x: Vec<f64> = t.iter().map(|v| v - m).collect();
    let basis = vec![vec![1.0; t.len()], x.clone()];
    match super::dsp::least_squares(&basis, y) {
        Some(p) => y
            .iter()
            .zip(&x)
            .map(|(v, x)| v - (p[0] + p[1] * x))
            .collect(),
        None => y.to_vec(),
    }
}

/// The normal equations of a sinusoid at `f` on one detrended track:
/// (ss, sc, cc, sy, cy, yy).
fn normal(t: &[f64], y: &[f64], f: f64) -> [f64; 6] {
    let sn: Vec<f64> = t.iter().map(|t| (2.0 * PI * f * t).sin()).collect();
    let cs: Vec<f64> = t.iter().map(|t| (2.0 * PI * f * t).cos()).collect();
    let (sn, cs) = (detrend(t, &sn), detrend(t, &cs));
    let y = detrend(t, y);
    let mut m = [0.0; 6];
    for i in 0..y.len() {
        m[0] += sn[i] * sn[i];
        m[1] += sn[i] * cs[i];
        m[2] += cs[i] * cs[i];
        m[3] += sn[i] * y[i];
        m[4] += cs[i] * y[i];
        m[5] += y[i] * y[i];
    }
    m
}
/// Solve summed normal equations: (a, b, explained power, residual power).
fn solve(m: [f64; 6]) -> (f64, f64, f64, f64) {
    let [ss, sc, cc, sy, cy, yy] = m;
    let det = ss * cc - sc * sc;
    if det.abs() < 1e-12 {
        return (0.0, 0.0, 0.0, yy);
    }
    let a = (sy * cc - cy * sc) / det;
    let b = (cy * ss - sy * sc) / det;
    let explained = a * sy + b * cy;
    (a, b, explained, yy - explained)
}

/// Joint sinusoid fit at `f` across series (shared phase in absolute time,
/// per-series linear trends): (a, b, explained power, residual power).
fn joint(series: &[Series], f: f64) -> (f64, f64, f64, f64) {
    let mut m = [0.0; 6];
    for s in series {
        for (acc, v) in m.iter_mut().zip(normal(&s.t, &s.c, f)) {
            *acc += v;
        }
    }
    solve(m)
}

fn scan(series: &[Series], lo: f64, hi: f64, step: f64) -> Option<(f64, f64, f64, f64)> {
    let mut best: Option<(f64, f64, f64, f64)> = None; // f, depth, explained, residual
    let mut f = lo;
    while f <= hi + 1e-9 {
        let (a, b, e, r) = joint(series, f);
        if best.is_none_or(|x| e > x.2) {
            best = Some((f, (a * a + b * b).sqrt(), e, r));
        }
        f += step;
    }
    // Refine around the best frequency.
    let (f0, ..) = best?;
    let mut g = f0 - step;
    while g <= f0 + step {
        let (a, b, e, r) = joint(series, g);
        if e > best.unwrap().2 {
            best = Some((g, (a * a + b * b).sqrt(), e, r));
        }
        g += step / 10.0;
    }
    best
}

/// Take a note's own vibrato out: a sinusoid at `f` whose depth and phase
/// may drift linearly through the note (a vibrato blooms after the onset
/// and wanders), fitted with the note's own trend, so what is left is not
/// a vibrato's model error posing as a slow wow.
fn subtract_vibrato(s: &mut Series, f: f64) {
    let tm = s.t.iter().sum::<f64>() / s.t.len() as f64;
    let x: Vec<f64> = s.t.iter().map(|t| t - tm).collect();
    let sn: Vec<f64> = s.t.iter().map(|t| (2.0 * PI * f * t).sin()).collect();
    let cs: Vec<f64> = s.t.iter().map(|t| (2.0 * PI * f * t).cos()).collect();
    let basis = vec![
        vec![1.0; s.t.len()],
        x.clone(),
        sn.clone(),
        cs.clone(),
        sn.iter().zip(&x).map(|(a, b)| a * b).collect(),
        cs.iter().zip(&x).map(|(a, b)| a * b).collect(),
    ];
    let Some(p) = super::dsp::least_squares(&basis, &s.c) else {
        subtract(std::slice::from_mut(s), f);
        return;
    };
    for (i, c) in s.c.iter_mut().enumerate() {
        *c -= (2..6).map(|k| p[k] * basis[k][i]).sum::<f64>();
    }
}

fn subtract(series: &mut [Series], f: f64) {
    let (a, b, _, _) = joint(series, f);
    for s in series.iter_mut() {
        for (c, t) in s.c.iter_mut().zip(&s.t) {
            *c -= a * (2.0 * PI * f * t).sin() + b * (2.0 * PI * f * t).cos();
        }
    }
}

/// Pitch errors are correlated over about 20 ms (the 2 ms phase difference
/// is smoothed by the band filter): the effective number of samples in `n`.
fn effective(n: usize) -> f64 {
    (n as f64 * STEP / 0.02).max(1.0)
}
/// A fit's confidence from its depth over its standard error.
fn z_confidence(z: f64) -> f64 {
    ((z - 4.0) / 12.0).clamp(0.0, 1.0)
}

/// One note's own sinusoid at `f`: amplitude, phase (of sin(2 pi f t +
/// phase), t absolute), the amplitude's standard error and the note's mid
/// time.
#[derive(Clone, Copy, Debug)]
struct Own {
    f: f64,
    amp: f64,
    phase: f64,
    se: f64,
    /// The rate's standard error (Hz), from a free-rate fit.
    se_f: f64,
    mid: f64,
    /// Cycles of `f` the note holds.
    cycles: f64,
}
fn own_at(s: &Series, f: f64) -> Own {
    let m = normal(&s.t, &s.c, f);
    let (a, b, _, r) = solve(m);
    let n = s.t.len();
    let sigma2 = (r / n.max(1) as f64).max(0.0);
    let n_eff = effective(n);
    let amp = (a * a + b * b).sqrt();
    let span = (s.t[n - 1] - s.t[0]).max(STEP);
    Own {
        f,
        amp,
        phase: b.atan2(a),
        se: amplitude_se(m, sigma2, n as f64 / n_eff),
        se_f: (12.0 / n_eff).sqrt() * sigma2.sqrt() / (2.0 * PI * amp.max(1e-9) * span),
        mid: 0.5 * (s.t[0] + s.t[n - 1]),
        cycles: span * f,
    }
}
/// A sinusoid fit's amplitude standard error from its normal equations:
/// the covariance sigma^2 inv([[ss, sc], [sc, cc]]), inflated by the
/// samples' correlation. A note that holds only part of a slow cycle
/// leaves little of the sinusoid after its own trend, and its error grows
/// to match.
fn amplitude_se(m: [f64; 6], sigma2: f64, inflation: f64) -> f64 {
    let [ss, sc, cc, ..] = m;
    let det = ss * cc - sc * sc;
    if det <= 1e-12 {
        return f64::INFINITY;
    }
    (0.5 * sigma2 * inflation * (cc + ss) / det).sqrt()
}
/// One note's own strongest swing in `[lo, hi]` Hz.
fn own_swing(s: &Series, lo: f64, hi: f64) -> Option<Own> {
    let (f, ..) = scan(std::slice::from_ref(s), lo, hi, 0.05)?;
    Some(own_at(s, f))
}

/// Whether a note's swing at `f` moves its partials alike (as a vibrato
/// or a tape does, every partial by the same cents; a pair of strings
/// beating moves each partial's track its own way): the partials that show
/// it (three standard errors) agree with the best-measured one within 40 %
/// in depth and 0.5 rad (plus three errors) in phase.
fn partials_agree(s: &Series, f: f64) -> bool {
    let fits = partial_fits(s, f);
    let Some(best) = fits.iter().copied().min_by(|a, b| a.se.total_cmp(&b.se)) else {
        return true;
    };
    fits.iter().all(|o| {
        let ratio = o.amp / best.amp.max(1e-9);
        let dphi = wrap(o.phase - best.phase).abs();
        (0.6..=1.0 / 0.6).contains(&ratio)
            && dphi <= 0.5 + 3.0 * (o.se / o.amp + best.se / best.amp)
    })
}
/// Each partial's own fit at `f` (where it holds 60 % of the frames),
/// those three standard errors above nothing.
fn partial_fits(s: &Series, f: f64) -> Vec<Own> {
    s.parts
        .iter()
        .filter_map(|p| {
            let (t, y): (Vec<f64>, Vec<f64>) =
                s.t.iter()
                    .zip(p)
                    .filter(|(_, v)| v.is_finite())
                    .map(|(t, v)| (*t, *v))
                    .unzip();
            (t.len() * 10 >= s.t.len() * 6).then(|| {
                own_at(
                    &Series {
                        index: s.index,
                        t,
                        c: y,
                        parts: Vec::new(),
                        reach: s.reach,
                    },
                    f,
                )
            })
        })
        .filter(|o| o.amp >= 3.0 * o.se)
        .collect()
}

fn wrap(p: f64) -> f64 {
    p - 2.0 * PI * ((p + PI) / (2.0 * PI)).floor()
}

/// What the notes' own fits say of one process at about `f`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Process {
    /// `Some(true)`: the notes that could show it agree with one sinusoid
    /// in absolute time (and, with a free rate, on its rate); `Some(false)`:
    /// they disagree; `None`: under two notes could show it.
    coherent: Option<bool>,
    /// The notes that could show it (its amplitude's standard error under
    /// half its depth).
    showing: usize,
    /// |sum of the notes' phasors| over the sum of their lengths, weighted
    /// by their precision (1 when they agree; about 1/sqrt(n) at random).
    coherence: f64,
    /// The rate the notes agree on.
    f: f64,
    /// The evidence for one process over independent notes (natural log
    /// of the likelihood ratio): each note past the first that lands on
    /// the process's phase within its tolerance `tol` would do so by
    /// chance with probability tol / pi.
    llr: f64,
}
/// `free`: also fit each note's own rate near `f` (within 0.3 Hz) and
/// require the rates to agree within three standard errors plus 1 %.
///
/// The notes agree when each one's own sinusoid lies on the joint one: the
/// sum over the notes of their squared distance from it (in the plane of
/// sine and cosine amplitudes, over their errors, widened by a quarter of
/// the depth for imperfect modulation) stays within three standard
/// deviations of its chance value, 2 (n - 1). A note whose error is small
/// enough to show the process and does not carry it counts against.
fn one_process(series: &[Series], which: &[usize], f: f64, free: bool) -> Process {
    let mut f = f;
    let mut se_f = 0.0;
    if free {
        let rates: Vec<Own> = which
            .iter()
            .filter_map(|&i| {
                let s = &series[i];
                let (g, ..) = scan(std::slice::from_ref(s), f - 0.3, f + 0.3, 0.01)?;
                Some(own_at(s, g)).filter(|o| o.amp >= 3.0 * o.se)
            })
            .collect();
        if rates.len() >= 2 {
            let w: f64 = rates.iter().map(|o| 1.0 / o.se_f.max(1e-6).powi(2)).sum();
            let mean = rates
                .iter()
                .map(|o| o.f / o.se_f.max(1e-6).powi(2))
                .sum::<f64>()
                / w;
            if rates
                .iter()
                .any(|o| (o.f - mean).abs() > 3.0 * o.se_f + 0.01 * mean)
            {
                return Process {
                    coherent: Some(false),
                    showing: rates.len(),
                    coherence: 0.0,
                    f: mean,
                    llr: f64::NEG_INFINITY,
                };
            }
            f = mean;
            se_f = w.powf(-0.5);
        }
    }
    let (ja, jb, _, _) = {
        let mut m = [0.0; 6];
        for &i in which {
            for (acc, v) in m.iter_mut().zip(normal(&series[i].t, &series[i].c, f)) {
                *acc += v;
            }
        }
        solve(m)
    };
    let depth = (ja * ja + jb * jb).sqrt();
    // A note holding under half a cycle cannot tell a slow swing from its
    // own drift, and is left out of the test.
    let fits: Vec<Own> = which
        .iter()
        .map(|&i| own_at(&series[i], f))
        .filter(|o| o.cycles >= 0.5)
        .collect();
    if fits.is_empty() {
        return Process {
            coherent: None,
            showing: 0,
            coherence: 0.0,
            f,
            llr: 0.0,
        };
    }
    let weight = |o: &Own| 1.0 / o.se.max(1e-6).powi(2);
    // How deep the notes swing on their own (under one process, as deep as
    // the joint fit; at random phases the joint fit cancels and they swing
    // deeper).
    let significant: Vec<&Own> = fits.iter().filter(|o| o.amp >= 3.0 * o.se).collect();
    let own_depth = if significant.is_empty() {
        0.0
    } else {
        significant.iter().map(|o| weight(o) * o.amp).sum::<f64>()
            / significant.iter().map(|o| weight(o)).sum::<f64>()
    };
    let reference = depth.max(own_depth);
    let t_mid =
        fits.iter().map(|o| weight(o) * o.mid).sum::<f64>() / fits.iter().map(weight).sum::<f64>();
    // Each note's error: its own, a quarter of the joint depth for
    // imperfect modulation, up to half of it more for a note holding under
    // two cycles (its own curvature leans on the swing), and the phase a
    // rate error carries across the gaps (as cents).
    let errors: Vec<f64> = fits
        .iter()
        .map(|o| {
            let drift = 2.0 * PI * se_f * (o.mid - t_mid).abs() * depth;
            let short = 0.5 * depth * (2.0 - o.cycles).max(0.0);
            (o.se * o.se + (0.25 * depth).powi(2) + short * short + drift * drift).sqrt()
        })
        .collect();
    let showing: Vec<usize> = (0..fits.len())
        .filter(|&i| errors[i] <= reference)
        .collect();
    let (mut re, mut im, mut len) = (0.0, 0.0, 0.0);
    for &i in &showing {
        let (o, w) = (&fits[i], 1.0 / errors[i].powi(2));
        re += w * o.amp * o.phase.cos();
        im += w * o.amp * o.phase.sin();
        len += w * o.amp;
    }
    let coherence = if len > 0.0 {
        (re * re + im * im).sqrt() / len
    } else {
        0.0
    };
    if showing.len() < 2 || reference <= 0.0 {
        return Process {
            coherent: None,
            showing: showing.len(),
            coherence,
            f,
            llr: 0.0,
        };
    }
    let deviations: Vec<f64> = fits
        .iter()
        .zip(&errors)
        .map(|(o, e)| {
            let (a, b) = (o.amp * o.phase.cos(), o.amp * o.phase.sin());
            ((a - ja).powi(2) + (b - jb).powi(2)).sqrt() / e
        })
        .collect();
    let chi2: f64 = deviations.iter().map(|d| d * d).sum();
    let dof = 2.0 * (fits.len() - 1) as f64;
    // And the notes' own swings add up rather than cancel: under one
    // process the coherence is near 1, at random phases about 1/sqrt(n).
    let coherent = depth > 0.0
        && chi2 <= dof + 3.0 * (2.0 * dof).sqrt()
        && deviations.iter().all(|d| *d <= 3.5)
        && coherence >= 0.7;
    let mut odds: Vec<f64> = showing
        .iter()
        .map(|&i| (PI / (0.35 + 3.0 * errors[i] / depth.max(1e-9)).min(PI)).ln())
        .collect();
    odds.sort_by(f64::total_cmp);
    let llr = odds[..odds.len() - 1].iter().sum::<f64>();
    if std::env::var_os("NOTE_CAPTURE_DEBUG").is_some() {
        eprintln!(
            "  process at {f:.2} Hz: joint {depth:.2} own {own_depth:.2} | {} | chi2 {chi2:.1} of {dof}",
            fits.iter()
                .zip(&deviations)
                .map(|(o, d)| format!("{:.2}c@{:.2}±{:.2} t{:.1} dev {d:.1}", o.amp, o.phase, o.se, o.mid))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Process {
        coherent: Some(coherent),
        showing: showing.len(),
        coherence,
        f,
        llr: if coherent { llr } else { f64::NEG_INFINITY },
    }
}

pub fn analyze(
    sig: &Signal,
    notes: &[Note],
    release_times: &[f64],
    noise_psd: &[f64],
) -> Modulation {
    let noise_bin = sig.rate / super::noise::FRAME as f64;
    let mut all: Vec<Series> = notes
        .iter()
        .filter(|n| {
            (n.polyphony.monophonic() && n.pitch.as_ref().is_some_and(|p| p.confidence >= 0.5))
                || matches!(
                    n.polyphony,
                    super::notes::Polyphony::Chord | super::notes::Polyphony::Strum
                )
        })
        .filter_map(|n| {
            let release = release_times
                .iter()
                .copied()
                .filter(|r| *r > n.event.rise && *r < n.end)
                .fold(n.end, f64::min);
            series(sig, n, release - 0.05, noise_psd, noise_bin)
        })
        .collect();
    let mut issues = Vec::new();
    let debug = std::env::var_os("NOTE_CAPTURE_DEBUG").is_some();
    if debug {
        for s in &all {
            let d = detrend(&s.t, &s.c);
            let sd = (d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt();
            let line: Vec<String> = s.c.iter().step_by(20).map(|v| format!("{v:.1}")).collect();
            eprintln!(
                "series note {} {:.2}-{:.2} s, sd {sd:.2}: {}",
                s.index,
                s.t[0],
                s.t.last().unwrap(),
                line.join(" ")
            );
        }
    }
    let seconds: f64 = all.iter().map(|s| s.t.len() as f64 * STEP).sum();
    if all.is_empty() {
        issues.push(Issue::new(
            "attitude.wow_flutter",
            "no clean note sustains a second or more, so wow and flutter are not measured",
        ));
        return Modulation {
            wow: None,
            flutter: None,
            vibrato: None,
            vibrato_notes: Vec::new(),
            residual_cents: f64::NAN,
            notes_used: 0,
            seconds_used: 0.0,
            wow_limit_cents: f64::NAN,
            flutter_limit_cents: f64::NAN,
            confidence: 0.0,
            issues,
        };
    }
    // Vibrato: each note's own strong swing in the vibrato band, moving its
    // partials alike, that is not one process across the notes.
    let swings: Vec<Option<Own>> = all
        .iter()
        .map(|s| {
            own_swing(s, 3.0, 9.0)
                .filter(|o| (VIBRATO_BAND.0..=VIBRATO_BAND.1).contains(&o.f))
                .filter(|o| o.amp >= SWING_Z * o.se)
        })
        .collect();
    let swinging: Vec<usize> = (0..all.len()).filter(|&i| swings[i].is_some()).collect();
    let in_band = (!swinging.is_empty()).then(|| {
        let f = median(
            &swinging
                .iter()
                .map(|&i| swings[i].unwrap().f)
                .collect::<Vec<_>>(),
        );
        let all_notes: Vec<usize> = (0..all.len()).collect();
        one_process(&all, &all_notes, f, true)
    });
    if debug {
        eprintln!(
            "swings {:?} process {:?}",
            swings
                .iter()
                .map(|o| o.map(|o| (o.f, o.amp, o.amp / o.se)))
                .collect::<Vec<_>>(),
            in_band
        );
    }
    // One process across the notes is a tape's flutter only when the
    // notes' agreement outweighs how unlikely a transport is to wobble this
    // deep: a worn cassette's flutter is a few cents, a performer's
    // vibrato 10 to 100 (the odds against fall smoothly with depth, ln(1 +
    // (d / 5)^4): even at 2 cents, 3.2 at 10, 7.2 at 30). Two notes that
    // happen to swing in phase are about 8 to 1 for one process, so a
    // vibrato of 10 cents or more stays vibrato unless several notes agree.
    let depth = if swinging.is_empty() {
        0.0
    } else {
        median(
            &swinging
                .iter()
                .map(|&i| swings[i].unwrap().amp)
                .collect::<Vec<_>>(),
        )
    };
    let transport_odds = (1.0 + (depth / 5.0).powi(4)).ln();
    // A tape also moves every partial alike (the room it recorded
    // included); partials that swing each their own way (a vibrato's
    // delayed copies in a room, strings beating) are the notes' own.
    let alike = swinging
        .iter()
        .all(|&i| partials_agree(&all[i], swings[i].unwrap().f));
    let tape_in_band =
        alike && in_band.is_some_and(|p| p.coherent == Some(true) && p.llr > transport_odds);
    let mut vib = Vec::new();
    let mut vibrato_notes = Vec::new();
    if !tape_in_band {
        for &i in &swinging {
            let o = swings[i].unwrap();
            // The depth: the deepest partial's (in a room each partial's
            // reverberant share smears its swing; the most direct partial
            // shows the performer's depth best), never under the note's.
            let depth = partial_fits(&all[i], o.f)
                .iter()
                .map(|p| p.amp)
                .fold(o.amp, f64::max);
            vib.push((o.f, depth, z_confidence(o.amp / o.se)));
            vibrato_notes.push(all[i].index);
            subtract_vibrato(&mut all[i], o.f);
        }
        if in_band.is_some_and(|p| p.coherent.is_none()) {
            let (f, d) = (vib[0].0, vib[0].1);
            issues.push(Issue::new(
                "attitude.wow_flutter",
                format!(
                    "only one note swings ({f:.1} Hz, ±{d:.0} cents) and no other note could show whether the swing keeps one phase from note to note (a tape's flutter does, a performer's vibrato restarts with each note): taken as vibrato, not tape"
                ),
            ));
        }
    }
    let ambiguous = in_band.is_some_and(|p| p.coherent.is_none());
    let vibrato = (!vib.is_empty()).then(|| Mod {
        sin: 0.0,
        cos: 0.0,
        rate_hz: median(&vib.iter().map(|v| v.0).collect::<Vec<_>>()),
        depth_cents: median(&vib.iter().map(|v| v.1).collect::<Vec<_>>()),
        // The notes' evidence combined as independent chances; halved when
        // one note alone cannot rule out a tape.
        confidence: (1.0 - vib.iter().map(|v| 1.0 - v.2).product::<f64>()).min(0.95)
            * if ambiguous { 0.5 } else { 1.0 },
        notes: vib.len(),
    });
    let longest = all
        .iter()
        .map(|s| s.t.last().unwrap() - s.t[0])
        .fold(0.0, f64::max);
    let n_total: usize = all.iter().map(|s| s.t.len()).sum();
    let fit = |series: &[Series], lo: f64, hi: f64, step: f64| -> Option<(Mod, f64)> {
        let (f, depth, _, residual) = scan(series, lo, hi, step)?;
        let (sin, cos, _, _) = joint(series, f);
        let sigma = (residual / n_total.max(1) as f64).sqrt();
        let se = sigma * (2.0 / effective(n_total)).sqrt();
        Some((
            Mod {
                rate_hz: f,
                depth_cents: depth,
                confidence: z_confidence(depth / se.max(1e-9)),
                sin,
                cos,
                notes: 0,
            },
            4.0 * se,
        ))
    };
    // Whether the notes' own fits carry one process at `m`'s rate; the
    // confidence follows: agreeing notes keep it (times the coherence), one
    // note halves it (it cannot show one process), disagreeing notes drop
    // it.
    let all_notes: Vec<usize> = (0..all.len()).collect();
    let check = |series: &[Series], mut m: Mod, free: bool, what: &str, issues: &mut Vec<Issue>| {
        let p = one_process(series, &all_notes, m.rate_hz, free);
        if debug {
            eprintln!("{what} {:.2} Hz ±{:.2} c: {p:?}", m.rate_hz, m.depth_cents);
        }
        match p.coherent {
            Some(true) => {
                m.confidence *= p.coherence.clamp(0.0, 1.0);
                m.notes = p.showing;
                Some(m)
            }
            // Several notes in the joint fit share its one phase, and one
            // of them shows it on its own; the others are too short to
            // check it note by note.
            None if series.len() >= 2 && p.showing >= 1 => {
                m.notes = p.showing;
                Some(m)
            }
            // No note shows it on its own: a pattern only the joint fit
            // finds (a vibrato's leftovers, the notes' own shapes), not a
            // tape's.
            None if series.len() >= 2 => {
                issues.push(Issue::new(
                    format!("attitude.{what}"),
                    format!(
                        "a pitch movement at {:.2} Hz (±{:.2} cents) that no single note shows on its own: not taken as a tape's {what}",
                        m.rate_hz, m.depth_cents
                    ),
                ));
                None
            }
            None => {
                m.confidence *= 0.5;
                m.notes = p.showing;
                issues.push(Issue::new(
                    format!("attitude.{what}"),
                    format!(
                        "{what} ({:.2} Hz, ±{:.1} cents) is read from one note, which cannot show that it runs on through every note as a tape's does: half confidence",
                        m.rate_hz, m.depth_cents
                    ),
                ));
                Some(m)
            }
            Some(false) => {
                issues.push(Issue::new(
                    format!("attitude.{what}"),
                    format!(
                        "a pitch movement at {:.2} Hz (±{:.1} cents) does not keep one rate, depth and phase from note to note, so it is the notes' own (a performer's or an instrument's), not a tape's {what}",
                        m.rate_hz, m.depth_cents
                    ),
                ));
                None
            }
        }
    };
    // One phase across several notes reaches slower wow than one note can.
    // A single note cannot show coherence across notes, and a real
    // instrument's own beating moves its pitch track by a cent or so:
    // alone, a note must show 3 cents to count.
    // A vibrato taken out leaves its model's error behind (a real vibrato
    // is not one steady sinusoid): a few hundredths of its depth, which
    // wow and flutter must stand above.
    let leftover = 0.03 * vibrato.as_ref().map_or(0.0, |v| v.depth_cents);
    let floor_cents = (if all.len() >= 2 { 0.3f64 } else { 3.0 }).max(leftover);
    let wow_lo = if all.len() >= 2 {
        (0.5 / longest).max(0.3)
    } else {
        (1.0 / longest).max(0.3)
    };
    let (wow, wow_limit) = if wow_lo < 3.0 {
        match fit(&all, wow_lo, 3.0, 0.01) {
            Some((m, limit)) if m.confidence > 0.0 && m.depth_cents >= floor_cents => {
                match check(&all, m, false, "wow", &mut issues) {
                    Some(m) => {
                        subtract(&mut all, m.rate_hz);
                        (Some(m), limit)
                    }
                    None => (None, limit),
                }
            }
            Some((_, limit)) => (None, limit),
            None => (None, f64::NAN),
        }
    } else {
        issues.push(Issue::new(
            "attitude.wow",
            "no note sustains long enough (over 1 s) to see slow wow",
        ));
        (None, f64::NAN)
    };
    let flutter_hi = 20.0f64.min(0.9 * all.iter().map(|s| s.reach).fold(f64::MAX, f64::min));
    let (flutter, flutter_limit) = match fit(&all, 3.0, flutter_hi, 0.02) {
        Some((m, limit))
            if m.confidence > 0.0 && m.depth_cents >= floor_cents.min(1.0).max(leftover) =>
        {
            // Vibrato already removed; a fit at vibrato's rate is not flutter.
            // Nor at its second harmonic (a room bends a vibrato's track).
            let is_vibrato = vibrato.as_ref().is_some_and(|v| {
                (v.rate_hz - m.rate_hz).abs() < 0.5 || (2.0 * v.rate_hz - m.rate_hz).abs() < 0.8
            });
            if is_vibrato {
                (None, limit)
            } else {
                match check(&all, m, true, "flutter", &mut issues) {
                    Some(m) => {
                        subtract(&mut all, m.rate_hz);
                        (Some(m), limit)
                    }
                    None => (None, limit),
                }
            }
        }
        Some((_, limit)) => (None, limit),
        None => (None, f64::NAN),
    };
    // Nothing found is a measurement too: say how small it would have had
    // to be to hide in the track's scatter.
    for (what, found, limit) in [
        ("wow", &wow, wow_limit),
        ("flutter", &flutter, flutter_limit),
    ] {
        if found.is_none()
            && limit.is_finite()
            && !issues.iter().any(|i| i.what == format!("attitude.{what}"))
        {
            issues.push(Issue::new(
                format!("attitude.{what}"),
                format!("no {what} stands out of the pitch track's scatter: under {limit:.1} cents if any"),
            ));
        }
    }
    let residual = {
        let (s, n) = all.iter().fold((0.0, 0), |acc, s| {
            let d = detrend(&s.t, &s.c);
            (
                acc.0 + d.iter().map(|v| v * v).sum::<f64>(),
                acc.1 + d.len(),
            )
        });
        (s / n.max(1) as f64).sqrt()
    };
    let confidence = (seconds / 3.0).min(1.0) * 0.85;
    Modulation {
        wow,
        flutter,
        vibrato,
        vibrato_notes,
        residual_cents: residual,
        notes_used: all.len(),
        seconds_used: seconds,
        wow_limit_cents: wow_limit,
        flutter_limit_cents: flutter_limit,
        confidence,
        issues,
    }
}
