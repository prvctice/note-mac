//! The shipped JSON Schema accepts the bundled modal definitions and rejects
//! structural mistakes (evaluator in `common::schema`).
mod common;
use common::schema::{validate, Mutation};
use note_instrument::{bundled, compile_value};
use serde_json::{json, Value};

fn glass() -> Value {
    serde_json::from_str(bundled("glass").unwrap()).unwrap()
}

#[test]
fn bundled_definitions_conform_to_the_schema() {
    for id in ["glass", "waves"] {
        let doc: Value = serde_json::from_str(bundled(id).unwrap()).unwrap();
        assert_eq!(validate(&doc), Vec::<String>::new(), "{id}");
    }
    let mut doc = glass();
    doc["macros"] = json!([{"name": "tone", "label": "Tone", "default": 0.5}]);
    doc["values"] = json!({"stretch": 1.0});
    doc["variations"] =
        json!([{"name": "dark", "macros": {"tone": 0.1}, "values": {"stretch": 1.02}}]);
    doc["controls"]["defaults"] =
        json!({"attack_ms": 8, "release_ms": 900, "brightness": 6200, "reverb": 0.52});
    doc["voice"]["sources"][0]["modes"][0]["decay"] = Value::Null;
    assert_eq!(validate(&doc), Vec::<String>::new());
    compile_value(&doc).unwrap();
}

#[test]
fn struck_definitions_conform_to_the_schema() {
    for id in ["wurlitzer", "vibraphone"] {
        let doc: Value = serde_json::from_str(bundled(id).unwrap()).unwrap();
        assert_eq!(validate(&doc), Vec::<String>::new(), "{id}");
    }
}

#[test]
fn schema_rejects_struck_mistakes() {
    let wurlitzer = || -> Value { serde_json::from_str(bundled("wurlitzer").unwrap()).unwrap() };
    let cases: Vec<Mutation> = vec![
        (
            "$.voice.ends: enum",
            Box::new(|d| d["voice"]["ends"] = json!("forever")),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| {
                d["voice"]["chain"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("rate");
            }),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][1]["shape"] = json!("sine")),
        ),
        (
            "$.voice.chain[1]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][1]["depth"] = json!([0.1])),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = wurlitzer();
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
fn schema_rejects_structural_mistakes() {
    let cases: Vec<Mutation> = vec![
        (
            "$.voice.extra: additionalProperties",
            Box::new(|d| d["voice"]["extra"] = json!(1)),
        ),
        (
            "$.macros: maxItems",
            Box::new(|d| {
                d["macros"] =
                    Value::Array((1..=9).map(|i| json!({"name": format!("m{i}")})).collect())
            }),
        ),
        (
            "$.macros[0].name: not",
            Box::new(|d| d["macros"] = json!([{"name": "hz"}])),
        ),
        (
            "$.format: const",
            Box::new(|d| d["format"] = json!("note.instrument/2")),
        ),
        (
            "$.gm_program: maximum",
            Box::new(|d| d["gm_program"] = json!(128)),
        ),
        (
            "$: required \"voice\"",
            Box::new(|d| {
                d.as_object_mut().unwrap().remove("voice");
            }),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["sources"][0]["type"] = json!("fm")),
        ),
        (
            "$.voice.sources[0]: oneOf (0 match)",
            Box::new(|d| {
                let modes: Vec<Value> =
                    (0..12).map(|_| json!({"ratio": 1, "level": 0.1})).collect();
                d["voice"]["sources"][0]["modes"] = Value::Array(modes);
            }),
        ),
        (
            "$.voice.chain[0]: oneOf (0 match)",
            Box::new(|d| d["voice"]["chain"][0]["cutoff"] = json!(true)),
        ),
    ];
    for (expected, mutate) in cases {
        let mut doc = glass();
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
fn suite_definitions_and_player_metadata_conform_to_the_schema() {
    for (id, json) in note_instrument::SUITE {
        let doc: Value = serde_json::from_str(json).unwrap();
        assert_eq!(validate(&doc), Vec::<String>::new(), "{id}");
    }
    let mut doc = glass();
    doc["macros"] = json!([{"name": "pad_x", "poles": ["one"]}]);
    assert!(validate(&doc)
        .iter()
        .any(|e| e.starts_with("$.macros[0].poles")));
    doc["macros"] = json!([{"name": "k1", "readout": {"from": 1, "to": 2, "curve": "log"}}]);
    assert!(validate(&doc)
        .iter()
        .any(|e| e.starts_with("$.macros[0].readout.curve")));
}
