//! The drum machine's model: a kit reference, twelve voices, banks of step
//! patterns, Pattern or Song mode, and the compiler that turns them into
//! timed hits. Pure data and pure functions: no clocks, no I/O and no global
//! randomness, so a bounce and a real-time play produce the same hits.
//!
//! Time is in song beats (quarter notes). A step is a sixteenth at rate 1.
//!
//! - **Swing** follows the MPC scale: `S` % of each pair of sixteenths goes
//!   to the first one, so only the off-sixteenths move, late by `(S/50 − 1)`
//!   of a sixteenth (54 % → 0.08; 66.7 % → a triplet feel; 75 % at most).
//!   It is a groove on the song's sixteenths in absolute time, whatever a
//!   lane's rate ([`swing_at`]): at 1× the odd steps move as above; at ½×
//!   every step is on an eighth line and none moves; at 2× the 32nd on the
//!   off-sixteenth moves the full amount and the 32nds between follow the
//!   swung grid in order; ¾× and 1.5× steps bend with the grid the same
//!   way. (Swinging every other step at its own rate would push eighths a
//!   whole sixteenth late and leave a 32nd lane's off-sixteenths straight.)
//! - **Micro-timing** (`nudge`) is stored in 1/240 of a step: at rate 1 that
//!   is 960 PPQN. It reaches ±230 (±23/24 of a step).
//! - **Polymeter**: every voice's lane has its own length (1–64 steps) and
//!   rate (½, ¾, 1, 1.5, 2×); a lane loops on its own from its run's start.
//! - **Randomness**: a step's probability is decided by a hash of (song
//!   seed, pattern, voice, step, pass), so it re-rolls every pass and is the
//!   same every time that pass plays.
//! - **Pattern mode** plays the selected pattern from song beat 0, repeating;
//!   a newly selected pattern takes over at a bar line ([`Switch`]) and
//!   plays from its first step there, its passes (A:B, First) counted from
//!   that moment on through the song's repeats ([`Playback::anchor`]).
//! - **Hits keep their time.** Swing, nudge and flam can move a hit out of
//!   its run or the song's repeat: it sounds where it falls (a late last
//!   step after the bar line, a flam's grace before the downbeat), never
//!   clamped onto a neighbour. The scheduler asks for hits up to
//!   [`REACH`] beyond a repeat's edges and tells hits apart by
//!   [`Hit::id`], never by their time.
//!   **Song mode** plays the chain: one pattern reference per bar. Bars in a
//!   row that name the same pattern are one run, and the pattern plays on
//!   through the run.
//!
//! The looper owns the clock and calls [`DrumMachine::hits_between`]; it
//! applies edits with [`DrumMachine::apply`] (each an undo step).
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Voices (pads) in every kit.
pub const VOICES: usize = 12;
/// Each voice's General MIDI drum note: kick, rim, snare, clap, closed hat,
/// open hat, low/mid/high tom, crash, ride, perc (cowbell or shaker).
pub const PADS: [u8; VOICES] = [36, 37, 38, 39, 42, 46, 41, 45, 48, 49, 51, 56];
/// Banks A–H.
pub const BANKS: u16 = 8;
/// Patterns per bank.
pub const BANK_PATTERNS: u16 = 16;
/// Pattern slots: bank × 16 + pattern.
pub const SLOTS: u16 = BANKS * BANK_PATTERNS;
/// The longest pattern or lane, in steps: four bars of 7/4.
pub const MAX_STEPS: u8 = 112;
/// A bar of 4/4, in steps.
pub const BAR_STEPS: u8 = 16;
/// One step at rate 1: a sixteenth note, in beats.
pub const STEP_BEATS: f64 = 0.25;
/// Nudge units in one step (960 PPQN at rate 1).
pub const STEP_TICKS: i16 = 240;
/// The furthest a step is nudged: 23/24 of a step.
pub const MAX_NUDGE: i16 = 230;
/// Lane rates: steps per sixteenth.
pub const RATES: [f64; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];
pub const MIN_SWING: f64 = 50.0;
pub const MAX_SWING: f64 = 75.0;
pub const MAX_RATCHET: u8 = 8;
/// The longest chain, in bars (the song's beat limit in 4/4).
pub const MAX_CHAIN: usize = 1024;
/// How far a flam's grace hit comes before its step, in beats.
pub const FLAM_BEATS: f64 = 1.0 / 24.0;
/// A flam's grace hit, as a share of the step's velocity.
pub const FLAM_VELOCITY: f64 = 0.6;
/// The stock kit a new drum machine plays (`rust/instrument/kits`).
pub const DEFAULT_KIT: &str = "note-kit-basement";
pub const DEFAULT_SEED: u32 = 0x5eed;
pub const DEFAULT_VELOCITY: f64 = 0.8;
pub const DEFAULT_ACCENT: f64 = 0.25;
/// The choke group closed and open hat share by default.
pub const HAT_CHOKE: u8 = 1;
pub const MAX_CHOKE: u8 = 8;
/// The longest pattern name, in characters.
pub const MAX_NAME: usize = 24;
const EPS: f64 = 1e-9;
/// The furthest a hit lands from its step's grid slot, in beats (bounded
/// by a step and a half of the slowest rate for swing plus nudge, plus a
/// ratchet's last repeat and a flam): how far beyond a window's edges the
/// scheduler looks for hits that fall into it.
pub const REACH: f64 = 3.0 * STEP_BEATS / 0.5;

/// A pattern name as stored: control characters become spaces, runs of
/// spaces one, trimmed, at most [`MAX_NAME`] characters. `None` when nothing
/// is left (the pattern goes by its slot label, A1 … H16). The page's
/// `sanitizeName` (src/drums/drum-model.ts) does exactly this.
pub fn sanitize_name(name: &str) -> Option<String> {
    let mut out = String::new();
    for c in name.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
    }
    let out: String = out.trim_end_matches(' ').chars().take(MAX_NAME).collect();
    let out = out.trim_end_matches(' ');
    (!out.is_empty()).then(|| out.to_string())
}

fn is_false(v: &bool) -> bool {
    !*v
}
fn is_hundred(v: &u8) -> bool {
    *v == 100
}
fn is_one_u8(v: &u8) -> bool {
    *v == 1
}
fn is_zero_i16(v: &i16) -> bool {
    *v == 0
}
fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn whole(v: &Value) -> Option<i64> {
    finite(v)
        .filter(|n| n.fract() == 0.0 && n.abs() < 9.0e15)
        .map(|n| n as i64)
}
fn in_range(v: &Value, lo: f64, hi: f64) -> Option<f64> {
    finite(v).filter(|n| (lo..=hi).contains(n))
}
fn whole_in(v: &Value, lo: i64, hi: i64) -> Option<i64> {
    whole(v).filter(|n| (lo..=hi).contains(n))
}
fn clamp(v: f64, lo: f64, hi: f64) -> Option<f64> {
    v.is_finite().then(|| v.clamp(lo, hi))
}
fn valid_rate(rate: f64) -> bool {
    RATES.contains(&rate)
}
fn valid_swing(swing: f64) -> bool {
    swing.is_finite() && (MIN_SWING..=MAX_SWING).contains(&swing)
}
/// A kit id: 1–64 lowercase letters, digits, `-` or `_`, starting with a letter.
pub fn valid_kit(id: &str) -> bool {
    crate::loop_format::valid_character_id(id)
}

/// The longest display name a pad's sample keeps (characters).
pub const MAX_SAMPLE_NAME: usize = 64;
/// The most samples a song's table holds (one per voice at most).
pub const MAX_SAMPLES: usize = VOICES;

/// A user sample on a pad (the drum machine's sampler): the recording in
/// the app's content-addressed store (`hash`: the SHA-256 of its stored
/// WAV, 64 lowercase hex digits) and the file name it came from (shown on
/// the pad; the original file may be gone). A song names its samples by
/// hash, never by a path, so it plays wherever the original file went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumPadSample")
)]
pub struct PadSample {
    pub hash: String,
    pub name: String,
}
impl PadSample {
    /// A valid hash and a name sanitized for display (`None` when either
    /// is unusable).
    pub fn new(hash: &str, name: &str) -> Option<Self> {
        valid_sample_hash(hash).then_some(())?;
        Some(Self {
            hash: hash.to_owned(),
            name: sample_name(name)?,
        })
    }
    fn read(value: &Value) -> Option<Self> {
        Self::new(value["hash"].as_str()?, value["name"].as_str()?)
    }
    /// The small, `Copy` id a hit carries ([`HitSound::sample`]): the
    /// hash's first 64 bits.
    pub fn key(&self) -> u64 {
        sample_key(&self.hash).unwrap_or(0)
    }
}
/// 64 lowercase hexadecimal digits.
pub fn valid_sample_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// A sample hash's first 64 bits (what a hit carries).
pub fn sample_key(hash: &str) -> Option<u64> {
    valid_sample_hash(hash)
        .then(|| u64::from_str_radix(&hash[..16], 16).ok())
        .flatten()
}
/// A sample's display name: control characters and runs of spaces go, at
/// most [`MAX_SAMPLE_NAME`] characters; `None` when nothing is left.
pub fn sample_name(name: &str) -> Option<String> {
    let mut out = String::new();
    for c in name.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
    }
    let out: String = out
        .trim_end_matches(' ')
        .chars()
        .take(MAX_SAMPLE_NAME)
        .collect();
    let out = out.trim_end_matches(' ');
    (!out.is_empty()).then(|| out.to_string())
}

/// The voice a General MIDI drum note plays, if any.
pub fn voice_for_pad(pad: u8) -> Option<usize> {
    PADS.iter().position(|p| *p == pad)
}

/// When a step plays (trig conditions). A:B counts the lane's passes:
/// `Ratio { a: 1, b: 4 }` plays on the first of every four.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumCondition")
)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Condition {
    #[default]
    Always,
    Ratio {
        a: u8,
        b: u8,
    },
    NotRatio {
        a: u8,
        b: u8,
    },
    Fill,
    NotFill,
    First,
    NotFirst,
}
impl Condition {
    pub fn is_always(&self) -> bool {
        *self == Self::Always
    }
    fn valid(self) -> bool {
        match self {
            Self::Ratio { a, b } | Self::NotRatio { a, b } => {
                (2..=8).contains(&b) && (1..=b).contains(&a)
            }
            _ => true,
        }
    }
    fn read(value: &Value) -> Option<Self> {
        let parsed: Self = serde_json::from_value(value.clone()).ok()?;
        parsed.valid().then_some(parsed)
    }
    /// Whether a step with this condition plays on lane pass `pass`.
    pub fn plays(self, pass: u64, fill: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Ratio { a, b } => pass % b as u64 == a as u64 - 1,
            Self::NotRatio { a, b } => pass % b as u64 != a as u64 - 1,
            Self::Fill => fill,
            Self::NotFill => !fill,
            Self::First => pass == 0,
            Self::NotFirst => pass != 0,
        }
    }
}

