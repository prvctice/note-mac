//! Every rack unit sounds the same at 44.1, 48 and 96 kHz and at any block
//! size (the Rotary's own test, `chain::rotary::rate_tests`, extended to
//! the whole Add menu and the rack-only types).
//!
//! Each unit is built exactly as a strip builds it (a [`Unit`] from its
//! block, [`compile_rack`], `prepare_values` at the host's rate) and fed
//! a fixed input written as a function of time, so every rate hears the
//! same sound. Per unit:
//!
//! - **Block size**: at every rate the unit is run in 128-frame blocks,
//!   512-frame blocks and an irregular pattern (1, 7, 64, 333, 128, 5,
//!   1000, 17 ...), the way a host hands it buffers; the samples must be
//!   bit-identical. (`Chain::process` runs frame by frame and every unit's
//!   control-rate work counts its own frames, never the host's buffers,
//!   so this holds by construction; the test keeps it so.)
//!
//! Where a unit legitimately differs between rates (a bilinear or
//! matched-exponential filter near a rate's Nyquist, the amp's
//! anti-aliasing droop, a sample-and-hold on each rate's frame grid, the
//! limiter's 15-frame detector delay) the tolerance says so and why, with
//! the measured difference.
//! - **Rate**: the unit's characteristic measures (LFO rate in Hz, depth in
//!   dB, delay times in ms, decay times, filter gains, gain reduction,
//!   attack and release times ...) at 44.1 and 96 kHz must match 48 kHz
//!   within the tolerance written next to each measure. Where a measure is
//!   a curve over time (an envelope, a pitch track, a filter sweep), the
//!   largest difference from 48 kHz's curve is compared too.
//!
//! `cargo test -p note-instrument rack_rates -- --nocapture` prints every
//! number.
use crate::chain::NoFiles;
use crate::rack::{compile_rack, Unit};
use note_dsp::chain::{Chain, Keys, Stereo};
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};

const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];
const IRREGULAR: [usize; 8] = [1, 7, 64, 333, 128, 5, 1000, 17];

/// A frame reader on the running chain (a meter), sampled every frame.
type Probe = fn(&Chain) -> f64;

/// How close a measure must come to 48 kHz's.
#[derive(Clone, Copy, Debug)]
enum Tol {
    /// Within this many of its own unit.
    Abs(f64),
    /// Within this fraction of 48 kHz's value.
    Rel(f64),
}
impl Tol {
    fn ok(self, have: f64, want: f64) -> bool {
        match self {
            Tol::Abs(t) => (have - want).abs() <= t,
            Tol::Rel(t) => (have - want).abs() <= t * want.abs(),
        }
    }
}

/// One render's output and its probe's readings.
struct Render {
    rate: f64,
    out: Vec<Stereo>,
    probe: Vec<f64>,
}
impl Render {
    fn channel(&self, c: usize) -> Vec<f64> {
        self.out.iter().map(|f| f64::from(f[c])).collect()
    }
    fn mono(&self) -> Vec<f64> {
        self.out
            .iter()
            .map(|f| 0.5 * (f64::from(f[0]) + f64::from(f[1])))
            .collect()
    }
    /// The frame at `t` seconds.
    fn at(&self, t: f64) -> usize {
        ((t * self.rate).round() as usize).min(self.out.len())
    }
    fn span<'a>(&self, x: &'a [f64], from: f64, to: f64) -> &'a [f64] {
        &x[self.at(from)..self.at(to)]
    }
}

fn prepare(block: &Value, rate: f64) -> Box<Chain> {
    let unit = Unit::from_block(block, None).unwrap_or_else(|e| panic!("{block}: {e}"));
    let rack = compile_rack(std::slice::from_ref(&unit)).unwrap();
    rack.chain
        .as_ref()
        .unwrap()
        .prepare_values(rate, &rack.values(), &NoFiles)
        .unwrap()
}

/// Run `block` at `rate` for `seconds` on `input` (seconds -> frame), in
/// buffers of `sizes(k)` frames as a host hands them.
fn render(
    block: &Value,
    rate: f64,
    seconds: f64,
    input: &dyn Fn(f64) -> Stereo,
    probe: Option<Probe>,
    sizes: &dyn Fn(usize) -> usize,
) -> Render {
    let mut chain = prepare(block, rate);
    let n = (seconds * rate).round() as usize;
    let mut buffer = vec![[0.0f32; 2]; 1024];
    let mut out = Vec::with_capacity(n);
    let mut readings = Vec::with_capacity(if probe.is_some() { n } else { 0 });
    let (mut i, mut k) = (0, 0);
    while i < n {
        let len = sizes(k).min(n - i).min(buffer.len());
        k += 1;
        for (j, frame) in buffer[..len].iter_mut().enumerate() {
            *frame = input((i + j) as f64 / rate);
        }
        for frame in buffer[..len].iter_mut() {
            *frame = chain.process(*frame, &Keys::NONE);
            if let Some(p) = probe {
                readings.push(p(&chain));
            }
        }
        out.extend_from_slice(&buffer[..len]);
        i += len;
    }
    Render {
        rate,
        out,
        probe: readings,
    }
}

