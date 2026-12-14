//! A small JSON Schema draft 2020-12 subset evaluator, dependency-free.
//! `pattern` is not evaluated (the Rust validator checks names); every other
//! keyword the schema uses is.
use note_instrument::SCHEMA;
use serde_json::Value;

/// A named edit applied to a valid document to produce a structural mistake.
pub type Mutation = (&'static str, Box<dyn Fn(&mut Value)>);

fn resolve<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    match schema.get("$ref").and_then(Value::as_str) {
        Some(r) => resolve(
            root,
            root.pointer(r.trim_start_matches('#'))
                .unwrap_or_else(|| panic!("bad $ref {r}")),
        ),
        None => schema,
    }
}
fn type_matches(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_u64() || value.is_i64(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        other => panic!("unknown type {other}"),
    }
}
const KNOWN: [&str; 25] = [
    "$schema",
    "$id",
    "$ref",
    "$defs",
    "title",
    "description",
    "default",
    "type",
    "const",
    "enum",
    "required",
    "properties",
    "additionalProperties",
    "propertyNames",
    "items",
    "minItems",
    "maxItems",
    "uniqueItems",
    "oneOf",
    "not",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "maxProperties",
];

/// Errors as "path: keyword".
fn check(root: &Value, schema: &Value, value: &Value, path: &str, errors: &mut Vec<String>) {
    let schema = resolve(root, schema);
    let obj = schema.as_object().expect("schema object");
    for key in obj.keys() {
        assert!(
            KNOWN.contains(&key.as_str()) || key == "pattern",
            "evaluator does not support '{key}'"
        );
    }
    let mut fail = |keyword: &str| errors.push(format!("{path}: {keyword}"));
    if let Some(t) = obj.get("type").and_then(Value::as_str) {
        if !type_matches(t, value) {
            fail("type");
            return;
        }
    }
    if let Some(c) = obj.get("const") {
        if c != value {
            fail("const");
        }
    }
    if let Some(e) = obj.get("enum").and_then(Value::as_array) {
        if !e.contains(value) {
            fail("enum");
        }
    }
    if let Some(n) = value.as_f64() {
        if obj
            .get("minimum")
            .and_then(Value::as_f64)
            .is_some_and(|m| n < m)
        {
            fail("minimum");
        }
        if obj
            .get("maximum")
            .and_then(Value::as_f64)
            .is_some_and(|m| n > m)
        {
            fail("maximum");
        }
    }
    if let Some(s) = value.as_str() {
        let len = s.chars().count() as u64;
        if obj
            .get("minLength")
            .and_then(Value::as_u64)
            .is_some_and(|m| len < m)
        {
            fail("minLength");
        }
        if obj
            .get("maxLength")
            .and_then(Value::as_u64)
            .is_some_and(|m| len > m)
        {
            fail("maxLength");
        }
    }
    if let Some(items) = value.as_array() {
        let n = items.len() as u64;
        if obj
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| n < m)
        {
            fail("minItems");
        }
        if obj
            .get("maxItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| n > m)
        {
            fail("maxItems");
        }
        if obj.get("uniqueItems") == Some(&Value::Bool(true)) {
            for (i, a) in items.iter().enumerate() {
                if items[..i].contains(a) {
                    fail("uniqueItems");
                }
            }
        }
        if let Some(s) = obj.get("items") {
            for (i, item) in items.iter().enumerate() {
                check(root, s, item, &format!("{path}[{i}]"), errors);
            }
        }
    }
    if let Some(map) = value.as_object() {
        if let Some(required) = obj.get("required").and_then(Value::as_array) {
            for r in required {
                if !map.contains_key(r.as_str().unwrap()) {
                    errors.push(format!("{path}: required {r}"));
                }
            }
        }
        if obj
            .get("maxProperties")
            .and_then(Value::as_u64)
            .is_some_and(|m| map.len() as u64 > m)
        {
            errors.push(format!("{path}: maxProperties"));
        }
        let properties = obj.get("properties").and_then(Value::as_object);
        for (key, item) in map {
            let child = format!("{path}.{key}");
            if let Some(names) = obj.get("propertyNames") {
                check(root, names, &Value::String(key.clone()), &child, errors);
            }
            match properties.and_then(|p| p.get(key)) {
                Some(s) => check(root, s, item, &child, errors),
                None => match obj.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        errors.push(format!("{child}: additionalProperties"))
                    }
                    Some(s @ Value::Object(_)) => check(root, s, item, &child, errors),
                    _ => {}
                },
            }
        }
    }
    if let Some(options) = obj.get("oneOf").and_then(Value::as_array) {
        let passing = options
            .iter()
            .filter(|s| {
                let mut e = Vec::new();
                check(root, s, value, path, &mut e);
                e.is_empty()
            })
            .count();
        if passing != 1 {
            errors.push(format!("{path}: oneOf ({passing} match)"));
        }
    }
    if let Some(s) = obj.get("not") {
        let mut e = Vec::new();
        check(root, s, value, path, &mut e);
        if e.is_empty() {
            errors.push(format!("{path}: not"));
        }
    }
}
pub fn validate(doc: &Value) -> Vec<String> {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    validate_with(&schema, doc)
}
/// Validate against another schema (the character schema).
#[allow(dead_code)]
pub fn validate_with(schema: &Value, doc: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    check(schema, schema, doc, "$", &mut errors);
    errors
}
