//! Long calls (renders, analysis, comparisons, fits) run in a child copy
//! of this binary (`note-mcp --worker`), so a time limit or a cancellation
//! can stop them for real, and a panic or a runaway allocation in one call
//! cannot take the server down. The parent writes one job as a JSON line
//! on the child's stdin and keeps that pipe open; the child answers with
//! one JSON line on stdout and reports its stages on stderr. When the
//! parent goes away the pipe closes and the child exits.
//!
//! Everything a job does is a call into the lab: `render_phrase`,
//! `compare_to_reference`, `capture::analyze`, `capture::fit::{fit,
//! fit_character}` and `fit::library::write_library`.
use crate::error::ToolError;
use note_instrument_lab::capture::fit::{self, FitOptions, ReverbKind, RoomMode};
use note_instrument_lab::{
    audio_file, capture, compare_to_reference, render_phrase, wav, Audio, Definition, Options,
    Phrase,
};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

// ------------------------------------------------------------ the child

fn progress(message: &str) {
    let line = serde_json::to_string(&json!({"progress": message})).unwrap();
    let mut e = std::io::stderr().lock();
    let _ = writeln!(e, "{line}");
    let _ = e.flush();
}

fn s<'a>(job: &'a Value, key: &str) -> Result<&'a str, String> {
    job[key]
        .as_str()
        .ok_or_else(|| format!("job: '{key}' missing"))
}
fn path(job: &Value, key: &str) -> Result<PathBuf, String> {
    s(job, key).map(PathBuf::from)
}

/// Read a recording within the job's limits (file size, then duration).
fn read_input(job: &Value, key: &str) -> Result<Audio, String> {
    let file = path(job, key)?;
    let limit = job["limits"]["input_bytes"].as_u64().unwrap_or(u64::MAX);
    let seconds = job["limits"]["input_seconds"].as_f64().unwrap_or(f64::MAX);
    let meta = std::fs::metadata(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", file.display()));
    }
    if meta.len() > limit {
        return Err(format!(
            "{} is {} MiB; recordings are read up to {} MiB",
            file.display(),
            meta.len() / (1 << 20),
            limit / (1 << 20)
        ));
    }
    let temp = path(job, "temp")?;
    std::fs::create_dir_all(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
    let audio = audio_file::read_recording(&file, &temp)?;
    if audio.left.is_empty() {
        return Err(format!("{} holds no audio", file.display()));
    }
    if audio.seconds() > seconds {
        return Err(format!(
            "{} is {:.0} s long; recordings are read up to {seconds:.0} s (trim it first)",
            file.display(),
            audio.seconds()
        ));
    }
    Ok(audio)
}

fn write_wav(target: &Path, audio: &Audio) -> Result<u64, String> {
    let bytes = wav::encode_f32(audio.rate, &audio.left, &audio.right);
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, &bytes)
        .and_then(|()| std::fs::rename(&temp, target))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            format!("{}: {e}", target.display())
        })?;
    Ok(bytes.len() as u64)
}

fn render_job(job: &Value) -> Result<Value, String> {
    let definition = match (job["builtin"].as_str(), job["json"].as_str()) {
        (Some(id), _) => Definition::from_arg(id)?,
        (None, Some(json)) => Definition::Json(json.to_owned()),
        _ => return Err("job: no definition".into()),
    };
    let phrase = Phrase::from_value(&job["phrase"])?;
    let options = Options {
        samples: path(job, "samples")?,
        folder: job["folder"].as_str().map(PathBuf::from),
    };
    let wav_path = path(job, "wav")?;
    progress("rendering");
    let (report, audio, comparison) = match job["reference"].as_str() {
        None => {
            let mut r = render_phrase(&definition, &phrase, &options)?;
            // A live track's strips, master and output stage, then measured
            // again: the report is what the track plays.
            if job["post"].is_object() {
                progress("the track's strip, the master and the output stage");
                crate::post::apply(&mut r.audio, &job["post"])?;
                r.report.analysis = note_instrument_lab::analyze(&r.audio, &phrase.notes);
            }
            (r.report.to_json(), r.audio, None)
        }
        Some(_) => {
            progress("reading the reference");
            let reference = read_input(job, "reference")?;
            progress("rendering at the reference's rate");
            let c = compare_to_reference(&definition, &phrase, &reference, &options)?;
            let differences = c.differences();
            let reference_json = c.reference.to_json();
            progress("comparing the tone");
            let (tone, findings) =
                crate::tone::compare(&crate::tone::profile(&reference), &crate::tone::profile(&c.render.audio));
            (
                c.render.report.to_json(),
                c.render.audio,
                Some(json!({"reference": reference_json, "differences": differences,
                            "tone": tone, "findings": findings})),
            )
        }
    };
    let bytes = write_wav(&wav_path, &audio)?;
    Ok(json!({
        "report": report,
        "comparison": comparison,
        "wav": wav_path.display().to_string(),
        "wav_bytes": bytes,
        "rate": audio.rate,
        "seconds": audio.seconds(),
    }))
}

