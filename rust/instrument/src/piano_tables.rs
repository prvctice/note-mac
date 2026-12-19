//! The resonator piano's tables (`note.piano-tables/2`, version 1 still
//! reads; documented in `docs/piano/TABLES.md`): the JSON reader, and the
//! tables bundled with the desktop app.
//!
//! [`from_json`] reads a table file into validated
//! [`note_dsp::resonator_piano::Tables`] (and each key's role). It is the
//! one reader: the lab (`note-instrument-lab`'s `piano_fit::tables`) keeps
//! the writer and reads through this.
//!
//! **Bundled tables** (Cargo feature `bundled-piano`). The desktop app's
//! Piano and Studio Piano have independent table sets, compiled into
//! the binary (about 1 MB) and parsed once, on the ordinary thread that
//! first compiles a definition naming them ([`prepare`]); the audio thread
//! only reads them ([`get`]). Hosts without the feature (the browser) do not
//! carry them, and a definition naming them is refused there.
use note_dsp::resonator_piano::{
    Arrival, BandPan, Damper, Excitation, HammerGrid, Image, Key, Knock, KnockMode, Longitudinal, HAMMER_NODES,
    LongitudinalMode, Mode, Pan, Partial, PartialPan, Tables, FORMAT, FORMAT_V1, MODES_PER_PARTIAL,
};
use serde_json::Value;

/// Table sets a definition may name (`"tables"`): the original Piano and Studio Piano.
pub const TABLE_SETS: [&str; 2] = ["note-grand", "note-overtone"];
/// The bundled grand: BASS2's plain bake (character off) with M5's dampers, sha1
/// [`NOTE_GRAND_SHA1`]; see `rust/instrument-lab/data/piano-study/bake/PROVENANCE.md`.
#[cfg(feature = "bundled-piano")]
pub const NOTE_GRAND: &[u8] = include_bytes!("../tables/note-grand.json");
/// The bundled grand's sha1, including the felt, level and stereo corrections.
pub const NOTE_GRAND_SHA1: &str = "a684aca04a4e8bba82b48971b64c6c86f74c1e81";

#[cfg(feature = "bundled-piano")]
static GRAND: std::sync::OnceLock<Result<Tables, String>> = std::sync::OnceLock::new();

#[cfg(feature = "bundled-piano")]
static OVERTONE: std::sync::OnceLock<Result<Tables, String>> = std::sync::OnceLock::new();

#[cfg(feature = "bundled-piano")]
mod studio;

/// Whether this build carries the bundled tables.
pub const fn bundled() -> bool {
    cfg!(feature = "bundled-piano")
}

