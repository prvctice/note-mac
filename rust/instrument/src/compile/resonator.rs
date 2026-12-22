//! The resonator piano family: one fitted piano voice, synthesized
//! from parametric tables (`note_dsp::resonator_piano`; no recordings),
//! through a stereo voice chain (an optional lowpass, then an optional low
//! shelf), a linear envelope and the `resonator` end rule. Compiles onto
//! `note_dsp::resonator_voice::ResonatorProfile` and plays through the
//! engine's resonator pool (`InstrumentEngine::start_resonator`).
//!
//! ```text
//! "sources": [{ "type": "resonator_piano", "tables": "note-grand",
//!               "hardness": expr, "damper": expr, "lift": expr, "felt": expr,
//!               "centre": expr, "sympathy": expr, "gain": expr }]
//! ```
//!
//! - `tables`: the table set the voice plays ([`crate::piano_tables::TABLE_SETS`]);
//!   a build without the bundled tables (the browser) refuses it.
//! - `hardness`: the hammer's voicing in octaves of velocity, -2 (soft
//!   felt) to 2 (hard): the brightness and contact of a strike `2^h` as
//!   hard, not its loudness. 0 is the fitted hammer.
//! - `damper`: the plain damper's T60 at the key up (seconds), for keys
//!   whose tables carry no felt (the bundled grand's all do).
//! - `lift`: how far the damper is lifted off the strings at the key up
//!   (0..1, the sustain pedal's travel): the felt's rates, buzz and thump
//!   scale by `1 - lift`; at 1 the strings ring on.
//! - `felt`: a felt strip between hammer and strings (0..1): the
//!   knock's contact softer and longer and the knock quieter; 0 is none.
//! - `centre`: modes under this many Hz (0..500) imaged in the middle,
//!   in phase, at their channels' mean power, fading to the fitted image
//!   an octave up; 0 is the fitted image.
//! - `sympathy`: the open strings' coupling through the bridge (0..1; 0,
//!   the default, is none): the strings whose dampers are off (the top
//!   keys always, every key with the sustain pedal or the Pedal knob's
//!   lift) ring with what is played (`note_dsp::open_strings`).
//! - `gain`: a level on the voice (0..4), with the envelope's.
//!
//! The key up is the damper, not a fade: the voice ends (`resonator`) when
//! its modes have died. Its logical release, the controller's backstop, is
//! [`TAIL_SECONDS`].
use super::{linear_envelope, unsupported_choice, CompiledInstrument, Compiler, Failure, Range};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Env, Scope};
use crate::json::Obj;
use note_dsp::resonator_voice::ResonatorProfile;
use note_dsp::{Error as DspError, VoiceParams};

/// Resonator cost units, in hundredths (see `compile::cost`).
pub mod cost {
    /// One resonator piano voice, rendered a frame at a time: its strings'
    /// modes, body ring, knock, image and damper. The heaviest window
    /// `examples/cost_measure.rs --piano` measures (Eb2's first 100 ms, 213.9
    /// ns per voice-sample with the stock Piano's envelope and filters: 34.2
    /// units), less the envelope and filters. A held note costs about half.
    pub const RESONATOR: u32 = 3270;
    /// A biquad on both channels (the lowpass and the low shelf).
    pub const STEREO_FILTER: u32 = 1;
}

/// Source type names this family compiles.
pub const SOURCE_TYPES: [&str; 1] = ["resonator_piano"];
/// Chain block names this family compiles, in their required order.
pub const CHAIN_TYPES: [&str; 2] = ["lowpass", "low_shelf"];
/// `resonator`: the voice ends when its modes have died (after its damper
/// lands, or when a held note has rung out); the host then cleans it.
pub const END_RULES: [&str; 1] = ["resonator"];
/// The logical release (seconds): how long the controller waits after a
/// key up before it stops and cleans a voice that has not ended by then.
/// Long enough for an undamped treble key with the pedal down to ring out.
pub const TAIL_SECONDS: f64 = 20.0;

