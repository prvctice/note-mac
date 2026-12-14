//! The tonewheel family's format: validation errors and their JSON paths for
//! every new field, the schema, the cost budget and unsupported layouts.
mod common;
use common::schema::{validate, Mutation};
use note_dsp::{InstrumentEngine, VoiceParams};
use note_instrument::{bundled, compile_value, cost, ErrorKind, Family, KeyContext};
use serde_json::{json, Value};

fn organ() -> Value {
    serde_json::from_str(bundled("organ").unwrap()).unwrap()
}
fn glass() -> Value {
    serde_json::from_str(bundled("glass").unwrap()).unwrap()
}
/// Replace the value at `pointer`, or add it to its parent object.
fn set(doc: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = doc
        .pointer_mut(parent)
        .unwrap_or_else(|| panic!("no {parent}"));
    match parent {
        Value::Object(map) => {
            map.insert(key.to_string(), value);
        }
        Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
        _ => panic!("{pointer}"),
    }
}
fn remove(doc: &mut Value, pointer: &str, key: &str) {
    doc.pointer_mut(pointer)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no {pointer}"))
        .remove(key);
}
fn sources(doc: &mut Value) -> &mut Vec<Value> {
    doc["voice"]["sources"].as_array_mut().unwrap()
}
fn bus(doc: &mut Value) -> &mut Vec<Value> {
    doc["bus"].as_array_mut().unwrap()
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
fn tonewheel_costs() {
    // The voice, its lowpass, the table path, nine sustained table drawbars,
    // a decaying table percussion tone and the click (noise and highpass).
    const BARS: u32 =
        cost::ENVELOPE + cost::LOWPASS + cost::TABLE_VOICE + 9 * cost::TABLE_OSCILLATOR;
    const PERCUSSION: u32 = cost::TABLE_OSCILLATOR + cost::MODE_DECAY;
    const CLICK: u32 = cost::NOISE + cost::BIQUAD;
    assert_eq!(cost::units(BARS + PERCUSSION + CLICK), 36);
    assert_eq!(compile_value(&organ()).unwrap().cost(), 36);
    let mut doc = organ();
    sources(&mut doc).truncate(2);
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(BARS + PERCUSSION)
    );
    sources(&mut doc).truncate(1);
    assert_eq!(compile_value(&doc).unwrap().cost(), cost::units(BARS));
    // Direct sines skip the table path.
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/waveform", json!("sine"));
    set(&mut doc, "/voice/sources/1/waveform", json!("sine"));
    assert_eq!(
        compile_value(&doc).unwrap().cost(),
        cost::units(
            cost::ENVELOPE + cost::LOWPASS + 10 * cost::SINE_OSCILLATOR + cost::MODE_DECAY + CLICK
        )
    );
    // The largest tonewheel voice (nine table bars, table percussion and the
    // click) is the Organ itself, inside the budget.
    const { assert!(cost::units(BARS + PERCUSSION + CLICK) <= cost::MAX_VOICE) };
}

