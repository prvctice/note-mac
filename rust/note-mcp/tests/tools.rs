//! Every library, character, render and measurement tool on a temporary
//! library: put, get, render, analyze, compare, apply, remove; sampled
//! instruments with their recordings; refusals with JSON paths; path
//! escapes; atomic writes under a polling reader; and determinism.
mod common;
use common::{builtin_as, files, Server};
use note_instrument_lab::wav;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

fn param<'a>(params: &'a Value, id: &str) -> &'a Value {
    params
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap_or_else(|| panic!("no parameter {id}"))
}

#[test]
fn every_tool_on_a_temp_library() {
    let mut s = Server::ready("flow", &[]);

    // Blocks: the chain catalog with units, ranges and defaults; the big
    // schemas only on request.
    let b = s.ok("list_blocks", json!({}));
    assert!(b.get("schema").is_none());
    let tape = b["chain_block_catalog"]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["block"] == "tape")
        .unwrap();
    let wow = tape["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "wow")
        .unwrap();
    assert_eq!(wow["unit"], "%");
    assert!(wow["max"].as_f64().unwrap() > wow["min"].as_f64().unwrap());
    // The 1970s rack: each block with its option and every parameter's
    // unit, range, default and glide.
    for (name, option, parameter, unit) in [
        ("phaser", "stages", "centre", "Hz"),
        ("flanger", "through_zero", "delay", "ms"),
        ("spring", "springs", "decay", "s"),
        ("amp", "cabinet", "drive_db", "dB"),
        ("crush", "filter", "bits", "bits"),
    ] {
        let block = b["chain_block_catalog"]["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["block"] == name)
            .unwrap_or_else(|| panic!("{name} is not in list_blocks"));
        assert!(block["options"].get(option).is_some(), "{name}: {block}");
        let p = block["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == parameter)
            .unwrap();
        assert_eq!(p["unit"], unit, "{name}");
        for key in ["min", "max", "default", "glide_seconds"] {
            assert!(p[key].is_number(), "{name}.{parameter}: {key}");
        }
    }
    let b = s.ok("list_blocks", json!({"include_schemas": true}));
    assert_eq!(
        b["schema"]["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );

    // An empty library and the nine built-ins.
    let l = s.ok("list_instruments", json!({}));
    assert_eq!(l["builtins"].as_array().unwrap().len(), 9);
    assert_eq!(l["instruments"], json!([]));
    let g = s.ok("get_instrument", json!({"id": "glass"}));
    assert_eq!(g["builtin"], true);
    assert_eq!(g["definition"]["id"], "glass");

    // Put a copy of Glass, get it back.
    let def = builtin_as("glass", "bell-glass", "Bell glass");
    let p = s.ok("put_instrument", json!({"definition": def}));
    assert_eq!(p["replaced"], false);
    let folder = s.instruments().join("bell-glass");
    let on_disk: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("definition.json")).unwrap())
            .unwrap();
    // Written as the builder's: the Sound panel lists it under Builder.
    let mut built = def.clone();
    built["origin"] = json!("builder");
    assert_eq!(on_disk, built);
    let g = s.ok("get_instrument", json!({"id": "bell-glass"}));
    assert_eq!(g["builtin"], false);
    assert_eq!(g["definition"], built);
    assert_eq!(g["effective"], Value::Null);
    let l = s.ok("list_instruments", json!({}));
    assert_eq!(l["instruments"][0]["id"], "bell-glass");
    assert_eq!(l["instruments"][0]["status"], "valid");

    // Render it, analyze the render, compare the render with itself.
    let notes = json!([{"key": 69, "velocity": 0.8, "start": 0, "duration": 0.6},
                       {"key": 76, "velocity": 0.6, "start": 0.7, "duration": 0.6}]);
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "bell-glass", "notes": notes, "tail": 1}),
    );
    let wav_path = r["wav"].as_str().unwrap().to_owned();
    assert!(
        wav_path.starts_with(s.dir.join("scratch").to_str().unwrap()),
        "{wav_path}"
    );
    let audio = wav::read(std::path::Path::new(&wav_path)).unwrap();
    assert_eq!(audio.rate, 48000);
    assert!((audio.seconds() - 2.3).abs() < 0.05, "{}", audio.seconds());
    let notes_out = r["report"]["notes"].as_array().unwrap();
    assert_eq!(notes_out.len(), 2);
    assert!(notes_out[0]["fundamental"]["cents"].as_f64().unwrap().abs() < 5.0);
    assert!(r["report"]["loudness"]["integrated_lufs"].as_f64().unwrap() < -10.0);

    let a = s.ok("analyze_audio", json!({"path": wav_path}));
    assert_eq!(a["report"]["source"]["rate"], 48000);
    assert!(a["report"]["attitude"]["words"].is_array());
    let a = s.ok(
        "analyze_audio",
        json!({"path": wav_path, "detail": "summary"}),
    );
    assert!(a["report"]["environment"]["description"].is_string());

    let c = s.ok(
        "compare_to_reference",
        json!({"instrument": "bell-glass", "notes": notes, "tail": 1, "reference": wav_path}),
    );
    let lu = c["differences"]["loudness"]["integrated_lu"]
        .as_f64()
        .unwrap();
    assert!(lu.abs() < 0.01, "a render against itself: {lu}");

    // No chain yet; then a cassette attitude, applied in place.
    let d = s.ok("describe_parameters", json!({"instrument": "bell-glass"}));
    assert_eq!(d["parameters"], json!([]));
    let ap = s.ok(
        "apply_character",
        json!({"instrument": "bell-glass", "character": "worn-cassette"}),
    );
    assert_eq!(ap["applied"]["field"], "attitude");
    let on_disk: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("definition.json")).unwrap())
            .unwrap();
    assert_eq!(on_disk["attitude"]["character"], "worn-cassette");
    assert_eq!(
        on_disk["voice"], def["voice"],
        "the instrument field is untouched"
    );

    // Parameters: the axes move the mapped ones; a direct value overrides.
    let d = s.ok("describe_parameters", json!({"instrument": "bell-glass"}));
    let wow = param(&d["parameters"], "attitude.deck.wow").clone();
    assert_eq!(wow["mapped"], true);
    assert_eq!(wow["unit"], "%");
    let d = s.ok(
        "describe_parameters",
        json!({"instrument": "bell-glass", "controls": {"attitude": {"x": 1, "y": 0}, "parameters": {"attitude.glue.ratio": 2.5}}}),
    );
    let worn = param(&d["parameters"], "attitude.deck.wow");
    assert!(worn["value"].as_f64().unwrap() > wow["value"].as_f64().unwrap());
    assert_eq!(
        param(&d["parameters"], "attitude.glue.ratio")["overridden"],
        true
    );
    assert_eq!(param(&d["parameters"], "attitude.glue.ratio")["value"], 2.5);
    let e = s.fails(
        "describe_parameters",
        json!({"instrument": "bell-glass", "controls": {"parameters": {"attitude.deck.nope": 1}}}),
    );
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("attitude.deck.nope"),
        "{e}"
    );

    // A render with the cassette carries it.
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "bell-glass", "notes": notes, "tail": 1,
                                         "controls": {"attitude": {"x": 0.9}}}),
    );
    assert_eq!(
        r["report"]["chain"]["fields"][0]["character"],
        "worn-cassette"
    );

    // Characters: put one, list it, get it, apply it.
    let mut room: Value =
        serde_json::from_str(note_instrument::chain::character("small-wood-room").unwrap())
            .unwrap();
    room["id"] = json!("pine-box");
    room["name"] = json!("Pine box");
    room["words"] = json!(["boxy", "close", "pine"]);
    let pc = s.ok("put_character", json!({"character": room}));
    assert_eq!(pc["field"], "environment");
    assert!(s.lib().join("characters/pine-box.json").is_file());
    let lc = s.ok("list_characters", json!({"field": "environment"}));
    let list = lc["characters"].as_array().unwrap();
    assert!(list.iter().all(|c| c["field"] == "environment"));
    assert!(list
        .iter()
        .any(|c| c["id"] == "pine-box" && c["origin"] == "library"));
    // Every shipped environment, plus the one just put in the library.
    let shipped = note_instrument::chain::CHARACTERS
        .iter()
        .filter(|(_, doc)| serde_json::from_str::<Value>(doc).unwrap()["field"] == "environment")
        .count();
    assert_eq!(list.len(), shipped + 1);
    let gc = s.ok("get_character", json!({"id": "pine-box"}));
    assert_eq!(gc["character"]["words"], json!(["boxy", "close", "pine"]));
    s.ok(
        "apply_character",
        json!({"instrument": "bell-glass", "character": "pine-box"}),
    );
    let g = s.ok("get_instrument", json!({"id": "bell-glass"}));
    assert_eq!(g["info"]["own_environment"], true);
    assert_eq!(
        g["definition"]["attitude"]["character"], "worn-cassette",
        "the attitude stays"
    );

    // Append adds blocks after the field's own; the ids stay unique.
    let before = g["definition"]["attitude"]["chain"]
        .as_array()
        .unwrap()
        .len();
    s.ok(
        "apply_character",
        json!({"instrument": "bell-glass", "character": "worn-cassette", "mode": "append"}),
    );
    let g = s.ok("get_instrument", json!({"id": "bell-glass"}));
    let chain = g["definition"]["attitude"]["chain"].as_array().unwrap();
    assert!(chain.len() > before);
    assert!(chain.iter().any(|b| b["id"] == "deck_2"));

    // A built-in is read-only: save_as makes a library instrument; a
    // preview writes nothing.
    let e = s.fails(
        "apply_character",
        json!({"instrument": "rhodes", "character": "dusty-vinyl"}),
    );
    assert_eq!(e["path"], "$.save_as");
    let pv = s.ok("apply_character", json!({"instrument": "rhodes", "character": "dusty-vinyl", "save_as": "dusty-rhodes", "write": false}));
    assert_eq!(pv["written"], false);
    assert!(!s.instruments().join("dusty-rhodes").exists());
    let sv = s.ok("apply_character", json!({"instrument": "rhodes", "character": "dusty-vinyl", "save_as": "dusty-rhodes", "name": "Dusty Rhodes"}));
    assert_eq!(sv["instrument"], "dusty-rhodes");
    let g = s.ok("get_instrument", json!({"id": "dusty-rhodes"}));
    assert_eq!(g["definition"]["name"], "Dusty Rhodes");
    assert_eq!(g["definition"]["attitude"]["character"], "dusty-vinyl");
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "dusty-rhodes", "notes": notes, "tail": 0.5}),
    );
    assert_eq!(r["report"]["definition"]["builtin"], false);

    // Try a character on for one render only.
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "rhodes", "notes": notes, "tail": 0.5,
                                         "characters": [{"character": "cathedral"}]}),
    );
    assert_eq!(r["tried_characters"][0]["character"], "cathedral");
    assert_eq!(r["report"]["chain"]["fields"][0]["field"], "environment");

    // Remove: gone from the library, whole in the Trash.
    s.ok("remove_instrument", json!({"id": "bell-glass"}));
    assert!(!folder.exists());
    assert_eq!(files(&s.trash()), ["bell-glass/definition.json"]);
    s.fails("get_instrument", json!({"id": "bell-glass"}));
    let l = s.ok("list_instruments", json!({}));
    let ids: Vec<&str> = l["instruments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["dusty-rhodes"]);
    let e = s.fails("remove_instrument", json!({"id": "glass"}));
    assert!(e["message"].as_str().unwrap().contains("built-in"));
    // No temporary files are left behind.
    assert!(
        files(&s.lib()).iter().all(|f| !f.ends_with(".tmp")),
        "{:?}",
        files(&s.lib())
    );
}

