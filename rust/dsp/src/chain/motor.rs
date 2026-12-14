//! `motor`: a vibraphone's motor-driven tremolo, on the bus.
//!
//! On a vibraphone a motor turns a row of discs, one at the top of each
//! resonator tube, all on one shaft. Closing a tube removes the
//! resonator's reinforcement of its bar's fundamental; the upper modes,
//! which the tube does not reinforce, barely change. So the tremolo is
//! (a) one shared rotation for every note (all discs sit on the same
//! shaft, unlike a per-voice LFO that restarts at each onset), (b) deep in
//! the fundamental band and shallow above it, and (c) a motor: it speeds
//! up and slows down with inertia rather than jumping.
//!
//! The signal is split at `crossover` by a 12 dB/octave state-variable
//! low-pass (Zavalishin's trapezoidal SVF, Q 0.707) and its complement
//! (`high = x - low`, so with no modulation the two sum back to the input
//! exactly). With the disc's opening `m = (1 - cos 2 pi phi) / 2` (0 open,
//! 1 closed) the output is
//!
//! ```text
//! y = (1 - depth * upper * m) * high + (1 - depth * m) * low
//! ```
//!
//! `rate` glides with a 0.35 s time constant (the motor's inertia), and the
//! phase accumulates it, so speed changes never jump. `spread` offsets the
//! right channel's phase by up to a quarter turn (the two sides of the
//! instrument heard from a stereo pair). Everything is in seconds and Hz,
//! so the block is the same at every rate.
//!
//! **Per bar** (`per_bar` 1): the band split above is only an
//! approximation: the tube under each bar is tuned to that bar's
//! fundamental, so it is each bar's fundamental that swells and fades,
//! whatever its frequency, and its tuned overtones that do not, whatever
//! theirs. No frequency split can say which is which once the bars are
//! summed (a low bar's 4x overtone and a high bar's fundamental share
//! 700-1400 Hz). With `per_bar` the block leaves the sound alone and
//! hands its shaft (turn, speed, depth: [`Motor::bar_drive`]) to the
//! engine, whose voices apply `1 - depth * tube * closed` to each mode by
//! that mode's `tube` coupling (`InstrumentEngine::set_bus_motor`).
use super::util::Smooth;
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

pub const PARAMS: [Param; 7] = [
    Param::new("rate", "Hz", 0.0, 12.0, 4.5, 0.35),
    Param::new("depth", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("crossover", "Hz", 150.0, 5000.0, 1400.0, 0.05),
    Param::new("upper", "", 0.0, 1.0, 0.2, 0.05),
    Param::new("spread", "", 0.0, 1.0, 0.2, 0.05),
    Param::new("per_bar", "", 0.0, 1.0, 0.0, 0.01),
    Param::MIX,
];

/// One channel's trapezoidal state-variable low-pass.
#[derive(Clone, Copy, Debug, Default)]
struct Svf {
    ic1: f64,
    ic2: f64,
}
impl Svf {
    #[inline]
    fn lowpass(&mut self, x: f64, a1: f64, a2: f64, a3: f64) -> f64 {
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        v2
    }
}

pub(crate) struct Motor {
    rate: f64,
    speed: Smooth,
    depth: Smooth,
    crossover: Smooth,
    upper: Smooth,
    spread: Smooth,
    /// 1: drive the voices' tubes instead of splitting the sound.
    per_bar: bool,
    /// The speed and depth the shaft turned with on the last frame.
    last: (f64, f64),
    /// The shaft's turn, 0..1.
    phase: f64,
    /// SVF coefficients for the crossover now.
    a: [f64; 3],
    countdown: u32,
    filters: [Svf; 2],
}
impl Motor {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let mut block = Self {
            rate,
            speed: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            depth: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            crossover: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            upper: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            spread: Smooth::new(v[4], rate, PARAMS[4].smoothing),
            per_bar: v[5] >= 0.5,
            last: (v[0], v[1]),
            phase: 0.0,
            a: [0.0; 3],
            countdown: 0,
            filters: [Svf::default(); 2],
        };
        block.coefficients();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.speed.set(value),
            1 => self.depth.set(value),
            2 => self.crossover.set(value),
            3 => self.upper.set(value),
            4 => self.spread.set(value),
            5 => self.per_bar = value >= 0.5,
            _ => {}
        }
    }
    fn coefficients(&mut self) {
        let hz = self.crossover.value.min(0.45 * self.rate);
        let g = (PI * hz / self.rate).tan();
        let k = 2.0 * FRAC_1_SQRT_2;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        self.a = [a1, a2, g * a2];
    }
    /// The shaft's turn now (0..1): the block's meter, and what tests read.
    pub fn phase(&self) -> f64 {
        self.phase
    }
    /// With `per_bar`: the shaft's turn (0..1, after the last frame), its
    /// speed (Hz) and the depth, for the engine's voices.
    pub fn bar_drive(&self) -> Option<(f64, f64, f64)> {
        self.per_bar.then_some((self.phase, self.last.0, self.last.1))
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.per_bar {
            let speed = self.speed.next();
            let depth = self.depth.next();
            self.phase += speed / self.rate;
            self.phase -= self.phase.floor();
            self.last = (speed, depth);
            return x;
        }
        if self.countdown == 0 {
            self.crossover.advance(CONTROL_FRAMES);
            self.coefficients();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let speed = self.speed.next();
        let depth = self.depth.next();
        let upper = self.upper.next();
        let spread = self.spread.next();
        self.phase += speed / self.rate;
        self.phase -= self.phase.floor();
        let [a1, a2, a3] = self.a;
        let mut y = [0.0f32; 2];
        for (c, out) in y.iter_mut().enumerate() {
            let turn = self.phase + if c == 1 { 0.25 * spread } else { 0.0 };
            let closed = 0.5 - 0.5 * (TAU * turn).cos();
            let input = f64::from(x[c]);
            let low = self.filters[c].lowpass(input, a1, a2, a3);
            let high = input - low;
            let value = (1.0 - depth * upper * closed) * high + (1.0 - depth * closed) * low;
            *out = value as f32;
        }
        y
    }
    /// The low-pass settles in a few periods of the crossover.
    pub fn tail_frames(&self) -> u64 {
        (self.rate * 0.05) as u64
    }
    /// Whether, fed exact silence, it plays exact zeros from here on (per
    /// bar it passes its input; otherwise its crossover holds nothing an
    /// f32 can hear).
    pub fn rests(&self) -> bool {
        self.per_bar
            || self
                .filters
                .iter()
                .all(|f| f.ic1.abs() < crate::biquad::FAINT && f.ic2.abs() < crate::biquad::FAINT)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the shaft
    /// turns and the parameters glide as `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        if self.per_bar {
            self.process([0.0; 2]);
            return;
        }
        if self.countdown == 0 {
            self.crossover.advance(CONTROL_FRAMES);
            self.coefficients();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let speed = self.speed.next();
        self.depth.next();
        self.upper.next();
        self.spread.next();
        self.phase += speed / self.rate;
        self.phase -= self.phase.floor();
        // The crossover's decay, as `process` runs it on the silence.
        let [a1, a2, a3] = self.a;
        for f in self.filters.iter_mut() {
            if f.ic1 != 0.0 || f.ic2 != 0.0 {
                f.lowpass(0.0, a1, a2, a3);
            }
        }
    }
    pub fn reset(&mut self) {
        self.filters = [Svf::default(); 2];
        self.countdown = 0;
    }
}
