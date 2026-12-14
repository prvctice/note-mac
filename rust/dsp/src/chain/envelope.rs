//! `envelope_filter`: the touch-sensitive auto-wah of funk keyboards and
//! guitars. A resonant filter whose frequency follows the playing: an
//! envelope follower (stereo-linked peak detector with its own attack and
//! release) opens it from `frequency` by up to `range` octaves (negative
//! `range` sweeps down), so a hard note quacks open and falls back as it
//! decays.
//!
//! The filter is a topology-preserving (trapezoidal) state-variable filter
//! (Zavalishin, "The Art of VA Filter Design", 2012), which stays stable
//! and free of zipper noise while its frequency moves every sample: the
//! warped coefficient `g = tan(pi f / fs)` is computed every
//! [`CONTROL_FRAMES`] frames and interpolated linearly in between. Shapes:
//! `lowpass` (the resonant peak rises `q` times above the passband at the
//! frequency) and `bandpass` (normalized: unity gain at the centre, `q` sets
//! the width). Everything is in seconds and Hz, so the block is the same at
//! every rate.
//!
//! The envelope: `e` follows max(|L|, |R|) with one-pole attack and release
//! time constants; the sweep position is `p = min(1, e * 10^(sensitivity/20))`
//! and the frequency `frequency * 2^(range * p)`, held to 20 Hz..0.45 fs.
use super::util::{db_to_gain, Smooth};
use super::{EnvelopeShape, Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::PI;

pub const PARAMS: [Param; 7] = [
    Param::new("frequency", "Hz", 60.0, 5000.0, 320.0, 0.03),
    Param::new("range", "oct", -5.0, 5.0, 3.0, 0.03),
    Param::new("sensitivity_db", "dB", -24.0, 48.0, 12.0, 0.02),
    Param::new("attack", "s", 0.0005, 0.2, 0.004, 0.02),
    Param::new("release", "s", 0.005, 2.0, 0.15, 0.02),
    Param::new("q", "", 0.5, 12.0, 3.0, 0.03),
    Param::MIX,
];

/// One channel's trapezoidal state-variable filter.
#[derive(Clone, Copy, Debug, Default)]
struct Svf {
    ic1: f64,
    ic2: f64,
}
impl Svf {
    /// Returns (bandpass v1, lowpass v2).
    #[inline]
    fn tick(&mut self, x: f64, g: f64, k: f64) -> (f64, f64) {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v1, v2)
    }
}

pub(crate) struct EnvelopeFilter {
    rate: f64,
    shape: EnvelopeShape,
    frequency: Smooth,
    range: Smooth,
    q: Smooth,
    sensitivity: f64,
    attack: f64,
    release: f64,
    /// One-pole coefficients for `attack` and `release`.
    rise: f64,
    fall: f64,
    envelope: f64,
    /// The warped coefficient now, its step per frame toward the next
    /// control point, and the frequency it corresponds to (the meter).
    g: f64,
    step: f64,
    hz: f64,
    countdown: u32,
    filters: [Svf; 2],
}
impl EnvelopeFilter {
    pub fn new(rate: f64, shape: EnvelopeShape, v: &[f64]) -> Self {
        let mut block = Self {
            rate,
            shape,
            frequency: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            range: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            q: Smooth::new(v[5], rate, PARAMS[5].smoothing),
            sensitivity: db_to_gain(v[2]),
            attack: v[3],
            release: v[4],
            rise: 0.0,
            fall: 0.0,
            envelope: 0.0,
            g: 0.0,
            step: 0.0,
            hz: v[0],
            countdown: 0,
            filters: [Svf::default(); 2],
        };
        block.times();
        block.g = block.warp(block.target_hz());
        block.hz = block.target_hz();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.frequency.set(value),
            1 => self.range.set(value),
            2 => self.sensitivity = db_to_gain(value),
            3 => {
                self.attack = value;
                self.times();
            }
            4 => {
                self.release = value;
                self.times();
            }
            5 => self.q.set(value),
            _ => {}
        }
    }
    fn times(&mut self) {
        self.rise = 1.0 - (-1.0 / (self.attack * self.rate)).exp();
        self.fall = 1.0 - (-1.0 / (self.release * self.rate)).exp();
    }
    /// The sweep position now, 0..1.
    fn position(&self) -> f64 {
        (self.envelope * self.sensitivity).min(1.0)
    }
    fn target_hz(&self) -> f64 {
        (self.frequency.value * (self.range.value * self.position()).exp2())
            .clamp(20.0, 0.45 * self.rate)
    }
    fn warp(&self, hz: f64) -> f64 {
        (PI * hz / self.rate).tan()
    }
    /// The filter's frequency now (Hz): the block's meter.
    pub fn frequency_hz(&self) -> f64 {
        self.hz
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        let level = f64::from(x[0].abs().max(x[1].abs()));
        let coefficient = if level > self.envelope {
            self.rise
        } else {
            self.fall
        };
        self.envelope += (level - self.envelope) * coefficient;
        if self.countdown == 0 {
            self.frequency.advance(CONTROL_FRAMES);
            self.range.advance(CONTROL_FRAMES);
            self.q.advance(CONTROL_FRAMES);
            self.hz = self.target_hz();
            let next = self.warp(self.hz);
            self.step = (next - self.g) / f64::from(CONTROL_FRAMES);
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.g += self.step;
        let k = 1.0 / self.q.value;
        let mut y = [0.0f32; 2];
        for (c, out) in y.iter_mut().enumerate() {
            let (band, low) = self.filters[c].tick(f64::from(x[c]), self.g, k);
            *out = match self.shape {
                EnvelopeShape::Lowpass => low,
                EnvelopeShape::Bandpass => k * band,
            } as f32;
        }
        y
    }
    /// A resonance rings for about q / (pi f) seconds: allow a second.
    pub fn tail_frames(&self) -> u64 {
        self.rate as u64
    }
    /// Whether, fed exact silence, it plays exact zeros from here on (its
    /// filters hold nothing an f32 can hear).
    pub fn rests(&self) -> bool {
        self.filters
            .iter()
            .all(|f| f.ic1.abs() < crate::biquad::FAINT && f.ic2.abs() < crate::biquad::FAINT)
    }
    pub fn reset(&mut self) {
        self.filters = [Svf::default(); 2];
        self.envelope = 0.0;
        self.hz = self.target_hz();
        self.g = self.warp(self.hz);
        self.step = 0.0;
        self.countdown = 0;
    }
}