/// A one-second 32-bit float WAV of a decaying tone at `hz`.
fn tone(hz: f64) -> Vec<u8> {
    let rate = 48000u32;
    let left: Vec<f32> = (0..rate as usize)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (0.5 * (2.0 * std::f64::consts::PI * hz * t).sin() * (-3.0 * t).exp()) as f32
        })
        .collect();
    wav::encode_f32(rate, &left, &left)
}

fn zoned(id: &str, files: &[(&str, u8, u8, u8)]) -> Value {
    let mut d = builtin_as("piano", id, "Zoned");
    d["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": files.iter().map(|(file, root, lo, hi)| json!({
            "file": file, "root_key": root, "keys": {"lowest": lo, "highest": hi}
        })).collect::<Vec<_>>()
    }]);
    d["voice"]["chain"] = json!([]);
    d
}

#[test]
fn a_sampled_instrument_takes_its_recordings() {
    let mut s = Server::ready("samples", &[]);
    let from = s.dir.join("a3.wav");
    std::fs::write(&from, tone(220.0)).unwrap();
    let def = zoned(
        "tones",
        &[
            ("samples/a3.wav", 57, 40, 63),
            ("samples/a4.wav", 69, 64, 90),
        ],
    );

    // Missing recordings are refused before anything is written, as the
    // app refuses them: the file and its zone's JSON path.
    let e = s.fails("put_instrument", json!({"definition": def}));
    assert_eq!(e["path"], "$.voice.sources[0].zones[0].file", "{e}");
    assert_eq!(e["in"], "samples/a3.wav", "{e}");
    assert_eq!(e["details"]["issues"].as_array().unwrap().len(), 2, "{e}");
    assert!(!s.instruments().join("tones").exists());
    // A file the definition does not name, or one that is not a WAV.
    let e = s.fails(
        "put_instrument",
        json!({"definition": def, "samples": [
        {"file": "samples/other.wav", "from": from.display().to_string()}]}),
    );
    assert_eq!(e["path"], "$.samples[0].file", "{e}");
    let e = s.fails(
        "put_instrument",
        json!({"definition": def, "samples": [
        {"file": "samples/a3.wav", "wav_base64": "bm90IGEgd2F2"}]}),
    );
    assert_eq!(e["in"], "samples/a3.wav", "{e}");
    assert!(e["message"].as_str().unwrap().contains("RIFF"), "{e}");

    // One copied from a path, one inline.
    let b64 = {
        let bytes = tone(440.0);
        // The test's own encoder, not the server's.
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in bytes.chunks(3) {
            let n = (u32::from(c[0]) << 16)
                | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                s.push(if i <= c.len() {
                    A[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        s
    };
    s.ok(
        "put_instrument",
        json!({"definition": def, "samples": [
        {"file": "samples/a3.wav", "from": from.display().to_string()},
        {"file": "samples/a4.wav", "wav_base64": b64}]}),
    );
    let folder = s.instruments().join("tones");
    assert_eq!(
        files(&folder),
        ["definition.json", "samples/a3.wav", "samples/a4.wav"]
    );
    assert_eq!(
        std::fs::read(folder.join("samples/a4.wav")).unwrap(),
        tone(440.0)
    );

    // It renders from its folder, in tune.
    let r = s.ok(
        "render_phrase",
        json!({"instrument": "tones", "notes": [
        {"key": 57, "velocity": 0.5, "start": 0, "duration": 0.5},
        {"key": 69, "velocity": 0.5, "start": 0.8, "duration": 0.5}], "tail": 0.5}),
    );
    for n in r["report"]["notes"].as_array().unwrap() {
        assert!(
            n["fundamental"]["cents"].as_f64().unwrap().abs() < 3.0,
            "{n}"
        );
    }
    // An inline definition finds its files through files_from.
    let r = s.ok(
        "render_phrase",
        json!({"definition": def, "files_from": "tones", "notes": [
        {"key": 57, "velocity": 0.5, "start": 0, "duration": 0.5}], "tail": 0.5}),
    );
    assert!(r["report"]["loudness"]["integrated_lufs"].is_number());

    // Re-put without the A4 zone; prune removes its recording.
    let smaller = zoned("tones", &[("samples/a3.wav", 57, 40, 90)]);
    let p = s.ok(
        "put_instrument",
        json!({"definition": smaller, "overwrite": true, "prune_samples": true}),
    );
    assert_eq!(p["replaced"], true);
    assert_eq!(p["pruned"], json!(["samples/a4.wav"]));
    assert_eq!(files(&folder), ["definition.json", "samples/a3.wav"]);
}

#[test]
fn refusals_carry_json_paths_and_nothing_escapes_the_library() {
    let mut s = Server::ready("refusals", &[]);

    // An invalid definition: the format's path, nothing written.
    let mut bad = builtin_as("glass", "broken-glass", "Broken");
    bad["voice"]["sources"][0]["modes"][0]["decay"] = json!(-4);
    let e = s.fails("put_instrument", json!({"definition": bad}));
    assert_eq!(e["in"], "definition");
    assert!(
        e["path"]
            .as_str()
            .unwrap()
            .starts_with("$.voice.sources[0].modes[0]"),
        "{e}"
    );
    assert!(!s.instruments().join("broken-glass").exists());
    // A chain value out of range, through a character.
    let mut def = builtin_as("glass", "worn-glass", "Worn glass");
    def["attitude"] = json!({"chain": [{"type": "tape", "wow": "3 * x"}]});
    let e = s.fails("put_instrument", json!({"definition": def}));
    assert_eq!(e["path"], "$.attitude.chain[0].wow", "{e}");
    let e = s.fails("render_phrase", json!({"definition": "{\"format\": "}));
    assert_eq!(e["in"], "definition");
    // A reverb in the attitude names its field.
    def["attitude"] = json!({"chain": [{"type": "reverb"}]});
    let e = s.fails("put_instrument", json!({"definition": def}));
    assert_eq!(e["path"], "$.attitude.chain[0].type", "{e}");
    // Phrase problems point into the phrase.
    let e = s.fails(
        "render_phrase",
        json!({"instrument": "glass", "phrase": {"notes": [{"key": 60, "velocity": 2}]}}),
    );
    assert_eq!(e["in"], "phrase");
    assert_eq!(e["path"], "$.notes[0].velocity", "{e}");
    let e = s.fails(
        "render_phrase",
        json!({"instrument": "glass", "notes": [{"key": 60, "duration": 70}]}),
    );
    assert!(e["message"].as_str().unwrap().contains("capped"), "{e}");

    // Path escapes: ids, built-in ids, file names, links.
    for id in ["../escape", "/etc", "a/b", "..", "UPPER", "glass"] {
        let mut d = builtin_as("glass", id, "Escape");
        d["id"] = json!(id);
        let e = s.fails("put_instrument", json!({"definition": d}));
        assert!(e["path"] == "$.id", "{id}: {e}");
        let e = s.fails("remove_instrument", json!({"id": id}));
        assert_eq!(e["path"], "$.id", "{id}: {e}");
    }
    let e = s.fails("get_instrument", json!({"id": "../../etc/passwd"}));
    assert_eq!(e["path"], "$.id");
    let escape = zoned("escape", &[("../outside.wav", 60, 0, 127)]);
    let e = s.fails("put_instrument", json!({"definition": escape}));
    assert_eq!(
        e["in"], "definition",
        "the format refuses the zone path: {e}"
    );
    let e = s.fails("get_character", json!({"id": "../secrets"}));
    assert_eq!(e["path"], "$.id");
    let mut doc: Value =
        serde_json::from_str(note_instrument::chain::character("cathedral").unwrap()).unwrap();
    let e = s.fails("put_character", json!({"character": doc.clone()}));
    assert!(e["message"].as_str().unwrap().contains("shipped"), "{e}");
    doc["id"] = json!("../up");
    s.fails("put_character", json!({"character": doc}));
    #[cfg(unix)]
    {
        // The library's link rule: an instrument folder may be a link (an
        // instrument kept on another drive); it is written through.
        let outside = s.dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(s.instruments()).unwrap();
        std::os::unix::fs::symlink(&outside, s.instruments().join("linked")).unwrap();
        s.ok(
            "put_instrument",
            json!({"definition": builtin_as("glass", "linked", "Linked")}),
        );
        assert_eq!(files(&outside), ["definition.json"]);
        let l = s.ok("list_instruments", json!({}));
        assert_eq!(l["instruments"][0]["status"], "valid", "{l}");
        assert_eq!(l["instruments"][0]["linked"], true, "{l}");
        // Inside an instrument folder links are refused: a samples folder
        // linked elsewhere is never written through.
        let elsewhere = s.dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(s.instruments().join("inside")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, s.instruments().join("inside/samples")).unwrap();
        let wav = s.dir.join("t.wav");
        std::fs::write(&wav, tone(220.0)).unwrap();
        let e = s.fails(
            "put_instrument",
            json!({"definition": zoned("inside", &[("samples/a.wav", 57, 0, 127)]),
                   "samples": [{"file": "samples/a.wav", "from": wav.display().to_string()}]}),
        );
        assert!(
            e["message"].as_str().unwrap().contains("symbolic link"),
            "{e}"
        );
        assert!(files(&elsewhere).is_empty());
        // Removing the linked instrument moves the link; its files stay.
        s.ok("remove_instrument", json!({"id": "linked"}));
        assert_eq!(files(&outside), ["definition.json"]);
        std::fs::remove_dir_all(s.trash()).unwrap();
        assert!(outside.join("definition.json").is_file());
    }
    // Nothing was written but the links the test made.
    assert!(
        files(&s.instruments()).is_empty(),
        "{:?}",
        files(&s.instruments())
    );

    // Recordings that are not there, or too big for the limit.
    let e = s.fails(
        "analyze_audio",
        json!({"path": s.dir.join("nope.wav").display().to_string()}),
    );
    assert_eq!(e["path"], "$.path");
    let not_audio = s.dir.join("notes.txt");
    std::fs::write(&not_audio, "hello").unwrap();
    let e = s.fails(
        "analyze_audio",
        json!({"path": not_audio.display().to_string()}),
    );
    assert!(e["message"].as_str().unwrap().contains("notes.txt"), "{e}");
}

#[test]
fn a_polling_reader_never_sees_a_partial_definition() {
    let mut s = Server::ready("atomic", &[]);
    let mut a = builtin_as("rhodes", "swapper", "Swapper A");
    let mut b = builtin_as("glass", "swapper", "Swapper B");
    // Make the two versions large and different so a torn read would show.
    a["description"] = json!("a".repeat(250));
    b["description"] = json!("b".repeat(250));
    // What the builder writes carries its origin.
    a["origin"] = json!("builder");
    b["origin"] = json!("builder");
    s.ok("put_instrument", json!({"definition": a}));
    let path = s.instruments().join("swapper/definition.json");
    let stop = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicUsize::new(0));
    let reader = {
        let (stop, reads, path) = (stop.clone(), reads.clone(), path.clone());
        let (a, b) = (a.clone(), b.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                let text = std::fs::read_to_string(&path).expect("the definition is always there");
                let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
                    panic!("a partial definition.json ({e}): {} bytes", text.len())
                });
                assert!(v == a || v == b, "a definition that was never written");
                reads.fetch_add(1, Ordering::Relaxed);
            }
        })
    };
    for i in 0..40 {
        s.ok(
            "put_instrument",
            json!({"definition": if i % 2 == 0 { &b } else { &a }, "overwrite": true}),
        );
    }
    stop.store(true, Ordering::Release);
    reader
        .join()
        .expect("the reader saw only whole definitions");
    assert!(
        reads.load(Ordering::Relaxed) > 40,
        "the reader polled while the server wrote"
    );
    assert_eq!(files(&s.instruments()), ["swapper/definition.json"]);
}

