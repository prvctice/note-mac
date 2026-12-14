//! The percussion family: a drum kit. One `drum_kit` source maps notes to
//! pads; a note plays its pad's synthesized voice
//! (`note_dsp::percussion::PercussionVoice`) through the engine's
//! percussion pool (`InstrumentEngine::start_percussion`). A note outside
//! the pad map plays nothing (it is admitted silent and ends at once).
//!
//! ```text
//! "sources": [{ "type": "drum_kit", "pads": [
//!   { "note": 36, "name": "kick", "label": "Kick", "recipe": "kick",
//!     "choke": 0,
//!     "tune": expr, "decay": expr, "tone": expr, "drive": expr,
//!     "level": expr, "pan": expr, "punch": expr, "snap": expr,
//!     "spread": expr, "highpass": expr,
//!     "base": { "body": {...}, "noise": {...}, "metal": {...},
//!               "click": {...}, "wires": n, "bias": n, "response": {...},
//!               "variation": {...} } }, ...] }],
//! "chain": [], "envelope": { "level": expr }, "ends": "percussion"
//! ```
//!
//! - `note`: the pad's MIDI note (General MIDI drum map: 36 kick, 37 rim,
//!   38 snare, 39 clap, 42 closed hat, 46 open hat, 41/45/48 toms, 49
//!   crash, 51 ride, 56 cowbell); each note once.
//! - `recipe`: the pad's starting voice ([`RECIPES`]); `base` overrides any
//!   of its underlying parameters with constants (the shape of
//!   `note_dsp::percussion::PadParams`, every field optional).
//! - `choke`: the pad's choke group (1..8; 0 or absent is none). A hit
//!   fades out (4 ms) every earlier hit of its own pad and of its group.
//! - The player controls, numbers or note expressions
//!   (`note_dsp::percussion::Controls`): `tune` (semitones, -48..48,
//!   default 0), `decay`, `tone`, `punch`, `snap`, `spread` (0..1, 0.5 is
//!   the recipe as written), `drive` (0..1, default 0), `level` (0..4,
//!   default 1), `pan` (-1..1, default 0), `highpass` (Hz, 0..2000, 0 is
//!   none).
//!
//! A host may also offset a hit's controls ([`PadAdjust`]): the drum
//! machine's per-voice knobs and parameter locks.
//!
//! A hit is one-shot (`ends: "percussion"`): the key up changes nothing and
//! the voice ends when its layers have died. Its logical release, the
//! controller's backstop, is [`TAIL_SECONDS`].
use super::{linear_envelope, CompiledInstrument, Compiler, Failure, Range};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Env, Scope};
use crate::json::{Node, Obj};
use note_dsp::percussion::{
    Body, Click, Controls, Metal, Noise, PadParams, Partial, Response, SampleParams, MAX_BURSTS,
    METAL_808,
};
use note_dsp::percussion_voice::PercussionProfile;
use note_dsp::{Error as DspError, VoiceParams};

/// Percussion cost units, in hundredths (see `compile::cost`), measured by
/// `examples/cost_measure.rs --percussion`.
pub mod cost {
    // Measured November 8 (`cost_measure --percussion`, sixteen pads
    // struck together, their first 100 ms, fastest of nine runs), priced
    // with about a quarter of headroom.
    /// The voice at twice the rate: the half-band decimator, the DC
    /// blocker, the fade and the pan (measured 12.8 ns).
    pub const VOICE: u32 = 260;
    /// One body mode, its rotation re-solved every sample while the pitch
    /// sweeps (6.2 ns).
    pub const BODY_MODE: u32 = 125;
    /// The noise layer (1.6 ns) and each of its filters (1.3 ns).
    pub const NOISE: u32 = 40;
    pub const NOISE_FILTER: u32 = 30;
    /// The metal layer's three filters (4.5 ns) and each square (2.3 ns).
    pub const METAL: u32 = 100;
    pub const METAL_SQUARE: u32 = 45;
    /// The click's resonator and noise (2.5 ns).
    pub const CLICK: u32 = 50;
    /// The soft clip at twice the rate (4.7 ns).
    pub const DRIVE: u32 = 95;
    /// The output highpass (2.0 ns).
    pub const HIGHPASS: u32 = 40;
}

