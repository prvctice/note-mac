//! Rendering and measuring: `render_phrase`, `compare_to_reference` and
//! `analyze_audio`, each run in a worker through the lab.
use super::{
    bool_or, file_path, object, opt_str, phrase, phrase_error, req_str, round, song, source, Ctx,
    Output, Source, Tool,
};
use crate::error::{ToolError, ToolResult};
use crate::rpc::at_least;
use crate::util::content_hash;
use crate::worker;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The phrase arguments every rendering call takes: phrase (inline or a
/// saved name), save_phrase and the notes shorthand.
fn phrase_properties(p: &mut serde_json::Map<String, Value>) {
    p.insert("phrase".into(), json!({"type": ["object", "string"], "description": "The test phrase: the name of one saved with save_phrase, or inline, the lab's phrase: {notes: [{key, velocity 0-1, start s, duration s}] (1-512), pedal?: [{down, up}], controls?: {...}, beat?: {bpm, start}, automation?: [{at, macros?, attitude?, environment?, parameters?}], rate? (48000), tail? (3 s after the last release)}."}));
    p.insert("save_phrase".into(), json!({"type": "string", "minLength": 1, "maxLength": 64, "description": "Save the phrase this call plays (phrase or notes, before the call's controls, rate and tail) under this name in the library's phrases/ folder, so later calls pass phrase: \"<name>\" instead of the notes. Replaces a phrase of that name."}));
}

fn render_schema(reference: bool) -> Value {
    let mut p = super::source_properties();
    phrase_properties(&mut p);
    p.insert(
        "notes".into(),
        json!({"type": "array", "minItems": 1, "maxItems": 512,
        "description": "Shorthand for phrase.notes: velocity defaults to 0.8, start to 0 and duration to 1 s (one C4 when neither notes nor phrase is given).",
        "items": {"type": "object", "additionalProperties": false, "required": ["key"],
                  "properties": {"key": {"type": "number", "minimum": 0, "maximum": 127},
                                 "velocity": {"type": "number", "minimum": 0, "maximum": 1},
                                 "start": {"type": "number", "minimum": 0},
                                 "duration": {"type": "number", "minimum": 0}}}}),
    );
    p.insert("controls".into(), super::controls_schema());
    p.insert(
        "rate".into(),
        json!({"type": "integer", "minimum": 8000, "maximum": 192000}),
    );
    p.insert("tail".into(), json!({"type": "number", "minimum": 0, "maximum": 30, "description": "Seconds rendered after the last release (default 3)."}));
    p.insert("detail".into(), json!({"enum": ["minimal", "summary", "full"], "description": "minimal: only the WAV path, loudness and true peak (a few hundred characters; use it when compare_tone does the measuring); summary (default): loudness, the fields and, for the first 12 notes, each note's pitch, onset, decay and strongest partials; full: the lab's whole report (every note, RMS and centroid every 50 ms, eight partials per note, every chain parameter's value)."}));
    if reference {
        p.insert("reference".into(), file_path("The recording to compare with (WAV, AIFF, FLAC; other formats through ffmpeg when installed). The phrase should play what it plays, at its times. For a finished record, compare_tone needs no notes."));
        p.insert("detail".into(), json!({"enum": ["summary", "full"], "description": "summary (default, a few thousand characters): loudness, the tone in ten octave bands, the centroid, movement and the handful of worst notes; full: every note's pitch, onset, decay and partials, the centroid every 50 ms and both whole reports (large)."}));
    } else {
        p.insert("return_audio".into(), json!({"type": "boolean", "description": "Also return the render as MCP audio content when it is small (2 MiB of WAV at most). The WAV's path is always returned."}));
        p.insert("track".into(), json!({"type": "integer", "minimum": 1, "maximum": song::TRACKS, "description": "Render what this track of the person's open song plays (get_song_sound): its instrument (or the instrument/definition you give, played as the track would play it), its attitude and environment from the Sound panel at their axes and knobs, its pad and knobs, the song's room or environment, its Tone, its effects rack and its mixer strip; with master (default true) also the master strip, the master rack, the output make-up and the true-peak limiter. Read from the app's files, never written. The call's own controls still win."}));
        p.insert("track_state".into(), json!({"type": "object", "description": "With track: change the track's state for this render only, in get_song_sound's form (instrument, attitude, environment, controls, strip; null removes a field, and rack: null renders without the track's rack). Try 'what if the track had no Worn cassette' without touching the song."}));
        p.insert("master".into(), json!({"type": "boolean", "description": "With track: include the master strip, the master rack, the output make-up (+1 dB) and the true-peak limiter (default true)."}));
    }
    json!({"type": "object", "additionalProperties": false, "properties": p, "required": if reference { vec!["reference"] } else { vec![] }})
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "render_phrase",
            title: "Render a phrase",
            description: "Render notes through an instrument, offline and silently, through the app's own engine path (built-in voices on their buses, custom definitions as live plans, the attitude and environment chains, the song room when the instrument has no environment). Set the axes, macros and parameters in controls; try characters on without writing them. With track, it renders what that track of the open song plays: the Sound panel's fields and pad, the room, the track's effects rack and strip and (by default) the master strip, master rack, make-up and limiter. Every result lists in not_included what the live path adds that this render left out. Writes a 32-bit float WAV to the scratch folder and returns its path and a measurement summary: integrated loudness, true peak, the fields, and per note the fundamental, onset, decay (T60) and strongest partials. detail minimal returns only the WAV path, loudness and true peak (use it when compare_tone measures; compare_tone can also render for you). save_phrase keeps the phrase under a name so later calls pass phrase: \"<name>\". This is how to check a sound without hearing it. The same call writes the same file.",
            schema: || render_schema(false),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: true,
            run: render_phrase,
        },
        Tool {
            name: "compare_to_reference",
            title: "Compare to a reference",
            description: "Render an instrument playing a phrase at the reference recording's rate and measure both the same way. The phrase must play what the recording plays, at its times (for a finished record with no transcription use compare_tone). Returns the differences (render minus reference), bounded: loudness, the tone in ten octave bands (dB, level taken out), centroid, movement and the handful of worst notes (pitch, onset, decay, partials). detail full gives every note and the centroid every 50 ms.",
            schema: || render_schema(true),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: true,
            run: compare,
        },
        Tool {
            name: "compare_tone",
            title: "Compare tone",
            description: "Compare the tone of a finished record with a render (or any two recordings), no notes or transcription needed. Give render (a WAV), or an instrument or inline definition plus a phrase (a saved phrase name, inline, or notes) and it renders that first, the same as render_phrase (with track, as that track plays it), so one call is one tuning round. Measures both the same way over their sounding parts and returns render minus reference: the long-term spectrum in ten octave bands (dB, each against its own whole, so level is separate), the centroid, brightness right after the attacks against the sustain, how fast held notes fall (dB/s), slow movement of the level (tremolo-like) and of the tone (phaser- or filter-like), stereo width and correlation, the noise floor (only where a real silence was found), and the feel in the person's words: distorted (stray partials on held notes and chords, the intermodulation of drive), bell-like (upper partials against the fundamental), plucked or soft (attack time, the first 200 ms), how much the level beats and how held in it is; plus the few biggest differences in plain words. Bounded (a few thousand characters). Use reference_range to pick a stretch of a long record.",
            schema: || {
                let range = |what: &str| json!({"type": "object", "additionalProperties": false, "description": format!("Only this stretch of the {what} (seconds)."),
                    "properties": {"from": {"type": "number", "minimum": 0}, "to": {"type": "number", "minimum": 0}}});
                let mut schema = render_schema(false);
                let p = schema["properties"].as_object_mut().expect("properties");
                p.remove("return_audio");
                p.remove("detail");
                p.insert("reference".into(), file_path("The record (WAV, AIFF, FLAC; m4a, mp3 and others through ffmpeg when installed)."));
                p.insert("render".into(), file_path("The render to hold against it (render_phrase's WAV), or another recording. Leave it out to render instrument or definition on the phrase here."));
                p.insert("reference_range".into(), range("reference"));
                p.insert("render_range".into(), range("render"));
                schema["required"] = json!(["reference"]);
                schema
            },
            read_only: true,
            destructive: false,
            idempotent: true,
            long: true,
            run: compare_tone,
        },
        Tool {
            name: "analyze_audio",
            title: "Analyze a recording",
            description: "The capture analysis of a recording (WAV, AIFF, FLAC; m4a, mp3 and others through ffmpeg when installed). Its tone words come with a yardstick: the built-ins rendered on the same notes, the nearest one, the record's level against it at 250 Hz-4 kHz and both tilts, and whether a dark tilt is the instrument's nature (do not low-pass to match it) or a treatment. The analysis is in the three fields: instrument (what it is: kind, notes with pitch, velocity, timbre, clean samples), attitude (how it is treated: words, clean-worn and gentle-pushed axes, tone and tilt, dynamics and compression, saturation, wow and flutter, noise floor with hiss, hum and crackle, stereo) and environment (where it lives: words, close-far and small-vast axes, distance, RT60 per octave band, predelay, direct-to-reverb ratio). Every reading has a confidence and a could_not_measure list; guidance says how to record better. Nothing is written.",
            schema: || {
                object(
                    json!({
                        "path": file_path("The recording."),
                        "detail": {"enum": ["summary", "full"], "description": "full (default): the whole report; summary: the words, descriptions, axes, kinds and guidance."},
                        "min_hz": {"type": "number", "minimum": 20, "maximum": 2000, "description": "Lowest fundamental searched (default 40)."},
                        "max_hz": {"type": "number", "minimum": 100, "maximum": 8000, "description": "Highest fundamental searched (default 2000)."}
                    }),
                    &["path"],
                )
            },
            read_only: true,
            destructive: false,
            idempotent: true,
            long: true,
            run: analyze_audio,
        },
    ]
}

