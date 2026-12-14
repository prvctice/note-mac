//! Carrying out a [`Plan`] in three steps, so a failure at any point (a
//! crash, a full disk) leaves the data folder as it was, apart from
//! harmless additions:
//!
//! 1. **Stage**: every file to install is written whole into the store's
//!    hidden staging area, each archive entry's SHA-256 checked as it is
//!    copied.
//! 2. **Check**: every instrument and character to install passes the
//!    library's own check, read back from staging, before anything moves
//!    into the library.
//! 3. **Install**: one rename each, in dependency order (samples, take
//!    notes, takes, characters, instruments), each refused if its place is
//!    taken. The song itself is the caller's to add last
//!    ([`Imported::document`]).
//!
//! Stopped during 1 or 2, nothing reached the data folder (the next import
//! clears what was staged). Stopped during 3, what was installed is
//! complete and unused: content-named takes and samples, and instruments or
//! characters the next attempt finds identical and reuses.
use super::plan::{Install, Plan, SongAction, Source};
use crate::error::{Error, Result};
use crate::open::SongFile;
use crate::store::{Place, Store};
use crate::validate;
use serde_json::Value;
use std::io::{Read, Seek};

/// What an import did.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    /// The song to add (its references renamed as installed).
    pub document: Value,
    pub song: SongAction,
    /// Files and instrument folders moved into the data folder.
    pub installed: usize,
}

fn stage<R: Read + Seek>(file: &mut SongFile<R>, plan: &Plan, store: &mut dyn Store) -> Result<()> {
    for write in &plan.writes {
        store.stage(&write.place, &mut |out| match &write.source {
            Source::Bytes(bytes) => out
                .write_all(bytes)
                .map_err(|e| Error::io(write.place.key(), e)),
            Source::Entry { path, sha256 } => {
                let sha = file.archive.copy(path, out)?;
                if sha != *sha256 {
                    return Err(Error::refused(
                        path,
                        "is damaged (its SHA-256 does not match)",
                    ));
                }
                Ok(())
            }
        })?;
    }
    Ok(())
}
fn check(plan: &Plan, store: &dyn Store) -> Result<()> {
    for install in &plan.installs {
        match install {
            Install::Instrument(id) => {
                let read = |file: &str| {
                    store.staged(&Place::Instrument {
                        id: id.clone(),
                        file: file.to_owned(),
                    })
                };
                validate::instrument(id, &read)?;
            }
            Install::File(place @ Place::Character(id)) => {
                let bytes = store
                    .staged(place)?
                    .ok_or_else(|| Error::io(place.key(), "is not staged"))?;
                validate::character(id, &bytes)?;
            }
            Install::File(_) => {}
        }
    }
    Ok(())
}
fn install(plan: &Plan, store: &mut dyn Store) -> Result<()> {
    for install in &plan.installs {
        match install {
            Install::File(place) => store.install(place)?,
            Install::Instrument(id) => store.install_instrument(id)?,
        }
    }
    Ok(())
}

/// Carry out `plan` (made by [`super::plan_import`] for `file` and
/// `store`): see the module notes.
pub fn apply_import<R: Read + Seek>(
    file: &mut SongFile<R>,
    plan: &Plan,
    store: &mut dyn Store,
) -> Result<Imported> {
    store.begin()?;
    let done = stage(file, plan, store)
        .and_then(|()| check(plan, store))
        .and_then(|()| install(plan, store));
    let finished = store.finish();
    done?;
    finished?;
    Ok(Imported {
        document: plan.document.clone(),
        song: plan.song.clone(),
        installed: plan.installs.len(),
    })
}
