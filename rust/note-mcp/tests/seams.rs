//! The library seam, end to end: three producers write instrument folders
//! into one temporary library (the capture fitter's library writer, the
//! MCP tools, and hand-written folders, the review's cases among them),
//! and for every folder the app's own loader, the shared check and the
//! server's listing give the same verdict, with the same file and JSON
//! path. Nothing here touches the real `~/Library`.
mod common;
#[allow(dead_code, clippy::all)]
#[path = "../../instrument-lab/tests/support/mod.rs"]
mod support;

use common::{builtin_as, Server};
use note_instrument::library::{self, check_folder, Limits};
use note_instrument_lab::capture::{analyze, fit, Options as CaptureOptions};
use note_native_audio::library::{load_instrument, Budget};
use serde_json::{json, Value};
use std::path::Path;

/// A 16-bit PCM WAV with `channels` channels of a quiet ramp.
fn pcm(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames * usize::from(channels))
        .flat_map(|i| (((i % 200) as i16 - 100) * 50).to_le_bytes())
        .collect();
    header(1, rate, channels, 16, &data)
}
fn header(tag: u16, rate: u32, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
    let align = channels * bits / 8;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&tag.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(data);
    b
}

fn zoned(id: &str, files: &[&str]) -> Value {
    let mut d = builtin_as("piano", id, "Zoned");
    let n = files.len().max(1);
    d["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": files.iter().enumerate().map(|(i, file)| {
            let lo = i * 128 / n;
            let hi = (i + 1) * 128 / n - 1;
            json!({"file": file, "root_key": (lo + hi) / 2, "keys": {"lowest": lo, "highest": hi}})
        }).collect::<Vec<_>>()
    }]);
    d["voice"]["chain"] = json!([]);
    d
}

fn write(folder: &Path, files: &[(&str, Vec<u8>)]) {
    for (rel, bytes) in files {
        let path = folder.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}
fn json_bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap()
}

