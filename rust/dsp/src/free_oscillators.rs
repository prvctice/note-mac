//! A key on Parlor Poly opens a gate on an oscillator bank that
//! keeps turning even when no physical voice has been allocated to it.
use crate::instrument::{InstrumentProfile, ProfileParts};
use crate::{Drift, VoiceParams, DRIFT_FRAMES};
use std::f64::consts::{LN_2, SQRT_2, TAU};

// Relative thermal rates and offsets of the four oscillators. This is a
// smooth component-tolerance model, not a recording of a particular unit.
const RATES: [f64; 4] = [0.61, 0.93, 0.72, 1.17];
const OFFSETS: [f64; 4] = [0.13, 0.49, 0.81, 0.31];
const OCTAVE: f64 = 1200.0 / LN_2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    // Radians at the scheduled gate and per 64-sample control interval.
    angle: f64,
    increment: f64,
    key_offset: f64,
    excursion: f64,
}

impl Clock {
    fn offset(self, lane: usize) -> f64 {
        self.key_offset + TAU * OFFSETS[lane]
    }

    fn angle(self, lane: usize) -> f64 {
        self.angle * RATES[lane] + self.offset(lane)
    }

    fn cents(self, lane: usize) -> f32 {
        // Instantaneous rate equals the derivative of the phase below.
        (OCTAVE * (self.excursion * self.angle(lane).sin()).ln_1p()) as f32
    }

    fn phase(self, lane: usize, rate: f64, seconds: f64, hz: f64, initial: f64) -> f64 {
        // Integral of f * (1 + depth * sin(omega*t + offset)). Direct seek
        // in constant time, even hours into a session or a silent gap.
        let shift = self.excursion * (self.offset(lane).cos() - self.angle(lane).cos())
            / (TAU * rate * RATES[lane]);
        (initial + hz * (seconds + shift)).rem_euclid(1.0)
    }
}

impl InstrumentProfile {
    /// For Parlor Poly. Preserve the authored
    /// oscillator ratios and offsets, replacing note-seeded pitch wander.
    pub fn running_poly(parts: ProfileParts, sr: f64, p: &VoiceParams) -> Self {
        let mut profile = Self::from_parts(parts);
        if profile.mode_mask != 0b1111 || profile.synth.is_none() {
            return profile;
        }
        let (cents, rate) = profile.drift.unwrap_or((0.0, 0.25));
        let clock = Clock {
            angle: TAU * rate * p.start_time,
            increment: TAU * rate * f64::from(DRIFT_FRAMES) / sr,
            key_offset: TAU * (0.317 * p.midi).fract(),
            excursion: SQRT_2 * cents / OCTAVE,
        };
        let root = 440.0 * ((p.midi - 69.0) / 12.0).exp2();
        for (lane, mode) in profile.modes[..4].iter_mut().enumerate() {
            let hz = root * mode.ratio * (mode.detune / 1200.0).exp2();
            let phase = clock.phase(lane, rate, p.start_time, hz, mode.phase);
            if !phase.is_finite() {
                return Self::from_parts(parts);
            }
            mode.phase = phase;
        }
        profile.oscillator_clock = Some(clock);
        profile
    }
}

impl Drift {
    pub(crate) fn running(clock: Clock) -> Self {
        let mut drift = Self {
            seed: 0,
            a: 0.0,
            scale: 0.0,
            state: [[0.0; 2]; crate::instrument::MAX_SOURCES],
            cents: [0.0; crate::instrument::MAX_SOURCES],
            step: [0.0; crate::instrument::MAX_SOURCES],
            countdown: 0,
            clock: Some(clock),
        };
        for i in 0..4 {
            drift.cents[i] = clock.cents(i);
        }
        drift
    }

    // Same control interval and per-sample glide as the original random
    // walk. Only the four active destinations need new control targets.
    pub(crate) fn advance_clock(&mut self, mut clock: Clock) {
        clock.angle += clock.increment;
        for i in 0..4 {
            self.step[i] = (clock.cents(i) - self.cents[i]) / DRIFT_FRAMES as f32;
        }
        self.clock = Some(clock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parlor_clock_crosses_silence_as_if_the_gate_were_open() {
        for sr in [44_100., 48_000., 96_000.] {
            for lane in 0..4 {
                let hz = [220.1, 220.46, 439.73, 440.86][lane];
                let t = 30_012.137;
                let rate = 0.325;
                let clock = Clock {
                    angle: TAU * rate * t,
                    increment: TAU * rate * f64::from(DRIFT_FRAMES) / sr,
                    key_offset: 1.73,
                    excursion: SQRT_2 * 0.85 / OCTAVE,
                };
                let mut held = Drift::running(clock);
                let mut phase = clock.phase(lane, rate, t, hz, 0.38);
                // Ends within a control interval. A new voice must start at
                // the same phase and instantaneous tuning as the carried one.
                let frames = 37_871;
                for _ in 0..frames {
                    held.advance();
                    phase += hz * (f64::from(held.cents[lane]) / 1200.).exp2() / sr;
                }
                let next_t = t + f64::from(frames) / sr;
                let seek = Clock { angle: TAU * rate * next_t, ..clock };
                let error = phase - seek.phase(lane, rate, next_t, hz, 0.38);
                assert!((error - error.round()).abs() < 0.0001, "{lane}: {error}");
                assert!((held.cents[lane] - seek.cents(lane)).abs() < 0.00002);
            }
        }
    }
}
