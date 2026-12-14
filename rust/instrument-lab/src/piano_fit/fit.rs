//! Fit the whole-keyboard laws on the fitted keys, measure how well they
//! hold on keys they never saw, and bake the tables the voice reads.
//!
//! **Split.** The sampled keys are A0, C1, Eb1 ... C8 (every third key).
//! Every fourth of them, starting at Eb1 (so Eb1, Eb2 ... Eb7), is held out:
//! nothing about it enters any law, any smoothing choice, any residual or
//! any donor. C8 is excluded (the recording sounds 94 cents sharp).
//!
//! **Laws** (all in [`law`]): B (Rigaud's two asymptotes); tuning derived
//! from B by octave matching ([`OctaveTuning`]; M1's cubic stretch is
//! still fitted, for comparison); P-spline surfaces in key and log2
//! partial number for the partial level at the reference velocity (after
//! the strike-position notch), the early and late decay, the strongest
//! unison mode's decay, and M1's two-stage and beat readings; key-only laws
//! for the excitation (its broadband slope and brightness per octave of
//! velocity), the strike position, the rise, the partial count and the
//! decay's velocity slope.
//!
//! **Velocity** is one excitation law per key ([`super::measure::excitation_db`]):
//! each partial's level at the reference velocity, plus
//! `slope (v - v_ref) + bright f/kHz log2(v / v_ref)` dB. The hammer prior shapes it: a
//! harder strike has a shorter contact, so its spectrum reaches higher, and
//! the gain grows with frequency as a power of velocity; it is never
//! negative.
//!
//! **Modes.** A fitted key plays the unison modes fitted to its own
//! recording ([`super::modes`]): the beating and the two-stage decay come
//! from one mode pair or triple. Every other key borrows the mode structure
//! (relative gains, phases, decays and detunes in cents) of the same
//! partial of a nearby fitted key, a seeded draw among the nearest below and
//! above, under its own laws' decay and level: real unisons are uneven,
//! and their unevenness is borrowed from measured ones rather than
//! invented.
//!
//! **Character.** With character on (the default), a law key's level and
//! decay take the donor's own residual from the law, so a law key is as
//! uneven as a recorded one, partial by partial. With it off they take the
//! law plus `w` times the fitted neighbours' residuals interpolated (`w`
//! learnt on the fitted keys), the best predictor of a key never heard.
use super::law::{Obs, OctaveTuning, RigaudB, Stretch, Surface};
use super::measure::{excitation_db, key_obs, KeyObs, PartialObs, TakeData, LIVES};
use super::modes::{envelope_db, TakeModes, C};
use note_dsp::resonator_piano::{Excitation, Key, Mode, Partial, MAX_PARTIALS, MODES_PER_PARTIAL};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The velocity the levels are anchored at (layer 9 of 16).
pub const REFERENCE_VELOCITY: f64 = 0.5625;
/// The excluded key (sounds 94 cents sharp).
pub const EXCLUDED: [u8; 1] = [108];
/// A raised-cosine ramp's 10-90 % rise is 0.59 of its length.
pub const RAMP_PER_RISE: f64 = 1.0 / 0.59;
/// Donors are fitted keys at most this many semitones away.
pub const DONOR_RANGE: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Fitted,
    HeldOut,
    Excluded,
    /// Never recorded.
    Unrecorded,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Fitted => "fitted",
            Role::HeldOut => "held-out",
            Role::Excluded => "excluded",
            Role::Unrecorded => "law",
        }
    }
}

/// Fitted keys a fit leaves out as well (BASS2.md's leave-one-key-out
/// renders): they take the held-out role, so no law, smoothing choice,
/// residual or donor sees them. Empty by default.
static LEAVE_OUT: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

/// Leave these sampled keys out of the next fits too ([`split`]).
pub fn set_leave_out(keys: &[u8]) {
    *LEAVE_OUT.lock().unwrap_or_else(|e| e.into_inner()) = keys.to_vec();
}

/// Whether [`split`] holds every fourth key out (true by default). An
/// oracle fit (`fit --hold none`) fits them too: BASS2.md swaps its keys'
/// parts into the held-out tables to see which law's miss is heard. Its
/// tables are never scored as held-out.
static HOLDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set whether [`split`] holds every fourth key out.
pub fn set_holding(on: bool) {
    HOLDING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Fitted keys [`bake`] plays as keys without a recording, from the laws
/// that saw them (PARTIALS.md's in-sample law floor). Empty by default.
static AS_LAW: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

/// Bake these fitted keys from the laws alone.
pub fn set_as_law(keys: &[u8]) {
    *AS_LAW.lock().unwrap_or_else(|e| e.into_inner()) = keys.to_vec();
}

/// Whether [`fit`] fits the bass law keys' own level law
/// ([`super::levels`], PARTIALS.md; on by default). Off, the fit and the
/// bake are BASS2's bit for bit.
static BASS_LEVELS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set whether [`fit`] fits the bass law keys' level law.
pub fn set_bass_levels(on: bool) {
    BASS_LEVELS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The roles of the sampled keys: every fourth from the third is held out,
/// and any key [`set_leave_out`] names.
pub fn split(sampled: &[u8]) -> BTreeMap<u8, Role> {
    let extra = LEAVE_OUT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut keys = sampled.to_vec();
    keys.sort_unstable();
    keys.dedup();
    keys.iter()
        .enumerate()
        .map(|(i, &k)| {
            let role = if EXCLUDED.contains(&k) {
                Role::Excluded
            } else if (i % 4 == 2 && HOLDING.load(std::sync::atomic::Ordering::Relaxed))
                || extra.contains(&k)
            {
                Role::HeldOut
            } else {
                Role::Fitted
            };
            (k, role)
        })
        .collect()
}

/// The partial-surface quantities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Q {
    /// Level at the reference velocity under the key's excitation law,
    /// with the strike-position notch taken out.
    Level,
    /// Early (first second) and late (from 2 s) decay. (Separate laws for
    /// one- and two-stage partials scored worse on held-out keys in M1.)
    Early,
    Late,
    TwoStage,
    Prompt,
    After,
    Knee,
    Beat,
    BeatHz,
    BeatDepth,
    /// log2 T60 of the strongest fitted unison mode at the reference
    /// velocity: what a borrowed mode structure is scaled to.
    Dominant,
}
pub const QS: [Q; 11] = [
    Q::Level,
    Q::Early,
    Q::Late,
    Q::TwoStage,
    Q::Prompt,
    Q::After,
    Q::Knee,
    Q::Beat,
    Q::BeatHz,
    Q::BeatDepth,
    Q::Dominant,
];
impl Q {
    pub fn name(self) -> &'static str {
        match self {
            Q::Level => "level dB (v ref, notch out)",
            Q::Early => "early decay log2 T60",
            Q::Late => "late decay log2 T60",
            Q::TwoStage => "two-stage share",
            Q::Prompt => "prompt log2 T60",
            Q::After => "aftersound log2 T60",
            Q::Knee => "knee s",
            Q::Beat => "beat share",
            Q::BeatHz => "beat log2 Hz",
            Q::BeatDepth => "beat depth dB",
            Q::Dominant => "strongest mode log2 T60",
        }
    }
    fn id(self) -> &'static str {
        match self {
            Q::Level => "level_db",
            Q::Early => "early_log2_t60",
            Q::Late => "late_log2_t60",
            Q::TwoStage => "two_stage_share",
            Q::Prompt => "prompt_log2_t60",
            Q::After => "after_log2_t60",
            Q::Knee => "knee_s",
            Q::Beat => "beat_share",
            Q::BeatHz => "beat_log2_hz",
            Q::BeatDepth => "beat_depth_db",
            Q::Dominant => "dominant_log2_t60",
        }
    }
    /// The observation and its weight (the level with the notch still in).
    pub(crate) fn read(self, p: &PartialObs) -> Option<(f64, f64)> {
        let audible = if p.below_top_db.is_finite() && p.below_top_db > 40.0 {
            0.3
        } else {
            1.0
        };
        // Decay readings of a partial 50 dB under the strongest are the noise's.
        let decay = !(p.below_top_db.is_finite() && p.below_top_db > 50.0);
        let audible = if decay || matches!(self, Q::Level) {
            audible
        } else {
            0.0
        };
        match self {
            Q::Level => p.lref.or(p.level.map(|l| l.0)).map(|l| (l, 1.0)),
            Q::Early => p.early.map(|v| (v, audible)),
            Q::Late => p.late.map(|v| (v, audible)),
            Q::TwoStage => p.two_stage.map(|v| (v, audible)),
            Q::Prompt => p.prompt.map(|v| (v, audible)),
            Q::After => p.after.map(|v| (v, audible)),
            Q::Knee => p.knee.map(|v| (v, audible)),
            Q::Beat => p.beat.map(|v| (v, audible)),
            Q::BeatHz => p.beat_hz.map(|v| (v, audible)),
            Q::BeatDepth => p.beat_depth.map(|v| (v, audible)),
            Q::Dominant => p.dominant.map(|v| (v, audible)),
        }
    }
    fn clamp(self, v: f64) -> f64 {
        match self {
            Q::TwoStage | Q::Beat => v.clamp(0.0, 1.0),
            Q::Early | Q::Late | Q::Prompt | Q::After | Q::Dominant => {
                v.clamp((0.05f64).log2(), (999.0f64).log2())
            }
            Q::Knee => v.clamp(0.15, 8.0),
            Q::BeatHz => v.clamp((0.1f64).log2(), (10.0f64).log2()),
            Q::BeatDepth => v.clamp(3.0, 20.0),
            Q::Level => v.min(0.0),
        }
    }
}

/// Key-only quantities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum K {
    Rise,
    Count,
    DecayVelocity,
    /// The excitation: broadband dB per unit velocity.
    Slope,
    /// The excitation: dB per octave of velocity per kHz.
    Bright,
    /// String length over the hammer's distance from the end.
    StrikeRatio,
}
pub const KS: [K; 6] = [
    K::Rise,
    K::Count,
    K::DecayVelocity,
    K::Slope,
    K::Bright,
    K::StrikeRatio,
];
impl K {
    pub fn name(self) -> &'static str {
        match self {
            K::Rise => "rise ms (log2)",
            K::Count => "partials (log2)",
            K::DecayVelocity => "decay log2 T60 per unit velocity",
            K::Slope => "excitation slope dB per unit velocity",
            K::Bright => "excitation brightness dB per octave of velocity per kHz",
            K::StrikeRatio => "strike ratio (length / hammer distance)",
        }
    }
    fn read(self, k: &KeyObs, strike: &BTreeMap<u8, f64>) -> Option<f64> {
        match self {
            K::Rise => k.rise_ms.is_finite().then(|| k.rise_ms.max(0.5).log2()),
            K::Count => Some((k.partials_found as f64).log2()),
            K::DecayVelocity => k.decay_velocity,
            K::Slope => k.excitation.map(|e| e.0),
            K::Bright => k.excitation.map(|e| e.1),
            K::StrikeRatio => strike.get(&k.midi).copied(),
        }
    }
}