/// `compare_tone`: two recordings' tone, no notes needed.
fn tone_job(job: &Value) -> Result<Value, String> {
    progress("reading the reference");
    let reference = read_input(job, "reference")?;
    progress("reading the render");
    let render = read_input(job, "render")?;
    let cut = |a: &Audio, key: &str| {
        crate::tone::excerpt(a, job[key]["from"].as_f64(), job[key]["to"].as_f64())
    };
    let (reference, render) = (cut(&reference, "reference_range"), cut(&render, "render_range"));
    progress("measuring the reference");
    let a = crate::tone::profile(&reference);
    progress("measuring the render");
    let b = crate::tone::profile(&render);
    let (comparison, findings) = crate::tone::compare(&a, &b);
    Ok(json!({
        "comparison": comparison,
        "findings": findings,
        "reference": {"seconds": a.seconds, "sounding_seconds": a.sounding_seconds},
        "render": {"seconds": b.seconds, "sounding_seconds": b.sounding_seconds},
    }))
}

fn analysis_options(job: &Value) -> capture::Options {
    let mut o = capture::Options::default();
    if let Some(v) = job["min_hz"].as_f64() {
        o.min_hz = v;
    }
    if let Some(v) = job["max_hz"].as_f64() {
        o.max_hz = v;
    }
    o
}

fn analyze_job(job: &Value) -> Result<Value, String> {
    progress("reading the recording");
    let audio = read_input(job, "path")?;
    progress("analyzing");
    let report = capture::analyze(&audio, &analysis_options(job));
    // The tone words' yardstick: the built-ins on the same notes.
    let (yardstick, reading) = match job["samples"].as_str() {
        Some(samples) => {
            progress("rendering the built-ins on the same notes");
            crate::yardstick::measure(&audio, &report, Path::new(samples))
        }
        None => (Value::Null, None),
    };
    let mut summary = report.summary();
    if let Some(r) = reading {
        summary = format!("{}\nYardstick: {r}\n", summary.trim_end());
    }
    let mut report_json = report.to_json();
    report_json["yardstick"] = yardstick;
    Ok(json!({"report": report_json, "summary": summary}))
}

fn capture_job(job: &Value) -> Result<Value, String> {
    progress("reading the recording");
    let audio = read_input(job, "recording")?;
    let options = FitOptions {
        room: match s(job, "room")? {
            "baked" => RoomMode::Baked,
            "dry" => RoomMode::Dry,
            _ => RoomMode::Auto,
        },
        reverb: match s(job, "reverb")? {
            "impulse" => ReverbKind::Impulse,
            _ => ReverbKind::Algorithmic,
        },
        rounds: job["rounds"].as_u64().unwrap_or(3) as usize,
        samples: path(job, "samples")?,
        probe: None,
        id: s(job, "id")?.to_owned(),
        name: s(job, "name")?.to_owned(),
        scratch: Some(path(job, "work")?),
        analysis: analysis_options(job),
    };
    progress("analyzing the recording");
    let report = capture::analyze(&audio, &options.analysis);
    progress("fitting in closed loops through render_phrase");
    let mut result = if job["character_only"].as_bool() == Some(true) {
        fit::fit_character(&report, &audio, &options)?
    } else {
        fit::fit(&report, &audio, &options)?
    };
    // No noise unless asked; a character also gets the record's treatment.
    let left_out = if job["include_noise"].as_bool() == Some(true) {
        Vec::new()
    } else {
        crate::treatment::strip_noise(&mut result)
    };
    let treatment = if job["character_only"].as_bool() == Some(true) {
        let target = job["target"]["json"].as_str().map(|j| crate::treatment::Target {
            id: job["target"]["id"].as_str().unwrap_or("instrument").to_owned(),
            json: j.to_owned(),
            folder: job["target"]["folder"].as_str().map(PathBuf::from),
            why: "the instrument the character is applied to".into(),
        });
        crate::treatment::fit_treatment(&audio, &report, &options.samples, target, &mut result, &progress)
    } else {
        Value::Null
    };
    progress("writing the staged folder");
    let staging = path(job, "staging")?;
    // The builder made it (the Sound panel lists it under Builder).
    if let Some(def) = result.definition.as_mut() {
        def["origin"] = json!("builder");
    }
    let folder = fit::library::write_library(&result, &staging)?;
    Ok(json!({
        "folder": folder.display().to_string(),
        "has_definition": result.definition.is_some(),
        "zones": result.instrument.as_ref().map_or(0, |i| i.zones.len()),
        "impulse": result.impulse.is_some(),
        "attitude": result.attitude,
        "environment": result.environment,
        "fit": result.fit.to_json(),
        "fit_summary": result.fit.summary(),
        "analysis_summary": result.analysis.summary(),
        "kind": result.analysis.instrument.kind,
        "guidance": result.analysis.guidance,
        "left_out": left_out,
        "treatment": treatment,
    }))
}

