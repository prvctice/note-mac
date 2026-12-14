//! `noise_floor`: the noise a recording lives on. Hiss (seeded noise
//! through a tone low-pass), mains hum (a fundamental at `hum_hz`, 50 or
//! 60 Hz, plus harmonics two to seven whose levels fall by `hum_harmonics`
//! per step) and vinyl crackle (seeded clicks at `crackle` events per
//! second, each a short decaying burst panned at random). Levels are RMS
//! dBFS per channel (hiss, hum) and the clicks' peak (crackle).
//!
//! With `follow` at 1 the noise follows the music: it fades in under
//! sound and away two seconds after it, so an idle bus is silent. At 0 the
//! floor is always on. In between it never falls below `1 - follow`.
use super::util::{Activity, OnePole, Rng, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::TAU;

pub(crate) const PARAMS: [Param; 10] = [
    Param::new("hiss_db", "dBFS", -120.0, -30.0, -120.0, 0.03),
    Param::new("hiss_tone", "Hz", 500.0, 20000.0, 8000.0, 0.03),
    Param::new("hum_db", "dBFS", -120.0, -30.0, -120.0, 0.03),
    Param::new("hum_hz", "Hz", 45.0, 65.0, 60.0, 0.1),
    Param::new("hum_harmonics", "", 0.0, 1.0, 0.3, 0.03),
    Param::new("crackle", "/s", 0.0, 60.0, 0.0, 0.05),
    Param::new("crackle_db", "dBFS", -60.0, -6.0, -30.0, 0.03),
    Param::new("rumble_db", "dBFS", -120.0, -30.0, -120.0, 0.03),
    Param::new("follow", "", 0.0, 1.0, 1.0, 0.05),
    Param::MIX,
];
const HOLD: f64 = 2.0;
const RELEASE: f64 = 1.5;
const HARMONICS: usize = 7;

pub(crate) struct NoiseFloor {
    rate: f64,
    p: [Smooth; 9],
    hiss_rng: [Rng; 2],
    hiss_tone: [OnePole; 2],
    hiss_scale: f64,
    hum_phase: f64,
    hum_weights: [f64; HARMONICS],
    hum_norm: f64,
    rumble_rng: Rng,
    rumble: [OnePole; 2],
    rumble_high: OnePole,
    rumble_scale: f64,
    crackle_rng: Rng,
    click: f64,
    click_decay: f64,
    click_pan: [f64; 2],
    click_tone: [OnePole; 2],
    activity: Activity,
    countdown: u32,
    /// The hiss, hum, rumble and crackle levels' gains ([`DbGain`]).
    dbs: [super::util::DbGain; 4],
}
/// RMS of a filter's response to unit-variance noise, measured.
fn noise_gain(rate: f64, mut f: impl FnMut(f64) -> f64, seed: u64) -> f64 {
    let mut rng = Rng::new(seed);
    let n = (rate * 0.5) as usize;
    let mut power = 0.0;
    for i in 0..n + 4096 {
        let y = f(rng.gauss());
        if i >= 4096 {
            power += y * y;
        }
    }
    (power / n as f64).sqrt()
}
impl NoiseFloor {
    pub fn new(rate: f64, seed: u64, v: &[f64]) -> Self {
        let p = std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing));
        let rumble_scale = {
            let (mut a, mut b, mut h) = (
                OnePole::new(18.0, rate),
                OnePole::new(18.0, rate),
                OnePole::new(6.0, rate),
            );
            1.0 / noise_gain(rate, |x| h.highpass(b.lowpass(a.lowpass(x))), seed ^ 9)
        };
        let mut n = Self {
            rate,
            p,
            hiss_rng: [Rng::new(seed ^ 11), Rng::new(seed ^ 12)],
            hiss_tone: [OnePole::new(v[1], rate); 2],
            hiss_scale: 1.0,
            hum_phase: 0.0,
            hum_weights: [0.0; HARMONICS],
            hum_norm: 1.0,
            rumble_rng: Rng::new(seed ^ 13),
            rumble: [OnePole::new(18.0, rate); 2],
            rumble_high: OnePole::new(6.0, rate),
            rumble_scale,
            crackle_rng: Rng::new(seed ^ 14),
            click: 0.0,
            click_decay: (-1.0 / (0.00025 * rate)).exp(),
            click_pan: [0.0; 2],
            click_tone: [OnePole::new(7000.0, rate); 2],
            activity: Activity::new(rate, HOLD, RELEASE),
            countdown: 0,
            dbs: [super::util::DbGain::new(); 4],
        };
        n.derive();
        n
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    fn derive(&mut self) {
        let tone = self.p[1].value;
        for f in self.hiss_tone.iter_mut() {
            f.tune(tone, self.rate);
        }
        // A one-pole low-pass passes (1 - a) / (1 + a) of white noise power.
        let a = (-TAU * tone.clamp(0.01, 0.49 * self.rate) / self.rate).exp();
        self.hiss_scale = ((1.0 + a) / (1.0 - a)).sqrt();
        let h = self.p[4].value;
        let nyquist = self.rate * 0.45;
        let mut power = 0.0;
        for (k, w) in self.hum_weights.iter_mut().enumerate() {
            let harmonic = (k + 1) as f64;
            // Odd harmonics a little stronger (rectifier buzz).
            let shape = if k % 2 == 0 { 1.0 } else { 0.7 };
            *w = if k == 0 {
                1.0
            } else if harmonic * self.p[3].value < nyquist {
                h.powi(k as i32) * shape
            } else {
                0.0
            };
            power += *w * *w * 0.5;
        }
        self.hum_norm = 1.0 / power.sqrt();
    }
    fn control(&mut self) {
        let retune = self.p[1].moving() || self.p[4].moving() || self.p[3].moving();
        for p in self.p.iter_mut() {
            p.advance(CONTROL_FRAMES);
        }
        if retune {
            self.derive();
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let follow = self.p[8].value;
        let active = self.activity.next(x);
        let gate = (1.0 - follow) + follow * active;
        if gate <= 0.0 {
            // Keep the hum phase running so it resumes continuously.
            self.hum_phase = (self.hum_phase + self.p[3].value / self.rate).fract();
            return x;
        }
        let mut noise = [0.0f64; 2];
        let hiss = self.dbs[0].get(self.p[0].value);
        if self.p[0].value > -119.9 {
            for (ch, n) in noise.iter_mut().enumerate() {
                let w = self.hiss_rng[ch].gauss();
                *n += self.hiss_tone[ch].lowpass(w) * self.hiss_scale * hiss;
            }
        }
        if self.p[2].value > -119.9 {
            let mut hum = 0.0;
            for (k, w) in self.hum_weights.iter().enumerate() {
                if *w != 0.0 {
                    hum += w * (TAU * (k + 1) as f64 * self.hum_phase).sin();
                }
            }
            // RMS of the sum is 1/hum_norm, so this is `hum_db` RMS.
            let level = hum * self.hum_norm * self.dbs[1].get(self.p[2].value);
            noise[0] += level;
            noise[1] += level;
        }
        self.hum_phase = (self.hum_phase + self.p[3].value / self.rate).fract();
        if self.p[7].value > -119.9 {
            let r = self.rumble_rng.gauss();
            let first = self.rumble[0].lowpass(r);
            let low = self.rumble_high.highpass(self.rumble[1].lowpass(first));
            let level = low * self.rumble_scale * self.dbs[2].get(self.p[7].value);
            noise[0] += level;
            noise[1] += level * 0.8;
        }
        if self.p[5].value > 0.0 {
            if self.crackle_rng.unit() < self.p[5].value / self.rate {
                // Exponentially distributed sizes: mostly ticks, a few pops.
                let size = (-(self.crackle_rng.unit().max(1e-9)).ln() * 0.35).min(1.0);
                let pan = self.crackle_rng.unit();
                self.click = size
                    * if self.crackle_rng.unit() < 0.5 {
                        1.0
                    } else {
                        -1.0
                    };
                self.click_pan = [(1.0 - pan).sqrt(), pan.sqrt()];
                self.click_decay =
                    (-1.0 / ((0.0001 + 0.0006 * self.crackle_rng.unit()) * self.rate)).exp();
            }
            if self.click != 0.0 {
                let peak = self.dbs[3].get(self.p[6].value);
                for (ch, n) in noise.iter_mut().enumerate() {
                    *n +=
                        self.click_tone[ch].lowpass(self.click * peak * self.click_pan[ch] * 1.41);
                }
                self.click *= self.click_decay;
                if self.click.abs() < 1e-6 {
                    self.click = 0.0;
                }
            }
        }
        [
            (f64::from(x[0]) + noise[0] * gate) as f32,
            (f64::from(x[1]) + noise[1] * gate) as f32,
        ]
    }
    pub fn tail_frames(&self) -> u64 {
        if self.p[8].value < 1.0 {
            u64::MAX
        } else {
            self.activity.tail_frames(self.rate, RELEASE)
        }
    }
}
