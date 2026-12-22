//! Strip racks: the effects a player adds to a Mixer strip (each track,
//! the drums, the master), one unit at a time, and the saved chains a rack
//! loads by name (`note.chain/1`).
//!
//! A rack is a list of **units**. A unit is one chain block (`phaser`,
//! `tape`, `plate` ...) written as the format writes a block, with plain
//! numbers only (no `x`/`y` expressions, no keys but its own input, no
//! impulse files), plus whether it is on. A rack compiles onto the same
//! `note_dsp` chain an instrument's attitude does, one block per unit in
//! rack order; its parameter ids are `rack.<unit id>.<name>`.
//!
//! One table here is the truth for the UI and the MCP server:
//!
//! - [`MENU`]: the Add menu's groups and the block types in each.
//! - [`face`]: each type's name on the Mixer, its 3–5 **front** controls
//!   (the knobs on the unit; the rest sit behind ⋯) with short labels and
//!   how to show their values ([`Display`]), and its **rack default**
//!   ([`rack_default`]): the unit as the menu adds it.
//!
//! Limits ([`MAX_UNITS`], [`STRIP_BUDGET`], [`SESSION_BUDGET`]) are priced
//! in the bus chain cost units (`chain::bus_cost`, 6.25 ns per frame each).
use crate::chain::{bus_cost, compile_character_value, Builder, CompiledChain};
use crate::compile::cost;
use crate::json::Node;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The saved chain document format.
pub const FORMAT: &str = "note.chain/1";
/// Most units one rack holds.
pub const MAX_UNITS: usize = 8;
/// The most one strip's rack may cost (bus chain units). See
/// `docs/mixer-rack/PROTOCOL.md` for the measured callback cost.
pub const STRIP_BUDGET: u32 = 160;
/// The most every rack together may cost (six strips).
pub const SESSION_BUDGET: u32 = 480;
/// The rate a shipped chain's character expressions are read at.
const SHIPPED_RATE: f64 = 48000.0;
/// Seventies plate's mix as a Plate unit, against the character's reverb's (matched by loudness).
const PLATE_MIX: f64 = 1.0;
/// How far Worn cassette's head bump comes down for the input filter and low cut it no longer has (dB).
const CASSETTE_BUMP_CUT: f64 = 1.5;

/// How a UI shows a parameter's value (no DSP knowledge needed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Display {
    /// Hertz: "0.4 Hz", "120 Hz", "4.5 kHz".
    Hz,
    /// Seconds as seconds: "2.1 s".
    Seconds,
    /// Milliseconds: the value times `scale` (1000 for a value in
    /// seconds, 1 for one already in ms): "20 ms".
    Milliseconds { scale: f64 },
    /// Decibels, signed: "+2.5", "−1.0".
    Db,
    /// A compressor ratio: "3:1".
    Ratio,
    /// 0–100 across `from`..`to` (`to` may be below `from`: the knob turns
    /// the value down), rounded: "65".
    Percent { from: f64, to: f64 },
    /// The number and a word: "12 bits", "3.0 oct".
    Plain { suffix: &'static str },
}
fn trim(v: f64, places: usize) -> String {
    let t = format!("{v:.places$}");
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        t
    }
}
impl Display {
    /// The value as the unit shows it.
    pub fn text(&self, v: f64) -> String {
        match *self {
            Self::Hz => {
                if v >= 1000.0 {
                    format!("{} kHz", trim(v / 1000.0, 1))
                } else if v >= 100.0 {
                    format!("{v:.0} Hz")
                } else {
                    format!("{} Hz", trim(v, 2))
                }
            }
            Self::Seconds => format!("{} s", trim(v, 1)),
            Self::Milliseconds { scale } => {
                let ms = v * scale;
                if ms >= 10.0 {
                    format!("{ms:.0} ms")
                } else {
                    format!("{} ms", trim(ms, 1))
                }
            }
            Self::Db => {
                let r = (v * 10.0).round() / 10.0;
                if r > 0.0 {
                    format!("+{r:.1}")
                } else if r < 0.0 {
                    format!("\u{2212}{:.1}", -r)
                } else {
                    "0.0".to_owned()
                }
            }
            Self::Ratio => format!("{}:1", trim(v, 1)),
            Self::Percent { from, to } => {
                let p = ((v - from) / (to - from) * 100.0).round();
                format!("{}", if p == 0.0 { 0.0 } else { p })
            }
            Self::Plain { suffix } => {
                if suffix.is_empty() {
                    trim(v, 2)
                } else {
                    format!("{} {suffix}", trim(v, 1))
                }
            }
        }
    }
    /// The display as the protocol carries it.
    pub fn json(&self) -> Value {
        match *self {
            Self::Hz => json!({"kind": "hz"}),
            Self::Seconds => json!({"kind": "seconds"}),
            Self::Milliseconds { scale } => json!({"kind": "ms", "scale": scale}),
            Self::Db => json!({"kind": "db"}),
            Self::Ratio => json!({"kind": "ratio"}),
            Self::Percent { from, to } => json!({"kind": "percent", "from": from, "to": to}),
            Self::Plain { suffix } => json!({"kind": "plain", "suffix": suffix}),
        }
    }
}
/// The display a parameter gets from its unit, when its type's face does
/// not name it.
pub fn display_for(unit: &str, min: f64, max: f64) -> Display {
    match unit {
        "Hz" => Display::Hz,
        "s" if max <= 3.0 => Display::Milliseconds { scale: 1000.0 },
        "s" => Display::Seconds,
        "ms" => Display::Milliseconds { scale: 1.0 },
        "dB" | "dBFS" | "dBTP" => Display::Db,
        ":1" => Display::Ratio,
        "" => Display::Percent {
            from: 0.0,
            to: min.abs().max(max.abs()),
        },
        "%" => Display::Plain { suffix: "%" },
        "oct" => Display::Plain { suffix: "oct" },
        "bits" => Display::Plain { suffix: "bits" },
        "/s" => Display::Plain { suffix: "/s" },
        _ => Display::Plain { suffix: "" },
    }
}

