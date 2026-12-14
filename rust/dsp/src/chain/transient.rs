//! `transient`: a transient shaper, the drum bus's attack and sustain
//! knobs. It changes the level of a hit's front and of its tail without a
//! threshold, so it works the same on a soft ghost note and an accent.
//!
//! Three stereo-linked envelope followers track max(|L|, |R|): a fast one
//! (attack 0.2 ms, release `speed`), a slow one (attack `speed`, release
//! `release`: it climbs to a hit's peak and holds it) and a long one
//! (attack 0.2 ms, release `release`). At a hit's front the fast follower leads the slow one; their
//! difference in dB, scaled so 6 dB is the whole front, sets how much of
//! `attack_db` applies. In a hit's tail the long follower stays above the
//! fast one; their difference, 12 dB the whole tail, sets how much of
//! `sustain_db` applies. The gain (in dB) glides with a 0.5 ms time
//! constant, so it never steps. Times are in seconds, so the block is the
//! same at every rate.
use super::util::Smooth;
use super::{Param, Stereo};

pub const PARAMS: [Param; 5] = [
    Param::new("attack_db", "dB", -18.0, 18.0, 0.0, 0.02),
    Param::new("sustain_db", "dB", -18.0, 18.0, 0.0, 0.02),
    Param::new("speed", "s", 0.002, 0.05, 0.012, 0.02),
    Param::new("release", "s", 0.02, 2.0, 0.25, 0.02),
    Param::MIX,
];

/// Below this the followers are silence (-120 dB).
const FLOOR: f64 = 1e-6;
/// The fast follower's attack (seconds).
const FAST: f64 = 0.0002;
/// The gain's glide (seconds).
const GLIDE: f64 = 0.0005;

pub(crate) struct Transient {
    rate: f64,
    attack: Smooth,
    sustain: Smooth,
    speed: f64,
    release: f64,
    fast_rise: f64,
    slow_rise: f64,
    fall: f64,
    long_fall: f64,
    fast: f64,
    slow: f64,
    long: f64,
    gain_db: f64,
    glide: f64,
    db: super::util::DbGain,
}
impl Transient {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let mut block = Self {
            rate,
            attack: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            sustain: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            speed: v[2],
            release: v[3],
            fast_rise: 0.0,
            slow_rise: 0.0,
            fall: 0.0,
            long_fall: 0.0,
            fast: 0.0,
            slow: 0.0,
            long: 0.0,
            gain_db: 0.0,
            glide: 1.0 - (-1.0 / (GLIDE * rate)).exp(),
            db: super::util::DbGain::new(),
        };
        block.times();
        block
    }
    fn coefficient(&self, seconds: f64) -> f64 {
        1.0 - (-1.0 / (seconds * self.rate)).exp()
    }
    fn times(&mut self) {
        self.fast_rise = self.coefficient(FAST);
        self.slow_rise = self.coefficient(self.speed);
        self.fall = self.coefficient(self.speed);
        self.long_fall = self.coefficient(self.release);
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.attack.set(value),
            1 => self.sustain.set(value),
            2 => {
                self.speed = value;
                self.times();
            }
            3 => {
                self.release = value;
                self.times();
            }
            _ => {}
        }
    }
    #[inline]
    fn follow(env: &mut f64, level: f64, rise: f64, fall: f64) {
        let c = if level > *env { rise } else { fall };
        *env += (level - *env) * c;
    }
    /// The gain (dB) the shaper applies now.
    pub fn gain_db(&self) -> f64 {
        self.gain_db
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        let level = f64::from(x[0].abs().max(x[1].abs()));
        Self::follow(&mut self.fast, level, self.fast_rise, self.fall);
        Self::follow(&mut self.slow, level, self.slow_rise, self.long_fall);
        Self::follow(&mut self.long, level, self.fast_rise, self.long_fall);
        let attack = self.attack.next();
        let sustain = self.sustain.next();
        let target = if self.fast > FLOOR {
            let db = |e: f64| 20.0 * e.max(FLOOR).log10();
            let front = ((db(self.fast) - db(self.slow)) / 6.0).clamp(0.0, 1.0);
            let tail = ((db(self.long) - db(self.fast)) / 12.0).clamp(0.0, 1.0);
            attack * front + sustain * tail
        } else {
            0.0
        };
        self.gain_db += (target - self.gain_db) * self.glide;
        let g = self.db.get(self.gain_db) as f32;
        [x[0] * g, x[1] * g]
    }
    pub fn reset(&mut self) {
        self.fast = 0.0;
        self.slow = 0.0;
        self.long = 0.0;
        self.gain_db = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 200 Hz hit with a 1 ms rise and a 150 ms decay, repeated twice.
    fn hits(rate: f64) -> Vec<f32> {
        let n = (0.6 * rate) as usize;
        (0..n)
            .map(|i| {
                let t = (i % (n / 2)) as f64 / rate;
                let env = (t / 0.001).min(1.0) * (-t / 0.05).exp();
                (0.5 * env * (2.0 * std::f64::consts::PI * 200.0 * t).sin()) as f32
            })
            .collect()
    }
    fn run(attack: f64, sustain: f64) -> Vec<f32> {
        let rate = 48000.0;
        let mut t = Transient::new(rate, &[attack, sustain, 0.012, 0.25, 1.0]);
        hits(rate).iter().map(|x| t.process([*x, *x])[0]).collect()
    }
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn neutral_settings_pass_the_signal() {
        let dry = hits(48000.0);
        let wet = run(0.0, 0.0);
        for (a, b) in dry.iter().zip(&wet) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn attack_lifts_the_front_and_sustain_the_tail() {
        let dry = hits(48000.0);
        // The second hit (the followers have seen one already).
        let front = 14400 + 48..14400 + 480;
        let tail = 14400 + 4800..14400 + 9600;
        let up = run(12.0, 0.0);
        let front_gain = rms(&up[front.clone()]) / rms(&dry[front.clone()]);
        let tail_gain = rms(&up[tail.clone()]) / rms(&dry[tail.clone()]);
        assert!(front_gain > 1.5, "{front_gain}");
        assert!(tail_gain < 1.2, "{tail_gain}");
        let long = run(0.0, 9.0);
        let front_gain = rms(&long[front.clone()]) / rms(&dry[front]);
        let tail_gain = rms(&long[tail.clone()]) / rms(&dry[tail]);
        assert!(tail_gain > 1.6, "{tail_gain}");
        assert!(front_gain < 1.3, "{front_gain}");
    }

    #[test]
    fn the_gain_never_steps() {
        let wet = run(18.0, -18.0);
        let dry = hits(48000.0);
        // Sample to sample the gain glides: under 2 dB a sample even at the
        // extremes, where it travels 36 dB (from the last tail's cut to the
        // next front's lift) within a hit's first millisecond.
        for i in 1..wet.len() {
            if dry[i].abs() > 1e-3 && dry[i - 1].abs() > 1e-3 {
                let g0 = wet[i - 1] / dry[i - 1];
                let g1 = wet[i] / dry[i];
                assert!((20.0 * (g1 / g0).abs().log10()).abs() < 2.0, "{i}");
            }
        }
    }
}
