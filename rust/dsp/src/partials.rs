//! A string as its partials: plucked or bowed, one string or a small
//! section of players, each partial a recursive sine whose frequency and
//! level follow the string's physics at a control rate.
//!
//! **Why partials.** A string's sound is set partial by partial: where it
//! is plucked or bowed (`sin(pi k x)` notches), how wide the finger is (a
//! soft, wide pluck rolls the top off), where the pickup reads it and that
//! a coil hears velocity (`k sin(pi k q)`), how fast each partial dies
//! (`b1 + b3 (2 pi f)^2`, the string's own loss), how much stiffer the
//! string is than an ideal one (`f_k = k f0 sqrt(1 + B k^2)`), how the
//! fretting finger damps it at the key up, and, bowed, how the body's
//! resonances weight each partial as vibrato moves it across them. Every
//! one of those is a law per partial; a bank of recursive oscillators
//! carries them exactly.
//!
//! **Plucked** (`Excitation::Pluck`): a string released from a triangle
//! of width `width` (the finger's contact, fraction of the string) at
//! `position`; mode `k`'s displacement amplitude is
//! `sin(pi k p) sinc(k w) / k^2`; the pickup at `pickup` reads velocity:
//! times `k sin(pi k q)`. Each decays at `b1 + b3 w_k^2`; after the key
//! up at `r1 + r3 w_k^2` (the fretting finger lifting). A finger noise
//! (`noise`) sounds at the pluck, a short low burst.
//!
//! **Bowed** (`Excitation::Bow`): Helmholtz motion, the stick-slip corner
//! running round the string once a period, gives a bridge force whose
//! partial `k` is `sin(pi k beta) / k` (beta the bow's distance from the
//! bridge). The partials rise as the bow takes hold (`attack` s, the
//! upper ones a little later), hold while the key is down, and fade at the
//! release law after it. Each partial is weighted by the body: a sum of
//! resonances (frequency, Q, gain) evaluated at the partial's current
//! frequency, so vibrato swings each partial's level as it crosses them.
//! `players` (1-4) play the same note, each a little out of tune, late and
//! with its own vibrato rate, depth and phase; `noise` is the bow's hiss,
//! louder in the attack (the scratch before Helmholtz motion settles).
//!
//! Every partial's frequency and level is evaluated every
//! [`CONTROL_FRAMES`] frames and its level glides linearly in between;
//! partials above 0.45 of the sample rate are silent. Seeded from the
//! note (onset frame and key): a render repeats exactly, and every note
//! differs. No allocation: banks are prepared once per voice slot.
use std::f64::consts::{PI, TAU};

/// Most partials per player.
pub const MAX_PARTIALS: usize = 128;
/// Partials above this (Hz) are not played: past what a pickup, a body or
/// an ear takes from a string.
pub const TOP_HZ: f64 = 16000.0;
/// Most players in a section.
pub const MAX_PLAYERS: usize = 4;
/// Most body resonances.
pub const MAX_RESONANCES: usize = 8;
/// How fast the frets' brightening falls (s, to 1/e).
const FRET_SECONDS: f64 = 0.015;
/// Frames between evaluations of the laws.
pub const CONTROL_FRAMES: u32 = 32;
const SLOTS: usize = MAX_PARTIALS * MAX_PLAYERS;

/// How the string is set going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Excitation {
    /// Plucked by a finger: where (fraction from the bridge), how wide.
    Pluck { position: f32, width: f32 },
    /// Bowed: the bow's distance from the bridge (fraction) and how long
    /// the Helmholtz motion takes to build (s).
    Bow { position: f32, attack: f32 },
}

/// One body resonance: frequency (Hz), Q, gain (linear, at its peak).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Resonance {
    pub hz: f32,
    pub q: f32,
    pub gain: f32,
}

