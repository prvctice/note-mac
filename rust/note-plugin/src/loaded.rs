//! An instrument a person made, from a `.noteinstrument` file or their NOTE
//! library. Everything here runs on an ordinary thread: the file is read and
//! held to the library's own rules, so it plays here exactly when the app
//! would play it.
use crate::catalog::CONTROLS;
use note_dsp::chain::ImpulseData;
use note_dsp::sample::{Pcm, MAX_FRAMES};
use note_file::hash::Sha256;
use note_instrument::chain::ImpulseResolver;
use note_instrument::library::{check, wav, Candidate, Limits, Memory};
use note_instrument::resample::resample_offline;
use note_instrument::{CompiledInstrument, CONTROL_NAMES};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::io::Cursor;
use std::path::PathBuf;

/// The largest instrument file that is read at all.
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

pub struct Source {
    pub id: CString,
    pub name: CString,
    /// Of the folder's files, so packing it again gives the same value.
    pub hash: CString,
    /// The pad and knobs, empty where the instrument has no such control.
    pub labels: [CString; CONTROLS],
    pub defaults: [f32; CONTROLS],
    pub(crate) compiled: CompiledInstrument,
    zones: Vec<wav::Wav>,
    impulses: BTreeMap<String, wav::Wav>,
}

fn text(s: &str) -> CString {
    CString::new(s.replace(['\0', '\t', '\n'], " ")).unwrap_or_default()
}

impl Source {
    /// Read the bytes of a `.noteinstrument`. The error is for the person.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err("The file is too large. The limit is 512 MB.".into());
        }
        if !bytes.starts_with(b"PK") {
            return Err("This is not a NOTE instrument file.".into());
        }
        let refused = |e: note_file::Error| e.to_string();
        let mut file = note_file::inspect_instrument(Cursor::new(bytes)).map_err(refused)?;
        let id = note_file::instrument_id(&file.document)
            .ok_or("The file does not name an instrument.")?;
        let prefix = format!("instruments/{id}/");
        let assets: Vec<(String, String, u64)> = file
            .manifest
            .assets
            .iter()
            .filter(|a| a.path.starts_with(&prefix))
            .map(|a| (a.path.clone(), a.sha256.clone(), a.bytes))
            .collect();
        if assets.iter().map(|a| a.2).sum::<u64>() > MAX_FILE_BYTES {
            return Err("The file is too large. The limit is 512 MB.".into());
        }
        let mut hash = Sha256::new();
        let mut files = BTreeMap::new();
        for (path, sha, _) in assets {
            let mut data = Vec::new();
            // Checks the entry against the file's own record of it.
            file.copy(&path, &mut data).map_err(refused)?;
            let name = path[prefix.len()..].to_owned();
            hash.update(format!("{name}\0{sha}\n").as_bytes());
            files.insert(name, data);
        }
        let document = |name: &str| {
            files
                .get(name)
                .map(|b| std::str::from_utf8(b).map_err(|_| format!("{name} is not text.")))
                .transpose()
        };
        let held = Memory {
            files: files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect(),
            base: None,
        };
        let playable = check(
            &Candidate {
                id: &id,
                definition: document(note_instrument::library::DEFINITION)?,
                attitude: document(note_instrument::library::ATTITUDE)?,
                environment: document(note_instrument::library::ENVIRONMENT)?,
            },
            &held,
            Limits::DEFAULT,
        )
        .map_err(|r| format!("NOTE cannot play this instrument. {}", r.first()))?;
        let read = |name: &str| {
            let data = files
                .get(name)
                .ok_or_else(|| format!("{name} is missing from the file."))?;
            wav::recording(data).map_err(|e| format!("{name}: {}", e.message))
        };
        let compiled = playable.compiled;
        let zones = compiled
            .sample_zones()
            .unwrap_or(&[])
            .iter()
            .map(|zone| read(&zone.file))
            .collect::<Result<_, _>>()?;
        let impulses = playable
            .impulses
            .iter()
            .map(|path| Ok((path.clone(), read(path)?)))
            .collect::<Result<_, String>>()?;
        let mut labels: [CString; CONTROLS] = Default::default();
        let mut defaults = [0.5; CONTROLS];
        for (i, name) in CONTROL_NAMES.into_iter().enumerate() {
            if let Some(m) = compiled.macros().iter().find(|m| m.name == name && m.is_player_control()) {
                labels[i] = text(&m.label);
                defaults[i] = m.default as f32;
            }
        }
        Ok(Self {
            id: text(&id),
            name: text(&compiled.metadata().name),
            hash: text(&hash.finish()),
            labels,
            defaults,
            compiled,
            zones,
            impulses,
        })
    }

    /// The recordings at the engine's rate, in zone order.
    pub(crate) fn samples(&self, rate: f64) -> Option<Vec<Pcm>> {
        self.zones
            .iter()
            .map(|w| {
                let (left, right) = planes(w, rate)?;
                Pcm::new(
                    rate,
                    left.into_boxed_slice(),
                    right.map(Vec::into_boxed_slice),
                )
                .ok()
            })
            .collect()
    }
}

