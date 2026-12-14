//! Everything measured on one take (a recording, or a render of the same
//! key and velocity).
use super::partials::{self, Life, Series};
use super::residual::{self, Knock};
use super::{
    band_powers, centroid, db, median, onset, third_octave_centres, usable_end, Signal, Stft,
};
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde_json::{json, Value};

/// How many partials get an envelope.
pub const TRACKED: usize = 40;

#[derive(Clone, Debug)]
pub struct TakeAnalysis {
    pub midi: f64,
    pub seconds: f64,
    pub onset_seconds: f64,
    pub usable_seconds: f64,
    pub series: Series,
    pub lives: Vec<Life>,
    /// The tracked partials' envelopes (5 ms frames from the onset), kept
    /// for readings over another take's span; not written to JSON.
    pub envelopes: Vec<partials::Envelope>,
    pub envelope_hop: f64,
    pub envelope_window: usize,
    pub level: Level,
    pub spectrum: AttackSpectrum,
    pub knock: Knock,
    pub stereo: Stereo,
    pub noise: Noise,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub peak_dbfs: f64,
    /// Mean power of both channels over the first 100 ms / 300 ms, dBFS.
    pub rms_100ms_dbfs: f64,
    pub rms_300ms_dbfs: f64,
    pub lufs: Option<f64>,
    /// 10 %-90 % rise of the 1 ms envelope to its peak, ms.
    pub rise_ms: f64,
    /// 1 ms envelope over the first 100 ms, dB re its peak.
    pub attack_env_db: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttackSpectrum {
    /// Third-octave bands 25 Hz-16 kHz over 0-50 ms and 0.5-1.0 s, dBFS.
    pub bands_attack_db: Vec<f64>,
    pub bands_late_db: Vec<f64>,
    pub centroid_attack_hz: f64,
    pub centroid_late_hz: f64,
    /// From the partials' initial levels: power-weighted centroid, partials
    /// within 40 dB of the strongest, and the slope of level against
    /// log2 frequency (dB per octave).
    pub partial_centroid_hz: f64,
    pub partials_within_40db: usize,
    pub slope_db_per_octave: f64,
    /// Partial numbers (2..40) with a dip of 10 dB or more under the mean
    /// of their neighbours: candidate strike-position notches.
    pub dips: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stereo {
    /// Left minus right level, dB, over 0-1 s.
    pub balance_db: f64,
    /// Zero-lag correlation over 0-1 s, broadband and in bands
    /// (< 300 Hz, 300 Hz-2 kHz, > 2 kHz), and 1-3 s broadband.
    pub correlation: f64,
    pub correlation_low: f64,
    pub correlation_mid: f64,
    pub correlation_high: f64,
    pub correlation_late: f64,
    /// Lag of the cross-correlation's largest magnitude within +-1.5 ms
    /// (positive: right later), ms, and its value (signed).
    pub lag_ms: f64,
    pub lag_correlation: f64,
    /// M4: the image by time window ([`IMAGE_WINDOWS`]) and octave band
    /// (31.5 Hz-16 kHz): each channel's power and their cross power.
    pub image: Vec<ImageWindow>,
}

/// The windows the image is read over, seconds from the onset: the attack,
/// the first half second and the tail to 3 s (the band distances' windows).
pub const IMAGE_WINDOWS: [(f64, f64); 3] = [(0.0, 0.05), (0.05, 0.5), (0.5, 3.0)];

/// One window of the image: per octave band, the left and right powers
/// and their cross power `Re sum L R*` (one rectangular-window FFT of each
/// channel over the window, zero-padded to twice its length).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ImageWindow {
    pub left: Vec<f64>,
    pub right: Vec<f64>,
    pub cross: Vec<f64>,
}

impl ImageWindow {
    /// Band `b`'s left-minus-right level, dB.
    pub fn balance_db(&self, b: usize) -> f64 {
        db(self.left[b]) - db(self.right[b])
    }
    /// Band `b`'s zero-lag correlation (NaN when a channel is silent).
    pub fn correlation(&self, b: usize) -> f64 {
        let d = (self.left[b] * self.right[b]).sqrt();
        if d > 0.0 {
            self.cross[b] / d
        } else {
            f64::NAN
        }
    }
    /// Band `b`'s power, both channels' mean.
    pub fn power(&self, b: usize) -> f64 {
        0.5 * (self.left[b] + self.right[b])
    }
}

/// The image of `sig` over `from..to` (see [`ImageWindow`]).
pub fn image_window(sig: &Signal, from: usize, to: usize) -> ImageWindow {
    let to = to.min(sig.len());
    let centres = super::octave_centres();
    let len = to.saturating_sub(from);
    if len < 64 {
        return ImageWindow {
            left: vec![0.0; centres.len()],
            right: vec![0.0; centres.len()],
            cross: vec![0.0; centres.len()],
        };
    }
    let n = (2 * len).next_power_of_two();
    let fwd = FftPlanner::new().plan_fft_forward(n);
    let mut l: Vec<Complex<f64>> = vec![Complex::new(0.0, 0.0); n];
    let mut r = l.clone();
    for i in 0..len {
        l[i].re = sig.left[from + i];
        r[i].re = sig.right[from + i];
    }
    fwd.process(&mut l);
    fwd.process(&mut r);
    let bin = sig.rate / n as f64;
    let mut out = ImageWindow::default();
    for &c in &centres {
        let (lo, hi) = (c * 2f64.powf(-0.5), c * 2f64.powf(0.5));
        let (mut x, mut pl, mut pr) = (0.0, 0.0, 0.0);
        for k in 1..n / 2 {
            let f = k as f64 * bin;
            if f >= lo && f < hi {
                x += (l[k] * r[k].conj()).re;
                pl += l[k].norm_sqr();
                pr += r[k].norm_sqr();
            }
        }
        // Per sample, as `Signal::power` reads it (Parseval, one side).
        let s = 2.0 / (n as f64 * len as f64);
        out.left.push(pl * s);
        out.right.push(pr * s);
        out.cross.push(x * s);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Noise {
    /// Level before the onset, dBFS (None under 1 ms of pre-roll).
    pub preroll_dbfs: Option<f64>,
    /// The first 3 ms of the file, dBFS (the quietest pre-roll there is).
    pub first_3ms_dbfs: Option<f64>,
    pub preroll_ms: f64,
    /// Quietest 100 ms over the usable span, dBFS, and the last 100 ms.
    pub quietest_dbfs: f64,
    pub end_dbfs: f64,
}

fn stereo(sig: &Signal, from: usize, to: usize) -> (f64, [f64; 4], f64, f64) {
    let to = to.min(sig.len());
    let len = to.saturating_sub(from);
    if len < 1024 {
        return (f64::NAN, [f64::NAN; 4], f64::NAN, f64::NAN);
    }
    let n = (2 * len).next_power_of_two();
    let mut planner = FftPlanner::new();
    let fwd = planner.plan_fft_forward(n);
    let inv = planner.plan_fft_inverse(n);
    let mut l: Vec<Complex<f64>> = vec![Complex::new(0.0, 0.0); n];
    let mut r = l.clone();
    for i in 0..len {
        l[i].re = sig.left[from + i];
        r[i].re = sig.right[from + i];
    }
    fwd.process(&mut l);
    fwd.process(&mut r);
    let bin = sig.rate / n as f64;
    let band = |lo: f64, hi: f64| {
        let (mut x, mut pl, mut pr) = (0.0, 0.0, 0.0);
        for k in 1..n / 2 {
            let f = k as f64 * bin;
            if f >= lo && f < hi {
                x += (l[k] * r[k].conj()).re;
                pl += l[k].norm_sqr();
                pr += r[k].norm_sqr();
            }
        }
        if pl > 0.0 && pr > 0.0 {
            x / (pl * pr).sqrt()
        } else {
            f64::NAN
        }
    };
    let corr = [
        band(0.0, 24000.0),
        band(0.0, 300.0),
        band(300.0, 2000.0),
        band(2000.0, 24000.0),
    ];
    let balance = db(sig.left[from..to].iter().map(|v| v * v).sum::<f64>())
        - db(sig.right[from..to].iter().map(|v| v * v).sum::<f64>());
    // Cross-correlation: IFFT of L conj(R); index d is sum l[i + d] r[i].
    let mut x: Vec<Complex<f64>> = l.iter().zip(&r).map(|(a, b)| a * b.conj()).collect();
    inv.process(&mut x);
    let el: f64 = sig.left[from..to].iter().map(|v| v * v).sum();
    let er: f64 = sig.right[from..to].iter().map(|v| v * v).sum();
    let norm = (el * er).sqrt() * n as f64;
    let max_lag = (0.0015 * sig.rate) as isize;
    let (mut best_lag, mut best) = (0isize, 0.0f64);
    for d in -max_lag..=max_lag {
        let idx = if d >= 0 {
            d as usize
        } else {
            (n as isize + d) as usize
        };
        let v = x[idx].re / norm;
        if v.abs() > best.abs() {
            best = v;
            best_lag = d;
        }
    }
    // x[d] = sum l[i + d] r[i]: positive d means left lags right; report
    // positive as "right later".
    (balance, corr, -best_lag as f64 / sig.rate * 1000.0, best)
}

/// The attack as the analysis reads it from onset frame `on`: the 10 %-90
/// % rise of the 1 ms envelope's amplitude to its peak in the first 100
/// ms, ms, and that envelope (dB re its peak).
pub fn attack(sig: &Signal, on: usize) -> (f64, Vec<f64>) {
    let ms = (0.001 * sig.rate) as usize;
    let env: Vec<f64> = (0..100)
        .map(|k| db(sig.power(on + k * ms, on + (k + 1) * ms)))
        .collect();
    let emax = env.iter().cloned().fold(-200.0, f64::max);
    let ipk = env.iter().position(|&v| v == emax).unwrap_or(0);
    // Rise on amplitude: 10 % and 90 % of the peak's amplitude.
    let lin: Vec<f64> = env.iter().map(|d| 10f64.powf(d / 20.0)).collect();
    let top = lin[ipk];
    let t10 = lin.iter().position(|&v| v >= 0.1 * top).unwrap_or(0);
    let t90 = lin.iter().position(|&v| v >= 0.9 * top).unwrap_or(0);
    (
        (t90 as f64 - t10 as f64).max(0.0),
        env.iter().map(|v| v - emax).collect(),
    )
}

/// Analyse one take of `midi`.
pub fn analyze(sig: &Signal, midi: f64) -> TakeAnalysis {
    analyze_to(sig, midi, None)
}

/// Analyse one take of `midi` up to frame `end` (default: [`usable_end`]).
pub fn analyze_to(sig: &Signal, midi: f64, end: Option<usize>) -> TakeAnalysis {
    analyze_at(sig, midi, onset(sig), end)
}

/// Analyse one take of `midi` read from frame `on` (in place of its own
/// [`onset`]: a render lined up with its recording, BASS2.md) up to frame
/// `end` (default: [`usable_end`]).
pub fn analyze_at(sig: &Signal, midi: f64, on: usize, end: Option<usize>) -> TakeAnalysis {
    let rate = sig.rate;
    let end = end
        .unwrap_or_else(|| usable_end(sig))
        .max(on + (0.2 * rate) as usize)
        .min(sig.len());
    let series = partials::series(sig, on, end, midi);
    let ns: Vec<usize> = (1..=TRACKED)
        .filter(|&n| series.hz(n) < 0.45 * rate)
        .collect();
    let envs = partials::track(sig, on, end, &series, &ns);
    let window_s = envs.window as f64 / rate;
    let lives: Vec<Life> = envs
        .partials
        .iter()
        .map(|e| partials::life(e, envs.hop_seconds, window_s))
        .collect();

    // Level.
    let peak = sig
        .left
        .iter()
        .chain(&sig.right)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    let ms = (0.001 * rate) as usize;
    let (rise_ms, attack_env_db) = attack(sig, on);
    let lf: Vec<f32> = sig.left.iter().map(|&v| v as f32).collect();
    let rf: Vec<f32> = sig.right.iter().map(|&v| v as f32).collect();
    let level = Level {
        peak_dbfs: 20.0 * peak.max(1e-12).log10(),
        rms_100ms_dbfs: db(sig.power(on, on + 100 * ms)),
        rms_300ms_dbfs: db(sig.power(on, on + 300 * ms)),
        lufs: crate::analysis::integrated_loudness(&lf, &rf, rate),
        rise_ms,
        attack_env_db,
    };

    // Attack spectrum.
    let n = 4096;
    let short = Stft::new((0.05 * rate) as usize, n);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let pa = short.power(sig, on as isize, &mut a, &mut b);
    let late_n = (0.5 * rate) as usize;
    let long = Stft::new(late_n, late_n.next_power_of_two());
    let pl = long.power(sig, (on + late_n) as isize, &mut a, &mut b);
    let centres = third_octave_centres();
    let w = 1.0 / 3.0;
    let bands_attack: Vec<f64> = band_powers(&pa, short.bin_hz(rate), &centres, w)
        .iter()
        .map(|&p| db(p))
        .collect();
    let bands_late: Vec<f64> = band_powers(&pl, long.bin_hz(rate), &centres, w)
        .iter()
        .map(|&p| db(p))
        .collect();
    let init: Vec<(f64, f64)> = lives
        .iter()
        .filter(|l| l.initial_db > -150.0)
        .map(|l| (l.hz, l.initial_db))
        .collect();
    let strongest = init.iter().map(|x| x.1).fold(-200.0, f64::max);
    let (mut num, mut den) = (0.0, 0.0);
    for &(hz, d) in &init {
        let p = 10f64.powf(d / 10.0);
        num += hz * p;
        den += p;
    }
    let within: Vec<&(f64, f64)> = init.iter().filter(|x| x.1 >= strongest - 40.0).collect();
    // Slope over partials within 60 dB.
    let pts: Vec<(f64, f64)> = init
        .iter()
        .filter(|x| x.1 >= strongest - 60.0)
        .map(|&(hz, d)| ((hz / series.f0).log2(), d))
        .collect();
    let slope = if pts.len() >= 3 {
        let m = pts.len() as f64;
        let mx = pts.iter().map(|p| p.0).sum::<f64>() / m;
        let my = pts.iter().map(|p| p.1).sum::<f64>() / m;
        let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
        let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
        if sxx > 0.0 {
            sxy / sxx
        } else {
            f64::NAN
        }
    } else {
        f64::NAN
    };
    let mut dips = Vec::new();
    for k in 1..lives.len().saturating_sub(1) {
        let (p, c, nx) = (
            lives[k - 1].initial_db,
            lives[k].initial_db,
            lives[k + 1].initial_db,
        );
        if p < -150.0 || nx < -150.0 || c < -150.0 {
            continue;
        }
        if c < strongest - 70.0 {
            continue;
        }
        if 0.5 * (p + nx) - c >= 10.0 {
            dips.push(lives[k].n);
        }
    }
    let spectrum = AttackSpectrum {
        bands_attack_db: bands_attack,
        bands_late_db: bands_late,
        centroid_attack_hz: centroid(&pa, short.bin_hz(rate)),
        centroid_late_hz: centroid(&pl, long.bin_hz(rate)),
        partial_centroid_hz: if den > 0.0 { num / den } else { f64::NAN },
        partials_within_40db: within.len(),
        slope_db_per_octave: slope,
        dips,
    };

    // Knock: subtract every partial the series found, plus the fitted
    // positions of unfound ones up to the highest found.
    let top_n = series.peaks.iter().map(|p| p.n).max().unwrap_or(0);
    let found: Vec<f64> = (1..=top_n)
        .filter(|&k| series.peaks.iter().any(|p| p.n == k))
        .map(|k| series.measured_hz(k))
        .collect();
    let knock = residual::knock(sig, on, end, series.f0, &found);

    let (balance, corr, lag, lagc) = stereo(sig, on, on + rate as usize);
    let (_, corr_late, _, _) = stereo(sig, on + rate as usize, on + 3 * rate as usize);
    let stereo = Stereo {
        balance_db: balance,
        correlation: corr[0],
        correlation_low: corr[1],
        correlation_mid: corr[2],
        correlation_high: corr[3],
        correlation_late: corr_late[0],
        lag_ms: lag,
        lag_correlation: lagc,
        image: IMAGE_WINDOWS
            .iter()
            .map(|(a, b)| {
                image_window(
                    sig,
                    on + (a * rate) as usize,
                    (on + (b * rate) as usize).min(end),
                )
            })
            .collect(),
    };

    let tenth = (0.1 * rate) as usize;
    let pre_end = on.saturating_sub(ms);
    let mut quiet = f64::INFINITY;
    let mut i = on;
    while i + tenth <= end {
        quiet = quiet.min(db(sig.power(i, i + tenth)));
        i += tenth / 2;
    }
    let noise = Noise {
        preroll_dbfs: (pre_end >= ms).then(|| db(sig.power(0, pre_end))),
        preroll_ms: on as f64 / rate * 1000.0,
        first_3ms_dbfs: (on >= 4 * ms).then(|| db(sig.power(0, 3 * ms))),
        quietest_dbfs: quiet,
        end_dbfs: db(sig.power(end.saturating_sub(tenth), end)),
    };

    TakeAnalysis {
        midi,
        seconds: sig.seconds(),
        onset_seconds: on as f64 / rate,
        usable_seconds: (end - on) as f64 / rate,
        series,
        lives,
        envelopes: envs.partials,
        envelope_hop: envs.hop_seconds,
        envelope_window: envs.window,
        level,
        spectrum,
        knock,
        stereo,
        noise,
    }
}

fn f(v: f64, d: i32) -> Value {
    if v.is_finite() {
        json!(super::r(v, d))
    } else {
        Value::Null
    }
}
fn fo(v: Option<f64>, d: i32) -> Value {
    v.map_or(Value::Null, |v| f(v, d))
}

impl TakeAnalysis {
    /// Median over the first `k` partials with a reading of `get`.
    pub fn median_of(&self, k: usize, get: impl Fn(&Life) -> Option<f64>) -> Option<f64> {
        let v: Vec<f64> = self
            .lives
            .iter()
            .take(k)
            .filter_map(&get)
            .filter(|x| x.is_finite())
            .collect();
        (!v.is_empty()).then(|| median(&v))
    }
    /// Share of the first `k` partials with a decay reading that are two-stage / beat.
    pub fn shares(&self, k: usize) -> (f64, f64, usize) {
        let read: Vec<&Life> = self
            .lives
            .iter()
            .take(k)
            .filter(|l| l.slope.is_some())
            .collect();
        if read.is_empty() {
            return (f64::NAN, f64::NAN, 0);
        }
        let two = read.iter().filter(|l| l.two_stage.is_some()).count() as f64;
        let beat = read.iter().filter(|l| l.beat.is_some()).count() as f64;
        (
            two / read.len() as f64,
            beat / read.len() as f64,
            read.len(),
        )
    }

    pub fn to_json(&self) -> Value {
        let lives: Vec<Value> = self
            .lives
            .iter()
            .enumerate()
            .map(|(i, l)| {
                // M3: the late decay read above the take's own floor.
                let floor = self
                    .envelopes
                    .get(i)
                    .and_then(|e| partials::late_above_floor(e, self.envelope_hop))
                    .map(|r| r.0);
                json!({
                    "n": l.n, "hz": f(l.hz, 3), "initial_db": f(l.initial_db, 2),
                    "peak_s": f(l.peak_seconds, 3), "span_s": f(l.span_seconds, 2),
                    "slope_db_s": fo(l.slope, 3), "t60_s": fo(l.t60, 3),
                    "early_db_s": fo(l.early_slope, 3), "late_db_s": fo(l.late_slope, 3),
                    "late_above_floor_db_s": fo(floor, 3),
                    "two_stage": l.two_stage.map_or(Value::Null, |t| json!({
                        "prompt_db_s": f(t.prompt, 3), "after_db_s": f(t.after, 3),
                        "prompt_t60_s": f(t.prompt_t60(), 3), "after_t60_s": f(t.after_t60(), 3),
                        "knee_s": f(t.knee_seconds, 3), "knee_drop_db": f(t.knee_drop_db, 2)})),
                    "beat": l.beat.map_or(Value::Null, |b| json!({
                        "hz": f(b.hz, 3), "depth_db": f(b.depth_db, 2), "share": f(b.share, 3)})),
                    "wobble_db": fo(l.wobble_db, 2),
                })
            })
            .collect();
        json!({
            "midi": self.midi,
            "seconds": f(self.seconds, 3),
            "onset_s": f(self.onset_seconds, 4),
            "usable_s": f(self.usable_seconds, 3),
            "series": {
                "f0_hz": f(self.series.f0, 4), "cents_vs_et": f(self.series.cents_vs_et, 2),
                "b": f(self.series.b, 8), "b_measured": self.series.b_measured, "partials_found": self.series.peaks.len(),
                "highest_found": self.series.peaks.iter().map(|p| p.n).max().unwrap_or(0),
                "searched": self.series.searched, "rms_cents": f(self.series.rms_cents, 2),
                "peaks": self.series.peaks.iter().map(|p| json!([p.n, f(p.hz, 3), f(p.db, 2), f(p.cents, 2)])).collect::<Vec<_>>(),
            },
            "envelope_window": self.envelope_window,
            "partials": lives,
            "level": {
                "peak_dbfs": f(self.level.peak_dbfs, 2), "rms_100ms_dbfs": f(self.level.rms_100ms_dbfs, 2),
                "rms_300ms_dbfs": f(self.level.rms_300ms_dbfs, 2), "lufs": fo(self.level.lufs, 2),
                "rise_ms": f(self.level.rise_ms, 1),
            },
            "spectrum": {
                "bands_attack_db": self.spectrum.bands_attack_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
                "bands_late_db": self.spectrum.bands_late_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
                "centroid_attack_hz": f(self.spectrum.centroid_attack_hz, 0),
                "centroid_late_hz": f(self.spectrum.centroid_late_hz, 0),
                "partial_centroid_hz": f(self.spectrum.partial_centroid_hz, 0),
                "partials_within_40db": self.spectrum.partials_within_40db,
                "slope_db_per_octave": f(self.spectrum.slope_db_per_octave, 2),
                "dips": self.spectrum.dips,
            },
            "knock": {
                "peak_dbfs": f(self.knock.peak_dbfs, 2), "peak_vs_note_db": f(self.knock.peak_vs_note_db, 2),
                "energy_vs_note_db": f(self.knock.energy_vs_note_db, 2), "duration_ms": f(self.knock.duration_ms, 1),
                "duration_10db_ms": f(self.knock.duration_10db_ms, 1), "lag_ms": f(self.knock.lag_ms, 3), "lag_correlation": f(self.knock.lag_correlation, 3),
                "late_floor_vs_note_db": f(self.knock.late_floor_vs_note_db, 2),
                "bands_db": self.knock.bands_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
                "band_loss_db": self.knock.band_loss_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
                "centroid_hz": f(self.knock.centroid_hz, 0),
                "lag_wide_ms": f(self.knock.lag_wide_ms, 3), "lag_wide_correlation": f(self.knock.lag_wide_correlation, 3),
                "bands_left_db": self.knock.bands_left_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
                "bands_right_db": self.knock.bands_right_db.iter().map(|v| f(*v, 1)).collect::<Vec<_>>(),
            },
            "stereo": {
                "balance_db": f(self.stereo.balance_db, 2), "correlation": f(self.stereo.correlation, 3),
                "correlation_low": f(self.stereo.correlation_low, 3), "correlation_mid": f(self.stereo.correlation_mid, 3),
                "correlation_high": f(self.stereo.correlation_high, 3), "correlation_late": f(self.stereo.correlation_late, 3),
                "lag_ms": f(self.stereo.lag_ms, 3), "lag_correlation": f(self.stereo.lag_correlation, 3),
                "image": self.stereo.image.iter().map(|w| json!({
                    "balance_db": (0..w.left.len()).map(|b| f(w.balance_db(b), 2)).collect::<Vec<_>>(),
                    "correlation": (0..w.left.len()).map(|b| f(w.correlation(b), 3)).collect::<Vec<_>>(),
                    "power_db": (0..w.left.len()).map(|b| f(db(w.power(b)), 1)).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            },
            "noise": {
                "preroll_dbfs": fo(self.noise.preroll_dbfs, 1), "preroll_ms": f(self.noise.preroll_ms, 1), "first_3ms_dbfs": fo(self.noise.first_3ms_dbfs, 1),
                "quietest_100ms_dbfs": f(self.noise.quietest_dbfs, 1), "end_dbfs": f(self.noise.end_dbfs, 1),
            },
        })
    }
}
