//! `rotary`: a rotating loudspeaker cabinet, the two-rotor kind an organ
//! plays through (a treble horn over a bass drum, split at 800 Hz). It is
//! mono in (the cabinet has one amplifier) and stereo out (two virtual
//! microphones).
//!
//! **Two rotors, each with its own inertia.** The horn and the drum turn at
//! their own speeds, and each follows a speed change with its own first-order
//! inertia: `rate += (target - rate) / (tau * fs)` with a rise time constant
//! when speeding up and a fall one when slowing down. The light horn gets to
//! speed in under a second; the heavy drum takes several, so on the way up
//! and down the two are out of step, which is the sound of a cabinet
//! changing speed. `speed` is a switch with hysteresis: above 0.55 the
//! rotors head for their fast (tremolo) rates, below 0.45 for their slow
//! (chorale) rates; between the two the last choice holds, so a pad resting
//! near the middle never flutters between speeds.
//!
//! **What the microphones hear** (horn mouth radius 0.15 m, drum scoop
//! 0.10 m, speed of sound 343 m/s; `doppler` scales both radii):
//!
//! - Doppler: each rotor's signal runs through its own delay line, read for
//!   each microphone at `2 + R (1 - cos(theta - phi))` frames, where
//!   `R = r * doppler * fs / c` and `phi` is the microphone's angle. The read
//!   point moves as the rotor turns, so the pitch rises as the horn mouth
//!   comes toward a microphone and falls as it goes away, by up to
//!   `r * omega / c` (1.8 %, about 32 cents, for the horn at 6.75 Hz).
//! - Amplitude: the horn beams. Its gain toward a microphone is
//!   `b + (1 - b) * ((1 + cos) / 2)^2` with `b` 0.25 (-12 dB at the back),
//!   and what it sends away from the microphone is also duller (a one-pole
//!   low-pass at 2 kHz takes over as the mouth turns away). The drum's
//!   scoop is broader: `0.5 + 0.5 * (1 + cos) / 2` (6 dB peak to trough).
//! - The cabinet: the horn's back lobe reaches the microphone off the
//!   cabinet's walls, later (1.1 ms) and duller (3 kHz), with the opposite
//!   Doppler shift; `reflection` sets its level. The two shifted copies are
//!   the thick, chorused sound of a real cabinet rather than a vibrato.
//! - The horn's driver: a 12 dB/octave low-pass at 5.5 kHz.
//!
//! The crossover is a Linkwitz-Riley 4th-order pair (two Butterworth
//! sections each), so the bands sum flat. Each rotor's level is divided by
//! its RMS gain over a turn, so the cabinet's loudness does not depend on
//! `reflection` or on the speed. `width` spreads the two microphones from
//! the same angle (0, mono) to opposite sides of the horn (1); the drum's
//! microphones spread half as far. `horn_db` balances the horn against the
//! drum.
//!
//! Rates, time constants and the radii are in Hz, seconds and metres, so
//! the cabinet is the same at every sample rate. The rotors' starting
//! angles are seeded from the chain.
use super::util::{db_to_gain, DelayLine, OnePole, Rng, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};

