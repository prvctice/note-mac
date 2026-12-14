//! Capture over MCP on synthetic recordings from the lab's known-answer
//! generators (`rust/instrument-lab/tests/support`): a recording becomes a
//! library instrument and a pair of characters; a strum gives no
//! instrument; a fit past its time limit or cancelled stops for real and
//! leaves the library as it was.
mod common;
#[allow(dead_code, clippy::all)]
#[path = "../../instrument-lab/tests/support/mod.rs"]
mod support;

use common::{files, Server};
use note_instrument_lab::wav;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The lab's known "cassette in a room": a modal string through drive,
/// tape (wow, flutter, HF loss, hiss) and a compressor, in a 1.1 s room,
/// playing three held notes and four stopped ones.
fn cassette(dir: &Path) -> PathBuf {
    let audio = support::known::render(
        &support::known::treated(true, true),
        &support::known::phrase(),
        None,
    );
    let path = dir.join("cassette-take.wav");
    wav::write_f32(&path, audio.rate, &audio.left, &audio.right).unwrap();
    path
}

/// Three-note strums, a few times: a character, but no clean notes.
fn strum(dir: &Path) -> PathBuf {
    let rate = 48000.0;
    let mut out = vec![0.0; support::samples(rate, 9.0)];
    for (i, at) in [0.3, 2.5, 4.7, 6.9].iter().enumerate() {
        for (j, hz) in [196.0, 246.94, 293.66].iter().enumerate() {
            let note = support::pluck(rate, *hz, 2.0, 0.996, None, (i * 3 + j) as u64 + 1);
            support::mix(&mut out, &note, rate, at + 0.012 * j as f64, 0.3);
        }
    }
    let x: Vec<f32> = out.iter().map(|v| *v as f32).collect();
    let path = dir.join("strum.wav");
    wav::write_f32(&path, 48000, &x, &x).unwrap();
    path
}

fn no_staging_left(s: &Server) {
    let staging = s.instruments().join(".note-mcp-staging");
    assert!(files(&staging).is_empty(), "{:?}", files(&staging));
}

#[test]
fn a_recording_becomes_a_library_instrument_and_characters() {
    let mut s = Server::ready("capture", &[]);
    let take = cassette(&s.dir);

    // With a progress token, the fit reports its stages.
    let id = s.next_id();
    s.send(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
        "name": "capture_instrument",
        "arguments": {"recording": take.display().to_string(), "id": "known-cassette", "name": "Known cassette"},
        "_meta": {"progressToken": "fit-1"}}}));
    let r = s.wait_for(id);
    let result = &r["result"];
    assert_eq!(result["isError"], false, "{}", result["content"][0]["text"]);
    let progress: Vec<&Value> = s
        .notifications
        .iter()
        .filter(|n| n["method"] == "notifications/progress")
        .collect();
    assert!(progress.len() >= 4, "{progress:?}");
    assert!(progress
        .iter()
        .all(|p| p["params"]["progressToken"] == "fit-1"));
    let counts: Vec<u64> = progress
        .iter()
        .map(|p| p["params"]["progress"].as_u64().unwrap())
        .collect();
    assert!(
        counts.windows(2).all(|w| w[1] > w[0]),
        "progress only rises: {counts:?}"
    );
    assert!(progress
        .iter()
        .any(|p| p["params"]["message"].as_str().unwrap().contains("fitting")));

    // The library folder, as the app reads it.
    let c = &result["structuredContent"];
    let folder = s.instruments().join("known-cassette");
    let on_disk = files(&folder);
    for f in [
        "definition.json",
        "attitude.json",
        "environment.json",
        "capture.json",
        "summary.txt",
    ] {
        assert!(on_disk.contains(&f.to_owned()), "{f} in {on_disk:?}");
    }
    let samples: Vec<&String> = on_disk
        .iter()
        .filter(|f| f.starts_with("samples/"))
        .collect();
    assert!(!samples.is_empty(), "{on_disk:?}");
    let mut listed: Vec<String> = c["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk);
    let def = std::fs::read_to_string(folder.join("definition.json")).unwrap();
    let compiled = note_instrument::compile(&def).unwrap();
    assert_eq!(compiled.id(), "known-cassette");
    for z in compiled.sample_zones().unwrap() {
        assert!(folder.join(&z.file).is_file(), "{}", z.file);
    }
    for f in ["attitude.json", "environment.json"] {
        note_instrument::compile_character(&std::fs::read_to_string(folder.join(f)).unwrap())
            .unwrap();
    }
    // The fit report, with what it could not reproduce.
    assert!(!c["fit"]["entries"].as_array().unwrap().is_empty());
    assert!(c["could_not"].is_array());
    assert!(c["fit"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["quantity"] == "rt60_s"));
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Captured 'known-cassette'"));
    no_staging_left(&s);

    // It lists, loads with its folder characters and plays.
    let l = s.ok("list_instruments", json!({}));
    let entry = &l["instruments"][0];
    assert_eq!(entry["id"], "known-cassette");
    assert_eq!(entry["status"], "valid");
    assert_eq!(entry["captured"], true);
    let g = s.ok("get_instrument", json!({"id": "known-cassette"}));
    assert!(g["folder_characters"]["attitude"].is_object());
    assert!(g["capture_fit"]["entries"].is_array());
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "known-cassette", "tail": 1,
        "notes": [{"key": 57, "velocity": 0.8, "start": 0, "duration": 1}]}),
    );
    assert!(r["report"]["loudness"]["integrated_lufs"].as_f64().unwrap() > -60.0);
    let d = s.ok(
        "describe_parameters",
        json!({"instrument": "known-cassette"}),
    );
    assert!(!d["parameters"].as_array().unwrap().is_empty());

    // Not over an existing instrument unless asked.
    let e = s.fails(
        "capture_instrument",
        json!({"recording": take.display().to_string(), "id": "known-cassette"}),
    );
    assert_eq!(e["path"], "$.id");

    // The same take's character, saved and put on a built-in as a new
    // library instrument.
    let ch = s.ok(
        "capture_character",
        json!({"recording": take.display().to_string(), "id": "tape-room",
                                               "apply_to": "rhodes", "save_as": "rhodes-tape"}),
    );
    assert_eq!(ch["attitude"]["field"], "attitude");
    assert_eq!(ch["environment"]["field"], "environment");
    for f in ["tape-room-attitude", "tape-room-environment"] {
        assert!(
            s.lib().join(format!("characters/{f}.json")).is_file(),
            "{f}"
        );
    }
    let g = s.ok("get_instrument", json!({"id": "rhodes-tape"}));
    assert_eq!(
        g["definition"]["attitude"]["character"],
        "tape-room-attitude"
    );
    assert_eq!(
        g["definition"]["environment"]["character"],
        "tape-room-environment"
    );
    let rhodes: Value = serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    assert_eq!(
        g["definition"]["voice"], rhodes["voice"],
        "the Rhodes stays the Rhodes"
    );
    let lc = s.ok("list_characters", json!({}));
    assert!(lc["characters"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "tape-room-attitude"));
    no_staging_left(&s);
}