/// The sound parameters a step can lock (override for that step only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumLockParam")
)]
#[serde(rename_all = "camelCase")]
pub enum LockParam {
    Tune,
    Decay,
    Tone,
    Drive,
    Level,
    Pan,
}
impl LockParam {
    /// The value's range: tune in semitones, pan −1…1, the rest 0…1.
    pub fn range(self) -> (f64, f64) {
        match self {
            Self::Tune => (-24.0, 24.0),
            Self::Pan => (-1.0, 1.0),
            _ => (0.0, 1.0),
        }
    }
}
/// A step's parameter locks. Absent: the voice's own value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumLocks"))]
pub struct Locks {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub tune: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub decay: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub tone: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub drive: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub pan: Option<f64>,
}
impl Locks {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub fn get(&self, param: LockParam) -> Option<f64> {
        match param {
            LockParam::Tune => self.tune,
            LockParam::Decay => self.decay,
            LockParam::Tone => self.tone,
            LockParam::Drive => self.drive,
            LockParam::Level => self.level,
            LockParam::Pan => self.pan,
        }
    }
    fn slot(&mut self, param: LockParam) -> &mut Option<f64> {
        match param {
            LockParam::Tune => &mut self.tune,
            LockParam::Decay => &mut self.decay,
            LockParam::Tone => &mut self.tone,
            LockParam::Drive => &mut self.drive,
            LockParam::Level => &mut self.level,
            LockParam::Pan => &mut self.pan,
        }
    }
    /// Lock `param` to `value` (clamped to its range), or unlock it.
    pub fn set(&mut self, param: LockParam, value: Option<f64>) {
        let (lo, hi) = param.range();
        *self.slot(param) = value.and_then(|v| clamp(v, lo, hi));
    }
    fn read(value: &Value) -> Self {
        let mut locks = Self::default();
        for (name, param) in [
            ("tune", LockParam::Tune),
            ("decay", LockParam::Decay),
            ("tone", LockParam::Tone),
            ("drive", LockParam::Drive),
            ("level", LockParam::Level),
            ("pan", LockParam::Pan),
        ] {
            let (lo, hi) = param.range();
            *locks.slot(param) = in_range(&value[name], lo, hi);
        }
        locks
    }
}

/// One step that plays (a trig). Steps that do not play are not stored.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumStep"))]
pub struct Step {
    /// Its index in the lane (0–63).
    pub at: u8,
    /// 0–1, before the accent.
    pub velocity: f64,
    /// Percent chance it plays on a pass (0–100).
    #[serde(skip_serializing_if = "is_hundred")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<u8>", optional))]
    pub probability: u8,
    /// Repeats inside the step (1–8).
    #[serde(skip_serializing_if = "is_one_u8")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<u8>", optional))]
    pub ratchet: u8,
    /// Micro-timing in 1/240 of a step, ±230.
    #[serde(skip_serializing_if = "is_zero_i16")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<i16>", optional))]
    pub nudge: i16,
    #[serde(skip_serializing_if = "Condition::is_always")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Condition>", optional))]
    pub condition: Condition,
    #[serde(skip_serializing_if = "Locks::is_empty")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Locks>", optional))]
    pub locks: Locks,
    /// A grace hit just before the step.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<bool>", optional))]
    pub flam: bool,
}
impl Step {
    pub fn new(at: u8) -> Self {
        Self {
            at,
            velocity: DEFAULT_VELOCITY,
            probability: 100,
            ratchet: 1,
            nudge: 0,
            condition: Condition::Always,
            locks: Locks::default(),
            flam: false,
        }
    }
    fn read(value: &Value) -> Option<Self> {
        let at = whole_in(&value["at"], 0, MAX_STEPS as i64 - 1)? as u8;
        let mut step = Self::new(at);
        if let Some(v) = in_range(&value["velocity"], 0.0, 1.0) {
            step.velocity = v;
        }
        if let Some(p) = whole_in(&value["probability"], 0, 100) {
            step.probability = p as u8;
        }
        if let Some(r) = whole_in(&value["ratchet"], 1, MAX_RATCHET as i64) {
            step.ratchet = r as u8;
        }
        if let Some(n) = whole_in(&value["nudge"], -(MAX_NUDGE as i64), MAX_NUDGE as i64) {
            step.nudge = n as i16;
        }
        if let Some(c) = value.get("condition").and_then(Condition::read) {
            step.condition = c;
        }
        if value.get("locks").is_some_and(Value::is_object) {
            step.locks = Locks::read(&value["locks"]);
        }
        step.flam = value["flam"] == Value::Bool(true);
        Some(step)
    }
}

/// Steps as an edit sends them: read as a stored lane reads its steps
/// (invalid fields fall back, steps without a valid index or repeating one
/// are dropped), sorted by index.
fn read_steps<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Step>, D::Error> {
    let values = Vec::<Value>::deserialize(d)?;
    let mut lane = Lane::default();
    for step in values.iter().filter_map(Step::read) {
        if lane.step(step.at).is_none() {
            lane.put(step);
        }
    }
    Ok(lane.steps)
}

/// A voice's sound and mix, shared by every pattern (the kit's controls).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumVoice"))]
pub struct Voice {
    /// 0–1.
    pub level: f64,
    /// −1 (left) … 1 (right).
    pub pan: f64,
    /// Semitones, −24…24.
    pub tune: f64,
    /// 0–1.
    pub decay: f64,
    /// 0–1.
    pub tone: f64,
    /// 0–1.
    pub drive: f64,
    pub mute: bool,
    pub solo: bool,
    /// Choke group (1–8): a hit cuts the group's other voices. 0: none.
    pub choke: u8,
    /// The user sample it plays in place of the kit's sound: an index into
    /// the machine's `samples`. Absent: the kit's synthesized voice.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub sample: Option<u8>,
}
impl Voice {
    /// The default for voice `index` (closed and open hat share a choke group).
    pub fn new(index: usize) -> Self {
        Self {
            level: 0.8,
            pan: 0.0,
            tune: 0.0,
            decay: 0.5,
            tone: 0.5,
            drive: 0.0,
            mute: false,
            solo: false,
            choke: if index == 4 || index == 5 {
                HAT_CHOKE
            } else {
                0
            },
            sample: None,
        }
    }
    fn read(value: &Value, index: usize) -> Self {
        let mut voice = Self::new(index);
        for param in [
            LockParam::Level,
            LockParam::Pan,
            LockParam::Tune,
            LockParam::Decay,
            LockParam::Tone,
            LockParam::Drive,
        ] {
            let (lo, hi) = param.range();
            if let Some(v) = in_range(&value[Self::name(param)], lo, hi) {
                *voice.param_mut(param) = v;
            }
        }
        voice.mute = value["mute"] == Value::Bool(true);
        voice.solo = value["solo"] == Value::Bool(true);
        if let Some(c) = whole_in(&value["choke"], 0, MAX_CHOKE as i64) {
            voice.choke = c as u8;
        }
        voice.sample = whole_in(&value["sample"], 0, MAX_SAMPLES as i64 - 1).map(|n| n as u8);
        voice
    }
    fn name(param: LockParam) -> &'static str {
        match param {
            LockParam::Tune => "tune",
            LockParam::Decay => "decay",
            LockParam::Tone => "tone",
            LockParam::Drive => "drive",
            LockParam::Level => "level",
            LockParam::Pan => "pan",
        }
    }
    pub fn param(&self, param: LockParam) -> f64 {
        match param {
            LockParam::Tune => self.tune,
            LockParam::Decay => self.decay,
            LockParam::Tone => self.tone,
            LockParam::Drive => self.drive,
            LockParam::Level => self.level,
            LockParam::Pan => self.pan,
        }
    }
    fn param_mut(&mut self, param: LockParam) -> &mut f64 {
        match param {
            LockParam::Tune => &mut self.tune,
            LockParam::Decay => &mut self.decay,
            LockParam::Tone => &mut self.tone,
            LockParam::Drive => &mut self.drive,
            LockParam::Level => &mut self.level,
            LockParam::Pan => &mut self.pan,
        }
    }
}

