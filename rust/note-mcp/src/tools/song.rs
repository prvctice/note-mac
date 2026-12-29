//! The open song's sound, read from the app's own files and never written:
//! `get_song_sound`, and what `render_phrase {track}` lays over a render so
//! it plays what a live track plays.
//!
//! The files, in the app's support folder (`$NOTE_DESKTOP_DATA_DIR`, else
//! `~/Library/Application Support/NOTE`):
//! - `current-loop.json`, the open song: each track's instrument
//!   (`instruments`), mute and solo, and its sound (`sound.tracks[t]`: the
//!   attitude and environment the Sound panel's square or pro page chose,
//!   each a character or the instrument's own field (`own`), with its axes
//!   and knobs set directly; the pad and knobs, `controls`) and the song's
//!   shared environment (`sound.environment`); and the Mixer strips'
//!   effects racks (`racks`: each track's, the drums', the master's; a
//!   chain of units, `note_core::loop_format::SongRacks`);
//! - `settings.json`, the session: the mixer strips (`mixer.track0..5`,
//!   `mixer.master`: level, pan, low, mid, high in dB), the room's send
//!   (`reverb`), and the selected instrument's Tone, attack and release.
//!
//! The live path of a track's notes (native-audio `control::sound`): its
//! instrument's voices and bus head, then, when the track has fields of its
//! own, the instrument's body and only those fields (a field it does not
//! choose is left out, the definition's own included); else the
//! definition's own chain. Then the track's rack, the track's strip, the
//! song's room or environment (for a track with no environment), the master
//! strip, the master rack, the output make-up (+1 dB) and the true-peak
//! limiter (-1 dBTP).
use super::{object, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use note_core::loop_format::{Rack, SongRacks};
use note_instrument::{apply_character, compile, rack as format, ApplyMode};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const SONG: &str = "current-loop.json";
pub const SETTINGS: &str = "settings.json";
/// The app's track count.
pub const TRACKS: usize = note_core::config::TRACK_COUNT;
/// The desktop's output stage (note_dsp::mixer OUTPUT_MAKEUP_DB,
/// OUTPUT_CEILING_DB, OUTPUT_RELEASE_SECONDS).
pub const MAKEUP_DB: f64 = 1.0;
pub const CEILING_DB: f64 = -1.0;
pub const LIMITER_RELEASE: f64 = 0.2;

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "get_song_sound",
        title: "Get the song's sound",
        description: "Read-only: what each track of the person's open song plays now, from the app's own files (current-loop.json and settings.json in its support folder; nothing is written). Per track: the instrument, mute and solo, its attitude and environment as the Sound panel left them (a shipped or library character, or the instrument's own field, with the axes and any knobs set directly), the pad and knobs, the mixer strip (level, pan, low, mid, high) and its effects rack (the saved chain it came from, each unit's type, on or off, and the values changed from the unit as the Add menu adds it); and the master strip, the master and drums racks, the song's shared effect channels (each one's level, pan, low cut, rack and what each track and the drums send it), the room's send and the song's shared environment. Says in plain words where a track does not play its instrument as made (for example Worn cassette in place of the instrument's own attitude). Pass a track number to render_phrase to render exactly that track's sound.",
        schema: || object(json!({}), &[]),
        read_only: true,
        destructive: false,
        idempotent: true,
        long: false,
        run: get_song_sound,
    }]
}

/// The app's support folder.
pub fn support_dir() -> ToolResult<PathBuf> {
    crate::usage::support_dir().ok_or_else(|| ToolError::new("no home folder: the app's support folder is unknown"))
}

/// The open song and the session settings (either may be absent).
pub struct Files {
    pub song: Option<Value>,
    pub settings: Option<Value>,
}
fn read_json(path: &Path) -> ToolResult<Option<Value>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| ToolError::new(format!("{} is not readable JSON: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ToolError::new(format!("{}: {e}", path.display()))),
    }
}
pub fn read_files(dir: &Path) -> ToolResult<Files> {
    Ok(Files {
        song: read_json(&dir.join(SONG))?,
        settings: read_json(&dir.join(SETTINGS))?,
    })
}

