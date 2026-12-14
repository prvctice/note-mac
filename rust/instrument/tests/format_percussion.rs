//! The percussion family in the format: a `drum_kit` source maps notes to
//! pads; the stock kits compile inside the budget and conform to the
//! schema; a pad's controls are note expressions a host can offset; a note
//! outside the map plays nothing; mistakes are refused at their path; a
//! kit plays through an engine (prepared, struck, one-shot, choked).
mod common;
use common::schema::validate;
use note_dsp::{Command, InstrumentEngine, Route, VoiceId, VoiceParams};
use note_instrument::{compile, compile_value, cost, ErrorKind, Family, PadAdjust, KITS};
use serde_json::{json, Value};

fn definition() -> Value {
    json!({
        "format": "note.instrument/1",
        "id": "test-kit",
        "name": "Test kit",
        "gm_program": 0,
        "license": "test",
        "macros": [{"name": "k1", "label": "Tune", "default": 0.5}],
        "voice": {
            "sources": [{
                "type": "drum_kit",
                "pads": [
                    {"note": 36, "name": "kick", "recipe": "kick",
                     "tune": "12 * (k1 - 0.5)", "drive": "0.2 + 0.3 * v",
                     "base": {"body": {"hz": 50, "decay": 0.4}, "bias": 0.1}},
                    {"note": 42, "name": "closed", "label": "Closed hat",
                     "recipe": "closed_hat", "choke": 1, "highpass": 300},
                    {"note": 46, "name": "open", "recipe": "open_hat", "choke": 1,
                     "pan": 0.3}
                ]
            }],
            "chain": [],
            "envelope": {"level": 0.9},
            "ends": "percussion"
        },
        "controls": {
            "attack": {"seconds": 0.00005},
            "release": {"seconds": "release", "inverse": "heard"}
        },
        "bus": [
            {"type": "compressor", "preset": "suite"},
            {"type": "trim", "balance_db": 0}
        ]
    })
}
fn params(midi: f64, velocity: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity,
        ..Default::default()
    }
}
fn rejects(doc: &Value, kind: ErrorKind, path: &str) {
    let error = compile_value(doc).expect_err("document should be rejected");
    assert_eq!(
        (error.kind, error.path.as_str()),
        (kind, path),
        "unexpected error: {error}"
    );
}

#[test]
fn a_kit_compiles_its_pads_and_controls() {
    let doc = definition();
    assert_eq!(validate(&doc), Vec::<String>::new());
    let kit = compile_value(&doc).unwrap();
    assert_eq!(kit.family(), Family::Percussion);
    assert!(!kit.needs_waveforms());
    assert!(kit.cost() <= cost::MAX_VOICE);
    let pads = kit.pads().unwrap();
    assert_eq!(
        pads.iter().map(|p| (p.note, p.choke)).collect::<Vec<_>>(),
        [(36, 0), (42, 1), (46, 1)]
    );
    assert_eq!(pads[1].label, "Closed hat");
    assert_eq!(pads[2].label, "open");
    let controls = kit.default_controls();
    let kick = kit
        .percussion_profile(48000.0, &params(36.0, 1.0), &controls)
        .unwrap();
    let sound = kick.sound.unwrap();
    assert!((sound.body.hz - 50.0).abs() < 1e-3);
    assert!((sound.drive - 0.5).abs() < 1e-6);
    assert!((sound.bias - 0.1).abs() < 1e-6);
    assert_eq!((kick.pad, kick.choke, kick.level), (36, 0, 0.9));
    // The tune expression follows the macro; the host's offset adds.
    let mut up = controls;
    kit.set_macro(&mut up, "k1", 1.0).unwrap();
    let high = kit
        .percussion_profile(48000.0, &params(36.0, 1.0), &up)
        .unwrap();
    // k1 at 1: six semitones up.
    assert!((high.sound.unwrap().body.hz - 70.711).abs() < 1e-2);
    let adjusted = kit
        .percussion_profile_adjusted(
            48000.0,
            &params(36.0, 1.0),
            &controls,
            &PadAdjust {
                tune: -12.0,
                level_db: -6.0,
                ..PadAdjust::NONE
            },
        )
        .unwrap()
        .sound
        .unwrap();
    assert!((adjusted.body.hz - 25.0).abs() < 1e-2);
    assert!((adjusted.level - 0.501).abs() < 1e-3);
    let hat = kit
        .percussion_profile(48000.0, &params(42.0, 0.5), &controls)
        .unwrap();
    assert_eq!((hat.pad, hat.choke), (42, 1));
    assert_eq!(hat.sound.unwrap().highpass, 300.0);
}

