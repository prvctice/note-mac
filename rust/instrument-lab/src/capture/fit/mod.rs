//! Capture fitting: from a recording's [`CaptureReport`] to a playable
//! sampled instrument and two characters, fitted in a closed loop.
//!
//! [`fit`] returns a [`CaptureResult`]:
//! - an **instrument**, a `note.instrument/1` sampled definition with file
//!   zones cut from the clean notes ([`instrument`]), with the room either
//!   baked into the samples (an empty environment, so the song's room is
//!   skipped and the room never doubles) or suppressed in them and carried
//!   by the fitted environment ([`RoomMode`]);
//! - an **attitude** character (`note.character/1`): tone edges and head
//!   bump, compression, saturation, tape and noise ([`attitude`]);
//! - an **environment** character: an FDN reverb or the analysis's impulse
//!   response ([`environment`]);
//! - a [`FitReport`]: per quantity the target, the fitted parameter, the
//!   value re-measured after fitting, the error and confidence, and what
//!   could not be reproduced.
//!
//! **The closed loop.** Every stage renders through [`crate::render_phrase`]
//! (the app's engine path) and measures with [`super::analyze`], the same
//! analysis that read the recording, then corrects its parameters by
//! bounded, deterministic steps and renders again, at most
//! [`FitOptions::rounds`] times:
//! - the environment alone on a dry chime ([`room_probe_definition`],
//!   [`room_phrase`]): decay, damping and predelay;
//! - the attitude alone on a dry pluck ([`probe_definition`] unless
//!   [`FitOptions::probe`] names another, [`probe_phrase`]), level-matched
//!   to the recording ahead of its compressor: hiss, the hiss's HF edge,
//!   wow, flutter, hum and crackle;
//! - the instrument by replaying the recording's own notes
//!   ([`instrument::replay`]) on the fitted definition: zone levels and,
//!   with a dry room, the environment.
//!
//! Only quantities the analysis reads alike on any material are iterated;
//! the compressor, the drive and the reverb's mix are set from their
//! readings by their laws (chasing a probe's reading moved them away from
//! the known answers), and their re-measured values are reported.
//!
//! No randomness: the same recording and options give the same bytes.
pub mod attitude;
pub mod environment;
mod fades;
pub mod instrument;
pub mod library;
pub mod report;

pub use report::{Entry, FitReport, Round, Status};

use super::{analyze, room, CaptureReport, Issue, Options as AnalysisOptions};
use crate::phrase::{Controls, Note, Phrase};
use crate::{render_phrase, Audio, Definition, Options as LabOptions};
use note_instrument::chain::{compile_character_value, Field};
use note_instrument::library::character_id;
use note_instrument::{apply_character, ApplyMode};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// How the recording's room is handled in the instrument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomMode {
    /// Baked when the take is reverberant or its room could not be
    /// measured (nothing doubles); the song's room when the take is
    /// measured dry (RT60 under 0.3 s).
    Auto,
    /// The room stays in the samples; the definition's environment is
    /// empty, so it skips the song's room.
    Baked,
    /// The late reverberation is suppressed in the samples and the fitted
    /// environment carries the room.
    Dry,
}
/// Which reverb the environment character uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbKind {
    /// The FDN reverb, its axes mapped (cheaper, 21 bus units).
    Algorithmic,
    /// Convolution with the analysis's impulse response (`room-ir.wav`).
    Impulse,
}

#[derive(Clone, Debug)]
pub struct FitOptions {
    pub room: RoomMode,
    pub reverb: ReverbKind,
    /// Closed-loop correction rounds per stage (renders: rounds + 1).
    pub rounds: usize,
    /// Optional external bank for a custom probe that uses legacy piano samples.
    pub samples: PathBuf,
    /// The attitude probe definition's JSON; `None` uses the synthesized pluck.
    pub probe: Option<String>,
    /// The instrument's id (a-z, 0-9, _ and -, starting with a letter) and
    /// name.
    pub id: String,
    pub name: String,
    /// Where the loop writes the zones while it renders (a fresh folder in
    /// the temporary directory when `None`; removed afterwards).
    pub scratch: Option<PathBuf>,
    /// The analysis options (for the report `capture_character` makes).
    pub analysis: AnalysisOptions,
}
impl Default for FitOptions {
    fn default() -> Self {
        Self {
            room: RoomMode::Auto,
            reverb: ReverbKind::Algorithmic,
            rounds: 3,
            samples: crate::render::default_samples(),
            probe: None,
            id: "captured".into(),
            name: "Captured instrument".into(),
            scratch: None,
            analysis: AnalysisOptions::default(),
        }
    }
}

/// Everything a capture produces.
#[derive(Clone, Debug)]
pub struct CaptureResult {
    pub id: String,
    /// The analysis the fit started from.
    pub analysis: CaptureReport,
    /// The sampled definition (`None` without clean notes).
    pub definition: Option<Value>,
    pub instrument: Option<instrument::Instrument>,
    /// The two `note.character/1` documents.
    pub attitude: Value,
    pub environment: Value,
    /// `room-ir.wav` (rate, channels) for an impulse environment.
    pub impulse: Option<(u32, Vec<Vec<f32>>)>,
    pub fit: FitReport,
}

// ---------------------------------------------------------------- helpers

/// `x` within `lo..=hi` (NaN gives `lo`).
pub fn clampf(x: f64, lo: f64, hi: f64) -> f64 {
    if x.is_nan() {
        lo
    } else {
        x.max(lo).min(hi)
    }
}
/// A number for a document: six decimals, no negative zero, shortest form.
pub fn fmt(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r}")
}

