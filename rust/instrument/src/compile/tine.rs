//! The tine renderer family (Rhodes): an FM pair with an exponential index
//! sweep, a tone and a bell oscillator, a filtered hammer noise burst, all
//! with multi-stage exponential levels; then a 2x `rhodes` shaper, highpass,
//! gain, low and high shelves, lowpass, a modulated chorus delay and a
//! modulated equal-power pan; an exponential output envelope. Compiles onto
//! `note_dsp::rhodes::TineProfile` and renders through the Rhodes voice.
//!
//! Optional parts (the electric piano's): the shaper's `pickup` curve (the
//! magnetic/reed pickup, `offset` and `reed`), a third oscillator after the
//! bell (the tonebar), a second noise source with `"start": "release"` (the
//! damper; the same burst as the hammer's) and the envelope's
//! `release_scale` (a key- and velocity-dependent factor on the heard
//! release: how hard the damper stops the tine).
use super::blocks::{
    self, chain_in_order, cost as block_cost, level, modulated, sources_in_order, unmodulated,
    FilterPlan, LevelPlan, Modulated, NoisePlan, NoiseRules, ScopePlan, RATIO, STAGE_LEVEL,
};
use super::{unsupported_choice, CompiledInstrument, Compiler, Failure, Range, LEVEL, PAN};
use crate::error::{ErrorKind, Result};
use crate::expr::Scope;
use crate::json::Obj;
use note_dsp::rhodes::{Damper, Pickup, TineProfile, Tonebar, MAX_DELAY_SECONDS};
use note_dsp::{Error as DspError, VoiceParams};

/// Source type names this family compiles (the first selects the family).
/// Tine cost units beyond the shared blocks, in hundredths.
pub mod cost {
    /// What a tine voice costs beyond its priced blocks (measured as a
    /// residual): the FM index sweep driving the carrier, the chorus delay
    /// line and the exponential output envelope.
    pub const TINE_GRAPH: u32 = 510;
    /// The computed pickup curve beyond the shaper's table reads (two
    /// curve evaluations per sample, each a division, and a square root and
    /// a division for the reed).
    pub const PICKUP: u32 = 160;
    /// The damper: its noise read and bandpass while it plays.
    pub const DAMPER: u32 = super::block_cost::NOISE + super::block_cost::BIQUAD;
}

pub const SOURCE_TYPES: [&str; 3] = ["fm", "oscillator", "noise"];
/// The tine sources, in the order the renderer sums them; a third
/// oscillator (the tonebar) may follow the bell and a second noise source
/// (the damper) the hammer.
const SOURCES: [&str; 4] = ["fm", "oscillator", "oscillator", "noise"];
const LAYOUT: &str = "fm, oscillator (tone), oscillator (bell), optional oscillator (tonebar), noise (hammer), optional noise with \"start\": \"release\" (damper)";
/// The pickup's rest offset (pickup widths) and reed blend.
const OFFSET: Range = Range::Fixed(0.15, 3.0);
const BLEND: Range = Range::Fixed(0.0, 1.0);
const RELEASE_SCALE: Range = Range::Fixed(0.05, 20.0);
const LIFT: Range = Range::Fixed(0.0, 1.0);
/// The tine chain, in signal order.
pub const CHAIN: [&str; 8] = [
    "shaper",
    "highpass",
    "gain",
    "low_shelf",
    "high_shelf",
    "lowpass",
    "delay",
    "pan",
];
/// The output envelope curve this family compiles.
pub const ENVELOPE_CURVE: &str = "exponential";

/// Table oscillators read the tine bank's canonical sine.
const WAVEFORMS: [&str; 1] = ["sine_table"];
const DELAY_SECONDS: Range = Range::Fixed(0.0, MAX_DELAY_SECONDS);
const INDEX: Range = Range::Fixed(0.000001, 1_000_000.0);
const INDEX_SECONDS: Range = Range::Fixed(0.0, 10.0);