#[test]
fn a_note_outside_the_pad_map_has_no_sound() {
    let kit = compile_value(&definition()).unwrap();
    let controls = kit.default_controls();
    for midi in [0.0, 35.0, 60.0, 127.0] {
        let p = kit
            .percussion_profile(48000.0, &params(midi, 0.7), &controls)
            .unwrap();
        assert!(p.sound.is_none(), "{midi}");
        assert_eq!(p.choke, 0);
    }
    // The voice envelope is still built (the host's controller needs it).
    kit.voice_envelope(48000.0, &params(60.0, 0.7), &controls, false)
        .unwrap();
}

#[test]
fn the_stock_kits_compile_inside_the_budget_and_conform_to_the_schema() {
    assert_eq!(KITS[0].0, note_instrument::DEFAULT_KIT);
    for (id, json) in KITS {
        let doc: Value = serde_json::from_str(json).unwrap();
        assert_eq!(validate(&doc), Vec::<String>::new(), "{id}");
        let kit = compile(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(kit.id(), id);
        assert_eq!(kit.family(), Family::Percussion);
        assert!(kit.cost() <= cost::MAX_VOICE, "{id}: {}", kit.cost());
        let notes: Vec<u8> = kit.pads().unwrap().iter().map(|p| p.note).collect();
        for gm in [36, 37, 38, 39, 41, 42, 45, 46, 48, 49, 51, 56] {
            assert!(notes.contains(&gm), "{id} maps {gm}");
        }
        // The closed hat chokes the open hat.
        let pads = kit.pads().unwrap();
        let group = |n: u8| pads.iter().find(|p| p.note == n).unwrap().choke;
        assert!(group(42) != 0 && group(42) == group(46), "{id}");
        assert!(kit.chain().is_some(), "{id} carries its drum bus");
        // Names stay plain words, never a product's.
        let name = &kit.metadata().name;
        assert!(["Basement", "Boom", "Tight", "Dust"].contains(&name.as_str()));
    }
}

#[test]
fn stock_pads_respond_to_touch_and_repeat_the_same_performance() {
    use note_dsp::percussion::PercussionVoice;

    for (id, json) in KITS {
        let kit = compile(json).unwrap();
        let controls = kit.default_controls();
        for pad in kit.pads().unwrap() {
            let hit = |velocity: f32, seed| {
                let note = params(f64::from(pad.note), f64::from(velocity));
                let profile = kit.percussion_profile(48000.0, &note, &controls).unwrap();
                let mut voice = PercussionVoice::new(48000.0).unwrap();
                assert!(voice.start(&profile.sound.unwrap(), velocity, seed));
                // The first 100 ms of the dry hit, including its attack.
                (0..4800)
                    .map(|_| voice.next_frame()[0] * profile.level as f32)
                    .collect::<Vec<_>>()
            };
            let energy = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>();
            let ghost = energy(&hit(0.28, 17));
            let accent = hit(0.85, 17);
            let strong = energy(&accent);
            let label = &pad.label;
            assert!(ghost > 0.0 && strong.is_finite(), "{id} {label}");
            assert!(strong > 4.0 * ghost, "{id} {label} lost its dynamics");
            assert!(accent == hit(0.85, 17), "{id} {label} changed on replay");
            assert!(accent != hit(0.85, 18), "{id} {label} repeats verbatim");
        }
    }
}

#[test]
fn mistakes_are_refused_at_their_path() {
    let pads = "/voice/sources/0/pads";
    // Set (or add) the field at `pointer`.
    let set = |doc: &mut Value, pointer: &str, value: Value| {
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        match doc.pointer_mut(parent).unwrap() {
            Value::Object(map) => {
                map.insert(key.to_string(), value);
            }
            Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
            _ => unreachable!(),
        }
    };
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/1/note"), json!(36));
    rejects(
        &doc,
        ErrorKind::Duplicate,
        "$.voice.sources[0].pads[1].note",
    );
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/1/name"), json!("kick"));
    rejects(
        &doc,
        ErrorKind::Duplicate,
        "$.voice.sources[0].pads[1].name",
    );
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/0/recipe"), json!("gong"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].pads[0].recipe");
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/0/base/body/hz"), json!(1.0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].pads[0].base.body.hz",
    );
    let mut doc = definition();
    doc["voice"]["sources"][0]["pads"][0]["base"]["body"]["wobble"] = json!(1.0);
    rejects(
        &doc,
        ErrorKind::UnknownField,
        "$.voice.sources[0].pads[0].base.body.wobble",
    );
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/0/choke"), json!(9));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].pads[0].choke");
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/0/tune"), json!(60));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].pads[0].tune");
    // An expression out of range somewhere in its inputs.
    let mut doc = definition();
    set(&mut doc, &format!("{pads}/0/drive"), json!("2 * v"));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].pads[0].drive");
    let mut doc = definition();
    set(&mut doc, pads, json!([]));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].pads");
    let mut doc = definition();
    set(
        &mut doc,
        "/voice/chain",
        json!([{"type": "lowpass", "cutoff": 1000}]),
    );
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0]");
    let mut doc = definition();
    set(&mut doc, "/voice/ends", json!("release"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    let mut doc = definition();
    doc["voice"].as_object_mut().unwrap().remove("ends");
    rejects(&doc, ErrorKind::Missing, "$.voice.ends");
    let mut doc = definition();
    doc["voice"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "drum_kit", "pads": []}));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1]");
}

