//! `scanner`: a tonewheel organ's chorus-vibrato scanner, as the B3 builds
//! it. The organ's signal enters a delay line (on the B3 a ladder of 16 LC
//! sections, about 1 ms in all); a capacitive rotor driven by the organ's
//! motor at about 7 Hz picks the signal off the line's taps in turn,
//! forward along the line and back, so the delay it reads rises and falls
//! as a triangle whose corners are rounded (the rotor's plate spans
//! neighbouring stator plates, so it fades from one tap to the next rather
//! than jumping).
//!
//! - **The sweep**: the delay read is `MIN + depth (1 + s(θ))`, `s` the
//!   triangle's first two harmonics, `(sin θ − sin 3θ / 9) · 9 / 10` (peak
//!   ±1; its pitch, the delay's slope, is a rounded square: the scanner's
//!   two steady pitches, flat then sharp, and the turn between them).
//!   `depth` is half the swing in milliseconds: V1, V2 and V3 sweep more
//!   of the line (setBfree's depths are 1 : 2.5 : 5; V3 about 0.65 ms).
//!   The peak pitch deviation is `2π · rate · depth · 0.85` (the rounded
//!   triangle's steepest slope, a quarter of the way up, is 0.849 of a
//!   sine's of the same swing): 2.4 %, 41 cents, at 7 Hz and 0.65 ms; the
//!   built-in Organ's sine scanner at its Wide setting swings 2.8 %.
//! - **Vibrato or chorus is the mix**: `mix` 1 is the scanner alone (V);
//!   0.5 is the B3's chorus (C), the scanned signal mixed equally with the
//!   line's input, so the sum is a comb whose notches move with the sweep
//!   (first notch near 770 Hz at V3's mean delay). The dry path is not
//!   delayed (the block reports no latency), as the B3's chorus takes its
//!   dry signal from the line's input.
//! - **Moving `depth` never bends the pitch**: the depth moves at most
//!   [`DEPTH_SLEW`] seconds of delay a second, so a change of depth shifts
//!   the pitch by at most 0.05 % (under a cent) while it moves.
//! - The delay is computed every [`CONTROL_FRAMES`] frames and interpolated
//!   linearly between (a 7 Hz sweep is within 1e-4 ms of its curve over 16
//!   frames); the phase advances by the smoothed rate, so a moving rate
//!   glides. Both channels read the same sweep (the scanner is one rotor).
//!
//! Not modelled: the LC line's own top-end loss and its slight ring at the
//! line's cut-off (the B3's line is low-passed near its cut-off, a few
//! kHz; the measured figure was not available, so nothing is guessed).
use super::util::{DelayLine, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::TAU;

pub(crate) const PARAMS: [Param; 3] = [
    Param::new("rate", "Hz", 1.0, 12.0, 7.0, 0.12),
    Param::new("depth", "ms", 0.0, 1.5, 0.65, 0.0),
    Param::MIX,
];
/// The shortest delay read (seconds): the line's first tap.
pub const MIN_SECONDS: f64 = 0.00005;
/// The fastest the depth moves (seconds of delay per second).
pub const DEPTH_SLEW: f64 = 0.0005;

/// The rounded triangle at angle `theta`: peak ±1.
pub fn sweep(theta: f64) -> f64 {
    (theta.sin() - (3.0 * theta).sin() / 9.0) * 0.9
}

pub(crate) struct Scanner {
    rate: f64,
    hz: Smooth,
    /// Depth target and the depth now (seconds).
    target: f64,
    depth: f64,
    /// Cycles, 0..1, at the next control point.
    phase: f64,
    lines: [DelayLine; 2],
    /// The delay read now (frames) and its step per frame.
    delay: f64,
    step: f64,
    countdown: u32,
}
impl Scanner {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let most = MIN_SECONDS + 2.0 * PARAMS[1].max * 1e-3;
        let frames = (most * rate).ceil() as usize + 4;
        let depth = v[1] * 1e-3;
        let mut block = Self {
            rate,
            hz: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            target: depth,
            depth,
            phase: 0.0,
            lines: [DelayLine::new(frames), DelayLine::new(frames)],
            delay: 0.0,
            step: 0.0,
            countdown: 0,
        };
        block.delay = block.delay_now();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.hz.set(value),
            1 => self.target = value * 1e-3,
            _ => {}
        }
    }
    /// The rotor's phase now (cycles, 0..1): the block's meter.
    pub fn phase(&self) -> f64 {
        self.phase
    }
    fn delay_now(&self) -> f64 {
        (MIN_SECONDS + self.depth * (1.0 + sweep(self.phase * TAU))) * self.rate
    }
    pub fn tail_frames(&self) -> u64 {
        self.lines[0].capacity() as u64
    }
    /// Whether, fed exact silence, it plays exact zeros (its lines hold
    /// nothing).
    pub fn rests(&self) -> bool {
        self.lines.iter().all(DelayLine::is_clear)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the rotor
    /// turns and the delay glides as `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        self.advance();
    }
    /// The control clock and the delay's glide (each frame of `process`).
    #[inline]
    fn advance(&mut self) {
        if self.countdown == 0 {
            let n = f64::from(CONTROL_FRAMES);
            self.hz.advance(CONTROL_FRAMES);
            let most = DEPTH_SLEW * n / self.rate;
            self.depth += (self.target - self.depth).clamp(-most, most);
            self.phase += self.hz.value * n / self.rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
            let next = self.delay_now();
            self.step = (next - self.delay) / n;
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.delay += self.step;
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        self.advance();
        let mut y = [0.0; 2];
        for (c, line) in self.lines.iter_mut().enumerate() {
            line.push(x[c]);
            // `read` counts from the last push: 1 frame back is the newest
            // sample but one, so the newest is reached at delay 0 by `tap`.
            y[c] = if self.delay < 1.0 {
                let a = line.tap(0);
                let b = line.tap(1);
                a + (b - a) * self.delay as f32
            } else {
                line.read(self.delay)
            };
        }
        y
    }
    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.depth = self.target;
        self.delay = self.delay_now();
        self.step = 0.0;
        self.countdown = 0;
    }
}
