//! A new take being written: `take-N.wav.import` with its sidecar, renamed
//! to `take-N.wav` only once it is whole. Dropped any other way, both are
//! removed. The name is not a recording's partial, so a process that dies
//! mid-way leaves nothing recovery would adopt: [`sweep`] removes it.
use super::ImportError;
use crate::audio_input::{free_bytes, WavWriter};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(super) const NO_ROOM: &str = "There isn't enough free disk space to bring that file in.";
const NOT_WRITTEN: &str = "NOTE couldn't write the new take.";
/// Left free beyond the take itself.
const SPARE_BYTES: u64 = 256 << 20;
/// The largest take the loader reads back.
pub(super) const MAX_TAKE_BYTES: u64 = note_instrument::library::wav::MAX_BYTES;

const UNFINISHED: &str = ".wav.import";

/// Remove what an import that never finished left in `dir` (the app quit
/// or crashed under it). `live` names the takes being written now.
pub fn sweep(dir: &Path, live: &[String]) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(UNFINISHED)) else {
            continue;
        };
        if live.iter().any(|l| l == id) {
            continue;
        }
        let _ = std::fs::remove_file(entry.path());
        if !dir.join(format!("{id}.wav")).exists() {
            let _ = std::fs::remove_file(dir.join(format!("{id}.json")));
        }
    }
}

/// Refuse when a take of `bytes` would leave the disk at `dir` with less
/// than a margin. A volume that cannot say passes.
pub(super) fn room_for(free: Option<u64>, bytes: u64) -> Result<(), ImportError> {
    match free {
        Some(free) if free < bytes.saturating_add(SPARE_BYTES) => {
            Err(ImportError::refused(NO_ROOM))
        }
        _ => Ok(()),
    }
}

pub(super) struct NewTake {
    writer: Option<WavWriter>,
    partial: PathBuf,
    wav: PathBuf,
    sidecar: PathBuf,
    wrote_sidecar: bool,
    kept: bool,
    unchecked: usize,
    pub peak: f32,
}

impl NewTake {
    pub fn create(dir: &Path, id: &str, rate: u32, channels: u16) -> Result<Self, ImportError> {
        let plain = !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let wav = dir.join(format!("{id}.wav"));
        let partial = dir.join(format!("{id}{UNFINISHED}"));
        let sidecar = dir.join(format!("{id}.json"));
        let recording = dir.join(format!("{id}.wav.partial"));
        if !plain || wav.exists() || partial.exists() || recording.exists() || sidecar.exists() {
            return Err(ImportError::refused(
                "That take name is already in use. Try again.",
            ));
        }
        let writer = WavWriter::create(&partial, rate, channels)
            .map_err(|_| ImportError::refused(NOT_WRITTEN))?;
        Ok(Self {
            writer: Some(writer),
            partial,
            wav,
            sidecar,
            wrote_sidecar: false,
            kept: false,
            unchecked: 0,
            peak: 0.0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.partial
    }
    pub fn frames(&self) -> u64 {
        self.writer.as_ref().map_or(0, WavWriter::frames)
    }

    pub fn write(&mut self, interleaved: &[f32]) -> Result<(), ImportError> {
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| ImportError::refused(NOT_WRITTEN))?;
        if (writer.frames() * u64::from(writer.channels()) + interleaved.len() as u64) * 4
            >= MAX_TAKE_BYTES - 1024
        {
            return Err(ImportError::refused(super::TOO_LONG));
        }
        self.peak = interleaved.iter().fold(self.peak, |m, x| m.max(x.abs()));
        writer.write_frames(interleaved).map_err(|e| {
            ImportError::refused(if e.contains("No space") {
                NO_ROOM
            } else {
                NOT_WRITTEN
            })
        })?;
        // Other things fill disks too: look again every few megabytes.
        self.unchecked += interleaved.len() * 4;
        if self.unchecked >= 32 << 20 {
            self.unchecked = 0;
            room_for(self.partial.parent().and_then(free_bytes), 0)?;
        }
        Ok(())
    }

    /// Close the file at its final length. It is still a partial.
    pub fn finish(&mut self) -> Result<u64, ImportError> {
        match self.writer.take() {
            Some(writer) => writer
                .finish()
                .map_err(|_| ImportError::refused(NOT_WRITTEN)),
            None => Err(ImportError::refused(NOT_WRITTEN)),
        }
    }

    /// Write the sidecar and give the finished file its take name.
    pub fn keep(mut self, mut notes: Value) -> Result<PathBuf, ImportError> {
        if let Some(object) = notes.as_object_mut() {
            let id = self.wav.file_stem().and_then(|s| s.to_str());
            object.insert("version".into(), json!(1));
            object.insert("id".into(), json!(id));
        }
        let failed = |_| ImportError::refused(NOT_WRITTEN);
        let text =
            serde_json::to_vec_pretty(&notes).map_err(|_| ImportError::refused(NOT_WRITTEN))?;
        self.wrote_sidecar = true;
        std::fs::write(&self.sidecar, text).map_err(failed)?;
        if self.wav.exists() {
            return Err(ImportError::refused(NOT_WRITTEN));
        }
        std::fs::rename(&self.partial, &self.wav).map_err(failed)?;
        self.kept = true;
        Ok(self.wav.clone())
    }
}

impl Drop for NewTake {
    fn drop(&mut self) {
        if !self.kept {
            self.writer = None;
            let _ = std::fs::remove_file(&self.partial);
            if self.wrote_sidecar {
                let _ = std::fs::remove_file(&self.sidecar);
            }
        }
    }
}
