//! What can go wrong with a NOTE file, in words a person can act on. Every
//! refusal names the archive entry it is about (`entry`), so a file that
//! is refused says where.
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file breaks a rule of the format, was damaged, or (writing) could
    /// not be made within the rules: `entry` is the archive entry, or
    /// `archive` for the file as a whole.
    Refused { entry: String, reason: String },
    /// The file, or its document, was made by a newer NOTE.
    Newer { what: String },
    /// Reading or writing the data folder (or the file itself) failed.
    Io { path: String, message: String },
}
impl Error {
    pub fn refused(entry: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::Refused {
            entry: entry.into(),
            reason: reason.into(),
        }
    }
    pub fn io(path: impl Into<String>, error: impl fmt::Display) -> Self {
        Self::Io {
            path: path.into(),
            message: error.to_string(),
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused { entry, reason } => {
                write!(f, "NOTE file: {entry} {reason}.")
            }
            Self::Newer { what } => write!(
                f,
                "This {what} was made by a newer NOTE. Update NOTE to open it."
            ),
            Self::Io { path, message } => write!(f, "{path}: {message}"),
        }
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
