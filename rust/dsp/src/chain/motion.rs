//! `motion`: slow, unsynchronized movement for pads, the thing that makes a
//! held chord breathe instead of sitting still. A resonant low-pass per
//! channel whose cutoff wanders around `frequency` by up to `depth`
//! octaves, and a slow equal-power drift of the image between the
//! speakers.
//!
//! The cutoff of channel `c` is `frequency * 2^(depth * m_c)` (held to
//! 20 Hz..0.45 fs), where `m_c = (1 - drift) * sin(2 pi (rate t + o_c)) +
//! drift * w_c(t)`, so `m_c` stays in -1..1: `drift` hands the movement
//! from a sine to a band-limited random wander (bandwidth `1.5 * rate` at
//! preparation, one per channel), which never repeats. The right channel's sine runs
//! `spread / 2` of a cycle behind the left, and its wander is its own, so
//! `spread` 0 moves both channels together and 1 moves them apart (the
//! chord seems to turn in the room). `pan` swings the image by up to a
//! quarter of the way to each side on a second, slower sine (0.61 times
//! `rate`), at constant power.
//!
//! The filter is the trapezoidal state-variable filter of
//! `envelope_filter` (Zavalishin, "The Art of VA Filter Design"), stable
//! and free of zipper noise while its cutoff moves; `q` is its resonance
//! (0.707 is flat, Butterworth). Its warped coefficient is computed every
//! [`CONTROL_FRAMES`] frames and interpolated per frame.
use super::util::{Drift, Rng, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::{FRAC_PI_4, PI, TAU};

pub const PARAMS: [Param; 8] = [
    Param::new("frequency", "Hz", 80.0, 12000.0, 1800.0, 0.05),
    Param::new("depth", "oct", 0.0, 4.0, 1.0, 0.05),
    Param::new("rate", "Hz", 0.01, 2.0, 0.07, 0.05),
    Param::new("drift", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("spread", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("q", "", 0.5, 6.0, 0.9, 0.05),
    Param::new("pan", "", 0.0, 1.0, 0.2, 0.05),
    Param::MIX,
];
/// The pan sine's rate against `rate`.
const PAN_RATIO: f64 = 0.61;
/// The wander's bandwidth against `rate` (set when the block is prepared;
/// a later `rate` moves the sines only, so moving it never jumps).
const WANDER_RATIO: f64 = 1.5;

#[derive(Clone, Copy, Debug, Default)]
struct Svf {
    ic1: f64,
    ic2: f64,
}
impl Svf {
    #[inline]
    fn lowpass(&mut self, x: f64, g: f64, k: f64) -> f64 {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        v2
    }
}

pub(crate) struct Motion {
    fs: f64,
    p: [Smooth; 7],
    /// The movement sine's and the pan sine's phases (cycles).
    phase: f64,
    pan_phase: f64,
    wander: [Drift; 2],
    /// Per channel: the warped coefficient now, its step per frame, and
    /// the cutoff (Hz) at the last control point.
    g: [f64; 2],
    step: [f64; 2],
    hz: [f64; 2],
    pan: [f64; 2],
    countdown: u32,
    filters: [Svf; 2],
}
impl Motion {
    pub fn new(fs: f64, seed: u64, v: &[f64]) -> Self {
        let mut rng = Rng::new(seed);
        let wander_hz = (v[2] * WANDER_RATIO).max(0.01);
        let mut block = Self {
            fs,
            p: std::array::from_fn(|i| Smooth::new(v[i], fs, PARAMS[i].smoothing)),
            phase: rng.unit(),
            pan_phase: rng.unit(),
            // The wanders advance once per control point.
            wander: [
                Drift::new(seed ^ 0x5A5A, fs / f64::from(CONTROL_FRAMES), wander_hz),
                Drift::new(seed ^ 0xA5A5, fs / f64::from(CONTROL_FRAMES), wander_hz),
            ],
            g: [0.0; 2],
            step: [0.0; 2],
            hz: [v[0]; 2],
            pan: [1.0; 2],
            countdown: 0,
            filters: [Svf::default(); 2],
        };
        let targets = block.targets([0.0; 2]);
        block.hz = targets;
        block.g = targets.map(|hz| block.warp(hz));
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if local < self.p.len() {
            self.p[local].set(value);
        }
    }
    fn warp(&self, hz: f64) -> f64 {
        (PI * hz / self.fs).tan()
    }
    /// The cutoffs for the channels' wander values `w`.
    fn targets(&self, w: [f64; 2]) -> [f64; 2] {
        let frequency = self.p[0].value;
        let depth = self.p[1].value;
        let drift = self.p[3].value;
        let spread = self.p[4].value;
        let offsets = [0.0, 0.5 * spread];
        std::array::from_fn(|c| {
            let sine = (TAU * (self.phase - offsets[c])).sin();
            let m = (1.0 - drift) * sine + drift * w[c];
            (frequency * (depth * m).exp2()).clamp(20.0, 0.45 * self.fs)
        })
    }
    /// The filter's cutoff now (left, right; Hz): the block's meter.
    pub fn cutoffs(&self) -> [f64; 2] {
        self.hz
    }
    fn control(&mut self) {
        for p in &mut self.p {
            p.advance(CONTROL_FRAMES);
        }
        let frames = f64::from(CONTROL_FRAMES);
        let rate = self.p[2].value;
        self.phase = (self.phase + rate * frames / self.fs).fract();
        self.pan_phase = (self.pan_phase + PAN_RATIO * rate * frames / self.fs).fract();
        let w = [self.wander[0].next(), self.wander[1].next()];
        let targets = self.targets(w);
        self.hz = targets;
        let next = targets.map(|hz| self.warp(hz));
        for (c, next) in next.into_iter().enumerate() {
            self.step[c] = (next - self.g[c]) / frames;
        }
        let swing = self.p[6].value * 0.5 * (TAU * self.pan_phase).sin();
        let (s, c) = (FRAC_PI_4 * (1.0 + swing)).sin_cos();
        self.pan = [c * std::f64::consts::SQRT_2, s * std::f64::consts::SQRT_2];
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let k = 1.0 / self.p[5].value;
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            self.g[c] += self.step[c];
            let v = self.filters[c].lowpass(f64::from(x[c]), self.g[c], k);
            y[c] = (v * self.pan[c]) as f32;
        }
        y
    }
    pub fn tail_frames(&self) -> u64 {
        (0.5 * self.fs) as u64
    }
    /// Whether, fed exact silence, it plays exact zeros from here on (its
    /// filters hold nothing an f32 can hear).
    pub fn rests(&self) -> bool {
        self.filters
            .iter()
            .all(|f| f.ic1.abs() < crate::biquad::FAINT && f.ic2.abs() < crate::biquad::FAINT)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock and the cutoffs' glide move as `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let k = 1.0 / self.p[5].value;
        for c in 0..2 {
            self.g[c] += self.step[c];
            // The filter's decay, as `process` runs it on the silence.
            if self.filters[c].ic1 != 0.0 || self.filters[c].ic2 != 0.0 {
                self.filters[c].lowpass(0.0, self.g[c], k);
            }
        }
    }
    pub fn reset(&mut self) {
        self.filters = [Svf::default(); 2];
    }
}
