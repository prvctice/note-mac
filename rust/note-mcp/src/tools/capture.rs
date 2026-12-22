//! Capture: a recording into a library instrument (sampled zones plus its
//! attitude and environment), or into characters alone. The fit runs in a
//! worker (`capture::fit`), writes the lab's library layout into a hidden
//! staging folder inside `instruments/`, and the server moves it into
//! place file by file, `definition.json` last.
use super::characters::{apply_to, write_character};
use super::render::{input_file, limits};
use super::{bool_or, instrument_id, opt_str, req_str, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use crate::library::{Library, Staging, REPLACE};
use crate::worker;
use note_instrument::library::{character_id, MAX_CHARACTER_BASE};
use note_instrument::{ApplyMode, Field};
use note_instrument_lab::capture::fit::IR_FILE;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn common(mut p: serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    p.insert(
        "recording".into(),
        super::file_path(
            "The recording (WAV, AIFF, FLAC; m4a, mp3 and others through ffmpeg when installed).",
        ),
    );
    p.insert("name".into(), json!({"type": "string", "minLength": 1, "maxLength": 40, "description": "A display name (default: from the id)."}));
    p.insert("reverb".into(), json!({"enum": ["fdn", "impulse"], "description": "The environment's reverb: fdn (default; an algorithmic room with mapped axes, cheaper) or impulse (convolution with the analysis's estimated impulse response, room-ir.wav)."}));
    p.insert("include_noise".into(), json!({"type": "boolean", "description": "Fit the recording's hiss, hum and crackle too (default false: no noise is ever added unless the person asks for it; the result says what was left out)."}));
    p.insert("rounds".into(), json!({"type": "integer", "minimum": 0, "maximum": 6, "description": "Closed-loop correction rounds per stage (default 3)."}));
    p.insert(
        "min_hz".into(),
        json!({"type": "number", "minimum": 20, "maximum": 2000}),
    );
    p.insert(
        "max_hz".into(),
        json!({"type": "number", "minimum": 100, "maximum": 8000}),
    );
    p
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "capture_instrument",
            title: "Capture an instrument",
            description: "Fit a recording into a playable library instrument, in closed loops through render_phrase and the capture analysis (10-25 s; progress is reported). Clean single notes become a sampled definition with file zones (root, tuning, key and velocity ranges, levels, release); the recording's treatment becomes the attitude (tone edges, compression, saturation, tape wow and flutter; its hiss, hum and crackle only with include_noise) and its room the environment. room: auto (default) bakes a reverberant or unmeasured room into the samples and plays a dry take into the song's room; baked keeps the room in the samples; dry suppresses the late reverb and lets the fitted environment carry it. Writes instruments/<id>/ (definition.json last; samples, attitude.json, environment.json, capture.json, summary.txt). Returns the fit report: per quantity the target, fitted value, re-measured value, error and status, plus could_not (what it could not reproduce, and why). A strum, chords or a mix give no clean notes: use capture_character.",
            schema: || {
                let mut p = serde_json::Map::new();
                p.insert("id".into(), instrument_id("The new library instrument's id."));
                p.insert("room".into(), json!({"enum": ["auto", "baked", "dry"]}));
                p.insert("overwrite".into(), json!({"type": "boolean", "description": "Replace the library instrument that has this id; the old one goes to the Mac's Trash (default false)."}));
                let p = common(p);
                json!({"type": "object", "additionalProperties": false, "properties": p, "required": ["recording", "id"]})
            },
            read_only: false,
            destructive: true,
            idempotent: false,
            long: true,
            run: capture_instrument,
        },
        Tool {
            name: "capture_character",
            title: "Capture a character",
            description: "Fit only the attitude (how it is treated) and the environment (where it lives) of any recording, a strum or a whole mix included; no clean notes needed (10-25 s; progress is reported). On a finished record the attitude also gets the record's treatment: the record is held against an instrument on the same notes (apply_to's, else the nearest built-in) with the fitted character on, measured as compare_tone measures, and an EQ (attitude.match), a slow compressor (attitude.hold, when the record's level is more held in) and a width block (attitude.image) close the difference, in two rounds; it never cuts the top to match a darker record. No hiss, hum or crackle is added unless include_noise is true. Saves them as library characters <id>-attitude and <id>-environment, and with apply_to puts them into that instrument's fields (a built-in needs save_as). Returns both documents, treatment (what was fitted, before and after by band, and what was deliberately left out), left_out (the noise not added) and the fit report with could_not. An impulse environment names room-ir.wav, so it needs apply_to (the file goes into that instrument's folder).",
            schema: || {
                let mut p = serde_json::Map::new();
                p.insert("id".into(), instrument_id("The base id: the characters become <id>-attitude and <id>-environment."));
                p.insert("save".into(), json!({"type": "boolean", "description": "Save the characters in the library (default true)."}));
                p.insert("apply_to".into(), instrument_id("Apply them to this built-in or library instrument."));
                p.insert("fields".into(), json!({"type": "array", "minItems": 1, "maxItems": 2, "items": {"enum": ["attitude", "environment"]}, "description": "Which fields to apply (default both)."}));
                p.insert("save_as".into(), instrument_id("With apply_to: write the result as this new library instrument (required for a built-in)."));
                p.insert("overwrite".into(), json!({"type": "boolean", "description": "Replace the library characters that have these ids, or the save_as instrument; the old ones go to the Mac's Trash (default false)."}));
                let p = common(p);
                json!({"type": "object", "additionalProperties": false, "properties": p, "required": ["recording", "id"]})
            },
            read_only: false,
            destructive: true,
            idempotent: false,
            long: true,
            run: capture_character,
        },
    ]
}

