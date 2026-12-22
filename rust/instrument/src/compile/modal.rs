//! The modal renderer family: modal-bank sources, one lowpass (optional
//! sweep), optional tremolo and pan. Compiles onto `InstrumentProfile` and
//! renders through the existing `ModalVoice` (Glass, Waves, Wurlitzer,
//! Vibraphone).
use super::{
    linear_envelope, unsupported_choice, CompiledInstrument, Compiler, Failure, Range, LEVEL, PAN,
    Q, SECONDS,
};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Env, Scope};
use crate::json::Obj;
use note_dsp::instrument::{ModeSpec, ProfileParts, Sweep, MAX_SOURCES};
use note_dsp::waveform::Waveform;
use note_dsp::{Error as DspError, VoiceParams};

/// Modal cost units. Estimates of relative per-sample work in the existing
/// `ModalVoice`; to be calibrated against measured renders later.
/// Modal cost units, in hundredths (see `compile::cost`).
pub mod cost {
    /// A direct sine oscillator (`"sine"`).
    pub const SINE_OSCILLATOR: u32 = 153;
    /// A mode's exponential decay (any mode with a `decay`). Sustained modes
    /// do not pay it.
    pub const MODE_DECAY: u32 = 79;
    /// Once per `ModalVoice` (modal and tonewheel voices) that reads any
    /// band-limited table: the table path's per-sample work beyond its
    /// oscillators.
    pub const TABLE_VOICE: u32 = 147;
    /// The voice lowpass: one mono biquad.
    pub const LOWPASS: u32 = crate::compile::blocks::cost::BIQUAD;
    /// A moving lowpass (per-sample coefficient retune).
    pub const SWEEP: u32 = 305;
    /// Equal-power pan.
    pub const PAN: u32 = 0;
    /// Voice tremolo: one sine LFO and a multiply per sample.
    pub const TREMOLO: u32 = 46;
}

/// Source type names this family compiles.
pub const SOURCE_TYPES: [&str; 3] = ["modal", "partials", "bowed"];
/// Chain block names this family compiles, in their required order.
pub const CHAIN_TYPES: [&str; 4] = ["lowpass", "tremolo", "pan", "ladder"];
/// End rules this family compiles. `release`: the voice ends after its
/// release. `max_length`: in addition, the sources stop 9 s after the note
/// starts (the struck family's rule) and the voice reports source end so the
/// host cleans it.
pub const END_RULES: [&str; 2] = ["release", "max_length"];

/// Source oscillator shapes. `Sine` is the direct sine oscillator Glass uses;
/// the others read the prepared band-limited tables (`waveform.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceWaveform {
    Sine,
    SineTable,
    Sawtooth,
    Triangle,
    Square,
}
impl SourceWaveform {
    pub const NAMES: [&'static str; 5] = ["sine", "sine_table", "sawtooth", "triangle", "square"];
    fn parse(name: &str) -> Self {
        match name {
            "sine" => Self::Sine,
            "sine_table" => Self::SineTable,
            "sawtooth" => Self::Sawtooth,
            "triangle" => Self::Triangle,
            _ => Self::Square,
        }
    }
    fn table(self) -> Option<Waveform> {
        match self {
            Self::Sine => None,
            Self::SineTable => Some(Waveform::Sine),
            Self::Sawtooth => Some(Waveform::Sawtooth),
            Self::Triangle => Some(Waveform::Triangle),
            Self::Square => Some(Waveform::Square),
        }
    }
}

const DECAY: Range = Range::Fixed(0.001, 120.0);
const RATIO: Range = Range::Fixed(0.000001, 64.0);
const CENTS: Range = Range::Fixed(-2400.0, 2400.0);
const SWEEP_SECONDS: Range = Range::Fixed(0.001, 30.0);
const TREMOLO_RATE: Range = Range::Fixed(0.01, 40.0);
/// A modal mode's level: a negative level inverts the mode.
const MODE_LEVEL: Range = Range::Fixed(-4.0, 4.0);
/// A mode's start phase, in cycles.
const PHASE: Range = Range::Fixed(0.0, 1.0);
/// A string's loss coefficient b3 (seconds): 0 to well past any string.
const STRING_LOSS: Range = Range::Fixed(0.0, 1e-6);
/// Drift: cents rms and the wander's bandwidth (Hz).
const DRIFT_CENTS: Range = Range::Fixed(0.0, 50.0);
const DRIFT_RATE: Range = Range::Fixed(0.01, 5.0);
/// When a mode starts: at the note's onset, or at its release (a key-off
/// sound, silent until then).
pub const MODE_STARTS: [&str; 2] = ["onset", "release"];

#[derive(Clone, Copy, Debug)]
struct DropRule {
    fraction: f64,
    keep_at_limit: bool,
}
#[derive(Clone, Copy, Debug)]
struct ModePlan {
    ratio: usize,
    level: usize,
    attack: usize,
    /// None sustains.
    decay: Option<usize>,
    detune: usize,
    waveform: SourceWaveform,
    drop: Option<DropRule>,
    phase: usize,
    on_release: bool,
    /// The resonator tube's share of the mode (0..1, a note expression).
    tube: usize,
}
#[derive(Clone, Copy, Debug)]
struct SourcePlan {
    first: usize,
    count: usize,
    reject_empty: bool,
}
#[derive(Clone, Copy, Debug)]
struct SweepPlan {
    from: usize,
    to: usize,
    duration: usize,
}
#[derive(Clone, Copy, Debug)]
struct TremoloPlan {
    rate: usize,
    base: usize,
    depth: usize,
}
/// A compiled modal voice: parameter indices into the instrument's params.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    sources: Vec<SourcePlan>,
    modes: Vec<ModePlan>,
    cutoff: usize,
    q: usize,
    sweep: Option<SweepPlan>,
    tremolo: Option<TremoloPlan>,
    /// The lowpass's `string_loss` (b3, seconds), a note expression.
    string_loss: Option<usize>,
    /// The voice's drift (cents rms, bandwidth Hz), note expressions.
    drift: Option<(usize, usize)>,
    /// A strike's knock (level, centre Hz, decay s), note expressions.
    knock: Option<[usize; 3]>,
    /// A string played as its partials.
    string: Option<StringPlan>,
    /// A bowed section (stick-slip).
    bowed: Option<BowedPlan>,
    /// An analog voice's ladder, envelopes and glide.
    ladder: Option<LadderPlan>,
    /// The lowpass's glide (seconds) and mono, note expressions.
    glide: Option<[usize; 2]>,
    pan: Option<usize>,
    level: usize,
    /// The `max_length` end rule: sources stop at 9 s and report source end.
    max_length: bool,
    /// `voice.parameter_start: "admission"`.
    initialize_at_admission: bool,
}

