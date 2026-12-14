//! A capture in the desktop library layout: `<dir>/<id>/` holding
//! `definition.json`, `samples/*.wav`, `capture.json` (the analysis report
//! and the fit report), `attitude.json` and `environment.json` (the two
//! characters), `room-ir.wav` for an impulse environment, and
//! `summary.txt` in plain words.
//!
//! The folder is written the library's way (`note_instrument::library`):
//! an instrument is checked with the app's own check before anything is
//! written, every file is written atomically (a hidden temporary file
//! renamed into place), recordings first and `definition.json` last, so
//! the app never loads a half-written capture and never sees a definition
//! before its recordings.
use super::{CaptureResult, IR_FILE};
use crate::wav::encode_f32_channels;
use note_instrument::library::{self, Candidate, Limits, Memory};
use serde_json::json;
use std::path::{Path, PathBuf};

fn pretty(v: &serde_json::Value) -> Vec<u8> {
    let mut s = serde_json::to_string_pretty(v).expect("JSON value");
    s.push('\n');
    s.into_bytes()
}

/// Write `result` under `dir`; returns the instrument's folder. Files are
/// 32-bit float WAVs at the recording's rate; the same result writes the
/// same bytes. A capture with an instrument the app would refuse is not
/// written: the error names the file and JSON path, as the app would.
pub fn write_library(result: &CaptureResult, dir: &Path) -> Result<PathBuf, String> {
    let folder = dir.join(&result.id);
    // Every file, in the order it is written: recordings, characters,
    // reports, the definition last.
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut files = Vec::new();
    if let Some(inst) = &result.instrument {
        for z in &inst.zones {
            let refs: Vec<&[f32]> = z.audio.iter().map(Vec::as_slice).collect();
            let bytes = encode_f32_channels(inst.rate, &refs);
            files.push(json!({
                "file": z.file,
                "what": "a zone's recording",
                "rate": inst.rate,
                "channels": z.audio.len(),
                "frames": z.audio.first().map_or(0, Vec::len),
                "bytes": bytes.len(),
            }));
            out.push((z.file.clone(), bytes));
        }
    }
    if let Some((rate, channels)) = &result.impulse {
        let refs: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
        out.push((IR_FILE.into(), encode_f32_channels(*rate, &refs)));
    }
    let attitude = pretty(&result.attitude);
    let environment = pretty(&result.environment);
    files.push(
        json!({"file": library::ATTITUDE, "what": "the attitude character (note.character/1)"}),
    );
    files.push(
        json!({"file": library::ENVIRONMENT, "what": "the environment character (note.character/1)"}),
    );
    if let Some((rate, _)) = &result.impulse {
        files.push(
            json!({"file": IR_FILE, "what": "the environment's impulse response", "rate": rate}),
        );
    }
    let definition = match (&result.definition, &result.instrument) {
        (Some(def), Some(_)) => {
            files.insert(
                0,
                json!({"file": library::DEFINITION, "what": "the sampled instrument (note.instrument/1)"}),
            );
            Some(pretty(def))
        }
        _ => None,
    };
    // The app's check, on exactly these files, before any is written.
    if let Some(def) = &definition {
        let text = |b: &[u8]| String::from_utf8(b.to_vec()).expect("JSON is UTF-8");
        let (def, att, env) = (text(def), text(&attitude), text(&environment));
        let memory = Memory {
            files: out
                .iter()
                .map(|(f, b)| (f.as_str(), b.as_slice()))
                .collect(),
            base: None,
        };
        let candidate = Candidate {
            id: &result.id,
            definition: Some(&def),
            attitude: Some(&att),
            environment: Some(&env),
        };
        library::check(&candidate, &memory, Limits::DEFAULT)
            .map_err(|r| format!("the app would not play this capture: {r}"))?;
    }
    out.push((library::ATTITUDE.into(), attitude));
    out.push((library::ENVIRONMENT.into(), environment));
    let capture = json!({
        "format": "note-capture",
        "version": 1,
        "id": result.id,
        "files": files,
        "analysis": result.analysis.to_json(),
        "fit": result.fit.to_json(),
    });
    out.push((library::CAPTURE.into(), pretty(&capture)));
    let summary = format!("{}\n{}", result.analysis.summary(), result.fit.summary());
    out.push(("summary.txt".into(), summary.into_bytes()));
    if let Some(def) = definition {
        out.push((library::DEFINITION.into(), def));
    }
    for (file, bytes) in &out {
        let path = folder.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        library::write_atomic(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(folder)
}