fn display_name(id: &str) -> String {
    let mut s: String = id.replace(['-', '_'], " ");
    if let Some(first) = s.get(0..1) {
        s = first.to_uppercase() + &s[1..];
    }
    s.chars().take(40).collect()
}

/// Run a fit job into a fresh staging folder; the folder is removed on
/// every way out (what was published has moved out of it), and its lock
/// held until then, so another server never cleans it up mid-call.
struct Staged {
    dir: Staging,
    work: PathBuf,
}
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir.dir);
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

fn fit(ctx: &mut Ctx, args: &Value, id: &str, character_only: bool) -> ToolResult<(Value, Staged)> {
    // The instrument a character's treatment is held against: the one it
    // is applied to (else the worker finds the nearest built-in).
    let target = match opt_str(args, "apply_to") {
        Some(t) if character_only => {
            let r = ctx.library.resolve(t, "apply_to")?;
            json!({"id": t, "json": r.effective(), "folder": r.folder().map(|f| f.display().to_string())})
        }
        _ => Value::Null,
    };
    let recording = input_file(args, "recording")?;
    let staged = Staged {
        dir: ctx.library.staging()?,
        work: ctx
            .scratch
            .work()?
            .join(format!("fit-{}-{id}", std::process::id())),
    };
    let mut job = json!({
        "job": "capture",
        "recording": recording.display().to_string(),
        "id": id,
        "name": opt_str(args, "name").map_or_else(|| display_name(id), String::from),
        "room": opt_str(args, "room").unwrap_or("auto"),
        "reverb": opt_str(args, "reverb").unwrap_or("fdn"),
        "rounds": args.get("rounds").and_then(Value::as_u64).unwrap_or(3),
        "character_only": character_only,
        "include_noise": bool_or(args, "include_noise", false),
        "target": target,
        "staging": staged.dir.dir.display().to_string(),
        "samples": ctx.config.samples.display().to_string(),
        "work": staged.work.display().to_string(),
        "temp": staged.work.display().to_string(),
        "limits": limits(ctx),
    });
    for key in ["min_hz", "max_hz"] {
        if let Some(v) = args.get(key) {
            job[key] = v.clone();
        }
    }
    let answer = worker::run(
        &job,
        ctx.config.limits.capture_timeout,
        ctx.cancel,
        ctx.progress,
    )?;
    Ok((answer, staged))
}

/// The noise the fit left out, in one line.
fn left_out_line(answer: &Value) -> String {
    let items: Vec<&str> = answer["left_out"].as_array().map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if items.is_empty() {
        String::new()
    } else {
        format!("\nLeft out: {}.", items.join("; "))
    }
}

