//! The shipped schemas carry exactly the chain definitions the engine's
//! parameter tables generate, and every shipped character and an applied
//! definition conform. `NOTE_WRITE_SCHEMA=<dir>` writes the generated
//! parts there (the character schema and the chain `$defs`) for merging.
mod common;
use common::schema::{validate, validate_with};
use note_instrument::chain::{character_schema, schema_defs, CHARACTERS};
use note_instrument::{apply_character, bundled, ApplyMode, SCHEMA};
use serde_json::Value;

const CHARACTER_SCHEMA: &str = include_str!("../schema/note.character-1.schema.json");

#[test]
fn shipped_schemas_match_the_block_tables() {
    if let Ok(dir) = std::env::var("NOTE_WRITE_SCHEMA") {
        let dir = std::path::Path::new(&dir);
        std::fs::write(
            dir.join("chain-defs.json"),
            serde_json::to_string_pretty(&schema_defs()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("character-schema.json"),
            serde_json::to_string_pretty(&character_schema()).unwrap(),
        )
        .unwrap();
    }
    let instrument: Value = serde_json::from_str(SCHEMA).unwrap();
    for (name, def) in schema_defs().as_object().unwrap() {
        assert_eq!(
            &instrument["$defs"][name], def,
            "instrument schema $defs.{name} is out of date"
        );
    }
    for field in ["attitude", "environment"] {
        assert_eq!(
            instrument["properties"][field]["$ref"],
            Value::String(format!("#/$defs/{field}_section"))
        );
    }
    let character: Value = serde_json::from_str(CHARACTER_SCHEMA).unwrap();
    assert_eq!(
        character,
        character_schema(),
        "character schema is out of date"
    );
}

#[test]
fn shipped_characters_and_applied_definitions_conform() {
    let schema: Value = serde_json::from_str(CHARACTER_SCHEMA).unwrap();
    for (id, json) in CHARACTERS {
        let doc: Value = serde_json::from_str(json).unwrap();
        assert_eq!(validate_with(&schema, &doc), Vec::<String>::new(), "{id}");
    }
    let mut definition =
        bundled("rhodes")
            .unwrap()
            .replacen("\"id\": \"rhodes\"", "\"id\": \"worn_rhodes\"", 1);
    for id in ["worn-cassette", "seventies-plate"] {
        definition = apply_character(
            &definition,
            note_instrument::chain::character(id).unwrap(),
            ApplyMode::Replace,
        )
        .unwrap();
    }
    let doc: Value = serde_json::from_str(&definition).unwrap();
    assert_eq!(validate(&doc), Vec::<String>::new());
    // The schema refuses a reverb in the attitude, as the compiler does.
    let mut bad = doc.clone();
    bad["attitude"]["chain"][0] = serde_json::json!({"type": "reverb"});
    assert!(!validate(&bad).is_empty());
}

/// The block catalog names every chain type once, and every parameter's
/// default sits in its range.
#[test]
fn the_block_catalog_covers_every_chain_type() {
    let catalog = note_instrument::chain::block_catalog();
    let blocks = catalog["blocks"].as_array().unwrap();
    let mut types: Vec<&str> = blocks
        .iter()
        .flat_map(|b| b["types"].as_array().unwrap().iter())
        .map(|t| t.as_str().unwrap())
        .collect();
    types.sort_unstable();
    types.dedup();
    let mut expected = note_instrument::chain::CHAIN_TYPES.to_vec();
    expected.sort_unstable();
    assert_eq!(types, expected);
    for block in blocks {
        let params = block["parameters"].as_array().unwrap();
        assert!(!params.is_empty(), "{block}");
        assert_eq!(params.last().unwrap()["name"], "mix", "{block}");
        for p in params {
            let (min, max, default) = (
                p["min"].as_f64().unwrap(),
                p["max"].as_f64().unwrap(),
                p["default"].as_f64().unwrap(),
            );
            assert!(min <= default && default <= max, "{p}");
        }
    }
}
