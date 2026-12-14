//! A saved rack chain as a file of its own (`.notechain`): the
//! `note.chain/1` JSON document exactly as the library keeps it in
//! `<library>/chains/<id>.json` (a chain has no assets, so it needs no
//! container). The app exports one from the Mixer's chain chooser and
//! imports one into the library; the same functions rename one, so the
//! app, the MCP server's `list_chains` / `get_chain` and the Mixer all read
//! the same files.
//!
//! The rules, as for every NOTE file:
//!
//! - Read with the engine's own check (`note_instrument::rack::
//!   compile_chain_document`: at most eight units, within one strip's
//!   budget), at most the library's JSON size; a newer `note.chain/<n>` is
//!   refused as made by a newer NOTE.
//! - Importing never overwrites. A chain the library has already (the same
//!   name and the same units) is the answer, nothing written. Otherwise its
//!   own id if free, else `<id>-2` … (a shipped chain's id is never taken);
//!   and when another chain already has its name, `<name> 2` ….
//! - Only the person's own chains are renamed; their id (the file's name)
//!   stays, so a song that loaded one keeps showing what it showed.
use note_instrument::rack::{self, ChainDocument};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A chain file's extension.
pub const EXTENSION: &str = "notechain";
/// The document format this NOTE writes and reads.
const FAMILY: &str = "note.chain";
const VERSION: u64 = 1;
/// The longest chain name (the Mixer's rule).
pub const MAX_NAME: usize = 48;
/// How many other ids an import tries (`-2` to `-100`).
const MAX_RENAMES: usize = 99;

/// What an import did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub id: String,
    pub name: String,
    /// The library had this very chain already: nothing was written.
    pub existing: bool,
}

/// Read chain file bytes: a chain the Mixer can load, or why not in one
/// plain sentence.
pub fn read(bytes: &[u8]) -> Result<ChainDocument, String> {
    if bytes.len() as u64 > crate::limits::MAX_JSON {
        return Err("This file is too large to be a saved chain.".into());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| "This file isn't a saved chain (it isn't readable JSON).".to_owned())?;
    let format = value["format"].as_str().unwrap_or_default();
    match format
        .strip_prefix(FAMILY)
        .and_then(|v| v.strip_prefix('/'))
        .and_then(|v| v.parse::<u64>().ok())
    {
        Some(v) if v > VERSION => {
            return Err("This chain was made with a newer NOTE. Update NOTE to import it.".into())
        }
        Some(_) => {}
        None => return Err("This file isn't a saved chain.".into()),
    }
    rack::compile_chain_document(&value).map_err(|e| format!("This chain can't be used: {e}"))
}

/// The file's bytes for `chain` (its document, as the library keeps it).
pub fn file_bytes(chain: &ChainDocument) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(&chain.json()).expect("a chain document");
    text.push('\n');
    text.into_bytes()
}

/// The person's own chains in `dir` (`<library>/chains`), by file name:
/// those that read, as the Mixer lists them.
pub fn own(dir: &Path) -> Vec<ChainDocument> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.starts_with('.'))
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|p| std::fs::read(p).ok())
        .filter_map(|bytes| read(&bytes).ok())
        .filter(|c| !rack::shipped_chains().iter().any(|s| s.id == c.id))
        .collect()
}
/// The person's own chain `id` in `dir`.
pub fn get(dir: &Path, id: &str) -> Option<ChainDocument> {
    if !rack::valid_id(id) || rack::shipped_chains().iter().any(|c| c.id == id) {
        return None;
    }
    let bytes = std::fs::read(dir.join(format!("{id}.json"))).ok()?;
    read(&bytes).ok().filter(|c| c.id == id)
}

/// Two chains are the same chain when they have the same name and units.
fn same(a: &ChainDocument, b: &ChainDocument) -> bool {
    a.name == b.name && a.units == b.units
}
/// `name` cut to the longest a chain name may be.
fn cut(name: &str, room: usize) -> String {
    name.chars().take(room).collect::<String>().trim_end().to_owned()
}

/// Write `bytes` to `path` only when nothing is there (never over a file).
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = dir.join(format!(".{name}.{}.partial", std::process::id()));
    std::fs::write(&temp, bytes)?;
    // A hard link refuses a name that is taken; where links are not
    // supported (exFAT), a rename after checking.
    let placed = match std::fs::hard_link(&temp, path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        Err(_) if std::fs::symlink_metadata(path).is_ok() => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "the name is taken",
        )),
        Err(_) => std::fs::rename(&temp, path),
    };
    let _ = std::fs::remove_file(&temp);
    placed
}

/// Add the chain file `bytes` to the person's chains in `dir` (see the
/// module notes): never over another chain.
pub fn import(bytes: &[u8], dir: &Path) -> Result<Imported, String> {
    let incoming = read(bytes)?;
    let mine = own(dir);
    if let Some(there) = mine.iter().find(|c| same(c, &incoming)) {
        return Ok(Imported {
            id: there.id.clone(),
            name: there.name.clone(),
            existing: true,
        });
    }
    let shipped = rack::shipped_chains();
    let taken_name =
        |name: &str| shipped.iter().chain(mine.iter()).any(|c| c.name == name);
    let mut name = incoming.name.clone();
    if taken_name(&name) {
        name = (2..=MAX_RENAMES + 1)
            .map(|n| {
                let suffix = format!(" {n}");
                format!("{}{suffix}", cut(&incoming.name, MAX_NAME - suffix.len()))
            })
            .find(|n| !taken_name(n))
            .ok_or("You have too many chains with this name already.")?;
    }
    let base = incoming.id.clone();
    let ids = std::iter::once(base.clone()).chain((2..=MAX_RENAMES + 1).map(|n| {
        let suffix = format!("-{n}");
        let room: String = base.chars().take(64 - suffix.len()).collect();
        format!("{}{suffix}", room.trim_end_matches('-'))
    }));
    for id in ids {
        if !rack::valid_id(&id) || shipped.iter().any(|c| c.id == id) {
            continue;
        }
        let path = dir.join(format!("{id}.json"));
        if std::fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        let chain = ChainDocument {
            id: id.clone(),
            name: name.clone(),
            ..incoming.clone()
        };
        match write_new(&path, &file_bytes(&chain)) {
            Ok(()) => {
                return Ok(Imported {
                    id,
                    name,
                    existing: false,
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("The chain couldn't be added to your library ({e}).")),
        }
    }
    Err("You have too many chains with this id already.".into())
}

/// Rename the person's own chain `id` in `dir` to `name`: its id and units
/// stay. Refused for a shipped chain, a name that is empty or too long, and
/// a name another chain has.
pub fn rename(dir: &Path, id: &str, name: &str) -> Result<ChainDocument, String> {
    let mut chain = get(dir, id).ok_or("That chain is no longer in your library.")?;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(format!("A chain's name is 1 to {MAX_NAME} characters."));
    }
    if name == chain.name {
        return Ok(chain);
    }
    let taken = rack::shipped_chains()
        .iter()
        .chain(own(dir).iter())
        .any(|c| c.id != id && c.name == name);
    if taken {
        return Err(format!("You have a chain called “{name}” already. Choose another name."));
    }
    chain.name = name;
    note_instrument::library::write_atomic(&dir.join(format!("{id}.json")), &file_bytes(&chain))
        .map_err(|e| format!("The chain couldn't be renamed ({e})."))?;
    Ok(chain)
}
