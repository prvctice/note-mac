//! Invalid documents are rejected with the right kind and JSON path.
use note_instrument::{bundled, compile, compile_value, compile_with_budget, cost, ErrorKind};
use serde_json::{json, Value};

fn glass() -> Value {
    serde_json::from_str(bundled("glass").unwrap()).unwrap()
}
fn waves() -> Value {
    serde_json::from_str(bundled("waves").unwrap()).unwrap()
}
fn set(doc: &mut Value, pointer: &str, value: Value) {
    *doc.pointer_mut(pointer)
        .unwrap_or_else(|| panic!("no {pointer}")) = value;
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
fn bundled_definitions_compile() {
    for id in ["glass", "waves"] {
        let def = compile(bundled(id).unwrap()).unwrap();
        assert_eq!(def.id(), id);
    }
    assert_eq!(compile(bundled("glass").unwrap()).unwrap().cost(), 12);
    assert_eq!(compile(bundled("waves").unwrap()).unwrap().cost(), 19);
}

#[test]
fn unknown_identifier_names_the_parameter() {
    let mut doc = glass();
    set(&mut doc, "/voice/chain/0/cutoff", json!("hz * 12 * tone"));
    let message = rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.chain[0].cutoff",
    );
    assert!(message.contains("'tone'"), "{message}");
    // Context inputs are only available where they mean something.
    let mut doc = glass();
    set(&mut doc, "/voice/envelope/level", json!("heard * v"));
    rejects(&doc, ErrorKind::UnknownIdentifier, "$.voice.envelope.level");
    let mut doc = glass();
    set(
        &mut doc,
        "/controls/release/seconds",
        json!("max(0.2, 0.65 * release * v)"),
    );
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.controls.release.seconds",
    );
    let mut doc = glass();
    set(&mut doc, "/voice/sources/0/modes/1/level", json!("sin(v)"));
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.sources[0].modes[1].level",
    );
}

#[test]
fn wrong_arity_and_syntax_are_rejected() {
    let mut doc = glass();
    set(
        &mut doc,
        "/voice/chain/1/position",
        json!("clamp((key - 60) / 80, -0.35)"),
    );
    rejects(&doc, ErrorKind::Arity, "$.voice.chain[1].position");
    let mut doc = glass();
    set(&mut doc, "/voice/envelope/level", json!("0.28 + * v"));
    rejects(&doc, ErrorKind::Syntax, "$.voice.envelope.level");
}

#[test]
fn too_many_modes_is_rejected_at_the_first_extra_mode() {
    let mut doc = glass();
    let modes: Vec<Value> = (1..=12)
        .map(|i| json!({"ratio": i, "level": 0.02, "decay": 1.0}))
        .collect();
    set(&mut doc, "/voice/sources/0/modes", Value::Array(modes));
    rejects(
        &doc,
        ErrorKind::TooManyModes,
        "$.voice.sources[0].modes[11]",
    );
    // Eleven fit; the limit counts all sources together.
    let mut doc = glass();
    let six: Vec<Value> = (1..=6)
        .map(|i| json!({"ratio": i, "level": 0.02, "decay": 1.0}))
        .collect();
    set(
        &mut doc,
        "/voice/sources/0/modes",
        Value::Array(six.clone()),
    );
    let mut second = doc["voice"]["sources"][0].clone();
    second["modes"] = Value::Array(six);
    doc["voice"]["sources"].as_array_mut().unwrap().push(second);
    rejects(&doc, ErrorKind::TooManyModes, "$.voice.sources[1].modes[5]");
}

#[test]
fn voice_costs_are_counted_against_the_budget() {
    // Eleven sustained sawtooth modes with Waves's sweep and pan fit.
    let mut doc = waves();
    let modes: Vec<Value> = (0..11)
        .map(|i| json!({"waveform": "sawtooth", "ratio": 1.0, "level": 0.03, "detune": i}))
        .collect();
    set(&mut doc, "/voice/sources/0/modes", Value::Array(modes));
    let table = cost::ENVELOPE
        + cost::LOWPASS
        + cost::TABLE_VOICE
        + 11 * cost::TABLE_OSCILLATOR
        + cost::SWEEP
        + cost::PAN;
    let def = compile_value(&doc).unwrap();
    assert_eq!(def.cost(), cost::units(table));
    assert_eq!(def.cost(), 40);
    // The same bank of direct sines skips the table path.
    for mode in doc["voice"]["sources"][0]["modes"].as_array_mut().unwrap() {
        mode["waveform"] = json!("sine");
    }
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(
            cost::ENVELOPE + cost::LOWPASS + 11 * cost::SINE_OSCILLATOR + cost::SWEEP + cost::PAN
        )
    );
}