/// One front control: a parameter (`name`, or `bands.N.name`), its short
/// label and how its value shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    pub param: &'static str,
    pub label: &'static str,
    pub display: Display,
}
const fn front(param: &'static str, label: &'static str, display: Display) -> Front {
    Front {
        param,
        label,
        display,
    }
}
/// A block type as the Mixer shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// The block type (`chain::CHAIN_TYPES`).
    pub kind: &'static str,
    /// Its name on the unit and in the menu ("Room reverb").
    pub name: &'static str,
    pub fronts: &'static [Front],
}
const PCT: Display = Display::Percent { from: 0.0, to: 1.0 };
const MS: Display = Display::Milliseconds { scale: 1000.0 };
/// The Add menu: its groups, in order, and the block types in each.
pub const MENU: [(&str, &[&str]); 4] = [
    ("Level and tone", &["eq", "compressor", "limiter"]),
    ("Colour", &["saturation", "tape", "amp", "crush"]),
    (
        "Movement",
        &["phaser", "flanger", "chorus", "tremolo", "rotary", "envelope_filter"],
    ),
    ("Space", &["delay", "plate", "spring", "reverb", "width"]),
];
/// Every type a rack unit may be: the menu's, and a few more a saved chain
/// may carry (a character's level trim, ensemble, noise floor ...).
pub const RACK_TYPES: [&str; 24] = [
    "eq",
    "compressor",
    "limiter",
    "saturation",
    "tape",
    "amp",
    "crush",
    "phaser",
    "flanger",
    "chorus",
    "tremolo",
    "rotary",
    "envelope_filter",
    "delay",
    "plate",
    "spring",
    "reverb",
    "width",
    "gain",
    "ensemble",
    "noise_floor",
    "transient",
    "motion",
    "dynamic_eq",
];
/// The faces: each type's name and front controls.
pub const FACES: [Face; 24] = [
    Face {
        kind: "eq",
        name: "EQ",
        fronts: &[
            front("bands.0.gain_db", "Low", Display::Db),
            front("bands.1.gain_db", "Mid", Display::Db),
            front("bands.2.gain_db", "High", Display::Db),
        ],
    },
    Face {
        kind: "compressor",
        name: "Compressor",
        fronts: &[
            front("threshold_db", "Threshold", Display::Db),
            front("ratio", "Ratio", Display::Ratio),
            front("attack", "Attack", MS),
            front("release", "Release", MS),
        ],
    },
    Face {
        kind: "limiter",
        name: "Limiter",
        fronts: &[
            front("ceiling_db", "Ceiling", Display::Db),
            front("push_db", "Push", Display::Db),
            front("release", "Release", MS),
        ],
    },
    Face {
        kind: "saturation",
        name: "Saturation",
        fronts: &[
            front("drive_db", "Drive", Display::Db),
            front("tone", "Tone", Display::Hz),
            front("output_db", "Output", Display::Db),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "tape",
        name: "Tape",
        fronts: &[
            front(
                "saturation_db",
                "Drive",
                Display::Percent {
                    from: 30.0,
                    to: -30.0,
                },
            ),
            front("wow", "Wow", Display::Percent { from: 0.0, to: 1.0 }),
            front("flutter", "Flutter", Display::Percent { from: 0.0, to: 0.25 }),
            front("hf_loss", "Tone", Display::Hz),
        ],
    },
    Face {
        kind: "amp",
        name: "Amp",
        fronts: &[
            front("drive_db", "Drive", Display::Db),
            front("bass", "Bass", PCT),
            front("mid", "Middle", PCT),
            front("treble", "Treble", PCT),
        ],
    },
    Face {
        kind: "crush",
        name: "Crush",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("bits", "Bits", Display::Plain { suffix: "bits" }),
            front("jitter", "Jitter", PCT),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "phaser",
        name: "Phaser",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", Display::Percent { from: 0.0, to: 6.0 }),
            front("feedback", "Feedback", Display::Percent { from: 0.0, to: 0.9 }),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "flanger",
        name: "Flanger",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", PCT),
            front("feedback", "Feedback", Display::Percent { from: 0.0, to: 0.95 }),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "chorus",
        name: "Chorus",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", Display::Milliseconds { scale: 1.0 }),
            front("spread", "Spread", PCT),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "tremolo",
        name: "Tremolo",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", PCT),
            front("shape", "Shape", PCT),
            front("spread", "Spread", PCT),
        ],
    },
    Face {
        kind: "rotary",
        name: "Rotary",
        fronts: &[
            front("speed", "Speed", PCT),
            front("doppler", "Doppler", Display::Percent { from: 0.0, to: 2.0 }),
            front("width", "Width", PCT),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "envelope_filter",
        name: "Envelope filter",
        fronts: &[
            front("sensitivity_db", "Sense", Display::Db),
            front("range", "Range", Display::Plain { suffix: "oct" }),
            front("q", "Peak", Display::Plain { suffix: "" }),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "delay",
        name: "Delay",
        fronts: &[
            front("time", "Time", MS),
            front("feedback", "Feedback", Display::Percent { from: 0.0, to: 0.95 }),
            front("tone", "Tone", Display::Hz),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "plate",
        name: "Plate",
        fronts: &[
            front("decay", "Decay", Display::Seconds),
            front("predelay", "Pre-delay", MS),
            front("damping_hz", "Tone", Display::Hz),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "spring",
        name: "Spring",
        fronts: &[
            front("decay", "Decay", Display::Seconds),
            front("tone", "Tone", Display::Hz),
            front("drive_db", "Drive", Display::Db),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "reverb",
        name: "Room reverb",
        fronts: &[
            front("size", "Size", PCT),
            front("decay", "Decay", Display::Seconds),
            front("predelay", "Pre-delay", MS),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "width",
        name: "Width",
        fronts: &[
            front("width", "Width", Display::Percent { from: 0.0, to: 1.0 }),
            front("bass_mono", "Mono bass", Display::Hz),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "gain",
        name: "Level",
        fronts: &[
            front("gain_db", "Level", Display::Db),
            front("pan", "Pan", PCT),
        ],
    },
    Face {
        kind: "ensemble",
        name: "Ensemble",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", Display::Milliseconds { scale: 1.0 }),
            front("spread", "Spread", PCT),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "noise_floor",
        name: "Noise floor",
        fronts: &[
            front("hiss_db", "Hiss", Display::Db),
            front("hum_db", "Hum", Display::Db),
            front("crackle", "Crackle", Display::Plain { suffix: "/s" }),
        ],
    },
    Face {
        kind: "transient",
        name: "Transient",
        fronts: &[
            front("attack_db", "Attack", Display::Db),
            front("sustain_db", "Sustain", Display::Db),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "motion",
        name: "Motion",
        fronts: &[
            front("rate", "Rate", Display::Hz),
            front("depth", "Depth", PCT),
            front("mix", "Mix", PCT),
        ],
    },
    Face {
        kind: "dynamic_eq",
        name: "Dynamic EQ",
        fronts: &[
            front("bands.0.threshold_db", "Threshold", Display::Db),
            front("bands.0.range_db", "Range", Display::Db),
            front("mix", "Mix", PCT),
        ],
    },
];
/// A block type's face.
pub fn face(kind: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.kind == kind)
}
/// Whether the menu offers `kind`.
pub fn in_menu(kind: &str) -> bool {
    MENU.iter().any(|(_, types)| types.contains(&kind))
}
/// The unit the menu adds for `kind` (a block as the format writes it,
/// without its id; `None` for a type the menu does not offer). Every
/// value is written out; tape hiss and every noise are off.
pub fn rack_default(kind: &str) -> Option<Value> {
    Some(match kind {
        "eq" => json!({"type": "eq", "bands": [
            {"shape": "low_shelf", "frequency": 100, "q": 0.7, "gain_db": 0},
            {"shape": "peak", "frequency": 1000, "q": 0.8, "gain_db": 0},
            {"shape": "high_shelf", "frequency": 5000, "q": 0.7, "gain_db": 0},
            {"shape": "high_shelf", "frequency": 12000, "q": 0.7, "gain_db": 0}]}),
        "compressor" => json!({"type": "compressor", "detector": "rms", "threshold_db": -18,
            "ratio": 3, "knee_db": 6, "attack": 0.01, "release": 0.12, "makeup_db": 0}),
        // Transparent: nothing above the ceiling, no push.
        "limiter" => json!({"type": "limiter", "ceiling_db": -1, "release": 0.06, "push_db": 0}),
        "saturation" => json!({"type": "saturation", "curve": "tube", "oversampling": 2,
            "drive_db": 6, "bias": 0, "tone": 18000, "output_db": -2}),
        "tape" => json!({"type": "tape", "wow": 0.12, "wow_rate": 0.55, "flutter": 0.04,
            "flutter_rate": 7, "drift": 0.3, "bump_db": 1.5, "bump_hz": 80, "hf_loss": 15000,
            "hiss_db": -120, "age": 0, "saturation_db": 12}),
        "amp" => json!({"type": "amp", "cabinet": "combo", "drive_db": 12, "bass": 0.5,
            "mid": 0.5, "treble": 0.5, "sag": 0.3, "output_db": -6}),
        "crush" => json!({"type": "crush", "filter": "sampler", "rate": 26040, "bits": 12,
            "jitter": 0}),
        // Audible and slow.
        "phaser" => json!({"type": "phaser", "stages": 4, "rate": 0.4, "depth": 3.6,
            "centre": 650, "feedback": 0.36, "spread": 0.3, "mix": 0.5}),
        "flanger" => json!({"type": "flanger", "delay": 2, "depth": 0.7, "rate": 0.2,
            "feedback": 0.3, "spread": 0.3, "tone": 16000, "mix": 0.5}),
        "chorus" => json!({"type": "chorus", "rate": 0.6, "depth": 2.5, "delay": 8,
            "spread": 1, "feedback": 0, "mix": 0.5}),
        "tremolo" => json!({"type": "tremolo", "rate": 4.5, "depth": 0.5, "spread": 0,
            "shape": 0}),
        "rotary" => json!({"type": "rotary", "speed": 0, "mix": 1}),
        "envelope_filter" => json!({"type": "envelope_filter", "shape": "lowpass",
            "frequency": 320, "range": 3, "sensitivity_db": 12, "attack": 0.004,
            "release": 0.15, "q": 3}),
        "delay" => json!({"type": "delay", "time": 0.375, "feedback": 0.35, "tone": 4500,
            "low_cut": 120, "wobble": 0.2, "spread": 0.2, "drive": 0.1, "mix": 0.2}),
        // A modest mix.
        "plate" => json!({"type": "plate", "decay": 2.1, "predelay": 0.02, "damping": 0.5,
            "damping_hz": 5000, "low_cut": 150, "width": 1, "mix": 0.22}),
        "spring" => json!({"type": "spring", "springs": 2, "decay": 2, "tone": 4000,
            "drive_db": 6, "width": 1, "mix": 0.2}),
        "reverb" => json!({"type": "reverb", "algorithm": "fdn", "size": 0.3, "decay": 0.9,
            "predelay": 0.012, "damping": 0.5, "damping_hz": 5000, "diffusion": 0.7,
            "modulation": 0.15, "width": 0.9, "early": 0.4, "low_cut": 120, "high_cut": 11000,
            "mix": 0.2}),
        "width" => json!({"type": "width", "width": 1.3, "bass_mono": 120}),
        _ => return None,
    })
}

/// One unit of a rack.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// Its block type.
    pub kind: String,
    /// Unique in its rack (its type, numbered from the second:
    /// `phaser`, `phaser_2`); its parameter ids are `rack.<id>.<name>`.
    pub id: String,
    pub on: bool,
    /// What is not a parameter (`stages`, `cabinet`, an EQ's band shapes
    /// as `bands: [{shape, slope?}]` ...).
    pub options: Map<String, Value>,
    /// Every parameter: `name`, or `bands.N.name` for a band's.
    pub values: BTreeMap<String, f64>,
}
impl Unit {
    /// The unit as a block (plain numbers; without `on`).
    pub fn block(&self) -> Value {
        let mut map = Map::new();
        map.insert("type".into(), Value::from(self.kind.clone()));
        map.insert("id".into(), Value::from(self.id.clone()));
        for (k, v) in &self.options {
            map.insert(k.clone(), v.clone());
        }
        for (key, value) in &self.values {
            let number = serde_json::Number::from_f64(*value)
                .map(Value::Number)
                .unwrap_or(Value::Null);
            match key.strip_prefix("bands.") {
                Some(rest) => {
                    let (band, name) = rest.split_once('.').unwrap_or((rest, ""));
                    let band: usize = band.parse().unwrap_or(usize::MAX);
                    if let Some(Value::Array(bands)) = map.get_mut("bands") {
                        if let Some(Value::Object(b)) = bands.get_mut(band) {
                            b.insert(name.into(), number);
                        }
                    }
                }
                None => {
                    map.insert(key.clone(), number);
                }
            }
        }
        Value::Object(map)
    }
    /// The unit as a saved chain writes it (its block, `"on": false` when
    /// off).
    pub fn document(&self) -> Value {
        let mut v = self.block();
        if !self.on {
            v["on"] = Value::Bool(false);
        }
        v
    }
    /// A unit from a block (a saved chain's, a character's at plain
    /// numbers, the menu's default). `id` fills in a missing one; `on`
    /// reads `"on"` (absent: on). Every parameter comes out written.
    pub fn from_block(block: &Value, id: Option<&str>) -> Result<Unit, String> {
        let mut block = block
            .as_object()
            .cloned()
            .ok_or("a unit is an object")?;
        let on = match block.remove("on") {
            None => true,
            Some(Value::Bool(b)) => b,
            Some(_) => return Err("a unit's \"on\" is true or false".into()),
        };
        let kind = block
            .get("type")
            .and_then(Value::as_str)
            .ok_or("a unit needs a type")?
            .to_owned();
        if !RACK_TYPES.contains(&kind.as_str()) {
            return Err(format!(
                "{kind} is not an effect a strip takes (it takes: {})",
                RACK_TYPES.join(", ")
            ));
        }
        if !block.contains_key("id") {
            block.insert("id".into(), Value::from(id.unwrap_or(&kind)));
        }
        if kind == "eq" {
            eq_with_fronts(&mut block);
        }
        let unit_id = block["id"].as_str().unwrap_or(&kind).to_owned();
        let compiled = compile_blocks(&[Value::Object(block.clone())])?
            .ok_or("an empty unit")?;
        let mut values = BTreeMap::new();
        let mut params: Vec<(&str, Option<usize>)> = Vec::new();
        let defaults = compiled.values(SHIPPED_RATE, &compiled.default_inputs());
        for p in compiled.parameters() {
            let key = match p.band {
                Some(b) => format!("bands.{b}.{}", p.name),
                None => p.name.to_owned(),
            };
            values.insert(key, defaults[p.index]);
            params.push((p.name, p.band));
        }
        // Options: everything that is not the type, id or a parameter.
        let mut options = Map::new();
        for (k, v) in block {
            if k == "type" || k == "id" || params.iter().any(|(n, b)| b.is_none() && *n == k) {
                continue;
            }
            if k == "bands" {
                let bands = v.as_array().cloned().unwrap_or_default();
                let shapes: Vec<Value> = bands
                    .into_iter()
                    .map(|b| {
                        let mut o = b.as_object().cloned().unwrap_or_default();
                        o.retain(|name, _| !params.iter().any(|(n, band)| band.is_some() && n == name));
                        Value::Object(o)
                    })
                    .collect();
                options.insert(k, Value::Array(shapes));
                continue;
            }
            options.insert(k, v);
        }
        Ok(Unit {
            kind,
            id: unit_id,
            on,
            options,
            values,
        })
    }
}
/// An EQ unit's front controls are always Low, Mid and High: the gains of its first low shelf, first peak and
/// first high shelf (`EQ_FRONTS`). An EQ without one of them (a character's input high-pass, a chain written
/// elsewhere) gets it at 0 dB after its own bands (100 Hz, 1 kHz, 5 kHz): it sounds the same and its face is whole.
const EQ_FRONTS: [(&str, f64, f64); 3] = [("low_shelf", 100.0, 0.7), ("peak", 1000.0, 0.8), ("high_shelf", 5000.0, 0.7)];
fn eq_with_fronts(block: &mut Map<String, Value>) {
    let mut bands = block.get("bands").and_then(Value::as_array).cloned().unwrap_or_default();
    for (shape, frequency, q) in EQ_FRONTS {
        if !bands.iter().any(|b| b["shape"] == shape) {
            bands.push(json!({"shape": shape, "frequency": frequency, "q": q, "gain_db": 0.0}));
        }
    }
    block.insert("bands".into(), Value::Array(bands));
}
/// The band an EQ unit's front control `which` (0 Low, 1 Mid, 2 High) turns.
fn eq_front_band(unit: &Unit, which: usize) -> Option<usize> {
    let shape = EQ_FRONTS.get(which)?.0;
    unit.options.get("bands")?.as_array()?.iter().position(|b| b["shape"] == shape)
}
/// A fresh unit id for `kind` among `taken`.
pub fn fresh_id<'a>(kind: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let mut id = kind.to_owned();
    let mut n = 2;
    while taken.clone().any(|t| t == id) {
        id = format!("{kind}_{n}");
        n += 1;
    }
    id
}
/// The unit the menu adds for `kind`, with an id not in `taken`.
pub fn new_unit<'a>(
    kind: &str,
    taken: impl Iterator<Item = &'a str> + Clone,
) -> Result<Unit, String> {
    let block = rack_default(kind).ok_or_else(|| format!("The Add menu has no {kind}."))?;
    Unit::from_block(&block, Some(&fresh_id(kind, taken)))
}

fn compile_blocks(blocks: &[Value]) -> Result<Option<CompiledChain>, String> {
    let list = Value::Array(blocks.to_vec());
    let mut builder = Builder::new(&[], &[]);
    builder
        .rack_units(Node::root(&list))
        .map_err(|e| e.to_string())?;
    builder
        .finish("rack", u32::MAX, "$")
        .map_err(|e| e.to_string())
}

/// One parameter of a compiled rack.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamInfo {
    /// `name` or `bands.N.name` (the unit's [`Unit::values`] key).
    pub key: String,
    /// `rack.<unit>.<key>`.
    pub id: String,
    /// The flat index the running chain addresses.
    pub index: usize,
    pub name: &'static str,
    pub label: String,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    /// Its rack default (the menu's), else the block's.
    pub default: f64,
    pub value: f64,
    /// Glide time constant, seconds.
    pub smoothing: f64,
    pub display: Display,
    /// Shown on the unit (else behind ⋯), and where among the fronts.
    pub front: Option<usize>,
}
/// One compiled unit.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitInfo {
    pub id: String,
    pub kind: String,
    pub name: &'static str,
    /// The chain block it is.
    pub block: usize,
    pub cost: u32,
    pub params: Vec<ParamInfo>,
}
/// A rack compiled onto a chain.
#[derive(Clone, Debug)]
pub struct CompiledRack {
    /// `None`: an empty rack (the strip plays as it always has).
    pub chain: Option<CompiledChain>,
    pub units: Vec<UnitInfo>,
    /// Its whole cost (bus chain units).
    pub cost: u32,
}
impl CompiledRack {
    /// Every parameter's value in flat order (what a chain is prepared at).
    pub fn values(&self) -> Vec<f64> {
        let mut out: Vec<(usize, f64)> = self
            .units
            .iter()
            .flat_map(|u| u.params.iter().map(|p| (p.index, p.value)))
            .collect();
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().map(|(_, v)| v).collect()
    }
}
/// A parameter's label behind ⋯: its name in words ("wow_rate" "Wow
/// rate", "bands.1.gain_db" "Band 2 gain").
fn words(key: &str) -> String {
    let (band, name) = match key.strip_prefix("bands.") {
        Some(rest) => {
            let (b, n) = rest.split_once('.').unwrap_or((rest, ""));
            (b.parse::<usize>().ok(), n)
        }
        None => (None, key),
    };
    let name = name
        .trim_end_matches("_db")
        .trim_end_matches("_hz")
        .replace('_', " ");
    let mut text = match band {
        Some(b) => format!("band {} {name}", b + 1),
        None => name,
    };
    if let Some(first) = text.get(..1) {
        text = first.to_uppercase() + &text[1..];
    }
    text
}
/// Compile `units` into a rack, checking the strip's limits: at most
/// [`MAX_UNITS`] units and a cost within [`STRIP_BUDGET`] (an off unit
/// counts: it may be switched back on). Errors are plain sentences a UI
/// can show.
pub fn compile_rack(units: &[Unit]) -> Result<CompiledRack, String> {
    if units.len() > MAX_UNITS {
        return Err(format!(
            "A strip holds {MAX_UNITS} effects. Remove one to add another."
        ));
    }
    for (i, u) in units.iter().enumerate() {
        if units[..i].iter().any(|o| o.id == u.id) {
            return Err(format!("Two effects are called {}.", u.id));
        }
    }
    let blocks: Vec<Value> = units.iter().map(Unit::block).collect();
    let mut chain = compile_blocks(&blocks)?;
    if let Some(c) = &mut chain {
        c.rack = true;
    }
    let mut infos = Vec::new();
    let mut hundredths_check = 0u32;
    if let Some(chain) = &chain {
        for (b, (unit, block)) in units.iter().zip(chain.blocks()).enumerate() {
            let alone = compile_blocks(std::slice::from_ref(&blocks[b]))?
                .map_or(0, |c| c.cost());
            hundredths_check += alone;
            let face = face(&unit.kind);
            let menu = rack_default(&unit.kind)
                .and_then(|d| Unit::from_block(&d, Some(&unit.id)).ok());
            let params = chain
                .parameters()
                .iter()
                .filter(|p| p.block == b)
                .map(|p| {
                    let key = match p.band {
                        Some(n) => format!("bands.{n}.{}", p.name),
                        None => p.name.to_owned(),
                    };
                    let fronts = face.map_or(&[][..], |f| f.fronts);
                    let front = if unit.kind == "eq" {
                        (0..fronts.len()).find(|&i| eq_front_band(unit, i).is_some_and(|b| key == format!("bands.{b}.gain_db")))
                    } else {
                        fronts.iter().position(|f| f.param == key)
                    };
                    let display = front
                        .map(|i| fronts[i].display)
                        .unwrap_or_else(|| display_for(p.unit, p.min, p.max));
                    let label = front
                        .map(|i| fronts[i].label.to_owned())
                        .unwrap_or_else(|| words(&key));
                    let value = unit.values.get(&key).copied().unwrap_or_else(|| {
                        p.evaluate(SHIPPED_RATE, &chain.default_inputs())
                    });
                    ParamInfo {
                        id: p.id.clone(),
                        index: p.index,
                        name: p.name,
                        label,
                        unit: p.unit,
                        min: p.min,
                        max: p.max,
                        default: menu
                            .as_ref()
                            .and_then(|m| m.values.get(&key).copied())
                            .unwrap_or(value),
                        value,
                        smoothing: p.smoothing,
                        display,
                        front,
                        key,
                    }
                })
                .collect();
            infos.push(UnitInfo {
                id: unit.id.clone(),
                kind: unit.kind.clone(),
                name: face.map_or(block.kind_name, |f| f.name),
                block: b,
                cost: alone,
                params,
            });
        }
    }
    let _ = hundredths_check;
    let total = chain.as_ref().map_or(0, |c| c.cost());
    if total > STRIP_BUDGET {
        return Err("That is more than one strip can run. Remove one, or use a lighter one.".into());
    }
    Ok(CompiledRack {
        chain,
        units: infos,
        cost: total,
    })
}
/// What `kind`'s menu unit costs (bus chain units).
pub fn unit_cost(kind: &str) -> Option<u32> {
    let unit = new_unit(kind, std::iter::empty()).ok()?;
    compile_rack(std::slice::from_ref(&unit)).ok().map(|r| r.cost)
}

/// A saved chain: a rack by name.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainDocument {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Shipped with NOTE (else the player's own, in the library folder).
    pub builtin: bool,
    pub units: Vec<Unit>,
}
impl ChainDocument {
    /// The `note.chain/1` document.
    pub fn json(&self) -> Value {
        let mut v = json!({
            "format": FORMAT,
            "id": self.id,
            "name": self.name,
            "units": self.units.iter().map(Unit::document).collect::<Vec<_>>(),
        });
        if !self.description.is_empty() {
            v["description"] = Value::from(self.description.clone());
        }
        v
    }
}
/// A chain id: 1–64 of a-z, 0-9, `-` and `_`, starting with a letter.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
/// A chain id from a name ("Late night: wet" `late-night-wet`).
pub fn id_from_name(name: &str) -> String {
    let mut id = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let mut id = id.trim_end_matches('-').to_owned();
    if !id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id = format!("chain-{id}");
    }
    id.truncate(64);
    id.trim_end_matches('-').to_owned()
}
/// Read and check a `note.chain/1` document (its units compile within one
/// strip's limits).
pub fn compile_chain_document(value: &Value) -> Result<ChainDocument, String> {
    let obj = value.as_object().ok_or("A saved chain is a JSON object.")?;
    if obj.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(format!("A saved chain's format is \"{FORMAT}\"."));
    }
    for key in obj.keys() {
        if !["format", "id", "name", "description", "units", "author", "license"]
            .contains(&key.as_str())
        {
            return Err(format!("A saved chain has no field \"{key}\"."));
        }
    }
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or("A saved chain's id is 1–64 of a-z, 0-9, - and _, starting with a letter.")?
        .to_owned();
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 48)
        .ok_or("A saved chain needs a name of at most 48 characters.")?
        .to_owned();
    let description = match obj.get("description") {
        None => String::new(),
        Some(Value::String(d)) if d.chars().count() <= 280 => d.clone(),
        Some(_) => return Err("A saved chain's description is at most 280 characters.".into()),
    };
    let list = obj
        .get("units")
        .and_then(Value::as_array)
        .ok_or("A saved chain needs its units.")?;
    let mut units: Vec<Unit> = Vec::new();
    for (i, block) in list.iter().enumerate() {
        let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
        let fresh = fresh_id(kind, units.iter().map(|u| u.id.as_str()));
        let unit = Unit::from_block(block, Some(&fresh))
            .map_err(|e| format!("Unit {}: {e}", i + 1))?;
        units.push(unit);
    }
    compile_rack(&units)?;
    Ok(ChainDocument {
        id,
        name,
        description,
        builtin: false,
        units,
    })
}