/// A mixer strip (dB), as settings.json keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub level: f64,
    pub pan: f64,
    pub low: f64,
    pub mid: f64,
    pub high: f64,
}
impl Strip {
    pub const FLAT: Self = Self {
        level: 0.0,
        pan: 0.0,
        low: 0.0,
        mid: 0.0,
        high: 0.0,
    };
    fn read(v: &Value) -> Self {
        let n = |k: &str, d: f64| v[k].as_f64().filter(|x| x.is_finite()).unwrap_or(d);
        Self {
            level: n("level", 0.0).clamp(-60.0, 6.0),
            pan: n("pan", 0.0).clamp(-1.0, 1.0),
            low: n("low", 0.0).clamp(-12.0, 12.0),
            mid: n("mid", 0.0).clamp(-12.0, 12.0),
            high: n("high", 0.0).clamp(-12.0, 12.0),
        }
    }
    pub fn flat(&self) -> bool {
        *self == Self::FLAT
    }
    pub fn to_json(self, master: bool) -> Value {
        let mut v = json!({"level_db": self.level, "low_db": self.low, "mid_db": self.mid, "high_db": self.high});
        if !master {
            v["pan"] = json!(self.pan);
        }
        v
    }
    /// The worker's form.
    pub fn job(self) -> Value {
        json!({"level": self.level, "pan": self.pan, "eq": [self.low, self.mid, self.high]})
    }
}

/// One track as the files have it.
#[derive(Clone, Debug)]
pub struct Track {
    /// 0-based.
    pub index: usize,
    pub instrument: String,
    pub muted: bool,
    pub soloed: bool,
    pub attitude: Option<Value>,
    pub environment: Option<Value>,
    /// The pad and knobs for `instrument` (macro values by name).
    pub controls: Option<Map<String, Value>>,
    pub strip: Strip,
    /// Its Mixer strip's effects rack (`None`: no unit on it).
    pub rack: Option<Rack>,
}
/// The session around the tracks.
#[derive(Clone, Debug)]
pub struct Session {
    pub master: Strip,
    /// The song room's send (0..1).
    pub reverb: f64,
    pub song_environment: Option<Value>,
    /// The selected instrument and its Tone (b), attack and release (s).
    pub selected: Option<String>,
    pub brightness: Option<f64>,
    pub attack: Option<f64>,
    pub release: Option<f64>,
    pub stashed: Map<String, Value>,
    /// The song's racks (the tracks' are on each [`Track`] too).
    pub racks: SongRacks,
}

pub fn session(files: &Files) -> Session {
    let s = files.settings.clone().unwrap_or(Value::Null);
    let song = files.song.clone().unwrap_or(Value::Null);
    Session {
        master: Strip::read(&s["mixer"]["master"]),
        reverb: s["reverb"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0),
        song_environment: song["sound"]["environment"].as_object().map(|o| Value::Object(o.clone())),
        selected: s["instrument"].as_str().map(String::from),
        brightness: s["brightness"].as_f64().map(|hz| hz / note_instrument::BRIGHTNESS_HZ),
        attack: s["attackMs"].as_f64().map(|ms| ms / 1000.0),
        release: s["releaseMs"].as_f64().map(|ms| ms / 1000.0),
        stashed: s["instrumentSounds"].as_object().cloned().unwrap_or_default(),
        racks: SongRacks::read(&song["racks"], TRACKS).unwrap_or_default(),
    }
}