/// Compile a voice whose sources are all modal banks.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources_node = obj.req("sources")?;
    let items = sources_node.node().array()?;
    let mut sources = Vec::new();
    let mut modes = Vec::new();
    let mut drift: Option<(usize, usize)> = None;
    let mut knock: Option<[usize; 3]> = None;
    let mut string: Option<StringPlan> = None;
    let mut bowed: Option<BowedPlan> = None;
    for item in &items {
        let kind_obj = item.node().map()?;
        let kind_field = kind_obj.req("type")?;
        let kind = kind_field.node().choice(&SOURCE_TYPES).map_err(|e| {
            unsupported_choice(
                e,
                "a modal voice compiles modal, partials and bowed sources",
            )
        })?;
        if kind == "bowed" {
            if bowed.is_some() || string.is_some() {
                return Err(item.node().error(
                    ErrorKind::Unsupported,
                    "one partials or bowed source per voice",
                ));
            }
            bowed = Some(bowed_plan(c, item.node())?);
            continue;
        }
        if kind == "partials" {
            if bowed.is_some() {
                return Err(item.node().error(
                    ErrorKind::Unsupported,
                    "one partials or bowed source per voice",
                ));
            }
            if string.is_some() {
                return Err(item
                    .node()
                    .error(ErrorKind::Unsupported, "one partials source per voice"));
            }
            string = Some(string_plan(c, item.node())?);
            continue;
        }
        let src = item.node().object(&[
            "type",
            "waveform",
            "drop_above",
            "if_empty",
            "modes",
            "drift",
            "knock",
        ])?;
        if let Some(n) = src.get("knock") {
            if knock.is_some() {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    "one knock for the voice (on one source)",
                ));
            }
            let k = n.node().object(&["level", "hz", "decay"])?;
            knock = Some([
                c.param(k.req("level")?.node(), note, LEVEL)?,
                c.param(k.req("hz")?.node(), note, BODY_HZ)?,
                c.param(k.req("decay")?.node(), note, SECONDS)?,
            ]);
        }
        // Each oscillator's own pitch wander (one setting for the voice).
        if let Some(n) = src.get("drift") {
            if drift.is_some() {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    "one drift for the voice (on one source)",
                ));
            }
            let d = n.node().object(&["cents", "rate"])?;
            drift = Some((
                c.param(d.req("cents")?.node(), note, DRIFT_CENTS)?,
                c.param(d.req("rate")?.node(), note, DRIFT_RATE)?,
            ));
        }
        let waveform = match src.get("waveform") {
            Some(n) => SourceWaveform::parse(n.node().choice(&SourceWaveform::NAMES)?),
            None => SourceWaveform::Sine,
        };
        let drop = match src.get("drop_above") {
            Some(n) => {
                let d = n.node().object(&["fraction_of_sr", "at_limit"])?;
                Some(DropRule {
                    fraction: super::number_in(d.req("fraction_of_sr")?.node(), 0.01, 0.5)?,
                    keep_at_limit: match d.get("at_limit") {
                        Some(n) => n.node().choice(&["keep", "drop"])? == "keep",
                        None => true,
                    },
                })
            }
            None => None,
        };
        let reject_empty = match src.get("if_empty") {
            Some(n) => n.node().choice(&["silent", "reject"])? == "reject",
            None => false,
        };
        let modes_node = src.req("modes")?;
        let mode_items = modes_node.node().array()?;
        if mode_items.is_empty() {
            return Err(modes_node
                .node()
                .error(ErrorKind::Range, "a modal source needs at least one mode"));
        }
        let first = modes.len();
        for (i, mode) in mode_items.iter().enumerate() {
            if modes.len() == MAX_SOURCES {
                return Err(DefinitionError::new(
                    ErrorKind::TooManyModes,
                    mode.path.clone(),
                    format!(
                        "mode {} exceeds the voice's {MAX_SOURCES} source slots (all sources together)",
                        first + i + 1
                    ),
                ));
            }
            let m = mode.node().object(&[
                "ratio", "level", "attack", "decay", "detune", "waveform", "phase", "start", "tube",
            ])?;
            let tube = c.opt_param(&m, "tube", note, PHASE, 0.0)?;
            let ratio = c.param(m.req("ratio")?.node(), note, RATIO)?;
            let level = c.param(m.req("level")?.node(), note, MODE_LEVEL)?;
            let phase = c.opt_param(&m, "phase", note, PHASE, 0.0)?;
            let on_release = match m.get("start") {
                Some(n) => n.node().choice(&MODE_STARTS)? == "release",
                None => false,
            };
            let attack = c.opt_param(&m, "attack", note, SECONDS, 0.0)?;
            let decay = match m.get("decay") {
                Some(n) if !n.value.is_null() => Some(c.param(n.node(), note, DECAY)?),
                _ => None,
            };
            let detune = c.opt_param(&m, "detune", note, CENTS, 0.0)?;
            let waveform = match m.get("waveform") {
                Some(n) => SourceWaveform::parse(n.node().choice(&SourceWaveform::NAMES)?),
                None => waveform,
            };
            modes.push(ModePlan {
                ratio,
                level,
                attack,
                decay,
                detune,
                waveform,
                drop,
                phase,
                on_release,
                tube,
            });
        }
        sources.push(SourcePlan {
            first,
            count: modes.len() - first,
            reject_empty,
        });
    }

    let chain_node = obj.req("chain")?;
    let chain = chain_node.node().array()?;
    let mut lowpass: Option<(usize, usize, Option<SweepPlan>)> = None;
    let mut tremolo = None;
    let mut string_loss = None;
    let mut ladder: Option<LadderPlan> = None;
    let mut glide: Option<[usize; 2]> = None;
    let mut pan = None;
    for block in &chain {
        let kind_obj = block.node().map()?;
        let kind = kind_obj.req("type")?;
        let kind = kind.node().choice(&CHAIN_TYPES).map_err(|e| {
            unsupported_choice(e, "a modal voice compiles lowpass, tremolo and pan")
        })?;
        match kind {
            "lowpass" => {
                if lowpass.is_some() || tremolo.is_some() || pan.is_some() {
                    return Err(block.node().error(
                        ErrorKind::Unsupported,
                        "the voice has one lowpass, before any tremolo and pan",
                    ));
                }
                let lp = block
                    .node()
                    .object(&["type", "cutoff", "q", "sweep", "string_loss", "glide", "mono"])?;
                if lp.get("glide").is_some() || lp.get("mono").is_some() {
                    if ladder.is_some() || string.is_some() || bowed.is_some() {
                        return Err(block.node().error(
                            ErrorKind::Unsupported,
                            "a lowpass glides a voice of modes alone (a ladder has its own glide)",
                        ));
                    }
                    glide = Some([
                        c.opt_param(&lp, "glide", note, NONNEG, 0.0)?,
                        c.opt_param(&lp, "mono", note, UNIT, 0.0)?,
                    ]);
                }
                if let Some(n) = lp.get("string_loss") {
                    string_loss = Some(c.param(n.node(), note, STRING_LOSS)?);
                }
                let range = if lp.get("sweep").is_some() {
                    super::SWEEP_HZ
                } else {
                    Range::Cutoff
                };
                let cutoff = c.param(lp.req("cutoff")?.node(), note, range)?;
                let q = c.opt_param(&lp, "q", note, Q, 0.707)?;
                let sweep = match lp.get("sweep") {
                    Some(n) => {
                        let s = n.node().object(&["from", "to", "duration"])?;
                        let inputs = note | (1 << slot::CUTOFF);
                        Some(SweepPlan {
                            from: c.opt_param_expr(&s, "from", inputs, "cutoff")?,
                            to: c.opt_param_expr(&s, "to", inputs, "cutoff")?,
                            duration: c.param(s.req("duration")?.node(), note, SWEEP_SECONDS)?,
                        })
                    }
                    None => None,
                };
                lowpass = Some((cutoff, q, sweep));
            }
            "ladder" => {
                if ladder.is_some() || lowpass.is_some() || tremolo.is_some() || pan.is_some() {
                    return Err(block.node().error(
                        ErrorKind::Unsupported,
                        "the voice has one ladder, first in its chain",
                    ));
                }
                ladder = Some(ladder_plan(c, block.node())?);
            }
            "tremolo" => {
                // ModalVoice applies tremolo to the filtered signal, before the pan.
                if lowpass.is_none() || tremolo.is_some() || pan.is_some() {
                    return Err(block.node().error(
                        ErrorKind::Unsupported,
                        "the voice has one tremolo, after the lowpass and before any pan",
                    ));
                }
                let t = block.node().object(&["type", "rate", "base", "depth"])?;
                tremolo = Some(TremoloPlan {
                    rate: c.param(t.req("rate")?.node(), note, TREMOLO_RATE)?,
                    base: c.param(t.req("base")?.node(), note, LEVEL)?,
                    depth: c.param(t.req("depth")?.node(), note, LEVEL)?,
                });
            }
            _ => {
                if pan.is_some() {
                    return Err(block
                        .node()
                        .error(ErrorKind::Unsupported, "the voice has one pan"));
                }
                let p = block.node().object(&["type", "position"])?;
                pan = Some(c.param(p.req("position")?.node(), note, PAN)?);
            }
        }
    }
    let (cutoff, q, sweep) = lowpass.ok_or_else(|| {
        chain_node.node().error(
            ErrorKind::Unsupported,
            "a modal voice requires one lowpass in the chain",
        )
    })?;

    let level = linear_envelope(c, obj)?;
    let max_length = match obj.get("ends") {
        Some(n) => {
            n.node()
                .choice(&END_RULES)
                .map_err(|e| unsupported_choice(e, "a modal voice ends by release or max_length"))?
                == "max_length"
        }
        None => false,
    };
    let initialize_at_admission = super::parameter_start(obj, true)?;
    Ok(Plan {
        sources,
        modes,
        cutoff,
        q,
        sweep,
        tremolo,
        string_loss,
        drift,
        knock,
        string,
        bowed,
        ladder,
        glide,
        pan,
        level,
        max_length,
        initialize_at_admission,
    })
}