/// One voice's row in a pattern: its steps and its own length, rate and
/// swing (polymeter).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumLane"))]
pub struct Lane {
    /// Its own length in steps (1–64); absent: the pattern's length.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub length: Option<u8>,
    /// Steps per sixteenth: ½, ¾, 1, 1.5 or 2. Absent: 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub rate: Option<f64>,
    /// Its own swing (50–75 %); absent: the pattern's.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub swing: Option<f64>,
    /// The steps that play, sorted by `at`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<Vec<Step>>"))]
    pub steps: Vec<Step>,
}
impl Lane {
    pub fn rate(&self) -> f64 {
        self.rate.unwrap_or(1.0)
    }
    /// One step's length in beats.
    pub fn step_beats(&self) -> f64 {
        STEP_BEATS / self.rate()
    }
    pub fn step(&self, at: u8) -> Option<&Step> {
        self.steps
            .binary_search_by_key(&at, |s| s.at)
            .ok()
            .map(|i| &self.steps[i])
    }
    pub fn step_mut(&mut self, at: u8) -> Option<&mut Step> {
        self.steps
            .binary_search_by_key(&at, |s| s.at)
            .ok()
            .map(|i| &mut self.steps[i])
    }
    /// Put `step` in (replacing one at the same index).
    pub fn put(&mut self, step: Step) {
        match self.steps.binary_search_by_key(&step.at, |s| s.at) {
            Ok(i) => self.steps[i] = step,
            Err(i) => self.steps.insert(i, step),
        }
    }
    pub fn remove(&mut self, at: u8) -> Option<Step> {
        self.steps
            .binary_search_by_key(&at, |s| s.at)
            .ok()
            .map(|i| self.steps.remove(i))
    }
    fn read(value: &Value) -> Self {
        let mut lane = Self {
            length: whole_in(&value["length"], 1, MAX_STEPS as i64).map(|n| n as u8),
            rate: finite(&value["rate"]).filter(|r| valid_rate(*r) && *r != 1.0),
            swing: finite(&value["swing"]).filter(|s| valid_swing(*s)),
            steps: vec![],
        };
        for step in value["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Step::read)
        {
            if lane.step(step.at).is_none() {
                lane.put(step);
            }
        }
        lane
    }
}

/// A step pattern: its length, swing, accent lane and twelve lanes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumPattern"))]
pub struct Pattern {
    /// Its slot: bank × 16 + pattern (0–127).
    pub slot: u16,
    /// Its own name ("Fill"), sanitized ([`sanitize_name`]); absent: the
    /// slot label.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub name: Option<String>,
    /// Steps (sixteenths), 1–64.
    pub length: u8,
    /// Swing in % on the MPC scale (50 straight … 75).
    pub swing: f64,
    /// Accented steps (sixteenths of the pattern), sorted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<Vec<u8>>"))]
    pub accents: Vec<u8>,
    /// One lane per voice.
    pub lanes: Vec<Lane>,
    /// Steps the song's bar has no room for ([`DrumMachine::refit`]): kept
    /// for when it does again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(skip))]
    pub spare: Vec<Spare>,
}
/// A step (or, without a voice, an accent) put aside: its bar of the pattern
/// and its place in that bar.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spare {
    pub bar: u8,
    pub at: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<Step>,
}
impl Spare {
    fn read(value: &Value) -> Option<Self> {
        let bar = whole_in(&value["bar"], 0, MAX_STEPS as i64 - 1)? as u8;
        let at = whole_in(&value["at"], 0, MAX_STEPS as i64 - 1)? as u8;
        let voice = whole_in(&value["voice"], 0, VOICES as i64 - 1).map(|v| v as u8);
        let step = Step::read(&value["step"]);
        (voice.is_some() == step.is_some()).then_some(Self { bar, at, voice, step })
    }
}
impl Pattern {
    pub fn new(slot: u16) -> Self {
        Self {
            slot,
            name: None,
            length: 16,
            swing: MIN_SWING,
            accents: vec![],
            lanes: vec![Lane::default(); VOICES],
            spare: vec![],
        }
    }
    /// The same bars in a bar of `new` steps instead of `old`: each bar keeps
    /// what fits and puts the rest aside, and takes back what was put aside
    /// that fits now, so going back gives the pattern as it was. A pattern
    /// (or a lane with its own length) that is not whole bars is left alone.
    fn refit(&mut self, old: u8, new: u8) {
        let (old, new) = (u16::from(old), u16::from(new));
        let whole = |steps: u8| {
            let steps = u16::from(steps);
            (steps % old == 0 && steps / old * new <= u16::from(MAX_STEPS)).then(|| (steps / old * new) as u8)
        };
        let Some(length) = whole(self.length) else {
            return;
        };
        let place = |bar: u8, at: u8| {
            let to = u16::from(bar) * new + u16::from(at);
            (u16::from(at) < new && to < u16::from(MAX_STEPS)).then_some(to as u8)
        };
        let split = |at: u8| ((u16::from(at) / old) as u8, (u16::from(at) % old) as u8);
        let mut aside = std::mem::take(&mut self.spare);
        let mut kept = vec![];
        for (voice, lane) in self.lanes.iter_mut().enumerate() {
            let voice = voice as u8;
            let mine: Vec<Spare> = aside.iter().filter(|s| s.voice == Some(voice)).cloned().collect();
            aside.retain(|s| s.voice != Some(voice));
            if let Some(own) = lane.length {
                let Some(own) = whole(own) else {
                    kept.extend(mine);
                    continue;
                };
                lane.length = Some(own);
            }
            let steps = std::mem::take(&mut lane.steps).into_iter().map(|step| {
                let (bar, at) = split(step.at);
                (bar, at, step)
            });
            for (bar, at, step) in steps.chain(mine.into_iter().filter_map(|s| Some((s.bar, s.at, s.step?)))) {
                match place(bar, at) {
                    Some(to) => lane.put(Step { at: to, ..step }),
                    None => kept.push(Spare { bar, at, voice: Some(voice), step: Some(Step { at, ..step }) }),
                }
            }
        }
        let accents = std::mem::take(&mut self.accents);
        for (bar, at) in accents.into_iter().map(split).chain(aside.into_iter().map(|s| (s.bar, s.at))) {
            match place(bar, at) {
                Some(to) => self.accents.push(to),
                None => kept.push(Spare { bar, at, voice: None, step: None }),
            }
        }
        self.accents.sort_unstable();
        self.accents.dedup();
        self.spare = kept;
        self.length = length;
    }
    /// The pattern's length in beats.
    pub fn beats(&self) -> f64 {
        self.length as f64 * STEP_BEATS
    }
    /// A lane's length in steps.
    pub fn lane_length(&self, voice: usize) -> u8 {
        self.lanes[voice].length.unwrap_or(self.length)
    }
    /// A lane's swing in %.
    pub fn lane_swing(&self, voice: usize) -> f64 {
        self.lanes[voice].swing.unwrap_or(self.swing)
    }
    /// Untouched, in a song whose bar is `steps` long.
    fn is_blank(&self, steps: u8) -> bool {
        *self == Pattern { length: steps, ..Self::new(self.slot) }
    }
    /// Read a stored pattern: invalid fields fall back to their defaults
    /// and invalid steps are dropped. `None` without a valid slot.
    pub fn read(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let slot = whole_in(&value["slot"], 0, SLOTS as i64 - 1)? as u16;
        let mut pattern = Self::new(slot);
        pattern.name = value["name"].as_str().and_then(sanitize_name);
        if let Some(n) = whole_in(&value["length"], 1, MAX_STEPS as i64) {
            pattern.length = n as u8;
        }
        if let Some(s) = finite(&value["swing"]).filter(|s| valid_swing(*s)) {
            pattern.swing = s;
        }
        let mut accents: Vec<u8> = value["accents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| whole_in(v, 0, MAX_STEPS as i64 - 1))
            .map(|n| n as u8)
            .collect();
        accents.sort_unstable();
        accents.dedup();
        pattern.accents = accents;
        pattern.spare = value["spare"].as_array().into_iter().flatten().filter_map(Spare::read).collect();
        if let Some(lanes) = value["lanes"].as_array() {
            for (i, lane) in lanes.iter().take(VOICES).enumerate() {
                pattern.lanes[i] = Lane::read(lane);
            }
        }
        Some(pattern)
    }
}
impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut value = Value::deserialize(d)?;
        if value.get("slot").is_none() && value.is_object() {
            value["slot"] = Value::from(0);
        }
        Self::read(&value).ok_or_else(|| serde::de::Error::custom("invalid drum pattern"))
    }
}

/// The drums' own mixer strip: after the kit's drum bus, before the room
/// and master. Level in dB (−60 is off … +6), pan −1…1; mute and solo sit
/// beside the tracks' (a soloed track silences the drums unless they are
/// soloed too, and soloed drums silence the tracks that are not).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumStrip"))]
pub struct DrumStrip {
    pub level: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    /// What the drums send into the song's room, 0…1, over the kit's own
    /// room (0: none, as every song saved before the control existed).
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<f64>", optional))]
    pub reverb: f64,
    /// The low cut's corner in Hz (0: off).
    #[serde(rename = "lowCut", skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "typescript", ts(rename = "lowCut", as = "Option<f64>", optional))]
    pub low_cut: f64,
}
fn is_zero(value: &f64) -> bool {
    *value == 0.0
}
impl Default for DrumStrip {
    fn default() -> Self {
        Self {
            level: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            reverb: 0.0,
            low_cut: 0.0,
        }
    }
}
impl DrumStrip {
    pub const LEVEL: (f64, f64) = (-60.0, 6.0);
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    fn read(value: &Value) -> Self {
        let mut strip = Self::default();
        if let Some(l) = in_range(&value["level"], Self::LEVEL.0, Self::LEVEL.1) {
            strip.level = l;
        }
        if let Some(p) = in_range(&value["pan"], -1.0, 1.0) {
            strip.pan = p;
        }
        strip.mute = value["mute"] == Value::Bool(true);
        strip.solo = value["solo"] == Value::Bool(true);
        if let Some(r) = in_range(&value["reverb"], 0.0, 1.0) {
            strip.reverb = r;
        }
        if let Some(hz) = value["lowCut"].as_f64().filter(|hz| (crate::mixer::LOW_CUT.0..=crate::mixer::LOW_CUT.1).contains(hz)) {
            strip.low_cut = hz;
        }
        strip
    }
}
/// Changes to the drums' strip (absent fields keep their value; level
/// and pan are clamped to their ranges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumStripChange")
)]
#[serde(default)]
pub struct StripChange {
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub level: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub pan: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub mute: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub solo: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub reverb: Option<f64>,
    #[serde(rename = "lowCut")]
    #[cfg_attr(feature = "typescript", ts(rename = "lowCut", optional))]
    pub low_cut: Option<f64>,
}

/// Pattern mode repeats the selected pattern; Song mode plays the chain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumMode"))]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Pattern,
    Song,
}

/// A song's drum machine (the file's optional `drums` section).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumMachine"))]
#[serde(rename_all = "camelCase")]
pub struct DrumMachine {
    /// The kit's id (the sound host's catalogue).
    pub kit: String,
    pub mode: Mode,
    /// The pattern Pattern mode plays (and the one being edited).
    pub selected: u16,
    /// Seeds every probability decision.
    pub seed: u32,
    /// Velocity an accent adds (0–1).
    pub accent: f64,
    /// Fill on the last bar of every N bars (2–64).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub fill_every: Option<u8>,
    /// Twelve voices, in pad order.
    pub voices: Vec<Voice>,
    /// The patterns that differ from a blank one, by slot.
    pub patterns: Vec<Pattern>,
    /// Song mode: the pattern each bar plays (`null`: silence).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<Vec<Option<u16>>>"))]
    pub chain: Vec<Option<u16>>,
    /// The drums' mixer strip (absent: unity, centre, neither muted nor
    /// soloed).
    #[serde(skip_serializing_if = "DrumStrip::is_default")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<DrumStrip>"))]
    pub strip: DrumStrip,
    /// The user samples the voices play (`Voice::sample` indexes it): only
    /// those in use, in voice order. Absent: every voice plays the kit.
    /// A song that has any is stored as version 5.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<Vec<PadSample>>"))]
    pub samples: Vec<PadSample>,
    /// The kit the pads were last chosen, loaded or saved as, and their
    /// sound then: the song owns it and undoes it with
    /// its drums. Absent: the stock kit `kit` as it comes.
    /// [`DrumMachine::kit_changed`] says whether the pads moved since.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub kit_source: Option<KitSource>,
    /// The steps in a bar of the song's time signature: what a new pattern
    /// is long, and what the stored patterns are laid out in
    /// ([`DrumMachine::refit`]). Absent: 16.
    #[serde(rename = "barSteps", skip_serializing_if = "is_sixteen")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<u8>"))]
    pub bar_steps: u8,
}
fn is_sixteen(steps: &u8) -> bool {
    *steps == BAR_STEPS
}
/// Where a song's kit came from ([`DrumMachine::kit_source`]):
/// `sound_hash` is [`DrumMachine::kit_hash`] when it was chosen, loaded or
/// saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumKitSource"))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum KitSource {
    /// A stock kit, chosen by name ([`DrumEdit::SetKit`]).
    Stock { sound_hash: String },
    /// One of the player's saved kits, loaded or saved as `id`.
    Saved { id: String, sound_hash: String },
}
impl KitSource {
    fn read(value: &Value) -> Option<Self> {
        let hash = value["soundHash"].as_str().filter(|h| h.len() <= 32)?.to_owned();
        match value["kind"].as_str()? {
            "stock" => Some(Self::Stock { sound_hash: hash }),
            "saved" => {
                let id = value["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 128)?;
                Some(Self::Saved {
                    id: id.to_owned(),
                    sound_hash: hash,
                })
            }
            _ => None,
        }
    }
    fn sound_hash(&self) -> &str {
        match self {
            Self::Stock { sound_hash } | Self::Saved { sound_hash, .. } => sound_hash,
        }
    }
}
impl Default for DrumMachine {
    fn default() -> Self {
        Self {
            kit: DEFAULT_KIT.into(),
            mode: Mode::Pattern,
            selected: 0,
            seed: DEFAULT_SEED,
            accent: DEFAULT_ACCENT,
            fill_every: None,
            voices: (0..VOICES).map(Voice::new).collect(),
            patterns: vec![],
            chain: vec![],
            strip: DrumStrip::default(),
            samples: vec![],
            kit_source: None,
            bar_steps: BAR_STEPS,
        }
    }
}
impl<'de> Deserialize<'de> for DrumMachine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        Self::read(&value).ok_or_else(|| serde::de::Error::custom("invalid drum machine"))
    }
}