/// Parse table set `name` if it has not been (ordinary thread: the first
/// call reads about 1 MB of JSON and allocates). An unknown name, a build
/// without the bundled tables, or tables that do not read are errors.
pub fn prepare(name: &str) -> Result<&'static Tables, String> {
    if !TABLE_SETS.contains(&name) {
        return Err(format!(
            "unknown piano tables '{name}' (tables: {})",
            TABLE_SETS.join(", ")
        ));
    }
    #[cfg(feature = "bundled-piano")]
    {
        if name == "note-overtone" {
            return OVERTONE
                .get_or_init(|| {
                    let json: Value = serde_json::from_slice(include_bytes!("../tables/note-overtone.json"))
                        .map_err(|e| format!("invalid Studio Piano tables: {e}"))?;
                    let (tables, _) = from_json(&json)?;
                    studio::prepare(&tables)
                })
                .as_ref()
                .map_err(Clone::clone);
        }
        GRAND
            .get_or_init(|| {
                #[cfg(feature = "lab-tables")]
                if let Ok(path) = std::env::var("NOTE_GRAND_LAB_TABLES") {
                    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
                    let v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
                    return from_json(&v).map(|(tables, _)| tables);
                }
                let v: Value = serde_json::from_slice(NOTE_GRAND)
                    .map_err(|e| format!("the bundled piano tables are not JSON: {e}"))?;
                from_json(&v).map(|(tables, _)| tables)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
    #[cfg(not(feature = "bundled-piano"))]
    {
        Err("this build carries no bundled piano tables (feature bundled-piano)".into())
    }
}

/// Table set `name` if it has been prepared (audio thread: never parses,
/// never allocates).
pub fn get(name: &str) -> Option<&'static Tables> {
    #[cfg(feature = "bundled-piano")]
    {
        if name == "note-overtone" {
            return OVERTONE.get().and_then(|r| r.as_ref().ok());
        }
        if name == TABLE_SETS[0] {
            return GRAND.get().and_then(|r| r.as_ref().ok());
        }
        None
    }
    #[cfg(not(feature = "bundled-piano"))]
    {
        let _ = name;
        None
    }
}

/// A key's `image`: every list optional (absent reads empty, mono).
fn read_image(midi: u8, im: &Value) -> Result<Image, String> {
    let list = |what: &str| -> Result<Vec<Value>, String> {
        match im.get(what) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(l) => Ok(l
                .as_array()
                .ok_or(format!("key {midi}: image {what} is not a list"))?
                .clone()),
        }
    };
    let numbers = |e: &Value, n: usize, what: &str| -> Result<Vec<f32>, String> {
        e.as_array()
            .filter(|e| e.len() == n)
            .ok_or(format!(
                "key {midi}: an image {what} entry is not {n} numbers"
            ))?
            .iter()
            .map(|x| f(x, what))
            .collect()
    };
    let pan = |e: &Value, what: &str| -> Result<Pan, String> {
        let v = numbers(e, 4, what)?;
        Ok(Pan {
            left_db: v[0],
            left_phase: v[1],
            right_db: v[2],
            right_phase: v[3],
        })
    };
    let partial_pans = |what: &str| -> Result<Vec<PartialPan>, String> {
        list(what)?
            .iter()
            .map(|e| {
                let pans = e
                    .as_array()
                    .filter(|p| (1..=MODES_PER_PARTIAL).contains(&p.len()))
                    .ok_or(format!("key {midi}: an image {what} entry is not 1-3 pans"))?;
                if pans.len() == 1 {
                    return Ok(PartialPan::all(pan(&pans[0], what)?));
                }
                let mut pp = PartialPan {
                    count: pans.len() as u8,
                    ..Default::default()
                };
                for (slot, p) in pp.pans.iter_mut().zip(pans) {
                    *slot = pan(p, what)?;
                }
                Ok(pp)
            })
            .collect()
    };
    Ok(Image {
        partials: partial_pans("partials")?,
        body: partial_pans("body")?,
        knock_modes: list("knock_modes")?
            .iter()
            .map(|e| pan(e, "knock_modes"))
            .collect::<Result<_, _>>()?,
        knock_noise: list("knock_noise")?
            .iter()
            .map(|e| {
                let v = numbers(e, 3, "knock_noise")?;
                Ok(BandPan {
                    left_db: v[0],
                    right_db: v[1],
                    coherence: v[2],
                })
            })
            .collect::<Result<_, String>>()?,
        knock_lag_seconds: match im.get("knock_lag_s") {
            None | Some(Value::Null) => 0.0,
            Some(v) => f(v, "knock_lag_s")?,
        },
    })
}

fn f(v: &Value, what: &str) -> Result<f32, String> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .map(|x| x as f32)
        .ok_or_else(|| format!("{what}: not a number"))
}