impl Plan {
    /// Estimated per-voice cost and its breakdown for the budget message.
    pub(crate) fn cost(&self) -> (u32, String) {
        use super::blocks::cost::TABLE_OSCILLATOR;
        let mut cost = super::cost::ENVELOPE + cost::LOWPASS;
        if self.needs_waveforms() {
            cost += cost::TABLE_VOICE;
        }
        for mode in &self.modes {
            cost += if mode.waveform == SourceWaveform::Sine {
                cost::SINE_OSCILLATOR
            } else {
                TABLE_OSCILLATOR
            };
            if mode.decay.is_some() {
                cost += cost::MODE_DECAY;
            }
        }
        if self.sweep.is_some() {
            cost += cost::SWEEP;
        }
        if self.tremolo.is_some() {
            cost += cost::TREMOLO;
        }
        if self.pan.is_some() {
            cost += cost::PAN;
        }
        use super::cost::shown;
        (
            cost,
            format!(
                "sine oscillator {}, table oscillator {}, table voice {}, mode decay {}, lowpass {}, sweep {}, tremolo {}, pan {}, envelope {}",
                shown(cost::SINE_OSCILLATOR),
                shown(TABLE_OSCILLATOR),
                shown(cost::TABLE_VOICE),
                shown(cost::MODE_DECAY),
                shown(cost::LOWPASS),
                shown(cost::SWEEP),
                shown(cost::TREMOLO),
                shown(cost::PAN),
                shown(super::cost::ENVELOPE)
            ),
        )
    }
    pub(crate) fn needs_waveforms(&self) -> bool {
        self.modes
            .iter()
            .any(|m| m.waveform != SourceWaveform::Sine)
    }