#[test]
fn every_producer_and_the_app_agree_on_what_plays() {
    let mut s = Server::ready("seams", &[]);
    let instruments = s.instruments();
    std::fs::create_dir_all(&instruments).unwrap();
    // id -> does the app play it?
    let mut expected: Vec<(String, bool)> = Vec::new();

    // ---- The capture fitter's library writer.
    let reference = support::known::render(
        &support::known::treated(true, true),
        &support::known::phrase(),
        None,
    );
    let report = analyze(&reference, &CaptureOptions::default());
    let options = |id: &str| fit::FitOptions {
        id: id.into(),
        name: "Seam".into(),
        ..fit::FitOptions::default()
    };
    let result = fit::fit(&report, &reference, &options("fitted-cassette")).unwrap();
    fit::library::write_library(&result, &instruments).unwrap();
    expected.push(("fitted-cassette".into(), true));
    // A 64-character id stays whole (the fitter cut it to 48, so the folder
    // was another name than the one the server published).
    let long = format!("f{}", "i".repeat(63));
    let mut renamed = result.clone();
    renamed.id = fit::id_part(&long);
    renamed.definition.as_mut().unwrap()["id"] = json!(renamed.id);
    fit::library::write_library(&renamed, &instruments).unwrap();
    expected.push((long.clone(), true));
    // A capture with no clean notes: its characters, and no definition.
    let characters = fit::fit_character(&report, &reference, &options("fitted-strum")).unwrap();
    fit::library::write_library(&characters, &instruments).unwrap();
    expected.push(("fitted-strum".into(), false));
    // A capture the app would refuse is not written at all.
    let mut builtin = result.clone();
    builtin.id = "glass".into();
    assert!(fit::library::write_library(&builtin, &instruments).is_err());
    assert!(!instruments.join("glass").exists());

    // ---- The MCP tools.
    let tone = s.dir.join("tone.wav");
    std::fs::write(&tone, pcm(48000, 1, 4800)).unwrap();
    s.ok(
        "put_instrument",
        json!({"definition": zoned("mcp-plucked", &["samples/a.wav"]),
               "samples": [{"file": "samples/a.wav", "from": tone.display().to_string()}]}),
    );
    expected.push(("mcp-plucked".into(), true));
    s.ok(
        "apply_character",
        json!({"instrument": "mcp-plucked", "character": "worn-cassette", "save_as": "mcp-worn"}),
    );
    expected.push(("mcp-worn".into(), true));
    s.ok(
        "apply_character",
        json!({"instrument": "fitted-cassette", "character": "big-hall", "save_as": "mcp-hall"}),
    );
    expected.push(("mcp-hall".into(), true));
    // What the server refuses it does not write.
    for refused in [
        json!({"definition": builtin_as("piano", "mcp-grand", "Grand")}),
        json!({"definition": builtin_as("organ", "mcp-organ", "Organ")}),
        json!({"definition": zoned("mcp-missing", &["samples/gone.wav"])}),
    ] {
        s.fails("put_instrument", refused);
    }
    for id in ["mcp-grand", "mcp-organ", "mcp-missing"] {
        assert!(!instruments.join(id).exists(), "{id}");
    }

    // ---- Hand-written folders: the review's cases.
    let tone = pcm(48000, 1, 4800);
    let hand =
        |id: &str, ok: bool, files: &[(&str, Vec<u8>)], expected: &mut Vec<(String, bool)>| {
            write(&instruments.join(id), files);
            expected.push((id.into(), ok));
        };
    hand(
        "hand-ok",
        true,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-ok", &["samples/a.wav"])),
            ),
            ("samples/a.wav", tone.clone()),
        ],
        &mut expected,
    );
    hand(
        "hand-grand",
        false,
        &[(
            "definition.json",
            json_bytes(&builtin_as("piano", "hand-grand", "Grand copy")),
        )],
        &mut expected,
    );
    hand(
        "hand-organ",
        false,
        &[(
            "definition.json",
            json_bytes(&builtin_as("organ", "hand-organ", "Organ copy")),
        )],
        &mut expected,
    );
    hand(
        "hand-mismatch",
        false,
        &[
            (
                "definition.json",
                json_bytes(&zoned("another-id", &["a.wav"])),
            ),
            ("a.wav", tone.clone()),
        ],
        &mut expected,
    );
    hand(
        "hand-three-channels",
        false,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-three-channels", &["a.wav"])),
            ),
            ("a.wav", pcm(48000, 3, 4800)),
        ],
        &mut expected,
    );
    let mut overrun = tone.clone();
    overrun.truncate(overrun.len() - 64);
    hand(
        "hand-overrun",
        false,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-overrun", &["a.wav"])),
            ),
            ("a.wav", overrun),
        ],
        &mut expected,
    );
    hand(
        "hand-too-long-at-96k",
        false,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-too-long-at-96k", &["a.wav"])),
            ),
            ("a.wav", pcm(8000, 1, 8000 * 84)),
        ],
        &mut expected,
    );
    let nan: Vec<u8> = [0.25f32, f32::NAN, -0.25, 0.5]
        .iter()
        .cycle()
        .take(4800)
        .flat_map(|x| x.to_le_bytes())
        .collect();
    hand(
        "hand-nan",
        true,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-nan", &["a.wav"])),
            ),
            ("a.wav", header(3, 48000, 1, 32, &nan)),
        ],
        &mut expected,
    );
    for (id, file) in [
        ("hand-space", "with space.wav"),
        ("hand-hidden", "samples/.a.wav"),
        ("hand-deep", "a/b/c/d/e.wav"),
    ] {
        hand(
            id,
            false,
            &[
                ("definition.json", json_bytes(&zoned(id, &[file]))),
                (file, tone.clone()),
            ],
            &mut expected,
        );
    }
    hand(
        "hand-wrong-field",
        false,
        &[
            (
                "definition.json",
                json_bytes(&zoned("hand-wrong-field", &["a.wav"])),
            ),
            ("a.wav", tone.clone()),
            (
                "environment.json",
                note_instrument::chain::character("worn-cassette")
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            ),
        ],
        &mut expected,
    );
    let mut roomy = zoned("hand-room", &["a.wav"]);
    roomy["environment"] = json!({"chain": [{"type": "reverb", "algorithm": "impulse",
                                             "impulse": {"path": "room-ir.wav"}}]});
    hand(
        "hand-room",
        true,
        &[
            ("definition.json", json_bytes(&roomy)),
            ("a.wav", tone.clone()),
            ("room-ir.wav", pcm(44100, 2, 4410)),
        ],
        &mut expected,
    );
    roomy["id"] = json!("hand-room-missing");
    hand(
        "hand-room-missing",
        false,
        &[
            ("definition.json", json_bytes(&roomy)),
            ("a.wav", tone.clone()),
        ],
        &mut expected,
    );
    #[cfg(unix)]
    {
        // An instrument folder linked to another drive plays; a file
        // linked inside one does not.
        let drive = s.dir.join("drive/hand-linked");
        write(
            &drive,
            &[
                (
                    "definition.json",
                    json_bytes(&zoned("hand-linked", &["a.wav"])),
                ),
                ("a.wav", tone.clone()),
            ],
        );
        std::os::unix::fs::symlink(&drive, instruments.join("hand-linked")).unwrap();
        expected.push(("hand-linked".into(), true));
        hand(
            "hand-link-inside",
            false,
            &[(
                "definition.json",
                json_bytes(&zoned("hand-link-inside", &["a.wav"])),
            )],
            &mut expected,
        );
        std::os::unix::fs::symlink(
            drive.join("a.wav"),
            instruments.join("hand-link-inside/a.wav"),
        )
        .unwrap();
    }

    // ---- The verdicts.
    let listed = s.ok("list_instruments", json!({}));
    let folders = library::instrument_folders(&instruments);
    assert_eq!(
        folders
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        {
            let mut ids: Vec<&str> = expected.iter().map(|(id, _)| id.as_str()).collect();
            ids.sort();
            ids
        },
        "every folder written, and only those"
    );
    for (id, plays) in &expected {
        let folder = instruments.join(id);
        let shared = check_folder(&folder, Limits::DEFAULT);
        for rate in [44100, 48000, 96000] {
            let app = load_instrument(&folder, rate, Budget::DEFAULT, usize::MAX);
            assert_eq!(app.is_ok(), *plays, "{id} at {rate}: the app's verdict");
            assert_eq!(shared.is_ok(), *plays, "{id}: the shared verdict");
            if let (Err(app), Err(shared)) = (&app, &shared) {
                assert_eq!(
                    app.issues, shared.issues,
                    "{id} at {rate}: the same problems"
                );
                assert_eq!(app.incomplete, shared.incomplete, "{id}");
            }
        }
        let entry = listed["instruments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id.as_str())
            .unwrap_or_else(|| panic!("{id} is listed: {listed}"));
        let status = if *plays { "valid" } else { "invalid" };
        assert_eq!(
            entry["status"], status,
            "{id}: the server's verdict: {entry}"
        );
        if let Err(shared) = &shared {
            let first = shared.first();
            assert_eq!(entry["problem"]["in"], first.file.as_str(), "{id}: {entry}");
            assert_eq!(
                entry["problem"]["path"],
                first.path.as_ref().map_or(Value::Null, |p| json!(p)),
                "{id}: {entry}"
            );
            assert_eq!(entry["problem"]["message"], first.message.as_str(), "{id}");
        }
    }
}
