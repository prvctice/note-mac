//! The string family's format (Ice): validation errors and their JSON
//! paths, the schema, and the cost budget.
mod common;
use common::schema::{validate, Mutation};
use note_dsp::{instrument::Instrument, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, compile, compile_value, cost, ErrorKind, Family};
use serde_json::{json, Value};

fn ice() -> Value {
    serde_json::from_str(bundled("ice").unwrap()).unwrap()
}
/// Replace the value at `pointer`, or add it to its parent object.
fn set(doc: &mut Value, pointer: &str, value: Value) {
    if let Some(slot) = doc.pointer_mut(pointer) {
        *slot = value;
        return;
    }
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    doc.pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no {parent}"))
        .insert(key.to_string(), value);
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
fn ice_compiles_with_its_cost() {
    let def = compile(bundled("ice").unwrap()).unwrap();
    assert_eq!(def.family(), Family::Strings);
    assert_eq!(def.id(), Instrument::Ice.id());
    assert!(def.needs_waveforms());
    // The voice, eight table oscillators detuned by the tape, the partial's
    // stages, the thump (noise and lowpass), the swept voice lowpass, the amp
    // stages, the 2x shaper, two biquads and the string graph.
    let blocks = cost::ENVELOPE
        + 8 * cost::TABLE_OSCILLATOR
        + 8 * cost::MODULATED_DETUNE
        + cost::STAGES
        + cost::NOISE
        + cost::BIQUAD
        + cost::LOWPASS
        + cost::SWEEP
        + cost::STAGES
        + cost::SHAPER_2X
        + 2 * cost::BIQUAD
        + cost::STRING_GRAPH;
    assert_eq!(cost::units(blocks), 44);
    assert_eq!(def.cost(), 44);
    assert!(def.cost() <= cost::MAX_VOICE);
    let mut doc = ice();
    set(&mut doc, "/voice/sources/4/level", json!(0.1));
    remove(&mut doc, "/voice/chain/0", "sweep");
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(blocks - cost::STAGES - cost::SWEEP)
    );
}