/// A character's chain at its own axes as plain-number units (its
/// expressions read at 48 kHz). Blocks a strip does not take are left
/// out; a keyed compressor listens to its own input; every noise is off.
pub fn units_from_character(character: &str) -> Result<Vec<Unit>, String> {
    let text = crate::chain::character(character)
        .ok_or_else(|| format!("There is no character called {character}."))?;
    let doc: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let compiled = compile_character_value(&doc).map_err(|e| e.to_string())?;
    let chain = compiled.chain();
    let values = chain.values(SHIPPED_RATE, &chain.default_inputs());
    let items = doc["chain"].as_array().cloned().unwrap_or_default();
    let mut units: Vec<Unit> = Vec::new();
    for (b, item) in items.into_iter().enumerate() {
        let mut item = item;
        for p in chain.parameters().iter().filter(|p| p.block == b) {
            let v = Value::from((values[p.index] * 1e6).round() / 1e6);
            match p.band {
                None => item[p.name] = v,
                Some(n) => item["bands"][n][p.name] = v,
            }
        }
        let kind = item["type"].as_str().unwrap_or("").to_owned();
        if !RACK_TYPES.contains(&kind.as_str()) {
            continue;
        }
        if let Some(o) = item.as_object_mut() {
            o.remove("key");
            if kind == "tape" {
                o.insert("hiss_db".into(), Value::from(-120.0));
            }
            if kind == "noise_floor" {
                for k in ["hiss_db", "hum_db", "rumble_db"] {
                    o.insert(k.into(), Value::from(-120.0));
                }
                o.insert("crackle".into(), Value::from(0.0));
            }
        }
        let fresh = fresh_id(&kind, units.iter().map(|u| u.id.as_str()));
        let mut unit = Unit::from_block(&item, Some(&fresh))?;
        if units.iter().any(|u| u.id == unit.id) {
            unit.id = fresh;
        }
        units.push(unit);
    }
    Ok(units)
}