/// A string voice's construction data (evaluated at the note's start).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub excitation: Excitation,
    /// Partials per player (1..=MAX_PARTIALS).
    pub partials: usize,
    /// Output level.
    pub level: f32,
    /// Inharmonicity B.
    pub stiffness: f32,
    /// Loss while held (pluck): b1 1/s, b3 s (amplitude rates).
    pub loss: [f32; 2],
    /// Loss after the key up: r1 1/s, r3 s.
    pub release: [f32; 2],
    /// The pickup's position (fraction from the bridge); `None`: no pickup
    /// (the partials as the string's force on the bridge).
    pub pickup: Option<f32>,
    /// The body (bowed): resonances; `count` 0 is none (flat).
    pub body: [Resonance; MAX_RESONANCES],
    pub body_count: usize,
    /// Pocket Bass reciprocal bridge strength. Zero bypasses.
    pub pluck_body: f32,
    /// The section: players, their spread in cents, onset spread (s).
    pub players: usize,
    pub detune: f32,
    pub stagger: f32,
    /// Vibrato: rate (Hz), depth (cents), and how far it builds in (s).
    pub vibrato: [f32; 3],
    /// Noise level (finger noise or bow hiss) and its centre (Hz).
    pub noise: [f32; 2],
    /// Tension modulation: the pitch at the pluck, cents above the note,
    /// and the seconds it takes to fall by 1/e (a string plucked hard is
    /// stretched by its own swing and sounds sharp until the swing dies).
    pub glide: [f32; 2],
    /// The pluck's release (s): the finger or thumb lets the string go
    /// over this time, every partial rising with it (0: at once).
    pub onset: f32,
    /// The string against the frets at a firm pluck: a string slapping the
    /// frets is clipped, which adds to its own upper harmonics (not noise:
    /// on CC0 Swagbass f the 1.5-6 kHz energy at 5-25 ms is 60-95 % at the
    /// string's harmonics). Partial k from `fret[1]` to eight times it gains
    /// `fret[0] / k^2` (a clipped pluck's own fall, relative to the loudest
    /// partial), falling over FRET_SECONDS.
    pub fret: [f32; 2],
}
impl Profile {
    pub fn valid(&self) -> bool {
        let f = |x: f32| x.is_finite();
        let exc = match self.excitation {
            Excitation::Pluck { position, width } => {
                (0.0..=0.5).contains(&position) && (0.0..=0.5).contains(&width)
            }
            Excitation::Bow { position, attack } => {
                (0.0..=0.5).contains(&position) && f(attack) && attack >= 0.0
            }
        };
        exc && (1..=MAX_PARTIALS).contains(&self.partials)
            && (1..=MAX_PLAYERS).contains(&self.players)
            && self.body_count <= MAX_RESONANCES
            && (0.0..=1.0).contains(&self.pluck_body)
            && [self.level, self.stiffness, self.detune, self.stagger]
                .into_iter()
                .chain(self.loss)
                .chain(self.release)
                .chain(self.vibrato)
                .chain(self.noise)
                .chain(self.glide)
                .chain([self.onset])
                .chain(self.fret)
                .all(|x| f(x) && x >= 0.0)
            && self.pickup.is_none_or(|q| (0.0..=0.5).contains(&q))
            && self.body[..self.body_count]
                .iter()
                .all(|r| f(r.hz) && r.hz > 0.0 && f(r.q) && r.q > 0.0 && f(r.gain) && r.gain >= 0.0)
    }
    /// Partial `k`'s (1-based) level before loss and body, for player 0.
    fn amplitude(&self, k: usize) -> f64 {
        let kf = k as f64;
        let a = match self.excitation {
            Excitation::Pluck { position, width } => {
                let p = f64::from(position);
                let w = f64::from(width);
                let x = PI * kf * w;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                (PI * kf * p).sin() * sinc / (kf * kf)
            }
            Excitation::Bow { position, .. } => (PI * kf * f64::from(position)).sin() / kf,
        };
        match self.pickup {
            // A coil reads velocity: partial k arrives k times stronger.
            Some(q) => a * kf * (PI * kf * f64::from(q)).sin(),
            None => a,
        }
    }
    /// The body's gain at `hz`: the resonances' sum (each a second-order
    /// peak), 1 with no body.
    fn body_gain(&self, hz: f64) -> f64 {
        if self.body_count == 0 {
            return 1.0;
        }
        let mut g = 0.0;
        for r in &self.body[..self.body_count] {
            let x = hz / f64::from(r.hz);
            let q = f64::from(r.q);
            // |H| of a band-pass resonance normalised to its peak.
            let d = q * (x - 1.0 / x);
            g += f64::from(r.gain) / (1.0 + d * d).sqrt();
        }
        g
    }
}

