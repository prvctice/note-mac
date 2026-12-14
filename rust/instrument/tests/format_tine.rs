//! The tine family's format (Rhodes) and the instrument scope: validation
//! errors and their JSON paths, the schema, and the cost budget.
mod common;
use common::host::uniforms;
use common::schema::{validate, Mutation};
use note_dsp::{instrument::Instrument, Command, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, compile, compile_value, cost, ErrorKind, Family};
use serde_json::{json, Value};

fn rhodes() -> Value {
    serde_json::from_str(bundled("rhodes").unwrap()).unwrap()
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
fn rhodes_compiles_with_its_cost() {
    let def = compile(bundled("rhodes").unwrap()).unwrap();
    assert_eq!(def.family(), Family::Tine);
    assert_eq!(def.id(), Instrument::Rhodes.id());
    assert!(!def.needs_waveforms());
    // The voice, four table oscillators, three stage levels, the hammer
    // (noise and bandpass), the 2x shaper, four biquads, the pan and its
    // motion, and the tine graph (FM index, chorus delay, exponential
    // envelope).
    let blocks = cost::ENVELOPE
        + 4 * cost::TABLE_OSCILLATOR
        + 3 * cost::STAGES
        + cost::NOISE
        + cost::BIQUAD
        + cost::SHAPER_2X
        + 4 * cost::BIQUAD
        + cost::PAN
        + cost::MOVING_PAN
        + cost::TINE_GRAPH;
    assert_eq!(cost::units(blocks), 29);
    assert_eq!(def.cost(), 29);
    assert!(def.cost() <= cost::MAX_VOICE);
    // Constant levels cost no stages; a static pan does not move.
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level", json!(0.5));
    set(&mut doc, "/voice/chain/7/position", json!(0.1));
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(blocks - cost::STAGES - cost::MOVING_PAN)
    );
}

#[test]
fn instrument_scope_errors_carry_paths() {
    let mut doc = rhodes();
    set(&mut doc, "/instrument/lfos", json!([]));
    rejects(&doc, ErrorKind::UnknownField, "$.instrument.lfos");
    let mut doc = rhodes();
    let extra = doc["instrument"]["modulators"][0].clone();
    let mut third = extra.clone();
    third["name"] = json!("third");
    doc["instrument"]["modulators"]
        .as_array_mut()
        .unwrap()
        .push(third);
    rejects(&doc, ErrorKind::TooManyControls, "$.instrument.modulators");
    let mut doc = rhodes();
    set(
        &mut doc,
        "/instrument/modulators/1/name",
        json!("pan_motion"),
    );
    rejects(
        &doc,
        ErrorKind::Duplicate,
        "$.instrument.modulators[1].name",
    );
    let mut doc = rhodes();
    set(&mut doc, "/instrument/modulators/1/name", json!("key_hash"));
    rejects(
        &doc,
        ErrorKind::Duplicate,
        "$.instrument.modulators[1].name",
    );
    let mut doc = rhodes();
    doc["macros"] = json!([{ "name": "wobble" }]);
    set(&mut doc, "/instrument/modulators/1/name", json!("wobble"));
    rejects(
        &doc,
        ErrorKind::Duplicate,
        "$.instrument.modulators[1].name",
    );
    let mut doc = rhodes();
    set(&mut doc, "/instrument/modulators/1/name", json!("Motion"));
    rejects(&doc, ErrorKind::Type, "$.instrument.modulators[1].name");
    let mut doc = rhodes();
    set(&mut doc, "/instrument/modulators/0/lfos", json!([]));
    rejects(&doc, ErrorKind::Range, "$.instrument.modulators[0].lfos");
    let mut doc = rhodes();
    let lfo = json!({ "rate": 1, "depth": 0.1 });
    set(
        &mut doc,
        "/instrument/modulators/0/lfos",
        json!([lfo, lfo, lfo]),
    );
    rejects(&doc, ErrorKind::Range, "$.instrument.modulators[0].lfos");
    let mut doc = rhodes();
    set(
        &mut doc,
        "/instrument/modulators/0/lfos/0/shape",
        json!("square"),
    );
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.instrument.modulators[0].lfos[0].shape",
    );
    let mut doc = rhodes();
    set(&mut doc, "/instrument/modulators/0/lfos/0/rate", json!(0.0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.instrument.modulators[0].lfos[0].rate",
    );
    let mut doc = rhodes();
    set(
        &mut doc,
        "/instrument/modulators/0/lfos/0/rate",
        json!("3.9"),
    );
    rejects(
        &doc,
        ErrorKind::Type,
        "$.instrument.modulators[0].lfos[0].rate",
    );
    let mut doc = rhodes();
    set(
        &mut doc,
        "/instrument/modulators/0/lfos/0/depth",
        json!(1e4),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.instrument.modulators[0].lfos[0].depth",
    );
    let mut doc = rhodes();
    remove(&mut doc, "/instrument/modulators/0/lfos/0", "depth");
    rejects(
        &doc,
        ErrorKind::Missing,
        "$.instrument.modulators[0].lfos[0].depth",
    );
    // References by name.
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/6/time/mod", json!("vibrato"));
    let message = rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.chain[6].time.mod",
    );
    assert!(message.contains("pan_motion, chorus_motion"), "{message}");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/6/time/depth", json!(0.001));
    rejects(&doc, ErrorKind::UnknownField, "$.voice.chain[6].time.depth");
    let mut doc = rhodes();
    remove(&mut doc, "/voice/chain/6/time", "base");
    rejects(&doc, ErrorKind::Missing, "$.voice.chain[6].time.base");
    // A family that reads no instrument scope refuses one.
    let mut glass: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    glass["instrument"] = doc["instrument"].clone();
    rejects(&glass, ErrorKind::Unsupported, "$.instrument");
    glass["instrument"] = json!({});
    compile_value(&glass).unwrap();
    // Without the modulators the references are unknown.
    let mut doc = rhodes();
    doc.as_object_mut().unwrap().remove("instrument");
    let message = rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.chain[6].time.mod",
    );
    assert!(message.contains("declared: none"), "{message}");
}