#[test]
fn the_same_call_gives_the_same_bytes() {
    let mut s = Server::ready("determinism", &[]);
    let args = json!({"instrument": "piano", "notes": [
        {"key": 48, "velocity": 0.7, "start": 0, "duration": 0.8},
        {"key": 64, "velocity": 0.5, "start": 0.4, "duration": 0.8}],
        "characters": [{"character": "worn-cassette"}, {"character": "seventies-plate"}],
        "controls": {"attitude": {"x": 0.8, "y": 0.4}, "environment": {"x": 0.3, "y": 0.6}},
        "tail": 1.5, "detail": "full"});
    let first = s.call("render_phrase", args.clone());
    let path = first["structuredContent"]["wav"]
        .as_str()
        .unwrap()
        .to_owned();
    let bytes = std::fs::read(&path).unwrap();
    let second = s.call("render_phrase", args.clone());
    assert_eq!(first, second, "the same answer, text and data");
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "the same WAV bytes");
    // A fresh server writes the same bytes too.
    let mut t = Server::ready("determinism-2", &[]);
    let third = t.call("render_phrase", args);
    let other = third["structuredContent"]["wav"].as_str().unwrap();
    assert_eq!(std::fs::read(other).unwrap(), bytes);
    assert_eq!(
        third["structuredContent"]["report"],
        first["structuredContent"]["report"]
    );
}