    /// This note's modal profile parts. The input checks follow
    /// `InstrumentProfile::new`, so invalid notes fail with the same error.
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
    ) -> std::result::Result<ProfileParts, Failure> {
        if !sr.is_finite() || sr <= 0.0 {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        if ![p.midi, p.velocity, p.release]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let hz = super::frequency(p.midi);
        if !hz.is_finite()
            || ![p.start_time, p.brightness, p.volume, p.attack]
                .into_iter()
                .all(f64::is_finite)
            || !(p.volume as f32).is_finite()
        {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let mut env: Env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize, env: &Env| inst.eval(index, env, sr, strict);
        let level = get(self.level, &env)?;
        let attack = get(inst.attack, &env)?;
        let release = get(inst.release, &env)?;
        let mut modes = [ModeSpec::default(); MAX_SOURCES];
        let mut mode_mask = 0u32;
        for (i, m) in self.modes.iter().enumerate() {
            let ratio = get(m.ratio, &env)?;
            let mode_attack = get(m.attack, &env)?;
            let mut decay = match m.decay {
                Some(d) => get(d, &env)?,
                None => f64::INFINITY,
            };
            if decay <= mode_attack {
                if strict {
                    return Err(Failure::Rule(
                        m.decay.unwrap_or(m.attack),
                        "mode decay must be longer than its attack",
                    ));
                }
                decay = mode_attack + 0.001;
            }
            modes[i] = ModeSpec {
                ratio,
                level: get(m.level, &env)?,
                attack: mode_attack,
                decay,
                detune: get(m.detune, &env)?,
                waveform: m.waveform.table(),
                phase: get(m.phase, &env)?,
                on_release: m.on_release,
                tube: get(m.tube, &env)? as f32,
            };
            let keep = match m.drop {
                None => true,
                Some(rule) if rule.keep_at_limit => hz * ratio <= sr * rule.fraction,
                Some(rule) => hz * ratio < sr * rule.fraction,
            };
            if keep {
                mode_mask |= 1 << i;
            }
        }
        // The voice reports source end from its first mode, so with the
        // `max_length` rule that mode must be the lowest (the last any drop
        // rule removes).
        if strict
            && self.max_length
            && modes[1..self.modes.len()]
                .iter()
                .any(|m| m.ratio < modes[0].ratio)
        {
            return Err(Failure::Rule(
                self.modes[0].ratio,
                "with ends: \"max_length\" the first mode must have the lowest ratio (the voice reports source end from it)",
            ));
        }
        for source in &self.sources {
            let bits = ((1u32 << source.count) - 1) << source.first;
            if source.reject_empty && mode_mask & bits == 0 {
                return Err(Failure::Dsp(DspError::InvalidParameter));
            }
        }
        let cutoff = get(self.cutoff, &env)?;
        let q = get(self.q, &env)?;
        let (cutoff, filter_sweep) = match self.sweep {
            Some(sweep) => {
                env[slot::CUTOFF] = cutoff;
                let from = get(sweep.from, &env)? as f32;
                let to = get(sweep.to, &env)? as f32;
                let seconds = get(sweep.duration, &env)?;
                // The lowpass keeps its own Q while it sweeps.
                (
                    from as f64,
                    Some(Sweep {
                        from,
                        to,
                        seconds,
                        q,
                    }),
                )
            }
            None => (cutoff, None),
        };
        let tremolo = match self.tremolo {
            Some(t) => Some((get(t.rate, &env)?, get(t.base, &env)?, get(t.depth, &env)?)),
            None => None,
        };
        let pan = match self.pan {
            Some(index) => Some(get(index, &env)?),
            None => None,
        };
        Ok(ProfileParts {
            attack,
            level,
            release,
            mode_mask,
            modes,
            cutoff,
            q,
            pan,
            tremolo,
            notify_source_end: self.max_length,
            filter_sweep,
            string_loss: match self.string_loss {
                Some(i) => get(i, &env)?,
                None => 0.0,
            },
            knock: match self.knock {
                Some([l, h, d]) => Some([
                    get(l, &env)? as f32,
                    get(h, &env)? as f32,
                    get(d, &env)? as f32,
                ]),
                None => None,
            },
            drift: match self.drift {
                Some((cents, rate)) => Some((get(cents, &env)?, get(rate, &env)?)),
                None => None,
            },
            string: match &self.string {
                Some(s) => {
                    let mut profile = s.evaluate(&|i| get(i, &env))?;
                    // Only Pocket Bass couples the string and body through the bridge.
                    if inst.interaction == Some(super::Interaction::CoupledBridge) && profile.players == 1 {
                        profile.pluck_body = inst
                            .macro_value(controls, "k2")
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0) as f32;
                    }
                    Some(profile)
                }
                None => None,
            },
            bowed: match &self.bowed {
                Some(b) => Some(b.evaluate(&|i| get(i, &env))?),
                None => None,
            },
            synth: match &self.ladder {
                Some(l) => Some(l.evaluate(&|i| get(i, &env))?),
                None => None,
            },
            glide: match self.glide {
                Some([seconds, mono]) => Some(note_dsp::instrument::Glide {
                    seconds: get(seconds, &env)? as f32,
                    mono: get(mono, &env)? > 0.5,
                }),
                None => None,
            },
            initialize_at_admission: self.initialize_at_admission,
        })
    }
}

