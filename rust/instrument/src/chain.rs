//! Character chains: an instrument's **attitude** and **environment**, and
//! the reusable `note.character/1` documents that carry one of them.
//!
//! Three fields describe a sound:
//!
//! - **instrument**: what it is. The definition's `voice`, `instrument`
//!   scope and the calibrated `bus` head (gain, lowpass, preset
//!   compressor, trim).
//! - **attitude**: how it is treated. EQ, dynamics, saturation, tape,
//!   noise, pump, width.
//! - **environment**: where it lives. Rooms, plates, halls, distance,
//!   predelay, echoes.
//!
//! A definition may carry an `attitude` and an `environment` section; its
//! bus runs head, attitude, environment. Without an environment section an
//! instrument plays into the shared song environment (the room). Each
//! section is a field object: `name`, `description`, `words`, the
//! `character` it came from, `axes` (the 2D control's position) and a
//! `chain` of blocks. Every block parameter is a number or an expression
//! over the field's axes `x` and `y` (0..1), the instrument's macros and
//! `sr`, checked at compile time against its range at probe points.
//!
//! The axes are a layer on top of the parameters. [`ChainControls`] keeps
//! the live state on an ordinary thread: axis positions, macro values and
//! per-parameter overrides (touching a parameter overrides its mapping
//! until it is reset), and emits only changed values as non-allocating
//! [`ParamSet`] batches for the running chain. [`CompiledChain::parameters`]
//! describes every parameter (stable id, name, unit, range, default,
//! smoothing) so a UI or the MCP server can build real controls from it.
use crate::compile::{self, cost, number_in};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Env, Expr, Scope, AXES, MAX_MACROS};
use crate::json::{Node, Obj};
pub use note_dsp::chain::Field;
use note_dsp::chain::{
    resonance_strings, MAX_RESONANCE_STRINGS, PHASER_STAGES, RESONANCE_DEFAULT_KEYS,
    RESONANCE_KEYS, SPRINGS,
};
use note_dsp::chain::{
    BlockSpec, Chain, ChainError, ChainSpec, ChorusMode, Detector, DynamicBand, DynamicMode,
    DynamicShape, EnvelopeShape, EqBand, EqShape, ImpulseData, KeySource, Kind, ParamSet,
    SaturationCurve, MAX_BANDS, MAX_BLOCKS, MAX_KEY_TRACKS,
};
use note_dsp::chain::{Cabinet, CABINETS, CRUSH_FILTERS};
use std::sync::Arc;

/// The character document format this crate reads.
pub const CHARACTER_FORMAT: &str = "note.character/1";
/// Block type names a chain accepts (`trim` is `gain`; `reverb` takes an
/// `algorithm` of `fdn` or `impulse`).
pub const CHAIN_TYPES: [&str; 30] = [
    "eq",
    "dynamic_eq",
    "compressor",
    "limiter",
    "saturation",
    "tape",
    "noise_floor",
    "reverb",
    "delay",
    "chorus",
    "ensemble",
    "width",
    "gain",
    "trim",
    "envelope_filter",
    "rotary",
    "motion",
    "drawbars",
    "motor",
    "soundboard",
    "string_resonance",
    "tremolo",
    "transient",
    "scanner",
    "plate",
    "phaser",
    "flanger",
    "spring",
    "amp",
    "crush",
];
/// An `envelope_filter`'s responses.
pub const ENVELOPE_SHAPES: [&str; 2] = ["lowpass", "bandpass"];
pub const EQ_SHAPES: [&str; 6] = [
    "highpass",
    "lowpass",
    "low_shelf",
    "high_shelf",
    "peak",
    "bandpass",
];
pub const DYNAMIC_SHAPES: [&str; 3] = ["peak", "low_shelf", "high_shelf"];
pub const DYNAMIC_MODES: [&str; 2] = ["compress", "expand"];
pub const SATURATION_CURVES: [&str; 3] = ["tape", "tube", "transformer"];
pub const KEY_SOURCES: [&str; 3] = ["self", "notes", "beat"];
pub const DETECTORS: [&str; 2] = ["peak", "rms"];
pub const REVERB_ALGORITHMS: [&str; 2] = ["fdn", "impulse"];
/// Longest field description, in characters.
pub const MAX_DESCRIPTION: usize = 280;
/// Most words a field carries.
pub const MAX_WORDS: usize = 8;
/// The axes' names per field (what x and y mean).
pub const AXIS_NAMES: [(Field, [&str; 2]); 2] = [
    (Field::Attitude, ["clean ↔ worn", "gentle ↔ pushed"]),
    (Field::Environment, ["close ↔ far", "small ↔ vast"]),
];

/// The two fields, in bus order.
pub const FIELDS: [Field; 2] = [Field::Attitude, Field::Environment];
fn field_index(field: Field) -> usize {
    match field {
        Field::Attitude => 0,
        Field::Environment => 1,
    }
}

/// Bus chain cost units, calibrated like the voice units: hundredths of a
/// unit, one unit 6.25 ns per bus-sample on the measuring machine (release,
/// 48 kHz). `examples/cost_measure.rs` measures them (see the format
/// document's "Character chains").
pub mod bus_cost {
    // Measured by `examples/cost_measure.rs --bus` (three runs, rounded
    // up; saturation and the compressor priced at their cost inside a
    // chain, which runs above their cost alone): see the format document's
    // "Character chains". Remeasured after the block fixes:
    // the FDN's whole-sample reads made it cheaper (priced with room for a
    // size cross-fade's doubled reads), the chorus's 24 dB/octave wet
    // high-pass dearer.
    pub const EQ: u32 = 135;
    pub const EQ_BAND: u32 = 30;
    pub const EQ_STEEP: u32 = 15;
    pub const DYNAMIC_EQ: u32 = 300;
    pub const DYNAMIC_BAND: u32 = 250;
    pub const COMPRESSOR: u32 = 420;
    pub const LIMITER: u32 = 800;
    pub const SATURATION_1X: u32 = 300;
    pub const SATURATION_2X: u32 = 2300;
    pub const SATURATION_4X: u32 = 6500;
    // Saturating (emphasis, two tanh and de-emphasis per frame): measured
    // 48.6 ns (7.78 units); 38.3 ns without the stage.
    pub const TAPE: u32 = 850;
    pub const NOISE_FLOOR: u32 = 580;
    pub const REVERB: u32 = 1600;
    /// Convolution: a fixed part (the partitioned FFTs) and a part per
    /// second of response.
    pub const IMPULSE: u32 = 4400;
    pub const IMPULSE_PER_SECOND: u32 = 60;
    pub const DELAY: u32 = 500;
    pub const CHORUS: u32 = 520;
    pub const ENSEMBLE: u32 = 1300;
    pub const WIDTH: u32 = 100;
    pub const GAIN: u32 = 80;
    // Measured 7.9-8.3 ns (1.27-1.33 units), priced with headroom.
    pub const ENVELOPE_FILTER: u32 = 200;
    // The rotating cabinet: two rotors (a sine and cosine each per frame),
    // six interpolated delay reads, five biquads and four one-poles.
    pub const ROTARY: u32 = 1400;
    // Two moving state-variable filters and a control-rate wander.
    pub const MOTION: u32 = 250;
    // A parameter carrier: the sound passes through.
    pub const DRAWBARS: u32 = 10;
    /// `motor`: a stereo SVF low-pass, two cosines and a few multiplies.
    /// Measured 11.3 ns (1.80 units), priced with headroom.
    pub const MOTOR: u32 = 230;
    /// `soundboard`: sixteen biquad resonators on the mono sum, twelve
    /// interpolated reads and two one-poles (see `cost_measure`).
    pub const SOUNDBOARD: u32 = 900;
    /// `string_resonance`: a fixed part (the input high-pass, the
    /// equal-power mix) and a part per string (a Hermite read, the loop
    /// low-pass, two pans). Measured at rest 101.6 ns with 48 strings,
    /// 54.5 ns with 24 and 8.5 ns with one: 7.5 ns fixed (1.2 units) and
    /// 1.96 ns (0.31 units) a string. While `decay` and `damping` glide its
    /// control tick re-solves every string (about 0.8 ns a string more), so
    /// a string is priced at its gliding cost.
    pub const STRING_RESONANCE_FIXED: u32 = 160;
    pub const STRING_RESONANCE_STRING: u32 = 45;
    // Gains at control rate, two multiplies per sample: measured 5.3 ns
    // (0.84 units) shaped, priced with headroom.
    pub const TREMOLO: u32 = 100;
    /// `transient`: three one-pole followers, three logarithms and a
    /// gain per frame. Measured 17.9 ns (2.87 units), priced with headroom.
    pub const TRANSIENT: u32 = 400;
    /// `scanner`: two Hermite reads per frame and the sweep at control
    /// rate (two sines every 16 frames). Measured 9.7 ns (1.55 units).
    pub const SCANNER: u32 = 250;
    /// `plate`: 128 first-order all-passes (64 on the mono drive, 8 in
    /// each of 8 loops, both run as eight chains side by side), 8 shelves,
    /// a Hadamard mix, two biquads. Measured 75 ns (12.1 units; the fdn
    /// reverb 70-92 ns in the same runs), priced with headroom.
    pub const PLATE: u32 = 1600;
    /// `phaser`: 4-8 first-order all-passes per channel, a rational tanh
    /// in the feedback, the corner at control rate (a tan and an exp2 per
    /// channel every 16 frames). Measured 34-36 ns (5.5-5.7 units) with
    /// four stages and 32-34 ns with eight (three runs, the machine under
    /// load: the tremolo measured 4.0-4.5 units in the same runs): the
    /// stages are not what it costs. Priced with headroom, and a little a
    /// stage past four.
    pub const PHASER: u32 = 600;
    /// Each stage past four.
    pub const PHASER_STAGE: u32 = 25;
    /// `flanger`: a 16-tap windowed-sinc read per side per frame (two
    /// through zero), a rational tanh and a one-pole in the feedback, the
    /// sweep at control rate. Measured 32-36 ns (5.1-5.8 units), and 53-54
    /// ns (8.5-8.6) through zero, three runs under the same load as the
    /// phaser's; priced with headroom.
    pub const FLANGER: u32 = 650;
    pub const FLANGER_THROUGH_ZERO: u32 = 950;
    /// `spring`: per spring a bulk line and 96 stretched all-passes run
    /// as a pipeline (every section independent each frame), the band
    /// filters, the drive's tanh and the tone low-pass. Measured 102-103
    /// ns (16.3-16.5 units) with two springs and 132 ns (21.1) with three;
    /// priced with headroom.
    pub const SPRING: u32 = 1800;
    /// A third spring.
    pub const SPRING_THIRD: u32 = 550;
    /// `amp`: the preamp at twice the rate (the shared half-band
    /// kernels) with antiderivative anti-aliasing, the loudness tracking,
    /// a third-order tone stack, the power stage and sag, six cabinet
    /// biquads a side. Measured 184-192 ns (29.4-30.7 units; a 2x
    /// saturation 17 in the same runs); priced with headroom.
    pub const AMP: u32 = 3400;
    /// `crush`: a phase step, a rounding a side per tick, and the
    /// optional input filter (two biquads a side). Measured 23-26 ns
    /// (3.6-4.1 units) with or without the filter: the same as the `gain`
    /// block in the same runs (25-26 ns), a one-block chain's own cost in
    /// this measurement. Priced at that, as the blocks added with it were
    /// (their prices include it too).
    pub const CRUSH: u32 = 400;
    pub const CRUSH_FILTER: u32 = 50;
    /// A bus chain costing more than this many whole units is refused:
    /// 1 µs per bus-sample (whole units at 6.25 ns), about 5 % of one core
    /// at 48 kHz for one bus.
    pub const MAX_BUS: u32 = 160;
}