pub fn tracks(files: &Files, session: &Session) -> Vec<Track> {
    let song = files.song.clone().unwrap_or(Value::Null);
    let s = files.settings.clone().unwrap_or(Value::Null);
    // Current songs declare their size. Legacy documents may omit it,
    // including two-track songs that later gained additional parts.
    let count = song["tracks"].as_u64().map(|n| (n as usize).clamp(1, TRACKS))
        .or_else(|| note_core::loop_format::sanitize_audio(&song, TRACKS).map(|doc| {
            doc.tracks.unwrap_or_else(|| note_core::loop_format::inferred_tracks(
                &doc.kinds, &doc.layers, doc.sound.as_ref()))
        }))
        .unwrap_or(if files.song.is_none() { 1 } else { note_core::config::LEGACY_TRACKS });
    (0..count)
        .map(|t| {
            let sound = &song["sound"]["tracks"][t];
            let field = |k: &str| sound[k].as_object().map(|o| Value::Object(o.clone()));
            let instrument = song["instruments"][t]
                .as_str()
                .map(String::from)
                .or_else(|| session.selected.clone())
                .unwrap_or_else(|| "glass".into());
            let controls = sound["controls"]
                .as_object()
                .filter(|c| c.get("instrument").and_then(Value::as_str) == Some(instrument.as_str()))
                .and_then(|c| c.get("values")?.as_object().cloned());
            Track {
                index: t,
                muted: song["muted"][t].as_bool().unwrap_or(false),
                soloed: song["soloed"][t].as_bool().unwrap_or(false),
                attitude: field("attitude"),
                environment: field("environment"),
                controls,
                strip: Strip::read(&s["mixer"][format!("track{t}")]),
                rack: session.racks.tracks.get(t).cloned().flatten().filter(|r| !r.units.is_empty()),
                instrument,
            }
        })
        .collect()
}

/// The fields a definition has of its own.
fn own_fields(text: &str) -> (bool, bool) {
    compile(text).ok().and_then(|c| {
        let chain = c.chain()?;
        Some((
            chain.field(note_instrument::Field::Attitude).is_some(),
            chain.field(note_instrument::Field::Environment).is_some(),
        ))
    })
    .unwrap_or((false, false))
}

/// A track's sound in plain words, and whether it plays its instrument's
/// own fields as made.
fn plays(ctx: &Ctx, t: &Track) -> String {
    let (has_att, has_env) = ctx
        .library
        .resolve(&t.instrument, "instrument")
        .map(|r| own_fields(r.effective()))
        .unwrap_or((false, false));
    if t.attitude.is_none() && t.environment.is_none() {
        return "the instrument as made (its own attitude and environment, if it has them)".into();
    }
    let mut parts = Vec::new();
    for (name, f, has) in [("attitude", &t.attitude, has_att), ("environment", &t.environment, has_env)] {
        match f {
            Some(f) if f["own"] == true => parts.push(format!("its own {name}, moved on the square")),
            Some(f) => {
                let id = f["character"].as_str().unwrap_or("?");
                parts.push(if has {
                    format!("the character {id} in place of the instrument's own {name}")
                } else {
                    format!("the character {id} as its {name}")
                })
            }
            None if has => parts.push(format!(
                "no {name}: the instrument's own {name} is left out while the track has fields of its own"
            )),
            None => {}
        }
    }
    parts.join("; ")
}