/// Source type names this family compiles.
pub const SOURCE_TYPES: [&str; 1] = ["drum_kit"];
/// `percussion`: the hit is one-shot; it ends when its layers have died.
pub const END_RULES: [&str; 1] = ["percussion"];
/// The logical release (seconds): the controller's backstop after a key
/// up, longer than the longest a hit sounds.
pub const TAIL_SECONDS: f64 = 15.0;
/// Most pads a kit maps.
pub const MAX_PADS: usize = 16;
/// Most choke groups.
pub const MAX_CHOKE: u64 = 8;
/// The recipes a pad starts from.
pub const RECIPES: [&str; 13] = [
    "kick",
    "snare",
    "clap",
    "rim",
    "tom",
    "closed_hat",
    "open_hat",
    "crash",
    "ride",
    "cowbell",
    "shaker",
    "clave",
    "tambourine",
];
/// The player controls a pad writes, in [`Controls`] order.
pub const CONTROLS: [&str; 10] = [
    "tune", "decay", "tone", "drive", "level", "pan", "punch", "snap", "spread", "highpass",
];

const TUNE: Range = Range::Fixed(-48.0, 48.0);
const UNIT: Range = Range::Fixed(0.0, 1.0);
const LEVEL: Range = Range::Fixed(0.0, 4.0);
const PAN: Range = Range::Fixed(-1.0, 1.0);
const HIGHPASS: Range = Range::Fixed(0.0, 2000.0);

/// A pad as a host lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct PadInfo {
    pub note: u8,
    pub name: String,
    pub label: String,
    pub recipe: &'static str,
    pub choke: u8,
}

/// Offsets a host adds to a hit's controls (the drum machine's per-voice
/// knobs and parameter locks). [`PadAdjust::NONE`] plays the kit as
/// written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadAdjust {
    /// Semitones added.
    pub tune: f64,
    /// Added to the 0..1 controls (the result is clamped to 0..1).
    pub decay: f64,
    pub tone: f64,
    pub drive: f64,
    pub punch: f64,
    pub snap: f64,
    pub spread: f64,
    /// dB added to the level.
    pub level_db: f64,
    /// Added to the pan (clamped to -1..1).
    pub pan: f64,
    /// The choke group the hit plays in, in place of its pad's (0 is none;
    /// the drum machine's per-voice groups). `None` keeps the kit's.
    pub choke: Option<u8>,
    /// A user sample the pad plays in place of its synthesized layers (the
    /// drum machine's sampler): its recording in the engine's sample bank.
    /// The tune, decay and tone above (with the pad's own) become the
    /// sample's ([`note_dsp::percussion::SampleParams`]); level, pan and
    /// drive stay the pad's. The kit's pad is still evaluated: it plays
    /// when the recording is not resident.
    pub sample: Option<note_dsp::piano::SampleToken>,
}
impl PadAdjust {
    pub const NONE: Self = Self {
        tune: 0.0,
        decay: 0.0,
        tone: 0.0,
        drive: 0.0,
        punch: 0.0,
        snap: 0.0,
        spread: 0.0,
        level_db: 0.0,
        pan: 0.0,
        choke: None,
        sample: None,
    };
}
impl Default for PadAdjust {
    fn default() -> Self {
        Self::NONE
    }
}

/// One compiled pad: its recipe as overridden and its controls' parameter
/// indices (in [`CONTROLS`] order).
#[derive(Clone, Debug)]
struct Pad {
    info: PadInfo,
    base: PadParams,
    controls: [usize; 10],
}

/// A compiled kit.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pads: Vec<Pad>,
    /// The pad each note plays.
    by_note: [Option<u8>; 128],
    level: usize,
}