/// Where the song repeats (a looping transport): song beats `[lo, hi)`,
/// played for the `cycle`-th time (0 first). Passes keep counting through
/// the repeats, so A:B, First and auto-fill follow the playing, not just
/// the song position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeat {
    pub lo: f64,
    pub hi: f64,
    pub cycle: u64,
}
/// Pattern mode: `from` plays before song beat `at`, the selected pattern
/// from it, anchored there (a pattern chosen while playing waits for the
/// bar line and starts from its first step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switch {
    pub from: u16,
    /// Where `from` began, when it took over at a switch itself (song
    /// beat); `None`: song beat 0.
    pub from_anchor: Option<f64>,
    pub at: f64,
}
/// How a window of song beats is being played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// Beats per bar.
    pub bar: f64,
    /// The player holds Fill.
    pub fill: bool,
    pub repeat: Option<Repeat>,
    pub switch: Option<Switch>,
    /// Pattern mode: the song beat where the selected pattern took over
    /// at a switch (it may lie before the window, even before 0, when the
    /// song has looped since); its steps and passes count from there.
    /// `None`: it plays from song beat 0, its passes counted through the
    /// song's repeats.
    pub anchor: Option<f64>,
}
impl Playback {
    pub fn new(bar: f64) -> Self {
        Self {
            bar: if bar.is_finite() && bar >= 1.0 {
                bar
            } else {
                4.0
            },
            fill: false,
            repeat: None,
            switch: None,
            anchor: None,
        }
    }
}

/// A hit's sound: the voice's controls with the step's locks applied.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumHitSound"))]
pub struct HitSound {
    pub level: f64,
    pub pan: f64,
    pub tune: f64,
    pub decay: f64,
    pub tone: f64,
    pub drive: f64,
    /// Choke group (0: none).
    pub choke: u8,
    /// The user sample the voice plays ([`PadSample::key`]); none: the
    /// kit's sound. The host finds the recording by it.
    #[serde(skip)]
    #[cfg_attr(feature = "typescript", ts(skip))]
    pub sample: Option<u64>,
}
/// A live pad's sound: voice `voice`'s controls as the song's machine has
/// them (no step, so no locks), its default without one. The hosts sound a
/// live pad with it (the desktop host's `pad_sound`).
pub fn pad_sound(machine: Option<&DrumMachine>, voice: usize) -> HitSound {
    let v = machine
        .and_then(|m| m.voices.get(voice).copied())
        .unwrap_or_else(|| Voice::new(voice));
    HitSound {
        level: v.level,
        pan: v.pan,
        tune: v.tune,
        decay: v.decay,
        tone: v.tone,
        drive: v.drive,
        choke: v.choke,
        sample: machine
            .and_then(|m| m.voice_sample(voice))
            .map(PadSample::key),
    }
}
/// One drum hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The voice (0–11, pad order).
    pub voice: usize,
    /// Its General MIDI note.
    pub pad: u8,
    /// 0–1, accent applied.
    pub velocity: f64,
    /// Song beat, with swing, nudge, ratchet and flam.
    pub beat: f64,
    pub sound: HitSound,
    /// The pattern and step it came from.
    pub slot: u16,
    pub step: u8,
    /// Which of the step's hits: 0 a flam's grace, 1… its ratchets.
    pub sub: u8,
    /// The lane's pass it plays on.
    pub pass: u64,
}
impl Hit {
    /// What tells this hit apart from every other near it in time: its
    /// voice, pattern, step, sub-hit and pass. Two hits at one moment are
    /// both played; the same hit asked for twice is one.
    pub fn id(&self) -> (usize, u16, u8, u8, u64) {
        (self.voice, self.slot, self.step, self.sub, self.pass)
    }
}

/// A stretch of song beats one pattern plays, positioned from `anchor`.
/// `taken`: it began at a switch, so its passes count from its anchor
/// (which already accounts for the song's repeats), not through them.
#[derive(Clone, Copy, Debug)]
struct Run {
    slot: u16,
    lo: f64,
    hi: f64,
    anchor: f64,
    taken: bool,
}

/// Input quantize for live recording. Quantize keeps swing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumQuantize"))]
#[serde(rename_all = "camelCase")]
pub enum Quantize {
    Off,
    #[default]
    Sixteenth,
    ThirtySecond,
    Triplet,
}

/// What a live hit wrote (or erased).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recorded {
    pub slot: u16,
    pub voice: usize,
    pub step: u8,
    /// Where the step now plays this pass (song beat).
    pub beat: f64,
}

/// Where the playhead is in the drums (published for the UI).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DrumView {
    pub mode: Mode,
    pub selected: u16,
    /// The pattern playing now (Song mode: none past the chain or on a
    /// silent bar).
    pub pattern: Option<u16>,
    /// Each voice's current step in its lane (polymeter), or none.
    pub steps: Vec<Option<u8>>,
    /// A fill plays now (held or automatic).
    pub fill: bool,
    /// The pattern waiting for the bar line, if one is queued.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub queued: Option<u16>,
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
/// The probability roll for one step on one pass: 0–99.
pub fn roll(seed: u32, slot: u16, voice: usize, step: u8, pass: u64) -> u8 {
    let mut h = mix(seed as u64);
    for v in [slot as u64, voice as u64, step as u64, pass] {
        h = mix(h ^ v);
    }
    (h % 100) as u8
}
/// Swing's delay of an off-step, as a share of a step: `S/50 − 1`.
pub fn swing_delay(swing: f64) -> f64 {
    swing / MIN_SWING - 1.0
}
/// Where a point `t` beats after a run's anchor plays under swing `delay`
/// ([`swing_delay`]): each eighth's first sixteenth stretches to
/// `(1 + delay)` of a sixteenth and its second takes the rest, so eighth
/// lines stay, off-sixteenths move by `delay` of a sixteenth and every
/// point between keeps its order.
pub fn swing_at(t: f64, delay: f64) -> f64 {
    let pair = 2.0 * STEP_BEATS;
    let n = (t / pair).floor();
    let x = t - n * pair;
    let off = STEP_BEATS * (1.0 + delay);
    let y = if x < STEP_BEATS {
        x * off / STEP_BEATS
    } else {
        off + (x - STEP_BEATS) * (pair - off) / STEP_BEATS
    };
    n * pair + y
}