fn could_not(fit: &Value) -> Vec<String> {
    fit["could_not"]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|i| {
                    format!(
                        "{}: {}",
                        i["what"].as_str().unwrap_or_default(),
                        i["why"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn capture_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?.to_owned();
    Library::check_instrument_id(&id, "id")?;
    let target = ctx.library.instrument_dir(&id);
    let overwrite = bool_or(args, "overwrite", false);
    if target.exists() && !overwrite {
        return Err(ToolError::arg(
            "id",
            format!("the library already has '{id}': {REPLACE}"),
        ));
    }
    let (answer, staged) = fit(ctx, args, &id, false)?;
    let report = answer["fit"].clone();
    let cannot = could_not(&report);
    if answer["has_definition"] != true {
        return Err(ToolError::new(format!(
            "the recording gave no clean single notes (it reads as '{}'), so there is no \
             instrument to sample; capture_character takes its attitude and environment. \
             Could not: {}",
            answer["kind"].as_str().unwrap_or("unclear"),
            cannot.join("; ")
        ))
        .with(json!({"fit": report, "guidance": answer["guidance"],
                     "analysis_summary": answer["analysis_summary"]})));
    }
    let staged_folder = PathBuf::from(answer["folder"].as_str().unwrap_or_default());
    ctx.library.keep_instrument(&id)?;
    let files = ctx.library.publish(&staged_folder, &id)?;
    drop(staged);
    let resolved = ctx.library.resolve(&id, "id")?;
    let info = crate::library::info(
        &note_instrument::compile(resolved.effective()).expect("published definitions compile"),
        false,
    );
    Ok(Output::new(
        format!(
            "Captured '{id}' into {}: {} zones; files {}.{}\n\n{}\n{}",
            target.display(),
            answer["zones"],
            files.join(", "),
            left_out_line(&answer),
            answer["analysis_summary"]
                .as_str()
                .unwrap_or_default()
                .trim_end(),
            answer["fit_summary"]
                .as_str()
                .unwrap_or_default()
                .trim_end()
        ),
        json!({
            "id": id,
            "folder": target.display().to_string(),
            "files": files,
            "zones": answer["zones"],
            "kind": answer["kind"],
            "fit": report,
            "could_not": cannot,
            "left_out": answer["left_out"],
            "guidance": answer["guidance"],
            "info": info,
        }),
    ))
}

fn capture_character(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?.to_owned();
    if !note_instrument::set::valid_id(&id) || id.len() > MAX_CHARACTER_BASE {
        return Err(ToolError::arg(
            "id",
            format!(
                "a base id of 1-{MAX_CHARACTER_BASE} characters of a-z, 0-9, _ and -, starting \
                 with a letter (the characters become <id>-attitude and <id>-environment)"
            ),
        ));
    }
    let impulse = opt_str(args, "reverb") == Some("impulse");
    let apply_to_id = opt_str(args, "apply_to");
    let save = bool_or(args, "save", true);
    let overwrite = bool_or(args, "overwrite", false);
    let fields: Vec<String> = args
        .get("fields")
        .and_then(Value::as_array)
        .map(|f| {
            f.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_else(|| vec!["attitude".into(), "environment".into()]);
    if impulse && apply_to_id.is_none() {
        return Err(ToolError::arg(
            "apply_to",
            "an impulse environment names room-ir.wav, which lives in an instrument's folder: \
             give apply_to (or use reverb fdn)",
        ));
    }
    if let Some(target) = apply_to_id {
        ctx.library.resolve(target, "apply_to")?;
    }
    if save && !overwrite {
        for f in [Field::Attitude, Field::Environment] {
            let cid = character_id(&id, f);
            if ctx.library.character_path(&cid).exists() {
                return Err(ToolError::arg(
                    "id",
                    format!("the library already has the character '{cid}': {REPLACE}"),
                ));
            }
        }
    }
    let (answer, staged) = fit(ctx, args, &id, true)?;
    let pretty = |v: &Value| {
        let mut s = serde_json::to_string_pretty(v).expect("JSON value");
        s.push('\n');
        s
    };
    let docs = [
        ("attitude", pretty(&answer["attitude"])),
        ("environment", pretty(&answer["environment"])),
    ];
    let mut saved = Vec::new();
    let mut warnings = Vec::new();
    if save {
        for (field, text) in &docs {
            if *field == "environment" && impulse {
                warnings.push(
                    "the impulse environment was not saved as a standalone character (its \
                     room-ir.wav lives in the instrument's folder)"
                        .to_owned(),
                );
                continue;
            }
            let (cid, _, path) = write_character(ctx, text, field, overwrite)?;
            saved.push(json!({"id": cid, "field": field, "path": path.display().to_string()}));
        }
    }
    let mut applied = Value::Null;
    if let Some(target) = apply_to_id {
        let mut current = target.to_owned();
        let mut save_as = opt_str(args, "save_as").map(String::from);
        let mut results = Vec::new();
        let ir = if impulse {
            let path = Path::new(answer["folder"].as_str().unwrap_or_default()).join(IR_FILE);
            Some(
                std::fs::read(&path)
                    .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?,
            )
        } else {
            None
        };
        for (field, text) in docs.iter().filter(|(f, _)| fields.iter().any(|x| x == f)) {
            let extra: Vec<(&str, &[u8])> = match (&ir, *field) {
                (Some(bytes), "environment") => vec![(IR_FILE, bytes.as_slice())],
                _ => Vec::new(),
            };
            let r = apply_to(
                ctx,
                &current,
                text,
                ApplyMode::Replace,
                save_as.as_deref(),
                opt_str(args, "name"),
                overwrite,
                true,
                &extra,
            )?;
            if let Some(new_id) = save_as.take() {
                current = new_id;
            }
            results.push(r);
        }
        applied = json!({"instrument": current, "results": results});
    }
    drop(staged);
    let report = answer["fit"].clone();
    let cannot = could_not(&report);
    let line = |f: &str| {
        let d = &answer[f];
        format!(
            "{f} '{}' ({}): {}",
            d["name"].as_str().unwrap_or_default(),
            d["words"]
                .as_array()
                .map(|w| w
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default(),
            d["description"].as_str().unwrap_or_default()
        )
    };
    let treatment = &answer["treatment"];
    let treated = treatment["reading"].as_str().map_or(String::new(), |r| format!("\n{r}"));
    let treat_left: Vec<&str> = treatment["left_out"].as_array().map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let place = saved
        .iter()
        .map(|s| {
            let f = s["field"].as_str().unwrap_or("attitude");
            super::characters::where_characters_appear(f, answer[f]["name"].as_str().unwrap_or_default())
        })
        .next()
        .map_or(String::new(), |p| format!("\n{p}"));
    Ok(Output::new(
        format!(
            "Captured the character of the recording.\n{}\n{}{treated}{}{}\n{}{}{place}\n\n{}",
            line("attitude"),
            line("environment"),
            if treat_left.is_empty() { String::new() } else { format!("\nNot matched on purpose: {}.", treat_left.join("; ")) },
            left_out_line(&answer),
            if saved.is_empty() {
                String::new()
            } else {
                format!(
                    "Saved {}. ",
                    saved
                        .iter()
                        .filter_map(|s| s["id"].as_str())
                        .collect::<Vec<_>>()
                        .join(" and ")
                )
            },
            if applied.is_null() {
                String::new()
            } else {
                format!(
                    "Applied to '{}'.",
                    applied["instrument"].as_str().unwrap_or_default()
                )
            },
            answer["fit_summary"]
                .as_str()
                .unwrap_or_default()
                .trim_end()
        ),
        json!({
            "attitude": answer["attitude"],
            "environment": answer["environment"],
            "saved": saved,
            "applied": applied,
            "fit": report,
            "could_not": cannot,
            "treatment": answer["treatment"],
            "left_out": answer["left_out"],
            "warnings": warnings,
            "analysis_summary": answer["analysis_summary"],
            "guidance": answer["guidance"],
        }),
    ))
}