/// One parameter a resonator piano definition sets: its name, where it
/// is written, its admitted range, its default, its unit and what it does.
/// The compiler reads its ranges and defaults from [`PARAMETERS`]; tools
/// (`note-mcp`'s `list_blocks`) document the family from the same table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    /// `source` (the `resonator_piano` source), `lowpass` or `low_shelf`
    /// (the voice chain's blocks).
    pub at: &'static str,
    pub name: &'static str,
    /// The admitted range; `None` for 0 Hz to half the sample rate.
    pub range: Option<(f64, f64)>,
    /// The value when it is left out (`None`: it must be written).
    pub default: Option<f64>,
    pub unit: &'static str,
    pub meaning: &'static str,
}
impl Parameter {
    fn range(&self) -> Range {
        match self.range {
            Some((lo, hi)) => Range::Fixed(lo, hi),
            None => Range::Nyquist,
        }
    }
}
const fn source(name: &'static str, lo: f64, hi: f64, default: f64, unit: &'static str, meaning: &'static str) -> Parameter {
    Parameter { at: "source", name, range: Some((lo, hi)), default: Some(default), unit, meaning }
}
/// Everything a definition on this family may shape, beyond the envelope,
/// the controls and its attitude and environment. The strings themselves
/// (their partials, decay rates, detuning and the soundboard's ring) are
/// the table set's, fitted from a recorded grand, and are not open.
pub const PARAMETERS: [Parameter; 12] = [
    source("hardness", -2.0, 2.0, 0.0, "octaves of velocity",
        "the hammer's voicing: the brightness and contact of a strike 2^h as hard, not its loudness; -2 soft felt, 0 the fitted hammer, 2 hard"),
    source("damper", 0.005, 60.0, 0.15, "seconds",
        "the plain damper's T60 at the key up, for keys whose tables carry no felt (the bundled grand's all do)"),
    source("lift", 0.0, 1.0, 0.0, "",
        "how far the dampers lift off the strings at the key up (the sustain pedal's travel): 1 rings on"),
    source("felt", 0.0, 1.0, 0.0, "",
        "a felt strip between hammer and strings: the knock softer, longer and quieter; 0 none"),
    source("centre", 0.0, 500.0, 0.0, "Hz",
        "modes under this frequency imaged in the middle, in phase, fading to the fitted stereo image an octave up; 0 the fitted image"),
    source("sympathy", 0.0, 1.0, 0.0, "",
        "the open strings' coupling through the bridge: undamped strings ring with what is played; 0 none"),
    source("gain", 0.0, 4.0, 1.0, "", "a level on the voice, with the envelope's"),
    Parameter { at: "lowpass", name: "cutoff", range: None, default: None, unit: "Hz",
        meaning: "an optional voice lowpass (no sweep), before any low_shelf" },
    Parameter { at: "lowpass", name: "q", range: Some((0.0001, 40.0)), default: Some(0.707), unit: "", meaning: "its resonance" },
    Parameter { at: "low_shelf", name: "frequency", range: None, default: None, unit: "Hz", meaning: "an optional voice low shelf, after the lowpass" },
    Parameter { at: "low_shelf", name: "q", range: Some((0.0001, 40.0)), default: Some(0.707), unit: "", meaning: "its slope" },
    Parameter { at: "low_shelf", name: "gain_db", range: Some((-40.0, 40.0)), default: None, unit: "dB", meaning: "its gain" },
];
fn parameter(at: &str, name: &str) -> &'static Parameter {
    PARAMETERS
        .iter()
        .find(|p| p.at == at && p.name == name)
        .expect("a resonator parameter")
}

/// A compiled resonator voice: its tables plus parameter indices.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    tables: &'static str,
    hardness: usize,
    damper: usize,
    lift: usize,
    felt: usize,
    centre: usize,
    sympathy: usize,
    gain: usize,
    level: usize,
    lowpass: Option<(usize, usize)>,
    shelf: Option<(usize, usize, usize)>,
}