/// A recipe's starting parameters.
pub fn recipe(name: &str) -> Option<PadParams> {
    let s = PadParams::SILENT;
    Some(match name {
        "kick" => PadParams {
            body: Body {
                level: 1.0,
                hz: 50.0,
                decay: 0.55,
                sweep: 26.0,
                sweep_time: 0.022,
                strike: 0.0,
                partials: [Partial::OFF; 2],
            },
            click: Click {
                level: 0.25,
                hz: 2800.0,
                decay: 0.006,
                noise: 0.5,
            },
            response: Response {
                curve: 1.4,
                tone: 1.0,
                decay: 0.25,
                sweep: 0.45,
                noise_db: 0.0,
            },
            ..s
        },
        "snare" => PadParams {
            body: Body {
                level: 0.501,
                hz: 185.0,
                decay: 0.18,
                sweep: 5.0,
                sweep_time: 0.012,
                strike: 0.0006,
                partials: [
                    Partial {
                        ratio: 1.78,
                        level: 0.319,
                        decay: 0.12,
                    },
                    Partial {
                        ratio: 2.6,
                        level: 0.109,
                        decay: 0.06,
                    },
                ],
            },
            noise: Noise {
                level: 0.592,
                attack: 0.0004,
                decay: 0.22,
                highpass: 900.0,
                lowpass: 9500.0,
                ..Noise::OFF
            },
            click: Click {
                level: 0.137,
                hz: 4000.0,
                decay: 0.003,
                noise: 0.7,
            },
            response: Response {
                tone: 1.2,
                noise_db: -4.0,
                ..Response::DEFAULT
            },
            ..s
        },
        "clap" => PadParams {
            noise: Noise {
                level: 4.5,
                attack: 0.0003,
                decay: 0.32,
                highpass: 600.0,
                bandpass: 1250.0,
                lowpass: 7000.0,
                q: 1.6,
                bursts: 4,
                spacing: 0.0105,
                burst_decay: 0.025,
            },
            response: Response {
                tone: 0.8,
                ..Response::DEFAULT
            },
            ..s
        },
        "rim" => PadParams {
            body: Body {
                level: 0.7,
                hz: 470.0,
                decay: 0.05,
                sweep: 2.0,
                sweep_time: 0.004,
                strike: 0.0002,
                partials: [
                    Partial {
                        ratio: 3.6,
                        level: 0.5,
                        decay: 0.035,
                    },
                    Partial {
                        ratio: 1.47,
                        level: 0.3,
                        decay: 0.03,
                    },
                ],
            },
            click: Click {
                level: 0.4,
                hz: 5500.0,
                decay: 0.002,
                noise: 0.4,
            },
            ..s
        },
        "tom" => PadParams {
            body: Body {
                level: 0.9,
                hz: 110.0,
                decay: 0.45,
                sweep: 7.0,
                sweep_time: 0.04,
                strike: 0.0008,
                partials: [
                    Partial {
                        ratio: 1.5,
                        level: 0.3,
                        decay: 0.25,
                    },
                    Partial {
                        ratio: 2.25,
                        level: 0.12,
                        decay: 0.15,
                    },
                ],
            },
            noise: Noise {
                level: 0.15,
                decay: 0.1,
                highpass: 300.0,
                lowpass: 4000.0,
                ..Noise::OFF
            },
            click: Click {
                level: 0.2,
                hz: 1800.0,
                decay: 0.004,
                noise: 0.4,
            },
            ..s
        },
        "closed_hat" => PadParams {
            metal: Metal {
                level: 4.9,
                highpass: 7000.0,
                bandpass: 10000.0,
                q: 0.9,
                decay: 0.07,
                ..Metal::OFF
            },
            noise: Noise {
                level: 1.225,
                decay: 0.05,
                highpass: 8000.0,
                ..Noise::OFF
            },
            response: Response {
                tone: 0.8,
                decay: 0.3,
                ..Response::DEFAULT
            },
            ..s
        },
        "open_hat" => PadParams {
            metal: Metal {
                level: 3.7,
                highpass: 7000.0,
                bandpass: 10000.0,
                q: 0.9,
                decay: 0.55,
                ..Metal::OFF
            },
            noise: Noise {
                level: 0.925,
                decay: 0.45,
                highpass: 8000.0,
                ..Noise::OFF
            },
            response: Response {
                tone: 0.8,
                decay: 0.3,
                ..Response::DEFAULT
            },
            ..s
        },
        "crash" => PadParams {
            metal: Metal {
                level: 1.96,
                highpass: 5000.0,
                bandpass: 8000.0,
                q: 0.7,
                decay: 1.6,
                low_bandpass: 3400.0,
                low_level: 1.103,
                low_decay: 0.9,
                ..Metal::OFF
            },
            noise: Noise {
                level: 0.858,
                attack: 0.002,
                decay: 1.4,
                highpass: 4000.0,
                lowpass: 14000.0,
                ..Noise::OFF
            },
            ..s
        },
        "ride" => PadParams {
            body: Body {
                level: 0.372,
                hz: 2150.0,
                decay: 0.9,
                sweep: 0.0,
                sweep_time: 0.01,
                strike: 0.0,
                partials: [
                    Partial {
                        ratio: 1.37,
                        level: 0.248,
                        decay: 0.7,
                    },
                    Partial {
                        ratio: 2.03,
                        level: 0.155,
                        decay: 0.5,
                    },
                ],
            },
            metal: Metal {
                level: 1.86,
                hz: 266.9,
                highpass: 4500.0,
                bandpass: 6500.0,
                q: 1.2,
                decay: 2.2,
                low_bandpass: 2600.0,
                low_level: 0.93,
                low_decay: 1.2,
                ..Metal::OFF
            },
            noise: Noise {
                level: 0.372,
                decay: 1.5,
                highpass: 6000.0,
                ..Noise::OFF
            },
            click: Click {
                level: 0.775,
                hz: 5200.0,
                decay: 0.003,
                noise: 0.3,
            },
            ..s
        },
        "cowbell" => PadParams {
            metal: Metal {
                level: 0.516,
                hz: 540.0,
                ratios: [1.0, 1.481_5, 1.0, 1.0, 1.0, 1.0],
                count: 2,
                highpass: 0.0,
                bandpass: 1600.0,
                q: 0.9,
                decay: 0.07,
                low_bandpass: 900.0,
                low_level: 0.602,
                low_decay: 0.35,
            },
            ..s
        },
        "shaker" => PadParams {
            noise: Noise {
                level: 1.47,
                attack: 0.012,
                decay: 0.09,
                highpass: 4500.0,
                bandpass: 8000.0,
                q: 0.8,
                bursts: 2,
                spacing: 0.018,
                burst_decay: 0.03,
                ..Noise::OFF
            },
            ..s
        },
        "clave" => PadParams {
            body: Body {
                level: 1.032,
                hz: 2500.0,
                decay: 0.06,
                sweep: 0.0,
                sweep_time: 0.01,
                strike: 0.0001,
                partials: [Partial::OFF; 2],
            },
            click: Click {
                level: 0.258,
                hz: 6000.0,
                decay: 0.001,
                noise: 0.2,
            },
            ..s
        },
        "tambourine" => PadParams {
            metal: Metal {
                level: 1.995,
                hz: 1370.0,
                ratios: METAL_808,
                count: 6,
                highpass: 6000.0,
                bandpass: 9500.0,
                q: 1.6,
                decay: 0.18,
                ..Metal::OFF
            },
            noise: Noise {
                level: 1.14,
                attack: 0.003,
                decay: 0.12,
                highpass: 7000.0,
                bursts: 3,
                spacing: 0.012,
                burst_decay: 0.04,
                ..Noise::OFF
            },
            ..s
        },
        _ => return None,
    })
}

