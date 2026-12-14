//! The engineer's second round (ENGINEER-FEEDBACK-2026-11-15): each test
//! here would have caught one complaint. Temporary library, scratch and
//! support folders only.
mod common;
#[allow(dead_code, clippy::all)]
#[path = "../../instrument-lab/tests/support/mod.rs"]
mod support;

use common::Server;
use note_instrument_lab::wav;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn text_len(r: &Value) -> usize {
    r["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).map(str::len).sum()
}

/// A quiet, near-mono held pad with no silence anywhere (the right channel
/// a touch quieter and a hair different).
fn near_mono(dir: &Path) -> PathBuf {
    let rate = 48000u32;
    let n = rate as usize * 6;
    let mut seed = 7u64;
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / f64::from(rate);
        let x: f64 = (1..10).map(|h| (2.0 * std::f64::consts::PI * 196.0 * h as f64 * t).sin() / h as f64).sum::<f64>()
            * 0.02 * (0.6 + 0.4 * (2.0 * std::f64::consts::PI * 0.3 * t).sin());
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let e = ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 1e-5;
        left.push(x as f32);
        right.push((x * 0.97 + e) as f32);
    }
    let path = dir.join("near-mono.wav");
    wav::write_f32(&path, rate, &left, &right).unwrap();
    path
}

#[test]
fn a_near_mono_render_reads_mono_and_music_without_silence_has_no_floor() {
    let mut s = Server::ready("fb2-stereo", &[]);
    let take = near_mono(&s.dir);
    let t = s.ok("compare_tone", json!({"reference": take, "render": take}));
    let c = &t["comparison"];
    for side in ["reference", "render"] {
        let st = &c["stereo"][side];
        assert!(st["correlation"].as_f64().unwrap() > 0.99, "{st}");
        assert!(st["width"].as_f64().unwrap() < 0.05, "{st}");
        let floor = &c["noise_floor"][side];
        assert_eq!(floor["found"], false, "{floor}");
        assert!(floor["why"].as_str().unwrap().starts_with("none found"), "{floor}");
    }
    let findings = c["findings"].as_array().unwrap();
    assert!(!findings.iter().any(|f| f.as_str().unwrap().contains("noise")), "{findings:?}");
    // The feel is in words on both sides.
    assert!(c["feel"]["render"]["words"].as_array().is_some_and(|w| !w.is_empty()), "{}", c["feel"]);
}

#[test]
fn renders_are_small_on_request_phrases_have_names_and_tone_is_one_call() {
    let mut s = Server::ready("fb2-render", &[]);
    let notes: Vec<Value> = (0..32)
        .map(|i| json!({"key": 55 + (i * 5) % 19, "velocity": 0.7, "start": i as f64 * 0.25, "duration": 0.22}))
        .collect();
    // Minimal: the path, loudness and peak only.
    let r = s.call("render_phrase", json!({"instrument": "rhodes", "notes": notes, "tail": 1, "detail": "minimal", "save_phrase": "walk"}));
    assert_eq!(r["isError"], false, "{}", r["content"][0]["text"]);
    assert!(text_len(&r) < 800, "minimal is {} characters", text_len(&r));
    let m = &r["structuredContent"];
    assert!(m["wav"].is_string() && m["integrated_lufs"].is_number() && m["true_peak_dbtp"].is_number(), "{m}");
    assert!(m.get("report").is_none());
    // The summary lists at most 12 notes.
    let sum = s.ok("render_phrase", json!({"instrument": "rhodes", "phrase": "walk", "tail": 1}));
    assert_eq!(sum["report"]["notes"].as_array().unwrap().len(), 12);
    assert_eq!(sum["report"]["notes_measured"], 32);
    // The saved phrase is a file in the library's phrases/ folder.
    assert!(s.lib().join("phrases/walk.json").is_file());
    // compare_tone renders an instrument on the saved phrase itself.
    let t = s.ok("compare_tone", json!({"reference": m["wav"], "instrument": "rhodes", "phrase": "walk", "tail": 1}));
    assert!(t["rendered"]["wav"].is_string(), "{}", t["rendered"]);
    assert!(t["comparison"]["level_db"].as_f64().unwrap().abs() < 0.1, "the same sound: {}", t["comparison"]["level_db"]);
    // An unknown name says which ones there are; render and an instrument
    // together are refused.
    let e = s.fails("compare_tone", json!({"reference": m["wav"], "instrument": "rhodes", "phrase": "nope"}));
    assert!(e["message"].as_str().unwrap().contains("walk"), "{e}");
    s.fails("compare_tone", json!({"reference": m["wav"], "render": m["wav"], "instrument": "rhodes"}));
}

