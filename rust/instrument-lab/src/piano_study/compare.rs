//! Score a render of (key, velocity) against the recording of the same.
//!
//! Both are aligned at their onsets (30 dB under the peak, the render's
//! refined by waveform cross-correlation within +-5 ms) and compared
//! from 20 ms before it for at most 6 s (the recording's usable span). The
//! render is first level-matched on its first second's power, so the
//! spectral and envelope distances measure shape, not gain; the gain itself
//! is reported as the loudness error.
//!
//! - **Loudness**: integrated loudness over the compared span (measured
//!   after level matching, so the gates see the same material, with the
//!   matching gain taken back out) and the 0-300 ms power difference, dB
//!   (render minus recording).
//! - **Multi-resolution STFT** (windows 128, 512, 2048 and 8192, hop a
//!   quarter, magnitudes of both channels' power sum, 20 Hz-20 kHz):
//!   spectral convergence `|| |S| - |R| ||_F / || |R| ||_F` and the mean
//!   absolute log-magnitude difference in dB (an 80 dB floor under the
//!   recording's peak), over the attack (to 300 ms) and the whole span.
//!   These are the losses used to train neural audio models; lower is
//!   closer and 0 is identical.
//! - **Band envelopes**: third-octave band levels averaged over 0-50 ms,
//!   50-500 ms and 0.5-3 s; RMS dB difference over the bands the recording
//!   has within 50 dB of its loudest (a band the render lacks counts at
//!   most 60 dB). Also above the recording's own noise floor: the same,
//!   with both levels read no lower than the recording's floor in that
//!   band (the quietest quarter second of the band over the usable take),
//!   so the room and preamp noise a synthesized note does not have is not
//!   counted against it, while a render louder than that floor still is.
//! - **Partials** (the same analysis as the recordings, [`super::analyze`]):
//!   pitch in cents (partial 1 where both have it, else the fitted f0),
//!   B as a log2 ratio (where both measure it), partial frequencies (1-16, cents),
//!   initial partial levels (1-16, dB, after level matching; also with the
//!   mean difference removed, the spectral shape), decay (1-8: median
//!   |log2| T60 ratio, octaves, of the early decay (first second) and the
//!   late decay (from 2 s)), the share of two-stage and beating partials
//!   (each over its own readable partials, and paired: over the partials
//!   both have a decay reading for, so a render's clean weak partials that
//!   the recording's noise hides do not dilute its share). Beside the late
//!   decay (M3): the same read only where the recording's partial stands
//!   20 dB over its own floor, the render over the same span.
//! - **Attack**: 10-90 % rise time, the first 100 ms envelope (1 ms RMS, dB
//!   re peak, RMS difference), the knock's level against the note, its
//!   duration (log2 ratio) and its octave-band shape.
//! - **Stereo**: correlation (broadband and per band) and balance.
//! - **The image (M4)**: per time window (0-50 ms, 50-500 ms, 0.5-3 s)
//!   and octave band, the zero-lag correlation and the left-minus-right
//!   balance ([`super::analyze::ImageWindow`]). The image's correlation
//!   error is, per window, the mean of `|render - recording|` over the
//!   bands the recording has within 40 dB of its strongest, each weighted
//!   by its share of the recording's power there, then the mean over the
//!   three windows: the broadband correlation taken apart, so errors in
//!   different bands and times cannot cancel. The balance error is the
//!   same over the balances. The knock per channel: its lag over +-3 ms,
//!   the correlation there, and its left-minus-right level.
use super::analyze::{analyze, analyze_at, analyze_to, TakeAnalysis};
use super::{band_powers, db, onset, third_octave_centres, usable_end, Signal, Stft};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU8, Ordering};

/// How a render is lined up with its recording (BASS2.md).
///
/// - **Threshold** (every scorecard before BASS2): each signal's analysis
///   reads from its own onset, the first sample at -30 dB under its peak;
///   the windows compared are the render's onset moved by its waveform
///   cross-correlation within +-5 ms. A lead-in that crosses the threshold
///   earlier in one than in the other shifts every window.
/// - **First**: the render's frame for the recording's onset is the
///   recording's distance from its first sound (-30 dB re the loudest 1
///   ms frame, [`super::arrival::first_and_main`]) added to the render's
///   first sound; the render's analysis reads from there.
/// - **Xcorr**: the lag that best correlates the two signals' amplitude
///   envelopes (0.5 ms frames, both channels, the recording's onset -20
///   ms..+200 ms, searched over +-40 ms): the body lined up with the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Threshold,
    First,
    Xcorr,
}

static ALIGN: AtomicU8 = AtomicU8::new(0);

/// Set how [`compare`] lines a render up (the process's default:
/// [`Align::Threshold`]).
pub fn set_align(a: Align) {
    ALIGN.store(a as u8, Ordering::Relaxed);
}

