//! Definition JSON -> validated, compiled instrument plan.
//!
//! This module owns what every instrument shares: metadata, the standard
//! controls, macros, values and variations, the bus, expression evaluation,
//! probing and the cost budget. The voice is compiled by a **renderer
//! family**, one module each, chosen from the voice's source types:
//!
//! - [`modal`]: modal banks, lowpass, tremolo, pan -> `InstrumentProfile`,
//!   rendered by `ModalVoice` (Glass, Waves, Wurlitzer, Vibraphone).
//! - [`sampled`]: one sample set on key zones and velocity layers, stereo
//!   lowpass and low shelf -> `piano::SampledProfile`, rendered by the
//!   sampled voice (Grand piano, Felt).
//! - [`tonewheel`]: drawbars with fold-back, first-key percussion, a noise
//!   click, one lowpass; scanner chorus and rotary cabinet at bus scope ->
//!   `InstrumentProfile` with `organ::VoiceProfile` plus the bank's
//!   `blocks::NoiseBurst` and the destinations' `organ_cabinet::Profile`,
//!   rendered by the Organ voice and cabinets (Organ).
//! - [`tine`]: FM pair, tone, bell and hammer noise, shaper and chorus graph
//!   -> `rhodes::TineProfile`, rendered by the Rhodes voice.
//! - [`strings`]: detuned string pairs, body, partial and thump, amp and
//!   tape shaper -> `InstrumentProfile` + `ice::StringProfile`, rendered by
//!   the Ice voice.
//! - [`resonator`]: the fitted resonator piano (parametric tables, no
//!   recordings), stereo lowpass and low shelf ->
//!   `resonator_voice::ResonatorProfile`, rendered by the engine's
//!   resonator pool (Piano).
//! - [`percussion`]: a drum kit, notes mapped to synthesized pads (body
//!   resonators with a pitch sweep, noise, a metal bank, a click, drive)
//!   -> `percussion_voice::PercussionProfile`, rendered by the engine's
//!   percussion pool (the drum machine's kits).
//!
//! Blocks more than one family shares (the instrument scope, modulated
//! parameters, stage levels, the `noise` source, biquads, the shaper) live in
//! [`blocks`]. Every family's noise compiles onto one `note_dsp::blocks::NoiseBurst`.
//!
//! A family parses its own sources, chain, envelope and end rule, reports its
//! cost and identity, and evaluates its per-note parts without allocating.
//! To add a family: write its module, add a [`VoicePlan`] variant, a line in
//! [`family_of`] and its arms in the `match self.voice` dispatchers below.
//! A source type no family compiles is refused as `Unsupported`.
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{self, slot, Env, Expr, Fault, ParseError, Scope, MAX_MACROS, MAX_VALUES};
use crate::json::{Node, Obj};
use note_dsp::blocks::NoiseBurst;
use note_dsp::compressor::Parameters;
use note_dsp::ice::StringProfile;
use note_dsp::instrument::{BusProfile, InstrumentProfile};
use note_dsp::organ_cabinet::Profile as CabinetProfile;
use note_dsp::percussion_voice::PercussionProfile;
use note_dsp::piano::SampledProfile;
use note_dsp::resonator_voice::ResonatorProfile;
use note_dsp::rhodes::TineProfile;
use note_dsp::{Error as DspError, InstrumentEngine, Route, VoiceId, VoiceParams};

mod blocks;
mod modal;
mod percussion;
mod resonator;
mod sampled;
mod strings;
mod tine;
mod tonewheel;
pub use blocks::{LFO_SHAPES, NOISE_FADES, NOISE_ROUNDING, SHAPER_CURVES};
pub use modal::SourceWaveform;
pub use percussion::{
    recipe as percussion_recipe, PadAdjust, PadInfo, CONTROLS as PAD_CONTROLS, MAX_CHOKE, MAX_PADS,
    RECIPES as PERCUSSION_RECIPES, TAIL_SECONDS as PERCUSSION_TAIL_SECONDS,
};
pub use resonator::TAIL_SECONDS as RESONATOR_TAIL_SECONDS;
pub use resonator::{Parameter as ResonatorParameter, PARAMETERS as RESONATOR_PARAMETERS};
pub use sampled::{SampleZone, CROSSFADES, FILE_SET, MAX_FILE_ZONES, SAMPLE_SETS};
pub use tonewheel::{
    chorus_setting, rotary_speed, CHORUS_SETTINGS, LIMIT_RULES, PERCUSSION_WHEN, ROTARY_SPEEDS,
};

/// The only format this crate reads.
pub const FORMAT: &str = "note.instrument/1";
/// Most variations a definition may offer.
pub const MAX_VARIATIONS: usize = 16;
/// Engine-wide headroom subtracted from every bus trim (dB).
pub const HEADROOM_DB: f64 = 4.7;

/// Per-voice cost units, calibrated from measured render time: one unit is
/// 6.25 ns per voice-sample on the measuring machine (release build, 48 kHz),
/// so the 48-unit budget is 300 ns per voice-sample. Each block's cost is the
/// time `examples/cost_measure.rs` measures for it, in hundredths of a unit.
/// Each family's units live in its module and are re-exported here.
pub mod cost {
    pub use super::blocks::cost::*;
    pub use super::modal::cost::*;
    pub use super::percussion::cost as percussion;
    pub use super::resonator::cost::RESONATOR;
    pub use super::sampled::cost::*;
    pub use super::strings::cost::*;
    pub use super::tine::cost::*;
    /// Block costs are in hundredths of a unit (`PER_UNIT`); a voice costs
    /// the sum of its blocks rounded up to whole units.
    pub const PER_UNIT: u32 = 100;
    /// The voice itself and its linear output envelope (always present).
    /// End rules (`release`, `max_length`) are bookkeeping and cost nothing.
    pub const ENVELOPE: u32 = 151;
    /// A definition whose voice costs more than this many whole units is
    /// refused.
    pub const MAX_VOICE: u32 = 48;
    /// Measured render time of one unit, ns per voice-sample (the
    /// calibration's machine, release build, 48 kHz).
    pub const NS_PER_UNIT: f64 = 6.25;
    /// Whole units for a sum of block costs (rounded up).
    pub const fn units(hundredths: u32) -> u32 {
        hundredths.div_ceil(PER_UNIT)
    }
    /// A block cost written in units, e.g. `2.86`.
    pub fn shown(hundredths: u32) -> String {
        format!("{}.{:02}", hundredths / PER_UNIT, hundredths % PER_UNIT)
    }
}

/// Block type names some family compiles (also listed in the JSON Schema).
/// `percussion` follows `drawbars`; `oscillator` follows an `fm` or `string`
/// source; `noise` follows a `drawbars`, `fm` or `string` source.
pub const SOURCE_TYPES: [&str; 12] = [
    modal::SOURCE_TYPES[0],
    sampled::SOURCE_TYPES[0],
    tonewheel::SOURCE_TYPES[0],
    tonewheel::SOURCE_TYPES[1],
    tine::SOURCE_TYPES[0],
    strings::SOURCE_TYPES[0],
    tine::SOURCE_TYPES[1],
    tine::SOURCE_TYPES[2],
    resonator::SOURCE_TYPES[0],
    percussion::SOURCE_TYPES[0],
    modal::SOURCE_TYPES[1],
    modal::SOURCE_TYPES[2],
];
/// Chain blocks: the modal chain, then the sampled-only low shelf (the
/// sampled family also takes `lowpass`), then the tine and string blocks.
pub const CHAIN_TYPES: [&str; 11] = [
    modal::CHAIN_TYPES[0],
    modal::CHAIN_TYPES[1],
    modal::CHAIN_TYPES[2],
    sampled::CHAIN_TYPES[1],
    "highpass",
    "high_shelf",
    "shaper",
    "gain",
    "delay",
    "amp",
    modal::CHAIN_TYPES[3],
];
/// Bus block names (as the schema lists them): the shared bus, then the
/// tonewheel family's scanner chorus and rotary cabinet.
pub const BUS_TYPES: [&str; 6] = [
    "gain",
    "lowpass",
    "compressor",
    "trim",
    tonewheel::BUS_TYPES[0],
    tonewheel::BUS_TYPES[1],
];
/// The required order of bus blocks (signal order): the scanner chorus and
/// rotary cabinet (one composite per destination) come first.
const BUS_ORDER: [&str; 6] = [
    tonewheel::BUS_TYPES[0],
    tonewheel::BUS_TYPES[1],
    "gain",
    "lowpass",
    "compressor",
    "trim",
];
/// `voice.velocity.response`: `ignored` refuses any expression reading `v`.
pub const VELOCITY_RESPONSES: [&str; 2] = ["on", "ignored"];
pub const COMPRESSOR_PRESETS: [&str; 2] = ["suite", "rhodes"];
pub const STANDARD_CONTROLS: [&str; 4] = ["attack", "release", "brightness", "reverb"];
/// Output envelope curves: `linear` (modal, sampled and string voices) and
/// `exponential` (tine voices).
pub const ENVELOPE_CURVES: [&str; 2] = ["linear", tine::ENVELOPE_CURVE];
/// End rules some family compiles; each family accepts its own subset.
pub const END_RULES: [&str; 5] = [
    modal::END_RULES[0],
    modal::END_RULES[1],
    sampled::END_RULES[0],
    resonator::END_RULES[0],
    percussion::END_RULES[0],
];

/// One of the global standard controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardControl {
    Attack,
    Release,
    Brightness,
    Reverb,
}
/// Starting values a definition may supply for the standard controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundDefaults {
    pub attack_ms: f64,
    pub release_ms: f64,
    pub brightness: f64,
    pub reverb: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub author: Option<String>,
    pub gm_program: u8,
    pub tags: Vec<String>,
    pub license: String,
    pub description: String,
    /// Who made it (`origin`; absent: [`Origin::Import`]).
    pub origin: Origin,
}

