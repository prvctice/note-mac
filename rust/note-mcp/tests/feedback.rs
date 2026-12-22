//! What a session with an assistant needs: renders
//! that say what they leave out and can play a live track as the app does
//! (its Sound panel fields, strip, master and output stage), the song's
//! sound read and never written, validate and patch before anything
//! reaches the app, a bounded comparison summary, a notes-free tone
//! comparison, and a yardstick for the analysis's tone words. Temporary
//! library, scratch and support folders only.
mod common;
use common::{builtin_as, Server};
use note_instrument_lab::wav;
use serde_json::{json, Value};

/// Glass with a clean tape attitude of its own (no hiss; x dulls the top).
fn clean_glass(id: &str) -> Value {
    let mut d = builtin_as("glass", id, "Clean glass");
    d["attitude"] = json!({"name": "Clean deck", "description": "A clean tape deck.", "words": ["clean"],
        "axes": {"x": 0.3, "y": 0.5},
        "chain": [{"type": "tape", "id": "deck", "wow": 0.02, "flutter": 0.01, "hf_loss": "lerp(18000, 8000, x)", "hiss_db": -120}]});
    d
}

/// The noise floor of a render's last half second (dB, first difference).
fn floor(path: &str) -> f64 {
    let a = wav::read(std::path::Path::new(path)).unwrap();
    let n = a.left.len();
    let from = n - (a.rate as usize / 2);
    let x: Vec<f64> = (from..n).map(|i| 0.5 * f64::from(a.left[i] + a.right[i])).collect();
    let e = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * e.max(1e-24).log10()
}

fn text_len(r: &Value) -> usize {
    r["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).map(str::len).sum()
}

/// A song as the app saves it: track 1 on `id` with Worn cassette and Small
/// wood room from the square (the saved bad state), its strip at -6 dB,
/// the master at +6 dB with the mid at -3.
fn write_song(s: &Server, id: &str) {
    let support = s.dir.join("support");
    std::fs::create_dir_all(&support).unwrap();
    std::fs::write(
        support.join("current-loop.json"),
        json!({"version": 6, "tracks": 4, "instruments": [id, "glass", null, null],
            "muted": [false, false, false, false], "soloed": [false, false, false, false],
            "sound": {"tracks": [{"attitude": {"character": "worn-cassette", "axes": [0.274, 0.35]},
                                  "environment": {"character": "small-wood-room", "axes": [0.559, 0.4]}}, {}, {}, {}]}})
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        support.join("settings.json"),
        json!({"instrument": "glass", "reverb": 0.2, "brightness": 7400.0,
            "mixer": {"track0": {"level": -6.0, "pan": 0.0, "low": 0.0, "mid": 0.0, "high": 0.0},
                      "master": {"level": 6.0, "low": 0.0, "mid": -3.0, "high": 0.0}}})
        .to_string(),
    )
    .unwrap();
}

#[test]
fn a_render_can_play_a_live_track_and_says_what_it_leaves_out() {
    let mut s = Server::ready("live", &[]);
    s.ok("put_instrument", json!({"definition": clean_glass("my-glass")}));
    let notes = json!([{"key": 72, "velocity": 0.8, "start": 0, "duration": 0.5}]);

    // A plain render: the definition alone, and the list of what it left out.
    let plain = s.ok("render_phrase", json!({"instrument": "my-glass", "notes": notes, "tail": 2}));
    let left_out: Vec<&str> = plain["not_included"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(left_out.iter().any(|l| l.contains("limiter")), "{left_out:?}");
    assert!(left_out.iter().any(|l| l.contains("Sound panel")), "{left_out:?}");

    // No song yet: a track render says so.
    let e = s.fails("render_phrase", json!({"track": 1, "notes": notes}));
    assert!(e["message"].as_str().unwrap().contains("no song is open"), "{e}");

    // The song: get_song_sound reads it (and writes nothing).
    write_song(&s, "my-glass");
    let before = std::fs::read(s.dir.join("support/current-loop.json")).unwrap();
    let song = s.ok("get_song_sound", json!({}));
    let t1 = &song["tracks"][0];
    assert_eq!(t1["instrument"], "my-glass");
    assert_eq!(t1["attitude"]["character"], "worn-cassette");
    assert_eq!(t1["attitude"]["own"], false);
    assert!(t1["plays"].as_str().unwrap().contains("in place of the instrument's own attitude"), "{}", t1["plays"]);
    assert_eq!(t1["strip"]["level_db"], -6.0);
    assert_eq!(song["master"]["mid_db"], -3.0);
    assert_eq!(std::fs::read(s.dir.join("support/current-loop.json")).unwrap(), before, "read only");

    // Track 1 as it plays live: Worn cassette's hiss is in the render.
    let live = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 2}));
    assert_eq!(live["live"]["track"]["track"], 1);
    assert!(!live["not_included"].as_array().unwrap().is_empty());
    let (clean, worn) = (floor(plain["wav"].as_str().unwrap()), floor(live["wav"].as_str().unwrap()));
    assert!(worn > clean + 20.0, "the live track hisses: {worn:.1} against {clean:.1} dB");
    // The same track with the square given back: the instrument's own, no hiss.
    let back = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 2, "master": false,
        "track_state": {"attitude": null, "environment": null}}));
    assert!(floor(back["wav"].as_str().unwrap()) < worn - 20.0);
    // Its own attitude, moved: the definition's chain at the track's axes.
    let own = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 2, "master": false,
        "track_state": {"attitude": {"character": "my-glass", "own": true, "axes": [0.9, 0.5]}, "environment": null}}));
    let fields = own["report"]["chain"]["fields"].as_array().unwrap();
    assert_eq!(fields[0]["name"], "Clean deck", "{fields:?}");
    assert!(floor(own["wav"].as_str().unwrap()) < worn - 20.0);
    // The strip and master: -6 dB on the track, +6 dB and +1 dB make-up after.
    let quiet = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 2, "master": false,
        "track_state": {"attitude": null, "environment": null}}));
    let loud = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 2,
        "track_state": {"attitude": null, "environment": null}}));
    let lufs = |r: &Value| r["report"]["loudness"]["integrated_lufs"].as_f64().unwrap();
    let gain = lufs(&loud) - lufs(&quiet);
    assert!((4.0..=7.5).contains(&gain), "master +6, make-up +1, mid -3: {gain:.2} LU");
}

