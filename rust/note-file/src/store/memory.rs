//! [`Memory`]: a data folder in memory, for tests, that can fail on
//! purpose at any write.
use super::{same_song, Place, Store};
use crate::error::{Error, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// A data folder in memory, for tests. `files` holds every installed file
/// by its [`Place::key`]; `songs` the kept songs.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub files: BTreeMap<String, Vec<u8>>,
    pub songs: Vec<(String, Value)>,
    staged: Option<BTreeMap<String, Vec<u8>>>,
    /// Fail the step with this number (counted from 0 over every write:
    /// begin, stage, install and finish), as a crash would stop it.
    pub fail_at: Option<usize>,
    steps: usize,
}
impl Memory {
    pub fn put(&mut self, place: &Place, bytes: impl Into<Vec<u8>>) {
        self.files.insert(place.key(), bytes.into());
    }
    /// Whether an import left anything staged.
    pub fn staging(&self) -> bool {
        self.staged.as_ref().is_some_and(|s| !s.is_empty())
    }
    fn step(&mut self, what: &str) -> Result<()> {
        let step = self.steps;
        self.steps += 1;
        if self.fail_at == Some(step) {
            return Err(Error::io(what, format!("failed on purpose at step {step}")));
        }
        Ok(())
    }
    fn staging_mut(&mut self) -> Result<&mut BTreeMap<String, Vec<u8>>> {
        self.staged
            .as_mut()
            .ok_or_else(|| Error::io("import", "has not begun"))
    }
}
impl Store for Memory {
    fn open(&self, place: &Place) -> Result<Option<Box<dyn Read + '_>>> {
        Ok(self
            .files
            .get(&place.key())
            .map(|bytes| Box::new(bytes.as_slice()) as Box<dyn Read + '_>))
    }
    fn instrument_files(&self, id: &str) -> Result<Option<Vec<String>>> {
        let prefix = format!("instruments/{id}/");
        let files: Vec<String> = self
            .files
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        Ok((!files.is_empty()).then_some(files))
    }
    fn find_song(&self, document: &Value) -> Result<Option<String>> {
        Ok(self
            .songs
            .iter()
            .find(|(_, song)| same_song(song, document))
            .map(|(id, _)| id.clone()))
    }
    fn begin(&mut self) -> Result<()> {
        self.step("begin")?;
        self.staged = Some(BTreeMap::new());
        Ok(())
    }
    fn stage(
        &mut self,
        place: &Place,
        fill: &mut dyn FnMut(&mut dyn Write) -> Result<()>,
    ) -> Result<()> {
        self.step(&place.key())?;
        let mut bytes = Vec::new();
        fill(&mut bytes)?;
        self.staging_mut()?.insert(place.key(), bytes);
        Ok(())
    }
    fn staged(&self, place: &Place) -> Result<Option<Vec<u8>>> {
        Ok(self
            .staged
            .as_ref()
            .and_then(|s| s.get(&place.key()))
            .cloned())
    }
    fn install(&mut self, place: &Place) -> Result<()> {
        self.step(&place.key())?;
        let key = place.key();
        if self.files.contains_key(&key) {
            return Err(Error::io(key, "already exists; nothing was replaced"));
        }
        let bytes = self
            .staging_mut()?
            .remove(&key)
            .ok_or_else(|| Error::io(key.clone(), "is not staged"))?;
        self.files.insert(key, bytes);
        Ok(())
    }
    fn install_instrument(&mut self, id: &str) -> Result<()> {
        self.step(&format!("instruments/{id}"))?;
        if self.instrument_files(id)?.is_some() {
            return Err(Error::io(
                format!("instruments/{id}"),
                "already exists; nothing was replaced",
            ));
        }
        let prefix = format!("instruments/{id}/");
        let staging = self.staging_mut()?;
        let keys: Vec<String> = staging
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        let moved: Vec<(String, Vec<u8>)> = keys
            .into_iter()
            .filter_map(|k| staging.remove(&k).map(|v| (k, v)))
            .collect();
        self.files.extend(moved);
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        self.step("finish")?;
        self.staged = None;
        Ok(())
    }
}
