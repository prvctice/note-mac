//! The attitude and environment sections and character documents:
//! validation with JSON paths, field rules, expressions over the axes and
//! macros, stable parameter ids and descriptions, live controls with
//! overrides, apply_character per field, and the bus budget.
use note_instrument::chain::{
    character, compile_character, ApplyMode, ChainControls, Field, CHARACTERS,
};
use note_instrument::{apply_character, bundled, compile, ErrorKind};
use serde_json::{json, Value};

fn glass() -> Value {
    let mut doc: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    doc["id"] = json!("glass_custom");
    doc
}
fn with(attitude: Value, environment: Option<Value>) -> Value {
    let mut doc = glass();
    doc["attitude"] = attitude;
    if let Some(e) = environment {
        doc["environment"] = e;
    }
    doc
}
fn error(doc: &Value) -> note_instrument::DefinitionError {
    compile(&doc.to_string()).unwrap_err()
}

#[test]
fn every_shipped_character_compiles_with_its_words() {
    assert_eq!(CHARACTERS.len(), 25);
    let mut attitudes = 0;
    for (id, json) in CHARACTERS {
        let c = compile_character(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(c.id, id);
        let info = c.info();
        assert!(info.name.is_some() && info.description.len() > 40, "{id}");
        assert!((3..=8).contains(&info.words.len()), "{id}");
        assert!(c.chain().cost() <= note_instrument::chain::bus_cost::MAX_BUS);
        // Every parameter has a stable, unique id under its field.
        let ids: Vec<&str> = c
            .chain()
            .parameters()
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "{id}");
        assert!(ids.iter().all(|p| p.starts_with(c.field.name())));
        if c.field == Field::Attitude {
            attitudes += 1;
        }
        // Some parameters follow the axes.
        assert!(
            c.chain().parameters().iter().any(|p| p.mapped()),
            "{id} has a 2D control"
        );
    }
    assert_eq!(attitudes, 16);
}

#[test]
fn field_rules_and_paths() {
    let chain = |blocks: Value| json!({ "chain": blocks });
    // A reverb is where it lives, not how it is treated.
    let e = error(&with(chain(json!([{ "type": "reverb" }])), None));
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::Unsupported, "$.attitude.chain[0].type")
    );
    assert!(e.message.contains("environment"), "{}", e.message);
    // Tape and EQ are attitude.
    let e = error(&with(
        chain(json!([])),
        Some(chain(json!([{ "type": "tape" }]))),
    ));
    assert_eq!(e.path, "$.environment.chain[0].type");
    // Delay, width and gain go in either.
    for t in ["delay", "width", "gain", "trim"] {
        compile(
            &with(
                chain(json!([{ "type": t }])),
                Some(chain(json!([{ "type": t }]))),
            )
            .to_string(),
        )
        .unwrap();
    }
    // Unknown fields and types, ranges.
    let e = error(&with(chain(json!([{ "type": "tape", "wobble": 1 }])), None));
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::UnknownField, "$.attitude.chain[0].wobble")
    );
    let e = error(&with(chain(json!([{ "type": "tape", "wow": 3 }])), None));
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::Range, "$.attitude.chain[0].wow")
    );
    let e = error(&with(chain(json!([{ "type": "vocoder" }])), None));
    assert_eq!(e.kind, ErrorKind::Unsupported);
    let e = error(&with(
        chain(json!([{ "type": "compressor", "preset": "suite" }])),
        None,
    ));
    assert!(e.message.contains("bus head"));
    let e = error(&with(
        chain(json!([{ "type": "eq", "bands": [{ "shape": "peak", "slope": 24 }] }])),
        None,
    ));
    assert_eq!(e.path, "$.attitude.chain[0].bands[0].slope");
    let e = error(&with(
        chain(json!([{ "type": "eq", "bands": [{ "shape": "peak", "gain_db": 40 }] }])),
        None,
    ));
    assert_eq!(e.path, "$.attitude.chain[0].bands[0].gain_db");
    // Keys.
    let e = error(&with(
        chain(json!([{ "type": "compressor", "key": { "track": 9 } }])),
        None,
    ));
    assert_eq!(e.path, "$.attitude.chain[0].key.track");
    let e = error(&with(
        chain(json!([
            { "type": "compressor", "key": { "track": 0 } },
            { "type": "compressor", "key": { "track": 1 } }
        ])),
        None,
    ));
    assert!(e.message.contains("one track key"));
    // Block ids: automatic and explicit, unique per field.
    let doc = with(
        chain(
            json!([{ "type": "eq", "bands": [{ "shape": "peak" }] }, { "type": "eq", "bands": [{ "shape": "peak" }] }]),
        ),
        None,
    );
    let compiled = compile(&doc.to_string()).unwrap();
    let ids: Vec<&str> = compiled
        .chain()
        .unwrap()
        .blocks()
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    assert_eq!(ids, ["eq", "eq_2"]);
    assert!(compiled
        .chain()
        .unwrap()
        .parameter("attitude.eq_2.bands.0.gain_db")
        .is_some());
    let e = error(&with(
        chain(json!([{ "type": "gain", "id": "a" }, { "type": "width", "id": "a" }])),
        None,
    ));
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::Duplicate, "$.attitude.chain[1].id")
    );
    // Impulse paths must stay inside the instrument's folder.
    let e = error(&with(
        chain(json!([])),
        Some(chain(
            json!([{ "type": "reverb", "algorithm": "impulse", "impulse": { "path": "../x.wav" } }]),
        )),
    ));
    assert_eq!(e.path, "$.environment.chain[0].impulse.path");
    // Words and descriptions are bounded.
    let e = error(&with(json!({ "words": ["Loud"], "chain": [] }), None));
    assert_eq!(e.path, "$.attitude.words[0]");
    // Built-ins have no chain.
    assert!(compile(bundled("rhodes").unwrap())
        .unwrap()
        .chain()
        .is_none());
}