/// A `partials` source: a plucked or bowed string as its partials
/// (`note_dsp::partials`). Every field a note expression.
#[derive(Clone, Debug)]
struct StringPlan {
    bow: bool,
    position: usize,
    width_or_attack: usize,
    partials: usize,
    level: usize,
    stiffness: usize,
    loss: [usize; 2],
    release: [usize; 2],
    pickup: Option<usize>,
    body: Vec<[usize; 3]>,
    players: usize,
    detune: usize,
    stagger: usize,
    vibrato: [usize; 3],
    noise: [usize; 2],
    glide: [usize; 2],
    onset: usize,
    fret: [usize; 2],
}
const FRACTION: Range = Range::Fixed(0.0, 0.5);
const COUNT_PARTIALS: Range = Range::Fixed(1.0, note_dsp::partials::MAX_PARTIALS as f64);
const COUNT_PLAYERS: Range = Range::Fixed(1.0, note_dsp::partials::MAX_PLAYERS as f64);
const NONNEG: Range = Range::Fixed(0.0, 1.0e6);
const BODY_HZ: Range = Range::Fixed(10.0, 20000.0);
const BODY_Q: Range = Range::Fixed(0.1, 200.0);
/// How much brighter the frets strike the upper partials, 0..100 times.
const FRET_GAIN: Range = Range::Fixed(0.0, 100.0);