/// A compiled tine voice: parameter indices into the instrument's params.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    ratios: [usize; 4],
    tone: LevelPlan,
    carrier: LevelPlan,
    bell: LevelPlan,
    index: [usize; 2],
    index_end: [usize; 2],
    noise: NoisePlan,
    drive: usize,
    dc: FilterPlan,
    post: usize,
    body: FilterPlan,
    air: FilterPlan,
    lowpass: FilterPlan,
    delay: Modulated,
    delay_mix: usize,
    pan: Modulated,
    level: usize,
    scope: ScopePlan,
    /// The pickup curve's offset and reed (`None`: the `rhodes` curve).
    pickup: Option<[usize; 2]>,
    /// The pickup's `output`: `"emf"` (the coil's voltage) or the flux.
    emf: bool,
    /// The tonebar's ratio and level.
    tonebar: Option<(usize, LevelPlan)>,
    /// The damper's filter and gain.
    damper: Option<(FilterPlan, usize)>,
    release_scale: Option<usize>,
    /// The damper felt's height at the key up (the Pedal).
    lift: Option<usize>,
}

fn oscillator(c: &mut Compiler, node: crate::json::Node) -> Result<(usize, LevelPlan)> {
    let o = node.object(&["type", "waveform", "ratio", "level"])?;
    if let Some(w) = o.get("waveform") {
        w.node()
            .choice(&WAVEFORMS)
            .map_err(|e| unsupported_choice(e, "tine oscillators read the family's sine table"))?;
    }
    Ok((
        c.opt_param(&o, "ratio", Scope::NOTE, RATIO, 1.0)?,
        level(c, o.req("level")?.node(), STAGE_LEVEL)?,
    ))
}

