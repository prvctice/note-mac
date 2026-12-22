//! The string renderer family (Ice): three detuned (triangle, sawtooth)
//! string pairs, a body and an inharmonic partial oscillator and a seeded
//! noise thump, every tone source detuned by one instrument-scope modulator
//! (the tape); then the voice lowpass (optional exponential sweep), a
//! multi-stage exponential amp, a 2x `tape` shaper, gain, high shelf and
//! highpass; the linear output envelope. Compiles onto the modal
//! `InstrumentProfile` (sources, lowpass, envelope) plus
//! `note_dsp::ice::StringProfile` and renders through the Ice voice.
use super::blocks::{
    self, chain_in_order, cost as block_cost, level, modulated, noise, sources_in_order,
    FilterPlan, LevelPlan, Modulated, NoisePlan, NoiseRules, ScopePlan, CENTS, RATIO, STAGE_LEVEL,
};
use super::{linear_envelope, CompiledInstrument, Compiler, Failure, Range, LEVEL, Q};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Scope};
use crate::json::Obj;
use note_dsp::ice::{StringProfile, SOURCES as SLOTS};
use note_dsp::instrument::{ModeSpec, ProfileParts, Sweep, MAX_SOURCES};
use note_dsp::waveform::Waveform;
use note_dsp::VoiceParams;

/// Source type names this family compiles (the first selects the family).
/// String cost units beyond the shared blocks, in hundredths.
pub mod cost {
    /// What a string voice costs beyond its priced blocks (measured as a
    /// residual): mixing the string pairs and the tape stage's routing.
    pub const STRING_GRAPH: u32 = 0;
}

pub const SOURCE_TYPES: [&str; 3] = ["string", "oscillator", "noise"];
/// The string sources, in the order the renderer mixes them.
const SOURCES: [&str; 6] = [
    "string",
    "string",
    "string",
    "oscillator",
    "oscillator",
    "noise",
];
/// The string chain, in signal order.
pub const CHAIN: [&str; 6] = ["lowpass", "amp", "shaper", "gain", "high_shelf", "highpass"];
/// Table waveforms an oscillator may read (the prepared band-limited tables).
const WAVEFORMS: [&str; 4] = ["sine_table", "sawtooth", "triangle", "square"];
const SWEEP_SECONDS: Range = Range::Fixed(0.001, 30.0);

#[derive(Clone, Copy, Debug)]
struct StringPlan {
    ratio: usize,
    detune: usize,
    level: usize,
    saw: usize,
}
#[derive(Clone, Copy, Debug)]
struct OscillatorPlan {
    ratio: usize,
    detune: usize,
    waveform: Waveform,
}
#[derive(Clone, Copy, Debug)]
struct SweepPlan {
    from: usize,
    to: usize,
    duration: usize,
}
/// A compiled string voice: parameter indices into the instrument's params.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    strings: [StringPlan; 3],
    body: OscillatorPlan,
    body_level: usize,
    partial: OscillatorPlan,
    partial_level: LevelPlan,
    noise: NoisePlan,
    cutoff: usize,
    q: usize,
    sweep: Option<SweepPlan>,
    amp: LevelPlan,
    drive: usize,
    post: usize,
    high_shelf: FilterPlan,
    highpass: FilterPlan,
    level: usize,
    tape: Option<usize>,
    scope: ScopePlan,
    /// `voice.parameter_start: "admission"`.
    initialize_at_admission: bool,
}