/// How [`compare`] lines a render up.
pub fn alignment() -> Align {
    match ALIGN.load(Ordering::Relaxed) {
        1 => Align::First,
        2 => Align::Xcorr,
        _ => Align::Threshold,
    }
}

impl Align {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "threshold" => Some(Self::Threshold),
            "first" => Some(Self::First),
            "xcorr" => Some(Self::Xcorr),
            _ => None,
        }
    }
}

/// The render's frame for the recording's onset `ox` under `how`
/// (`None` for [`Align::Threshold`], which keeps [`align`]).
fn lined_up(render: &Signal, reference: &Signal, ox: usize, how: Align) -> Option<usize> {
    match how {
        Align::Threshold => None,
        Align::First => {
            let (fr, _) = super::arrival::first_and_main(render)?;
            let (fx, _) = super::arrival::first_and_main(reference)?;
            Some((fr + ox).saturating_sub(fx))
        }
        Align::Xcorr => Some(envelope_align(render, reference, ox)),
    }
}

/// How [`compare`] lines `render` up with `reference` under the current
/// [`alignment`]: (the render's frame for the recording's onset, the
/// recording's onset, the gain that level-matches the render over the
/// first second from 20 ms before them).
pub fn line_up(render: &Signal, reference: &Signal) -> (usize, usize, f64) {
    let rate = reference.rate;
    let ox = onset(reference);
    let or = lined_up(render, reference, ox, alignment())
        .unwrap_or_else(|| align(render, reference, onset(render), ox));
    let pre = ((0.02 * rate) as usize).min(ox).min(or);
    let sec = rate as usize;
    let x = reference.power(ox - pre, ox - pre + sec);
    let r = render.power(or - pre, or - pre + sec);
    (or, ox, (x / r.max(1e-30)).sqrt())
}

/// The render frame whose amplitude envelope best correlates with the
/// recording's from `ox` (see [`Align::Xcorr`]).
pub fn envelope_align(render: &Signal, reference: &Signal, ox: usize) -> usize {
    let rate = reference.rate;
    let hop = ((0.0005 * rate) as usize).max(1);
    let env = |s: &Signal, from: isize, count: usize| -> Vec<f64> {
        (0..count)
            .map(|k| {
                let a = from + (k * hop) as isize;
                if a < 0 || a as usize + hop > s.len() {
                    0.0
                } else {
                    s.power(a as usize, a as usize + hop).sqrt()
                }
            })
            .collect()
    };
    let pre = (0.02 * rate) as isize;
    let count = ((0.22 * rate) as usize) / hop;
    let x = env(reference, ox as isize - pre, count);
    let or = onset(render) as isize;
    let max_lag = ((0.04 * rate) as isize / hop as isize) * hop as isize;
    let (mut best, mut best_at) = (f64::NEG_INFINITY, or);
    let mut d = -max_lag;
    while d <= max_lag {
        let r = env(render, or + d - pre, count);
        let (mut num, mut rr) = (0.0, 0.0);
        for (a, b) in r.iter().zip(&x) {
            num += a * b;
            rr += a * a;
        }
        let c = if rr > 0.0 { num / rr.sqrt() } else { 0.0 };
        if c > best {
            best = c;
            best_at = or + d;
        }
        d += hop as isize;
    }
    best_at.max(0) as usize
}

pub const STFT_SIZES: [usize; 4] = [128, 512, 2048, 8192];