pub const KEY_RANGE: (f64, f64) = (21.0, 108.0);
pub const X_RANGE: (f64, f64) = (0.0, 6.6);

/// The strike-position notch: a string struck at `1 / ratio` of its length
/// has partial `n` excited in proportion to `sin(pi n / ratio)`; the
/// hammer's width keeps the notch `floor` deep (power).
pub fn notch_db(n: usize, ratio: f64, floor: f64) -> f64 {
    let s = (std::f64::consts::PI * n as f64 / ratio).sin();
    10.0 * (s * s + floor).log10()
}

/// The fitted laws.
#[derive(Clone, Debug)]
pub struct Laws {
    pub b: RigaudB,
    /// M1's cubic, fitted for comparison only.
    pub stretch: Stretch,
    pub tuning: OctaveTuning,
    pub surfaces: BTreeMap<Q, Surface>,
    pub keyed: BTreeMap<K, Surface>,
    /// Neighbour residual weight per surface quantity.
    pub neighbour: BTreeMap<Q, f64>,
    /// The notch depth (power floor), `None` when no notch fitted better.
    pub notch_floor: Option<f64>,
}

impl Laws {
    pub fn q(&self, q: Q, key: f64, n: usize) -> f64 {
        q.clamp(self.surfaces[&q].eval(key, (n as f64).log2()))
    }
    pub fn k(&self, k: K, key: f64) -> f64 {
        self.keyed[&k].eval(key, 0.0)
    }
    pub fn cents(&self, key: f64) -> f64 {
        self.tuning.cents(key)
    }
    /// The notch at (key, n) from the strike law.
    pub fn notch(&self, key: f64, n: usize) -> f64 {
        match self.notch_floor {
            Some(f) => notch_db(n, self.k(K::StrikeRatio, key).clamp(5.0, 20.0), f),
            None => 0.0,
        }
    }
    /// The level law at (key, n), the notch put back.
    pub fn level(&self, key: f64, n: usize) -> f64 {
        Q::Level.clamp(self.surfaces[&Q::Level].eval(key, (n as f64).log2()) + self.notch(key, n))
    }
    /// The excitation law at `key`.
    pub fn excitation(&self, key: f64) -> (f64, f64) {
        (
            self.k(K::Slope, key).clamp(0.0, 100.0),
            self.k(K::Bright, key).clamp(0.0, 40.0),
        )
    }
}

/// One partial's fitted unison: its modes at the reference velocity, gains
/// such that the envelope's highest point in the first 150 ms is 1, phases
/// against the strongest mode, detunes from `hz`.
#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
    pub hz: f64,
    pub modes: Vec<Mode>,
    pub dominant: usize,
}

impl Structure {
    /// From a partial's fit at velocity `v`, T60s brought to the reference
    /// velocity with the key's decay slope.
    pub fn from_fit(fit: &super::modes::PartialFit, v: f64, decay_velocity: f64) -> Option<Self> {
        // The band's steady floor is not the string's.
        let mut fit = fit.clone();
        fit.modes.retain(|m| !m.is_floor());
        let fit = &fit;
        if fit.modes.is_empty() || fit.modes.len() > MODES_PER_PARTIAL {
            return None;
        }
        let mono = fit.mono();
        let poles: Vec<(C, C)> = fit
            .modes
            .iter()
            .zip(&mono)
            .map(|(m, a)| (m.s, *a))
            .collect();
        let peak = envelope_db(&poles, 0.005, 31)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max);
        if !peak.is_finite() {
            return None;
        }
        let scale = 10f64.powf(-peak / 20.0);
        let dominant =
            (0..mono.len()).max_by(|&a, &b| mono[a].norm().total_cmp(&mono[b].norm()))?;
        let base = mono[dominant].arg();
        let back = 2f64.powf(-decay_velocity * (v - REFERENCE_VELOCITY));
        // Pinned to the measured frequency: where the modes' sum peaks in
        // the window the analysis reads frequencies in (Hann, 2^16 samples
        // from 30 ms), the measured frequency is, so the beat survives and
        // the pitch does not move.
        let centre = long_window_peak(
            &fit.modes
                .iter()
                .zip(&mono)
                .map(|(m, a)| (m.s, *a))
                .collect::<Vec<_>>(),
        );
        let modes = fit
            .modes
            .iter()
            .zip(&mono)
            .map(|(m, a)| {
                let mut ph = a.arg() - base;
                while ph > std::f64::consts::PI {
                    ph -= std::f64::consts::TAU;
                }
                while ph < -std::f64::consts::PI {
                    ph += std::f64::consts::TAU;
                }
                Mode {
                    detune_hz: (m.hz() - centre) as f32,
                    t60: (m.t60() * back).clamp(0.02, 300.0) as f32,
                    gain: (a.norm() * scale) as f32,
                    phase: ph as f32,
                }
            })
            .collect();
        Some(Self {
            hz: fit.hz,
            modes,
            dominant,
        })
    }
    pub fn dominant_t60(&self) -> f64 {
        f64::from(self.modes[self.dominant].t60)
    }
    /// The same structure on a partial at `hz` whose strongest mode has
    /// T60 `t60`: decays in proportion, detunes in proportion to frequency
    /// (the same mistuning in cents).
    pub fn scaled(&self, hz: f64, t60: f64) -> Vec<Mode> {
        let k = t60 / self.dominant_t60();
        let f = hz / self.hz;
        self.modes
            .iter()
            .map(|m| Mode {
                detune_hz: (f64::from(m.detune_hz) * f) as f32,
                t60: (f64::from(m.t60) * k).clamp(0.02, 300.0) as f32,
                gain: m.gain,
                phase: m.phase,
            })
            .collect()
    }
}

/// Where the sum of modes `(s, amplitude)` peaks (Hz from the subband's
/// frequency) in the long window the analysis reads partial frequencies
/// in: Hann, 2^16 samples at 48 kHz from 30 ms, searched over +-1.5 Hz.
pub fn long_window_peak(modes: &[(C, C)]) -> f64 {
    let n = 65536usize;
    let rate = 48000.0;
    let step = 64;
    let power = |hz: f64| {
        let mut acc = C::new(0.0, 0.0);
        for i in (0..n).step_by(step) {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 0.5) / n as f64).cos();
            let t = 0.03 + i as f64 / rate;
            let mut z = C::new(0.0, 0.0);
            for (s, a) in modes {
                z += a * ((s - C::new(0.0, std::f64::consts::TAU * hz)) * t).exp();
            }
            acc += z * w;
        }
        acc.norm_sqr()
    };
    let (mut best, mut at) = (f64::NEG_INFINITY, 0.0);
    for i in -150..=150 {
        let hz = f64::from(i) * 0.01;
        let p = power(hz);
        if p > best {
            best = p;
            at = hz;
        }
    }
    at
}

/// The analyser's reading of modes over `span` seconds (complex sum with
/// their phases and detunes), `window` the analysis window in seconds.
pub fn read_structure(
    modes: &[Mode],
    span: f64,
    window: f64,
) -> crate::piano_study::partials::Life {
    let poles: Vec<(C, C)> = modes
        .iter()
        .map(|m| {
            (
                C::new(
                    -3.0 * std::f64::consts::LN_10 / f64::from(m.t60),
                    std::f64::consts::TAU * f64::from(m.detune_hz),
                ),
                C::from_polar(f64::from(m.gain), f64::from(m.phase)),
            )
        })
        .collect();
    let hop = 0.005;
    let db = envelope_db(&poles, hop, (span / hop) as usize);
    crate::piano_study::partials::life(
        &crate::piano_study::partials::Envelope { n: 0, hz: 0.0, db },
        hop,
        window,
    )
}

/// Analysis by synthesis on a fitted unison: every mode's T60 scaled
/// until the analyser reads the key's early decay (the median over its
/// layers), and the modes slower than the strongest scaled further until
/// it reads the late decay; six rounds, each move at most 2x, all within
/// 0.33-3x of the fit. The fit gives the structure (which modes, how far
/// apart, in what proportion); the readings over all four layers pin its
/// time scale, as the one layer it was fitted on cannot.
pub fn calibrate_structure(
    modes: &mut [Mode],
    early: f64,
    late: Option<f64>,
    span: f64,
    window: f64,
) {
    let start: Vec<f32> = modes.iter().map(|m| m.t60).collect();
    let dom = (0..modes.len())
        .max_by(|&a, &b| modes[a].gain.total_cmp(&modes[b].gain))
        .unwrap_or(0);
    let t60 = |s: Option<f64>| s.filter(|v| *v < 0.0).map(|v| -60.0 / v);
    for _ in 0..6 {
        let life = read_structure(modes, span, window);
        let mut done = true;
        let ke = t60(life.early_slope).map_or(1.0, |e| (early / e).clamp(0.5, 2.0));
        done &= (ke - 1.0).abs() < 0.03;
        let kl = match (late, t60(life.late_slope)) {
            (Some(t), Some(l)) => (t / l.min(999.0)).clamp(0.5, 2.0),
            _ => 1.0,
        };
        done &= (kl - 1.0).abs() < 0.03;
        let dom_t60 = modes[dom].t60;
        for (i, m) in modes.iter_mut().enumerate() {
            let k = if m.t60 > dom_t60 { ke * kl } else { ke };
            let t =
                (f64::from(m.t60) * k).clamp(f64::from(start[i]) * 0.33, f64::from(start[i]) * 3.0);
            m.t60 = t.clamp(0.02, 300.0) as f32;
        }
        if done {
            break;
        }
    }
}

/// Everything the fit produced.
pub struct FitResult {
    pub laws: Laws,
    pub body_laws: super::body::BodyLaws,
    pub body: BTreeMap<u8, super::body::KeyBody>,
    pub keys: BTreeMap<u8, KeyObs>,
    pub roles: BTreeMap<u8, Role>,
    /// Fitted keys' unisons, by (key, n).
    pub structures: BTreeMap<(u8, usize), Structure>,
    /// Each fitted key's measured strike ratio.
    pub strike: BTreeMap<u8, f64>,
    /// The bass law keys' level law (PARTIALS.md), when fitted.
    pub bass_levels: Option<super::levels::BassLevels>,
    pub report: String,
    pub json: Value,
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
}

