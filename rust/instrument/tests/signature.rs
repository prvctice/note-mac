//! The four signature instruments: each conforms to the schema, compiles,
//! fits the voice and bus budgets, names no artist, and its own attitude
//! and environment are standalone characters (expressions over the axes
//! only), which is what the Sound panel's square chooses for a track.
mod common;
use common::schema::validate;
use note_instrument::chain::{bus_cost, compile_character_value};
use note_instrument::{compile, cost, signature_characters, Family, SIGNATURE};
use serde_json::Value;

#[test]
fn signature_instruments_conform_compile_and_fit_the_budgets() {
    let families = [
        ("funk-clav", Family::Modal),
        ("soul-suitcase", Family::Tine),
        ("bedroom-felt", Family::Sampled),
        ("dream-glass", Family::Modal),
    ];
    assert_eq!(SIGNATURE.len(), families.len());
    for ((id, json), (expected, family)) in SIGNATURE.iter().zip(families) {
        assert_eq!(*id, expected);
        let doc: Value = serde_json::from_str(json).unwrap();
        assert!(validate(&doc).is_empty(), "{id}: {:?}", validate(&doc));
        let compiled = compile(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(compiled.id(), *id);
        assert_eq!(compiled.family(), family, "{id}");
        assert!(
            compiled.cost() <= cost::MAX_VOICE,
            "{id}: {}",
            compiled.cost()
        );
        let chain = compiled.chain().expect("an attitude and an environment");
        assert!(
            chain.cost() <= bus_cost::MAX_BUS,
            "{id}: bus {}",
            chain.cost()
        );
        for field in ["attitude", "environment"] {
            let section = &doc[field];
            assert!(section["name"].is_string() && section["description"].is_string());
            assert!(
                !section["words"].as_array().unwrap().is_empty(),
                "{id} {field}"
            );
        }
        // A musician's sentence about the sound, within the format's limit.
        let description = doc["description"].as_str().unwrap();
        assert!(description.len() > 60 && description.len() <= 280, "{id}");
        // Not built-ins: the website and saved settings know only the nine.
        assert!(note_instrument::bundled(id).is_none());
    }
}

#[test]
fn their_fields_are_characters_the_square_can_choose() {
    let documents = signature_characters();
    assert_eq!(documents.len(), 2 * SIGNATURE.len());
    for document in &documents {
        let compiled =
            compile_character_value(document).unwrap_or_else(|e| panic!("{}: {e}", document["id"]));
        let (id, field) = (compiled.id.clone(), compiled.field.name());
        assert!(id.ends_with(&format!("-{field}")), "{id}");
        let owner = id.trim_end_matches(&format!("-{field}"));
        let definition: Value =
            serde_json::from_str(note_instrument::signature(owner).unwrap()).unwrap();
        // The same chain the instrument plays with.
        assert_eq!(document["chain"], definition[field]["chain"], "{id}");
        assert_eq!(document["axes"], definition[field]["axes"], "{id}");
    }
}