#[test]
fn a_kit_plays_through_an_engine_one_shot_and_choked() {
    let kit = compile_value(&definition()).unwrap();
    let controls = kit.default_controls();
    let mut engine = Box::new(InstrumentEngine::<8>::new(48000.0).unwrap());
    // Unprepared: refused.
    assert_eq!(
        kit.start(
            &mut engine,
            VoiceId(1),
            params(36.0, 1.0),
            &controls,
            Route::default()
        ),
        Err(note_dsp::Error::NotPrepared)
    );
    kit.prepare(&mut engine, &[]).unwrap();
    let start = |e: &mut InstrumentEngine<8>, id: u32, midi: f64, at: f64| {
        kit.start(
            e,
            VoiceId(id),
            VoiceParams {
                start_time: at,
                ..params(midi, 0.9)
            },
            &controls,
            Route::default(),
        )
        .unwrap();
    };
    start(&mut engine, 1, 46.0, 0.0);
    start(&mut engine, 2, 36.0, 0.0);
    start(&mut engine, 3, 42.0, 0.1);
    start(&mut engine, 4, 60.0, 0.0);
    // The key up of the kick changes nothing.
    engine
        .command(Command::Release {
            id: VoiceId(2),
            at: Some(0.01),
        })
        .unwrap();
    let mut open = Vec::new();
    let mut kick = Vec::new();
    for _ in 0..9600 {
        let mut f = [0.0f32; 5];
        engine
            .render_routed_voices(|id, _, _, s| {
                if let Some(VoiceId(i)) = id {
                    f[i as usize] += s[0];
                }
            })
            .unwrap();
        open.push(f[1]);
        kick.push(f[2]);
    }
    let choke = 4800 + 240;
    assert!(open[4790].abs() > 0.0);
    assert!(open[choke..].iter().all(|s| *s == 0.0));
    assert!(kick[9000].abs() > 0.0, "the kick rings past its key up");
    assert!(engine.state(VoiceId(4)).unwrap().source_ended);
}
