//! Effect chains: the one stereo effects system every strip hosts.
//!
//! A [`ChainSpec`] is plain data (block kinds, options and parameter
//! values); [`Chain::prepare`] turns it into a running [`Chain`] on an
//! ordinary thread, sizing every buffer (delay lines, the reverb network,
//! oversampling histories, convolution partitions) there. On the audio
//! thread [`Chain::process`] and parameter changes ([`Chain::apply`],
//! [`ParamSet`]) never allocate, free or lock.
//!
//! An instrument bus hosts one today (its **attitude** then its
//! **environment**, see [`Field`]); the mixer's song environment hosts
//! one; audio tracks will host one the same way. Nothing here knows which.
//!
//! Every block's parameters are described by [`Param`] tables (name,
//! unit, range, default, smoothing), so hosts address any parameter
//! individually and in real time by its flat index (see
//! [`ChainSpec::params`]). Every parameter glides with its own one-pole
//! smoothing; filter coefficients follow at control rate (every
//! [`CONTROL_FRAMES`] frames), so moving a knob never zippers. Every block
//! has a last `mix` parameter (wet/dry: 1 is fully processed), which gives
//! parallel compression and reverb sends inside one chain. Blocks whose wet
//! signal is correlated with the dry (EQ, dynamics, saturation, tape,
//! noise, width, gain) cross-fade linearly, so a parallel blend stays in
//! phase; blocks whose wet signal is decorrelated (reverbs, delay, chorus,
//! and the string resonance, whose wet is the strings' slow ring alone)
//! cross-fade at equal power, so the blend keeps its loudness.
//!
//! Random sources (noise, drift, crackle, modulation phases) are seeded
//! from [`ChainSpec::seed`] and the block's position: renders repeat
//! exactly.
use crate::Error;
use std::sync::Arc;

mod amp;
mod chorus;
mod crush;
mod delay;
pub mod drawbars;
pub(crate) mod dynamics;
mod envelope;
mod flanger;
mod sinc;
pub(crate) mod eq;
mod impulse;
pub(crate) mod limiter;
mod motion;
mod motor;
mod noise;
mod phaser;
mod plate;
mod reverb;
mod rotary;
pub(crate) mod saturation;
mod scanner;
mod soundboard;
mod spring;
mod string_resonance;
mod tape;
pub(crate) mod transient;
mod tremolo;
mod util;

pub use dynamics::static_gain;
pub use impulse::resample;
pub use limiter::LOOKAHEAD_SECONDS as LIMITER_LOOKAHEAD_SECONDS;
pub use amp::{amp_droop, cabinet_gain, tone_stack_gain, Cabinet, CABINETS};
pub use crush::{crush_step, hold_gain, FILTERS as CRUSH_FILTERS, FILTER_RATIO as CRUSH_FILTER_RATIO};
pub use flanger::{flanger_delay, LATENCY as FLANGER_LATENCY};
pub use phaser::{
    phaser_corner, phaser_notches, sweep_shape as phaser_sweep_shape, STAGES as PHASER_STAGES,
};
pub use plate::{
    group_delay as plate_group_delay, BULK_MS as PLATE_BULK_MS, CORNERS_HZ as PLATE_CORNERS_HZ,
    INPUT_CASCADES as PLATE_INPUT_CASCADES,
};
pub use reverb::size_factor;
pub use saturation::curve as saturation_curve;
pub use scanner::{
    sweep as scanner_sweep, DEPTH_SLEW as SCANNER_DEPTH_SLEW, MIN_SECONDS as SCANNER_MIN_SECONDS,
};
pub use spring::{
    spring_allpass, spring_group_delay, spring_stretch, CHIRP_SECONDS as SPRING_CHIRP_SECONDS, LOW_HZ as SPRING_LOW_HZ,
    SECTIONS as SPRING_SECTIONS, SPRINGS, TOP_HZ as SPRING_TOP_HZ, TRIP_MS as SPRING_TRIP_MS,
};
pub use string_resonance::{
    resonance_strings, MAX_RESONANCE_STRINGS, RESONANCE_DEFAULT_KEYS, RESONANCE_KEYS,
};
pub use tremolo::{gains as tremolo_gains, mean_square as tremolo_mean_square};

pub type Stereo = [f32; 2];
/// A chain handed to a host (installed, or handed back on refusal) and
/// the one it replaces, for dropping off the audio thread.
pub type Swap = Result<Option<Box<Chain>>, (Error, Option<Box<Chain>>)>;
/// Parameters advance their derived coefficients every this many frames.
pub const CONTROL_FRAMES: u32 = 16;
/// Most blocks one chain holds.
pub const MAX_BLOCKS: usize = 24;
/// Most bands an `eq` or `dynamic_eq` holds.
pub const MAX_BANDS: usize = 8;
/// Most tracks a `{"track": n}` key can name (the mixer's track keys).
pub const MAX_KEY_TRACKS: usize = 8;
/// Parameter changes one [`ParamSet`] carries.
pub const PARAM_BATCH: usize = 12;

/// The two fields a chain is written in. An instrument's bus runs its
/// attitude blocks, then its environment blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// How the sound is treated: dynamics, colour, wear, noise, EQ.
    Attitude,
    /// Where it lives: rooms, plates, halls, distance, echoes.
    Environment,
}
impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::Attitude => "attitude",
            Self::Environment => "environment",
        }
    }
}

/// One parameter's description.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    pub name: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Glide time constant in seconds.
    pub smoothing: f64,
}
impl Param {
    pub const fn new(
        name: &'static str,
        unit: &'static str,
        min: f64,
        max: f64,
        default: f64,
        smoothing: f64,
    ) -> Self {
        Self {
            name,
            unit,
            min,
            max,
            default,
            smoothing,
        }
    }
    pub const MIX: Self = Self::new("mix", "", 0.0, 1.0, 1.0, 0.03);
    pub fn clamp(&self, value: f64) -> f64 {
        value.clamp(self.min, self.max)
    }
}