/// A saved rack's units as `note_instrument::rack` compiles them.
pub fn rack_units(rack: &Rack) -> Vec<format::Unit> {
    rack.units
        .iter()
        .map(|u| format::Unit {
            kind: u.kind.clone(),
            id: u.id.clone(),
            on: u.on,
            options: u.options.clone(),
            values: u.values.clone(),
        })
        .collect()
}
/// A rack as get_song_sound gives it: the chain it was loaded from (if
/// any), and per unit its type, name, whether it is on, its options and
/// the parameters that differ from the unit as the Add menu adds it.
pub fn rack_json(rack: &Rack) -> Value {
    let compiled = format::compile_rack(&rack_units(rack));
    let units: Vec<Value> = rack
        .units
        .iter()
        .map(|u| {
            let mut changed = Map::new();
            if let Some(info) = compiled.as_ref().ok().and_then(|c| c.units.iter().find(|i| i.id == u.id)) {
                for p in &info.params {
                    if (p.value - p.default).abs() > 1e-9 * p.default.abs().max(1.0) {
                        changed.insert(p.key.clone(), json!({"value": super::round(p.value, 4), "shows": p.display.text(p.value)}));
                    }
                }
            }
            let mut v = json!({"type": u.kind, "id": u.id,
                "name": format::face(&u.kind).map_or(u.kind.as_str(), |f| f.name),
                "on": u.on, "changed": changed});
            if !u.options.is_empty() {
                v["options"] = Value::Object(u.options.clone());
            }
            v
        })
        .collect();
    let mut v = json!({"chain": rack.chain, "name": rack.name, "edited": rack.edited, "units": units});
    if let Err(e) = compiled {
        v["problem"] = json!(e);
    }
    v
}
/// A rack in a few words: "Phased seventies: Phaser, Tape (off)".
pub fn rack_words(rack: &Rack) -> String {
    let units = rack
        .units
        .iter()
        .map(|u| {
            let name = format::face(&u.kind).map_or(u.kind.as_str(), |f| f.name);
            if u.on { name.to_owned() } else { format!("{name} (off)") }
        })
        .collect::<Vec<_>>()
        .join(", ");
    match &rack.name {
        Some(name) if rack.edited => format!("{name}, edited: {units}"),
        Some(name) => format!("{name}: {units}"),
        None => units,
    }
}
fn rack_value(rack: Option<&Rack>) -> Value {
    rack.filter(|r| !r.units.is_empty()).map_or(Value::Null, rack_json)
}

fn get_song_sound(ctx: &mut Ctx, _args: &Value) -> ToolResult<Output> {
    let dir = support_dir()?;
    let files = read_files(&dir)?;
    let session = session(&files);
    let tracks = tracks(&files, &session);
    let mut lines = Vec::new();
    let list: Vec<Value> = tracks
        .iter()
        .map(|t| {
            let words = plays(ctx, t);
            let rack = t.rack.as_ref().map_or(String::new(), |r| format!("; effects rack {}", rack_words(r)));
            lines.push(format!("Track {} ({}): {}{rack}", t.index + 1, t.instrument, words));
            let field = |f: &Option<Value>| {
                f.as_ref().map_or(Value::Null, |f| {
                    json!({"character": f["character"], "own": f["own"] == true, "axes": f["axes"],
                           "parameters": f.get("parameters").cloned().unwrap_or(json!({}))})
                })
            };
            json!({
                "track": t.index + 1,
                "instrument": t.instrument,
                "muted": t.muted,
                "soloed": t.soloed,
                "attitude": field(&t.attitude),
                "environment": field(&t.environment),
                "plays": words,
                "controls": t.controls.clone().map_or(Value::Null, Value::Object),
                "strip": t.strip.to_json(false),
                "rack": rack_value(t.rack.as_ref()),
            })
        })
        .collect();
    let racks = &session.racks;
    let other_racks = [("drums", racks.drums.as_ref()), ("master", racks.master.as_ref())]
        .into_iter()
        .filter_map(|(name, r)| Some(format!("; {name} rack {}", rack_words(r.filter(|r| !r.units.is_empty())?))))
        .chain(racks.shared.iter().map(|c| {
            let rack = c.rack.as_ref().map_or_else(|| "no effects".to_owned(), rack_words);
            format!("; shared channel {} ({rack}) hears {}", c.name, sends_words(c))
        }))
        .collect::<String>();
    let shared: Vec<Value> = racks
        .shared
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "muted": c.mute,
                "soloed": c.solo,
                "level_db": c.level,
                "pan": c.pan,
                "low_cut_hz": c.low_cut,
                "sends": c.sends,
                "rack": rack_value(c.rack.as_ref()),
            })
        })
        .collect();
    let summary = if files.song.is_none() {
        format!("No song is open in {} (no {SONG}: a new, empty song).", dir.display())
    } else {
        format!(
            "{}. Master: level {:+.1} dB, low {:+.1}, mid {:+.1}, high {:+.1}; room send {:.2}{}{other_racks}.",
            lines.join(". "),
            session.master.level,
            session.master.low,
            session.master.mid,
            session.master.high,
            session.reverb,
            session
                .song_environment
                .as_ref()
                .map_or(String::new(), |e| format!("; song environment {}", e["character"]))
        )
    };
    Ok(Output::new(
        summary,
        json!({
            "folder": dir.display().to_string(),
            "song_open": files.song.is_some(),
            "tracks": list,
            "master": session.master.to_json(true),
            "master_rack": rack_value(racks.master.as_ref()),
            "drums_rack": rack_value(racks.drums.as_ref()),
            "shared": shared,
            "room_send": session.reverb,
            "song_environment": session.song_environment.clone().unwrap_or(Value::Null),
            "output": {"makeup_db": MAKEUP_DB, "limiter_ceiling_dbtp": CEILING_DB},
            "selected_instrument": session.selected,
        }),
    ))
}