#[derive(Clone, Debug, Default)]
pub struct Score {
    pub loudness_db: Option<f64>,
    pub level_300ms_db: f64,
    pub gain_applied_db: f64,
    pub mrstft_sc_attack: f64,
    pub mrstft_lm_attack_db: f64,
    pub mrstft_sc: f64,
    pub mrstft_lm_db: f64,
    pub band_attack_db: f64,
    pub band_early_db: f64,
    pub band_late_db: f64,
    /// The band distances above the recording's noise floor.
    pub band_attack_floor_db: f64,
    pub band_early_floor_db: f64,
    pub band_late_floor_db: f64,
    pub f0_cents: f64,
    pub b_log2: f64,
    pub partial_cents: f64,
    pub partial_level_db: f64,
    pub partial_shape_db: f64,
    pub decay_early_log2: f64,
    pub decay_late_log2: f64,
    /// M3: the late decay read only where the recording's partial stands
    /// 20 dB over its own floor, the render read over the same span
    /// (median |log2 T60 ratio| over partials 1-8). Beside
    /// `decay_late_log2`, whose recording readings bend into the room's
    /// noise on weak and long partials.
    pub decay_late_floor_log2: f64,
    pub two_stage_share: (f64, f64),
    pub beat_share: (f64, f64),
    /// The shares over partials 1-12 both have a decay reading for.
    pub two_stage_paired: (f64, f64),
    pub beat_paired: (f64, f64),
    pub rise_ms: (f64, f64),
    pub attack_env_db: f64,
    pub knock_vs_note_db: (f64, f64),
    pub knock_duration_log2: f64,
    pub knock_shape_db: f64,
    /// M3: the knock's time to fall 10 dB under its peak and its centroid
    /// (render, recording), ms and Hz, as the analysis reads them.
    pub knock_duration_10db_ms: (f64, f64),
    pub knock_centroid_hz: (f64, f64),
    pub correlation: (f64, f64),
    pub correlation_bands: ([f64; 3], [f64; 3]),
    pub balance_db: (f64, f64),
    /// M4: the image's correlation and balance errors (windows by octave
    /// bands, recording-power weighted), and its weighted correlation
    /// (render, recording).
    pub image_correlation_error: f64,
    pub image_balance_error_db: f64,
    pub image_correlation: (f64, f64),
    /// The image's correlation error per window (0-50 ms, 50-500 ms,
    /// 0.5-3 s).
    pub image_correlation_windows: Vec<f64>,
    /// M4: the knock per channel (render, recording): lag over +-3 ms
    /// (positive: right later), the correlation there, left minus right.
    pub knock_lag_ms: (f64, f64),
    pub knock_lag_correlation: (f64, f64),
    pub knock_balance_db: (f64, f64),
    /// BASS: the peaks off the transverse partials above 300 Hz over
    /// 50-550 ms (the longitudinal motion's phantoms), dB re the window's
    /// total (floored at -80), and their power-weighted centre, Hz (render,
    /// recording).
    pub phantom_db: (f64, f64),
    pub phantom_hz: (f64, f64),
    /// BASS: the steady level of the partials under 100 Hz over 50-550 ms,
    /// the render (level-matched) minus the recording, mean dB (NaN with
    /// none).
    pub low_partial_db: f64,
    /// BASS: the energy off the partials in the 31.5 and 63 Hz octave
    /// bands over 50-550 ms, the render (level-matched) minus the
    /// recording, mean dB.
    pub low_ring_db: f64,
    /// ATTACK: how the note arrives, render / recording (see
    /// [`super::arrival`]).
    pub front: (super::arrival::Front, super::arrival::Front),
    /// ATTACK: the three bands' growth from the first sound, render
    /// against recording, RMS dB ([`super::arrival::shape`]).
    pub shape_db: f64,
}

/// The BASS readings of a render against its recording (see [`Score`]'s
/// `phantom_db`, `phantom_hz`, `low_partial_db` and `low_ring_db`):
/// `gain_db` is what level-matches the render.
pub fn bass_errors(
    render: &Signal,
    ra: &TakeAnalysis,
    reference: &Signal,
    xa: &TakeAnalysis,
    gain_db: f64,
) -> ((f64, f64), (f64, f64), f64, f64) {
    bass_errors_at(
        (render, onset(render)),
        ra,
        (reference, onset(reference)),
        xa,
        gain_db,
    )
}

/// [`bass_errors`] with each signal read from the frame given beside it.
pub fn bass_errors_at(
    (render, ron): (&Signal, usize),
    ra: &TakeAnalysis,
    (reference, xon): (&Signal, usize),
    xa: &TakeAnalysis,
    gain_db: f64,
) -> ((f64, f64), (f64, f64), f64, f64) {
    let hz = |a: &TakeAnalysis| -> Vec<f64> {
        (1..400)
            .map(|n| a.series.measured_hz(n))
            .take_while(|&f| f < 20000.0)
            .collect()
    };
    let (rh, xh) = (hz(ra), hz(xa));
    let f0 = xa.series.f0;
    let (from, to) = (0.05, 0.55);
    let rw = super::bass::window(render, ron, from, to, &rh, &rh, f0);
    let xw = super::bass::window(reference, xon, from, to, &xh, &xh, f0);
    let phantom = |w: &super::bass::Window| {
        let (mut p, mut m) = (0.0, 0.0);
        for &(f, d) in &w.loose {
            let q = 10f64.powf(d / 10.0);
            p += q;
            m += q * f.log2();
        }
        (
            if p > 0.0 {
                (10.0 * p.log10()).max(-80.0)
            } else {
                -80.0
            },
            if p > 0.0 { 2f64.powf(m / p) } else { f64::NAN },
        )
    };
    let (rp, xp) = (phantom(&rw), phantom(&xw));
    // Partials under 100 Hz both found, by number.
    let mut low = Vec::new();
    for (n, &f) in xh.iter().enumerate() {
        if f >= 100.0 || !xa.series.peaks.iter().any(|p| p.n == n + 1) {
            continue;
        }
        if n < rh.len() && ra.series.peaks.iter().any(|p| p.n == n + 1) {
            low.push(rw.partial_db[n] + gain_db - xw.partial_db[n]);
        }
    }
    let low_partial = if low.is_empty() {
        f64::NAN
    } else {
        low.iter().sum::<f64>() / low.len() as f64
    };
    let ring = 0.5
        * ((rw.between_db[0] - xw.between_db[0]) + (rw.between_db[1] - xw.between_db[1]))
        + gain_db;
    ((rp.0, xp.0), (rp.1, xp.1), low_partial, ring)
}