/// Where a keyed block's detector listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    /// The block's own input.
    Own,
    /// A pulse at each note-on of the hosting bus (velocity high).
    Notes,
    /// A pulse on each beat of the transport grid (even with the click
    /// muted).
    Beat,
    /// Another track's post-chain signal.
    Track(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detector {
    Peak,
    Rms,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqShape {
    Highpass,
    Lowpass,
    LowShelf,
    HighShelf,
    Peak,
    Bandpass,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqBand {
    pub shape: EqShape,
    /// 12 or 24 (dB per octave; high- and low-pass only).
    pub slope: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicShape {
    Peak,
    LowShelf,
    HighShelf,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicMode {
    /// Reduce the band while the key is above the threshold.
    Compress,
    /// Reduce the band while the key is below the threshold.
    Expand,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamicBand {
    pub shape: DynamicShape,
    pub mode: DynamicMode,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaturationCurve {
    Tape,
    Tube,
    Transformer,
}
/// The `envelope_filter`'s response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeShape {
    /// Resonant low-pass: the peak rises `q` times above the passband.
    Lowpass,
    /// Band-pass, unity gain at the centre.
    Bandpass,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChorusMode {
    Chorus,
    Ensemble,
}
/// An impulse response at its own rate (mono or stereo).
#[derive(Clone, Debug, PartialEq)]
pub struct ImpulseData {
    pub rate: f64,
    pub left: Vec<f32>,
    pub right: Option<Vec<f32>>,
}

/// A block kind and its options (everything not a parameter).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Eq {
        bands: Vec<EqBand>,
    },
    DynamicEq {
        key: KeySource,
        bands: Vec<DynamicBand>,
    },
    Compressor {
        key: KeySource,
        detector: Detector,
    },
    /// A look-ahead true-peak limiter (stereo-linked).
    Limiter,
    Saturation {
        curve: SaturationCurve,
        oversampling: u32,
    },
    Tape,
    NoiseFloor,
    Reverb,
    Impulse {
        impulse: Arc<ImpulseData>,
    },
    Delay,
    Chorus {
        mode: ChorusMode,
    },
    Width,
    Gain,
    /// A touch-sensitive auto-wah (see `envelope.rs`).
    EnvelopeFilter {
        shape: EnvelopeShape,
    },
    /// A two-rotor rotating loudspeaker cabinet (see `rotary.rs`).
    Rotary,
    /// Slow filter and image movement for pads (see `motion.rs`).
    Motion,
    /// A tonewheel bus's live drawbar levels (see `drawbars.rs`); the
    /// sound passes through.
    Drawbars,
    /// A vibraphone's motor tremolo: one shared rotation, deep in the
    /// fundamental band (see `motor.rs`).
    Motor,
    /// A piano's soundboard and body, and the first reflections around
    /// it (see `soundboard.rs`).
    Soundboard,
    /// A piano's sympathetic string resonance: one tuned comb per key
    /// from `lowest` to `highest` (MIDI keys) every `step` (1 or 2) keys
    /// (see `string_resonance.rs`).
    StringResonance {
        lowest: u8,
        highest: u8,
        step: u8,
    },
    /// The electric piano's stereo (or mono) amplitude tremolo (see
    /// `tremolo.rs`).
    Tremolo,
    /// A transient shaper: a hit's front and tail up or down without a
    /// threshold (see `transient.rs`).
    Transient,
    /// A tonewheel organ's chorus-vibrato scanner (see `scanner.rs`).
    Scanner,
    /// A steel reverb plate: dispersive, dense, no room (see `plate.rs`).
    Plate,
    /// An all-pass phaser of 4, 6 or 8 stages (see `phaser.rs`).
    Phaser {
        stages: u8,
    },
    /// A tape flanger, optionally through zero (see `flanger.rs`).
    Flanger {
        through_zero: bool,
    },
    /// A spring reverb tank of 2 or 3 springs (see `spring.rs`).
    Spring {
        springs: u8,
    },
    /// An instrument amplifier and speaker cabinet (see `amp.rs`).
    Amp {
        cabinet: Cabinet,
    },
    /// Sample-rate and bit-depth reduction, with an optional sampler's
    /// input filter (see `crush.rs`).
    Crush {
        filter: bool,
    },
}
impl Kind {
    /// The block's type name in the format.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Eq { .. } => "eq",
            Self::DynamicEq { .. } => "dynamic_eq",
            Self::Compressor { .. } => "compressor",
            Self::Limiter => "limiter",
            Self::Saturation { .. } => "saturation",
            Self::Tape => "tape",
            Self::NoiseFloor => "noise_floor",
            Self::Reverb => "reverb",
            Self::Impulse { .. } => "reverb",
            Self::Delay => "delay",
            Self::Chorus {
                mode: ChorusMode::Chorus,
            } => "chorus",
            Self::Chorus {
                mode: ChorusMode::Ensemble,
            } => "ensemble",
            Self::Width => "width",
            Self::Gain => "gain",
            Self::EnvelopeFilter { .. } => "envelope_filter",
            Self::Rotary => "rotary",
            Self::Motion => "motion",
            Self::Drawbars => "drawbars",
            Self::Motor => "motor",
            Self::Soundboard => "soundboard",
            Self::StringResonance { .. } => "string_resonance",
            Self::Tremolo => "tremolo",
            Self::Transient => "transient",
            Self::Scanner => "scanner",
            Self::Plate => "plate",
            Self::Phaser { .. } => "phaser",
            Self::Flanger { .. } => "flanger",
            Self::Spring { .. } => "spring",
            Self::Amp { .. } => "amp",
            Self::Crush { .. } => "crush",
        }
    }
    /// The fields the block may be written in: reverbs only in the
    /// environment; delay, width, gain and the limiter (level, not
    /// colour) in either; the string resonance in either too (it rings
    /// like a reverb, and sits first in the attitude when it should come
    /// before the treatment, as a piano's own strings do); the spring tank
    /// in either (a room, or part of an amp's sound before its drive); the
    /// rest only in the attitude.
    pub fn fields(&self) -> &'static [Field] {
        match self {
            Self::Reverb | Self::Impulse { .. } | Self::Plate => &[Field::Environment],
            Self::Delay
            | Self::Width
            | Self::Gain
            | Self::Limiter
            | Self::StringResonance { .. }
            | Self::Soundboard
            | Self::Spring { .. } => &[Field::Attitude, Field::Environment],
            _ => &[Field::Attitude],
        }
    }
    /// The block's key, when it has one.
    pub fn key(&self) -> Option<KeySource> {
        match self {
            Self::Compressor { key, .. } | Self::DynamicEq { key, .. } => Some(*key),
            _ => None,
        }
    }
    /// The parameter table, in index order: a band-shaped block's
    /// per-band parameters repeat once per band (with [`ParamRef::band`]),
    /// and `mix` is always last.
    pub fn params(&self) -> Vec<ParamRef> {
        let plain = |table: &[Param]| {
            table
                .iter()
                .map(|p| ParamRef {
                    param: *p,
                    band: None,
                })
                .collect()
        };
        match self {
            Self::Eq { bands } => {
                let mut v: Vec<ParamRef> = Vec::new();
                for b in 0..bands.len() {
                    v.extend(eq::BAND.iter().map(|p| ParamRef {
                        param: *p,
                        band: Some(b),
                    }));
                }
                v.push(ParamRef {
                    param: Param::MIX,
                    band: None,
                });
                v
            }
            Self::DynamicEq { bands, .. } => {
                let mut v: Vec<ParamRef> = plain(&dynamics::DYNAMIC_KEY);
                for b in 0..bands.len() {
                    v.extend(dynamics::DYNAMIC_BAND.iter().map(|p| ParamRef {
                        param: *p,
                        band: Some(b),
                    }));
                }
                v.push(ParamRef {
                    param: Param::MIX,
                    band: None,
                });
                v
            }
            Self::Compressor { .. } => plain(&dynamics::COMPRESSOR),
            Self::Limiter => plain(&limiter::PARAMS),
            Self::Saturation { .. } => plain(&saturation::PARAMS),
            Self::Tape => plain(&tape::PARAMS),
            Self::NoiseFloor => plain(&noise::PARAMS),
            Self::Reverb => plain(&reverb::PARAMS),
            Self::Impulse { .. } => plain(&impulse::PARAMS),
            Self::Delay => plain(&delay::PARAMS),
            Self::Chorus { .. } => plain(&chorus::CHORUS),
            Self::Width => plain(&chorus::WIDTH),
            Self::Gain => plain(&chorus::GAIN),
            Self::EnvelopeFilter { .. } => plain(&envelope::PARAMS),
            Self::Rotary => plain(&rotary::PARAMS),
            Self::Motion => plain(&motion::PARAMS),
            Self::Drawbars => plain(&drawbars::PARAMS),
            Self::Motor => plain(&motor::PARAMS),
            Self::Soundboard => plain(&soundboard::PARAMS),
            Self::StringResonance { .. } => plain(&string_resonance::PARAMS),
            Self::Tremolo => plain(&tremolo::PARAMS),
            Self::Transient => plain(&transient::PARAMS),
            Self::Scanner => plain(&scanner::PARAMS),
            Self::Plate => plain(&plate::PARAMS),
            Self::Phaser { .. } => plain(&phaser::PARAMS),
            Self::Flanger { .. } => plain(&flanger::PARAMS),
            Self::Spring { .. } => plain(&spring::PARAMS),
            Self::Amp { .. } => plain(&amp::PARAMS),
            Self::Crush { .. } => plain(&crush::PARAMS),
        }
    }
}

/// A parameter of a block: its description and, for band parameters, the
/// band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamRef {
    pub param: Param,
    pub band: Option<usize>,
}

/// One block: kind, field and parameter values (in [`Kind::params`]
/// order).
#[derive(Clone, Debug, PartialEq)]
pub struct BlockSpec {
    pub kind: Kind,
    pub field: Field,
    pub values: Vec<f64>,
}
impl BlockSpec {
    /// A block at its parameters' defaults.
    pub fn new(kind: Kind, field: Field) -> Self {
        let values = kind.params().iter().map(|p| p.param.default).collect();
        Self {
            kind,
            field,
            values,
        }
    }
    /// Set a parameter by name (band parameters through `band`), clamped
    /// to its range. Unknown names are refused.
    pub fn with(mut self, name: &str, band: Option<usize>, value: f64) -> Result<Self, ChainError> {
        let params = self.kind.params();
        let i = params
            .iter()
            .position(|p| p.param.name == name && p.band == band)
            .ok_or(ChainError::UnknownParam)?;
        self.values[i] = params[i].param.clamp(value);
        Ok(self)
    }
}

/// A whole chain as data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainSpec {
    pub blocks: Vec<BlockSpec>,
    pub seed: u64,
}
impl ChainSpec {
    /// Every parameter in flat index order: (block index, parameter).
    pub fn params(&self) -> Vec<(usize, ParamRef)> {
        self.blocks
            .iter()
            .enumerate()
            .flat_map(|(b, block)| block.kind.params().into_iter().map(move |p| (b, p)))
            .collect()
    }
    /// The flat index of block `block`'s first parameter.
    pub fn offset(&self, block: usize) -> usize {
        self.blocks[..block]
            .iter()
            .map(|b| b.kind.params().len())
            .sum()
    }
    /// The track this chain's keyed blocks listen to, if any (the first;
    /// the format allows one track key per chain).
    pub fn key_track(&self) -> Option<usize> {
        self.blocks.iter().find_map(|b| match b.kind.key() {
            Some(KeySource::Track(n)) => Some(n),
            _ => None,
        })
    }
    pub fn has_field(&self, field: Field) -> bool {
        self.blocks.iter().any(|b| b.field == field)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChainError {
    /// The rate is outside 8-384 kHz.
    Rate,
    TooManyBlocks,
    TooManyBands,
    /// A block's value count does not match its kind.
    Values {
        block: usize,
    },
    /// A value is not finite or out of its range.
    Range {
        block: usize,
        param: usize,
    },
    /// A track key names a track the mixer does not have.
    KeyTrack(usize),
    /// More than one track key in a chain.
    KeyTracks,
    /// A `string_resonance`'s keys or step are out of range.
    Strings,
    UnknownParam,
    /// The oversampling factor is not 1, 2 or 4.
    Oversampling,
    Impulse(&'static str),
    /// A block's option (not a parameter) is out of its choices.
    Option(&'static str),
    /// Keyed buses would form a cycle (each waits for the other's sound).
    KeyCycle {
        bus: usize,
        track: usize,
    },
    Dsp(Error),
}
impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rate => f.write_str("chains run at 8-384 kHz"),
            Self::TooManyBlocks => write!(f, "a chain holds at most {MAX_BLOCKS} blocks"),
            Self::TooManyBands => write!(f, "an EQ holds 1-{MAX_BANDS} bands"),
            Self::Values { block } => write!(f, "block {block} has the wrong number of values"),
            Self::Range { block, param } => {
                write!(
                    f,
                    "block {block} parameter {param} is not finite or out of range"
                )
            }
            Self::KeyTrack(n) => write!(f, "key track {n} is not below {MAX_KEY_TRACKS}"),
            Self::KeyTracks => f.write_str("a chain listens to at most one track key"),
            Self::Strings => write!(
                f,
                "a string resonance holds 1-{MAX_RESONANCE_STRINGS} strings on keys {}-{}, \
                 every 1 or 2 keys",
                RESONANCE_KEYS.0, RESONANCE_KEYS.1
            ),
            Self::UnknownParam => f.write_str("unknown parameter"),
            Self::Oversampling => f.write_str("oversampling is 1, 2 or 4"),
            Self::Impulse(why) | Self::Option(why) => f.write_str(why),
            Self::KeyCycle { bus, track } => write!(
                f,
                "bus {bus} is keyed by track {track}, which plays through bus {bus} (directly or \
                 through other keyed buses): a sidechain cycle"
            ),
            Self::Dsp(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for ChainError {}

/// What keyed blocks hear this frame, from the host.
#[derive(Clone, Copy, Debug)]
pub struct Keys<'a> {
    /// The largest velocity of the hosting bus's note-ons at this frame,
    /// else 0.
    pub notes: f32,
    /// The beat's accent (1) at a beat frame, else 0.
    pub beat: f32,
    /// Each track's post-chain signal so far this frame.
    pub tracks: &'a [Stereo],
}
impl Keys<'static> {
    pub const NONE: Self = Self {
        notes: 0.0,
        beat: 0.0,
        tracks: &[],
    };
}

/// A small batch of parameter changes (flat index, value) for one chain:
/// the non-allocating message a host sends when a knob, macro or axis
/// moves. Values are clamped to the parameter's range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSet {
    len: u8,
    items: [(u16, f32); PARAM_BATCH],
}
impl Default for ParamSet {
    fn default() -> Self {
        Self {
            len: 0,
            items: [(0, 0.0); PARAM_BATCH],
        }
    }
}
impl ParamSet {
    /// Add a change; false when the batch is full.
    pub fn push(&mut self, index: usize, value: f64) -> bool {
        if (self.len as usize) < PARAM_BATCH && index <= u16::MAX as usize {
            self.items[self.len as usize] = (index as u16, value as f32);
            self.len += 1;
            true
        } else {
            false
        }
    }
    pub fn len(&self) -> usize {
        self.len as usize
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn is_full(&self) -> bool {
        self.len as usize == PARAM_BATCH
    }
    pub fn iter(&self) -> impl Iterator<Item = (usize, f64)> + '_ {
        self.items[..self.len as usize]
            .iter()
            .map(|(i, v)| (*i as usize, f64::from(*v)))
    }
}

// The slots live in one boxed slice prepared off the audio thread; a
// variant's size costs memory once, not a copy on the audio path.
#[allow(clippy::large_enum_variant)]
enum Block {
    Eq(eq::Eq),
    DynamicEq(dynamics::DynamicEq),
    Compressor(dynamics::Compressor),
    Limiter(limiter::Limiter),
    Saturation(saturation::Saturation),
    Tape(tape::Tape),
    NoiseFloor(noise::NoiseFloor),
    Reverb(reverb::Reverb),
    Impulse(impulse::ImpulseReverb),
    Delay(delay::Delay),
    Chorus(chorus::Chorus),
    Width(chorus::Width),
    Gain(chorus::Gain),
    EnvelopeFilter(envelope::EnvelopeFilter),
    Rotary(rotary::Rotary),
    Motion(motion::Motion),
    Drawbars(drawbars::Drawbars),
    Motor(motor::Motor),
    Soundboard(soundboard::Soundboard),
    StringResonance(string_resonance::StringResonance),
    Tremolo(tremolo::Tremolo),
    Transient(transient::Transient),
    Scanner(scanner::Scanner),
    Plate(plate::Plate),
    Phaser(phaser::Phaser),
    Flanger(flanger::Flanger),
    Spring(spring::Spring),
    Amp(amp::Amp),
    Crush(crush::Crush),
}
impl Block {
    fn set(&mut self, local: usize, value: f64) {
        match self {
            Self::Eq(b) => b.set(local, value),
            Self::DynamicEq(b) => b.set(local, value),
            Self::Compressor(b) => b.set(local, value),
            Self::Limiter(b) => b.set(local, value),
            Self::Saturation(b) => b.set(local, value),
            Self::Tape(b) => b.set(local, value),
            Self::NoiseFloor(b) => b.set(local, value),
            Self::Reverb(b) => b.set(local, value),
            Self::Impulse(b) => b.set(local, value),
            Self::Delay(b) => b.set(local, value),
            Self::Chorus(b) => b.set(local, value),
            Self::Width(b) => b.set(local, value),
            Self::Gain(b) => b.set(local, value),
            Self::EnvelopeFilter(b) => b.set(local, value),
            Self::Rotary(b) => b.set(local, value),
            Self::Motion(b) => b.set(local, value),
            Self::Drawbars(b) => b.set(local, value),
            Self::Motor(b) => b.set(local, value),
            Self::Soundboard(b) => b.set(local, value),
            Self::StringResonance(b) => b.set(local, value),
            Self::Tremolo(b) => b.set(local, value),
            Self::Transient(b) => b.set(local, value),
            Self::Scanner(b) => b.set(local, value),
            Self::Plate(b) => b.set(local, value),
            Self::Phaser(b) => b.set(local, value),
            Self::Flanger(b) => b.set(local, value),
            Self::Spring(b) => b.set(local, value),
            Self::Amp(b) => b.set(local, value),
            Self::Crush(b) => b.set(local, value),
        }
    }
    #[inline]
    fn process(&mut self, x: Stereo, keys: &Keys) -> Stereo {
        match self {
            Self::Eq(b) => b.process(x),
            Self::DynamicEq(b) => b.process(x, keys),
            Self::Compressor(b) => b.process(x, keys),
            Self::Limiter(b) => b.process(x),
            Self::Saturation(b) => b.process(x),
            Self::Tape(b) => b.process(x),
            Self::NoiseFloor(b) => b.process(x),
            Self::Reverb(b) => b.process(x),
            Self::Impulse(b) => b.process(x),
            Self::Delay(b) => b.process(x),
            Self::Chorus(b) => b.process(x),
            Self::Width(b) => b.process(x),
            Self::Gain(b) => b.process(x),
            Self::EnvelopeFilter(b) => b.process(x),
            Self::Rotary(b) => b.process(x),
            Self::Motion(b) => b.process(x),
            Self::Drawbars(b) => b.process(x),
            Self::Motor(b) => b.process(x),
            Self::Soundboard(b) => b.process(x),
            Self::StringResonance(b) => b.process(x),
            Self::Tremolo(b) => b.process(x),
            Self::Transient(b) => b.process(x),
            Self::Scanner(b) => b.process(x),
            Self::Plate(b) => b.process(x),
            Self::Phaser(b) => b.process(x),
            Self::Flanger(b) => b.process(x),
            Self::Spring(b) => b.process(x),
            Self::Amp(b) => b.process(x),
            Self::Crush(b) => b.process(x),
        }
    }
    fn latency(&self) -> usize {
        match self {
            Self::Saturation(b) => b.latency(),
            Self::Limiter(b) => b.latency(),
            Self::Flanger(b) => b.latency(),
            Self::Amp(b) => b.latency(),
            _ => 0,
        }
    }
    fn tail_frames(&self) -> u64 {
        match self {
            Self::Saturation(b) => b.latency() as u64 * 3,
            Self::Tape(b) => b.tail_frames(),
            Self::NoiseFloor(b) => b.tail_frames(),
            Self::Reverb(b) => b.tail_frames(),
            Self::Impulse(b) => b.tail_frames(),
            Self::Delay(b) => b.tail_frames(),
            Self::Chorus(b) => b.tail_frames(),
            Self::EnvelopeFilter(b) => b.tail_frames(),
            Self::Rotary(b) => b.tail_frames(),
            Self::Motion(b) => b.tail_frames(),
            Self::Motor(b) => b.tail_frames(),
            Self::Soundboard(b) => b.tail_frames(),
            Self::StringResonance(b) => b.tail_frames(),
            Self::Scanner(b) => b.tail_frames().max(512),
            Self::Plate(b) => b.tail_frames(),
            Self::Phaser(b) => b.tail_frames(),
            Self::Flanger(b) => b.tail_frames(),
            Self::Spring(b) => b.tail_frames(),
            Self::Amp(b) => b.tail_frames(),
            Self::Crush(b) => b.tail_frames(),
            _ => 512,
        }
    }
    /// Whether, fed exact silence (and nothing moved by hand), the block
    /// plays exact zeros from here on, its signal state staying as it is,
    /// so that [`Self::idle`] advances it exactly as `process` would. A
    /// block that does not know answers false (it keeps running).
    fn rests(&self) -> bool {
        match self {
            Self::Eq(b) => b.rests(),
            Self::Compressor(b) => b.rests(),
            Self::Saturation(b) => b.rests(),
            Self::Tape(b) => b.rests(),
            Self::Reverb(b) => b.rests(),
            Self::Delay(b) => b.rests(),
            Self::Chorus(b) => b.rests(),
            Self::Width(b) => b.rests(),
            Self::EnvelopeFilter(b) => b.rests(),
            Self::Rotary(b) => b.rests(),
            Self::Motion(b) => b.rests(),
            Self::Motor(b) => b.rests(),
            Self::Scanner(b) => b.rests(),
            Self::Plate(b) => b.rests(),
            Self::Phaser(b) => b.rests(),
            // They only scale or pass what they hear.
            Self::Gain(_) | Self::Drawbars(_) | Self::Tremolo(_) | Self::Transient(_) => true,
            Self::DynamicEq(_)
            | Self::Limiter(_)
            | Self::NoiseFloor(_)
            | Self::Impulse(_)
            | Self::Soundboard(_)
            | Self::StringResonance(_)
            | Self::Flanger(_)
            | Self::Spring(_)
            | Self::Amp(_)
            | Self::Crush(_) => false,
        }
    }
    /// One frame of exact silence while [`Self::rests`] holds: what
    /// `process([0, 0])` would change, and nothing it would play. A cheap
    /// block simply runs on the silence.
    #[inline]
    fn idle(&mut self) {
        const SILENCE: Stereo = [0.0; 2];
        match self {
            Self::Eq(b) => b.idle(),
            Self::Saturation(b) => b.idle(),
            Self::Tape(b) => b.idle(),
            Self::Reverb(b) => b.idle(),
            Self::Delay(b) => b.idle(),
            Self::Chorus(b) => b.idle(),
            Self::Rotary(b) => b.idle(),
            Self::Motion(b) => b.idle(),
            Self::Motor(b) => b.idle(),
            Self::Scanner(b) => b.idle(),
            Self::Plate(b) => b.idle(),
            Self::Compressor(b) => {
                // Keyed by its own input (`rests`): the keys are not read.
                b.process(SILENCE, &Keys::NONE);
            }
            Self::Width(b) => {
                b.process(SILENCE);
            }
            Self::Gain(b) => {
                b.process(SILENCE);
            }
            Self::EnvelopeFilter(b) => {
                b.process(SILENCE);
            }
            Self::Tremolo(b) => {
                b.process(SILENCE);
            }
            Self::Transient(b) => {
                b.process(SILENCE);
            }
            Self::Phaser(b) => {
                b.process(SILENCE);
            }
            Self::Drawbars(_) => {}
            Self::DynamicEq(_)
            | Self::Limiter(_)
            | Self::NoiseFloor(_)
            | Self::Impulse(_)
            | Self::Soundboard(_)
            | Self::StringResonance(_)
            | Self::Flanger(_)
            | Self::Spring(_)
            | Self::Amp(_)
            | Self::Crush(_) => unreachable!("a block that never rests"),
        }
    }
    fn reset(&mut self) {
        match self {
            Self::Eq(b) => b.reset(),
            Self::DynamicEq(b) => b.reset(),
            Self::Compressor(b) => b.reset(),
            Self::Limiter(b) => b.reset(),
            Self::Saturation(b) => b.reset(),
            Self::Tape(b) => b.reset(),
            Self::Reverb(b) => b.reset(),
            Self::Impulse(b) => b.reset(),
            Self::Delay(b) => b.reset(),
            Self::Chorus(b) => b.reset(),
            Self::Width(b) => b.reset(),
            Self::EnvelopeFilter(b) => b.reset(),
            Self::Rotary(b) => b.reset(),
            Self::Motion(b) => b.reset(),
            Self::Motor(b) => b.reset(),
            Self::Soundboard(b) => b.reset(),
            Self::StringResonance(b) => b.reset(),
            Self::Tremolo(b) => b.reset(),
            Self::Transient(b) => b.reset(),
            Self::Scanner(b) => b.reset(),
            Self::Plate(b) => b.reset(),
            Self::Phaser(b) => b.reset(),
            Self::Flanger(b) => b.reset(),
            Self::Spring(b) => b.reset(),
            Self::Amp(b) => b.reset(),
            Self::Crush(b) => b.reset(),
            Self::NoiseFloor(_) | Self::Gain(_) | Self::Drawbars(_) => {}
        }
    }
}

/// The dry path of a latency-bearing block, delayed to line up with its
/// wet path for `mix`.
struct Dry {
    line: Box<[Stereo]>,
    at: usize,
}
impl Dry {
    fn new(latency: usize) -> Self {
        Self {
            line: vec![[0.0; 2]; latency.max(1)].into_boxed_slice(),
            at: 0,
        }
    }
    #[inline]
    fn delay(&mut self, x: Stereo) -> Stereo {
        if self.line.len() <= 1 {
            return x;
        }
        let out = self.line[self.at];
        self.line[self.at] = x;
        self.at = (self.at + 1) % self.line.len();
        out
    }
    /// Whether it holds only zeros (fed zeros, it plays zeros wherever it
    /// stands).
    fn is_clear(&self) -> bool {
        self.line.iter().all(|x| x[0] == 0.0 && x[1] == 0.0)
    }
}

struct Slot {
    block: Block,
    field: Field,
    mix: util::Smooth,
    dry: Dry,
    latency: usize,
    equal_power: bool,
    /// On/off ([`Chain::set_enabled`]): the target, the ramp's place (1 on,
    /// 0 off; exactly 1 while on and settled, so the on path is the one
    /// every chain always ran) and, once fully off, the frames it has rung
    /// out for. An off block costs nothing once rested: its dry signal
    /// passes (through its latency line, so the chain's latency never
    /// changes).
    on: bool,
    gain: f32,
    rung: u64,
    rested: bool,
    /// The equal-power mix's (sin, cos) for the last mix value (a settled
    /// mix is one `sin_cos` for good).
    angle: util::Memo<(f64, f64)>,
}
/// How long switching a block on or off crossfades (seconds).
pub const BYPASS_SECONDS: f64 = 0.02;
/// A chain hearing exact silence asks whether it rests this often (frames).
const REST_CHECK: u32 = 128;
/// Whether chains may rest at all ([`set_resting`]).
static RESTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Let chains rest (the default) or keep every chain running in full (a
/// test's reference: the output is the same bit for bit either way). Takes
/// effect at a chain's next decision to rest; a chain already resting
/// wakes at its next sound as always.
pub fn set_resting(on: bool) {
    RESTING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Where a flat parameter index lands.
#[derive(Clone, Copy, Debug)]
struct Address {
    block: u16,
    local: u16,
    min: f64,
    max: f64,
    mix: bool,
}

/// The noise floor's `follow` parameter (its table index).
const NOISE_FOLLOW: usize = 8;
const _: () = assert!(noise::PARAMS.len() == NOISE_FOLLOW + 2);

/// A prepared, running chain.
pub struct Chain {
    rate: f64,
    /// The on/off ramp's step per frame.
    ramp: f32,
    slots: Box<[Slot]>,
    addresses: Box<[Address]>,
    values: Box<[f64]>,
    key_track: Option<usize>,
    tails: Box<[u64]>,
    tail: u64,
    /// Resting ([`Chain::process`]): exact silence in, exact silence out,
    /// only the blocks' clocks moving.
    asleep: bool,
    /// Frames of exact silence in since the chain last asked whether it
    /// rests.
    silent: u32,
}
impl std::fmt::Debug for Chain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chain")
            .field("rate", &self.rate)
            .field("blocks", &self.slots.len())
            .field("params", &self.values.len())
            .finish()
    }
}

impl Chain {
    /// Prepare `spec` at `rate` (ordinary thread: everything is allocated
    /// here). Values are checked against their ranges.
    pub fn prepare(spec: &ChainSpec, rate: f64) -> Result<Self, ChainError> {
        Self::prepare_for(spec, rate, false)
    }

    /// Prepare the strip effects rack. Instrument and character chains keep
    /// their existing voicing, even when they contain the same block types.
    pub fn prepare_rack(spec: &ChainSpec, rate: f64) -> Result<Self, ChainError> {
        Self::prepare_for(spec, rate, true)
    }

    fn prepare_for(spec: &ChainSpec, rate: f64, rack: bool) -> Result<Self, ChainError> {
        if !rate.is_finite() || !(8000.0..=384_000.0).contains(&rate) {
            return Err(ChainError::Rate);
        }
        if spec.blocks.len() > MAX_BLOCKS {
            return Err(ChainError::TooManyBlocks);
        }
        let mut track_keys = 0;
        let mut key_track = None;
        let mut slots = Vec::with_capacity(spec.blocks.len());
        let mut addresses = Vec::new();
        let mut values = Vec::new();
        for (b, block) in spec.blocks.iter().enumerate() {
            let params = block.kind.params();
            if block.values.len() != params.len() {
                return Err(ChainError::Values { block: b });
            }
            for (i, (value, p)) in block.values.iter().zip(&params).enumerate() {
                if !value.is_finite() || *value < p.param.min || *value > p.param.max {
                    return Err(ChainError::Range { block: b, param: i });
                }
                addresses.push(Address {
                    block: b as u16,
                    local: i as u16,
                    min: p.param.min,
                    max: p.param.max,
                    mix: i + 1 == params.len(),
                });
                values.push(*value);
            }
            if let Some(KeySource::Track(n)) = block.kind.key() {
                if n >= MAX_KEY_TRACKS {
                    return Err(ChainError::KeyTrack(n));
                }
                if key_track.is_some_and(|k| k != n) {
                    return Err(ChainError::KeyTracks);
                }
                track_keys += 1;
                key_track = Some(n);
            }
            let seed = spec
                .seed
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add((b as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
            let v = &block.values;
            let built = match &block.kind {
                Kind::Eq { bands } => {
                    if bands.is_empty() || bands.len() > MAX_BANDS {
                        return Err(ChainError::TooManyBands);
                    }
                    Block::Eq(eq::Eq::new(rate, bands, v))
                }
                Kind::DynamicEq { key, bands } => {
                    if bands.is_empty() || bands.len() > MAX_BANDS {
                        return Err(ChainError::TooManyBands);
                    }
                    Block::DynamicEq(dynamics::DynamicEq::new(rate, *key, bands, v))
                }
                Kind::Compressor { key, detector } => {
                    Block::Compressor(dynamics::Compressor::new(rate, *key, *detector, v))
                }
                Kind::Limiter => Block::Limiter(limiter::Limiter::new(rate, v)),
                Kind::Saturation {
                    curve,
                    oversampling,
                } => {
                    if ![1, 2, 4].contains(oversampling) {
                        return Err(ChainError::Oversampling);
                    }
                    Block::Saturation(saturation::Saturation::new(rate, *curve, *oversampling, v))
                }
                Kind::Tape => Block::Tape(tape::Tape::new(rate, seed, v)),
                Kind::NoiseFloor => Block::NoiseFloor(noise::NoiseFloor::new(rate, seed, v)),
                Kind::Reverb => Block::Reverb(reverb::Reverb::new(rate, seed, v)),
                Kind::Impulse { impulse } => {
                    Block::Impulse(impulse::ImpulseReverb::new(rate, impulse, v)?)
                }
                Kind::Delay => Block::Delay(delay::Delay::new(rate, seed, v, rack)),
                Kind::Chorus { mode } => Block::Chorus(chorus::Chorus::new(rate, *mode, v, rack)),
                Kind::Width => Block::Width(chorus::Width::new(rate, v)),
                Kind::Gain => Block::Gain(chorus::Gain::new(rate, v)),
                Kind::EnvelopeFilter { shape } => {
                    Block::EnvelopeFilter(envelope::EnvelopeFilter::new(rate, *shape, v))
                }
                Kind::Rotary => Block::Rotary(rotary::Rotary::new(rate, seed, v)),
                Kind::Motion => Block::Motion(motion::Motion::new(rate, seed, v)),
                Kind::Drawbars => Block::Drawbars(drawbars::Drawbars::new(v)),
                Kind::Transient => Block::Transient(transient::Transient::new(rate, v)),
                Kind::Motor => Block::Motor(motor::Motor::new(rate, v)),
                Kind::Soundboard => Block::Soundboard(soundboard::Soundboard::new(rate, v)),
                Kind::StringResonance {
                    lowest,
                    highest,
                    step,
                } => {
                    if resonance_strings(*lowest, *highest, *step).is_none() {
                        return Err(ChainError::Strings);
                    }
                    Block::StringResonance(string_resonance::StringResonance::new(
                        rate, *lowest, *highest, *step, v,
                    ))
                }
                Kind::Tremolo => Block::Tremolo(tremolo::Tremolo::new(rate, v)),
                Kind::Scanner => Block::Scanner(scanner::Scanner::new(rate, v)),
                Kind::Plate => Block::Plate(plate::Plate::new(rate, v)),
                Kind::Phaser { stages } => {
                    if !phaser::STAGES.contains(stages) {
                        return Err(ChainError::Option("a phaser has 4, 6 or 8 stages"));
                    }
                    Block::Phaser(phaser::Phaser::new(rate, *stages, v))
                }
                Kind::Flanger { through_zero } => {
                    Block::Flanger(flanger::Flanger::new(rate, *through_zero, v))
                }
                Kind::Spring { springs } => {
                    if !spring::SPRINGS.contains(springs) {
                        return Err(ChainError::Option("a spring tank has 2 or 3 springs"));
                    }
                    Block::Spring(spring::Spring::new(rate, *springs, v))
                }
                Kind::Amp { cabinet } => Block::Amp(amp::Amp::new(rate, *cabinet, v)),
                Kind::Crush { filter } => Block::Crush(crush::Crush::new(rate, *filter, seed, v)),
            };
            let latency = built.latency();
            let equal_power = matches!(
                block.kind,
                Kind::Reverb
                    | Kind::Plate
                    | Kind::Impulse { .. }
                    | Kind::Delay
                    | Kind::Chorus { .. }
                    | Kind::Rotary
                    | Kind::StringResonance { .. }
                    | Kind::Spring { .. }
            );
            slots.push(Slot {
                on: true,
                gain: 1.0,
                rung: 0,
                rested: false,
                angle: util::Memo::new((0.0, 1.0)),
                equal_power,
                block: built,
                field: block.field,
                mix: util::Smooth::new(*v.last().unwrap(), rate, Param::MIX.smoothing),
                dry: Dry::new(latency),
                latency,
            });
        }
        let _ = track_keys;
        let tails: Box<[u64]> = slots.iter().map(|s| s.block.tail_frames()).collect();
        let mut chain = Self {
            ramp: (1.0 / (BYPASS_SECONDS * rate)) as f32,
            rate,
            slots: slots.into_boxed_slice(),
            addresses: addresses.into_boxed_slice(),
            values: values.into_boxed_slice(),
            key_track,
            tails,
            tail: 0,
            asleep: false,
            silent: 0,
        };
        chain.tail = chain.sum_tails();
        Ok(chain)
    }
    fn sum_tails(&self) -> u64 {
        self.tails
            .iter()
            .zip(&self.slots)
            .filter_map(|(&tail, slot)| {
                // Keep the full allowance while the switch fades or the
                // echoes ring. Once off, new dry input cannot feed them.
                let silent = !slot.on && slot.rested
                    && matches!(slot.block, Block::Delay(_) | Block::Chorus(_));
                (!silent).then_some(tail)
            })
            .fold(0u64, |a, b| a.saturating_add(b))
            .saturating_add(self.latency() as u64)
    }
    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub fn blocks(&self) -> usize {
        self.slots.len()
    }
    pub fn params(&self) -> usize {
        self.values.len()
    }
    /// The field of block `block`.
    pub fn field(&self, block: usize) -> Option<Field> {
        self.slots.get(block).map(|s| s.field)
    }
    /// Whether any block is in `field`.
    pub fn has_field(&self, field: Field) -> bool {
        self.slots.iter().any(|s| s.field == field)
    }
    /// The track a block of this chain listens to.
    pub fn key_track(&self) -> Option<usize> {
        self.key_track
    }
    /// Total latency (frames) of the blocks that delay their output.
    pub fn latency(&self) -> usize {
        self.slots.iter().map(|s| s.latency).sum()
    }
    /// How many frames after its last input the chain may still sound
    /// (reverb and echo tails, noise that follows the music);
    /// `u64::MAX` when a block sounds forever (an always-on noise floor).
    pub fn tail_frames(&self) -> u64 {
        self.tail
    }
    /// The value last set for flat parameter `index` (its target).
    pub fn value(&self, index: usize) -> Option<f64> {
        self.values.get(index).copied()
    }
    /// Set flat parameter `index` (clamped to its range; it glides there).
    /// Allocation-free.
    pub fn set(&mut self, index: usize, value: f64) -> Result<(), ChainError> {
        let address = *self.addresses.get(index).ok_or(ChainError::UnknownParam)?;
        if !value.is_finite() {
            return Err(ChainError::Range {
                block: address.block as usize,
                param: address.local as usize,
            });
        }
        let value = value.clamp(address.min, address.max);
        self.values[index] = value;
        self.wake();
        let slot = &mut self.slots[address.block as usize];
        if address.mix {
            slot.mix.set(value);
        } else {
            slot.block.set(address.local as usize, value);
        }
        let b = address.block as usize;
        self.tails[b] = self.slots[b].block.tail_frames();
        self.tail = self.sum_tails();
        Ok(())
    }
    /// Apply a batch (allocation-free); unknown indices are skipped and
    /// counted.
    pub fn apply(&mut self, set: &ParamSet) -> usize {
        set.iter()
            .filter(|(i, v)| self.set(*i, *v).is_err())
            .count()
    }
    /// The block's gain reduction meter in dB (compressors and the
    /// limiter), or a dynamic EQ band's (`band`).
    pub fn reduction(&self, block: usize, band: Option<usize>) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Compressor(c) if band.is_none() => Some(c.reduction()),
            Block::Limiter(l) if band.is_none() => Some(l.reduction()),
            Block::DynamicEq(d) => d.band_reduction(band?),
            _ => None,
        }
    }
    /// An `envelope_filter`'s frequency now (Hz): its meter.
    pub fn filter_frequency(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::EnvelopeFilter(f) => Some(f.frequency_hz()),
            _ => None,
        }
    }
    /// A `rotary`'s rotor rates now (drum, horn; Hz) and whether they are
    /// heading for fast: its meter.
    pub fn rotor_rates(&self, block: usize) -> Option<([f64; 2], bool)> {
        match &self.slots.get(block)?.block {
            Block::Rotary(r) => Some((r.rates(), r.fast())),
            _ => None,
        }
    }
    /// The first `drawbars` block's levels (the busbar gains a host hands
    /// to the engine for this bus's tonewheel voices). Allocation-free.
    pub fn drawbar_levels(&self) -> Option<[f32; drawbars::BARS]> {
        self.slots.iter().find_map(|s| match &s.block {
            Block::Drawbars(d) => Some(d.levels()),
            _ => None,
        })
    }
    /// The first per-bar `motor`'s shaft (turn, speed Hz, depth), which a
    /// host hands to the engine for this bus's voices. Allocation-free.
    pub fn bar_motor(&self) -> Option<(f64, f64, f64)> {
        self.slots.iter().find_map(|s| match &s.block {
            Block::Motor(m) => m.bar_drive(),
            _ => None,
        })
    }
    /// A `motion`'s filter cutoffs now (left, right; Hz): its meter.
    pub fn motion_cutoffs(&self, block: usize) -> Option<[f64; 2]> {
        match &self.slots.get(block)?.block {
            Block::Motion(m) => Some(m.cutoffs()),
            _ => None,
        }
    }
    /// A `motor`'s shaft turn now (0..1): its meter.
    pub fn motor_phase(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Motor(m) => Some(m.phase()),
            _ => None,
        }
    }
    /// A `transient`'s gain now (dB): its meter.
    pub fn transient_gain_db(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Transient(t) => Some(t.gain_db()),
            _ => None,
        }
    }
    /// A `tremolo`'s oscillator phase now (cycles, 0..1): its meter.
    pub fn tremolo_phase(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Tremolo(t) => Some(t.phase()),
            _ => None,
        }
    }
    /// A `phaser`'s corner frequency now (Hz, left channel): its meter.
    pub fn phaser_frequency(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Phaser(p) => Some(p.corner_hz()),
            _ => None,
        }
    }
    /// A `flanger`'s swept delay now (ms, left channel): its meter.
    pub fn flanger_delay_ms(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Flanger(f) => Some(f.delay_ms()),
            _ => None,
        }
    }
    /// A `scanner`'s rotor phase now (cycles, 0..1): its meter.
    pub fn scanner_phase(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.block {
            Block::Scanner(t) => Some(t.phase()),
            _ => None,
        }
    }
    /// Switch block `block` on or off: it crossfades over
    /// [`BYPASS_SECONDS`]. Off, a reverb, plate, spring, delay, chorus or
    /// rotary (the blocks mixed at equal power) hears silence from then on
    /// but rings out its tail at its own level while the dry signal comes
    /// back to unity; every other block crossfades to its dry signal. Once
    /// fully off (and rung out), the block is not run at all. Switched on
    /// again after resting, a block that does not ring starts from a
    /// cleared state. Allocation-free.
    pub fn set_enabled(&mut self, block: usize, on: bool) -> Result<(), ChainError> {
        let slot = self.slots.get_mut(block).ok_or(ChainError::UnknownParam)?;
        // A block switched back on during its tail may hear fresh input.
        // The next bypass gets its entire tail, even if this one never slept.
        if on && !slot.on {
            slot.rung = 0;
        }
        slot.on = on;
        self.tail = self.sum_tails();
        self.wake();
        Ok(())
    }
    /// [`Self::set_enabled`] at once, with no crossfade (a chain being
    /// prepared, before it runs).
    pub fn set_enabled_now(&mut self, block: usize, on: bool) -> Result<(), ChainError> {
        let slot = self.slots.get_mut(block).ok_or(ChainError::UnknownParam)?;
        slot.on = on;
        slot.gain = if on { 1.0 } else { 0.0 };
        slot.rested = !on;
        slot.rung = 0;
        self.tail = self.sum_tails();
        self.wake();
        Ok(())
    }
    /// Whether block `block` is on (its target).
    pub fn enabled(&self, block: usize) -> Option<bool> {
        self.slots.get(block).map(|s| s.on)
    }
    /// Whether the chain is resting now (see [`Self::process`]).
    pub fn resting(&self) -> bool {
        self.asleep
    }
    /// Run in full from the next frame (a parameter or a switch moved by
    /// hand): the chain asks again whether it rests after a while of
    /// silence.
    fn wake(&mut self) {
        self.asleep = false;
        self.silent = 0;
    }
    /// The first block that keeps the chain from resting now (whatever its
    /// input), if any: a diagnostic for tests and readings.
    #[doc(hidden)]
    pub fn restless_block(&self) -> Option<usize> {
        self.slots.iter().position(|s| {
            let dry = s.latency == 0 || s.dry.is_clear();
            !if s.on {
                s.gain == 1.0 && !s.mix.moving() && dry && s.block.rests()
            } else {
                s.rested && dry
            }
        })
    }
    /// Whether every block, fed exact silence, plays exact zeros from here
    /// on with its signal state as it is ([`Block::rests`]): no block is
    /// switching, gliding its mix or holding anything in its dry line.
    fn rests(&self) -> bool {
        self.slots.iter().all(|s| {
            let dry = s.latency == 0 || s.dry.is_clear();
            if s.on {
                s.gain == 1.0 && !s.mix.moving() && dry && s.block.rests()
            } else {
                s.rested && dry
            }
        })
    }
    /// One resting frame: each running block moves its clocks as its
    /// `process` would on the silence.
    #[inline]
    fn idle(&mut self) {
        for slot in self.slots.iter_mut() {
            if slot.on {
                slot.block.idle();
            }
        }
    }
    /// Process one stereo frame. Allocation-free.
    ///
    /// **Resting.** A chain that hears exact silence (both channels 0)
    /// asks every [`REST_CHECK`] frames whether it rests: whether every
    /// block, fed silence, would play exact zeros with its signal state
    /// staying as it is. Then, until the next sound (or a parameter or
    /// switch moved by hand), each frame only moves the blocks' clocks
    /// (LFO and rotor phases, wander, glides, envelopes decaying) exactly
    /// as running on the silence would, and plays the zeros running would
    /// have played. So a resting chain is bit for bit the running chain:
    /// what it plays when it wakes is what it would have played (the
    /// tests run chains both ways). A freshly prepared chain holds
    /// nothing, so it rests as soon as its blocks have settled on the
    /// silence (a biased saturation's offset takes about 0.1 s to leave
    /// its DC blocker).
    #[inline]
    pub fn process(&mut self, x: Stereo, keys: &Keys) -> Stereo {
        let silence = x[0] == 0.0 && x[1] == 0.0;
        if self.asleep {
            if silence {
                self.idle();
                return [0.0; 2];
            }
            self.wake();
        }
        if silence {
            self.silent += 1;
            if self.silent >= REST_CHECK {
                self.silent = 0;
                if RESTING.load(std::sync::atomic::Ordering::Relaxed) && self.rests() {
                    self.asleep = true;
                    self.idle();
                    return [0.0; 2];
                }
            }
        } else {
            self.silent = 0;
        }
        let mut y = x;
        let ramp = self.ramp;
        let mut finished = false;
        for (b, slot) in self.slots.iter_mut().enumerate() {
            if !(slot.on && slot.gain == 1.0) {
                let rested = slot.rested;
                y = Self::switching(slot, y, keys, ramp, self.tails[b]);
                finished |= !rested && slot.rested;
                continue;
            }
            let wet = slot.block.process(y, keys);
            let mix = slot.mix.next();
            y = if mix >= 1.0 {
                if slot.latency > 0 {
                    slot.dry.delay(y);
                }
                wet
            } else {
                let dry = if slot.latency > 0 {
                    slot.dry.delay(y)
                } else {
                    y
                };
                let (d, w) = if slot.equal_power {
                    let (s, c) = slot.angle.get(mix, |mix| (mix * std::f64::consts::FRAC_PI_2).sin_cos());
                    (c as f32, s as f32)
                } else {
                    (1.0 - mix as f32, mix as f32)
                };
                [dry[0] * d + wet[0] * w, dry[1] * d + wet[1] * w]
            };
        }
        if finished {
            self.tail = self.sum_tails();
        }
        [util::flush(y[0]), util::flush(y[1])]
    }
    /// A block switching on or off, or off (see [`Self::set_enabled`]).
    #[inline(never)]
    fn switching(slot: &mut Slot, y: Stereo, keys: &Keys, ramp: f32, tail: u64) -> Stereo {
        // Fully off and rung out: the dry signal, and nothing runs.
        if !slot.on && slot.rested {
            return if slot.latency > 0 { slot.dry.delay(y) } else { y };
        }
        if slot.on && slot.rested {
            // Back on after resting: a block that does not ring starts
            // clean (one that rings has rung out to silence).
            if !slot.equal_power {
                slot.block.reset();
            }
            slot.rested = false;
            slot.rung = 0;
        }
        slot.gain = if slot.on {
            (slot.gain + ramp).min(1.0)
        } else {
            (slot.gain - ramp).max(0.0)
        };
        let g = slot.gain;
        let dry = if slot.latency > 0 {
            slot.dry.delay(y)
        } else {
            y
        };
        let mix = slot.mix.next();
        let out = if slot.equal_power {
            // The input fades; what is already in the block rings on at
            // its own level while the dry signal returns to unity.
            let wet = slot.block.process([y[0] * g, y[1] * g], keys);
            let (d, w) = if mix >= 1.0 {
                (0.0, 1.0)
            } else {
                let (s, c) = slot.angle.get(mix, |mix| (mix * std::f64::consts::FRAC_PI_2).sin_cos());
                (c as f32, s as f32)
            };
            let d = d * g + (1.0 - g);
            [dry[0] * d + wet[0] * w, dry[1] * d + wet[1] * w]
        } else {
            let wet = slot.block.process(y, keys);
            let processed = if mix >= 1.0 {
                wet
            } else {
                let (d, w) = (1.0 - mix as f32, mix as f32);
                [dry[0] * d + wet[0] * w, dry[1] * d + wet[1] * w]
            };
            [
                processed[0] * g + dry[0] * (1.0 - g),
                processed[1] * g + dry[1] * (1.0 - g),
            ]
        };
        if !slot.on && g == 0.0 {
            if slot.equal_power {
                slot.rung += 1;
                if slot.rung > tail {
                    // A later time change can reach further back than the
                    // echo just heard. Discard the old history before sleep.
                    if let Block::Delay(delay) = &mut slot.block {
                        delay.reset();
                    }
                    slot.rested = true;
                }
            } else {
                slot.rested = true;
            }
        }
        out
    }
    /// Let every always-on source follow the music from now on (a noise
    /// floor's `follow` glides to 1), for a chain leaving a mixer: fed
    /// silence, it then ends ([`Self::tail_frames`] turns finite once the
    /// glide settles) instead of hissing on. Tape hiss, which follows the
    /// music already, stops holding on after it and fades out within
    /// 0.1 s. Allocation-free.
    pub fn release_sources(&mut self) {
        debug_assert_eq!(noise::PARAMS[NOISE_FOLLOW].name, "follow");
        self.wake();
        for (b, slot) in self.slots.iter_mut().enumerate() {
            match &mut slot.block {
                Block::NoiseFloor(noise) => noise.set(NOISE_FOLLOW, 1.0),
                Block::Tape(tape) => tape.release(),
                _ => continue,
            }
            self.tails[b] = slot.block.tail_frames();
        }
        self.tail = self.sum_tails();
    }
    /// Clear every history (delay lines, filters, envelopes); parameters
    /// keep their values.
    pub fn reset(&mut self) {
        self.wake();
        for slot in self.slots.iter_mut() {
            slot.block.reset();
        }
    }
}