/// Compile a voice whose source is one resonator piano.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources = obj.req("sources")?;
    let items = sources.node().array()?;
    if let Some(extra) = items.get(1) {
        return Err(extra.node().error(
            ErrorKind::Unsupported,
            "a resonator piano voice plays one resonator_piano source",
        ));
    }
    let src = items[0].node().object(&[
        "type", "tables", "hardness", "damper", "lift", "felt", "centre", "sympathy", "gain",
    ])?;
    let tables_node = src.req("tables")?;
    let name = tables_node.node().str()?;
    let Some(tables) = crate::piano_tables::TABLE_SETS
        .iter()
        .find(|t| **t == name)
        .copied()
    else {
        return Err(tables_node.node().error(
            ErrorKind::Unsupported,
            format!(
                "unknown piano tables '{name}' (tables: {})",
                crate::piano_tables::TABLE_SETS.join(", ")
            ),
        ));
    };
    // The tables are read here, on the compiling thread, so a note's start
    // (on the audio thread) only looks them up.
    crate::piano_tables::prepare(tables)
        .map_err(|e| tables_node.node().error(ErrorKind::Unsupported, e))?;
    let mut opt = |at: &str, name: &str, obj: &Obj| {
        let p = parameter(at, name);
        c.opt_param(obj, name, note, p.range(), p.default.expect("a default"))
    };
    let hardness = opt("source", "hardness", &src)?;
    let damper = opt("source", "damper", &src)?;
    let lift = opt("source", "lift", &src)?;
    let felt = opt("source", "felt", &src)?;
    let centre = opt("source", "centre", &src)?;
    let sympathy = opt("source", "sympathy", &src)?;
    let gain = opt("source", "gain", &src)?;

    // Chain: an optional lowpass, then an optional low shelf.
    let chain_node = obj.req("chain")?;
    let mut lowpass = None;
    let mut shelf = None;
    for block in &chain_node.node().array()? {
        let kind_obj = block.node().map()?;
        let kind = kind_obj.req("type")?;
        let kind = kind.node().choice(&super::CHAIN_TYPES).map_err(|e| {
            unsupported_choice(e, "a resonator piano voice compiles lowpass and low_shelf")
        })?;
        if !CHAIN_TYPES.contains(&kind) {
            return Err(block.node().error(
                ErrorKind::Unsupported,
                "a resonator piano voice compiles lowpass and low_shelf",
            ));
        }
        match kind {
            "lowpass" => {
                if lowpass.is_some() || shelf.is_some() {
                    return Err(block.node().error(
                        ErrorKind::Unsupported,
                        "the voice has one lowpass, before any low_shelf",
                    ));
                }
                let lp = block.node().object(&["type", "cutoff", "q", "sweep"])?;
                if let Some(sweep) = lp.get("sweep") {
                    return Err(sweep.node().error(
                        ErrorKind::Unsupported,
                        "a resonator piano's lowpass does not sweep",
                    ));
                }
                let q = parameter("lowpass", "q");
                lowpass = Some((
                    c.param(lp.req("cutoff")?.node(), note, parameter("lowpass", "cutoff").range())?,
                    c.opt_param(&lp, "q", note, q.range(), q.default.expect("a default"))?,
                ));
            }
            _ => {
                if shelf.is_some() {
                    return Err(block
                        .node()
                        .error(ErrorKind::Unsupported, "the voice has one low_shelf"));
                }
                let s = block
                    .node()
                    .object(&["type", "frequency", "q", "gain_db"])?;
                let q = parameter("low_shelf", "q");
                shelf = Some((
                    c.param(s.req("frequency")?.node(), note, parameter("low_shelf", "frequency").range())?,
                    c.opt_param(&s, "q", note, q.range(), q.default.expect("a default"))?,
                    c.param(s.req("gain_db")?.node(), note, parameter("low_shelf", "gain_db").range())?,
                ));
            }
        }
    }
    let level = linear_envelope(c, obj)?;
    match obj.get("ends") {
        Some(n) => {
            let rule = n.node().choice(&super::END_RULES)?;
            if !END_RULES.contains(&rule) {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    "a resonator piano voice ends when its modes have died; write \"ends\": \"resonator\"",
                ));
            }
        }
        None => return Err(DefinitionError::new(
            ErrorKind::Missing,
            format!("{}.ends", obj.path),
            "a resonator piano voice ends when its modes have died; write \"ends\": \"resonator\"",
        )),
    }
    super::parameter_start(obj, false)?;
    Ok(Plan {
        tables,
        hardness,
        damper,
        lift,
        felt,
        centre,
        sympathy,
        gain,
        level,
        lowpass,
        shelf,
    })
}

