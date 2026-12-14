//! Definition errors carry the JSON path of the offending value.

/// What kind of problem a definition has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Not JSON at all.
    Json,
    /// Missing or unsupported `format` version.
    Format,
    /// A required field is absent.
    Missing,
    /// A field this version does not define.
    UnknownField,
    /// The wrong JSON type, or an unknown enumerated value.
    Type,
    /// A number or count outside its documented range.
    Range,
    /// A name is used twice.
    Duplicate,
    /// Expression syntax or complexity.
    Syntax,
    /// An expression names an input, macro or value that is not available.
    UnknownIdentifier,
    /// A function called with the wrong number of arguments.
    Arity,
    /// An expression produces NaN or infinity for some allowed input.
    NonFinite,
    /// More modal sources than a voice holds.
    TooManyModes,
    /// More than eight macros (or too many values/variations).
    TooManyControls,
    /// The voice's estimated cost exceeds the budget.
    OverBudget,
    /// Valid in the format but not yet compiled by this engine step.
    Unsupported,
    /// `controls.release.inverse` does not invert `controls.release.seconds`.
    Inverse,
}

/// A rejected definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionError {
    pub kind: ErrorKind,
    /// JSONPath-style location, for example `$.voice.chain[0].cutoff`.
    pub path: String,
    pub message: String,
}
impl DefinitionError {
    pub fn new(kind: ErrorKind, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}
impl std::error::Error for DefinitionError {}

pub type Result<T> = std::result::Result<T, DefinitionError>;