/// Read tables JSON: the validated tables and each key's role.
pub fn from_json(v: &Value) -> Result<(Tables, Vec<(u8, String)>), String> {
    let v2 = match v["format"].as_str() {
        Some(FORMAT) => true,
        Some(FORMAT_V1) => false,
        _ => return Err(format!("not {FORMAT} (or {FORMAT_V1})")),
    };
    let reference = f(&v["reference_velocity"], "reference_velocity")?;
    let mut keys = Vec::new();
    let mut roles = Vec::new();
    for k in v["keys"].as_array().ok_or("no keys")? {
        let midi = k["midi"]
            .as_u64()
            .filter(|m| *m < 128)
            .ok_or("key without midi")? as u8;
        let partials = read_list(
            midi,
            k["partials"].as_array().ok_or("key without partials")?,
            v2,
        )?;
        let body = match k.get("body") {
            None | Some(Value::Null) => Vec::new(),
            Some(b) => read_list(midi, b.as_array().ok_or("body is not a list")?, v2)?,
        };
        let excitation = match k.get("excitation") {
            None | Some(Value::Null) => Excitation::default(),
            Some(_) if !v2 => return Err(format!("key {midi}: an excitation in a version 1 file")),
            Some(e) => {
                let e = e
                    .as_array()
                    .filter(|e| e.len() == 3 || e.len() == 6)
                    .ok_or("excitation is not [slope, bright, power] or [slope, bright, power, contact_s, contact_exponent, rolloff]")?;
                let (contact_s, contact_exponent, rolloff) = if e.len() == 6 {
                    (f(&e[3], "contact_s")?, f(&e[4], "contact_exponent")?, f(&e[5], "rolloff")?)
                } else {
                    (0.0, 0.0, 0.0)
                };
                Excitation {
                    slope_db: f(&e[0], "slope_db")?,
                    bright_db: f(&e[1], "bright_db")?,
                    bright_power: f(&e[2], "bright_power")?,
                    contact_s,
                    contact_exponent,
                    rolloff,
                }
            }
        };
        let knock = match k.get("knock") {
            None | Some(Value::Null) => Knock::default(),
            Some(_) if !v2 => return Err(format!("key {midi}: a knock in a version 1 file")),
            Some(kn) => {
                let list = |what: &str| -> Result<Vec<KnockMode>, String> {
                    kn[what]
                        .as_array()
                        .ok_or(format!("key {midi}: knock {what} is not a list"))?
                        .iter()
                        .map(|m| {
                            let m = m
                                .as_array()
                                .filter(|m| m.len() == 3 || (what == "modes" && m.len() == 4))
                                .ok_or(format!(
                                    "key {midi}: a knock {what} entry is not [hz, level_db, t60_s] (a mode: and polarity)"
                                ))?;
                            Ok(KnockMode {
                                hz: f(&m[0], "knock hz")?,
                                level_db: f(&m[1], "knock level_db")?,
                                t60: f(&m[2], "knock t60_s")?,
                                polarity: match m.get(3) {
                                    Some(p) => f(p, "knock polarity")?,
                                    None => 1.0,
                                },
                            })
                        })
                        .collect()
                };
                let law = |v: &Value, what: &str| -> Result<Vec<[f32; 2]>, String> {
                    match v {
                        Value::Null => Ok(Vec::new()),
                        v => v
                            .as_array()
                            .ok_or(format!("key {midi}: knock velocity_law {what} is not a list"))?
                            .iter()
                            .map(|p| {
                                let p = p.as_array().filter(|p| p.len() == 2).ok_or(format!(
                                    "key {midi}: a knock velocity_law {what} entry is not [s, q]"
                                ))?;
                                Ok([f(&p[0], "knock law s")?, f(&p[1], "knock law q")?])
                            })
                            .collect(),
                    }
                };
                Knock {
                    pulse_seconds: f(&kn["pulse_s"], "pulse_s")?,
                    pulse_exponent: f(&kn["pulse_exponent"], "pulse_exponent")?,
                    slope_db: f(&kn["slope_db"], "knock slope_db")?,
                    modes: list("modes")?,
                    noise: list("noise")?,
                    // pass 10: the knock's own velocity law (knock-bake.mjs)
                    law_modes: law(&kn["velocity_law"]["modes"], "modes")?,
                    law_noise: law(&kn["velocity_law"]["noise"], "noise")?,
                }
            }
        };
        let image = match k.get("image") {
            None | Some(Value::Null) => Image::default(),
            Some(_) if !v2 => return Err(format!("key {midi}: an image in a version 1 file")),
            Some(im) => read_image(midi, im)?,
        };
        let longitudinal = match k.get("longitudinal") {
            None | Some(Value::Null) => Longitudinal::default(),
            Some(_) if !v2 => {
                return Err(format!(
                    "key {midi}: a longitudinal motion in a version 1 file"
                ))
            }
            Some(lg) => Longitudinal {
                modes: lg["modes"]
                    .as_array()
                    .ok_or(format!("key {midi}: longitudinal modes is not a list"))?
                    .iter()
                    .map(|m| -> Result<LongitudinalMode, String> {
                        let a = m
                            .as_array()
                            .filter(|a| a.len() == 3)
                            .ok_or(format!("key {midi}: a longitudinal mode is not 3 numbers"))?;
                        Ok(LongitudinalMode {
                            hz: f(&a[0], "longitudinal hz")?,
                            level_db: f(&a[1], "longitudinal level_db")?,
                            t60: f(&a[2], "longitudinal t60_s")?,
                        })
                    })
                    .collect::<Result<_, _>>()?,
                spread_hz: f(&lg["spread_hz"], "longitudinal spread_hz")?,
                left_db: f(&lg["left_db"], "longitudinal left_db")?,
                right_db: f(&lg["right_db"], "longitudinal right_db")?,
            },
        };
        let arrival = match k.get("arrival") {
            None | Some(Value::Null) => Arrival::default(),
            Some(_) if !v2 => return Err(format!("key {midi}: an arrival in a version 1 file")),
            Some(a) => Arrival {
                f0: f(&a["f0"], "arrival f0")?,
                b: f(&a["b"], "arrival b")?,
                board: f(&a["board"], "arrival board")?,
            },
        };
        let damper = match k.get("damper") {
            None | Some(Value::Null) => Damper::default(),
            Some(_) if !v2 => return Err(format!("key {midi}: a damper in a version 1 file")),
            Some(d) => {
                let rates = |name: &str| -> Result<Vec<f32>, String> {
                    d[name]
                        .as_array()
                        .ok_or(format!("key {midi}: damper {name} is not a list"))?
                        .iter()
                        .map(|x| f(x, "damper rate"))
                        .collect()
                };
                Damper {
                    damped: d["damped"]
                        .as_bool()
                        .ok_or(format!("key {midi}: damper damped is not true or false"))?,
                    delay_seconds: f(&d["delay_s"], "damper delay_s")?,
                    landing_seconds: f(&d["landing_s"], "damper landing_s")?,
                    partials: rates("partials")?,
                    body: rates("body")?,
                    buzz: f(&d["buzz"], "damper buzz")?,
                    thump_db: f(&d["thump_db"], "damper thump_db")?,
                    thump_pulse_seconds: f(&d["thump_pulse_s"], "damper thump_pulse_s")?,
                }
            }
        };
        // The hammer meeting the string, baked (LIVE.md pass 6): per
        // partial, its gain at the 16 velocity nodes.
        let hammer = match k.get("hammer") {
            None | Some(Value::Null) => HammerGrid::default(),
            Some(h) => {
                let rows = h.as_array().ok_or(format!("key {midi}: hammer is not a list"))?;
                if rows.len() != partials.len() {
                    return Err(format!("key {midi}: hammer has {} rows for {} partials", rows.len(), partials.len()));
                }
                let mut gains_db = Vec::with_capacity(rows.len() * HAMMER_NODES);
                for r in rows {
                    let r = r
                        .as_array()
                        .filter(|r| r.len() == HAMMER_NODES)
                        .ok_or(format!("key {midi}: a hammer row is not {HAMMER_NODES} gains"))?;
                    for g in r {
                        gains_db.push(f(g, "hammer gain")?);
                    }
                }
                HammerGrid { gains_db }
            }
        };
        // Pass 10: the felt's voicing ([[softer, harder] dB per octave of
        // stiffness] per partial) and the felt strip (dB per partial).
        let voicing = match k.get("voicing") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => {
                let rows = v.as_array().ok_or(format!("key {midi}: voicing is not a list"))?;
                let mut out = Vec::with_capacity(rows.len());
                for r in rows {
                    let r = r
                        .as_array()
                        .filter(|r| r.len() == 2)
                        .ok_or(format!("key {midi}: a voicing row is not [softer, harder]"))?;
                    out.push([f(&r[0], "voicing softer")?, f(&r[1], "voicing harder")?]);
                }
                out
            }
        };
        // the strip: per partial a row of STRIP_NODES gains; its contact: one row
        let rows_of = |name: &str| -> Result<Vec<f32>, String> {
            match k.get(name) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(v) => {
                    let mut out = Vec::new();
                    for r in v.as_array().ok_or(format!("key {midi}: {name} is not a list"))? {
                        match r.as_array() {
                            Some(row) => {
                                for x in row {
                                    out.push(f(x, name)?);
                                }
                            }
                            None => out.push(f(r, name)?),
                        }
                    }
                    Ok(out)
                }
            }
        };
        let strip = rows_of("strip")?;
        let strip_contact = rows_of("strip_contact")?;
        let voicing_contact = rows_of("voicing_contact")?;
        keys.push(Key {
            midi,
            hammer,
            voicing,
            strip,
            strip_contact,
            voicing_contact,
            rise_seconds: f(&k["rise_s"], "rise_s")?,
            string_delay_seconds: match k.get("delay_s") {
                None | Some(Value::Null) => 0.0,
                Some(_) if !v2 => {
                    return Err(format!("key {midi}: a string delay in a version 1 file"))
                }
                Some(d) => f(d, "delay_s")?,
            },
            velocity_curve_db: f(&k["velocity_curve_db"], "velocity_curve_db")?,
            decay_velocity_oct: if k["decay_velocity_oct"].is_null() {
                0.0
            } else {
                f(&k["decay_velocity_oct"], "decay_velocity_oct")?
            },
            excitation,
            partials,
            body,
            knock,
            image,
            longitudinal,
            arrival,
            damper,
        });
        roles.push((midi, k["role"].as_str().unwrap_or("law").to_owned()));
    }
    let tables = Tables::new(reference, keys).map_err(|e| format!("tables refused: {e}"))?;
    Ok((tables, roles))
}