fn string_plan(c: &mut Compiler, node: crate::json::Node) -> Result<StringPlan> {
    let note = Scope::NOTE;
    let o = node.object(&[
        "type",
        "excitation",
        "position",
        "width",
        "attack",
        "partials",
        "level",
        "stiffness",
        "loss",
        "release",
        "pickup",
        "body",
        "players",
        "detune",
        "stagger",
        "vibrato",
        "noise",
        "glide",
        "onset",
        "fret",
    ])?;
    let bow = o.req("excitation")?.node().choice(&["pluck", "bow"])? == "bow";
    let pair = |c: &mut Compiler, key: &str| -> Result<[usize; 2]> {
        match o.get(key) {
            Some(n) => {
                let p = n.node().object(&["b1", "b3"])?;
                Ok([
                    c.param(p.req("b1")?.node(), note, NONNEG)?,
                    c.param(p.req("b3")?.node(), note, NONNEG)?,
                ])
            }
            None => Ok([
                c.constant("partials", 0.0, NONNEG),
                c.constant("partials", 0.0, NONNEG),
            ]),
        }
    };
    let loss = pair(c, "loss")?;
    let release = pair(c, "release")?;
    let mut body = Vec::new();
    if let Some(n) = o.get("body") {
        let list = n.node().array()?;
        if list.len() > note_dsp::partials::MAX_RESONANCES {
            return Err(n
                .node()
                .error(ErrorKind::Range, "at most 8 body resonances"));
        }
        for r in &list {
            let r = r.node().object(&["hz", "q", "gain"])?;
            body.push([
                c.param(r.req("hz")?.node(), note, BODY_HZ)?,
                c.param(r.req("q")?.node(), note, BODY_Q)?,
                c.param(r.req("gain")?.node(), note, LEVEL)?,
            ]);
        }
    }
    let vibrato = match o.get("vibrato") {
        Some(n) => {
            let v = n.node().object(&["rate", "depth", "delay"])?;
            [
                c.param(v.req("rate")?.node(), note, NONNEG)?,
                c.param(v.req("depth")?.node(), note, NONNEG)?,
                c.opt_param(&v, "delay", note, NONNEG, 0.0)?,
            ]
        }
        None => [
            c.constant("partials", 0.0, NONNEG),
            c.constant("partials", 0.0, NONNEG),
            c.constant("partials", 0.0, NONNEG),
        ],
    };
    let noise = match o.get("noise") {
        Some(n) => {
            let v = n.node().object(&["level", "hz"])?;
            [
                c.param(v.req("level")?.node(), note, LEVEL)?,
                c.param(v.req("hz")?.node(), note, BODY_HZ)?,
            ]
        }
        None => [
            c.constant("partials", 0.0, NONNEG),
            c.constant("partials", 1000.0, BODY_HZ),
        ],
    };
    let glide = match o.get("glide") {
        Some(n) => {
            let v = n.node().object(&["cents", "time"])?;
            [
                c.param(v.req("cents")?.node(), note, NONNEG)?,
                c.param(v.req("time")?.node(), note, NONNEG)?,
            ]
        }
        None => [
            c.constant("partials", 0.0, NONNEG),
            c.constant("partials", 0.0, NONNEG),
        ],
    };
    let fret = match o.get("fret") {
        Some(n) => {
            let v = n.node().object(&["level", "hz"])?;
            [
                c.param(v.req("level")?.node(), note, FRET_GAIN)?,
                c.param(v.req("hz")?.node(), note, BODY_HZ)?,
            ]
        }
        None => [
            c.constant("partials", 0.0, NONNEG),
            c.constant("partials", 3000.0, BODY_HZ),
        ],
    };
    let shape_key = if bow { "attack" } else { "width" };
    Ok(StringPlan {
        bow,
        position: c.param(o.req("position")?.node(), note, FRACTION)?,
        width_or_attack: c.opt_param(
            &o,
            shape_key,
            note,
            if bow { SECONDS } else { FRACTION },
            0.0,
        )?,
        partials: c.param(o.req("partials")?.node(), note, COUNT_PARTIALS)?,
        level: c.param(o.req("level")?.node(), note, LEVEL)?,
        stiffness: c.opt_param(&o, "stiffness", note, NONNEG, 0.0)?,
        loss,
        release,
        pickup: match o.get("pickup") {
            Some(n) => Some(c.param(n.node(), note, FRACTION)?),
            None => None,
        },
        body,
        players: c.opt_param(&o, "players", note, COUNT_PLAYERS, 1.0)?,
        detune: c.opt_param(&o, "detune", note, NONNEG, 0.0)?,
        stagger: c.opt_param(&o, "stagger", note, NONNEG, 0.0)?,
        vibrato,
        noise,
        glide,
        onset: c.opt_param(&o, "onset", note, SECONDS, 0.0)?,
        fret,
    })
}
impl Plan {
    pub(super) fn can_couple_bridge(&self) -> bool {
        self.string.as_ref().is_some_and(|s| !s.bow)
    }
    pub(super) fn can_free_run(&self) -> bool {
        self.modes.len() == 4 && self.ladder.is_some() && self.drift.is_some()
    }
    /// The voice plays a string from the engine's partial banks.
    pub(crate) fn has_string(&self) -> bool {
        self.string.is_some()
    }
    /// The voice plays a bowed section from the engine's pool.
    pub(crate) fn has_bowed(&self) -> bool {
        self.bowed.is_some()
    }
    /// Whether this note plays one at a time (its filter's `mono`).
    pub(crate) fn mono(parts: &ProfileParts) -> bool {
        parts.synth.is_some_and(|s| s.mono) || parts.glide.is_some_and(|g| g.mono)
    }
    /// Whether a legato note takes the lowpass and level of its own key.
    pub(crate) fn glides(&self) -> bool {
        self.glide.is_some()
    }
    /// Whether a held note follows any control (a `live` list).
    pub(crate) fn has_live(&self) -> bool {
        self.ladder.as_ref().is_some_and(|l| l.live != 0)
            || self.bowed.as_ref().is_some_and(|b| b.live != 0)
    }
    /// A held note's live values from its re-evaluated parts (`parts` at
    /// the new controls).
    pub(crate) fn live_values(&self, parts: &ProfileParts) -> note_dsp::LiveValues {
        let mut values = note_dsp::LiveValues::default();
        if let (Some(l), Some(p)) = (&self.ladder, parts.synth) {
            values.synth = note_dsp::synth::Live {
                mask: l.live,
                cutoff: p.cutoff,
                env_octaves: p.env_octaves,
                resonance: p.resonance,
                drive: p.drive,
                output: p.output,
            };
        }
        if let (Some(b), Some(p)) = (&self.bowed, parts.bowed) {
            values.bowed = note_dsp::bowed::Live {
                mask: b.live,
                speed: p.speed,
                pressure: p.pressure,
                position: p.position,
            };
        }
        values
    }
}
impl StringPlan {
    fn evaluate(
        &self,
        get: &dyn Fn(usize) -> std::result::Result<f64, Failure>,
    ) -> std::result::Result<note_dsp::partials::Profile, Failure> {
        use note_dsp::partials::{Excitation, Profile, Resonance, MAX_RESONANCES};
        let f = |i: usize| get(i).map(|v| v as f32);
        let mut body = [Resonance::default(); MAX_RESONANCES];
        for (slot, r) in body.iter_mut().zip(&self.body) {
            *slot = Resonance {
                hz: f(r[0])?,
                q: f(r[1])?,
                gain: f(r[2])?,
            };
        }
        Ok(Profile {
            excitation: if self.bow {
                Excitation::Bow {
                    position: f(self.position)?,
                    attack: f(self.width_or_attack)?,
                }
            } else {
                Excitation::Pluck {
                    position: f(self.position)?,
                    width: f(self.width_or_attack)?,
                }
            },
            partials: get(self.partials)?.round() as usize,
            level: f(self.level)?,
            stiffness: f(self.stiffness)?,
            loss: [f(self.loss[0])?, f(self.loss[1])?],
            release: [f(self.release[0])?, f(self.release[1])?],
            pickup: match self.pickup {
                Some(i) => Some(f(i)?),
                None => None,
            },
            body,
            body_count: self.body.len(),
            pluck_body: 0.0,
            players: get(self.players)?.round() as usize,
            detune: f(self.detune)?,
            stagger: f(self.stagger)?,
            vibrato: [
                f(self.vibrato[0])?,
                f(self.vibrato[1])?,
                f(self.vibrato[2])?,
            ],
            noise: [f(self.noise[0])?, f(self.noise[1])?],
            glide: [f(self.glide[0])?, f(self.glide[1])?],
            onset: f(self.onset)?,
            fret: [f(self.fret[0])?, f(self.fret[1])?],
        })
    }
}