/// A number field of `obj` into `slot`, checked against `lo..=hi`.
fn number(obj: &Obj, key: &str, lo: f64, hi: f64, slot: &mut f32) -> Result<()> {
    if let Some(n) = obj.get(key) {
        *slot = super::number_in(n.node(), lo, hi)? as f32;
    }
    Ok(())
}

/// A pad's `base`: constants over its recipe.
fn base(node: Node, params: &mut PadParams) -> Result<()> {
    let obj = node.object(&[
        "body",
        "noise",
        "metal",
        "click",
        "bias",
        "wires",
        "response",
        "variation",
    ])?;
    if let Some(n) = obj.get("body") {
        let b = n.node().object(&[
            "level",
            "hz",
            "decay",
            "sweep",
            "sweep_time",
            "strike",
            "partials",
        ])?;
        let p = &mut params.body;
        number(&b, "level", 0.0, 8.0, &mut p.level)?;
        number(&b, "hz", 5.0, 20000.0, &mut p.hz)?;
        number(&b, "decay", 0.001, 30.0, &mut p.decay)?;
        number(&b, "sweep", -48.0, 72.0, &mut p.sweep)?;
        number(&b, "sweep_time", 0.0001, 2.0, &mut p.sweep_time)?;
        number(&b, "strike", 0.0, 0.01, &mut p.strike)?;
        if let Some(list) = b.get("partials") {
            let items = list.node().array()?;
            if items.len() > 2 {
                return Err(list
                    .node()
                    .error(ErrorKind::Range, "a body has at most two partials"));
            }
            p.partials = [Partial::OFF; 2];
            for (i, item) in items.iter().enumerate() {
                let q = item.node().object(&["ratio", "level", "decay"])?;
                let slot = &mut p.partials[i];
                *slot = Partial {
                    ratio: super::number_in(q.req("ratio")?.node(), 0.05, 40.0)? as f32,
                    level: super::number_in(q.req("level")?.node(), 0.0, 8.0)? as f32,
                    decay: super::number_in(q.req("decay")?.node(), 0.001, 30.0)? as f32,
                };
            }
        }
    }
    if let Some(n) = obj.get("noise") {
        let o = n.node().object(&[
            "level",
            "attack",
            "decay",
            "highpass",
            "bandpass",
            "lowpass",
            "q",
            "bursts",
            "spacing",
            "burst_decay",
        ])?;
        let p = &mut params.noise;
        number(&o, "level", 0.0, 8.0, &mut p.level)?;
        number(&o, "attack", 0.0, 0.1, &mut p.attack)?;
        number(&o, "decay", 0.001, 30.0, &mut p.decay)?;
        number(&o, "highpass", 0.0, 40000.0, &mut p.highpass)?;
        number(&o, "bandpass", 0.0, 40000.0, &mut p.bandpass)?;
        number(&o, "lowpass", 0.0, 40000.0, &mut p.lowpass)?;
        number(&o, "q", 0.1, 40.0, &mut p.q)?;
        if let Some(b) = o.get("bursts") {
            p.bursts = b.node().integer(1, MAX_BURSTS as u64)? as u8;
        }
        number(&o, "spacing", 0.0005, 0.1, &mut p.spacing)?;
        number(&o, "burst_decay", 0.001, 2.0, &mut p.burst_decay)?;
    }
    if let Some(n) = obj.get("metal") {
        let o = n.node().object(&[
            "level",
            "hz",
            "ratios",
            "highpass",
            "bandpass",
            "q",
            "decay",
            "low_bandpass",
            "low_level",
            "low_decay",
        ])?;
        let p = &mut params.metal;
        number(&o, "level", 0.0, 8.0, &mut p.level)?;
        number(&o, "hz", 10.0, 8000.0, &mut p.hz)?;
        if let Some(list) = o.get("ratios") {
            let items = list.node().array()?;
            if items.is_empty() || items.len() > 6 {
                return Err(list
                    .node()
                    .error(ErrorKind::Range, "the metal has one to six squares"));
            }
            p.ratios = [1.0; 6];
            for (i, item) in items.iter().enumerate() {
                p.ratios[i] = super::number_in(item.node(), 0.1, 40.0)? as f32;
            }
            p.count = items.len() as u8;
        }
        number(&o, "highpass", 0.0, 40000.0, &mut p.highpass)?;
        number(&o, "bandpass", 0.0, 40000.0, &mut p.bandpass)?;
        number(&o, "q", 0.1, 40.0, &mut p.q)?;
        number(&o, "decay", 0.001, 30.0, &mut p.decay)?;
        number(&o, "low_bandpass", 0.0, 40000.0, &mut p.low_bandpass)?;
        number(&o, "low_level", 0.0, 8.0, &mut p.low_level)?;
        number(&o, "low_decay", 0.001, 30.0, &mut p.low_decay)?;
    }
    if let Some(n) = obj.get("click") {
        let o = n.node().object(&["level", "hz", "decay", "noise"])?;
        let p = &mut params.click;
        number(&o, "level", 0.0, 8.0, &mut p.level)?;
        number(&o, "hz", 20.0, 40000.0, &mut p.hz)?;
        number(&o, "decay", 0.0001, 0.2, &mut p.decay)?;
        number(&o, "noise", 0.0, 1.0, &mut p.noise)?;
    }
    number(&obj, "wires", 0.0, 1.0, &mut params.wires)?;
    number(&obj, "bias", -0.5, 0.5, &mut params.bias)?;
    if let Some(n) = obj.get("response") {
        let o = n
            .node()
            .object(&["curve", "tone", "decay", "sweep", "noise_db"])?;
        let p = &mut params.response;
        number(&o, "curve", 0.1, 6.0, &mut p.curve)?;
        number(&o, "tone", 0.0, 6.0, &mut p.tone)?;
        number(&o, "decay", 0.0, 0.95, &mut p.decay)?;
        number(&o, "sweep", 0.0, 1.0, &mut p.sweep)?;
        number(&o, "noise_db", -48.0, 24.0, &mut p.noise_db)?;
    }
    if let Some(n) = obj.get("variation") {
        let o = n.node().object(&["cents", "db", "decay"])?;
        let p = &mut params.variation;
        number(&o, "cents", 0.0, 100.0, &mut p.cents)?;
        number(&o, "db", 0.0, 6.0, &mut p.db)?;
        number(&o, "decay", 0.0, 0.5, &mut p.decay)?;
    }
    Ok(())
}