#[test]
fn a_voice_over_the_budget_is_refused() {
    // The heaviest modal voice: eleven decaying table modes with a sweep,
    // tremolo and pan. It measures about 310 ns per voice-sample (49.5 units,
    // examples/cost_measure.rs) and costs 49 > 48.
    let mut doc = waves();
    let modes: Vec<Value> = (0..11)
        .map(|i| json!({"waveform": "sine_table", "ratio": 1.0 + 0.37 * i as f64, "level": 0.03, "decay": 30}))
        .collect();
    set(&mut doc, "/voice/sources/0/modes", Value::Array(modes));
    doc["voice"]["chain"].as_array_mut().unwrap().insert(
        1,
        json!({"type": "tremolo", "rate": 4.7, "base": 0.9, "depth": 0.1}),
    );
    let heavy = cost::ENVELOPE
        + cost::LOWPASS
        + cost::TABLE_VOICE
        + 11 * (cost::TABLE_OSCILLATOR + cost::MODE_DECAY)
        + cost::SWEEP
        + cost::TREMOLO
        + cost::PAN;
    assert_eq!(cost::units(heavy), 49);
    let message = rejects(&doc, ErrorKind::OverBudget, "$.voice");
    assert!(message.contains("voice cost 49"), "{message}");
    assert!(message.contains(&format!("budget of {}", cost::MAX_VOICE)));
    assert!(message.contains("table voice 1.47"), "{message}");
    // A host may set its own budget: this voice fits 49, and Ice (44) does
    // not fit 40.
    assert_eq!(compile_with_budget(&doc, 49).unwrap().cost(), 49);
    let ice: Value = serde_json::from_str(bundled("ice").unwrap()).unwrap();
    let error = compile_with_budget(&ice, 40).unwrap_err();
    assert_eq!(error.kind, ErrorKind::OverBudget);
    // Ten such modes fit.
    doc["voice"]["sources"][0]["modes"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(heavy - cost::TABLE_OSCILLATOR - cost::MODE_DECAY)
    );
}

#[test]
fn every_bundled_instrument_fits_the_budget() {
    // Calibrated costs (docs/rust/INSTRUMENT-FORMAT.md, Integration status).
    let expected = [
        ("glass", 12),
        ("waves", 19),
        ("wurlitzer", 12),
        ("vibraphone", 10),
        ("piano", 4),
        ("lofi", 4),
        ("organ", 36),
        ("rhodes", 29),
        ("ice", 44),
    ];
    for (id, units) in expected {
        let def = compile(bundled(id).unwrap()).unwrap();
        assert_eq!(def.cost(), units, "{id}");
        assert!(def.cost() <= cost::MAX_VOICE);
    }
    assert_eq!(cost::MAX_VOICE, 48);
}

#[test]
fn more_than_eight_macros_are_refused() {
    let mut doc = glass();
    doc["macros"] = Value::Array(
        ["m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9"]
            .iter()
            .map(|n| json!({"name": n}))
            .collect(),
    );
    rejects(&doc, ErrorKind::TooManyControls, "$.macros");
    doc["macros"].as_array_mut().unwrap().pop();
    compile_value(&doc).unwrap();
}

#[test]
fn nan_producing_expressions_are_found_at_validation() {
    let mut doc = glass();
    set(&mut doc, "/voice/envelope/level", json!("log(v - 0.6)"));
    let message = rejects(&doc, ErrorKind::NonFinite, "$.voice.envelope.level");
    assert!(message.contains("NaN"), "{message}");
    let mut doc = glass();
    set(
        &mut doc,
        "/voice/chain/1/position",
        json!("0.1 / (key - 60)"),
    );
    rejects(&doc, ErrorKind::NonFinite, "$.voice.chain[1].position");
    let mut doc = glass();
    set(
        &mut doc,
        "/voice/sources/0/modes/0/level",
        json!("pow(-1, v)"),
    );
    rejects(
        &doc,
        ErrorKind::NonFinite,
        "$.voice.sources[0].modes[0].level",
    );
    // A constant that is not finite is caught at parse time.
    let mut doc = glass();
    set(&mut doc, "/voice/chain/0/q", json!("0 / 0"));
    rejects(&doc, ErrorKind::NonFinite, "$.voice.chain[0].q");
}