/// A rack unit as the song stores it (`note_core::loop_format::RackUnit`):
/// the Add menu's `kind` with every gain it has set to `gain_db`.
fn stored_unit(kind: &str, gain_db: Option<f64>, on: bool) -> Value {
    let mut u = note_instrument::rack::Unit::from_block(&note_instrument::rack::rack_default(kind).unwrap(), None).unwrap();
    if let Some(g) = gain_db {
        for (k, v) in u.values.iter_mut() {
            if k.ends_with("gain_db") {
                *v = g;
            }
        }
    }
    json!({"type": u.kind, "id": u.id, "on": on, "options": u.options, "values": u.values})
}

/// Track 1 on `id`, no fields; its rack an EQ with every band at +12 dB
/// and a tremolo switched off; the master rack (when `master`) an EQ at
/// -12 dB. Flat strips.
fn write_racked_song(s: &Server, id: &str, master: bool) {
    let support = s.dir.join("support");
    std::fs::create_dir_all(&support).unwrap();
    let mut racks = json!({"tracks": [{"chain": "my-boost", "name": "My boost", "edited": true,
        "units": [stored_unit("eq", Some(12.0), true), stored_unit("tremolo", None, false)]}, null, null, null]});
    if master {
        racks["master"] = json!({"units": [stored_unit("eq", Some(-12.0), true)]});
    }
    std::fs::write(
        support.join("current-loop.json"),
        json!({"version": 7, "tracks": 4, "instruments": [id, "glass", null, null],
            "muted": [false, false, false, false], "soloed": [false, false, false, false],
            "racks": racks})
        .to_string(),
    )
    .unwrap();
    std::fs::write(support.join("settings.json"), json!({"instrument": "glass", "reverb": 0.0}).to_string()).unwrap();
}

