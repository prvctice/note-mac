//! What `capture_character` does to a fit after the lab's closed loops
//! (engineer feedback 2026-11-15, item 4), in the worker:
//!
//! - **No noise unless asked.** Every hiss, hum and crackle the fit would
//!   add (a `noise_floor` block, a tape block's hiss) is taken out unless
//!   the call says `include_noise: true`, and the fit report says so.
//! - **The treatment of a finished record.** A record's attitude is mostly
//!   EQ, width and how held in its level is, and a fit made of edges and
//!   medium readings misses it. So the record is held against an
//!   instrument on the same notes (the one the character is applied to,
//!   else the nearest built-in, as `analyze_audio`'s yardstick finds it)
//!   with the fitted attitude and environment on, the way `compare_tone`
//!   measures (`tone::profile`), and three blocks close the difference:
//!   an EQ (`match`: a peak per octave band that differs by 1.5 dB or
//!   more, at most 9 dB (6 under 100 Hz), two rounds), a compressor (`hold`: when the
//!   record's level spread is 3 dB or more narrower) and a width block
//!   (`image`). Never fitted: cuts at 2 kHz and up to match a darker record
//!   (a dark record is not a muted instrument), dynamics a compressor
//!   cannot add, width a mono render cannot gain. What was fitted and what
//!   was left out are both reported.
use crate::tone::{self, round, Profile};
use note_instrument::{apply_character, compile_character, ApplyMode};
use note_instrument_lab::capture::fit::{CaptureResult, Status};
use note_instrument_lab::capture::CaptureReport;
use note_instrument_lab::{render_phrase, Audio, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Take the noise out of one chain; returns what was taken out.
fn quiet_chain(chain: &mut Value, field: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(blocks) = chain.as_array_mut() else {
        return out;
    };
    blocks.retain(|b| {
        if b["type"] == "noise_floor" {
            let mut parts = Vec::new();
            for (k, what) in [("hiss_db", "hiss"), ("hum_db", "hum"), ("rumble_db", "rumble")] {
                if b[k].as_f64().is_none_or(|v| v > -119.0) && !b[k].is_null() {
                    parts.push(what);
                }
            }
            if b["crackle"].as_f64().is_none_or(|v| v > 0.0) && !b["crackle"].is_null() {
                parts.push("crackle");
            }
            out.push(format!(
                "the {field}'s noise floor ({}): no noise is added unless include_noise is true",
                if parts.is_empty() { "silent".to_owned() } else { parts.join(", ") }
            ));
            false
        } else {
            true
        }
    });
    for b in blocks.iter_mut().filter(|b| b["type"] == "tape") {
        if b["hiss_db"].as_f64().is_none_or(|v| v > -120.0) {
            out.push(format!(
                "the {field}'s tape hiss ({}): set to -120 dB; no noise is added unless include_noise is true",
                b["hiss_db"]
            ));
            b["hiss_db"] = json!(-120);
        }
    }
    out
}

/// Take every added noise out of a fit (characters and definition), and
/// mark the fit report's noise readings as left out.
pub fn strip_noise(result: &mut CaptureResult) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(quiet_chain(&mut result.attitude["chain"], "attitude"));
    out.extend(quiet_chain(&mut result.environment["chain"], "environment"));
    if let Some(def) = result.definition.as_mut() {
        for field in ["attitude", "environment"] {
            if def[field]["chain"].is_array() {
                let taken = quiet_chain(&mut def[field]["chain"], field);
                if !taken.is_empty() && def[field]["chain"].as_array().is_some_and(Vec::is_empty) {
                    def.as_object_mut().map(|o| o.remove(field));
                }
                for t in taken {
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
            }
        }
        if result.instrument.is_some() {
            out.push("the samples themselves still carry whatever floor the recording had between and under its notes".into());
        }
    }
    for e in result.fit.entries.iter_mut() {
        let q = e.quantity.to_lowercase();
        if q.contains("hiss") || q.contains("hum") || q.contains("crackle") || q.contains("noise") {
            e.status = Status::NotReproduced;
            e.fitted = None;
            e.remeasured = None;
            e.error = None;
            e.note = "left out: no noise is added unless include_noise is true".into();
        }
    }
    out
}

/// What the character is held against.
pub struct Target {
    pub id: String,
    pub json: String,
    pub folder: Option<PathBuf>,
    pub why: String,
}

fn render(json: &str, phrase: &Phrase, samples: &Path, folder: Option<&Path>) -> Result<Profile, String> {
    let options = Options { samples: samples.to_path_buf(), folder: folder.map(Path::to_path_buf) };
    let r = render_phrase(&Definition::Json(json.to_owned()), phrase, &options)?;
    Ok(tone::profile(&r.audio))
}

fn with_fields(json: &str, attitude: &Value, environment: &Value) -> Result<String, String> {
    let text = apply_character(json, &attitude.to_string(), ApplyMode::Replace).map_err(|e| e.to_string())?;
    apply_character(&text, &environment.to_string(), ApplyMode::Replace).map_err(|e| e.to_string())
}

/// The bands the EQ may move (Hz): 63 Hz to 8 kHz.
const EQ_BANDS: [f64; 8] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];