/// `note-mcp --worker`: run one job from stdin, answer on stdout.
pub fn main() -> ! {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        std::process::exit(2);
    }
    // The parent holds the pipe open while it waits; when it closes (the
    // server stopped or gave up), stop too.
    std::thread::spawn(|| {
        let mut sink = Vec::new();
        let _ = std::io::stdin().lock().read_to_end(&mut sink);
        std::process::exit(3);
    });
    let outcome = std::panic::catch_unwind(|| {
        let job: Value =
            serde_json::from_str(&line).map_err(|e| format!("job: not valid JSON: {e}"))?;
        match job["job"].as_str() {
            Some("render") => render_job(&job),
            Some("master") => crate::tools::mastering::render(&job, progress),
            Some("analyze") => analyze_job(&job),
            Some("drum_reference") => {
                let file = path(&job, "path")?;
                let bytes = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
                if bytes > job["limits"]["input_bytes"].as_u64().unwrap_or(0) {
                    return Err("reference exceeds the configured input file size limit".into());
                }
                progress("transcribing the drum reference");
                crate::drum_reference::analyze(
                    &file,
                    job["start_seconds"].as_f64(),
                    job["bars"].as_u64().unwrap_or(1) as u8,
                    job["bpm"].as_f64(),
                    job["limits"]["input_seconds"].as_f64().unwrap_or(60.0),
                )
            }
            Some("tone") => tone_job(&job),
            Some("capture") => capture_job(&job),
            other => Err(format!("job: unknown kind {other:?}")),
        }
    });
    let answer = match outcome {
        Ok(Ok(v)) => json!({"ok": v}),
        Ok(Err(e)) => json!({"error": e}),
        Err(p) => {
            let what = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_else(|| "a panic".into());
            json!({"error": format!("internal error in the worker: {what}")})
        }
    };
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", serde_json::to_string(&answer).unwrap());
    let _ = out.flush();
    std::process::exit(0);
}

// ----------------------------------------------------------- the parent

/// Run `job` in a worker. `report` hears each stage and a heartbeat while
/// a stage runs long; `cancel` stops the child.
pub fn run(
    job: &Value,
    timeout: Duration,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(&str),
) -> Result<Value, ToolError> {
    let exe = std::env::current_exe()
        .map_err(|e| ToolError::new(format!("cannot find this server's binary: {e}")))?;
    let mut child = Command::new(exe)
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ToolError::new(format!("cannot start a worker: {e}")))?;
    let mut stdin = child.stdin.take().expect("piped");
    let mut text = serde_json::to_string(job).expect("JSON value");
    text.push('\n');
    if let Err(e) = stdin
        .write_all(text.as_bytes())
        .and_then(|()| stdin.flush())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ToolError::new(format!(
            "cannot send the job to the worker: {e}"
        )));
    }
    let mut stdout = child.stdout.take().expect("piped");
    let out_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let (tx, rx) = mpsc::channel::<String>();
    let stderr = child.stderr.take().expect("piped");
    let err_thread = std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        for line in std::io::BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
        {
            match serde_json::from_str::<Value>(&line)
                .ok()
                .and_then(|v| v["progress"].as_str().map(String::from))
            {
                Some(stage) => {
                    let _ = tx.send(stage);
                }
                None => {
                    tail.push(line);
                    if tail.len() > 20 {
                        tail.remove(0);
                    }
                }
            }
        }
        tail.join("\n")
    });
    let started = Instant::now();
    let mut stage = String::from("working");
    let mut stage_started = Instant::now();
    let mut last_beat = Instant::now();
    let stopped = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(s) => {
                report(&s);
                stage = s;
                stage_started = Instant::now();
                last_beat = Instant::now();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // stderr closed: the child is ending.
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(20))
            }
        }
        if let Ok(Some(_)) = child.try_wait() {
            break None;
        }
        if cancel.load(Ordering::Acquire) {
            break Some("cancelled by the client");
        }
        if started.elapsed() > timeout {
            break Some("timed out");
        }
        if last_beat.elapsed() >= Duration::from_secs(2) {
            last_beat = Instant::now();
            report(&format!(
                "{stage} ({} s)",
                stage_started.elapsed().as_secs()
            ));
        }
    };
    if stopped.is_some() {
        let _ = child.kill();
    }
    let status = child.wait();
    drop(stdin);
    let out = out_thread.join().unwrap_or_default();
    let tail = err_thread.join().unwrap_or_default();
    if let Some(why) = stopped {
        return Err(ToolError::new(if why == "timed out" {
            format!(
                "timed out after {:.0} s; the server stopped the work (nothing was written to \
                 the library)",
                timeout.as_secs_f64()
            )
        } else {
            format!("{why}; the server stopped the work")
        }));
    }
    let answer: Value = serde_json::from_str(out.trim()).map_err(|_| {
        ToolError::new(format!(
            "the worker stopped without an answer ({}){}",
            status.map_or_else(|e| e.to_string(), |s| s.to_string()),
            if tail.is_empty() {
                String::new()
            } else {
                format!(": {tail}")
            }
        ))
    })?;
    if let Some(e) = answer["error"].as_str() {
        return Err(ToolError::new(e.to_owned()));
    }
    Ok(answer["ok"].clone())
}
