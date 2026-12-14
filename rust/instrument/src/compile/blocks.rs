//! Blocks the tine and string families share: the instrument scope
//! (`instrument.modulators`), modulated parameters, multi-stage exponential
//! levels, noise sources, biquad blocks and the 2x shaper. Each parses at its
//! own JSON path and evaluates without allocating.
use super::{number_in, unsupported_choice, CompiledInstrument, Compiler, Failure, Range, Q};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{Env, Scope};
use crate::json::{Node, Obj, Owned};
use note_dsp::blocks::{Fade, Filter, NoiseBurst, Rounding, Stages, MAX_STAGES};
use note_dsp::scope::{Lfo, Modulator, ScopeProfile, MAX_LFOS, MAX_MODULATORS};

/// Cost units of blocks more than one family uses, in hundredths (see
/// `compile::cost`).
pub mod cost {
    /// A band-limited table oscillator (modal table modes, drawbars, the
    /// tine and string oscillators), without a mode decay.
    pub const TABLE_OSCILLATOR: u32 = 303;
    /// A multi-stage exponential level while a stage runs.
    pub const STAGES: u32 = 45;
    /// An interpolated read of a prepared noise burst while it plays; its
    /// filter is a [`BIQUAD`].
    pub const NOISE: u32 = 41;
    /// Any mono biquad (lowpass, highpass, bandpass, shelves, the noise
    /// filters).
    pub const BIQUAD: u32 = 29;
    /// The 2x oversampled shaper: two 128-tap half-band filters and two
    /// curve reads per sample.
    pub const SHAPER_2X: u32 = 697;
    /// A pan position that follows a modulator (recomputed every sample),
    /// on top of the pan itself.
    pub const MOVING_PAN: u32 = 3;
    /// One oscillator whose detune follows a modulator (its increment is
    /// recomputed every sample).
    pub const MODULATED_DETUNE: u32 = 71;
}

/// Shaper curves the engine prepares, by family: `rhodes` (tine) and `tape`
/// (string); `pickup` (tine) computes the magnetic/reed pickup instead of
/// reading a prepared table.
pub const SHAPER_CURVES: [&str; 3] = ["rhodes", "tape", "pickup"];
/// LFO shapes an instrument-scope modulator can use. `sine` reads its
/// family's prepared sine table.
pub const LFO_SHAPES: [&str; 1] = ["sine"];

pub(crate) const STAGE_LEVEL: Range = Range::Fixed(0.000001, 4.0);
pub(crate) const STAGE_SECONDS: Range = Range::Fixed(0.0001, 60.0);
/// Hz; filters built from these clamp to sr/2 themselves.
pub(crate) const FREQUENCY: Range = Range::Fixed(0.0, 100000.0);
pub(crate) const GAIN_DB: Range = Range::Fixed(-40.0, 40.0);
pub(crate) const RATIO: Range = Range::Fixed(0.000001, 64.0);
pub(crate) const CENTS: Range = Range::Fixed(-2400.0, 2400.0);
/// LFO rate bounds in Hz.
const LFO_RATE: (f64, f64) = (0.001, 40.0);
const LFO_DEPTH: f64 = 2400.0;

/// The instrument scope: modulator names (in order) and their profile.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScopePlan {
    pub names: Vec<String>,
    pub profile: ScopeProfile,
    pub path: String,
}
impl ScopePlan {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
    /// Sum of a modulator's LFO depths (its largest swing).
    pub fn swing(&self, modulator: Option<usize>) -> f64 {
        modulator.map_or(0.0, |m| {
            let m = &self.profile.modulators[m];
            m.lfos[..m.count]
                .iter()
                .map(|l| f64::from(l.depth.abs()))
                .sum()
        })
    }
}