/// Who made a library instrument: the app's maker from a recording, the
/// instrument builder (note-mcp), or anything else. A definition without
/// `origin` is an import; nothing is rewritten to add it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    Recording,
    Builder,
    #[default]
    Import,
}
impl Origin {
    pub const ALL: [Origin; 3] = [Origin::Recording, Origin::Builder, Origin::Import];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Builder => "builder",
            Self::Import => "import",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MacroSpec {
    pub name: String,
    pub label: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// The words at the low and high ends, for a pad axis (`pad_x`:
    /// left, right; `pad_y`: bottom, top), e.g. `["felt", "open grand"]`.
    pub poles: Option<[String; 2]>,
    /// How a knob shows its value: the macro's range mapped onto
    /// `from..to` in `unit`.
    pub readout: Option<Readout>,
}
impl MacroSpec {
    /// Whether this is one of the player controls ([`expr::CONTROL_NAMES`]).
    pub fn is_player_control(&self) -> bool {
        expr::CONTROL_NAMES.contains(&self.name.as_str()) && self.min == 0.0 && self.max == 1.0
    }
    /// The spec as the definition writes it (name, label, range, default,
    /// poles, readout), for listings (MCP, the desktop protocol's source).
    pub fn describe(&self) -> serde_json::Value {
        let mut out = serde_json::json!({
            "name": self.name, "label": self.label, "min": self.min, "max": self.max,
            "default": self.default,
        });
        if let Some(poles) = &self.poles {
            out["poles"] = serde_json::json!(poles);
        }
        if let Some(r) = &self.readout {
            out["readout"] = serde_json::json!({
                "from": r.from, "to": r.to, "unit": r.unit,
                "curve": if r.exponential { "exponential" } else { "linear" },
            });
        }
        out
    }
}
/// A knob's shown value: `min..max` maps onto `from..to` (linearly, or
/// exponentially for frequencies and times), shown with `unit`.
#[derive(Clone, Debug, PartialEq)]
pub struct Readout {
    pub from: f64,
    pub to: f64,
    pub unit: String,
    pub exponential: bool,
}
impl Readout {
    /// The shown number for macro value `value` of `spec`.
    pub fn shown(&self, spec: &MacroSpec, value: f64) -> f64 {
        let t = ((value - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0);
        if self.exponential {
            self.from * (self.to / self.from).powf(t)
        } else {
            self.from + (self.to - self.from) * t
        }
    }
}
/// A readout curve's names.
pub const READOUT_CURVES: [&str; 2] = ["linear", "exponential"];
#[derive(Clone, Debug, PartialEq)]
pub struct ValueSpec {
    pub name: String,
    pub default: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Variation {
    pub name: String,
    pub label: String,
    /// (macro index, value)
    pub macros: Vec<(usize, f64)>,
    /// (value index, value)
    pub values: Vec<(usize, f64)>,
}

/// Live macro and hidden-value settings for one instrument. Plain data, so a
/// host can copy it to the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlValues {
    macros: [f64; MAX_MACROS],
    values: [f64; MAX_VALUES],
}

impl ControlValues {
    /// The macro values in declaration order (what a chain's
    /// [`crate::ChainControls::set_macros`] takes); unused slots are 0.
    pub fn macros(&self) -> [f64; MAX_MACROS] {
        self.macros
    }
}

/// What the host decides at a tonewheel note's start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyContext {
    /// No other key is held on the note's destination (the first-key
    /// condition of single-trigger percussion).
    pub first_key: bool,
    /// The prepared Organ destination (cabinet); `None` is the dry output.
    pub destination: Option<usize>,
    /// When the percussion envelope this key joins was struck (engine
    /// seconds; `InstrumentEngine::organ_held_trigger`): a `when: "shared"`
    /// percussion sounds at that envelope's level now. `None`: this key
    /// strikes it.
    pub trigger: Option<f64>,
}
impl Default for KeyContext {
    /// A lone key on the dry output.
    fn default() -> Self {
        Self {
            first_key: true,
            destination: None,
            trigger: None,
        }
    }
}

/// A rejected control change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlError {
    UnknownMacro(String),
    UnknownVariation(String),
    NonFinite,
}
impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownMacro(n) => write!(f, "unknown macro '{n}'"),
            Self::UnknownVariation(n) => write!(f, "unknown variation '{n}'"),
            Self::NonFinite => write!(f, "macro value must be finite"),
        }
    }
}
impl std::error::Error for ControlError {}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Range {
    Fixed(f64, f64),
    /// [10 Hz, sr / 2]
    Cutoff,
    /// [0 Hz, sr / 2]
    Nyquist,
}
impl Range {
    fn bounds(self, sr: f64) -> (f64, f64) {
        match self {
            Self::Fixed(lo, hi) => (lo, hi),
            Self::Cutoff => (10.0, sr * 0.5),
            Self::Nyquist => (0.0, sr * 0.5),
        }
    }
    fn describe(self) -> String {
        match self {
            Self::Fixed(lo, hi) => format!("{lo}..={hi}"),
            Self::Cutoff => "10 Hz..=sr/2".into(),
            Self::Nyquist => "0 Hz..=sr/2".into(),
        }
    }
}
pub(crate) const LEVEL: Range = Range::Fixed(0.0, 4.0);
pub(crate) const SECONDS: Range = Range::Fixed(0.0, 10.0);
pub(crate) const RELEASE: Range = Range::Fixed(0.001, 60.0);
pub(crate) const Q: Range = Range::Fixed(0.0001, 40.0);
pub(crate) const PAN: Range = Range::Fixed(-1.0, 1.0);
/// A sweeping lowpass's endpoints (and the `cutoff` its sweep reads): 10 Hz
/// to 24 kHz at every sample rate. The voice lowpass computes its
/// coefficients from the declared frequency, as the built-ins always have;
/// Waves and Ice sweep above the Nyquist frequency at rates below 32 kHz and
/// 14 kHz, so a sample-rate bound would change how they sound there.
pub(crate) const SWEEP_HZ: Range = Range::Fixed(10.0, 24000.0);

#[derive(Clone, Debug)]
struct Param {
    expr: Expr,
    path: String,
    range: Range,
}

/// A compiled voice, by renderer family.
#[derive(Clone, Debug)]
pub(crate) enum VoicePlan {
    Modal(modal::Plan),
    Sampled(sampled::Plan),
    Tonewheel(tonewheel::Plan),
    Tine(tine::Plan),
    Strings(strings::Plan),
    Resonator(resonator::Plan),
    Percussion(percussion::Plan),
}
/// Part of the voice definition so saving a sound under another id keeps
/// the model. A custom instrument's name alone never changes its physics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interaction {
    ReedMemory,
    CoupledBridge,
    FreeRunning,
}

/// The renderer family a compiled instrument plays through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `InstrumentProfile` / `ModalVoice`.
    Modal,
    /// `piano::SampledProfile` / the sampled voice.
    Sampled,
    /// `InstrumentProfile` with `organ::VoiceProfile` / the Organ voice and
    /// destination cabinets.
    Tonewheel,
    /// `rhodes::TineProfile` / the Rhodes voice.
    Tine,
    /// `InstrumentProfile` + `ice::StringProfile` / the Ice voice.
    Strings,
    /// `resonator_voice::ResonatorProfile` / the engine's resonator pool.
    Resonator,
    /// `percussion_voice::PercussionProfile` / the engine's percussion pool.
    Percussion,
}
/// The family that compiles a source type, if any.
fn family_of(source_type: &str) -> Option<Family> {
    if modal::SOURCE_TYPES.contains(&source_type) {
        return Some(Family::Modal);
    }
    if sampled::SOURCE_TYPES.contains(&source_type) {
        return Some(Family::Sampled);
    }
    // `noise` follows another source in every family that compiles it.
    if tonewheel::SOURCE_TYPES[..2].contains(&source_type) {
        return Some(Family::Tonewheel);
    }
    if source_type == tine::SOURCE_TYPES[0] {
        return Some(Family::Tine);
    }
    if source_type == strings::SOURCE_TYPES[0] {
        return Some(Family::Strings);
    }
    if resonator::SOURCE_TYPES.contains(&source_type) {
        return Some(Family::Resonator);
    }
    if percussion::SOURCE_TYPES.contains(&source_type) {
        return Some(Family::Percussion);
    }
    None
}

/// A validated, compiled instrument definition.
#[derive(Clone, Debug)]
pub struct CompiledInstrument {
    meta: Metadata,
    params: Vec<Param>,
    /// The voice's velocity clamp, applied before expressions read `v`.
    velocity: (f64, f64),
    voice: VoicePlan,
    interaction: Option<Interaction>,
    attack: usize,
    release: usize,
    release_inverse: usize,
    bus: BusProfile,
    chain: Option<crate::chain::CompiledChain>,
    /// The definition's `body` section as written, for a chain that plays
    /// the instrument's voices somewhere else (a track's sound slot:
    /// [`crate::chain::compile_track_sound_for`]).
    body: Option<serde_json::Value>,
    shown: Vec<StandardControl>,
    min_attack_ms: f64,
    sound_defaults: Option<SoundDefaults>,
    macros: Vec<MacroSpec>,
    values: Vec<ValueSpec>,
    variations: Vec<Variation>,
    cost: u32,
}

