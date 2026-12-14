//! A bowed string section: each player's string driven by the stick-slip
//! of a bow, through an instrument body (docs/instruments/strings.md).
//!
//! **The string** is a digital waveguide (McIntyre, Schumacher & Woodhouse
//! 1983; Smith 1986): velocity waves travel from the bow to the bridge and
//! back (`position` of the period, the bridge side) and from the bow to
//! the finger and back (the rest), each inverted at its end; the bridge
//! loses a little of every wave (`loss`) and its high frequencies more (a
//! one-pole low-pass at `brightness` Hz), the finger a third as much. The
//! finger's line is read at a fractional delay (third-order Lagrange), so
//! vibrato and glide move it smoothly; the low-pass's phase delay at the
//! note is taken off so the string plays in tune.
//!
//! **The bow** meets the string at one point. Each sample the two arriving
//! waves give the velocity the string would have there without the bow;
//! the bow either holds the string to its own velocity (sticking, while
//! the force that needs stays under static friction) or the string slips
//! under it against kinetic friction, the friction coefficient falling
//! hyperbolically with the slip velocity (`mu_s` 0.8 to `mu_d` 0.3 over
//! `v0` 0.1 m/s, rosin's curve). The slipping velocity is a root of a
//! quadratic (no iteration). A sticking string breaks away only past
//! static friction; a slipping one goes on slipping while a slip velocity
//! balances the friction (the root nearest its last slip: the hysteresis
//! of Friedlander's construction, which is also what flattens a hard-bowed
//! note a few cents) and sticks again when none does.
//! What the string does is not prescribed: with a steady bow it settles
//! into Helmholtz motion (one stick and one slip per period), and on the
//! way, or with the force out of range, it scratches, double-slips or
//! whistles, as a real string does.
//!
//! **The force** is set where a player keeps it, inside Schelleng's range
//! for the bow's speed and position: the maximum (above it the bow cannot
//! let go, raucous) `v / (beta dmu)` and the minimum (under it the string
//! slips twice a period, surface sound) `v (1 - r) / (8 beta^2 dmu)` in the
//! junction's velocity units (Schelleng 1973; Cremer, "The Physics of the
//! Violin", ch. 4), `r` the bridge's reflection. The model's own minimum is
//! higher than the formula's, since its string loses its high frequencies
//! too: measured (one slip a period at every pressure, from 65 Hz to
//! 1760 Hz at bow positions 0.08 and 0.1), it is `MIN_FORCE` (12) times
//! the formula's. `pressure` 0..1 places the force between the two on a
//! log scale (0.27 to 0.67 of the way), so every setting is playable and 0
//! is near the floor (airy, flautando) and 1 high (pressed, gritty). A start can push harder than it
//! settles (`bite`: the force times `bite` at the onset, back to 1 over
//! the attack), which is how a player gets a quick, clean catch.
//!
//! **The bow's speed** rises from rest over `attack` (a smooth ramp), wavers
//! a few percent at under a hertz (an arm, not a motor), and, every
//! `bow_change` seconds, turns round: through zero over 60 ms and back up
//! in the other direction, so the string loses and retakes its motion as
//! at a real bow change. At the key up it falls to rest over `release` and
//! the bow comes off; the string rings on and dies by its own loss.
//!
//! **The section**: up to four players per note, each its own string
//! (detuned up to `detune` cents, starting up to `stagger` s late, its own
//! vibrato rate, depth and phase, coming in after `vibrato` delay, its own
//! speed and force within 10 and 15 %, its own bow changes). Even players
//! play into the left body, odd into the right: two bodies whose modes are
//! the same family drawn differently, the section's width.
//!
//! **The bodies**: each a parallel bank of two-pole resonators driven by
//! the bridge: the violin's signature modes (A0 275 Hz Q 15, CBR 405, B1-
//! 470 and B1+ 540 Hz, Q 30; Jansson 2002, Bissinger 2008) and sixteen
//! more from 650 Hz to 6 kHz on a log scale (Q 25, each moved up to 4 %
//! and +-4 dB, seeded per side), shaped by the bridge hill (+6 dB about
//! 2.5 kHz, falling 12 dB/octave above 4 kHz); plus a little of the
//! bridge's own motion over the A0 high-pass. `body` scales every
//! frequency (1 a violin, about 0.85 a viola, 0.45 a cello, 0.33 a bass),
//! so a note's fundamental under the body's air mode comes out weak, as it
//! does from a real instrument.
//!
//! Everything a note needs is sized in [`Pool::new`] (ordinary thread);
//! starting, playing and releasing a section allocates nothing.
use std::f64::consts::{PI, TAU};

/// Players per note.
pub const MAX_PLAYERS: usize = 4;
/// Resonators per body.
pub const BODY_MODES: usize = 20;
/// The lowest fundamental a string holds (Hz).
pub const LOWEST_HZ: f64 = 25.0;
/// Rosin's friction: static, kinetic, and the slip velocity (m/s) over
/// which it falls.
const MU_S: f64 = 0.8;
const MU_D: f64 = 0.3;
const V0: f64 = 0.1;
/// Frames between control updates (speeds, forces, delays; ramped).
const CONTROL: u32 = 16;
/// Seconds for the bow to turn round at a bow change.
const TURN: f64 = 0.06;
/// The model's minimum bow force over Schelleng's formula with the
/// bridge's loss alone.
const MIN_FORCE: f64 = 12.0;
/// The share of the settled force the bow holds the string with from
/// the first moment.
const GRIP: f64 = 0.15;
/// The bridge corner's power of the bow's relative force, and the
/// minimum force's power of the corner's change (measured:
/// `the_force_range_is_playable`).
const CORNER_POWER: f64 = 0.5;
const MIN_POWER: f64 = 1.0;
/// The upper body modes' Q (overlapping, as a violin's are above 1 kHz)
/// and the bridge's direct share.
const BODY_Q: f64 = 14.0;
const DIRECT: f64 = 0.25;
/// The friction's noise while slipping over its noise while gripping.
const SLIP_NOISE: f64 = 2.0;
/// Contact points across a bow of width, and the most samples between two.
pub const POINTS: usize = 3;
const GAP_MAX: usize = 32;
/// The hair's give: samples it takes to pass the friction's change to the
/// string at a force of HAIR_FORCE (velocity units), inversely with the
/// force (measured against the recordings' brightening with dynamics).
const HAIR_SAMPLES: f64 = 3.0;
const HAIR_FORCE: f64 = 2.0;
/// The share of the hair's delay the loop is shortened by (measured: in
/// tune at every pressure and register, `it_plays_in_tune_and_flattens`).
const HAIR_LAG: f64 = 0.4;
/// The section's width: the two bodies' difference against their sum.
const WIDTH: f64 = 0.4;
/// Strings shorter than this (samples per period) run at twice the rate,
/// under half of it at four times.
const OVERSAMPLE_BELOW: f64 = 96.0;