/// Compile a voice whose first source is an `fm` pair.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj, scope: &ScopePlan) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources_node = obj.req("sources")?;
    let all = sources_node.node().array()?;
    let kinds: Vec<&str> = all
        .iter()
        .map(|s| {
            s.node()
                .map()
                .ok()
                .and_then(|m| m.get("type"))
                .and_then(|t| t.value.as_str())
                .unwrap_or("")
        })
        .collect();
    // The optional tonebar is a third oscillator; the optional damper a
    // second noise source.
    let tonebar_at = (kinds.get(3) == Some(&"oscillator")).then_some(3);
    let hammer_at = 3 + usize::from(tonebar_at.is_some());
    let damper_at = (all.len() == hammer_at + 2).then_some(hammer_at + 1);
    let mut picked: Vec<usize> = (0..3).collect();
    picked.push(hammer_at);
    let layout_ok = kinds.len() == hammer_at + 1 + usize::from(damper_at.is_some())
        && picked
            .iter()
            .zip(SOURCES)
            .all(|(&i, k)| kinds.get(i) == Some(&k))
        && damper_at.is_none_or(|i| kinds[i] == "noise");
    if !layout_ok {
        // The plain layout's own message names the first wrong source.
        if all.len() == SOURCES.len() {
            sources_in_order(&sources_node, &SOURCES)?;
        }
        return Err(sources_node.node().error(
            ErrorKind::Unsupported,
            format!("this voice family's sources are, in order: {LAYOUT}"),
        ));
    }
    let sources: Vec<_> = picked.iter().map(|&i| &all[i]).collect();
    // The FM pair: carrier ratio and level, modulator ratio and index sweep.
    let fm = sources[0]
        .node()
        .object(&["type", "ratio", "level", "modulator"])?;
    let carrier_ratio = c.opt_param(&fm, "ratio", note, RATIO, 1.0)?;
    let carrier = level(c, fm.req("level")?.node(), STAGE_LEVEL)?;
    let m = fm.req("modulator")?;
    let m = m.node().object(&["ratio", "index"])?;
    let modulator_ratio = c.param(m.req("ratio")?.node(), note, RATIO)?;
    let i = m.req("index")?;
    let i = i.node().object(&["from", "to", "end"])?;
    let index = [
        c.param(i.req("from")?.node(), note, INDEX)?,
        c.param(i.req("to")?.node(), note, INDEX)?,
    ];
    // `end`: seconds after onset, one term or two added to the onset in order.
    let end = i.req("end")?;
    let index_end = match end.node().value {
        serde_json::Value::Array(_) => {
            let terms = end.node().array()?;
            if terms.is_empty() || terms.len() > 2 {
                return Err(end.node().error(
                    ErrorKind::Range,
                    "the index end is one or two terms added to the onset",
                ));
            }
            let first = c.param(terms[0].node(), note, INDEX_SECONDS)?;
            let second = match terms.get(1) {
                Some(t) => c.param(t.node(), note, INDEX_SECONDS)?,
                None => c.constant(&end.path, 0.0, INDEX_SECONDS),
            };
            [first, second]
        }
        _ => [
            c.param(end.node(), note, INDEX_SECONDS)?,
            c.constant(&end.path, 0.0, INDEX_SECONDS),
        ],
    };
    let (tone_ratio, tone) = oscillator(c, sources[1].node())?;
    let (bell_ratio, bell) = oscillator(c, sources[2].node())?;
    let rules = NoiseRules {
        filters: &["bandpass"],
        random: "host",
        enabled: false,
        frequency: blocks::FREQUENCY,
    };
    let (noise, hammer_release) = blocks::noise_source(c, sources[3].node(), &rules, true)?;
    if hammer_release {
        return Err(sources[3].node().error(
            ErrorKind::Unsupported,
            "the hammer (the first noise source) starts at the onset; a damper follows it",
        ));
    }
    let tonebar = match tonebar_at {
        Some(i) => {
            let (ratio, level) = oscillator(c, all[i].node())?;
            Some((ratio, level))
        }
        None => None,
    };
    let damper = match damper_at {
        Some(i) => {
            let (plan, release) = blocks::noise_source(c, all[i].node(), &rules, true)?;
            if !release {
                return Err(all[i].node().error(
                    ErrorKind::Unsupported,
                    "a tine voice's second noise source is its damper: write \"start\": \"release\"",
                ));
            }
            if plan.burst != noise.burst {
                return Err(all[i].node().error(
                    ErrorKind::Unsupported,
                    "the damper replays the hammer's burst: give it the same burst",
                ));
            }
            Some((plan.filter, plan.level))
        }
        None => None,
    };

    let chain_node = obj.req("chain")?;
    let chain = chain_in_order(&chain_node, &CHAIN)?;
    let (drive, pickup, emf) = shaper(c, chain[0].node())?;
    let dc = blocks::filter(c, chain[1].node(), "highpass")?;
    let post = blocks::gain(c, chain[2].node())?;
    let body = blocks::filter(c, chain[3].node(), "low_shelf")?;
    let air = blocks::filter(c, chain[4].node(), "high_shelf")?;
    let lp = chain[5].node().object(&["type", "cutoff", "q", "sweep"])?;
    if let Some(sweep) = lp.get("sweep") {
        return Err(sweep
            .node()
            .error(ErrorKind::Unsupported, "the tine lowpass does not sweep"));
    }
    let lowpass = blocks::filter(c, chain[5].node(), "lowpass")?;
    let d = chain[6].node().object(&["type", "time", "mix"])?;
    let delay = modulated(c, d.req("time")?.node(), scope, DELAY_SECONDS)?;
    let delay_mix = c.param(d.req("mix")?.node(), note, LEVEL)?;
    let p = chain[7].node().object(&["type", "position"])?;
    let pan = modulated(c, p.req("position")?.node(), scope, PAN)?;

    let env_node = obj.req("envelope")?;
    let env = env_node
        .node()
        .object(&["curve", "level", "release_scale", "lift"])?;
    let release_scale = match env.get("release_scale") {
        Some(n) => Some(c.param(n.node(), note, RELEASE_SCALE)?),
        None => None,
    };
    let lift = match env.get("lift") {
        Some(n) => Some(c.param(n.node(), note, LIFT)?),
        None => None,
    };
    let curve = env.req("curve")?;
    if curve.node().choice(&super::ENVELOPE_CURVES)? != ENVELOPE_CURVE {
        return Err(curve.node().error(
            ErrorKind::Unsupported,
            "the tine voice's output envelope is exponential",
        ));
    }
    let level = unmodulated(
        c,
        env.req("level")?.node(),
        STAGE_LEVEL,
        "the envelope level is not modulated",
    )?;
    blocks::release_end(obj)?;
    super::parameter_start(obj, false)?;
    Ok(Plan {
        ratios: [tone_ratio, carrier_ratio, modulator_ratio, bell_ratio],
        tone,
        carrier,
        bell,
        index,
        index_end,
        noise,
        drive,
        dc,
        post,
        body,
        air,
        lowpass,
        delay,
        delay_mix,
        pan,
        level,
        scope: scope.clone(),
        pickup,
        emf,
        tonebar,
        damper,
        release_scale,
        lift,
    })
}