// The first twelve partials may exchange energy at the bridge with three
// damped body modes. The oscillator phases still run at audio rate. Only
// these slow complex envelopes need the 32-frame control clock.
const LOW: usize = 12;
// (Hz, amplitude loss per second, exchange rate per second, interaction width Hz).
// Body resonances tuned for Pocket Bass.
const WOOD: [(f64, f64, f64, f64); 3] = [
    (117.0, 54.0, 33.0, 44.0),
    (237.0, 82.0, 48.0, 67.0),
    (455.0, 124.0, 76.0, 98.0),
];

#[derive(Clone, Copy, Debug, Default)]
struct Motion {
    x: f64,
    y: f64,
}
impl Motion {
    fn product(self, rhs: Self) -> Self {
        Self {
            x: self.x * rhs.x - self.y * rhs.y,
            y: self.y * rhs.x + self.x * rhs.y,
        }
    }
    fn scale(self, gain: f64) -> Self {
        Self {
            x: gain * self.x,
            y: gain * self.y,
        }
    }
}

/// A symmetric passive two-port in energy-normalized coordinates. The
/// Cayley step has c²+s²=1. Each oscillator sees the other's quadrature
/// with the same coefficient, so the sum of their squared radii is fixed.
fn exchange(string: &mut Motion, wood: &mut Motion, angle: f64) {
    let q = 0.5 * angle;
    let s = angle / (1.0 + q * q);
    let c = 1.0 - s * q;
    let (u, v) = (*string, *wood);
    *string = Motion {
        x: c * u.x - s * v.y,
        y: c * u.y + s * v.x,
    };
    *wood = Motion {
        x: c * v.x - s * u.y,
        y: c * v.y + s * u.x,
    };
}

#[derive(Clone, Debug, Default)]
struct Bridge {
    count: usize,
    // String amplitudes in the frame of the existing audio oscillators.
    string: [Motion; LOW],
    pickup: [f64; LOW],
    // Body motion in the stationary frame, shared across the partials of one note.
    wood: [Motion; 3],
    decay_turn: [Motion; 3],
    quad: [f32; LOW],
    quad_step: [f32; LOW],
    dt: f64,
    strength: f64,
    advanced: bool,
}
impl Bridge {
    fn start(&mut self, p: &Profile, rate: f64, hz: f64, count: usize, norm: f64) {
        self.count = 0;
        if p.pluck_body == 0.0
            || p.players != 1
            || !matches!(p.excitation, Excitation::Pluck { .. })
            || rate < 32000.0
        {
            return;
        }
        // Keep the bridge coordinates below the control-rate Nyquist.
        let dt = f64::from(CONTROL_FRAMES) / rate;
        let bound = (0.46 / dt).min(665.0);
        let count = (1..=count.min(LOW))
            .take_while(|&i| {
                let k = i as f64;
                hz * k * (1.0 + f64::from(p.stiffness) * k * k).sqrt() < bound
            })
            .count();
        if count == 0 {
            return;
        }
        *self = Self {
            count,
            dt,
            strength: f64::from(p.pluck_body),
            ..Self::default()
        };
        let mut bare = *p;
        bare.pickup = None;
        for i in 0..count {
            // Velocity amplitudes before pickup weighting. A node at the
            // pickup is not a node at the bridge.
            let k = (i + 1) as f64;
            self.string[i].x = norm * k * bare.amplitude(i + 1);
            self.pickup[i] = p.pickup.map_or(1.0 / k, |q| (PI * k * f64::from(q)).sin());
        }
        for (turn, (freq, loss, _, _)) in self.decay_turn.iter_mut().zip(WOOD) {
            let (y, x) = (TAU * freq * dt).sin_cos();
            *turn = Motion { x, y }.scale((-loss * dt).exp());
        }
    }