/// The image's errors and weighted correlations: (correlation error,
/// balance error dB, render correlation, recording correlation, and the
/// correlation error per window, NaN where unread).
pub fn image_errors(
    render: &[super::analyze::ImageWindow],
    rec: &[super::analyze::ImageWindow],
) -> (f64, f64, f64, f64, Vec<f64>) {
    let (mut ec, mut eb, mut cr, mut cx, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut per = vec![f64::NAN; rec.len()];
    for (wi, (r, x)) in render.iter().zip(rec).enumerate() {
        let bands = x.left.len().min(r.left.len());
        let top = (0..bands).map(|b| x.power(b)).fold(0.0, f64::max);
        if top <= 0.0 {
            continue;
        }
        let w: Vec<f64> = (0..bands)
            .map(|b| {
                let p = x.power(b);
                if db(p) >= db(top) - 40.0 && x.correlation(b).is_finite() {
                    p
                } else {
                    0.0
                }
            })
            .collect();
        let sum: f64 = w.iter().sum();
        if sum <= 0.0 {
            continue;
        }
        let (mut c, mut b, mut wr, mut wx) = (0.0, 0.0, 0.0, 0.0);
        for (k, &wk) in w.iter().enumerate() {
            if wk == 0.0 {
                continue;
            }
            let share = wk / sum;
            // A band the render leaves silent counts as uncorrelated.
            let rc = r.correlation(k);
            let rc = if rc.is_finite() { rc } else { 0.0 };
            c += share * (rc - x.correlation(k)).abs();
            b += share * (r.balance_db(k) - x.balance_db(k)).abs();
            wr += share * rc;
            wx += share * x.correlation(k);
        }
        per[wi] = c;
        ec += c;
        eb += b;
        cr += wr;
        cx += wx;
        n += 1.0;
    }
    if n == 0.0 {
        return (f64::NAN, f64::NAN, f64::NAN, f64::NAN, per);
    }
    (ec / n, eb / n, cr / n, cx / n, per)
}

/// The knock's left-minus-right level from its per-channel octave bands, dB.
pub fn knock_balance(k: &super::residual::Knock) -> f64 {
    let sum = |v: &[f64]| v.iter().map(|d| 10f64.powf(d / 10.0)).sum::<f64>();
    db(sum(&k.bands_left_db)) - db(sum(&k.bands_right_db))
}

fn mag_frames(sig: &Signal, n: usize, from: usize, to: usize) -> (Vec<Vec<f64>>, f64) {
    let stft = Stft::new(n, n);
    let hop = n / 4;
    let bin = stft.bin_hz(sig.rate);
    let lo = (20.0 / bin).ceil().max(1.0) as usize;
    let hi = ((20000.0 / bin) as usize).min(n / 2);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut frames = Vec::new();
    let mut start = from as isize - (n / 2) as isize;
    while (start + (n / 2) as isize) < to as isize {
        let p = stft.power(sig, start, &mut a, &mut b);
        frames.push(p[lo..=hi].iter().map(|v| v.sqrt()).collect());
        start += hop as isize;
    }
    (frames, bin)
}

/// (spectral convergence, mean |log-magnitude difference| dB) at one size.
fn stft_distance(
    render: &Signal,
    reference: &Signal,
    n: usize,
    from: usize,
    to: usize,
) -> (f64, f64) {
    let (r, _) = mag_frames(render, n, from, to);
    let (x, _) = mag_frames(reference, n, from, to);
    let peak = x.iter().flatten().cloned().fold(0.0f64, f64::max);
    let eps = peak * 1e-4;
    let (mut num, mut den, mut lm, mut count) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (fr, fx) in r.iter().zip(&x) {
        for (a, b) in fr.iter().zip(fx) {
            num += (a - b) * (a - b);
            den += b * b;
            lm += (20.0 * ((a + eps) / (b + eps)).log10()).abs();
            count += 1.0;
        }
    }
    ((num / den.max(1e-30)).sqrt(), lm / count.max(1.0))
}

pub fn band_levels(sig: &Signal, from: usize, to: usize) -> Vec<f64> {
    let n = 2048;
    let stft = Stft::new(n, n);
    let hop = 480;
    let centres = third_octave_centres();
    let mut acc = vec![0.0; centres.len()];
    let mut count = 0.0f64;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut centre = from;
    while centre < to {
        let p = stft.power(sig, centre as isize - (n / 2) as isize, &mut a, &mut b);
        for (s, v) in
            acc.iter_mut()
                .zip(band_powers(&p, stft.bin_hz(sig.rate), &centres, 1.0 / 3.0))
        {
            *s += v;
        }
        count += 1.0;
        centre += hop;
    }
    acc.iter().map(|v| db(v / count.max(1.0))).collect()
}

/// RMS dB difference over the bands the recording has within `range` dB
/// of its loudest; both are floored `range + 10` dB under that, so a band
/// the render lacks costs at most that much.
fn band_distance(render: &[f64], reference: &[f64], range: f64) -> f64 {
    let top = reference.iter().cloned().fold(-300.0, f64::max);
    let floor = top - range - 10.0;
    let d: Vec<f64> = render
        .iter()
        .zip(reference)
        .filter(|(_, x)| **x >= top - range)
        .map(|(r, x)| (r.max(floor) - x.max(floor)).powi(2))
        .collect();
    if d.is_empty() {
        f64::NAN
    } else {
        (d.iter().sum::<f64>() / d.len() as f64).sqrt()
    }
}

/// The recording's noise floor per third-octave band: the quietest quarter
/// second (25 frames of 2048, hop 480, sliding by 12) over `from..to`, dB.
pub fn band_floor(sig: &Signal, from: usize, to: usize) -> Vec<f64> {
    let n = 2048;
    let stft = Stft::new(n, n);
    let hop = 480;
    let centres = third_octave_centres();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut frames: Vec<Vec<f64>> = Vec::new();
    let mut centre = from;
    while centre < to {
        let p = stft.power(sig, centre as isize - (n / 2) as isize, &mut a, &mut b);
        frames.push(band_powers(&p, stft.bin_hz(sig.rate), &centres, 1.0 / 3.0));
        centre += hop;
    }
    let mut floor = vec![f64::INFINITY; centres.len()];
    let group = 25;
    let mut start = 0;
    while start + group <= frames.len() {
        for (k, f) in floor.iter_mut().enumerate() {
            let mean = frames[start..start + group]
                .iter()
                .map(|fr| fr[k])
                .sum::<f64>()
                / group as f64;
            *f = f.min(db(mean));
        }
        start += 12;
    }
    floor
        .iter()
        .map(|f| if f.is_finite() { *f } else { -300.0 })
        .collect()
}

/// [`band_distance`] with both levels read no lower than the recording's
/// noise floor in each band.
fn band_distance_above_floor(render: &[f64], reference: &[f64], floor: &[f64], range: f64) -> f64 {
    let top = reference.iter().cloned().fold(-300.0, f64::max);
    let d: Vec<f64> = render
        .iter()
        .zip(reference)
        .zip(floor)
        .filter(|((_, x), _)| **x >= top - range)
        .map(|((r, x), fl)| {
            let f = fl.max(top - range - 10.0);
            (r.max(f) - x.max(f)).powi(2)
        })
        .collect();
    if d.is_empty() {
        f64::NAN
    } else {
        (d.iter().sum::<f64>() / d.len() as f64).sqrt()
    }
}

fn lufs(sig: &Signal) -> Option<f64> {
    let l: Vec<f32> = sig.left.iter().map(|&v| v as f32).collect();
    let r: Vec<f32> = sig.right.iter().map(|&v| v as f32).collect();
    crate::analysis::integrated_loudness(&l, &r, sig.rate)
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
}

fn median_abs(v: &[f64]) -> f64 {
    let a: Vec<f64> = v.iter().map(|x| x.abs()).collect();
    super::median(&a)
}

/// The render's frame that lines up with the recording's onset `ox`: its
/// own onset moved to the largest waveform cross-correlation (both
/// channels) over the recording's first 50 ms, within +-5 ms. An attack
/// ramp moves a threshold onset; the waveform does not.
pub fn align(render: &Signal, reference: &Signal, or: usize, ox: usize) -> usize {
    let rate = reference.rate;
    let from = ox.saturating_sub((0.005 * rate) as usize);
    let to = (ox + (0.05 * rate) as usize).min(reference.len());
    let max_lag = (0.005 * rate) as isize;
    let (mut best, mut best_d) = (f64::NEG_INFINITY, 0isize);
    for d in -max_lag..=max_lag {
        let mut acc = 0.0;
        for i in from..to {
            let j = i as isize - ox as isize + or as isize + d;
            if j < 0 || j as usize >= render.len() {
                continue;
            }
            let j = j as usize;
            acc += render.left[j] * reference.left[i] + render.right[j] * reference.right[i];
        }
        if acc > best {
            best = acc;
            best_d = d;
        }
    }
    (or as isize + best_d).max(0) as usize
}

/// Compare a render with its recording; `reference_analysis` may be passed
/// to reuse it. Returns the score and both analyses (render, recording).
pub fn compare(
    render: &Signal,
    reference: &Signal,
    midi: f64,
    reference_analysis: Option<&TakeAnalysis>,
) -> (Score, TakeAnalysis, TakeAnalysis) {
    let rate = reference.rate;
    assert_eq!(render.rate, rate, "render and recording rates differ");
    let pre = (0.02 * rate) as usize;
    let ox = onset(reference);
    let how = alignment();
    let (or, ron) = match lined_up(render, reference, ox, how) {
        Some(o) => (o, o),
        None => (align(render, reference, onset(render), ox), onset(render)),
    };
    // Lead-in: 20 ms, or less when either has less before its onset.
    let pre = pre.min(ox).min(or);
    let xr = reference.slice(ox - pre, usable_end(reference));
    let floor = band_floor(&xr, 0, xr.len());
    let span = ((6.0 * rate) as usize).min(xr.len());
    let rr = render.slice(or - pre, or - pre + span);
    let xr = xr.slice(0, span.min(rr.len()));
    let len = xr.len();
    let second = (rate as usize).min(len);
    let gain = (xr.power(0, second) / rr.power(0, second).max(1e-30)).sqrt();
    let rm = rr.scaled(gain);

    // The render is read over the span the recording is read over.
    let ra = match how {
        Align::Threshold => analyze_to(
            render,
            midi,
            Some(or + usable_end(reference).saturating_sub(ox)),
        ),
        _ => analyze_at(
            render,
            midi,
            ron,
            Some(or + usable_end(reference).saturating_sub(ox)),
        ),
    };
    let xa = match reference_analysis {
        Some(a) => a.clone(),
        None => analyze(reference, midi),
    };
    let mut s = Score {
        // Measured at the recording's level so the loudness gates see the
        // same material, then the matching gain taken back out.
        loudness_db: match (lufs(&rm), lufs(&xr)) {
            (Some(a), Some(b)) => Some(a - 20.0 * gain.log10() - b),
            _ => None,
        },
        level_300ms_db: ra.level.rms_300ms_dbfs - xa.level.rms_300ms_dbfs,
        gain_applied_db: 20.0 * gain.log10(),
        ..Score::default()
    };

    let attack_to = (pre + (0.3 * rate) as usize).min(len);
    let (mut sc_a, mut lm_a, mut sc, mut lm) = (0.0, 0.0, 0.0, 0.0);
    for &n in &STFT_SIZES {
        let (a, b) = stft_distance(&rm, &xr, n, 0, attack_to);
        sc_a += a;
        lm_a += b;
        let (a, b) = stft_distance(&rm, &xr, n, 0, len);
        sc += a;
        lm += b;
    }
    let k = STFT_SIZES.len() as f64;
    s.mrstft_sc_attack = sc_a / k;
    s.mrstft_lm_attack_db = lm_a / k;
    s.mrstft_sc = sc / k;
    s.mrstft_lm_db = lm / k;

    let windows = [(0.0, 0.05), (0.05, 0.5), (0.5, 3.0)];
    let mut bands = [0.0; 3];
    let mut above = [0.0; 3];
    for (i, (a, b)) in windows.iter().enumerate() {
        let from = pre + (a * rate) as usize;
        let to = (pre + (b * rate) as usize).min(len);
        if to > from {
            let (r, x) = (band_levels(&rm, from, to), band_levels(&xr, from, to));
            bands[i] = band_distance(&r, &x, 50.0);
            above[i] = band_distance_above_floor(&r, &x, &floor, 50.0);
        } else {
            bands[i] = f64::NAN;
            above[i] = f64::NAN;
        }
    }
    s.band_attack_db = bands[0];
    s.band_early_db = bands[1];
    s.band_late_db = bands[2];
    s.band_attack_floor_db = above[0];
    s.band_early_floor_db = above[1];
    s.band_late_floor_db = above[2];

    // Pitch: partial 1 as measured where both have it (what is heard in
    // the middle and treble), else the fitted f0.
    let p1 = |a: &TakeAnalysis| a.series.peaks.iter().find(|p| p.n == 1).map(|p| p.hz);
    s.f0_cents = match (p1(&ra), p1(&xa)) {
        (Some(a), Some(b)) => 1200.0 * (a / b).log2(),
        _ => 1200.0 * (ra.series.f0 / xa.series.f0).log2(),
    };
    s.b_log2 =
        if ra.series.b > 0.0 && xa.series.b > 0.0 && ra.series.b_measured && xa.series.b_measured {
            (ra.series.b / xa.series.b).log2()
        } else {
            f64::NAN
        };
    let mut cents = Vec::new();
    for n in 1..=16 {
        let pr = ra.series.peaks.iter().find(|p| p.n == n);
        let px = xa.series.peaks.iter().find(|p| p.n == n);
        if let (Some(a), Some(b)) = (pr, px) {
            cents.push(1200.0 * (a.hz / b.hz).log2());
        }
    }
    s.partial_cents = median_abs(&cents);
    let g_db = 20.0 * gain.log10();
    let mut lv = Vec::new();
    for n in 0..16 {
        if let (Some(a), Some(b)) = (ra.lives.get(n), xa.lives.get(n)) {
            if a.initial_db > -150.0
                && b.initial_db > -150.0
                && b.initial_db > xa.lives[0].initial_db.max(-150.0) - 70.0
            {
                lv.push(a.initial_db + g_db - b.initial_db);
            }
        }
    }
    s.partial_level_db = rms(&lv);
    let mean = if lv.is_empty() {
        0.0
    } else {
        lv.iter().sum::<f64>() / lv.len() as f64
    };
    s.partial_shape_db = rms(&lv.iter().map(|v| v - mean).collect::<Vec<_>>());
    let t60 = |slope: Option<f64>| slope.filter(|s| *s < 0.0).map(|s| -60.0 / s);
    let (mut early, mut late) = (Vec::new(), Vec::new());
    for n in 0..8 {
        if let (Some(a), Some(b)) = (ra.lives.get(n), xa.lives.get(n)) {
            if let (Some(ta), Some(tb)) = (t60(a.early_slope), t60(b.early_slope)) {
                early.push((ta / tb).log2());
            }
            if let (Some(ta), Some(tb)) = (t60(a.late_slope), t60(b.late_slope)) {
                late.push((ta.min(999.0) / tb.min(999.0)).log2());
            }
        }
    }
    s.decay_early_log2 = median_abs(&early);
    s.decay_late_log2 = median_abs(&late);
    let mut above = Vec::new();
    for n in 0..8 {
        let (Some(er), Some(ex)) = (ra.envelopes.get(n), xa.envelopes.get(n)) else {
            continue;
        };
        let Some((sx, from, to)) = super::partials::late_above_floor(ex, xa.envelope_hop) else {
            continue;
        };
        if let (Some(tb), Some(ta)) = (
            t60(Some(sx)),
            t60(super::partials::slope_over(er, ra.envelope_hop, from, to)),
        ) {
            above.push((ta.min(999.0) / tb.min(999.0)).log2());
        }
    }
    s.decay_late_floor_log2 = median_abs(&above);
    let (r2, rb, _) = ra.shares(12);
    let (x2, xb, _) = xa.shares(12);
    s.two_stage_share = (r2, x2);
    s.beat_share = (rb, xb);
    let both: Vec<usize> = (0..12)
        .filter(|&n| {
            ra.lives.get(n).is_some_and(|l| l.slope.is_some())
                && xa.lives.get(n).is_some_and(|l| l.slope.is_some())
        })
        .collect();
    let share = |a: &TakeAnalysis, f: &dyn Fn(&super::partials::Life) -> bool| {
        if both.is_empty() {
            f64::NAN
        } else {
            both.iter().filter(|&&n| f(&a.lives[n])).count() as f64 / both.len() as f64
        }
    };
    s.two_stage_paired = (
        share(&ra, &|l| l.two_stage.is_some()),
        share(&xa, &|l| l.two_stage.is_some()),
    );
    s.beat_paired = (
        share(&ra, &|l| l.beat.is_some()),
        share(&xa, &|l| l.beat.is_some()),
    );

    s.rise_ms = (ra.level.rise_ms, xa.level.rise_ms);
    let env: Vec<f64> = ra
        .level
        .attack_env_db
        .iter()
        .zip(&xa.level.attack_env_db)
        .map(|(a, b)| a.max(-60.0) - b.max(-60.0))
        .collect();
    s.attack_env_db = rms(&env);
    s.knock_vs_note_db = (ra.knock.energy_vs_note_db, xa.knock.energy_vs_note_db);
    s.knock_duration_log2 = (ra.knock.duration_ms.max(1.0) / xa.knock.duration_ms.max(1.0)).log2();
    // Knock shape: band differences with the mean removed, bands the
    // recording's knock has within 40 dB of its loudest band.
    let top = xa.knock.bands_db.iter().cloned().fold(-300.0, f64::max);
    let kd: Vec<f64> = ra
        .knock
        .bands_db
        .iter()
        .zip(&xa.knock.bands_db)
        .filter(|(_, x)| **x >= top - 40.0)
        .map(|(a, b)| a - b)
        .collect();
    let km = if kd.is_empty() {
        0.0
    } else {
        kd.iter().sum::<f64>() / kd.len() as f64
    };
    s.knock_shape_db = rms(&kd.iter().map(|v| v - km).collect::<Vec<_>>());
    s.knock_duration_10db_ms = (ra.knock.duration_10db_ms, xa.knock.duration_10db_ms);
    s.knock_centroid_hz = (ra.knock.centroid_hz, xa.knock.centroid_hz);
    s.correlation = (ra.stereo.correlation, xa.stereo.correlation);
    s.correlation_bands = (
        [
            ra.stereo.correlation_low,
            ra.stereo.correlation_mid,
            ra.stereo.correlation_high,
        ],
        [
            xa.stereo.correlation_low,
            xa.stereo.correlation_mid,
            xa.stereo.correlation_high,
        ],
    );
    s.balance_db = (ra.stereo.balance_db, xa.stereo.balance_db);
    let (ec, eb, cr, cx, per) = image_errors(&ra.stereo.image, &xa.stereo.image);
    s.image_correlation_windows = per;
    s.image_correlation_error = ec;
    s.image_balance_error_db = eb;
    s.image_correlation = (cr, cx);
    s.knock_lag_ms = (ra.knock.lag_wide_ms, xa.knock.lag_wide_ms);
    s.knock_lag_correlation = (ra.knock.lag_wide_correlation, xa.knock.lag_wide_correlation);
    s.knock_balance_db = (knock_balance(&ra.knock), knock_balance(&xa.knock));
    let (pd, ph, lp, lr) =
        bass_errors_at((render, ron), &ra, (reference, ox), &xa, s.gain_applied_db);
    s.phantom_db = pd;
    s.phantom_hz = ph;
    s.low_partial_db = lp;
    s.low_ring_db = lr;
    s.front = (
        super::arrival::read(render),
        super::arrival::read(reference),
    );
    s.shape_db = super::arrival::shape_distance(
        &super::arrival::shape(render),
        &super::arrival::shape(reference),
    );
    (s, ra, xa)
}

fn f(v: f64, d: i32) -> Value {
    if v.is_finite() {
        json!(super::r(v, d))
    } else {
        Value::Null
    }
}

impl Score {
    pub fn to_json(&self) -> Value {
        json!({
            "loudness_db": self.loudness_db.map_or(Value::Null, |v| f(v, 2)),
            "level_300ms_db": f(self.level_300ms_db, 2),
            "gain_applied_db": f(self.gain_applied_db, 2),
            "mrstft": {
                "sc_attack": f(self.mrstft_sc_attack, 4), "lm_attack_db": f(self.mrstft_lm_attack_db, 3),
                "sc": f(self.mrstft_sc, 4), "lm_db": f(self.mrstft_lm_db, 3),
            },
            "band_db": { "attack": f(self.band_attack_db, 2), "early": f(self.band_early_db, 2), "late": f(self.band_late_db, 2) },
            "band_above_floor_db": { "attack": f(self.band_attack_floor_db, 2), "early": f(self.band_early_floor_db, 2), "late": f(self.band_late_floor_db, 2) },
            "partials": {
                "f0_cents": f(self.f0_cents, 2), "b_log2": f(self.b_log2, 3), "partial_cents": f(self.partial_cents, 2),
                "level_db": f(self.partial_level_db, 2), "shape_db": f(self.partial_shape_db, 2),
                "decay_early_log2": f(self.decay_early_log2, 3), "decay_late_log2": f(self.decay_late_log2, 3),
                "decay_late_above_floor_log2": f(self.decay_late_floor_log2, 3),
                "two_stage_share": [f(self.two_stage_share.0, 2), f(self.two_stage_share.1, 2)],
                "beat_share": [f(self.beat_share.0, 2), f(self.beat_share.1, 2)],
                "two_stage_paired": [f(self.two_stage_paired.0, 2), f(self.two_stage_paired.1, 2)],
                "beat_paired": [f(self.beat_paired.0, 2), f(self.beat_paired.1, 2)],
            },
            "attack": {
                "rise_ms": [f(self.rise_ms.0, 1), f(self.rise_ms.1, 1)],
                "envelope_db": f(self.attack_env_db, 2),
                "knock_vs_note_db": [f(self.knock_vs_note_db.0, 2), f(self.knock_vs_note_db.1, 2)],
                "knock_duration_log2": f(self.knock_duration_log2, 3),
                "knock_shape_db": f(self.knock_shape_db, 2),
                "knock_duration_10db_ms": [f(self.knock_duration_10db_ms.0, 1), f(self.knock_duration_10db_ms.1, 1)],
                "knock_centroid_hz": [f(self.knock_centroid_hz.0, 0), f(self.knock_centroid_hz.1, 0)],
            },
            "stereo": {
                "correlation": [f(self.correlation.0, 3), f(self.correlation.1, 3)],
                "correlation_bands": [
                    self.correlation_bands.0.iter().map(|v| f(*v, 3)).collect::<Vec<_>>(),
                    self.correlation_bands.1.iter().map(|v| f(*v, 3)).collect::<Vec<_>>()],
                "balance_db": [f(self.balance_db.0, 2), f(self.balance_db.1, 2)],
            },
            "image": {
                "correlation_error": f(self.image_correlation_error, 3),
                "correlation_error_windows": self.image_correlation_windows.iter().map(|v| f(*v, 3)).collect::<Vec<_>>(),
                "balance_error_db": f(self.image_balance_error_db, 2),
                "correlation": [f(self.image_correlation.0, 3), f(self.image_correlation.1, 3)],
                "knock_lag_ms": [f(self.knock_lag_ms.0, 3), f(self.knock_lag_ms.1, 3)],
                "knock_lag_correlation": [f(self.knock_lag_correlation.0, 3), f(self.knock_lag_correlation.1, 3)],
                "knock_balance_db": [f(self.knock_balance_db.0, 2), f(self.knock_balance_db.1, 2)],
            },
        })
    }
}