#[test]
fn a_strum_gives_a_character_but_no_instrument() {
    let mut s = Server::ready("strum", &[]);
    let take = strum(&s.dir);
    let e = s.fails(
        "capture_instrument",
        json!({"recording": take.display().to_string(), "id": "strummed"}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("capture_character"),
        "{e}"
    );
    assert!(e["details"]["fit"]["could_not"].is_array());
    assert!(!s.instruments().join("strummed").exists());
    no_staging_left(&s);
    let c = s.ok(
        "capture_character",
        json!({"recording": take.display().to_string(), "id": "strum", "save": false}),
    );
    assert_eq!(c["saved"], json!([]));
    assert!(c["attitude"]["words"].is_array());
    assert!(!s.lib().join("characters").exists());
}

#[test]
fn a_fit_past_its_time_limit_stops_and_the_server_carries_on() {
    let mut s = Server::ready("timeout", &["--timeout", "0.3"]);
    let take = cassette(&s.dir);
    let e = s.fails(
        "capture_instrument",
        json!({"recording": take.display().to_string(), "id": "too-slow"}),
    );
    assert!(e["message"].as_str().unwrap().contains("timed out"), "{e}");
    assert!(!s.instruments().join("too-slow").exists());
    no_staging_left(&s);
    assert_eq!(s.request("ping", json!({}))["result"], json!({}));
    s.ok("list_characters", json!({}));
}

#[test]
fn a_cancelled_fit_stops_and_gets_no_answer() {
    let mut s = Server::ready("cancel", &[]);
    let take = cassette(&s.dir);
    let id = s.next_id();
    s.send(
        &json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
        "name": "capture_instrument",
        "arguments": {"recording": take.display().to_string(), "id": "cancelled"}}}),
    );
    std::thread::sleep(Duration::from_millis(400));
    // A ping is answered while the fit runs.
    let ping = s.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));
    s.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                   "params": {"requestId": id, "reason": "changed my mind"}}),
    );
    // The executor is free again soon, and the fit never answers.
    let started = std::time::Instant::now();
    s.ok("list_characters", json!({}));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the fit was stopped, not finished"
    );
    assert!(s.try_recv(Duration::from_millis(300)).is_none());
    assert!(!s.instruments().join("cancelled").exists());
    no_staging_left(&s);
}
