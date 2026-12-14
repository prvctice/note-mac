//! A definition's `origin`: optional, absent reads as `import`, only the
//! three values.
use note_instrument::{compile_value, Origin};
use serde_json::{json, Value};

fn rhodes() -> Value {
    serde_json::from_str(note_instrument::bundled("rhodes").expect("rhodes ships")).unwrap()
}

#[test]
fn a_definition_without_origin_is_an_import() {
    let def = rhodes();
    assert!(def.get("origin").is_none());
    assert_eq!(compile_value(&def).unwrap().metadata().origin, Origin::Import);
}

#[test]
fn origin_reads_its_three_values_and_nothing_else() {
    for origin in Origin::ALL {
        let mut def = rhodes();
        def["origin"] = json!(origin.as_str());
        assert_eq!(compile_value(&def).unwrap().metadata().origin, origin);
    }
    for bad in [json!("maker"), json!(""), json!(1), json!(null)] {
        let mut def = rhodes();
        def["origin"] = bad.clone();
        assert!(compile_value(&def).is_err(), "{bad}");
    }
}