/// Who sends to a shared channel, and how much: "track 1 40%, drums 20%".
fn sends_words(channel: &note_core::loop_format::SharedChannel) -> String {
    let words: Vec<String> = channel
        .sends
        .iter()
        .map(|(key, v)| {
            let who = match key.strip_prefix("track").and_then(|n| n.parse::<usize>().ok()) {
                Some(t) => format!("track {}", t + 1),
                None => key.clone(),
            };
            format!("{who} {:.0}%", v * 100.0)
        })
        .collect();
    if words.is_empty() { "nothing".into() } else { words.join(", ") }
}

// ------------------------------------------------- a live track's render

/// What `render_phrase {track}` plays: the definition with the track's
/// fields in place, the controls under the call's own, the worker's
/// post-stage, and what is left out.
pub struct Live {
    pub text: String,
    pub builtin: Option<String>,
    pub folder: Option<PathBuf>,
    pub id: String,
    pub controls: Map<String, Value>,
    pub post: Value,
    pub included: Vec<String>,
    pub not_included: Vec<String>,
    pub state: Value,
}

/// A track's sound laid over `base` (the track's instrument, or the
/// definition the call gives in its place).
pub fn live(
    ctx: &Ctx,
    track: &Track,
    session: &Session,
    base: Option<super::Source>,
    master: bool,
) -> ToolResult<Live> {
    let (mut text, mut builtin, folder, id) = match base {
        Some(src) => (src.text, src.builtin, src.folder, src.id),
        None => {
            let r = ctx.library.resolve(&track.instrument, "track")?;
            let builtin = matches!(r, crate::library::Resolved::Builtin { stock: false, .. }).then(|| track.instrument.clone());
            (r.effective().to_owned(), builtin, r.folder().map(Path::to_path_buf), track.instrument.clone())
        }
    };
    let mut included = vec![format!("track {}'s instrument ({id})", track.index + 1)];
    let mut not_included = Vec::new();
    let mut controls = Map::new();
    let any = track.attitude.is_some() || track.environment.is_some();
    let mut parameters = Map::new();
    for (name, f) in [("attitude", &track.attitude), ("environment", &track.environment)] {
        let Some(f) = f else {
            if any {
                // The live slot runs only the fields the track chose.
                let mut doc: Value = serde_json::from_str(&text).map_err(|e| ToolError::new(e.to_string()))?;
                if doc.as_object_mut().and_then(|o| o.remove(name)).is_some() {
                    builtin = None;
                    included.push(format!("no {name}: the track leaves the instrument's own out, as live"));
                }
                text = serde_json::to_string_pretty(&doc).expect("JSON value");
            }
            continue;
        };
        if f["own"] == true {
            if f["character"].as_str() != Some(id.as_str()) {
                not_included.push(format!(
                    "the track's {name} is {}'s own, not this instrument's: left as the definition has it",
                    f["character"]
                ));
            } else {
                included.push(format!("the instrument's own {name} at the track's axes"));
            }
        } else {
            let cid = f["character"].as_str().unwrap_or_default();
            let (character, _) = ctx.library.character(cid, &format!("track.{name}.character"))?;
            text = apply_character(&text, &character, ApplyMode::Replace)
                .map_err(|e| ToolError::definition(&format!("track.{name}"), &e))?;
            builtin = None;
            included.push(format!("the character {cid} as the {name}, at the track's axes"));
        }
        if let Some([x, y]) = f["axes"].as_array().and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])) {
            controls.insert(name.into(), json!({"x": x, "y": y}));
        }
        if let Some(p) = f["parameters"].as_object() {
            parameters.extend(p.clone());
            if !p.is_empty() {
                included.push(format!("the {name}'s knobs set directly"));
            }
        }
    }
    if !parameters.is_empty() {
        controls.insert("parameters".into(), Value::Object(parameters));
    }
    if let Some(c) = &track.controls {
        controls.insert("macros".into(), Value::Object(c.clone()));
        included.push("the pad and knobs as the track has them".into());
    }
    // The room: an instrument without an environment plays into the song's.
    let has_environment = own_fields(&text).1;
    if !has_environment {
        match &session.song_environment {
            Some(env) => {
                let cid = env["character"].as_str().unwrap_or_default();
                let (character, _) = ctx.library.character(cid, "song.environment")?;
                text = apply_character(&text, &character, ApplyMode::Replace)
                    .map_err(|e| ToolError::definition("song.environment", &e))?;
                builtin = None;
                if let Some([x, y]) = env["axes"].as_array().and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])) {
                    controls.insert("environment".into(), json!({"x": x, "y": y}));
                }
                included.push(format!("the song's environment {cid}"));
                not_included.push("the song's environment is shared by every track live; here it runs on this instrument alone".into());
            }
            None => {
                controls.insert("reverb".into(), json!(session.reverb));
                included.push(format!("the song room at its send ({:.2})", session.reverb));
            }
        }
    }
    // The standard controls: the selected instrument's from the session,
    // a built-in's stashed sound, else the definition's own defaults.
    if session.selected.as_deref() == Some(track.instrument.as_str()) {
        for (k, v) in [("brightness", session.brightness), ("attack", session.attack), ("release", session.release)] {
            if let Some(v) = v {
                controls.insert(k.into(), json!(v));
            }
        }
        included.push("the Tone, attack and release as set now".into());
    } else if let Some(s) = session.stashed.get(&track.instrument) {
        if let Some(hz) = s["brightness"].as_f64() {
            controls.insert("brightness".into(), json!(hz / note_instrument::BRIGHTNESS_HZ));
        }
        for (k, key) in [("attack", "attackMs"), ("release", "releaseMs")] {
            if let Some(ms) = s[key].as_f64() {
                controls.insert(k.into(), json!(ms / 1000.0));
            }
        }
        included.push("the Tone, attack and release this built-in was left at".into());
    } else {
        not_included.push("a Tone, attack or release changed for this instrument while it was not selected (the app keeps those only in memory): its own defaults here".into());
    }
    if track.strip.flat() {
        included.push("the track's strip (flat)".into());
    } else {
        included.push("the track's strip (level, pan, EQ)".into());
        not_included.push("the strip runs after the room here (live, before it): the same for a still strip, a little different in the room's level".into());
    }
    if master {
        included.push("the master strip, the output make-up (+1 dB) and the true-peak limiter (-1 dBTP)".into());
        not_included.push("the limiter is the chain's limiter block at the output's ceiling and release (its look-ahead is 1.5 ms, the output's 1 ms)".into());
    } else {
        not_included.push("the master strip, the output make-up (+1 dB) and the true-peak limiter (pass master: true)".into());
    }
    not_included.push("the other tracks, the drums and recorded audio, which can push the shared limiter".into());
    if track.muted {
        not_included.push("the track is muted in the song: live it is silent".into());
    }
    for c in &session.racks.shared {
        let sent = c.send(note_core::loop_format::RackStrip::Track(track.index));
        if sent > 0.0 {
            not_included.push(format!("what the track sends to the shared channel {} ({:.0}%)", c.name, sent * 100.0));
        }
    }
    // The racks, through the Mixer's own chain code (the worker's
    // post-stage): the track's after its sound, the master's after the
    // master strip.
    let unit_docs = |r: &Rack| rack_units(r).iter().map(format::Unit::document).collect::<Vec<_>>();
    let track_rack = track.rack.as_ref().filter(|r| !r.units.is_empty());
    if let Some(r) = track_rack {
        format::compile_rack(&rack_units(r)).map_err(|e| ToolError::new(format!("track {}'s rack: {e}", track.index + 1)))?;
        included.push(format!("track {}'s effects rack ({})", track.index + 1, rack_words(r)));
        if !has_environment {
            not_included.push("the track's rack runs after the song's room here (live, before it)".into());
        }
        not_included.push("a rack's echo or reverb rings only as long as the render's tail".into());
    }
    let master_rack = session.racks.master.as_ref().filter(|r| !r.units.is_empty());
    match master_rack {
        Some(r) if master => {
            format::compile_rack(&rack_units(r)).map_err(|e| ToolError::new(format!("the master rack: {e}")))?;
            included.push(format!("the master rack ({})", rack_words(r)));
        }
        Some(_) => not_included.push("the master rack (pass master: true)".into()),
        None => {}
    }
    let post = json!({
        "rack": track_rack.map_or(Value::Null, |r| Value::Array(unit_docs(r))),
        "master_rack": match master_rack { Some(r) if master => Value::Array(unit_docs(r)), _ => Value::Null },
        "track": track.strip.job(),
        "master": if master { session.master.job() } else { Value::Null },
        "makeup_db": if master { MAKEUP_DB } else { 0.0 },
        "limiter": if master { json!({"ceiling_db": CEILING_DB, "release": LIMITER_RELEASE}) } else { Value::Null },
    });
    let state = json!({
        "track": track.index + 1,
        "instrument": track.instrument,
        "attitude": track.attitude.clone().unwrap_or(Value::Null),
        "environment": track.environment.clone().unwrap_or(Value::Null),
        "controls": track.controls.clone().map_or(Value::Null, Value::Object),
        "strip": track.strip.to_json(false),
        "rack": rack_value(track.rack.as_ref()),
        "master": if master { session.master.to_json(true) } else { Value::Null },
        "master_rack": if master { rack_value(master_rack) } else { Value::Null },
    });
    Ok(Live {
        text,
        builtin,
        folder,
        id,
        controls,
        post,
        included,
        not_included,
        state,
    })
}