#[test]
fn source_layout_errors_carry_paths() {
    // The drawbars come first, then at most one percussion, then at most one
    // noise burst.
    let mut doc = organ();
    sources(&mut doc).swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[0].type");
    let mut doc = organ();
    let bars = doc["voice"]["sources"][0].clone();
    sources(&mut doc).insert(1, bars);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1].type");
    let mut doc = organ();
    sources(&mut doc).swap(1, 2);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[2].type");
    let mut doc = organ();
    let modal = glass()["voice"]["sources"][0].clone();
    sources(&mut doc).push(modal);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[3].type");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/type", json!("fm"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[2].type");
    // A modal voice refuses tonewheel sources.
    let mut doc = glass();
    let percussion = organ()["voice"]["sources"][1].clone();
    sources(&mut doc).push(percussion);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.sources[1].type");

    // Drawbars.
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/bars", json!([]));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].bars");
    let mut doc = organ();
    let bar = doc["voice"]["sources"][0]["bars"][0].clone();
    doc["voice"]["sources"][0]["bars"]
        .as_array_mut()
        .unwrap()
        .push(bar);
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].bars");
    let mut doc = organ();
    remove(&mut doc, "/voice/sources/0/bars/3", "level");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].bars[3].level");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/bars/3/decay", json!(1));
    rejects(
        &doc,
        ErrorKind::UnknownField,
        "$.voice.sources[0].bars[3].decay",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/bars/3/ratio", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].bars[3].ratio");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/waveform", json!("pulse"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].waveform");

    // The frequency limit rule.
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/limit/rule", json!("wrap"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[0].limit.rule");
    let mut doc = organ();
    remove(&mut doc, "/voice/sources/0/limit", "hz");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[0].limit.hz");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/limit/hz", json!("0.6 * sr"));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[0].limit.hz");
    assert!(message.contains("10 Hz..=sr/2"), "{message}");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/limit/hz", json!(5));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[0].limit.hz");
    // Without a limit nothing folds: a valid layout.
    let mut doc = organ();
    remove(&mut doc, "/voice/sources/0", "limit");
    compile_value(&doc).unwrap();

    // Percussion.
    let mut doc = organ();
    set(&mut doc, "/voice/sources/1/when", json!("sometimes"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[1].when");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/1/decay", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].decay");
    let mut doc = organ();
    remove(&mut doc, "/voice/sources/1", "stop");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[1].stop");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/1/stop", json!(11));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].stop");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/1/enabled", json!(2));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[1].enabled");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/1/trigger", json!("first_key"));
    rejects(&doc, ErrorKind::UnknownField, "$.voice.sources[1].trigger");

    // The key click: the shared noise block, seeded, through a highpass.
    let mut doc = organ();
    set(
        &mut doc,
        "/voice/sources/2/burst/random/seed",
        json!(2147483648u64),
    );
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[2].burst.random.seed",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/random/seed", json!(1.5));
    rejects(
        &doc,
        ErrorKind::Type,
        "$.voice.sources[2].burst.random.seed",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/random", json!("host"));
    let message = rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[2].burst.random",
    );
    assert!(message.contains("seeded"), "{message}");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/seconds", json!(0));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[2].burst.seconds");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/round", json!("nearest"));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[2].burst.round");
    let mut doc = organ();
    set(
        &mut doc,
        "/voice/sources/2/burst/fade/decay",
        json!("0.002 * sr"),
    );
    rejects(&doc, ErrorKind::Type, "$.voice.sources[2].burst.fade.decay");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/fade/decay", json!(0));
    rejects(
        &doc,
        ErrorKind::Range,
        "$.voice.sources[2].burst.fade.decay",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/burst/fade/power", json!(1));
    rejects(&doc, ErrorKind::Type, "$.voice.sources[2].burst.fade");
    let mut doc = organ();
    remove(&mut doc, "/voice/sources/2/filter", "cutoff");
    rejects(&doc, ErrorKind::Missing, "$.voice.sources[2].filter.cutoff");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/filter/cutoff", json!("sr"));
    rejects(&doc, ErrorKind::Range, "$.voice.sources[2].filter.cutoff");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/filter/type", json!("lowpass"));
    rejects(
        &doc,
        ErrorKind::Unsupported,
        "$.voice.sources[2].filter.type",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/enabled", json!("click * 2"));
    let message = rejects(&doc, ErrorKind::Range, "$.voice.sources[2].enabled");
    assert!(message.contains("variation"), "{message}");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/2/enabled", json!("clicks"));
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.sources[2].enabled",
    );
}