/// One recording converted to `rate`, as the app's loader converts it.
fn planes(w: &wav::Wav, rate: f64) -> Option<(Vec<f32>, Option<Vec<f32>>)> {
    let channels = usize::from(w.channels);
    let ratio = rate / f64::from(w.rate);
    if (w.frames as f64 * ratio).round() as usize > MAX_FRAMES {
        return None;
    }
    let converted = resample_offline(&w.samples, channels, ratio);
    let left = converted.iter().step_by(channels).copied().collect();
    let right = (channels == 2).then(|| converted.iter().skip(1).step_by(2).copied().collect());
    Some((left, right))
}

/// The source's impulse files at one engine rate.
pub(crate) struct Impulses<'a>(pub &'a Source, pub f64);
impl ImpulseResolver for Impulses<'_> {
    fn load(&self, path: &str) -> Result<ImpulseData, String> {
        self.0
            .impulses
            .get(path)
            .and_then(|w| planes(w, self.1))
            .map(|(left, right)| ImpulseData {
                rate: self.1,
                left,
                right,
            })
            .ok_or_else(|| format!("impulse file '{path}' cannot be used"))
    }
}

/// NOTE's data folder, when this host can see it. A sandboxed host is given
/// a home folder of its own, so it finds no library and loads files.
fn root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("NOTE_LIBRARY_DIR") {
        return Some(dir.into());
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/NOTE"))
}

/// The library's instruments as `(id, name)`, in name order.
pub fn library() -> Vec<(String, String)> {
    let Some(root) = root() else {
        return Vec::new();
    };
    let mut found: Vec<(String, String)> = std::fs::read_dir(root.join("instruments"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            if !note_instrument::set::valid_id(&id) {
                return None;
            }
            let definition = note_instrument::library::read_json(
                &entry.path(),
                note_instrument::library::DEFINITION,
            )
            .ok()??;
            let value: serde_json::Value = serde_json::from_str(&definition).ok()?;
            let name = value["name"].as_str().unwrap_or(&id);
            Some((id.clone(), name.replace(['\0', '\t', '\n'], " ")))
        })
        .collect();
    found.sort_by_key(|(id, name)| (name.to_lowercase(), id.clone()));
    found
}

const MISSING: &str = "The library instrument could not be found.";

/// The library instrument `id` as the bytes of a `.noteinstrument`.
pub fn pack(id: &str) -> Result<Vec<u8>, String> {
    pack_from(root().ok_or(MISSING)?, id)
}

pub(crate) fn pack_from(root: PathBuf, id: &str) -> Result<Vec<u8>, String> {
    let missing = || MISSING.to_owned();
    if !note_instrument::set::valid_id(id) {
        return Err(missing());
    }
    if !root.join("instruments").join(id).is_dir() {
        return Err(missing());
    }
    let mut out = Vec::new();
    note_file::pack_instrument(
        id,
        &note_file::DataDir::new(root),
        &note_file::About {
            title: id.to_owned(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        &mut out,
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}