/// `instrument`: `{ "modulators": [{ "name", "lfos": [{ "shape", "rate",
/// "depth" }] }] }`. Numbers only: the instrument scope has no note.
pub(crate) fn scope(root: &Obj, named: &[(String, usize)]) -> Result<ScopePlan> {
    let Some(node) = root.get("instrument") else {
        return Ok(ScopePlan {
            path: "$.instrument".into(),
            ..ScopePlan::default()
        });
    };
    let obj = node.node().object(&["modulators"])?;
    let mut plan = ScopePlan {
        path: node.path.clone(),
        ..ScopePlan::default()
    };
    let Some(list) = obj.get("modulators") else {
        return Ok(plan);
    };
    let items = list.node().array()?;
    if items.len() > MAX_MODULATORS {
        return Err(list.node().error(
            ErrorKind::TooManyControls,
            format!(
                "{} modulators; an instrument scope holds at most {MAX_MODULATORS}",
                items.len()
            ),
        ));
    }
    for item in &items {
        let m = item.node().object(&["name", "lfos"])?;
        let name_node = m.req("name")?;
        let name = super::ident(name_node.node(), "modulator name", 24)?;
        if crate::expr::reserved(&name)
            || named.iter().any(|(n, _)| *n == name)
            || plan.names.contains(&name)
        {
            return Err(name_node.node().error(
                ErrorKind::Duplicate,
                format!("'{name}' is already a built-in, macro, value or modulator name"),
            ));
        }
        let lfos_node = m.req("lfos")?;
        let lfos = lfos_node.node().array()?;
        if lfos.is_empty() || lfos.len() > MAX_LFOS {
            return Err(lfos_node.node().error(
                ErrorKind::Range,
                format!("a modulator sums 1 to {MAX_LFOS} LFOs"),
            ));
        }
        let mut modulator = Modulator::default();
        for (i, lfo) in lfos.iter().enumerate() {
            let l = lfo.node().object(&["shape", "rate", "depth"])?;
            if let Some(shape) = l.get("shape") {
                shape
                    .node()
                    .choice(&LFO_SHAPES)
                    .map_err(|e| unsupported_choice(e, "instrument LFOs are sines"))?;
            }
            modulator.lfos[i] = Lfo {
                rate: number_in(l.req("rate")?.node(), LFO_RATE.0, LFO_RATE.1)? as f32,
                depth: number_in(l.req("depth")?.node(), -LFO_DEPTH, LFO_DEPTH)? as f32,
            };
        }
        modulator.count = lfos.len();
        plan.profile.modulators[plan.names.len()] = modulator;
        plan.names.push(name);
    }
    plan.profile.count = plan.names.len();
    Ok(plan)
}

/// A parameter that may follow an instrument-scope modulator: a number or
/// expression, or `{ "base": number|expression, "mod": "<modulator>" }`
/// (the modulator's value is added to `base` every sample).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Modulated {
    pub base: usize,
    pub modulator: Option<usize>,
}
pub(crate) fn modulated(
    c: &mut Compiler,
    node: Node,
    scope: &ScopePlan,
    range: Range,
) -> Result<Modulated> {
    if !node.value.is_object() {
        return Ok(Modulated {
            base: c.param(node, Scope::NOTE, range)?,
            modulator: None,
        });
    }
    let obj = node.object(&["base", "mod"])?;
    let base = c.param(obj.req("base")?.node(), Scope::NOTE, range)?;
    let modulator = match obj.get("mod") {
        Some(m) => {
            let name = m.node().str()?;
            let index = scope.names.iter().position(|n| n == name).ok_or_else(|| {
                m.node().error(
                    ErrorKind::UnknownIdentifier,
                    format!(
                        "no instrument modulator named '{name}' (declared: {})",
                        if scope.is_empty() {
                            "none".to_string()
                        } else {
                            scope.names.join(", ")
                        }
                    ),
                )
            })?;
            Some(index)
        }
        None => None,
    };
    Ok(Modulated { base, modulator })
}
/// A field that takes a plain number or expression here (a modulated object
/// is refused as `Unsupported`).
pub(crate) fn unmodulated(c: &mut Compiler, node: Node, range: Range, why: &str) -> Result<usize> {
    if node.value.is_object() {
        return Err(node.error(ErrorKind::Unsupported, why.to_string()));
    }
    c.param(node, Scope::NOTE, range)
}