/// Group takes by key and combine layers (decay law for long-window levels given).
fn observe(takes: &[TakeData], decay: &dyn Fn(u8, usize) -> f64) -> BTreeMap<u8, KeyObs> {
    let mut by: BTreeMap<u8, Vec<&TakeData>> = BTreeMap::new();
    for t in takes {
        by.entry(t.midi).or_default().push(t);
    }
    by.into_iter()
        .map(|(k, ts)| (k, key_obs(&ts, REFERENCE_VELOCITY, &|n| decay(k, n))))
        .collect()
}

/// The measured value of `q` at (key, n) as the surface sees it (the
/// level with the notch taken out).
fn surface_value(laws: &Laws, q: Q, k: &KeyObs, n: usize) -> Option<f64> {
    let p = k.partials.get(n - 1)?;
    let (v, _) = q.read(p)?;
    Some(if q == Q::Level {
        v - laws.notch(f64::from(k.midi), n)
    } else {
        v
    })
}

/// The residual of `q` at (key, n) against the law, if measured.
fn residual(laws: &Laws, q: Q, k: &KeyObs, n: usize) -> Option<f64> {
    let v = surface_value(laws, q, k, n)?;
    Some(v - laws.surfaces[&q].eval(f64::from(k.midi), (n as f64).log2()))
}

/// The nearest fitted keys below and above `key` (within 6 semitones).
fn neighbours(roles: &BTreeMap<u8, Role>, key: u8) -> (Option<u8>, Option<u8>) {
    let below = roles
        .iter()
        .filter(|(&k, &r)| r == Role::Fitted && k < key && key - k <= 6)
        .map(|(&k, _)| k)
        .max();
    let above = roles
        .iter()
        .filter(|(&k, &r)| r == Role::Fitted && k > key && k - key <= 6)
        .map(|(&k, _)| k)
        .min();
    (below, above)
}

/// The fitted neighbours' residual at (key, n), interpolated.
fn neighbour_residual(
    laws: &Laws,
    q: Q,
    keys: &BTreeMap<u8, KeyObs>,
    roles: &BTreeMap<u8, Role>,
    key: u8,
    n: usize,
) -> Option<f64> {
    let (lo, hi) = neighbours(roles, key);
    let r = |k: Option<u8>| k.and_then(|k| residual(laws, q, &keys[&k], n));
    match (lo, hi, r(lo), r(hi)) {
        (Some(a), Some(b), Some(ra), Some(rb)) => {
            let t = f64::from(key - a) / f64::from(b - a);
            Some(ra + t * (rb - ra))
        }
        (_, _, Some(ra), None) => Some(ra),
        (_, _, None, Some(rb)) => Some(rb),
        _ => None,
    }
}

