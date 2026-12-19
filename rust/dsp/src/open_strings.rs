//! The piano's open strings: sympathetic resonance through the bridge
//! (docs/piano/LIVE.md, open problem 1).
//!
//! **The physics.** Every string of a grand leans on one bridge and one
//! soundboard. A sounding string moves the bridge at its partials'
//! frequencies; every other string whose damper is off the strings is a
//! set of high-Q resonators on that same bridge, and the ones with a
//! partial near a sounding partial take up energy and radiate it back
//! through the board. Which strings are free: the top keys (the tables say
//! which: no damper, F#6 up on the fitted grand) always; with the sustain
//! pedal down, every string; a held key's string, by its own key. What the
//! ear hears: a staccato chord with the pedal down leaves a halo of the
//! strings it shares partials with; a pedalled attack blooms where an
//! unpedalled one is dry; the undamped treble shimmers over every note.
//!
//! **The model.** One bank per instrument bus and destination (the
//! engine's piano voices on one track share a bridge). Each key's first
//! partials (up to [`OPEN_PARTIALS`], under [`OPEN_TOP_HZ`]) are one
//! damped complex resonator each, at the key's fitted partial frequency
//! (so inharmonicity and the tuning's stretch decide which partials meet),
//! decaying at its main (prompt, strongly bridge-coupled) mode's rate.
//! The drive is the sum of the bank's sounding voices (the bridge signal);
//! each resonator is driven in proportion to its own loss (`(1 - r) G`),
//! since a mode couples to the bridge as strongly as the bridge damps it:
//! at an exact coincidence a steady partial raises the open string to `G`
//! times its amplitude whatever the string's decay, and a partial between
//! strings excites almost nothing. A key's state sets its rate: free
//! (pedal down or no damper) its own decay; damped, the decay plus the
//! damper felt's rate for that partial (from the tables) times its grip
//! on a quiet string with the pedal at `lift` (`resonator_piano::felt_grip`);
//! a key that is itself sounding is left to its voice (its open copy damps
//! fast, so a note does not ring itself twice). The strings radiate panned
//! by key, bass left.
//!
//! Every array is sized at preparation; `tune`, `update` and `process`
//! never allocate.
use crate::resonator_piano::Tables;
#[path = "board.rs"]
pub(crate) mod board;
#[path = "mri.rs"]
mod mri;

/// Partials per key in the bank.
pub const OPEN_PARTIALS: usize = 6;
/// The highest partial a string brings into the bank (Hz).
pub const OPEN_TOP_HZ: f32 = 5000.0;
/// Most resonators in one bank.
pub const MAX_OPEN_MODES: usize = 88 * OPEN_PARTIALS; // 528, a multiple of 8
/// Banks per engine (tracks playing a piano at once).
pub const BANKS: usize = 4;
/// Resonators processed together.
const LANES: usize = 8;
/// Frames between key-state updates.
pub const UPDATE_FRAMES: u64 = 32;
/// The decay rate (nepers per second) of an open copy whose key is
/// sounding: about 0.1 s T60.
const SOUNDING_RATE: f32 = 69.0;
/// A bank with no drive goes idle once every state is under this (power).
const IDLE_FLOOR: f32 = 1.0e-14;

/// One bridge's open strings.
pub struct Bank {
    pub(crate) overtone: bool,
    pub(crate) reaction: crate::resonator_piano::bridge::Bridge,
    board: board::Board,
    projection: Box<mri::Model>,
    rate: f32,
    modes: usize,
    re: Box<[f32]>,
    im: Box<[f32]>,
    pr: Box<[f32]>,
    pi: Box<[f32]>,
    c0: Box<[f32]>,
    s0: Box<[f32]>,
    /// Free decay rate and the damper's added rate (nepers per second).
    free: Box<[f32]>,
    felt: Box<[f32]>,
    /// Drive per unit of `level`: `1 - r_free`.
    drive: Box<[f32]>,
    gl: Box<[f32]>,
    gr: Box<[f32]>,
    key: Box<[u8]>,
    /// Keys whose tables carry a damper.
    damped: [bool; 128],
    /// Keys sounding on this bank now (their voices play them).
    pub sounding: [bool; 128],
    /// The tables the bank is tuned to (identity only).
    tuned: usize,
    /// Which destination and bus own the bank.
    pub owner: Option<(usize, usize)>,
    /// `G`: the coupling (0 is off).
    pub level: f32,
    /// The dampers' lift now (0..1): the pedal's 1, else `knob`.
    pub lift: f32,
    /// The Pedal knob's lift (the latest note's profile).
    pub knob: f32,
    /// This frame's drive (the bank's voices, mono).
    pub input: f32,
    active: bool,
    quiet: u32,
}

