//! A tool's refusal: a message, the JSON path it is about (into the tool's
//! arguments, or into a definition, character or phrase it was given) and
//! any details. Tool errors are results (`isError: true`), never crashes.
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct ToolError {
    pub message: String,
    /// `$.voice.sources[0]` and so on.
    pub path: Option<String>,
    /// Which document the path is in: `arguments`, `definition`,
    /// `character`, `phrase`, a file name.
    pub document: Option<String>,
    pub details: Option<Box<Value>>,
}
impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            path: None,
            document: None,
            details: None,
        }
    }
    pub fn at(document: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            path: Some(path.into()),
            document: Some(document.into()),
            details: None,
        }
    }
    /// An argument problem at `$.<argument>`.
    pub fn arg(argument: &str, message: impl Into<String>) -> Self {
        Self::at("arguments", format!("$.{argument}"), message)
    }
    pub fn with(mut self, details: Value) -> Self {
        self.details = Some(Box::new(details));
        self
    }
    /// A format refusal of `document`.
    pub fn definition(document: &str, e: &note_instrument::DefinitionError) -> Self {
        Self::at(document, e.path.clone(), e.message.clone())
            .with(json!({"kind": format!("{:?}", e.kind)}))
    }
    pub fn text(&self) -> String {
        match (&self.document, &self.path) {
            (Some(d), Some(p)) => format!("{d} {p}: {}", self.message),
            _ => self.message.clone(),
        }
    }
    pub fn to_json(&self) -> Value {
        let mut v = json!({"error": {"message": self.message}});
        if let Some(p) = &self.path {
            v["error"]["path"] = json!(p);
        }
        if let Some(d) = &self.document {
            v["error"]["in"] = json!(d);
        }
        if let Some(d) = &self.details {
            v["error"]["details"] = (**d).clone();
        }
        v
    }
}
impl From<std::io::Error> for ToolError {
    fn from(e: std::io::Error) -> Self {
        Self::new(e.to_string())
    }
}

pub type ToolResult<T> = Result<T, ToolError>;