pub const PARAMS: [Param; 14] = [
    Param::new("speed", "", 0.0, 1.0, 0.0, 0.02),
    Param::new("horn_slow", "Hz", 0.0, 3.0, 0.8, 0.05),
    Param::new("horn_fast", "Hz", 2.0, 10.0, 6.75, 0.05),
    Param::new("drum_slow", "Hz", 0.0, 3.0, 0.67, 0.05),
    Param::new("drum_fast", "Hz", 2.0, 10.0, 5.7, 0.05),
    Param::new("horn_rise", "s", 0.05, 5.0, 0.3, 0.05),
    Param::new("horn_fall", "s", 0.05, 5.0, 0.6, 0.05),
    Param::new("drum_rise", "s", 0.1, 10.0, 1.7, 0.05),
    Param::new("drum_fall", "s", 0.1, 10.0, 2.2, 0.05),
    Param::new("doppler", "", 0.0, 2.0, 1.0, 0.05),
    Param::new("width", "", 0.0, 1.0, 0.75, 0.05),
    Param::new("horn_db", "dB", -12.0, 12.0, 0.0, 0.03),
    Param::new("reflection", "", 0.0, 1.0, 0.4, 0.05),
    Param::MIX,
];
/// Above this `speed` the rotors head for fast; below `SLOW_BELOW` for slow.
pub const FAST_ABOVE: f64 = 0.55;
pub const SLOW_BELOW: f64 = 0.45;
/// The crossover frequency (Hz).
pub const CROSSOVER_HZ: f64 = 800.0;
/// Horn mouth and drum scoop radii (m), and the speed of sound (m/s).
pub const HORN_RADIUS: f64 = 0.15;
pub const DRUM_RADIUS: f64 = 0.10;
pub const SPEED_OF_SOUND: f64 = 343.0;
/// The horn's level at its back, and the drum's.
pub const HORN_BACK: f64 = 0.25;
pub const DRUM_BACK: f64 = 0.5;
/// The horn driver's low-pass, the back lobe's dullness, the reflection's.
const HORN_TOP_HZ: f64 = 5500.0;
const AWAY_HZ: f64 = 2000.0;
const REFLECTION_HZ: f64 = 3000.0;
/// The reflection's extra path (seconds).
const REFLECTION_SECONDS: f64 = 0.0011;
/// The deepest Doppler excursion a read may reach (seconds): twice the
/// largest radius at `doppler` 2.
const MAX_SWING_SECONDS: f64 = 2.0 * 2.0 * HORN_RADIUS / SPEED_OF_SOUND;

/// One rotor's angle (cycles) and rate (Hz).
#[derive(Clone, Copy, Debug)]
struct Rotor {
    phase: f64,
    rate: f64,
    rise: f64,
    fall: f64,
}
impl Rotor {
    #[inline]
    fn advance(&mut self, target: f64, fs: f64) -> (f64, f64) {
        self.step(target, fs);
        (TAU * self.phase).sin_cos()
    }
    /// [`Self::advance`]'s glide and turn without the angle.
    #[inline]
    fn step(&mut self, target: f64, fs: f64) {
        let k = if target > self.rate {
            self.rise
        } else {
            self.fall
        };
        self.rate += (target - self.rate) * k;
        self.phase += self.rate / fs;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
    }
}
/// One-pole coefficient for a time constant.
fn coefficient(seconds: f64, fs: f64) -> f64 {
    1.0 - (-1.0 / (seconds * fs)).exp()
}
#[inline]
fn horn_beam(cosine: f64) -> f64 {
    let half = 0.5 * (1.0 + cosine);
    half * half
}
#[inline]
fn horn_gain(cosine: f64) -> f64 {
    HORN_BACK + (1.0 - HORN_BACK) * horn_beam(cosine)
}
#[inline]
fn drum_gain(cosine: f64) -> f64 {
    DRUM_BACK + (1.0 - DRUM_BACK) * 0.5 * (1.0 + cosine)
}
/// The RMS of the horn's gain toward one microphone over a turn (direct
/// and reflection, which add as uncorrelated paths), and the drum's.
fn horn_rms(reflection: f64) -> f64 {
    let n = 256;
    let mut sum = 0.0;
    for i in 0..n {
        let c = (TAU * i as f64 / n as f64).cos();
        let direct = horn_gain(c);
        let back = reflection * horn_gain(-c);
        sum += direct * direct + back * back;
    }
    (sum / n as f64).sqrt()
}
fn drum_rms() -> f64 {
    let n = 256;
    let sum: f64 = (0..n)
        .map(|i| drum_gain((TAU * i as f64 / n as f64).cos()).powi(2))
        .sum();
    (sum / n as f64).sqrt()
}
fn butterworth(kind: Kind, fs: f64, hz: f64) -> Biquad {
    Biquad::new(Coefficients::rbj(kind, fs, hz, FRAC_1_SQRT_2, 0.0).unwrap())
}

