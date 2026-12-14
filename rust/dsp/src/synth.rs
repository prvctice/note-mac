//! An analog voice's filter and envelopes: a four-pole transistor ladder
//! with its own envelope, an amplifier envelope, and glide.
//!
//! **The ladder.** Four one-pole low-pass stages in a loop whose output is
//! fed back, inverted, to the input with gain `k` (0..4.5). As `k` rises
//! the response peaks at the cutoff and, since the feedback also subtracts
//! from the passband, the lows thin: the ladder's gain at DC is
//! `1 / (1 + k)`. At `k` about 4 the loop gain at the cutoff reaches one and
//! the filter rings on its own (self-oscillation), its amplitude held by
//! the saturation of the transistors. Solved as a zero-delay-feedback
//! (topology-preserving) structure (Zavalishin, "The Art of VA Filter
//! Design", ch. 5): each sample the loop is solved for its input with the
//! stages' states, the saturation applied there, then the stages advanced,
//! so moving the cutoff at audio rate does not destabilise or step it. Run
//! at twice the sample rate (the saturation's harmonics), the input held,
//! the two outputs averaged.
//!
//! **Where it saturates.** The input pair (`tanh` of `drive` times the
//! loop's input, divided by `drive`: unit gain for small signals, a knee at
//! `1 / drive`), and every stage: a stage's current is `tanh` of the
//! difference between its input and its output, so a stage asked to move
//! fast (a bright edge, a loud note) slews instead, which is the ladder's
//! own grit and its softening of loud transients. The stages' saturation
//! is linearised per step at the last step's operating point (each stage's
//! gain times `tanh(z) / z`), which keeps the loop solvable in closed form.
//! `tanh` is a rational fit within 2.5 %. `output` scales what leaves the
//! ladder, so the voice's level is set apart from how hard it is driven.
//!
//! **Envelopes.** Attack (linear rise), decay (exponential to sustain),
//! sustain, release (exponential from wherever it is at the key up), the
//! filter's in octaves added to the cutoff, the amplifier's a gain;
//! evaluated every [`CONTROL_FRAMES`], the amplifier's gain ramped between.
//! Glide is handled at the voice's start (its modes slide from the last
//! note's pitch).
use std::f64::consts::PI;

/// Attack, decay and release seconds, sustain level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adsr {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}
impl Adsr {
    fn valid(&self) -> bool {
        [self.attack, self.decay, self.release]
            .iter()
            .all(|t| t.is_finite() && *t >= 0.0)
            && self.sustain.is_finite()
            && (0.0..=1.0).contains(&self.sustain)
    }
    /// The level `t` s after the onset, `released` s after the key up
    /// (negative while held), from `held` (the level at the key up).
    fn level(&self, t: f64, released: f64, held: f64) -> f64 {
        if released >= 0.0 {
            let r = f64::from(self.release).max(1e-4);
            return held * (-released * 4.6 / r).exp();
        }
        let a = f64::from(self.attack);
        if t < a {
            return t / a;
        }
        let d = f64::from(self.decay).max(1e-4);
        let s = f64::from(self.sustain);
        s + (1.0 - s) * (-(t - a) * 4.6 / d).exp()
    }
}

/// A voice's ladder and envelopes (evaluated at the note's start).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Profile {
    /// The cutoff at rest (Hz) and the filter envelope's depth (octaves).
    pub cutoff: f32,
    pub env_octaves: f32,
    /// Feedback 0..4.5 (4 is the edge of self-oscillation).
    pub resonance: f32,
    /// The saturation's input gain (1: mild).
    pub drive: f32,
    /// The gain after the ladder (the voice's level; the saturation's
    /// knee sits where `drive` puts it, whatever this is).
    pub output: f32,
    pub filter_env: Adsr,
    pub amp_env: Adsr,
    /// Seconds a legato note takes to slide from the held note's pitch.
    pub glide: f32,
    /// One note at a time: a note played while this one is held takes it
    /// over (the host's choice; see `InstrumentEngine` `Command::Legato`).
    pub mono: bool,
}
impl Profile {
    pub fn valid(&self) -> bool {
        self.cutoff.is_finite()
            && self.cutoff > 0.0
            && self.env_octaves.is_finite()
            && self.resonance.is_finite()
            && (0.0..=4.5).contains(&self.resonance)
            && self.drive.is_finite()
            && self.drive > 0.0
            && self.output.is_finite()
            && self.output >= 0.0
            && self.glide.is_finite()
            && self.glide >= 0.0
            && self.filter_env.valid()
            && self.amp_env.valid()
    }
}

