//! `tremolo`: the electric piano's amplitude tremolo, from the suitcase
//! Rhodes's stereo "vibrato" (the two speakers' levels swinging in
//! opposite directions, so the sound moves side to side while the sum
//! stays steady) to the Wurlitzer's one-speaker amplitude tremolo.
//!
//! One low-frequency oscillator `m` (−1..1) at `rate` sets both channels'
//! gains with a linear law, as the suitcase's preamp does:
//!
//! ```text
//! gL = 1 − depth (1 + m) / 2
//! gR = 1 − depth (1 − c m) / 2      c = 2 spread − 1
//! ```
//!
//! At `spread` 1 the channels are in antiphase and `gL + gR = 2 − depth` is
//! constant: the mono sum does not pulse (an equal-power pan's sum does, by
//! up to 3 dB); at `spread` 0 both channels move together (the Wurlitzer).
//! `shape` rounds the sine toward a square, `tanh(k sin θ) / tanh(k)` with
//! `k = 4 shape` (an optical cell's lingering at the extremes). Both gains
//! are scaled by `1 / sqrt((1 − depth/2)² + depth² e₂ / 4)`, `e₂` the mean
//! of `m²` (0.5 for the sine), so turning the depth up keeps the average
//! loudness of each channel.
//!
//! The gains are computed every [`CONTROL_FRAMES`] frames and interpolated
//! linearly in between; the phase advances by the smoothed rate, so a
//! moving rate glides without a jump; depth, spread and shape glide too.
use super::util::Smooth;
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::TAU;

pub const PARAMS: [Param; 5] = [
    Param::new("rate", "Hz", 0.1, 16.0, 4.5, 0.12),
    Param::new("depth", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("spread", "", 0.0, 1.0, 1.0, 0.05),
    Param::new("shape", "", 0.0, 1.0, 0.0, 0.05),
    Param::MIX,
];

/// The mean of `m²` for `shape` (measured: 0.5 for the sine, rising toward
/// 1 for the square); within 0.01 of the exact mean everywhere.
pub fn mean_square(shape: f64) -> f64 {
    let k = 4.0 * shape;
    if k < 1e-3 {
        return 0.5;
    }
    // Midpoint sum over a quarter period (the shape is symmetric).
    let n = 64;
    let t = k.tanh();
    (0..n)
        .map(|i| {
            let x = (i as f64 + 0.5) / n as f64 * TAU / 4.0;
            let m = (k * x.sin()).tanh() / t;
            m * m
        })
        .sum::<f64>()
        / n as f64
}

/// The two channels' gains for an oscillator angle `theta` (radians).
pub fn gains(theta: f64, depth: f64, spread: f64, shape: f64, e2: f64) -> [f64; 2] {
    let s = theta.sin();
    let k = 4.0 * shape;
    let m = if k < 1e-3 {
        s
    } else {
        (k * s).tanh() / k.tanh()
    };
    let c = 2.0 * spread - 1.0;
    let half = 0.5 * depth;
    let makeup = 1.0 / ((1.0 - half) * (1.0 - half) + half * half * e2).sqrt();
    [
        (1.0 - half * (1.0 + m)) * makeup,
        (1.0 - half * (1.0 - c * m)) * makeup,
    ]
}

pub(crate) struct Tremolo {
    rate: f64,
    hz: Smooth,
    depth: Smooth,
    spread: Smooth,
    shape: Smooth,
    /// The oscillator's phase in cycles (0..1) at the next control point.
    phase: f64,
    /// `mean_square(shape)`, refreshed when the shape moves.
    e2: f64,
    e2_shape: f64,
    /// The gains now and their step per frame toward the next control
    /// point (every [`CONTROL_FRAMES`] frames, interpolated linearly: the
    /// oscillator is at most 16 Hz, so a 16-frame line is within 1e-4 of
    /// the curve).
    gain: [f64; 2],
    step: [f64; 2],
    countdown: u32,
}
impl Tremolo {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let mut block = Self {
            rate,
            hz: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            depth: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            spread: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            shape: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            phase: 0.0,
            e2: mean_square(v[3]),
            e2_shape: v[3],
            gain: [1.0; 2],
            step: [0.0; 2],
            countdown: 0,
        };
        block.gain = block.target();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.hz.set(value),
            1 => self.depth.set(value),
            2 => self.spread.set(value),
            3 => self.shape.set(value),
            _ => {}
        }
    }
    /// The oscillator's phase now (cycles, 0..1): the block's meter.
    pub fn phase(&self) -> f64 {
        self.phase
    }
    fn target(&self) -> [f64; 2] {
        gains(
            self.phase * TAU,
            self.depth.value,
            self.spread.value,
            self.shape.value,
            self.e2,
        )
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            // The parameters glide at control rate; the phase advances by
            // the gliding rate over the next control period.
            self.hz.advance(CONTROL_FRAMES);
            self.depth.advance(CONTROL_FRAMES);
            self.spread.advance(CONTROL_FRAMES);
            self.shape.advance(CONTROL_FRAMES);
            let shape = self.shape.value;
            if shape != self.e2_shape
                && ((shape - self.e2_shape).abs() > 0.002 || !self.shape.moving())
            {
                // Only while the shape glides (in steps of 0.002, then
                // exactly where it lands); at rest this is never taken.
                self.e2 = mean_square(shape);
                self.e2_shape = shape;
            }
            self.phase += self.hz.value * f64::from(CONTROL_FRAMES) / self.rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
            let next = self.target();
            let n = f64::from(CONTROL_FRAMES);
            self.step = [(next[0] - self.gain[0]) / n, (next[1] - self.gain[1]) / n];
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.gain[0] += self.step[0];
        self.gain[1] += self.step[1];
        [
            (f64::from(x[0]) * self.gain[0]) as f32,
            (f64::from(x[1]) * self.gain[1]) as f32,
        ]
    }
    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.gain = self.target();
        self.step = [0.0; 2];
        self.countdown = 0;
    }
}
