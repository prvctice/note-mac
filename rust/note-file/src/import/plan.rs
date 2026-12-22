//! Deciding an import, before anything is written: for each thing the
//! file brings, reuse what the data folder already holds or install it,
//! under a new name where its own is taken. The rules:
//!
//! - **Takes** are renamed to a content id, `h` and the first 16 hex digits
//!   of their SHA-256 (every NOTE has a `take-1`, and `take-<n>` is how new
//!   takes are numbered). The same take already there is reused. Its notes
//!   (the recorder's sidecar) go beside it, unless notes are already there.
//! - **Samples** are named by their hash already: one there is reused.
//! - **Instruments and characters**: a new id installs as it is; the same
//!   id with the same content is reused; the same id with other content
//!   installs as `<id>-2` (or `-3`, …, the first free or identical one),
//!   its document's `id` rewritten, and every reference in the song with it.
//! - **The song** is always added as a new song, except that a file whose
//!   song (after these renames) is one already kept opens that one.
//!
//! The plan reads the store and never writes it; [`super::apply`] carries
//! it out.
use crate::error::{Error, Result};
use crate::hash::{sha256, Sha256};
use crate::kinds::song::{self, Remap};
use crate::limits::MAX_JSON;
use crate::manifest::{Asset, Role};
use crate::open::SongFile;
use crate::store::{read_all, Place, Store};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

/// How many other names an instrument or character tries (`-2` to `-100`).
const MAX_RENAMES: usize = 99;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The data folder holds it already.
    Reuse,
    /// It is written.
    Install,
}
/// One thing the file brings, and what becomes of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub role: Role,
    /// Its id in the file (a sample's hash).
    pub from: String,
    /// Its id in the data folder (different: it was renamed).
    pub to: String,
    pub action: Action,
}
/// What becomes of the song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SongAction {
    /// Add it as a new song.
    Add,
    /// The data folder keeps this very song already: open that one.
    Existing(String),
}
/// Where a written file's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The archive entry as it is (its SHA-256 checked as it is copied).
    Entry { path: String, sha256: String },
    /// A JSON document with its id rewritten.
    Bytes(Vec<u8>),
}
/// One file to stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Write {
    pub place: Place,
    pub source: Source,
}
/// One move into the data folder, in dependency order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Install {
    File(Place),
    Instrument(String),
}

/// A decided import.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub items: Vec<Planned>,
    /// The song as it will be kept, its references renamed.
    pub document: Value,
    pub song: SongAction,
    pub(crate) writes: Vec<Write>,
    pub(crate) installs: Vec<Install>,
}
impl Plan {
    /// Whether nothing is written (everything is in the data folder).
    pub fn reuses_everything(&self) -> bool {
        self.installs.is_empty()
    }
}

/// `id`, then `id-2` … `id-100`, each a valid id (the base cut to fit).
fn candidates(id: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(id.to_owned()).chain((2..=MAX_RENAMES + 1).map(move |n| {
        let suffix = format!("-{n}");
        let base: String = id.chars().take(64 - suffix.len()).collect();
        format!("{base}{suffix}")
    }))
}
/// A JSON document with its `id` set to `id`.
fn with_id(path: &str, bytes: &[u8], id: &str) -> Result<Vec<u8>> {
    let mut value: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::refused(path, format!("is not valid JSON ({e})")))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| Error::refused(path, "is not a JSON object"))?;
    object.insert("id".into(), Value::String(id.to_owned()));
    serde_json::to_vec_pretty(&value).map_err(|e| Error::refused(path, e.to_string()))
}
/// A stretched take's notes with its original under its new name.
fn with_from(path: &str, bytes: &[u8], from: &str) -> Result<Vec<u8>> {
    let mut value: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::refused(path, format!("is not valid JSON ({e})")))?;
    value["from"] = Value::String(from.to_owned());
    serde_json::to_vec_pretty(&value).map_err(|e| Error::refused(path, e.to_string()))
}
/// The SHA-256 of the file at `place`, if there is one.
fn digest(store: &dyn Store, place: &Place) -> Result<Option<String>> {
    let Some(mut reader) = store.open(place)? else {
        return Ok(None);
    };
    let mut sha = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match reader
            .read(&mut buffer)
            .map_err(|e| Error::io(place.key(), e))?
        {
            0 => return Ok(Some(sha.finish())),
            n => sha.update(&buffer[..n]),
        }
    }
}
fn instrument_name_free(id: &str) -> bool {
    note_instrument::set::valid_id(id)
        && !note_instrument::set::is_builtin(id)
        && note_instrument::suite(id).is_none()
        && note_instrument::signature(id).is_none()
}
fn character_name_free(id: &str) -> bool {
    note_core::loop_format::valid_character_id(id)
        && note_instrument::chain::character(id).is_none()
        && !note_instrument::is_signature_id(id)
}