impl Plan {
    /// Estimated per-voice cost and its breakdown for the budget message.
    pub(crate) fn cost(&self) -> (u32, String) {
        let filters = u32::from(self.lowpass.is_some()) + u32::from(self.shelf.is_some());
        (
            super::cost::ENVELOPE + cost::RESONATOR + filters * cost::STEREO_FILTER,
            format!(
                "resonator piano {}, stereo filter {}, envelope {}",
                super::cost::shown(cost::RESONATOR),
                super::cost::shown(cost::STEREO_FILTER),
                super::cost::shown(super::cost::ENVELOPE)
            ),
        )
    }
    /// The table set this voice plays.
    pub(crate) fn tables(&self) -> &'static str {
        self.tables
    }

    /// This note's resonator profile. Allocation-free.
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
    ) -> std::result::Result<ResonatorProfile, Failure> {
        let hz = super::check_note(sr, p)?;
        if !(8000.0..=384000.0).contains(&sr) {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        let env: Env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize| inst.eval(index, &env, sr, strict);
        let attack = get(inst.attack)?;
        if strict && attack <= 0.0 {
            return Err(Failure::Rule(
                inst.attack,
                "a resonator piano voice needs an attack above 0",
            ));
        }
        // The definition's release mapping must still hold (it is the
        // controls' display), though the voice's release is its damper.
        if inst.eval_unclamped(inst.release, &env)? < 0.0 {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        get(inst.release)?;
        let lowpass = match self.lowpass {
            Some((cutoff, q)) => Some((get(cutoff)?, get(q)?)),
            None => None,
        };
        let shelf = match self.shelf {
            Some((frequency, q, gain)) => Some((get(frequency)?, get(q)?, get(gain)?)),
            None => None,
        };
        // Pedal controls the clearance in the definition. On the two
        // fitted grands, use its travel to voice the pressure and speed
        // of the return as well. Anchor each piano to its own factory
        // position, including a round trip through a float control.
        // The generic Release setting does not control these dampers.
        let stock = matches!(inst.id(), "note-piano" | "note-overtone");
        let offset = if stock {
            inst.macros().iter().enumerate().find(|(_, m)| m.name == "k2")
                .map_or(0.0, |(index, spec)| {
                    let delta = controls.macros[index] - spec.default;
                    if delta.abs() <= f64::from(f32::EPSILON) {
                        0.0
                    } else {
                        0.92 * delta.clamp(-1.0, 1.0)
                    }
                })
        } else {
            0.0
        };
        Ok(ResonatorProfile {
            attack: attack.max(1e-6),
            level: get(self.level)? * get(self.gain)?,
            release: TAIL_SECONDS,
            velocity: env[slot::V].clamp(0.0, 1.0),
            balance_chords: stock,
            damper_time: if offset < 0.0 {
                1.0 / (1.0 - offset)
            } else {
                1.0 + offset
            },
            damper: get(self.damper)?,
            lift: get(self.lift)?,
            hardness: get(self.hardness)?,
            felt: get(self.felt)?,
            centre: get(self.centre)?,
            sympathy: get(self.sympathy)?,
            lowpass,
            shelf,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table's q ranges are the compiler's shared Q; a definition at a
    /// range's ends compiles and one past them is refused, so the table
    /// tools read is the rule the engine applies.
    #[test]
    fn the_parameter_table_is_the_rule_the_compiler_applies() {
        let Range::Fixed(lo, hi) = super::super::Q else { panic!("Q is fixed") };
        assert_eq!(parameter("lowpass", "q").range, Some((lo, hi)));
        assert_eq!(parameter("low_shelf", "q").range, Some((lo, hi)));
        let piano: serde_json::Value = serde_json::from_str(crate::suite("note-piano").unwrap()).unwrap();
        for p in PARAMETERS.iter().filter(|p| p.at == "source") {
            let (lo, hi) = p.range.unwrap();
            for (value, ok) in [(lo, true), (hi, true), (lo - 0.5, false), (hi + 0.5, false)] {
                let mut doc = piano.clone();
                doc["id"] = "range-probe".into();
                doc["voice"]["sources"][0][p.name] = value.into();
                let compiled = crate::compile(&doc.to_string());
                assert_eq!(compiled.is_ok(), ok, "{} = {value}: {:?}", p.name, compiled.err());
            }
        }
        // The chain's blocks, at their ends.
        let mut doc = piano.clone();
        doc["id"] = "chain-probe".into();
        doc["voice"]["chain"] = serde_json::json!([
            {"type": "lowpass", "cutoff": 3000, "q": 40},
            {"type": "low_shelf", "frequency": 120, "q": 0.0001, "gain_db": -40}
        ]);
        crate::compile(&doc.to_string()).unwrap();
        doc["voice"]["chain"][1]["gain_db"] = 41.into();
        assert!(crate::compile(&doc.to_string()).is_err());
    }
}