#[test]
fn expressions_read_the_axes_and_macros_and_are_probed() {
    // A "wear" macro drives tape age and saturation drive.
    let mut doc = with(
        json!({
            "axes": { "x": 0.2, "y": 0.5 },
            "chain": [
                { "type": "saturation", "drive_db": "2 + 10 * wear + 6 * y" },
                { "type": "tape", "age": "wear", "hiss_db": "lerp(-90, -60, x)" }
            ]
        }),
        Some(
            json!({ "chain": [{ "type": "reverb", "mix": "lerp(0.1, 0.5, x)", "decay": "lerp(1, 4, y)" }] }),
        ),
    );
    doc["macros"] = json!([{ "name": "wear", "label": "Wear", "default": 0.25 }]);
    let compiled = compile(&doc.to_string()).unwrap();
    let chain = compiled.chain().unwrap();
    let drive = chain.parameter("attitude.saturation.drive_db").unwrap();
    assert!(drive.mapped());
    let inputs = chain.default_inputs();
    assert_eq!(inputs.axes(Field::Attitude), [0.2, 0.5]);
    assert_eq!(inputs.axes(Field::Environment), [0.5, 0.5]);
    assert!((drive.evaluate(48000.0, &inputs) - (2.0 + 2.5 + 3.0)).abs() < 1e-12);
    // The environment's x is its own: the reverb mix reads 0.5, not 0.2.
    let mix = chain.parameter("environment.reverb.mix").unwrap();
    assert!((mix.evaluate(48000.0, &inputs) - 0.3).abs() < 1e-12);
    assert!(!chain.parameter("attitude.tape.wow").unwrap().mapped());
    // Out of range somewhere in the axes' square: refused with where.
    let bad = with(
        json!({ "chain": [{ "type": "tape", "wow": "3 * x" }] }),
        None,
    );
    let e = error(&bad);
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::Range, "$.attitude.chain[0].wow")
    );
    assert!(e.message.contains("x = "), "{}", e.message);
    // Note inputs are not chain inputs.
    let e = error(&with(
        json!({ "chain": [{ "type": "gain", "gain_db": "v" }] }),
        None,
    ));
    assert_eq!(e.kind, ErrorKind::UnknownIdentifier);
    // x and y cannot be macro names.
    let mut clash = glass();
    clash["macros"] = json!([{ "name": "x" }]);
    assert_eq!(error(&clash).kind, ErrorKind::Duplicate);
}