impl DrumMachine {
    /// Read a stored drum section. Anything invalid falls back to its
    /// default or is dropped, so the song still opens; `None` only when it
    /// is not an object.
    pub fn read(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let mut m = Self::default();
        if let Some(kit) = value["kit"].as_str().filter(|k| valid_kit(k)) {
            m.kit = kit.into();
        }
        if value["mode"] == Value::String("song".into()) {
            m.mode = Mode::Song;
        }
        if let Some(s) = whole_in(&value["selected"], 0, SLOTS as i64 - 1) {
            m.selected = s as u16;
        }
        if let Some(s) = whole_in(&value["seed"], 0, u32::MAX as i64) {
            m.seed = s as u32;
        }
        if let Some(a) = in_range(&value["accent"], 0.0, 1.0) {
            m.accent = a;
        }
        m.fill_every = whole_in(&value["fillEvery"], 2, 64).map(|n| n as u8);
        if let Some(steps) = whole_in(&value["barSteps"], 4, 28) {
            m.bar_steps = steps as u8;
        }
        if let Some(voices) = value["voices"].as_array() {
            for (i, v) in voices.iter().take(VOICES).enumerate() {
                m.voices[i] = Voice::read(v, i);
            }
        }
        for pattern in value["patterns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Pattern::read)
        {
            let (mut pattern, longest) = (pattern, m.max_length());
            // A length this song's bars do not reach is one bar.
            if pattern.length > longest {
                pattern.length = m.bar_steps;
            }
            for lane in &mut pattern.lanes {
                lane.length = lane.length.filter(|&n| n <= longest);
                lane.steps.retain(|s| s.at < longest);
            }
            pattern.accents.retain(|&a| a < longest);
            if m.find(pattern.slot).is_ok() {
                continue;
            }
            m.store(pattern);
        }
        m.chain = value["chain"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_CHAIN)
            .map(|v| whole_in(v, 0, SLOTS as i64 - 1).map(|n| n as u16))
            .collect();
        if value["strip"].is_object() {
            m.strip = DrumStrip::read(&value["strip"]);
        }
        // A sample whose entry is unusable leaves its voice on the kit.
        let table: Vec<Option<PadSample>> = value["samples"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_SAMPLES)
            .map(PadSample::read)
            .collect();
        let named: Vec<Option<PadSample>> = m
            .voices
            .iter()
            .map(|v| {
                v.sample
                    .and_then(|i| table.get(usize::from(i)).cloned().flatten())
            })
            .collect();
        for (voice, sample) in named.into_iter().enumerate() {
            m.place_sample(voice, sample);
        }
        m.kit_source = KitSource::read(&value["kitSource"]);
        m.tidy();
        Some(m)
    }
    /// A fingerprint of the kit's sound ([`Self::kit_sound`]): FNV-1a over
    /// its JSON, 16 hex digits.
    pub fn kit_hash(&self) -> String {
        let json = serde_json::to_string(&self.kit_sound()).unwrap_or_default();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in json.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{h:016x}")
    }
    /// The pads' sound moved since the kit was chosen, loaded or saved
    /// (without a source: since the stock kit as it comes). The kit
    /// picker's lamp, and whether "Save kit" saves anything.
    pub fn kit_changed(&self) -> bool {
        let base = match &self.kit_source {
            Some(source) => source.sound_hash().to_owned(),
            None => Self {
                kit: self.kit.clone(),
                ..Self::default()
            }
            .kit_hash(),
        };
        base != self.kit_hash()
    }
    /// The saved kit the pads were loaded or saved as, if any.
    pub fn saved_kit(&self) -> Option<&str> {
        match &self.kit_source {
            Some(KitSource::Saved { id, .. }) => Some(id),
            _ => None,
        }
    }
    /// The user sample voice `voice` plays, if any.
    pub fn voice_sample(&self, voice: usize) -> Option<&PadSample> {
        let index = self.voices.get(voice)?.sample?;
        self.samples.get(usize::from(index))
    }
    /// Whether any voice plays a user sample (the song is version 5).
    pub fn uses_samples(&self) -> bool {
        (0..self.voices.len()).any(|v| self.voice_sample(v).is_some())
    }
    /// Put `sample` on `voice` (none: back to the kit's sound), reusing an
    /// entry of the same recording. [`Self::tidy`] keeps the table to what
    /// is used, in voice order.
    fn place_sample(&mut self, voice: usize, sample: Option<PadSample>) -> Option<()> {
        let index = match sample {
            Some(sample) => Some(match self.samples.iter().position(|s| *s == sample) {
                Some(i) => i,
                None => {
                    self.samples.push(sample);
                    self.samples.len() - 1
                }
            }),
            None => None,
        };
        self.voices.get_mut(voice)?.sample = index.map(|i| i as u8);
        Some(())
    }
    /// The kit as a user kit stores it: the stock kit under the samples,
    /// each voice's sound (its controls, choke group and sample) and the
    /// samples. Mute and solo are the song's mix, not the kit's.
    pub fn kit_sound(&self) -> KitSound {
        KitSound {
            kit: self.kit.clone(),
            voices: self
                .voices
                .iter()
                .enumerate()
                .map(|(i, v)| KitVoice {
                    level: v.level,
                    pan: v.pan,
                    tune: v.tune,
                    decay: v.decay,
                    tone: v.tone,
                    drive: v.drive,
                    choke: v.choke,
                    sample: self.voice_sample(i).cloned(),
                })
                .collect(),
        }
    }
    fn find(&self, slot: u16) -> Result<usize, usize> {
        self.patterns.binary_search_by_key(&slot, |p| p.slot)
    }
    /// The pattern in `slot` (a blank one if it was never written).
    pub fn pattern(&self, slot: u16) -> Pattern {
        self.find(slot)
            .map(|i| self.patterns[i].clone())
            .unwrap_or_else(|_| self.blank(slot))
    }
    /// An untouched pattern: one bar.
    fn blank(&self, slot: u16) -> Pattern {
        Pattern { length: self.bar_steps, ..Pattern::new(slot) }
    }
    /// The song's bar became `steps` sixteenths: every pattern's bars with it
    /// ([`Pattern::refit`]). The chain names a pattern a bar as before.
    pub fn refit(&mut self, steps: u8) {
        if steps == self.bar_steps {
            return;
        }
        for pattern in &mut self.patterns {
            pattern.refit(self.bar_steps, steps);
        }
        self.bar_steps = steps;
    }
    /// Laid out for another bar than 4/4's, or holding steps put aside.
    pub fn refitted(&self) -> bool {
        self.bar_steps != BAR_STEPS || self.patterns.iter().any(|p| !p.spare.is_empty())
    }
    /// The longest a pattern is set to: 64 steps, or four longer bars.
    fn max_length(&self) -> u8 {
        64.max(4 * self.bar_steps.min(MAX_STEPS / 4))
    }
    fn stored(&self, slot: u16) -> Option<&Pattern> {
        self.find(slot).ok().map(|i| &self.patterns[i])
    }
    fn pattern_mut(&mut self, slot: u16) -> &mut Pattern {
        let i = match self.find(slot) {
            Ok(i) => i,
            Err(i) => {
                let blank = self.blank(slot);
                self.patterns.insert(i, blank);
                i
            }
        };
        &mut self.patterns[i]
    }
    fn store(&mut self, mut pattern: Pattern) {
        let slot = pattern.slot;
        pattern.lanes.resize(VOICES, Lane::default());
        *self.pattern_mut(slot) = pattern;
    }
    /// Drop blank patterns and the chain's silent tail.
    fn tidy(&mut self) {
        // The sample table: what the voices use, in voice order.
        let used: Vec<Option<PadSample>> = (0..self.voices.len())
            .map(|v| self.voice_sample(v).cloned())
            .collect();
        if used.iter().any(Option::is_some) || !self.samples.is_empty() {
            self.samples.clear();
            for (voice, sample) in used.into_iter().enumerate() {
                self.place_sample(voice, sample);
            }
        }
        let steps = self.bar_steps;
        self.patterns.retain(|p| !p.is_blank(steps));
        while self.chain.last() == Some(&None) {
            self.chain.pop();
        }
    }
    /// A bar of the song's time signature in beats, as the steps count it.
    pub fn bar_beats(&self) -> f64 {
        f64::from(self.bar_steps) * STEP_BEATS
    }
    /// The song length the drums make on their own, in beats: the
    /// selected pattern rounded up to whole bars (Pattern mode), or the
    /// chain (Song mode, at least a bar).
    pub fn length_beats(&self, bar: f64) -> f64 {
        let bar = Playback::new(bar).bar;
        match self.mode {
            Mode::Pattern => crate::loop_format::bar_length(
                self.stored(self.selected)
                    .map_or(f64::from(self.bar_steps) * STEP_BEATS, Pattern::beats),
                bar,
            ),
            Mode::Song => self.chain.len().max(1) as f64 * bar,
        }
        .min(crate::loop_format::MAX_BEATS)
    }
    /// The drums have a beat to play: in Pattern mode the selected pattern
    /// holds a step, in Song mode a pattern the chain plays does. (A
    /// machine with none is still the song's, but Play has nothing to
    /// sound: `Looper`'s `playable`.)
    pub fn has_beat(&self) -> bool {
        match self.mode {
            Mode::Pattern => self.holds(self.selected),
            Mode::Song => self.chain.iter().flatten().any(|&slot| self.holds(slot)),
        }
    }
    /// Nothing was written: no pattern holds a step and no chain is laid out.
    pub fn is_blank(&self) -> bool {
        self.chain.is_empty() && self.patterns.iter().all(|p| p.lanes.iter().all(|l| l.steps.is_empty()))
    }
    /// Pattern `slot` is stored and holds a step.
    fn holds(&self, slot: u16) -> bool {
        self.stored(slot)
            .is_some_and(|p| p.lanes.iter().any(|l| !l.steps.is_empty()))
    }
    /// Where the drums stop sounding in a song `length` beats long (at
    /// most `length`): Pattern mode repeats its pattern to the song's end;
    /// Song mode ends after the chain's last bar whose pattern holds a step
    /// (bars of silence after it play nothing). 0: no beat at all.
    pub fn sounding_end(&self, bar: f64, length: f64) -> f64 {
        if !self.has_beat() {
            return 0.0;
        }
        match self.mode {
            Mode::Pattern => length,
            Mode::Song => {
                let bar = Playback::new(bar).bar;
                self.chain
                    .iter()
                    .rposition(|s| s.is_some_and(|slot| self.holds(slot)))
                    .map_or(0.0, |i| (i + 1) as f64 * bar)
                    .min(length)
            }
        }
    }
    /// Every stored step, in every pattern.
    pub fn step_count(&self) -> usize {
        self.patterns
            .iter()
            .flat_map(|p| &p.lanes)
            .map(|l| l.steps.len())
            .sum()
    }
    /// The voices that sound: unmuted, and soloed when any voice is.
    pub fn audible(&self, voice: usize) -> bool {
        let v = &self.voices[voice];
        !v.mute && (v.solo || !self.voices.iter().any(|v| v.solo))
    }
    /// The runs of patterns over song beats `[lo, hi)`.
    fn runs(&self, lo: f64, hi: f64, play: &Playback) -> Vec<Run> {
        match self.mode {
            Mode::Pattern => {
                let whole = |slot, anchor: Option<f64>| Run {
                    slot,
                    lo: anchor.unwrap_or(f64::NEG_INFINITY),
                    hi: f64::INFINITY,
                    anchor: anchor.unwrap_or(0.0),
                    taken: anchor.is_some(),
                };
                match play.switch {
                    Some(s) => {
                        let mut runs = vec![];
                        if lo < s.at {
                            runs.push(Run {
                                hi: s.at,
                                ..whole(s.from, s.from_anchor)
                            });
                        }
                        if hi > s.at {
                            runs.push(whole(self.selected, Some(s.at)));
                        }
                        runs
                    }
                    None => vec![whole(self.selected, play.anchor)],
                }
            }
            Mode::Song => {
                let bar = play.bar;
                let mut runs = vec![];
                let mut i = 0;
                while i < self.chain.len() {
                    let Some(slot) = self.chain[i] else {
                        i += 1;
                        continue;
                    };
                    let mut j = i + 1;
                    while j < self.chain.len() && self.chain[j] == Some(slot) {
                        j += 1;
                    }
                    let (start, end) = (i as f64 * bar, j as f64 * bar);
                    if end > lo && start < hi {
                        runs.push(Run {
                            slot,
                            lo: start,
                            hi: end,
                            anchor: start,
                            taken: false,
                        });
                    }
                    i = j;
                }
                runs
            }
        }
    }
    /// How many `unit`s have begun from `anchor` up to `beat`, counting on
    /// through the song's repeats (a run inside the repeat restarts its
    /// count each time round, offset by the passes it made before).
    fn count(beat: f64, anchor: f64, unit: f64, hi: f64, repeat: Option<Repeat>) -> u64 {
        let c = |x: f64| ((x - anchor) / unit + EPS).floor().max(0.0);
        match repeat {
            None => c(beat) as u64,
            Some(r) => {
                let first = c(r.lo.max(anchor));
                // The units that begin inside the repeat's part of the run.
                let last = ((r.hi.min(hi) - anchor) / unit - EPS).ceil() - 1.0;
                let span = (last - first + 1.0).max(1.0);
                (r.cycle as f64 * span + (c(beat) - first).max(0.0)) as u64
            }
        }
    }
    /// Whether a fill plays at song beat `beat`.
    pub fn fill_at(&self, beat: f64, play: &Playback) -> bool {
        play.fill
            || self.fill_every.is_some_and(|n| {
                let bar = Self::count(beat, 0.0, play.bar, f64::INFINITY, play.repeat);
                bar % n as u64 == n as u64 - 1
            })
    }
    /// The hits after song beat `from` up to and including `to`, sorted by
    /// beat then voice. A step belongs to the run (and the song's repeat,
    /// `play.repeat`) its grid slot is in; its hits sound where swing,
    /// nudge, ratchet and flam put them, even outside that run or repeat
    /// (up to [`REACH`] beyond): a window that ends past a repeat's end
    /// holds that pass's late hits, and the next pass's early ones are its
    /// own window's, before the repeat's start.
    pub fn hits_between(&self, from: f64, to: f64, play: &Playback) -> Vec<Hit> {
        let mut hits = vec![];
        // An empty or NaN window has no hits.
        if from.partial_cmp(&to) != Some(std::cmp::Ordering::Less) {
            return hits;
        }
        for run in self.runs(from - REACH, to + REACH, play) {
            let Some(pattern) = self.stored(run.slot) else {
                continue;
            };
            let (mut lo, mut hi) = (run.lo.max(run.anchor), run.hi);
            if let Some(r) = play.repeat {
                lo = lo.max(r.lo);
                hi = hi.min(r.hi);
            }
            if lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) {
                continue;
            }
            for voice in 0..VOICES {
                let lane = &pattern.lanes[voice];
                if lane.steps.is_empty() || !self.audible(voice) {
                    continue;
                }
                self.lane_hits(pattern, voice, run, (lo, hi), (from, to), play, &mut hits);
            }
        }
        hits.sort_by(|a, b| {
            a.beat
                .partial_cmp(&b.beat)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.voice.cmp(&b.voice))
        });
        hits
    }
    /// Where step `k` (counted from the run's anchor) of a lane with steps
    /// `d` beats long plays, before nudge: on the swung sixteenth grid
    /// ([`swing_at`]; at 1×, its odd steps late by `delay` of a step).
    fn swung(anchor: f64, k: i64, d: f64, delay: f64) -> f64 {
        if d == STEP_BEATS || delay == 0.0 {
            anchor + k as f64 * d + if k.rem_euclid(2) == 1 { delay * d } else { 0.0 }
        } else {
            anchor + swing_at(k as f64 * d, delay)
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn lane_hits(
        &self,
        pattern: &Pattern,
        voice: usize,
        run: Run,
        (lo, hi): (f64, f64),
        (from, to): (f64, f64),
        play: &Playback,
        hits: &mut Vec<Hit>,
    ) {
        let lane = &pattern.lanes[voice];
        let d = lane.step_beats();
        let n = pattern.lane_length(voice) as i64;
        let delay = swing_delay(pattern.lane_swing(voice));
        let first = (((from - run.anchor) / d).floor() as i64 - 3).max(0);
        let last = ((to - run.anchor) / d).ceil() as i64 + 3;
        let base = self.voices[voice];
        for k in first..=last {
            let grid = run.anchor + k as f64 * d;
            // A step belongs to the run (and repeat) its grid slot is in.
            if grid < lo - EPS || grid >= hi - EPS {
                continue;
            }
            let i = k.rem_euclid(n) as u8;
            let Some(step) = lane.step(i) else {
                continue;
            };
            let repeat = if run.taken { None } else { play.repeat };
            let pass = Self::count(grid, run.anchor, d * n as f64, run.hi, repeat);
            let fill = self.fill_at(grid, play);
            if !step.condition.plays(pass, fill) {
                continue;
            }
            if step.probability < 100
                && roll(self.seed, run.slot, voice, i, pass) >= step.probability
            {
                continue;
            }
            let accent_step = (((grid - run.anchor) / STEP_BEATS + EPS).floor() as i64)
                .rem_euclid(pattern.length as i64) as u8;
            let accented = pattern.accents.binary_search(&accent_step).is_ok();
            let velocity = if accented {
                (step.velocity + self.accent).min(1.0)
            } else {
                step.velocity
            };
            let lock = |param| step.locks.get(param).unwrap_or(base.param(param));
            let sound = HitSound {
                level: lock(LockParam::Level),
                pan: lock(LockParam::Pan),
                tune: lock(LockParam::Tune),
                decay: lock(LockParam::Decay),
                tone: lock(LockParam::Tone),
                drive: lock(LockParam::Drive),
                choke: base.choke,
                sample: self.voice_sample(voice).map(PadSample::key),
            };
            let at =
                Self::swung(run.anchor, k, d, delay) + step.nudge as f64 / STEP_TICKS as f64 * d;
            // Never clamped: a hit outside the run plays where it falls.
            let mut push = |beat: f64, velocity: f64, sub: u8| {
                if beat > from && beat <= to {
                    hits.push(Hit {
                        voice,
                        pad: PADS[voice],
                        velocity,
                        beat,
                        sound,
                        slot: run.slot,
                        step: i,
                        sub,
                        pass,
                    });
                }
            };
            if step.flam {
                push(at - FLAM_BEATS, velocity * FLAM_VELOCITY, 0);
            }
            let r = step.ratchet.max(1) as f64;
            for j in 0..step.ratchet.max(1) {
                push(at + j as f64 * d / r, velocity, j + 1);
            }
        }
    }
    /// The run playing at song beat `beat`.
    fn run_at(&self, beat: f64, play: &Playback) -> Option<Run> {
        self.runs(beat, beat + EPS, play)
            .into_iter()
            .find(|r| beat >= r.lo - EPS && beat < r.hi - EPS)
    }
    /// Where the playhead is at song beat `beat` (for the UI).
    pub fn view_at(&self, beat: f64, play: &Playback) -> DrumView {
        let run = self.run_at(beat, play);
        let pattern = run.map(|r| self.pattern(r.slot));
        let steps = (0..VOICES)
            .map(|voice| {
                let (run, pattern) = (run?, pattern.as_ref()?);
                let d = pattern.lanes[voice].step_beats();
                let k = ((beat - run.anchor) / d + EPS).floor() as i64;
                (k >= 0).then(|| k.rem_euclid(pattern.lane_length(voice) as i64) as u8)
            })
            .collect();
        DrumView {
            mode: self.mode,
            selected: self.selected,
            pattern: run.map(|r| r.slot),
            steps,
            fill: self.fill_at(beat, play),
            queued: play.switch.filter(|s| beat < s.at).map(|_| self.selected),
        }
    }

    /// Apply one edit. `Some` when it changed the machine, with the pattern
    /// slot it wrote (or made) when it is about one; `None` when it changed
    /// nothing or was refused.
    pub fn apply(&mut self, edit: &DrumEdit) -> Option<Applied> {
        let mut next = self.clone();
        let slot = next.edit(edit)?;
        next.tidy();
        if next == *self {
            return None;
        }
        *self = next;
        Some(Applied { slot })
    }
    fn lane_mut(&mut self, slot: u16, voice: u8) -> Option<&mut Lane> {
        if slot >= SLOTS || voice as usize >= VOICES {
            return None;
        }
        Some(&mut self.pattern_mut(slot).lanes[voice as usize])
    }
    fn free_slot(&self) -> Option<u16> {
        (0..SLOTS).find(|&s| {
            self.find(s).is_err() && s != self.selected && !self.chain.contains(&Some(s))
        })
    }
    fn edit(&mut self, edit: &DrumEdit) -> Option<Option<u16>> {
        use DrumEdit as E;
        let longest = self.max_length();
        let valid_step = |s: u8| s < longest;
        Some(match edit {
            E::Toggle {
                pattern,
                voice,
                step,
            } => {
                let step = *step;
                if !valid_step(step) {
                    return None;
                }
                let lane = self.lane_mut(*pattern, *voice)?;
                if lane.remove(step).is_none() {
                    lane.put(Step::new(step));
                }
                Some(*pattern)
            }
            E::Paint {
                pattern,
                voice,
                steps,
                on,
                velocity,
            } => {
                let velocity = velocity.and_then(|v| clamp(v, 0.0, 1.0));
                let lane = self.lane_mut(*pattern, *voice)?;
                for &s in steps.iter().filter(|s| valid_step(**s)) {
                    match (*on, lane.step(s).is_some()) {
                        (true, false) => {
                            let mut step = Step::new(s);
                            if let Some(v) = velocity {
                                step.velocity = v;
                            }
                            lane.put(step);
                        }
                        (false, true) => {
                            lane.remove(s);
                        }
                        _ => {}
                    }
                }
                Some(*pattern)
            }
            E::SetSteps {
                pattern,
                voice,
                steps,
                change,
            } => {
                let lane = self.lane_mut(*pattern, *voice)?;
                for &s in steps {
                    if let Some(step) = lane.step_mut(s) {
                        change.apply(step);
                    }
                }
                Some(*pattern)
            }
            E::SetLock {
                pattern,
                voice,
                steps,
                param,
                value,
            } => {
                let lane = self.lane_mut(*pattern, *voice)?;
                for &s in steps {
                    if let Some(step) = lane.step_mut(s) {
                        step.locks.set(*param, *value);
                    }
                }
                Some(*pattern)
            }
            E::SetVoice { voice, change } => {
                let v = self.voices.get_mut(*voice as usize)?;
                change.apply(v);
                None
            }
            E::SetLane { change, .. } if change.length.is_some_and(|n| n > self.max_length()) => return None,
            E::SetLane {
                pattern,
                voice,
                change,
            } => {
                change.apply(self.lane_mut(*pattern, *voice)?)?;
                Some(*pattern)
            }
            E::SetLaneSteps {
                pattern,
                voice,
                steps,
                length,
                rate,
                swing,
            } => {
                let longest = self.max_length();
                if length.is_some_and(|n| n > longest) {
                    return None;
                }
                let lane = self.lane_mut(*pattern, *voice)?;
                LaneChange {
                    length: *length,
                    rate: *rate,
                    swing: *swing,
                }
                .apply(lane)?;
                lane.steps = steps.iter().filter(|s| s.at < longest).cloned().collect();
                Some(*pattern)
            }
            E::SetName { pattern, name } => {
                if *pattern >= SLOTS {
                    return None;
                }
                self.pattern_mut(*pattern).name = name.as_deref().and_then(sanitize_name);
                Some(*pattern)
            }
            E::SetPattern { pattern, change } => {
                if *pattern >= SLOTS {
                    return None;
                }
                let longest = self.max_length();
                let p = self.pattern_mut(*pattern);
                if let Some(n) = change.length {
                    if !(1..=longest).contains(&n) {
                        return None;
                    }
                    p.length = n;
                }
                if let Some(s) = change.swing {
                    p.swing = clamp(s, MIN_SWING, MAX_SWING)?;
                }
                Some(*pattern)
            }
            E::SetAccent { pattern, step, on } => {
                if *pattern >= SLOTS || !valid_step(*step) {
                    return None;
                }
                let accents = &mut self.pattern_mut(*pattern).accents;
                match (accents.binary_search(step), on) {
                    (Err(i), true) => accents.insert(i, *step),
                    (Ok(i), false) => {
                        accents.remove(i);
                    }
                    _ => {}
                }
                Some(*pattern)
            }
            E::Paste { to, pattern } => {
                if *to >= SLOTS {
                    return None;
                }
                let mut p = pattern.clone();
                p.slot = *to;
                self.store(p);
                Some(*to)
            }
            E::PlaceReference { pattern, start_bar, bars, song_bars } => {
                // Keep every existing pattern. An explicit placement can change
                // the bars it names; all other bars keep their old assignment.
                let slot = if self.stored(self.selected).is_none() && !self.chain.contains(&Some(self.selected)) {
                    self.selected
                } else {
                    self.free_slot()?
                };
                if start_bar.is_some() || self.mode == Mode::Song {
                    let first = start_bar.map(usize::from).unwrap_or(self.chain.len());
                    let end = first.checked_add(usize::from(*bars))?;
                    let arrange_repeated_pattern = self.mode == Mode::Pattern && self.chain.is_empty();
                    if *bars == 0 || end > MAX_CHAIN || (arrange_repeated_pattern && usize::from(*song_bars) > MAX_CHAIN) {
                        return None;
                    }
                    if arrange_repeated_pattern {
                        let old = self.holds(self.selected).then_some(self.selected);
                        self.chain = vec![old; usize::from(*song_bars)];
                    }
                    self.mode = Mode::Song;
                    self.chain.resize(self.chain.len().max(end), None);
                    self.chain[first..end].fill(Some(slot));
                }
                let mut pattern = pattern.clone();
                pattern.slot = slot;
                // What was heard came in bars of sixteen steps.
                if u16::from(pattern.length) == *bars * u16::from(BAR_STEPS) {
                    pattern.refit(BAR_STEPS, self.bar_steps);
                }
                self.store(pattern);
                self.selected = slot;
                Some(slot)
            }
            E::Duplicate { from, to } => {
                let to = match to {
                    Some(to) if *to < SLOTS => *to,
                    Some(_) => return None,
                    None => self.free_slot()?,
                };
                if *from >= SLOTS || *from == to {
                    return None;
                }
                let mut p = self.pattern(*from);
                p.slot = to;
                self.store(p);
                Some(to)
            }
            E::Double { pattern } => {
                let p = self.stored(*pattern)?.clone();
                if p.length > self.max_length() / 2 {
                    return None;
                }
                let mut doubled = p.clone();
                doubled.length = p.length * 2;
                doubled.accents = p
                    .accents
                    .iter()
                    .filter(|a| **a < p.length)
                    .flat_map(|a| [*a, *a + p.length])
                    .collect();
                doubled.accents.sort_unstable();
                for (voice, lane) in doubled.lanes.iter_mut().enumerate() {
                    let n = p.lane_length(voice);
                    if n > self.max_length() / 2 {
                        continue;
                    }
                    if lane.length.is_some() {
                        lane.length = Some(n * 2);
                    }
                    let copies: Vec<Step> = lane
                        .steps
                        .iter()
                        .filter(|s| s.at < n)
                        .map(|s| Step { at: s.at + n, ..*s })
                        .collect();
                    lane.steps.retain(|s| s.at < n);
                    for s in copies {
                        lane.put(s);
                    }
                }
                self.store(doubled);
                Some(*pattern)
            }
            E::ClearVoice { pattern, voice } => {
                self.lane_mut(*pattern, *voice)?.steps.clear();
                Some(*pattern)
            }
            E::ClearLocks {
                pattern,
                voice,
                steps,
            } => {
                if *pattern >= SLOTS {
                    return None;
                }
                let voices: Vec<usize> = match voice {
                    Some(v) if (*v as usize) < VOICES => vec![*v as usize],
                    Some(_) => return None,
                    None => (0..VOICES).collect(),
                };
                let p = self.pattern_mut(*pattern);
                for v in voices {
                    for step in &mut p.lanes[v].steps {
                        if steps.as_ref().is_none_or(|list| list.contains(&step.at)) {
                            step.locks = Locks::default();
                        }
                    }
                }
                Some(*pattern)
            }
            E::ClearPattern { pattern } => {
                if *pattern >= SLOTS {
                    return None;
                }
                let i = self.find(*pattern).ok()?;
                self.patterns.remove(i);
                Some(*pattern)
            }
            E::SetMode { mode } => {
                self.mode = *mode;
                None
            }
            E::Select { pattern } => {
                if *pattern >= SLOTS {
                    return None;
                }
                self.selected = *pattern;
                Some(*pattern)
            }
            E::SetKit { kit } => {
                if !valid_kit(kit) {
                    return None;
                }
                self.kit = kit.clone();
                self.kit_source = Some(KitSource::Stock {
                    sound_hash: self.kit_hash(),
                });
                None
            }
            E::KeepKit { id } => {
                if id.is_empty() || id.len() > 128 {
                    return None;
                }
                self.kit_source = Some(KitSource::Saved {
                    id: id.clone(),
                    sound_hash: self.kit_hash(),
                });
                None
            }
            E::SetSample { voice, sample } => {
                let sample = match sample {
                    Some(s) => Some(PadSample::new(&s.hash, &s.name)?),
                    None => None,
                };
                self.place_sample(usize::from(*voice), sample)?;
                None
            }
            E::LoadKit { sound, id } => {
                if !valid_kit(&sound.kit) || sound.voices.len() != VOICES {
                    return None;
                }
                self.kit = sound.kit.clone();
                for (i, v) in sound.voices.iter().enumerate() {
                    let sample = match &v.sample {
                        Some(s) => Some(PadSample::new(&s.hash, &s.name)?),
                        None => None,
                    };
                    let voice = &mut self.voices[i];
                    for (value, param) in [
                        (v.level, LockParam::Level),
                        (v.pan, LockParam::Pan),
                        (v.tune, LockParam::Tune),
                        (v.decay, LockParam::Decay),
                        (v.tone, LockParam::Tone),
                        (v.drive, LockParam::Drive),
                    ] {
                        let (lo, hi) = param.range();
                        *voice.param_mut(param) = clamp(value, lo, hi)?;
                    }
                    voice.choke = v.choke.min(MAX_CHOKE);
                    self.place_sample(i, sample);
                }
                self.kit_source = match id {
                    Some(id) if !id.is_empty() && id.len() <= 128 => Some(KitSource::Saved {
                        id: id.clone(),
                        sound_hash: self.kit_hash(),
                    }),
                    _ => None,
                };
                None
            }
            E::SetAccentAmount { amount } => {
                self.accent = clamp(*amount, 0.0, 1.0)?;
                None
            }
            E::SetFillEvery { bars } => {
                self.fill_every = match bars {
                    Some(n) if (2..=64).contains(n) => Some(*n),
                    Some(_) => return None,
                    None => None,
                };
                None
            }
            E::SetSeed { seed } => {
                self.seed = *seed;
                None
            }
            E::SetStrip { change } => {
                let strip = &mut self.strip;
                if let Some(l) = change.level.and_then(|v| clamp(v, DrumStrip::LEVEL.0, DrumStrip::LEVEL.1)) {
                    strip.level = l;
                }
                if let Some(p) = change.pan.and_then(|v| clamp(v, -1.0, 1.0)) {
                    strip.pan = p;
                }
                if let Some(m) = change.mute {
                    strip.mute = m;
                }
                if let Some(s) = change.solo {
                    strip.solo = s;
                }
                if let Some(r) = change.reverb.and_then(|v| clamp(v, 0.0, 1.0)) {
                    strip.reverb = r;
                }
                if let Some(hz) = change.low_cut.filter(|v| !v.is_nan()) {
                    // Under the lowest corner it is off.
                    let (least, most) = crate::mixer::LOW_CUT;
                    strip.low_cut = if hz < least { 0.0 } else { hz.min(most) };
                }
                None
            }
            E::SetChain { bar, bars, pattern } => {
                let (bar, bars) = (*bar as usize, *bars as usize);
                if pattern.is_some_and(|p| p >= SLOTS) || bars == 0 || bar + bars > MAX_CHAIN {
                    return None;
                }
                if self.chain.len() < bar + bars {
                    self.chain.resize(bar + bars, None);
                }
                for entry in &mut self.chain[bar..bar + bars] {
                    *entry = *pattern;
                }
                *pattern
            }
            E::InsertBars { bar, bars } => {
                let (bar, bars) = (*bar as usize, *bars as usize);
                if bar > self.chain.len() || bars == 0 || self.chain.len() + bars > MAX_CHAIN {
                    return None;
                }
                self.chain.splice(bar..bar, std::iter::repeat_n(None, bars));
                None
            }
            E::DeleteBars { bar, bars } => {
                let bar = *bar as usize;
                if bar >= self.chain.len() || *bars == 0 {
                    return None;
                }
                let end = (bar + *bars as usize).min(self.chain.len());
                self.chain.drain(bar..end);
                None
            }
            E::MakeUnique { bar } => {
                let bar = *bar as usize;
                let slot = (*self.chain.get(bar)?)?;
                let mut start = bar;
                while start > 0 && self.chain[start - 1] == Some(slot) {
                    start -= 1;
                }
                let mut end = bar + 1;
                while end < self.chain.len() && self.chain[end] == Some(slot) {
                    end += 1;
                }
                let to = self.free_slot()?;
                let mut copy = self.pattern(slot);
                copy.slot = to;
                // A blank copy stays blank (tidy would drop it): it is
                // still the run's own pattern from here on.
                self.store(copy);
                for entry in &mut self.chain[start..end] {
                    *entry = Some(to);
                }
                Some(to)
            }
            E::RecordHit { .. } => return None,
        })
    }

    /// Record a live hit on `voice` at song beat `beat` into the pattern
    /// playing there: quantized to the lane's swung grid (or not), pulled
    /// `strength` (0–1) of the way to it, and kept as a step with the rest
    /// as its nudge. `erase` removes the step there instead. `None` when no
    /// pattern plays at that beat or nothing changed.
    #[allow(clippy::too_many_arguments)]
    pub fn record_hit(
        &mut self,
        voice: usize,
        beat: f64,
        velocity: f64,
        quantize: Quantize,
        strength: f64,
        erase: bool,
        play: &Playback,
    ) -> Option<Recorded> {
        if voice >= VOICES || !beat.is_finite() {
            return None;
        }
        let run = self.run_at(beat, play)?;
        let pattern = self.pattern(run.slot);
        let lane = &pattern.lanes[voice];
        let d = lane.step_beats();
        let n = pattern.lane_length(voice) as i64;
        let delay = swing_delay(pattern.lane_swing(voice));
        let pos = |k: i64| Self::swung(run.anchor, k, d, delay);
        // The step whose swung slot is nearest; the earlier one on a tie
        // (a 32nd between two steps belongs to the first, nudged late).
        let nearest = |at: f64| {
            let k0 = ((at - run.anchor) / d).round() as i64;
            let mut best = (k0 - 1).max(0);
            for k in best + 1..=k0 + 1 {
                if (at - pos(k)).abs() < (at - pos(best)).abs() - EPS {
                    best = k;
                }
            }
            best
        };
        let k = nearest(beat);
        let target = match quantize {
            Quantize::Off => beat,
            Quantize::Sixteenth => pos(k),
            Quantize::ThirtySecond => [
                pos(k),
                (pos(k) + pos(k + 1)) / 2.0,
                if k > 0 {
                    (pos(k - 1) + pos(k)) / 2.0
                } else {
                    pos(k)
                },
            ]
            .into_iter()
            .min_by(|a, b| {
                (beat - a)
                    .abs()
                    .partial_cmp(&(beat - b).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(pos(k)),
            Quantize::Triplet => {
                let g = d * 2.0 / 3.0;
                run.anchor + ((beat - run.anchor) / g).round() * g
            }
        };
        let strength = if quantize == Quantize::Off {
            0.0
        } else {
            clamp(strength, 0.0, 1.0).unwrap_or(1.0)
        };
        let placed = (beat + strength * (target - beat)).max(run.anchor);
        let k = nearest(placed);
        let at = k.rem_euclid(n) as u8;
        let nudge = (((placed - pos(k)) / d) * STEP_TICKS as f64)
            .round()
            .clamp(-(MAX_NUDGE as f64), MAX_NUDGE as f64) as i16;
        let lane = self.lane_mut(run.slot, voice as u8)?;
        if erase {
            lane.remove(at)?;
            self.tidy();
        } else {
            let mut step = lane.step(at).copied().unwrap_or(Step::new(at));
            step.velocity = clamp(velocity, 0.0, 1.0).unwrap_or(DEFAULT_VELOCITY);
            step.nudge = nudge;
            lane.put(step);
        }
        Some(Recorded {
            slot: run.slot,
            voice,
            step: at,
            beat: pos(k) + nudge as f64 / STEP_TICKS as f64 * d,
        })
    }
}

/// What an edit changed: the pattern slot it wrote or made, if it is about one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub slot: Option<u16>,
}

/// Changes to steps that exist (absent fields keep their value).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumStepChange")
)]
#[serde(default)]
pub struct StepChange {
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub velocity: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub probability: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub ratchet: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub nudge: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub condition: Option<Condition>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub flam: Option<bool>,
}
impl StepChange {
    fn apply(&self, step: &mut Step) {
        if let Some(v) = self.velocity.and_then(|v| clamp(v, 0.0, 1.0)) {
            step.velocity = v;
        }
        if let Some(p) = self.probability.and_then(|v| clamp(v.round(), 0.0, 100.0)) {
            step.probability = p as u8;
        }
        if let Some(r) = self
            .ratchet
            .and_then(|v| clamp(v.round(), 1.0, MAX_RATCHET as f64))
        {
            step.ratchet = r as u8;
        }
        if let Some(n) = self
            .nudge
            .and_then(|v| clamp(v.round(), -(MAX_NUDGE as f64), MAX_NUDGE as f64))
        {
            step.nudge = n as i16;
        }
        if let Some(c) = self.condition.filter(|c| c.valid()) {
            step.condition = c;
        }
        if let Some(f) = self.flam {
            step.flam = f;
        }
    }
}
/// Changes to a voice (absent fields keep their value; numbers are clamped
/// to their ranges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumVoiceChange")
)]
#[serde(default)]
pub struct VoiceChange {
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub level: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub pan: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub tune: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub decay: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub tone: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub drive: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub mute: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub solo: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub choke: Option<u8>,
}
impl VoiceChange {
    fn apply(&self, voice: &mut Voice) {
        for (value, param) in [
            (self.level, LockParam::Level),
            (self.pan, LockParam::Pan),
            (self.tune, LockParam::Tune),
            (self.decay, LockParam::Decay),
            (self.tone, LockParam::Tone),
            (self.drive, LockParam::Drive),
        ] {
            let (lo, hi) = param.range();
            if let Some(v) = value.and_then(|v| clamp(v, lo, hi)) {
                *voice.param_mut(param) = v;
            }
        }
        if let Some(m) = self.mute {
            voice.mute = m;
        }
        if let Some(s) = self.solo {
            voice.solo = s;
        }
        if let Some(c) = self.choke.filter(|c| *c <= MAX_CHOKE) {
            voice.choke = c;
        }
    }
}
/// Changes to a lane: `length` 0 or `swing` 0 follow the pattern again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumLaneChange")
)]
#[serde(default)]
pub struct LaneChange {
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub length: Option<u8>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub rate: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub swing: Option<f64>,
}
impl LaneChange {
    /// Apply to `lane`; `None` (refused) on a length over 64, a rate not
    /// in [`RATES`] or a swing outside 50–75 (other than 0).
    fn apply(&self, lane: &mut Lane) -> Option<()> {
        if let Some(n) = self.length {
            if n > MAX_STEPS {
                return None;
            }
            lane.length = (n > 0).then_some(n);
        }
        if let Some(r) = self.rate {
            if !valid_rate(r) {
                return None;
            }
            lane.rate = (r != 1.0).then_some(r);
        }
        if let Some(s) = self.swing {
            if s != 0.0 && !valid_swing(s) {
                return None;
            }
            lane.swing = (s != 0.0).then_some(s);
        }
        Some(())
    }
}
/// Changes to a pattern's length (1–64 steps) or swing (clamped to 50–75).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "typescript",
    derive(ts_rs::TS),
    ts(rename = "DrumPatternChange")
)]
#[serde(default)]
pub struct PatternChange {
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub length: Option<u8>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub swing: Option<f64>,
}