/// Where an impulse response comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum ImpulseSource {
    /// Samples in the document.
    Inline(Arc<ImpulseData>),
    /// A WAV file the host resolves (relative to the instrument's library
    /// folder). Definitions never read files themselves.
    Path(String),
}

/// What a host supplies to load impulse files.
pub trait ImpulseResolver {
    fn load(&self, path: &str) -> std::result::Result<ImpulseData, String>;
}
/// A resolver that refuses every path (no library folder).
pub struct NoFiles;
impl ImpulseResolver for NoFiles {
    fn load(&self, path: &str) -> std::result::Result<ImpulseData, String> {
        Err(format!(
            "impulse file '{path}' needs the host's library folder; this host loads none"
        ))
    }
}

/// A field section's human layer.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldInfo {
    pub field: Field,
    pub name: Option<String>,
    pub description: String,
    pub words: Vec<String>,
    /// The character document it was applied from, if any.
    pub character: Option<String>,
    /// The 2D control's default position (x, y).
    pub axes: [f64; 2],
    /// Its blocks' range in [`CompiledChain::blocks`].
    pub blocks: std::ops::Range<usize>,
}

/// One block of a compiled chain.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainBlock {
    /// Stable id within its field (`"id"`, else its type, numbered from the
    /// second: `eq`, `eq_2`).
    pub id: String,
    pub field: Field,
    /// The block type as written (`reverb`, `ensemble`, `trim` ...).
    pub kind_name: &'static str,
    kind: Kind,
    impulse: Option<ImpulseSource>,
    /// The block's first flat parameter index.
    pub first: usize,
    /// Parameter count.
    pub count: usize,
}

/// One parameter: its stable id and description, and its mapping.
#[derive(Clone, Debug)]
pub struct ChainParameter {
    /// `field.block.name` or `field.block.bands.N.name`, e.g.
    /// `attitude.tape.wow`, `environment.plate.decay`.
    pub id: String,
    /// The flat index the running chain addresses ([`ParamSet`]).
    pub index: usize,
    pub field: Field,
    pub block: usize,
    pub band: Option<usize>,
    pub name: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    /// Glide time constant, seconds.
    pub smoothing: f64,
    /// JSON path of the value in the document.
    pub path: String,
    expr: Expr,
}
impl ChainParameter {
    /// The parameter follows the axes or macros (a live mapping).
    pub fn mapped(&self) -> bool {
        self.expr.reads(slot::AXIS_X)
            || self.expr.reads(slot::AXIS_Y)
            || (0..MAX_MACROS).any(|m| self.expr.reads(slot::MACROS + m))
    }
    /// The mapped value at `inputs` and `rate` (clamped to the range).
    pub fn evaluate(&self, rate: f64, inputs: &ChainInputs) -> f64 {
        let mut env: Env = [0.0; slot::COUNT];
        fill(&mut env, rate, inputs, self.field);
        self.expr
            .eval(&env)
            .unwrap_or(self.min)
            .clamp(self.min, self.max)
    }
}
fn fill(env: &mut Env, rate: f64, inputs: &ChainInputs, field: Field) {
    env[slot::SR] = rate;
    env[slot::MACROS..slot::MACROS + MAX_MACROS].copy_from_slice(&inputs.macros);
    let axes = inputs.axes[field_index(field)];
    env[slot::AXIS_X] = axes[0];
    env[slot::AXIS_Y] = axes[1];
}

/// What a chain's mappings read: the instrument's macro values and each
/// field's axes (x, y in 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainInputs {
    pub macros: [f64; MAX_MACROS],
    /// Attitude, then environment.
    pub axes: [[f64; 2]; 2],
}
impl ChainInputs {
    pub fn axes(&self, field: Field) -> [f64; 2] {
        self.axes[field_index(field)]
    }
}

/// A validated, compiled chain: one or both fields.
#[derive(Clone, Debug)]
pub struct CompiledChain {
    pub(crate) rack: bool,
    blocks: Vec<ChainBlock>,
    params: Vec<ChainParameter>,
    fields: Vec<FieldInfo>,
    macros: [f64; MAX_MACROS],
    seed: u64,
    cost: u32,
}