/// `tanh(z) / z` (1 at 0): a stage's current for a difference `z` at its
/// input, in proportion to the small-signal current. A rational fit
/// (Lambert's continued fraction cut at the third term; within 2.5 % of
/// tanh, exact at 0 and joining 1 / |z| at |z| = 3 where tanh is within
/// 0.5 % of 1): eight of these run per frame per voice.
#[inline]
fn transconductance(z: f64) -> f64 {
    let z2 = z * z;
    if z2 < 9.0 {
        (27.0 + z2) / (27.0 + 9.0 * z2)
    } else {
        1.0 / z.abs()
    }
}
/// `tanh` by the same fit.
#[inline]
fn soft_clip(x: f64) -> f64 {
    x * transconductance(x)
}
/// Frames between evaluations of the envelopes and the cutoff's
/// coefficient (the amplifier's gain is ramped across them).
pub const CONTROL_FRAMES: u32 = 8;

/// Live values for a held note (the player moved a control): which
/// fields (`mask`, the `LIVE_*` bits) and their new values. The voice
/// glides to them (`LIVE_SECONDS`), evaluated with its envelopes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    pub mask: u8,
    pub cutoff: f32,
    pub env_octaves: f32,
    pub resonance: f32,
    pub drive: f32,
    pub output: f32,
}
pub const LIVE_CUTOFF: u8 = 1;
pub const LIVE_ENV_OCTAVES: u8 = 2;
pub const LIVE_RESONANCE: u8 = 4;
pub const LIVE_DRIVE: u8 = 8;
pub const LIVE_OUTPUT: u8 = 16;
/// The time constant a live value glides with (s): quick enough to follow
/// a hand on the pad, slow enough that no step is heard.
pub const LIVE_SECONDS: f64 = 0.02;