/// The tine shaper: the prepared `rhodes` curve, or the computed `pickup`
/// with its `offset` and `reed` (both note expressions).
fn shaper(
    c: &mut Compiler,
    node: crate::json::Node,
) -> Result<(usize, Option<[usize; 2]>, bool)> {
    let s = node.object(&["type", "curve", "oversample", "drive", "offset", "reed", "output"])?;
    let curve = s.req("curve")?;
    let name = curve.node().choice(&blocks::SHAPER_CURVES)?;
    if name != "rhodes" && name != "pickup" {
        return Err(curve.node().error(
            ErrorKind::Unsupported,
            "a tine voice's shaper is the 'rhodes' curve or the 'pickup'",
        ));
    }
    if name == "rhodes" {
        for key in ["offset", "reed", "output"] {
            if let Some(n) = s.get(key) {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    format!("'{key}' belongs to the 'pickup' curve"),
                ));
            }
        }
    }
    if let Some(o) = s.get("oversample") {
        if o.node().integer(1, 8)? != 2 {
            return Err(o
                .node()
                .error(ErrorKind::Unsupported, "only 2x oversampling is compiled"));
        }
    }
    let drive = c.param(s.req("drive")?.node(), Scope::NOTE, super::LEVEL)?;
    let pickup = if name == "pickup" {
        Some([
            c.param(s.req("offset")?.node(), Scope::NOTE, OFFSET)?,
            c.opt_param(&s, "reed", Scope::NOTE, BLEND, 0.0)?,
        ])
    } else {
        None
    };
    // What the voice hears from the pickup: its flux (the default) or the
    // coil's voltage, the flux's rate of change (`rhodes::Pickup::emf`).
    let emf = match s.get("output") {
        Some(o) => o.node().choice(&["flux", "emf"])? == "emf",
        None => false,
    };
    Ok((drive, pickup, emf))
}

impl Plan {
    /// Estimated per-voice cost and its breakdown for the budget message.
    pub(crate) fn cost(&self) -> (u32, String) {
        use super::modal::cost::PAN;
        let level = |l: &LevelPlan| {
            if l.is_constant() {
                0
            } else {
                block_cost::STAGES
            }
        };
        let cost = super::cost::ENVELOPE
            + 4 * block_cost::TABLE_OSCILLATOR
            + level(&self.tone)
            + level(&self.carrier)
            + level(&self.bell)
            + block_cost::NOISE
            + block_cost::BIQUAD
            + block_cost::SHAPER_2X
            + 4 * block_cost::BIQUAD
            + PAN
            + if self.pan.modulator.is_some() {
                block_cost::MOVING_PAN
            } else {
                0
            }
            + cost::TINE_GRAPH
            + if self.pickup.is_some() {
                cost::PICKUP
            } else {
                0
            }
            + self
                .tonebar
                .as_ref()
                .map_or(0, |(_, l)| block_cost::TABLE_OSCILLATOR + level(l))
            + if self.damper.is_some() {
                cost::DAMPER
            } else {
                0
            };
        (
            cost,
            format!(
                "envelope {}, table oscillator {}, stages {}, noise {}, biquad {}, 2x shaper {}, pan {}, moving pan {}, tine graph {}, pickup {}, damper {}",
                super::cost::shown(super::cost::ENVELOPE),
                super::cost::shown(block_cost::TABLE_OSCILLATOR),
                super::cost::shown(block_cost::STAGES),
                super::cost::shown(block_cost::NOISE),
                super::cost::shown(block_cost::BIQUAD),
                super::cost::shown(block_cost::SHAPER_2X),
                super::cost::shown(PAN),
                super::cost::shown(block_cost::MOVING_PAN),
                super::cost::shown(cost::TINE_GRAPH),
                super::cost::shown(cost::PICKUP),
                super::cost::shown(cost::DAMPER),
            ),
        )
    }
    pub(crate) fn noise_burst(&self) -> note_dsp::blocks::NoiseBurst {
        self.noise.burst
    }

