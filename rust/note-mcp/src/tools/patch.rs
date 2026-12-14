//! JSON Patch (RFC 6902) and JSON Merge Patch (RFC 7396) for
//! `patch_instrument`. A refused operation names itself (`patch[2]`) and
//! the document is left as it was (the caller patches a copy).
use crate::error::{ToolError, ToolResult};
use serde_json::Value;

/// Apply `patch` (an array: JSON Patch; an object: merge patch) to `doc`.
/// Returns how many operations (or merged keys) it held.
pub fn apply(doc: &mut Value, patch: &Value) -> ToolResult<usize> {
    match patch {
        Value::Array(ops) => {
            let mut work = doc.clone();
            for (i, op) in ops.iter().enumerate() {
                operation(&mut work, op).map_err(|m| ToolError::arg(&format!("patch[{i}]"), m))?;
            }
            *doc = work;
            Ok(ops.len())
        }
        Value::Object(o) => {
            merge(doc, patch);
            Ok(o.len())
        }
        _ => Err(ToolError::arg("patch", "is a JSON Patch (an array of operations) or a merge patch (an object)")),
    }
}

/// RFC 7396.
fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Default::default());
    }
    let t = target.as_object_mut().expect("object");
    for (k, v) in p {
        if v.is_null() {
            t.remove(k);
        } else {
            merge(t.entry(k.clone()).or_insert(Value::Null), v);
        }
    }
}

/// A JSON Pointer's tokens (`/a/b~1c` → `a`, `b/c`).
fn tokens(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(format!("path '{pointer}' is not a JSON Pointer (it starts with /)"));
    }
    Ok(pointer[1..]
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn index(token: &str, len: usize, adding: bool) -> Result<usize, String> {
    if adding && token == "-" {
        return Ok(len);
    }
    let i: usize = token
        .parse()
        .map_err(|_| format!("'{token}' is not an array index"))?;
    if i > len || (!adding && i == len) {
        return Err(format!("index {i} is out of range (the array has {len})"));
    }
    Ok(i)
}

/// The value at `path`'s parent and the last token.
fn parent<'a>(doc: &'a mut Value, path: &[String]) -> Result<(&'a mut Value, String), String> {
    let (last, head) = path.split_last().ok_or("the whole document cannot be the target here")?;
    let mut at = doc;
    for t in head {
        at = match at {
            Value::Object(o) => o.get_mut(t).ok_or_else(|| format!("no '{t}'"))?,
            Value::Array(a) => {
                let i = index(t, a.len(), false)?;
                &mut a[i]
            }
            _ => return Err(format!("'{t}' is inside a value that is not an object or array")),
        };
    }
    Ok((at, last.clone()))
}

fn get<'a>(doc: &'a Value, path: &[String]) -> Result<&'a Value, String> {
    let mut at = doc;
    for t in path {
        at = match at {
            Value::Object(o) => o.get(t).ok_or_else(|| format!("no '{t}'"))?,
            Value::Array(a) => &a[index(t, a.len(), false)?],
            _ => return Err(format!("'{t}' is inside a value that is not an object or array")),
        };
    }
    Ok(at)
}

fn add(doc: &mut Value, path: &[String], value: Value) -> Result<(), String> {
    if path.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (p, last) = parent(doc, path)?;
    match p {
        Value::Object(o) => {
            o.insert(last, value);
        }
        Value::Array(a) => {
            let i = index(&last, a.len(), true)?;
            a.insert(i, value);
        }
        _ => return Err("the parent is not an object or array".into()),
    }
    Ok(())
}

fn remove(doc: &mut Value, path: &[String]) -> Result<Value, String> {
    let (p, last) = parent(doc, path)?;
    match p {
        Value::Object(o) => o.remove(&last).ok_or_else(|| format!("no '{last}' to remove")),
        Value::Array(a) => {
            let i = index(&last, a.len(), false)?;
            Ok(a.remove(i))
        }
        _ => Err("the parent is not an object or array".into()),
    }
}

fn operation(doc: &mut Value, op: &Value) -> Result<(), String> {
    let kind = op["op"].as_str().ok_or("needs op (add, remove, replace, move, copy, test)")?;
    let path = tokens(op["path"].as_str().ok_or("needs path (a JSON Pointer such as /attitude/axes/x)")?)?;
    let value = || op.get("value").cloned().ok_or_else(|| format!("{kind} needs value"));
    let from = || -> Result<Vec<String>, String> { tokens(op["from"].as_str().ok_or_else(|| format!("{kind} needs from"))?) };
    match kind {
        "add" => add(doc, &path, value()?),
        "remove" => remove(doc, &path).map(|_| ()),
        "replace" => {
            get(doc, &path)?;
            remove(doc, &path).ok();
            add(doc, &path, value()?)
        }
        "move" => {
            let from = from()?;
            if path.starts_with(&from) && path != from {
                return Err("cannot move a value into itself".into());
            }
            let v = remove(doc, &from)?;
            add(doc, &path, v)
        }
        "copy" => {
            let v = get(doc, &from()?)?.clone();
            add(doc, &path, v)
        }
        "test" => {
            if *get(doc, &path)? == value()? {
                Ok(())
            } else {
                Err(format!("test failed: {} is not {}", op["path"], op["value"]))
            }
        }
        other => Err(format!("unknown op '{other}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn json_patch_and_merge_patch() {
        let mut doc = json!({"attitude": {"chain": [{"id": "deck", "hiss_db": -84}], "axes": {"x": 0.3}}, "id": "a"});
        let n = apply(&mut doc, &json!([
            {"op": "test", "path": "/attitude/chain/0/id", "value": "deck"},
            {"op": "replace", "path": "/attitude/chain/0/hiss_db", "value": -120},
            {"op": "add", "path": "/attitude/chain/-", "value": {"id": "tone"}},
            {"op": "copy", "from": "/attitude/axes", "path": "/environment"},
            {"op": "move", "from": "/environment", "path": "/environment_axes"},
            {"op": "remove", "path": "/environment_axes"}
        ])).unwrap();
        assert_eq!(n, 6);
        assert_eq!(doc["attitude"]["chain"][0]["hiss_db"], -120);
        assert_eq!(doc["attitude"]["chain"][1]["id"], "tone");
        assert!(doc.get("environment_axes").is_none());
        // A failed operation leaves the document as it was.
        let before = doc.clone();
        let e = apply(&mut doc, &json!([{"op": "replace", "path": "/attitude/chain/0/hiss_db", "value": -90},
                                        {"op": "replace", "path": "/nothing/here", "value": 1}])).unwrap_err();
        assert_eq!(e.path.as_deref(), Some("$.patch[1]"));
        assert_eq!(doc, before);
        apply(&mut doc, &json!({"attitude": {"axes": {"x": 0.5, "y": 0.2}}, "id": null})).unwrap();
        assert_eq!(doc["attitude"]["axes"], json!({"x": 0.5, "y": 0.2}));
        assert!(doc.get("id").is_none());
    }
}