/// Compile a voice whose source is one drum kit.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources = obj.req("sources")?;
    let items = sources.node().array()?;
    if let Some(extra) = items.get(1) {
        return Err(extra.node().error(
            ErrorKind::Unsupported,
            "a percussion voice plays one drum_kit source",
        ));
    }
    let src = items[0].node().object(&["type", "pads"])?;
    let pads_node = src.req("pads")?;
    let pad_items = pads_node.node().array()?;
    if pad_items.is_empty() || pad_items.len() > MAX_PADS {
        return Err(pads_node
            .node()
            .error(ErrorKind::Range, format!("a kit maps 1 to {MAX_PADS} pads")));
    }
    let mut pads: Vec<Pad> = Vec::with_capacity(pad_items.len());
    let mut by_note = [None; 128];
    for (index, item) in pad_items.iter().enumerate() {
        let mut allowed = vec!["note", "name", "label", "recipe", "choke", "base"];
        allowed.extend(CONTROLS);
        let p = item.node().object(&allowed)?;
        let note_node = p.req("note")?;
        let key = note_node.node().integer(0, 127)? as usize;
        if by_note[key].is_some() {
            return Err(note_node.node().error(
                ErrorKind::Duplicate,
                format!("note {key} is mapped to two pads"),
            ));
        }
        let name_node = p.req("name")?;
        let name = super::ident(name_node.node(), "pad name", 24)?;
        if pads.iter().any(|pad| pad.info.name == name) {
            return Err(name_node.node().error(
                ErrorKind::Duplicate,
                format!("pad '{name}' is declared twice"),
            ));
        }
        let label = match p.get("label") {
            Some(n) => super::text(n.node(), 24)?,
            None => name.clone(),
        };
        let recipe_node = p.req("recipe")?;
        let recipe_name = recipe_node.node().choice(&RECIPES)?;
        let mut params = recipe(recipe_name).expect("every listed recipe exists");
        if let Some(b) = p.get("base") {
            base(b.node(), &mut params)?;
        }
        if !params.valid() {
            return Err(item
                .node()
                .error(ErrorKind::Range, "the pad's parameters are out of range"));
        }
        let choke = match p.get("choke") {
            Some(n) => n.node().integer(0, MAX_CHOKE)? as u8,
            None => 0,
        };
        let neutral = Controls::NEUTRAL;
        let controls = [
            c.opt_param(&p, "tune", note, TUNE, f64::from(neutral.tune))?,
            c.opt_param(&p, "decay", note, UNIT, f64::from(neutral.decay))?,
            c.opt_param(&p, "tone", note, UNIT, f64::from(neutral.tone))?,
            c.opt_param(&p, "drive", note, UNIT, f64::from(neutral.drive))?,
            c.opt_param(&p, "level", note, LEVEL, f64::from(neutral.level))?,
            c.opt_param(&p, "pan", note, PAN, f64::from(neutral.pan))?,
            c.opt_param(&p, "punch", note, UNIT, f64::from(neutral.punch))?,
            c.opt_param(&p, "snap", note, UNIT, f64::from(neutral.snap))?,
            c.opt_param(&p, "spread", note, UNIT, f64::from(neutral.spread))?,
            c.opt_param(&p, "highpass", note, HIGHPASS, f64::from(neutral.highpass))?,
        ];
        by_note[key] = Some(index as u8);
        pads.push(Pad {
            info: PadInfo {
                note: key as u8,
                name,
                label,
                recipe: RECIPES.iter().find(|r| **r == recipe_name).unwrap(),
                choke,
            },
            base: params,
            controls,
        });
    }
    // The voice has its own filters: its chain is empty.
    if let Some(chain) = obj.get("chain") {
        if let Some(first) = chain.node().array()?.first() {
            return Err(first.node().error(
                ErrorKind::Unsupported,
                "a percussion voice has no chain blocks (each pad carries its own filters)",
            ));
        }
    }
    let level = linear_envelope(c, obj)?;
    match obj.get("ends") {
        Some(n) => {
            let rule = n.node().choice(&super::END_RULES)?;
            if !END_RULES.contains(&rule) {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    "a percussion voice is one-shot; write \"ends\": \"percussion\"",
                ));
            }
        }
        None => {
            return Err(DefinitionError::new(
                ErrorKind::Missing,
                format!("{}.ends", obj.path),
                "a percussion voice is one-shot; write \"ends\": \"percussion\"",
            ))
        }
    }
    super::parameter_start(obj, false)?;
    Ok(Plan {
        pads,
        by_note,
        level,
    })
}