/// The representative fit of (key, n): the layer nearest the reference
/// velocity with the smaller error (layers 7 and 11), else any.
pub fn representative(
    modes: &[TakeModes],
    key: u8,
    n: usize,
) -> Option<(&super::modes::PartialFit, f64)> {
    let mut c: Vec<(&super::modes::PartialFit, u8)> = modes
        .iter()
        .filter(|t| t.midi == key)
        .filter_map(|t| {
            t.partials
                .iter()
                .find(|p| p.0 == n)
                .map(|p| (&p.1, t.layer))
        })
        .filter(|(f, _)| !f.modes.is_empty())
        .collect();
    c.sort_by(|a, b| {
        let mid = |l: u8| u8::from(!(l == 7 || l == 11));
        (mid(a.1), a.0.error)
            .partial_cmp(&(mid(b.1), b.0.error))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    c.first().map(|(f, l)| (*f, f64::from(*l) / 16.0))
}

/// The strike ratio that best explains a key's levels against the level
/// surface (`floor` the notch depth): a grid over 6.5-13, Huber-like.
fn strike_ratio(levels: &[(usize, f64)], floor: f64) -> Option<f64> {
    if levels.len() < 10 {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    let mut r = 6.5;
    while r <= 13.0 + 1e-9 {
        let res: Vec<f64> = levels
            .iter()
            .map(|&(n, l)| l - notch_db(n, r, floor))
            .collect();
        let m = res.iter().sum::<f64>() / res.len() as f64;
        let c: f64 = res.iter().map(|v| (v - m).powi(2).min(36.0)).sum();
        if best.is_none_or(|b| c < b.1) {
            best = Some((r, c));
        }
        r += 0.05;
    }
    best.map(|b| b.0)
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// A key-only law (seven basis functions) on the fitted keys.
fn key_law(obs: Vec<Obs>) -> Option<(Surface, super::law::Fit)> {
    Surface::fit(&obs, KEY_RANGE, X_RANGE, 7, 1)
}

/// Velocity held out: fit `key`'s excitation on all its layers but
/// `hold`, predict `hold`'s levels; and the same with M1's per-partial line
/// in velocity. Squared errors over the partials within 50 dB of the
/// held layer's strongest.
fn velocity_holdout(k: &KeyObs, hold: u8) -> (Vec<f64>, Vec<f64>) {
    let u = |layer: u8| f64::from(layer) / 16.0;
    let train: Vec<(usize, f64, f64, f64)> = k
        .points
        .iter()
        .filter(|p| p.2 != hold)
        .map(|p| (p.0, p.1, u(p.2), p.3))
        .collect();
    let test: Vec<&(usize, f64, u8, f64)> = k.points.iter().filter(|p| p.2 == hold).collect();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let Some((g, br)) = super::measure::fit_excitation(&train, REFERENCE_VELOCITY) else {
        return (a, b);
    };
    let top = test.iter().map(|p| p.3).fold(f64::NEG_INFINITY, f64::max);
    for p in test.iter().filter(|p| p.3 >= top - 50.0) {
        let own: Vec<&(usize, f64, f64, f64)> = train.iter().filter(|t| t.0 == p.0).collect();
        if own.len() < 2 {
            continue;
        }
        let lref = mean(
            &own.iter()
                .map(|t| t.3 - excitation_db(g, br, t.1, t.2, REFERENCE_VELOCITY))
                .collect::<Vec<_>>(),
        );
        a.push(lref + excitation_db(g, br, p.1, u(p.2), REFERENCE_VELOCITY) - p.3);
        let line: Vec<(f64, f64)> = own.iter().map(|t| (t.2, t.3)).collect();
        let (i, s) = super::measure::line(&line);
        b.push(i + s * f64::from(p.2) / 16.0 - p.3);
    }
    (a, b)
}

/// The takes with each tracked partial's initial level replaced by its
/// mode fit's: the highest point in the first 150 ms of the fitted modes'
/// summed envelope (both channels' mean power, as the analysis reads a
/// level), floor modes left out. Partials without a fit keep the
/// analyser's level.
pub fn knock_free_levels(takes: &[TakeData], modes: &[TakeModes]) -> Vec<TakeData> {
    takes
        .iter()
        .map(|t| {
            let mut t = t.clone();
            let Some(fits) = modes.iter().find(|m| m.name == t.name) else {
                return t;
            };
            for life in t.lives.iter_mut() {
                let Some((_, f)) = fits.partials.iter().find(|(n, _)| *n == life.n) else {
                    continue;
                };
                let kept: Vec<_> = f.modes.iter().filter(|m| !m.is_floor()).collect();
                if kept.is_empty() {
                    continue;
                }
                let fit = super::modes::PartialFit {
                    modes: kept.into_iter().copied().collect(),
                    ..f.clone()
                };
                let poles: Vec<(C, C)> = fit
                    .modes
                    .iter()
                    .zip(fit.mono())
                    .map(|(m, a)| (m.s, a))
                    .collect();
                let peak = envelope_db(&poles, 0.005, 31)
                    .into_iter()
                    .fold(f64::NEG_INFINITY, f64::max);
                if peak.is_finite() && peak > -150.0 {
                    life.initial_db = peak;
                }
            }
            t
        })
        .collect()
}

/// Fit everything on the fitted keys of `takes`; the body ring is read
/// from the recordings themselves (`recordings`, the same takes by name),
/// and the unison modes from `modes` (every take's fit, [`super::modes`]).
pub fn fit(
    takes: &[TakeData],
    recordings: &[crate::piano_study::Take],
    modes: &[TakeModes],
    knock_free: bool,
    late_above_floor: bool,
) -> Result<FitResult, String> {
    // M3: with the knock modelled, partial levels come from the mode fits,
    // which leave the knock out, so its energy is not counted twice (once
    // in the partials the analyser reads through it, once in the knock).
    // The body ring still reads the recordings' own analysis.
    let original = takes;
    let mut swapped = if knock_free {
        knock_free_levels(takes, modes)
    } else {
        takes.to_vec()
    };
    // M3: with `late_above_floor`, every late decay the fit reads (laws,
    // calibration targets, the velocity slope) is the one read above the
    // recording's floor, where the room's noise no longer slows it.
    if late_above_floor {
        for t in swapped.iter_mut() {
            for l in t.lives.iter_mut() {
                l.late = l.late_floor;
            }
        }
    }
    let takes = &swapped[..];
    let sampled: Vec<u8> = takes.iter().map(|t| t.midi).collect();
    let roles = split(&sampled);
    let fitted = |k: u8| roles.get(&k) == Some(&Role::Fitted);
    let held = |k: u8| roles.get(&k) == Some(&Role::HeldOut);

    let surface_obs =
        |keys: &BTreeMap<u8, KeyObs>, q: Q, notch: &dyn Fn(u8, usize) -> f64| -> Vec<Obs> {
            keys.values()
                .filter(|k| fitted(k.midi))
                .flat_map(|k| {
                    k.partials.iter().filter_map(move |p| {
                        q.read(p).map(|(y, w)| Obs {
                            key: f64::from(k.midi),
                            x: (p.n as f64).log2(),
                            y: if q == Q::Level {
                                y - notch(k.midi, p.n)
                            } else {
                                y
                            },
                            w,
                        })
                    })
                })
                .filter(|o| o.y.is_finite() && o.w > 0.0)
                .collect()
        };

    // The partials beyond the tracked ones take their level from the long
    // window, brought back to the onset with an early-decay law: first a
    // nominal decay, then the law fitted with it.
    // Partial levels: the analyser's (the highest point in the first 150
    // ms) unless `knock_free`, when the mode fits' levels replace them
    // (M2 tried this without a knock model: the treble lost 5-10 dB of
    // loudness, which the knock carries there).
    let keys0 = observe(takes, &|_, _| -10.0);
    let (early0, _) = Surface::fit(
        &surface_obs(&keys0, Q::Early, &|_, _| 0.0),
        KEY_RANGE,
        X_RANGE,
        9,
        7,
    )
    .ok_or("no early-decay fit")?;
    let mut keys = observe(takes, &|k, n| {
        -60.0
            / Q::Early
                .clamp(early0.eval(f64::from(k), (n as f64).log2()))
                .exp2()
    });

    // The unison modes (fitted keys donate; held-out keys' fits are read
    // only for the report).
    let dvs: Vec<f64> = keys
        .values()
        .filter(|k| fitted(k.midi))
        .filter_map(|k| k.decay_velocity)
        .collect();
    let dv_typical = if dvs.is_empty() {
        0.0
    } else {
        crate::piano_study::median(&dvs)
    };
    let mut structures = BTreeMap::new();
    for (k, ko) in keys.iter_mut() {
        if !(fitted(*k) || held(*k)) {
            continue;
        }
        let dvo = ko.decay_velocity.unwrap_or(dv_typical).clamp(-2.0, 1.0);
        for n in 1..=ko.partials.len().min(LIVES) {
            let Some((f, v)) = representative(modes, *k, n) else {
                continue;
            };
            let Some(s) = Structure::from_fit(f, v, dvo) else {
                continue;
            };
            ko.partials[n - 1].dominant = Some(s.dominant_t60().log2());
            if fitted(*k) {
                structures.insert((*k, n), s);
            }
        }
    }

    // The level surface and the strike-position notch: for each notch
    // depth, each fitted key's strike ratio against the notch-free surface,
    // a law of the ratio, and the surface refitted with the law's notch;
    // the depth (or none) with the smallest cross-validated error wins.
    let (level0, level0_fit) = Surface::fit(
        &surface_obs(&keys, Q::Level, &|_, _| 0.0),
        KEY_RANGE,
        X_RANGE,
        14,
        12,
    )
    .ok_or("no level fit")?;
    struct NotchChoice {
        floor: Option<f64>,
        level: Surface,
        fit: super::law::Fit,
        strike: BTreeMap<u8, f64>,
        law: Option<(Surface, super::law::Fit)>,
    }
    let mut choices = vec![NotchChoice {
        floor: None,
        level: level0.clone(),
        fit: level0_fit.clone(),
        strike: BTreeMap::new(),
        law: None,
    }];
    for floor in [0.003, 0.01, 0.03, 0.1] {
        let strike: BTreeMap<u8, f64> = keys
            .values()
            .filter(|k| fitted(k.midi))
            .filter_map(|k| {
                let lv: Vec<(usize, f64)> = k
                    .partials
                    .iter()
                    .take(32)
                    .filter_map(|p| {
                        Q::Level.read(p).map(|(l, _)| {
                            (p.n, l - level0.eval(f64::from(k.midi), (p.n as f64).log2()))
                        })
                    })
                    .collect();
                strike_ratio(&lv, floor).map(|r| (k.midi, r))
            })
            .collect();
        let obs: Vec<Obs> = strike
            .iter()
            .map(|(&k, &r)| Obs {
                key: f64::from(k),
                x: 0.0,
                y: r,
                w: 1.0,
            })
            .collect();
        let Some(law) = key_law(obs) else { continue };
        let notch =
            |k: u8, n: usize| notch_db(n, law.0.eval(f64::from(k), 0.0).clamp(5.0, 20.0), floor);
        let Some((level, fit)) = Surface::fit(
            &surface_obs(&keys, Q::Level, &notch),
            KEY_RANGE,
            X_RANGE,
            14,
            12,
        ) else {
            continue;
        };
        choices.push(NotchChoice {
            floor: Some(floor),
            level,
            fit,
            strike,
            law: Some(law),
        });
    }
    let notch_report: Vec<(Option<f64>, f64, f64)> = choices
        .iter()
        .map(|c| (c.floor, c.fit.rms, c.fit.cv_rms))
        .collect();
    let chosen = choices
        .into_iter()
        .min_by(|a, b| a.fit.cv_rms.total_cmp(&b.fit.cv_rms))
        .unwrap();

    // Every other surface, and the key laws.
    let mut surfaces = BTreeMap::new();
    let mut fits: BTreeMap<String, super::law::Fit> = BTreeMap::new();
    surfaces.insert(Q::Level, chosen.level.clone());
    fits.insert(Q::Level.name().to_owned(), chosen.fit.clone());
    for q in QS.into_iter().filter(|q| *q != Q::Level) {
        let (s, f) = Surface::fit(
            &surface_obs(&keys, q, &|_, _| 0.0),
            KEY_RANGE,
            X_RANGE,
            9,
            7,
        )
        .ok_or_else(|| format!("no fit for {}", q.name()))?;
        fits.insert(q.name().to_owned(), f);
        surfaces.insert(q, s);
    }
    let mut keyed = BTreeMap::new();
    for kq in KS {
        let fit = if kq == K::StrikeRatio {
            match &chosen.law {
                Some(l) => Some(l.clone()),
                // No notch: a constant ratio that the voice never reads.
                None => key_law(vec![Obs {
                    key: 60.0,
                    x: 0.0,
                    y: 8.3,
                    w: 1.0,
                }]),
            }
        } else {
            let obs: Vec<Obs> = keys
                .values()
                .filter(|k| fitted(k.midi))
                .filter_map(|k| {
                    kq.read(k, &chosen.strike).map(|y| Obs {
                        key: f64::from(k.midi),
                        x: 0.0,
                        y,
                        w: 1.0,
                    })
                })
                .collect();
            key_law(obs)
        };
        let (s, f) = fit.ok_or_else(|| format!("no fit for {}", kq.name()))?;
        fits.insert(kq.name().to_owned(), f);
        keyed.insert(kq, s);
    }
    let bpts: Vec<(f64, f64, f64)> = keys
        .values()
        .filter(|k| fitted(k.midi))
        .filter_map(|k| k.b.map(|b| (f64::from(k.midi), b, 1.0)))
        .collect();
    let cpts: Vec<(f64, f64, f64)> = keys
        .values()
        .filter(|k| fitted(k.midi))
        .map(|k| (f64::from(k.midi), k.cents, 1.0))
        .collect();
    let b = RigaudB::fit(&bpts);
    let mut laws = Laws {
        b,
        stretch: Stretch::fit(&cpts),
        tuning: OctaveTuning::fit(&cpts, b),
        surfaces,
        keyed,
        neighbour: BTreeMap::new(),
        notch_floor: chosen.floor,
    };

    // Neighbour weights, from the fitted keys only.
    for q in QS {
        let (mut num, mut den) = (0.0, 0.0);
        for k in keys.values().filter(|k| fitted(k.midi)) {
            // Leave this key out of its own neighbourhood.
            let mut others = roles.clone();
            others.insert(k.midi, Role::HeldOut);
            for n in 1..=k.partials.len() {
                if let (Some(r), Some(rh)) = (
                    residual(&laws, q, k, n),
                    neighbour_residual(&laws, q, &keys, &others, k.midi, n),
                ) {
                    num += r * rh;
                    den += rh * rh;
                }
            }
        }
        laws.neighbour.insert(
            q,
            if den > 0.0 {
                (num / den).clamp(0.0, 1.0)
            } else {
                0.0
            },
        );
    }

    // The body ring.
    let pairs: Vec<(&crate::piano_study::Take, &TakeData)> = recordings
        .iter()
        .filter_map(|r| original.iter().find(|t| t.name == r.name).map(|t| (r, t)))
        .collect();
    let bodies = crate::piano_study::study::parallel(
        &pairs,
        crate::piano_study::study::threads(),
        |(r, t)| super::body::measure_take(r, t),
    );
    let bodies: Vec<super::body::TakeBody> = bodies.into_iter().collect::<Result<_, _>>()?;
    let mut body = BTreeMap::new();
    for k in keys.keys() {
        let mine: Vec<&super::body::TakeBody> = bodies.iter().filter(|b| b.midi == *k).collect();
        if !mine.is_empty() {
            body.insert(*k, super::body::key_body(&mine));
        }
    }
    let body_laws = super::body::fit_laws(&body, &roles).ok_or("no body fit")?;

    let mut report = report(
        &laws,
        &keys,
        &roles,
        &fits,
        &notch_report,
        &chosen.strike,
        &body_laws,
        takes,
        &structures,
    );
    // PARTIALS.md: the bass law keys' own level law.
    let bass_levels = if BASS_LEVELS.load(std::sync::atomic::Ordering::Relaxed) {
        super::levels::fit(
            &keys,
            &roles,
            &|k, n| laws.notch(f64::from(k), n),
            &laws.surfaces[&Q::Level],
        )
    } else {
        None
    };
    if let Some(bl) = &bass_levels {
        report.push_str(&bl.report);
    }
    let mut json = json!({
        "format": "note.piano-laws/2",
        "reference_velocity": REFERENCE_VELOCITY,
        "split": {
            "fitted": roles.iter().filter(|(_, &r)| r == Role::Fitted).map(|(&k, _)| k).collect::<Vec<_>>(),
            "held_out": roles.iter().filter(|(_, &r)| r == Role::HeldOut).map(|(&k, _)| k).collect::<Vec<_>>(),
            "excluded": roles.iter().filter(|(_, &r)| r == Role::Excluded).map(|(&k, _)| k).collect::<Vec<_>>(),
        },
        "tuning": {"model": "octave matching on the B law (Rigaud)", "a4_offset_cents": laws.tuning.offset,
                   "octave_type_a0_c8": [laws.tuning.ln_m.0.exp(), laws.tuning.ln_m.1.exp()]},
        "stretch_cents_m1": {"x": "(key - 69) / 39", "coef": laws.stretch.coef},
        "b_rigaud": {"bass": [laws.b.bass.0, laws.b.bass.1], "treble": [laws.b.treble.0, laws.b.treble.1]},
        "notch_floor": laws.notch_floor,
        "surfaces": Value::Object(QS.iter().map(|q| {
            let s = &laws.surfaces[q];
            (q.id().to_owned(), json!({"key_range": s.key_range, "x": "log2 n", "x_range": s.x_range, "basis": [s.nk, s.nx],
                "lambda": [s.lambda.0, s.lambda.1], "coef": s.coef.iter().map(|c| crate::piano_study::r(*c, 6)).collect::<Vec<_>>(),
                "neighbour_weight": crate::piano_study::r(laws.neighbour[q], 3)}))
        }).collect()),
        "key_laws": Value::Object(KS.iter().map(|k| {
            let s = &laws.keyed[k];
            (format!("{k:?}").to_lowercase(), json!({"key_range": s.key_range, "basis": [s.nk, 1], "lambda": s.lambda.0,
                "coef": s.coef.iter().map(|c| crate::piano_study::r(*c, 6)).collect::<Vec<_>>()}))
        }).collect()),
    });
    if let Some(bl) = &bass_levels {
        json["bass_levels"] = bl.json.clone();
    }
    Ok(FitResult {
        laws,
        body_laws,
        body,
        keys,
        roles,
        structures,
        strike: chosen.strike,
        bass_levels,
        report,
        json,
    })
}

#[allow(clippy::too_many_arguments)]
fn report(
    laws: &Laws,
    keys: &BTreeMap<u8, KeyObs>,
    roles: &BTreeMap<u8, Role>,
    fits: &BTreeMap<String, super::law::Fit>,
    notch_report: &[(Option<f64>, f64, f64)],
    strike: &BTreeMap<u8, f64>,
    body_laws: &super::body::BodyLaws,
    takes: &[TakeData],
    structures: &BTreeMap<(u8, usize), Structure>,
) -> String {
    let fitted = |k: u8| roles.get(&k) == Some(&Role::Fitted);
    let mut md = String::new();
    let _ = writeln!(md, "# Piano laws (M2 fit)\n");
    let list = |role: Role| -> String {
        roles
            .iter()
            .filter(|(_, &r)| r == role)
            .map(|(&k, _)| crate::piano_study::note_name(k))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let _ = writeln!(
        md,
        "Fitted keys: {}  \nHeld out (never seen by any law, smoothing choice, residual or donor): {}  \nExcluded: {}\n",
        list(Role::Fitted),
        list(Role::HeldOut),
        list(Role::Excluded)
    );
    let held: Vec<&KeyObs> = keys
        .values()
        .filter(|k| roles.get(&k.midi) == Some(&Role::HeldOut))
        .collect();
    let fit_keys: Vec<&KeyObs> = keys.values().filter(|k| fitted(k.midi)).collect();

    // Tuning.
    let res = |ks: &[&KeyObs], f: &dyn Fn(f64) -> f64| {
        rms(&ks
            .iter()
            .map(|k| k.cents - f(f64::from(k.midi)))
            .collect::<Vec<_>>())
    };
    // Leave-one-key-out for both tuning laws.
    let (mut cv_cubic, mut cv_oct) = (Vec::new(), Vec::new());
    for k in &fit_keys {
        let pts: Vec<(f64, f64, f64)> = fit_keys
            .iter()
            .filter(|o| o.midi != k.midi)
            .map(|o| (f64::from(o.midi), o.cents, 1.0))
            .collect();
        let kf = f64::from(k.midi);
        cv_cubic.push(k.cents - Stretch::fit(&pts).cents(kf));
        cv_oct.push(k.cents - OctaveTuning::fit(&pts, laws.b).cents(kf));
    }
    let _ = writeln!(md, "## Tuning and inharmonicity\n");
    let _ = writeln!(
        md,
        "- Tuning from B (octave matching): A4 {:+.2} cents; octave type {:.2} at A0 sliding to {:.2} at C8 (1 = 2:1, 2 = 4:2, 3 = 6:3).",
        laws.tuning.offset,
        laws.tuning.ln_m.0.exp(),
        laws.tuning.ln_m.1.exp()
    );
    let _ = writeln!(
        md,
        "- M1's cubic stretch, for comparison: {:.2} + {:.2} x + {:.2} x^2 + {:.2} x^3 (x = (key - 69) / 39).",
        laws.stretch.coef[0], laws.stretch.coef[1], laws.stretch.coef[2], laws.stretch.coef[3]
    );
    let _ = writeln!(
        md,
        "- B (Rigaud): exp({:.4} k {:+.3}) + exp({:.4} k {:+.3}).\n",
        laws.b.bass.0, laws.b.bass.1, laws.b.treble.0, laws.b.treble.1
    );
    let _ = writeln!(md, "| tuning law | parameters | fitted RMS, cents | leave-one-key-out RMS | held-out RMS |\n|---|---:|---:|---:|---:|");
    let _ = writeln!(
        md,
        "| from B, octave matching | 3 | {:.2} | {:.2} | {:.2} |",
        res(&fit_keys, &|k| laws.tuning.cents(k)),
        rms(&cv_oct),
        res(&held, &|k| laws.tuning.cents(k))
    );
    let _ = writeln!(
        md,
        "| cubic stretch (M1) | 4 | {:.2} | {:.2} | {:.2} |\n",
        res(&fit_keys, &|k| laws.stretch.cents(k)),
        rms(&cv_cubic),
        res(&held, &|k| laws.stretch.cents(k))
    );
    let _ = writeln!(md, "| key | role | cents measured | from B | cubic | B measured | law |\n|---|---|---:|---:|---:|---:|---:|");
    for k in keys.values() {
        let kf = f64::from(k.midi);
        let _ = writeln!(
            md,
            "| {} | {} | {:.1} | {:.1} | {:.1} | {} | {:.2e} |",
            crate::piano_study::note_name(k.midi),
            roles[&k.midi].name(),
            k.cents,
            laws.tuning.cents(kf),
            laws.stretch.cents(kf),
            k.b.map_or("-".into(), |b| format!("{b:.2e}")),
            laws.b.b(kf)
        );
    }

    // Excitation.
    let _ = writeln!(md, "\n## Velocity: the excitation law\n");
    let _ = writeln!(
        md,
        "Each key: every partial's level at v = {REFERENCE_VELOCITY} plus slope x (v - v_ref) + brightness x f/kHz x log2(v / v_ref) dB. Key laws on the fitted keys.\n"
    );
    let _ = writeln!(md, "| key | role | slope dB per unit v (law) | brightness dB/oct/kHz (law) | strike ratio (law) |\n|---|---|---:|---:|---:|");
    for k in keys.values() {
        let kf = f64::from(k.midi);
        let (ls, lb) = laws.excitation(kf);
        let _ = writeln!(
            md,
            "| {} | {} | {} ({:.1}) | {} ({:.2}) | {} ({:.2}) |",
            crate::piano_study::note_name(k.midi),
            roles[&k.midi].name(),
            k.excitation.map_or("-".into(), |e| format!("{:.1}", e.0)),
            ls,
            k.excitation.map_or("-".into(), |e| format!("{:.2}", e.1)),
            lb,
            strike
                .get(&k.midi)
                .map_or("-".into(), |r| format!("{r:.2}")),
            laws.k(K::StrikeRatio, kf)
        );
    }
    // Held-out velocities.
    let _ = writeln!(
        md,
        "\n### Held-out velocities\n\nEach key's own law fitted on three of its four layers predicts the fourth (partials within 50 dB of that take's strongest; RMS dB). Beside it, M1's form on the same layers: a line in velocity per partial (M1 also had a per-key curvature, which needs all four layers). Layers 7 and 11 are interpolated, 3 and 15 extrapolated.\n\n| keys | register | layer 7 from 3, 11, 15 | layer 11 from 3, 7, 15 | layer 3 from 7, 11, 15 | layer 15 from 3, 7, 11 |\n|---|---|---|---|---|---|"
    );
    for role in [Role::HeldOut, Role::Fitted] {
        for reg in ["bass", "middle", "treble", "all"] {
            let ks: Vec<&KeyObs> = keys
                .values()
                .filter(|k| roles.get(&k.midi) == Some(&role))
                .filter(|k| reg == "all" || crate::piano_study::register(k.midi) == reg)
                .collect();
            if ks.is_empty() {
                continue;
            }
            let mut cells = Vec::new();
            for hold in [7u8, 11, 3, 15] {
                let (mut a, mut b) = (Vec::new(), Vec::new());
                for k in &ks {
                    let (x, y) = velocity_holdout(k, hold);
                    a.extend(x);
                    b.extend(y);
                }
                cells.push(format!("**{:.1}** (M1 form {:.1})", rms(&a), rms(&b)));
            }
            let _ = writeln!(md, "| {} | {reg} | {} |", role.name(), cells.join(" | "));
        }
    }
    let ex_held: Vec<(f64, f64)> = held
        .iter()
        .filter_map(|k| {
            let (ls, lb) = laws.excitation(f64::from(k.midi));
            k.excitation.map(|e| (e.0 - ls, e.1 - lb))
        })
        .collect();
    let _ = writeln!(
        md,
        "\nThe key laws on the held-out keys: slope RMS {:.2} dB per unit velocity, brightness RMS {:.2} dB/oct/kHz.",
        rms(&ex_held.iter().map(|e| e.0).collect::<Vec<_>>()),
        rms(&ex_held.iter().map(|e| e.1).collect::<Vec<_>>())
    );

    // Levels from the laws alone on the held-out keys, every layer.
    {
        let (mut raw, mut shape) = (Vec::new(), Vec::new());
        for k in &held {
            let kf = f64::from(k.midi);
            let (ls, lb) = laws.excitation(kf);
            for layer in k.layers.clone() {
                let v = f64::from(layer) / 16.0;
                let pts: Vec<&(usize, f64, u8, f64)> = k
                    .points
                    .iter()
                    .filter(|p| p.2 == layer && p.0 <= 16)
                    .collect();
                let top = pts.iter().map(|p| p.3).fold(f64::NEG_INFINITY, f64::max);
                let e: Vec<f64> = pts
                    .iter()
                    .filter(|p| p.3 >= top - 70.0)
                    .map(|p| {
                        laws.level(kf, p.0) + excitation_db(ls, lb, p.1, v, REFERENCE_VELOCITY)
                            - p.3
                    })
                    .collect();
                if e.is_empty() {
                    continue;
                }
                let m = mean(&e);
                raw.push(rms(&e));
                shape.push(rms(&e.iter().map(|v| v - m).collect::<Vec<_>>()));
            }
        }
        let _ = writeln!(
            md,
            "\nHeld-out takes predicted from the laws alone (no render), partials 1-16 within 70 dB of the strongest: level RMS {:.1} dB per take on average, {:.1} dB with each take's mean offset removed (its spectral shape).",
            mean(&raw),
            mean(&shape)
        );
    }

    // The notch.
    let _ = writeln!(md, "\n## The strike-position notch\n\nThe level surface fitted with no notch and with the notch at each depth (strike ratio per fitted key against the notch-free surface, then a key law of it). The smallest cross-validated error chooses.\n\n| notch depth (power floor) | fitted RMS dB | CV RMS dB |\n|---|---:|---:|");
    for (f, r, cv) in notch_report {
        let _ = writeln!(
            md,
            "| {} | {:.2} | {:.2} |",
            f.map_or("none".to_string(), |f| format!(
                "{f} ({:.0} dB)",
                10.0 * f.log10()
            )),
            r,
            cv
        );
    }

    // Partial laws.
    let _ = writeln!(md, "\n## Partial laws\n\nRMS residuals: on the fitted keys; leave-one-key-out on the fitted keys (CV); on the held-out keys by the law alone and by the law plus the neighbours' residuals at weight w (w chosen on the fitted keys).\n");
    let _ = writeln!(md, "| law | points | smoothing (key, n) | fitted RMS | CV RMS | held-out RMS, law | w | held-out RMS, law + w neighbours |\n|---|---:|---|---:|---:|---:|---:|---:|");
    for q in QS {
        let f = &fits[q.name()];
        let s = &laws.surfaces[&q];
        let w = laws.neighbour[&q];
        let (mut law_only, mut with_n) = (Vec::new(), Vec::new());
        for k in &held {
            for n in 1..=k.partials.len() {
                if let Some(r) = residual(laws, q, k, n) {
                    law_only.push(r);
                    let nr = neighbour_residual(laws, q, keys, roles, k.midi, n).unwrap_or(0.0);
                    with_n.push(r - w * nr);
                }
            }
        }
        let _ = writeln!(
            md,
            "| {} | {} | {:.2}, {:.2} | {:.3} | {:.3} | {:.3} | {:.2} | {:.3} |",
            q.name(),
            f.points,
            s.lambda.0,
            s.lambda.1,
            f.rms,
            f.cv_rms,
            rms(&law_only),
            w,
            rms(&with_n)
        );
    }
    let _ = writeln!(
        md,
        "\n| key law | points | fitted RMS | CV RMS | held-out RMS |\n|---|---:|---:|---:|---:|"
    );
    for kq in KS {
        let f = &fits[kq.name()];
        let h: Vec<f64> = held
            .iter()
            .filter_map(|k| {
                kq.read(k, strike)
                    .map(|y| y - laws.k(kq, f64::from(k.midi)))
            })
            .collect();
        let _ = writeln!(
            md,
            "| {} | {} | {:.3} | {:.3} | {:.3} |",
            kq.name(),
            f.points,
            f.rms,
            f.cv_rms,
            rms(&h)
        );
    }

    // The unisons.
    let count = |k: usize| structures.values().filter(|s| s.modes.len() == k).count();
    let _ = writeln!(
        md,
        "\n## The unison modes\n\n{} fitted partials (partials 1-{LIVES} of the fitted keys) have their modes from the recordings: {} one-mode, {} two-mode, {} three-mode.",
        structures.len(),
        count(1),
        count(2),
        count(3)
    );

    // How far the laws can see.
    {
        let (mut law_e, mut law_l, mut pitch_oct, mut pitch_cubic) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // M3: the rise, as the law of the fitted keys' rises predicts it.
        let mut rise: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for t in takes
            .iter()
            .filter(|t| roles.get(&t.midi) == Some(&Role::HeldOut))
        {
            let kf = f64::from(t.midi);
            let dv = t.velocity - REFERENCE_VELOCITY;
            let slope = laws.k(K::DecayVelocity, kf) * dv;
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for l in t.lives.iter().take(8) {
                let read = |s: Option<f64>| {
                    s.filter(|v| *v < -0.12)
                        .map(|v| (-60.0 / v).min(999.0).log2())
                };
                if let Some(e) = read(l.early) {
                    a.push((e - laws.q(Q::Early, kf, l.n) - slope).abs());
                }
                if let Some(e) = read(l.late) {
                    b.push((e - laws.q(Q::Late, kf, l.n) - slope).abs());
                }
            }
            if !a.is_empty() {
                law_e.push(crate::piano_study::median(&a));
            }
            if !b.is_empty() {
                law_l.push(crate::piano_study::median(&b));
            }
            if t.rise_ms.is_finite() {
                let e = (laws.k(K::Rise, kf).exp2() - t.rise_ms).abs();
                rise.entry(crate::piano_study::register(t.midi))
                    .or_default()
                    .push(e);
                rise.entry("all").or_default().push(e);
            }
            let cents = 1200.0 * (t.pitch_hz / crate::piano_study::nominal_hz(kf)).log2();
            pitch_oct.push((cents - laws.tuning.cents(kf)).abs());
            pitch_cubic.push((cents - laws.stretch.cents(kf)).abs());
        }
        let _ = writeln!(
            md,
            "\n## How far the laws can see (held-out takes, no render)\n\nEach held-out take's own measurements predicted straight from the laws, scored as compare scores a render (pitch: |cents| of partial 1; decay: per take the median over partials 1-8 of |log2 T60 ratio|, then the mean). A render of the law cannot score better than this on these keys.\n\n| | law |\n|---|---:|\n| pitch, cents (tuning from B) | {:.2} |\n| pitch, cents (M1's cubic) | {:.2} |\n| early decay, octaves | {:.2} |\n| late decay, octaves | {:.2} |",
            mean(&pitch_oct),
            mean(&pitch_cubic),
            mean(&law_e),
            mean(&law_l)
        );
        let get = |r: &str| rise.get(r).map_or(f64::NAN, |v| mean(v));
        let _ = writeln!(
            md,
            "| rise, ms (the fitted keys' rise law; bass / middle / treble / all) | {:.1} / {:.1} / {:.1} / {:.1} |",
            get("bass"),
            get("middle"),
            get("treble"),
            get("all")
        );
    }
    let _ = writeln!(md, "\n## Body ring (bands free of partials)\n\n| body law | points | fitted RMS | CV RMS |\n|---|---:|---:|---:|");
    for (name, f) in [
        "50-500 ms level dB (v ref)",
        "velocity slope dB/unit",
        "log2 T60",
    ]
    .iter()
    .zip(&body_laws.fits)
    {
        let _ = writeln!(
            md,
            "| {name} | {} | {:.3} | {:.3} |",
            f.points, f.rms, f.cv_rms
        );
    }
    md
}

/// A deterministic dither in [0, 1) for (key, n, salt): which partials of
/// a law key are two-stage or beat, at the law's share.
pub fn dither(key: u8, n: usize, salt: u32) -> f64 {
    let mut h = (u32::from(key) << 16) ^ (n as u32) ^ salt.wrapping_mul(0x9e37_79b9);
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    f64::from(h) / 4_294_967_296.0
}

/// One partial's values, from the measurement or the law (+ neighbours).
struct PartialValues {
    early: f64,
    late: f64,
    two_stage: bool,
    prompt: f64,
    after: f64,
    knee: f64,
    beat: bool,
    beat_hz: f64,
    beat_depth: f64,
}

/// The modes of one partial (gains summing to 1 at the onset), and which
/// mode the beat partner (the last mode) follows.
///
/// A partial whose late decay is slower than its early one is a prompt
/// mode and an aftersound mode meeting at the knee (a one-stage partial's
/// "knee" is put at 1.2 s, between the early and late lines); a beating
/// partial adds a partner detuned by the beat rate following the slowest
/// mode. (Detuning the aftersound itself, Weinreich-style, with the
/// partner on the prompt read worse: more two-stage and fewer beating
/// partials than the recordings.)
pub fn modes(
    two_stage: bool,
    early_t60: f64,
    late_t60: f64,
    prompt_t60: f64,
    after_t60: f64,
    knee: f64,
    beat: Option<(f64, f64)>,
) -> ([Mode; MODES_PER_PARTIAL], u8, Option<usize>) {
    let mut out = [Mode::default(); MODES_PER_PARTIAL];
    // (prompt T60, after T60, knee)
    let (p, a, tk) = if two_stage {
        (prompt_t60, after_t60, knee)
    } else {
        (early_t60, late_t60, 1.2)
    };
    let sp = -60.0 / p;
    let sa = -60.0 / a;
    let mut count;
    // One mode when the stages are within 15 % (or the late one is faster).
    if a <= p * 1.15 {
        let t = if two_stage { p } else { (p * a).sqrt() };
        out[0] = Mode {
            detune_hz: 0.0,
            t60: t as f32,
            gain: 1.0,
            phase: 0.0,
        };
        count = 1;
    } else {
        // The aftersound mode's line meets the prompt's at the knee.
        let gap_db = (sa - sp) * tk;
        let ga = 10f64.powf(-gap_db / 20.0);
        let total = 1.0 + ga;
        out[0] = Mode {
            detune_hz: 0.0,
            t60: p as f32,
            gain: (1.0 / total) as f32,
            phase: 0.0,
        };
        out[1] = Mode {
            detune_hz: 0.0,
            t60: a as f32,
            gain: (ga / total) as f32,
            phase: 0.0,
        };
        count = 2;
    }
    let mut host = None;
    if let Some((hz, depth)) = beat {
        // Two components of ratio rho swing 20 log10((1 + rho) / (1 - rho)).
        let g = 10f64.powf(depth.clamp(0.5, 20.0) / 20.0);
        let rho = (g - 1.0) / (g + 1.0);
        let h = count - 1;
        out[count] = Mode {
            detune_hz: hz as f32,
            t60: out[h].t60,
            gain: (f64::from(out[h].gain) * rho) as f32,
            phase: 0.0,
        };
        count += 1;
        host = Some(h);
    }
    (out, count as u8, host)
}

/// How the bake fills keys it has no recording of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Law keys take their donor's residuals in level and decay (on), or
    /// the law plus the weighted neighbour residuals (off).
    pub character: bool,
    /// Play the fitted unison modes (on), or M1's modes built from the
    /// decay readings' laws (off: the M2 ablation).
    pub coupled: bool,
    /// The body ring builds over its first tens of milliseconds (M3) rather
    /// than starting whole at the strike.
    pub ring_build: bool,
    /// BASS2: on law keys up to this key, a borrowed unison is calibrated
    /// to the key's early and late decay laws, as a fitted key's own unison
    /// is to its readings (0: only its strongest mode's decay is set, as
    /// before).
    pub calibrate_borrowed_top: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            character: true,
            coupled: true,
            ring_build: true,
            calibrate_borrowed_top: 0,
        }
    }
}

/// The donor of (key, n): a fitted key other than `key`, within
/// [`DONOR_RANGE`] semitones, with a fitted unison on partial `n`; the
/// nearest below or above, drawn (seeded) in inverse proportion to their
/// distance.
pub fn donor(result: &FitResult, key: u8, n: usize) -> Option<u8> {
    let has = |k: u8| k != key && result.structures.contains_key(&(k, n));
    let below = (key.saturating_sub(DONOR_RANGE)..key)
        .rev()
        .find(|&k| has(k));
    let above = (key + 1..=key.saturating_add(DONOR_RANGE).min(127)).find(|&k| has(k));
    match (below, above) {
        (Some(a), Some(b)) => {
            let (wa, wb) = (1.0 / f64::from(key - a), 1.0 / f64::from(b - key));
            Some(if dither(key, n, 3) < wa / (wa + wb) {
                a
            } else {
                b
            })
        }
        (a, b) => a.or(b),
    }
}

/// A key's strings as the bake tunes them: its f0 (partial 1 at the
/// pitch) and B, measured on fitted keys and the laws' elsewhere.
pub fn strings_f0_b(result: &FitResult, midi: u8) -> (f64, f64) {
    let laws = &result.laws;
    let kf = f64::from(midi);
    let role = result.roles.get(&midi).copied().unwrap_or(Role::Unrecorded);
    let measured = (role == Role::Fitted).then(|| &result.keys[&midi]);
    let law_b = laws.b.b(kf);
    let (cents, b) = match measured {
        Some(k) => (k.cents, k.b.unwrap_or(law_b)),
        None => (laws.cents(kf), law_b),
    };
    let nominal = crate::piano_study::nominal_hz(kf);
    (nominal * 2f64.powf(cents / 1200.0) / (1.0 + b).sqrt(), b)
}

/// The strike ratio's law at `midi` (string length over the hammer's
/// distance from the agraffe).
pub fn strike_ratio_law(result: &FitResult, midi: u8) -> f64 {
    result.laws.k(K::StrikeRatio, f64::from(midi))
}

/// Bake the tables for every key A0-C8.
pub fn bake(result: &FitResult, options: Options) -> Vec<(Key, Role)> {
    let laws = &result.laws;
    let midis: Vec<u8> = (21u8..=108).collect();
    crate::piano_study::study::parallel(&midis, crate::piano_study::study::threads(), |&midi| {
        let role = result.roles.get(&midi).copied().unwrap_or(Role::Unrecorded);
        let kf = f64::from(midi);
        let as_law = AS_LAW
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&midi);
        let measured = (role == Role::Fitted && !as_law).then(|| &result.keys[&midi]);
        let nominal = crate::piano_study::nominal_hz(kf);
        let law_b = laws.b.b(kf);
        let (cents, b) = match measured {
            Some(k) => (k.cents, k.b.unwrap_or(law_b)),
            None => (laws.cents(kf), law_b),
        };
        // f0 such that partial 1 sits at the pitch.
        let f0 = nominal * 2f64.powf(cents / 1200.0) / (1.0 + b).sqrt();
        let count = match measured {
            Some(k) => k.partials.len(),
            None => laws.k(K::Count, kf).exp2().round() as usize,
        }
        .clamp(1, MAX_PARTIALS);
        let rise_ms = match measured.filter(|k| k.rise_ms.is_finite()) {
            Some(k) => k.rise_ms,
            None => laws.k(K::Rise, kf).exp2(),
        };
        let decay_velocity = match measured.and_then(|k| k.decay_velocity) {
            Some(d) => d,
            None => laws.k(K::DecayVelocity, kf),
        }
        .clamp(-2.0, 1.0);
        let (slope, bright) = match measured.and_then(|k| k.excitation) {
            Some(e) => e,
            None => laws.excitation(kf),
        };
        let value = |q: Q, n: usize| -> f64 {
            if let Some(k) = measured {
                let p = k.partials.get(n - 1);
                if let Some((v, w)) = p.and_then(|p| q.read(p)) {
                    if v.is_finite() && w > 0.0 {
                        return q.clamp(v);
                    }
                }
                // A late decay the recording could not read (the partial
                // was in the noise by 2 s) is its aftersound, else its
                // early decay: never a law's guess at a slower one.
                if let Some(p) = p {
                    let own = match q {
                        Q::Late | Q::After => p.after.or(p.early),
                        Q::Early | Q::Prompt => p.early,
                        _ => None,
                    };
                    if let Some(v) = own {
                        return q.clamp(v);
                    }
                }
                return laws.q(q, kf, n);
            }
            let law = laws.surfaces[&q].eval(kf, (n as f64).log2());
            let nr =
                neighbour_residual(laws, q, &result.keys, &result.roles, midi, n).unwrap_or(0.0);
            q.clamp(law + laws.neighbour[&q] * nr)
        };
        // A law key's value of `q` (level or strongest-mode decay): the law
        // plus its donor's residual (character) or the weighted neighbours'.
        let law_value = |q: Q, n: usize, d: Option<u8>| -> f64 {
            let law = laws.surfaces[&q].eval(kf, (n as f64).log2());
            let extra = match (options.character, d) {
                (true, Some(d)) => residual(laws, q, &result.keys[&d], n).unwrap_or(0.0),
                _ => {
                    laws.neighbour[&q]
                        * neighbour_residual(laws, q, &result.keys, &result.roles, midi, n)
                            .unwrap_or(0.0)
                }
            };
            law + extra
        };
        let mut partials = Vec::new();
        for n in 1..=count {
            let formula = n as f64 * f0 * (1.0 + b * (n * n) as f64).sqrt();
            let hz = measured
                .and_then(|k| k.partials.get(n - 1).and_then(|p| p.hz))
                .unwrap_or(formula);
            if hz >= 0.45 * 48000.0 {
                break;
            }
            let own = measured.and_then(|k| k.partials.get(n - 1));
            // A fitted key plays the partials it was heard to have.
            if measured.is_some()
                && n > 3
                && own.is_none_or(|p| p.lref.is_none() && p.level.is_none())
            {
                continue;
            }
            let d = donor(result, midi, n).filter(|_| options.coupled);
            let bass_law = result
                .bass_levels
                .as_ref()
                .filter(|_| midi <= super::levels::TOP);
            let level = match (own.and_then(|p| Q::Level.read(p)), bass_law) {
                (Some((l, _)), _) => l,
                (None, _) if measured.is_some() => laws.level(kf, n),
                // PARTIALS.md: the bass law keys' own level law, its
                // radiation at this partial's frequency.
                (None, Some(bl)) => {
                    let notch = |k: u8, m: usize| laws.notch(f64::from(k), m);
                    let extra = match (options.character, d) {
                        (true, Some(d)) => bl.residual(&result.keys[&d], n, &notch).unwrap_or(0.0),
                        _ => {
                            bl.neighbour
                                * bl.neighbour_residual(
                                    &result.keys,
                                    &result.roles,
                                    midi,
                                    n,
                                    &notch,
                                )
                                .unwrap_or(0.0)
                        }
                    };
                    let share = bl
                        .found_share
                        .as_ref()
                        .filter(|_| n > LIVES)
                        .map_or(0.0, |f| 10.0 * f.at(hz).log10());
                    Q::Level.clamp(bl.law(kf, n, hz) + extra + laws.notch(kf, n) + share)
                }
                (None, None) => Q::Level.clamp(law_value(Q::Level, n, d) + laws.notch(kf, n)),
            };
            let structure = result
                .structures
                .get(&(midi, n))
                .filter(|_| measured.is_some() && options.coupled);
            let window =
                crate::piano_study::partials::envelope_window(48000.0, f0) as f64 / 48000.0;
            let (m, c) = if let Some(s) = structure {
                let mut m = [Mode::default(); MODES_PER_PARTIAL];
                m[..s.modes.len()].copy_from_slice(&s.modes);
                if let Some(p) = own.filter(|p| p.early.is_some()) {
                    calibrate_structure(
                        &mut m[..s.modes.len()],
                        value(Q::Early, n).exp2(),
                        p.late
                            .map(|_| value(Q::Late, n).exp2())
                            .filter(|v| *v < 999.0),
                        span_seconds(midi),
                        window,
                    );
                }
                (m, s.modes.len() as u8)
            } else if let Some(s) = d
                .filter(|_| n <= LIVES)
                .and_then(|d| result.structures.get(&(d, n)))
            {
                // Borrowed: the donor's unison under this key's decay.
                let base = if measured.is_some() {
                    laws.q(Q::Dominant, kf, n)
                } else {
                    Q::Dominant.clamp(law_value(Q::Dominant, n, d))
                };
                let scaled = s.scaled(hz, base.exp2());
                let mut m = [Mode::default(); MODES_PER_PARTIAL];
                m[..scaled.len()].copy_from_slice(&scaled);
                if measured.is_none() && midi <= options.calibrate_borrowed_top {
                    // BASS2: the donor's structure, timed by this key's
                    // early and late decay laws (the donor's own proportion
                    // of prompt and aftersound otherwise sets how fast the
                    // partial is heard to fall).
                    let early = Q::Early.clamp(law_value(Q::Early, n, d)).exp2();
                    let late = Q::Late.clamp(law_value(Q::Late, n, d)).exp2();
                    calibrate_structure(
                        &mut m[..scaled.len()],
                        early,
                        (late < 999.0).then_some(late),
                        span_seconds(midi),
                        window,
                    );
                }
                (m, scaled.len() as u8)
            } else if let Some(h) = result
                .bass_levels
                .as_ref()
                .filter(|_| measured.is_none() && midi <= super::levels::TOP && n > LIVES)
                .and_then(|b| b.high_decay)
            {
                // PARTIALS.md: above the tracked partials, one mode at the
                // bass's decay law in frequency.
                let mut m = [Mode::default(); MODES_PER_PARTIAL];
                m[0] = Mode {
                    detune_hz: 0.0,
                    t60: h.t60(hz) as f32,
                    gain: 1.0,
                    phase: 0.0,
                };
                (m, 1)
            } else {
                // M1's modes from the decay readings' laws.
                let two_share = value(Q::TwoStage, n);
                let beat_share = value(Q::Beat, n);
                let (two_stage, beat) = match measured {
                    Some(_) => (two_share >= 0.5, beat_share >= 0.5),
                    None => (
                        dither(midi, n, 1) < two_share,
                        dither(midi, n, 2) < beat_share,
                    ),
                };
                let v = PartialValues {
                    early: value(Q::Early, n).exp2(),
                    late: value(Q::Late, n).exp2(),
                    two_stage,
                    prompt: value(Q::Prompt, n).exp2(),
                    after: value(Q::After, n).exp2(),
                    knee: value(Q::Knee, n),
                    beat: beat && n <= LIVES,
                    beat_hz: value(Q::BeatHz, n).exp2(),
                    beat_depth: value(Q::BeatDepth, n),
                };
                let late = if v.late >= 999.0 { 200.0 } else { v.late };
                let after = if v.after >= 999.0 { 200.0 } else { v.after };
                let (mut m, c, host) = modes(
                    v.two_stage,
                    v.early,
                    late,
                    v.prompt,
                    after,
                    v.knee,
                    v.beat.then_some((v.beat_hz, v.beat_depth)),
                );
                if n <= LIVES {
                    calibrate(
                        &mut m[..usize::from(c)],
                        &Targets {
                            early: v.early,
                            late: (v.late < 999.0).then_some(v.late),
                            beat_depth: v.beat.then_some(v.beat_depth),
                        },
                        host,
                        span_seconds(midi),
                        window,
                    );
                }
                (m, c)
            };
            partials.push(Partial {
                hz: hz as f32,
                level_db: level as f32,
                velocity_db: 0.0,
                modes: m,
                mode_count: c,
            });
        }
        let heard: Vec<(f64, f64)> = partials
            .iter()
            .map(|p| (f64::from(p.hz), f64::from(p.level_db)))
            .collect();
        let body = super::body::bake_key(
            midi,
            &heard,
            measured.and_then(|_| result.body.get(&midi)),
            &result.body_laws,
            options.ring_build,
        );
        (
            Key {
                midi,
                rise_seconds: (rise_ms * RAMP_PER_RISE / 1000.0).clamp(0.0005, 0.2) as f32,
                string_delay_seconds: 0.0,
                velocity_curve_db: 0.0,
                decay_velocity_oct: decay_velocity as f32,
                hammer: Default::default(),
                voicing: Vec::new(),
                strip: Vec::new(),
                strip_contact: Vec::new(),
                voicing_contact: Vec::new(),
                excitation: Excitation {
                    slope_db: slope.clamp(0.0, 100.0) as f32,
                    bright_db: bright.clamp(0.0, 40.0) as f32,
                    bright_power: super::measure::BRIGHT_POWER as f32,
                    ..Excitation::default()
                },
                partials,
                body,
                knock: Default::default(),
                image: Default::default(),
                longitudinal: Default::default(),
                arrival: Default::default(),
                damper: Default::default(),
            },
            role,
        )
    })
}

/// What a partial's readings should be.
pub struct Targets {
    /// T60 (s) of the first second's line and of the line from 2 s.
    pub early: f64,
    pub late: Option<f64>,
    /// Beat depth (dB peak to peak), when it beats.
    pub beat_depth: Option<f64>,
}

/// The span a recording of `midi` is read over: the shipped bank's tails
/// (18 s below C3, 12 s below C5, else 8 s) less their 2 s fade.
pub fn span_seconds(midi: u8) -> f64 {
    match midi {
        0..=47 => 16.0,
        48..=71 => 10.0,
        _ => 6.0,
    }
}

/// The analyser's view of `modes`: their summed envelope (dB, 5 ms hop,
/// from the onset) read by `piano_study::partials::life`.
pub fn read_modes(modes: &[Mode], span: f64, window: f64) -> crate::piano_study::partials::Life {
    let hop = 0.005;
    let frames = (span / hop) as usize;
    let mut db = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f64 * hop;
        let (mut re, mut im) = (0.0, 0.0);
        for m in modes {
            let a =
                f64::from(m.gain) * (-std::f64::consts::LN_10 * 3.0 * t / f64::from(m.t60)).exp();
            let ph = std::f64::consts::TAU * f64::from(m.detune_hz) * t;
            re += a * ph.cos();
            im += a * ph.sin();
        }
        db.push(10.0 * (re * re + im * im).max(1e-30).log10());
    }
    crate::piano_study::partials::life(
        &crate::piano_study::partials::Envelope { n: 0, hz: 0.0, db },
        hop,
        window,
    )
}