#[test]
fn the_song_s_racks_are_read_and_a_live_track_plays_them() {
    let mut s = Server::ready("racks", &[]);
    s.ok("put_instrument", json!({"definition": clean_glass("my-glass")}));
    let notes = json!([{"key": 72, "velocity": 0.8, "start": 0, "duration": 0.5}]);
    write_racked_song(&s, "my-glass", true);

    // get_song_sound: each strip's rack, its chain, units, on/off and the
    // values changed from the menu's unit.
    let song = s.ok("get_song_sound", json!({}));
    let rack = &song["tracks"][0]["rack"];
    assert_eq!(rack["chain"], "my-boost");
    assert_eq!(rack["edited"], true);
    assert_eq!(rack["units"][0]["type"], "eq");
    assert_eq!(rack["units"][0]["on"], true);
    assert_eq!(rack["units"][0]["changed"]["bands.0.gain_db"]["value"], 12.0, "{rack}");
    assert!(rack["units"][0]["changed"].get("bands.0.frequency").is_none(), "only what differs: {rack}");
    assert_eq!(rack["units"][1]["type"], "tremolo");
    assert_eq!(rack["units"][1]["on"], false);
    assert_eq!(rack["units"][1]["changed"], json!({}));
    assert!(song["tracks"][1]["rack"].is_null());
    assert_eq!(song["master_rack"]["units"][0]["changed"]["bands.3.gain_db"]["value"], -12.0);
    assert!(song["drums_rack"].is_null());

    // render_phrase {track}: the track's rack plays (+12 dB of EQ), through
    // the Mixer's own chain code; without it, quieter.
    let lufs = |r: &Value| r["report"]["loudness"]["integrated_lufs"].as_f64().unwrap();
    let racked = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 1, "master": false}));
    let included: Vec<&str> = racked["live"]["included"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(included.iter().any(|l| l.contains("effects rack (My boost, edited: EQ")), "{included:?}");
    let left_out: Vec<&str> = racked["not_included"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(left_out.iter().any(|l| l.contains("the master rack")), "master: false leaves it out: {left_out:?}");
    let bare = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 1, "master": false,
        "track_state": {"rack": null}}));
    let boost = lufs(&racked) - lufs(&bare);
    assert!(boost > 6.0, "the track's rack boosts: {boost:.2} LU");

    // The master rack (-12 dB of EQ) plays with master: true.
    let with_master = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 1, "track_state": {"rack": null}}));
    let included: Vec<&str> = with_master["live"]["included"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(included.iter().any(|l| l.starts_with("the master rack")), "{included:?}");
    write_racked_song(&s, "my-glass", false);
    let no_master = s.ok("render_phrase", json!({"track": 1, "notes": notes, "tail": 1, "track_state": {"rack": null}}));
    let cut = lufs(&no_master) - lufs(&with_master);
    assert!(cut > 4.0, "the master rack cuts: {cut:.2} LU");
    // A plain render says it leaves the racks out.
    let plain = s.ok("render_phrase", json!({"instrument": "my-glass", "notes": notes}));
    let left_out: Vec<&str> = plain["not_included"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(left_out.iter().any(|l| l.contains("effects rack")), "{left_out:?}");
}

#[test]
fn validate_and_patch_check_before_anything_is_written() {
    let mut s = Server::ready("patch", &[]);
    // Validate: the put's own checks, nothing written.
    let v = s.ok("validate_instrument", json!({"definition": clean_glass("new-glass")}));
    assert_eq!(v["valid"], true);
    assert!(!s.instruments().join("new-glass").exists());
    let mut bad = clean_glass("new-glass");
    bad["attitude"]["chain"][0]["wow"] = json!("3 * x");
    let e = s.fails("validate_instrument", json!({"definition": bad}));
    assert_eq!(e["path"], "$.attitude.chain[0].wow", "{e}");

    // Patch a library instrument: written only when it checks.
    s.ok("put_instrument", json!({"definition": clean_glass("my-glass")}));
    let file = s.instruments().join("my-glass/definition.json");
    let before = std::fs::read_to_string(&file).unwrap();
    let e = s.fails("patch_instrument", json!({"id": "my-glass",
        "patch": [{"op": "replace", "path": "/attitude/chain/0/wow", "value": "3 * x"}]}));
    assert_eq!(e["path"], "$.attitude.chain[0].wow", "{e}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "a refused patch writes nothing");
    let p = s.ok("patch_instrument", json!({"id": "my-glass",
        "patch": [{"op": "test", "path": "/attitude/chain/0/hiss_db", "value": -120},
                  {"op": "replace", "path": "/attitude/axes/x", "value": 0.6}]}));
    assert_eq!(p["patched"], 2);
    let now: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(now["attitude"]["axes"]["x"], 0.6);
    assert_eq!(now["origin"], "builder", "the origin stays");
    // A merge patch, validate only.
    let m = s.ok("patch_instrument", json!({"id": "my-glass", "validate_only": true,
        "patch": {"attitude": {"axes": {"y": 0.1}}}}));
    assert_eq!(m["definition"]["attitude"]["axes"], json!({"x": 0.6, "y": 0.1}));
    let still: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(still["attitude"]["axes"]["y"], 0.5, "validate_only writes nothing");
    // An instrument the person already had: a copy of it goes to the Trash
    // before the first change, and only then.
    assert!(!s.trash().exists(), "the server made this one itself");
    let theirs = s.instruments().join("their-glass/definition.json");
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, clean_glass("their-glass").to_string()).unwrap();
    let first = std::fs::read(&theirs).unwrap();
    for x in [0.6, 0.7] {
        s.ok("patch_instrument", json!({"id": "their-glass", "patch": {"attitude": {"axes": {"x": x}}}}));
    }
    assert_eq!(std::fs::read(s.trash().join("their-glass/definition.json")).unwrap(), first);
    assert_eq!(std::fs::read_dir(s.trash()).unwrap().count(), 1);
    // Built-ins and the id stay put.
    s.fails("patch_instrument", json!({"id": "glass", "patch": {"name": "x"}}));
    let e = s.fails("patch_instrument", json!({"id": "my-glass", "patch": {"id": "other"}}));
    assert!(e["message"].as_str().unwrap().contains("id"), "{e}");
}

#[test]
fn comparisons_are_bounded_and_tone_needs_no_notes() {
    let mut s = Server::ready("compare", &[]);
    // Forty notes: the summary stays small; the full detail is the old one.
    let notes: Vec<Value> = (0..40)
        .map(|i| json!({"key": 55 + (i * 7) % 24, "velocity": 0.6 + 0.01 * (i % 30) as f64, "start": i as f64 * 0.25, "duration": 0.22}))
        .collect();
    let r = s.ok("render_phrase", json!({"instrument": "glass", "notes": notes, "tail": 1}));
    let wav_path = r["wav"].as_str().unwrap().to_owned();
    let c = s.call("compare_to_reference", json!({"instrument": "glass", "notes": notes, "tail": 1, "reference": wav_path}));
    assert_eq!(c["isError"], false, "{}", c["content"][0]["text"]);
    let size = text_len(&c);
    assert!(size < 4000, "the summary is {size} characters");
    let d = &c["structuredContent"]["differences"];
    assert!(d["loudness"]["integrated_lu"].as_f64().unwrap().abs() < 0.01);
    assert_eq!(d["bands"].as_array().unwrap().len(), 10);
    assert!(d["worst_notes"].as_array().unwrap().len() <= 5);
    let full = s.call("compare_to_reference", json!({"instrument": "glass", "notes": notes, "tail": 1, "reference": wav_path, "detail": "full"}));
    assert!(text_len(&full) > size * 4, "the full detail is the long one");

    // compare_tone: a worn render against the clean one, no notes needed.
    let clean = s.ok("render_phrase", json!({"instrument": "rhodes", "notes": notes, "tail": 1}));
    let worn = s.ok("render_phrase", json!({"instrument": "rhodes", "notes": notes, "tail": 1,
        "characters": [{"character": "worn-cassette"}], "controls": {"attitude": {"x": 1.0, "y": 0.5}}}));
    let t = s.call("compare_tone", json!({"reference": clean["wav"], "render": worn["wav"]}));
    assert_eq!(t["isError"], false, "{}", t["content"][0]["text"]);
    assert!(text_len(&t) < 6000, "{}", text_len(&t));
    let cmp = &t["structuredContent"]["comparison"];
    assert_eq!(cmp["bands"].as_array().unwrap().len(), 10);
    // The cassette's hiss: a floor in the render's real silence (its tail),
    // where the clean render's tail falls to digital silence.
    let floors = &cmp["noise_floor"];
    assert_eq!(floors["render"]["found"], true, "{floors}");
    assert!(cmp["findings"].as_array().unwrap().iter().any(|f| f.as_str().unwrap().contains("hiss") || f.as_str().unwrap().contains("noise floor")), "{}", cmp["findings"]);
    assert!(cmp["findings"].as_array().is_some_and(|f| !f.is_empty()));
}

#[test]
fn the_analysis_tone_words_come_with_a_yardstick() {
    let mut s = Server::ready("yardstick", &[]);
    let notes = json!([{"key": 60, "velocity": 0.7, "start": 0, "duration": 1.2},
                       {"key": 64, "velocity": 0.7, "start": 1.4, "duration": 1.2},
                       {"key": 67, "velocity": 0.7, "start": 2.8, "duration": 1.2}]);
    let r = s.ok("render_phrase", json!({"instrument": "rhodes", "notes": notes, "tail": 1}));
    let a = s.call("analyze_audio", json!({"path": r["wav"], "detail": "summary"}));
    assert_eq!(a["isError"], false, "{}", a["content"][0]["text"]);
    let y = &a["structuredContent"]["report"]["yardstick"];
    assert!(y["nearest_builtin"].is_string(), "{y}");
    assert!(y["record_minus_nearest_db"].as_array().unwrap().len() == 5);
    assert!(a["content"][0]["text"].as_str().unwrap().contains("Yardstick"), "{}", a["content"][0]["text"]);
    let reading = y["reading"].as_array().unwrap();
    assert!(!reading.is_empty());
}