const COUNT_BOWED_PLAYERS: Range = Range::Fixed(1.0, note_dsp::bowed::MAX_PLAYERS as f64);
/// A `bowed` source: a section of bowed strings, each player's string
/// driven by stick-slip (`note_dsp::bowed`). Every field a note expression.
#[derive(Clone, Debug)]
struct BowedPlan {
    players: usize,
    position: usize,
    pressure: usize,
    speed: usize,
    attack: usize,
    bite: usize,
    settle: usize,
    release: usize,
    vibrato: [usize; 3],
    detune: usize,
    stagger: usize,
    noise: usize,
    brightness: usize,
    loss: usize,
    body: usize,
    bow_change: usize,
    level: usize,
    width: usize,
    /// The fields a held note follows (`note_dsp::bowed::LIVE_*`).
    live: u8,
}
const BOW_POSITION: Range = Range::Fixed(0.01, 0.45);
const BOW_WIDTH: Range = Range::Fixed(0.0, 0.2);
const UNIT: Range = Range::Fixed(0.0, 1.0);
const BOW_SPEED: Range = Range::Fixed(0.001, 5.0);
const BITE: Range = Range::Fixed(1.0, 10.0);
const HARMONICS: Range = Range::Fixed(0.5, 1000.0);
const BRIDGE_LOSS: Range = Range::Fixed(0.0, 0.49);
const BODY_SCALE: Range = Range::Fixed(0.05, 4.0);

fn bowed_plan(c: &mut Compiler, node: crate::json::Node) -> Result<BowedPlan> {
    let note = Scope::NOTE;
    let o = node.object(&[
        "type",
        "players",
        "position",
        "pressure",
        "speed",
        "attack",
        "bite",
        "settle",
        "release",
        "vibrato",
        "detune",
        "stagger",
        "noise",
        "brightness",
        "loss",
        "body",
        "bow_change",
        "level",
        "width",
        "live",
    ])?;
    let vibrato = match o.get("vibrato") {
        Some(n) => {
            let v = n.node().object(&["rate", "depth", "delay"])?;
            [
                c.param(v.req("rate")?.node(), note, NONNEG)?,
                c.param(v.req("depth")?.node(), note, NONNEG)?,
                c.opt_param(&v, "delay", note, NONNEG, 0.0)?,
            ]
        }
        None => [
            c.constant("bowed", 0.0, NONNEG),
            c.constant("bowed", 0.0, NONNEG),
            c.constant("bowed", 0.0, NONNEG),
        ],
    };
    Ok(BowedPlan {
        players: c.opt_param(&o, "players", note, COUNT_BOWED_PLAYERS, 1.0)?,
        position: c.param(o.req("position")?.node(), note, BOW_POSITION)?,
        pressure: c.param(o.req("pressure")?.node(), note, UNIT)?,
        speed: c.param(o.req("speed")?.node(), note, BOW_SPEED)?,
        attack: c.opt_param(&o, "attack", note, SECONDS, 0.05)?,
        bite: c.opt_param(&o, "bite", note, BITE, 1.0)?,
        settle: c.opt_param(&o, "settle", note, NONNEG, 0.0)?,
        release: c.opt_param(&o, "release", note, SECONDS, 0.1)?,
        vibrato,
        detune: c.opt_param(&o, "detune", note, NONNEG, 0.0)?,
        stagger: c.opt_param(&o, "stagger", note, NONNEG, 0.0)?,
        noise: c.opt_param(&o, "noise", note, UNIT, 0.0)?,
        brightness: c.opt_param(&o, "brightness", note, HARMONICS, 16.0)?,
        loss: c.opt_param(&o, "loss", note, BRIDGE_LOSS, 0.02)?,
        body: c.opt_param(&o, "body", note, BODY_SCALE, 1.0)?,
        bow_change: c.opt_param(&o, "bow_change", note, NONNEG, 0.0)?,
        width: c.opt_param(&o, "width", note, BOW_WIDTH, 0.0)?,
        live: live_mask(&o, &BOWED_LIVE)?,
        level: c.param(o.req("level")?.node(), note, LEVEL)?,
    })
}
impl BowedPlan {
    fn evaluate(
        &self,
        get: &dyn Fn(usize) -> std::result::Result<f64, Failure>,
    ) -> std::result::Result<note_dsp::bowed::Profile, Failure> {
        let f = |i: usize| get(i).map(|v| v as f32);
        Ok(note_dsp::bowed::Profile {
            players: get(self.players)?.round() as usize,
            position: f(self.position)?,
            pressure: f(self.pressure)?,
            speed: f(self.speed)?,
            attack: f(self.attack)?,
            bite: f(self.bite)?,
            settle: f(self.settle)?,
            release: f(self.release)?,
            vibrato: [
                f(self.vibrato[0])?,
                f(self.vibrato[1])?,
                f(self.vibrato[2])?,
            ],
            detune: f(self.detune)?,
            stagger: f(self.stagger)?,
            noise: f(self.noise)?,
            brightness: f(self.brightness)?,
            loss: f(self.loss)?,
            body: f(self.body)?,
            width: f(self.width)?,
            bow_change: f(self.bow_change)?,
            level: f(self.level)?,
        })
    }
}

