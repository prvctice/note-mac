//! `phaser`: the all-pass phase shifter of the 1970s pedals and studio
//! boxes (the four-stage Phase 90 and Small Stone, the six- and eight-stage
//! units after them).
//!
//! `stages` (4, 6 or 8) identical first-order all-passes, each with its
//! corner at `f`, run in series; the block's output is the input plus the
//! chain's output, halved, as the pedals sum them. Where the chain has
//! turned the phase by an odd multiple of half a cycle the two cancel:
//! `stages / 2` notches, at
//!
//! ```text
//! tan(pi f_notch / fs) = tan(pi f / fs) * tan(pi (2j + 1) / (2 stages)),  j = 0 .. stages/2 - 1
//! ```
//!
//! (for four stages 0.414 f and 2.414 f; between them the sum is whole).
//! Each stage is the bilinear transform of `(1 - s/w) / (1 + s/w)` with its
//! corner pre-warped, so the notches sit where the formula says at every
//! rate.
//!
//! **The sweep is exponential**, as a light-dependent resistor's or a
//! JFET's is: the corner is `centre * 2^(depth m / 2)`, so it spans
//! `depth` octaves around `centre` (geometric) and the notches move by
//! equal musical intervals. `m` is the hardware's triangle rounded at its
//! turns, `sin(pi/2 tri)`: it lingers a little at the ends of the sweep and
//! crosses the middle at an even pace. The corner is held to 10 Hz..0.45 fs.
//! `spread` puts the right channel's oscillator `spread` half-cycles behind
//! the left (1: the notches move in opposite directions on the two sides).
//!
//! **Feedback** (`feedback`, -0.9..0.9; negative inverts it) returns the
//! last stage's output to the first stage's input through a soft
//! saturation (a rational tanh), so the resonant peaks between the notches
//! round off and ring instead of whistling, and the loop stays bounded at
//! every setting (its gain is at most 0.9 and the saturation holds what it
//! returns under 1). What it returns waits [`LOOP_SECONDS`] (one frame at
//! 48 kHz) at every rate from 48 kHz up, so the resonances sit where they
//! do at 48 kHz (a single frame was half as long at 96 kHz: at feedback
//! 0.85 a held 650 Hz tone swung 5.1 dB there against 4.7 at 48); below 48
//! kHz the loop cannot wait less than its one frame (22.7 us at 44.1 kHz,
//! within 0.02 dB of 48 kHz's swing).
//!
//! The corner is computed every [`CONTROL_FRAMES`] frames and the stage
//! coefficient interpolated linearly in between; the rate glides, and the
//! oscillator advances by the gliding rate, so moving any control never
//! steps. `mix` 1 is the pedal (the dry sound plus the shifted, halved); 0
//! is the dry sound alone.
use super::util::Smooth;
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::PI;

pub(crate) const PARAMS: [Param; 6] = [
    Param::new("rate", "Hz", 0.02, 10.0, 0.4, 0.1),
    Param::new("depth", "oct", 0.0, 6.0, 3.0, 0.05),
    Param::new("centre", "Hz", 100.0, 4000.0, 700.0, 0.05),
    Param::new("feedback", "", -0.9, 0.9, 0.0, 0.03),
    Param::new("spread", "", 0.0, 1.0, 0.0, 0.05),
    Param::MIX,
];
/// The `stages` a phaser may have.
pub const STAGES: [u8; 3] = [4, 6, 8];
const MAX_STAGES: usize = 8;
/// The corner's floor (Hz) and ceiling (fraction of the rate).
const LOWEST_HZ: f64 = 10.0;
const HIGHEST: f64 = 0.45;
/// How long the feedback waits before it re-enters (seconds): one frame
/// at 48 kHz.
pub const LOOP_SECONDS: f64 = 1.0 / 48000.0;
/// The loop's history (frames): enough for [`LOOP_SECONDS`] at the
/// highest rate a chain runs at (384 kHz: 8 frames) and one more.
const RING: usize = 16;