#[test]
fn controls_move_parameters_through_mappings_and_overrides() {
    let mut doc = with(
        json!({ "chain": [
            { "type": "tape", "id": "deck", "age": "wear", "wow": "0.1 + 0.4 * x" },
            { "type": "compressor", "threshold_db": "-10 - 20 * y" }
        ] }),
        None,
    );
    doc["macros"] = json!([{ "name": "wear", "default": 0.1 }]);
    let compiled = compile(&doc.to_string()).unwrap();
    let chain = compiled.chain().unwrap();
    let mut controls = ChainControls::new(chain, 48000.0);
    let index = |id: &str| chain.parameter(id).unwrap().index;
    assert_eq!(controls.take_updates(|_| panic!("nothing changed")), 0);
    // The axis moves the mapped parameters only.
    controls.set_axes(chain, Field::Attitude, 1.0, 0.0);
    let mut sets = Vec::new();
    let changed = controls.take_updates(|s| sets.push(s));
    assert_eq!(changed, 2, "wow and threshold follow the axes");
    let sent: Vec<(usize, f64)> = sets
        .iter()
        .flat_map(|s| s.iter().collect::<Vec<_>>())
        .collect();
    assert!(sent.contains(&(index("attitude.deck.wow"), 0.5f32 as f64)));
    assert!(sent.contains(&(index("attitude.compressor.threshold_db"), -10.0)));
    // A macro moves its parameters.
    let mut macros = controls.inputs().macros;
    macros[0] = 0.9;
    controls.set_macros(chain, macros);
    assert_eq!(controls.values()[index("attitude.deck.age")], 0.9);
    // Touching a parameter overrides its mapping until reset.
    assert_eq!(
        controls
            .set_parameter(chain, "attitude.deck.wow", 1.5)
            .unwrap(),
        1.5
    );
    controls.set_axes(chain, Field::Attitude, 0.0, 0.0);
    assert_eq!(controls.values()[index("attitude.deck.wow")], 1.5);
    // Clamped to its range.
    assert_eq!(
        controls
            .set_parameter(chain, "attitude.deck.wow", 9.0)
            .unwrap(),
        2.0
    );
    let state = controls.describe(chain);
    let wow = state.iter().find(|p| p.id == "attitude.deck.wow").unwrap();
    assert!(wow.overridden && wow.mapped);
    assert_eq!(
        (wow.unit, wow.min, wow.max, wow.value),
        ("%", 0.0, 2.0, 2.0)
    );
    assert_eq!(wow.block_id, "deck");
    assert_eq!(wow.block_type, "tape");
    assert!(
        (wow.default - 0.3).abs() < 1e-12,
        "the mapping at the default axes"
    );
    assert!(wow.smoothing > 0.0);
    controls
        .reset_parameter(chain, "attitude.deck.wow")
        .unwrap();
    assert!((controls.values()[index("attitude.deck.wow")] - 0.1).abs() < 1e-12);
    assert!(controls
        .set_parameter(chain, "attitude.deck.nope", 1.0)
        .is_err());
    // Every parameter of every block is described.
    assert_eq!(state.len(), chain.parameters().len());
    assert!(state.iter().all(|p| p.min <= p.value && p.value <= p.max));
}

#[test]
fn apply_character_sets_one_field_and_keeps_the_other() {
    let base =
        bundled("rhodes")
            .unwrap()
            .replacen("\"id\": \"rhodes\"", "\"id\": \"my_rhodes\"", 1);
    let worn = apply_character(
        &base,
        character("worn-cassette").unwrap(),
        ApplyMode::Replace,
    )
    .unwrap();
    let plate = apply_character(
        &worn,
        character("seventies-plate").unwrap(),
        ApplyMode::Replace,
    )
    .unwrap();
    let hall = apply_character(&plate, character("big-hall").unwrap(), ApplyMode::Replace).unwrap();
    let (p, h): (Value, Value) = (
        serde_json::from_str(&plate).unwrap(),
        serde_json::from_str(&hall).unwrap(),
    );
    // Swapping the environment keeps the attitude exactly.
    assert_eq!(p["attitude"], h["attitude"]);
    assert_ne!(p["environment"], h["environment"]);
    assert_eq!(h["environment"]["character"], "big-hall");
    assert_eq!(h["attitude"]["character"], "worn-cassette");
    // The voice and bus head are untouched.
    let original: Value = serde_json::from_str(&base).unwrap();
    assert_eq!(h["voice"], original["voice"]);
    assert_eq!(h["bus"], original["bus"]);
    let compiled = compile(&hall).unwrap();
    let chain = compiled.chain().unwrap();
    assert_eq!(chain.fields().len(), 2);
    assert_eq!(
        chain.field(Field::Environment).unwrap().words[0],
        "spacious"
    );
    // Append: the field keeps its name and gains the character's blocks
    // and words.
    let both =
        apply_character(&worn, character("dusty-vinyl").unwrap(), ApplyMode::Append).unwrap();
    let b: Value = serde_json::from_str(&both).unwrap();
    let w: Value = serde_json::from_str(&worn).unwrap();
    assert_eq!(b["attitude"]["name"], w["attitude"]["name"]);
    let blocks = |v: &Value| v["attitude"]["chain"].as_array().unwrap().len();
    assert!(blocks(&b) > blocks(&w));
    assert!(b["attitude"]["words"]
        .as_array()
        .unwrap()
        .contains(&json!("dusty")));
    compile(&both).unwrap();
    // Refusals.
    assert!(apply_character(&base, "{}", ApplyMode::Replace).is_err());
    assert!(apply_character(
        "not json",
        character("big-hall").unwrap(),
        ApplyMode::Replace
    )
    .is_err());
}