/// One stage: the level it reaches, when (seconds after onset) and the span
/// its curve is normalized over (default: its own length).
#[derive(Clone, Copy, Debug)]
pub(crate) struct StagePlan {
    to: usize,
    end: usize,
    over: Option<usize>,
}
/// A source or block level: a constant, or exponential stages.
#[derive(Clone, Debug)]
pub(crate) enum LevelPlan {
    Constant(usize),
    Stages { from: usize, stages: Vec<StagePlan> },
}
/// `level`: a number or expression (constant), or `{ "from": level,
/// "stages": [{ "to", "end", "over"? }] }` moving exponentially.
pub(crate) fn level(c: &mut Compiler, node: Node, constant: Range) -> Result<LevelPlan> {
    if !node.value.is_object() {
        return Ok(LevelPlan::Constant(c.param(node, Scope::NOTE, constant)?));
    }
    let obj = node.object(&["from", "stages"])?;
    stages(c, &obj)
}
/// The `from` and `stages` fields of `obj`.
pub(crate) fn stages(c: &mut Compiler, obj: &Obj) -> Result<LevelPlan> {
    let from = c.param(obj.req("from")?.node(), Scope::NOTE, STAGE_LEVEL)?;
    let list = obj.req("stages")?;
    let items = list.node().array()?;
    if items.is_empty() || items.len() > MAX_STAGES {
        return Err(list.node().error(
            ErrorKind::Range,
            format!("1 to {MAX_STAGES} stages are required"),
        ));
    }
    let mut stages = Vec::new();
    for item in &items {
        let s = item.node().object(&["to", "end", "over"])?;
        stages.push(StagePlan {
            to: c.param(s.req("to")?.node(), Scope::NOTE, STAGE_LEVEL)?,
            end: c.param(s.req("end")?.node(), Scope::NOTE, STAGE_SECONDS)?,
            over: s
                .get("over")
                .map(|n| c.param(n.node(), Scope::NOTE, STAGE_SECONDS))
                .transpose()?,
        });
    }
    Ok(LevelPlan::Stages { from, stages })
}
impl LevelPlan {
    pub fn is_constant(&self) -> bool {
        matches!(self, Self::Constant(_))
    }
    /// The stages for this note. A constant holds its level (one stage from
    /// the level to itself). Stage ends must increase.
    pub fn evaluate(
        &self,
        inst: &CompiledInstrument,
        env: &Env,
        sr: f64,
        strict: bool,
    ) -> std::result::Result<Stages, Failure> {
        let get = |i: usize| inst.eval(i, env, sr, strict);
        let mut out = Stages::default();
        match self {
            Self::Constant(index) => {
                let value = get(*index)? as f32;
                out.levels[0] = value;
                out.levels[1] = value;
                out.ends[0] = 1.0;
                out.spans[0] = 1.0;
                out.count = 1;
            }
            Self::Stages { from, stages } => {
                out.levels[0] = get(*from)? as f32;
                let mut start = 0.0;
                for (k, stage) in stages.iter().enumerate() {
                    let mut end = get(stage.end)?;
                    if end <= start {
                        if strict {
                            return Err(Failure::Rule(
                                stage.end,
                                "stage ends must increase (each after the one before)",
                            ));
                        }
                        end = start + 0.0001;
                    }
                    out.levels[k + 1] = get(stage.to)? as f32;
                    out.ends[k] = end;
                    out.spans[k] = match stage.over {
                        Some(over) => get(over)?,
                        None => end - start,
                    };
                    start = end;
                }
                out.count = stages.len();
            }
        }
        Ok(out)
    }
}

/// A biquad block's parameter indices (kind fixed by its position).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FilterPlan {
    pub frequency: usize,
    pub q: usize,
    gain: usize,
}
/// A biquad block whose `type` the caller has checked: `lowpass` and
/// `highpass` take `cutoff`, `bandpass` takes `frequency`, the shelves
/// `frequency` and `gain_db`; all take `q`.
pub(crate) fn filter(c: &mut Compiler, node: Node, kind: &str) -> Result<FilterPlan> {
    filter_in(c, node, kind, FREQUENCY)
}
/// [`filter`] with the frequency's range.
fn filter_in(c: &mut Compiler, node: Node, kind: &str, range: Range) -> Result<FilterPlan> {
    let note = Scope::NOTE;
    let shelf = kind.ends_with("_shelf");
    let frequency_key = if matches!(kind, "lowpass" | "highpass") {
        "cutoff"
    } else {
        "frequency"
    };
    let allowed: &[&str] = if shelf {
        &["type", "frequency", "q", "gain_db"]
    } else {
        &["type", frequency_key, "q"]
    };
    let f = node.object(allowed)?;
    Ok(FilterPlan {
        frequency: c.param(f.req(frequency_key)?.node(), note, range)?,
        q: c.opt_param(&f, "q", note, Q, 0.707)?,
        gain: if shelf {
            c.param(f.req("gain_db")?.node(), note, GAIN_DB)?
        } else {
            c.constant(&format!("{}.gain_db", f.path), 0.0, GAIN_DB)
        },
    })
}
impl FilterPlan {
    pub fn evaluate(
        &self,
        inst: &CompiledInstrument,
        env: &Env,
        sr: f64,
        strict: bool,
    ) -> std::result::Result<Filter, Failure> {
        let get = |i: usize| inst.eval(i, env, sr, strict);
        Ok(Filter::new(
            get(self.frequency)?,
            get(self.q)?,
            get(self.gain)?,
        ))
    }
}

/// Fade shapes a noise burst can take (`burst.fade`).
pub const NOISE_FADES: [&str; 2] = ["power", "decay"];
/// How a burst's length rounds to samples (`burst.round`).
pub const NOISE_ROUNDING: [&str; 2] = ["floor", "ceil"];