#[test]
fn small_renders_come_back_as_audio_content() {
    let mut s = Server::ready("audio", &[]);
    let r = s.call(
        "render_phrase",
        json!({"instrument": "glass", "tail": 0.3, "return_audio": true,
        "notes": [{"key": 72, "velocity": 0.6, "start": 0, "duration": 0.3}]}),
    );
    let audio = r["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "audio")
        .expect("audio content");
    assert_eq!(audio["mimeType"], "audio/wav");
    let path = r["structuredContent"]["wav"].as_str().unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(
        audio["data"].as_str().unwrap().len(),
        bytes.len().div_ceil(3) * 4
    );
    // Too long for inline: the path only, and the summary says why.
    let r = s.call(
        "render_phrase",
        json!({"instrument": "glass", "tail": 8, "return_audio": true}),
    );
    assert!(r["content"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["type"] != "audio"));
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("inline limit"));
    // An old session cannot take audio content.
    let mut o = Server::start("audio-old", &[]);
    o.initialize("2024-11-05");
    let r = o.call(
        "render_phrase",
        json!({"instrument": "glass", "tail": 0.3, "return_audio": true}),
    );
    assert!(r["content"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["type"] != "audio"));
}

/// A 16-bit PCM WAV with `channels` channels of a quiet ramp.
fn pcm(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames * usize::from(channels))
        .flat_map(|i| (((i % 200) as i16 - 100) * 50).to_le_bytes())
        .collect();
    let align = channels * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(&data);
    b
}

