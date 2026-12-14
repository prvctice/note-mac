//! The phrase format `render_phrase` plays (JSON):
//!
//! ```json
//! {
//!   "rate": 48000,
//!   "tail": 3.0,
//!   "notes": [
//!     { "key": 60, "velocity": 0.8, "start": 0.0, "duration": 0.5 },
//!     { "key": 64, "velocity": 0.6, "start": 0.5, "duration": 1.0 }
//!   ],
//!   "pedal": [{ "down": 0.4, "up": 2.0 }],
//!   "controls": {
//!     "attack": 0.004, "release": 0.4, "brightness": 1.0, "reverb": 0.0,
//!     "variation": "jazz", "macros": { "bark": 0.7 }
//!   }
//! }
//! ```
//!
//! Times are seconds from the phrase start; `key` is a MIDI note (fractions
//! allowed), `velocity` 0..1. `pedal` spans hold the sustain pedal: a note
//! whose key goes up while the pedal is down releases when the pedal lifts,
//! as the app's MIDI input does. `controls` are the app's sound settings
//! (`attack` and `release` in seconds, `brightness` the multiplier the app
//! passes, 1 = neutral; omitted ones take the definition's sound defaults,
//! else the app's), the mixer's `reverb` (0..1, default 0 so analysis hears
//! the dry instrument), a `variation` by name (applied first) and `macros`
//! by name. `rate` defaults to 48 kHz, `tail` (seconds rendered after the
//! last release, at most 30) to 3.
//!
//! Character chains: `controls.attitude` and `controls.environment` place a
//! field's 2D control (`{ "x": 0..1, "y": 0..1 }`), and
//! `controls.parameters` sets chain parameters directly by id
//! (`{ "attitude.tape.wow": 0.4 }`; a set parameter ignores its mapping).
//! `beat` runs the transport's grid (`{ "bpm": 90, "start": 0 }`) for
//! `beat` keys, with the click muted. `automation` changes chain controls
//! while the phrase plays, without republishing the definition:
//! `[{ "at": 2.0, "attitude": { "x": 1 }, "macros": { "wear": 1 },
//! "parameters": { ... } }]` (a macro also reaches notes started later).
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub key: f64,
    pub velocity: f64,
    pub start: f64,
    pub duration: f64,
}
impl Note {
    /// The nominal fundamental (A4 = 440 Hz).
    pub fn hz(&self) -> f64 {
        440.0 * 2f64.powf((self.key - 69.0) / 12.0)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pedal {
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    pub attack: Option<f64>,
    pub release: Option<f64>,
    pub brightness: Option<f64>,
    pub reverb: f64,
    pub variation: Option<String>,
    pub macros: Vec<(String, f64)>,
    /// The attitude's 2D control (x, y).
    pub attitude: Option<[f64; 2]>,
    /// The environment's 2D control (x, y).
    pub environment: Option<[f64; 2]>,
    /// Chain parameters set directly, by id.
    pub parameters: Vec<(String, f64)>,
}
/// The transport's beat grid during the phrase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub bpm: f64,
    /// Phrase time of a beat.
    pub start: f64,
}
/// Chain controls changed at a phrase time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Automation {
    pub at: f64,
    pub macros: Vec<(String, f64)>,
    pub attitude: Option<[f64; 2]>,
    pub environment: Option<[f64; 2]>,
    pub parameters: Vec<(String, f64)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub rate: u32,
    pub tail: f64,
    pub notes: Vec<Note>,
    pub pedal: Vec<Pedal>,
    pub controls: Controls,
    pub beat: Option<Beat>,
    pub automation: Vec<Automation>,
}
/// Most notes in one phrase.
pub const MAX_NOTES: usize = 512;