/// Why a chain could not be prepared for a running host.
#[derive(Clone, Debug, PartialEq)]
pub enum PrepareError {
    Impulse { path: String, reason: String },
    Chain(ChainError),
}
impl std::fmt::Display for PrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Impulse { path, reason } => write!(f, "impulse '{path}': {reason}"),
            Self::Chain(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for PrepareError {}

/// One parameter as a control shows it: description plus live value.
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterState {
    pub id: String,
    pub index: usize,
    pub field: Field,
    pub block_id: String,
    pub block_type: &'static str,
    pub band: Option<usize>,
    pub name: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    /// The mapped value at the default axes and macros.
    pub default: f64,
    pub smoothing: f64,
    /// The value the chain runs at now.
    pub value: f64,
    /// Follows the axes or macros.
    pub mapped: bool,
    /// Set directly; ignores its mapping until reset.
    pub overridden: bool,
}

impl CompiledChain {
    pub fn blocks(&self) -> &[ChainBlock] {
        &self.blocks
    }
    pub fn fields(&self) -> &[FieldInfo] {
        &self.fields
    }
    pub fn field(&self, field: Field) -> Option<&FieldInfo> {
        self.fields.iter().find(|f| f.field == field)
    }
    pub fn parameters(&self) -> &[ChainParameter] {
        &self.params
    }
    pub fn parameter(&self, id: &str) -> Option<&ChainParameter> {
        self.params.iter().find(|p| p.id == id)
    }
    /// The chain's cost in [`bus_cost`] units (rounded up).
    pub fn cost(&self) -> u32 {
        self.cost
    }
    pub fn seed(&self) -> u64 {
        self.seed
    }
    /// Whether the chain has its own environment (it then skips the song
    /// environment).
    pub fn has_environment(&self) -> bool {
        self.field(Field::Environment).is_some()
    }
    /// The axes and macros at their defaults.
    pub fn default_inputs(&self) -> ChainInputs {
        let mut axes = [[0.5; 2]; 2];
        for f in &self.fields {
            axes[field_index(f.field)] = f.axes;
        }
        ChainInputs {
            macros: self.macros,
            axes,
        }
    }
    /// The track a keyed block listens to, if any.
    pub fn key_track(&self) -> Option<usize> {
        self.blocks.iter().find_map(|b| match b.kind.key() {
            Some(KeySource::Track(n)) => Some(n),
            _ => None,
        })
    }
    /// Files the host must resolve.
    pub fn impulse_paths(&self) -> Vec<&str> {
        self.blocks
            .iter()
            .filter_map(|b| match &b.impulse {
                Some(ImpulseSource::Path(p)) => Some(p.as_str()),
                _ => None,
            })
            .collect()
    }
    /// Every parameter's value at `inputs` (no overrides).
    pub fn values(&self, rate: f64, inputs: &ChainInputs) -> Vec<f64> {
        self.params
            .iter()
            .map(|p| p.evaluate(rate, inputs))
            .collect()
    }
    /// The chain as note-dsp data at `rate`, its parameters at `values`
    /// (one per parameter, e.g. [`ChainControls::values`]).
    pub fn spec(
        &self,
        values: &[f64],
        resolver: &dyn ImpulseResolver,
    ) -> std::result::Result<ChainSpec, PrepareError> {
        let mut blocks = Vec::with_capacity(self.blocks.len());
        for b in &self.blocks {
            let kind = match (&b.kind, &b.impulse) {
                (Kind::Impulse { .. }, Some(ImpulseSource::Path(path))) => Kind::Impulse {
                    impulse: Arc::new(resolver.load(path).map_err(|reason| {
                        PrepareError::Impulse {
                            path: path.clone(),
                            reason,
                        }
                    })?),
                },
                (Kind::Impulse { .. }, Some(ImpulseSource::Inline(data))) => Kind::Impulse {
                    impulse: data.clone(),
                },
                (kind, _) => kind.clone(),
            };
            blocks.push(BlockSpec {
                kind,
                field: b.field,
                values: values[b.first..b.first + b.count].to_vec(),
            });
        }
        Ok(ChainSpec {
            blocks,
            seed: self.seed,
        })
    }
    /// Prepare a running chain at `rate` with the parameters at `inputs`
    /// (ordinary thread: allocates).
    pub fn prepare(
        &self,
        rate: f64,
        inputs: &ChainInputs,
        resolver: &dyn ImpulseResolver,
    ) -> std::result::Result<Box<Chain>, PrepareError> {
        self.prepare_values(rate, &self.values(rate, inputs), resolver)
    }
    /// [`Self::prepare`] at explicit values.
    pub fn prepare_values(
        &self,
        rate: f64,
        values: &[f64],
        resolver: &dyn ImpulseResolver,
    ) -> std::result::Result<Box<Chain>, PrepareError> {
        let spec = self.spec(values, resolver)?;
        let chain = if self.rack {
            Chain::prepare_rack(&spec, rate)
        } else {
            Chain::prepare(&spec, rate)
        };
        chain.map(Box::new).map_err(PrepareError::Chain)
    }
}

/// The live control state of one chain (ordinary thread): axes, macros and
/// per-parameter overrides. Changes are sent as [`ParamSet`] batches.
#[derive(Clone, Debug)]
pub struct ChainControls {
    rate: f64,
    inputs: ChainInputs,
    overrides: Vec<Option<f64>>,
    values: Vec<f64>,
    sent: Vec<f64>,
}
impl ChainControls {
    /// Controls at the chain's defaults; the running chain was prepared
    /// with [`Self::values`].
    pub fn new(chain: &CompiledChain, rate: f64) -> Self {
        let inputs = chain.default_inputs();
        let values = chain.values(rate, &inputs);
        Self {
            rate,
            inputs,
            overrides: vec![None; values.len()],
            sent: values.clone(),
            values,
        }
    }
    pub fn inputs(&self) -> ChainInputs {
        self.inputs
    }
    pub fn values(&self) -> &[f64] {
        &self.values
    }
    fn refresh(&mut self, chain: &CompiledChain) {
        for (i, p) in chain.params.iter().enumerate() {
            self.values[i] = match self.overrides[i] {
                Some(v) => v,
                None => p.evaluate(self.rate, &self.inputs),
            };
        }
    }
    /// Move a field's 2D control (each axis clamped to 0..1).
    pub fn set_axes(&mut self, chain: &CompiledChain, field: Field, x: f64, y: f64) {
        self.inputs.axes[field_index(field)] = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
        self.refresh(chain);
    }
    /// Set the instrument's macro values (as the voice's controls hold
    /// them).
    pub fn set_macros(&mut self, chain: &CompiledChain, macros: [f64; MAX_MACROS]) {
        self.inputs.macros = macros;
        self.refresh(chain);
    }
    /// Set a parameter directly by id: it overrides its mapping until
    /// [`Self::reset_parameter`]. Clamped to its range.
    pub fn set_parameter(
        &mut self,
        chain: &CompiledChain,
        id: &str,
        value: f64,
    ) -> std::result::Result<f64, String> {
        let p = chain
            .parameter(id)
            .ok_or_else(|| format!("no chain parameter '{id}'"))?;
        if !value.is_finite() {
            return Err(format!("{id}: value is not finite"));
        }
        let v = value.clamp(p.min, p.max);
        self.overrides[p.index] = Some(v);
        self.values[p.index] = v;
        Ok(v)
    }
    /// Give a parameter back to its mapping.
    pub fn reset_parameter(
        &mut self,
        chain: &CompiledChain,
        id: &str,
    ) -> std::result::Result<(), String> {
        let p = chain
            .parameter(id)
            .ok_or_else(|| format!("no chain parameter '{id}'"))?;
        self.overrides[p.index] = None;
        self.values[p.index] = p.evaluate(self.rate, &self.inputs);
        Ok(())
    }
    /// Clear every override.
    pub fn reset_all(&mut self, chain: &CompiledChain) {
        self.overrides.fill(None);
        self.refresh(chain);
    }
    /// Every parameter with its description and live value.
    pub fn describe(&self, chain: &CompiledChain) -> Vec<ParameterState> {
        let defaults = chain.values(self.rate, &chain.default_inputs());
        chain
            .params
            .iter()
            .map(|p| {
                let block = &chain.blocks[p.block];
                ParameterState {
                    id: p.id.clone(),
                    index: p.index,
                    field: p.field,
                    block_id: block.id.clone(),
                    block_type: block.kind_name,
                    band: p.band,
                    name: p.name,
                    unit: p.unit,
                    min: p.min,
                    max: p.max,
                    default: defaults[p.index],
                    smoothing: p.smoothing,
                    value: self.values[p.index],
                    mapped: p.mapped(),
                    overridden: self.overrides[p.index].is_some(),
                }
            })
            .collect()
    }
    /// Emit the values that changed since the last call as batches (the
    /// running chain glides to them). Returns how many changed.
    pub fn take_updates(&mut self, mut emit: impl FnMut(ParamSet)) -> usize {
        let mut set = ParamSet::default();
        let mut count = 0;
        for i in 0..self.values.len() {
            if self.values[i] != self.sent[i] {
                self.sent[i] = self.values[i];
                set.push(i, self.values[i]);
                count += 1;
                if set.is_full() {
                    emit(set);
                    set = ParamSet::default();
                }
            }
        }
        if !set.is_empty() {
            emit(set);
        }
        count
    }
}

fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn field_of(name: &str) -> Option<Field> {
    match name {
        "attitude" => Some(Field::Attitude),
        "environment" => Some(Field::Environment),
        _ => None,
    }
}

/// Parses blocks of one or two fields into a [`CompiledChain`].
pub(crate) struct Builder<'a> {
    named: Vec<(String, usize)>,
    macros: &'a [compile::MacroSpec],
    blocks: Vec<ChainBlock>,
    params: Vec<ChainParameter>,
    fields: Vec<FieldInfo>,
    hundredths: u32,
    /// The parameter id prefix while the body is parsed (`body`), or a
    /// rack's (`rack`).
    prefix: Option<&'static str>,
    /// A strip's rack (`crate::rack`): every block in its home field,
    /// plain numbers only, no keys but its own input, no impulse files.
    rack: bool,
}
impl<'a> Builder<'a> {
    pub(crate) fn new(named: &[(String, usize)], macros: &'a [compile::MacroSpec]) -> Self {
        let mut all: Vec<(String, usize)> =
            AXES.iter().map(|(n, s)| ((*n).to_string(), *s)).collect();
        // Chain mappings may read macros (not hidden values: those are
        // per-note variation data).
        all.extend(
            named
                .iter()
                .filter(|(_, s)| (slot::MACROS..slot::MACROS + MAX_MACROS).contains(s))
                .cloned(),
        );
        Self {
            named: all,
            macros,
            blocks: Vec::new(),
            params: Vec::new(),
            fields: Vec::new(),
            hundredths: 0,
            prefix: None,
            rack: false,
        }
    }
    /// A rack's units (`crate::rack`): one list of blocks, each in its
    /// home field, ids unique over the rack, parameter ids
    /// `rack.<unit id>.<name>`.
    pub(crate) fn rack_units(&mut self, node: Node) -> Result<()> {
        let items = node.array()?;
        if items.len() > MAX_BLOCKS {
            return Err(node.error(
                ErrorKind::Range,
                format!("a rack holds at most {MAX_BLOCKS} units"),
            ));
        }
        self.prefix = Some("rack");
        self.rack = true;
        let result = items
            .iter()
            .try_for_each(|item| self.block(Field::Attitude, item.node(), 0));
        self.prefix = None;
        self.rack = false;
        result
    }
    /// The instrument's own processing, `body: {description?, chain}`: the
    /// first blocks on its bus, after the bus head and before the attitude
    /// (an organ's amp and rotating cabinet, its live drawbars). It is
    /// part of the instrument, not a field: a character never replaces it
    /// and no field lists it. Its blocks take the attitude's block types;
    /// their parameter ids are `body.<block>.<name>`; they read the macros.
    pub(crate) fn body(&mut self, node: Node) -> Result<()> {
        let obj = node.object(&["description", "chain"])?;
        if let Some(d) = obj.get("description") {
            compile::text(d.node(), MAX_DESCRIPTION)?;
        }
        let chain = obj.req("chain")?;
        let items = chain.node().array()?;
        if self.blocks.len() + items.len() > MAX_BLOCKS {
            return Err(chain.node().error(
                ErrorKind::Range,
                format!("a bus chain holds at most {MAX_BLOCKS} blocks"),
            ));
        }
        let start = self.blocks.len();
        self.prefix = Some("body");
        let result = items
            .iter()
            .try_for_each(|item| self.block(Field::Attitude, item.node(), start));
        self.prefix = None;
        result
    }
    /// A field section: `{name?, description?, words?, character?, axes?,
    /// chain}`.
    pub(crate) fn section(&mut self, field: Field, node: Node) -> Result<()> {
        let obj = node.object(&["name", "description", "words", "character", "axes", "chain"])?;
        let (name, description, words) = human(&obj)?;
        let character = match obj.get("character") {
            Some(n) => Some(character_id(n.node())?),
            None => None,
        };
        let axes = axes(&obj)?;
        self.chain(
            field,
            obj.req("chain")?.node(),
            name,
            description,
            words,
            character,
            axes,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn chain(
        &mut self,
        field: Field,
        node: Node,
        name: Option<String>,
        description: String,
        words: Vec<String>,
        character: Option<String>,
        axes: [f64; 2],
    ) -> Result<()> {
        let items = node.array()?;
        let start = self.blocks.len();
        if start + items.len() > MAX_BLOCKS {
            return Err(node.error(
                ErrorKind::Range,
                format!("a bus chain holds at most {MAX_BLOCKS} blocks"),
            ));
        }
        for item in &items {
            self.block(field, item.node(), start)?;
        }
        self.fields.push(FieldInfo {
            field,
            name,
            description,
            words,
            character,
            axes,
            blocks: start..self.blocks.len(),
        });
        Ok(())
    }
    fn block(&mut self, field: Field, node: Node, field_start: usize) -> Result<()> {
        let map = node.map()?;
        let type_node = map.req("type")?;
        let type_name = type_node.node().choice(&CHAIN_TYPES).map_err(|e| {
            DefinitionError::new(
                ErrorKind::Unsupported,
                e.path,
                format!("{} (chain blocks: {})", e.message, CHAIN_TYPES.join(", ")),
            )
        })?;
        let type_name: &'static str = CHAIN_TYPES.iter().find(|t| **t == type_name).unwrap();
        // Options and the kind.
        let mut allowed: Vec<&str> = vec!["type", "id"];
        let mut impulse = None;
        let kind = match type_name {
            "eq" => {
                allowed.push("bands");
                let bands = self.bands(&map, |b| {
                    let o = b.map()?;
                    let shape = match o.req("shape")?.node().choice(&EQ_SHAPES)? {
                        "highpass" => EqShape::Highpass,
                        "lowpass" => EqShape::Lowpass,
                        "low_shelf" => EqShape::LowShelf,
                        "high_shelf" => EqShape::HighShelf,
                        "peak" => EqShape::Peak,
                        _ => EqShape::Bandpass,
                    };
                    let slope = match o.get("slope") {
                        Some(s) => {
                            if !matches!(shape, EqShape::Highpass | EqShape::Lowpass) {
                                return Err(s.node().error(
                                    ErrorKind::UnknownField,
                                    "only high-pass and low-pass bands have a slope",
                                ));
                            }
                            match s.node().integer(12, 24)? {
                                12 => 12,
                                24 => 24,
                                _ => {
                                    return Err(s.node().error(
                                        ErrorKind::Range,
                                        "slope is 12 or 24 (dB per octave)",
                                    ))
                                }
                            }
                        }
                        None => 12,
                    };
                    Ok(EqBand { shape, slope })
                })?;
                Kind::Eq { bands }
            }
            "dynamic_eq" => {
                allowed.extend(["bands", "key"]);
                let key = key(&map)?;
                let bands = self.bands(&map, |b| {
                    let o = b.map()?;
                    let shape = match o.req("shape")?.node().choice(&DYNAMIC_SHAPES)? {
                        "peak" => DynamicShape::Peak,
                        "low_shelf" => DynamicShape::LowShelf,
                        _ => DynamicShape::HighShelf,
                    };
                    let mode = match o.get("mode") {
                        Some(m) if m.node().choice(&DYNAMIC_MODES)? == "expand" => {
                            DynamicMode::Expand
                        }
                        _ => DynamicMode::Compress,
                    };
                    Ok(DynamicBand { shape, mode })
                })?;
                Kind::DynamicEq { key, bands }
            }
            "compressor" => {
                allowed.extend(["key", "detector"]);
                if map.get("preset").is_some() {
                    return Err(node.error(
                        ErrorKind::Unsupported,
                        "a preset compressor belongs in the instrument's bus head; a chain \
                         compressor takes threshold_db, ratio, knee_db, attack, release ...",
                    ));
                }
                let detector = match map.get("detector") {
                    Some(d) if d.node().choice(&DETECTORS)? == "rms" => Detector::Rms,
                    _ => Detector::Peak,
                };
                Kind::Compressor {
                    key: key(&map)?,
                    detector,
                }
            }
            "saturation" => {
                allowed.extend(["curve", "oversampling"]);
                let curve = match map.get("curve") {
                    Some(c) => match c.node().choice(&SATURATION_CURVES)? {
                        "tape" => SaturationCurve::Tape,
                        "tube" => SaturationCurve::Tube,
                        _ => SaturationCurve::Transformer,
                    },
                    None => SaturationCurve::Tape,
                };
                let oversampling = match map.get("oversampling") {
                    Some(o) => {
                        let v = o.node().integer(1, 4)?;
                        if v == 3 {
                            return Err(o
                                .node()
                                .error(ErrorKind::Range, "oversampling is 1, 2 or 4"));
                        }
                        v as u32
                    }
                    None => 2,
                };
                Kind::Saturation {
                    curve,
                    oversampling,
                }
            }
            "limiter" => Kind::Limiter,
            "tape" => Kind::Tape,
            "noise_floor" => Kind::NoiseFloor,
            "reverb" => {
                allowed.extend(["algorithm", "impulse"]);
                let impulse_algorithm = match map.get("algorithm") {
                    Some(a) => a.node().choice(&REVERB_ALGORITHMS)? == "impulse",
                    None => false,
                };
                if impulse_algorithm {
                    let source = impulse_source(map.req("impulse")?.node())?;
                    let kind = Kind::Impulse {
                        impulse: match &source {
                            ImpulseSource::Inline(data) => data.clone(),
                            ImpulseSource::Path(_) => Arc::new(ImpulseData {
                                rate: 48000.0,
                                left: vec![1.0],
                                right: None,
                            }),
                        },
                    };
                    impulse = Some(source);
                    kind
                } else {
                    if let Some(i) = map.get("impulse") {
                        return Err(i.node().error(
                            ErrorKind::UnknownField,
                            "an impulse response needs \"algorithm\": \"impulse\"",
                        ));
                    }
                    Kind::Reverb
                }
            }
            "delay" => Kind::Delay,
            "chorus" => Kind::Chorus {
                mode: ChorusMode::Chorus,
            },
            "ensemble" => Kind::Chorus {
                mode: ChorusMode::Ensemble,
            },
            "width" => Kind::Width,
            "tremolo" => Kind::Tremolo,
            "transient" => Kind::Transient,
            "scanner" => Kind::Scanner,
            "plate" => Kind::Plate,
            "phaser" => {
                allowed.push("stages");
                let stages = match map.get("stages") {
                    Some(n) => {
                        let v = n.node().integer(4, 8)? as u8;
                        if !PHASER_STAGES.contains(&v) {
                            return Err(n
                                .node()
                                .error(ErrorKind::Range, "a phaser has 4, 6 or 8 stages"));
                        }
                        v
                    }
                    None => 4,
                };
                Kind::Phaser { stages }
            }
            "crush" => {
                allowed.push("filter");
                let filter = match map.get("filter") {
                    Some(n) => n.node().choice(&CRUSH_FILTERS)? == "sampler",
                    None => false,
                };
                Kind::Crush { filter }
            }
            "amp" => {
                allowed.push("cabinet");
                let cabinet = match map.get("cabinet") {
                    Some(n) => match n.node().choice(&CABINETS)? {
                        "suitcase" => Cabinet::Suitcase,
                        "bass" => Cabinet::Bass,
                        "none" => Cabinet::None,
                        _ => Cabinet::Combo,
                    },
                    None => Cabinet::Combo,
                };
                Kind::Amp { cabinet }
            }
            "spring" => {
                allowed.push("springs");
                let springs = match map.get("springs") {
                    Some(n) => n.node().integer(2, 3)? as u8,
                    None => 2,
                };
                Kind::Spring { springs }
            }
            "flanger" => {
                allowed.push("through_zero");
                let through_zero = match map.get("through_zero") {
                    Some(n) => n.node().boolean()?,
                    None => false,
                };
                Kind::Flanger { through_zero }
            }
            "envelope_filter" => {
                allowed.push("shape");
                Kind::EnvelopeFilter {
                    shape: match map.get("shape") {
                        Some(n) if n.node().choice(&ENVELOPE_SHAPES)? == "bandpass" => {
                            EnvelopeShape::Bandpass
                        }
                        _ => EnvelopeShape::Lowpass,
                    },
                }
            }
            "rotary" => Kind::Rotary,
            "motion" => Kind::Motion,
            "drawbars" => Kind::Drawbars,
            "motor" => Kind::Motor,
            "soundboard" => Kind::Soundboard,
            "string_resonance" => {
                allowed.extend(["lowest", "highest", "step"]);
                let (low, high) = RESONANCE_KEYS;
                let key = |name: &str, default: u8| -> Result<u8> {
                    Ok(match map.get(name) {
                        Some(n) => n.node().integer(u64::from(low), u64::from(high))? as u8,
                        None => default,
                    })
                };
                let lowest = key("lowest", RESONANCE_DEFAULT_KEYS.0)?;
                let highest = key("highest", RESONANCE_DEFAULT_KEYS.1)?;
                let step = match map.get("step") {
                    Some(n) => n.node().integer(1, 2)? as u8,
                    None => 1,
                };
                if highest < lowest {
                    return Err(node.error(
                        ErrorKind::Range,
                        format!("highest ({highest}) is below lowest ({lowest})"),
                    ));
                }
                if resonance_strings(lowest, highest, step).is_none() {
                    return Err(node.error(
                        ErrorKind::Range,
                        format!(
                            "a string resonance holds at most {MAX_RESONANCE_STRINGS} strings: \
                             keys {lowest}..={highest} every {step} make {}",
                            (highest - lowest) / step + 1
                        ),
                    ));
                }
                Kind::StringResonance {
                    lowest,
                    highest,
                    step,
                }
            }
            _ => Kind::Gain,
        };
        let field = if self.rack {
            if let Some(KeySource::Track(_) | KeySource::Notes | KeySource::Beat) = kind.key() {
                return Err(node.error(
                    ErrorKind::Unsupported,
                    "a rack unit listens only to its own input (no key)",
                ));
            }
            if impulse.is_some() {
                return Err(node.error(
                    ErrorKind::Unsupported,
                    "a rack's reverb is the algorithmic one (no impulse files)",
                ));
            }
            kind.fields()[0]
        } else {
            field
        };
        if !kind.fields().contains(&field) {
            let home = kind.fields()[0].name();
            return Err(type_node.node().error(
                ErrorKind::Unsupported,
                format!(
                    "{type_name} belongs in the {home} ({}), not the {}",
                    if home == "environment" {
                        "where it lives"
                    } else {
                        "how it is treated"
                    },
                    field.name()
                ),
            ));
        }
        // The block's id.
        let id = match map.get("id") {
            Some(n) => {
                let id = compile::ident(n.node(), "block id", 24)?;
                if self.blocks[field_start..].iter().any(|b| b.id == id) {
                    return Err(n.node().error(
                        ErrorKind::Duplicate,
                        format!("block id '{id}' is used twice in the {}", field.name()),
                    ));
                }
                id
            }
            None => {
                let base = type_name.to_string();
                let mut id = base.clone();
                let mut n = 2;
                while self.blocks[field_start..].iter().any(|b| b.id == id) {
                    id = format!("{base}_{n}");
                    n += 1;
                }
                id
            }
        };
        // Parameters.
        let params = kind.params();
        let plain: Vec<&'static str> = params
            .iter()
            .filter(|p| p.band.is_none())
            .map(|p| p.param.name)
            .collect();
        allowed.extend(plain.iter().copied());
        node.object(&allowed)?;
        let first = self.params.len();
        let bands_node = map.get("bands");
        let bands = match &bands_node {
            Some(b) => Some(b.node().array()?),
            None => None,
        };
        for (i, p) in params.iter().enumerate() {
            let (source, id_text) = match p.band {
                None => (
                    map.get(p.param.name),
                    format!(
                        "{}.{}.{}",
                        self.prefix.unwrap_or(field.name()),
                        id,
                        p.param.name
                    ),
                ),
                Some(b) => {
                    let band = &bands.as_ref().unwrap()[b];
                    let o = band.node().map()?;
                    (
                        o.get(p.param.name),
                        format!(
                            "{}.{}.bands.{b}.{}",
                            self.prefix.unwrap_or(field.name()),
                            id,
                            p.param.name
                        ),
                    )
                }
            };
            let path = match (&source, p.band) {
                (Some(s), _) => s.path.clone(),
                (None, None) => format!("{}.{}", node.path(), p.param.name),
                (None, Some(b)) => format!("{}.bands[{b}].{}", node.path(), p.param.name),
            };
            let expr = match &source {
                Some(s) => self.expression(s.node(), p.param.min, p.param.max)?,
                None => Expr::constant(p.param.default),
            };
            self.params.push(ChainParameter {
                id: id_text,
                index: first + i,
                field,
                block: self.blocks.len(),
                band: p.band,
                name: p.param.name,
                unit: p.param.unit,
                min: p.param.min,
                max: p.param.max,
                smoothing: p.param.smoothing,
                path,
                expr,
            });
        }
        self.hundredths += block_cost(&kind, impulse.as_ref());
        self.blocks.push(ChainBlock {
            id,
            field,
            kind_name: type_name,
            kind,
            impulse,
            first,
            count: params.len(),
        });
        Ok(())
    }
    fn bands<T>(&self, map: &Obj, mut parse: impl FnMut(Node) -> Result<T>) -> Result<Vec<T>> {
        let node = map.req("bands")?;
        let items = node.node().array()?;
        if items.is_empty() || items.len() > MAX_BANDS {
            return Err(node
                .node()
                .error(ErrorKind::Range, format!("1-{MAX_BANDS} bands")));
        }
        items.iter().map(|b| parse(b.node())).collect()
    }
    fn expression(&self, node: Node, min: f64, max: f64) -> Result<Expr> {
        if self.rack && !node.value.is_number() {
            return Err(node.error(ErrorKind::Type, "a rack unit's values are plain numbers"));
        }
        let expr = match node.value {
            serde_json::Value::String(source) => Expr::parse(
                source,
                &Scope {
                    inputs: 1 << slot::SR,
                    named: &self.named,
                },
            )
            .map_err(|e| compile::parse_error(node, e))?,
            serde_json::Value::Number(_) => Expr::constant(node.number()?),
            _ => {
                return Err(node.error(ErrorKind::Type, "expected a number or an expression string"))
            }
        };
        if let Some(value) = expr.as_constant() {
            if !(min..=max).contains(&value) {
                return Err(node.error(
                    ErrorKind::Range,
                    format!("{value} is outside {min}..={max}"),
                ));
            }
        }
        Ok(expr)
    }
    /// Probe every mapping over the axes, macros and rates; refuse values
    /// that leave their range or are not finite.
    /// The macro settings a probe tries: the defaults, each macro at each
    /// end, and all at either end.
    fn macro_sets(&self) -> Vec<[f64; MAX_MACROS]> {
        let defaults: [f64; MAX_MACROS] =
            std::array::from_fn(|i| self.macros.get(i).map_or(0.0, |m| m.default));
        let mut macro_sets = vec![defaults];
        for (i, m) in self.macros.iter().enumerate() {
            for v in [m.min, m.max] {
                let mut set = defaults;
                set[i] = v;
                macro_sets.push(set);
            }
        }
        macro_sets.push(std::array::from_fn(|i| {
            self.macros.get(i).map_or(0.0, |m| m.min)
        }));
        macro_sets.push(std::array::from_fn(|i| {
            self.macros.get(i).map_or(0.0, |m| m.max)
        }));
        macro_sets
    }
    /// The largest value a parameter's mapping reaches over the probed
    /// axes, macros and rates.
    fn reach(&self, p: &ChainParameter) -> f64 {
        if let Some(v) = p.expr.as_constant() {
            return v;
        }
        let mut most = f64::MIN;
        for rate in PROBE_RATES {
            for macros in &self.macro_sets() {
                for x in PROBE_CORNERS {
                    for y in PROBE_CORNERS {
                        let mut env: Env = [0.0; slot::COUNT];
                        let inputs = ChainInputs {
                            macros: *macros,
                            axes: [[x, y]; 2],
                        };
                        fill(&mut env, rate, &inputs, p.field);
                        if let Ok(v) = p.expr.eval(&env) {
                            most = most.max(v);
                        }
                    }
                }
            }
        }
        most
    }
    fn probe(&self) -> Result<()> {
        let rates = PROBE_RATES;
        let macro_sets = self.macro_sets();
        let corners = PROBE_CORNERS;
        for p in &self.params {
            if p.expr.as_constant().is_some() {
                continue;
            }
            for rate in rates {
                for macros in &macro_sets {
                    for x in corners {
                        for y in corners {
                            let mut env: Env = [0.0; slot::COUNT];
                            let inputs = ChainInputs {
                                macros: *macros,
                                axes: [[x, y]; 2],
                            };
                            fill(&mut env, rate, &inputs, p.field);
                            let at = format!("x = {x}, y = {y}, sr = {rate}");
                            match p.expr.eval(&env) {
                                Ok(v) if (p.min..=p.max).contains(&v) => {}
                                Ok(v) => {
                                    return Err(DefinitionError::new(
                                        ErrorKind::Range,
                                        p.path.clone(),
                                        format!(
                                            "evaluates to {v} at {at}; {} takes {}..={} {}",
                                            p.name, p.min, p.max, p.unit
                                        ),
                                    ))
                                }
                                Err(e) => {
                                    return Err(DefinitionError::new(
                                        ErrorKind::NonFinite,
                                        p.path.clone(),
                                        format!("{e:?} at {at}"),
                                    ))
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub(crate) fn finish(
        self,
        seed_text: &str,
        budget: u32,
        path: &str,
    ) -> Result<Option<CompiledChain>> {
        if self.fields.is_empty() && self.blocks.is_empty() {
            return Ok(None);
        }
        self.probe()?;
        // One track key per chain (the mixer orders buses by it).
        let mut track = None;
        for b in &self.blocks {
            if let Some(KeySource::Track(n)) = b.kind.key() {
                if track.is_some_and(|t| t != n) {
                    return Err(DefinitionError::new(
                        ErrorKind::Unsupported,
                        path,
                        "a chain listens to at most one track key",
                    ));
                }
                track = Some(n);
            }
        }
        // An `oversampling: 2` saturation runs at 4x where its drive passes
        // 12 dB: priced at 4x when its mapping can get there.
        let mut hundredths = self.hundredths;
        for b in &self.blocks {
            if let Kind::Saturation {
                oversampling: 2, ..
            } = b.kind
            {
                let drive = self.params.iter().find(|p| p.index == b.first);
                if drive.is_some_and(|d| self.reach(d) > SATURATION_FOUR_TIMES_ABOVE_DB) {
                    hundredths += bus_cost::SATURATION_4X - bus_cost::SATURATION_2X;
                }
            }
        }
        let cost = cost::units(hundredths);
        if cost > budget {
            return Err(DefinitionError::new(
                ErrorKind::OverBudget,
                path,
                format!(
                    "bus chain cost {cost} exceeds the budget of {budget} ({} ns per bus-sample)",
                    f64::from(cost) * cost::NS_PER_UNIT
                ),
            ));
        }
        let macros = std::array::from_fn(|i| self.macros.get(i).map_or(0.0, |m| m.default));
        Ok(Some(CompiledChain {
            rack: false,
            blocks: self.blocks,
            params: self.params,
            fields: self.fields,
            macros,
            seed: fnv(seed_text),
            cost,
        }))
    }
}

/// The probe's rates and axis positions.
const PROBE_RATES: [f64; 4] = [44100.0, 48000.0, 96000.0, 192000.0];
const PROBE_CORNERS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// The drive (dB) above which an `oversampling: 2` saturation runs at 4x
/// (`note_dsp`'s saturation block, `FOUR_TIMES_ABOVE_DB`).
pub const SATURATION_FOUR_TIMES_ABOVE_DB: f64 = 12.0;

fn block_cost(kind: &Kind, impulse: Option<&ImpulseSource>) -> u32 {
    use bus_cost::*;
    match kind {
        Kind::Eq { bands } => {
            EQ + bands
                .iter()
                .map(|b| EQ_BAND + if b.slope == 24 { EQ_STEEP } else { 0 })
                .sum::<u32>()
        }
        Kind::DynamicEq { bands, .. } => DYNAMIC_EQ + DYNAMIC_BAND * bands.len() as u32,
        Kind::Compressor { .. } => COMPRESSOR,
        Kind::Limiter => LIMITER,
        Kind::Saturation { oversampling, .. } => match oversampling {
            1 => SATURATION_1X,
            2 => SATURATION_2X,
            _ => SATURATION_4X,
        },
        Kind::Tape => TAPE,
        Kind::NoiseFloor => NOISE_FLOOR,
        Kind::Reverb => REVERB,
        Kind::Impulse { impulse: data } => {
            // A file's length is unknown until loaded: price it at the
            // longest the convolver holds at 48 kHz.
            let seconds = match impulse {
                Some(ImpulseSource::Inline(_)) => data.left.len() as f64 / data.rate,
                _ => 10.0,
            };
            IMPULSE + (IMPULSE_PER_SECOND as f64 * seconds).ceil() as u32
        }
        Kind::Delay => DELAY,
        Kind::Chorus {
            mode: ChorusMode::Chorus,
        } => CHORUS,
        Kind::Chorus {
            mode: ChorusMode::Ensemble,
        } => ENSEMBLE,
        Kind::Width => WIDTH,
        Kind::Gain => GAIN,
        Kind::EnvelopeFilter { .. } => ENVELOPE_FILTER,
        Kind::Rotary => ROTARY,
        Kind::Motion => MOTION,
        Kind::Drawbars => DRAWBARS,
        Kind::Motor => MOTOR,
        Kind::Soundboard => SOUNDBOARD,
        Kind::StringResonance {
            lowest,
            highest,
            step,
        } => {
            let strings = resonance_strings(*lowest, *highest, *step).unwrap_or(0) as u32;
            STRING_RESONANCE_FIXED + STRING_RESONANCE_STRING * strings
        }
        Kind::Tremolo => TREMOLO,
        Kind::Transient => TRANSIENT,
        Kind::Scanner => SCANNER,
        Kind::Plate => PLATE,
        Kind::Phaser { stages } => PHASER + PHASER_STAGE * u32::from(stages.saturating_sub(4)),
        Kind::Amp { .. } => AMP,
        Kind::Crush { filter } => CRUSH + if *filter { CRUSH_FILTER } else { 0 },
        Kind::Spring { springs } => SPRING + if *springs == 3 { SPRING_THIRD } else { 0 },
        Kind::Flanger { through_zero } => {
            if *through_zero {
                FLANGER_THROUGH_ZERO
            } else {
                FLANGER
            }
        }
    }
}

fn key(map: &Obj) -> Result<KeySource> {
    let Some(node) = map.get("key") else {
        return Ok(KeySource::Own);
    };
    match node.value {
        serde_json::Value::String(_) => Ok(match node.node().choice(&KEY_SOURCES)? {
            "self" => KeySource::Own,
            "notes" => KeySource::Notes,
            _ => KeySource::Beat,
        }),
        serde_json::Value::Object(_) => {
            let o = node.node().object(&["track"])?;
            let n = o
                .req("track")?
                .node()
                .integer(0, MAX_KEY_TRACKS as u64 - 1)?;
            Ok(KeySource::Track(n as usize))
        }
        _ => Err(node.node().error(
            ErrorKind::Type,
            "key is \"self\", \"notes\", \"beat\" or {\"track\": n}",
        )),
    }
}

fn impulse_source(node: Node) -> Result<ImpulseSource> {
    let o = node.object(&["path", "rate", "left", "right"])?;
    if let Some(p) = o.get("path") {
        if o.get("left").is_some() || o.get("right").is_some() {
            return Err(node.error(
                ErrorKind::Type,
                "an impulse is a file path or inline samples, not both",
            ));
        }
        let path = p.node().str()?;
        if !crate::library::plain_wav_path(path) {
            return Err(p.node().error(
                ErrorKind::Type,
                format!(
                    "an impulse path is a .wav file as {}",
                    crate::library::PLAIN_PATH_RULE
                ),
            ));
        }
        return Ok(ImpulseSource::Path(path.to_string()));
    }
    let rate = number_in(o.req("rate")?.node(), 8000.0, 384000.0)?;
    let samples = |n: Node| -> Result<Vec<f32>> {
        let items = n.array()?;
        if items.is_empty() || items.len() > 2 * 384_000 {
            return Err(n.error(ErrorKind::Range, "1 to 768000 samples"));
        }
        items
            .iter()
            .map(|s| number_in(s.node(), -16.0, 16.0).map(|v| v as f32))
            .collect()
    };
    let left = samples(o.req("left")?.node())?;
    let right = o.get("right").map(|r| samples(r.node())).transpose()?;
    if right.as_ref().is_some_and(|r| r.len() != left.len()) {
        return Err(node.error(ErrorKind::Range, "left and right have different lengths"));
    }
    Ok(ImpulseSource::Inline(Arc::new(ImpulseData {
        rate,
        left,
        right,
    })))
}

fn human(obj: &Obj) -> Result<(Option<String>, String, Vec<String>)> {
    let name = match obj.get("name") {
        Some(n) => Some(bounded(n.node(), 48)?),
        None => None,
    };
    let description = match obj.get("description") {
        Some(n) => bounded(n.node(), MAX_DESCRIPTION)?,
        None => String::new(),
    };
    let mut words = Vec::new();
    if let Some(n) = obj.get("words") {
        let items = n.node().array()?;
        if items.len() > MAX_WORDS {
            return Err(n
                .node()
                .error(ErrorKind::Range, format!("at most {MAX_WORDS} words")));
        }
        for item in &items {
            let w = item.node().str()?;
            let ok = !w.is_empty()
                && w.len() <= 24
                && w.chars()
                    .all(|c| c.is_lowercase() || c == '-' || c == ' ' || c.is_ascii_digit());
            if !ok {
                return Err(item
                    .node()
                    .error(ErrorKind::Type, "a word is 1-24 lowercase characters"));
            }
            if words.iter().any(|x: &String| x == w) {
                return Err(item
                    .node()
                    .error(ErrorKind::Duplicate, format!("'{w}' is listed twice")));
            }
            words.push(w.to_string());
        }
    }
    Ok((name, description, words))
}
fn bounded(node: Node, max: usize) -> Result<String> {
    let s = node.str()?;
    if s.chars().count() > max {
        return Err(node.error(ErrorKind::Range, format!("longer than {max} characters")));
    }
    Ok(s.to_string())
}
fn axes(obj: &Obj) -> Result<[f64; 2]> {
    match obj.get("axes") {
        Some(n) => {
            let o = n.node().object(&["x", "y"])?;
            let x = match o.get("x") {
                Some(v) => number_in(v.node(), 0.0, 1.0)?,
                None => 0.5,
            };
            let y = match o.get("y") {
                Some(v) => number_in(v.node(), 0.0, 1.0)?,
                None => 0.5,
            };
            Ok([x, y])
        }
        None => Ok([0.5, 0.5]),
    }
}
fn character_id(node: Node) -> Result<String> {
    let s = node.str()?;
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        return Err(node.error(
            ErrorKind::Type,
            "id must be 1-64 characters of a-z, 0-9, _ and -, starting with a letter",
        ));
    }
    Ok(s.to_string())
}

/// A compiled character document: one field's chain, its words and axes.
#[derive(Clone, Debug)]
pub struct CompiledCharacter {
    pub id: String,
    pub field: Field,
    chain: CompiledChain,
}
impl CompiledCharacter {
    pub fn chain(&self) -> &CompiledChain {
        &self.chain
    }
    pub fn info(&self) -> &FieldInfo {
        &self.chain.fields[0]
    }
    /// A running chain for a song environment or a track (ordinary
    /// thread).
    pub fn prepare(
        &self,
        rate: f64,
        axes: [f64; 2],
        resolver: &dyn ImpulseResolver,
    ) -> std::result::Result<Box<Chain>, PrepareError> {
        let mut inputs = self.chain.default_inputs();
        inputs.axes[field_index(self.field)] = axes;
        self.chain.prepare(rate, &inputs, resolver)
    }
}

const CHARACTER_ROOT: [&str; 10] = [
    "format",
    "field",
    "id",
    "name",
    "description",
    "words",
    "axes",
    "chain",
    "author",
    "license",
];

/// Parse and validate a `note.character/1` document.
pub fn compile_character(json: &str) -> Result<CompiledCharacter> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| DefinitionError::new(ErrorKind::Json, "$", format!("not valid JSON: {e}")))?;
    compile_character_value(&value)
}
pub fn compile_character_value(value: &serde_json::Value) -> Result<CompiledCharacter> {
    let root = Node::root(value);
    let format = value
        .as_object()
        .ok_or_else(|| root.error(ErrorKind::Type, "expected an object"))?
        .get("format")
        .and_then(|f| f.as_str());
    if format != Some(CHARACTER_FORMAT) {
        return Err(DefinitionError::new(
            ErrorKind::Format,
            "$.format",
            format!("expected '{CHARACTER_FORMAT}'"),
        ));
    }
    let obj = root.object(&CHARACTER_ROOT)?;
    let field_node = obj.req("field")?;
    let field = field_of(field_node.node().choice(&["attitude", "environment"])?).unwrap();
    let id = character_id(obj.req("id")?.node())?;
    let (name, description, words) = human(&obj)?;
    if name.is_none() {
        return Err(obj.error(ErrorKind::Missing, "a character needs a name"));
    }
    if description.is_empty() {
        return Err(obj.error(ErrorKind::Missing, "a character needs a short description"));
    }
    if words.is_empty() {
        return Err(obj.error(ErrorKind::Missing, "a character needs a few words"));
    }
    for key in ["author", "license"] {
        if let Some(n) = obj.get(key) {
            bounded(n.node(), 120)?;
        }
    }
    let axes = axes(&obj)?;
    let mut builder = Builder::new(&[], &[]);
    builder.chain(
        field,
        obj.req("chain")?.node(),
        name,
        description,
        words,
        Some(id.clone()),
        axes,
    )?;
    let chain = builder
        .finish(&id, bus_cost::MAX_BUS, "$.chain")?
        .expect("one field");
    Ok(CompiledCharacter { id, field, chain })
}

/// An audio track's sound (desktop audio tracks): `{"attitude": section?,
/// "environment": section?}` with the same sections a definition has. The
/// chain runs on the track's audio-input bus; with an environment section
/// the track has its own environment, otherwise it plays into the shared
/// song environment. `None` when neither section is present.
pub fn compile_track_sound(value: &serde_json::Value) -> Result<Option<CompiledChain>> {
    compile_track_sound_for(value, None)
}
/// [`compile_track_sound`] for a slot that plays `instrument`'s voices (a
/// MIDI track with a sound): the slot stands for the instrument's own bus
/// chain, so the instrument's `body` (an organ's amp and cabinet) comes
/// first, ahead of the chosen fields, as in the definition. The body reads
/// the instrument's macros (`ChainControls::set_macros`). Without a field
/// there is no chain (`None`), body or not: a track without a sound plays
/// as it always has.
pub fn compile_track_sound_for(
    value: &serde_json::Value,
    instrument: Option<&crate::CompiledInstrument>,
) -> Result<Option<CompiledChain>> {
    let root = Node::root(value).object(&["attitude", "environment"])?;
    if FIELDS.iter().all(|f| root.get(f.name()).is_none()) {
        return Ok(None);
    }
    let named = instrument.map_or_else(Vec::new, |i| i.macro_slots());
    let macros = instrument.map_or(&[][..], |i| i.macros());
    let mut builder = Builder::new(&named, macros);
    if let Some(body) = instrument.and_then(|i| i.body()) {
        let body = crate::json::Owned {
            value: body,
            path: "$.body".to_owned(),
        };
        builder.body(body.node())?;
    }
    for field in FIELDS {
        if let Some(section) = root.get(field.name()) {
            builder.section(field, section.node())?;
        }
    }
    builder.finish("audio-track", bus_cost::MAX_BUS, "$")
}
/// A definition section from a character document (its chain, axes and
/// words), for [`compile_track_sound`].
pub fn character_section(character: &serde_json::Value) -> Option<serde_json::Value> {
    let mut section = serde_json::Map::new();
    for key in ["name", "description", "words", "axes", "chain"] {
        if let Some(v) = character.get(key) {
            section.insert(key.into(), v.clone());
        }
    }
    section.insert("character".into(), character.get("id")?.clone());
    Some(serde_json::Value::Object(section))
}

/// How a character joins a definition's field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyMode {
    /// The character becomes the field (name, words, axes, chain).
    Replace,
    /// Its blocks follow the field's own; the field keeps its name and
    /// axes and gains the character's words.
    Append,
}

/// Apply a character document to a definition: its field (attitude or
/// environment) only, so the other field stays as it was. Returns the new
/// definition JSON, already validated and compiled once.
pub fn apply_character(definition: &str, character: &str, mode: ApplyMode) -> Result<String> {
    let mut def: serde_json::Value = serde_json::from_str(definition).map_err(|e| {
        DefinitionError::new(
            ErrorKind::Json,
            "$",
            format!("definition is not valid JSON: {e}"),
        )
    })?;
    let doc: serde_json::Value = serde_json::from_str(character).map_err(|e| {
        DefinitionError::new(
            ErrorKind::Json,
            "$",
            format!("character is not valid JSON: {e}"),
        )
    })?;
    let compiled = compile_character_value(&doc)?;
    let field = compiled.field.name();
    let root = def
        .as_object_mut()
        .ok_or_else(|| DefinitionError::new(ErrorKind::Type, "$", "a definition is an object"))?;
    let chain = doc["chain"].clone();
    let section = match (mode, root.get(field)) {
        (ApplyMode::Append, Some(existing)) => {
            let mut section = existing.clone();
            let obj = section.as_object_mut().ok_or_else(|| {
                DefinitionError::new(ErrorKind::Type, format!("$.{field}"), "expected an object")
            })?;
            let blocks = obj
                .get_mut("chain")
                .and_then(|c| c.as_array_mut())
                .ok_or_else(|| {
                    DefinitionError::new(
                        ErrorKind::Missing,
                        format!("$.{field}.chain"),
                        "required field 'chain' is missing",
                    )
                })?;
            // Appended blocks keep their ids unless the field already has
            // them (then `id_2`, `id_3` ...).
            let mut taken: Vec<String> = blocks
                .iter()
                .filter_map(|b| {
                    b.get("id")
                        .or_else(|| b.get("type"))
                        .and_then(|v| v.as_str())
                        .map(String::from)
                })
                .collect();
            for block in chain.as_array().unwrap() {
                let mut block = block.clone();
                if let Some(id) = block.get("id").and_then(|v| v.as_str()).map(String::from) {
                    let mut unique = id.clone();
                    let mut n = 2;
                    while taken.contains(&unique) {
                        unique = format!("{id}_{n}");
                        n += 1;
                    }
                    block["id"] = serde_json::Value::String(unique.clone());
                    taken.push(unique);
                }
                blocks.push(block);
            }
            let mut words: Vec<serde_json::Value> = obj
                .get("words")
                .and_then(|w| w.as_array())
                .cloned()
                .unwrap_or_default();
            for w in doc["words"].as_array().unwrap() {
                if !words.contains(w) && words.len() < MAX_WORDS {
                    words.push(w.clone());
                }
            }
            obj.insert("words".into(), serde_json::Value::Array(words));
            section
        }
        _ => {
            let mut s = serde_json::Map::new();
            s.insert("name".into(), doc["name"].clone());
            s.insert("description".into(), doc["description"].clone());
            s.insert("words".into(), doc["words"].clone());
            s.insert("character".into(), doc["id"].clone());
            if let Some(a) = doc.get("axes") {
                s.insert("axes".into(), a.clone());
            }
            s.insert("chain".into(), chain);
            serde_json::Value::Object(s)
        }
    };
    root.insert(field.into(), section);
    compile::compile_value(&def)?;
    Ok(serde_json::to_string_pretty(&def).expect("JSON value"))
}

/// The signature characters this crate ships.
pub const CHARACTERS: [(&str, &str); 25] = [
    (
        "worn-cassette",
        include_str!("../characters/worn-cassette.json"),
    ),
    (
        "dusty-vinyl",
        include_str!("../characters/dusty-vinyl.json"),
    ),
    (
        "warm-tube-studio",
        include_str!("../characters/warm-tube-studio.json"),
    ),
    (
        "lofi-sampler-pump",
        include_str!("../characters/lofi-sampler-pump.json"),
    ),
    (
        "clean-studio",
        include_str!("../characters/clean-studio.json"),
    ),
    (
        "make-room-for-the-voice",
        include_str!("../characters/make-room-for-the-voice.json"),
    ),
    (
        "seventies-plate",
        include_str!("../characters/seventies-plate.json"),
    ),
    (
        "small-wood-room",
        include_str!("../characters/small-wood-room.json"),
    ),
    ("big-hall", include_str!("../characters/big-hall.json")),
    (
        "close-and-dry",
        include_str!("../characters/close-and-dry.json"),
    ),
    ("cathedral", include_str!("../characters/cathedral.json")),
    (
        "intimate-vocal",
        include_str!("../characters/intimate-vocal.json"),
    ),
    (
        "soul-vocal-70s",
        include_str!("../characters/soul-vocal-70s.json"),
    ),
    (
        "modern-pop-vocal",
        include_str!("../characters/modern-pop-vocal.json"),
    ),
    ("lofi-vocal", include_str!("../characters/lofi-vocal.json")),
    (
        "radio-vocal",
        include_str!("../characters/radio-vocal.json"),
    ),
    (
        "vocal-plate",
        include_str!("../characters/vocal-plate.json"),
    ),
    ("slap-room", include_str!("../characters/slap-room.json")),
    (
        "basement-tape-4track",
        include_str!("../characters/basement-tape-4track.json"),
    ),
    (
        "sunday-morning-soul",
        include_str!("../characters/sunday-morning-soul.json"),
    ),
    (
        "dusty-boom-bap",
        include_str!("../characters/dusty-boom-bap.json"),
    ),
    (
        "night-drive-chorus",
        include_str!("../characters/night-drive-chorus.json"),
    ),
    (
        "church-hall-gospel",
        include_str!("../characters/church-hall-gospel.json"),
    ),
    (
        "phased-seventies",
        include_str!("../characters/phased-seventies.json"),
    ),
    (
        "spring-tank",
        include_str!("../characters/spring-tank.json"),
    ),
];
/// A shipped character's JSON.
pub fn character(id: &str) -> Option<&'static str> {
    CHARACTERS.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}

/// One example of each block kind with one band where it has bands: the
/// parameter tables the schema and the catalog are generated from.
fn sample_kinds() -> [(&'static str, Kind); 29] {
    [
        (
            "eq",
            Kind::Eq {
                bands: vec![EqBand {
                    shape: EqShape::Peak,
                    slope: 12,
                }],
            },
        ),
        (
            "dynamic_eq",
            Kind::DynamicEq {
                key: KeySource::Own,
                bands: vec![DynamicBand {
                    shape: DynamicShape::Peak,
                    mode: DynamicMode::Compress,
                }],
            },
        ),
        (
            "compressor",
            Kind::Compressor {
                key: KeySource::Own,
                detector: Detector::Peak,
            },
        ),
        ("limiter", Kind::Limiter),
        (
            "saturation",
            Kind::Saturation {
                curve: SaturationCurve::Tape,
                oversampling: 2,
            },
        ),
        ("tape", Kind::Tape),
        ("noise_floor", Kind::NoiseFloor),
        ("reverb", Kind::Reverb),
        (
            "impulse",
            Kind::Impulse {
                impulse: Arc::new(ImpulseData {
                    rate: 48000.0,
                    left: vec![1.0],
                    right: None,
                }),
            },
        ),
        ("delay", Kind::Delay),
        (
            "chorus",
            Kind::Chorus {
                mode: ChorusMode::Chorus,
            },
        ),
        ("width", Kind::Width),
        ("gain", Kind::Gain),
        (
            "envelope_filter",
            Kind::EnvelopeFilter {
                shape: EnvelopeShape::Lowpass,
            },
        ),
        ("rotary", Kind::Rotary),
        ("motion", Kind::Motion),
        ("drawbars", Kind::Drawbars),
        ("motor", Kind::Motor),
        ("soundboard", Kind::Soundboard),
        (
            "string_resonance",
            Kind::StringResonance {
                lowest: RESONANCE_DEFAULT_KEYS.0,
                highest: RESONANCE_DEFAULT_KEYS.1,
                step: 1,
            },
        ),
        ("tremolo", Kind::Tremolo),
        ("transient", Kind::Transient),
        ("scanner", Kind::Scanner),
        ("plate", Kind::Plate),
        ("phaser", Kind::Phaser { stages: 4 }),
        (
            "flanger",
            Kind::Flanger {
                through_zero: false,
            },
        ),
        ("spring", Kind::Spring { springs: 2 }),
        (
            "amp",
            Kind::Amp {
                cabinet: Cabinet::Combo,
            },
        ),
        ("crush", Kind::Crush { filter: false }),
    ]
}

/// The JSON Schema definitions of the chain format, generated from the
/// block parameter tables (so the schema and the engine share one
/// contract). The shipped schemas embed exactly these; a test keeps them
/// in step.
pub fn schema_defs() -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let value = |p: &note_dsp::chain::Param| -> Value {
        let unit = if p.unit.is_empty() {
            String::new()
        } else {
            format!(" {}", p.unit)
        };
        json!({
            "description": format!(
                "{}..{}{unit}, default {}. A number or an expression.",
                p.min,
                p.max,
                // Four decimals at most (Butterworth Q reads 0.7071).
                (p.default * 1e4).round() / 1e4
            ),
            "oneOf": [
                {"type": "number", "minimum": p.min, "maximum": p.max},
                {"$ref": "#/$defs/chain_expression"}
            ]
        })
    };
    let key = json!({
        "description": "Where the detector listens: \"self\", \"notes\" (this bus's note-ons), \"beat\" (the transport grid) or {\"track\": n} (track n's post-chain sound).",
        "oneOf": [
            {"enum": KEY_SOURCES},
            {"type": "object", "additionalProperties": false, "required": ["track"],
             "properties": {"track": {"type": "integer", "minimum": 0, "maximum": MAX_KEY_TRACKS - 1}}}
        ]
    });
    let mut blocks: Vec<(String, Value, &'static [Field])> = Vec::new();
    let sample_kinds = sample_kinds();
    for (name, kind) in sample_kinds {
        let mut props = Map::new();
        let types: Vec<&str> = match name {
            "chorus" => vec!["chorus", "ensemble"],
            "gain" => vec!["gain", "trim"],
            "impulse" => vec!["reverb"],
            n => vec![CHAIN_TYPES.iter().copied().find(|t| *t == n).unwrap()],
        };
        props.insert(
            "type".into(),
            if types.len() == 1 {
                json!({"const": types[0]})
            } else {
                json!({"enum": types})
            },
        );
        props.insert("id".into(), json!({"$ref": "#/$defs/name", "description": "Stable block id within its field (default: the type, then type_2 ...); parameter ids are field.id.name."}));
        let mut required = vec!["type"];
        let params = kind.params();
        let band_props: Map<String, Value> = params
            .iter()
            .filter(|p| p.band == Some(0))
            .map(|p| (p.param.name.to_string(), value(&p.param)))
            .collect();
        for p in params.iter().filter(|p| p.band.is_none()) {
            props.insert(p.param.name.into(), value(&p.param));
        }
        match name {
            "eq" => {
                let mut band = band_props.clone();
                band.insert("shape".into(), json!({"enum": EQ_SHAPES}));
                band.insert("slope".into(), json!({"enum": [12, 24], "description": "dB per octave; high- and low-pass only."}));
                props.insert("bands".into(), json!({"type": "array", "minItems": 1, "maxItems": MAX_BANDS,
                    "items": {"type": "object", "additionalProperties": false, "required": ["shape"], "properties": band}}));
                required.push("bands");
            }
            "dynamic_eq" => {
                let mut band = band_props.clone();
                band.insert("shape".into(), json!({"enum": DYNAMIC_SHAPES}));
                band.insert("mode".into(), json!({"enum": DYNAMIC_MODES}));
                props.insert("bands".into(), json!({"type": "array", "minItems": 1, "maxItems": MAX_BANDS,
                    "items": {"type": "object", "additionalProperties": false, "required": ["shape"], "properties": band}}));
                props.insert("key".into(), key.clone());
                required.push("bands");
            }
            "compressor" => {
                props.insert("key".into(), key.clone());
                props.insert("detector".into(), json!({"enum": DETECTORS}));
            }
            "saturation" => {
                props.insert("curve".into(), json!({"enum": SATURATION_CURVES}));
                props.insert("oversampling".into(), json!({"enum": [1, 2, 4]}));
            }
            "reverb" => {
                props.insert("algorithm".into(), json!({"const": "fdn"}));
            }
            "phaser" => {
                props.insert("stages".into(), json!({"enum": PHASER_STAGES, "description": "All-pass stages (default 4, the Phase 90 and Small Stone family): stages/2 notches; fixed when the chain is prepared."}));
            }
            "crush" => {
                props.insert("filter".into(), json!({"enum": CRUSH_FILTERS, "description": "none (default): the music goes to the converter as it is, and everything above half the rate folds back. sampler: a 24 dB/octave input low-pass at 0.45 of the rate, as a 12-bit sampler had (the images stay); fixed when the chain is prepared."}));
            }
            "amp" => {
                props.insert("cabinet".into(), json!({"enum": CABINETS, "description": "The speaker and box: combo (default; a 1x12 open-back combo), suitcase (a 2x12 closed electric-piano cabinet), bass (a sealed bass cabinet) or none (the line out); fixed when the chain is prepared."}));
            }
            "spring" => {
                props.insert("springs".into(), json!({"enum": SPRINGS, "description": "Springs in the tank (default 2: left and right; 3 adds a longer one shared between them); fixed when the chain is prepared."}));
            }
            "flanger" => {
                props.insert("through_zero".into(), json!({"type": "boolean", "description": "false (default): the swept deck summed with the dry sound. true: the dry sound runs delay behind on a reference deck and the swept deck, in opposite polarity, passes through it: a full null where their times meet. Fixed when the chain is prepared."}));
            }
            "envelope_filter" => {
                props.insert("shape".into(), json!({"enum": ENVELOPE_SHAPES, "description": "lowpass (default): the resonant peak rises q times above the passband; bandpass: unity gain at the center."}));
            }
            "string_resonance" => {
                let (low, high) = RESONANCE_KEYS;
                let (lowest, highest) = RESONANCE_DEFAULT_KEYS;
                props.insert("lowest".into(), json!({"type": "integer", "minimum": low, "maximum": high,
                    "description": format!("The lowest string's MIDI key (default {lowest}, E1); fixed when the chain is prepared.")}));
                props.insert("highest".into(), json!({"type": "integer", "minimum": low, "maximum": high,
                    "description": format!("The highest string's MIDI key (default {highest}, D#5), at least lowest; fixed when the chain is prepared.")}));
                props.insert("step".into(), json!({"enum": [1, 2],
                    "description": format!("A string every 1 (default) or 2 keys (half the cost); at most {MAX_RESONANCE_STRINGS} strings.")}));
            }
            "impulse" => {
                props.insert("algorithm".into(), json!({"const": "impulse"}));
                props.insert("impulse".into(), json!({
                    "description": "A relative .wav path the host resolves in the instrument's folder, or inline samples.",
                    "oneOf": [
                        {"type": "object", "additionalProperties": false, "required": ["path"],
                         "properties": {"path": {"type": "string", "maxLength": crate::library::MAX_PATH, "pattern": crate::library::PATH_PATTERN,
                                                "description": "Relative path of the WAV file in the instrument's folder: plain names (not starting with '.') joined by '/', at most 4 parts."}}},
                        {"type": "object", "additionalProperties": false, "required": ["rate", "left"],
                         "properties": {"rate": {"type": "number", "minimum": 8000, "maximum": 384000},
                                        "left": {"type": "array", "minItems": 1, "maxItems": 768000, "items": {"type": "number"}},
                                        "right": {"type": "array", "minItems": 1, "maxItems": 768000, "items": {"type": "number"}}}}
                    ]
                }));
                required.extend(["algorithm", "impulse"]);
            }
            _ => {}
        }
        let def = json!({"type": "object", "additionalProperties": false, "required": required, "properties": props});
        blocks.push((format!("chain_{name}"), def, kind.fields()));
    }
    let mut defs = Map::new();
    defs.insert("chain_expression".into(), json!({
        "type": "string", "maxLength": 512,
        "description": "A chain parameter formula (same operators and functions as voice expressions). Inputs: x and y (this field's 2D control, 0..1: attitude clean-worn and gentle-pushed, environment close-far and small-vast), the instrument's macro names, and sr. Probed over the axes, macros and 44.1-192 kHz; every result must be in the parameter's range."
    }));
    for (name, def, _) in &blocks {
        defs.insert(name.clone(), def.clone());
    }
    for field in FIELDS {
        let items: Vec<Value> = blocks
            .iter()
            .filter(|(_, _, fields)| fields.contains(&field))
            .map(|(name, _, _)| json!({"$ref": format!("#/$defs/{name}")}))
            .collect();
        defs.insert(
            format!("{}_chain", field.name()),
            json!({
                "type": "array", "maxItems": MAX_BLOCKS,
                "description": format!("The {} blocks, in signal order.", field.name()),
                "items": {"oneOf": items}
            }),
        );
        let axes = AXIS_NAMES.iter().find(|(f, _)| *f == field).unwrap().1;
        defs.insert(format!("{}_section", field.name()), json!({
            "type": "object", "additionalProperties": false, "required": ["chain"],
            "description": match field {
                Field::Attitude => "How the instrument is treated: dynamics, color, wear, noise, EQ. Runs after the bus head.",
                Field::Environment => "Where the instrument lives. When present it replaces the shared song environment for this instrument.",
            },
            "properties": {
                "name": {"type": "string", "maxLength": 48},
                "description": {"type": "string", "maxLength": MAX_DESCRIPTION},
                "words": {"$ref": "#/$defs/chain_words"},
                "character": {"type": "string", "maxLength": 64, "description": "The character document this field came from."},
                "axes": {"type": "object", "additionalProperties": false,
                         "description": format!("The 2D control's position: x {}, y {}.", axes[0], axes[1]),
                         "properties": {"x": {"type": "number", "minimum": 0, "maximum": 1}, "y": {"type": "number", "minimum": 0, "maximum": 1}}},
                "chain": {"$ref": format!("#/$defs/{}_chain", field.name())}
            }
        }));
    }
    defs.insert(
        "chain_words".into(),
        json!({
            "type": "array", "maxItems": MAX_WORDS, "uniqueItems": true,
            "description": "A few words a person or a model reads and writes for this field.",
            "items": {"type": "string", "minLength": 1, "maxLength": 24}
        }),
    );
    Value::Object(defs)
}

/// The chain block catalog as plain data, generated from the same
/// parameter tables as [`schema_defs`]: per block its type names, the
/// fields it may sit in, its options and every parameter with its unit,
/// range, default and glide. This is what a person or a model reads to
/// write a chain (MCP `list_blocks`).
pub fn block_catalog() -> serde_json::Value {
    use serde_json::json;
    let key =
        json!({"choices": KEY_SOURCES, "or": {"track": format!("0..={}", MAX_KEY_TRACKS - 1)}});
    let blocks: Vec<serde_json::Value> = sample_kinds()
        .iter()
        .map(|(name, kind)| {
            let types: Vec<&str> = match *name {
                "chorus" => vec!["chorus", "ensemble"],
                "gain" => vec!["gain", "trim"],
                _ => vec![kind.name()],
            };
            let options = match *name {
                "eq" => json!({"bands": {"max": MAX_BANDS, "shape": EQ_SHAPES, "slope": [12, 24]}}),
                "dynamic_eq" => json!({"key": key, "bands": {"max": MAX_BANDS, "shape": DYNAMIC_SHAPES, "mode": DYNAMIC_MODES}}),
                "compressor" => json!({"key": key, "detector": DETECTORS}),
                "saturation" => json!({"curve": SATURATION_CURVES, "oversampling": [1, 2, 4]}),
                "reverb" => json!({"algorithm": "fdn"}),
                "envelope_filter" => json!({"shape": ENVELOPE_SHAPES}),
                "phaser" => json!({"stages": PHASER_STAGES}),
                "flanger" => json!({"through_zero": [false, true]}),
                "spring" => json!({"springs": SPRINGS}),
                "amp" => json!({"cabinet": CABINETS}),
                "crush" => json!({"filter": CRUSH_FILTERS}),
                "string_resonance" => json!({
                    "lowest": {"keys": format!("{}..={}", RESONANCE_KEYS.0, RESONANCE_KEYS.1), "default": RESONANCE_DEFAULT_KEYS.0},
                    "highest": {"keys": format!("{}..={}", RESONANCE_KEYS.0, RESONANCE_KEYS.1), "default": RESONANCE_DEFAULT_KEYS.1},
                    "step": [1, 2],
                    "max_strings": MAX_RESONANCE_STRINGS,
                }),
                "impulse" => json!({"algorithm": "impulse", "impulse": "{\"path\": \"<relative .wav in the instrument folder>\"} or {\"rate\", \"left\", \"right\"?} inline"}),
                _ => json!({}),
            };
            let parameters: Vec<serde_json::Value> = kind
                .params()
                .iter()
                .filter(|p| p.band.is_none() || p.band == Some(0))
                .map(|p| {
                    json!({
                        "name": p.param.name,
                        "unit": p.param.unit,
                        "min": p.param.min,
                        "max": p.param.max,
                        "default": (p.param.default * 1e4).round() / 1e4,
                        "glide_seconds": p.param.smoothing,
                        "per_band": p.band.is_some(),
                    })
                })
                .collect();
            json!({
                "block": match *name {
                    "reverb" => "reverb (fdn)",
                    "impulse" => "reverb (impulse)",
                    n => n,
                },
                "types": types,
                "fields": kind.fields().iter().map(|f| f.name()).collect::<Vec<_>>(),
                "options": options,
                "parameters": parameters,
            })
        })
        .collect();
    json!({
        "max_blocks": MAX_BLOCKS,
        "bus_budget_units": bus_cost::MAX_BUS,
        "parameter_ids": "field.block.name, or field.block.bands.N.name for band parameters (block = its id, else its type numbered from the second: eq, eq_2)",
        "values": "every parameter is optional (its default) and is a number or an expression over x, y (the field's axes, 0..1), the instrument's macro names and sr",
        "axes": AXIS_NAMES.iter().map(|(f, names)| json!({"field": f.name(), "x": names[0], "y": names[1]})).collect::<Vec<_>>(),
        "blocks": blocks,
    })
}

/// The `note.character/1` JSON Schema (generated; shipped as
/// `schema/note.character-1.schema.json`).
pub fn character_schema() -> serde_json::Value {
    use serde_json::json;
    let mut defs = schema_defs();
    let name = serde_json::from_str::<serde_json::Value>(crate::SCHEMA).expect("schema")["$defs"]
        ["name"]
        .clone();
    defs.as_object_mut().unwrap().insert("name".into(), name);
    let variant = |field: Field| {
        json!({
            "type": "object", "additionalProperties": false,
            "required": ["format", "field", "id", "name", "description", "words", "chain"],
            "properties": {
                "format": {"const": CHARACTER_FORMAT},
                "field": {"const": field.name()},
                "id": {"type": "string", "pattern": "^[a-z][a-z0-9_-]{0,63}$"},
                "name": {"type": "string", "minLength": 1, "maxLength": 48},
                "description": {"type": "string", "minLength": 1, "maxLength": MAX_DESCRIPTION},
                "words": {"$ref": "#/$defs/chain_words"},
                "axes": {"$ref": format!("#/$defs/{}_section/properties/axes", field.name())},
                "chain": {"$ref": format!("#/$defs/{}_chain", field.name())},
                "author": {"type": "string", "maxLength": 120},
                "license": {"type": "string", "maxLength": 120}
            }
        })
    };
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://note.app/schema/note.character-1.schema.json",
        "title": "NOTE character (attitude or environment)",
        "description": "A named, reusable field of a sound: an attitude (how it is treated) or an environment (where it lives), applied to any instrument (apply_character) and later to audio tracks.",
        "oneOf": [variant(Field::Attitude), variant(Field::Environment)],
        "$defs": defs
    })
}