/// Live values for a held note (the player moved the pad): which fields
/// (`mask`, the `LIVE_*` bits) and their new values, glided to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    pub mask: u8,
    pub speed: f32,
    pub pressure: f32,
    pub position: f32,
}
pub const LIVE_SPEED: u8 = 1;
pub const LIVE_PRESSURE: u8 = 2;
pub const LIVE_POSITION: u8 = 4;

/// A section's note (evaluated at its start).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Profile {
    /// Players, 1..=4.
    pub players: usize,
    /// The bow's distance from the bridge, a fraction of the string.
    pub position: f32,
    /// The force within Schelleng's range, 0..1.
    pub pressure: f32,
    /// The bow's speed (m/s).
    pub speed: f32,
    /// Seconds for the bow to reach its speed.
    pub attack: f32,
    /// The force at the onset, times the settled force (>= 1).
    pub bite: f32,
    /// How much later than the bow's speed its force arrives, in attacks
    /// (0: together). A soft player draws the bow before leaning on it.
    pub settle: f32,
    /// Seconds for the bow to stop at the key up.
    pub release: f32,
    /// Vibrato rate (Hz), depth (cents), delay (s).
    pub vibrato: [f32; 3],
    /// Players' tuning spread (cents) and onset spread (s).
    pub detune: f32,
    pub stagger: f32,
    /// The bow hair's roughness: the force's noise, a fraction of it.
    pub noise: f32,
    /// The bridge's low-pass corner (harmonics of the note) and its loss
    /// per reflection.
    pub brightness: f32,
    pub loss: f32,
    /// The body's size (a frequency scale; 1 a violin).
    pub body: f32,
    /// Seconds per bow stroke (0: one stroke).
    pub bow_change: f32,
    /// Output gain.
    pub level: f32,
    /// The bow's width, a fraction of the string (0: a point): the hair
    /// meets the string at `POINTS` places across it, each with its share
    /// of the force.
    pub width: f32,
}
impl Profile {
    pub fn valid(&self) -> bool {
        let finite = [
            self.position,
            self.pressure,
            self.speed,
            self.attack,
            self.bite,
            self.settle,
            self.release,
            self.vibrato[0],
            self.vibrato[1],
            self.vibrato[2],
            self.detune,
            self.stagger,
            self.noise,
            self.brightness,
            self.loss,
            self.body,
            self.bow_change,
            self.level,
            self.width,
        ]
        .iter()
        .all(|v| v.is_finite());
        finite
            && (1..=MAX_PLAYERS).contains(&self.players)
            && (0.01..=0.45).contains(&self.position)
            && (0.0..=1.0).contains(&self.pressure)
            && self.speed > 0.0
            && self.attack >= 0.0
            && self.bite >= 1.0
            && self.settle >= 0.0
            && self.release >= 0.0
            && self.vibrato.iter().all(|v| *v >= 0.0)
            && self.detune >= 0.0
            && self.stagger >= 0.0
            && (0.0..=1.0).contains(&self.noise)
            && self.brightness > 0.0
            && (0.0..0.5).contains(&self.loss)
            && self.body > 0.0
            && self.bow_change >= 0.0
            && self.level >= 0.0
            && (0.0..=0.2).contains(&self.width)
    }
}

/// A delay line read at fractional delays (third-order Lagrange).
struct Line {
    buf: Box<[f32]>,
    mask: usize,
    w: usize,
}
impl Line {
    fn new(len: usize) -> Self {
        let n = len.next_power_of_two();
        Self {
            buf: vec![0.0; n].into_boxed_slice(),
            mask: n - 1,
            w: 0,
        }
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
        self.w = 0;
    }
    #[inline]
    fn push(&mut self, x: f64) {
        self.buf[self.w] = x as f32;
        self.w = (self.w + 1) & self.mask;
    }
    /// The sample pushed `delay` samples ago (>= 2), the last push being 1.
    #[inline]
    fn read(&self, delay: f64) -> f64 {
        let i = delay.floor() as usize - 1;
        let d = delay - i as f64;
        let at = |k: usize| f64::from(self.buf[self.w.wrapping_sub(k) & self.mask]);
        let (d1, d2, d3) = (d - 1.0, d - 2.0, d - 3.0);
        -d1 * d2 * d3 / 6.0 * at(i) + d * d2 * d3 / 2.0 * at(i + 1) - d * d1 * d3 / 2.0 * at(i + 2)
            + d * d1 * d2 / 6.0 * at(i + 3)
    }
}

/// One contact point: the string's slip velocity there (`slip`, 0 while
/// sticking, kept between frames), the bow's velocity `vb`, the string's
/// velocity without the bow `free`, the point's force gripping (`a`) and
/// sliding (`a_slip`), in velocity units. Returns the velocity the bow
/// injects. The string slips once the bow cannot hold it (static
/// friction) and goes on slipping while a slip velocity balances the
/// friction (the slipping branch of Friedlander's construction, the root
/// nearest the last slip), sticking again when none does.
#[inline]
fn stick_slip(slip: &mut f64, vb: f64, free: f64, a: f64, a_slip: f64) -> f64 {
    let delta = vb - free;
    let sgn = delta.signum();
    let d = delta.abs();
    let b = V0 - d + a_slip * MU_D;
    let cc = V0 * (a_slip * MU_S - d);
    let disc = b * b - 4.0 * cc;
    let root = if *slip == 0.0 {
        // Sticking: it breaks away only past static friction (one positive
        // root then, cc < 0).
        (d > a * MU_S)
            .then(|| 0.5 * (-b + disc.max(0.0).sqrt()))
            .filter(|u| *u > 0.0)
    } else if disc >= 0.0 {
        let r = disc.sqrt();
        let (hi, lo) = (0.5 * (-b + r), 0.5 * (-b - r));
        let last = slip.abs();
        [hi, lo]
            .into_iter()
            .filter(|u| *u > 0.0)
            .min_by(|x, y| (x - last).abs().total_cmp(&(y - last).abs()))
    } else {
        None
    };
    match root {
        Some(u) => {
            *slip = sgn * u;
            sgn * (d - u)
        }
        None => {
            *slip = 0.0;
            delta
        }
    }
}