/// A `ladder` chain block: an analog voice's filter and envelopes
/// (`note_dsp::synth`). Every field a note expression.
#[derive(Clone, Debug)]
struct LadderPlan {
    cutoff: usize,
    env_octaves: usize,
    resonance: usize,
    drive: usize,
    output: usize,
    filter_env: [usize; 4],
    amp_env: [usize; 4],
    glide: usize,
    /// One note at a time above 0.5 (a note expression, 0..1).
    mono: usize,
    /// The fields a held note follows (`note_dsp::synth::LIVE_*`).
    live: u8,
}
/// The ladder's fields that may be live, in `note_dsp::synth::LIVE_*` bit
/// order.
const LADDER_LIVE: [&str; 5] = ["cutoff", "env_octaves", "resonance", "drive", "output"];
/// The bowed source's, in `note_dsp::bowed::LIVE_*` bit order.
const BOWED_LIVE: [&str; 3] = ["speed", "pressure", "position"];
/// A `live` list: the fields a held note re-reads when the controls move,
/// as a mask (bit i for `names[i]`).
fn live_mask(o: &Obj, names: &[&str]) -> Result<u8> {
    let Some(field) = o.get("live") else {
        return Ok(0);
    };
    let mut mask = 0u8;
    for item in &field.node().array()? {
        let name = item.node().choice(names)?;
        let bit = names.iter().position(|n| *n == name).expect("chosen");
        mask |= 1 << bit;
    }
    Ok(mask)
}
const LADDER_HZ: Range = Range::Fixed(5.0, 40000.0);
const OCTAVES: Range = Range::Fixed(-10.0, 10.0);
const RESONANCE: Range = Range::Fixed(0.0, 4.5);
const DRIVE: Range = Range::Fixed(0.05, 20.0);
const OUTPUT: Range = Range::Fixed(0.0, 16.0);
const SUSTAIN: Range = Range::Fixed(0.0, 1.0);

fn ladder_plan(c: &mut Compiler, node: crate::json::Node) -> Result<LadderPlan> {
    let note = Scope::NOTE;
    let o = node.object(&[
        "type",
        "cutoff",
        "env_octaves",
        "resonance",
        "drive",
        "output",
        "filter_env",
        "amp_env",
        "glide",
        "mono",
        "live",
    ])?;
    let adsr = |c: &mut Compiler, key: &str| -> Result<[usize; 4]> {
        let field = o.req(key)?;
        let e = field
            .node()
            .object(&["attack", "decay", "sustain", "release"])?;
        Ok([
            c.param(e.req("attack")?.node(), note, NONNEG)?,
            c.param(e.req("decay")?.node(), note, NONNEG)?,
            c.param(e.req("sustain")?.node(), note, SUSTAIN)?,
            c.param(e.req("release")?.node(), note, NONNEG)?,
        ])
    };
    let filter_env = adsr(c, "filter_env")?;
    let amp_env = adsr(c, "amp_env")?;
    Ok(LadderPlan {
        cutoff: c.param(o.req("cutoff")?.node(), note, LADDER_HZ)?,
        env_octaves: c.opt_param(&o, "env_octaves", note, OCTAVES, 0.0)?,
        resonance: c.opt_param(&o, "resonance", note, RESONANCE, 0.0)?,
        drive: c.opt_param(&o, "drive", note, DRIVE, 1.0)?,
        output: c.opt_param(&o, "output", note, OUTPUT, 1.0)?,
        filter_env,
        amp_env,
        glide: c.opt_param(&o, "glide", note, NONNEG, 0.0)?,
        mono: c.opt_param(&o, "mono", note, UNIT, 0.0)?,
        live: live_mask(&o, &LADDER_LIVE)?,
    })
}
impl LadderPlan {
    fn evaluate(
        &self,
        get: &dyn Fn(usize) -> std::result::Result<f64, Failure>,
    ) -> std::result::Result<note_dsp::synth::Profile, Failure> {
        use note_dsp::synth::{Adsr, Profile};
        let f = |i: usize| get(i).map(|v| v as f32);
        let adsr = |e: [usize; 4]| -> std::result::Result<Adsr, Failure> {
            Ok(Adsr {
                attack: f(e[0])?,
                decay: f(e[1])?,
                sustain: f(e[2])?,
                release: f(e[3])?,
            })
        };
        Ok(Profile {
            cutoff: f(self.cutoff)?,
            env_octaves: f(self.env_octaves)?,
            resonance: f(self.resonance)?,
            drive: f(self.drive)?,
            output: f(self.output)?,
            filter_env: adsr(self.filter_env)?,
            amp_env: adsr(self.amp_env)?,
            glide: f(self.glide)?,
            mono: get(self.mono)? > 0.5,
        })
    }
}
