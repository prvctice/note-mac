//! The sampled family's format: validation errors and their JSON paths,
//! the schema, and the cost budget.
mod common;
use common::schema::{validate, Mutation};
use note_instrument::{bundled, compile, compile_value, cost, ErrorKind, Family};
use serde_json::{json, Value};

fn piano() -> Value {
    serde_json::from_str(bundled("piano").unwrap()).unwrap()
}
fn set(doc: &mut Value, pointer: &str, value: Value) {
    *doc.pointer_mut(pointer)
        .unwrap_or_else(|| panic!("no {pointer}")) = value;
}
fn remove(doc: &mut Value, pointer: &str, key: &str) {
    doc.pointer_mut(pointer)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no {pointer}"))
        .remove(key);
}
#[track_caller]
fn rejects(doc: &Value, kind: ErrorKind, path: &str) -> String {
    let error = compile_value(doc).expect_err("document should be rejected");
    assert_eq!(
        (error.kind, error.path.as_str()),
        (kind, path),
        "unexpected error: {error}"
    );
    error.to_string()
}

#[test]
fn sampled_definitions_compile_with_their_costs() {
    // The voice, two crossfaded layers, the stereo lowpass and shelf.
    for id in ["piano", "lofi"] {
        let def = compile(bundled(id).unwrap()).unwrap();
        assert_eq!(def.id(), id);
        assert_eq!(def.family(), Family::Sampled);
        assert_eq!(def.cost(), 4, "{id}");
    }
    assert_eq!(
        cost::units(cost::ENVELOPE + 2 * cost::SAMPLE_LAYER + 2 * cost::STEREO_FILTER),
        4
    );
    // Without filters, and with one layer at a time.
    let mut doc = piano();
    set(&mut doc, "/voice/chain", json!([]));
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(cost::ENVELOPE + 2 * cost::SAMPLE_LAYER)
    );
    set(&mut doc, "/voice/sources/0/layers/crossfade", json!("none"));
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(cost::ENVELOPE + cost::SAMPLE_LAYER)
    );
    let mut doc = piano();
    // One velocity layer cannot crossfade: one layer and both filters.
    set(&mut doc, "/voice/sources/0/layers/velocities", json!([7]));
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(cost::ENVELOPE + cost::SAMPLE_LAYER + 2 * cost::STEREO_FILTER)
    );
    // Modal and sampled definitions report their family.
    assert_eq!(
        compile(bundled("glass").unwrap()).unwrap().family(),
        Family::Modal
    );
}

#[test]
fn sample_set_and_zone_errors_carry_paths() {
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/set", json!("my-grand"));
    let message = rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].set");
    assert!(message.contains("salamander-grand"), "{message}");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/set", json!(3));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].set");
    let mut doc = piano();
    remove(&mut doc, "/voice/sources/0", "set");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].set");
    let mut doc = piano();
    doc["voice"]["sources"][0]["loop"] = json!(true);
    rejects(&doc, ErrorKind::UnknownField, "$.voice.sources[0].loop");

    // Roots.
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/lowest", json!(21.5));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].roots.lowest");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/lowest", json!(128));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].roots.lowest");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/highest", json!(18));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].roots.highest");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/step", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].roots.step");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/step", json!(4));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].roots");
    let mut doc = piano();
    remove(&mut doc, "/voice/sources/0/roots", "step");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].roots.step");
    // A zone the set has no recording for.
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/lowest", json!(18));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0]");
    assert!(message.contains("root 18"), "{message}");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/roots/highest", json!(111));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0]");
    // A sparser grid of existing roots is fine.
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/roots",
        json!({"lowest": 24, "highest": 96, "step": 6}),
    );
    compile_value(&doc).unwrap();

    // Layers.
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/layers/velocities", json!([]));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].layers.velocities",
    );
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/layers/velocities",
        json!([7, 3]),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].layers.velocities[1]",
    );
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/layers/velocities",
        json!([3, 7, 15]),
    );
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[0].layers.velocities",
    );
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/layers/velocities",
        json!([5, 9]),
    );
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0]");
    assert!(message.contains("layer 5"), "{message}");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/layers/velocities", json!([3.5]));
    rejects(
        &doc,
        ErrorKind::Type,
        "$.voice.sources[0].layers.velocities[0]",
    );
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/layers/out_of", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].layers.out_of");
    let mut doc = piano();
    remove(&mut doc, "/voice/sources/0/layers", "out_of");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].layers.out_of");
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/layers/crossfade",
        json!("equal"),
    );
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].layers.crossfade");

    // Offset: a number or note expression, 0..1 s.
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/offset", json!(2));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].offset");
    let mut doc = piano();
    set(&mut doc, "/voice/sources/0/offset", json!("v * 1.5"));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0].offset");
    assert!(message.contains("velocity"), "{message}");
    let mut doc = piano();
    set(
        &mut doc,
        "/voice/sources/0/offset",
        json!("0.004 * (2 - v)"),
    );
    compile_value(&doc).unwrap();
}