/// What the server writes or reads, it checks as the app does: each of
/// these seams, refused with the app's file and JSON path.
#[test]
fn the_server_refuses_what_the_app_refuses() {
    let mut s = Server::ready("seams", &[]);
    let upload = |s: &Server, name: &str, bytes: &[u8]| {
        let path = s.dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.display().to_string()
    };

    // A copy of the built-in Grand: put, apply with save_as, and a
    // hand-written folder that resolve reads.
    let grand = builtin_as("piano", "my-grand", "My grand");
    let e = s.fails("put_instrument", json!({"definition": grand}));
    assert_eq!(e["path"], "$.voice.sources[0].set", "{e}");
    let e = s.fails(
        "apply_character",
        json!({"instrument": "piano", "character": "worn-cassette", "save_as": "worn-grand"}),
    );
    assert_eq!(e["path"], "$.voice.sources[0].set", "{e}");
    assert!(!s.instruments().join("worn-grand").exists());
    let hand = s.instruments().join("hand-grand");
    std::fs::create_dir_all(&hand).unwrap();
    std::fs::write(
        hand.join("definition.json"),
        builtin_as("piano", "hand-grand", "Hand").to_string(),
    )
    .unwrap();
    let e = s.fails("get_instrument", json!({"id": "hand-grand"}));
    assert_eq!(e["path"], "$.voice.sources[0].set", "{e}");
    // The advice for a built-in no longer leads there.
    let r = s.call("get_instrument", json!({"id": "piano"}));
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("own file zones"),
        "{r}"
    );
    // An id that is not its folder's name (resolve never checked).
    let other = s.instruments().join("not-its-name");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("definition.json"),
        builtin_as("glass", "another-name", "Other").to_string(),
    )
    .unwrap();
    let e = s.fails("get_instrument", json!({"id": "not-its-name"}));
    assert_eq!(e["path"], "$.id", "{e}");
    let l = s.ok("list_instruments", json!({}));
    let status = |l: &Value, id: &str| {
        l["instruments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .map(|i| i["status"].clone())
    };
    assert_eq!(status(&l, "hand-grand"), Some(json!("invalid")));
    assert_eq!(status(&l, "not-its-name"), Some(json!("invalid")));
    std::fs::remove_dir_all(&hand).unwrap();
    std::fs::remove_dir_all(&other).unwrap();

    // The upload check is the app's reader: three channels and an overrun
    // data chunk are refused (the lab's reader downmixed and cut them).
    let def = zoned("tri", &[("samples/a.wav", 60, 0, 127)]);
    let three = upload(&s, "three.wav", &pcm(48000, 3, 4800));
    let e = s.fails(
        "put_instrument",
        json!({"definition": def, "samples": [{"file": "samples/a.wav", "from": three}]}),
    );
    assert!(e["message"].as_str().unwrap().contains("3 channels"), "{e}");
    let mut overrun = pcm(48000, 1, 4800);
    overrun.truncate(overrun.len() - 100);
    let overrun = upload(&s, "overrun.wav", &overrun);
    let e = s.fails(
        "put_instrument",
        json!({"definition": def, "samples": [{"file": "samples/a.wav", "from": overrun}]}),
    );
    assert!(e["message"].as_str().unwrap().contains("truncated"), "{e}");
    // Frames at the worst-case engine rate: 84 s at 8 kHz is over the
    // limit at 96 kHz (put checked neither frames nor memory).
    let long = upload(&s, "long.wav", &pcm(8000, 1, 8000 * 84));
    let e = s.fails(
        "put_instrument",
        json!({"definition": def, "samples": [{"file": "samples/a.wav", "from": long}]}),
    );
    assert!(e["message"].as_str().unwrap().contains("96000 Hz"), "{e}");
    assert!(!s.instruments().join("tri").exists());

    // A playable instrument, then a character that names an impulse file
    // the folder does not have: apply_character checks it (it did not).
    let good = upload(&s, "good.wav", &pcm(48000, 1, 4800));
    s.ok(
        "put_instrument",
        json!({"definition": zoned("plucked", &[("samples/a.wav", 60, 0, 127)]),
               "samples": [{"file": "samples/a.wav", "from": good}]}),
    );
    let mut room: Value =
        serde_json::from_str(note_instrument::chain::character("cathedral").unwrap()).unwrap();
    room["id"] = json!("my-room");
    room["chain"] =
        json!([{"type": "reverb", "algorithm": "impulse", "impulse": {"path": "room-ir.wav"}}]);
    let e = s.fails(
        "apply_character",
        json!({"instrument": "plucked", "character": room}),
    );
    assert_eq!(e["in"], "room-ir.wav", "{e}");
    assert_eq!(e["path"], "$.environment.chain[0].impulse.path", "{e}");
    // Such a character cannot stand alone in characters/ either (the app
    // would offer it and never prepare it), and a hand-written one is
    // listed as invalid, as is one using a shipped id.
    let e = s.fails("put_character", json!({"character": room}));
    assert_eq!(e["path"], "$.chain[0].impulse.path", "{e}");
    let characters = s.lib().join("characters");
    std::fs::create_dir_all(&characters).unwrap();
    std::fs::write(characters.join("my-room.json"), room.to_string()).unwrap();
    std::fs::write(
        characters.join("cathedral.json"),
        note_instrument::chain::character("cathedral").unwrap(),
    )
    .unwrap();
    let c = s.ok("list_characters", json!({}));
    let library: Vec<&Value> = c["characters"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["origin"] == "library")
        .collect();
    assert_eq!(library.len(), 2, "{c}");
    assert!(library.iter().all(|c| c["status"] == "invalid"), "{c}");

    // save_as onto an instrument with folder characters: they would play
    // over the new definition, so they go.
    std::fs::write(
        s.instruments().join("plucked/attitude.json"),
        note_instrument::chain::character("dusty-vinyl").unwrap(),
    )
    .unwrap();
    s.ok("get_instrument", json!({"id": "plucked"}));
    // Its id is taken: refused, with how to replace it; replaced, the whole
    // instrument goes to the Trash.
    let onto = json!({"instrument": "glass", "character": "worn-cassette", "save_as": "plucked"});
    let e = s.fails("apply_character", onto.clone());
    assert!(e["message"].as_str().unwrap().contains("give overwrite true to replace it"), "{e}");
    let e = s.fails("put_instrument", json!({"definition": builtin_as("glass", "plucked", "Plucked")}));
    assert!(e["message"].as_str().unwrap().contains("give overwrite true to replace it"), "{e}");
    assert!(files(&s.trash()).is_empty(), "refused, nothing moved");
    let mut replace = onto;
    replace["overwrite"] = json!(true);
    s.ok("apply_character", replace);
    assert_eq!(
        files(&s.trash()),
        ["plucked/attitude.json", "plucked/definition.json", "plucked/samples/a.wav"]
    );
    assert!(!s.instruments().join("plucked/attitude.json").exists());
    let g = s.ok("get_instrument", json!({"id": "plucked"}));
    assert_eq!(g["folder_characters"], json!({}), "{g}");
    assert_eq!(
        g["info"]["fields"][0]["character"], "worn-cassette",
        "the applied attitude plays: {g}"
    );
}