/// The oscillator's shape at `phase` (cycles): the triangle (-1 at 0, 1 at
/// one half), rounded at its turns.
pub fn sweep_shape(phase: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    let tri = 1.0 - 4.0 * (p - 0.5).abs();
    (0.5 * PI * tri).sin()
}
/// The corner frequency (Hz) for a sweep position `m` (-1..1).
pub fn phaser_corner(centre: f64, depth: f64, m: f64, rate: f64) -> f64 {
    (centre * (0.5 * depth * m).exp2()).clamp(LOWEST_HZ, HIGHEST * rate)
}
/// The notch frequencies (Hz) of `stages` stages with their corner at
/// `corner` Hz, at `rate`.
pub fn phaser_notches(stages: u8, corner: f64, rate: f64) -> Vec<f64> {
    let k = (PI * corner / rate).tan();
    (0..stages / 2)
        .map(|j| {
            let t = k * (PI * (2.0 * f64::from(j) + 1.0) / (2.0 * f64::from(stages))).tan();
            t.atan() * rate / PI
        })
        .collect()
}
#[inline]
fn coefficient(hz: f64, rate: f64) -> f64 {
    let k = (PI * hz / rate).tan();
    (k - 1.0) / (k + 1.0)
}
/// A rational tanh: within 2 % of tanh up to 3, then held at 1.
#[inline]
fn soft(v: f64) -> f64 {
    let v = v.clamp(-3.0, 3.0);
    v * (27.0 + v * v) / (27.0 + 9.0 * v * v)
}

