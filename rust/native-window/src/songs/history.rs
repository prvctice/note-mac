//! Per-song snapshots. Only the storage worker writes history. It publishes a
//! separate, fully synced document *before* replacing current-loop.json. A
//! crash or a failed replacement leaves a pending version the Library can
//! recover without guessing which edit the musician wanted. Neither pruning
//! nor restoring moves or removes any audio files.
use super::*;
use crate::persistence::{loop_file_lock, FILE_NAME, MAX_FILE_BYTES};
use std::collections::{BTreeMap, BTreeSet};

const HISTORY: &str = "history";
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const RECENT: usize = 6;
const BUCKETS: [(u64, usize); 3] = [(60_000, 8), (3_600_000, 6), (86_400_000, 4)];

/// The index is published by atomic rename. Read it under the same lock as
/// the file replacement. A swap's first save belongs to its loaded target,
/// never to the entry that is still marked current in the open journal.
fn owner(dir: &Path) -> Result<Option<String>, String> {
    let Some(raw) = read_json(&dir.join(DIR).join(INDEX), MAX_INDEX_BYTES)? else {
        return Ok(None); // standalone host, no Library
    };
    let index = Index::read(&raw)?;
    Ok(match index.opening {
        None => Some(index.current),
        Some(o) if o.phase == Some(OpenPhase::Loaded) => Some(o.to),
        // A failed index write can leave the active owner ambiguous. The
        // song open journal, rather than history, protects this transition.
        Some(_) => None,
    })
}

fn directory(dir: &Path, id: &str, create: bool) -> Result<Option<PathBuf>, String> {
    if !valid_id(id) {
        return Err("Invalid song id.".into());
    }
    let mut path = dir.to_owned();
    for part in [DIR, HISTORY, id] {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => (),
            Ok(_) => return Err("The version history folder is not a regular folder.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !create {
                    return Ok(None);
                }
                fs::create_dir(&path).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Some(path))
}

#[derive(Clone, Debug)]
pub(crate) struct Version {
    path: PathBuf,
    // A per-song monotonic millisecond id. The UI returns this token, never
    // a path or a list position that could change on the next autosave.
    stamp: u64,
    size: u64,
    pending: bool,
}