fn read_list(midi: u8, list: &[Value], v2: bool) -> Result<Vec<Partial>, String> {
    let mut partials = Vec::new();
    {
        for p in list {
            let a = p.as_array().ok_or("partial is not a list")?;
            if a.len() < 4 || a.len() > 3 + MODES_PER_PARTIAL {
                return Err(format!("key {midi}: a partial has {} fields", a.len()));
            }
            let mut modes = [Mode::default(); MODES_PER_PARTIAL];
            for (i, m) in a[3..].iter().enumerate() {
                let m = m
                    .as_array()
                    .filter(|m| m.len() == 3 || (v2 && m.len() == 4))
                    .ok_or("mode is not [detune, t60, gain] (version 2: and phase)")?;
                modes[i] = Mode {
                    detune_hz: f(&m[0], "detune")?,
                    t60: f(&m[1], "t60")?,
                    gain: f(&m[2], "gain")?,
                    phase: match m.get(3) {
                        Some(p) => f(p, "phase")?,
                        None => 0.0,
                    },
                };
            }
            partials.push(Partial {
                hz: f(&a[0], "hz")?,
                level_db: f(&a[1], "level_db")?,
                velocity_db: f(&a[2], "velocity_db")?,
                modes,
                mode_count: (a.len() - 3) as u8,
            });
        }
    }
    Ok(partials)
}
