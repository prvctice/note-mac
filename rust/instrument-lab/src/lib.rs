//! NOTE's instrument lab: offline, silent renders of instrument definitions
//! and the analysis Claude reads instead of listening. The library API is
//! what the desktop MCP instrument tools call in-process; the
//! `render-phrase` binary wraps it for the command line.
//!
//! - [`render_phrase`]: a definition (built-in id or JSON) plays a
//!   [`Phrase`] through the app's engine path ([`render`]) to audio plus a
//!   [`Report`]: loudness, peaks, RMS and centroid over time, per-note onset,
//!   decay and partials, and the definition's cost.
//! - [`compare_to_reference`]: the same analysis of a user's clip and of a
//!   render at the clip's rate, and their differences.
//! - [`list_blocks`]: the format's JSON Schema and block catalog.
//! - [`capture::analyze`]: measure a recording (notes, samples, room, tone,
//!   dynamics, saturation, wow and flutter, noise, stereo) into a report in
//!   three fields, instrument, attitude and environment; with
//!   [`capture::slice_sample`] and [`capture::impulse_response`] for the
//!   files a sampled instrument and a reverb need.
//! - [`audio_file`]: WAV, AIFF/AIFF-C and FLAC reading.
//! - [`render_song`]: the two-track system offline: an instrument
//!   phrase, audio tracks' takes through their sound (attitude and
//!   environment on the input bus) and a song environment, together; with
//!   [`voice::sung_line`], a synthetic singer to put on an audio track.
//!
//! No device is opened; nothing is played through speakers.
pub mod analysis;
pub mod attack;
pub mod audio_file;
pub mod bells;
pub mod capture;
pub mod demo;
pub mod hearing;
pub mod phrase;
pub mod piano;
pub mod piano_app;
pub mod piano_felt;
pub mod piano_fit;
pub mod piano_study;
pub mod render;
pub mod signature;
pub mod voice;
pub mod wav;

pub use phrase::{Note, Phrase};
pub use render::{Definition, Rendered, Song, TrackAudio};
pub use wav::Audio;

use analysis::{NoteAnalysis, HOP_SECONDS};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Where `render_phrase` finds what a render needs.
#[derive(Clone, Debug)]
pub struct Options {
    /// Optional external reference bank for the legacy sampled-piano definitions.
    /// Empty by default unless `NOTE_PIANO_ASSETS` points to a bank.
    pub samples: PathBuf,
    /// The instrument's library folder: chain impulse files and file-zone
    /// samples (a captured instrument's `samples/*.wav`) are named relative
    /// to it. `None` refuses impulse paths and file zones.
    pub folder: Option<PathBuf>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            samples: render::default_samples(),
            folder: None,
        }
    }
}

/// The analysis of one clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub rate: u32,
    pub seconds: f64,
    pub integrated_lufs: Option<f64>,
    pub sample_peak_db: f64,
    pub true_peak_db: f64,
    pub rms_db: Vec<f64>,
    pub centroid_hz: Vec<Option<f64>>,
    pub notes: Vec<(Note, NoteAnalysis)>,
}
/// Analyze a clip that plays `notes` (phrase times). A note's segment runs
/// from its start to the next later onset (or the clip's end): chord notes
/// that start together share one segment, and their partial ratios are each
/// against their own fundamental.
pub fn analyze(audio: &Audio, notes: &[Note]) -> Analysis {
    let rate = f64::from(audio.rate);
    let (l, r) = (&audio.left[..], &audio.right[..]);
    let seconds = audio.seconds();
    let notes = notes
        .iter()
        .map(|note| {
            let end = notes
                .iter()
                .map(|n| n.start)
                .filter(|s| *s > note.start)
                .fold(seconds, f64::min);
            (
                *note,
                analysis::analyze_note(l, r, rate, note.start, end, note.hz()),
            )
        })
        .collect();
    Analysis {
        rate: audio.rate,
        seconds,
        integrated_lufs: analysis::integrated_loudness(l, r, rate),
        sample_peak_db: analysis::sample_peak_db(l, r),
        true_peak_db: analysis::true_peak_db(l, r),
        rms_db: analysis::rms_series(l, r, rate, HOP_SECONDS),
        centroid_hz: analysis::centroid_series(l, r, rate, HOP_SECONDS),
        notes,
    }
}