#[test]
fn tine_structure_errors_carry_paths() {
    // Source layout: fm, oscillator, oscillator, noise.
    let mut doc = rhodes();
    let sources = doc["voice"]["sources"].as_array_mut().unwrap();
    sources.swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].type");
    let mut doc = rhodes();
    doc["voice"]["sources"].as_array_mut().unwrap().swap(1, 3);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1]");
    let mut doc = rhodes();
    doc["voice"]["sources"].as_array_mut().unwrap().pop();
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/type", json!("string"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1]");
    // The FM pair.
    let mut doc = rhodes();
    remove(&mut doc, "/voice/sources/0", "modulator");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].modulator");
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/0/modulator/index/end",
        json!([0.1, 0.1, 0.1]),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].modulator.index.end",
    );
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/0/modulator/index/end",
        json!([0, "v * 0.22"]),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].modulator.index.end[0]",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/0/modulator/index/end", json!(0.3));
    compile_value(&doc).unwrap();
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/0/modulator/index/to", json!(0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[0].modulator.index.to",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/0/modulator/ratio", json!(100));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].modulator.ratio");
    // Oscillators and stage levels.
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/waveform", json!("sawtooth"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1].waveform");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/detune", json!(3));
    rejects(&doc, ErrorKind::UnknownField, "$.voice.sources[1].detune");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/stages", json!([]));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].level.stages");
    let mut doc = rhodes();
    let stage = json!({ "to": 0.5, "end": 1 });
    set(
        &mut doc,
        "/voice/sources/1/level/stages",
        json!([stage, stage, stage, stage, stage]),
    );
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].level.stages");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/stages/0/to", json!(0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[1].level.stages[0].to",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/from", json!(-1));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].level.from");
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/1/level/stages/1/end",
        json!(0.004),
    );
    let message = rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[1].level.stages[1].end",
    );
    assert!(message.contains("increase"), "{message}");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/stages/1/hold", json!(1));
    rejects(
        &doc,
        ErrorKind::UnknownField,
        "$.voice.sources[1].level.stages[1].hold",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/stages/1/over", json!(0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[1].level.stages[1].over",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/1/level/stages/1/over", json!(2.5));
    compile_value(&doc).unwrap();
    // The hammer noise.
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/3/burst/random",
        json!({ "seed": 7 }),
    );
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[3].burst.random",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/burst/random", json!("dice"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[3].burst.random");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/burst/seconds", json!(2));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[3].burst.seconds");
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/burst/fade/power", json!(-1));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[3].burst.fade.power",
    );
    // The tine voice always plays its hammer: no enable expression.
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/enabled", json!(1));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[3].enabled");
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/3/filter",
        json!({ "type": "lowpass", "cutoff": 900 }),
    );
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[3].filter.type",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/filter/cutoff", json!(900));
    rejects(
        &doc,
        ErrorKind::UnknownField,
        "$.voice.sources[3].filter.cutoff",
    );
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/level", json!(5));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[3].level");
}