impl Plan {
    /// Estimated per-voice cost (the dearest pad) and its breakdown.
    pub(crate) fn cost(&self, inst_params: &dyn Fn(usize) -> Option<f64>) -> (u32, String) {
        let mut worst = (0, String::new());
        for pad in &self.pads {
            let b = &pad.base;
            let modes = u32::from(b.body.level > 0.0)
                + b.body.partials.iter().filter(|p| p.level > 0.0).count() as u32;
            let mut total = cost::VOICE + modes * cost::BODY_MODE;
            if b.noise.level > 0.0 {
                let filters = [b.noise.highpass, b.noise.bandpass, b.noise.lowpass]
                    .iter()
                    .filter(|f| **f > 0.0)
                    .count() as u32;
                total += cost::NOISE + filters * cost::NOISE_FILTER;
                if b.wires > 0.0 && modes > 0 {
                    total += cost::NOISE_FILTER;
                }
            }
            if b.metal.level > 0.0 || b.metal.low_level > 0.0 {
                total += cost::METAL + u32::from(b.metal.count) * cost::METAL_SQUARE;
            }
            if b.click.level > 0.0 {
                total += cost::CLICK;
            }
            // A drive or highpass written as a constant 0 costs nothing.
            let off = |i: usize| inst_params(pad.controls[i]) == Some(0.0);
            if !off(3) {
                total += cost::DRIVE;
            }
            if !off(9) {
                total += cost::HIGHPASS;
            }
            if total > worst.0 {
                worst = (
                    total,
                    format!(
                        "percussion pad '{}' {}",
                        pad.info.name,
                        super::cost::shown(total)
                    ),
                );
            }
        }
        (
            super::cost::ENVELOPE + worst.0,
            format!(
                "{}, envelope {}",
                worst.1,
                super::cost::shown(super::cost::ENVELOPE)
            ),
        )
    }