/// The chains NOTE ships, in the list's order: six from the characters
/// (at their own axes, as plain numbers) and three for the master.
pub fn shipped_chains() -> &'static [ChainDocument] {
    static CHAINS: std::sync::OnceLock<Vec<ChainDocument>> = std::sync::OnceLock::new();
    CHAINS.get_or_init(|| {
        let from = |id: &str, character: &str, name: &str, description: &str| ChainDocument {
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            builtin: true,
            units: units_from_character(character).expect("a shipped character converts"),
        };
        let units = |blocks: Vec<Value>| -> Vec<Unit> {
            let mut out: Vec<Unit> = Vec::new();
            for b in blocks {
                let kind = b["type"].as_str().unwrap().to_owned();
                let fresh = fresh_id(&kind, out.iter().map(|u| u.id.as_str()));
                out.push(Unit::from_block(&b, Some(&fresh)).expect("a shipped unit"));
            }
            out
        };
        // A character's units at its axes, by id (the first rack shipped them all, input filters and level
        // trims too: a literal dump of the character). A shipped chain reads as a few pieces of gear instead:
        // at most four units a musician would name, no trailing level trim (its gain folded into the unit
        // before it), no near-neutral EQ; each within 1 dB of the character's loudness and close to its band
        // shape (rust/instrument-lab/examples/rack_chains.rs measures both).
        let parts = |character: &str| -> Vec<Unit> { units_from_character(character).expect("a shipped character converts") };
        let take = |units: &[Unit], id: &str| -> Unit { units.iter().find(|u| u.id == id).cloned().unwrap_or_else(|| panic!("{id}")) };
        let value = |unit: &Unit, key: &str| -> f64 { unit.values.get(key).copied().unwrap_or(0.0) };
        // A three-band EQ (low shelf, peak, high shelf: its front Low, Mid, High).
        let eq3 = |id: &str, low: (f64, f64), mid: (f64, f64, f64), high: (f64, f64)| -> Unit {
            Unit::from_block(&json!({"type": "eq", "id": id, "bands": [
                {"shape": "low_shelf", "frequency": low.0, "q": 0.7, "gain_db": low.1},
                {"shape": "peak", "frequency": mid.0, "q": mid.1, "gain_db": mid.2},
                {"shape": "high_shelf", "frequency": high.0, "q": 0.7, "gain_db": high.1}]}), None).expect("a shipped EQ")
        };
        let chain = |id: &str, name: &str, description: &str, units: Vec<Unit>| ChainDocument {
            id: id.to_owned(), name: name.to_owned(), description: description.to_owned(), builtin: true, units };
        // Phased seventies: tube drive (the level trim folded into its output), the phaser, the tone EQ (a
        // little low lift, the top rolled back).
        let phased = {
            let c = parts("phased-seventies");
            let mut preamp = take(&c, "preamp");
            let lift = value(&take(&c, "loudness"), "gain_db");
            preamp.values.insert("output_db".into(), value(&preamp, "output_db") + lift);
            let tone = take(&c, "tone");
            vec![preamp, take(&c, "phaser"), eq3("tone", (value(&tone, "bands.0.frequency"), value(&tone, "bands.0.gain_db")),
                (1000.0, 0.8, 0.0), (value(&tone, "bands.1.frequency"), value(&tone, "bands.1.gain_db")))]
        };
        // Worn cassette: the record drive, the deck (no hiss), the glue (the level trim folded into its make-up),
        // the narrowed image. The playback EQ's +1 dB presence is left out.
        let cassette = {
            let c = parts("worn-cassette");
            let mut glue = take(&c, "glue");
            let lift = value(&take(&c, "loudness"), "gain_db");
            glue.values.insert("makeup_db".into(), value(&glue, "makeup_db") + lift);
            // The input filter and the playback EQ's low cut leave with them: the deck's head bump comes down by
            // as much (CASSETTE_BUMP_CUT), so the lows stay where they were.
            let mut deck = take(&c, "deck");
            deck.values.insert("bump_db".into(), (value(&deck, "bump_db") - CASSETTE_BUMP_CUT).max(0.0));
            vec![take(&c, "record"), deck, glue, take(&c, "image")]
        };
        // Warm tube studio: the tube preamp, the opto (the level trim folded in), the console's transformer, the
        // tone EQ.
        let tube = {
            let c = parts("warm-tube-studio");
            let mut opto = take(&c, "opto");
            let lift = value(&take(&c, "loudness"), "gain_db");
            opto.values.insert("makeup_db".into(), value(&opto, "makeup_db") + lift);
            let tone = take(&c, "tone");
            vec![take(&c, "preamp"), opto, take(&c, "console"), eq3("tone", (value(&tone, "bands.0.frequency"), value(&tone, "bands.0.gain_db")),
                (value(&tone, "bands.1.frequency"), value(&tone, "bands.1.q"), value(&tone, "bands.1.gain_db")),
                (value(&tone, "bands.2.frequency"), value(&tone, "bands.2.gain_db")))]
        };
        // Seventies plate: the character's dense, bright reverb as the Plate unit it is named for.
        let plate = {
            let c = parts("seventies-plate");
            let r = take(&c, "plate");
            vec![Unit::from_block(&json!({"type": "plate", "id": "plate", "decay": value(&r, "decay"), "predelay": value(&r, "predelay"),
                "damping": value(&r, "damping"), "damping_hz": value(&r, "damping_hz"), "low_cut": value(&r, "low_cut"),
                "width": value(&r, "width"), "mix": value(&r, "mix") * PLATE_MIX}), None).expect("a shipped plate")]
        };
        vec![
            chain("phased-seventies", "Phased seventies",
                "A slow four-stage phaser after a little tube drive, the top rolled back.", phased),
            chain("worn-cassette", "Worn cassette",
                "A cassette deck: tape drive, wow and flutter, the top worn off, a gentle glue. No hiss.", cassette),
            chain("warm-tube-studio", "Warm tube studio",
                "A tube preamp, an opto leveller and a console's transformer: warm and held together.", tube),
            chain("seventies-plate", "Seventies plate", "A bright, dense plate with a short pre-delay.", plate),
            from("spring-tank", "spring-tank", "Spring tank",
                "A three-spring tank: the drip and splash of an amp's reverb."),
            from("small-wood-room", "small-wood-room", "Small wood room",
                "A small, warm room close around the sound."),
            // A light touch for a finished mix. The detector rolls off low bass,
            // the first transient passes, and the final output stage still catches peaks.
            ChainDocument {
                id: "master-gentle".into(),
                name: "Master: gentle".into(),
                description: "Tames louder passages by up to 2 dB. Keeps the attack and adds no volume.".into(),
                builtin: true,
                units: units(vec![
                    json!({"type": "compressor", "detector": "rms", "threshold_db": -20,
                        "ratio": 1.5, "knee_db": 8, "attack": 0.035, "release": 0.2,
                        "key_highpass": 75, "range_db": 2, "makeup_db": 0}),
                ]),
            },
            ChainDocument {
                id: "master-tape-glue".into(),
                name: "Master: tape glue".into(),
                description: "For the master: a gentle bus compressor into tape, a transparent limiter last.".into(),
                builtin: true,
                units: units(vec![
                    json!({"type": "compressor", "detector": "rms", "threshold_db": -16, "ratio": 2,
                        "knee_db": 9, "attack": 0.03, "release": 0.25, "makeup_db": 1}),
                    json!({"type": "tape", "wow": 0.04, "wow_rate": 0.5, "flutter": 0.015,
                        "flutter_rate": 7, "drift": 0.2, "bump_db": 1, "bump_hz": 70, "hf_loss": 17000,
                        "hiss_db": -120, "age": 0, "saturation_db": 9}),
                    json!({"type": "limiter", "ceiling_db": -1, "release": 0.06, "push_db": 1}),
                ]),
            },
            ChainDocument {
                id: "master-clean-and-loud".into(),
                name: "Master: clean and loud".into(),
                description: "For the master: a slow gentle compressor and a limiter pushed for level.".into(),
                builtin: true,
                units: units(vec![
                    json!({"type": "compressor", "detector": "rms", "threshold_db": -14, "ratio": 1.8,
                        "knee_db": 10, "attack": 0.03, "release": 0.3, "makeup_db": 0.5}),
                    json!({"type": "limiter", "ceiling_db": -1, "release": 0.08, "push_db": 3}),
                ]),
            },
        ]
    })
}
/// The options a unit of `kind` offers and their choices (what is not a
/// parameter and may be changed on the unit: a phaser's stages, an amp's
/// cabinet ...). An EQ's band shapes are fixed by its rack default.
pub fn option_choices(kind: &str) -> Vec<(&'static str, Vec<Value>)> {
    match kind {
        "phaser" => vec![("stages", vec![json!(4), json!(6), json!(8)])],
        "amp" => vec![("cabinet", vec![json!("combo"), json!("suitcase"), json!("bass"), json!("none")])],
        "spring" => vec![("springs", vec![json!(2), json!(3)])],
        "flanger" => vec![("through_zero", vec![json!(false), json!(true)])],
        "envelope_filter" => vec![("shape", vec![json!("lowpass"), json!("bandpass")])],
        "crush" => vec![("filter", vec![json!("none"), json!("sampler")])],
        "saturation" => vec![
            ("curve", vec![json!("tape"), json!("tube"), json!("transformer")]),
            ("oversampling", vec![json!(1), json!(2), json!(4)]),
        ],
        "compressor" => vec![("detector", vec![json!("peak"), json!("rms")])],
        _ => Vec::new(),
    }
}
/// The menu, faces and limits as one JSON value (the protocol's and the
/// MCP server's `list_blocks`).
pub fn catalog() -> Value {
    let groups: Vec<Value> = MENU
        .iter()
        .map(|(name, types)| {
            json!({"name": name, "units": types.iter().map(|t| {
                let f = face(t).unwrap();
                json!({"type": t, "name": f.name, "cost": unit_cost(t)})
            }).collect::<Vec<_>>()})
        })
        .collect();
    let faces: Vec<Value> = FACES
        .iter()
        .map(|f| {
            json!({"type": f.kind, "name": f.name, "menu": in_menu(f.kind),
                "fronts": f.fronts.iter().map(|x| json!({"param": x.param, "label": x.label,
                    "display": x.display.json()})).collect::<Vec<_>>()})
        })
        .collect();
    json!({
        "groups": groups,
        "faces": faces,
        "maxUnits": MAX_UNITS,
        "stripBudget": STRIP_BUDGET,
        "sessionBudget": SESSION_BUDGET,
        "nsPerUnit": cost::NS_PER_UNIT,
        "busBudget": bus_cost::MAX_BUS,
    })
}