#[test]
fn sampled_voice_structure_is_checked() {
    // One samples source; families do not mix.
    let mut doc = piano();
    let source = doc["voice"]["sources"][0].clone();
    doc["voice"]["sources"].as_array_mut().unwrap().push(source);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1]");
    let mut doc = piano();
    doc["voice"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "modal", "modes": [{"ratio": 1, "level": 1}]}));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1]");
    let mut glass: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    glass["voice"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(piano()["voice"]["sources"][0].clone());
    rejects(&glass, ErrorKind::Unsupported, "$.voice.sources[1].type");

    // Chain: lowpass then low_shelf, each at most once; nothing else.
    let mut doc = piano();
    doc["voice"]["chain"].as_array_mut().unwrap().swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[1]");
    let mut doc = piano();
    let shelf = doc["voice"]["chain"][1].clone();
    doc["voice"]["chain"].as_array_mut().unwrap().push(shelf);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[2]");
    let mut doc = piano();
    doc["voice"]["chain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "pan", "position": 0}));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[2].type");
    let mut doc = piano();
    doc["voice"]["chain"][0]["sweep"] = json!({"duration": 1, "to": 500});
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0].sweep");
    // The low shelf is sampled-only.
    let mut glass: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    glass["voice"]["chain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "low_shelf", "frequency": 220, "gain_db": 1}));
    rejects(&glass, ErrorKind::Unsupported, "$.voice.chain[2].type");

    // Low-shelf fields.
    let mut doc = piano();
    remove(&mut doc, "/voice/chain/1", "gain_db");
    rejects(&doc, ErrorKind::Missing, "$.voice.chain[1].gain_db");
    let mut doc = piano();
    set(&mut doc, "/voice/chain/1/gain_db", json!(41));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[1].gain_db");
    let mut doc = piano();
    set(&mut doc, "/voice/chain/1/q", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[1].q");
    let mut doc = piano();
    doc["voice"]["chain"][1]["slope"] = json!(1);
    rejects(&doc, ErrorKind::UnknownField, "$.voice.chain[1].slope");
    // Filter frequencies are probed against sr/2 (and may reach 0 Hz).
    let mut doc = piano();
    set(&mut doc, "/voice/chain/1/frequency", json!("30000"));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.chain[1].frequency");
    assert!(message.contains("0 Hz..=sr/2"), "{message}");
    let mut doc = piano();
    set(&mut doc, "/voice/chain/0/cutoff", json!("12000 * b"));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[0].cutoff");
    let mut doc = piano();
    set(&mut doc, "/voice/chain/0/cutoff", json!(0));
    compile_value(&doc).unwrap();

    // End rule: a sampled voice ends with its samples, and must say so.
    let mut doc = piano();
    set(&mut doc, "/voice/ends", json!("release"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    let mut doc = piano();
    set(&mut doc, "/voice/ends", json!("max_length"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    let mut doc = piano();
    remove(&mut doc, "/voice", "ends");
    rejects(&doc, ErrorKind::Missing, "$.voice.ends");
    // Attack must be positive for a sampled voice.
    let mut doc = piano();
    set(&mut doc, "/controls/attack/seconds", json!(0));
    let message = rejects(&doc, ErrorKind::Range, "$.controls.attack.seconds");
    assert!(message.contains("attack above 0"), "{message}");
    // The envelope level is still an ordinary probed expression.
    let mut doc = piano();
    set(&mut doc, "/voice/envelope/level", json!("0.82 * tone"));
    rejects(&doc, ErrorKind::UnknownIdentifier, "$.voice.envelope.level");
}

#[test]
fn sampled_definitions_conform_to_the_schema() {
    for id in ["piano", "lofi"] {
        let doc: Value = serde_json::from_str(bundled(id).unwrap()).unwrap();
        assert_eq!(validate(&doc), Vec::<String>::new(), "{id}");
    }
}

#[test]
fn schema_rejects_sampled_mistakes() {
    let cases: Vec<Mutation> = vec![
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["set"] = json!("my-grand")),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| {
                d["voice"]["sources"][0]["roots"]
                    .as_object_mut()
                    .unwrap()
                    .remove("step");
            }),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["layers"]["velocities"] = json!([])),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["layers"]["crossfade"] = json!("equal")),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["loop"] = json!(true)),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| {
                d["voice"]["chain"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("gain_db");
            }),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][1]["gain_db"] = json!([1])),
        ),
        (
            "$.voice.ends: enum",
            Box::new(|d| d["voice"]["ends"] = json!("tail")),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = piano();
        mutate(&mut doc);
        let errors = validate(&doc);
        assert!(
            errors.iter().any(|e| e == expected),
            "{expected}: {errors:?}"
        );
        assert!(
            compile_value(&doc).is_err(),
            "{expected}: the validator must also reject it"
        );
    }
}