#[test]
fn evaluated_ranges_are_enforced() {
    let mut doc = glass();
    set(&mut doc, "/voice/sources/0/modes/0/level", json!(5.0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].modes[0].level");
    // Only out of range for loud notes: found by the velocity probes.
    let mut doc = glass();
    set(&mut doc, "/voice/envelope/level", json!("0.28 + 4 * v"));
    rejects(&doc, ErrorKind::Range, "$.voice.envelope.level");
    // Above sr / 2 at 44.1 kHz.
    let mut doc = glass();
    set(&mut doc, "/voice/chain/0/cutoff", json!("hz * 20"));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[0].cutoff");
    let mut doc = glass();
    doc["voice"]["sources"][0]["modes"][0]["attack"] = json!(6.0);
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].modes[0].decay");
}

#[test]
fn release_inverse_must_invert_the_mapping() {
    let mut doc = glass();
    set(&mut doc, "/controls/release/inverse", json!("heard / 0.6"));
    let message = rejects(&doc, ErrorKind::Inverse, "$.controls.release.inverse");
    assert!(message.contains("does not invert"), "{message}");
}

#[test]
fn structure_errors_carry_paths() {
    let mut doc = glass();
    doc["voice"]["extra"] = json!(1);
    rejects(&doc, ErrorKind::UnknownField, "$.voice.extra");
    let mut doc = glass();
    doc.as_object_mut().unwrap().remove("gm_program");
    rejects(&doc, ErrorKind::Missing, "$.gm_program");
    let mut doc = glass();
    set(&mut doc, "/format", json!("note.instrument/2"));
    rejects(&doc, ErrorKind::Format, "$.format");
    let mut doc = glass();
    set(&mut doc, "/voice/sources/0/type", json!("granular"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].type");
    let mut doc = glass();
    set(&mut doc, "/voice/sources/0/waveform", json!("noise"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].waveform");
    let mut doc = glass();
    set(&mut doc, "/voice/chain/0/cutoff", json!(true));
    rejects(&doc, ErrorKind::Type, "$.voice.chain[0].cutoff");
    let mut doc = glass();
    set(&mut doc, "/gm_program", json!(128));
    rejects(&doc, ErrorKind::Range, "$.gm_program");
    let mut doc = glass();
    doc["bus"].as_array_mut().unwrap().swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.bus[1]");
    let error = compile("{\"format\": ").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Json);
}

#[test]
fn macro_and_variation_errors_carry_paths() {
    let mut doc = glass();
    doc["macros"] = json!([{"name": "tone", "default": 2}]);
    rejects(&doc, ErrorKind::Range, "$.macros[0].default");
    let mut doc = glass();
    doc["macros"] = json!([{"name": "hz"}]);
    rejects(&doc, ErrorKind::Duplicate, "$.macros[0].name");
    let mut doc = glass();
    doc["macros"] = json!([{"name": "tone"}]);
    doc["variations"] = json!([{"name": "dark", "macros": {"nope": 0.5}}]);
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.variations[0].macros.nope",
    );
    let mut doc = glass();
    doc["macros"] = json!([{"name": "tone"}]);
    doc["variations"] = json!([{"name": "dark", "macros": {"tone": 3}}]);
    rejects(&doc, ErrorKind::Range, "$.variations[0].macros.tone");
}

fn wurlitzer() -> Value {
    serde_json::from_str(bundled("wurlitzer").unwrap()).unwrap()
}

#[test]
fn struck_definitions_compile_with_their_costs() {
    // Envelope 1 + lowpass 3 + sine modes 2 each + tremolo 2.
    let wurlitzer = compile(bundled("wurlitzer").unwrap()).unwrap();
    let vibraphone = compile(bundled("vibraphone").unwrap()).unwrap();
    assert_eq!(wurlitzer.id(), "wurlitzer");
    assert_eq!(vibraphone.id(), "vibraphone");
    assert_eq!(wurlitzer.cost(), 12);
    assert_eq!(vibraphone.cost(), 10);
    // Tremolo costs the same anywhere: Glass's four decaying sines, lowpass
    // and pan, plus one.
    let mut doc = glass();
    doc["voice"]["chain"].as_array_mut().unwrap().insert(
        1,
        json!({"type": "tremolo", "rate": 5, "base": 0.9, "depth": 0.1}),
    );
    let glass_blocks =
        cost::ENVELOPE + cost::LOWPASS + 4 * (cost::SINE_OSCILLATOR + cost::MODE_DECAY) + cost::PAN;
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(glass_blocks + cost::TREMOLO)
    );
}

