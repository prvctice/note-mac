//! `amp`: an instrument amplifier and its speaker, the way a 1970s
//! electric piano, organ or bass was miked: a valve preamp, the passive
//! bass/middle/treble tone stack, a push-pull power stage whose supply
//! sags under hard playing, and a cabinet.
//!
//! - **Preamp** (`drive_db`): a triode-like asymmetric curve (a rational
//!   tanh around a 0.15 bias, so even harmonics come first), applied as
//!   `(f(g x + b) - f(b)) / (g f'(b))`. Drive adds harmonics and
//!   compression, not level: as `saturation` does, the block tracks the
//!   RMS going into the curve and coming out (stereo-linked, 0.3 s) and
//!   restores the difference (0 dB is the clean edge: a -12 dBFS note keeps
//!   its harmonics 38 dB down; 36 dB is overdrive). The curve runs at twice
//!   the rate through the shared half-band kernels (`waveshaper`) with
//!   first-order antiderivative anti-aliasing (the curve's mean between
//!   successive inputs), so a hard-driven high note folds little back; the
//!   block is [`Shaper2x`]'s latency late (the chain lines its dry path up
//!   for `mix`). A DC blocker follows.
//! - **Tone stack** (`bass`, `mid`, `treble`, 0..1 like the knobs): the
//!   passive Fender/Marshall "FMV" network (a 250 kΩ treble, 1 MΩ
//!   audio-taper bass and 25 kΩ middle pot, 56 kΩ, 250 pF and two 20 nF),
//!   its third-order transfer function from Yeh and Smith, "Discretization
//!   of the '59 Fender Bassman tone stack" (DAFx 2006), bilinear-transformed
//!   and recomputed every [`CONTROL_FRAMES`] frames while a knob moves. The
//!   network is passive and scoops the mids at noon, as the amp does; a
//!   fixed make-up sets its average gain over 80 Hz-6 kHz at noon to 0 dB,
//!   so turning a knob changes the level as on the amp.
//! - **Power stage and sag** (`sag`): a symmetric soft clip (push-pull:
//!   odd harmonics) whose headroom falls as a 40 ms / 250 ms follower of
//!   its output rises, `h = 1 / (1 + 2 sag e)`, the rectifier's sag: hard
//!   chords squash and bloom back. At the base rate, with the same
//!   antiderivative anti-aliasing (the aliases the amp leaves are measured
//!   in `amp_keeps_its_aliases_down`). The two anti-aliased curves average
//!   successive samples, a gentle top loss for small signals: `cos(pi f /
//!   2 fs) cos(pi f / fs)`, -0.7 dB at 5 kHz at 44.1 kHz ([`amp_droop`]).
//! - **Cabinet** (`cabinet`): the speaker and box as filters (no impulse
//!   responses): `combo`, a 1x12 open-back combo (bass loss below 80 Hz,
//!   a cone peak near 2.4 kHz, steep above 5 kHz); `suitcase`, a 2x12
//!   closed cabinet like an electric piano's suitcase (a box resonance
//!   near 105 Hz, a smooth top to 6 kHz); `bass`, a sealed bass cabinet
//!   (deep to 45 Hz with a 75 Hz resonance, a scooped low-mid, little
//!   above 3 kHz); `none`, the amp's line out. Each is normalised to 0 dB
//!   at 1 kHz.
//!
//! `output_db` trims after the cabinet; `mix` 0 is the dry sound.
use super::util::{db_to_gain, DcBlock, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use crate::waveshaper::{Kernel2x, Shaper2x};

pub(crate) const PARAMS: [Param; 7] = [
    Param::new("drive_db", "dB", 0.0, 36.0, 12.0, 0.03),
    Param::new("bass", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("mid", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("treble", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("sag", "", 0.0, 1.0, 0.3, 0.05),
    Param::new("output_db", "dB", -24.0, 12.0, 0.0, 0.02),
    Param::MIX,
];

/// The speaker and box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cabinet {
    Combo,
    Suitcase,
    Bass,
    None,
}
/// The cabinets' names in the format.
pub const CABINETS: [&str; 4] = ["combo", "suitcase", "bass", "none"];
impl Cabinet {
    pub fn name(self) -> &'static str {
        match self {
            Self::Combo => "combo",
            Self::Suitcase => "suitcase",
            Self::Bass => "bass",
            Self::None => "none",
        }
    }
}
/// The preamp's operating point.
const BIAS: f64 = 0.15;
const CABINET_BANDS: usize = 6;

/// A rational tanh, smooth into its rails at +-3 (value 1, slope 0).
#[inline]
fn soft(v: f64) -> f64 {
    let v = v.clamp(-3.0, 3.0);
    v * (27.0 + v * v) / (27.0 + 9.0 * v * v)
}
fn soft_slope(v: f64) -> f64 {
    let h = 1e-6;
    (soft(v + h) - soft(v - h)) / (2.0 * h)
}
/// The antiderivative of [`soft`]: `f(v) = v/9 + 24 v / (9 v^2 + 27)`.
#[inline]
fn soft_integral(v: f64) -> f64 {
    let a = v.abs();
    if a <= 3.0 {
        v * v / 18.0 + 4.0 / 3.0 * (9.0 * v * v + 27.0).ln()
    } else {
        0.5 + 4.0 / 3.0 * 108f64.ln() + (a - 3.0)
    }
}
/// The previous input of an anti-aliased curve and its antiderivative.
type Last = std::cell::Cell<(f64, f64)>;
fn last(v: f64) -> Last {
    std::cell::Cell::new((v, soft_integral(v)))
}
/// [`soft`] with first-order antiderivative anti-aliasing: the curve's
/// mean over the segment from the previous input (`previous`, updated).
#[inline]
fn soft_adaa(v: f64, previous: &Last) -> f64 {
    let integral = soft_integral(v);
    let (p, before) = previous.replace((v, integral));
    let d = v - p;
    if d.abs() < 1e-6 {
        soft(0.5 * (v + p))
    } else {
        (integral - before) / d
    }
}
/// The loudness tracking's time constant (seconds), the level it holds
/// still under, its range, and the level its starting gain is set for.
const TRACK_SECONDS: f64 = 0.3;
const TRACK_FLOOR: f64 = 1e-7;
const TRACK_RANGE: (f64, f64) = (0.5, 64.0);
const TRACK_START_DB: f64 = -18.0;
/// The gain that restores a -18 dBFS Gaussian signal's RMS through the
/// normalised preamp at drive `g` (the tracking's starting point).
fn start_gain(g: f64) -> f64 {
    let sigma = db_to_gain(TRACK_START_DB);
    let (offset, norm) = (soft(BIAS), 1.0 / (g * soft_slope(BIAS)));
    let (mut input, mut output, mut mean, mut weight) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..=400 {
        let z = (i as f64 / 400.0 - 0.5) * 12.0;
        let w = (-0.5 * z * z).exp();
        let y = (soft(g * sigma * z + BIAS) - offset) * norm;
        input += w * sigma * sigma * z * z;
        output += w * y * y;
        mean += w * y;
        weight += w;
    }
    let (mean, output) = (mean / weight, output / weight);
    ((input / weight) / (output - mean * mean).max(1e-30))
        .sqrt()
        .clamp(TRACK_RANGE.0, TRACK_RANGE.1)
}

/// The tone stack's analog transfer function at knob positions (0..1):
/// numerator and denominator coefficients of s^0..s^3.
pub fn tone_stack(bass: f64, mid: f64, treble: f64) -> ([f64; 4], [f64; 4]) {
    let (c1, c2, c3) = (250e-12, 20e-9, 20e-9);
    let (r1, r2, r3, r4) = (250e3, 1e6, 25e3, 56e3);
    let (t, m) = (treble, mid);
    // The bass pot is audio taper.
    let l = ((bass - 1.0) * 3.4).exp();
    let b1 = t * c1 * r1 + m * c3 * r3 + l * (c1 * r2 + c2 * r2) + (c1 * r3 + c2 * r3);
    let b2 = t * (c1 * c2 * r1 * r4 + c1 * c3 * r1 * r4)
        - m * m * (c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + m * (c1 * c3 * r1 * r3 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * (c1 * c2 * r1 * r2 + c1 * c2 * r2 * r4 + c1 * c3 * r2 * r4)
        + l * m * (c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3)
        + (c1 * c2 * r1 * r3 + c1 * c2 * r3 * r4 + c1 * c3 * r3 * r4);
    let b3 = l * m * (c1 * c2 * c3 * r1 * r2 * r3 + c1 * c2 * c3 * r2 * r3 * r4)
        - m * m * (c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4)
        + m * (c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4)
        + t * c1 * c2 * c3 * r1 * r3 * r4
        - t * m * c1 * c2 * c3 * r1 * r3 * r4
        + t * l * c1 * c2 * c3 * r1 * r2 * r4;
    let a1 =
        (c1 * r1 + c1 * r3 + c2 * r3 + c2 * r4 + c3 * r4) + m * c3 * r3 + l * (c1 * r2 + c2 * r2);
    let a2 = m * (c1 * c3 * r1 * r3 - c2 * c3 * r3 * r4 + c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * m * (c1 * c3 * r2 * r3 + c2 * c3 * r2 * r3)
        - m * m * (c1 * c3 * r3 * r3 + c2 * c3 * r3 * r3)
        + l * (c1 * c2 * r2 * r4 + c1 * c2 * r1 * r2 + c1 * c3 * r2 * r4 + c2 * c3 * r2 * r4)
        + (c1 * c2 * r1 * r4
            + c1 * c3 * r1 * r4
            + c1 * c2 * r3 * r4
            + c1 * c2 * r1 * r3
            + c1 * c3 * r3 * r4
            + c2 * c3 * r3 * r4);
    let a3 = l * m * (c1 * c2 * c3 * r1 * r2 * r3 + c1 * c2 * c3 * r2 * r3 * r4)
        - m * m * (c1 * c2 * c3 * r1 * r3 * r3 + c1 * c2 * c3 * r3 * r3 * r4)
        + m * (c1 * c2 * c3 * r3 * r3 * r4 + c1 * c2 * c3 * r1 * r3 * r3
            - c1 * c2 * c3 * r1 * r3 * r4)
        + l * c1 * c2 * c3 * r1 * r2 * r4
        + c1 * c2 * c3 * r1 * r3 * r4;
    ([0.0, b1, b2, b3], [1.0, a1, a2, a3])
}
/// The small-signal top loss of the two anti-aliased curves (the
/// preamp's at twice the rate, the power stage's at the rate): each
/// averages successive samples.
pub fn amp_droop(hz: f64, rate: f64) -> f64 {
    let w = std::f64::consts::PI * hz / rate;
    (0.5 * w).cos() * w.cos()
}
/// |H| of the analog tone stack at `hz`.
pub fn tone_stack_gain(bass: f64, mid: f64, treble: f64, hz: f64) -> f64 {
    let (b, a) = tone_stack(bass, mid, treble);
    let w = std::f64::consts::TAU * hz;
    // s = j w: even powers real, odd imaginary.
    let eval = |c: &[f64; 4]| {
        let re = c[0] - c[2] * w * w;
        let im = c[1] * w - c[3] * w * w * w;
        re.hypot(im)
    };
    eval(&b) / eval(&a)
}
/// The fixed make-up: the stack at noon averages 0 dB (power, 1/12
/// octaves from 80 Hz to 6 kHz).
fn stack_makeup() -> f64 {
    let n = ((6000f64 / 80.0).log2() * 12.0) as usize;
    let mean = (0..=n)
        .map(|i| tone_stack_gain(0.5, 0.5, 0.5, 80.0 * (i as f64 / 12.0).exp2()).powi(2))
        .sum::<f64>()
        / (n + 1) as f64;
    1.0 / mean.sqrt()
}
/// The bilinear transform of a third-order analog section at `rate`:
/// digital (numerator, denominator) normalised to a0 = 1.
fn bilinear(b: [f64; 4], a: [f64; 4], rate: f64) -> ([f64; 4], [f64; 4]) {
    let c = 2.0 * rate;
    // s^k (1 + z^-1)^3 -> c^k (1 - z^-1)^k (1 + z^-1)^(3 - k).
    let poly = |k: usize| -> [f64; 4] {
        let mut p = [1.0, 0.0, 0.0, 0.0];
        let mut len = 1;
        for i in 0..3 {
            let sign = if i < k { -1.0 } else { 1.0 };
            let mut next = [0.0; 4];
            for j in 0..len {
                next[j] += p[j];
                next[j + 1] += sign * p[j];
            }
            p = next;
            len += 1;
        }
        let scale = c.powi(k as i32);
        p.map(|v| v * scale)
    };
    let mut num = [0.0; 4];
    let mut den = [0.0; 4];
    for k in 0..4 {
        let p = poly(k);
        for j in 0..4 {
            num[j] += b[k] * p[j];
            den[j] += a[k] * p[j];
        }
    }
    let d0 = den[0];
    (num.map(|v| v / d0), den.map(|v| v / d0))
}

/// One channel's third-order section (transposed direct form II).
#[derive(Clone, Copy, Default)]
struct Third {
    s: [f64; 3],
}
impl Third {
    #[inline]
    fn process(&mut self, x: f64, b: &[f64; 4], a: &[f64; 4]) -> f64 {
        let y = b[0] * x + self.s[0];
        self.s[0] = b[1] * x - a[1] * y + self.s[1];
        self.s[1] = b[2] * x - a[2] * y + self.s[2];
        self.s[2] = b[3] * x - a[3] * y;
        y
    }
}

/// The cabinet's bands: (kind, Hz, Q, dB).
fn cabinet_bands(cabinet: Cabinet) -> [(Kind, f64, f64, f64); CABINET_BANDS] {
    use Kind::*;
    match cabinet {
        Cabinet::Combo => [
            (Highpass, 80.0, 0.9, 0.0),
            (Peaking, 120.0, 1.2, 1.5),
            (Peaking, 600.0, 1.0, -1.5),
            (Peaking, 2400.0, 1.5, 3.0),
            (Lowpass, 5200.0, 0.54, 0.0),
            (Lowpass, 5200.0, 1.31, 0.0),
        ],
        Cabinet::Suitcase => [
            (Highpass, 65.0, 1.1, 0.0),
            (Peaking, 105.0, 1.4, 2.5),
            (Peaking, 1800.0, 1.0, 1.5),
            (Peaking, 3500.0, 1.5, -2.0),
            (Lowpass, 6000.0, 0.54, 0.0),
            (Lowpass, 6000.0, 1.31, 0.0),
        ],
        Cabinet::Bass => [
            (Highpass, 45.0, 1.2, 0.0),
            (Peaking, 75.0, 1.5, 3.0),
            (Peaking, 450.0, 0.9, -2.5),
            (Peaking, 1400.0, 1.5, 1.0),
            (Lowpass, 3200.0, 0.54, 0.0),
            (Lowpass, 3200.0, 1.31, 0.0),
        ],
        Cabinet::None => [(Peaking, 1000.0, 1.0, 0.0); CABINET_BANDS],
    }
}
/// The cabinet's gain at `hz` (before its normalisation).
pub fn cabinet_gain(cabinet: Cabinet, rate: f64, hz: f64) -> f64 {
    cabinet_bands(cabinet)
        .iter()
        .map(|(kind, f, q, g)| {
            Coefficients::rbj(*kind, rate, f.min(0.45 * rate), *q, *g)
                .unwrap()
                .magnitude(hz, rate)
        })
        .product()
}

pub(crate) struct Amp {
    rate: f64,
    cabinet: Cabinet,
    drive: Smooth,
    bass: Smooth,
    mid: Smooth,
    treble: Smooth,
    sag: Smooth,
    output: Smooth,
    kernel: Kernel2x,
    shapers: [Shaper2x; 2],
    dc: [DcBlock; 2],
    stack: [Third; 2],
    b: [f64; 4],
    a: [f64; 4],
    makeup: f64,
    cab: [[Biquad; CABINET_BANDS]; 2],
    cab_makeup: f64,
    /// The drive's gain and the output's (with the cabinet's make-up),
    /// recomputed only while they glide.
    gain: f64,
    out_gain: f64,
    envelope: f64,
    rise: f64,
    fall: f64,
    /// The anti-aliasing's previous inputs (preamp, power stage).
    pre_last: [Last; 2],
    power_last: [Last; 2],
    /// The loudness tracking: input and output power, gain, start.
    track_in: f64,
    track_out: f64,
    track_gain: f64,
    track_coefficient: f64,
    countdown: u32,
}
impl Amp {
    pub fn new(rate: f64, cabinet: Cabinet, v: &[f64]) -> Self {
        let bands = cabinet_bands(cabinet);
        let cab: [Biquad; CABINET_BANDS] = std::array::from_fn(|i| {
            let (kind, f, q, g) = bands[i];
            Biquad::new(Coefficients::rbj(kind, rate, f.min(0.45 * rate), q, g).unwrap())
        });
        let mut block = Self {
            rate,
            cabinet,
            drive: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            bass: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            mid: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            treble: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            sag: Smooth::new(v[4], rate, PARAMS[4].smoothing),
            output: Smooth::new(v[5], rate, PARAMS[5].smoothing),
            kernel: Kernel2x::new(),
            shapers: [Shaper2x::new(); 2],
            dc: [DcBlock::new(rate, 8.0, 8.0); 2],
            stack: [Third::default(); 2],
            b: [0.0; 4],
            a: [1.0, 0.0, 0.0, 0.0],
            makeup: stack_makeup(),
            cab: [cab; 2],
            cab_makeup: 1.0 / cabinet_gain(cabinet, rate, 1000.0),
            gain: db_to_gain(v[0]),
            out_gain: db_to_gain(v[5]) / cabinet_gain(cabinet, rate, 1000.0),
            envelope: 0.0,
            rise: 1.0 - (-1.0 / (0.040 * rate)).exp(),
            fall: 1.0 - (-1.0 / (0.250 * rate)).exp(),
            pre_last: [last(BIAS), last(BIAS)],
            power_last: [last(0.0), last(0.0)],
            track_in: 0.0,
            track_out: 0.0,
            track_gain: start_gain(db_to_gain(v[0])),
            track_coefficient: 1.0 - (-1.0 / (TRACK_SECONDS * rate)).exp(),
            countdown: 0,
        };
        block.restack();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.drive.set(value),
            1 => self.bass.set(value),
            2 => self.mid.set(value),
            3 => self.treble.set(value),
            4 => self.sag.set(value),
            5 => self.output.set(value),
            _ => {}
        }
    }
    pub fn latency(&self) -> usize {
        Shaper2x::latency_frames()
    }
    pub fn tail_frames(&self) -> u64 {
        Shaper2x::tail_frames() as u64 + (0.2 * self.rate) as u64
    }
    fn restack(&mut self) {
        let (b, a) = tone_stack(self.bass.value, self.mid.value, self.treble.value);
        let (b, a) = bilinear(b, a, self.rate);
        self.b = b;
        self.a = a;
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            if self.bass.moving() || self.mid.moving() || self.treble.moving() {
                self.bass.advance(CONTROL_FRAMES);
                self.mid.advance(CONTROL_FRAMES);
                self.treble.advance(CONTROL_FRAMES);
                self.restack();
            }
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        if self.drive.moving() {
            self.gain = db_to_gain(self.drive.next());
        }
        if self.output.moving() {
            self.out_gain = db_to_gain(self.output.next()) * self.cab_makeup;
        }
        let (g, out) = (self.gain, self.out_gain);
        let sag = self.sag.next();
        let norm = 1.0 / (g * soft_slope(BIAS));
        let offset = soft(BIAS);
        let headroom = 1.0 / (1.0 + 2.0 * sag * self.envelope);
        let mut pre = [0.0f64; 2];
        // Both channels' shapers at once (bit for bit `process_with` on
        // each in turn: each channel's curve keeps its own history).
        let last = &self.pre_last;
        let curve =
            |ch: usize, u: f32| ((soft_adaa(g * f64::from(u) + BIAS, &last[ch]) - offset) * norm) as f32;
        let shaped = Shaper2x::process_pair_with(&mut self.shapers, x, &self.kernel, curve);
        for ch in 0..2 {
            pre[ch] = self.dc[ch].process(f64::from(shaped[ch]));
        }
        // Drive adds density, not level: the curve's output follows its
        // input's loudness.
        let power_in = 0.5 * (f64::from(x[0]).powi(2) + f64::from(x[1]).powi(2));
        let power_out = 0.5 * (pre[0] * pre[0] + pre[1] * pre[1]);
        self.track_in += (power_in - self.track_in) * self.track_coefficient;
        self.track_out += (power_out - self.track_out) * self.track_coefficient;
        if self.track_in > TRACK_FLOOR && self.track_out > 1e-30 {
            self.track_gain = (self.track_in / self.track_out)
                .sqrt()
                .clamp(TRACK_RANGE.0, TRACK_RANGE.1);
        }
        let mut y = [0.0f32; 2];
        let mut peak = 0.0f64;
        for ch in 0..2 {
            let toned =
                self.stack[ch].process(pre[ch] * self.track_gain, &self.b, &self.a) * self.makeup;
            let power = headroom * soft_adaa(toned / headroom, &self.power_last[ch]);
            peak = peak.max(power.abs());
            let mut v = (power * out) as f32;
            if self.cabinet != Cabinet::None {
                for f in self.cab[ch].iter_mut() {
                    v = f.process(v);
                }
            }
            y[ch] = v;
        }
        let k = if peak > self.envelope {
            self.rise
        } else {
            self.fall
        };
        self.envelope += (peak - self.envelope) * k;
        if self.envelope < 1e-12 {
            self.envelope = 0.0;
        }
        y
    }
    pub fn reset(&mut self) {
        for s in self.shapers.iter_mut() {
            s.reset();
        }
        self.dc = [DcBlock::new(self.rate, 8.0, 8.0); 2];
        self.stack = [Third::default(); 2];
        for f in self.cab.iter_mut().flatten() {
            f.reset();
        }
        self.envelope = 0.0;
        self.pre_last = [last(BIAS), last(BIAS)];
        self.power_last = [last(0.0), last(0.0)];
        self.track_in = 0.0;
        self.track_out = 0.0;
        self.track_gain = start_gain(self.gain);
    }
}