/// Every tone source follows the same modulator (or none): the renderer
/// detunes all of them by one tape.
fn same_tape(tape: &mut Option<Option<usize>>, detune: Modulated, path: &str) -> Result<usize> {
    match tape {
        None => *tape = Some(detune.modulator),
        Some(m) if *m == detune.modulator => {}
        Some(_) => {
            return Err(DefinitionError::new(
                ErrorKind::Unsupported,
                path,
                "string voices detune every tone source by the same modulator (or none)",
            ))
        }
    }
    Ok(detune.base)
}
fn waveform(name: &str) -> Waveform {
    match name {
        "sine_table" => Waveform::Sine,
        "sawtooth" => Waveform::Sawtooth,
        "triangle" => Waveform::Triangle,
        _ => Waveform::Square,
    }
}
/// Compile a voice whose first source is a `string` pair.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj, scope: &ScopePlan) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources_node = obj.req("sources")?;
    let sources = sources_in_order(&sources_node, &SOURCES)?;
    let mut tape: Option<Option<usize>> = None;
    let mut strings = Vec::new();
    for source in &sources[..3] {
        let s = source
            .node()
            .object(&["type", "ratio", "detune", "level", "saw"])?;
        let ratio = c.opt_param(&s, "ratio", note, RATIO, 1.0)?;
        let detune_node = s.req("detune")?;
        let detune = modulated(c, detune_node.node(), scope, CENTS)?;
        let detune = same_tape(&mut tape, detune, &detune_node.path)?;
        strings.push(StringPlan {
            ratio,
            detune,
            level: c.param(s.req("level")?.node(), note, LEVEL)?,
            saw: c.param(s.req("saw")?.node(), note, LEVEL)?,
        });
    }
    let mut oscillators = Vec::new();
    for source in &sources[3..5] {
        let o = source
            .node()
            .object(&["type", "waveform", "ratio", "detune", "level"])?;
        let shape = match o.get("waveform") {
            Some(w) => waveform(w.node().choice(&WAVEFORMS).map_err(|e| {
                super::unsupported_choice(e, "string oscillators read the prepared tables")
            })?),
            None => Waveform::Sine,
        };
        let ratio = c.opt_param(&o, "ratio", note, RATIO, 1.0)?;
        let detune = match o.get("detune") {
            Some(n) => {
                let d = modulated(c, n.node(), scope, CENTS)?;
                same_tape(&mut tape, d, &n.path)?
            }
            None => {
                let path = format!("{}.detune", o.path);
                same_tape(
                    &mut tape,
                    Modulated {
                        base: c.constant(&path, 0.0, CENTS),
                        modulator: None,
                    },
                    &path,
                )?
            }
        };
        oscillators.push((
            OscillatorPlan {
                ratio,
                detune,
                waveform: shape,
            },
            o.req("level")?,
        ));
    }
    let body_level_node = oscillators[0].1.node();
    if body_level_node.value.is_object() {
        return Err(body_level_node.error(
            ErrorKind::Unsupported,
            "the body oscillator has a constant level (the partial may move)",
        ));
    }
    let body_level = c.param(body_level_node, note, LEVEL)?;
    let partial_level = level(c, oscillators[1].1.node(), STAGE_LEVEL)?;
    let noise = noise(
        c,
        sources[5].node(),
        &NoiseRules {
            filters: &["lowpass"],
            random: "seed",
            enabled: false,
            frequency: blocks::FREQUENCY,
        },
    )?;

    let chain_node = obj.req("chain")?;
    let chain = chain_in_order(&chain_node, &CHAIN)?;
    let lp = chain[0].node().object(&["type", "cutoff", "q", "sweep"])?;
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
    let a = chain[1].node().object(&["type", "from", "stages"])?;
    let amp = blocks::stages(c, &a)?;
    let drive = blocks::shaper(c, chain[2].node(), "tape")?;
    let post = blocks::gain(c, chain[3].node())?;
    let high_shelf = blocks::filter(c, chain[4].node(), "high_shelf")?;
    let highpass = blocks::filter(c, chain[5].node(), "highpass")?;

    let level = linear_envelope(c, obj)?;
    blocks::release_end(obj)?;
    let [first, second, third] = [strings[0], strings[1], strings[2]];
    Ok(Plan {
        strings: [first, second, third],
        body: oscillators[0].0,
        body_level,
        partial: oscillators[1].0,
        partial_level,
        noise,
        cutoff,
        q,
        sweep,
        amp,
        drive,
        post,
        high_shelf,
        highpass,
        level,
        tape: tape.flatten(),
        scope: scope.clone(),
        initialize_at_admission: super::parameter_start(obj, true)?,
    })
}