#[test]
fn tremolo_values_are_checked() {
    let cases = [
        ("/voice/chain/1/rate", json!(0), ErrorKind::Range),
        ("/voice/chain/1/rate", json!(100), ErrorKind::Range),
        ("/voice/chain/1/base", json!(-0.5), ErrorKind::Range),
        ("/voice/chain/1/depth", json!(5), ErrorKind::Range),
        (
            "/voice/chain/1/depth",
            json!("0.1 * wobble"),
            ErrorKind::UnknownIdentifier,
        ),
        (
            "/voice/chain/1/rate",
            json!("clamp(v, 1)"),
            ErrorKind::Arity,
        ),
        ("/voice/chain/1/rate", json!(true), ErrorKind::Type),
        // Only out of range for loud notes: found by the velocity probes.
        (
            "/voice/chain/1/depth",
            json!("0.1 + 5 * v"),
            ErrorKind::Range,
        ),
        // NaN for some velocities: found by the probes.
        (
            "/voice/chain/1/rate",
            json!("4.7 + log(v - 0.6)"),
            ErrorKind::NonFinite,
        ),
    ];
    for (pointer, value, kind) in cases {
        let mut doc = wurlitzer();
        set(&mut doc, pointer, value);
        let path = format!("$.voice.chain[1].{}", pointer.rsplit('/').next().unwrap());
        rejects(&doc, kind, &path);
    }
    // Expressions of the note are allowed (a key-tracked rate).
    let mut doc = wurlitzer();
    set(
        &mut doc,
        "/voice/chain/1/rate",
        json!("4.7 * (1 + 0.1 * pitch_t)"),
    );
    let def = compile_value(&doc).unwrap();
    let p = note_dsp::VoiceParams {
        midi: 84.0,
        ..Default::default()
    };
    let parts = def
        .profile(48000.0, &p, &def.default_controls())
        .unwrap()
        .parts();
    assert_eq!(parts.tremolo.unwrap().0, 4.7 * (1.0 + 0.1 * 1.0));
}

#[test]
fn tremolo_structure_errors_carry_paths() {
    let mut doc = wurlitzer();
    doc["voice"]["chain"][1]
        .as_object_mut()
        .unwrap()
        .remove("depth");
    rejects(&doc, ErrorKind::Missing, "$.voice.chain[1].depth");
    let mut doc = wurlitzer();
    doc["voice"]["chain"][1]["shape"] = json!("sine");
    rejects(&doc, ErrorKind::UnknownField, "$.voice.chain[1].shape");
    // Signal order is lowpass, tremolo, pan; each at most once.
    let mut doc = wurlitzer();
    doc["voice"]["chain"].as_array_mut().unwrap().swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0]");
    let mut doc = wurlitzer();
    let tremolo = doc["voice"]["chain"][1].clone();
    doc["voice"]["chain"].as_array_mut().unwrap().push(tremolo);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[2]");
    let mut doc = wurlitzer();
    let tremolo = doc["voice"]["chain"][1].clone();
    let chain = doc["voice"]["chain"].as_array_mut().unwrap();
    chain[1] = json!({"type": "pan", "position": 0});
    chain.push(tremolo);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[2]");
    // Tremolo before the pan is accepted.
    let mut doc = wurlitzer();
    doc["voice"]["chain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "pan", "position": "clamp((key - 60) / 80, -0.35, 0.35)"}));
    let with_pan = compile_value(&doc).unwrap().cost();
    assert_eq!(with_pan, 12);
    assert_eq!(
        with_pan,
        cost::units(
            cost::ENVELOPE
                + cost::LOWPASS
                + 4 * (cost::SINE_OSCILLATOR + cost::MODE_DECAY)
                + cost::TREMOLO
                + cost::PAN
        )
    );
}

#[test]
fn end_rules_are_checked() {
    let mut doc = wurlitzer();
    set(&mut doc, "/voice/ends", json!("samples"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    let mut doc = wurlitzer();
    set(&mut doc, "/voice/ends", json!(9));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    // Omitted means release only.
    let mut doc = wurlitzer();
    doc["voice"].as_object_mut().unwrap().remove("ends");
    let def = compile_value(&doc).unwrap();
    let parts = def
        .profile(48000.0, &Default::default(), &def.default_controls())
        .unwrap()
        .parts();
    assert!(!parts.notify_source_end);
}

#[test]
fn pitch_scaled_decay_is_probed_across_the_keyboard() {
    // Fine in the middle of the keyboard, zero (below 1 ms) from key 84 up.
    let mut doc = wurlitzer();
    set(
        &mut doc,
        "/voice/sources/0/modes/3/decay",
        json!("0.2 * (1.3 - pitch_t * 1.3)"),
    );
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0].modes[3].decay");
    assert!(message.contains("key=84"), "{message}");
    // A decay that falls to its attack is refused at the decay.
    let mut doc = wurlitzer();
    set(
        &mut doc,
        "/voice/sources/0/modes/3/decay",
        json!("max(0.003, 0.2 * (1.3 - pitch_t * 1.3))"),
    );
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].modes[3].decay");
}