#[test]
fn schema_lists_the_sample_sets_and_crossfades_the_compiler_accepts() {
    let schema: Value = serde_json::from_str(note_instrument::SCHEMA).unwrap();
    let list = |pointer: &str| -> Vec<String> {
        schema.pointer(pointer).unwrap()["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        list("/$defs/samples/oneOf/0/properties/set"),
        note_instrument::SAMPLE_SETS
    );
    assert_eq!(
        list("/$defs/samples/oneOf/0/properties/layers/properties/crossfade"),
        note_instrument::compile::CROSSFADES
    );
    assert_eq!(
        list("/$defs/samples/oneOf/1/properties/crossfade"),
        note_instrument::compile::CROSSFADES
    );
}

/// A file-zone instrument: two roots (A2 soft and loud, A3), as a capture
/// writes it.
fn zoned() -> Value {
    let mut doc = piano();
    doc["id"] = json!("captured");
    doc["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": [
            { "file": "samples/45-1.wav", "root_key": 45, "cents": -12.5,
              "keys": { "lowest": 33, "highest": 50 }, "velocities": { "lowest": 1, "highest": 63 }, "gain_db": 6.0 },
            { "file": "samples/45-2.wav", "root_key": 45, "cents": -10.0,
              "keys": { "lowest": 33, "highest": 50 }, "velocities": { "lowest": 64, "highest": 127 } },
            { "file": "samples/57-1.wav", "root_key": 57,
              "keys": { "lowest": 51, "highest": 69 },
              "loop": { "start": 0.8, "end": 1.2, "crossfade": 0.01 } }
        ]
    }]);
    doc["voice"]["chain"] = json!([]);
    doc
}