#[test]
fn string_errors_carry_paths() {
    // Source layout: string x3, oscillator x2, noise.
    let mut doc = ice();
    doc["voice"]["sources"].as_array_mut().unwrap().swap(2, 3);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[2]");
    let mut doc = ice();
    doc["voice"]["sources"].as_array_mut().unwrap().remove(1);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[2]");
    let mut doc = ice();
    set(&mut doc, "/voice/sources/0/saw", json!(-1));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].saw");
    let mut doc = ice();
    remove(&mut doc, "/voice/sources/1", "detune");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[1].detune");
    let mut doc = ice();
    set(&mut doc, "/voice/sources/1/detune/base", json!(3000));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].detune.base");
    // One tape for every tone source, or none.
    let mut doc = ice();
    set(&mut doc, "/voice/sources/1/detune", json!(0.2));
    let message = rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1].detune");
    assert!(message.contains("same modulator"), "{message}");
    let mut doc = ice();
    remove(&mut doc, "/voice/sources/4", "detune");
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[4].detune");
    let mut doc = ice();
    for i in 0..5 {
        let base = doc["voice"]["sources"][i]["detune"]["base"].clone();
        doc["voice"]["sources"][i]["detune"] = base;
    }
    doc.as_object_mut().unwrap().remove("instrument");
    let still = compile_value(&doc).unwrap();
    let (_, strings) = still
        .string_profiles(48000.0, &VoiceParams::default(), &still.default_controls())
        .unwrap();
    assert_eq!(strings.tape, None);
    // Oscillators: table waveforms; the body level is constant.
    let mut doc = ice();
    set(&mut doc, "/voice/sources/3/waveform", json!("sine"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[3].waveform");
    let mut doc = ice();
    set(&mut doc, "/voice/sources/3/waveform", json!("triangle"));
    compile_value(&doc).unwrap();
    let mut doc = ice();
    let partial = doc["voice"]["sources"][4]["level"].clone();
    set(&mut doc, "/voice/sources/3/level", partial);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[3].level");
    let mut doc = ice();
    set(&mut doc, "/voice/sources/4/level/stages/0/end", json!(0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[4].level.stages[0].end",
    );
    // The thump.
    let mut doc = ice();
    set(&mut doc, "/voice/sources/5/burst/random", json!("host"));
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[5].burst.random",
    );
    let mut doc = ice();
    set(
        &mut doc,
        "/voice/sources/5/burst/random/seed",
        json!(1u64 << 40),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[5].burst.random.seed",
    );
    let mut doc = ice();
    set(&mut doc, "/voice/sources/5/burst/random/seed", json!(1.5));
    rejects(
        &doc,
        ErrorKind::Type,
        "$.voice.sources[5].burst.random.seed",
    );
    let mut doc = ice();
    set(
        &mut doc,
        "/voice/sources/5/filter",
        json!({ "type": "bandpass", "frequency": 900 }),
    );
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[5].filter.type",
    );
    // The chain: lowpass, amp, shaper, gain, high_shelf, highpass.
    let mut doc = ice();
    doc["voice"]["chain"].as_array_mut().unwrap().swap(4, 5);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[4]");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/2/curve", json!("rhodes"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[2].curve");
    let mut doc = ice();
    remove(&mut doc, "/voice/chain/1", "stages");
    rejects(&doc, ErrorKind::Missing, "$.voice.chain[1].stages");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/1/stages/2/over", json!(100));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[1].stages[2].over");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/1/stages/1/end", json!(0.008));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[1].stages[1].end");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/0/sweep/duration", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[0].sweep.duration");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/0/sweep/to", json!("hz * 1e6"));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[0].sweep.to");
    let mut doc = ice();
    set(&mut doc, "/voice/chain/3/value", json!(5));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[3].value");
    // Linear envelope, release end rule.
    let mut doc = ice();
    set(&mut doc, "/voice/envelope/curve", json!("exponential"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.envelope.curve");
    let mut doc = ice();
    set(&mut doc, "/voice/ends", json!("samples"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
}

#[test]
fn ice_conforms_to_the_schema_which_rejects_structural_mistakes() {
    assert_eq!(validate(&ice()), Vec::<String>::new());
    let cases: Vec<Mutation> = vec![
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["level"] = json!({ "from": 1 })),
        ),
        (
            "$.voice.sources[5]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][5]["burst"]["random"] = json!({ "seed": 1.5 })),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][1]["stages"] = json!([])),
        ),
        (
            "$.instrument.modulators[0].lfos: maxItems",
            Box::new(|d| {
                let lfo = d["instrument"]["modulators"][0]["lfos"][0].clone();
                d["instrument"]["modulators"][0]["lfos"]
                    .as_array_mut()
                    .unwrap()
                    .push(lfo);
            }),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = ice();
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
fn string_voices_need_their_bank_and_share_one_tape() {
    let rate = 48000.0;
    let def = compile(bundled("ice").unwrap()).unwrap();
    let controls = def.default_controls();
    let params = VoiceParams {
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
    assert_eq!(
        def.start(&mut engine, VoiceId(1), params, &controls, common::on(&def)),
        Err(Error::NotPrepared)
    );
    def.prepare(&mut engine, &[]).unwrap();
    def.start(&mut engine, VoiceId(1), params, &controls, common::on(&def))
        .unwrap();
    // Another seed is another bank; other tape motion another scope.
    let mut doc = ice();
    set(&mut doc, "/voice/sources/5/burst/random/seed", json!(128));
    let other = compile_value(&doc).unwrap();
    assert_eq!(
        other.prepare(&mut engine, &[]),
        Err(Error::InvalidParameter)
    );
    assert_eq!(
        other.start(
            &mut engine,
            VoiceId(2),
            params,
            &other.default_controls(),
            common::on(&other)
        ),
        Err(Error::NotPrepared)
    );
    let mut doc = ice();
    set(&mut doc, "/instrument/modulators/0/lfos/1/rate", json!(6.0));
    let other = compile_value(&doc).unwrap();
    assert_eq!(
        other.start(
            &mut engine,
            VoiceId(2),
            params,
            &other.default_controls(),
            common::on(&other)
        ),
        Err(Error::InvalidParameter)
    );
    assert_eq!(engine.active_voices(), 1);
    assert_eq!(
        def.tine_profile(rate, &params, &controls),
        Err(Error::InvalidParameter)
    );
}