/// One edit of the drum machine (`Command::Drum`). Every one that changes
/// something is an undo step (a gesture's edits are one step).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DrumEdit {
    /// A validated external performance, placed in a fresh pattern and
    /// made playable with its assignment in the same native undo step.
    #[serde(skip)]
    #[cfg_attr(feature = "typescript", ts(skip))]
    PlaceReference {
        pattern: Pattern,
        start_bar: Option<u16>,
        bars: u16,
        song_bars: u16,
    },
    /// Turn a step on (a default step) or off.
    Toggle {
        pattern: u16,
        voice: u8,
        step: u8,
    },
    /// Paint a drag: every listed step on (new ones at `velocity`) or off.
    Paint {
        pattern: u16,
        voice: u8,
        steps: Vec<u8>,
        on: bool,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        velocity: Option<f64>,
    },
    /// Change fields of the listed steps that are on.
    SetSteps {
        pattern: u16,
        voice: u8,
        steps: Vec<u8>,
        change: StepChange,
    },
    /// Lock (or with no value, unlock) a parameter on the listed steps.
    SetLock {
        pattern: u16,
        voice: u8,
        steps: Vec<u8>,
        param: LockParam,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        value: Option<f64>,
    },
    SetVoice {
        voice: u8,
        change: VoiceChange,
    },
    SetLane {
        pattern: u16,
        voice: u8,
        change: LaneChange,
    },
    /// Write a lane whole in one step: its steps (read as a stored lane's,
    /// replacing all it had) and, when present, its length, rate and swing
    /// as [`DrumEdit::SetLane`] sets them (0 follows the pattern). Paste and
    /// duplicate of a lane send one of these.
    SetLaneSteps {
        pattern: u16,
        voice: u8,
        #[serde(deserialize_with = "read_steps")]
        steps: Vec<Step>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        length: Option<u8>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        rate: Option<f64>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        swing: Option<f64>,
    },
    SetPattern {
        pattern: u16,
        change: PatternChange,
    },
    /// Name a pattern ("Fill"), sanitized ([`sanitize_name`]); no name, or
    /// one with nothing left, goes back to the slot label.
    SetName {
        pattern: u16,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        name: Option<String>,
    },
    SetAccent {
        pattern: u16,
        step: u8,
        on: bool,
    },
    /// Write a copied pattern (from [`DrumMachine::pattern`]) into `to`.
    Paste {
        to: u16,
        pattern: Pattern,
    },
    /// Copy a pattern into `to`, or the first free slot.
    Duplicate {
        from: u16,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        to: Option<u16>,
    },
    /// Double a pattern's length (at most 32 steps), its steps repeated.
    Double {
        pattern: u16,
    },
    ClearVoice {
        pattern: u16,
        voice: u8,
    },
    /// Clear locks: one voice's or all, on the listed steps or all.
    ClearLocks {
        pattern: u16,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        voice: Option<u8>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        steps: Option<Vec<u8>>,
    },
    ClearPattern {
        pattern: u16,
    },
    SetMode {
        mode: Mode,
    },
    /// Choose the pattern to edit and (Pattern mode) play: while playing it
    /// takes over at the next bar line.
    Select {
        pattern: u16,
    },
    SetKit {
        kit: String,
    },
    /// Put a user sample on a voice (`null`: back to the kit's sound). The
    /// host imports the file into the sample store first and sends this
    /// with its hash and name.
    SetSample {
        voice: u8,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        sample: Option<PadSample>,
    },
    /// Load a kit's sound whole (a user kit): the stock kit, every voice's
    /// controls, choke group and sample. One undo step. `id`: the saved
    /// kit it is, which the song then names ([`DrumMachine::kit_source`]).
    LoadKit {
        sound: KitSound,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        id: Option<String>,
    },
    /// The pads were just saved as the player's kit `id`: the song names
    /// it, at this sound. No undo step of its own (it changes no sound).
    KeepKit {
        id: String,
    },
    SetAccentAmount {
        amount: f64,
    },
    SetFillEvery {
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        bars: Option<u8>,
    },
    SetSeed {
        seed: u32,
    },
    /// The drums' mixer strip: level, pan, mute and solo.
    SetStrip {
        change: StripChange,
    },
    /// Song mode: `bars` bars from `bar` play `pattern` (none: silence).
    SetChain {
        bar: u16,
        bars: u16,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        pattern: Option<u16>,
    },
    InsertBars {
        bar: u16,
        bars: u16,
    },
    DeleteBars {
        bar: u16,
        bars: u16,
    },
    /// Song mode: give the run of bars around `bar` its own copy of its
    /// pattern (in the first free slot).
    MakeUnique {
        bar: u16,
    },
    /// A pad played live while the transport runs: recorded into the
    /// pattern playing (the looper places it in time).
    RecordHit {
        pad: u8,
        velocity: f64,
        #[serde(default)]
        quantize: Quantize,
        #[serde(default = "full")]
        strength: f64,
        #[serde(default)]
        erase: bool,
    },
}
fn full() -> f64 {
    1.0
}