impl Bank {
    /// An empty bank for `rate` Hz (preparation: allocates its arrays).
    pub fn new(rate: f32) -> Self {
        let z = || vec![0.0f32; MAX_OPEN_MODES].into_boxed_slice();
        Self {
            rate,
            overtone: false,
            projection: Box::new(mri::Model::new(rate)),
            board: board::Board::new(rate),
            reaction: crate::resonator_piano::bridge::Bridge::new(),
            modes: 0,
            re: z(),
            im: z(),
            pr: z(),
            pi: z(),
            c0: z(),
            s0: z(),
            free: z(),
            felt: z(),
            drive: z(),
            gl: z(),
            gr: z(),
            key: vec![0u8; MAX_OPEN_MODES].into_boxed_slice(),
            damped: [false; 128],
            sounding: [false; 128],
            tuned: 0,
            owner: None,
            level: 0.0,
            lift: 0.0,
            knob: 0.0,
            input: 0.0,
            active: false,
            quiet: 0,
        }
    }

    /// Whether the bank is tuned to `tables`.
    pub fn tuned_to(&self, tables: &Tables) -> bool {
        self.overtone == tables.overtone && self.tuned == tables as *const Tables as usize
    }

    /// Whether the bank is ringing or driven.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Tune the bank to `tables` and silence it. No allocation.
    pub fn tune(&mut self, tables: &Tables) {
        self.overtone = tables.overtone;
        self.tuned = tables as *const Tables as usize;
        self.projection.reset();
        self.board.reset();
        self.modes = 0;
        self.damped = [false; 128];
        let nyquist = 0.45 * self.rate;
        for key in tables.keys() {
            let k = usize::from(key.midi).min(127);
            self.damped[k] = key.damper.is_empty() || key.damper.damped;
            let pan = ((f32::from(key.midi) - 21.0) / 87.0).clamp(0.0, 1.0);
            let (gl, gr) = (
                libm::cosf(pan * core::f32::consts::FRAC_PI_2),
                libm::sinf(pan * core::f32::consts::FRAC_PI_2),
            );
            for (j, p) in key.partials.iter().take(OPEN_PARTIALS).enumerate() {
                if self.modes == MAX_OPEN_MODES || p.hz >= OPEN_TOP_HZ.min(nyquist) {
                    break;
                }
                // The main mode: the largest gain (the prompt sound, the
                // one the bridge couples to most).
                let main = p.modes[..usize::from(p.mode_count).max(1)]
                    .iter()
                    .max_by(|a, b| a.gain.total_cmp(&b.gain))
                    .copied()
                    .unwrap_or_default();
                let hz = p.hz + main.detune_hz;
                let t60 = if main.t60 > 0.0 { main.t60 } else { 1.0 };
                let w = core::f64::consts::TAU * f64::from(hz) / f64::from(self.rate);
                let i = self.modes;
                self.c0[i] = libm::cos(w) as f32;
                self.s0[i] = libm::sin(w) as f32;
                self.free[i] = 6.907_755 / t60;
                self.felt[i] = if key.damper.damped {
                    key.damper.partials.get(j).copied().unwrap_or(30.0).max(0.0)
                } else if key.damper.is_empty() {
                    30.0
                } else {
                    0.0
                };
                self.drive[i] = 1.0 - libm::expf(-self.free[i] / self.rate);
                self.gl[i] = gl;
                self.gr[i] = gr;
                self.key[i] = key.midi;
                self.re[i] = 0.0;
                self.im[i] = 0.0;
                self.modes += 1;
            }
        }
        // Silent padding up to the next lane.
        let end = self.modes.div_ceil(LANES) * LANES;
        for i in self.modes..end {
            self.drive[i] = 0.0;
            self.gl[i] = 0.0;
            self.gr[i] = 0.0;
            self.re[i] = 0.0;
            self.im[i] = 0.0;
            self.pr[i] = 0.0;
            self.pi[i] = 0.0;
        }
        self.active = false;
        self.quiet = 0;
        self.input = 0.0;
        self.update();
    }