/// Why an evaluation failed; param indices resolve to JSON paths.
#[derive(Clone, Debug)]
pub(crate) enum Failure {
    Dsp(DspError),
    Fault(usize, Fault),
    Range(usize, f64),
    /// A family rule about an evaluated value (message without the probe).
    Rule(usize, &'static str),
}
impl Failure {
    /// At note start every failure refuses the note; engine errors keep
    /// their kind.
    pub(crate) fn into_dsp(self) -> DspError {
        match self {
            Self::Dsp(e) => e,
            _ => DspError::InvalidParameter,
        }
    }
}

const ROOT: [&str; 20] = [
    "format",
    "id",
    "version",
    "name",
    "author",
    "gm_program",
    "tags",
    "license",
    "description",
    "origin",
    "instrument",
    "voice",
    "bus",
    "controls",
    "macros",
    "values",
    "variations",
    "attitude",
    "environment",
    "body",
];

pub(crate) struct Compiler {
    params: Vec<Param>,
    named: Vec<(String, usize)>,
}
pub(crate) fn ident(node: Node, what: &str, max: usize) -> Result<String> {
    let s = node.str()?;
    let ok = !s.is_empty()
        && s.len() <= max
        && s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !ok {
        return Err(node.error(
            ErrorKind::Type,
            format!(
                "{what} '{s}' must be 1-{max} characters of a-z, 0-9 and _, starting with a letter"
            ),
        ));
    }
    Ok(s.to_string())
}
pub(crate) fn text(node: Node, max: usize) -> Result<String> {
    let s = node.str()?;
    if s.chars().count() > max {
        return Err(node.error(
            ErrorKind::Range,
            format!("text is longer than {max} characters"),
        ));
    }
    Ok(s.to_string())
}
/// A macro's `readout`: `{ from, to, unit?, curve? }`.
fn readout(node: Node) -> Result<Readout> {
    let obj = node.object(&["from", "to", "unit", "curve"])?;
    let from = obj.req("from")?.node().number()?;
    let to = obj.req("to")?.node().number()?;
    let unit = match obj.get("unit") {
        Some(n) => text(n.node(), 8)?,
        None => String::new(),
    };
    let exponential = match obj.get("curve") {
        Some(n) => match n.node().str()? {
            "linear" => false,
            "exponential" => true,
            other => {
                return Err(n.node().error(
                    ErrorKind::Type,
                    format!("unknown curve '{other}' (linear, exponential)"),
                ))
            }
        },
        None => false,
    };
    if from == to {
        return Err(obj.error(ErrorKind::Range, "a readout's from and to must differ"));
    }
    if exponential && !(from > 0.0 && to > 0.0) {
        return Err(obj.error(
            ErrorKind::Range,
            "an exponential readout needs from and to above 0",
        ));
    }
    Ok(Readout {
        from,
        to,
        unit,
        exponential,
    })
}
pub(crate) fn number_in(node: Node, lo: f64, hi: f64) -> Result<f64> {
    let value = node.number()?;
    if !(lo..=hi).contains(&value) {
        return Err(node.error(ErrorKind::Range, format!("{value} is outside {lo}..={hi}")));
    }
    Ok(value)
}
pub(crate) fn parse_error(node: Node, error: ParseError) -> DefinitionError {
    let kind = match error {
        ParseError::UnknownIdentifier { .. } | ParseError::UnknownFunction(_) => {
            ErrorKind::UnknownIdentifier
        }
        ParseError::Arity { .. } => ErrorKind::Arity,
        ParseError::NonFiniteConstant => ErrorKind::NonFinite,
        ParseError::TooLong | ParseError::TooComplex | ParseError::Syntax(_) => ErrorKind::Syntax,
    };
    node.error(kind, error.to_string())
}

impl Compiler {
    /// A numeric parameter: a JSON number or an expression string.
    pub(crate) fn param(&mut self, node: Node, inputs: u32, range: Range) -> Result<usize> {
        let expr = match node.value {
            serde_json::Value::String(source) => Expr::parse(
                source,
                &Scope {
                    inputs,
                    named: &self.named,
                },
            )
            .map_err(|e| parse_error(node, e))?,
            serde_json::Value::Number(_) => Expr::constant(node.number()?),
            _ => {
                return Err(node.error(ErrorKind::Type, "expected a number or an expression string"))
            }
        };
        if let (Some(value), Range::Fixed(lo, hi)) = (expr.as_constant(), range) {
            if !(lo..=hi).contains(&value) {
                return Err(node.error(
                    ErrorKind::Range,
                    format!("{value} is outside {}", range.describe()),
                ));
            }
        }
        self.params.push(Param {
            expr,
            path: node.path().to_string(),
            range,
        });
        Ok(self.params.len() - 1)
    }
    pub(crate) fn opt_param(
        &mut self,
        obj: &Obj,
        key: &str,
        inputs: u32,
        range: Range,
        default: f64,
    ) -> Result<usize> {
        match obj.get(key) {
            Some(node) => self.param(node.node(), inputs, range),
            None => {
                self.params.push(Param {
                    expr: Expr::constant(default),
                    path: format!("{}.{key}", obj.path),
                    range,
                });
                Ok(self.params.len() - 1)
            }
        }
    }
}

fn metadata(root: &Obj) -> Result<Metadata> {
    let id = {
        let node = root.req("id")?;
        let s = node.node().str()?;
        let ok = !s.is_empty()
            && s.len() <= 64
            && s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if !ok {
            return Err(node.node().error(
                ErrorKind::Type,
                "id must be 1-64 characters of a-z, 0-9, _ and -, starting with a letter",
            ));
        }
        s.to_string()
    };
    let version = match root.get("version") {
        Some(n) => n.node().integer(1, u32::MAX as u64)? as u32,
        None => 1,
    };
    let name = text(root.req("name")?.node(), 64)?;
    if name.trim().is_empty() {
        return Err(root
            .req("name")?
            .node()
            .error(ErrorKind::Range, "name must not be empty"));
    }
    let author = root
        .get("author")
        .map(|n| text(n.node(), 128))
        .transpose()?;
    let gm_program = root.req("gm_program")?.node().integer(0, 127)? as u8;
    let mut tags = Vec::new();
    if let Some(node) = root.get("tags") {
        let items = node.node().array()?;
        if items.len() > 16 {
            return Err(node.node().error(ErrorKind::Range, "at most 16 tags"));
        }
        for item in &items {
            tags.push(text(item.node(), 32)?);
        }
    }
    let license = text(root.req("license")?.node(), 128)?;
    let description = match root.get("description") {
        Some(n) => text(n.node(), 500)?,
        None => String::new(),
    };
    let origin = match root.get("origin") {
        None => Origin::Import,
        Some(n) => {
            let s = n.node().str()?;
            match Origin::ALL.into_iter().find(|o| o.as_str() == s) {
                Some(o) => o,
                None => {
                    return Err(n.node().error(
                        ErrorKind::Range,
                        "origin must be recording, builder or import",
                    ))
                }
            }
        }
    };
    Ok(Metadata {
        id,
        version,
        name,
        author,
        gm_program,
        tags,
        license,
        description,
        origin,
    })
}

/// Parse, validate and compile a definition document.
pub fn compile(json: &str) -> Result<CompiledInstrument> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| DefinitionError::new(ErrorKind::Json, "$", format!("not valid JSON: {e}")))?;
    compile_value(&value)
}

/// Compile an already-parsed JSON value (for definitions embedded in songs).
pub fn compile_value(value: &serde_json::Value) -> Result<CompiledInstrument> {
    compile_with_budget(value, cost::MAX_VOICE)
}

/// [`compile_value`] against another per-voice budget: a host with less
/// headroom can ask for less, and `examples/cost_measure.rs` asks for
/// `u32::MAX` to time voices the standard budget refuses.
pub fn compile_with_budget(value: &serde_json::Value, budget: u32) -> Result<CompiledInstrument> {
    let root_node = Node::root(value);
    // Check the version before anything else, so a newer document gets a
    // version error rather than a field error.
    let format = value
        .as_object()
        .ok_or_else(|| root_node.error(ErrorKind::Type, "expected an object"))?
        .get("format");
    match format.and_then(|f| f.as_str()) {
        Some(FORMAT) => {}
        Some(other) => {
            return Err(DefinitionError::new(
                ErrorKind::Format,
                "$.format",
                format!("unsupported format '{other}' (this engine reads '{FORMAT}')"),
            ))
        }
        None => {
            return Err(DefinitionError::new(
                ErrorKind::Format,
                "$.format",
                format!("missing format; expected '{FORMAT}'"),
            ))
        }
    }
    let root = root_node.object(&ROOT)?;
    let meta = metadata(&root)?;
    let mut compiler = Compiler {
        params: Vec::new(),
        named: Vec::new(),
    };

    // Macros and hidden values first: expressions may name them.
    let mut macros = Vec::new();
    if let Some(node) = root.get("macros") {
        let items = node.node().array()?;
        if items.len() > MAX_MACROS {
            return Err(node.node().error(
                ErrorKind::TooManyControls,
                format!("{} macros; at most {MAX_MACROS}", items.len()),
            ));
        }
        for item in &items {
            let obj = item
                .node()
                .object(&["name", "label", "min", "max", "default", "poles", "readout"])?;
            let name_node = obj.req("name")?;
            let name = ident(name_node.node(), "macro name", 24)?;
            if expr::reserved(&name) {
                return Err(name_node
                    .node()
                    .error(ErrorKind::Duplicate, format!("'{name}' is a built-in name")));
            }
            if compiler.named.iter().any(|(n, _)| *n == name) {
                return Err(name_node.node().error(
                    ErrorKind::Duplicate,
                    format!("macro '{name}' is declared twice"),
                ));
            }
            let label = match obj.get("label") {
                Some(n) => text(n.node(), 32)?,
                None => name.clone(),
            };
            let min = match obj.get("min") {
                Some(n) => n.node().number()?,
                None => 0.0,
            };
            let max = match obj.get("max") {
                Some(n) => n.node().number()?,
                None => 1.0,
            };
            if min >= max {
                return Err(obj.error(ErrorKind::Range, "macro min must be below max"));
            }
            // A definition written before `glide` was a control may use the
            // name over another range: it stays a macro of its own.
            if expr::CONTROL_NAMES.contains(&name.as_str())
                && name != "glide"
                && (min != 0.0 || max != 1.0)
            {
                return Err(obj.error(
                    ErrorKind::Range,
                    format!("'{name}' is a player control: its range is 0..1"),
                ));
            }
            let default = match obj.get("default") {
                Some(n) => number_in(n.node(), min, max)?,
                None => min,
            };
            let poles = match obj.get("poles") {
                Some(n) => {
                    let items = n.node().array()?;
                    if items.len() != 2 {
                        return Err(n.node().error(
                            ErrorKind::Type,
                            "poles are two words: the low end, then the high end",
                        ));
                    }
                    let word = |i: usize| -> Result<String> {
                        let w = text(items[i].node(), 24)?;
                        if w.trim().is_empty() {
                            return Err(items[i]
                                .node()
                                .error(ErrorKind::Type, "an empty pole word"));
                        }
                        Ok(w)
                    };
                    Some([word(0)?, word(1)?])
                }
                None => None,
            };
            let readout = match obj.get("readout") {
                Some(n) => Some(readout(n.node())?),
                None => None,
            };
            compiler
                .named
                .push((name.clone(), slot::MACROS + macros.len()));
            macros.push(MacroSpec {
                name,
                label,
                min,
                max,
                default,
                poles,
                readout,
            });
        }
    }
    let mut values = Vec::new();
    if let Some(node) = root.get("values") {
        let obj = node.node().map()?;
        if obj.map.len() > MAX_VALUES {
            return Err(node.node().error(
                ErrorKind::TooManyControls,
                format!("{} values; at most {MAX_VALUES}", obj.map.len()),
            ));
        }
        for (name, item) in obj.entries() {
            let checked = ident(
                Node::root(&serde_json::Value::String(name.clone())),
                "value name",
                24,
            )
            .map_err(|e| item.node().error(e.kind, e.message))?;
            if expr::reserved(&checked) || compiler.named.iter().any(|(n, _)| *n == checked) {
                return Err(item.node().error(
                    ErrorKind::Duplicate,
                    format!("'{checked}' is already a built-in or macro name"),
                ));
            }
            let default = item.node().number()?;
            compiler
                .named
                .push((checked.clone(), slot::VALUES + values.len()));
            values.push(ValueSpec {
                name: checked,
                default,
            });
        }
    }
    let mut variations = Vec::new();
    if let Some(node) = root.get("variations") {
        let items = node.node().array()?;
        if items.len() > MAX_VARIATIONS {
            return Err(node.node().error(
                ErrorKind::TooManyControls,
                format!("{} variations; at most {MAX_VARIATIONS}", items.len()),
            ));
        }
        for item in &items {
            let obj = item.node().object(&["name", "label", "macros", "values"])?;
            let name_node = obj.req("name")?;
            let name = ident(name_node.node(), "variation name", 24)?;
            if variations.iter().any(|v: &Variation| v.name == name) {
                return Err(name_node.node().error(
                    ErrorKind::Duplicate,
                    format!("variation '{name}' is declared twice"),
                ));
            }
            let label = match obj.get("label") {
                Some(n) => text(n.node(), 32)?,
                None => name.clone(),
            };
            let mut set_macros = Vec::new();
            if let Some(m) = obj.get("macros") {
                for (key, value) in m.node().map()?.entries() {
                    let index = macros.iter().position(|s| s.name == *key).ok_or_else(|| {
                        value.node().error(
                            ErrorKind::UnknownIdentifier,
                            format!("no macro named '{key}'"),
                        )
                    })?;
                    let spec = &macros[index];
                    set_macros.push((index, number_in(value.node(), spec.min, spec.max)?));
                }
            }
            let mut set_values = Vec::new();
            if let Some(m) = obj.get("values") {
                for (key, value) in m.node().map()?.entries() {
                    let index = values.iter().position(|s| s.name == *key).ok_or_else(|| {
                        value.node().error(
                            ErrorKind::UnknownIdentifier,
                            format!("no value named '{key}'"),
                        )
                    })?;
                    set_values.push((index, value.node().number()?));
                }
            }
            variations.push(Variation {
                name,
                label,
                macros: set_macros,
                values: set_values,
            });
        }
    }

    // Standard controls: heard attack/release mappings and the inverse.
    let controls = root.req("controls")?;
    let controls = controls
        .node()
        .object(&["shown", "attack", "release", "defaults"])?;
    let mut shown = Vec::new();
    if let Some(node) = controls.get("shown") {
        for item in node.node().array()? {
            let control = match item.node().choice(&STANDARD_CONTROLS)? {
                "attack" => StandardControl::Attack,
                "release" => StandardControl::Release,
                "brightness" => StandardControl::Brightness,
                _ => StandardControl::Reverb,
            };
            if shown.contains(&control) {
                return Err(item
                    .node()
                    .error(ErrorKind::Duplicate, "control listed twice"));
            }
            shown.push(control);
        }
    }
    let attack_obj = controls.req("attack")?;
    let attack_obj = attack_obj.node().object(&["seconds", "min_ms"])?;
    let attack = compiler.param(
        attack_obj.req("seconds")?.node(),
        1 << slot::ATTACK,
        SECONDS,
    )?;
    let min_attack_ms = match attack_obj.get("min_ms") {
        Some(n) => number_in(n.node(), 0.0, 10000.0)?,
        None => 0.0,
    };
    let release_obj = controls.req("release")?;
    let release_obj = release_obj.node().object(&["seconds", "inverse"])?;
    let release = compiler.param(
        release_obj.req("seconds")?.node(),
        1 << slot::RELEASE,
        RELEASE,
    )?;
    let release_inverse = compiler.param(
        release_obj.req("inverse")?.node(),
        1 << slot::HEARD,
        Range::Fixed(-1e6, 1e6),
    )?;
    let sound_defaults = match controls.get("defaults") {
        Some(node) => {
            let obj = node
                .node()
                .object(&["attack_ms", "release_ms", "brightness", "reverb"])?;
            Some(SoundDefaults {
                attack_ms: number_in(obj.req("attack_ms")?.node(), 0.0, 10000.0)?,
                release_ms: number_in(obj.req("release_ms")?.node(), 0.0, 60000.0)?,
                brightness: number_in(obj.req("brightness")?.node(), 0.0, 24000.0)?,
                reverb: number_in(obj.req("reverb")?.node(), 0.0, 1.0)?,
            })
        }
        None => None,
    };

    // The instrument scope: modulators voice parameters may follow by name.
    let scope = blocks::scope(&root, &compiler.named)?;
    let voice_node = root.req("voice")?;
    let (velocity, ignored, mut voice, interaction) = voice_plan(&mut compiler, voice_node.node(), &scope)?;
    if ignored {
        if let Some(p) = compiler.params.iter().find(|p| p.expr.reads(slot::V)) {
            return Err(DefinitionError::new(
                ErrorKind::UnknownIdentifier,
                p.path.clone(),
                "this voice ignores velocity (voice.velocity.response), so 'v' is not available",
            ));
        }
    }
    let (bus, cabinet) = bus_profile(root.req("bus")?.node())?;
    // The attitude and environment: the bus chain after the head.
    let mut builder = crate::chain::Builder::new(&compiler.named, &macros);
    // The instrument's own processing comes first and is not a field.
    let body = root.get("body");
    if let Some(body) = &body {
        builder.body(body.node())?;
    }
    let body = body.map(|b| b.node().value.clone());
    for field in crate::chain::FIELDS {
        if let Some(section) = root.get(field.name()) {
            builder.section(field, section.node())?;
        }
    }
    // Keep the modulation and tape noise identical to the voices the suite shipped with.
    // These are seed strings only. The old Builder IDs remain user-owned.
    let chain_seed = match meta.id.as_str() {
        "note-reed-71" => "reed-71-ii",
        "note-pocket-bass" => "pocket-bass-ii",
        "note-parlor-poly" => "parlor-poly-ii",
        id => id,
    };
    let chain = builder.finish(chain_seed, crate::chain::bus_cost::MAX_BUS, "$")?;
    match (&mut voice, cabinet) {
        (VoicePlan::Tonewheel(plan), cabinet) => plan.set_cabinet(cabinet.map(|(c, _)| c)),
        (_, Some((_, path))) => return Err(tonewheel::refuse_cabinet(path)),
        _ => {}
    }

    let (hundredths, units) = match &voice {
        VoicePlan::Modal(plan) => plan.cost(),
        VoicePlan::Sampled(plan) => plan.cost(),
        VoicePlan::Tonewheel(plan) => plan.cost(),
        VoicePlan::Tine(plan) => plan.cost(),
        VoicePlan::Strings(plan) => plan.cost(),
        VoicePlan::Resonator(plan) => plan.cost(),
        VoicePlan::Percussion(plan) => {
            plan.cost(&|i: usize| compiler.params.get(i).and_then(|p| p.expr.as_constant()))
        }
    };
    let cost = cost::units(hundredths);
    if cost > budget {
        return Err(DefinitionError::new(
            ErrorKind::OverBudget,
            voice_node.path.clone(),
            format!("voice cost {cost} exceeds the budget of {budget} ({units})"),
        ));
    }
    let compiled = CompiledInstrument {
        meta,
        params: compiler.params,
        velocity,
        voice,
        interaction,
        attack,
        release,
        release_inverse,
        bus,
        chain,
        body,
        shown,
        min_attack_ms,
        sound_defaults,
        macros,
        values,
        variations,
        cost,
    };
    compiled.check_release_inverse()?;
    compiled.probe()?;
    Ok(compiled)
}