/// Analysis by synthesis: adjust the modes until the analyser reads the
/// targets off them. The first mode's T60 sets the early decay, the last
/// non-beating mode's the late decay, and the beat partner's gain its
/// depth; a few fixed-point rounds, each ratio limited to 2x.
pub fn calibrate(
    modes: &mut [Mode],
    targets: &Targets,
    host: Option<usize>,
    span: f64,
    window: f64,
) {
    let t60 = |s: Option<f64>| s.filter(|v| *v < 0.0).map(|v| -60.0 / v);
    let start: Vec<f32> = modes.iter().map(|m| m.t60).collect();
    let bound = |i: usize, t: f64| {
        t.clamp(f64::from(start[i]) * 0.33, f64::from(start[i]) * 3.0)
            .clamp(0.02, 300.0) as f32
    };
    let beating = host.is_some() && targets.beat_depth.is_some() && modes.len() >= 2;
    let decays = if beating {
        modes.len() - 1
    } else {
        modes.len()
    };
    for _ in 0..6 {
        let life = read_modes(modes, span, window);
        let mut done = true;
        if decays == 1 {
            // One mode: meet the early decay (and the late one through it).
            if let Some(e) = t60(life.early_slope) {
                let k = (targets.early / e).clamp(0.5, 2.0);
                done &= (k - 1.0).abs() < 0.03;
                modes[0].t60 = bound(0, f64::from(modes[0].t60) * k);
            }
        } else {
            if let Some(e) = t60(life.early_slope) {
                let k = (targets.early / e).clamp(0.5, 2.0);
                done &= (k - 1.0).abs() < 0.03;
                modes[0].t60 = bound(0, f64::from(modes[0].t60) * k);
            }
            if let (Some(target), Some(l)) = (targets.late, t60(life.late_slope)) {
                let k = (target / l.min(999.0)).clamp(0.5, 2.0);
                done &= (k - 1.0).abs() < 0.03;
                let i = decays - 1;
                modes[i].t60 = bound(i, f64::from(modes[i].t60) * k);
            }
        }
        if beating {
            let last = modes.len() - 1;
            let host = host.unwrap();
            modes[last].t60 = modes[host].t60;
            let want = targets.beat_depth.unwrap();
            let k = match life.beat {
                Some(b) => (want / b.depth_db).clamp(0.5, 2.0),
                None => 1.5,
            };
            done &= (k - 1.0).abs() < 0.05;
            let max = 0.9 * modes[host].gain;
            modes[last].gain = (modes[last].gain * k as f32).min(max);
        }
        if done {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piano_fit::modes::{FitMode, PartialFit};

    fn pair() -> PartialFit {
        // A prompt mode and a slow one 0.4 Hz above it, 20 dB down, plus a
        // steady floor mode the tables must leave out.
        let s = |t60: f64, hz: f64| {
            C::new(
                -3.0 * std::f64::consts::LN_10 / t60,
                std::f64::consts::TAU * hz,
            )
        };
        PartialFit {
            hz: 220.0,
            modes: vec![
                FitMode {
                    s: s(2.0, 0.0),
                    amp: [C::new(0.0, 0.2); 2],
                },
                FitMode {
                    s: s(15.0, 0.4),
                    amp: [C::from_polar(0.02, 1.0); 2],
                },
                FitMode {
                    s: C::new(-0.001, 0.0),
                    amp: [C::new(1e-4, 0.0); 2],
                },
            ],
            error: 0.01,
            span: (0.05, 6.0),
        }
    }

    #[test]
    fn a_fitted_unison_becomes_a_structure_read_at_its_level_and_pitch() {
        let s = Structure::from_fit(&pair(), REFERENCE_VELOCITY, -0.4).unwrap();
        assert_eq!(s.modes.len(), 2, "the floor mode is left out");
        assert_eq!(s.dominant, 0);
        assert_eq!(s.modes[0].phase, 0.0);
        // Its envelope peaks at 1 (0 dB) in the first 150 ms.
        let life = read_structure(&s.modes, 6.0, 0.02);
        assert!(life.initial_db.abs() < 0.05, "{}", life.initial_db);
        // Pinned: the pair's long-window peak sits on the partial.
        let poles: Vec<(C, C)> = s
            .modes
            .iter()
            .map(|m| {
                (
                    C::new(
                        -3.0 * std::f64::consts::LN_10 / f64::from(m.t60),
                        std::f64::consts::TAU * f64::from(m.detune_hz),
                    ),
                    C::from_polar(f64::from(m.gain), f64::from(m.phase)),
                )
            })
            .collect();
        assert!(long_window_peak(&poles).abs() <= 0.011);
        // Decays brought to the reference velocity from layer 15.
        let loud = Structure::from_fit(&pair(), 15.0 / 16.0, -0.4).unwrap();
        let k = f64::from(loud.modes[0].t60) / f64::from(s.modes[0].t60);
        assert!(
            (k - 2f64.powf(0.4 * (15.0 / 16.0 - REFERENCE_VELOCITY))).abs() < 1e-3,
            "{k}"
        );
        // Borrowed by a key an octave up with half the decay.
        let b = s.scaled(440.0, 1.0);
        assert!((f64::from(b[0].t60) - 1.0).abs() < 1e-6);
        assert!((f64::from(b[1].detune_hz - b[0].detune_hz) - 0.8).abs() < 1e-3);
    }

    #[test]
    fn calibration_meets_the_readings() {
        let mut m = Structure::from_fit(&pair(), REFERENCE_VELOCITY, 0.0)
            .unwrap()
            .modes;
        calibrate_structure(&mut m, 2.6, Some(12.0), 10.0, 0.02);
        let life = read_structure(&m, 10.0, 0.02);
        let e = -60.0 / life.early_slope.unwrap();
        let l = -60.0 / life.late_slope.unwrap();
        assert!((e / 2.6 - 1.0).abs() < 0.06, "{e}");
        assert!((l / 12.0 - 1.0).abs() < 0.06, "{l}");
    }

    #[test]
    fn the_notch_falls_at_the_strike_ratio() {
        let d: Vec<f64> = (1..=10).map(|n| notch_db(n, 8.3, 0.03)).collect();
        let lowest = (0..10).min_by(|&a, &b| d[a].total_cmp(&d[b])).unwrap() + 1;
        assert_eq!(lowest, 8);
        assert!(d[7] < d[6] - 6.0 && d[7] >= 10.0 * 0.03f64.log10());
    }
}