    /// Set every resonator's pole from the keys' states. No allocation.
    pub fn update(&mut self) {
        // An open string's motion is far under a felt's grip depth: it
        // feels the felt's grip for a quiet string (LIVE.md problem 12).
        let grip = crate::resonator_piano::felt_grip(self.lift.clamp(0.0, 1.0), 0.0);
        // Stock tables use the original per-mode recurrence. Overtone
        // projects only between control edges at the supported rates.
        let mut refresh = true;
        if self.overtone {
            self.projection
                .flush(self.modes, &mut self.re, &mut self.im);
            refresh = self.projection.grip != grip || self.projection.held != self.sounding;
            self.projection.grip = grip;
            self.projection.held = self.sounding;
        }
        if refresh {
            for i in 0..self.modes {
                let k = usize::from(self.key[i]);
                let mut rate = self.free[i];
                if self.sounding[k] {
                    rate += SOUNDING_RATE;
                } else if self.damped[k] {
                    rate += self.felt[i] * grip;
                }
                let r = libm::expf(-rate / self.rate);
                self.pr[i] = r * self.c0[i];
                self.pi[i] = r * self.s0[i];
            }
            if self.overtone && self.projection.supported {
                self.projection.project(
                    self.modes,
                    &self.pr,
                    &self.pi,
                    &self.drive,
                    &self.gl,
                    &self.gr,
                );
            }
        }
        let mut energy = if self.overtone {
            self.board.energy()
        } else {
            0.0
        };
        for i in 0..self.modes {
            let e = self.re[i] * self.re[i] + self.im[i] * self.im[i];
            if e < 1.0e-24 {
                self.re[i] = 0.0;
                self.im[i] = 0.0;
            }
            energy = energy.max(e);
        }
        if energy < IDLE_FLOOR && self.quiet >= 2 {
            self.board.reset();
            self.active = false;
        }
        // A bank waking after a control edge runs directly to the next edge.
        self.projection.aligned = self.overtone
            && self.projection.supported
            && self.projection.valid
            && (self.active || self.input != 0.);
    }

    /// One frame: drive with `self.input` (then cleared), radiate both
    /// channels. No allocation.
    #[inline]
    pub fn process(&mut self) -> [f32; 2] {
        let x = self.input * self.level;
        self.input = 0.0;
        if x != 0.0 {
            self.active = true;
            self.quiet = 0;
        } else if !self.active {
            return [0.0; 2];
        }
        if self.projection.aligned {
            let strings = self
                .projection
                .sample(x, self.modes, &mut self.re, &mut self.im);
            return self.board.radiate(x, strings);
        }
        // Eight lanes at a time (the arrays are padded with silent modes:
        // zero drive and gains), so the loop stays in SIMD registers.
        let n = self.modes.div_ceil(LANES) * LANES;
        let (mut l, mut r) = ([0.0f32; LANES], [0.0f32; LANES]);
        let chunks = self.re[..n]
            .chunks_exact_mut(LANES)
            .zip(self.im[..n].chunks_exact_mut(LANES))
            .zip(self.pr[..n].chunks_exact(LANES))
            .zip(self.pi[..n].chunks_exact(LANES))
            .zip(self.drive[..n].chunks_exact(LANES))
            .zip(
                self.gl[..n]
                    .chunks_exact(LANES)
                    .zip(self.gr[..n].chunks_exact(LANES)),
            );
        for (((((re, im), pr), pi), d), (gl, gr)) in chunks {
            for j in 0..LANES {
                let a = pr[j] * re[j] - pi[j] * im[j] + d[j] * x;
                let b = pr[j] * im[j] + pi[j] * re[j];
                re[j] = a;
                im[j] = b;
                l[j] += gl[j] * b;
                r[j] += gr[j] * b;
            }
        }
        let strings = [l.iter().sum(), r.iter().sum()];
        if self.overtone {
            self.board.radiate(x, strings)
        } else {
            strings
        }
    }

    /// Count an update interval with no drive (for going idle).
    pub fn tick_quiet(&mut self, driven: bool) {
        if driven {
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(1);
        }
    }

    /// Silence the bank and release its owner.
    pub fn clear(&mut self) {
        self.re[..self.modes].fill(0.0);
        self.im[..self.modes].fill(0.0);
        self.sounding = [false; 128];
        self.projection.reset();
        self.board.reset();
        self.owner = None;
        self.active = false;
        self.input = 0.0;
    }

    /// Resonators in the bank.
    pub fn modes(&self) -> usize {
        self.modes
    }
}