/// A unit as the page's state shows it (`note_core::rack::RackUnitView`'s
/// shape), for the fake desktop host (`tests/fixtures/rack-catalog.json`).
pub fn unit_view_json(unit: &Unit) -> Value {
    let rack = compile_rack(std::slice::from_ref(unit)).expect("a unit that compiles");
    let info = &rack.units[0];
    let mut params: Vec<&ParamInfo> = info.params.iter().collect();
    params.sort_by_key(|p| p.front.unwrap_or(usize::MAX));
    json!({
        "id": unit.id, "type": unit.kind, "name": info.name, "on": unit.on, "cost": info.cost,
        "options": option_choices(&unit.kind).into_iter().map(|(name, choices)| json!({
            "name": name, "value": unit.options.get(name).cloned().unwrap_or(Value::Null), "choices": choices,
        })).collect::<Vec<_>>(),
        "params": params.iter().map(|p| {
            let value = unit.values.get(&p.key).copied().unwrap_or(p.value);
            let display = match p.display {
                Display::Milliseconds { scale } => json!({"kind": "ms", "scale": scale}),
                d => d.json(),
            };
            json!({"key": p.key, "id": p.id, "label": p.label, "unit": p.unit, "min": p.min, "max": p.max,
                "default": p.default, "value": value, "text": p.display.text(value), "display": display,
                "front": p.front, "glide": p.smoothing})
        }).collect::<Vec<_>>(),
    })
}
/// What the fake desktop host needs to answer rack edits believably: the
/// menu, each menu type's unit as added, the shipped chains' units, and
/// the limits (`tests/fixtures/rack-catalog.json`, checked by a test).
pub fn fake_catalog() -> Value {
    json!({
        "menu": MENU.iter().map(|(name, types)| json!({"name": name, "units": types.iter().map(|t| json!({
            "type": t, "name": face(t).unwrap().name, "cost": unit_cost(t).unwrap_or(0)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "units": MENU.iter().flat_map(|(_, types)| types.iter()).map(|t| {
            (t.to_string(), unit_view_json(&new_unit(t, std::iter::empty()).unwrap()))
        }).collect::<Map<String, Value>>(),
        "chains": shipped_chains().iter().map(|c| json!({"id": c.id, "name": c.name, "description": c.description,
            "builtin": true, "cost": compile_rack(&c.units).map_or(0, |r| r.cost),
            "units": c.units.iter().map(unit_view_json).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "maxUnits": MAX_UNITS, "stripBudget": STRIP_BUDGET, "sessionBudget": SESSION_BUDGET,
    })
}

#[cfg(test)]
mod tests {
    /// The fake desktop host's catalog matches the table
    /// (`RACK_FIXTURE=write` rewrites it).
    #[test]
    fn the_fake_hosts_rack_catalog_is_current() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/rack-catalog.json");
        let want = serde_json::to_string_pretty(&super::fake_catalog()).unwrap() + "\n";
        if std::env::var("RACK_FIXTURE").is_ok_and(|v| v == "write") {
            std::fs::write(path, &want).unwrap();
        }
        let have = std::fs::read_to_string(path).unwrap_or_default();
        assert!(have == want, "tests/fixtures/rack-catalog.json is stale: RACK_FIXTURE=write cargo test -p note-instrument rack");
    }
    use super::*;
    #[test]
    fn strip_preparation_uses_the_same_high_resolution_path_as_an_explicit_rack() {
        let unit = new_unit("delay", std::iter::empty()).unwrap();
        let compiled = compile_rack(&[unit]).unwrap();
        let c = compiled.chain.as_ref().unwrap();
        let values = compiled.values();
        let files = crate::chain::NoFiles;
        let spec = c.spec(&values, &files).unwrap();
        let rate = 48000.;
        let mut strip = c.prepare_values(rate, &values, &files).unwrap();
        use note_dsp::chain::{Chain, Keys};
        let mut reference = Chain::prepare_rack(&spec, rate).unwrap();
        let mut legacy = Chain::prepare(&spec, rate).unwrap();
        assert_eq!(strip.latency(), legacy.latency());
        let mut different = false;
        for frame in 0..96000 {
            let x = [((frame as f32) * 1.31).sin() * 0.1; 2];
            let out = strip.process(x, &Keys::NONE);
            assert_eq!(out, reference.process(x, &Keys::NONE));
            different |= out != legacy.process(x, &Keys::NONE);
        }
        assert!(different);
    }

    /// Every type the menu offers has a face and a rack default that
    /// compiles alone within a strip's budget, with no hiss or noise, and
    /// whose front controls name real parameters.
    #[test]
    fn every_menu_type_has_a_face_and_a_rack_default_that_validates() {
        let mut count = 0;
        for (_, types) in MENU {
            for kind in types {
                let f = face(kind).unwrap_or_else(|| panic!("{kind} has no face"));
                assert!((3..=5).contains(&f.fronts.len()), "{kind}: {} fronts", f.fronts.len());
                let unit = new_unit(kind, std::iter::empty()).unwrap();
                let rack = compile_rack(std::slice::from_ref(&unit)).unwrap();
                assert!(rack.cost > 0 && rack.cost <= STRIP_BUDGET, "{kind} {}", rack.cost);
                let info = &rack.units[0];
                for (i, front) in f.fronts.iter().enumerate() {
                    let p = info
                        .params
                        .iter()
                        .find(|p| p.key == front.param)
                        .unwrap_or_else(|| panic!("{kind}: no parameter {}", front.param));
                    assert_eq!(p.front, Some(i));
                }
                // Every parameter is written out in the unit.
                assert_eq!(unit.values.len(), info.params.len(), "{kind}");
                if kind == &"tape" {
                    assert_eq!(unit.values["hiss_db"], -120.0);
                }
                count += 1;
            }
        }
        assert_eq!(count, 18);
        // Rack-only types the menu does not offer still have a face.
        for t in RACK_TYPES {
            assert!(face(t).is_some(), "{t}");
        }
    }
    /// An EQ's face is Low, Mid and High whatever its bands: an EQ without a low shelf, a peak or a high
    /// shelf gets each at 0 dB, and the fronts follow the shapes, not the band numbers.
    #[test]
    fn an_eq_always_shows_low_mid_and_high() {
        let fronts = |unit: &Unit| -> Vec<(String, String)> {
            let rack = compile_rack(std::slice::from_ref(unit)).unwrap();
            let mut f: Vec<(usize, String, String)> = rack.units[0].params.iter()
                .filter_map(|p| p.front.map(|i| (i, p.label.clone(), p.key.clone()))).collect();
            f.sort();
            f.into_iter().map(|(_, l, k)| (l, k)).collect()
        };
        let menu = new_unit("eq", std::iter::empty()).unwrap();
        assert_eq!(fronts(&menu), [("Low".into(), "bands.0.gain_db".into()), ("Mid".into(), "bands.1.gain_db".into()), ("High".into(), "bands.2.gain_db".into())]);
        let pass = Unit::from_block(&json!({"type": "eq", "bands": [{"shape": "highpass", "frequency": 30, "q": 0.7}]}), None).unwrap();
        assert_eq!(fronts(&pass), [("Low".into(), "bands.1.gain_db".into()), ("Mid".into(), "bands.2.gain_db".into()), ("High".into(), "bands.3.gain_db".into())]);
        assert_eq!(pass.values["bands.1.gain_db"], 0.0);
        let shuffled = Unit::from_block(&json!({"type": "eq", "bands": [
            {"shape": "peak", "frequency": 1400, "q": 0.6, "gain_db": 1.0}, {"shape": "low_shelf", "frequency": 110, "q": 0.7, "gain_db": -1.0}]}), None).unwrap();
        assert_eq!(fronts(&shuffled), [("Low".into(), "bands.1.gain_db".into()), ("Mid".into(), "bands.0.gain_db".into()), ("High".into(), "bands.2.gain_db".into())]);
        // Normalised once: it round-trips as it is.
        assert_eq!(Unit::from_block(&shuffled.document(), None).unwrap(), shuffled);
    }
    #[test]
    fn expressions_keys_and_unknown_types_are_refused_in_a_unit() {
        let e = Unit::from_block(&json!({"type": "phaser", "rate": "0.2 + x"}), None).unwrap_err();
        assert!(e.contains("plain numbers"), "{e}");
        let e = Unit::from_block(&json!({"type": "compressor", "key": "beat"}), None).unwrap_err();
        assert!(e.contains("own input"), "{e}");
        let e = Unit::from_block(&json!({"type": "drawbars"}), None).unwrap_err();
        assert!(e.contains("not an effect"), "{e}");
    }
    #[test]
    fn a_strip_refuses_a_ninth_unit_and_a_rack_over_budget() {
        let units: Vec<Unit> = (0..9)
            .map(|i| new_unit("eq", std::iter::empty()).map(|mut u| { u.id = format!("eq_{i}"); u }).unwrap())
            .collect();
        let e = compile_rack(&units).unwrap_err();
        assert!(e.contains("holds 8"), "{e}");
        let amps: Vec<Unit> = (0..6)
            .map(|i| new_unit("amp", std::iter::empty()).map(|mut u| { u.id = format!("amp_{i}"); u }).unwrap())
            .collect();
        let e = compile_rack(&amps).unwrap_err();
        assert!(e.contains("more than one strip can run"), "{e}");
    }
    #[test]
    fn units_round_trip_through_their_blocks_and_documents() {
        for (_, types) in MENU {
            for kind in types {
                let mut unit = new_unit(kind, std::iter::empty()).unwrap();
                unit.on = false;
                let back = Unit::from_block(&unit.document(), None).unwrap();
                assert_eq!(back, unit, "{kind}");
            }
        }
    }
    #[test]
    fn the_shipped_chains_compile_with_no_hiss_and_round_trip() {
        let chains = shipped_chains();
        let names: Vec<&str> = chains.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Phased seventies",
                "Worn cassette",
                "Warm tube studio",
                "Seventies plate",
                "Spring tank",
                "Small wood room",
                "Master: gentle",
                "Master: tape glue",
                "Master: clean and loud"
            ]
        );
        for c in chains {
            assert!(!c.units.is_empty(), "{}", c.name);
            compile_rack(&c.units).unwrap_or_else(|e| panic!("{}: {e}", c.name));
            for u in &c.units {
                if let Some(h) = u.values.get("hiss_db") {
                    assert_eq!(*h, -120.0, "{} {}", c.name, u.id);
                }
            }
            let mut back = compile_chain_document(&c.json()).unwrap();
            back.builtin = true;
            assert_eq!(&back, c);
        }
        // Each reads as a few pieces of gear: at most four units, no level trim, no near-neutral EQ, and
        // every EQ's face is Low, Mid, High.
        for c in chains {
            assert!(c.units.len() <= 4, "{}: {} units", c.name, c.units.len());
            assert!(c.units.iter().all(|u| u.kind != "gain"), "{}: a level trim", c.name);
            let rack = compile_rack(&c.units).unwrap();
            for (u, info) in c.units.iter().zip(&rack.units) {
                if u.kind != "eq" {
                    continue;
                }
                let gains: Vec<f64> = u.values.iter().filter(|(k, _)| k.ends_with(".gain_db")).map(|(_, v)| v.abs()).collect();
                assert!(gains.iter().any(|g| *g >= 1.0), "{} {}: a near-neutral EQ {gains:?}", c.name, u.id);
                let mut fronts: Vec<(usize, &str)> = info.params.iter().filter_map(|p| p.front.map(|f| (f, p.label.as_str()))).collect();
                fronts.sort();
                assert_eq!(fronts, [(0, "Low"), (1, "Mid"), (2, "High")], "{} {}", c.name, u.id);
            }
        }
        assert_eq!(chains[3].units[0].kind, "plate", "Seventies plate is a Plate");
        // The phaser of Phased seventies is the character's at its axes.
        let phaser = chains[0].units.iter().find(|u| u.kind == "phaser").unwrap();
        assert!(phaser.values["rate"] > 0.2 && phaser.values["rate"] < 0.5);
    }
    #[test]
    fn values_show_as_the_mixer_prints_them() {
        assert_eq!(Display::Hz.text(0.4), "0.4 Hz");
        assert_eq!(Display::Hz.text(4500.0), "4.5 kHz");
        assert_eq!(MS.text(0.02), "20 ms");
        assert_eq!(Display::Seconds.text(2.1), "2.1 s");
        assert_eq!(Display::Ratio.text(3.0), "3:1");
        assert_eq!(Display::Db.text(-1.0), "\u{2212}1.0");
        assert_eq!(Display::Db.text(2.5), "+2.5");
        assert_eq!(PCT.text(0.22), "22");
        assert_eq!(id_from_name("Late night: wet"), "late-night-wet");
        assert_eq!(id_from_name("70s"), "chain-70s");
    }
}