pub(crate) struct Phaser {
    rate: f64,
    stages: usize,
    hz: Smooth,
    depth: Smooth,
    centre: Smooth,
    feedback: Smooth,
    spread: Smooth,
    /// The oscillator's phase (cycles) at the next control point.
    phase: f64,
    /// Each channel's stage coefficient now and its step per frame.
    a: [f64; 2],
    step: [f64; 2],
    corner: [f64; 2],
    countdown: u32,
    /// Per channel and stage: the last input and output.
    x1: [[f64; MAX_STAGES]; 2],
    y1: [[f64; MAX_STAGES]; 2],
    /// Each channel's last chain output (the feedback's source).
    last: [f64; 2],
    /// [`LOOP_SECONDS`] in frames (at least 1), and above 1 the chain's
    /// recent outputs the feedback reads from (`ring_at` is the next to
    /// write; one back is `last`).
    loop_frames: f64,
    ring: [[f64; RING]; 2],
    ring_at: usize,
    /// Whether each channel's input has been exactly zero since the last
    /// control point.
    silent: [bool; 2],
}
impl Phaser {
    pub fn new(rate: f64, stages: u8, v: &[f64]) -> Self {
        let mut block = Self {
            rate,
            stages: usize::from(stages).clamp(2, MAX_STAGES),
            hz: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            depth: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            centre: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            feedback: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            spread: Smooth::new(v[4], rate, PARAMS[4].smoothing),
            phase: 0.0,
            a: [0.0; 2],
            step: [0.0; 2],
            corner: [0.0; 2],
            countdown: 0,
            x1: [[0.0; MAX_STAGES]; 2],
            y1: [[0.0; MAX_STAGES]; 2],
            last: [0.0; 2],
            loop_frames: (LOOP_SECONDS * rate).max(1.0),
            ring: [[0.0; RING]; 2],
            ring_at: 0,
            silent: [true; 2],
        };
        block.target();
        block.a = block.corner.map(|hz| coefficient(hz, rate));
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.hz.set(value),
            1 => self.depth.set(value),
            2 => self.centre.set(value),
            3 => self.feedback.set(value),
            4 => self.spread.set(value),
            _ => {}
        }
    }
    /// The left channel's corner now (Hz): the block's meter.
    pub fn corner_hz(&self) -> f64 {
        self.corner[0]
    }
    /// Frames for the loop to fall 120 dB from full scale at the
    /// slowest it rings: the sweep's lowest corner, where each stage
    /// delays the lows most, and the feedback's own decay over that loop.
    pub fn tail_frames(&self) -> u64 {
        let corner = phaser_corner(
            self.centre.target(),
            self.depth.target().max(self.depth.value),
            -1.0,
            self.rate,
        )
        .min(phaser_corner(
            self.centre.value,
            self.depth.value,
            -1.0,
            self.rate,
        ));
        let a = coefficient(corner, self.rate).abs().min(0.999_999);
        // One stage's own ring to -120 dB, and the loop's.
        let stage = (1e-6f64).ln() / a.ln();
        let feedback = self.feedback.target().abs().max(self.feedback.value.abs());
        let loop_frames = self.stages as f64 * (1.0 + a) / (1.0 - a);
        let rings = if feedback < 1e-3 {
            0.0
        } else {
            loop_frames * 6.0 / -feedback.log10()
        };
        (stage + rings) as u64 + 2 * u64::from(CONTROL_FRAMES)
    }
    /// Both channels' corners at the current phase.
    fn target(&mut self) -> [f64; 2] {
        let (centre, depth) = (self.centre.value, self.depth.value);
        let offset = 0.5 * self.spread.value;
        self.corner = [
            phaser_corner(centre, depth, sweep_shape(self.phase), self.rate),
            phaser_corner(centre, depth, sweep_shape(self.phase - offset), self.rate),
        ];
        self.corner
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.hz.advance(CONTROL_FRAMES);
            self.depth.advance(CONTROL_FRAMES);
            self.centre.advance(CONTROL_FRAMES);
            self.spread.advance(CONTROL_FRAMES);
            self.phase += self.hz.value * f64::from(CONTROL_FRAMES) / self.rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
            let corner = self.target();
            let n = f64::from(CONTROL_FRAMES);
            for ch in 0..2 {
                self.step[ch] = (coefficient(corner[ch], self.rate) - self.a[ch]) / n;
                // After a control period of exact silence in, a ring that
                // has fallen 120 dB ends in exact zeros (no denormal
                // crawl, and silence out).
                if self.silent[ch] {
                    let held = self.x1[ch]
                        .iter()
                        .chain(&self.y1[ch])
                        .fold(self.last[ch].abs(), |m, v| m.max(v.abs()));
                    // A longer loop still holds what it will return.
                    let held = if self.loop_frames == 1.0 {
                        held
                    } else {
                        self.ring[ch].iter().fold(held, |m, v| m.max(v.abs()))
                    };
                    if held < 1e-6 {
                        self.x1[ch] = [0.0; MAX_STAGES];
                        self.y1[ch] = [0.0; MAX_STAGES];
                        self.last[ch] = 0.0;
                        self.ring[ch] = [0.0; RING];
                    }
                }
                self.silent[ch] = true;
            }
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let feedback = self.feedback.next();
        let mut y = [0.0f32; 2];
        for (ch, out) in y.iter_mut().enumerate() {
            let a = self.a[ch] + self.step[ch];
            self.a[ch] = a;
            let dry = f64::from(x[ch]);
            self.silent[ch] &= dry == 0.0;
            let returned = if self.loop_frames == 1.0 {
                self.last[ch]
            } else {
                self.looped(ch)
            };
            let mut v = dry + feedback * soft(returned);
            let (x1, y1) = (&mut self.x1[ch], &mut self.y1[ch]);
            for s in 0..self.stages {
                let out = a * (v - y1[s]) + x1[s];
                x1[s] = v;
                y1[s] = out;
                v = out;
            }
            self.last[ch] = v;
            self.ring[ch][self.ring_at] = v;
            *out = (0.5 * (dry + v)) as f32;
        }
        self.ring_at = (self.ring_at + 1) % RING;
        y
    }
    /// The chain's output [`Self::loop_frames`] ago (linear between frames).
    #[inline]
    fn looped(&self, ch: usize) -> f64 {
        let whole = self.loop_frames.floor();
        let fraction = self.loop_frames - whole;
        let back = |k: usize| self.ring[ch][(self.ring_at + RING - k) % RING];
        let k = whole as usize;
        let a = back(k);
        if fraction == 0.0 {
            a
        } else {
            a + fraction * (back(k + 1) - a)
        }
    }
    /// Whether, fed exact silence, it plays exact zeros (its stages, its
    /// loop and its ring hold nothing).
    pub fn rests(&self) -> bool {
        let zero = |v: &[f64]| v.iter().all(|x| *x == 0.0);
        (0..2).all(|ch| zero(&self.x1[ch]) && zero(&self.y1[ch]) && zero(&self.ring[ch]))
            && zero(&self.last)
    }
    pub fn reset(&mut self) {
        self.x1 = [[0.0; MAX_STAGES]; 2];
        self.y1 = [[0.0; MAX_STAGES]; 2];
        self.last = [0.0; 2];
        self.ring = [[0.0; RING]; 2];
    }
}
