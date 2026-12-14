//! `soundboard`: a piano's body and the first reflections around it, on
//! the bus.
//!
//! Close, dry piano recordings (and any sampled or modelled string) lack
//! what a listener always hears from a real piano: the soundboard and case
//! ringing along with the strings, and the lid, floor and nearby walls
//! answering within the first few tens of milliseconds. Both fill the gaps
//! between a note's partials with energy, thicken the low mids and widen
//! the image; without them a piano sounds thin and "MIDI".
//!
//! **Body.** Sixteen two-pole resonators (constant-peak-gain bandpasses,
//! RBJ) at a soundboard's mode spacing: about a third of an octave apart
//! from 85 Hz to 3.4 kHz at `size` 0.5, scaled down for a bigger
//! instrument (`size` 1, a concert grand: x0.75) and up for a smaller one
//! (`size` 0, an upright: x1.35), as larger plates ring lower. Each mode
//! rings with T60 `decay` (seconds, shortened above 1 kHz as the board's
//! damping rises with frequency); `tone` (-1 dark .. 1 bright) tilts the
//! modes' levels by up to 9 dB across the band. Modes alternate between
//! the channels by `width`, as a board radiates differently to each side.
//! The body's sum is `body` (dB) under the input.
//!
//! **Early reflections.** Six taps a side from a 70 ms stereo delay line
//! at a room's first-reflection times scaled by `room` (0: the lid and the
//! floor, 1.5-9 ms; 1: walls a few metres off, up to 55 ms), each side's
//! taps reading both channels (crossed by `width`), their sum through a
//! one-pole low-pass at 6 kHz (absorption) at `early` (dB).
//!
//! The output is the input plus the body and the reflections, so the wet
//! signal holds the dry: `mix` cross-fades linearly (0 is the input bit
//! for bit). Coefficients follow at control rate; nothing allocates after
//! [`Soundboard::new`].
use super::util::Smooth;
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::PI;

pub const PARAMS: [Param; 8] = [
    Param::new("body", "dB", -48.0, 0.0, -14.0, 0.05),
    Param::new("size", "", 0.0, 1.0, 0.5, 0.2),
    Param::new("decay", "s", 0.03, 0.8, 0.18, 0.1),
    Param::new("tone", "", -1.0, 1.0, 0.0, 0.05),
    Param::new("early", "dB", -48.0, 0.0, -16.0, 0.05),
    Param::new("room", "", 0.0, 1.0, 0.3, 0.3),
    Param::new("width", "", 0.0, 1.0, 0.7, 0.05),
    Param::MIX,
];

/// Mode frequencies at `size` 0.5 (Hz): a third of an octave apart.
const MODES: [f64; 16] = [
    85.0, 108.0, 136.0, 171.0, 215.0, 271.0, 341.0, 430.0, 541.0, 682.0, 859.0, 1082.0, 1363.0,
    1717.0, 2163.0, 3400.0,
];
/// Reflection times at `room` 0 and 1 (seconds) and their levels.
const TAPS: [(f64, f64, f64); 6] = [
    (0.0015, 0.007, 0.9),
    (0.0029, 0.013, 0.75),
    (0.0043, 0.021, 0.62),
    (0.0057, 0.029, 0.5),
    (0.0072, 0.041, 0.4),
    (0.0090, 0.055, 0.3),
];
/// Delay line length (seconds), longer than the longest tap.
const LINE_SECONDS: f64 = 0.07;