/// A fixed delay of `len` samples (1..=GAP_MAX): the string between two
/// of the bow's contact points, one direction.
#[derive(Clone, Copy)]
struct Gap {
    buf: [f32; GAP_MAX],
    at: usize,
}
impl Gap {
    const fn new() -> Self {
        Self {
            buf: [0.0; GAP_MAX],
            at: 0,
        }
    }
    /// The sample pushed `len` pushes ago.
    #[inline]
    fn out(&self, len: usize) -> f64 {
        f64::from(self.buf[(self.at + GAP_MAX - len) % GAP_MAX])
    }
    #[inline]
    fn push(&mut self, x: f64) {
        self.buf[self.at] = x as f32;
        self.at = (self.at + 1) % GAP_MAX;
    }
}

/// One player's string and bow.
struct Player {
    bridge: Line,
    finger: Line,
    lowpass: f64,
    /// Per note: tuning (ratio), onset (s), vibrato rate, depth, phase,
    /// speed and force scales, stroke length (s) and phase (s), the arm's
    /// waver rate and phase.
    tune: f64,
    onset: f64,
    vib: [f64; 3],
    speed: f64,
    force: f64,
    stroke: [f64; 2],
    waver: [f64; 2],
    noise: f64,
    /// Each contact point's slip velocity (0: sticking).
    slip: [f64; POINTS],
    /// The hair's give: each point's velocity it has passed to the string,
    /// and the per-sample share of the way it follows the friction.
    hair: [f64; POINTS],
    follow: f64,
    /// The rosin's roughness scale at this control period's force.
    rough: f64,
    /// The string between the contact points, toward the finger and toward
    /// the bridge (gap g lies between points g and g + 1, point 0 nearest
    /// the bridge).
    to_finger: [Gap; POINTS - 1],
    to_bridge: [Gap; POINTS - 1],
    /// The string's velocity at the bow, last frame.
    at_bow: f64,
    /// Control values now and their per-frame steps: bow speed (signed),
    /// force (velocity units), finger delay.
    v: [f64; 2],
    a: [f64; 2],
    finger_delay: [f64; 2],
    bridge_delay: [f64; 2],
}
impl Player {
    fn new(len: usize) -> Self {
        Self {
            bridge: Line::new(len),
            finger: Line::new(len),
            lowpass: 0.0,
            tune: 1.0,
            onset: 0.0,
            vib: [0.0; 3],
            speed: 1.0,
            force: 1.0,
            stroke: [0.0; 2],
            waver: [0.0; 2],
            noise: 0.0,
            slip: [0.0; POINTS],
            hair: [0.0; POINTS],
            follow: 1.0,
            rough: 1.0,
            to_finger: [Gap::new(); POINTS - 1],
            to_bridge: [Gap::new(); POINTS - 1],
            at_bow: 0.0,
            v: [0.0; 2],
            a: [0.0; 2],
            finger_delay: [0.0; 2],
            bridge_delay: [0.0; 2],
        }
    }
}

/// A two-pole resonator.
#[derive(Clone, Copy, Default)]
struct Mode {
    c1: f64,
    c2: f64,
    gain: f64,
    y1: f64,
    y2: f64,
}

/// One note's section (a voice slot's).
pub struct Section {
    rate: f64,
    profile: Option<Profile>,
    hz: f64,
    start: f64,
    released: Option<f64>,
    bend: f32,
    seed: u32,
    players: Vec<Player>,
    body: [[Mode; BODY_MODES]; 2],
    /// The bridge's direct motion: high-pass state per side, its
    /// coefficients, and the input two frames back.
    direct: [[f64; 4]; 2],
    hp: [f64; 5],
    x2: [[f64; 2]; 2],
    countdown: u32,
    /// The string's oversampling (1, 2 or 4).
    os: u32,
    /// Contact points this note (1 or POINTS) and the samples between two.
    points: usize,
    gap: usize,
    /// Where live fields are gliding to.
    live: Live,
    /// The bridge's drive last frame (tests).
    last_drive: f64,
    /// Bridge reflection, finger reflection, low-pass coefficient and its
    /// phase delay at the note (samples).
    r_bridge: f64,
    r_finger: f64,
    c_lowpass: f64,
    /// The minimum force's scale for this note's corner.
    min_scale: f64,
}