fn round(x: f64, digits: i32) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    let scale = 10f64.powi(digits);
    json!((x * scale).round() / scale)
}
fn opt(x: Option<f64>, digits: i32) -> Value {
    x.map_or(Value::Null, |x| round(x, digits))
}
impl Analysis {
    pub fn to_json(&self) -> Value {
        json!({
            "rate": self.rate,
            "seconds": round(self.seconds, 3),
            "loudness": {
                "integrated_lufs": opt(self.integrated_lufs, 2),
                "sample_peak_dbfs": round(self.sample_peak_db, 2),
                "true_peak_dbtp": round(self.true_peak_db, 2),
            },
            "rms_db": {
                "hop_seconds": HOP_SECONDS,
                "values": self.rms_db.iter().map(|v| round(v.max(-120.0), 1)).collect::<Vec<_>>(),
            },
            "centroid_hz": {
                "hop_seconds": HOP_SECONDS,
                "values": self.centroid_hz.iter().map(|v| opt(*v, 0)).collect::<Vec<_>>(),
            },
            "notes": self.notes.iter().map(|(note, a)| json!({
                "key": note.key,
                "velocity": note.velocity,
                "start": note.start,
                "duration": note.duration,
                "nominal_hz": round(note.hz(), 2),
                "fundamental": {
                    "hz": opt(a.fundamental_hz, 2),
                    "cents": opt(a.fundamental_cents, 1),
                },
                "onset": a.onset.map_or(Value::Null, |o| json!({
                    "delay_ms": round(o.delay_ms, 1),
                    "attack_ms": round(o.attack_ms, 1),
                    "peak_ms": round(o.peak_ms, 1),
                    "peak_dbfs": round(o.peak_db, 2),
                })),
                "decay": {
                    "drop_20db_ms": opt(a.decay.drop_20_ms, 0),
                    "drop_40db_ms": opt(a.decay.drop_40_ms, 0),
                    "drop_60db_ms": opt(a.decay.drop_60_ms, 0),
                    "t60_ms": opt(a.decay.t60_ms, 0),
                },
                "partials": a.partials.iter().map(|p| json!({
                    "hz": round(p.hz, 2),
                    "ratio": round(p.ratio, 4),
                    "level_dbfs": round(p.level_db, 1),
                    "relative_db": round(p.relative_db, 1),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// What `render_phrase` returns: the audio (phrase time 0 at sample 0) and
/// the report.
#[derive(Clone, Debug)]
pub struct PhraseRender {
    pub audio: Audio,
    pub report: Report,
}
#[derive(Clone, Debug)]
pub struct Report {
    pub id: String,
    pub name: String,
    pub family: note_instrument::Family,
    /// Per-voice cost in budget units, and the budget.
    pub cost: u32,
    pub budget: u32,
    /// The instrument bus the notes played on (custom buses for JSON).
    pub bus: usize,
    pub builtin: bool,
    pub refused_notes: usize,
    pub reverb: f64,
    /// The bus chain (attitude and environment) the render ran, if any.
    pub chain: Option<ChainReport>,
    pub analysis: Analysis,
}
/// What a render's character chain was.
#[derive(Clone, Debug)]
pub struct ChainReport {
    pub cost: u32,
    pub fields: Vec<note_instrument::chain::FieldInfo>,
    /// Every parameter with its value in the render (`ChainControls`).
    pub parameters: Vec<note_instrument::chain::ParameterState>,
}
impl ChainReport {
    pub fn to_json(&self) -> Value {
        json!({
            "cost": {
                "units": self.cost,
                "budget": note_instrument::chain::bus_cost::MAX_BUS,
                "ns_per_bus_sample": round(f64::from(self.cost) * note_instrument::cost::NS_PER_UNIT, 2),
            },
            "fields": self.fields.iter().map(|f| json!({
                "field": f.field.name(),
                "name": f.name,
                "character": f.character,
                "description": f.description,
                "words": f.words,
                "axes": { "x": f.axes[0], "y": f.axes[1] },
            })).collect::<Vec<_>>(),
            "parameters": self.parameters.iter().map(|p| json!({
                "id": p.id,
                "unit": p.unit,
                "min": p.min,
                "max": p.max,
                "default": round(p.default, 6),
                "value": round(p.value, 6),
                "mapped": p.mapped,
                "overridden": p.overridden,
            })).collect::<Vec<_>>(),
        })
    }
}
impl Report {
    pub fn to_json(&self) -> Value {
        json!({
            "definition": {
                "id": self.id,
                "name": self.name,
                "family": format!("{:?}", self.family).to_lowercase(),
                "builtin": self.builtin,
                "cost": {
                    "units": self.cost,
                    "budget": self.budget,
                    "ns_per_voice_sample": round(f64::from(self.cost) * note_instrument::cost::NS_PER_UNIT, 2),
                },
            },
            "render": {
                "engine": if self.builtin {
                    "note_audio_render::Renderer, built-in voice on its bus"
                } else {
                    "note_audio_render::Renderer, custom plan on a custom bus"
                },
                "tap": "recording (after bus processing and room, before the master strip)",
                "bus": self.bus,
                "reverb": self.reverb,
                "refused_notes": self.refused_notes,
            },
            "chain": self.chain.as_ref().map_or(Value::Null, ChainReport::to_json),
            "analysis": self.analysis.to_json(),
        })
    }
}

/// Render `definition` playing `phrase` and analyze it (library form of
/// the MCP tool `render_phrase`).
pub fn render_phrase(
    definition: &Definition,
    phrase: &Phrase,
    options: &Options,
) -> Result<PhraseRender, String> {
    let compiled = definition.compile().map_err(|e| e.to_string())?;
    let rendered = render::render_with(
        definition,
        phrase,
        &options.samples,
        options.folder.as_deref(),
    )?;
    let audio = Audio {
        rate: rendered.rate,
        left: rendered.left,
        right: rendered.right,
    };
    let analysis = analyze(&audio, &phrase.notes);
    let chain = match compiled.chain() {
        Some(c) => {
            let values = render::control_values(&compiled, phrase)?;
            let controls =
                render::chain_controls(&compiled, c, &values, phrase, f64::from(phrase.rate))?;
            Some(ChainReport {
                cost: c.cost(),
                fields: c.fields().to_vec(),
                parameters: controls.describe(c),
            })
        }
        None => None,
    };
    Ok(PhraseRender {
        report: Report {
            id: compiled.id().to_owned(),
            name: compiled.metadata().name.clone(),
            family: compiled.family(),
            cost: compiled.cost(),
            budget: note_instrument::cost::MAX_VOICE,
            bus: rendered.bus,
            builtin: matches!(definition, Definition::Builtin(_)),
            refused_notes: rendered.refused,
            reverb: phrase.controls.reverb,
            chain,
            analysis,
        },
        audio,
    })
}

/// Render a [`Song`] (instrument phrase, audio tracks, song
/// environment) offline and silently; the music from phrase time 0.
pub fn render_song(song: &Song, options: &Options) -> Result<Audio, String> {
    let rendered = render::render_song(song, &options.samples, options.folder.as_deref())?;
    Ok(Audio {
        rate: rendered.rate,
        left: rendered.left,
        right: rendered.right,
    })
}

/// An audio track's sound from shipped character ids, as the desktop's
/// `Host::set_track_sound` builds it: `{"attitude": section?,
/// "environment": section?}` for [`TrackAudio::sound`].
pub fn track_sound(attitude: Option<&str>, environment: Option<&str>) -> Result<Value, String> {
    let mut sound = serde_json::Map::new();
    for (field, id) in [("attitude", attitude), ("environment", environment)] {
        let Some(id) = id else { continue };
        let text = note_instrument::chain::character(id)
            .ok_or_else(|| format!("unknown character '{id}'"))?;
        let character: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if character["field"] != field {
            return Err(format!("'{id}' is not an {field} character"));
        }
        sound.insert(
            field.into(),
            note_instrument::chain::character_section(&character).ok_or("invalid character")?,
        );
    }
    Ok(Value::Object(sound))
}

/// A reference clip against a render.
#[derive(Clone, Debug)]
pub struct Comparison {
    pub reference: Analysis,
    pub render: PhraseRender,
}
/// Analyze `reference` (a clip the caller supplies, playing `phrase`) and a
/// render of `definition` playing `phrase` at the clip's rate (library form
/// of the MCP tool `compare_to_reference`).
pub fn compare_to_reference(
    definition: &Definition,
    phrase: &Phrase,
    reference: &Audio,
    options: &Options,
) -> Result<Comparison, String> {
    let phrase = Phrase {
        rate: reference.rate,
        ..phrase.clone()
    };
    let render = render_phrase(definition, &phrase, options)?;
    Ok(Comparison {
        reference: analyze(reference, &phrase.notes),
        render,
    })
}
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n as f64)
}
fn diff(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? - b?)
}
impl Comparison {
    /// Render minus reference, everywhere both have a value.
    pub fn differences(&self) -> Value {
        let (a, b) = (&self.render.report.analysis, &self.reference);
        let pairs: Vec<(usize, f64, f64)> = a
            .centroid_hz
            .iter()
            .zip(&b.centroid_hz)
            .enumerate()
            .filter_map(|(i, (x, y))| Some((i, (*x)?, (*y)?)))
            .collect();
        let rms: Vec<(f64, f64)> = a
            .rms_db
            .iter()
            .zip(&b.rms_db)
            .filter(|(x, y)| **x > analysis::SILENCE_DB || **y > analysis::SILENCE_DB)
            .map(|(x, y)| (x.max(-120.0), y.max(-120.0)))
            .collect();
        let notes: Vec<Value> = a
            .notes
            .iter()
            .zip(&b.notes)
            .map(|((note, x), (_, y))| {
                let mut unmatched: Vec<_> = x.partials.iter().collect();
                let mut matched = Vec::new();
                let mut missing = Vec::new();
                for p in &y.partials {
                    let best = unmatched
                        .iter()
                        .enumerate()
                        .filter(|(_, q)| (q.ratio - p.ratio).abs() <= 0.03 * p.ratio)
                        .min_by(|(_, q), (_, r)| {
                            (q.ratio - p.ratio).abs().total_cmp(&(r.ratio - p.ratio).abs())
                        })
                        .map(|(i, _)| i);
                    match best {
                        Some(i) => {
                            let q = unmatched.remove(i);
                            matched.push(json!({
                                "reference_ratio": round(p.ratio, 4),
                                "render_ratio": round(q.ratio, 4),
                                "ratio_difference": round(q.ratio - p.ratio, 4),
                                "level_difference_db": round(q.relative_db - p.relative_db, 1),
                            }));
                        }
                        None => missing.push(json!({
                            "ratio": round(p.ratio, 4),
                            "relative_db": round(p.relative_db, 1),
                        })),
                    }
                }
                json!({
                    "key": note.key,
                    "start": note.start,
                    "partials": matched,
                    "missing_in_render": missing,
                    "extra_in_render": unmatched.iter().map(|q| json!({
                        "ratio": round(q.ratio, 4),
                        "relative_db": round(q.relative_db, 1),
                    })).collect::<Vec<_>>(),
                    "fundamental_cents": opt(diff(x.fundamental_cents, y.fundamental_cents), 1),
                    "onset": {
                        "delay_ms": opt(diff(x.onset.map(|o| o.delay_ms), y.onset.map(|o| o.delay_ms)), 1),
                        "attack_ms": opt(diff(x.onset.map(|o| o.attack_ms), y.onset.map(|o| o.attack_ms)), 1),
                        "peak_db": opt(diff(x.onset.map(|o| o.peak_db), y.onset.map(|o| o.peak_db)), 2),
                    },
                    "decay": {
                        "drop_20db_ms": opt(diff(x.decay.drop_20_ms, y.decay.drop_20_ms), 0),
                        "drop_40db_ms": opt(diff(x.decay.drop_40_ms, y.decay.drop_40_ms), 0),
                        "drop_60db_ms": opt(diff(x.decay.drop_60_ms, y.decay.drop_60_ms), 0),
                        "t60_ms": opt(diff(x.decay.t60_ms, y.decay.t60_ms), 0),
                    },
                })
            })
            .collect();
        json!({
            "sign": "render minus reference",
            "loudness": {
                "integrated_lu": opt(diff(a.integrated_lufs, b.integrated_lufs), 2),
                "sample_peak_db": round(a.sample_peak_db - b.sample_peak_db, 2),
                "true_peak_db": round(a.true_peak_db - b.true_peak_db, 2),
            },
            "rms": {
                "mean_abs_db": opt(mean(rms.iter().map(|(x, y)| (x - y).abs())), 2),
            },
            "centroid": {
                "mean_hz": opt(diff(mean(pairs.iter().map(|p| p.1)), mean(pairs.iter().map(|p| p.2))), 0),
                "mean_abs_hz": opt(mean(pairs.iter().map(|p| (p.1 - p.2).abs())), 0),
                "trajectory": pairs.iter().map(|(i, x, y)| json!({
                    "t": round(*i as f64 * HOP_SECONDS, 2),
                    "render_hz": round(*x, 0),
                    "reference_hz": round(*y, 0),
                    "difference_hz": round(x - y, 0),
                })).collect::<Vec<_>>(),
            },
            "notes": notes,
        })
    }
    pub fn to_json(&self) -> Value {
        json!({
            "definition": self.render.report.to_json()["definition"],
            "render": self.render.report.to_json(),
            "reference": self.reference.to_json(),
            "differences": self.differences(),
        })
    }
}

/// The block catalog a definition author (or Claude) builds from: the
/// format's JSON Schema plus the built-ins as worked examples (MCP
/// `list_blocks`).
pub fn list_blocks() -> Value {
    let schema: Value = serde_json::from_str(note_instrument::SCHEMA).expect("bundled schema");
    json!({
        "format": note_instrument::FORMAT,
        "schema": schema,
        "budget_units": note_instrument::cost::MAX_VOICE,
        "ns_per_unit": note_instrument::cost::NS_PER_UNIT,
        "character_format": note_instrument::CHARACTER_FORMAT,
        "character_schema": note_instrument::chain::character_schema(),
        "chain_blocks": note_instrument::chain::CHAIN_TYPES,
        "chain_block_catalog": note_instrument::chain::block_catalog(),
        "bus_budget_units": note_instrument::chain::bus_cost::MAX_BUS,
        "fields": {
            "instrument": "what it is: voice, instrument scope, bus head",
            "attitude": "how it is treated: x clean-worn, y gentle-pushed",
            "environment": "where it lives: x close-far, y small-vast",
        },
        "characters": note_instrument::chain::CHARACTERS.iter().map(|(id, source)| {
            let c = note_instrument::compile_character(source).expect("shipped character");
            json!({
                "id": id,
                "field": c.field.name(),
                "name": c.info().name,
                "description": c.info().description,
                "words": c.info().words,
                "cost": c.chain().cost(),
            })
        }).collect::<Vec<_>>(),
        "builtins": note_instrument::BUNDLED.iter().map(|(id, source)| {
            let compiled = note_instrument::compile(source).expect("bundled definition");
            json!({
                "id": id,
                "name": compiled.metadata().name,
                "family": format!("{:?}", compiled.family()).to_lowercase(),
                "cost": compiled.cost(),
            })
        }).collect::<Vec<_>>(),
    })
}