#[derive(Clone, Copy, Debug, Default)]
struct Mode {
    b0: f64,
    a1: f64,
    a2: f64,
    /// Level and the share sent to each channel.
    gain: [f64; 2],
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

pub(crate) struct Soundboard {
    rate: f64,
    body: Smooth,
    size: Smooth,
    decay: Smooth,
    tone: Smooth,
    early: Smooth,
    room: Smooth,
    width: Smooth,
    modes: [Mode; 16],
    /// Interleaved stereo delay line and its write position.
    line: Box<[f32]>,
    write: usize,
    /// Tap offsets in frames (whole and fraction), per tap.
    taps: [(usize, f64); 6],
    absorb: [f64; 2],
    absorb_pole: f64,
    countdown: u32,
    early_db: super::util::DbGain,
}
impl Soundboard {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let frames = (LINE_SECONDS * rate).ceil() as usize + 4;
        let mut block = Self {
            rate,
            body: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            size: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            decay: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            tone: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            early: Smooth::new(v[4], rate, PARAMS[4].smoothing),
            room: Smooth::new(v[5], rate, PARAMS[5].smoothing),
            width: Smooth::new(v[6], rate, PARAMS[6].smoothing),
            modes: [Mode::default(); 16],
            line: vec![0.0; frames * 2].into_boxed_slice(),
            write: 0,
            taps: [(1, 0.0); 6],
            absorb: [0.0; 2],
            absorb_pole: (-2.0 * PI * 6000.0_f64.min(0.45 * rate) / rate).exp(),
            countdown: 0,
            early_db: super::util::DbGain::new(),
        };
        block.coefficients();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.body.set(value),
            1 => self.size.set(value),
            2 => self.decay.set(value),
            3 => self.tone.set(value),
            4 => self.early.set(value),
            5 => self.room.set(value),
            6 => self.width.set(value),
            _ => {}
        }
    }
    /// The body modes and reflection taps for the parameters now.
    fn coefficients(&mut self) {
        let scale = 1.35 * (0.75_f64 / 1.35).powf(self.size.value);
        let decay = self.decay.value;
        let tone = self.tone.value;
        let width = self.width.value;
        let body = 10f64.powf(self.body.value / 20.0);
        for (i, mode) in self.modes.iter_mut().enumerate() {
            let f = (MODES[i] * scale).min(0.42 * self.rate);
            // The board damps its upper modes harder.
            let t60 = decay / (1.0 + (f / 1000.0).powi(2));
            let q = (PI * f * t60 / 6.91).clamp(0.7, 200.0);
            let w = 2.0 * PI * f / self.rate;
            let alpha = w.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            // Constant 0 dB peak gain: b0 = alpha, b2 = -alpha.
            mode.b0 = alpha / a0;
            mode.a1 = -2.0 * w.cos() / a0;
            mode.a2 = (1.0 - alpha) / a0;
            // Tilt: +-9 dB from the lowest to the highest mode.
            let position = i as f64 / 15.0 - 0.5;
            let level = body * 10f64.powf(tone * position * 18.0 / 20.0);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let left = 0.5 + 0.5 * side * width;
            mode.gain = [level * left, level * (1.0 - left)];
        }
        let room = self.room.value;
        for (k, tap) in self.taps.iter_mut().enumerate() {
            let (near, far, _) = TAPS[k];
            let seconds = near + (far - near) * room;
            let frames = (seconds * self.rate).max(1.0);
            *tap = (frames.floor() as usize, frames.fract());
        }
    }
    #[inline]
    fn read(&self, back: usize, fraction: f64, channel: usize) -> f64 {
        let frames = self.line.len() / 2;
        let at =
            |n: usize| f64::from(self.line[((self.write + frames - n) % frames) * 2 + channel]);
        let a = at(back);
        let b = at(back + 1);
        a + (b - a) * fraction
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            let moving = self.size.moving()
                || self.decay.moving()
                || self.tone.moving()
                || self.room.moving()
                || self.width.moving()
                || self.body.moving();
            for p in [
                &mut self.body,
                &mut self.size,
                &mut self.decay,
                &mut self.tone,
                &mut self.room,
                &mut self.width,
            ] {
                p.advance(CONTROL_FRAMES);
            }
            if moving {
                self.coefficients();
            }
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let early = self.early_db.get(self.early.next());
        let input = [f64::from(x[0]), f64::from(x[1])];
        // The board hears both channels.
        let drive = 0.5 * (input[0] + input[1]);
        let mut body = [0.0f64; 2];
        for m in &mut self.modes {
            let y = m.b0 * (drive - m.x2) - m.a1 * m.y1 - m.a2 * m.y2;
            m.x2 = m.x1;
            m.x1 = drive;
            m.y2 = m.y1;
            m.y1 = if y.abs() < 1e-25 { 0.0 } else { y };
            body[0] += y * m.gain[0];
            body[1] += y * m.gain[1];
        }
        // Reflections: each side's taps read both channels.
        let width = self.width.value;
        let mut reflected = [0.0f64; 2];
        for (k, &(back, fraction)) in self.taps.iter().enumerate() {
            let level = TAPS[k].2;
            let own = if k % 2 == 0 {
                1.0
            } else {
                0.5 + 0.5 * (1.0 - width)
            };
            let cross = 1.0 - own;
            for (c, out) in reflected.iter_mut().enumerate() {
                let near = self.read(back, fraction, c);
                let far = self.read(back, fraction, 1 - c);
                *out += level * (own * near + cross * far);
            }
        }
        let frames = self.line.len() / 2;
        self.line[self.write * 2] = x[0];
        self.line[self.write * 2 + 1] = x[1];
        self.write = (self.write + 1) % frames;
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let a = &mut self.absorb[c];
            *a = reflected[c] + self.absorb_pole * (*a - reflected[c]);
            if a.abs() < 1e-25 {
                *a = 0.0;
            }
            y[c] = (input[c] + body[c] + early * 0.35 * *a) as f32;
        }
        y
    }
    /// The body's ring and the longest reflection.
    pub fn tail_frames(&self) -> u64 {
        (self.rate * (2.0 * PARAMS[2].max + LINE_SECONDS)) as u64
    }
    pub fn reset(&mut self) {
        for m in &mut self.modes {
            m.x1 = 0.0;
            m.x2 = 0.0;
            m.y1 = 0.0;
            m.y2 = 0.0;
        }
        self.line.fill(0.0);
        self.absorb = [0.0; 2];
        self.countdown = 0;
    }
}