/// A path argument the worker will read: it must name an existing file.
pub(super) fn input_file(args: &Value, key: &str) -> ToolResult<PathBuf> {
    let p = PathBuf::from(req_str(args, key)?);
    match std::fs::metadata(&p) {
        Ok(m) if m.is_file() => Ok(p),
        Ok(_) => Err(ToolError::arg(
            key,
            format!("{} is not a file", p.display()),
        )),
        Err(e) => Err(ToolError::arg(key, format!("{}: {e}", p.display()))),
    }
}
pub(super) fn limits(ctx: &Ctx) -> Value {
    json!({"input_bytes": ctx.config.limits.input_bytes, "input_seconds": ctx.config.limits.input_seconds})
}

fn identity(path: &Path) -> String {
    let m = std::fs::metadata(path).ok();
    format!(
        "{}:{}:{:?}",
        path.display(),
        m.as_ref().map_or(0, |m| m.len()),
        m.and_then(|m| m.modified().ok())
    )
}

/// Run a render (or a comparison) job for `src` playing `phrase`.
fn run_render(
    ctx: &mut Ctx,
    src: &Source,
    phrase_json: &Value,
    seconds: f64,
    rate: u32,
    reference: Option<&Path>,
    post: Option<&Value>,
) -> ToolResult<Value> {
    let renders = ctx.scratch.renders()?;
    let phrase_text = serde_json::to_string(phrase_json).expect("JSON value");
    let folder = src.folder.as_ref().map(|f| f.display().to_string());
    let hash = content_hash(&[
        src.text.as_bytes(),
        src.builtin.as_deref().unwrap_or("").as_bytes(),
        phrase_text.as_bytes(),
        folder.as_deref().unwrap_or("").as_bytes(),
        ctx.config.samples.display().to_string().as_bytes(),
        reference.map(identity).unwrap_or_default().as_bytes(),
        post.map(|p| p.to_string()).unwrap_or_default().as_bytes(),
    ]);
    let wav = renders.join(format!(
        "{}-{}{hash}.wav",
        src.id,
        if reference.is_some() { "vs-" } else { "" }
    ));
    ctx.scratch.prune((seconds * f64::from(rate) * 8.0) as u64);
    let mut job = json!({
        "job": "render",
        "phrase": phrase_json,
        "samples": ctx.config.samples.display().to_string(),
        "folder": folder,
        "wav": wav.display().to_string(),
        "temp": ctx.scratch.work()?.display().to_string(),
        "limits": limits(ctx),
    });
    match &src.builtin {
        Some(id) => job["builtin"] = json!(id),
        None => job["json"] = json!(src.text),
    }
    if let Some(r) = reference {
        job["reference"] = json!(r.display().to_string());
    }
    if let Some(p) = post {
        job["post"] = p.clone();
    }
    worker::run(
        &job,
        ctx.config.limits.render_timeout,
        ctx.cancel,
        ctx.progress,
    )
    .map_err(|e| {
        if e.message.starts_with("phrase") {
            phrase_error(e.message)
        } else {
            e
        }
    })
}

