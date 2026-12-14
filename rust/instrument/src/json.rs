//! Path-tracking access to a parsed JSON document.
use crate::error::{DefinitionError, ErrorKind, Result};
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
pub(crate) struct Node<'a> {
    pub value: &'a Value,
    path: &'a str,
}
pub(crate) struct Owned<'a> {
    pub value: &'a Value,
    pub path: String,
}
impl<'a> Owned<'a> {
    pub fn node(&self) -> Node<'_> {
        Node {
            value: self.value,
            path: &self.path,
        }
    }
}
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}
impl<'a> Node<'a> {
    pub fn root(value: &'a Value) -> Self {
        Self { value, path: "$" }
    }
    pub fn path(&self) -> &str {
        self.path
    }
    pub fn error(&self, kind: ErrorKind, message: impl Into<String>) -> DefinitionError {
        DefinitionError::new(kind, self.path, message)
    }
    fn wrong(&self, expected: &str) -> DefinitionError {
        self.error(
            ErrorKind::Type,
            format!("expected {expected}, found {}", kind(self.value)),
        )
    }
    /// An object whose keys must all be in `allowed`.
    pub fn object(&self, allowed: &[&str]) -> Result<Obj<'a>> {
        let map = self
            .value
            .as_object()
            .ok_or_else(|| self.wrong("an object"))?;
        for key in map.keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(DefinitionError::new(
                    ErrorKind::UnknownField,
                    format!("{}.{key}", self.path),
                    format!("unknown field '{key}' (allowed: {})", allowed.join(", ")),
                ));
            }
        }
        Ok(Obj {
            map,
            path: self.path.to_string(),
        })
    }
    /// An object with arbitrary keys (name -> value maps).
    pub fn map(&self) -> Result<Obj<'a>> {
        let map = self
            .value
            .as_object()
            .ok_or_else(|| self.wrong("an object"))?;
        Ok(Obj {
            map,
            path: self.path.to_string(),
        })
    }
    pub fn str(&self) -> Result<&'a str> {
        self.value.as_str().ok_or_else(|| self.wrong("a string"))
    }
    pub fn boolean(&self) -> Result<bool> {
        self.value
            .as_bool()
            .ok_or_else(|| self.wrong("true or false"))
    }
    pub fn number(&self) -> Result<f64> {
        let value = self.value.as_f64().ok_or_else(|| self.wrong("a number"))?;
        if !value.is_finite() {
            return Err(self.error(ErrorKind::NonFinite, "number is not finite"));
        }
        Ok(value)
    }
    pub fn integer(&self, min: u64, max: u64) -> Result<u64> {
        let value = self
            .value
            .as_u64()
            .ok_or_else(|| self.wrong("a non-negative integer"))?;
        if value < min || value > max {
            return Err(self.error(
                ErrorKind::Range,
                format!("{value} is outside {min}..={max}"),
            ));
        }
        Ok(value)
    }
    pub fn array(&self) -> Result<Vec<Owned<'a>>> {
        let items = self
            .value
            .as_array()
            .ok_or_else(|| self.wrong("an array"))?;
        Ok(items
            .iter()
            .enumerate()
            .map(|(i, value)| Owned {
                value,
                path: format!("{}[{i}]", self.path),
            })
            .collect())
    }
    /// One of the listed strings.
    pub fn choice(&self, choices: &[&str]) -> Result<&'a str> {
        let s = self.str()?;
        if choices.contains(&s) {
            Ok(s)
        } else {
            Err(self.error(
                ErrorKind::Type,
                format!("'{s}' is not one of: {}", choices.join(", ")),
            ))
        }
    }
}

pub(crate) struct Obj<'a> {
    pub map: &'a Map<String, Value>,
    pub path: String,
}
impl<'a> Obj<'a> {
    pub fn get(&self, key: &str) -> Option<Owned<'a>> {
        self.map.get(key).map(|value| Owned {
            value,
            path: format!("{}.{key}", self.path),
        })
    }
    pub fn req(&self, key: &str) -> Result<Owned<'a>> {
        self.get(key).ok_or_else(|| {
            DefinitionError::new(
                ErrorKind::Missing,
                format!("{}.{key}", self.path),
                format!("required field '{key}' is missing"),
            )
        })
    }
    pub fn error(&self, kind: ErrorKind, message: impl Into<String>) -> DefinitionError {
        DefinitionError::new(kind, self.path.clone(), message)
    }
    pub fn entries(&self) -> impl Iterator<Item = (&'a String, Owned<'a>)> + '_ {
        self.map.iter().map(|(key, value)| {
            (
                key,
                Owned {
                    value,
                    path: format!("{}.{key}", self.path),
                },
            )
        })
    }
}