/// The most the EQ moves a band (dB): 6 under 100 Hz (no boom), else 9.
fn limit(h: f64) -> f64 {
    if h < 100.0 { 6.0 } else { 9.0 }
}

fn hz(h: f64) -> String {
    if h >= 1000.0 { format!("{} kHz", h / 1000.0) } else { format!("{h} Hz") }
}

/// Fit the record's EQ, level holding and width onto the attitude.
pub fn fit_treatment(
    audio: &Audio,
    report: &CaptureReport,
    samples: &Path,
    target: Option<Target>,
    result: &mut CaptureResult,
    progress: &dyn Fn(&str),
) -> Value {
    let (phrase, basis) = crate::yardstick::phrase(report);
    let target = match target {
        Some(t) => t,
        None => {
            progress("finding the nearest built-in on the record's notes");
            let (yard, _) = crate::yardstick::measure(audio, report, samples);
            let Some(id) = yard["nearest_builtin"].as_str() else {
                return json!({"fitted": [], "left_out": ["the treatment: no built-in rendered on the record's notes, so there was nothing to hold the record against"]});
            };
            Target {
                id: id.to_owned(),
                json: note_instrument::bundled(id).unwrap_or_default().to_owned(),
                folder: None,
                why: "the nearest built-in on the record's notes".into(),
            }
        }
    };
    let span = phrase.notes.iter().map(|n| n.start + n.duration).fold(0.0, f64::max) + 1.0;
    let record = tone::profile(&tone::excerpt(audio, Some(0.0), Some(span)));
    let folder = target.folder.as_deref();
    let against = json!({"id": target.id, "why": target.why, "notes": basis});
    let attempt = |att: &Value| -> Result<Profile, String> {
        render(&with_fields(&target.json, att, &result.environment)?, &phrase, samples, folder)
    };
    progress("holding the record against the instrument with the fitted character");
    let before = match attempt(&result.attitude) {
        Ok(p) => p,
        Err(e) => {
            return json!({"against": against, "fitted": [], "left_out": [format!("the treatment: the instrument with the fitted character did not render ({e})")]});
        }
    };
    let diff = |p: &Profile| -> Vec<(f64, f64)> {
        tone::band_differences(p, &record).into_iter().filter(|(h, _)| EQ_BANDS.contains(h)).collect()
    };
    let mut left_out: Vec<String> = Vec::new();
    let mut fitted: Vec<Value> = Vec::new();
    // EQ: the bands that differ, the top never cut.
    let first = diff(&before);
    let mut gains: Vec<(f64, f64)> = Vec::new();
    for (h, d) in &first {
        if d.abs() < 1.5 {
            continue;
        }
        if *h >= 2000.0 && *d < 0.0 {
            left_out.push(format!(
                "{} is {:.1} dB darker on the record: not cut (a dark record is not a muted instrument; shape the voice instead if it must be darker)",
                hz(*h), -d
            ));
            continue;
        }
        gains.push((*h, d.clamp(-limit(*h), limit(*h))));
    }
    gains.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    gains.truncate(6);
    gains.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Level holding.
    let has_compressor = result.attitude["chain"].as_array().is_some_and(|c| c.iter().any(|b| b["type"] == "compressor"));
    let mut hold = None;
    match (record.spread_db, before.spread_db) {
        (Some(r), Some(p)) if p - r >= 3.0 && !has_compressor => {
            let ratio = (p / r.max(1.0)).clamp(1.2, 4.0);
            hold = Some(json!({"type": "compressor", "id": "hold", "detector": "rms",
                "threshold_db": (before.level_db.round()).clamp(-60.0, 0.0), "ratio": (ratio * 100.0).round() / 100.0,
                "knee_db": 6, "attack": 0.03, "release": 0.3}));
        }
        (Some(r), Some(p)) if p - r >= 3.0 => left_out.push(format!(
            "level holding: the record's level spreads {r:.0} dB against {p:.0} dB, but the fit already has a compressor; tune its ratio by hand"
        )),
        (Some(r), Some(p)) if r - p >= 3.0 => left_out.push(format!(
            "level holding: the record is more dynamic ({r:.0} dB of spread against {p:.0} dB); a compressor cannot add that"
        )),
        _ => {}
    }
    // Width.
    let mut image = None;
    match (record.width, before.width) {
        (Some(r), Some(p)) if (r - p).abs() >= 0.1 && p > 0.02 => {
            let w = (r / p).clamp(0.0, 2.0);
            image = Some(json!({"type": "width", "id": "image", "width": (w * 100.0).round() / 100.0}));
        }
        (Some(r), Some(p)) if r - p >= 0.1 => left_out.push(format!(
            "width: the record is {r:.2} wide, the instrument plays mono here; a width block cannot widen mono (use a chorus or the environment)"
        )),
        _ => {}
    }
    let build = |gains: &[(f64, f64)]| -> Value {
        let mut att = result.attitude.clone();
        let chain = att["chain"].as_array_mut().expect("a character's chain");
        if let Some(h) = &hold {
            chain.push(h.clone());
        }
        if !gains.is_empty() {
            chain.push(json!({"type": "eq", "id": "match", "bands": gains.iter().map(|(h, g)| json!({
                "shape": "peak", "frequency": h, "q": 1.4, "gain_db": (g * 10.0).round() / 10.0})).collect::<Vec<_>>()}));
        }
        if let Some(i) = &image {
            chain.push(i.clone());
        }
        att
    };
    if gains.is_empty() && hold.is_none() && image.is_none() {
        return json!({"against": against, "fitted": [], "left_out": left_out,
            "bands_db": first.iter().map(|(h, d)| json!({"hz": h, "record_minus_instrument": round(*d, 1)})).collect::<Vec<_>>(),
            "reading": "the record already sits within 1.5 dB of the instrument with the fitted character in every band; nothing added"});
    }
    let mut attitude = build(&gains);
    if let Err(e) = compile_character(&attitude.to_string()) {
        left_out.push(format!("the treatment: the attitude with it does not check ({e}); nothing added"));
        return json!({"against": against, "fitted": [], "left_out": left_out});
    }
    // A second round: the EQ's residual.
    progress("checking the treatment on the instrument");
    let mut after = attempt(&attitude).ok();
    if let Some(p) = &after {
        let residual = diff(p);
        let mut changed = false;
        for (h, g) in gains.iter_mut() {
            if let Some((_, r)) = residual.iter().find(|(x, _)| x == h) {
                if r.abs() >= 1.0 {
                    *g = (*g + 0.7 * r).clamp(-limit(*h), limit(*h));
                    if *h >= 2000.0 {
                        *g = g.max(0.0);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            let next = build(&gains);
            if compile_character(&next.to_string()).is_ok() {
                if let Ok(p2) = attempt(&next) {
                    attitude = next;
                    after = Some(p2);
                }
            }
        }
    }
    result.attitude = attitude;
    if !gains.is_empty() {
        fitted.push(json!({"block": "attitude.match (eq)", "what": "the record's tone against the instrument, band by band",
            "bands": gains.iter().map(|(h, g)| json!({"hz": h, "gain_db": round(*g, 1)})).collect::<Vec<_>>()}));
    }
    if let Some(h) = &hold {
        fitted.push(json!({"block": "attitude.hold (compressor)", "what": "how held in the record's level is",
            "ratio": h["ratio"], "threshold_db": h["threshold_db"],
            "level_spread_db": {"record": record.spread_db.map(|v| round(v, 1)), "before": before.spread_db.map(|v| round(v, 1)),
                                "after": after.as_ref().and_then(|p| p.spread_db).map(|v| round(v, 1))}}));
    }
    if let Some(i) = &image {
        fitted.push(json!({"block": "attitude.image (width)", "what": "the record's stereo width",
            "width": i["width"], "record": record.width.map(|v| round(v, 2)), "before": before.width.map(|v| round(v, 2)),
            "after": after.as_ref().and_then(|p| p.width).map(|v| round(v, 2))}));
    }
    let bands: Vec<Value> = first
        .iter()
        .map(|(h, d)| {
            let a = after.as_ref().and_then(|p| diff(p).into_iter().find(|(x, _)| x == h).map(|x| x.1));
            json!({"hz": h, "before_db": round(*d, 1), "after_db": a.map_or(Value::Null, |a| round(a, 1))})
        })
        .collect();
    let named: Vec<String> = gains.iter().map(|(h, g)| format!("{:+.1} dB at {}", g, hz(*h))).collect();
    let mut words = Vec::new();
    if !named.is_empty() {
        words.push(format!("EQ {}", named.join(", ")));
    }
    if let Some(h) = &hold {
        words.push(format!("a slow compressor holding the level in ({}:1)", h["ratio"]));
    }
    if let Some(i) = &image {
        words.push(format!("width x{}", i["width"]));
    }
    json!({
        "against": against,
        "fitted": fitted,
        "left_out": left_out,
        "bands_db": bands,
        "bands_note": "record minus the instrument with the character, each band against its whole: before the treatment and after it",
        "reading": format!("Against {} on the record's notes the treatment adds: {}.", target.id, words.join("; ")),
    })
}