fn words(field: &Value) -> String {
    field["words"]
        .as_array()
        .map(|w| {
            w.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// Notes a summary lists (a long phrase's every note is detail full's).
const BRIEF_NOTES: usize = 12;

/// The render report boiled down to what usually matters.
fn brief(report: &Value) -> Value {
    let a = &report["analysis"];
    // The music's brightness: only the 50 ms frames within 30 dB of the
    // loudest, so a tail of hiss or room does not read as brightness.
    let values = |key: &str| -> Vec<Option<f64>> {
        a[key]["values"]
            .as_array()
            .map(|v| v.iter().map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    let (rms, centroid) = (values("rms_db"), values("centroid_hz"));
    let loudest = rms
        .iter()
        .flatten()
        .fold(f64::NEG_INFINITY, |m, v| m.max(*v));
    let music: Vec<f64> = rms
        .iter()
        .zip(&centroid)
        .filter_map(|(r, c)| (r.is_some_and(|r| r > loudest - 30.0)).then_some(*c)?)
        .collect();
    let mean_centroid = if music.is_empty() {
        Value::Null
    } else {
        round(music.iter().sum::<f64>() / music.len() as f64, 0)
    };
    json!({
        "definition": report["definition"],
        "refused_notes": report["render"]["refused_notes"],
        "loudness": a["loudness"],
        "music_centroid_hz": mean_centroid,
        "music_centroid_note": "mean spectral centroid of the 50 ms frames within 30 dB of the loudest (detail full gives every frame)",
        "chain": if report["chain"].is_null() { Value::Null } else {
            json!({"cost": report["chain"]["cost"], "fields": report["chain"]["fields"]})
        },
        "notes_measured": a["notes"].as_array().map_or(0, Vec::len),
        "notes_note": format!("the first {BRIEF_NOTES} notes are listed; detail full lists every note"),
        "notes": a["notes"].as_array().map(|notes| notes.iter().take(BRIEF_NOTES).map(|n| json!({
            "key": n["key"], "velocity": n["velocity"], "start": n["start"],
            "fundamental": n["fundamental"], "onset": n["onset"], "decay": n["decay"],
            "partials": n["partials"].as_array().map(|p| p.iter().take(4).map(|p| json!({
                "ratio": p["ratio"], "relative_db": p["relative_db"]})).collect::<Vec<_>>()),
        })).collect::<Vec<_>>()),
    })
}

fn sound_line(report: &Value) -> String {
    let d = &report["definition"];
    let l = &report["analysis"]["loudness"];
    let fields: Vec<String> = report["chain"]["fields"]
        .as_array()
        .map(|f| {
            f.iter()
                .map(|f| {
                    format!(
                        "{} '{}' ({})",
                        f["field"].as_str().unwrap_or_default(),
                        f["name"].as_str().unwrap_or_default(),
                        words(f)
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    format!(
        "{} ({}{}): integrated {} LUFS, true peak {} dBTP. {}",
        d["name"].as_str().unwrap_or_default(),
        d["family"].as_str().unwrap_or_default(),
        if d["builtin"] == true {
            ", built-in"
        } else {
            ""
        },
        l["integrated_lufs"],
        l["true_peak_dbtp"],
        if fields.is_empty() {
            "No attitude or environment chain.".to_owned()
        } else {
            format!("{}.", fields.join("; "))
        }
    )
}

/// What a plain render leaves out of the live path, in plain words.
fn not_included_plain(src: &Source, controls: &Value) -> Vec<String> {
    let mut out = vec![
        "a track's own sound: the Sound panel's attitude and environment, pad and knobs (pass track to include a track's)".to_owned(),
        "the track's mixer strip (level, pan, EQ) and its effects rack (pass track to include them)".to_owned(),
        "the master strip, the master rack, the output make-up (+1 dB) and the true-peak limiter".to_owned(),
    ];
    let has_environment = note_instrument::compile(&src.text)
        .ok()
        .and_then(|c| c.chain().map(|c| c.has_environment()))
        .unwrap_or(false);
    if !has_environment && controls["reverb"].as_f64().unwrap_or(0.0) == 0.0 {
        out.push("the song's room (this instrument has no environment; its send is 0 here, set controls.reverb)".into());
    }
    if controls.get("brightness").is_none() {
        out.push("a Tone the person has turned (this renders the definition's own, b = 1 without defaults)".into());
    }
    out
}

/// A render as a live track plays it: the source and phrase arguments with
/// the track's sound laid under the call's own controls.
fn live_render(ctx: &mut Ctx, args: &Value) -> ToolResult<(Source, Value, Option<Value>, Value)> {
    let index = args["track"].as_u64().map(|t| t as usize - 1);
    let state = args.get("track_state");
    let Some(index) = index else {
        return Err(ToolError::arg("track", "track_state and master go with track (the track number)"));
    };
    let dir = song::support_dir()?;
    let files = song::read_files(&dir)?;
    if files.song.is_none() && state.is_none() {
        return Err(ToolError::arg(
            "track",
            format!("no song is open ({} has no {}); give track_state to describe the track", dir.display(), song::SONG),
        ));
    }
    let session = song::session(&files);
    let tracks = song::tracks(&files, &session);
    let mut track = tracks.get(index).cloned();
    if track.is_none() && state.is_none() {
        return Err(ToolError::arg("track", format!("the song has {} tracks", tracks.len())));
    }
    if let Some(state) = state {
        track = Some(song::track_from_state(track, state, index)?);
    }
    let track = track.expect("a track");
    let base = if args.get("instrument").is_some() || args.get("definition").is_some() {
        Some(source(ctx, args)?)
    } else {
        None
    };
    let master = bool_or(args, "master", true);
    let live = song::live(ctx, &track, &session, base, master)?;
    // The call's controls win over the track's.
    let mut controls = serde_json::Map::from(live.controls.clone());
    if let Some(Value::Object(c)) = args.get("controls") {
        for (k, v) in c {
            match (controls.get_mut(k), v) {
                (Some(Value::Object(a)), Value::Object(b)) => a.extend(b.clone()),
                _ => {
                    controls.insert(k.clone(), v.clone());
                }
            }
        }
    }
    let mut call = args.clone();
    call["controls"] = Value::Object(controls);
    let mut src = Source {
        id: live.id.clone(),
        text: live.text.clone(),
        builtin: live.builtin.clone(),
        folder: live.folder.clone(),
        tried: Vec::new(),
    };
    // Characters tried on go over the track's sound.
    if let Some(list) = args.get("characters").and_then(Value::as_array) {
        for (i, item) in list.iter().enumerate() {
            let argument = format!("characters[{i}].character");
            let (character, origin) = super::character_text(ctx, &item["character"], &argument)?;
            let m = super::mode(item.get("mode").and_then(Value::as_str));
            src.text = note_instrument::apply_character(&src.text, &character, m)
                .map_err(|e| ToolError::definition(&argument, &e))?;
            let c = note_instrument::compile_character(&character).expect("checked");
            src.tried.push(json!({"character": c.id, "field": c.field.name(), "origin": origin}));
            src.builtin = None;
        }
    }
    let info = json!({"track": live.state, "included": live.included, "not_included": live.not_included});
    Ok((src, call, Some(live.post), info))
}

fn render_phrase(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let live = args.get("track").is_some() || args.get("track_state").is_some() || args.get("master").is_some();
    let (src, call, post, live_info) = if live {
        let (src, call, post, info) = live_render(ctx, args)?;
        (src, call, post, Some(info))
    } else {
        (source(ctx, args)?, args.clone(), None, None)
    };
    let (phrase_json, p) = phrase(ctx, &call)?;
    let seconds = p.last_release() + p.tail;
    let answer = run_render(ctx, &src, &phrase_json, seconds, p.rate, None, post.as_ref())?;
    let not_included: Vec<String> = match &live_info {
        Some(i) => i["not_included"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default(),
        None => not_included_plain(&src, &phrase_json["controls"]),
    };
    let report = &answer["report"];
    let detail = opt_str(args, "detail").unwrap_or("summary");
    let full = detail == "full";
    let wav = PathBuf::from(answer["wav"].as_str().unwrap_or_default());
    let bytes = answer["wav_bytes"].as_u64().unwrap_or(0);
    let mut audio_note = String::new();
    let mut audio = None;
    if bool_or(args, "return_audio", false) {
        if !at_least(ctx.protocol, "2025-03-26") {
            audio_note = format!(
                " Audio content needs MCP 2025-03-26 or later (this session speaks {}).",
                ctx.protocol
            );
        } else if bytes > ctx.config.limits.inline_audio_bytes {
            audio_note = format!(
                " The WAV is {:.1} MiB, over the {:.0} MiB inline limit; read it from its path.",
                bytes as f64 / 1048576.0,
                ctx.config.limits.inline_audio_bytes as f64 / 1048576.0
            );
        } else {
            audio = Some(wav.clone());
        }
    }
    if detail == "minimal" {
        let l = &report["analysis"]["loudness"];
        let data = json!({
            "wav": wav.display().to_string(),
            "seconds": round(answer["seconds"].as_f64().unwrap_or(0.0), 2),
            "integrated_lufs": l["integrated_lufs"],
            "true_peak_dbtp": l["true_peak_dbtp"],
        });
        let mut out = Output::new(
            format!(
                "Rendered {}: integrated {} LUFS, true peak {} dBTP. WAV: {}.{audio_note}",
                src.id,
                l["integrated_lufs"],
                l["true_peak_dbtp"],
                wav.display()
            ),
            data,
        );
        out.audio = audio;
        return Ok(out);
    }
    let notes = report["analysis"]["notes"].as_array().map_or(0, Vec::len);
    let mut data = json!({
        "wav": wav.display().to_string(),
        "wav_bytes": bytes,
        "rate": answer["rate"],
        "seconds": round(answer["seconds"].as_f64().unwrap_or(0.0), 4),
        "tried_characters": src.tried,
        "report": if full { report.clone() } else { brief(report) },
        "not_included": not_included,
    });
    if let Some(i) = &live_info {
        data["live"] = json!({"track": i["track"], "included": i["included"]});
    }
    let mut out = Output::new(
        format!(
            "Rendered {} note{}, {:.2} s at {} Hz{}. {} WAV: {} ({:.1} MiB).{audio_note} Not included: {}.",
            notes,
            if notes == 1 { "" } else { "s" },
            answer["seconds"].as_f64().unwrap_or(0.0),
            answer["rate"],
            live_info.as_ref().map_or(String::new(), |i| format!(" as track {} plays it", i["track"]["track"])),
            sound_line(report),
            wav.display(),
            bytes as f64 / 1048576.0,
            not_included.join("; ")
        ),
        data,
    );
    out.audio = audio;
    Ok(out)
}

fn compare(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let reference = input_file(args, "reference")?;
    let src = source(ctx, args)?;
    let (phrase_json, p) = phrase(ctx, args)?;
    let seconds = p.last_release() + p.tail;
    let answer = run_render(ctx, &src, &phrase_json, seconds, p.rate, Some(&reference), None)?;
    let report = &answer["report"];
    let c = &answer["comparison"];
    let d = &c["differences"];
    let full = opt_str(args, "detail") == Some("full");
    if full {
        return Ok(Output::new(
            format!(
                "Render minus reference: loudness {} LU, mean |RMS| difference {} dB, centroid {} Hz. {} Render WAV: {}.",
                d["loudness"]["integrated_lu"], d["rms"]["mean_abs_db"], d["centroid"]["mean_hz"],
                sound_line(report), answer["wav"].as_str().unwrap_or_default()
            ),
            json!({
                "wav": answer["wav"],
                "reference": reference.display().to_string(),
                "tried_characters": src.tried,
                "differences": d,
                "tone": c["tone"],
                "reference_analysis": c["reference"],
                "render": report,
            }),
        ));
    }
    let worst = worst_notes(d, 5);
    let tone = &c["tone"];
    let bands: Vec<String> = tone["bands"]
        .as_array()
        .map(|b| {
            b.iter()
                .filter(|b| b["difference_db"].is_number())
                .map(|b| format!("{} {:+}", b["hz"], b["difference_db"]))
                .collect()
        })
        .unwrap_or_default();
    let findings: Vec<String> = c["findings"]
        .as_array()
        .map(|f| f.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    Ok(Output::new(
        format!(
            "Render minus reference: loudness {} LU, mean |RMS| difference {} dB, centroid {} Hz. Tone by octave (dB, level taken out): {}. {}{} Render WAV: {}.",
            d["loudness"]["integrated_lu"],
            d["rms"]["mean_abs_db"],
            d["centroid"]["mean_hz"],
            bands.join(", "),
            if findings.is_empty() { String::new() } else { format!("Biggest differences: {}. ", findings.join("; ")) },
            sound_line(report),
            answer["wav"].as_str().unwrap_or_default()
        ),
        json!({
            "wav": answer["wav"],
            "reference": reference.display().to_string(),
            "tried_characters": src.tried,
            "differences": {
                "sign": "render minus reference",
                "loudness": d["loudness"],
                "rms": d["rms"],
                "centroid": {"mean_hz": d["centroid"]["mean_hz"], "mean_abs_hz": d["centroid"]["mean_abs_hz"]},
                "bands": tone["bands"].as_array().map(|b| b.iter().map(|b| json!({"hz": b["hz"], "db": b["difference_db"]})).collect::<Vec<_>>()),
                "level_movement": tone["level_movement"],
                "spectral_movement": tone["spectral_movement"],
                "notes_compared": d["notes"].as_array().map_or(0, Vec::len),
                "worst_notes": worst,
            },
            "findings": findings,
            "detail": "detail full gives every note, the centroid every 50 ms and both whole reports",
        }),
    ))
}

/// The notes that differ most (pitch, decay, missing partials), each in
/// a few numbers.
fn worst_notes(d: &Value, most: usize) -> Vec<Value> {
    let mut scored: Vec<(f64, Value)> = d["notes"]
        .as_array()
        .map(|notes| {
            notes
                .iter()
                .map(|n| {
                    let f = |v: &Value| v.as_f64().unwrap_or(0.0).abs();
                    let missing = n["missing_in_render"].as_array().map_or(0, Vec::len);
                    let extra = n["extra_in_render"].as_array().map_or(0, Vec::len);
                    let score = f(&n["fundamental_cents"]) / 10.0
                        + f(&n["decay"]["t60_ms"]) / 250.0
                        + f(&n["onset"]["attack_ms"]) / 20.0
                        + f(&n["onset"]["peak_db"]) / 3.0
                        + missing as f64 * 0.5
                        + extra as f64 * 0.25;
                    (
                        score,
                        json!({
                            "key": n["key"], "start": n["start"],
                            "pitch_cents": n["fundamental_cents"], "attack_ms": n["onset"]["attack_ms"],
                            "peak_db": n["onset"]["peak_db"], "t60_ms": n["decay"]["t60_ms"],
                            "partials_missing": missing, "partials_extra": extra,
                        }),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(most).map(|s| s.1).collect()
}

/// Arguments that ask compare_tone to render first.
const RENDER_ARGS: [&str; 13] = [
    "instrument", "definition", "files_from", "characters", "phrase", "save_phrase", "notes",
    "controls", "rate", "tail", "track", "track_state", "master",
];

fn compare_tone(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let reference = input_file(args, "reference")?;
    let asks_render = RENDER_ARGS.iter().any(|k| args.get(*k).is_some());
    let mut rendered = Value::Null;
    let render = match (args.get("render"), asks_render) {
        (Some(_), true) => {
            return Err(ToolError::arg(
                "render",
                "give render (a WAV) or an instrument or definition to render, not both",
            ))
        }
        (Some(_), false) => input_file(args, "render")?,
        (None, false) => {
            return Err(ToolError::arg(
                "render",
                "give render (a WAV), or instrument or definition (or track) and a phrase to render first",
            ))
        }
        (None, true) => {
            if ["instrument", "definition", "track", "track_state"].iter().all(|k| args.get(*k).is_none()) {
                return Err(ToolError::arg("instrument", "give the instrument (or definition, or track) to render"));
            }
            let mut call = serde_json::Map::new();
            for k in RENDER_ARGS {
                if let Some(v) = args.get(k) {
                    call.insert(k.into(), v.clone());
                }
            }
            call.insert("detail".into(), json!("minimal"));
            let out = render_phrase(ctx, &Value::Object(call))?;
            rendered = out.data.clone();
            PathBuf::from(out.data["wav"].as_str().unwrap_or_default())
        }
    };
    let job = json!({
        "job": "tone",
        "reference": reference.display().to_string(),
        "render": render.display().to_string(),
        "reference_range": args.get("reference_range").cloned().unwrap_or(Value::Null),
        "render_range": args.get("render_range").cloned().unwrap_or(Value::Null),
        "temp": ctx.scratch.work()?.display().to_string(),
        "limits": limits(ctx),
    });
    let answer = worker::run(&job, ctx.config.limits.analyze_timeout, ctx.cancel, ctx.progress)?;
    let c = &answer["comparison"];
    let bands: Vec<String> = c["bands"]
        .as_array()
        .map(|b| {
            b.iter()
                .filter(|b| b["difference_db"].is_number())
                .map(|b| format!("{} {:+}", b["hz"], b["difference_db"]))
                .collect()
        })
        .unwrap_or_default();
    let findings: Vec<String> = answer["findings"]
        .as_array()
        .map(|f| f.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    Ok(Output::new(
        format!(
            "{}Render minus reference: level {} dB; tone by octave (dB, each against its whole): {}. {} Feel: the reference {}; the render {}.",
            if rendered.is_null() { String::new() } else { format!("Rendered {} ({} LUFS). ", rendered["wav"].as_str().unwrap_or_default(), rendered["integrated_lufs"]) },
            c["level_db"],
            bands.join(", "),
            if findings.is_empty() {
                "No large difference in brightness, decay, movement, feel, width or noise.".to_owned()
            } else {
                format!("Biggest differences: {}.", findings.join("; "))
            },
            words(&c["feel"]["reference"]),
            words(&c["feel"]["render"]),
        ),
        json!({
            "reference": reference.display().to_string(),
            "render": render.display().to_string(),
            "rendered": rendered,
            "seconds": {"reference": answer["reference"], "render": answer["render"]},
            "comparison": c,
        }),
    ))
}

/// The capture report boiled down to its words, axes and verdicts.
fn analysis_brief(report: &Value) -> Value {
    let i = &report["instrument"];
    let a = &report["attitude"];
    let e = &report["environment"];
    json!({
        "source": report["source"],
        "instrument": {
            "kind": i["kind"], "description": i["description"], "confidence": i["confidence"],
            "notes": i["notes"].as_array().map_or(0, Vec::len),
            "clean_samples": i["notes"].as_array().map_or(0, |n| n.iter().filter(|n| !n["sample"].is_null()).count()),
            "could_not_measure": i["could_not_measure"],
        },
        "yardstick": report["yardstick"],
        "attitude": {
            "words": a["words"], "description": a["description"], "axes": a["axes"],
            "compression": a["dynamics"]["compression"]["verdict"],
            "saturation": a["saturation"]["verdict"],
            "could_not_measure": a["could_not_measure"],
        },
        "environment": {
            "words": e["words"], "description": e["description"], "axes": e["axes"],
            "distance": e["distance"], "could_not_measure": e["could_not_measure"],
        },
        "guidance": report["guidance"],
    })
}

fn analyze_audio(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let path = input_file(args, "path")?;
    let mut job = json!({
        "job": "analyze",
        "path": path.display().to_string(),
        "samples": ctx.config.samples.display().to_string(),
        "temp": ctx.scratch.work()?.display().to_string(),
        "limits": limits(ctx),
    });
    for key in ["min_hz", "max_hz"] {
        if let Some(v) = args.get(key) {
            job[key] = v.clone();
        }
    }
    let answer = worker::run(
        &job,
        ctx.config.limits.analyze_timeout,
        ctx.cancel,
        ctx.progress,
    )?;
    let report = &answer["report"];
    let summary = opt_str(args, "detail") == Some("summary");
    Ok(Output::new(
        answer["summary"]
            .as_str()
            .unwrap_or_default()
            .trim_end()
            .to_owned(),
        json!({
            "path": path.display().to_string(),
            "report": if summary { analysis_brief(report) } else { report.clone() },
        }),
    ))
}