#[test]
fn schemas_list_what_the_results_tell_the_assistant_to_pass() {
    let mut s = Server::ready("fb2-schema", &[]);
    let tools = s.request("tools/list", json!({}))["result"]["tools"].clone();
    let schema = |name: &str| {
        tools.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["inputSchema"]["properties"].clone()
    };
    for name in ["render_phrase", "compare_tone"] {
        let p = schema(name);
        for key in ["track", "track_state", "master", "instrument", "definition", "phrase", "save_phrase"] {
            assert!(p.get(key).is_some(), "{name} lists {key}");
        }
        assert_eq!(p["phrase"]["type"], json!(["object", "string"]));
    }
    assert!(schema("render_phrase")["detail"]["enum"].as_array().unwrap().contains(&json!("minimal")));
    for name in ["capture_character", "capture_instrument"] {
        assert!(schema(name).get("include_noise").is_some(), "{name}");
    }
}

#[test]
fn instruments_carry_the_names_the_app_shows() {
    let mut s = Server::ready("fb2-names", &[]);
    let l = s.ok("list_instruments", json!({}));
    let find = |list: &str, id: &str| l[list].as_array().unwrap().iter().find(|v| v["id"] == id).cloned().unwrap();
    // "Grand piano" is not in the app; it opens as the stock Piano.
    let piano = find("builtins", "piano");
    assert_eq!(piano["name"], "Grand piano");
    assert_eq!(piano["app"]["shown"], false);
    assert_eq!(piano["app"]["opens_as"]["name"], "Piano");
    let stock = find("stock", "note-piano");
    assert_eq!(stock["app"]["shown"], true);
    assert_eq!(stock["app"]["name"], "Piano");
    // Every stock name is the suite definition's own name, in the panel's order.
    for (i, (id, source)) in note_instrument::SUITE.iter().enumerate() {
        let v = find("stock", id);
        let name = note_instrument::compile(source).unwrap().metadata().name.clone();
        assert_eq!(v["app"]["name"], json!(name));
        assert_eq!(v["app"]["position"], i + 1);
    }
    // The stock instruments resolve, read-only.
    let g = s.ok("get_instrument", json!({"id": "note-electric-piano"}));
    assert_eq!(g["info"]["app"]["name"], "Electric piano");
    let mut d: Value = serde_json::from_str(note_instrument::suite("note-bells").unwrap()).unwrap();
    d["id"] = json!("note-bells");
    s.fails("put_instrument", json!({"definition": d}));
    // A builder instrument says where the person finds it, and that its
    // live state is not known.
    let mut mine = common::builtin_as("glass", "my-bells", "My bells");
    mine["origin"] = json!("builder");
    let p = s.call("put_instrument", json!({"definition": mine}));
    assert_eq!(p["isError"], false, "{}", p["content"][0]["text"]);
    let text = p["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("'My bells'") && text.contains("Builder folder"), "{text}");
    assert_eq!(p["structuredContent"]["live"]["known"], false);
    // A character says where it shows (and that a normal launch shows none).
    let c = s.call("put_character", json!({"character": {"format": "note.character/1", "field": "attitude", "id": "soft-glue",
        "name": "Soft glue", "description": "A gentle glue.", "words": ["gentle"], "axes": {"x": 0.5, "y": 0.5},
        "chain": [{"type": "compressor", "id": "glue", "threshold_db": -20, "ratio": 2}]}}));
    assert_eq!(c["isError"], false, "{}", c["content"][0]["text"]);
    let text = c["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("NOTE_PRO") && text.contains("save_as"), "{text}");
}

#[test]
fn list_blocks_describes_the_voice_families_from_the_engine() {
    let mut s = Server::ready("fb2-blocks", &[]);
    let r = s.call("list_blocks", json!({}));
    let v = &r["structuredContent"]["voice_families"];
    let modal = v["families"].as_array().unwrap().iter().find(|f| f["family"] == "modal").unwrap();
    assert_eq!(modal["sources"], json!(["modal", "partials", "bowed"]));
    assert_eq!(modal["source_slots"], note_dsp::instrument::MAX_SOURCES);
    assert!(modal["chain_blocks"].as_array().unwrap().contains(&json!("tremolo")));
    assert!(modal["rules"].as_array().unwrap().iter().any(|r| r.as_str().unwrap().contains("lowpass, before any tremolo")), "{modal}");
    for f in v["families"].as_array().unwrap() {
        assert!(!f["rules"].as_array().unwrap().is_empty() || f["sources"].is_array(), "{f}");
    }
    for source in ["partials", "bowed"] {
        assert!(v["sources"][source]["description"].as_str().is_some_and(|d| d.len() > 40), "{source}");
        assert!(!v["sources"][source]["fields"].as_array().unwrap().is_empty());
    }
    assert!(r["content"][0]["text"].as_str().unwrap().contains("11 source slots"), "the summary says it");
    assert!(r["structuredContent"].get("schema").is_none(), "no schemas by default");
}

/// A piano is built on the resonator family, and the assistant is told so:
/// list_blocks names the family's use, how to start one from note-piano and
/// every parameter a definition may shape, with the engine's own ranges and
/// defaults; the server's instructions say the same, with every source
/// parameter by name. A copy of note-piano under a new id validates, renders
/// and writes as a library instrument.
#[test]
fn a_piano_is_built_on_the_resonator_family_and_the_assistant_is_told_so() {
    let mut s = Server::ready("fb2-piano", &[]);
    let r = s.call("list_blocks", json!({}));
    let v = &r["structuredContent"]["voice_families"];
    let piano = v["families"].as_array().unwrap().iter().find(|f| f["family"] == "resonator").unwrap();
    assert!(piano["examples"].as_array().unwrap().contains(&json!("note-piano")), "{piano}");
    assert!(piano["use"].as_str().unwrap().contains("piano-like"), "{piano}");
    assert!(piano["start_from"].as_str().unwrap().contains("note-piano"), "{piano}");
    let table = note_instrument::compile::RESONATOR_PARAMETERS;
    let listed = piano["parameters"].as_array().unwrap();
    assert_eq!(listed.len(), table.len());
    for (p, l) in table.iter().zip(listed) {
        assert_eq!(l["name"], p.name);
        assert_eq!(l["default"], json!(p.default));
        assert_eq!((l["min"].as_f64(), l["max"].as_f64()), (p.range.map(|r| r.0), p.range.map(|r| r.1)));
    }
    let text = r["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("start one: get_instrument note-piano") && text.contains("hardness -2..=2"), "{text}");
    // The Describe a sound skill: the family, where to start, and every source parameter.
    let skill = s.ok("get_skill", json!({"name": "make-an-instrument"}));
    let instructions = skill["text"].as_str().unwrap().to_owned();
    assert!(instructions.contains("resonator family") && instructions.contains("get_instrument note-piano"));
    for p in table.iter().filter(|p| p.at == "source") {
        assert!(instructions.contains(&format!("`{}`", p.name)), "the skill names {}", p.name);
    }
    // The standing preferences stay in the base instructions.
    let mut fresh = Server::start("fb2-piano-init", &[]);
    let init = fresh.initialize("2025-11-25");
    let base = init["result"]["instructions"].as_str().unwrap().to_owned();
    for kept in ["No hiss", "not \"muted\"", "Slow, deep, audible movement"] {
        assert!(base.contains(kept), "the standing preference stays: {kept}");
    }
    // A copy of note-piano under a new id: it validates, renders and writes.
    let mut copy = s.ok("get_instrument", json!({"id": "note-piano"}))["definition"].clone();
    copy["id"] = json!("radio-grand-test");
    copy["name"] = json!("Radio grand test");
    copy["voice"]["sources"][0]["hardness"] = json!(0.6);
    copy["voice"]["sources"][0]["felt"] = json!(0.2);
    let checked = s.call("validate_instrument", json!({"definition": copy}));
    assert_eq!(checked["isError"], false, "{checked}");
    s.ok("render_phrase", json!({"definition": copy, "detail": "minimal",
        "notes": [{"key": 60, "velocity": 0.7, "start": 0.0, "duration": 0.5}]}));
    s.ok("put_instrument", json!({"definition": copy}));
    assert!(s.lib().join("instruments/radio-grand-test/definition.json").is_file());
}

/// The lab's known cassette take: tape with hiss and an always-on floor.
fn cassette(dir: &Path) -> PathBuf {
    let audio = support::known::render(&support::known::treated(true, true), &support::known::phrase(), None);
    let path = dir.join("cassette-take.wav");
    wav::write_f32(&path, audio.rate, &audio.left, &audio.right).unwrap();
    path
}

fn noise_in(chain: &Value) -> Vec<String> {
    chain
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| match b["type"].as_str() {
            Some("noise_floor") => Some("noise_floor".to_owned()),
            Some("tape") if b["hiss_db"] != json!(-120) => Some(format!("tape hiss {}", b["hiss_db"])),
            _ => None,
        })
        .collect()
}

#[test]
fn capture_character_adds_no_noise_unless_asked_and_fits_the_treatment() {
    let mut s = Server::ready("fb2-capture", &[]);
    let take = cassette(&s.dir);
    let c = s.ok("capture_character", json!({"recording": take, "id": "tape-take", "apply_to": "rhodes", "save_as": "tape-rhodes", "rounds": 1}));
    assert!(noise_in(&c["attitude"]["chain"]).is_empty(), "{}", c["attitude"]["chain"]);
    assert!(noise_in(&c["environment"]["chain"]).is_empty());
    let left = c["left_out"].as_array().unwrap();
    assert!(left.iter().any(|l| l.as_str().unwrap().contains("include_noise")), "{left:?}");
    // The saved character and the instrument it made carry none either.
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(s.lib().join("characters/tape-take-attitude.json")).unwrap()).unwrap();
    assert!(noise_in(&saved["chain"]).is_empty());
    let made = s.ok("get_instrument", json!({"id": "tape-rhodes"}));
    let eff = if made["effective"].is_null() { &made["definition"] } else { &made["effective"] };
    assert!(noise_in(&eff["attitude"]["chain"]).is_empty(), "{}", eff["attitude"]);
    // The treatment: held against the instrument it is applied to, and it
    // says what it fitted and what it left out.
    let t = &c["treatment"];
    assert_eq!(t["against"]["id"], "rhodes", "{t}");
    assert!(t["fitted"].is_array() && t["left_out"].is_array(), "{t}");
    assert!(t["reading"].is_string() || !t["fitted"].as_array().unwrap().is_empty(), "{t}");
    for f in t["fitted"].as_array().unwrap() {
        let id = f["block"].as_str().unwrap().split(' ').next().unwrap().trim_start_matches("attitude.");
        assert!(c["attitude"]["chain"].as_array().unwrap().iter().any(|b| b["id"] == id), "{f} in the chain");
    }
    // Asked for, the noise comes back.
    let n = s.ok("capture_character", json!({"recording": take, "id": "tape-noisy", "include_noise": true, "rounds": 1}));
    assert!(!noise_in(&n["attitude"]["chain"]).is_empty(), "{}", n["attitude"]["chain"]);
    assert!(n["left_out"].as_array().unwrap().is_empty());
}

/// `live` reads the running app's live state file (docs/library/
/// LIVE-STATUS.md): unknown without it or for an instrument the app has
/// not read; known, with the app's own state and reason, when it has.
#[test]
fn live_reads_what_the_running_app_made_of_each_instrument() {
    let mut s = Server::ready("fb2-live", &[]);
    let mut mine = common::builtin_as("glass", "my-bells", "My bells");
    mine["origin"] = json!("builder");
    let p = s.ok("put_instrument", json!({"definition": mine}));
    assert_eq!(p["live"]["known"], false, "no file yet");
    let status = |state: &str, reason: Value| json!({"format": "note.library-status/1", "revision": 3, "written": 1_794_780_334_097u64,
        "instruments": [{"id": "my-bells", "name": "My bells", "stock": false, "origin": "builder", "state": state,
            "loaded": state == "playing", "generation": 2, "reason": reason, "errors": [], "warnings": []}]});
    let file = s.dir.join("lib").join("library-status.json");
    std::fs::write(&file, serde_json::to_vec(&status("parked", Value::Null)).unwrap()).unwrap();
    let g = s.ok("get_instrument", json!({"id": "my-bells"}));
    assert_eq!(g["info"]["live"]["known"], true);
    assert_eq!(g["info"]["live"]["state"], "parked");
    assert_eq!(g["info"]["live"]["loaded"], false);
    std::fs::write(&file, serde_json::to_vec(&status("refused", json!("its zone file is missing"))).unwrap()).unwrap();
    let l = s.ok("list_instruments", json!({}));
    let mine = l.as_object().unwrap().values().filter_map(Value::as_array).flatten().find(|v| v["id"] == "my-bells").cloned().unwrap();
    assert_eq!(mine["live"]["state"], "refused");
    assert_eq!(mine["live"]["reason"], "its zone file is missing");
    // A new version written while the app's file still describes the old
    // one (E1, second audit): the answer is "pending", never the old
    // version's state, and says what the app last made of the old one.
    std::fs::write(&file, serde_json::to_vec(&status("playing", Value::Null)).unwrap()).unwrap();
    let mut again = common::builtin_as("glass", "my-bells", "My bells");
    again["origin"] = json!("builder");
    let p = s.ok("put_instrument", json!({"definition": again}));
    assert_eq!(p["live"]["known"], false, "{}", p["live"]);
    assert_eq!(p["live"]["state"], "pending", "{}", p["live"]);
    assert_eq!(p["live"]["before"]["state"], "playing");
    // An instrument the app has not read yet.
    let mut other = common::builtin_as("glass", "not-yet", "Not yet");
    other["origin"] = json!("builder");
    let p = s.ok("put_instrument", json!({"definition": other}));
    assert_eq!(p["live"]["known"], false);
    // A file in another format is not read.
    std::fs::write(&file, b"{\"format\": \"something/9\"}").unwrap();
    let g = s.ok("get_instrument", json!({"id": "my-bells"}));
    assert_eq!(g["info"]["live"]["known"], false);
}