pub(crate) struct Rotary {
    fs: f64,
    speed: Smooth,
    rates: [Smooth; 4],
    times: [f64; 4],
    doppler: Smooth,
    width: Smooth,
    horn_gain: Smooth,
    reflection: Smooth,
    fast: bool,
    horn: Rotor,
    drum: Rotor,
    horn_norm: f64,
    drum_norm: f64,
    /// sin/cos of each microphone's angle (left, right), horn then drum.
    mics: [[f64; 2]; 4],
    countdown: u32,
    low: [Biquad; 2],
    high: [Biquad; 2],
    top: Biquad,
    horn_line: DelayLine,
    drum_line: DelayLine,
    away: [OnePole; 2],
    walls: [OnePole; 2],
}
impl Rotary {
    pub fn new(fs: f64, seed: u64, v: &[f64]) -> Self {
        let frames = ((MAX_SWING_SECONDS + REFLECTION_SECONDS) * fs) as usize + 8;
        let mut rng = Rng::new(seed);
        let smooth = |i: usize| Smooth::new(v[i], fs, PARAMS[i].smoothing);
        let fast = v[0] > FAST_ABOVE;
        let mut block = Self {
            fs,
            speed: smooth(0),
            rates: [smooth(1), smooth(2), smooth(3), smooth(4)],
            times: [v[5], v[6], v[7], v[8]],
            doppler: smooth(9),
            width: smooth(10),
            horn_gain: Smooth::new(db_to_gain(v[11]), fs, PARAMS[11].smoothing),
            reflection: smooth(12),
            fast,
            horn: Rotor {
                phase: rng.unit(),
                rate: if fast { v[2] } else { v[1] },
                rise: 0.0,
                fall: 0.0,
            },
            drum: Rotor {
                phase: rng.unit(),
                rate: if fast { v[4] } else { v[3] },
                rise: 0.0,
                fall: 0.0,
            },
            horn_norm: 1.0 / horn_rms(v[12]),
            drum_norm: 1.0 / drum_rms(),
            mics: [[0.0, 1.0]; 4],
            countdown: 0,
            low: [
                butterworth(Kind::Lowpass, fs, CROSSOVER_HZ),
                butterworth(Kind::Lowpass, fs, CROSSOVER_HZ),
            ],
            high: [
                butterworth(Kind::Highpass, fs, CROSSOVER_HZ),
                butterworth(Kind::Highpass, fs, CROSSOVER_HZ),
            ],
            top: butterworth(Kind::Lowpass, fs, HORN_TOP_HZ.min(0.45 * fs)),
            horn_line: DelayLine::new(frames),
            drum_line: DelayLine::new(frames),
            away: [OnePole::new(AWAY_HZ, fs); 2],
            walls: [OnePole::new(REFLECTION_HZ, fs); 2],
        };
        block.times();
        block.control();
        block
    }
    fn times(&mut self) {
        let fs = self.fs;
        self.horn.rise = coefficient(self.times[0], fs);
        self.horn.fall = coefficient(self.times[1], fs);
        self.drum.rise = coefficient(self.times[2], fs);
        self.drum.fall = coefficient(self.times[3], fs);
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.speed.set(value),
            1..=4 => self.rates[local - 1].set(value),
            5..=8 => {
                self.times[local - 5] = value;
                self.times();
            }
            9 => self.doppler.set(value),
            10 => self.width.set(value),
            11 => self.horn_gain.set(db_to_gain(value)),
            12 => self.reflection.set(value),
            _ => {}
        }
    }
    /// The rotors' rates now (drum, horn; Hz): the block's meter.
    pub fn rates(&self) -> [f64; 2] {
        [self.drum.rate, self.horn.rate]
    }
    /// Whether the rotors are heading for their fast rates.
    pub fn fast(&self) -> bool {
        self.fast
    }
    /// Control rate: the speed switch, the microphones and the levels.
    fn control(&mut self) {
        self.speed.advance(CONTROL_FRAMES);
        for r in &mut self.rates {
            r.advance(CONTROL_FRAMES);
        }
        self.doppler.advance(CONTROL_FRAMES);
        self.width.advance(CONTROL_FRAMES);
        self.horn_gain.advance(CONTROL_FRAMES);
        let moved = self.reflection.moving();
        self.reflection.advance(CONTROL_FRAMES);
        if moved {
            self.horn_norm = 1.0 / horn_rms(self.reflection.value);
        }
        let speed = self.speed.value;
        if speed > FAST_ABOVE {
            self.fast = true;
        } else if speed < SLOW_BELOW {
            self.fast = false;
        }
        let spread = self.width.value * FRAC_PI_2;
        for (i, angle) in [-spread, spread, -0.5 * spread, 0.5 * spread]
            .into_iter()
            .enumerate()
        {
            let (s, c) = angle.sin_cos();
            self.mics[i] = [s, c];
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let fs = self.fs;
        let (horn_target, drum_target) = if self.fast {
            (self.rates[1].value, self.rates[3].value)
        } else {
            (self.rates[0].value, self.rates[2].value)
        };
        let (hs, hc) = self.horn.advance(horn_target, fs);
        let (ds, dc) = self.drum.advance(drum_target, fs);

        let mono = 0.5 * (x[0] + x[1]);
        let low = self.low[0].process(mono);
        let low = self.low[1].process(low);
        let high = self.high[0].process(mono);
        let high = self.high[1].process(high);
        let high = self.top.process(high);
        self.horn_line.push(high);
        self.drum_line.push(low);

        let swing = self.doppler.value * fs / SPEED_OF_SOUND;
        let horn_swing = HORN_RADIUS * swing;
        let drum_swing = DRUM_RADIUS * swing;
        let wall = REFLECTION_SECONDS * fs;
        let reflection = self.reflection.value;
        let horn_level = self.horn_norm * self.horn_gain.value;
        let mut out = [0.0f32; 2];
        for (m, y) in out.iter_mut().enumerate() {
            // cos(theta - phi) from the rotor's and the microphone's sin/cos.
            let [ms, mc] = self.mics[m];
            let c = hc * mc + hs * ms;
            let direct = self.horn_line.read(2.0 + horn_swing * (1.0 - c)) as f64;
            let beam = horn_beam(c);
            let dull = self.away[m].lowpass(direct);
            let horn = horn_gain(c) * (beam * direct + (1.0 - beam) * dull);
            let back = self.horn_line.read(2.0 + wall + horn_swing * (1.0 + c)) as f64;
            let back = reflection * horn_gain(-c) * self.walls[m].lowpass(back);
            let [ms, mc] = self.mics[2 + m];
            let c = dc * mc + ds * ms;
            let drum = drum_gain(c) * self.drum_line.read(2.0 + drum_swing * (1.0 - c)) as f64;
            *y = (horn_level * (horn + back) + self.drum_norm * drum) as f32;
        }
        out
    }
    pub fn tail_frames(&self) -> u64 {
        (0.02 * self.fs) as u64 + 512
    }
    /// Whether, fed exact silence, it plays exact zeros from here on: its
    /// crossover, horn and drum lines and microphone filters hold nothing.
    pub fn rests(&self) -> bool {
        self.low.iter().chain(&self.high).all(Biquad::faint)
            && self.top.faint()
            && self.away.iter().chain(&self.walls).all(|p| p.faint())
            && self.horn_line.is_clear()
            && self.drum_line.is_clear()
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock and both rotors (their speed glides and their turn) move as
    /// `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let (horn_target, drum_target) = if self.fast {
            (self.rates[1].value, self.rates[3].value)
        } else {
            (self.rates[0].value, self.rates[2].value)
        };
        self.horn.step(horn_target, self.fs);
        self.drum.step(drum_target, self.fs);
        for f in self.low.iter_mut().chain(self.high.iter_mut()) {
            f.idle();
        }
        self.top.idle();
        for p in self.away.iter_mut().chain(self.walls.iter_mut()) {
            p.idle();
        }
    }
    pub fn reset(&mut self) {
        for f in self.low.iter_mut().chain(self.high.iter_mut()) {
            f.reset();
        }
        self.top.reset();
        self.horn_line.clear();
        self.drum_line.clear();
        self.away = [OnePole::new(AWAY_HZ, self.fs); 2];
        self.walls = [OnePole::new(REFLECTION_HZ, self.fs); 2];
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;

    /// The owner's master Rotary (speed 0 = slow, doppler 1, width 0.75,
    /// reflection 0.4, mix 0.69) on a held chord, measured at `fs`:
    /// the stereo balance swing at the rotors' rates (dB), the side level
    /// against the mid (dB), and the mono sum's level swing (dB), all over
    /// 10 ms windows after the rotors settle. Wet and dry mix as the chain
    /// mixes them (`mix`).
    fn measure(fs: f64, block: &dyn Fn(usize) -> usize) -> (f64, f64, f64) {
        let v = [0.0, 0.8, 6.75, 0.67, 5.7, 0.3, 0.6, 1.7, 2.2, 1.0, 0.75, 0.0, 0.4, 0.69];
        let mut r = Rotary::new(fs, 7, &v);
        let seconds = 14.0;
        let n = (seconds * fs) as usize;
        let window = (0.01 * fs) as usize;
        let (mut bal, mut side, mut mono) = (Vec::new(), Vec::new(), Vec::new());
        let (mut l2, mut r2, mut s2, mut m2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let mut i = 0;
        let mut k = 0;
        while i < n {
            // Blocks of varying sizes: the block only ever calls process
            // frame by frame, so its size must not matter.
            let len = block(k).min(n - i);
            k += 1;
            for j in i..i + len {
                let t = j as f64 / fs;
                let x = (0.2 * ((TAU * 220.0 * t).sin() + (TAU * 330.0 * t).sin() + (TAU * 1320.0 * t).sin())) as f32;
                let wet = r.process([x, x]);
                let mix = 0.69f32;
                let o = [x * (1.0 - mix) + wet[0] * mix, x * (1.0 - mix) + wet[1] * mix];
                if t > 4.0 {
                    let (a, b) = (f64::from(o[0]), f64::from(o[1]));
                    l2 += a * a;
                    r2 += b * b;
                    s2 += (a - b) * (a - b);
                    m2 += (a + b) * (a + b);
                    if (j + 1) % window == 0 {
                        bal.push(10.0 * (l2 / r2).log10());
                        side.push(10.0 * (s2 / m2).log10());
                        mono.push(10.0 * m2.log10());
                        l2 = 0.0;
                        r2 = 0.0;
                        s2 = 0.0;
                        m2 = 0.0;
                    }
                }
            }
            i += len;
        }
        let spread = |x: &mut Vec<f64>| {
            x.sort_by(f64::total_cmp);
            x[x.len() * 95 / 100] - x[x.len() * 5 / 100]
        };
        let mean_side = side.iter().sum::<f64>() / side.len() as f64;
        (spread(&mut bal), mean_side, spread(&mut mono))
    }

    #[test]
    fn the_rotary_moves_the_same_at_every_rate_and_block_size() {
        let fixed = |b: usize| move |_: usize| b;
        let base = measure(48000.0, &fixed(128));
        println!("rotary at 48 kHz, 128-frame blocks: balance swing {:.2} dB, side {:.2} dB below mid, mono swing {:.2} dB", base.0, -base.1, base.2);
        for fs in [44100.0, 96000.0] {
            let m = measure(fs, &fixed(128));
            println!("rotary at {fs} Hz: balance swing {:.2} dB, side {:.2} dB, mono swing {:.2} dB", m.0, -m.1, m.2);
            assert!((m.0 - base.0).abs() < 0.5 && (m.1 - base.1).abs() < 0.5 && (m.2 - base.2).abs() < 0.5, "{fs}: {m:?} vs {base:?}");
        }
        for (label, block) in [("512", Box::new(fixed(512)) as Box<dyn Fn(usize) -> usize>), ("irregular", Box::new(|k: usize| [37usize, 128, 511, 64, 256][k % 5]))] {
            let m = measure(48000.0, &*block);
            println!("rotary, {label} blocks: {m:?}");
            assert_eq!(m, base, "the block size changes nothing");
        }
    }
}