impl Section {
    pub fn new(rate: f64) -> Self {
        let len = (rate / LOWEST_HZ) as usize + 8;
        Self {
            rate,
            profile: None,
            hz: 440.0,
            start: 0.0,
            released: None,
            bend: 0.0,
            seed: 1,
            players: (0..MAX_PLAYERS).map(|_| Player::new(len)).collect(),
            body: [[Mode::default(); BODY_MODES]; 2],
            direct: [[0.0; 4]; 2],
            hp: [0.0; 5],
            x2: [[0.0; 2]; 2],
            countdown: 0,
            os: 1,
            points: 1,
            gap: 1,
            live: Live::default(),
            last_drive: 0.0,
            r_bridge: 0.0,
            r_finger: 0.0,
            c_lowpass: 0.0,
            min_scale: 1.0,
        }
    }
    #[inline]
    fn uniform(&mut self) -> f64 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        f64::from(x) / f64::from(u32::MAX)
    }
    /// Start a note: `hz` its fundamental, `start` its onset (engine s).
    pub fn start(&mut self, profile: Profile, hz: f64, start: f64) {
        let hz = hz.max(LOWEST_HZ);
        self.profile = Some(profile);
        self.hz = hz;
        self.start = start;
        self.released = None;
        self.bend = 0.0;
        self.countdown = 0;
        self.live = Live::default();
        let mut seed = ((start * self.rate) as u64 as u32).wrapping_mul(0x9E37_79B9)
            ^ ((hz * 16.0) as u32).wrapping_mul(0x85EB_CA6B)
            ^ 0x3C6E_F372;
        if seed == 0 {
            seed = 1;
        }
        self.seed = seed;
        self.r_bridge = 1.0 - f64::from(profile.loss);
        self.r_finger = 1.0 - f64::from(profile.loss) / 3.0;
        // Short strings run at two or four times the rate, so the slip (a
        // few samples at the top) is resolved and the note stays in tune.
        let samples = self.rate / hz;
        self.os = if samples < 0.5 * OVERSAMPLE_BELOW {
            4
        } else if samples < OVERSAMPLE_BELOW {
            2
        } else {
            1
        };
        // The bow's width in samples one way at the string's rate, split
        // into POINTS - 1 gaps; under a sample a gap, the bow is a point.
        let span = f64::from(profile.width) * self.string_rate() / hz / 2.0;
        let gap = (span / (POINTS - 1) as f64).round() as usize;
        (self.points, self.gap) = if gap >= 1 {
            (POINTS, gap.min(GAP_MAX))
        } else {
            (1, 1)
        };
        self.set_corner(&profile);
        let players = profile.players;
        for j in 0..MAX_PLAYERS {
            let u: [f64; 9] = std::array::from_fn(|_| self.uniform());
            let p = &mut self.players[j];
            p.bridge.clear();
            p.finger.clear();
            p.lowpass = 0.0;
            p.noise = 0.0;
            p.slip = [0.0; POINTS];
            p.hair = [0.0; POINTS];
            p.follow = 1.0;
            p.rough = 1.0;
            p.to_finger = [Gap::new(); POINTS - 1];
            p.to_bridge = [Gap::new(); POINTS - 1];
            p.v = [0.0; 2];
            p.a = [0.0; 2];
            p.finger_delay = [0.0; 2];
            p.bridge_delay = [0.0; 2];
            if j >= players {
                continue;
            }
            let solo = players == 1;
            let spread = |x: f64| if solo { 0.0 } else { 2.0 * x - 1.0 };
            p.tune = 2f64.powf(f64::from(profile.detune) * spread(u[0]) / 1200.0);
            p.onset = if j == 0 {
                0.0
            } else {
                f64::from(profile.stagger) * u[1]
            };
            p.vib = [
                f64::from(profile.vibrato[0]) * if solo { 1.0 } else { 0.85 + 0.3 * u[2] },
                f64::from(profile.vibrato[1]) * if solo { 1.0 } else { 0.7 + 0.6 * u[3] },
                TAU * u[4],
            ];
            p.speed = 1.0 + 0.1 * spread(u[5]);
            p.force = 1.15f64.powf(spread(u[6]));
            let stroke = f64::from(profile.bow_change) * (0.75 + 0.5 * u[7]);
            p.stroke = [stroke, stroke * u[8]];
            p.waver = [0.3 + 0.4 * u[2], TAU * u[3]];
        }
        self.tune_bodies(profile);
    }
    /// The two bodies' resonators for this note's body size.
    fn tune_bodies(&mut self, profile: Profile) {
        const SIGNATURE: [(f64, f64, f64); 4] = [
            (275.0, 15.0, 0.0),
            (405.0, 30.0, -6.0),
            (470.0, 30.0, 2.0),
            (540.0, 30.0, 2.0),
        ];
        let scale = f64::from(profile.body);
        let nyquist = 0.45 * self.rate;
        for side in 0..2 {
            for m in 0..BODY_MODES {
                let (hz, q, db) = if m < SIGNATURE.len() {
                    let (f, q, g) = SIGNATURE[m];
                    let jitter = if side == 0 {
                        0.0
                    } else {
                        0.03 * (2.0 * self.uniform() - 1.0)
                    };
                    (f * (1.0 + jitter), q, g)
                } else {
                    let k =
                        (m - SIGNATURE.len()) as f64 / (BODY_MODES - SIGNATURE.len() - 1) as f64;
                    let f = 650.0
                        * (6000.0f64 / 650.0).powf(k)
                        * (1.0 + 0.04 * (2.0 * self.uniform() - 1.0));
                    // The bridge hill: +6 dB about 2.5 kHz, -12 dB/octave
                    // above 4 kHz.
                    let hill = 6.0 * (-((f / 2500.0).log2() / 0.8).powi(2)).exp()
                        - 12.0 * (f / 4000.0).log2().max(0.0);
                    (f, BODY_Q, hill + 3.0 * (2.0 * self.uniform() - 1.0) - 3.0)
                };
                let f = (hz * scale).min(nyquist);
                let w = TAU * f / self.rate;
                let r = (-PI * f / (q * self.rate)).exp();
                self.body[side][m] = Mode {
                    c1: 2.0 * r * w.cos(),
                    c2: -r * r,
                    // Unit peak gain for a resonator driven by x - x[n-2].
                    gain: 10f64.powf(db / 20.0) * (1.0 - r * r) * 0.5,
                    y1: 0.0,
                    y2: 0.0,
                };
            }
            self.direct[side] = [0.0; 4];
            self.x2[side] = [0.0; 2];
        }
        // The direct path: a second-order high-pass at the air mode (Q 0.7).
        let f = (275.0 * scale).min(nyquist);
        let w = TAU * f / self.rate;
        let alpha = w.sin() / (2.0 * 0.7);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + w.cos()) / 2.0 / a0;
        self.hp = [b0, -2.0 * b0, b0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0];
    }
    fn string_rate(&self) -> f64 {
        self.rate * f64::from(self.os)
    }
    /// The bridge's corner and the minimum force for `profile`'s force.
    fn set_corner(&mut self, profile: &Profile) {
        // A harder bow leaves a sharper corner (Cremer: the rounding the
        // bow restores each period shrinks as the force grows): the
        // bridge's corner follows the force per unit of bow speed against
        // the force at beta 0.1 and pressure 0.5, to the power
        // CORNER_POWER (within half to twice `brightness`). Near the bridge
        // or pressed, the force is higher and the note brighter. The
        // minimum force follows the corner (a rounder corner loses more).
        let unit = |beta: f64, pressure: f64| {
            let dmu = MU_S - MU_D;
            let a_max = 1.0 / (beta * dmu);
            let a_min =
                (MIN_FORCE * (1.0 - self.r_bridge) / (8.0 * beta * beta * dmu)).min(a_max / 1.5);
            a_min * (a_max / a_min).powf(0.27 + 0.4 * pressure)
        };
        let ratio = unit(f64::from(profile.position), f64::from(profile.pressure)) / unit(0.1, 0.5);
        let corner = f64::from(profile.brightness) * ratio.powf(CORNER_POWER).clamp(0.5, 2.0);
        self.min_scale = (f64::from(profile.brightness) / corner).powf(MIN_POWER);
        let srate = self.string_rate();
        self.c_lowpass = 1.0 - (-TAU * (corner * self.hz).min(0.45 * srate) / srate).exp();
    }
    /// A held note's controls moved: glide the masked fields to `live`.
    pub fn set_live(&mut self, live: Live) {
        let take = |bit: u8| live.mask & bit != 0;
        if take(LIVE_SPEED) {
            self.live.speed = live.speed;
        }
        if take(LIVE_PRESSURE) {
            self.live.pressure = live.pressure.clamp(0.0, 1.0);
        }
        if take(LIVE_POSITION) {
            self.live.position = live.position.clamp(0.01, 0.45);
        }
        self.live.mask |= live.mask;
    }
    /// Move the live fields `dt` s toward their targets.
    fn glide(&mut self, dt: f64) {
        let Some(mut p) = self.profile else { return };
        let a = (1.0 - (-dt / crate::synth::LIVE_SECONDS).exp()) as f32;
        let l = self.live;
        if l.mask & LIVE_SPEED != 0 {
            p.speed *= (l.speed / p.speed).powf(a);
        }
        if l.mask & LIVE_PRESSURE != 0 {
            p.pressure += a * (l.pressure - p.pressure);
        }
        if l.mask & LIVE_POSITION != 0 {
            p.position += a * (l.position - p.position);
        }
        if l.mask & (LIVE_PRESSURE | LIVE_POSITION) != 0 {
            self.set_corner(&p);
        }
        // Arrived (within a hundred-thousandth): land and stop gliding.
        let near = |x: f32, to: f32| (x - to).abs() <= 1e-5 * to.abs().max(1e-3);
        if near(p.speed, l.speed) || l.mask & LIVE_SPEED == 0 {
            if l.mask & LIVE_SPEED != 0 {
                p.speed = l.speed;
            }
            if (l.mask & LIVE_PRESSURE == 0 || near(p.pressure, l.pressure))
                && (l.mask & LIVE_POSITION == 0 || near(p.position, l.position))
            {
                if l.mask & LIVE_PRESSURE != 0 {
                    p.pressure = l.pressure;
                }
                if l.mask & LIVE_POSITION != 0 {
                    p.position = l.position;
                }
                if l.mask & (LIVE_PRESSURE | LIVE_POSITION) != 0 {
                    self.set_corner(&p);
                }
                self.live.mask = 0;
            }
        }
        self.profile = Some(p);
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
        self.profile.map_or(1, |p| {
            (4 + p.players * self.os as usize * self.points * 3) as u16
        })
    }
    pub fn active(&self) -> bool {
        self.profile.is_some()
    }
    pub fn stop(&mut self) {
        self.profile = None;
    }
    /// The bow's signed speed and force (velocity units) for player `j`
    /// `t` s after the section's onset, and its finger and bridge delays
    /// (samples).
    fn controls(&mut self, j: usize, t: f64) -> (f64, f64, f64, f64, f64) {
        let p = self.profile.expect("a playing section");
        let pl = &self.players[j];
        let local = t - pl.onset;
        if local < 0.0 {
            return (0.0, 0.0, 0.0, 0.0, 1.0);
        }
        // The finger: tuning, bend, vibrato (coming in after its delay).
        let depth = pl.vib[1] * ((local - f64::from(p.vibrato[2])) / 0.3).clamp(0.0, 1.0);
        let cents =
            depth * (TAU * pl.vib[0] * local + pl.vib[2]).sin() + 100.0 * f64::from(self.bend);
        let hz = self.hz * pl.tune * (cents / 1200.0).exp2();
        let srate = self.string_rate();
        let period = srate / hz;
        // The bridge low-pass's phase delay at the note comes off the loop.
        let w = TAU * hz / srate;
        let phase = |c: f64| {
            let g = 1.0 - c;
            (g * w.sin()).atan2(1.0 - g * w.cos()) / w
        };
        let lag = phase(self.c_lowpass);
        let bridge = (f64::from(p.position) * period).max(4.0);
        let span = (2 * (self.points - 1) * self.gap) as f64;
        // Where the bow really is (high notes hold it at least four
        // samples from the bridge).
        let beta = bridge / period;
        let target = f64::from(p.speed) * pl.speed;
        let dmu = MU_S - MU_D;
        // Schelleng's range for this speed and position. The minimum is
        // the model's own: the formula's (bridge loss alone) times
        // MIN_FORCE, the string's high-frequency loss counted (measured:
        // `bowed::tests::the_force_range_is_playable`).
        let a_max = target / (beta * dmu);
        let a_min = (MIN_FORCE * self.min_scale * target * (1.0 - self.r_bridge)
            / (8.0 * beta * beta * dmu))
            .min(a_max / 1.5);
        let place = 0.27 + 0.4 * f64::from(p.pressure);
        let mut force = a_min * (a_max / a_min).powf(place) * pl.force;
        // The hair gives: a lightly pressed bow passes the friction's
        // changes to the string over more time (its hair barely engaged), a
        // pressed one at once; its delay comes off the loop with the rest.
        let tau = HAIR_SAMPLES * f64::from(self.os) * (HAIR_FORCE / force).clamp(0.05, 20.0);
        let follow = 1.0 - (-1.0 / tau.max(0.05)).exp();
        let hair_lag = (1.0 - follow) / follow;
        let finger = (period - bridge - lag - span - HAIR_LAG * hair_lag.sqrt()).max(2.0);
        let attack = f64::from(p.attack).max(1e-3);
        let rise = {
            let x = (local / attack).min(1.0);
            x * x * (3.0 - 2.0 * x)
        };
        // Schelleng's range moves with the bow's speed, so the force rises
        // with it and stays at the same place in the range as the bow
        // accelerates (a player leans in as the bow moves); a floor of
        // GRIP of it holds the string from the first moment, and the bite
        // pushes past it at the start.
        let lean = {
            let x = (local / (attack * (1.0 + f64::from(p.settle)))).min(1.0);
            x * x * (3.0 - 2.0 * x)
        };
        force *=
            lean.max(GRIP) * (1.0 + (f64::from(p.bite) - 1.0) * (-local / (0.5 * attack)).exp());
        let mut speed =
            target * rise * (1.0 + 0.04 * (TAU * pl.waver[0] * local + pl.waver[1]).sin());
        // Bow changes: the direction alternates every stroke, through zero
        // over TURN s.
        if pl.stroke[0] > 0.0 {
            let s = local + pl.stroke[1];
            let n = (s / pl.stroke[0]).floor();
            let into = s - n * pl.stroke[0];
            let edge = into.min(pl.stroke[0] - into);
            let sign = if (n as i64) % 2 == 0 { 1.0 } else { -1.0 };
            let turn = if local > TURN && edge < 0.5 * TURN {
                (PI * edge / TURN).sin()
            } else {
                1.0
            };
            speed *= sign * turn;
        }
        // The key up: the bow slows to rest and comes off the string.
        if let Some(at) = self.released {
            let since = t + self.start - at;
            if since > 0.0 {
                let r = f64::from(p.release).max(1e-3);
                let x = (since / r).min(1.0);
                let fall = 0.5 + 0.5 * (PI * x).cos();
                speed *= fall;
                force *= fall;
            }
        }
        (speed, force, finger, bridge, follow)
    }
    /// One frame: the section's (mid, side).
    pub fn sample(&mut self, t: f64) -> (f32, f32) {
        let Some(p) = self.profile else {
            return (0.0, 0.0);
        };
        let local = t - self.start;
        if self.countdown == 0 {
            if self.live.mask != 0 {
                self.glide(f64::from(CONTROL) / self.rate);
            }
            for j in 0..p.players {
                let (v, a, finger, bridge, follow) =
                    self.controls(j, local + f64::from(CONTROL) / self.rate);
                let n = f64::from(CONTROL * self.os);
                let pl = &mut self.players[j];
                pl.v[1] = (v - pl.v[0]) / n;
                pl.a[1] = (a - pl.a[0]) / n;
                pl.follow = follow;
                // The rosin's roughness against the force (see the frame),
                // at the force this control period ramps to.
                pl.rough = (HAIR_FORCE / a.max(1e-6)).sqrt().sqrt().clamp(0.25, 4.0);
                if finger == 0.0 {
                    // Not yet in: hold still.
                    pl.finger_delay[1] = 0.0;
                    pl.bridge_delay[1] = 0.0;
                    continue;
                }
                if pl.finger_delay[0] < 2.0 {
                    pl.finger_delay[0] = finger;
                    pl.bridge_delay[0] = bridge;
                }
                pl.finger_delay[1] = (finger - pl.finger_delay[0]) / n;
                pl.bridge_delay[1] = (bridge - pl.bridge_delay[0]) / n;
            }
            self.countdown = CONTROL;
        }
        self.countdown -= 1;
        let mut drive = [0.0f64; 2];
        let noise_depth = f64::from(p.noise);
        let (points, gap) = (self.points, self.gap);
        for _ in 0..self.os {
            for j in 0..p.players {
                let white = 2.0 * self.uniform() - 1.0;
                let (rb, rf, c) = (self.r_bridge, self.r_finger, self.c_lowpass);
                let pl = &mut self.players[j];
                pl.v[0] += pl.v[1];
                pl.a[0] += pl.a[1];
                pl.finger_delay[0] += pl.finger_delay[1];
                pl.bridge_delay[0] += pl.bridge_delay[1];
                if pl.finger_delay[0] < 2.0 {
                    continue;
                }
                // The hair's roughness: the force's noise, band-limited.
                pl.noise += 0.3 * (white - pl.noise);
                // The rosin's roughness against the force: a lightly
                // pressed bow's grip is less sure, its noise a larger share
                // (as the force to -1/4, against HAIR_FORCE: measured, soft and firm
                // starts and held notes on the VSCO-2 sections' medians).
                let rough = noise_depth * pl.rough * pl.noise;
                let a = (pl.a[0] * (1.0 + rough)).max(0.0);
                // Sliding rosin is rougher than gripping rosin: while the
                // string slips the friction's noise is SLIP_NOISE times
                // the grip's, so a string that slips more (a start, a
                // light bow) is noisier.
                let a_slip = (pl.a[0] * (1.0 + SLIP_NOISE * rough)).max(0.0);
                let vb = pl.v[0];
                // The waves arriving at the bow: from the bridge at the
                // point nearest it, from the finger at the farthest.
                let back = pl.bridge.read(pl.bridge_delay[0]);
                pl.lowpass += c * (back - pl.lowpass);
                let from_bridge = -rb * pl.lowpass;
                let from_finger = -rf * pl.finger.read(pl.finger_delay[0]);
                if points == 1 {
                    // One contact point (the stock Strings): no arrays.
                    let free = from_bridge + from_finger;
                    let raw = stick_slip(&mut pl.slip[0], vb, free, a, a_slip);
                    pl.hair[0] += pl.follow * (raw - pl.hair[0]);
                    let inject = pl.hair[0];
                    pl.at_bow = free + inject;
                    // The wave at the bridge (half way round its line) drives
                    // the body.
                    drive[j % 2] += pl.bridge.read(0.5 * pl.bridge_delay[0] + 1.0);
                    pl.bridge.push(from_finger + inject);
                    pl.finger.push(from_bridge + inject);
                    continue;
                }
                let n = points;
                let mut in_b = [0.0f64; POINTS];
                let mut in_f = [0.0f64; POINTS];
                for k in 0..n {
                    in_b[k] = if k == 0 {
                        from_bridge
                    } else {
                        pl.to_finger[k - 1].out(gap)
                    };
                    in_f[k] = if k == n - 1 {
                        from_finger
                    } else {
                        pl.to_bridge[k].out(gap)
                    };
                }
                // Each point holds its share of the force; what it passes
                // reaches the string through the hair.
                let share = 1.0 / n as f64;
                let mut inject = [0.0f64; POINTS];
                for k in 0..n {
                    let raw = stick_slip(
                        &mut pl.slip[k],
                        vb,
                        in_b[k] + in_f[k],
                        a * share,
                        a_slip * share,
                    );
                    pl.hair[k] += pl.follow * (raw - pl.hair[k]);
                    inject[k] = pl.hair[k];
                }
                let mid = n / 2;
                pl.at_bow = in_b[mid] + in_f[mid] + inject[mid];
                // The wave at the bridge (half way round its line) drives the
                // body.
                drive[j % 2] += pl.bridge.read(0.5 * pl.bridge_delay[0] + 1.0);
                for k in 0..n {
                    let toward_bridge = in_f[k] + inject[k];
                    let toward_finger = in_b[k] + inject[k];
                    if k == 0 {
                        pl.bridge.push(toward_bridge);
                    } else {
                        pl.to_bridge[k - 1].push(toward_bridge);
                    }
                    if k == n - 1 {
                        pl.finger.push(toward_finger);
                    } else {
                        pl.to_finger[k].push(toward_finger);
                    }
                }
            }
        }
        if self.os > 1 {
            let k = 1.0 / f64::from(self.os);
            drive = [k * drive[0], k * drive[1]];
        }
        self.last_drive = drive[0];
        if p.players == 1 {
            drive[1] = drive[0];
        }
        let mut out = [0.0f64; 2];
        let hp = self.hp;
        for side in 0..2 {
            let x = drive[side];
            let x2 = self.x2[side][1];
            let mut y = 0.0;
            for m in &mut self.body[side] {
                let v = m.c1 * m.y1 + m.c2 * m.y2 + (x - x2);
                m.y2 = m.y1;
                m.y1 = v;
                y += m.gain * v;
            }
            // The bridge's own motion over the air mode's high-pass.
            let d = &mut self.direct[side];
            let h = hp[0] * x + hp[1] * d[0] + hp[2] * d[1] - hp[3] * d[2] - hp[4] * d[3];
            d[1] = d[0];
            d[0] = x;
            d[3] = d[2];
            d[2] = h;
            self.x2[side] = [x, self.x2[side][0]];
            out[side] = y + DIRECT * h;
        }
        let level = f64::from(p.level);
        // The two bodies sit near each other on the stage: their difference
        // at WIDTH of the mid's scale.
        (
            (0.5 * (out[0] + out[1]) * level) as f32,
            (0.5 * WIDTH * (out[0] - out[1]) * level) as f32,
        )
    }
}

