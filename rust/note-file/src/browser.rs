//! In-memory .notesong import and export for the browser. The original file
//! supplies the library sounds, recordings and drum samples for a later save.
use crate::{
    apply_import, inspect, pack_song, plan_import, About, Error, Memory, Place, Result, Role,
    SongFile,
};
use serde_json::Value;
use std::io::Cursor;

/// Each operation runs in a disposable browser worker; the WASM heap holds
/// both archive and unpacked asset bytes during import.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

fn checked(bytes: &[u8]) -> Result<SongFile<Cursor<&[u8]>>> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Error::refused(
            "archive",
            "exceeds the 64 MiB browser limit",
        ));
    }
    let mut file = inspect(Cursor::new(bytes))?;
    file.verify()?;
    let mut library = Memory::default();
    let plan = plan_import(&file, &library)?;
    apply_import(&mut file, &plan, &mut library)?;
    Ok(file)
}

pub fn read_song(bytes: &[u8]) -> Result<(String, Value)> {
    let file = checked(bytes)?;
    Ok((file.manifest.title, file.document))
}

pub fn write_song(document: &Value, title: &str, original: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut store = Memory::default();
    if let Some(bytes) = original {
        let mut file = checked(bytes)?;
        // Desktop import assigns library IDs to recordings and rewrites their
        // sidecars. A browser edits the portable document in place. Repack
        // its original asset bytes and IDs, including metadata it cannot edit.
        for asset in file.manifest.assets.clone() {
            let id = asset.id.clone().unwrap_or_default();
            let place = match asset.role {
                Role::Take => Place::Take(id),
                Role::TakeNotes => Place::TakeNotes(id),
                Role::Sample => Place::Sample(asset.sha256.clone()),
                Role::Instrument => Place::Instrument {
                    id,
                    file: asset
                        .instrument_file()
                        .ok_or_else(|| Error::refused(&asset.path, "invalid instrument path"))?
                        .to_owned(),
                },
                Role::Character => Place::Character(id),
            };
            let mut bytes = Vec::new();
            file.copy(&asset.path, &mut bytes)?;
            store.put(&place, bytes);
        }
    }
    let about = About {
        title: title.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    };
    let mut bytes = Vec::new();
    let packed = pack_song(document, &store, &about, &mut bytes)?;
    if !packed.left_out.is_empty() {
        return Err(Error::refused(
            "song.json",
            format!("could not preserve {}", packed.left_out.join(", ")),
        ));
    }
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Error::refused(
            "archive",
            "exceeds the 64 MiB browser limit",
        ));
    }
    Ok(bytes)
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use crate::limits;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Buffers {
        input: Vec<u8>,
        archive_bytes: usize,
        output: Vec<u8>,
    }
    thread_local! { static IO: RefCell<Buffers> = RefCell::new(Buffers::default()); }

    // One instance per file operation. The raw archive is followed by a
    // JSON request when writing. Audio and other binary assets never pass
    // through JSON, and no pointer supplied by the caller is dereferenced.
    #[no_mangle]
    pub extern "C" fn note_file_input(archive_bytes: usize, json_bytes: usize) -> *mut u8 {
        if archive_bytes > MAX_FILE_BYTES || json_bytes > limits::MAX_SONG_BYTES as usize + 4096 {
            return std::ptr::null_mut();
        }
        IO.with_borrow_mut(|io| {
            let size = archive_bytes + json_bytes;
            io.input.clear();
            if io.input.try_reserve_exact(size).is_err() {
                return std::ptr::null_mut();
            }
            io.input.resize(size, 0);
            io.archive_bytes = archive_bytes;
            io.input.as_mut_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn note_file_run(write: bool) -> i32 {
        IO.with_borrow_mut(|io| {
            let (archive, request) = io.input.split_at(io.archive_bytes);
            let result = if write {
                (|| {
                    let request: Value =
                        serde_json::from_slice(request).map_err(|e| Error::io("song.json", e))?;
                    let doc = request
                        .get("document")
                        .ok_or_else(|| Error::refused("song.json", "is missing"))?;
                    let title = request["title"].as_str().unwrap_or("Song");
                    write_song(doc, title, (!archive.is_empty()).then_some(archive))
                })()
            } else {
                read_song(archive).and_then(|(title, document)| {
                    serde_json::to_vec(&serde_json::json!({"title":title,"document":document}))
                        .map_err(|e| Error::io("song.json", e))
                })
            };
            match result {
                Ok(bytes) => {
                    io.output = bytes;
                    0
                }
                Err(e) => {
                    io.output = e.to_string().into_bytes();
                    1
                }
            }
        })
    }

    #[no_mangle]
    pub extern "C" fn note_file_output() -> *const u8 {
        IO.with_borrow(|io| io.output.as_ptr())
    }
    #[no_mangle]
    pub extern "C" fn note_file_length() -> usize {
        IO.with_borrow(|io| io.output.len())
    }
}