/// Each correction moves this fraction of the way (a dB error times STEP,
/// a ratio to the power STEP): blocks interact (a longer decay also lowers
/// the direct-to-reverb ratio), and partial steps do not overshoot.
pub const STEP: f64 = 0.7;
/// How far a round is from done: the sum of each error over its tolerance
/// (each capped at 10). The loop keeps the best round it rendered.
pub fn score(corrections: &[Correction]) -> f64 {
    corrections
        .iter()
        .map(|c| (c.error.abs() / c.tolerance).min(10.0))
        .sum()
}

/// A quantity's error after a round, and the error that ends the loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    pub quantity: String,
    /// dB, percent (ratios) or the quantity's unit.
    pub error: f64,
    pub tolerance: f64,
}
impl Correction {
    pub fn db(q: &str, e: f64) -> Self {
        Self {
            quantity: q.into(),
            error: e,
            tolerance: 1.0,
        }
    }
    /// A ratio measured / target, as a percent error.
    pub fn ratio(q: &str, r: f64) -> Self {
        Self {
            quantity: q.into(),
            error: 100.0 * (r - 1.0),
            tolerance: 6.0,
        }
    }
    pub fn plain(q: &str, e: f64) -> Self {
        Self {
            quantity: q.into(),
            error: e,
            tolerance: if q.starts_with("predelay") {
                0.004
            } else {
                0.1
            },
        }
    }
    pub fn done(&self) -> bool {
        self.error.abs() <= self.tolerance
    }
}