    fn advance(&mut self) {
        for (mode, turn) in self.wood.iter_mut().zip(self.decay_turn) {
            *mode = mode.product(turn);
        }
    }
    fn couple(&mut self, k: usize, hz: f64, phase: Motion, loss: f64) {
        let phase = phase.scale(1.0 / (phase.x * phase.x + phase.y * phase.y).sqrt());
        let mut u = self.string[k].product(phase).scale((-loss * self.dt).exp());
        // Preserve the fundamental's weight. Taper the interaction as
        // bending moves a partial away from the nearest resonance.
        let fundamental = if k == 0 { 0.20 } else { 1.0 };
        let band = ((0.49 - hz * self.dt) * 16.0).clamp(0.0, 1.0);
        let step = self.dt * self.strength * fundamental * band;
        for (v, (f, _, rate, width)) in self.wood.iter_mut().zip(WOOD) {
            let d = (hz - f) / width;
            if d.abs() < 1.0 {
                let w = 1.0 - d * d;
                exchange(&mut u, v, step * rate * w * w);
            }
        }
        self.string[k] = u.product(Motion {
            x: phase.x,
            y: -phase.y,
        });
    }
}

/// One voice slot's bank.
#[derive(Clone, Debug)]
pub struct Bank {
    bridge: Bridge,
    profile: Option<Profile>,
    hz: f64,
    rate: f64,
    start: f64,
    released: Option<f64>,
    seed: u32,
    /// Per slot: oscillator state, rotation, level and its glide.
    re: [f32; SLOTS],
    im: [f32; SLOTS],
    cos: [f32; SLOTS],
    sin: [f32; SLOTS],
    gain: [f32; SLOTS],
    step: [f32; SLOTS],
    base: [f32; MAX_PARTIALS],
    /// Per player: cents offset, onset delay, vibrato rate, depth, phase.
    player: [[f32; 5]; MAX_PLAYERS],
    /// The noise's one-pole band-pass state and the bow noise's level.
    noise_state: [f32; 2],
    noise_level: f32,
    noise_step: f32,
    bend: f32,
    countdown: u32,
    /// Partials played this note (under TOP_HZ and the rate's limit).
    count: usize,
}
impl Bank {
    pub fn new(rate: f64) -> Self {
        Self {
            profile: None,
            bridge: Bridge::default(),
            hz: 0.0,
            rate,
            start: 0.0,
            released: None,
            seed: 1,
            re: [0.0; SLOTS],
            im: [0.0; SLOTS],
            cos: [1.0; SLOTS],
            sin: [0.0; SLOTS],
            gain: [0.0; SLOTS],
            step: [0.0; SLOTS],
            base: [0.0; MAX_PARTIALS],
            player: [[0.0; 5]; MAX_PLAYERS],
            noise_state: [0.0; 2],
            noise_level: 0.0,
            noise_step: 0.0,
            bend: 0.0,
            countdown: 0,
            count: 0,
        }
    }
    /// Start a note: `hz` its fundamental, `start` its onset (engine s).
    pub fn start(&mut self, profile: Profile, hz: f64, start: f64) {
        self.profile = Some(profile);
        self.hz = hz;
        self.start = start;
        self.released = None;
        self.bend = 0.0;
        self.countdown = 0;
        self.noise_state = [0.0; 2];
        self.noise_level = 0.0;
        self.noise_step = 0.0;
        let mut seed = ((start * self.rate) as u64 as u32).wrapping_mul(0x9E37_79B9)
            ^ ((hz * 16.0) as u32).wrapping_mul(0x85EB_CA6B)
            ^ 0x6A09_E667;
        if seed == 0 {
            seed = 1;
        }
        self.seed = seed;
        // The partials played: up to the profile's count, under TOP_HZ and
        // 0.45 of the rate (a semitone of bend and the glide's headroom).
        let top = TOP_HZ.min(0.45 * self.rate) / 1.1;
        self.count = (1..=profile.partials)
            .take_while(|&k| {
                let kf = k as f64;
                hz * kf * (1.0 + f64::from(profile.stiffness) * kf * kf).sqrt() < top
            })
            .count()
            .max(1);
        // Normalise so the loudest partial of player 0 is 1.
        let mut peak = 0.0f64;
        for k in 0..profile.partials {
            let a = profile.amplitude(k + 1);
            self.base[k] = a as f32;
            peak = peak.max(a.abs());
        }
        let norm = if peak > 0.0 { 1.0 / peak } else { 0.0 };
        self.bridge.start(&profile, self.rate, hz, self.count, norm);
        for b in &mut self.base[..profile.partials] {
            *b = (f64::from(*b) * norm) as f32;
        }
        for j in 0..profile.players {
            let u = [
                self.uniform(),
                self.uniform(),
                self.uniform(),
                self.uniform(),
                self.uniform(),
            ];
            self.player[j] = if j == 0 && profile.players == 1 {
                [0.0, 0.0, profile.vibrato[0], profile.vibrato[1], u[4]]
            } else {
                [
                    profile.detune * (2.0 * u[0] - 1.0),
                    profile.stagger * u[1],
                    profile.vibrato[0] * (0.85 + 0.3 * u[2]),
                    profile.vibrato[1] * (0.7 + 0.6 * u[3]),
                    u[4],
                ]
            };
            for k in 0..profile.partials {
                // Each partial at its own phase (a plucked string's partials
                // all start from rest: sine phase 0 is the struck shape).
                let s = j * MAX_PARTIALS + k;
                let ph = match profile.excitation {
                    Excitation::Pluck { .. } => 0.0,
                    Excitation::Bow { .. } => f64::from(self.uniform()) * TAU,
                };
                self.re[s] = ph.cos() as f32;
                self.im[s] = ph.sin() as f32;
                self.gain[s] = 0.0;
                self.step[s] = 0.0;
            }
        }
    }
    /// The key went up at `at` (engine seconds).
    pub fn release(&mut self, at: f64) {
        if self.released.is_none() {
            self.released = Some(at);
        }
    }
    pub fn set_bend(&mut self, semitones: f32) {
        self.bend = semitones;
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn render_cost(&self) -> u16 {
        self.profile
            .map_or(1, |p| (2 + (p.players * self.count).div_ceil(4)) as u16)
    }
    pub fn active(&self) -> bool {
        self.profile.is_some()
    }
    pub fn stop(&mut self) {
        self.profile = None;
    }
    #[inline]
    fn uniform(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x as f32 / u32::MAX as f32
    }
    /// Update both quadratures of the coupled partials. The pickup reads
    /// string motion only. There is no separate body tone added to output.
    fn bridge_control(&mut self, p: &Profile, scale: f64, local: f64, at: f64) {
        let b = &mut self.bridge;
        let release = self
            .released
            .map_or(0.0, |r| ((at - r) / b.dt).clamp(0.0, 1.0));
        let rise = if p.onset > 0.0 {
            let x = (local / f64::from(p.onset)).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        } else {
            1.0
        };
        let n = CONTROL_FRAMES as f32;
        if b.advanced {
            b.advance();
        }
        for i in 0..b.count {
            let k = (i + 1) as f64;
            let f = self.hz * k * (1.0 + f64::from(p.stiffness) * k * k).sqrt() * scale;
            let w = TAU * f;
            let (sine, cosine) = (w / self.rate).sin_cos();
            self.cos[i] = cosine as f32;
            self.sin[i] = sine as f32;
            let rho = f64::from(p.release[0]) + f64::from(p.release[1]) * w * w;
            if b.advanced {
                let sigma = f64::from(p.loss[0]) + f64::from(p.loss[1]) * w * w;
                let phase = Motion {
                    x: f64::from(self.re[i]),
                    y: f64::from(self.im[i]),
                };
                b.couple(i, f, phase, sigma + release * rho);
            }
            let mut target = b.string[i].scale(b.pickup[i] * rise);
            // The existing short, separate fret collision is not a force
            // on the bridge.
            if p.fret[0] > 0.0 {
                let x = f / f64::from(p.fret[1]).max(1.0);
                let top = 1.0 / (1.0 + x * x / 64.0);
                let lift = self.released.map_or(0.0, |r| (at - r).max(0.0));
                target.x += f64::from(p.fret[0]) * x * x / (1.0 + x * x) * top / (k * k)
                    * (-local / FRET_SECONDS - lift * rho).exp();
            }
            let level = if f >= 0.45 * self.rate || local < 0.0 {
                0.0
            } else {
                f64::from(p.level)
            };
            self.step[i] = ((level * target.x) as f32 - self.gain[i]) / n;
            b.quad_step[i] = ((level * target.y) as f32 - b.quad[i]) / n;
        }
        b.advanced = true;
    }

    /// Evaluate the laws at `t` (engine seconds) and set every partial's
    /// rotation and level glide for the next block.
    fn control(&mut self, t: f64) {
        let Some(p) = self.profile else { return };
        let elapsed = t - self.start;
        let nyquist = 0.45 * self.rate;
        let n = CONTROL_FRAMES as f32;
        for j in 0..p.players {
            let [cents, delay, vrate, vdepth, vphase] = self.player[j];
            let local = elapsed - f64::from(delay);
            // Vibrato builds in over vibrato[2] seconds.
            let build = if p.vibrato[2] > 0.0 {
                (local / f64::from(p.vibrato[2])).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let vib = f64::from(vdepth)
                * build
                * (TAU * (f64::from(vrate) * local + f64::from(vphase))).sin();
            let glide = if p.glide[1] > 0.0 && local > 0.0 {
                f64::from(p.glide[0]) * (-local / f64::from(p.glide[1])).exp()
            } else {
                0.0
            };
            let scale =
                ((f64::from(cents) + vib + glide + 100.0 * f64::from(self.bend)) / 1200.0).exp2();
            if self.bridge.count != 0 {
                self.bridge_control(&p, scale, local, t);
            }
            for k in self.bridge.count..self.count {
                let s = j * MAX_PARTIALS + k;
                let kf = (k + 1) as f64;
                let f = self.hz * kf * (1.0 + f64::from(p.stiffness) * kf * kf).sqrt() * scale;
                let w = TAU * f;
                let rot = w / self.rate;
                self.cos[s] = rot.cos() as f32;
                self.sin[s] = rot.sin() as f32;
                let mut g = if f >= nyquist || local < 0.0 {
                    0.0
                } else {
                    f64::from(self.base[k])
                };
                if g != 0.0 {
                    g *= match p.excitation {
                        Excitation::Pluck { .. } => {
                            let sigma = f64::from(p.loss[0]) + f64::from(p.loss[1]) * w * w;
                            // The finger lets go over `onset`.
                            let rise = if p.onset > 0.0 {
                                let x = (local / f64::from(p.onset)).clamp(0.0, 1.0);
                                x * x * (3.0 - 2.0 * x)
                            } else {
                                1.0
                            };
                            (-sigma * local).exp() * rise
                        }
                        Excitation::Bow { attack, .. } => {
                            // The bow takes hold; the upper partials a
                            // little after the lower ones.
                            let tau = f64::from(attack) * (1.0 + 0.04 * kf);
                            let rise = if tau > 0.0 {
                                1.0 - (-local / tau).exp()
                            } else {
                                1.0
                            };
                            rise * p.body_gain(f)
                        }
                    };
                    // The frets: a string slapping them is clipped, which
                    // adds to its own upper harmonics (as a plucked
                    // shape's, falling as 1/k^2) above `fret[1]`, for a moment.
                    if p.fret[0] > 0.0 && local >= 0.0 {
                        if let Excitation::Pluck { .. } = p.excitation {
                            let x = f / f64::from(p.fret[1]).max(1.0);
                            // A band from `fret[1]` to eight times it (the
                            // contact is not a perfect clip).
                            let top = 1.0 / (1.0 + (x / 8.0) * (x / 8.0));
                            g += f64::from(p.fret[0]) * x * x / (1.0 + x * x) * top / (kf * kf)
                                * (-local / FRET_SECONDS).exp();
                        }
                    }
                    if let Some(r) = self.released {
                        let since = (t - r).max(0.0);
                        let rho = f64::from(p.release[0]) + f64::from(p.release[1]) * w * w;
                        g *= (-rho * since).exp();
                    }
                }
                let target = (g * f64::from(p.level) / p.players as f64) as f32;
                self.step[s] = (target - self.gain[s]) / n;
            }
        }
        // The noise: the finger's (a short burst at the pluck) or the bow's
        // (louder while it takes hold, then a steady hiss while held).
        let target = match p.excitation {
            Excitation::Pluck { .. } => {
                if elapsed < 0.0 {
                    0.0
                } else {
                    p.noise[0] * (-elapsed / 0.012).exp() as f32
                }
            }
            Excitation::Bow { attack, .. } => {
                let a = f64::from(attack).max(0.005);
                let scratch = 3.0 * (-elapsed.max(0.0) / a).exp();
                let held = match self.released {
                    Some(r) => (-(t - r).max(0.0) / 0.05).exp(),
                    None => 1.0,
                };
                if elapsed < 0.0 {
                    0.0
                } else {
                    p.noise[0] * ((1.0 + scratch) * held) as f32
                }
            }
        };
        self.noise_step = (target - self.noise_level) / n;
    }
    /// The next frame at engine time `t`.
    #[inline]
    pub fn sample(&mut self, t: f64) -> f32 {
        let Some(p) = self.profile else { return 0.0 };
        if self.countdown == 0 {
            self.control(t);
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let mut sum = 0.0f32;
        for j in 0..p.players {
            let base = j * MAX_PARTIALS;
            for s in base..base + self.count {
                let (re, im) = (self.re[s], self.im[s]);
                let (c, sn) = (self.cos[s], self.sin[s]);
                self.re[s] = re * c - im * sn;
                self.im[s] = re * sn + im * c;
                self.gain[s] += self.step[s];
                sum += self.gain[s] * self.im[s];
            }
        }
        for i in 0..self.bridge.count {
            self.bridge.quad[i] += self.bridge.quad_step[i];
            sum += self.bridge.quad[i] * self.re[i];
        }
        // Renormalise the oscillators' radius once a block (drift of a
        // rotation in single precision).
        if self.countdown == 0 {
            for j in 0..p.players {
                let base = j * MAX_PARTIALS;
                for s in base..base + self.count {
                    let r = (self.re[s] * self.re[s] + self.im[s] * self.im[s]).sqrt();
                    if r > 0.0 {
                        self.re[s] /= r;
                        self.im[s] /= r;
                    }
                }
            }
        }
        self.noise_level += self.noise_step;
        if self.noise_level > 0.0 {
            // A two-pole band round the noise's centre.
            let white = 2.0 * self.uniform() - 1.0;
            let a = (TAU * f64::from(p.noise[1]) / self.rate).min(1.0) as f32;
            self.noise_state[0] += a * (white - self.noise_state[0]);
            self.noise_state[1] += a * (self.noise_state[0] - self.noise_state[1]);
            let band = self.noise_state[0] - self.noise_state[1];
            sum += band * self.noise_level;
        }
        sum
    }
}

/// One bank per voice slot, built before rendering.
pub struct Pool {
    pub banks: Box<[Bank]>,
}
impl Pool {
    pub fn new(rate: f64, slots: usize) -> Self {
        Self {
            banks: (0..slots).map(|_| Bank::new(rate)).collect(),
        }
    }
}

#[cfg(test)]
mod bridge_tests {
    use super::*;

    fn power(z: Motion) -> f64 {
        z.x * z.x + z.y * z.y
    }

    fn pluck(depth: f32) -> Profile {
        Profile {
            excitation: Excitation::Pluck {
                position: 0.246,
                width: 0.051,
            },
            partials: 72,
            level: 0.4,
            stiffness: 0.00026,
            loss: [3.12, 0.00000058],
            release: [41.0, 0.00000018],
            pickup: Some(0.176),
            body: [Resonance::default(); MAX_RESONANCES],
            body_count: 0,
            pluck_body: depth,
            players: 1,
            detune: 0.0,
            stagger: 0.0,
            vibrato: [0.0; 3],
            noise: [0.0; 2],
            glide: [19.0, 0.04],
            onset: 0.013,
            fret: [2.0, 795.0],
        }
    }

    #[test]
    fn reciprocal_transfer_preserves_power_before_damping() {
        let mut string = Motion { x: 1.0, y: 0.0 };
        let mut wood = Motion::default();
        let mut returned = false;
        for _ in 0..4096 {
            let before = power(string);
            exchange(&mut string, &mut wood, 0.023);
            assert!((power(string) + power(wood) - 1.0).abs() < 1e-11);
            returned |= before < 0.25 && power(string) > before;
        }
        assert!(returned);
    }

    #[test]
    fn the_body_alone_can_set_the_string_in_motion() {
        let mut b = Bridge::default();
        b.start(&pluck(0.6), 48000.0, 58.5, 72, 1.0);
        b.string.fill(Motion::default());
        b.wood[0].x = 1.0;
        b.advance();
        b.couple(1, 117.0, Motion { x: 0.0, y: 1.0 }, 3.0);
        assert!(power(b.string[1]) > 0.0001);
        assert!(power(b.wood[0]) + power(b.string[1]) < 1.0);
        assert_eq!(power(b.wood[1]) + power(b.wood[2]), 0.0);
    }

    #[test]
    fn coupled_low_pluck_changes_tone_and_dies_after_lift() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut direct = Bank::new(rate);
            let mut coupled = Bank::new(rate);
            direct.start(pluck(0.0), 58.27, 0.0);
            coupled.start(pluck(0.59), 58.27, 0.0);
            assert_eq!(direct.bridge.count, 0);
            let mut last = f64::INFINITY;
            let (mut reference, mut delta, mut tail) = (0.0, 0.0, 0.0);
            let end = rate as usize;
            for frame in 0..end {
                let t = frame as f64 / rate;
                if frame == end / 2 {
                    direct.release(t);
                    coupled.release(t);
                }
                let a = f64::from(direct.sample(t));
                let b = f64::from(coupled.sample(t));
                if frame.is_multiple_of(CONTROL_FRAMES as usize) {
                    let energy: f64 = coupled
                        .bridge
                        .wood
                        .iter()
                        .chain(&coupled.bridge.string)
                        .copied()
                        .map(power)
                        .sum();
                    assert!(energy <= last + 1e-11);
                    last = energy;
                }
                if (0.06..0.45).contains(&t) {
                    reference += a * a;
                    delta += (a - b) * (a - b);
                }
                if t > 0.90 {
                    tail += b * b;
                }
            }
            assert!(
                reference > 0.0 && delta > 0.01 * reference,
                "rate {rate}: {delta}/{reference}"
            );
            assert!(tail < 1e-8 * reference, "rate {rate}: {tail}/{reference}");
        }
    }

    #[test]
    fn reusing_an_interacting_slot_for_stock_is_an_exact_bypass() {
        let mut reused = Bank::new(48000.0);
        reused.start(pluck(1.0), 55.0, 0.0);
        for n in 0..2139 {
            reused.sample(n as f64 / 48000.0);
        }
        assert!(power(reused.bridge.wood[0]) > 0.0);
        let mut clean = Bank::new(48000.0);
        for bank in [&mut reused, &mut clean] {
            bank.start(pluck(0.0), 73.42, 0.1);
            assert_eq!(bank.bridge.count, 0);
        }
        for n in 0..4800 {
            let t = 0.1 + n as f64 / 48000.0;
            assert_eq!(clean.sample(t).to_bits(), reused.sample(t).to_bits());
        }
    }
}