/// The ladder's state and the envelopes' memory.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    profile: Profile,
    s: [f64; 4],
    /// The stages' transconductance factors (1: small signal).
    t: [f64; 4],
    /// The control-rate coefficient, the amplifier's gain and its ramp,
    /// frames to the next evaluation.
    g: f64,
    amp: f64,
    amp_step: f64,
    countdown: u32,
    /// The envelopes' levels at the key up.
    held: Option<(f64, f64)>,
    /// Where live fields are gliding to.
    live: Live,
    /// The key the voice sounds (MIDI; a legato note moves it).
    key: f64,
}
impl State {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            t: [1.0; 4],
            ..Self::default()
        }
    }
    /// The voice's key (MIDI) and its legato slide (s).
    pub fn key(&self) -> f64 {
        self.key
    }
    pub fn set_key(&mut self, key: f64) {
        self.key = key;
    }
    pub fn glide_seconds(&self) -> f32 {
        self.profile.glide
    }
    /// One frame of the voice: `x` through the ladder and the amplifier,
    /// `t` s after the onset, `released` s after the key up (negative
    /// while held). The envelopes and the cutoff are evaluated every
    /// [`CONTROL_FRAMES`] (0.17 ms at 48 kHz), the amplifier's gain ramped
    /// linearly between.
    #[inline]
    pub fn process(&mut self, x: f64, t: f64, released: f64, rate: f64) -> f64 {
        if self.countdown == 0 {
            if self.live.mask != 0 {
                self.glide(f64::from(CONTROL_FRAMES) / rate);
            }
            let ahead = f64::from(CONTROL_FRAMES) / rate;
            let later = if released >= 0.0 {
                released + ahead
            } else {
                -1.0
            };
            let (cutoff, amp) = self.envelopes(t + ahead, later);
            let os = 2.0 * rate;
            self.g = (PI * cutoff.clamp(5.0, 0.45 * os) / os).tan();
            self.amp_step = (amp - self.amp) / f64::from(CONTROL_FRAMES);
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.amp += self.amp_step;
        let g = self.g;
        self.ladder_g(x, g) * self.amp
    }
    /// A held note's controls moved: glide the masked fields to `live`.
    pub fn set_live(&mut self, live: Live) {
        let mask = self.live.mask | live.mask;
        let mut next = self.live;
        let take = |bit: u8| live.mask & bit != 0;
        if take(LIVE_CUTOFF) {
            next.cutoff = live.cutoff;
        }
        if take(LIVE_ENV_OCTAVES) {
            next.env_octaves = live.env_octaves;
        }
        if take(LIVE_RESONANCE) {
            next.resonance = live.resonance;
        }
        if take(LIVE_DRIVE) {
            next.drive = live.drive;
        }
        if take(LIVE_OUTPUT) {
            next.output = live.output;
        }
        next.mask = mask;
        self.live = next;
    }
    /// Move the live fields `dt` s toward their targets (the cutoff and
    /// drive on a log scale, as the ear hears them).
    fn glide(&mut self, dt: f64) {
        let a = 1.0 - (-dt / LIVE_SECONDS).exp();
        let l = self.live;
        let p = &mut self.profile;
        let lin = |x: &mut f32, to: f32| *x += (a * f64::from(to - *x)) as f32;
        let log = |x: &mut f32, to: f32| {
            let (x0, t) = (f64::from(*x).max(1e-6), f64::from(to).max(1e-6));
            *x = (x0 * (t / x0).powf(a)) as f32;
        };
        if l.mask & LIVE_CUTOFF != 0 {
            log(&mut p.cutoff, l.cutoff);
        }
        if l.mask & LIVE_ENV_OCTAVES != 0 {
            lin(&mut p.env_octaves, l.env_octaves);
        }
        if l.mask & LIVE_RESONANCE != 0 {
            lin(&mut p.resonance, l.resonance.clamp(0.0, 4.5));
        }
        if l.mask & LIVE_DRIVE != 0 {
            log(&mut p.drive, l.drive);
        }
        if l.mask & LIVE_OUTPUT != 0 {
            lin(&mut p.output, l.output);
        }
    }
    /// One 2x-oversampled pass of the ladder at `cutoff` Hz.
    #[inline]
    pub fn ladder(&mut self, x: f64, cutoff: f64, rate: f64) -> f64 {
        let os = 2.0 * rate;
        let g = (PI * cutoff.clamp(5.0, 0.45 * os) / os).tan();
        self.ladder_g(x, g)
    }
    #[inline]
    fn ladder_g(&mut self, x: f64, g: f64) -> f64 {
        let k = f64::from(self.profile.resonance);
        let drive = f64::from(self.profile.drive);
        let mut out = 0.0;
        for _ in 0..2 {
            // Each stage's transconductance at its operating point (the
            // last step's): a stage driven by a large difference between
            // its input and output passes less than in proportion, which
            // is the saturation linearised for this step.
            let gg: [f64; 4] = self.t.map(|t| g * t / (1.0 + g * t));
            let b: [f64; 4] = std::array::from_fn(|i| self.s[i] / (1.0 + g * self.t[i]));
            // The loop's output as a function of its input u:
            // y4 = G u + S, S from the stages' states.
            let s_sum = gg[3] * (gg[2] * (gg[1] * b[0] + b[1]) + b[2]) + b[3];
            let g4 = gg[0] * gg[1] * gg[2] * gg[3];
            let u_lin = (x - k * s_sum) / (1.0 + k * g4);
            // The input transistors saturate.
            let u = soft_clip(drive * u_lin) / drive;
            let mut v_in = u;
            for i in 0..4 {
                let v = (v_in - self.s[i]) * gg[i];
                let y = v + self.s[i];
                self.s[i] = y + v;
                self.t[i] = transconductance(drive * (v_in - y));
                v_in = y;
            }
            out += v_in;
        }
        0.5 * out * f64::from(self.profile.output)
    }
    /// The cutoff (Hz) and amplifier gain `t` s after the onset, `released`
    /// s after the key up (negative while held).
    #[inline]
    pub fn envelopes(&mut self, t: f64, released: f64) -> (f64, f64) {
        let p = self.profile;
        if released >= 0.0 && self.held.is_none() {
            let at = t - released;
            self.held = Some((
                p.filter_env.level(at, -1.0, 0.0),
                p.amp_env.level(at, -1.0, 0.0),
            ));
        }
        let (fh, ah) = self.held.unwrap_or((0.0, 0.0));
        let f = p.filter_env.level(t, released, fh);
        let a = p.amp_env.level(t, released, ah);
        let cutoff = f64::from(p.cutoff) * (f64::from(p.env_octaves) * f).exp2();
        (cutoff, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile(resonance: f32) -> Profile {
        let flat = Adsr {
            attack: 0.0,
            decay: 0.1,
            sustain: 1.0,
            release: 0.1,
        };
        Profile {
            cutoff: 1000.0,
            env_octaves: 0.0,
            resonance,
            drive: 1.0,
            output: 1.0,
            filter_env: flat,
            amp_env: flat,
            glide: 0.0,
            mono: false,
        }
    }
    /// Resonance thins the lows: the ladder's gain at DC is 1 / (1 + k).
    #[test]
    fn resonance_thins_the_lows() {
        for k in [0.0f32, 1.0, 2.0, 3.0] {
            let mut s = State::new(profile(k));
            let mut y = 0.0;
            for _ in 0..48000 {
                y = s.ladder(0.01, 1000.0, 48000.0);
            }
            let want = 0.01 / (1.0 + f64::from(k));
            assert!((y - want).abs() < 0.03 * want, "k {k}: {y} vs {want}");
        }
    }
    /// Past k = 4 the ladder rings on its own at its cutoff, its level held
    /// by the saturation.
    #[test]
    fn it_self_oscillates_at_the_cutoff() {
        let mut s = State::new(profile(4.3));
        let rate = 48000.0;
        let mut y = Vec::new();
        for i in 0..96000 {
            let x = if i == 0 { 0.5 } else { 0.0 };
            y.push(s.ladder(x, 1000.0, rate));
        }
        let tail = &y[48000..];
        let peak = tail.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(peak > 0.05 && peak < 3.0, "peak {peak}");
        // Frequency from zero crossings.
        let crossings = tail
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        let hz = crossings as f64 / (tail.len() as f64 / rate);
        assert!((hz / 1000.0 - 1.0).abs() < 0.05, "{hz} Hz");
    }
    /// The cutoff swept from 20 Hz to 20 kHz and back in 10 ms under a
    /// loud saw at full resonance: always finite and bounded (no blow-up,
    /// no step).
    #[test]
    fn fast_sweeps_stay_clean() {
        let mut s = State::new(profile(4.0));
        let rate = 48000.0;
        let mut worst = 0.0f64;
        for i in 0..48000usize {
            let phase = (i as f64 * 110.0 / rate).fract();
            let x = 2.0 * phase - 1.0;
            let sweep = ((i % 960) as f64 / 960.0 * 2.0 * PI).sin() * 0.5 + 0.5;
            let fc = 20.0 * 1000f64.powf(sweep);
            let y = s.ladder(x, fc, rate);
            assert!(y.is_finite());
            worst = worst.max(y.abs());
        }
        assert!(worst < 4.0, "{worst}");
    }
}