impl Plan {
    /// Estimated per-voice cost and its breakdown for the budget message.
    pub(crate) fn cost(&self) -> (u32, String) {
        use super::modal::cost::{LOWPASS, SWEEP};
        let cost = super::cost::ENVELOPE
            + 8 * block_cost::TABLE_OSCILLATOR
            + if self.tape.is_some() {
                8 * block_cost::MODULATED_DETUNE
            } else {
                0
            }
            + if self.partial_level.is_constant() {
                0
            } else {
                block_cost::STAGES
            }
            + block_cost::NOISE
            + block_cost::BIQUAD
            + LOWPASS
            + if self.sweep.is_some() { SWEEP } else { 0 }
            + block_cost::STAGES
            + block_cost::SHAPER_2X
            + 2 * block_cost::BIQUAD
            + cost::STRING_GRAPH;
        (
            cost,
            format!(
                "envelope {}, table oscillator {}, modulated detune {}, stages {}, noise {}, biquad {}, lowpass {}, sweep {}, 2x shaper {}, string graph {}",
                super::cost::shown(super::cost::ENVELOPE),
                super::cost::shown(block_cost::TABLE_OSCILLATOR),
                super::cost::shown(block_cost::MODULATED_DETUNE),
                super::cost::shown(block_cost::STAGES),
                super::cost::shown(block_cost::NOISE),
                super::cost::shown(block_cost::BIQUAD),
                super::cost::shown(LOWPASS),
                super::cost::shown(SWEEP),
                super::cost::shown(block_cost::SHAPER_2X),
                super::cost::shown(cost::STRING_GRAPH),
            ),
        )
    }
    pub(crate) fn noise_burst(&self) -> note_dsp::blocks::NoiseBurst {
        self.noise.burst
    }

    /// This note's modal parts and string profile. The input checks follow
    /// the hand-written path (`InstrumentProfile::new`).
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
    ) -> std::result::Result<(ProfileParts, StringProfile), Failure> {
        let hz = super::check_note(sr, p)?;
        let mut env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize, env: &crate::expr::Env| inst.eval(index, env, sr, strict);
        // Disabled slots carry the hand-written filler (ratio 1, level 1).
        let mut modes = [ModeSpec {
            ratio: 1.0,
            level: 1.0,
            decay: f64::INFINITY,
            ..ModeSpec::default()
        }; MAX_SOURCES];
        let tone = |ratio: f64, detune: f64, waveform: Waveform| ModeSpec {
            ratio,
            level: 1.0,
            decay: f64::INFINITY,
            detune,
            waveform: Some(waveform),
            ..ModeSpec::default()
        };
        let mut strings = [(0.0f32, 0.0f32); 3];
        for (i, s) in self.strings.iter().enumerate() {
            let ratio = get(s.ratio, &env)?;
            let detune = get(s.detune, &env)?;
            modes[2 * i] = tone(ratio, detune, Waveform::Triangle);
            modes[2 * i + 1] = tone(ratio, detune, Waveform::Sawtooth);
            strings[i] = (get(s.level, &env)? as f32, get(s.saw, &env)? as f32);
        }
        for (slot, o) in [(6, self.body), (7, self.partial)] {
            modes[slot] = tone(get(o.ratio, &env)?, get(o.detune, &env)?, o.waveform);
        }
        modes[SLOTS - 1] = ModeSpec {
            ratio: 0.0,
            level: 1.0,
            decay: f64::INFINITY,
            ..ModeSpec::default()
        };
        let cutoff = get(self.cutoff, &env)?;
        let q = get(self.q, &env)?;
        let filter_sweep = match self.sweep {
            Some(sweep) => {
                env[slot::CUTOFF] = cutoff;
                // The lowpass keeps its own Q while it sweeps.
                Some(Sweep {
                    from: get(sweep.from, &env)? as f32,
                    to: get(sweep.to, &env)? as f32,
                    seconds: get(sweep.duration, &env)?,
                    q,
                })
            }
            None => None,
        };
        let parts = ProfileParts {
            attack: get(inst.attack, &env)?,
            level: get(self.level, &env)?,
            release: get(inst.release, &env)?,
            mode_mask: (1 << SLOTS) - 1,
            modes,
            cutoff,
            q,
            pan: None,
            tremolo: None,
            notify_source_end: false,
            filter_sweep,
            string_loss: 0.0,
                drift: None,
                knock: None,
                string: None,
                bowed: None,
                synth: None,
                glide: None,
            initialize_at_admission: self.initialize_at_admission,
        };
        let profile = StringProfile {
            strings,
            body: get(self.body_level, &env)? as f32,
            inharmonic: self.partial_level.evaluate(inst, &env, sr, strict)?,
            noise: self.noise.burst,
            noise_filter: self.noise.filter.evaluate(inst, &env, sr, strict)?,
            noise_gain: get(self.noise.level, &env)? as f32,
            amp: self.amp.evaluate(inst, &env, sr, strict)?,
            drive: get(self.drive, &env)? as f32,
            post: get(self.post, &env)? as f32,
            high_shelf: self.high_shelf.evaluate(inst, &env, sr, strict)?,
            highpass: self.highpass.evaluate(inst, &env, sr, strict)?,
            tape: self.tape,
            scope: self.scope.profile,
        };
        Ok((parts, profile))
    }
}