#[test]
fn chain_end_and_velocity_errors_carry_paths() {
    let mut doc = organ();
    doc["voice"]["chain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "tremolo", "rate": 5, "base": 0.9, "depth": 0.1}));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[1].type");
    let mut doc = organ();
    let lowpass = doc["voice"]["chain"][0].clone();
    doc["voice"]["chain"].as_array_mut().unwrap().push(lowpass);
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[1]");
    let mut doc = organ();
    set(&mut doc, "/voice/chain/0/sweep", json!({"duration": 1}));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain[0].sweep");
    let mut doc = organ();
    set(&mut doc, "/voice/chain", json!([]));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.chain");
    let mut doc = organ();
    set(&mut doc, "/voice/ends", json!("max_length"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");
    let mut doc = organ();
    set(&mut doc, "/voice/ends", json!("samples"));
    rejects(&doc, ErrorKind::Unsupported, "$.voice.ends");

    // Velocity ignored: no expression may read v.
    let mut doc = organ();
    set(
        &mut doc,
        "/voice/chain/0/cutoff",
        json!("clamp(5800 * b * v, 0, 0.45 * sr)"),
    );
    let message = rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.chain[0].cutoff",
    );
    assert!(message.contains("ignores velocity"), "{message}");
    let mut doc = organ();
    set(&mut doc, "/voice/sources/0/bars/0/level", json!("0.1 * v"));
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.sources[0].bars[0].level",
    );
    let mut doc = organ();
    set(&mut doc, "/voice/velocity/response", json!("loud"));
    rejects(&doc, ErrorKind::Type, "$.voice.velocity.response");
    // With velocity on, the same expression compiles; a modal voice may also
    // declare velocity ignored.
    let mut doc = organ();
    set(&mut doc, "/voice/velocity/response", json!("on"));
    set(&mut doc, "/voice/sources/0/bars/0/level", json!("0.1 * v"));
    compile_value(&doc).unwrap();
    let mut doc = glass();
    set(&mut doc, "/voice/velocity", json!({"response": "ignored"}));
    rejects(
        &doc,
        ErrorKind::UnknownIdentifier,
        "$.voice.chain[0].cutoff",
    );

    // A registration whose drawbars are all out divides by zero.
    let mut doc = organ();
    doc["variations"].as_array_mut().unwrap().push(json!({
        "name": "silent",
        "values": {"bar_16": 0, "bar_5_13": 0, "bar_8": 0, "bar_4": 0, "bar_2_23": 0,
                   "bar_2": 0, "bar_1_35": 0, "bar_1_13": 0, "bar_1": 0}
    }));
    let message = rejects(
        &doc,
        ErrorKind::NonFinite,
        "$.voice.sources[0].bars[0].level",
    );
    assert!(message.contains("variation silent"), "{message}");
}

#[test]
fn cabinet_errors_carry_paths() {
    // Only a tonewheel voice compiles the cabinet.
    let mut doc = glass();
    let organ_bus = organ()["bus"].clone();
    set(&mut doc, "/bus", organ_bus);
    let message = rejects(&doc, ErrorKind::Unsupported, "$.bus[0]");
    assert!(message.contains("tonewheel"), "{message}");
    // Both blocks or neither, scanner first, before the shared bus.
    let mut doc = organ();
    bus(&mut doc).remove(1);
    rejects(&doc, ErrorKind::Unsupported, "$.bus[0]");
    let mut doc = organ();
    bus(&mut doc).remove(0);
    rejects(&doc, ErrorKind::Unsupported, "$.bus[0]");
    let mut doc = organ();
    bus(&mut doc).swap(0, 1);
    rejects(&doc, ErrorKind::Unsupported, "$.bus[1]");
    let mut doc = organ();
    let gain = bus(&mut doc).remove(2);
    bus(&mut doc).insert(0, gain);
    rejects(&doc, ErrorKind::Unsupported, "$.bus[1]");
    let mut doc = organ();
    set(&mut doc, "/bus/0/type", json!("leslie"));
    rejects(&doc, ErrorKind::Unsupported, "$.bus[0].type");
    // A tonewheel voice without a cabinet plays dry.
    let mut doc = organ();
    bus(&mut doc).drain(0..2);
    let dry = compile_value(&doc).unwrap();
    assert_eq!(dry.family(), Family::Tonewheel);
    assert!(dry.cabinet_profile().is_none());
    let mut engine = InstrumentEngine::<2>::new(48000.0).unwrap();
    dry.prepare_organ(&mut engine, 2, common::ORGAN_BUS)
        .unwrap();
    dry.start_keyed(
        &mut engine,
        note_dsp::VoiceId(1),
        VoiceParams::default(),
        &dry.default_controls(),
        KeyContext::default(),
        common::keyed(&dry, KeyContext::default()),
    )
    .unwrap();
    assert_eq!(
        KeyContext::default(),
        KeyContext {
            first_key: true,
            trigger: None,
            destination: None
        }
    );

    // Settings: exactly the app's names.
    let mut doc = organ();
    set(
        &mut doc,
        "/bus/0/settings/lush",
        json!({"mix": 0.4, "depth": 0.0004}),
    );
    rejects(&doc, ErrorKind::UnknownField, "$.bus[0].settings.lush");
    let mut doc = organ();
    remove(&mut doc, "/bus/0/settings", "wide");
    rejects(&doc, ErrorKind::Missing, "$.bus[0].settings.wide");
    let mut doc = organ();
    set(&mut doc, "/bus/0/default", json!("lush"));
    rejects(&doc, ErrorKind::Type, "$.bus[0].default");
    let mut doc = organ();
    remove(&mut doc, "/bus/1/speeds", "still");
    rejects(&doc, ErrorKind::Missing, "$.bus[1].speeds.still");
    let mut doc = organ();
    set(&mut doc, "/bus/1/default", json!("brake"));
    rejects(&doc, ErrorKind::Type, "$.bus[1].default");
    let mut doc = organ();
    set(&mut doc, "/bus/0/settings/warm/mix", json!(1.5));
    rejects(&doc, ErrorKind::Range, "$.bus[0].settings.warm.mix");
    // Numbers only at bus scope (prepared once, not per note).
    let mut doc = organ();
    set(&mut doc, "/bus/0/rate", json!("6.8 * b"));
    rejects(&doc, ErrorKind::Type, "$.bus[0].rate");
    let mut doc = organ();
    set(&mut doc, "/bus/1/horn/width", json!(2));
    rejects(&doc, ErrorKind::Range, "$.bus[1].horn.width");
    let mut doc = organ();
    remove(&mut doc, "/bus/1/drum", "ramp");
    rejects(&doc, ErrorKind::Missing, "$.bus[1].drum.ramp");
    let mut doc = organ();
    set(&mut doc, "/bus/1/crossover/frequency", json!(10));
    rejects(&doc, ErrorKind::Range, "$.bus[1].crossover.frequency");
    let mut doc = organ();
    set(&mut doc, "/bus/1/crossover/slope", json!(12));
    rejects(&doc, ErrorKind::UnknownField, "$.bus[1].crossover.slope");
    // Every swept delay must fit its line.
    let mut doc = organ();
    set(&mut doc, "/bus/1/horn/doppler", json!(0.03));
    let message = rejects(&doc, ErrorKind::Range, "$.bus[1]");
    assert!(message.contains("max_delay"), "{message}");
    let mut doc = organ();
    set(&mut doc, "/bus/0/settings/wide/depth", json!(0.02));
    rejects(&doc, ErrorKind::Range, "$.bus[1]");
}