struct Planner<'a, R> {
    file: &'a SongFile<R>,
    store: &'a dyn Store,
    plan: Plan,
    remap: Remap,
    /// Data-folder places and instrument ids this plan writes already.
    claimed: BTreeSet<String>,
    /// Installs by stage of the dependency order.
    order: [Vec<Install>; 5],
}
const SAMPLES: usize = 0;
const NOTES: usize = 1;
const TAKES: usize = 2;
const CHARACTERS: usize = 3;
const INSTRUMENTS: usize = 4;

impl<R> Planner<'_, R> {
    fn json(&self, path: &str) -> Result<&[u8]> {
        self.file
            .json
            .get(path)
            .map(Vec::as_slice)
            .ok_or_else(|| Error::refused(path, "is missing"))
    }
    fn item(&mut self, role: Role, from: &str, to: &str, action: Action) {
        self.plan.items.push(Planned {
            role,
            from: from.into(),
            to: to.into(),
            action,
        });
    }
    /// Install `place` from `source` unless this plan or the store has it.
    fn claim(&mut self, stage: usize, place: Place, source: Source) -> Result<Action> {
        if self.claimed.contains(&place.key()) || self.store.open(&place)?.is_some() {
            return Ok(Action::Reuse);
        }
        self.claimed.insert(place.key());
        self.plan.writes.push(Write {
            place: place.clone(),
            source,
        });
        self.order[stage].push(Install::File(place));
        Ok(Action::Install)
    }
    fn entry(asset: &Asset) -> Source {
        Source::Entry {
            path: asset.path.clone(),
            sha256: asset.sha256.clone(),
        }
    }

    fn takes(&mut self) -> Result<()> {
        let assets = self.file.manifest.assets.clone();
        // Every new name first: a stretched take's notes name its original.
        for take in assets.iter().filter(|a| a.role == Role::Take) {
            let id = take.id.clone().unwrap_or_default();
            self.remap.takes.insert(id, format!("h{}", &take.sha256[..16]));
        }
        for take in assets.iter().filter(|a| a.role == Role::Take) {
            let id = take.id.clone().unwrap_or_default();
            let to = format!("h{}", &take.sha256[..16]);
            let place = Place::Take(to.clone());
            let action = match digest(self.store, &place)? {
                Some(sha) if sha != take.sha256 => {
                    return Err(Error::refused(
                        &take.path,
                        format!("conflicts with another take already named {to}"),
                    ))
                }
                Some(_) => Action::Reuse,
                None => self.claim(TAKES, place, Self::entry(take))?,
            };
            self.item(Role::Take, &id, &to, action);
            let notes = assets
                .iter()
                .find(|a| a.role == Role::TakeNotes && a.id.as_deref() == Some(&id));
            if let Some(notes) = notes {
                let mut bytes = with_id(&notes.path, self.json(&notes.path)?, &to)?;
                if let Some(from) = song::source_take(&bytes) {
                    if let Some(renamed) = self.remap.takes.get(&from) {
                        bytes = with_from(&notes.path, &bytes, renamed)?;
                    }
                }
                let action =
                    self.claim(NOTES, Place::TakeNotes(to.clone()), Source::Bytes(bytes))?;
                self.item(Role::TakeNotes, &id, &to, action);
            }
        }
        Ok(())
    }
    fn samples(&mut self) -> Result<()> {
        let assets = self.file.manifest.assets.clone();
        for sample in assets.iter().filter(|a| a.role == Role::Sample) {
            let place = Place::Sample(sample.sha256.clone());
            let action = self.claim(SAMPLES, place, Self::entry(sample))?;
            self.item(Role::Sample, &sample.sha256, &sample.sha256, action);
        }
        Ok(())
    }
    fn characters(&mut self) -> Result<()> {
        let assets = self.file.manifest.assets.clone();
        for asset in assets.iter().filter(|a| a.role == Role::Character) {
            let id = asset.id.clone().unwrap_or_default();
            let bytes = self.json(&asset.path)?.to_vec();
            let mut decided = None;
            for name in candidates(&id).filter(|c| character_name_free(c)) {
                let place = Place::Character(name.clone());
                if self.claimed.contains(&place.key()) {
                    continue;
                }
                let content = if name == id {
                    bytes.clone()
                } else {
                    with_id(&asset.path, &bytes, &name)?
                };
                match read_all(self.store, &place, MAX_JSON)? {
                    Some(there) if there == content => decided = Some((name, Action::Reuse)),
                    Some(_) => continue,
                    None => {
                        let action = self.claim(CHARACTERS, place, Source::Bytes(content))?;
                        decided = Some((name, action));
                    }
                }
                break;
            }
            let (to, action) = decided.ok_or_else(|| {
                Error::refused(&asset.path, "has too many namesakes in the library")
            })?;
            if to != id {
                self.remap.characters.insert(id.clone(), to.clone());
            }
            self.item(Role::Character, &id, &to, action);
        }
        Ok(())
    }
    /// Whether library instrument `name` holds exactly `files` (path to
    /// SHA-256).
    fn same_instrument(
        &self,
        name: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<Option<bool>> {
        let Some(mut there) = self.store.instrument_files(name)? else {
            return Ok(None);
        };
        there.sort();
        if !there.iter().eq(files.keys()) {
            return Ok(Some(false));
        }
        for (file, sha) in files {
            let place = Place::Instrument {
                id: name.into(),
                file: file.clone(),
            };
            if digest(self.store, &place)?.as_ref() != Some(sha) {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }
    fn instruments(&mut self) -> Result<()> {
        let mut by_id: BTreeMap<String, Vec<Asset>> = BTreeMap::new();
        for asset in self
            .file
            .manifest
            .assets
            .iter()
            .filter(|a| a.role == Role::Instrument)
        {
            by_id
                .entry(asset.id.clone().unwrap_or_default())
                .or_default()
                .push(asset.clone());
        }
        let named = song::references(&self.file.document).instruments;
        for (id, assets) in by_id {
            let definition_path = format!("instruments/{id}/definition.json");
            let definition = self.json(&definition_path)?.to_vec();
            let mut decided = None;
            for name in candidates(&id).filter(|c| instrument_name_free(c)) {
                // A new library ID cannot take over a different sound the
                // song already names, even if that sound has no bundled files.
                if self.claimed.contains(&format!("instruments/{name}"))
                    || (name != id
                        && (named.contains(&name)
                            || self.file.document["mix"]["sounds"].get(&name).is_some()))
                {
                    continue;
                }
                let renamed = (name != id)
                    .then(|| with_id(&definition_path, &definition, &name))
                    .transpose()?;
                let files: BTreeMap<String, String> = assets
                    .iter()
                    .filter_map(|a| {
                        let file = a.instrument_file()?.to_owned();
                        let sha = match &renamed {
                            Some(bytes) if file == "definition.json" => sha256(bytes),
                            _ => a.sha256.clone(),
                        };
                        Some((file, sha))
                    })
                    .collect();
                match self.same_instrument(&name, &files)? {
                    Some(true) => decided = Some((name, Action::Reuse)),
                    Some(false) => continue,
                    None => {
                        self.claimed.insert(format!("instruments/{name}"));
                        for asset in &assets {
                            let file = asset.instrument_file().unwrap_or_default().to_owned();
                            let source = match &renamed {
                                Some(bytes) if file == "definition.json" => {
                                    Source::Bytes(bytes.clone())
                                }
                                _ => Self::entry(asset),
                            };
                            self.plan.writes.push(Write {
                                place: Place::Instrument {
                                    id: name.clone(),
                                    file,
                                },
                                source,
                            });
                        }
                        self.order[INSTRUMENTS].push(Install::Instrument(name.clone()));
                        decided = Some((name, Action::Install));
                    }
                }
                break;
            }
            let (to, action) = decided.ok_or_else(|| {
                Error::refused(&definition_path, "has too many namesakes in the library")
            })?;
            if to != id {
                self.remap.instruments.insert(id.clone(), to.clone());
            }
            self.item(Role::Instrument, &id, &to, action);
        }
        Ok(())
    }
}

/// Decide how `file` imports into `store` (see the module notes).
pub fn plan_import<R>(file: &SongFile<R>, store: &dyn Store) -> Result<Plan> {
    let mut planner = Planner {
        file,
        store,
        plan: Plan {
            items: Vec::new(),
            document: Value::Null,
            song: SongAction::Add,
            writes: Vec::new(),
            installs: Vec::new(),
        },
        remap: Remap::default(),
        claimed: BTreeSet::new(),
        order: Default::default(),
    };
    planner.samples()?;
    planner.takes()?;
    planner.characters()?;
    planner.instruments()?;
    let mut plan = planner.plan;
    plan.installs = planner.order.into_iter().flatten().collect();
    plan.document = song::rewrite(&file.document, &planner.remap);
    if let Some(id) = store.find_song(&plan.document)? {
        plan.song = SongAction::Existing(id);
    }
    Ok(plan)
}