/// The shared voice fields, then the family its sources select. Also
/// reports whether the voice ignores velocity.
fn voice_plan(
    c: &mut Compiler,
    node: Node,
    scope: &blocks::ScopePlan,
) -> Result<((f64, f64), bool, VoicePlan, Option<Interaction>)> {
    let obj = node.object(&[
        "velocity",
        "interaction",
        "sources",
        "chain",
        "envelope",
        "ends",
        "parameter_start",
    ])?;
    let mut ignored = false;
    let velocity = match obj.get("velocity") {
        Some(n) => {
            let v = n.node().object(&["min", "max", "response"])?;
            if let Some(r) = v.get("response") {
                ignored = r.node().choice(&VELOCITY_RESPONSES)? == "ignored";
            }
            let min = match v.get("min") {
                Some(n) => number_in(n.node(), 0.0, 1.0)?,
                None => 0.0,
            };
            let max = match v.get("max") {
                Some(n) => number_in(n.node(), 0.0, 1.0)?,
                None => 1.0,
            };
            if min > max {
                return Err(n
                    .node()
                    .error(ErrorKind::Range, "velocity min is above max"));
            }
            (min, max)
        }
        None => (0.0, 1.0),
    };
    let sources_node = obj.req("sources")?;
    let items = sources_node.node().array()?;
    if items.is_empty() {
        return Err(sources_node
            .node()
            .error(ErrorKind::Range, "at least one source is required"));
    }
    // The first source's type selects the family; the family then refuses
    // source types it does not compile, at their own path.
    let first = items[0].node().map()?;
    let kind = first.req("type")?;
    let name = kind
        .node()
        .choice(&SOURCE_TYPES)
        .map_err(|e| unsupported_choice(e, "no renderer family compiles this source type yet"))?;
    let family = family_of(name).ok_or_else(|| {
        let after = if name == "noise" {
            "a drawbars, fm or string source"
        } else {
            "an fm or string source"
        };
        kind.node().error(
            ErrorKind::Unsupported,
            format!(
                "a voice starts with a modal, samples, drawbars, fm, string, resonator_piano or drum_kit source; '{name}' follows {after}"
            ),
        )
    })?;
    if !scope.is_empty()
        && matches!(
            family,
            Family::Modal
                | Family::Sampled
                | Family::Tonewheel
                | Family::Resonator
                | Family::Percussion
        )
    {
        return Err(blocks::unused_scope(scope));
    }
    let plan = match family {
        Family::Modal => VoicePlan::Modal(modal::plan(c, &obj)?),
        Family::Sampled => VoicePlan::Sampled(sampled::plan(c, &obj)?),
        Family::Tonewheel => VoicePlan::Tonewheel(tonewheel::plan(c, &obj)?),
        Family::Tine => VoicePlan::Tine(tine::plan(c, &obj, scope)?),
        Family::Strings => VoicePlan::Strings(strings::plan(c, &obj, scope)?),
        Family::Resonator => VoicePlan::Resonator(resonator::plan(c, &obj)?),
        Family::Percussion => VoicePlan::Percussion(percussion::plan(c, &obj)?),
    };
    let interaction = if let Some(field) = obj.get("interaction") {
        let kind = field.node().choice(&["reed_memory", "coupled_bridge", "free_running"])?;
        Some(match (kind, &plan) {
            ("reed_memory", VoicePlan::Tine(_)) => Interaction::ReedMemory,
            ("coupled_bridge", VoicePlan::Modal(p)) if p.can_couple_bridge() => {
                Interaction::CoupledBridge
            }
            ("free_running", VoicePlan::Modal(p)) if p.can_free_run() => Interaction::FreeRunning,
            _ => return Err(field.node().error(
                ErrorKind::Unsupported,
                format!("'{kind}' is incompatible with these voice sources"),
            )),
        })
    } else {
        None
    };
    Ok((velocity, ignored, plan, interaction))
}

/// `voice.parameter_start`: when the host supplies no parameter
/// initialization time, a voice's oscillator and tremolo parameters start at
/// its admission (`admission`; Web Audio parameters set when the nodes are
/// built, as Waves, Ice and the Organ do) or at the first quantum it renders
/// (`first_pull`, the default). `supported` is false for families whose
/// renderer has no such parameters; they accept only the default.
pub(crate) fn parameter_start(voice: &Obj, supported: bool) -> Result<bool> {
    let Some(n) = voice.get("parameter_start") else {
        return Ok(false);
    };
    let admission = n.node().choice(&PARAMETER_STARTS)? == "admission";
    if admission && !supported {
        return Err(n.node().error(
            ErrorKind::Unsupported,
            "this voice family starts its parameters at its first rendered quantum only",
        ));
    }
    Ok(admission)
}
/// `voice.parameter_start` choices.
pub const PARAMETER_STARTS: [&str; 2] = ["first_pull", "admission"];

/// An enumerated choice the format may grow into, refused as `Unsupported`.
pub(crate) fn unsupported_choice(e: DefinitionError, why: &str) -> DefinitionError {
    DefinitionError::new(
        ErrorKind::Unsupported,
        e.path,
        format!("{} ({why})", e.message),
    )
}