    /// This note's tine profile. The input checks follow the hand-written
    /// path (`InstrumentProfile::new`), so invalid notes fail the same way.
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
    ) -> std::result::Result<TineProfile, Failure> {
        let hz = super::check_note(sr, p)?;
        let env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize| inst.eval(index, &env, sr, strict);
        let get32 = |index: usize| get(index).map(|v| v as f32);
        let index_end = [get(self.index_end[0])?, get(self.index_end[1])?];
        if index_end[0] + index_end[1] <= 0.0 {
            return Err(Failure::Rule(
                self.index_end[0],
                "the index sweep must end after the onset",
            ));
        }
        let delay = get32(self.delay.base)?;
        let swing = self.scope.swing(self.delay.modulator);
        if f64::from(delay) + swing > MAX_DELAY_SECONDS {
            if strict {
                return Err(Failure::Rule(
                    self.delay.base,
                    "the delay time plus its modulator's depth must stay within 0.05 s",
                ));
            }
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let pan = get32(self.pan.base)?;
        let swing = self.scope.swing(self.pan.modulator);
        if f64::from(pan.abs()) + swing > 1.0 {
            if strict {
                return Err(Failure::Rule(
                    self.pan.base,
                    "the pan position plus its modulator's depth must stay within -1..1",
                ));
            }
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let attack = get(inst.attack)?;
        if attack <= 0.0 {
            if strict {
                return Err(Failure::Rule(
                    inst.attack,
                    "an exponential envelope needs an attack above 0",
                ));
            }
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let release = match self.release_scale {
            Some(scale) => get(inst.release)? * get(scale)?,
            None => get(inst.release)?,
        };
        let pickup = match self.pickup {
            Some([offset, reed]) => Some(Pickup {
                offset: get32(offset)?,
                reed: get32(reed)?,
                emf: self.emf,
            }),
            None => None,
        };
        let tonebar = match &self.tonebar {
            Some((ratio, level)) => Some(Tonebar {
                ratio: get(*ratio)?,
                level: level.evaluate(inst, &env, sr, strict)?,
            }),
            None => None,
        };
        let damper = match &self.damper {
            Some((filter, gain)) => Some(Damper {
                filter: filter.evaluate(inst, &env, sr, strict)?,
                gain: get32(*gain)?,
            }),
            None => None,
        };
        Ok(TineProfile {
            reed_memory: inst.interaction == Some(super::Interaction::ReedMemory),
            pickup,
            tonebar,
            damper,
            attack,
            level: get32(self.level)?,
            release,
            lift: match self.lift {
                Some(l) => get32(l)?.clamp(0.0, 1.0),
                None => 0.0,
            },
            ratios: [
                get(self.ratios[0])?,
                get(self.ratios[1])?,
                get(self.ratios[2])?,
                get(self.ratios[3])?,
            ],
            tone: self.tone.evaluate(inst, &env, sr, strict)?,
            carrier: self.carrier.evaluate(inst, &env, sr, strict)?,
            bell: self.bell.evaluate(inst, &env, sr, strict)?,
            index: [get32(self.index[0])?, get32(self.index[1])?],
            index_end,
            noise: self.noise.burst,
            hammer: self.noise.filter.evaluate(inst, &env, sr, strict)?,
            hammer_gain: get32(self.noise.level)?,
            drive: get32(self.drive)?,
            dc: self.dc.evaluate(inst, &env, sr, strict)?,
            post: get32(self.post)?,
            body: self.body.evaluate(inst, &env, sr, strict)?,
            air: self.air.evaluate(inst, &env, sr, strict)?,
            lowpass: self.lowpass.evaluate(inst, &env, sr, strict)?,
            delay,
            delay_mod: self.delay.modulator,
            delay_mix: get32(self.delay_mix)?,
            pan,
            pan_mod: self.pan.modulator,
            scope: self.scope.profile,
        })
    }
}