/// A track as `track_state` gives it (get_song_sound's form): the files'
/// track with what the state names replaced.
pub fn track_from_state(base: Option<Track>, state: &Value, index: usize) -> ToolResult<Track> {
    let mut t = base.unwrap_or(Track {
        index,
        instrument: "glass".into(),
        muted: false,
        soloed: false,
        attitude: None,
        environment: None,
        controls: None,
        strip: Strip::FLAT,
        rack: None,
    });
    if let Some(i) = state["instrument"].as_str() {
        if i != t.instrument {
            t.controls = None;
        }
        t.instrument = i.into();
    }
    for (name, slot) in [("attitude", &mut t.attitude), ("environment", &mut t.environment)] {
        match state.get(name) {
            Some(Value::Null) => *slot = None,
            Some(v @ Value::Object(o)) => {
                if !o.get("character").is_some_and(Value::is_string) {
                    return Err(ToolError::arg(&format!("track_state.{name}.character"), "is required (a character id, or the instrument's id with own: true)"));
                }
                *slot = Some(v.clone());
            }
            Some(_) => return Err(ToolError::arg(&format!("track_state.{name}"), "is an object or null")),
            None => {}
        }
    }
    match state.get("rack") {
        Some(Value::Null) => t.rack = None,
        Some(_) => return Err(ToolError::arg("track_state.rack", "is null (render without the track's rack); a rack is edited in the app")),
        None => {}
    }
    match state.get("controls") {
        Some(Value::Object(c)) => t.controls = Some(c.clone()),
        Some(Value::Null) => t.controls = None,
        _ => {}
    }
    if let Some(s) = state.get("strip").filter(|s| s.is_object()) {
        let n = |k: &str, d: f64| s[k].as_f64().unwrap_or(d);
        t.strip = Strip::read(&json!({"level": n("level_db", t.strip.level), "pan": n("pan", t.strip.pan),
            "low": n("low_db", t.strip.low), "mid": n("mid_db", t.strip.mid), "high": n("high_db", t.strip.high)}));
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sound_inspection_uses_the_song_track_count() {
        for n in 1..=TRACKS {
            let mut song = json!({"version":6,"tracks":n,"length":4,"layers":[
                {"track":0,"notes":[{"id":1,"midi":60,"beat":0,"duration":1,"velocity":0.7}]}
            ]});
            if n == note_core::config::LEGACY_TRACKS {
                song["version"] = json!(2);
                song.as_object_mut().unwrap().remove("tracks");
            }
            let files = Files { song: Some(song), settings: None };
            assert_eq!(tracks(&files, &session(&files)).len(), n);
        }
    }
    #[test]
    fn shared_channels_say_who_sends_to_them() {
        let files = Files {
            song: Some(json!({"racks": {"shared": [{"id": 1, "name": "Echo", "sends": {"track0": 0.4, "drums": 0.25}}]}})),
            settings: None,
        };
        let s = session(&files);
        assert_eq!(sends_words(&s.racks.shared[0]), "drums 25%, track 1 40%");
    }
    #[test]
    fn the_files_read_as_the_app_keeps_them() {
        let files = Files {
            song: Some(json!({"tracks": 4, "instruments": ["note-organ", null, "phase-77", "my-reed"],
                "muted": [true, false, false, false],
                "sound": {"tracks": [{"controls": {"instrument": "note-organ", "values": {"pad_x": 0.1}}}, {}, {},
                    {"attitude": {"character": "worn-cassette", "axes": [0.27, 0.35]}}]}})),
            settings: Some(json!({"instrument": "glass", "reverb": 0.3, "brightness": 7400.0,
                "mixer": {"track3": {"level": -8.6, "pan": 0.0, "low": 0.0, "mid": 0.0, "high": 0.0},
                          "master": {"level": 6.0, "low": 0.0, "mid": -3.0, "high": 0.0}}})),
        };
        let s = session(&files);
        assert_eq!(s.master.mid, -3.0);
        assert!((s.brightness.unwrap() - 7400.0 / 8500.0).abs() < 1e-12);
        let t = tracks(&files, &s);
        assert_eq!(t.len(), 4);
        assert_eq!(t[1].instrument, "glass", "an empty slot plays the selection");
        assert!(t[0].muted && t[0].controls.is_some());
        assert_eq!(t[3].strip.level, -8.6);
        assert_eq!(t[3].attitude.as_ref().unwrap()["character"], "worn-cassette");
        let edited = track_from_state(Some(t[3].clone()), &json!({"attitude": null, "strip": {"level_db": 0}}), 3).unwrap();
        assert!(edited.attitude.is_none());
        assert_eq!(edited.strip.level, 0.0);
    }
}