/// A linear output envelope: `envelope.curve` (only `linear`) and its
/// `level`; attack and release come from the standard controls.
pub(crate) fn linear_envelope(c: &mut Compiler, voice: &Obj) -> Result<usize> {
    let env_node = voice.req("envelope")?;
    let env = env_node.node().object(&["curve", "level"])?;
    if let Some(n) = env.get("curve") {
        if n.node().choice(&ENVELOPE_CURVES)? != "linear" {
            return Err(n.node().error(
                ErrorKind::Unsupported,
                "this voice family's output envelope is linear (exponential envelopes are compiled for fm voices)",
            ));
        }
    }
    c.param(env.req("level")?.node(), Scope::NOTE, LEVEL)
}

impl Compiler {
    /// A parameter a block leaves out: a fixed constant.
    pub(crate) fn constant(&mut self, path: &str, value: f64, range: Range) -> usize {
        self.params.push(Param {
            expr: Expr::constant(value),
            path: path.to_string(),
            range,
        });
        self.params.len() - 1
    }
    /// A parameter a block leaves out: a built-in note expression.
    pub(crate) fn default_expr(&mut self, path: &str, source: &str, range: Range) -> usize {
        let expr = Expr::parse(
            source,
            &Scope {
                inputs: Scope::NOTE,
                named: &self.named,
            },
        )
        .expect("built-in default expression");
        self.params.push(Param {
            expr,
            path: path.to_string(),
            range,
        });
        self.params.len() - 1
    }
    /// An optional parameter whose default is an expression source.
    pub(crate) fn opt_param_expr(
        &mut self,
        obj: &Obj,
        key: &str,
        inputs: u32,
        default: &str,
    ) -> Result<usize> {
        match obj.get(key) {
            Some(node) => self.param(node.node(), inputs, SWEEP_HZ),
            None => {
                let expr = Expr::parse(
                    default,
                    &Scope {
                        inputs,
                        named: &self.named,
                    },
                )
                .expect("built-in default expression");
                self.params.push(Param {
                    expr,
                    path: format!("{}.{key}", obj.path),
                    range: SWEEP_HZ,
                });
                Ok(self.params.len() - 1)
            }
        }
    }
}

/// The instrument bus, plus the tonewheel cabinet (and the path of its first
/// block) when the bus has one.
fn bus_profile(node: Node) -> Result<(BusProfile, Option<(CabinetProfile, String)>)> {
    let blocks = node.array()?;
    let mut input_gain = None;
    let mut lowpass = None;
    let mut compressor = None;
    let mut output_gain = None;
    let mut scanner = None;
    let mut rotary = None;
    // Fixed order: scanner_chorus, rotary_cabinet, gain, lowpass,
    // compressor, trim (the engine's signal order).
    let mut stage = 0;
    for block in &blocks {
        let kind_obj = block.node().map()?;
        let kind = kind_obj.req("type")?;
        let kind = kind.node().choice(&BUS_TYPES).map_err(|e| {
            DefinitionError::new(
                ErrorKind::Unsupported,
                e.path,
                format!("{} (no other bus blocks are compiled yet)", e.message),
            )
        })?;
        let order = BUS_ORDER.iter().position(|t| *t == kind).unwrap() + 1;
        if order <= stage {
            return Err(block.node().error(
                ErrorKind::Unsupported,
                "bus blocks appear at most once, in the order scanner_chorus, rotary_cabinet, \
                 gain, lowpass, compressor, trim",
            ));
        }
        stage = order;
        match kind {
            "scanner_chorus" => scanner = Some(block),
            "rotary_cabinet" => rotary = Some(block),
            "gain" => {
                let o = block.node().object(&["type", "value"])?;
                input_gain = Some(number_in(o.req("value")?.node(), 0.0, 4.0)?);
            }
            "lowpass" => {
                let o = block.node().object(&["type", "cutoff"])?;
                lowpass = Some(number_in(o.req("cutoff")?.node(), 20.0, 20000.0)?);
            }
            "compressor" => {
                let o = block.node().object(&["type", "preset"])?;
                compressor = Some(match o.req("preset")?.node().choice(&COMPRESSOR_PRESETS)? {
                    "suite" => Parameters::SUITE,
                    _ => Parameters::RHODES,
                });
            }
            _ => {
                let o = block.node().object(&["type", "balance_db", "gain"])?;
                let balance = number_in(o.req("balance_db")?.node(), -24.0, 24.0)?;
                let trim = libm::pow(10.0, (balance - HEADROOM_DB) / 20.0);
                output_gain = Some(match o.get("gain") {
                    Some(g) => number_in(g.node(), 0.0, 4.0)? * trim,
                    None => trim,
                });
            }
        }
    }
    let cabinet =
        match (scanner, rotary) {
            (Some(s), Some(r)) => Some((tonewheel::cabinet(s.node(), r.node())?, s.path.clone())),
            (None, None) => None,
            (Some(one), None) | (None, Some(one)) => return Err(one.node().error(
                ErrorKind::Unsupported,
                "the scanner chorus and rotary cabinet are one composite block in this engine: \
                 write scanner_chorus, then rotary_cabinet",
            )),
        };
    Ok((
        BusProfile {
            input_gain: input_gain.unwrap_or(1.0),
            lowpass,
            compressor: compressor.ok_or_else(|| {
                node.error(ErrorKind::Missing, "the bus needs a compressor block")
            })?,
            output_gain: output_gain
                .ok_or_else(|| node.error(ErrorKind::Missing, "the bus needs a trim block"))?,
        },
        cabinet,
    ))
}

/// The note checks the hand-written path makes before it builds a voice
/// (`GlassProfile::new`, then `InstrumentProfile::new`); the note's hz.
pub(crate) fn check_note(sr: f64, p: &VoiceParams) -> std::result::Result<f64, Failure> {
    if !sr.is_finite() || sr <= 0.0 {
        return Err(Failure::Dsp(DspError::InvalidSampleRate));
    }
    if ![p.midi, p.velocity, p.release]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(Failure::Dsp(DspError::InvalidParameter));
    }
    let hz = frequency(p.midi);
    if !hz.is_finite()
        || ![p.start_time, p.brightness, p.volume, p.attack]
            .into_iter()
            .all(f64::is_finite)
        || !(p.volume as f32).is_finite()
    {
        return Err(Failure::Dsp(DspError::InvalidParameter));
    }
    Ok(hz)
}