#[test]
fn character_documents_are_validated() {
    let doc = |f: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(character("big-hall").unwrap()).unwrap();
        f(&mut v);
        compile_character(&v.to_string())
    };
    assert!(doc(&|_| {}).is_ok());
    assert_eq!(
        doc(&|v| v["format"] = json!("note.character/2"))
            .unwrap_err()
            .kind,
        ErrorKind::Format
    );
    assert_eq!(
        doc(&|v| v["words"] = json!([])).unwrap_err().kind,
        ErrorKind::Missing
    );
    assert_eq!(
        doc(&|v| {
            v.as_object_mut().unwrap().remove("description");
        })
        .unwrap_err()
        .kind,
        ErrorKind::Missing
    );
    let e = doc(&|v| v["field"] = json!("attitude")).unwrap_err();
    assert_eq!(e.path, "$.chain[0].type", "a hall is no attitude");
    let e = doc(&|v| v["chain"][0]["decay"] = json!("lerp(1, 30, y)")).unwrap_err();
    assert_eq!(
        (e.kind, e.path.as_str()),
        (ErrorKind::Range, "$.chain[0].decay")
    );
    // Characters read only their axes and sr.
    assert_eq!(
        doc(&|v| v["chain"][0]["decay"] = json!("wear"))
            .unwrap_err()
            .kind,
        ErrorKind::UnknownIdentifier
    );
}

#[test]
fn the_bus_budget_refuses_a_chain_too_heavy_to_run() {
    let heavy: Vec<Value> = (0..12)
        .map(|_| json!({ "type": "saturation", "oversampling": 4 }))
        .collect();
    let e = error(&with(json!({ "chain": heavy }), None));
    assert_eq!(e.kind, ErrorKind::OverBudget);
    assert!(e.message.contains("ns per bus-sample"));
    let many: Vec<Value> = (0..25).map(|_| json!({ "type": "gain" })).collect();
    assert_eq!(
        error(&with(json!({ "chain": many }), None)).kind,
        ErrorKind::Range
    );
}

#[test]
fn string_resonance_options_are_checked_and_priced_per_string() {
    use note_instrument::chain::bus_cost::{STRING_RESONANCE_FIXED, STRING_RESONANCE_STRING};
    let doc = |field: &str, block: Value| {
        json!({
            "format": "note.character/1", "field": field, "id": "halo", "name": "Halo",
            "description": "pedal halo", "words": ["halo"], "chain": [block]
        })
        .to_string()
    };
    // Either field holds it; the default bank is 48 strings, step 2 half.
    let units = |hundredths: u32| hundredths.div_ceil(100);
    for field in ["attitude", "environment"] {
        let c = compile_character(&doc(field, json!({"type": "string_resonance"}))).unwrap();
        assert_eq!(
            c.chain().cost(),
            units(STRING_RESONANCE_FIXED + 48 * STRING_RESONANCE_STRING)
        );
    }
    let c = compile_character(&doc(
        "environment",
        json!({"type": "string_resonance", "lowest": 33, "highest": 79, "step": 2, "decay": 8}),
    ))
    .unwrap();
    assert_eq!(
        c.chain().cost(),
        units(STRING_RESONANCE_FIXED + 24 * STRING_RESONANCE_STRING)
    );
    let refused = |block: Value| {
        compile_character(&doc("environment", block))
            .unwrap_err()
            .kind
    };
    for block in [
        json!({"type": "string_resonance", "lowest": 60, "highest": 50}),
        json!({"type": "string_resonance", "lowest": 21, "highest": 108}),
        json!({"type": "string_resonance", "lowest": 20}),
        json!({"type": "string_resonance", "highest": 109}),
        json!({"type": "string_resonance", "step": 3}),
        json!({"type": "string_resonance", "decay": 30}),
    ] {
        assert_eq!(refused(block.clone()), ErrorKind::Range, "{block}");
    }
}