#[test]
fn the_organ_conforms_to_the_schema() {
    assert_eq!(validate(&organ()), Vec::<String>::new());
    let mut dry = organ();
    bus(&mut dry).drain(0..2);
    assert_eq!(validate(&dry), Vec::<String>::new());
    let cases: Vec<Mutation> = vec![
        (
            "$.voice.velocity.response: enum",
            Box::new(|d| d["voice"]["velocity"]["response"] = json!("loud")),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| {
                let bars: Vec<Value> = (0..10).map(|_| json!({"ratio": 1, "level": 0.1})).collect();
                d["voice"]["sources"][0]["bars"] = Value::Array(bars);
            }),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["limit"]["rule"] = json!("wrap")),
        ),
        (
            "$.voice.sources[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][1]["when"] = json!("sometimes")),
        ),
        (
            "$.voice.sources[1]: oneOf (0 match)",
            Box::new(|d| {
                d["voice"]["sources"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("stop");
            }),
        ),
        (
            "$.voice.sources[2]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][2]["burst"]["random"]["seed"] = json!(1.5)),
        ),
        (
            "$.voice.sources[2]: oneOf (0 match)",
            Box::new(|d| {
                d["voice"]["sources"][2]["filter"] = json!({"type": "highpass", "q": 0.7})
            }),
        ),
        (
            "$.bus[0]: oneOf (0 match)",
            Box::new(|d| {
                d["bus"][0]["settings"]
                    .as_object_mut()
                    .unwrap()
                    .remove("wide");
            }),
        ),
        (
            "$.bus[0]: oneOf (0 match)",
            Box::new(|d| d["bus"][0]["default"] = json!("lush")),
        ),
        (
            "$.bus[1]: oneOf (0 match)",
            Box::new(|d| d["bus"][1]["horn"]["width"] = json!(2)),
        ),
        (
            "$.bus[1]: oneOf (0 match)",
            Box::new(|d| {
                d["bus"][1]["speeds"]
                    .as_object_mut()
                    .unwrap()
                    .remove("still");
            }),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = organ();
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