/// A `noise` source: an optional `enabled` expression (families that read
/// one), `burst` (prepared once per engine), `filter` (one biquad of the
/// family's kind) and `level` (the gain after the filter).
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoisePlan {
    pub enabled: Option<usize>,
    pub burst: NoiseBurst,
    pub filter: FilterPlan,
    pub level: usize,
}
/// What a family's renderer does with a `noise` source.
pub(crate) struct NoiseRules<'a> {
    /// The filter kinds its noise runs through.
    pub filters: &'a [&'a str],
    /// `"host"` or `"seed"`: where its engine bank's noise comes from.
    pub random: &'a str,
    /// Whether it reads an `enabled` expression (otherwise refused).
    pub enabled: bool,
    /// The filter frequency's range.
    pub frequency: Range,
}
const ENABLED: Range = Range::Fixed(0.0, 1.0);
pub(crate) fn noise(c: &mut Compiler, node: Node, rules: &NoiseRules) -> Result<NoisePlan> {
    noise_source(c, node, rules, false).map(|(plan, _)| plan)
}
/// When a noise source starts: `"onset"` (the default) or `"release"`
/// (the key up; only where the family has a key-up noise).
pub const NOISE_STARTS: [&str; 2] = ["onset", "release"];
/// A `noise` source and whether it starts at the release (`start`, read
/// only when `start` is allowed, else refused).
pub(crate) fn noise_source(
    c: &mut Compiler,
    node: Node,
    rules: &NoiseRules,
    allow_start: bool,
) -> Result<(NoisePlan, bool)> {
    let n = node.object(&["type", "enabled", "burst", "filter", "level", "start"])?;
    let release = match n.get("start") {
        Some(s) if !allow_start => {
            return Err(s.node().error(
                ErrorKind::Unsupported,
                "only a tine voice's damper (its second noise source) starts at the release",
            ))
        }
        Some(s) => s.node().choice(&NOISE_STARTS)? == "release",
        None => false,
    };
    noise_plan(c, &n, rules).map(|plan| (plan, release))
}
fn noise_plan(c: &mut Compiler, n: &Obj, rules: &NoiseRules) -> Result<NoisePlan> {
    let enabled = match n.get("enabled") {
        Some(e) if !rules.enabled => {
            return Err(e.node().error(
                ErrorKind::Unsupported,
                "this voice family always plays its noise source (set its level instead)",
            ))
        }
        _ if rules.enabled => Some(c.opt_param(n, "enabled", Scope::NOTE, ENABLED, 1.0)?),
        _ => None,
    };
    let b = n.req("burst")?;
    let burst = b.node().object(&["seconds", "round", "fade", "random"])?;
    let seconds = number_in(burst.req("seconds")?.node(), 0.0001, 1.0)?;
    let rounding = match burst.get("round") {
        Some(r) if r.node().choice(&NOISE_ROUNDING)? == "ceil" => Rounding::Ceil,
        _ => Rounding::Floor,
    };
    let fade_node = burst.req("fade")?;
    let fade_obj = fade_node.node().object(&NOISE_FADES)?;
    let fade = match (fade_obj.get("power"), fade_obj.get("decay")) {
        (Some(p), None) => Fade::Power(number_in(p.node(), 0.0, 16.0)?),
        (None, Some(d)) => Fade::Decay(number_in(d.node(), 0.00001, 10.0)?),
        _ => {
            return Err(fade_node.node().error(
                ErrorKind::Type,
                "expected { \"power\": number } or { \"decay\": seconds }",
            ))
        }
    };
    let random_node = burst.req("random")?;
    let seed = match random_node.node().value {
        serde_json::Value::String(_) => {
            random_node.node().choice(&["host"])?;
            None
        }
        serde_json::Value::Object(_) => {
            let s = random_node.node().object(&["seed"])?;
            let seed = s.req("seed")?;
            let value = seed.node().value.as_i64().ok_or_else(|| {
                seed.node()
                    .error(ErrorKind::Type, "expected an integer seed")
            })?;
            Some(i32::try_from(value).map_err(|_| {
                seed.node().error(
                    ErrorKind::Range,
                    format!("{value} is outside the 32-bit seed range"),
                )
            })?)
        }
        _ => {
            return Err(random_node.node().error(
                ErrorKind::Type,
                "expected \"host\" or { \"seed\": integer }",
            ))
        }
    };
    let host = seed.is_none();
    if (rules.random == "host") != host {
        return Err(random_node.node().error(
            ErrorKind::Unsupported,
            if host {
                "this family's noise is seeded: write { \"seed\": integer }"
            } else {
                "this family's noise comes from the host: write \"host\""
            },
        ));
    }
    let f = n.req("filter")?;
    let kind_obj = f.node().map()?;
    let kind_node = kind_obj.req("type")?;
    let kind = kind_node
        .node()
        .choice(rules.filters)
        .map_err(|e| unsupported_choice(e, "this family's noise filter has a fixed kind"))?;
    Ok(NoisePlan {
        enabled,
        burst: NoiseBurst {
            seconds,
            rounding,
            fade,
            seed,
        },
        filter: filter_in(c, f.node(), kind, rules.frequency)?,
        level: c.param(n.req("level")?.node(), Scope::NOTE, super::LEVEL)?,
    })
}