    /// The kit's pads, in the definition's order.
    pub(crate) fn pads(&self) -> impl Iterator<Item = &PadInfo> {
        self.pads.iter().map(|p| &p.info)
    }

    /// One pad's sound for this hit. Allocation-free.
    fn sound(
        &self,
        inst: &CompiledInstrument,
        pad: &Pad,
        env: &Env,
        sr: f64,
        strict: bool,
        adjust: &PadAdjust,
    ) -> std::result::Result<(PadParams, Option<SampleParams>), Failure> {
        let mut v = [0.0f64; 10];
        for (value, index) in v.iter_mut().zip(pad.controls) {
            *value = inst.eval(index, env, sr, strict)?;
        }
        let unit = |x: f64, d: f64| (x + d).clamp(0.0, 1.0) as f32;
        let controls = Controls {
            tune: (v[0] + adjust.tune).clamp(-48.0, 48.0) as f32,
            decay: unit(v[1], adjust.decay),
            tone: unit(v[2], adjust.tone),
            drive: unit(v[3], adjust.drive),
            level: (v[4] * libm::pow(10.0, adjust.level_db.clamp(-96.0, 24.0) / 20.0)) as f32,
            pan: (v[5] + adjust.pan).clamp(-1.0, 1.0) as f32,
            punch: unit(v[6], adjust.punch),
            snap: unit(v[7], adjust.snap),
            spread: unit(v[8], adjust.spread),
            highpass: v[9] as f32,
        };
        let sample = adjust.sample.map(|token| {
            SampleParams::from_controls(
                token,
                controls.tune,
                controls.decay,
                controls.tone,
                pad.base.response.curve,
            )
        });
        Ok((pad.base.with_controls(&controls), sample))
    }

