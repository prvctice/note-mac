//! `string_resonance`: a piano's sympathetic and sustain-pedal string
//! resonance, on the bus.
//!
//! With the dampers off a piano's open strings ring along with whatever
//! is played: a string sounds wherever one of its harmonics meets a
//! partial of the music. A feedback comb filter rings at every harmonic
//! of its loop's fundamental, so a bank of combs, one per key, is exactly
//! that: a played A3 sets the A2 and A1 strings' upper harmonics ringing,
//! its fifth's octave sets D2 and so on, and a note between the strings
//! excites almost nothing.
//!
//! **Strings.** One comb per key from `lowest` to `highest` (MIDI keys,
//! [`RESONANCE_KEYS`], options fixed at preparation), every `step` keys
//! (1, or 2 to halve the cost), at most [`MAX_RESONANCE_STRINGS`]. Each is
//! tuned to its equal-tempered pitch (A4 = 440 Hz): the loop's delay line
//! is read with a Hermite (Catmull-Rom) fractional read, whose gain never
//! exceeds 1 at any frequency or fraction, and the read position is the
//! period less the loop low-pass's phase delay at the fundamental, so the
//! fundamental lands exactly on pitch whatever `damping` is. (The
//! low-pass delays low frequencies slightly more than high ones, so the
//! upper harmonics sit a few hundredths of a cent sharp, the way a stiff
//! string's do.) A string whose period would be under four frames (a high
//! key at a low rate) is left out.
//!
//! **Decay.** Each loop runs through a one-pole low-pass (unity gain at
//! DC), so a string's high harmonics die before its fundamental, as on a
//! real string, and a feedback gain `g` sets the fundamental's T60 to the
//! string's: `decay` for the lowest string, falling by 0.4x every four
//! octaves above it (`T60 = decay * 0.4^(semitones / 48)`, so the default
//! 28..75 bank's top string rings 0.41 times as long as its bottom one;
//! real treble strings die sooner than bass ones).
//!
//! `damping` (Hz) is where a partial dies 60 dB per second faster than the
//! fundamental, the same frequency for every string, since a string's
//! frequency-dependent losses are per second, not per pass (below it the
//! extra loss is about `60 (f / damping)^2` dB/s). Each string's low-pass
//! pole is solved for that exactly: with `q = 10^(-6 / f0)` (60 dB/s as a
//! power gain per pass) and `c = cos(2 pi damping / rate)`, `|H|^2 = q` at
//! `damping` gives `b = ((1 - q c) - sqrt((1 - q c)^2 - (1 - q)^2)) / (1 -
//! q)`, the Karplus-Strong loss-filter design. (A corner shared in Hz
//! would cost a treble string far more per second, as it makes many more
//! passes.)
//!
//! With the low-pass's gain `|H|` at the fundamental and `r = 10^(-3 /
//! (T60 f0))` the loss per pass, `g = min(r / |H|, sqrt(r))`: the cap keeps
//! the loop's gain at DC (where `|H|` is 1) under `sqrt(r) < 1`, so every
//! setting is stable and no mode rings longer than twice the string's
//! T60. It binds only when `damping` is low against a string's pitch
//! (roughly under `f0 sqrt(2 T60)`), which then shortens that string, as
//! felt would. The poles and gains follow `damping` and `decay` at control
//! rate, and only while they move.
//!
//! **Level.** The input is the mono sum, high-passed at 50 Hz (rumble and
//! DC do not excite the strings) and scaled by `amount` (dB). A string's
//! output is its ring, the loop's return (not the input passing through,
//! which every string would share, adding up coherently), and it takes
//! the input scaled by `sqrt(1 - g^2) / g`, which gives every string's
//! ring the same energy whatever its decay: `decay` changes how long the
//! halo lasts, not how loud a broadband touch makes it. The strings are
//! panned by key across `spread` (constant power; low strings left, high
//! right, the player's view) and summed with `1 / sqrt(N)`, so for
//! broadband input the halo's level is about `amount` whatever the bank's
//! size.
//!
//! **Mix.** The wet signal is the strings' ring alone. It is correlated
//! with the dry only weakly (it is a set of slowly decaying resonances,
//! like a reverb's tail), so `mix` cross-fades at equal power as reverbs
//! do (default 0.25, as theirs): `mix` 0 is the dry signal bit for bit.
//!
//! Delay lines are sized at preparation for the bank's lowest string at
//! the chain's rate; the audio path never allocates. Loop states are
//! flushed below 1e-20 (-400 dB), so a fading ring never turns into
//! denormals and ends in exact silence.
use super::util::{db_to_gain, DcBlock, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::{LN_10, TAU};

pub const PARAMS: [Param; 5] = [
    Param::new("amount", "dB", -60.0, 0.0, -12.0, 0.03),
    Param::new("decay", "s", 0.2, 20.0, 5.0, 0.1),
    Param::new("damping", "Hz", 500.0, 20000.0, 4000.0, 0.05),
    Param::new("spread", "", 0.0, 1.0, 0.6, 0.05),
    Param::new("mix", "", 0.0, 1.0, 0.25, 0.03),
];
/// Most strings one bank holds.
pub const MAX_RESONANCE_STRINGS: usize = 48;
/// The keys a string may sit on (MIDI, A0..C8).
pub const RESONANCE_KEYS: (u8, u8) = (21, 108);
/// The default bank: E1 (41.2 Hz) to D#5 (622 Hz), 48 strings.
pub const RESONANCE_DEFAULT_KEYS: (u8, u8) = (28, 75);
/// T60 falls by `T60_FACTOR` every `T60_SEMITONES` above the lowest string.
const T60_FACTOR: f64 = 0.4;
const T60_SEMITONES: f64 = 48.0;
const INPUT_HIGHPASS_HZ: f64 = 50.0;
/// Shortest loop a string keeps (frames).
const MIN_PERIOD: f64 = 4.0;
/// A guard for f32 rounding; the cap `sqrt(r)` is always below it.
const MAX_FEEDBACK: f64 = 0.999_99;
/// Loop states under this are flushed to 0 (a compare, not an add-and-
/// subtract, which would round a slow ring into a limit cycle).
const FLUSH: f32 = 1e-20;

/// The number of strings a bank of `lowest..=highest` every `step` keys
/// holds, if those options are valid.
pub fn resonance_strings(lowest: u8, highest: u8, step: u8) -> Option<usize> {
    let keys = RESONANCE_KEYS.0..=RESONANCE_KEYS.1;
    if !keys.contains(&lowest) || !keys.contains(&highest) || highest < lowest {
        return None;
    }
    if step != 1 && step != 2 {
        return None;
    }
    let n = usize::from((highest - lowest) / step) + 1;
    (n <= MAX_RESONANCE_STRINGS).then_some(n)
}

/// A key's equal-tempered frequency (A4 = 440 Hz).
fn key_hz(key: u8) -> f64 {
    440.0 * ((f64::from(key) - 69.0) / 12.0).exp2()
}

#[derive(Clone, Copy, Debug, Default)]
struct Resonator {
    /// Where its delay line starts in the shared buffer, and its length - 1
    /// (a power of two less one).
    offset: usize,
    mask: usize,
    write: usize,
    /// The period in frames and the fundamental in radians per frame.
    period: f64,
    omega: f64,
    cos: f64,
    sin: f64,
    /// `ln 1000 / (f0 * key factor)`: the loss per pass is
    /// `exp(-t60_k / decay)`.
    t60_k: f64,
    /// 60 dB per second as a power gain per pass.
    q: f64,
    /// Its place across the bank, -1 (lowest) to 1 (highest).
    position: f64,
    /// The loop low-pass's gain at the fundamental.
    magnitude: f64,
    /// The read position: `whole + frac` frames back.
    whole: usize,
    frac: f32,
    feedback: f32,
    input: f32,
    /// The loop low-pass's pole and state.
    pole: f32,
    lowpass: f32,
    left: f32,
    right: f32,
}

pub(crate) struct StringResonance {
    rate: f64,
    /// `amount` as a linear gain.
    amount: Smooth,
    decay: Smooth,
    damping: Smooth,
    spread: Smooth,
    strings: Box<[Resonator]>,
    data: Box<[f32]>,
    highpass: DcBlock,
    /// `1 / sqrt(N)`.
    scale: f64,
    /// The longest string's period (frames).
    longest: f64,
    /// The `damping`, `decay` and `spread` the strings were last set for.
    tuned: [f64; 3],
    countdown: u32,
    fresh: bool,
}
/// Whether a gliding control has moved far enough from `last` to retune
/// (a ten-thousandth of its range), or has settled somewhere else.
fn moved(smooth: &Smooth, last: f64, range: f64) -> bool {
    smooth.value != last && (!smooth.moving() || (smooth.value - last).abs() > 1e-4 * range)
}
impl StringResonance {
    /// `lowest`, `highest` and `step` are checked by the caller
    /// ([`resonance_strings`]).
    pub fn new(rate: f64, lowest: u8, highest: u8, step: u8, v: &[f64]) -> Self {
        let total = resonance_strings(lowest, highest, step).unwrap_or(1);
        let mut strings = Vec::with_capacity(total);
        let mut size = 0;
        for i in 0..total {
            let key = lowest + step * i as u8;
            let hz = key_hz(key);
            let period = rate / hz;
            if period < MIN_PERIOD {
                continue;
            }
            let length = (period.ceil() as usize + 4).next_power_of_two();
            let omega = TAU * hz / rate;
            let factor = T60_FACTOR.powf(f64::from(key - lowest) / T60_SEMITONES);
            strings.push(Resonator {
                offset: size,
                mask: length - 1,
                period,
                omega,
                cos: omega.cos(),
                sin: omega.sin(),
                t60_k: 3.0 * LN_10 / (hz * factor),
                q: 10f64.powf(-6.0 / hz),
                position: if total == 1 {
                    0.0
                } else {
                    2.0 * i as f64 / (total - 1) as f64 - 1.0
                },
                magnitude: 1.0,
                whole: period as usize,
                ..Resonator::default()
            });
            size += length;
        }
        let active = strings.len();
        let longest = strings.first().map_or(0.0, |s| s.period);
        let mut block = Self {
            rate,
            amount: Smooth::new(db_to_gain(v[0]), rate, PARAMS[0].smoothing),
            decay: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            damping: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            spread: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            strings: strings.into_boxed_slice(),
            data: vec![0.0; size.max(1)].into_boxed_slice(),
            highpass: DcBlock::new(rate, INPUT_HIGHPASS_HZ, INPUT_HIGHPASS_HZ),
            scale: 1.0 / (active.max(1) as f64).sqrt(),
            longest,
            tuned: [0.0; 3],
            countdown: 0,
            fresh: true,
        };
        block.control();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.amount.set(db_to_gain(value)),
            1 => self.decay.set(value),
            2 => self.damping.set(value),
            3 => self.spread.set(value),
            _ => {}
        }
    }
    /// Control rate: tuning and feedback follow `damping` and `decay`, the
    /// pans `spread`, each only while it moves (by more than a
    /// ten-thousandth of its range, and once more where it settles).
    fn control(&mut self) {
        self.decay.advance(CONTROL_FRAMES);
        self.damping.advance(CONTROL_FRAMES);
        self.spread.advance(CONTROL_FRAMES);
        let range = |i: usize| PARAMS[i].max - PARAMS[i].min;
        let retune = self.fresh || moved(&self.damping, self.tuned[0], range(2));
        let refeed = retune || moved(&self.decay, self.tuned[1], range(1));
        let repan = self.fresh || moved(&self.spread, self.tuned[2], range(3));
        self.fresh = false;
        if retune {
            self.tuned[0] = self.damping.value;
            let hz = self.damping.value.min(0.45 * self.rate);
            let c = (TAU * hz / self.rate).cos();
            for s in self.strings.iter_mut() {
                // The pole giving |H|^2 = q at `damping`.
                let (q, p) = (s.q, 1.0 - s.q * c);
                let b = (p - (p * p - (1.0 - q) * (1.0 - q)).max(0.0).sqrt()) / (1.0 - q);
                s.pole = b as f32;
                // H = (1 - b) / (1 - b e^-jw): its gain and phase delay at
                // the fundamental.
                let re = 1.0 - b * s.cos;
                let im = b * s.sin;
                s.magnitude = (1.0 - b) / re.hypot(im);
                let read = s.period - im.atan2(re) / s.omega;
                let whole = read.floor();
                s.whole = whole as usize;
                s.frac = (read - whole) as f32;
            }
        }
        if refeed {
            let decay = self.decay.value;
            self.tuned[1] = decay;
            for s in self.strings.iter_mut() {
                let r = (-s.t60_k / decay).exp();
                let g = (r / s.magnitude).min(r.sqrt()).min(MAX_FEEDBACK);
                s.feedback = g as f32;
                s.input = ((1.0 - g * g).sqrt() / g) as f32;
            }
        }
        if repan {
            let spread = self.spread.value;
            self.tuned[2] = spread;
            for s in self.strings.iter_mut() {
                let p = spread * s.position;
                s.left = (((1.0 - p) * 0.5).sqrt() * self.scale) as f32;
                s.right = (((1.0 + p) * 0.5).sqrt() * self.scale) as f32;
            }
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let gain = self.amount.next();
        let mono = 0.5 * (f64::from(x[0]) + f64::from(x[1]));
        let input = (self.highpass.process(mono) * gain) as f32;
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for s in self.strings.iter_mut() {
            let line = &mut self.data[s.offset..=s.offset + s.mask];
            let (m, w, i) = (s.mask, s.write, s.whole);
            // The frame written k frames ago sits at (w - k) & m; read
            // between i (t = 0) and i + 1 (t = 1) frames back.
            let x0 = line[(w + m + 2 - i) & m];
            let x1 = line[(w + m + 1 - i) & m];
            let x2 = line[(w + m - i) & m];
            let x3 = line[(w + m - 1 - i) & m];
            let t = s.frac;
            let c1 = 0.5 * (x2 - x0);
            let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
            let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
            let read = ((c3 * t + c2) * t + c1) * t + x1;
            let lowpass = read + (s.lowpass - read) * s.pole;
            let lowpass = if lowpass.abs() < FLUSH { 0.0 } else { lowpass };
            s.lowpass = lowpass;
            let ring = s.feedback * lowpass;
            line[w] = input * s.input + ring;
            s.write = (w + 1) & m;
            left += ring * s.left;
            right += ring * s.right;
        }
        [left, right]
    }
    /// To -120 dB: twice the longest T60 a mode can have (a string's DC
    /// mode at most twice its fundamental's, which is at most `decay`),
    /// plus a period.
    pub fn tail_frames(&self) -> u64 {
        (4.0 * self.decay.target() * self.rate + self.longest + 1.0) as u64
    }
    pub fn reset(&mut self) {
        self.data.fill(0.0);
        for s in self.strings.iter_mut() {
            s.lowpass = 0.0;
        }
        self.highpass = DcBlock::new(self.rate, INPUT_HIGHPASS_HZ, INPUT_HIGHPASS_HZ);
        self.countdown = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_checked() {
        assert_eq!(resonance_strings(28, 75, 1), Some(48));
        assert_eq!(resonance_strings(28, 75, 2), Some(24));
        assert_eq!(resonance_strings(45, 45, 1), Some(1));
        assert_eq!(resonance_strings(21, 108, 2), Some(44));
        assert_eq!(resonance_strings(21, 108, 1), None);
        assert_eq!(resonance_strings(50, 40, 1), None);
        assert_eq!(resonance_strings(20, 40, 1), None);
        assert_eq!(resonance_strings(40, 109, 2), None);
        assert_eq!(resonance_strings(40, 60, 3), None);
    }

    #[test]
    fn fading_strings_hold_no_denormals() {
        let values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
        let rate = 48000.0;
        let mut values = values;
        values[0] = 0.0;
        values[1] = 20.0;
        values[2] = 20000.0;
        let mut block = StringResonance::new(rate, 21, 108, 2, &values);
        for n in 0..4800 {
            let v = if n < 480 { 0.9 } else { 0.0 };
            block.process([v, -v * 0.5]);
        }
        // Long enough for every ring to pass far under the flush level at
        // the shortest decay, so the states must be exactly 0 or normal.
        block.set(1, 0.2);
        for _ in 0..(rate * 30.0) as usize {
            block.process([0.0, 0.0]);
        }
        let normal = |x: f32| x == 0.0 || x.abs() >= f32::MIN_POSITIVE;
        assert!(block.data.iter().all(|x| normal(*x)));
        assert!(block.strings.iter().all(|s| normal(s.lowpass)));
        assert!(block.data.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn every_setting_is_stable() {
        let rate = 44100.0;
        for decay in [0.2, 20.0] {
            for damping in [500.0, 20000.0] {
                let values = [0.0, decay, damping, 1.0, 1.0];
                let mut block = StringResonance::new(rate, 21, 108, 2, &values);
                for s in block.strings.iter() {
                    assert!(s.feedback > 0.0 && s.feedback < 1.0);
                    assert!(s.whole >= 2 && s.whole + 2 <= s.mask);
                }
                let mut peak = 0.0f32;
                let mut seed = 1u32;
                for _ in 0..(rate * 2.0) as usize {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let v = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
                    let y = block.process([v, v]);
                    peak = peak.max(y[0].abs()).max(y[1].abs());
                }
                assert!(peak.is_finite() && peak < 8.0, "{decay} {damping}: {peak}");
            }
        }
    }
}
