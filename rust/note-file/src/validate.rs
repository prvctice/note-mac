//! The library's own checks ([`note_instrument::library::check`],
//! [`check_character`]) run over files read through a function, so the
//! same check guards a pack (the library as it is) and an import (the
//! staged copy, before anything reaches the library).
use crate::error::{Error, Result};
use note_instrument::library::{
    check, check_character, wav, Candidate, Files, Limits, Problem, ATTITUDE, DEFINITION,
    ENVIRONMENT,
};

/// Reads a file of the instrument by its path in the folder (`None`: no
/// such file).
pub type Read<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<u8>>>;

struct Through<'a>(Read<'a>);
impl Through<'_> {
    fn bytes(&self, rel: &str) -> std::result::Result<Vec<u8>, Problem> {
        match (self.0)(rel) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(Problem::new("is missing from the instrument's folder")),
            Err(e) => Err(Problem::new(e.to_string())),
        }
    }
}
impl Files for Through<'_> {
    fn info(&self, rel: &str) -> std::result::Result<wav::WavInfo, Problem> {
        Ok(wav::info_of(&self.bytes(rel)?)?)
    }
    fn read(&self, rel: &str) -> std::result::Result<wav::Wav, Problem> {
        Ok(wav::parse(&self.bytes(rel)?)?)
    }
}

fn text(read: Read, file: &str, id: &str) -> Result<Option<String>> {
    read(file)?
        .map(|bytes| {
            String::from_utf8(bytes).map_err(|_| {
                Error::refused(format!("instruments/{id}/{file}"), "is not UTF-8 text")
            })
        })
        .transpose()
}

/// Instrument `id` plays in the app, as the library's loader decides it
/// (at the library's worst-case rate and budget).
pub fn instrument(id: &str, read: Read) -> Result<()> {
    let definition = text(read, DEFINITION, id)?;
    let attitude = text(read, ATTITUDE, id)?;
    let environment = text(read, ENVIRONMENT, id)?;
    let candidate = Candidate {
        id,
        definition: definition.as_deref(),
        attitude: attitude.as_deref(),
        environment: environment.as_deref(),
    };
    check(&candidate, &Through(read), Limits::DEFAULT)
        .map(|_| ())
        .map_err(|rejection| {
            let issue = rejection.first();
            Error::refused(
                format!("instruments/{id}/{}", issue.file),
                format!("does not play: {issue}"),
            )
        })
}

/// `bytes` is a library character named `id`.
pub fn character(id: &str, bytes: &[u8]) -> Result<()> {
    let entry = format!("characters/{id}.json");
    let text =
        std::str::from_utf8(bytes).map_err(|_| Error::refused(&entry, "is not UTF-8 text"))?;
    check_character(&format!("{id}.json"), text)
        .map(|_| ())
        .map_err(|issue| Error::refused(&entry, format!("is not a character NOTE plays: {issue}")))
}