    /// This hit's profile. Allocation-free.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
        adjust: &PadAdjust,
    ) -> std::result::Result<PercussionProfile, Failure> {
        let hz = super::check_note(sr, p)?;
        if !(8000.0..=384000.0).contains(&sr) {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        let finite = |x: f64| x.is_finite();
        if ![
            adjust.tune,
            adjust.decay,
            adjust.tone,
            adjust.drive,
            adjust.punch,
            adjust.snap,
            adjust.spread,
            adjust.level_db,
            adjust.pan,
        ]
        .into_iter()
        .all(finite)
        {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let env: Env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize| inst.eval(index, &env, sr, strict);
        let attack = get(inst.attack)?;
        // The definition's release mapping must still hold (it is the
        // controls' display), though a hit ignores its key up.
        if inst.eval_unclamped(inst.release, &env)? < 0.0 {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        get(inst.release)?;
        let key = p.midi.round();
        let pad = (0.0..=127.0)
            .contains(&key)
            .then(|| self.by_note[key as usize])
            .flatten()
            .map(|i| &self.pads[usize::from(i)]);
        if strict {
            // Probing: every pad's controls at these inputs.
            for pad in &self.pads {
                self.sound(inst, pad, &env, sr, true, adjust)?;
            }
        }
        let (sound, sample) = match pad {
            Some(pad) => {
                let (sound, sample) = self.sound(inst, pad, &env, sr, strict, adjust)?;
                (Some(sound), sample)
            }
            None => (None, None),
        };
        Ok(PercussionProfile {
            attack: attack.max(1e-6),
            level: get(self.level)?,
            // A sampled hit shares the backstop: the controller's envelope
            // is the kit pad's, so the two must agree.
            release: TAIL_SECONDS,
            velocity: env[slot::V].clamp(0.0, 1.0),
            pad: pad.map_or(
                if (0.0..=127.0).contains(&key) {
                    key as u8
                } else {
                    0
                },
                |p| p.info.note,
            ),
            choke: match adjust.choke {
                Some(group) if pad.is_some() => group.min(MAX_CHOKE as u8),
                _ => pad.map_or(0, |p| p.info.choke),
            },
            sound,
            sample,
        })
    }
}