#[test]
fn tine_chain_and_envelope_errors_carry_paths() {
    let mut doc = rhodes();
    doc["voice"]["chain"].as_array_mut().unwrap().swap(1, 2);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[1]");
    let mut doc = rhodes();
    doc["voice"]["chain"].as_array_mut().unwrap().pop();
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/0/type", json!("tremolo"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0]");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/0/type", json!("reverb"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0].type");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/0/curve", json!("tape"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0].curve");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/0/curve", json!("tube"));
    rejects(&doc, ErrorKind::Type, "$.voice.chain[0].curve");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/0/oversample", json!(4));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0].oversample");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/1/frequency", json!(12));
    rejects(&doc, ErrorKind::UnknownField, "$.voice.chain[1].frequency");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/3/gain_db", json!(41));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[3].gain_db");
    let mut doc = rhodes();
    remove(&mut doc, "/voice/chain/4", "gain_db");
    rejects(&doc, ErrorKind::Missing, "$.voice.chain[4].gain_db");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/5/sweep", json!({ "duration": 1 }));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[5].sweep");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/6/time/base", json!(0.06));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[6].time.base");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/6/time/base", json!(0.049));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.chain[6].time.base");
    assert!(message.contains("0.05 s"), "{message}");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/7/position/base", json!(0.5));
    rejects(&doc, ErrorKind::Range, "$.voice.chain[7].position.base");
    let mut doc = rhodes();
    set(&mut doc, "/voice/chain/7/position", json!(0.5));
    compile_value(&doc).unwrap();
    // The envelope is exponential and needs an attack.
    let mut doc = rhodes();
    set(&mut doc, "/voice/envelope/curve", json!("linear"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.envelope.curve");
    let mut doc = rhodes();
    remove(&mut doc, "/voice/envelope", "curve");
    rejects(&doc, ErrorKind::Missing, "$.voice.envelope.curve");
    let mut doc = rhodes();
    set(&mut doc, "/voice/envelope/level", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.envelope.level");
    let mut doc = rhodes();
    set(&mut doc, "/controls/attack/seconds", json!(0));
    rejects(&doc, ErrorKind::Range, "$.controls.attack.seconds");
    let mut doc = rhodes();
    set(&mut doc, "/voice/ends", json!("max_length"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    // Other families refuse the exponential curve.
    let mut glass: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    set(&mut glass, "/voice/envelope/curve", json!("exponential"));
    rejects(&glass, ErrorKind::Unsupported, "$.voice.envelope.curve");
    // A family must start with its selecting source.
    let mut doc = rhodes();
    doc["voice"]["sources"].as_array_mut().unwrap().remove(0);
    let message = rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].type");
    assert!(
        message.contains("follows an fm or string source"),
        "{message}"
    );
}

#[test]
fn rhodes_conforms_to_the_schema_which_rejects_structural_mistakes() {
    assert_eq!(validate(&rhodes()), Vec::<String>::new());
    let cases: Vec<Mutation> = vec![
        (
            "$.instrument.modulators: maxItems",
            Box::new(|d| {
                let m = d["instrument"]["modulators"][0].clone();
                d["instrument"]["modulators"]
                    .as_array_mut()
                    .unwrap()
                    .push(m);
            }),
        ),
        (
            "$.instrument.modulators[0].lfos[0].shape: enum",
            Box::new(|d| d["instrument"]["modulators"][0]["lfos"][0]["shape"] = json!("saw")),
        ),
        (
            "$.voice.chain[6]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][6]["time"]["depth"] = json!(1)),
        ),
        (
            "$.voice.sources[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][1]["level"]["stages"] = json!([])),
        ),
        (
            "$.voice.sources[3]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][3]["burst"]["random"] = json!("dice")),
        ),
        (
            "$.voice.envelope.curve: enum",
            Box::new(|d| d["voice"]["envelope"]["curve"] = json!("cubic")),
        ),
        (
            "$.voice.chain[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][0]["oversample"] = json!(4)),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = rhodes();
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
fn compiled_and_hand_written_voices_share_one_instrument_scope() {
    let rate = 48000.0;
    let def = compile(bundled("rhodes").unwrap()).unwrap();
    let controls = def.default_controls();
    let params = |id: u32| VoiceParams {
        midi: 50.0 + f64::from(id),
        start_time: 0.01,
        ..VoiceParams::default()
    };
    // The host supplies exactly the burst's uniforms.
    let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
    assert_eq!(
        def.prepare(&mut engine, &uniforms(100)),
        Err(Error::InvalidParameter)
    );
    def.prepare(&mut engine, &uniforms(def.noise_frames(rate)))
        .unwrap();
    // The hand-written path prepared the same bank; both kinds of voice
    // share the scope the first one started.
    engine
        .prepare_rhodes(&uniforms(def.noise_frames(rate)))
        .unwrap();
    engine
        .command(Command::StartInstrument {
            id: VoiceId(1),
            instrument: Instrument::Rhodes,
            params: params(1),
        })
        .unwrap();
    def.start(
        &mut engine,
        VoiceId(2),
        params(2),
        &controls,
        common::on(&def),
    )
    .unwrap();
    // A definition with other motion cannot join this scope.
    let mut doc = rhodes();
    set(&mut doc, "/instrument/modulators/0/lfos/0/rate", json!(4.0));
    let other = compile_value(&doc).unwrap();
    assert_eq!(
        other.start(
            &mut engine,
            VoiceId(3),
            params(3),
            &other.default_controls(),
            common::on(&other)
        ),
        Err(Error::InvalidParameter)
    );
    // Nor a definition whose hammer burst differs from the prepared bank.
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/burst/seconds", json!(0.05));
    let other = compile_value(&doc).unwrap();
    assert_eq!(
        other.start(
            &mut engine,
            VoiceId(3),
            params(3),
            &other.default_controls(),
            common::on(&other)
        ),
        Err(Error::NotPrepared)
    );
    assert_eq!(engine.active_voices(), 2);
    // Other families have no tine profile.
    let glass = compile(bundled("glass").unwrap()).unwrap();
    assert_eq!(
        glass.tine_profile(rate, &params(1), &glass.default_controls()),
        Err(Error::InvalidParameter)
    );
    assert_eq!(glass.noise_burst(), None);
}

/// The electric piano's tine options: the pickup curve, the tonebar, the
/// damper and the release scale compile, are priced and refuse their
/// misuses by path.
#[test]
fn the_pickup_tonebar_damper_and_release_scale_compile_and_refuse_misuse() {
    let ep: Value =
        serde_json::from_str(note_instrument::suite("note-electric-piano").unwrap()).unwrap();
    let def = compile_value(&ep).unwrap();
    assert_eq!(def.family(), Family::Tine);
    let plain = compile(bundled("rhodes").unwrap()).unwrap();
    // Pickup 1.60, tonebar (oscillator and stages) 3.48, damper 0.70:
    // 5.78 units more than the Rhodes.
    assert!(
        (5..=7).contains(&(def.cost() - plain.cost())),
        "{} vs {}",
        def.cost(),
        plain.cost()
    );
    let rate = 48000.0;
    let controls = def.default_controls();
    let params = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        ..VoiceParams::default()
    };
    let p = def.tine_profile(rate, &params, &controls).unwrap();
    assert!(p.pickup.is_some() && p.tonebar.is_some() && p.damper.is_some());
    let plain_p = plain
        .tine_profile(rate, &params, &plain.default_controls())
        .unwrap();
    assert!(plain_p.pickup.is_none() && plain_p.tonebar.is_none() && plain_p.damper.is_none());
    // The release scale multiplies the heard release (C4: lerp(1.5, 0.75, 0.5)).
    let heard = def.heard_release(params.release).unwrap();
    assert!(
        (p.release - heard * 1.125).abs() < 1e-9,
        "{} vs {heard}",
        p.release
    );

    // offset and reed belong to the pickup curve.
    let mut d = rhodes();
    set(&mut d, "/voice/chain/0/offset", json!(0.8));
    rejects(&d, ErrorKind::Unsupported, "$.voice.chain[0].offset");
    // The pickup needs an offset in 0.15..3.
    let mut d = ep.clone();
    remove(&mut d, "/voice/chain/0", "offset");
    rejects(&d, ErrorKind::Missing, "$.voice.chain[0].offset");
    let mut d = ep.clone();
    set(&mut d, "/voice/chain/0/offset", json!(0.05));
    rejects(&d, ErrorKind::Range, "$.voice.chain[0].offset");
    // A second noise source must start at the release, with the hammer's burst.
    let mut d = ep.clone();
    remove(&mut d, "/voice/sources/5", "start");
    rejects(&d, ErrorKind::Unsupported, "$.voice.sources[5]");
    let mut d = ep.clone();
    set(&mut d, "/voice/sources/5/burst/seconds", json!(0.05));
    rejects(&d, ErrorKind::Unsupported, "$.voice.sources[5]");
    // The hammer starts at the onset.
    let mut d = rhodes();
    set(&mut d, "/voice/sources/3/start", json!("release"));
    rejects(&d, ErrorKind::Unsupported, "$.voice.sources[3]");
    // Other families' noise does not start at the release.
    let mut d: Value = serde_json::from_str(bundled("ice").unwrap()).unwrap();
    set(&mut d, "/voice/sources/5/start", json!("release"));
    rejects(&d, ErrorKind::Unsupported, "$.voice.sources[5].start");
    // The schema carries them.
    assert_eq!(validate(&ep), Vec::<String>::new());
}

/// `rand`, `rand2` and `rand3`: three per-note uniforms in [0, 1), fixed
/// by the note's onset frame and key (the same note at the same moment
/// draws the same values; another onset or key draws others), probed at
/// both ends by the validator.
#[test]
fn per_note_uniforms_vary_by_onset_and_repeat_exactly() {
    let mut doc = rhodes();
    set(
        &mut doc,
        "/voice/sources/3/level",
        json!("(0.08 + v * v * 0.42) * 0.4 * lerp(0.5, 1.5, rand)"),
    );
    set(
        &mut doc,
        "/voice/chain/0/drive",
        json!("0.3 * lerp(0.9, 1.1, rand2) + 0 * rand3"),
    );
    let def = compile_value(&doc).unwrap();
    let controls = def.default_controls();
    let rate = 48000.0;
    let at = |start_time: f64, midi: f64| {
        let p = VoiceParams {
            midi,
            velocity: 0.7,
            start_time,
            ..VoiceParams::default()
        };
        def.tine_profile(rate, &p, &controls).unwrap()
    };
    // The same note at the same onset: identical.
    assert_eq!(at(1.0, 60.0), at(1.0, 60.0));
    // Eight strikes of C4: all different, all in range.
    let gains: Vec<f32> = (0..8)
        .map(|i| at(1.0 + 0.5 * f64::from(i), 60.0).hammer_gain)
        .collect();
    let base = (0.08 + 0.49 * 0.42) * 0.4;
    for (i, g) in gains.iter().enumerate() {
        assert!((f64::from(*g) / base - 1.0).abs() <= 0.5 + 1e-6, "{g}");
        assert!(gains[..i].iter().all(|h| h != g), "{gains:?}");
    }
    let spread = gains.iter().cloned().fold(f32::MIN, f32::max)
        / gains.iter().cloned().fold(f32::MAX, f32::min);
    assert!(spread > 1.2, "{gains:?}");
    // Another key at the same onset draws other values.
    assert_ne!(at(1.0, 60.0).hammer_gain, at(1.0, 61.0).hammer_gain);
    // The uniforms themselves: [0, 1), decorrelated.
    for i in 0..1000 {
        let u = note_instrument::note_uniforms(60.0, f64::from(i) * 0.013, rate);
        assert!(u.iter().all(|x| (0.0..1.0).contains(x)));
        assert!(u[0] != u[1] && u[1] != u[2]);
    }
    let mean: f64 = (0..4000)
        .map(|i| note_instrument::note_uniforms(64.0, f64::from(i) * 0.25, rate)[0])
        .sum::<f64>()
        / 4000.0;
    assert!((mean - 0.5).abs() < 0.02, "{mean}");
    // The validator probes rand at 1: a level that only overflows there is
    // refused, naming the point.
    let mut doc = rhodes();
    set(&mut doc, "/voice/sources/3/level", json!("3 + 2 * rand"));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[3].level");
    assert!(message.contains("rand=1"), "{message}");
    // Not in a chain (bus-wide, not per note).
    let mut ep: Value =
        serde_json::from_str(note_instrument::suite("note-electric-piano").unwrap()).unwrap();
    set(
        &mut ep,
        "/environment/chain/0/mix",
        json!("0.1 + 0.1 * rand"),
    );
    assert!(compile_value(&ep).is_err());
}