/// The hand-written frequency rule: 440 * 2^((key - 69) / 12).
#[inline]
pub(crate) fn frequency(midi: f64) -> f64 {
    440.0 * 2.0_f64.powf((midi - 69.0) / 12.0)
}
/// The per-note uniforms `rand`, `rand2` and `rand3`, each in [0, 1):
/// SplitMix64 (Steele, Lea and Flood, 2014) seeded from the note's onset
/// frame at `sr` (`floor(start_time * sr)`) and its key's bits. The same
/// note at the same moment always draws the same three; a repeated strike
/// (another onset) or another key draws others. No state: a render
/// repeats bit for bit at every buffer size.
pub fn note_uniforms(midi: f64, start_time: f64, sr: f64) -> [f64; 3] {
    let frame = (start_time * sr).floor();
    let frame = if frame.is_finite() {
        frame as i64 as u64
    } else {
        0
    };
    let mut state = frame ^ midi.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    };
    [next(), next(), next()]
}
thread_local! {
    /// Set only while the validator probes a voice: every `rand` input
    /// takes this value (0 and just under 1, so ranges are checked at
    /// both ends).
    static PROBE_RAND: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Deterministic per-key value in [0, 1) (Ice's string-age hash).
#[inline]
pub fn key_hash(midi: f64) -> f64 {
    let hash = (midi * 12.9898 + 7.0 * 78.233).sin() * 43758.5453;
    hash - hash.floor()
}

/// Parlor Poly has slightly different RC time constants on each key. The
/// slow thermal term is sampled as the key opens; moving a live control
/// reuses this gate time so the voice keeps its original component offsets.
fn parlor_card(parts: &mut note_dsp::instrument::ProfileParts, p: &VoiceParams) {
    if let Some(filter) = parts.synth.as_mut() {
        let card = key_hash(p.midi + 37.0);
        let thermal = (std::f64::consts::TAU * (0.19 * p.start_time + card)).sin();
        let tolerance = (0.052 * (2.0 * card - 1.0) + 0.029 * thermal) as f32;
        filter.cutoff *= 1.0 - tolerance;
        filter.filter_env.attack *= 1.0 + tolerance;
        filter.filter_env.decay *= 1.0 + 1.4 * tolerance;
        filter.amp_env.attack *= 1.0 + 0.55 * tolerance;
    }
}

impl CompiledInstrument {
    pub fn metadata(&self) -> &Metadata {
        &self.meta
    }
    pub fn id(&self) -> &str {
        &self.meta.id
    }
    /// Estimated per-voice cost in [`cost`] units.
    pub fn cost(&self) -> u32 {
        self.cost
    }
    pub fn bus_profile(&self) -> BusProfile {
        self.bus
    }
    /// The bus chain after the head: the attitude and environment
    /// sections, if the definition has either.
    pub fn chain(&self) -> Option<&crate::chain::CompiledChain> {
        self.chain.as_ref()
    }
    /// The definition's `body` section (its own processing ahead of the
    /// attitude), as written.
    pub fn body(&self) -> Option<&serde_json::Value> {
        self.body.as_ref()
    }
    /// The macros' names and expression slots, as the definition's chain
    /// reads them.
    pub(crate) fn macro_slots(&self) -> Vec<(String, usize)> {
        self.macros
            .iter()
            .enumerate()
            .map(|(i, m)| (m.name.clone(), slot::MACROS + i))
            .collect()
    }
    pub fn shown_controls(&self) -> &[StandardControl] {
        &self.shown
    }
    pub fn min_attack_ms(&self) -> f64 {
        self.min_attack_ms
    }
    pub fn sound_defaults(&self) -> Option<SoundDefaults> {
        self.sound_defaults
    }
    pub fn macros(&self) -> &[MacroSpec] {
        &self.macros
    }
    pub fn values(&self) -> &[ValueSpec] {
        &self.values
    }
    pub fn variations(&self) -> &[Variation] {
        &self.variations
    }
    /// The renderer family this instrument plays through.
    pub fn family(&self) -> Family {
        match self.voice {
            VoicePlan::Modal(_) => Family::Modal,
            VoicePlan::Sampled(_) => Family::Sampled,
            VoicePlan::Tonewheel(_) => Family::Tonewheel,
            VoicePlan::Tine(_) => Family::Tine,
            VoicePlan::Strings(_) => Family::Strings,
            VoicePlan::Resonator(_) => Family::Resonator,
            VoicePlan::Percussion(_) => Family::Percussion,
        }
    }
    /// True when any mode reads a band-limited table (the engine must have
    /// called `prepare_waveforms`).
    pub fn needs_waveforms(&self) -> bool {
        match &self.voice {
            VoicePlan::Modal(plan) => plan.needs_waveforms(),
            VoicePlan::Tonewheel(plan) => plan.needs_waveforms(),
            VoicePlan::Strings(_) => true,
            VoicePlan::Sampled(_)
            | VoicePlan::Tine(_)
            | VoicePlan::Resonator(_)
            | VoicePlan::Percussion(_) => false,
        }
    }
    /// The noise burst this instrument's engine bank is prepared with: the
    /// tine or string bank's (`prepare`), or the Organ bank's key click
    /// (`prepare_organ`); `None` for other families and click-less
    /// tonewheel voices.
    pub fn noise_burst(&self) -> Option<NoiseBurst> {
        match &self.voice {
            VoicePlan::Tine(plan) => Some(plan.noise_burst()),
            VoicePlan::Strings(plan) => Some(plan.noise_burst()),
            VoicePlan::Tonewheel(plan) => plan.noise_burst(),
            _ => None,
        }
    }
    /// How many host uniforms in [0, 1) `prepare` needs at `rate` (a burst
    /// with `random: "host"`); 0 otherwise.
    pub fn noise_frames(&self, rate: f64) -> usize {
        match self.noise_burst() {
            Some(burst) if burst.seed.is_none() => burst.frames(rate),
            _ => 0,
        }
    }
    /// Prepare what this instrument's family needs on an engine before
    /// rendering starts: the band-limited tables, the resonator pool, and
    /// the tine or string bank with the definition's noise burst (`uniforms` are the host noise
    /// for a `host` burst, see [`Self::noise_frames`]; ignored otherwise).
    /// Sampled recordings stay with the asset services.
    pub fn prepare<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        uniforms: &[f64],
    ) -> std::result::Result<(), DspError> {
        match &self.voice {
            VoicePlan::Tine(plan) => engine.prepare_tine(uniforms, plan.noise_burst()),
            VoicePlan::Strings(plan) => engine.prepare_strings(plan.noise_burst()),
            VoicePlan::Resonator(_) => engine.prepare_resonator_voices(),
            VoicePlan::Percussion(_) => engine.prepare_percussion_voices(),
            VoicePlan::Modal(plan) if plan.has_string() => {
                if self.needs_waveforms() {
                    engine.prepare_waveforms()?;
                }
                engine.prepare_partial_voices()
            }
            VoicePlan::Modal(plan) if plan.has_bowed() => {
                if self.needs_waveforms() {
                    engine.prepare_waveforms()?;
                }
                engine.prepare_bowed_voices()
            }
            _ if self.needs_waveforms() => engine.prepare_waveforms(),
            _ => Ok(()),
        }
    }
    /// This instrument's noise burst prepared for a custom instrument bus
    /// (`InstrumentEngine::rebind_bus`): tine and string families, at `rate`,
    /// `uniforms` as [`Self::noise_frames`] counts them. `None` for the other
    /// families (the Organ's click stays with the engine's Organ bank).
    /// Ordinary-thread work: it allocates.
    pub fn prepared_burst(
        &self,
        rate: f64,
        uniforms: &[f64],
    ) -> std::result::Result<Option<note_dsp::blocks::PreparedBurst>, DspError> {
        match &self.voice {
            VoicePlan::Tine(plan) => {
                note_dsp::blocks::PreparedBurst::new(rate, plan.noise_burst(), uniforms).map(Some)
            }
            VoicePlan::Strings(plan) => {
                note_dsp::blocks::PreparedBurst::new(rate, plan.noise_burst(), &[]).map(Some)
            }
            // A tonewheel click is seeded (no host noise).
            VoicePlan::Tonewheel(plan) => plan
                .noise_burst()
                .map(|burst| note_dsp::blocks::PreparedBurst::new(rate, burst, &[]))
                .transpose(),
            _ => Ok(None),
        }
    }
    /// The voice-envelope profile the shared logical controller reads for a
    /// note (attack, level, release, source identities and detunes), plus
    /// whether its cleanup has a detach step: a voice with a tremolo, a
    /// modulated detune or an Organ key detaches its modulation (or key)
    /// before it is cleaned. `first_key` is the tonewheel first-key decision.
    /// Ordinary-thread data; the renderer builds the same profile when the
    /// voice starts.
    pub fn voice_envelope(
        &self,
        rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
        first_key: bool,
    ) -> std::result::Result<(InstrumentProfile, bool), DspError> {
        Ok(match self.family() {
            Family::Modal => {
                let profile = self.profile(rate, params, controls)?;
                (profile, profile.parts().tremolo.is_some())
            }
            Family::Sampled => (
                InstrumentProfile::sampled(&self.sampled_profile(rate, params, controls)?),
                false,
            ),
            Family::Tine => (
                InstrumentProfile::tine(&self.tine_profile(rate, params, controls)?),
                false,
            ),
            Family::Strings => {
                let (modes, strings) = self.string_profiles(rate, params, controls)?;
                (modes, strings.tape.is_some())
            }
            Family::Tonewheel => (self.organ_profile(rate, params, controls, first_key)?, true),
            Family::Resonator => (
                InstrumentProfile::resonator(&self.resonator_profile(rate, params, controls)?),
                false,
            ),
            Family::Percussion => (
                InstrumentProfile::percussion(&self.percussion_profile(rate, params, controls)?),
                false,
            ),
        })
    }
    /// The piano tables a resonator instrument plays (prepared when it
    /// compiled); `None` for other families.
    pub fn piano_tables(&self) -> Option<&'static str> {
        match &self.voice {
            VoicePlan::Resonator(plan) => Some(plan.tables()),
            _ => None,
        }
    }
    /// The sample set a sampled instrument plays (an asset-service id, see
    /// [`SAMPLE_SETS`], or [`FILE_SET`] for file zones); `None` for other
    /// families.
    pub fn sample_set(&self) -> Option<&'static str> {
        match &self.voice {
            VoicePlan::Sampled(plan) => Some(plan.sample_set()),
            _ => None,
        }
    }
    /// A file-zone instrument's zones, in order: zone `i` plays as
    /// `note_dsp::piano::Key::zone(i)`, from `zones[i].file` in the
    /// instrument's folder. `None` for asset-service sets and other
    /// families.
    pub fn sample_zones(&self) -> Option<&[SampleZone]> {
        match &self.voice {
            VoicePlan::Sampled(plan) => plan.zones(),
            _ => None,
        }
    }

    /// Macro defaults and hidden-value defaults.
    pub fn default_controls(&self) -> ControlValues {
        let mut c = ControlValues {
            macros: [0.0; MAX_MACROS],
            values: [0.0; MAX_VALUES],
        };
        for (i, m) in self.macros.iter().enumerate() {
            c.macros[i] = m.default;
        }
        for (i, v) in self.values.iter().enumerate() {
            c.values[i] = v.default;
        }
        c
    }
    /// Set a macro, clamped to its range.
    pub fn set_macro(
        &self,
        controls: &mut ControlValues,
        name: &str,
        value: f64,
    ) -> std::result::Result<(), ControlError> {
        let index = self
            .macros
            .iter()
            .position(|m| m.name == name)
            .ok_or_else(|| ControlError::UnknownMacro(name.into()))?;
        if !value.is_finite() {
            return Err(ControlError::NonFinite);
        }
        let spec = &self.macros[index];
        controls.macros[index] = value.clamp(spec.min, spec.max);
        Ok(())
    }
    pub fn macro_value(&self, controls: &ControlValues, name: &str) -> Option<f64> {
        self.macros
            .iter()
            .position(|m| m.name == name)
            .map(|i| controls.macros[i])
    }
    /// Pick a variation: every macro and value returns to its default, then
    /// the variation's settings apply. Moving a macro afterwards adjusts from
    /// there.
    pub fn apply_variation(
        &self,
        controls: &mut ControlValues,
        name: &str,
    ) -> std::result::Result<(), ControlError> {
        let variation = self
            .variations
            .iter()
            .find(|v| v.name == name)
            .ok_or_else(|| ControlError::UnknownVariation(name.into()))?;
        *controls = self.default_controls();
        for &(i, value) in &variation.macros {
            controls.macros[i] = value;
        }
        for &(i, value) in &variation.values {
            controls.values[i] = value;
        }
        Ok(())
    }

    fn mapping(&self, index: usize, input: usize, value: f64) -> Option<f64> {
        let mut env = [0.0; slot::COUNT];
        env[input] = value;
        self.params[index].expr.eval(&env).ok()
    }
    /// Heard attack seconds for an attack setting in seconds.
    pub fn heard_attack(&self, attack: f64) -> Option<f64> {
        self.mapping(self.attack, slot::ATTACK, attack)
    }
    /// Heard release seconds for a release setting in seconds (the
    /// definition's display mapping; replaces `release_seconds`).
    pub fn heard_release(&self, release: f64) -> Option<f64> {
        self.mapping(self.release, slot::RELEASE, release)
    }
    /// The release setting (seconds) that produces `heard` seconds.
    pub fn release_setting(&self, heard: f64) -> Option<f64> {
        self.mapping(self.release_inverse, slot::HEARD, heard)
    }
    /// Catalog-compatible `release_time(ms)`.
    pub fn release_time(&self, ms: f64) -> Option<f64> {
        self.heard_release((ms / 1000.0).max(0.05))
    }
    /// Catalog-compatible `release_from_display(seconds) -> ms`.
    pub fn release_from_display(&self, seconds: f64) -> Option<f64> {
        self.release_setting(seconds).map(|r| r * 1000.0)
    }

    /// Build this note's modal voice profile. Allocation-free; suitable at
    /// note start. Refused (`InvalidParameter`) for other families.
    pub fn profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<InstrumentProfile, DspError> {
        match &self.voice {
            VoicePlan::Modal(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map(|mut parts| {
                    if self.interaction == Some(Interaction::FreeRunning) {
                        parlor_card(&mut parts, params);
                        InstrumentProfile::running_poly(parts, sample_rate, params)
                    } else {
                        InstrumentProfile::from_parts(parts)
                    }
                })
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// Whether a note at `controls` plays one at a time (mono, legato):
    /// a note played while one of this instrument's is held on the same
    /// track takes that voice over ([`crate::live::Plans::legato`]) instead
    /// of sounding beside it. Allocation-free.
    pub fn mono(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<bool, DspError> {
        match &self.voice {
            VoicePlan::Modal(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map(|parts| modal::Plan::mono(&parts))
                .map_err(Failure::into_dsp),
            _ => Ok(false),
        }
    }
    /// The lowpass and level of a note at `params`, which a legato note
    /// slides a held voice to; `None` for a voice that follows its key some
    /// other way (a ladder's live fields). Allocation-free.
    pub fn legato_tone(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<Option<note_dsp::LegatoTone>, DspError> {
        match &self.voice {
            VoicePlan::Modal(plan) if plan.glides() => {
                let parts = plan
                    .evaluate(self, sample_rate, params, controls, false)
                    .map_err(Failure::into_dsp)?;
                Ok(Some(note_dsp::LegatoTone {
                    cutoff: parts.filter_sweep.map_or(parts.cutoff as f32, |s| s.to),
                    level: parts.level as f32,
                }))
            }
            _ => Ok(None),
        }
    }
    /// A held note's live values at new `controls` (the fields its
    /// definition marks `live`), evaluated in the note's own context
    /// (`params`). `None` when nothing is live. Allocation-free.
    pub fn live_values(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<Option<note_dsp::LiveValues>, DspError> {
        match &self.voice {
            VoicePlan::Modal(plan) if plan.has_live() => {
                let mut parts = plan
                    .evaluate(self, sample_rate, params, controls, false)
                    .map_err(Failure::into_dsp)?;
                if self.interaction == Some(Interaction::FreeRunning) {
                    parlor_card(&mut parts, params);
                }
                Ok(Some(plan.live_values(&parts)))
            }
            _ => Ok(None),
        }
    }
    /// Build this note's sampled voice profile: which recordings to play
    /// (`plan.root`, `plan.layers[..plan.required]`, what a host loads) and
    /// how. Allocation-free. Refused (`InvalidParameter`) for other families.
    pub fn sampled_profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<SampledProfile, DspError> {
        match &self.voice {
            VoicePlan::Sampled(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// Build this note's tine profile. Allocation-free. Refused
    /// (`InvalidParameter`) for other families.
    pub fn tine_profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<TineProfile, DspError> {
        match &self.voice {
            VoicePlan::Tine(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// Build this note's string voice: its modal profile (the nine sources,
    /// lowpass, sweep and output envelope) and its string profile.
    /// Allocation-free. Refused (`InvalidParameter`) for other families.
    pub fn string_profiles(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<(InstrumentProfile, StringProfile), DspError> {
        match &self.voice {
            VoicePlan::Strings(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map(|(parts, strings)| (InstrumentProfile::from_parts(parts), strings))
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// Build this note's resonator piano profile. Allocation-free. Refused
    /// (`InvalidParameter`) for other families.
    pub fn resonator_profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<ResonatorProfile, DspError> {
        match &self.voice {
            VoicePlan::Resonator(plan) => plan
                .evaluate(self, sample_rate, params, controls, false)
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// Build this hit's percussion profile (the kit as written; see
    /// [`Self::percussion_profile_adjusted`]). Allocation-free. Refused
    /// (`InvalidParameter`) for other families.
    pub fn percussion_profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<PercussionProfile, DspError> {
        self.percussion_profile_adjusted(sample_rate, params, controls, &PadAdjust::NONE)
    }
    /// Build this hit's percussion profile with the host's offsets to its
    /// pad's controls (a drum machine's per-voice knobs and parameter
    /// locks). A note outside the pad map has no sound. Allocation-free.
    /// Refused (`InvalidParameter`) for other families.
    pub fn percussion_profile_adjusted(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
        adjust: &PadAdjust,
    ) -> std::result::Result<PercussionProfile, DspError> {
        match &self.voice {
            VoicePlan::Percussion(plan) => plan
                .evaluate(self, sample_rate, params, controls, false, adjust)
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// A kit's pads, in the definition's order; `None` for other families.
    pub fn pads(&self) -> Option<Vec<&PadInfo>> {
        match &self.voice {
            VoicePlan::Percussion(plan) => Some(plan.pads().collect()),
            _ => None,
        }
    }
    /// Start a percussion hit with the host's offsets to its pad's
    /// controls ([`PadAdjust`]) on an engine at `route`. Allocation-free.
    /// Refused (`InvalidParameter`) for other families.
    pub fn start_pad<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        params: VoiceParams,
        controls: &ControlValues,
        adjust: &PadAdjust,
        route: Route,
    ) -> std::result::Result<(), DspError> {
        let profile =
            self.percussion_profile_adjusted(engine.sample_rate(), &params, controls, adjust)?;
        engine.start_percussion(id, params, profile, route)
    }
    /// Start a voice for this instrument on an engine at `route` (the
    /// routing destination and the host's bus id for this instrument; the
    /// bus also keys the instrument scope tine and string voices share).
    /// Tonewheel voices start as a lone key on the dry output (see
    /// [`Self::start_keyed`]); sampled voices attach their cached recordings
    /// now (see [`Self::start_pending`]).
    pub fn start<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        params: VoiceParams,
        controls: &ControlValues,
        route: Route,
    ) -> std::result::Result<(), DspError> {
        match &self.voice {
            VoicePlan::Modal(_) => {
                let profile = self.profile(engine.sample_rate(), &params, controls)?;
                engine.start_profile(id, params, profile, route)
            }
            VoicePlan::Sampled(_) => {
                let profile = self.sampled_profile(engine.sample_rate(), &params, controls)?;
                engine.start_sampled(id, params, profile, false, route)
            }
            VoicePlan::Tonewheel(_) => {
                self.start_keyed(engine, id, params, controls, KeyContext::default(), route)
            }
            VoicePlan::Tine(_) => {
                let profile = self.tine_profile(engine.sample_rate(), &params, controls)?;
                engine.start_tine(id, params, profile, route)
            }
            VoicePlan::Strings(_) => {
                let (modes, strings) =
                    self.string_profiles(engine.sample_rate(), &params, controls)?;
                engine.start_strings(id, params, modes, strings, route)
            }
            VoicePlan::Resonator(plan) => {
                // Prepared when the definition compiled; never parsed here.
                let tables =
                    crate::piano_tables::get(plan.tables()).ok_or(DspError::NotPrepared)?;
                let profile = self.resonator_profile(engine.sample_rate(), &params, controls)?;
                engine.start_resonator(id, params, profile, tables, route)
            }
            VoicePlan::Percussion(_) => {
                self.start_pad(engine, id, params, controls, &PadAdjust::NONE, route)
            }
        }
    }
    /// Build this note's tonewheel (Organ) voice profile: modal parts plus
    /// `organ::VoiceProfile`. `first_key` is the host's answer from the
    /// destination key ledger (`organ_keys::Keys::insert`): true when no other
    /// key is held on the note's destination, which a `when: "first_key"`
    /// percussion needs. Allocation-free. Refused for other families.
    pub fn organ_profile(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
        first_key: bool,
    ) -> std::result::Result<InstrumentProfile, DspError> {
        let key = KeyContext {
            first_key,
            ..KeyContext::default()
        };
        self.organ_profile_keyed(sample_rate, params, controls, key)
    }
    /// [`Self::organ_profile`] with the host's whole key decision (the
    /// first-key condition and the percussion envelope the key joins).
    pub fn organ_profile_keyed(
        &self,
        sample_rate: f64,
        params: &VoiceParams,
        controls: &ControlValues,
        key: KeyContext,
    ) -> std::result::Result<InstrumentProfile, DspError> {
        match &self.voice {
            VoicePlan::Tonewheel(plan) => plan
                .evaluate(self, sample_rate, params, controls, key, false)
                .map(|(parts, organ)| {
                    let profile = InstrumentProfile::with_organ(parts, organ);
                    match plan.contacts(params, sample_rate) {
                        Some(contacts) => profile.with_contacts(contacts),
                        None => profile,
                    }
                })
                .map_err(Failure::into_dsp),
            _ => Err(DspError::InvalidParameter),
        }
    }
    /// The bus-scope scanner chorus and rotary cabinet a tonewheel instrument
    /// plays its destinations through (`prepare_organ_destinations_with`).
    pub fn cabinet_profile(&self) -> Option<CabinetProfile> {
        match &self.voice {
            VoicePlan::Tonewheel(plan) => plan.cabinet(),
            _ => None,
        }
    }
    /// Prepare an engine for a tonewheel instrument before rendering: the
    /// Organ bank with this click's burst (or none) and, when the bus has a
    /// cabinet, `destinations` cabinets built from it, playing into
    /// instrument bus `bus`. Refused for other families.
    pub fn prepare_organ<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        destinations: usize,
        bus: usize,
    ) -> std::result::Result<(), DspError> {
        if self.family() != Family::Tonewheel {
            return Err(DspError::InvalidParameter);
        }
        engine.prepare_organ_with(self.noise_burst())?;
        match self.cabinet_profile() {
            Some(cabinet) => engine.prepare_organ_destinations_with(destinations, cabinet, bus),
            None => Ok(()),
        }
    }
    /// Start a tonewheel voice with the host's note-start decisions: whether
    /// this is the first key held on its destination, and which prepared
    /// cabinet it plays into (`None`: the dry voice output at `route`; a
    /// cabinet must be `route.destination`). Refused for other families.
    pub fn start_keyed<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        params: VoiceParams,
        controls: &ControlValues,
        key: KeyContext,
        route: Route,
    ) -> std::result::Result<(), DspError> {
        let profile = self.organ_profile_keyed(engine.sample_rate(), &params, controls, key)?;
        engine.start_organ_profile(id, params, profile, key.destination, route)
    }
    /// Start a sampled voice before its recordings are resident (as
    /// `Command::StartPendingPiano`); attach them later with
    /// `InstrumentEngine::attach_piano_sources`. Refused for other families.
    pub fn start_pending<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        params: VoiceParams,
        controls: &ControlValues,
        route: Route,
    ) -> std::result::Result<(), DspError> {
        let profile = self.sampled_profile(engine.sample_rate(), &params, controls)?;
        engine.start_sampled(id, params, profile, true, route)
    }

    /// Evaluate the voice in strict mode (probing); the parts are discarded.
    fn evaluate_voice(
        &self,
        sr: f64,
        p: &VoiceParams,
        controls: &ControlValues,
    ) -> std::result::Result<(), Failure> {
        match &self.voice {
            VoicePlan::Modal(plan) => plan.evaluate(self, sr, p, controls, true).map(drop),
            VoicePlan::Sampled(plan) => plan.evaluate(self, sr, p, controls, true).map(drop),
            VoicePlan::Tonewheel(plan) => plan
                .evaluate(self, sr, p, controls, KeyContext::default(), true)
                .map(drop),
            VoicePlan::Tine(plan) => plan.evaluate(self, sr, p, controls, true).map(drop),
            VoicePlan::Strings(plan) => plan.evaluate(self, sr, p, controls, true).map(drop),
            VoicePlan::Resonator(plan) => plan.evaluate(self, sr, p, controls, true).map(drop),
            VoicePlan::Percussion(plan) => plan
                .evaluate(self, sr, p, controls, true, &PadAdjust::NONE)
                .map(drop),
        }
    }

    /// The note-start expression inputs. Families check the note first.
    pub(crate) fn note_env(
        &self,
        sr: f64,
        p: &VoiceParams,
        hz: f64,
        controls: &ControlValues,
    ) -> Env {
        let mut env: Env = [0.0; slot::COUNT];
        env[slot::V] = p.velocity.clamp(self.velocity.0, self.velocity.1);
        env[slot::KEY] = p.midi;
        env[slot::HZ] = hz;
        env[slot::PITCH_T] = ((p.midi - 36.0) / 48.0).clamp(0.0, 1.0);
        env[slot::B] = p.brightness;
        env[slot::SR] = sr;
        env[slot::ATTACK] = p.attack;
        env[slot::RELEASE] = p.release;
        env[slot::KEY_HASH] = key_hash(p.midi);
        let uniforms = match PROBE_RAND.with(|r| r.get()) {
            Some(value) => [value; 3],
            None => note_uniforms(p.midi, p.start_time, sr),
        };
        env[slot::RAND..=slot::RAND3].copy_from_slice(&uniforms);
        env[slot::MACROS..slot::MACROS + MAX_MACROS].copy_from_slice(&controls.macros);
        env[slot::VALUES..slot::VALUES + MAX_VALUES].copy_from_slice(&controls.values);
        env
    }
    /// Evaluate one parameter without its range.
    pub(crate) fn eval_unclamped(
        &self,
        index: usize,
        env: &Env,
    ) -> std::result::Result<f64, Failure> {
        self.params[index]
            .expr
            .eval(env)
            .map_err(|fault| Failure::Fault(index, fault))
    }
    /// Evaluate one parameter. Out of range is an error when `strict`
    /// (probing) and clamped otherwise (note start).
    pub(crate) fn eval(
        &self,
        index: usize,
        env: &Env,
        sr: f64,
        strict: bool,
    ) -> std::result::Result<f64, Failure> {
        let param = &self.params[index];
        let value = param
            .expr
            .eval(env)
            .map_err(|fault| Failure::Fault(index, fault))?;
        let (lo, hi) = param.range.bounds(sr);
        if value < lo || value > hi {
            if strict {
                return Err(Failure::Range(index, value));
            }
            return Ok(value.clamp(lo, hi));
        }
        Ok(value)
    }

    fn check_release_inverse(&self) -> Result<()> {
        for r in [0.05, 0.1, 0.25, 0.5, 0.7, 1.0, 2.0, 4.0, 10.0] {
            let path = |i: usize| self.params[i].path.clone();
            let heard = self.heard_release(r).ok_or_else(|| {
                DefinitionError::new(
                    ErrorKind::NonFinite,
                    path(self.release),
                    format!("not finite at release={r}"),
                )
            })?;
            let (lo, hi) = RELEASE.bounds(0.0);
            if !(lo..=hi).contains(&heard) {
                return Err(DefinitionError::new(
                    ErrorKind::Range,
                    path(self.release),
                    format!("heard release {heard} at release={r} is outside {lo}..={hi}"),
                ));
            }
            let setting = self.release_setting(heard).ok_or_else(|| {
                DefinitionError::new(
                    ErrorKind::NonFinite,
                    path(self.release_inverse),
                    format!("not finite at heard={heard}"),
                )
            })?;
            let again = self.heard_release(setting).unwrap_or(f64::NAN);
            // NaN compares false, so a non-finite round trip is not close.
            let close = (again - heard).abs() <= 1e-9 * heard.abs().max(1.0);
            if !close {
                return Err(DefinitionError::new(
                    ErrorKind::Inverse,
                    path(self.release_inverse),
                    format!(
                        "does not invert the release mapping: release {r} -> heard {heard} -> setting {setting} -> heard {again}"
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Evaluate the whole voice at representative inputs; any non-finite or
    /// out-of-range parameter is a validation error naming its JSON path.
    fn probe(&self) -> Result<()> {
        let (vmin, vmax) = self.velocity;
        let base = VoiceParams {
            midi: 60.0,
            velocity: (vmin + vmax) * 0.5,
            start_time: 0.0,
            release: 0.7,
            brightness: 1.0,
            volume: 1.0,
            attack: 0.016,
        };
        let defaults = self.default_controls();
        let mut points: Vec<(f64, VoiceParams, ControlValues, String)> = Vec::new();
        let mut push = |sr: f64, p: VoiceParams, c: ControlValues, label: String| {
            points.push((sr, p, c, label));
        };
        push(48000.0, base, defaults, "defaults".into());
        for velocity in [0.0, vmin, vmax, 1.0] {
            push(
                48000.0,
                VoiceParams { velocity, ..base },
                defaults,
                format!("velocity={velocity}"),
            );
        }
        for midi in [0.0, 21.0, 36.0, 84.0, 108.0, 127.0] {
            push(
                48000.0,
                VoiceParams { midi, ..base },
                defaults,
                format!("key={midi}"),
            );
        }
        for brightness in [0.05, 2.0] {
            push(
                48000.0,
                VoiceParams { brightness, ..base },
                defaults,
                format!("b={brightness}"),
            );
        }
        for sr in [44100.0, 96000.0, 192000.0] {
            push(sr, base, defaults, format!("sr={sr}"));
        }
        for attack in [0.0, 2.0] {
            push(
                48000.0,
                VoiceParams { attack, ..base },
                defaults,
                format!("attack={attack}"),
            );
        }
        for release in [0.05, 10.0] {
            push(
                48000.0,
                VoiceParams { release, ..base },
                defaults,
                format!("release={release}"),
            );
        }
        for (i, m) in self.macros.iter().enumerate() {
            for value in [m.min, m.max] {
                let mut c = defaults;
                c.macros[i] = value;
                push(48000.0, base, c, format!("{}={value}", m.name));
            }
        }
        for v in &self.variations {
            let mut c = defaults;
            self.apply_variation(&mut c, &v.name).unwrap();
            push(48000.0, base, c, format!("variation {}", v.name));
        }
        for (corner, sr, value) in [
            (
                VoiceParams {
                    midi: 0.0,
                    velocity: 0.0,
                    release: 0.05,
                    brightness: 0.05,
                    attack: 0.0,
                    ..base
                },
                44100.0,
                0,
            ),
            (
                VoiceParams {
                    midi: 127.0,
                    velocity: 1.0,
                    release: 10.0,
                    brightness: 2.0,
                    attack: 2.0,
                    ..base
                },
                44100.0,
                1,
            ),
        ] {
            let mut c = defaults;
            for (i, m) in self.macros.iter().enumerate() {
                c.macros[i] = if value == 0 { m.min } else { m.max };
            }
            push(
                sr,
                corner,
                c,
                if value == 0 {
                    "all minimum".into()
                } else {
                    "all maximum".into()
                },
            );
        }
        // Every point at both ends of the per-note uniforms (`rand`).
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                PROBE_RAND.with(|r| r.set(None));
            }
        }
        let _reset = Reset;
        let ends = [0.0, 1.0 - f64::EPSILON];
        for ((sr, params, controls, label), rand) in points
            .iter()
            .flat_map(|point| ends.iter().map(move |r| (point, *r)))
        {
            PROBE_RAND.with(|r| r.set(Some(rand)));
            let label = &if rand == 0.0 {
                label.clone()
            } else {
                format!("{label}, rand=1")
            };
            match self.evaluate_voice(*sr, params, controls) {
                Ok(_) | Err(Failure::Dsp(_)) => {}
                Err(Failure::Fault(i, fault)) => {
                    return Err(DefinitionError::new(
                        ErrorKind::NonFinite,
                        self.params[i].path.clone(),
                        match fault {
                            Fault::NonFinite => format!("evaluates to NaN or infinity at {label}"),
                            Fault::ClampBounds => {
                                format!("clamp lower bound exceeds upper bound at {label}")
                            }
                        },
                    ))
                }
                Err(Failure::Range(i, value)) => {
                    let p = &self.params[i];
                    return Err(DefinitionError::new(
                        ErrorKind::Range,
                        p.path.clone(),
                        format!(
                            "evaluates to {value} at {label}, outside {}",
                            p.range.describe()
                        ),
                    ));
                }
                Err(Failure::Rule(i, rule)) => {
                    return Err(DefinitionError::new(
                        ErrorKind::Range,
                        self.params[i].path.clone(),
                        format!("{rule} (at {label})"),
                    ))
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod parlor_tests {
    use super::*;
    const STOCK: &str = include_str!("../../suite/note-parlor-poly.json");

    #[test]
    fn parlor_clock_is_scoped_to_parlor_poly_and_uses_scheduled_time() {
        let at = |id: &str, time: f64, velocity: f64| {
            let mut def: serde_json::Value = serde_json::from_str(STOCK).unwrap();
            def["id"] = id.into();
            if id != "note-parlor-poly" {
                def["voice"].as_object_mut().unwrap().remove("interaction");
            }
            let inst = compile(&def.to_string()).unwrap();
            let controls = inst.default_controls();
            let p = VoiceParams {
                start_time: time,
                velocity,
                ..Default::default()
            };
            let profile = inst.profile(48_000.0, &p, &controls).unwrap().parts();
            let live = inst.live_values(48_000.0, &p, &controls).unwrap().unwrap();
            assert_eq!(profile.synth.unwrap().cutoff, live.synth.cutoff);
            profile
        };
        let stock = at("note-synth", 0.136, 0.7);
        let other = at("parlor-poly", 0.399, 0.7);
        assert_eq!(stock.synth, other.synth);
        for i in 0..4 {
            assert_eq!(stock.modes[i].phase, other.modes[i].phase);
        }
        let a = at("note-parlor-poly", 0.136, 0.7);
        let b = at("note-parlor-poly", 0.399, 0.7);
        let replay = at("note-parlor-poly", 0.136, 0.3);
        assert_ne!(a.synth.unwrap().cutoff, stock.synth.unwrap().cutoff);
        for i in 0..4 {
            assert_eq!(a.modes[i].phase, replay.modes[i].phase);
            assert_ne!(a.modes[i].phase, b.modes[i].phase);
            assert!((0.0..1.0).contains(&b.modes[i].phase));
        }
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;

    #[test]
    fn saving_a_stock_sound_as_a_custom_instrument_keeps_its_interaction() {
        for (id, legacy, model) in [
            ("note-reed-71", "reed-71-ii", Interaction::ReedMemory),
            ("note-pocket-bass", "pocket-bass-ii", Interaction::CoupledBridge),
            ("note-parlor-poly", "parlor-poly-ii", Interaction::FreeRunning),
        ] {
            let json = crate::suite(id).unwrap();
            let stock = compile(json).unwrap();
            let mut source: serde_json::Value = serde_json::from_str(json).unwrap();
            source["id"] = legacy.into();
            let saved = compile(&source.to_string()).unwrap();
            assert_eq!(stock.interaction, Some(model));
            assert_eq!(saved.interaction, stock.interaction);
            assert_eq!(saved.chain().unwrap().seed(), stock.chain().unwrap().seed());
            source["voice"].as_object_mut().unwrap().remove("interaction");
            assert_eq!(compile(&source.to_string()).unwrap().interaction, None);
        }
    }

    #[test]
    fn reject_an_interaction_on_a_voice_that_cannot_play_it() {
        for (id, interaction) in [
            ("note-reed-71", "free_running"),
            ("note-parlor-poly", "coupled_bridge"),
            ("note-pocket-bass", "reed_memory"),
        ] {
            let mut source: serde_json::Value =
                serde_json::from_str(crate::suite(id).unwrap()).unwrap();
            source["voice"]["interaction"] = interaction.into();
            let err = compile(&source.to_string()).err().unwrap();
            assert!(err.to_string().contains("$.voice.interaction"));
        }
    }
}