impl Version {
    fn token(&self) -> String {
        self.stamp.to_string()
    }
    fn matches(&self, bytes: &[u8]) -> bool {
        self.size <= MAX_FILE_BYTES
            && fs::read(&self.path).is_ok_and(|other| same_music(&other, bytes))
    }
    /// A crash after the main rename and before this rename is harmless:
    /// history hides the duplicate of the current document.
    pub(crate) fn published(self) -> Result<(), String> {
        if self.pending {
            fs::rename(&self.path, self.path.with_extension("json")).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Ignore the writer's trailing save timestamp, without deserializing all
/// the notes again on each fader change. Any unfamiliar encoding is compared
/// byte for byte so an ambiguous version is kept.
fn same_music(a: &[u8], b: &[u8]) -> bool {
    fn body(bytes: &[u8]) -> &[u8] {
        let Some(end) = bytes.strip_suffix(b"}") else {
            return bytes;
        };
        let n = end.iter().rev().take_while(|b| b.is_ascii_digit()).count();
        if n == 0 {
            return bytes;
        }
        end[..end.len() - n]
            .strip_suffix(br#","savedAt":"#)
            .unwrap_or(bytes)
    }
    body(a) == body(b)
}

/// Ignore temporary files, links and unknown files. Never treat a caller's
/// string as a filename, including when restoring.
fn scan(folder: &Path) -> Result<Vec<Version>, String> {
    let mut entries = vec![];
    for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let pending = match path.extension().and_then(|s| s.to_str()) {
            Some("json") => false,
            Some("pending") => true,
            _ => continue,
        };
        let Some(stamp) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("v-"))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        if stamp > 8_640_000_000_000_000
            || path.file_stem().unwrap() != format!("v-{stamp}").as_str()
        {
            continue;
        }
        let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if metadata.is_file() {
            entries.push(Version {
                path,
                stamp,
                size: metadata.len(),
                pending,
            });
        }
    }
    entries.sort_unstable_by_key(|v| std::cmp::Reverse(v.stamp));
    Ok(entries)
}

fn append(
    folder: &Path,
    entries: &mut Vec<Version>,
    bytes: &[u8],
    at: u64,
    pending: bool,
) -> Result<(), String> {
    let stamp = entries.first().map_or(at, |v| at.max(v.stamp + 1));
    let ext = if pending { "pending" } else { "json" };
    let path = folder.join(format!("v-{stamp}.{ext}"));
    if regular(&path)? || regular(&path.with_extension("json"))? {
        return Err("A saved version already exists at that time.".into());
    }
    write_atomic(&path, bytes)?;
    // Sync the new directory entry before the autosave replaces its target.
    if let Ok(file) = File::open(folder) {
        let _ = file.sync_all();
    }
    entries.insert(
        0,
        Version {
            path,
            stamp,
            size: bytes.len() as u64,
            pending,
        },
    );
    Ok(())
}

/// Keep six close edits and spread the remaining slots across progressively
/// older minutes, hours and days. Limit to 24 documents and 64 MiB per song.
fn retained(entries: &[Version]) -> Vec<bool> {
    let mut keep: Vec<_> = (0..entries.len()).map(|i| i < RECENT).collect();
    for (width, limit) in BUCKETS {
        // Prefer the earliest document in a time period. A long run of
        // knob changes should not push out the starting point immediately.
        let mut first = BTreeMap::new();
        for (i, entry) in entries.iter().enumerate().skip(RECENT) {
            if !keep[i] {
                first.insert(entry.stamp / width, i);
            }
        }
        for &i in first.values().rev().take(limit) {
            keep[i] = true;
        }
    }
    let mut bytes = 0;
    for (entry, keep) in entries.iter().zip(&mut keep) {
        *keep &= entry.size <= MAX_BYTES - bytes;
        if *keep {
            bytes += entry.size;
        }
    }
    keep
}

fn prune(entries: &[Version]) -> Result<(), String> {
    for (entry, keep) in entries.iter().zip(retained(entries)) {
        if !keep {
            fs::remove_file(&entry.path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Called under loop_file_lock. The first edit after an upgrade also
/// snapshots the exact pre-upgrade document, including its original mix.
pub(crate) fn checkpoint(dir: &Path, next: Option<&[u8]>) -> Result<Option<Version>, String> {
    let Some(id) = owner(dir)? else {
        return Ok(None);
    };
    let current = dir.join(FILE_NAME);
    let prior = if regular(&current)? {
        current
    } else {
        // On opening another song its saved file is still in place.
        dir.join(DIR).join(format!("{id}.json"))
    };
    let previous = regular(&prior)?;
    if !previous && next.is_none() {
        return Ok(None);
    }
    let folder = directory(dir, &id, true)?.unwrap();
    let mut entries = scan(&folder)?;
    if previous {
        let metadata = fs::metadata(&prior).map_err(|e| e.to_string())?;
        if metadata.len() > MAX_FILE_BYTES {
            return Err("The last version is too large.".into());
        }
        let bytes = fs::read(&prior).map_err(|e| e.to_string())?;
        if !entries
            .iter()
            .find(|v| !v.pending)
            .is_some_and(|v| v.matches(&bytes))
        {
            let time = ms(metadata.modified()).unwrap_or_else(now_ms).min(now_ms());
            append(&folder, &mut entries, &bytes, time, false)?;
        }
    }
    if let Some(bytes) = next {
        if !entries.first().is_some_and(|v| v.matches(bytes)) {
            append(&folder, &mut entries, bytes, now_ms(), true)?;
        }
    }
    prune(&entries)?;
    Ok(entries
        .into_iter()
        .next()
        .filter(|v| next.is_some() && v.pending))
}

/// The recovery copy of a pass still being recorded: a pending version of
/// its own, so an interruption offers it exactly as it offers an unfinished
/// save. `bytes` replaces the copy this session wrote before (`last`); none
/// removes it, once the pass is over and its song is saved. The song's own
/// file is never touched.
pub(crate) fn running_pass(
    dir: &Path,
    last: Option<&Path>,
    bytes: Option<&[u8]>,
) -> Result<Option<PathBuf>, String> {
    let _lock = loop_file_lock();
    let mut made = None;
    if let Some(bytes) = bytes {
        let Some(id) = owner(dir)? else {
            return Ok(None);
        };
        let folder = directory(dir, &id, true)?.unwrap();
        let mut entries = scan(&folder)?;
        append(&folder, &mut entries, bytes, now_ms(), true)?;
        made = entries.into_iter().next().map(|v| v.path);
    }
    if let Some(last) = last {
        if regular(last)? {
            fs::remove_file(last).map_err(|e| e.to_string())?;
        }
    }
    Ok(made)
}

pub(crate) fn interrupted(dir: &Path) -> bool {
    let _lock = loop_file_lock();
    let Ok(Some(id)) = owner(dir) else {
        return false;
    };
    let Ok(Some(folder)) = directory(dir, &id, false) else {
        return false;
    };
    let Ok(entries) = scan(&folder) else {
        return false;
    };
    let Some(v) = entries.first().filter(|v| v.pending) else {
        return false;
    };
    let path = dir.join(FILE_NAME);
    !(regular(&path) == Ok(true)
        && fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_FILE_BYTES)
        && fs::read(path).is_ok_and(|b| v.matches(&b)))
}

/// Song `id`'s history folder, if it has one.
pub(super) fn folder(dir: &Path, id: &str) -> Option<PathBuf> {
    directory(dir, id, false).ok().flatten()
}

/// The song whose history holds this very music, the most recent first: how a
/// rebuilt list knows which song the autosave is (songs.rs `rebuild`).
pub(super) fn song_with(dir: &Path, bytes: &[u8], may: impl Fn(&str) -> bool) -> Option<String> {
    let folders = fs::read_dir(dir.join(DIR).join(HISTORY)).ok()?;
    folders
        .flatten()
        .filter_map(|folder| {
            let id = folder.file_name().to_str()?.to_owned();
            if !valid_id(&id) || !may(&id) {
                return None;
            }
            let newest = scan(&directory(dir, &id, false).ok()??)
                .ok()?
                .into_iter()
                .find(|v| v.matches(bytes))?
                .stamp;
            Some((newest, id))
        })
        .max()
        .map(|(_, id)| id)
}

fn missing_audio(dir: &Path, doc: &Value) -> usize {
    let audio = dir.join("audio");
    let mut missing = BTreeSet::new();
    for layer in doc["layers"].as_array().into_iter().flatten() {
        if let Some(id) = layer["audio"]["id"]
            .as_str()
            .filter(|id| note_core::loop_format::valid_audio_id(id))
        {
            let path = audio.join(format!("{id}.wav"));
            if !path.is_file() {
                missing.insert(path);
            }
        }
    }
    for sample in doc["drums"]["samples"].as_array().into_iter().flatten() {
        if let Some(hash) = sample["hash"]
            .as_str()
            .filter(|s| note_core::drum_machine::valid_sample_hash(s))
        {
            let path = audio
                .join(note_native_audio::drum_sample::SAMPLES_DIR)
                .join(format!("{hash}.wav"));
            if !path.is_file() {
                missing.insert(path);
            }
        }
    }
    missing.len()
}

impl Songs {
    fn versions(&self, id: &str) -> Result<Vec<Version>, String> {
        if self.opening() || !self.known(id) {
            return Err("That song is unavailable. Refresh the Library and try again.".into());
        }
        let Some(folder) = directory(&self.dir, id, false)? else {
            return Ok(vec![]);
        };
        scan(&folder)
    }

    /// Listing and selection run on the desktop's file worker. Exclude the
    /// current save, but keep unfinished saves and versions before Clear.
    pub fn version_history(&self, id: &str) -> Result<Vec<Value>, String> {
        let _lock = loop_file_lock();
        let mut entries = self.versions(id)?;
        let path = if id == self.current() {
            self.loop_file()
        } else {
            self.song_file(id)
        };
        if regular(&path)? && fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_FILE_BYTES) {
            let current = fs::read(path).map_err(|e| e.to_string())?;
            if let Some(i) = entries.iter().position(|v| v.matches(&current)) {
                entries.remove(i);
            }
        }
        Ok(entries
            .into_iter()
            .map(|v| {
                json!({
                    "id": v.token(), "savedAt": v.stamp, "recovered": v.pending,
                })
            })
            .collect())
    }

    /// Never load over the open song, even if it has newer, unsaved edits.
    /// The new entry uses the original take ids and retains missing references.
    pub fn restore_version(
        &mut self,
        id: &str,
        display: &str,
        token: &str,
    ) -> Result<(String, usize), String> {
        let name = self.copy_name(id, display, "restored")?;
        let doc = {
            let _lock = loop_file_lock();
            let v = self
                .versions(id)?
                .into_iter()
                .find(|v| v.token() == token)
                .ok_or("That version is no longer available. Reopen Version history.")?;
            if v.size > MAX_FILE_BYTES {
                return Err("That saved version is too large.".into());
            }
            read_json(&v.path, MAX_FILE_BYTES)?.ok_or("This version could not be read.")?
        };
        let missing = missing_audio(&self.dir, &doc);
        self.adopt(&doc, Some(&name)).map(|new| (new, missing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_is_bounded_even_after_a_burst_or_a_large_song() {
        let mut entries = (0..300)
            .rev()
            .map(|stamp| Version {
                path: PathBuf::new(),
                stamp,
                size: 100,
                pending: false,
            })
            .collect::<Vec<_>>();
        let mask = retained(&entries);
        assert!(mask.iter().take(6).all(|&k| k));
        assert!(mask.last().unwrap(), "retain the original too");
        assert!(mask.iter().filter(|&&k| k).count() <= 24);
        for entry in &mut entries {
            entry.stamp *= 86_400_000;
        }
        assert_eq!(retained(&entries).iter().filter(|&&k| k).count(), 24);
        for entry in &mut entries {
            entry.size = MAX_FILE_BYTES;
        }
        let mask = retained(&entries);
        assert!(mask[0]);
        assert_eq!(mask.iter().filter(|&&k| k).count(), 4);
    }

    #[test]
    fn timestamp_changes_alone_do_not_fill_the_history() {
        assert!(same_music(
            br#"{"music":1,"savedAt":12}"#,
            br#"{"music":1,"savedAt":1512}"#
        ));
        assert!(!same_music(
            br#"{"music":1,"savedAt":12}"#,
            br#"{"music":2,"savedAt":12}"#
        ));
    }
}
