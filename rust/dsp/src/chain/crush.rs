//! `crush`: an old sampler's grit, the 12-bit, 26 kHz crunch of the
//! machines 1980s and 1990s beat records were made on, and lower.
//!
//! - **Rate** (`rate`, Hz): a sample-and-hold clock. Each tick takes the
//!   input as it is and holds it until the next, with no reconstruction
//!   filter, as those machines' converters did: the music's images fold
//!   around the clock (a 1 kHz tone held at 8 kHz has partners at 7 and 9
//!   kHz, `sin(pi f L / fs) / (L sin(pi f / fs))` down, `L` the frames a
//!   sample is held) and anything above half the clock folds back down.
//!   At or above the host's rate every frame is taken.
//! - **Bits** (`bits`, 1-24): each held sample is rounded to a grid of
//!   `2^bits` steps across -1..1 (no dither, as the machines had none): a
//!   loud tone sits about `6.02 bits + 1.76` dB over the grain, and quiet
//!   tails fall into it. The step glides with the parameter.
//! - **Jitter** (`jitter`, 0-1): the clock's period varies at random by up
//!   to half `jitter` either way, smearing the images into noise (a tired
//!   crystal).
//! - **Filter** (`filter`: `none`, the default, or `sampler`): the input
//!   low-pass a 12-bit sampler put before its converter, 24 dB/octave at
//!   0.45 of the clock: the images stay, the folding back mostly goes.
//!
//! Silence stays exact silence (zero rounds to zero); `mix` 0 is the dry
//! sound. Every parameter glides; the clock's phase carries across a rate
//! change, so a moving rate never restarts it.
use super::util::{Rng, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};

pub(crate) const PARAMS: [Param; 4] = [
    Param::new("rate", "Hz", 1000.0, 48000.0, 26040.0, 0.05),
    Param::new("bits", "bits", 1.0, 24.0, 12.0, 0.05),
    Param::new("jitter", "", 0.0, 1.0, 0.0, 0.05),
    Param::MIX,
];
/// The `filter` choices.
pub const FILTERS: [&str; 2] = ["none", "sampler"];
/// The input filter's corner against the clock.
pub const FILTER_RATIO: f64 = 0.45;

/// The grid step for `bits`.
#[inline]
pub fn crush_step(bits: f64) -> f64 {
    (1.0 - bits).exp2()
}
/// The held images' level: a hold of `hold` frames at `rate` passes `hz`
/// at this gain.
pub fn hold_gain(hz: f64, hold: f64, rate: f64) -> f64 {
    let w = std::f64::consts::PI * hz / rate;
    ((w * hold).sin() / (hold * w.sin())).abs()
}

pub(crate) struct Crush {
    rate: f64,
    filtered: bool,
    clock: Smooth,
    bits: Smooth,
    jitter: Smooth,
    rng: Rng,
    /// The clock's phase (ticks) and the current period's stretch.
    phase: f64,
    stretch: f64,
    held: [f64; 2],
    filters: [[Biquad; 2]; 2],
    countdown: u32,
}
fn lowpass(rate: f64, clock: f64, q: f64) -> Coefficients {
    Coefficients::rbj(
        Kind::Lowpass,
        rate,
        (FILTER_RATIO * clock).min(0.45 * rate),
        q,
        0.0,
    )
    .unwrap()
}
impl Crush {
    pub fn new(rate: f64, filtered: bool, seed: u64, v: &[f64]) -> Self {
        Self {
            rate,
            filtered,
            clock: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            bits: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            jitter: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            rng: Rng::new(seed),
            // The first frame takes a sample.
            phase: 1.0,
            stretch: 1.0,
            held: [0.0; 2],
            filters: [[
                Biquad::new(lowpass(rate, v[0], 0.5412)),
                Biquad::new(lowpass(rate, v[0], 1.3066)),
            ]; 2],
            countdown: 0,
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.clock.set(value),
            1 => self.bits.set(value),
            2 => self.jitter.set(value),
            _ => {}
        }
    }
    pub fn tail_frames(&self) -> u64 {
        // The longest hold and the input filter's ring.
        (self.rate / 1000.0) as u64 + 512
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            if self.clock.moving() {
                self.clock.advance(CONTROL_FRAMES);
                if self.filtered {
                    let clock = self.clock.value;
                    for side in self.filters.iter_mut() {
                        side[0].retune(lowpass(self.rate, clock, 0.5412));
                        side[1].retune(lowpass(self.rate, clock, 1.3066));
                    }
                }
            }
            self.bits.advance(CONTROL_FRAMES);
            self.jitter.advance(CONTROL_FRAMES);
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let mut input = [f64::from(x[0]), f64::from(x[1])];
        if self.filtered {
            for (ch, v) in input.iter_mut().enumerate() {
                let first = self.filters[ch][0].process(*v as f32);
                *v = f64::from(self.filters[ch][1].process(first));
            }
        }
        self.phase += self.clock.value / self.rate / self.stretch;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            let jitter = self.jitter.value;
            self.stretch = if jitter > 0.0 {
                1.0 + 0.5 * jitter * self.rng.bipolar()
            } else {
                1.0
            };
            let step = crush_step(self.bits.value);
            for ch in 0..2 {
                self.held[ch] = ((input[ch] / step).round() * step).clamp(-1.0, 1.0);
            }
        }
        [self.held[0] as f32, self.held[1] as f32]
    }
    pub fn reset(&mut self) {
        self.held = [0.0; 2];
        self.phase = 1.0;
        for f in self.filters.iter_mut().flatten() {
            f.reset();
        }
    }
}