/// The order a host processes keyed strips in, and the cycle check.
///
/// `routes[t]` holds a bit per strip (bus) track `t` sounds through;
/// `keys[s]` is the track strip `s`'s chain listens to. A strip keyed by
/// track `t` must run after every strip `t` sounds through. Returns the
/// strips of `active` in a valid order (unkeyed strips first, in their
/// given order), or the first strip that closes a cycle.
pub fn key_order(
    active: &[usize],
    routes: &[u32],
    keys: &[Option<usize>],
    out: &mut [usize],
) -> Result<usize, ChainError> {
    let mut placed = 0u32;
    let mut count = 0;
    for &s in active {
        if keys.get(s).copied().flatten().is_none() {
            out[count] = s;
            count += 1;
            placed |= 1 << s;
        }
    }
    loop {
        let mut progress = false;
        for &s in active {
            if placed & (1 << s) != 0 {
                continue;
            }
            let track = keys[s].unwrap();
            let sources = routes.get(track).copied().unwrap_or(0) & active_mask(active);
            if sources & (1 << s) != 0 {
                return Err(ChainError::KeyCycle { bus: s, track });
            }
            if sources & !placed == 0 {
                out[count] = s;
                count += 1;
                placed |= 1 << s;
                progress = true;
            }
        }
        if count == active.len() {
            return Ok(count);
        }
        if !progress {
            let s = *active.iter().find(|s| placed & (1 << **s) == 0).unwrap();
            return Err(ChainError::KeyCycle {
                bus: s,
                track: keys[s].unwrap(),
            });
        }
    }
}
fn active_mask(active: &[usize]) -> u32 {
    active.iter().fold(0, |m, s| m | (1 << s))
}