/// A unit's measures from one render: named values with their tolerance,
/// and curves over time (one value per `CURVE_STEP` seconds) whose largest
/// difference from 48 kHz's must stay within their tolerance.
#[derive(Default)]
struct Measures {
    values: Vec<(&'static str, f64, Tol)>,
    curves: Vec<(&'static str, Vec<f64>, f64)>,
}
impl Measures {
    fn value(&mut self, name: &'static str, v: f64, tol: Tol) -> &mut Self {
        self.values.push((name, v, tol));
        self
    }
    fn curve(&mut self, name: &'static str, c: Vec<f64>, tol: f64) -> &mut Self {
        self.curves.push((name, c, tol));
        self
    }
}

/// Render `block` at every rate and block pattern, check the blocks give
/// identical samples and the measures match 48 kHz's. Prints a line per
/// rate; panics listing every failure.
fn check(
    unit: &str,
    block: Value,
    seconds: f64,
    input: &dyn Fn(f64) -> Stereo,
    probe: Option<Probe>,
    measure: &dyn Fn(&Render) -> Measures,
) {
    let mut failures = Vec::new();
    let mut all = Vec::new();
    for rate in RATES {
        let base = render(&block, rate, seconds, input, probe, &|_| 128);
        let mut worst = 0.0f32;
        for (label, sizes) in [
            (
                "512",
                Box::new(|_: usize| 512usize) as Box<dyn Fn(usize) -> usize>,
            ),
            (
                "irregular",
                Box::new(|k: usize| IRREGULAR[k % IRREGULAR.len()]),
            ),
        ] {
            let other = render(&block, rate, seconds, input, probe, &*sizes);
            let mut identical = other.out.len() == base.out.len();
            for (a, b) in base.out.iter().zip(&other.out) {
                for c in 0..2 {
                    worst = worst.max((a[c] - b[c]).abs());
                    identical &= a[c].to_bits() == b[c].to_bits();
                }
            }
            if !identical {
                failures.push(format!(
                    "{unit} at {rate} Hz: {label} blocks differ from 128 (max {worst:e})"
                ));
            }
        }
        all.push((rate, measure(&base), worst));
    }
    let reference = &all[1].1;
    for (rate, m, worst) in &all {
        let mut line = format!(
            "{unit:<16} {:>5.1} kHz | blocks max diff {worst:e} |",
            rate / 1000.0
        );
        for (i, (name, v, tol)) in m.values.iter().enumerate() {
            let want = reference.values[i].1;
            let ok = tol.ok(*v, want);
            line += &format!(" {name} {v:.3}{}", if ok { "" } else { " (FAIL)" });
            if !ok {
                failures.push(format!(
                    "{unit} at {rate} Hz: {name} {v:.4} vs {want:.4} at 48 kHz (tolerance {tol:?})"
                ));
            }
        }
        for (i, (name, c, tol)) in m.curves.iter().enumerate() {
            let other = &reference.curves[i].1;
            let n = c.len().min(other.len());
            let d = (0..n).map(|k| (c[k] - other[k]).abs()).fold(0.0, f64::max);
            let ok = d <= *tol;
            line += &format!(
                " | {name} curve max diff {d:.3}{}",
                if ok { "" } else { " (FAIL)" }
            );
            if !ok {
                failures.push(format!("{unit} at {rate} Hz: {name} curve differs from 48 kHz's by {d:.4} (tolerance {tol})"));
            }
        }
        println!("{line}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- inputs (functions of time, the same sound at every rate) ----

fn sine(f: f64, amp: f64) -> impl Fn(f64) -> Stereo {
    move |t| {
        let s = (amp * (TAU * f * t).sin()) as f32;
        [s, s]
    }
}
fn db(x: f64) -> f64 {
    10f64.powf(x / 20.0)
}
/// Low-level sines at `freqs`, each at `level_db`, with spread phases.
fn multitone(freqs: &'static [f64], level_db: f64) -> impl Fn(f64) -> Stereo {
    let a = db(level_db);
    move |t| {
        let s: f64 = freqs
            .iter()
            .enumerate()
            .map(|(i, f)| a * (TAU * f * t + 1.7 * i as f64).sin())
            .sum();
        [s as f32, s as f32]
    }
}
/// A band-limited click (a 10 kHz windowed sinc, ±2 ms) at `at` seconds.
fn click(at: f64) -> impl Fn(f64) -> Stereo {
    move |t| {
        let u = t - at;
        if u.abs() >= 0.002 {
            return [0.0; 2];
        }
        let x = TAU * 10_000.0 * u;
        let sinc = if x.abs() < 1e-12 { 1.0 } else { x.sin() / x };
        let w = 0.5 + 0.5 * (PI * u / 0.002).cos();
        let s = (0.5 * sinc * w) as f32;
        [s, s]
    }
}
/// A 1 kHz (or `f`) tone whose level steps through `steps` ((until s, dBFS)).
fn stepped(f: f64, steps: &'static [(f64, f64)]) -> impl Fn(f64) -> Stereo {
    move |t| {
        let level = steps
            .iter()
            .find(|(until, _)| t < *until)
            .map_or(steps.last().unwrap().1, |s| s.1);
        let s = (db(level) * (TAU * f * t).sin()) as f32;
        [s, s]
    }
}

// ---- measures ----

fn to_db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
/// RMS level (dB) in consecutive windows of `win` seconds.
fn envelope(x: &[f64], rate: f64, win: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut k = 0;
    loop {
        let a = (k as f64 * win * rate).floor() as usize;
        let b = ((k + 1) as f64 * win * rate).floor() as usize;
        if b > x.len() {
            break;
        }
        let e = x[a..b].iter().map(|v| v * v).sum::<f64>() / (b - a) as f64;
        out.push(10.0 * e.max(1e-24).log10());
        k += 1;
    }
    out
}
/// Amplitude of the `f` Hz component (Hann-windowed DFT bin).
fn amplitude(x: &[f64], rate: f64, f: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let p = TAU * f * i as f64 / rate;
        re += w * v * p.cos();
        im -= w * v * p.sin();
        wsum += w;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}
fn spread(x: &[f64]) -> f64 {
    let mut s = x.to_vec();
    s.sort_by(f64::total_cmp);
    s[s.len() * 95 / 100] - s[s.len() * 5 / 100]
}
/// The dominant period of a curve sampled every `step` seconds, as a rate
/// in Hz (autocorrelation: the highest peak after its first zero).
fn periodicity(c: &[f64], step: f64) -> f64 {
    let mean = c.iter().sum::<f64>() / c.len() as f64;
    let d: Vec<f64> = c.iter().map(|v| v - mean).collect();
    let r = |lag: usize| -> f64 {
        (0..d.len() - lag).map(|i| d[i] * d[i + lag]).sum::<f64>() / (d.len() - lag) as f64
    };
    let max_lag = d.len() / 2;
    let rs: Vec<f64> = (0..max_lag).map(r).collect();
    let first_zero = rs.iter().position(|v| *v < 0.0).unwrap_or(1);
    // The first peak after it within 10% of the highest: one period (a
    // later peak can read a hair higher where the period is not a whole
    // number of steps).
    let peaks: Vec<usize> = (first_zero.max(1)..max_lag - 1)
        .filter(|&lag| rs[lag] >= rs[lag - 1] && rs[lag] >= rs[lag + 1])
        .collect();
    let best = peaks.iter().map(|&l| rs[l]).fold(f64::MIN, f64::max);
    let at = *peaks.iter().find(|&&l| rs[l] >= 0.9 * best).unwrap();
    let (a, b, c) = (rs[at - 1], rs[at], rs[at + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    1.0 / ((at as f64 + shift) * step)
}
/// A probe's readings averaged over windows of `step` seconds.
fn curve(x: &[f64], rate: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut k = 0;
    loop {
        let a = (k as f64 * step * rate).floor() as usize;
        let b = ((k + 1) as f64 * step * rate).floor() as usize;
        if b > x.len() {
            break;
        }
        out.push(x[a..b].iter().sum::<f64>() / (b - a) as f64);
        k += 1;
    }
    out
}
/// Reverberation time (s, T30 extrapolated to 60 dB) from the Schroeder
/// integral of `energy` (per frame), and the frame the decay starts from.
fn t30(energy: &[f64], rate: f64) -> f64 {
    let mut edc = vec![0.0; energy.len() + 1];
    for i in (0..energy.len()).rev() {
        edc[i] = edc[i + 1] + energy[i];
    }
    let total = edc[0];
    let level = |i: usize| 10.0 * (edc[i] / total).max(1e-30).log10();
    let cross = |target: f64| -> f64 {
        let i = (0..energy.len()).find(|&i| level(i) <= target).unwrap();
        let (a, b) = (level(i - 1), level(i));
        (i as f64 - 1.0 + (a - target) / (a - b)) / rate
    };
    2.0 * (cross(-35.0) - cross(-5.0))
}
/// When a level curve (dB per `step` s) first comes within `below` dB of
/// its maximum, in ms, interpolated.
fn onset_ms(env: &[f64], step: f64, below: f64) -> f64 {
    let peak = env.iter().cloned().fold(f64::MIN, f64::max);
    let target = peak - below;
    let i = env.iter().position(|v| *v >= target).unwrap();
    if i == 0 {
        return 0.0;
    }
    let (a, b) = (env[i - 1], env[i]);
    (i as f64 - 1.0 + (target - a) / (b - a) + 0.5) * step * 1000.0
}
/// The time (ms after `from` s) a curve sampled every `step` s first
/// crosses `target` going in direction `rising`, interpolated.
fn crossing_ms(c: &[f64], step: f64, from: f64, target: f64, rising: bool) -> f64 {
    // The first 5 ms after a step hold the filters' own transient.
    let start = ((from + 0.005) / step).round() as usize;
    for i in start..c.len() {
        let hit = if rising {
            c[i] >= target
        } else {
            c[i] <= target
        };
        if hit {
            let (a, b) = (c[i - 1], c[i]);
            let t = (i as f64 - 1.0 + (target - a) / (b - a) + 0.5) * step;
            return (t - from) * 1000.0;
        }
    }
    f64::NAN
}
/// Instantaneous frequency of a sine (Hz), from interpolated rising zero
/// crossings, averaged over windows of `step` seconds.
fn pitch_track(x: &[f64], rate: f64, step: f64) -> Vec<f64> {
    let mut crossings = Vec::new();
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            crossings.push((i as f64 - 1.0 + -x[i - 1] / (x[i] - x[i - 1])) / rate);
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    let mut c = 0;
    loop {
        let (a, b) = (k as f64 * step, (k + 1) as f64 * step);
        while c < crossings.len() && crossings[c] < a {
            c += 1;
        }
        let first = c;
        let mut last = c;
        while last + 1 < crossings.len() && crossings[last + 1] < b {
            last += 1;
        }
        if last + 1 >= crossings.len() {
            break;
        }
        if last > first {
            out.push((last - first) as f64 / (crossings[last] - crossings[first]));
        }
        k += 1;
    }
    out
}
fn energy(r: &Render) -> Vec<f64> {
    r.out
        .iter()
        .map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2))
        .collect()
}

// ---- the units ----

#[test]
fn eq_bands_land_on_the_same_frequencies_at_every_rate() {
    const F: [f64; 8] = [50.0, 100.0, 300.0, 1000.0, 2500.0, 5000.0, 10000.0, 15000.0];
    let block = json!({"type": "eq", "bands": [
        {"shape": "low_shelf", "frequency": 100, "q": 0.7, "gain_db": 6},
        {"shape": "peak", "frequency": 1000, "q": 0.8, "gain_db": -6},
        {"shape": "high_shelf", "frequency": 5000, "q": 0.7, "gain_db": 4},
        {"shape": "high_shelf", "frequency": 12000, "q": 0.7, "gain_db": 3}]});
    check("eq", block, 1.0, &multitone(&F, -40.0), None, &|r| {
        let x = r.mono();
        let x = r.span(&x, 0.5, 1.0);
        let mut m = Measures::default();
        for (i, f) in F.iter().enumerate() {
            let names = [
                "gain 50 Hz dB",
                "gain 100 Hz dB",
                "gain 300 Hz dB",
                "gain 1 kHz dB",
                "gain 2.5 kHz dB",
                "gain 5 kHz dB",
                "gain 10 kHz dB",
                "gain 15 kHz dB",
            ];
            // The bands are RBJ biquads (bilinear, pre-warped at their
            // centres): exact at and below their corners at every rate,
            // but a shelf's top flattens toward a rate's Nyquist, so 48
            // kHz's 12 kHz shelf reads 0.07 dB lower at 10 kHz and 0.34
            // higher at 15 kHz than 96 kHz's (44.1 kHz: 0.03 and 0.1).
            // Bilinear warping, not a unit fault; it cannot change at 96
            // kHz without changing 48 kHz.
            let tol = match *f as u32 {
                0..=5000 => 0.05,
                5001..=10000 => 0.1,
                _ => 0.4,
            };
            m.value(
                names[i],
                to_db(amplitude(x, r.rate, *f) / db(-40.0)),
                Tol::Abs(tol),
            );
        }
        m
    });
}

/// Steady gain reduction (dB, at the end of the loud step), attack (ms to
/// 63% of it) and release (ms to 37% of it after the drop), from a 1 kHz
/// tone stepped -40, -6, -40 dBFS, with 1 ms (one cycle) windows. The
/// output is read `latency` frames late (a look-ahead unit's delay).
fn dynamics(
    r: &Render,
    input: &[(f64, f64)],
    loud: (f64, f64),
    latency: usize,
) -> (Vec<f64>, f64, f64, f64) {
    let x = r.mono();
    let x = &x[latency..];
    let env = envelope(x, r.rate, 0.001);
    let gr: Vec<f64> = env
        .iter()
        .enumerate()
        .map(|(k, e)| {
            let t = (k as f64 + 0.5) * 0.001;
            let level = input
                .iter()
                .find(|(u, _)| t < *u)
                .map_or(input.last().unwrap().1, |s| s.1);
            // a sine's RMS is 3 dB under its peak
            level - 3.0103 - e
        })
        .collect();
    let steady = gr[((loud.1 - 0.02) / 0.001) as usize];
    let attack = crossing_ms(&gr, 0.001, loud.0, steady * (1.0 - (-1.0f64).exp()), true);
    let release = crossing_ms(&gr, 0.001, loud.1, steady * (-1.0f64).exp(), false);
    (gr, steady, attack, release)
}

#[test]
fn the_compressor_squeezes_with_the_same_times_at_every_rate() {
    const STEPS: [(f64, f64); 3] = [(0.5, -40.0), (1.5, -6.0), (3.0, -40.0)];
    let block = crate::rack::rack_default("compressor").unwrap();
    check(
        "compressor",
        block,
        3.0,
        &stepped(1000.0, &STEPS),
        None,
        &|r| {
            let (gr, steady, attack, release) = dynamics(r, &STEPS, (0.5, 1.5), 0);
            let mut m = Measures::default();
            m.value("reduction dB", steady, Tol::Abs(0.05))
                .value("attack ms", attack, Tol::Rel(0.03))
                .value("release ms", release, Tol::Rel(0.03))
                .curve("reduction dB", gr, 0.3);
            m
        },
    );
}

#[test]
fn the_limiter_holds_its_ceiling_and_releases_alike_at_every_rate() {
    const STEPS: [(f64, f64); 3] = [(0.5, -20.0), (1.5, -3.0), (2.5, -20.0)];
    let block = json!({"type": "limiter", "ceiling_db": -1, "release": 0.06, "push_db": 6});
    check(
        "limiter",
        block,
        2.5,
        &stepped(1000.0, &STEPS),
        None,
        &|r| {
            // The push adds 6 dB before the limiter: count it as gain.
            let x = r.mono();
            let peak = r
                .span(&x, 1.2, 1.5)
                .iter()
                .fold(0.0f64, |a, v| a.max(v.abs()));
            let latency = prepare(&json!({"type": "limiter"}), r.rate).latency();
            let (gr, steady, _, _) = dynamics(r, &STEPS, (0.5, 1.5), latency);
            let gr: Vec<f64> = gr.iter().map(|g| g + 6.0).collect();
            let latency = latency as f64 / r.rate * 1000.0;
            let release = crossing_ms(&gr, 0.001, 1.5, (steady + 6.0) * (-1.0f64).exp(), false);
            let mut m = Measures::default();
            m.value("peak dBFS", to_db(peak), Tol::Abs(0.1))
                .value("reduction dB", steady + 6.0, Tol::Abs(0.1))
                .value("release ms", release, Tol::Rel(0.05))
                // The true-peak detector's 32-tap interpolator delays 15
                // frames on top of the 1.5 ms look-ahead (0.16 ms at 96 kHz,
                // 0.34 ms at 44.1): a pure delay the chain lines its dry path
                // up with, not a change in sound.
                .value("latency ms", latency, Tol::Abs(0.2))
                .curve("reduction dB", gr, 0.5);
            m
        },
    );
}

/// Fundamental level and the 2nd, 3rd and 5th harmonics (dB under it) of
/// `f` over `from..to` s.
fn harmonics(r: &Render, f: f64, from: f64, to: f64) -> [f64; 4] {
    let x = r.mono();
    let x = r.span(&x, from, to);
    let h1 = amplitude(x, r.rate, f);
    let rel = |k: f64| to_db(amplitude(x, r.rate, k * f) / h1);
    [to_db(h1), rel(2.0), rel(3.0), rel(5.0)]
}

#[test]
fn saturation_drives_and_rolls_off_alike_at_every_rate() {
    let block = crate::rack::rack_default("saturation").unwrap();
    check(
        "saturation",
        block.clone(),
        1.0,
        &sine(1000.0, db(-6.0)),
        None,
        &|r| {
            let h = harmonics(r, 1000.0, 0.3, 1.0);
            let mut m = Measures::default();
            m.value("1 kHz dB", h[0], Tol::Abs(0.05))
                .value("H3 dBc", h[2], Tol::Abs(0.3))
                .value("H5 dBc", h[3], Tol::Abs(0.5));
            m
        },
    );
    const F: [f64; 5] = [100.0, 1000.0, 5000.0, 10000.0, 15000.0];
    check(
        "saturation tone",
        block,
        1.0,
        &multitone(&F, -50.0),
        None,
        &|r| {
            let x = r.mono();
            let x = r.span(&x, 0.5, 1.0);
            let mut m = Measures::default();
            for (name, f) in [
                ("gain 100 Hz dB", 100.0),
                ("gain 1 kHz dB", 1000.0),
                ("gain 5 kHz dB", 5000.0),
                ("gain 10 kHz dB", 10000.0),
                ("gain 15 kHz dB", 15000.0),
            ] {
                // The tone low-pass is a matched-exponential one-pole: at 18
                // kHz it is a gentler slope at 48 kHz than at 96 kHz (whose
                // response is the analog one's), 0.08 dB at 5 kHz, 0.34 at
                // 10 kHz, 0.76 at 15 kHz (44.1 kHz: 0.02, 0.06, 0.14). The
                // one-pole's design, not a rate fault; it cannot change at
                // 96 kHz without changing 48 kHz.
                let tol = match f as u32 {
                    0..=1000 => 0.01,
                    1001..=5000 => 0.12,
                    5001..=10000 => 0.4,
                    _ => 0.85,
                };
                m.value(
                    name,
                    to_db(amplitude(x, r.rate, f) / db(-50.0)),
                    Tol::Abs(tol),
                );
            }
            m
        },
    );
}

#[test]
fn tape_wows_and_colours_alike_at_every_rate() {
    let block = crate::rack::rack_default("tape").unwrap();
    check(
        "tape pitch",
        block.clone(),
        8.0,
        &sine(1000.0, db(-18.0)),
        None,
        &|r| {
            let x = r.channel(0);
            let track = pitch_track(&x, r.rate, 0.02);
            let cents: Vec<f64> = track.iter().map(|f| 1200.0 * (f / 1000.0).log2()).collect();
            let settled = &cents[50..];
            let mut m = Measures::default();
            m.value("pitch swing cents", spread(settled), Tol::Rel(0.05))
                .value(
                    "level dB",
                    to_db(amplitude(r.span(&x, 1.0, 8.0), r.rate, 1000.0)),
                    Tol::Abs(0.1),
                )
                .curve("pitch cents", settled.to_vec(), 0.5);
            m
        },
    );
    const F: [f64; 6] = [40.0, 80.0, 300.0, 1000.0, 5000.0, 10000.0];
    // Without wow and flutter (they spread a tone over neighbouring bins).
    let mut block = block;
    block["wow"] = json!(0.0);
    block["flutter"] = json!(0.0);
    check("tape tone", block, 2.0, &multitone(&F, -40.0), None, &|r| {
        let x = r.mono();
        let x = r.span(&x, 0.5, 2.0);
        let mut m = Measures::default();
        for (name, f) in [
            ("gain 40 Hz dB", 40.0),
            ("gain 80 Hz dB", 80.0),
            ("gain 300 Hz dB", 300.0),
            ("gain 1 kHz dB", 1000.0),
            ("gain 5 kHz dB", 5000.0),
            ("gain 10 kHz dB", 10000.0),
        ] {
            // `hf_loss` is an RBJ Butterworth low-pass, exactly -3 dB at
            // its 15 kHz corner at every rate but flatter below it the
            // nearer the corner sits to Nyquist: 10 kHz reads 0.36 dB
            // higher at 48 kHz than at 96 (44.1 kHz: 0.08). Bilinear
            // warping; it cannot change at 96 kHz without changing 48.
            let tol = if f > 5000.0 { 0.4 } else { 0.05 };
            m.value(
                name,
                to_db(amplitude(x, r.rate, f) / db(-40.0)),
                Tol::Abs(tol),
            );
        }
        m
    });
}

#[test]
fn the_amp_breaks_up_and_voices_alike_at_every_rate() {
    let block = crate::rack::rack_default("amp").unwrap();
    check(
        "amp",
        block.clone(),
        1.5,
        &sine(220.0, db(-12.0)),
        None,
        &|r| {
            let h = harmonics(r, 220.0, 0.5, 1.5);
            let mut m = Measures::default();
            m.value("220 Hz dB", h[0], Tol::Abs(0.1))
                .value("H2 dBc", h[1], Tol::Abs(0.5))
                .value("H3 dBc", h[2], Tol::Abs(0.5));
            m
        },
    );
    const F: [f64; 7] = [80.0, 200.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
    check(
        "amp cabinet",
        block,
        1.5,
        &multitone(&F, -60.0),
        None,
        &|r| {
            let x = r.mono();
            let x = r.span(&x, 0.5, 1.5);
            let mut m = Measures::default();
            for (name, f) in [
                ("gain 80 Hz dB", 80.0),
                ("gain 200 Hz dB", 200.0),
                ("gain 500 Hz dB", 500.0),
                ("gain 1 kHz dB", 1000.0),
                ("gain 2 kHz dB", 2000.0),
                ("gain 4 kHz dB", 4000.0),
                ("gain 8 kHz dB", 8000.0),
            ] {
                // The cabinet's 5.2 kHz fourth-order low-pass (RBJ, bilinear)
                // and the anti-aliased curves' sample averaging (`amp_droop`,
                // `cos(pi f / 2 fs) cos(pi f / fs)`, documented in amp.rs) both
                // depend on the rate by design: at 8 kHz, on the cabinet's
                // steep top 22 dB down, 48 kHz is 0.7 dB brighter than 44.1
                // and 2.6 dB darker than 96 (4 kHz: 0.05 and 0.18). Neither
                // can change at 96 kHz without changing 48 kHz.
                let tol = match f as u32 {
                    0..=2000 => 0.1,
                    2001..=4000 => 0.25,
                    _ => 3.0,
                };
                m.value(
                    name,
                    to_db(amplitude(x, r.rate, f) / db(-60.0)),
                    Tol::Abs(tol),
                );
            }
            m
        },
    );
}

#[test]
fn crush_holds_and_quantises_alike_at_every_rate() {
    let block = crate::rack::rack_default("crush").unwrap();
    const F: [f64; 4] = [1000.0, 3000.0, 6000.0, 9000.0];
    check("crush", block, 1.0, &multitone(&F, -20.0), None, &|r| {
        let x = r.mono();
        let x = r.span(&x, 0.3, 1.0);
        let mut m = Measures::default();
        for (name, f) in [
            ("gain 1 kHz dB", 1000.0),
            ("gain 3 kHz dB", 3000.0),
            ("gain 6 kHz dB", 6000.0),
            ("gain 9 kHz dB", 9000.0),
        ] {
            // The sampler filter (fourth-order RBJ low-pass at 0.45 of the
            // 26 kHz clock: 11.7 kHz, close to 48 kHz's Nyquist) warps,
            // and a 26 kHz hold lands on each rate's own frame grid (1 or
            // 2 frames at 44.1 and 48 kHz): 9 kHz reads 0.4 dB higher at
            // 48 kHz than at 96 (6 kHz 0.11; 44.1 kHz 0.19 and 0.07).
            // A non-oversampled sample-and-hold, by design.
            let tol = match f as u32 {
                0..=3000 => 0.05,
                3001..=6000 => 0.15,
                _ => 0.45,
            };
            m.value(
                name,
                to_db(amplitude(x, r.rate, f) / db(-20.0)),
                Tol::Abs(tol),
            );
        }
        m
    });
}

/// The level of a held tone through a modulation unit, every 5 ms (dB),
/// from `settle` s on, and its swing and rate.
fn movement(r: &Render, channel: usize, settle: f64) -> (Vec<f64>, f64, f64) {
    let x = r.channel(channel);
    let env = envelope(&x, r.rate, 0.005);
    let env = env[(settle / 0.005) as usize..].to_vec();
    let swing = spread(&env);
    let hz = periodicity(&env, 0.005);
    (env, swing, hz)
}

#[test]
fn the_phaser_sweeps_the_same_at_every_rate() {
    // The menu's phaser, and the same ringing hard (feedback 0.85).
    let mut ringing = crate::rack::rack_default("phaser").unwrap();
    ringing["feedback"] = json!(0.85);
    for (name, block) in [
        ("phaser", crate::rack::rack_default("phaser").unwrap()),
        ("phaser fb 0.85", ringing),
    ] {
        let corner: Probe = |c| c.phaser_frequency(0).unwrap().log2();
        check(
            name,
            block,
            8.0,
            &sine(650.0, db(-12.0)),
            Some(corner),
            &|r| {
                let sweep = curve(&r.probe, r.rate, 0.005);
                let (env, swing, _) = movement(r, 0, 1.0);
                let lo = sweep.iter().cloned().fold(f64::MAX, f64::min);
                let hi = sweep.iter().cloned().fold(f64::MIN, f64::max);
                let mut m = Measures::default();
                m.value("sweep Hz", periodicity(&sweep, 0.005), Tol::Rel(0.01))
                    .value("lowest corner Hz", lo.exp2(), Tol::Rel(0.01))
                    .value("highest corner Hz", hi.exp2(), Tol::Rel(0.01))
                    .value("level swing dB", swing, Tol::Abs(0.1))
                    .curve("corner octaves", sweep, 0.02)
                    .curve("level dB", env, 0.2);
                m
            },
        );
    }
}

#[test]
fn the_flanger_sweeps_the_same_at_every_rate() {
    // The menu's flanger, and the same ringing hard (feedback 0.85),
    // where the comb's resonances show where its feedback loop sits.
    let mut ringing = crate::rack::rack_default("flanger").unwrap();
    ringing["feedback"] = json!(0.85);
    for (name, block) in [
        ("flanger", crate::rack::rack_default("flanger").unwrap()),
        ("flanger fb 0.85", ringing),
    ] {
        let delay: Probe = |c| c.flanger_delay_ms(0).unwrap();
        check(
            name,
            block,
            12.0,
            &sine(1000.0, db(-12.0)),
            Some(delay),
            &|r| {
                let sweep = curve(&r.probe, r.rate, 0.005);
                let (env, swing, _) = movement(r, 0, 1.0);
                let lo = sweep.iter().cloned().fold(f64::MAX, f64::min);
                let hi = sweep.iter().cloned().fold(f64::MIN, f64::max);
                let mut m = Measures::default();
                m.value("sweep Hz", periodicity(&sweep, 0.005), Tol::Rel(0.01))
                    .value("shortest ms", lo, Tol::Abs(0.01))
                    .value("longest ms", hi, Tol::Abs(0.01))
                    .value("level swing dB", swing, Tol::Abs(0.2))
                    .curve("delay ms", sweep, 0.01)
                    // Near the hard-ringing comb's peaks the windowed-sinc read
                    // differs a little between rates (0.5 dB at 96 kHz).
                    .curve("level dB", env, 0.6);
                m
            },
        );
    }
}

#[test]
fn the_chorus_moves_the_same_at_every_rate() {
    for kind in ["chorus", "ensemble"] {
        let block = match kind {
            "chorus" => crate::rack::rack_default("chorus").unwrap(),
            _ => {
                json!({"type": "ensemble", "rate": 0.55, "depth": 3, "delay": 7, "spread": 1, "mix": 0.5})
            }
        };
        check(kind, block, 8.0, &sine(1000.0, db(-12.0)), None, &|r| {
            let (left, swing, _) = movement(r, 0, 0.5);
            let (right, _, _) = movement(r, 1, 0.5);
            let mut m = Measures::default();
            m.value("left swing dB", swing, Tol::Abs(0.1))
                .curve("left dB", left, 0.2)
                .curve("right dB", right, 0.2);
            m
        });
    }
}

#[test]
fn the_tremolo_throbs_the_same_at_every_rate() {
    let block = crate::rack::rack_default("tremolo").unwrap();
    check(
        "tremolo",
        block,
        4.0,
        &sine(1000.0, db(-12.0)),
        None,
        &|r| {
            let (env, swing, hz) = movement(r, 0, 0.5);
            let mut m = Measures::default();
            m.value("rate Hz", hz, Tol::Rel(0.01))
                .value("depth dB", swing, Tol::Abs(0.1))
                .curve("level dB", env, 0.3);
            m
        },
    );
}

#[test]
fn the_rotary_turns_the_same_at_every_rate() {
    // The menu's Rotary at slow; its own test covers the other setting.
    let block = crate::rack::rack_default("rotary").unwrap();
    let chord = |t: f64| {
        let s = (0.2
            * ((TAU * 220.0 * t).sin() + (TAU * 330.0 * t).sin() + (TAU * 1320.0 * t).sin()))
            as f32;
        [s, s]
    };
    check("rotary", block, 10.0, &chord, None, &|r| {
        let l = envelope(&r.channel(0), r.rate, 0.01);
        let rr = envelope(&r.channel(1), r.rate, 0.01);
        let balance: Vec<f64> = l.iter().zip(&rr).skip(400).map(|(a, b)| a - b).collect();
        let mut m = Measures::default();
        m.value("balance swing dB", spread(&balance), Tol::Abs(0.5));
        m
    });
}

#[test]
fn the_envelope_filter_opens_and_closes_alike_at_every_rate() {
    let block = crate::rack::rack_default("envelope_filter").unwrap();
    // Bursts of a 110 Hz tone with 20 harmonics: 0.3 s on, 0.5 s off.
    let bursts = |t: f64| {
        if t % 0.8 >= 0.3 || t < 0.1 {
            return [0.0; 2];
        }
        let s: f64 = (1..=20)
            .map(|k| (TAU * 110.0 * k as f64 * t).sin() / k as f64)
            .sum::<f64>()
            * 0.15;
        [s as f32, s as f32]
    };
    let hz: Probe = |c| c.filter_frequency(0).unwrap().log2();
    check("envelope filter", block, 2.4, &bursts, Some(hz), &|r| {
        let c = curve(&r.probe, r.rate, 0.001);
        let rest = c[1500].exp2();
        let peak = c[1600..1900].iter().cloned().fold(f64::MIN, f64::max);
        let (lo, hi) = (c[1500], peak);
        let attack = crossing_ms(&c, 0.001, 1.6, lo + (hi - lo) * 0.63, true);
        let release = crossing_ms(&c, 0.001, 1.9, hi - (hi - lo) * 0.63, false);
        let x = r.mono();
        let mut m = Measures::default();
        m.value("resting Hz", rest, Tol::Rel(0.01))
            .value("open Hz", peak.exp2(), Tol::Rel(0.02))
            .value("attack ms", attack, Tol::Abs(0.5))
            .value("release ms", release, Tol::Rel(0.05))
            .value(
                "burst level dB",
                to_db(
                    r.span(&x, 1.7, 1.9)
                        .iter()
                        .map(|v| v * v)
                        .sum::<f64>()
                        .sqrt()
                        / (0.2 * r.rate).sqrt(),
                ),
                Tol::Abs(0.2),
            )
            .curve("frequency octaves", c, 0.1);
        m
    });
}

/// An echo of a click at 0.01 s: its time after the click (ms, its
/// largest sample within ±30 ms of `expected` ms) and its energy (dB,
/// over ±8 ms around that peak, per second: the same at every rate where a
/// single sample's height depends on where the rate's grid falls).
fn echo(x: &[f64], rate: f64, expected: f64) -> (f64, f64) {
    let from = ((0.01 + (expected - 30.0) / 1000.0) * rate) as usize;
    let to = ((0.01 + (expected + 30.0) / 1000.0) * rate) as usize;
    let (i, _) =
        x[from..to].iter().enumerate().fold(
            (0, 0.0),
            |a, (i, v)| if v.abs() > a.1 { (i, v.abs()) } else { a },
        );
    let at = from + i;
    let half = (0.008 * rate) as usize;
    let e: f64 = x[at - half..at + half].iter().map(|v| v * v).sum::<f64>() / rate;
    (at as f64 / rate * 1000.0 - 10.0, 10.0 * e.log10())
}

#[test]
fn the_delay_repeats_at_the_same_times_at_every_rate() {
    let mut block = crate::rack::rack_default("delay").unwrap();
    block["mix"] = json!(1.0);
    check("delay", block, 1.3, &click(0.01), None, &|r| {
        let x = r.channel(0);
        let (t1, l1) = echo(&x, r.rate, 375.0);
        let (t2, l2) = echo(&x, r.rate, 750.0);
        let (t3, l3) = echo(&x, r.rate, 1125.0);
        let mut env = envelope(&x, r.rate, 0.002);
        // The click starts 2 ms before its peak. Immediately before the
        // second click's leading edge (758 ms), the two fractional reads
        // can reach a few samples into its window. That 2 ms bin measures
        // -196, -205 and <= -240 dBFS at 44.1, 48 and 96 kHz respectively.
        // Require absolute silence to -190 dBFS there at *each* rate.
        // A relative ratio against zero is meaningless. Compare all other
        // bins, including the leading edge itself, at the usual tolerance.
        let before_second = env.remove((760 - 2) / 2 - 1);
        assert!(
            before_second < -190.0,
            "delay at {} Hz before second echo: {} dBFS",
            r.rate,
            before_second
        );
        let mut m = Measures::default();
        m.value("echo 1 ms", t1, Tol::Abs(0.1))
            .value("echo 2 ms", t2, Tol::Abs(0.1))
            .value("echo 3 ms", t3, Tol::Abs(0.1))
            .value("echo 1 dB", l1, Tol::Abs(0.2))
            .value("echo 2 dB", l2, Tol::Abs(0.2))
            .value("echo 3 dB", l3, Tol::Abs(0.2))
            // Echoes are single clicks: a 2 ms window's level depends on
            // where each rate's grid falls on them (up to 1.4 dB).
            .curve("level dB (2 ms)", env, 2.0);
        m
    });
}

/// A space unit's response to the click: decay time (T30, s), onset (ms
/// after the click to come within 20 dB of its loudest 1 ms), clarity C50
/// (dB) and level (its energy against the click's, dB).
fn space(r: &Render) -> Measures {
    let e = energy(r);
    let click_energy: f64 = {
        let c = click(0.01);
        (0..(0.03 * r.rate) as usize)
            .map(|i| {
                let f = c(i as f64 / r.rate);
                f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)
            })
            .sum()
    };
    let env = envelope(&r.mono(), r.rate, 0.001);
    let start = r.at(0.01);
    let fifty = r.at(0.06);
    let early: f64 = e[start..fifty].iter().sum();
    let late: f64 = e[fifty..].iter().sum();
    let mut m = Measures::default();
    m.value("T30 s", t30(&e[start..], r.rate), Tol::Rel(0.03))
        .value(
            "onset ms",
            onset_ms(&env, 0.001, 20.0) - 10.0,
            Tol::Abs(1.0),
        )
        .value("C50 dB", 10.0 * (early / late).log10(), Tol::Abs(0.3))
        .value(
            "level dB",
            10.0 * ((early + late) / click_energy).log10(),
            Tol::Abs(0.3),
        );
    m
}

#[test]
fn the_plate_rings_the_same_at_every_rate() {
    let mut block = crate::rack::rack_default("plate").unwrap();
    block["mix"] = json!(1.0);
    check("plate", block, 5.0, &click(0.01), None, &space);
}

#[test]
fn the_spring_rings_the_same_at_every_rate() {
    let mut block = crate::rack::rack_default("spring").unwrap();
    block["mix"] = json!(1.0);
    check("spring", block, 5.0, &click(0.01), None, &space);
}

#[test]
fn the_room_rings_the_same_at_every_rate() {
    let mut block = crate::rack::rack_default("reverb").unwrap();
    block["mix"] = json!(1.0);
    check("reverb", block, 3.0, &click(0.01), None, &space);
}

#[test]
fn width_widens_and_keeps_the_bass_mono_alike_at_every_rate() {
    let block = crate::rack::rack_default("width").unwrap();
    // A wide pair: 1 kHz and 50 Hz, the right channel a quarter turn late.
    let pair = |t: f64| {
        let l = 0.25 * ((TAU * 1000.0 * t).sin() + (TAU * 50.0 * t).sin());
        let r = 0.25 * ((TAU * 1000.0 * t - 1.2).sin() + (TAU * 50.0 * t - 1.2).sin());
        [l as f32, r as f32]
    };
    check("width", block, 1.5, &pair, None, &|r| {
        let (l, rr) = (r.channel(0), r.channel(1));
        let side: Vec<f64> = l.iter().zip(&rr).map(|(a, b)| 0.5 * (a - b)).collect();
        let mid: Vec<f64> = l.iter().zip(&rr).map(|(a, b)| 0.5 * (a + b)).collect();
        let (s, mm) = (r.span(&side, 0.5, 1.5), r.span(&mid, 0.5, 1.5));
        let ratio = |f: f64| to_db(amplitude(s, r.rate, f) / amplitude(mm, r.rate, f));
        let mut m = Measures::default();
        m.value("side/mid 1 kHz dB", ratio(1000.0), Tol::Abs(0.05))
            .value("side/mid 50 Hz dB", ratio(50.0), Tol::Abs(0.3));
        m
    });
}

#[test]
fn gain_and_pan_are_the_same_at_every_rate() {
    let block = json!({"type": "gain", "gain_db": -6, "pan": 0.5});
    check("gain", block, 0.5, &sine(1000.0, 0.5), None, &|r| {
        let mut m = Measures::default();
        m.value(
            "left dB",
            to_db(amplitude(r.span(&r.channel(0), 0.1, 0.5), r.rate, 1000.0)),
            Tol::Abs(0.01),
        )
        .value(
            "right dB",
            to_db(amplitude(r.span(&r.channel(1), 0.1, 0.5), r.rate, 1000.0)),
            Tol::Abs(0.01),
        );
        m
    });
}

#[test]
fn the_noise_floor_hisses_and_hums_alike_at_every_rate() {
    let block = json!({"type": "noise_floor", "hiss_db": -50, "hiss_tone": 6000, "hum_db": -60,
        "hum_hz": 60, "hum_harmonics": 0.5, "crackle": 0, "follow": 0});
    check("noise floor", block, 4.0, &|_| [0.0; 2], None, &|r| {
        let x = r.channel(0);
        let x = r.span(&x, 0.5, 4.0);
        // Hiss density (dB per Hz) at 1 and 3 kHz: band power over 1 s
        // windows, averaged.
        let density = |f: f64| {
            // 21 bins 20 Hz apart around `f`, in 0.25 s windows: about 300
            // independent readings, a quarter of a dB of scatter.
            let n = r.rate as usize / 4;
            let windows = x.len() / n;
            let mut p = 0.0;
            for w in 0..windows {
                for k in -10..=10 {
                    let a = amplitude(&x[w * n..(w + 1) * n], r.rate, f + 20.0 * f64::from(k));
                    p += a * a;
                }
            }
            // A Hann bin of n frames spans 1.5 * rate / n Hz of noise.
            10.0 * (p / (21 * windows) as f64 / (1.5 * r.rate / n as f64)).log10()
        };
        let mut m = Measures::default();
        m.value("hiss 1 kHz dB/Hz", density(1000.0), Tol::Abs(0.5))
            .value("hiss 3 kHz dB/Hz", density(3000.0), Tol::Abs(0.5))
            .value(
                "hum 60 Hz dB",
                to_db(amplitude(x, r.rate, 60.0)),
                Tol::Abs(0.3),
            )
            .value(
                "hum 120 Hz dB",
                to_db(amplitude(x, r.rate, 120.0)),
                Tol::Abs(1.0),
            );
        m
    });
}

#[test]
fn the_transient_shaper_shapes_hits_alike_at_every_rate() {
    let block = json!({"type": "transient", "attack_db": 6, "sustain_db": -6});
    // A 150 Hz hit every 0.3 s: 0.5 ms rise, 80 ms decay.
    let hits = |t: f64| {
        let u = t % 0.3;
        let e = (u / 0.0005).min(1.0) * (-u / 0.08).exp();
        let s = (0.5 * e * (TAU * 150.0 * u).sin()) as f32;
        [s, s]
    };
    check("transient", block, 1.8, &hits, None, &|r| {
        let input: Vec<f64> = (0..r.out.len())
            .map(|i| f64::from(hits(i as f64 / r.rate)[0]))
            .collect();
        let (a, b) = (
            envelope(&r.mono(), r.rate, 0.002),
            envelope(&input, r.rate, 0.002),
        );
        let gain: Vec<f64> = a.iter().zip(&b).map(|(o, i)| o - i).collect();
        // The last hit (1.5 s): its first 6 ms and 60..120 ms.
        let at = |from: f64, to: f64| {
            let s = &gain[(from / 0.002) as usize..(to / 0.002) as usize];
            s.iter().sum::<f64>() / s.len() as f64
        };
        let mut m = Measures::default();
        m.value("attack gain dB", at(1.5, 1.506), Tol::Abs(0.05))
            .value("sustain gain dB", at(1.56, 1.62), Tol::Abs(0.05))
            .curve("gain dB", gain[300..].to_vec(), 0.1);
        m
    });
}

#[test]
fn motion_drifts_the_same_at_every_rate() {
    let block = json!({"type": "motion", "rate": 0.2, "depth": 1.5});
    let cutoff: Probe = |c| c.motion_cutoffs(0).unwrap()[0].log2();
    let tones = |t: f64| {
        let s: f64 = [200.0, 700.0, 1800.0, 4000.0]
            .iter()
            .map(|f| (TAU * f * t).sin())
            .sum::<f64>()
            * 0.1;
        [s as f32, s as f32]
    };
    check("motion", block, 10.0, &tones, Some(cutoff), &|r| {
        let c = curve(&r.probe, r.rate, 0.01);
        let lo = c.iter().cloned().fold(f64::MAX, f64::min);
        let hi = c.iter().cloned().fold(f64::MIN, f64::max);
        let env = envelope(&r.channel(0), r.rate, 0.01);
        let mut m = Measures::default();
        m.value("lowest cutoff Hz", lo.exp2(), Tol::Rel(0.01))
            .value("highest cutoff Hz", hi.exp2(), Tol::Rel(0.01))
            .curve("cutoff octaves", c, 0.01)
            .curve("level dB", env, 0.05);
        m
    });
}

#[test]
fn the_dynamic_eq_ducks_its_band_alike_at_every_rate() {
    const STEPS: [(f64, f64); 3] = [(0.5, -50.0), (1.5, -10.0), (3.0, -50.0)];
    let block = json!({"type": "dynamic_eq", "bands": [{"shape": "peak", "mode": "compress",
        "frequency": 2000, "q": 1, "threshold_db": -30, "ratio": 2, "range_db": 6,
        "attack": 0.01, "release": 0.15}]});
    check(
        "dynamic eq",
        block,
        3.0,
        &stepped(2000.0, &STEPS),
        None,
        &|r| {
            let (gr, steady, attack, release) = dynamics(r, &STEPS, (0.5, 1.5), 0);
            let mut m = Measures::default();
            m.value("reduction dB", steady, Tol::Abs(0.05))
                .value("attack ms", attack, Tol::Rel(0.03))
                .value("release ms", release, Tol::Rel(0.03))
                .curve("reduction dB", gr, 0.3);
            m
        },
    );
}