/// A `shaper` chain block: the family's `curve`, `oversample: 2` and the
/// `drive` gain into it.
pub(crate) fn shaper(c: &mut Compiler, node: Node, curve: &str) -> Result<usize> {
    let s = node.object(&["type", "curve", "oversample", "drive"])?;
    let curve_node = s.req("curve")?;
    let name = curve_node.node().choice(&SHAPER_CURVES)?;
    if name != curve {
        return Err(curve_node.node().error(
            ErrorKind::Unsupported,
            format!("this voice family prepares the '{curve}' curve"),
        ));
    }
    if let Some(o) = s.get("oversample") {
        if o.node().integer(1, 8)? != 2 {
            return Err(o
                .node()
                .error(ErrorKind::Unsupported, "only 2x oversampling is compiled"));
        }
    }
    c.param(s.req("drive")?.node(), Scope::NOTE, super::LEVEL)
}
/// A `gain` chain block: `value`.
pub(crate) fn gain(c: &mut Compiler, node: Node) -> Result<usize> {
    let g = node.object(&["type", "value"])?;
    c.param(g.req("value")?.node(), Scope::NOTE, super::LEVEL)
}

/// The chain in the exact order a family's renderer runs it: each block's
/// `type` must be `layout[i]`.
pub(crate) fn chain_in_order<'b>(chain: &'b Owned<'_>, layout: &[&str]) -> Result<Vec<Owned<'b>>> {
    let blocks = chain.node().array()?;
    let order = layout.join(", ");
    for (i, block) in blocks.iter().enumerate() {
        let kind_obj = block.node().map()?;
        let kind = kind_obj.req("type")?;
        let name = kind.node().choice(&super::CHAIN_TYPES).map_err(|e| {
            unsupported_choice(e, "no renderer family compiles this chain block yet")
        })?;
        if layout.get(i) != Some(&name) {
            return Err(block.node().error(
                ErrorKind::Unsupported,
                format!("this voice family's chain is, in order: {order}"),
            ));
        }
    }
    if blocks.len() != layout.len() {
        return Err(chain.node().error(
            ErrorKind::Unsupported,
            format!("this voice family's chain is, in order: {order}"),
        ));
    }
    Ok(blocks)
}

/// The sources in the exact order a family's renderer reads them.
pub(crate) fn sources_in_order<'b>(
    sources: &'b Owned<'_>,
    layout: &[&str],
) -> Result<Vec<Owned<'b>>> {
    let items = sources.node().array()?;
    let order = layout.join(", ");
    for (i, item) in items.iter().enumerate() {
        let kind_obj = item.node().map()?;
        let kind = kind_obj.req("type")?;
        let name = kind.node().choice(&super::SOURCE_TYPES).map_err(|e| {
            unsupported_choice(e, "no renderer family compiles this source type yet")
        })?;
        if layout.get(i) != Some(&name) {
            return Err(item.node().error(
                ErrorKind::Unsupported,
                format!("this voice family's sources are, in order: {order}"),
            ));
        }
    }
    if items.len() != layout.len() {
        return Err(sources.node().error(
            ErrorKind::Unsupported,
            format!("this voice family's sources are, in order: {order}"),
        ));
    }
    Ok(items)
}

/// The end rule: only `release` here.
pub(crate) fn release_end(voice: &Obj) -> Result<()> {
    if let Some(n) = voice.get("ends") {
        let rule = n.node().choice(&super::END_RULES)?;
        if rule != "release" {
            return Err(n.node().error(
                ErrorKind::Unsupported,
                format!("'{rule}' is not compiled for this voice family (it ends by release)"),
            ));
        }
    }
    Ok(())
}

/// The error for an instrument scope that a family does not read.
pub(crate) fn unused_scope(scope: &ScopePlan) -> DefinitionError {
    DefinitionError::new(
        ErrorKind::Unsupported,
        scope.path.clone(),
        "this voice family reads no instrument-scope modulators",
    )
}
