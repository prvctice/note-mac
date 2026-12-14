//! Tool arguments are checked against the same JSON Schema each tool
//! publishes in `tools/list`, so the published contract is the enforced
//! one. This is the subset those schemas use: `type` (one or a list),
//! `properties`, `required`, `additionalProperties: false`, `enum`,
//! `minimum`, `maximum`, `minLength`, `maxLength`, `minItems`, `maxItems`
//! and `items`, plus `oneOf` for native timeline action variants. Definitions, characters and phrases are not checked here:
//! the format and the lab validate those with their own paths.
use serde_json::Value;

/// The first problem, with its JSON path into the arguments (`$.notes[0].key`).
pub fn check(schema: &Value, value: &Value) -> Result<(), (String, String)> {
    at(schema, value, "$")
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn is_type(v: &Value, t: &str) -> bool {
    let actual = type_name(v);
    actual == t
        || (t == "number" && actual == "integer")
        // 3.0 is an integer in JSON Schema.
        || (t == "integer" && v.as_f64().is_some_and(|f| f.fract() == 0.0))
}

fn at(schema: &Value, value: &Value, path: &str) -> Result<(), (String, String)> {
    let fail = |m: String| Err((path.to_owned(), m));
    if let Some(variants) = schema["oneOf"].as_array() {
        if variants.iter().filter(|s| at(s, value, path).is_ok()).count() != 1 {
            if let Some(variant) = variants.iter().find(|s| s["properties"]["kind"]["enum"][0] == value["kind"]) {
                at(variant, value, path)?;
            }
            return fail("does not match one of the supported actions".into());
        }
    }
    if let Some(t) = schema.get("type") {
        let types: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !types.iter().any(|t| is_type(value, t)) {
            return fail(format!(
                "expected {}, got {}",
                types.join(" or "),
                type_name(value)
            ));
        }
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        if !choices.contains(value) {
            let names: Vec<String> = choices.iter().map(Value::to_string).collect();
            return fail(format!("expected one of {}", names.join(", ")));
        }
    }
    if let Some(n) = value.as_f64() {
        if schema["exclusiveMinimum"].as_f64().is_some_and(|min| n <= min)
            || schema["exclusiveMaximum"].as_f64().is_some_and(|max| n >= max) {
            return fail(format!("{n} is outside the allowed open interval"));
        }
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64) {
            if n < min {
                return fail(format!("{n} is below the minimum {min}"));
            }
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64) {
            if n > max {
                return fail(format!("{n} is above the maximum {max}"));
            }
        }
    }
    if let Some(s) = value.as_str() {
        let len = s.chars().count();
        if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
            if (len as u64) < min {
                return fail(format!("must have at least {min} characters"));
            }
        }
        if let Some(max) = schema.get("maxLength").and_then(Value::as_u64) {
            if len as u64 > max {
                return fail(format!("must have at most {max} characters"));
            }
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
            if (items.len() as u64) < min {
                return fail(format!("needs at least {min} items"));
            }
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
            if items.len() as u64 > max {
                return fail(format!("takes at most {max} items"));
            }
        }
        if let Some(item) = schema.get("items") {
            for (i, v) in items.iter().enumerate() {
                at(item, v, &format!("{path}[{i}]"))?;
            }
        }
    }
    if let Some(obj) = value.as_object() {
        let props = schema.get("properties").and_then(Value::as_object);
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for r in required.iter().filter_map(Value::as_str) {
                if !obj.contains_key(r) {
                    return fail(format!("'{r}' is required"));
                }
            }
        }
        for (key, v) in obj {
            match props.and_then(|p| p.get(key)) {
                Some(s) => at(s, v, &format!("{path}.{key}"))?,
                None => {
                    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                        let allowed: Vec<&str> = props
                            .map(|p| p.keys().map(String::as_str).collect())
                            .unwrap_or_default();
                        return Err((
                            format!("{path}.{key}"),
                            format!("unknown argument (allowed: {})", allowed.join(", ")),
                        ));
                    }
                    if let Some(extra) =
                        schema.get("additionalProperties").filter(|a| a.is_object())
                    {
                        at(extra, v, &format!("{path}.{key}"))?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_point_at_the_problem() {
        let schema = json!({"type": "object", "additionalProperties": false, "required": ["id"],
            "properties": {"id": {"type": "string", "maxLength": 4},
                           "notes": {"type": "array", "items": {"type": "object",
                               "properties": {"key": {"type": "number", "minimum": 0, "maximum": 127}}}},
                           "mode": {"enum": ["replace", "append"]}}});
        assert!(check(&schema, &json!({"id": "ab"})).is_ok());
        let e = check(&schema, &json!({})).unwrap_err();
        assert_eq!(e.0, "$");
        let e = check(
            &schema,
            &json!({"id": "ab", "notes": [{"key": 60}, {"key": 200}]}),
        )
        .unwrap_err();
        assert_eq!(e.0, "$.notes[1].key");
        let e = check(&schema, &json!({"id": "ab", "extra": 1})).unwrap_err();
        assert_eq!(e.0, "$.extra");
        let e = check(&schema, &json!({"id": "abcdef"})).unwrap_err();
        assert_eq!(e.0, "$.id");
        let e = check(&schema, &json!({"id": "a", "mode": "merge"})).unwrap_err();
        assert_eq!(e.0, "$.mode");
        assert!(check(&json!({"type": "integer"}), &json!(3.0)).is_ok());
        assert!(check(&json!({"type": "integer"}), &json!(3.5)).is_err());
    }
}