static SCRATCH: AtomicU64 = AtomicU64::new(0);
struct Scratch {
    dir: PathBuf,
    owned: bool,
}
impl Scratch {
    fn new(given: Option<&Path>) -> Result<Self, String> {
        let (dir, owned) = match given {
            Some(d) => (d.to_path_buf(), false),
            None => (
                std::env::temp_dir().join(format!(
                    "note-fit-{}-{}",
                    std::process::id(),
                    SCRATCH.fetch_add(1, Ordering::Relaxed)
                )),
                true,
            ),
        };
        std::fs::create_dir_all(dir.join("samples"))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self { dir, owned })
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.owned {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn note(key: f64, velocity: f64, start: f64, duration: f64) -> Note {
    Note {
        key,
        velocity,
        start,
        duration,
    }
}
fn phrase(notes: Vec<Note>, tail: f64) -> Phrase {
    Phrase {
        rate: 48000,
        tail,
        notes,
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    }
}
/// The attitude's probe (unless [`FitOptions::probe`] names another): a
/// dry modal "pluck" made for the analysis. A fundamental with weak
/// harmonics (-40 to -52 dB) that all decay at one rate, so a held note's
/// decay is a straight line (what the compression and saturation analyses
/// read) and its pitch track is clean (wow and flutter). A 10 ms release.
/// The bus head keeps its preset compressor under its threshold; the trim
/// sets the level.
pub fn probe_definition() -> Value {
    let modes: Vec<Value> = [(1.0, 1.0), (2.0, 0.01), (3.0, 0.005), (4.0, 0.0025)]
        .iter()
        .map(
            |(ratio, level)| json!({"ratio": ratio, "level": level, "attack": 0.002, "decay": 2.5}),
        )
        .collect();
    probe_with(
        modes,
        "Fit probe",
        "The capture fit's probe: a dry pluck with straight decays.",
    )
}
/// The room's probe: a dry "chime" of ten sustained modes a quarter-decade
/// apart from about 100 Hz to 7 kHz, so every octave band from 125 Hz to
/// 8 kHz has a tone to stop sharply (10 ms) and the room's decay is read in
/// each (an interrupted-tone method). It reads RT60 within 3 % from 0.4 to
/// 4 s.
pub fn room_probe_definition() -> Value {
    let modes: Vec<Value> = [1.0, 1.59, 2.52, 4.0, 6.35, 10.08, 16.0, 25.4, 40.3, 64.0]
        .iter()
        .map(|ratio| json!({"ratio": ratio, "level": 0.3, "attack": 0.001, "decay": 20}))
        .collect();
    let mut d = probe_with(
        modes,
        "Room probe",
        "The capture fit's room probe: a dry chime stopped sharply.",
    );
    d["voice"]["sources"][0]["drop_above"] = json!({"fraction_of_sr": 0.45, "at_limit": "drop"});
    d
}
fn probe_with(modes: Vec<Value>, name: &str, description: &str) -> Value {
    json!({
        "format": "note.instrument/1", "id": "fit-probe", "version": 1, "name": name,
        "gm_program": 25, "tags": ["probe"], "license": "NOTE",
        "description": description,
        "voice": {
            "velocity": {"min": 0.01, "max": 1},
            "sources": [{"type": "modal", "waveform": "sine",
                         "drop_above": {"fraction_of_sr": 0.42, "at_limit": "drop"},
                         "if_empty": "reject", "modes": modes}],
            "chain": [{"type": "lowpass", "q": 0.707, "cutoff": "0.45 * sr"}],
            "envelope": {"curve": "linear", "level": "0.9 * pow(10, (v - 1) * 2)"},
            "ends": "release"
        },
        "controls": {"shown": ["release"], "attack": {"seconds": 0.002},
                     "release": {"seconds": 0.01, "inverse": "heard"}},
        "bus": [{"type": "gain", "value": 0.1}, {"type": "compressor", "preset": "suite"},
                {"type": "trim", "balance_db": 24, "gain": 1.5}]
    })
}
/// What the attitude's probe plays: three held notes at three levels
/// (decays for the compressor and saturation, 3 s holds for wow and
/// flutter), then four short notes stopped sharply, each followed by `gap`
/// seconds (1.4 s with tape hiss, which follows the music for 1.5 s, so it
/// never fades out of the gaps the noise floor is read in).
pub fn probe_phrase(gap: f64) -> Phrase {
    let mut notes = vec![
        note(47.0, 1.0, 0.4, 3.0),
        note(54.0, 0.8, 3.9, 3.0),
        note(59.0, 0.65, 7.4, 3.0),
    ];
    let mut t = 10.9;
    for (k, v) in [(62.0, 0.95), (69.0, 0.75), (66.0, 0.9), (71.0, 0.6)] {
        notes.push(note(k, v, t, 0.5));
        t += 0.5 + gap;
    }
    phrase(notes, gap)
}
/// What the room's probe plays: four chimes of 0.5 s stopped sharply, each
/// followed by `gap` seconds for the room to ring out.
pub fn room_phrase(gap: f64) -> Phrase {
    let mut notes = Vec::new();
    let mut t = 0.5;
    for (k, v) in [(43.0, 0.9), (45.0, 0.8), (47.0, 0.95), (44.0, 0.85)] {
        notes.push(note(k, v, t, 0.5));
        t += 0.5 + gap;
    }
    phrase(notes, gap)
}
/// The room-probe gap: long enough for the room's decay (1.3 RT60 + 0.5 s,
/// 1.5-6 s), but 1.4 s when the attitude has tape hiss, so the hiss never
/// fades out of the gaps the noise floor is measured in.
pub fn probe_gap(rt60: f64, hiss: bool) -> f64 {
    if hiss {
        1.4
    } else {
        clampf(1.3 * rt60 + 0.5, 1.5, 6.0)
    }
}

/// An axis position for a document: two decimals within 0..1 (the chain's
/// expressions are written around this same value).
fn axis(v: f64) -> f64 {
    clampf((v * 100.0).round() / 100.0, 0.0, 1.0)
}
/// A character document for one field.
fn character(
    field: &str,
    id: &str,
    name: &str,
    description: &str,
    words: &[String],
    axes: [f64; 2],
    chain: Value,
) -> Value {
    json!({
        "format": note_instrument::CHARACTER_FORMAT,
        "field": field,
        "id": id,
        "name": name,
        "description": description,
        "words": words,
        "axes": {"x": axes[0], "y": axes[1]},
        "chain": chain,
    })
}
/// The analysis's words that a field accepts (1-24 lowercase characters, at
/// most eight), else `fallback`.
fn words(list: &[&str], fallback: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in list {
        let ok = !w.is_empty()
            && w.len() <= 24
            && w.chars()
                .all(|c| c.is_lowercase() || c == '-' || c == ' ' || c.is_ascii_digit());
        if ok && !out.iter().any(|x| x == w) && out.len() < 7 {
            out.push((*w).to_string());
        }
    }
    if !out.iter().any(|w| w == "captured") {
        out.push("captured".into());
    }
    if out.len() == 1 && !fallback.is_empty() {
        out.insert(0, fallback.into());
    }
    out
}
/// At most 280 characters, cut at a word.
fn short(text: &str) -> String {
    if text.chars().count() <= 280 {
        return text.to_string();
    }
    let mut out = String::new();
    for word in text.split(' ') {
        if out.chars().count() + word.chars().count() + 2 > 279 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.push('…');
    out
}
/// The capture's id: a valid instrument id is kept as it is; anything else
/// is lowercased, other characters become '-', a leading non-letter gets a
/// 'c', and it is cut to the id rule's 64 characters (the MCP server's).
pub fn id_part(id: &str) -> String {
    if note_instrument::set::valid_id(id) {
        return id.to_owned();
    }
    let s: String = id
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let s = if s.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        s
    } else {
        format!("c{s}")
    };
    s.chars().take(64).collect()
}

fn probe_json(options: &FitOptions) -> String {
    match &options.probe {
        Some(json) => json.clone(),
        None => probe_definition().to_string(),
    }
}
fn probe_name(options: &FitOptions) -> String {
    match &options.probe {
        None => "the fit's probes (a pluck for the attitude, a chime for the room)".into(),
        Some(json) => serde_json::from_str::<Value>(json)
            .ok()
            .and_then(|v| v["name"].as_str().map(|s| format!("'{s}'")))
            .unwrap_or_else(|| "the probe definition".into()),
    }
}
/// The definition with its bus trim moved by `db` (the balance within
/// -24..24 dB, the rest in the trim's gain up to 4).
fn retrim(definition: &str, db: f64) -> Result<String, String> {
    let mut v: Value = serde_json::from_str(definition).map_err(|e| e.to_string())?;
    let bus = v["bus"].as_array_mut().ok_or("the probe has no bus")?;
    let trim = bus
        .iter_mut()
        .find(|b| b["type"] == "trim")
        .ok_or("the probe's bus has no trim")?;
    let total = trim["balance_db"].as_f64().unwrap_or(0.0)
        + 20.0 * trim["gain"].as_f64().unwrap_or(1.0).log10()
        + db;
    let total = clampf(total, -24.0, 36.0);
    let balance = total.min(24.0);
    trim["balance_db"] = json!((balance * 1000.0).round() / 1000.0);
    trim["gain"] = json!(((10f64.powf((total - balance) / 20.0)) * 1e6).round() / 1e6);
    Ok(v.to_string())
}

/// Render `definition` playing `phrase` and analyze the result.
fn measure_render(
    definition: &str,
    phrase: &Phrase,
    options: &FitOptions,
    folder: Option<&Path>,
) -> Result<CaptureReport, String> {
    let lab = LabOptions {
        samples: options.samples.clone(),
        folder: folder.map(Path::to_path_buf),
    };
    let render = render_phrase(&Definition::Json(definition.to_string()), phrase, &lab)?;
    if render.report.refused_notes > 0 {
        return Err(format!(
            "the renderer refused {} notes",
            render.report.refused_notes
        ));
    }
    Ok(analyze(&render.audio, &options.analysis))
}

/// A definition with `section` as its field (an empty chain keeps the
/// field present and silent).
fn with_section(definition: &str, field: &str, section: Value) -> Result<String, String> {
    let mut v: Value = serde_json::from_str(definition).map_err(|e| e.to_string())?;
    v[field] = section;
    Ok(v.to_string())
}

// ------------------------------------------------------------- the stages

struct AttitudeFit {
    params: attitude::Params,
    targets: attitude::Measure,
}
struct EnvironmentFit {
    params: environment::Params,
    targets: environment::Targets,
    target_measure: environment::Measure,
}
fn ir_audio(spec: &room::IrSpec, rate: u32) -> Vec<Vec<f32>> {
    super::impulse_response(spec, rate)
}
fn write_ir(dir: &Path, spec: &room::IrSpec, rate: u32) -> Result<(), String> {
    let ch = ir_audio(spec, rate);
    let refs: Vec<&[f32]> = ch.iter().map(Vec::as_slice).collect();
    std::fs::write(
        dir.join(IR_FILE),
        crate::wav::encode_f32_channels(rate, &refs),
    )
    .map_err(|e| format!("{IR_FILE}: {e}"))
}
/// The environment's impulse response file, in the instrument's folder.
pub const IR_FILE: &str = "room-ir.wav";

/// The starting environment.
fn initial_environment(
    report: &CaptureReport,
    options: &FitOptions,
    targets: &environment::Targets,
    m: &environment::Measure,
) -> environment::Params {
    match options.reverb {
        ReverbKind::Algorithmic => environment::Params::Fdn(environment::initial_fdn(targets, m)),
        ReverbKind::Impulse => {
            let mut spec = report
                .environment
                .impulse_response
                .clone()
                .unwrap_or(room::IrSpec {
                    rt60: [targets.rt60; 7],
                    drr_db: [targets.drr_db; 7],
                    predelay: targets.predelay,
                    stereo_correlation: None,
                    seed: options.analysis.ir_seed,
                });
            // A band measured only as a note's own decay (an upper bound)
            // rings no longer than the fitted mid.
            for b in 0..7 {
                if m.bands[b].is_none() {
                    spec.rt60[b] = spec.rt60[b].min(targets.rt60 * 1.2);
                }
            }
            // The bands keep their balance; the level is the targets'
            // ratio (blended toward the default by its confidence), which
            // sets the mix.
            let shift = targets.drr_db - spec.drr();
            for d in spec.drr_db.iter_mut() {
                *d += shift;
            }
            environment::Params::Impulse(spec)
        }
    }
}

/// One closed loop: render the parameters, measure, correct; at most
/// `rounds` corrections; the best round (the smallest sum of errors over
/// tolerances) is kept with its measurement.
fn closed_loop<P: Clone, M: Clone>(
    stage: &'static str,
    rounds: usize,
    mut params: P,
    fit: &mut FitReport,
    mut render: impl FnMut(&P) -> Result<CaptureReport, String>,
    measure: impl Fn(&CaptureReport) -> M,
    update: impl Fn(&mut P, &M) -> Vec<Correction>,
) -> Result<(P, M), String> {
    let mut best: Option<(f64, P, M)> = None;
    for round in 0..=rounds {
        let m = measure(&render(&params)?);
        let rendered = params.clone();
        let corrections = update(&mut params, &m);
        fit.rounds.push(Round {
            stage,
            round,
            errors: corrections
                .iter()
                .map(|c| (c.quantity.clone(), c.error))
                .collect(),
        });
        let s = score(&corrections);
        if best.as_ref().is_none_or(|b| s < b.0) {
            best = Some((s, rendered, m));
        }
        if corrections.iter().all(Correction::done) {
            break;
        }
    }
    let (_, p, m) = best.expect("one round");
    Ok((p, m))
}

/// The characters' closed loops:
/// - the environment first, alone on the room's probe (a chime stopped
///   sharply, [`room_probe_definition`]);
/// - then the attitude, dry, on the attitude's probe ([`probe_definition`]),
///   level-matched to the recording's level ahead of its compressor (the
///   static curve undone above the threshold).
#[allow(clippy::type_complexity)]
fn fit_characters(
    report: &CaptureReport,
    options: &FitOptions,
    att_doc: &dyn Fn(&attitude::Params) -> Value,
    env_doc: &dyn Fn(&environment::Params) -> Value,
    scratch: &Scratch,
    fit: &mut FitReport,
) -> Result<
    (
        AttitudeFit,
        EnvironmentFit,
        (Option<attitude::Measure>, Option<environment::Measure>),
    ),
    String,
> {
    let att_targets = attitude::measure(report);
    let att = attitude::initial(&att_targets, &mut fit.could_not);
    let env_measure = environment::measure(report);
    let env_targets = environment::targets(&env_measure, &mut fit.could_not);
    let env = initial_environment(report, options, &env_targets, &env_measure);
    let lab = LabOptions {
        samples: options.samples.clone(),
        folder: Some(scratch.dir.clone()),
    };

    // Environment.
    let (env, env_measured) = if !env_targets.measured {
        (env, None)
    } else {
        let phrase = room_phrase(probe_gap(env_targets.rt60, false));
        let probe = room_probe_definition().to_string();
        let (p, m) = closed_loop(
            "environment",
            options.rounds,
            env,
            fit,
            |p| {
                if let environment::Params::Impulse(spec) = p {
                    write_ir(&scratch.dir, spec, 48000)?;
                }
                let def = apply_character(&probe, &env_doc(p).to_string(), ApplyMode::Replace)
                    .map_err(|e| format!("environment probe: {e}"))?;
                measure_render(&def, &phrase, options, Some(&scratch.dir))
            },
            environment::measure,
            |p, m| environment::update(p, &env_targets, m),
        )?;
        (p, Some(m))
    };
    // Attitude.
    let att_empty = attitude::chain(&att, 0.5, 0.5)
        .as_array()
        .is_none_or(|a| a.is_empty());
    let (att, att_measured) = if att_empty {
        (att, None)
    } else {
        let hiss = att.tape.is_some() && att_targets.hiss_db.is_some();
        let phrase = probe_phrase(probe_gap(0.0, hiss).min(1.4));
        let dry = with_section(&probe_json(options), "environment", json!({"chain": []}))?;
        let r = render_phrase(&Definition::Json(dry.clone()), &phrase, &lab)?;
        let peak = r
            .audio
            .left
            .iter()
            .chain(&r.audio.right)
            .fold(0f32, |m, v| m.max(v.abs()));
        let out = report.attitude.dynamics.peak_db;
        let target = match att_targets.compression {
            Some((t, ratio, _, _)) if out > t => t + (out - t) * ratio,
            _ => out,
        };
        let probe = retrim(
            &dry,
            clampf(target, -40.0, -0.5) - 20.0 * f64::from(peak).max(1e-9).log10(),
        )?;
        let (p, m) = closed_loop(
            "attitude",
            options.rounds,
            att,
            fit,
            |p| {
                let def = apply_character(&probe, &att_doc(p).to_string(), ApplyMode::Replace)
                    .map_err(|e| format!("attitude probe: {e}"))?;
                // Dry: in a room the probe's pitch track wanders with the
                // reverb's modulation, and wow and flutter stop converging.
                measure_render(&def, &phrase, options, None)
            },
            attitude::measure,
            |p, m| attitude::update(p, &att_targets, m),
        )?;
        (p, Some(m))
    };

    Ok((
        AttitudeFit {
            params: att,
            targets: att_targets,
        },
        EnvironmentFit {
            params: env,
            targets: env_targets,
            target_measure: env_measure,
        },
        (att_measured, env_measured),
    ))
}

/// Fit an instrument and two characters to a recording (see the module
/// documentation). `audio` is the recording `report` was made from.
pub fn fit(
    report: &CaptureReport,
    audio: &Audio,
    options: &FitOptions,
) -> Result<CaptureResult, String> {
    fit_inner(report, audio, options, true)
}

/// A character from any recording (a strum or a mix still has one): its
/// attitude and environment documents and the fit report. The report says
/// what the instrument could not give.
pub fn capture_character(
    audio: &Audio,
    options: &FitOptions,
) -> Result<(Value, Value, FitReport), String> {
    let report = analyze(audio, &options.analysis);
    let result = fit_character(&report, audio, options)?;
    Ok((result.attitude, result.environment, result.fit))
}
/// [`capture_character`] from a report, as a full result (an impulse
/// room's response included) for the library writer.
pub fn fit_character(
    report: &CaptureReport,
    audio: &Audio,
    options: &FitOptions,
) -> Result<CaptureResult, String> {
    fit_inner(report, audio, options, false)
}

fn fit_inner(
    report: &CaptureReport,
    audio: &Audio,
    options: &FitOptions,
    with_instrument: bool,
) -> Result<CaptureResult, String> {
    let id = id_part(&options.id);
    let mut fit = FitReport {
        probe: probe_name(options),
        room: "baked",
        ..FitReport::default()
    };
    attitude::limits(report, &mut fit.could_not);
    let scratch = Scratch::new(options.scratch.as_deref())?;

    // Attitude.
    let a = &report.attitude;
    let att_words = words(&a.words, "clean");
    let att_axes = [axis(a.clean_worn.value), axis(a.gentle_pushed.value)];
    let att_doc = |p: &attitude::Params| {
        character(
            "attitude",
            &character_id(&id, Field::Attitude),
            &format!("{} attitude", options.name),
            &short(&a.description),
            &att_words,
            att_axes,
            attitude::chain(p, att_axes[0], att_axes[1]),
        )
    };
    let e = &report.environment;
    let env_words = words(&e.words, "room");
    let env_axes = [axis(e.close_far.value), axis(e.small_vast.value)];
    let env_doc = |p: &environment::Params| {
        character(
            "environment",
            &character_id(&id, Field::Environment),
            &format!("{} room", options.name),
            &short(&e.description),
            &env_words,
            env_axes,
            environment::chain(p, env_axes[0], env_axes[1], IR_FILE),
        )
    };
    let (att, env, measured) =
        fit_characters(report, options, &att_doc, &env_doc, &scratch, &mut fit)?;
    fit.entries.extend(attitude::entries(
        &att.params,
        &att.targets,
        measured.0.as_ref(),
        &fit.probe,
    ));
    let attitude_doc = att_doc(&att.params);
    fit.entries.extend(environment::entries(
        &env.params,
        &env.targets,
        &env.target_measure,
        measured.1.as_ref(),
        &fit.probe,
    ));
    let environment_doc = env_doc(&env.params);
    let impulse = match &env.params {
        environment::Params::Impulse(spec) => Some((audio.rate, ir_audio(spec, audio.rate))),
        environment::Params::Fdn(_) => None,
    };
    for (what, doc) in [
        ("attitude", &attitude_doc),
        ("environment", &environment_doc),
    ] {
        compile_character_value(doc).map_err(|e| format!("the fitted {what} is invalid: {e}"))?;
    }

    // Instrument.
    let (definition, inst) = if with_instrument {
        fit_instrument(
            report,
            audio,
            options,
            &id,
            &att,
            &env,
            &environment_doc,
            &scratch,
            &mut fit,
        )?
    } else {
        fit.room = "none";
        fit.could_not.push(Issue::new(
            "instrument",
            match report.instrument.kind {
                "single_notes" | "monophonic_voice" => {
                    "character only: the instrument was not captured (use fit for one)"
                }
                "none" => "no notes were found, so there is no instrument; the character stands alone",
                _ => "a strum, chords or a mix: the notes overlap, so there are no clean samples and no instrument; the character stands alone",
            },
        ));
        (None, None)
    };
    if with_instrument && definition.is_none() {
        fit.room = "none";
    }
    Ok(CaptureResult {
        id,
        analysis: report.clone(),
        definition,
        instrument: inst,
        attitude: attitude_doc,
        environment: environment_doc,
        impulse,
        fit,
    })
}

#[allow(clippy::too_many_arguments)]
fn fit_instrument(
    report: &CaptureReport,
    audio: &Audio,
    options: &FitOptions,
    id: &str,
    att: &AttitudeFit,
    env: &EnvironmentFit,
    environment_doc: &Value,
    scratch: &Scratch,
    fit: &mut FitReport,
) -> Result<(Option<Value>, Option<instrument::Instrument>), String> {
    // A take the analysis calls strums or chords overall: the odd event
    // that reads as a single note there is a misread chord, not a sample.
    if matches!(report.instrument.kind, "strum" | "chords") {
        let singles = report
            .instrument
            .notes
            .iter()
            .filter(|n| n.region.is_some())
            .count();
        fit.could_not.push(Issue::new(
            "instrument",
            format!(
                "a strum or chords: the notes overlap, so there are no clean samples and no instrument; the characters stand alone{}",
                if singles > 0 {
                    format!(" ({singles} event{} that read as single notes are not trusted in a strummed take)", if singles == 1 { "" } else { "s" })
                } else {
                    String::new()
                }
            ),
        ));
        return Ok((None, None));
    }
    let mut zones = instrument::layout(report, &mut fit.warnings, &mut fit.could_not);
    if zones.is_empty() {
        fit.could_not.push(Issue::new(
            "instrument",
            if report.instrument.notes.is_empty() {
                "no notes were found, so there is no instrument"
            } else {
                "no note is clean enough for a sample (overlapping notes, or no clear pitch), so there is no instrument; the characters stand alone"
            },
        ));
        return Ok((None, None));
    }
    let room = &report.environment.room;
    let measured_rt = env.target_measure.rt60;
    let mode = match options.room {
        RoomMode::Auto => match measured_rt {
            Some(rt) if rt < 0.3 => "song",
            _ => "baked",
        },
        RoomMode::Baked => "baked",
        RoomMode::Dry => "dry",
    };
    fit.room = mode;
    if measured_rt.is_none() {
        fit.could_not.push(Issue::new(
            "instrument.room",
            "the room was not measured: the samples keep whatever room they hold, and the instrument skips the song's room so nothing doubles",
        ));
    }
    // The samples.
    let stereo = report.source.stereo;
    let rt60_bands: [f64; 7] = std::array::from_fn(|b| {
        env.target_measure.bands[b]
            .or(env.target_measure.caps[b].map(|c| c.min(env.targets.rt60 * 1.2)))
            .unwrap_or(env.targets.rt60)
    });
    for (index, z) in zones.iter_mut().enumerate() {
        let n = &report.instrument.notes[z.note];
        let region = n.region.as_ref().unwrap();
        z.audio = if mode == "dry" {
            // An isolated edge is not a reference for a separately rebuilt room.
            let cut = super::slice_sample(audio, region, stereo);
            instrument::dereverb(&cut, f64::from(audio.rate), &rt60_bands, 18.0)
        } else if options.rounds > 0 {
            fades::refine(audio, region, stereo, index, &mut fit.sample_fades)
        } else {
            super::slice_sample(audio, region, stereo)
        };
    }
    // A second opinion on each zone's tuning: the lab's fundamental
    // estimate (the strongest partial within a semitone of the root)
    // against the capture analysis's pitch, which set the zone's cents.
    for z in &zones {
        let (l, r) = (&z.audio[0], z.audio.get(1).unwrap_or(&z.audio[0]));
        let hz = 440.0 * 2f64.powf((f64::from(z.root_key) - 69.0) / 12.0);
        let seconds = l.len() as f64 / f64::from(audio.rate);
        let lab = crate::analysis::analyze_note(l, r, f64::from(audio.rate), 0.0, seconds, hz);
        if let Some(c) = lab.fundamental_cents {
            if (c - z.cents).abs() > 5.0 {
                fit.warnings.push(format!(
                    "{} tuning uncertain: the capture analysis reads the sample {:+.1} cents, the lab's fundamental {:+.1}; the zone is tuned by the first",
                    super::dsp::note_name(i32::from(z.root_key)),
                    z.cents,
                    c
                ));
            }
        }
    }
    if mode == "dry" {
        fit.could_not.push(Issue::new(
            "instrument.dry",
            "the dry samples are an estimate: late reverberation is suppressed (by up to 18 dB) but the early reflections stay in them",
        ));
    }
    let release = instrument::release_for(
        room.rt60.filter(|_| !room.rt60_upper_bound),
        mode == "baked",
    );
    let mut inst = instrument::Instrument {
        zones,
        release,
        trim_db: 20.0 * (1.0 / instrument::HEAD_GAIN).log10() + note_instrument::HEADROOM_DB,
        rate: audio.rate,
    };
    // The definition's own attitude: the recording's floor (hiss, hum,
    // crackle), so the gaps between notes are not digitally silent.
    let t = &att.targets;
    let mut floor = if t.hiss_db.is_some() || t.hum.is_some() || t.crackle.is_some() {
        let f = att.params.floor.clone().unwrap_or_default();
        Some(attitude::Floor {
            hiss_db: t.hiss_db.map_or(-120.0, |h| clampf(h, -120.0, -30.0)),
            hiss_tone: t
                .hiss_edge
                .map_or(f.hiss_tone.max(500.0), |e| clampf(e, 500.0, 20000.0)),
            hum_db: if t.hum.is_some() { f.hum_db } else { -120.0 },
            hum_hz: if t.hum.is_some() { f.hum_hz } else { 60.0 },
            hum_harmonics: if t.hum.is_some() {
                f.hum_harmonics
            } else {
                0.3
            },
            crackle: if t.crackle.is_some() { f.crackle } else { 0.0 },
            crackle_db: if t.crackle.is_some() {
                f.crackle_db
            } else {
                -30.0
            },
        })
    } else {
        None
    };
    let mut env_params = env.params.clone();
    let env_section = |p: &environment::Params| -> Option<Value> {
        match mode {
            "baked" => Some(json!({
                "name": "Baked in",
                "description": "The recording's room is in the samples; this empty environment keeps the song's room off it.",
                "words": ["baked", "recorded room"],
                "chain": [],
            })),
            "dry" => {
                let mut section = environment_doc.clone();
                let obj = section.as_object_mut().unwrap();
                for k in ["format", "field", "id"] {
                    obj.remove(k);
                }
                obj.insert("character".into(), environment_doc["id"].clone());
                obj.insert(
                    "chain".into(),
                    environment::chain(
                        p,
                        env_doc_axis(environment_doc, "x"),
                        env_doc_axis(environment_doc, "y"),
                        IR_FILE,
                    ),
                );
                Some(section)
            }
            _ => None,
        }
    };
    let a = &report.attitude;
    let floor_words = words(&a.words, "recorded");
    let description = instrument::describe(report, &inst);
    let build = |inst: &instrument::Instrument,
                 floor: Option<&attitude::Floor>,
                 follow: f64,
                 p: &environment::Params| {
        instrument::definition(
            inst,
            id,
            &options.name,
            &short(&description),
            floor,
            follow,
            env_section(p),
            (
                "The recording's own noise floor (hiss, hum and crackle) under the samples.",
                &floor_words,
            ),
        )
    };
    let tail = clampf(env.targets.rt60 * 1.5, 0.5, 4.0);
    let phrase = instrument::replay(report, audio.rate, tail, mode == "baked");
    type Best = (
        f64,
        Value,
        CaptureReport,
        attitude::Measure,
        environment::Measure,
        instrument::Instrument,
        Option<attitude::Floor>,
    );
    let mut last: Option<Best> = None;
    for round in 0..=options.rounds {
        for z in &inst.zones {
            let refs: Vec<&[f32]> = z.audio.iter().map(Vec::as_slice).collect();
            std::fs::write(
                scratch.dir.join(&z.file),
                crate::wav::encode_f32_channels(inst.rate, &refs),
            )
            .map_err(|e| format!("{}: {e}", z.file))?;
        }
        if let environment::Params::Impulse(spec) = &env_params {
            write_ir(&scratch.dir, spec, inst.rate)?;
        }
        let def = build(&inst, floor.as_ref(), 1.0, &env_params);
        note_instrument::compile_value(&def)
            .map_err(|e| format!("the fitted definition is invalid: {e}"))?;
        // Measured with the recorded floor always on, as the recording's
        // was: the instrument's floor follows the music away after 2 s, and
        // a floor fading under a tail (or samples ending in silence) bends
        // the room's decay curves and reads as the floor's level.
        let steady = build(&inst, floor.as_ref(), 0.0, &env_params);
        let replay = measure_render(&steady.to_string(), &phrase, options, Some(&scratch.dir))?;
        // Corrections: the overall level by the median note error, each
        // zone by its notes' mean error less that, the floor by its level,
        // and a dry room by its measurement.
        let matched = instrument::matched(&inst.zones, report, &replay);
        let errors: Vec<(Option<usize>, f64)> = matched
            .iter()
            .map(|(z, n, m)| (*z, m.event.peak_db - n.event.peak_db))
            .collect();
        let mut corrections = Vec::new();
        let mut sorted: Vec<f64> = errors.iter().map(|e| e.1).collect();
        sorted.sort_by(f64::total_cmp);
        let median = if sorted.is_empty() {
            0.0
        } else {
            sorted[sorted.len() / 2]
        };
        corrections.push(Correction::db("instrument.level_db", median));
        let mut next = inst.clone();
        next.trim_db = clampf(inst.trim_db - clampf(median, -24.0, 24.0), -24.0, 36.0);
        for (i, z) in next.zones.iter_mut().enumerate() {
            let mine: Vec<f64> = errors
                .iter()
                .filter(|(zone, _)| *zone == Some(i))
                .map(|(_, e)| *e)
                .collect();
            if mine.is_empty() {
                continue;
            }
            let e = mine.iter().sum::<f64>() / mine.len() as f64 - median;
            corrections.push(Correction::db(&format!("zones[{i}].level_db"), e));
            z.gain_db = clampf(z.gain_db - clampf(e, -12.0, 12.0), -40.0, 24.0);
        }
        // The floor is set to the recording's level and not iterated: it
        // follows the music away two seconds after it, and a replay's long
        // gaps would read that fade as the floor.
        let next_floor = floor.clone();
        let rm = attitude::measure(&replay);
        let em = environment::measure(&replay);
        let mut next_env = env_params.clone();
        if mode == "dry" && env.targets.measured {
            corrections.extend(environment::update(&mut next_env, &env.targets, &em));
        }
        fit.rounds.push(Round {
            stage: "instrument",
            round,
            errors: corrections
                .iter()
                .map(|c| (c.quantity.clone(), c.error))
                .collect(),
        });
        let s = score(&corrections);
        let done = corrections.iter().all(Correction::done);
        if last.as_ref().is_none_or(|b: &Best| s < b.0) {
            last = Some((s, def, replay, rm, em, inst.clone(), floor.clone()));
        }
        if done {
            break;
        }
        inst = next;
        floor = next_floor;
        env_params = next_env;
    }
    let (_, def, replay, rm, em, inst, floor) = last.unwrap();
    fit.entries
        .extend(instrument::entries(&inst.zones, report, &replay));
    if let (Some(f), Some(target)) = (&floor, t.hiss_db) {
        let error = rm.hiss_db.map(|r| r - target);
        fit.entries.push(Entry {
            field: "instrument",
            quantity: "floor.hiss_db".into(),
            unit: "dBFS",
            target: Some(target),
            parameter: Some("attitude.floor.hiss_db".into()),
            fitted: Some(f.hiss_db),
            remeasured: rm.hiss_db,
            error,
            tolerance: Some(1.5),
            confidence: t.hiss_confidence,
            status: match error {
                Some(e) if e.abs() <= 1.5 => Status::Reproduced,
                _ => Status::Approximate,
            },
            note: "the recording's hiss under the replayed samples (measured with the floor held on, as the recording's was), set to the measured level and not iterated".into(),
        });
    }
    // The room as the replay measures it, whichever way it is carried.
    let room_target = env.target_measure.rt60;
    let room_got = em.rt60;
    let error = room_target
        .zip(room_got)
        .map(|(t, r)| 100.0 * (r / t - 1.0));
    fit.entries.push(Entry {
        field: "instrument",
        quantity: "replay.rt60_s".into(),
        unit: "s",
        target: room_target,
        parameter: None,
        fitted: None,
        remeasured: room_got,
        error,
        tolerance: Some(15.0),
        confidence: env.target_measure.confidence,
        status: match (room_target, error) {
            (None, _) => Status::Default,
            (_, Some(e)) if e.abs() <= 15.0 => Status::Reproduced,
            _ => Status::Approximate,
        },
        note: match mode {
            "baked" => "the room baked into the samples, replayed with an empty environment".into(),
            "dry" => "the dry samples replayed through the fitted environment".into(),
            _ => "the dry take replayed without a room".into(),
        },
    });
    if let (Some(t), Some(r)) = (env.target_measure.drr_db, em.drr_db) {
        fit.entries.push(Entry {
            field: "instrument",
            quantity: "replay.drr_db".into(),
            unit: "dB",
            target: Some(t),
            parameter: None,
            fitted: None,
            remeasured: Some(r),
            error: Some(r - t),
            tolerance: Some(2.5),
            confidence: env.target_measure.drr_confidence,
            status: if (r - t).abs() <= 2.5 {
                Status::Reproduced
            } else {
                Status::Approximate
            },
            note: "direct-to-reverb ratio of the replay".into(),
        });
    }
    if inst.zones.iter().any(|z| z.loop_points.is_some()) {
        fit.could_not.push(Issue::new(
            "instrument.loops",
            "the loop points are written into the zones, but the sampled voice plays recordings once: a held note ends when its sample does",
        ));
    }
    Ok((Some(def), Some(inst)))
}
fn env_doc_axis(doc: &Value, axis: &str) -> f64 {
    doc["axes"][axis].as_f64().unwrap_or(0.5)
}