/// The 1970s rack (phaser, flanger, spring, amp, crush): written in the
/// format with their options and expressions over the axes and macros,
/// addressed as field.block.name, priced, and refused with the path of
/// what is wrong.
#[test]
fn rack_blocks_validate_address_and_follow_expressions() {
    let mut doc = with(
        json!({
            "chain": [
                { "type": "amp", "cabinet": "suitcase", "drive_db": "6 + 18 * y", "bass": "lerp(0.4, 0.7, x)" },
                { "type": "phaser", "stages": 6, "rate": "lerp(0.5, 0.25, x)", "depth": "2 + 2 * swirl" },
                { "type": "flanger", "through_zero": true, "delay": 3, "feedback": "-0.5 * y" },
                { "type": "crush", "filter": "sampler", "bits": "lerp(16, 8, x)", "rate": 26040 },
                { "type": "spring", "id": "amp_spring", "springs": 3, "mix": 0.2 }
            ]
        }),
        Some(
            json!({ "chain": [{ "type": "spring", "decay": "lerp(1, 3, y)", "mix": "lerp(0.1, 0.3, x)" }] }),
        ),
    );
    doc["macros"] = json!([{ "name": "swirl", "label": "Swirl", "default": 0.5 }]);
    let compiled = compile(&doc.to_string()).unwrap();
    let chain = compiled.chain().unwrap();
    for (id, mapped) in [
        ("attitude.amp.drive_db", true),
        ("attitude.amp.mid", false),
        ("attitude.phaser.depth", true),
        ("attitude.flanger.feedback", true),
        ("attitude.crush.bits", true),
        ("attitude.amp_spring.decay", false),
        ("environment.spring.decay", true),
    ] {
        let p = chain
            .parameter(id)
            .unwrap_or_else(|| panic!("no parameter {id}"));
        assert_eq!(p.mapped(), mapped, "{id}");
    }
    let inputs = chain.default_inputs();
    let depth = chain.parameter("attitude.phaser.depth").unwrap();
    assert!((depth.evaluate(48000.0, &inputs) - 3.0).abs() < 1e-12);
    // Priced: amp, phaser (six stages), flanger (through zero), crush
    // (filter), spring (three) and spring (two).
    use note_instrument::chain::bus_cost::*;
    let units = AMP
        + PHASER
        + 2 * PHASER_STAGE
        + FLANGER_THROUGH_ZERO
        + CRUSH
        + CRUSH_FILTER
        + SPRING
        + SPRING_THIRD
        + SPRING;
    assert_eq!(chain.cost(), units.div_ceil(100));
    // Options and values refused with their paths.
    for (block, path, kind) in [
        (
            json!({ "type": "phaser", "stages": 5 }),
            "$.attitude.chain[0].stages",
            ErrorKind::Range,
        ),
        (
            json!({ "type": "flanger", "through_zero": "yes" }),
            "$.attitude.chain[0].through_zero",
            ErrorKind::Type,
        ),
        (
            json!({ "type": "spring", "springs": 4 }),
            "$.attitude.chain[0].springs",
            ErrorKind::Range,
        ),
        (
            json!({ "type": "amp", "cabinet": "stack" }),
            "$.attitude.chain[0].cabinet",
            ErrorKind::Type,
        ),
        (
            json!({ "type": "crush", "filter": "brickwall" }),
            "$.attitude.chain[0].filter",
            ErrorKind::Type,
        ),
        (
            json!({ "type": "phaser", "rate": "lerp(0.1, 20, x)" }),
            "$.attitude.chain[0].rate",
            ErrorKind::Range,
        ),
        (
            json!({ "type": "crush", "bits": 30 }),
            "$.attitude.chain[0].bits",
            ErrorKind::Range,
        ),
        (
            json!({ "type": "amp", "tone": 5 }),
            "$.attitude.chain[0].tone",
            ErrorKind::UnknownField,
        ),
    ] {
        let e = error(&with(json!({ "chain": [block] }), None));
        assert_eq!((e.kind, e.path.as_str()), (kind, path), "{}", e.message);
    }
    // The amp, phaser, flanger and crush are treatment, not a place.
    for kind in ["amp", "phaser", "flanger", "crush"] {
        let e = error(&with(
            json!({ "chain": [] }),
            Some(json!({ "chain": [{ "type": kind }] })),
        ));
        assert_eq!(e.kind, ErrorKind::Unsupported, "{kind}");
    }
}