#[test]
fn file_zones_pick_keys_velocities_tuning_and_levels() {
    use note_dsp::piano::{Key, ZONE_ROOT};
    use note_dsp::VoiceParams;
    let doc = zoned();
    assert_eq!(validate(&doc), Vec::<String>::new());
    let def = compile_value(&doc).unwrap();
    assert_eq!(def.sample_set(), Some(note_instrument::FILE_SET));
    let zones = def.sample_zones().unwrap();
    assert_eq!(zones.len(), 3);
    assert_eq!(zones[2].loop_points, Some((0.8, 1.2, 0.01)));
    // Two layers can sound (the A2 zones blend), plus the envelope.
    assert_eq!(
        def.cost(),
        cost::units(cost::ENVELOPE + 2 * cost::SAMPLE_LAYER)
    );
    let controls = def.default_controls();
    let profile = |midi: f64, velocity: f64| {
        def.sampled_profile(
            48000.0,
            &VoiceParams {
                midi,
                velocity,
                ..Default::default()
            },
            &controls,
        )
    };
    // Between the two A2 centres (32 and 95.5 of 127): a blend, the soft
    // zone carrying its +6 dB trim, tuned by the nearer zone.
    let v = 64.0 / 127.0;
    let p = profile(45.0, v).unwrap();
    assert_eq!(p.plan.root, ZONE_ROOT);
    assert_eq!(p.plan.required, 2);
    let blend = (64.0 - 32.0) / (95.5 - 32.0);
    assert_eq!(p.plan.layers[0].velocity, 0);
    assert_eq!(p.plan.layers[1].velocity, 1);
    assert!((p.plan.layers[0].gain - (1.0 - blend) * 10f64.powf(0.3)).abs() < 1e-12);
    assert!((p.plan.layers[1].gain - blend).abs() < 1e-12);
    assert_eq!(p.plan.playback_rate, 2f64.powf(0.10 / 12.0) as f32);
    assert!(p.valid());
    assert!(Key::zone(p.plan.layers[1].velocity).valid());
    // Below the soft centre, the soft zone alone.
    let p = profile(40.0, 0.1).unwrap();
    assert_eq!((p.plan.required, p.plan.layers[0].velocity), (1, 0));
    assert_eq!(
        p.plan.playback_rate,
        2f64.powf((40.0 - 45.0 + 0.125) / 12.0) as f32
    );
    // The A3 zone, untuned; a key no zone covers does not sound.
    let p = profile(60.0, 1.0).unwrap();
    assert_eq!((p.plan.required, p.plan.layers[0].velocity), (1, 2));
    assert_eq!(p.plan.playback_rate, 2f64.powf(3.0 / 12.0) as f32);
    assert!(profile(70.0, 1.0).is_err());
    assert!(profile(32.0, 1.0).is_err());
    // Without crossfade the zone whose range holds the velocity plays.
    let mut doc = zoned();
    doc["voice"]["sources"][0]["crossfade"] = json!("none");
    let def = compile_value(&doc).unwrap();
    let p = def
        .sampled_profile(
            48000.0,
            &VoiceParams {
                midi: 45.0,
                velocity: 64.0 / 127.0,
                ..Default::default()
            },
            &def.default_controls(),
        )
        .unwrap();
    assert_eq!((p.plan.required, p.plan.layers[0].velocity), (1, 1));
    assert_eq!(def.cost(), cost::units(cost::ENVELOPE + cost::SAMPLE_LAYER));
}

#[test]
fn file_zone_errors_carry_paths() {
    let z = "/voice/sources/0/zones/0";
    for (file, ok) in [
        ("samples/45-1.wav", true),
        ("a.WAV", true),
        ("../45.wav", false),
        ("/abs/45.wav", false),
        ("samples//45.wav", false),
        ("samples/45.flac", false),
        ("samples/4 5.wav", false),
    ] {
        let mut doc = zoned();
        set(&mut doc, &format!("{z}/file"), json!(file));
        if ok {
            compile_value(&doc).unwrap();
        } else {
            rejects(&doc, ErrorKind::Range, "$.voice.sources[0].zones[0].file");
        }
    }
    let mut doc = zoned();
    set(&mut doc, &format!("{z}/cents"), json!(150));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].zones[0].cents");
    let mut doc = zoned();
    set(&mut doc, &format!("{z}/keys/highest"), json!(20));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].zones[0].keys.highest",
    );
    let mut doc = zoned();
    remove(&mut doc, z, "keys");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].zones[0].keys");
    let mut doc = zoned();
    set(
        &mut doc,
        "/voice/sources/0/zones/1/velocities/lowest",
        json!(60),
    );
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0].zones[1]");
    assert!(message.contains("overlaps zone 0"), "{message}");
    let mut doc = zoned();
    set(&mut doc, "/voice/sources/0/zones/2/loop/end", json!(0.8));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].zones[2].loop.end",
    );
    let mut doc = zoned();
    doc["voice"]["sources"][0]["set"] = json!("salamander-grand");
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].set");
    let mut doc = zoned();
    set(&mut doc, "/voice/sources/0/zones", json!([]));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].zones");
    let mut doc = piano();
    doc["voice"]["sources"][0]["crossfade"] = json!("none");
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].crossfade");
    // The schema refuses the same mistakes.
    let mut doc = zoned();
    doc["voice"]["sources"][0]["zones"][0]["stretch"] = json!(2);
    assert!(!validate(&doc).is_empty());
}