/// A kit's sound, as a user kit stores it and [`DrumEdit::LoadKit`] loads
/// it: the stock kit whose synthesized voices play under the samples, and
/// twelve voices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumKitSound"))]
pub struct KitSound {
    pub kit: String,
    pub voices: Vec<KitVoice>,
}
/// One voice of a [`KitSound`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "DrumKitVoice"))]
pub struct KitVoice {
    pub level: f64,
    pub pan: f64,
    pub tune: f64,
    pub decay: f64,
    pub tone: f64,
    pub drive: f64,
    pub choke: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub sample: Option<PadSample>,
}
impl KitSound {
    /// Read a stored kit sound leniently: an unknown stock kit is the
    /// default, a missing or bad voice the default voice, a bad value its
    /// default, a bad sample none. `None` when it is not an object.
    pub fn read(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let kit = value["kit"]
            .as_str()
            .filter(|k| valid_kit(k))
            .unwrap_or(DEFAULT_KIT)
            .to_owned();
        let voices = (0..VOICES)
            .map(|i| {
                let v = &value["voices"][i];
                let base = Voice::read(v, i);
                KitVoice {
                    level: base.level,
                    pan: base.pan,
                    tune: base.tune,
                    decay: base.decay,
                    tone: base.tone,
                    drive: base.drive,
                    choke: base.choke,
                    sample: PadSample::read(&v["sample"]),
                }
            })
            .collect();
        Some(Self { kit, voices })
    }
    /// The hashes of the samples it uses.
    pub fn hashes(&self) -> impl Iterator<Item = &str> {
        self.voices
            .iter()
            .filter_map(|v| v.sample.as_ref().map(|s| s.hash.as_str()))
    }
}

#[cfg(test)]
mod tests;