/// One section per voice slot.
pub struct Pool {
    pub sections: Box<[Section]>,
}
impl Pool {
    pub fn new(rate: f64, slots: usize) -> Self {
        Self {
            sections: (0..slots).map(|_| Section::new(rate)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: f64 = 48000.0;
    fn profile() -> Profile {
        Profile {
            players: 1,
            position: 0.1,
            pressure: 0.5,
            speed: 0.2,
            attack: 0.05,
            bite: 1.0,
            settle: 0.0,
            release: 0.1,
            vibrato: [0.0; 3],
            detune: 0.0,
            stagger: 0.0,
            noise: 0.0,
            brightness: 16.0,
            loss: 0.02,
            body: 1.0,
            bow_change: 0.0,
            level: 1.0,
            width: 0.0,
        }
    }
    /// The string's own velocity at the bow over `seconds`, sampled each
    /// frame (the last stick/slip junction's string velocity).
    /// Also the bow's own speed each frame.
    fn bow_point_and_bow(profile: Profile, hz: f64, seconds: f64) -> (Vec<f64>, Vec<f64>) {
        let mut bow = Vec::new();
        let mut s = Section::new(RATE);
        s.start(profile, hz, 0.0);
        let mut v = Vec::new();
        for i in 0..(seconds * RATE) as usize {
            s.sample(i as f64 / RATE);
            let pl = &s.players[0];
            v.push(pl.at_bow);
            bow.push(pl.v[0]);
        }
        (v, bow)
    }
    /// Slips per period (the string's velocity at the bow away from the
    /// bow's by more than 30 % of Helmholtz's slip, `v (1 - beta) / beta`,
    /// for at least a quarter of Helmholtz's slip time, `beta` of the
    /// period: the one-sample releases ripples cause in the sticking phase
    /// do not count) and the fraction of time sticking, from 0.6 s on.
    fn regime(profile: Profile, hz: f64) -> (f64, f64) {
        let (v, b) = bow_point_and_bow(profile, hz, 1.2);
        let a = (0.6 * RATE) as usize;
        let beta = f64::from(profile.position);
        let big: Vec<bool> = v[a..]
            .iter()
            .zip(&b[a..])
            .map(|(x, y)| (x - y).abs() > 0.3 * y.abs() * (1.0 - beta) / beta)
            .collect();
        let least = ((0.25 * beta * RATE / hz) as usize).max(2);
        let mut slips = 0usize;
        let mut run = 0usize;
        for b in &big {
            if *b {
                run += 1;
                if run == least {
                    slips += 1;
                }
            } else {
                run = 0;
            }
        }
        let slips = slips as f64;
        let periods = (v.len() - a) as f64 / RATE * hz;
        let stuck = v[a..]
            .iter()
            .zip(&b[a..])
            // Moving with the bow: the string's velocity on the bow's side
            // of 0.3 of it (the ripples a real string shows ride on it),
            // against slipping back.
            .filter(|(x, y)| *x * y.signum() > 0.3 * y.abs())
            .count();
        (slips / periods, stuck as f64 / (v.len() - a) as f64)
    }
    #[test]
    #[ignore]
    fn debug_regimes() {
        for (beta, k) in [(0.08f32, 16.0f32), (0.1, 16.0), (0.15, 16.0)] {
            for hz in [65.4, 98.0, 130.8, 196.0, 440.0, 880.0, 1760.0] {
                let row: Vec<String> = (0..=10)
                    .map(|i| {
                        let (s, st) = regime(
                            Profile {
                                position: beta,
                                brightness: k,
                                pressure: i as f32 / 10.0,
                                ..profile()
                            },
                            hz,
                        );
                        format!("{s:.1}/{st:.2}")
                    })
                    .collect();
                eprintln!("beta {beta} k {k} {hz} Hz: {}", row.join(" "));
            }
        }
    }
    #[test]
    #[ignore]
    fn debug_period() {
        let p = profile();
        for press in [0.5f32, 1.0] {
            let (v, b) = bow_point_and_bow(
                Profile {
                    pressure: press,
                    ..p
                },
                196.0,
                1.2,
            );
            let n = 2 * (RATE / 196.0) as usize;
            let a = (1.0 * RATE) as usize;
            let s: Vec<String> = (a..a + n)
                .step_by(3)
                .map(|i| format!("{:.1}", v[i] / b[i]))
                .collect();
            eprintln!("pressure {press}:\n{}", s.join(" "));
        }
    }
    fn cents_off(profile: Profile, hz: f64) -> i32 {
        let mut s = Section::new(RATE);
        s.start(profile, hz, 0.0);
        let x: Vec<f64> = (0..(1.5 * RATE) as usize)
            .map(|i| f64::from(s.sample(i as f64 / RATE).0))
            .collect();
        let seg = &x[(0.5 * RATE) as usize..];
        let level = |f: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in seg.iter().enumerate() {
                let ph = TAU * f * i as f64 / RATE;
                re += v * ph.cos();
                im += v * ph.sin();
            }
            re.hypot(im)
        };
        (-40..=40)
            .map(|c: i32| (c, level(hz * (f64::from(c) / 1200.0).exp2())))
            .fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m })
            .0
    }
    #[test]
    #[ignore]
    fn debug_pitch() {
        for hz in [65.4, 196.0, 660.0, 1046.0, 1760.0, 2637.0] {
            let row: Vec<String> = [0.0f32, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]
                .iter()
                .map(|pr| {
                    format!(
                        "{}",
                        cents_off(
                            Profile {
                                pressure: *pr,
                                ..profile()
                            },
                            hz
                        )
                    )
                })
                .collect();
            eprintln!("{hz} Hz cents off at pressure 0/0.5/1: {}", row.join(" "));
        }
    }
    /// A steady bow sets up Helmholtz motion: once settled, one slip per
    /// period, and the string at the bow moves with the bow (not slipping
    /// back) for about (1 - beta) of the time, a little less with a light
    /// bow (the hair gives, so its release is rounder).
    #[test]
    fn a_steady_bow_makes_helmholtz_motion() {
        for (beta, hz) in [(0.1f32, 196.0), (0.15, 660.0), (0.08, 98.0)] {
            let p = Profile {
                position: beta,
                ..profile()
            };
            let (slips, sticking) = regime(p, hz);
            assert!(
                (slips - 1.0).abs() < 0.15,
                "{hz} Hz: {slips:.2} slips a period"
            );
            let want = 1.0 - f64::from(beta);
            let (_, pressed) = regime(Profile { pressure: 1.0, ..p }, hz);
            assert!(
                (pressed - want).abs() < 0.05,
                "{hz} Hz pressed: with the bow {pressed:.3} of the time, want {want:.2}"
            );
            assert!(
                sticking <= pressed + 0.01 && sticking > want - 0.1,
                "{hz} Hz: with the bow {sticking:.3} of the time, pressed {pressed:.3}"
            );
        }
    }
    /// The force range is playable: over bow positions 0.08-0.12, a quick
    /// and a slow attack, the cello's C to the violin's A5 and every
    /// pressure 0..1, at least 93 % of the strings settle into Helmholtz
    /// motion (one slip a period). The rest double-slip (surface sound),
    /// most on the lowest notes and the farthest bow: a simple string
    /// without torsion or a bow's width has pockets of other regimes a
    /// real one has fewer of (docs/instruments/strings.md, open).
    #[test]
    fn the_force_range_is_playable() {
        let (mut good, mut all) = (0, 0);
        for (beta, attack) in [
            (0.08f32, 0.05f32),
            (0.1, 0.05),
            (0.12, 0.05),
            (0.08, 0.4),
            (0.1, 0.4),
            (0.12, 0.4),
        ] {
            for hz in [65.4, 82.4, 98.0, 130.8, 196.0, 293.7, 440.0, 880.0] {
                for i in 0..=10 {
                    let pressure = i as f32 / 10.0;
                    let (slips, _) = regime(
                        Profile {
                            position: beta,
                            pressure,
                            attack,
                            ..profile()
                        },
                        hz,
                    );
                    all += 1;
                    if (slips - 1.0).abs() < 0.25 {
                        good += 1;
                    }
                }
            }
        }
        let share = f64::from(good) / f64::from(all);
        eprintln!("Helmholtz in {good} of {all} ({:.1} %)", 100.0 * share);
        assert!(share >= 0.93, "Helmholtz in {good} of {all}");
    }
    /// It plays in tune (within 5 cents) at a moderate force from the
    /// cello's C to the violin's E7, and a harder bow flattens it a little
    /// (as a real one does) rather than sharpening it.
    #[test]
    fn it_plays_in_tune_and_flattens_under_force() {
        for hz in [65.41, 196.0, 659.3, 1760.0, 2637.0] {
            let c = cents_off(
                Profile {
                    pressure: 0.4,
                    ..profile()
                },
                hz,
            );
            assert!(c.abs() <= 5, "{hz} Hz: {c} cents");
            let hard = cents_off(
                Profile {
                    pressure: 0.9,
                    ..profile()
                },
                hz,
            );
            assert!(hard <= c + 1, "{hz} Hz: {c} cents, hard {hard}");
        }
    }
    #[test]
    #[ignore]
    fn debug_bridge_spectrum() {
        let hz = 196.0;
        for (speed, pressure, w) in [
            (0.08f32, 0.2f32, 0.0f32),
            (0.4, 0.8, 0.0),
            (0.08, 0.2, 0.03),
            (0.4, 0.8, 0.03),
        ] {
            let (k, beta) = (16.0f32, 0.1f32);
            let mut s = Section::new(RATE);
            s.start(
                Profile {
                    position: beta,
                    pressure,
                    brightness: k,
                    width: w,
                    speed,
                    ..profile()
                },
                hz,
                0.0,
            );
            let mut d = Vec::new();
            for i in 0..(1.5 * RATE) as usize {
                s.sample(i as f64 / RATE);
                d.push(s.last_drive);
            }
            let seg = &d[(0.5 * RATE) as usize..];
            let lv = |f: f64| {
                let n = (0.04 * RATE) as usize;
                let mut p = 0.0;
                for frame in seg.chunks_exact(n) {
                    let (mut re, mut im) = (0.0, 0.0);
                    for (i, v) in frame.iter().enumerate() {
                        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
                        let ph = TAU * f * i as f64 / RATE;
                        re += w * v * ph.cos();
                        im += w * v * ph.sin();
                    }
                    p += re * re + im * im;
                }
                10.0 * p.log10()
            };
            let h1 = lv(hz);
            let row: Vec<String> = [2, 4, 6, 8, 10, 12, 16]
                .iter()
                .map(|k| format!("{:.0}", lv(hz * f64::from(*k)) - h1))
                .collect();
            eprintln!(
                "speed {speed} p {pressure} width {w}: h2,4,6,8,10,12,16 re h1 {}",
                row.join(" ")
            );
        }
    }
}