impl Phrase {
    /// One note at time 0.
    pub fn single(key: f64, velocity: f64, duration: f64) -> Self {
        Self {
            rate: 48000,
            tail: 3.0,
            notes: vec![Note {
                key,
                velocity,
                start: 0.0,
                duration,
            }],
            pedal: Vec::new(),
            controls: Controls::default(),
            beat: None,
            automation: Vec::new(),
        }
    }
    /// When a note's key goes up and when its release starts (a key up under
    /// the pedal waits for the pedal to lift).
    pub fn release_time(&self, note: &Note) -> f64 {
        let up = note.start + note.duration;
        self.pedal
            .iter()
            .find(|p| p.down <= up && up < p.up)
            .map_or(up, |p| p.up)
    }
    /// The last release.
    pub fn last_release(&self) -> f64 {
        self.notes
            .iter()
            .map(|n| self.release_time(n))
            .fold(0.0, f64::max)
    }
    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("phrase: not valid JSON: {e}"))?;
        Self::from_value(&value)
    }
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let root = value
            .as_object()
            .ok_or("phrase: the phrase must be a JSON object")?;
        for key in root.keys() {
            if ![
                "rate",
                "tail",
                "notes",
                "pedal",
                "controls",
                "beat",
                "automation",
            ]
            .contains(&key.as_str())
            {
                return Err(format!(
                    "phrase.{key}: unknown field (allowed: rate, tail, notes, pedal, controls, \
                     beat, automation)"
                ));
            }
        }
        let number = |v: &Value, path: &str, min: f64, max: f64| -> Result<f64, String> {
            let n = v
                .as_f64()
                .ok_or_else(|| format!("{path}: expected a number"))?;
            if !n.is_finite() || n < min || n > max {
                return Err(format!("{path}: {n} is outside {min}..{max}"));
            }
            Ok(n)
        };
        let rate = match root.get("rate") {
            Some(v) => number(v, "phrase.rate", 8000.0, 384000.0)? as u32,
            None => 48000,
        };
        let tail = match root.get("tail") {
            Some(v) => number(v, "phrase.tail", 0.0, 30.0)?,
            None => 3.0,
        };
        let notes = root
            .get("notes")
            .and_then(Value::as_array)
            .ok_or("phrase.notes: expected an array of notes")?;
        if notes.is_empty() || notes.len() > MAX_NOTES {
            return Err(format!("phrase.notes: give 1 to {MAX_NOTES} notes"));
        }
        let notes = notes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let path = format!("phrase.notes[{i}]");
                let o = n
                    .as_object()
                    .ok_or_else(|| format!("{path}: expected an object"))?;
                for key in o.keys() {
                    if !["key", "velocity", "start", "duration"].contains(&key.as_str()) {
                        return Err(format!(
                            "{path}.{key}: unknown field (allowed: key, velocity, start, duration)"
                        ));
                    }
                }
                let field = |name: &str, min: f64, max: f64| -> Result<f64, String> {
                    let v = o
                        .get(name)
                        .ok_or_else(|| format!("{path}.{name}: required"))?;
                    number(v, &format!("{path}.{name}"), min, max)
                };
                Ok(Note {
                    key: field("key", 0.0, 127.0)?,
                    velocity: field("velocity", 0.0, 1.0)?,
                    start: field("start", 0.0, 600.0)?,
                    duration: field("duration", 0.0, 600.0)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let pedal = match root.get("pedal") {
            None => Vec::new(),
            Some(p) => p
                .as_array()
                .ok_or("phrase.pedal: expected an array of { down, up }")?
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let path = format!("phrase.pedal[{i}]");
                    let down = number(
                        p.get("down").ok_or(format!("{path}.down: required"))?,
                        &format!("{path}.down"),
                        0.0,
                        1200.0,
                    )?;
                    let up = number(
                        p.get("up").ok_or(format!("{path}.up: required"))?,
                        &format!("{path}.up"),
                        0.0,
                        1200.0,
                    )?;
                    if up <= down {
                        return Err(format!("{path}: up must be after down"));
                    }
                    Ok(Pedal { down, up })
                })
                .collect::<Result<Vec<_>, String>>()?,
        };
        let mut controls = Controls::default();
        if let Some(c) = root.get("controls") {
            let c = c.as_object().ok_or("phrase.controls: expected an object")?;
            for (key, v) in c {
                let path = format!("phrase.controls.{key}");
                match key.as_str() {
                    "attack" => controls.attack = Some(number(v, &path, 0.0, 10.0)?),
                    "release" => controls.release = Some(number(v, &path, 0.0, 30.0)?),
                    "brightness" => controls.brightness = Some(number(v, &path, 0.0, 4.0)?),
                    "reverb" => controls.reverb = number(v, &path, 0.0, 1.0)?,
                    "variation" => {
                        controls.variation = Some(
                            v.as_str()
                                .ok_or_else(|| format!("{path}: expected a name"))?
                                .to_owned(),
                        )
                    }
                    "macros" => controls.macros = named(v, &path)?,
                    "attitude" => controls.attitude = Some(axes(v, &path)?),
                    "environment" => controls.environment = Some(axes(v, &path)?),
                    "parameters" => controls.parameters = named(v, &path)?,
                    _ => {
                        return Err(format!(
                            "{path}: unknown control (allowed: attack, release, brightness, \
                             reverb, variation, macros, attitude, environment, parameters)"
                        ))
                    }
                }
            }
        }
        let beat = match root.get("beat") {
            None => None,
            Some(b) => {
                let o = b
                    .as_object()
                    .ok_or("phrase.beat: expected { bpm, start }")?;
                for key in o.keys() {
                    if !["bpm", "start"].contains(&key.as_str()) {
                        return Err(format!(
                            "phrase.beat.{key}: unknown field (allowed: bpm, start)"
                        ));
                    }
                }
                Some(Beat {
                    bpm: number(
                        o.get("bpm").ok_or("phrase.beat.bpm: required")?,
                        "phrase.beat.bpm",
                        20.0,
                        400.0,
                    )?,
                    start: match o.get("start") {
                        Some(s) => number(s, "phrase.beat.start", 0.0, 600.0)?,
                        None => 0.0,
                    },
                })
            }
        };
        let mut automation = Vec::new();
        if let Some(a) = root.get("automation") {
            let items = a.as_array().ok_or("phrase.automation: expected an array")?;
            for (i, item) in items.iter().enumerate() {
                let path = format!("phrase.automation[{i}]");
                let o = item
                    .as_object()
                    .ok_or_else(|| format!("{path}: expected an object"))?;
                let mut step = Automation::default();
                for (key, v) in o {
                    let p = format!("{path}.{key}");
                    match key.as_str() {
                        "at" => step.at = number(v, &p, 0.0, 600.0)?,
                        "macros" => step.macros = named(v, &p)?,
                        "attitude" => step.attitude = Some(axes(v, &p)?),
                        "environment" => step.environment = Some(axes(v, &p)?),
                        "parameters" => step.parameters = named(v, &p)?,
                        _ => {
                            return Err(format!(
                                "{p}: unknown field (allowed: at, macros, attitude, environment, parameters)"
                            ))
                        }
                    }
                }
                if !o.contains_key("at") {
                    return Err(format!("{path}.at: required"));
                }
                automation.push(step);
            }
            automation.sort_by(|a: &Automation, b: &Automation| a.at.total_cmp(&b.at));
        }
        Ok(Self {
            rate,
            tail,
            notes,
            pedal,
            controls,
            beat,
            automation,
        })
    }
}

fn named(v: &Value, path: &str) -> Result<Vec<(String, f64)>, String> {
    let m = v
        .as_object()
        .ok_or_else(|| format!("{path}: expected {{ name: value }}"))?;
    m.iter()
        .map(|(name, value)| {
            let n = value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{path}.{name}: expected a number"))?;
            Ok((name.clone(), n))
        })
        .collect()
}
fn axes(v: &Value, path: &str) -> Result<[f64; 2], String> {
    let o = v
        .as_object()
        .ok_or_else(|| format!("{path}: expected {{ x, y }}"))?;
    let mut xy = [0.5, 0.5];
    for (key, value) in o {
        let i = match key.as_str() {
            "x" => 0,
            "y" => 1,
            _ => return Err(format!("{path}.{key}: unknown axis (allowed: x, y)")),
        };
        let n = value
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| format!("{path}.{key}: expected 0..1"))?;
        xy[i] = n;
    }
    Ok(xy)
}
