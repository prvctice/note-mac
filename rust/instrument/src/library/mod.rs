//! The desktop library folder, as one contract every producer and the app
//! share (capture plan, decision 7). Three writers fill it (the capture
//! fitter, the MCP server and hand edits); one reader plays it (the app's
//! loader). Each of them calls the same functions here, so "can the app
//! play this folder" has one answer:
//!
//! ```text
//! <root>/instruments/<id>/definition.json      note.instrument/1; its id is the folder's name
//!                        /samples/*.wav         file zones (mono or stereo, any rate)
//!                        /capture.json          optional capture report
//!                        /attitude.json         optional note.character/1 (replaces the field)
//!                        /environment.json      optional note.character/1
//!                        /<impulses>.wav        impulse files the chain names by path
//! <root>/characters/<id>.json                   standalone note.character/1 documents
//! ```
//!
//! - **Names** ([`plain_path`]): every path a definition or character
//!   names in a folder is [`PLAIN_PATH_RULE`]. The format refuses any other
//!   (zone files and impulse paths alike), and the schema says the same.
//! - **Hidden names** ([`hidden_file`], [`hidden_dir`]): readers skip dot
//!   names and a writer's temporary files, so an atomic writer's temporary
//!   file is never read.
//! - **Links**: the library root, `instruments/`, `characters/` and each
//!   `instruments/<id>/` may be symbolic links (a library, or one big
//!   instrument, kept on an external drive); they are followed for reading
//!   and writing. Inside an instrument folder links are not followed: its
//!   files and subfolders are real ones ([`folder_file`]).
//! - **Depth**: a path has at most [`MAX_PATH_PARTS`] parts, and the
//!   watchers walk exactly that deep ([`walk`]).
//! - **Writes** ([`write_atomic`]): a temporary hidden file, synced, then
//!   renamed over the target; recordings first, `definition.json` last.
//! - **Playable** ([`check`], [`check_folder`]): the rules the app plays
//!   by, with the file and JSON path of every problem.
pub mod aiff;
pub mod wav;

mod check;
pub use check::{
    check, check_character, check_folder, read_json, Candidate, Disk, Files, Issue, Limits, Memory,
    Playable, Problem, Rejection,
};

use crate::chain::Field;
use std::path::{Component, Path, PathBuf};

pub const INSTRUMENTS: &str = "instruments";
pub const CHARACTERS: &str = "characters";
/// The definition file every instrument folder holds.
pub const DEFINITION: &str = "definition.json";
/// The optional capture report the fitter writes beside it.
pub const CAPTURE: &str = "capture.json";
/// The optional characters that replace the definition's own fields.
pub const ATTITUDE: &str = "attitude.json";
pub const ENVIRONMENT: &str = "environment.json";
/// Largest JSON document read (definition, capture report or character).
pub const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;
/// Largest WAV file read (a zone or an impulse response).
pub const MAX_WAV_BYTES: u64 = 512 * 1024 * 1024;
/// Longest path a definition names in its folder.
pub const MAX_PATH: usize = 200;
/// Most parts (folders and the file) such a path has.
pub const MAX_PATH_PARTS: usize = 4;
/// Most files walked in one instrument folder.
pub const MAX_FILES: usize = 4096;
/// The highest engine rate an instrument is held to: its recordings must
/// fit the frame limit and the memory budget converted to this rate, so an
/// instrument that is playable is playable on every device up to it. (A
/// device running faster still converts to its own rate and is held to
/// that.)
pub const WORST_CASE_RATE: u32 = 96_000;
/// Recording memory one library instrument may hold at the engine rate
/// (32-bit float per channel): 384 MiB, about 17 minutes of stereo at
/// 48 kHz or 8.7 minutes at 96 kHz.
pub const INSTRUMENT_BYTES: usize = 384 * 1024 * 1024;
/// Longest character id base: `<base>-environment` stays a valid id.
pub const MAX_CHARACTER_BASE: usize = 64 - "-environment".len();

/// [`plain_wav_path`] as a JSON Schema pattern (with `maxLength`
/// [`MAX_PATH`]): the zone file and impulse path patterns of both schemas.
pub const PATH_PATTERN: &str =
    "^([A-Za-z0-9_-][A-Za-z0-9._-]*/){0,3}[A-Za-z0-9_-][A-Za-z0-9._-]*\\.[wW][aA][vV]$";

/// The rule, in words, for messages and documentation.
pub const PLAIN_PATH_RULE: &str = "a relative path in the instrument's folder: plain names of \
     a-z, A-Z, 0-9, '.', '_' and '-' (not starting with '.') joined by '/', at most 4 parts and \
     200 characters";

/// One part of a plain path: `[A-Za-z0-9._-]+`, not starting with `.` (so
/// never `.`, `..` or a hidden name).
pub fn plain_name(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}
/// A path a definition may name in its folder ([`PLAIN_PATH_RULE`]).
pub fn plain_path(path: &str) -> bool {
    path.len() <= MAX_PATH
        && path.split('/').count() <= MAX_PATH_PARTS
        && path.split('/').all(plain_name)
}
/// [`plain_path`] naming a `.wav` file.
pub fn plain_wav_path(path: &str) -> bool {
    plain_path(path) && path.to_ascii_lowercase().ends_with(".wav")
}

/// File names readers skip: dot files (AppleDouble `._x`, `.DS_Store`, a
/// writer's temporary file) and editor or writer leftovers.
pub fn hidden_file(name: &str) -> bool {
    name.starts_with('.') || name.ends_with('~') || name.ends_with(".tmp")
}
/// Folder names readers skip: dot folders (a writer's staging or trash).
pub fn hidden_dir(name: &str) -> bool {
    name.starts_with('.')
}

/// The folder character file a field reads from.
pub fn field_file(field: Field) -> &'static str {
    match field {
        Field::Attitude => ATTITUDE,
        Field::Environment => ENVIRONMENT,
    }
}
/// The id of the character a capture named `base` saves for `field`:
/// `<base>-attitude` / `<base>-environment`, the base cut to
/// [`MAX_CHARACTER_BASE`] so the id stays valid.
pub fn character_id(base: &str, field: Field) -> String {
    let base: String = base.chars().take(MAX_CHARACTER_BASE).collect();
    format!("{base}-{}", field.name())
}

/// `folder/rel` when every part of `rel` below `folder` is real (not a
/// symbolic link) and plain: the library's link rule inside an instrument
/// folder.
pub fn folder_file(folder: &Path, rel: &str) -> Result<PathBuf, String> {
    if !plain_path(rel) {
        return Err(format!("is not {PLAIN_PATH_RULE}"));
    }
    let mut path = folder.to_path_buf();
    for part in Path::new(rel).components() {
        let Component::Normal(name) = part else {
            return Err(format!("is not {PLAIN_PATH_RULE}"));
        };
        path.push(name);
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(
                "is a symbolic link; files inside an instrument folder must be real files \
                 (link the whole instrument folder instead)"
                    .into(),
            );
        }
    }
    Ok(path)
}

/// One file found in a folder walk.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    /// The relative path (`samples/c4.wav`).
    pub path: String,
    pub bytes: u64,
    /// Modification time, nanoseconds since the epoch (0 if unknown).
    pub modified: u128,
}
/// The files of an instrument folder as every reader sees them: hidden
/// names skipped, links not followed, at most [`MAX_PATH_PARTS`] deep and
/// [`MAX_FILES`] files, sorted.
pub fn walk(dir: &Path) -> Vec<Found> {
    fn go(dir: &Path, prefix: &str, parts: usize, out: &mut Vec<Found>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if out.len() >= MAX_FILES {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            let path = format!("{prefix}{name}");
            if meta.is_dir() {
                if !hidden_dir(&name) && parts < MAX_PATH_PARTS {
                    go(&entry.path(), &format!("{path}/"), parts + 1, out);
                }
            } else if meta.is_file() && !hidden_file(&name) {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push(Found {
                    path,
                    bytes: meta.len(),
                    modified,
                });
            }
        }
    }
    let mut out = Vec::new();
    go(dir, "", 1, &mut out);
    out.sort();
    out
}

/// The instrument folders of `instruments` (links followed), hidden names
/// skipped, sorted, at most 256.
pub fn instrument_folders(instruments: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(instruments) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(name, path)| !hidden_dir(name) && path.is_dir())
        .collect();
    out.sort();
    out.truncate(256);
    out
}

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// A name unique to this process and call (`<pid>-<n>`).
pub fn unique() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

/// Write `bytes` to `path` atomically: a hidden temporary file beside it,
/// synced, then renamed over it, so a reader sees the old file or the new
/// one, never part of one. The parent folder must exist.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| std::io::Error::other("a file name is needed"))?;
    let temp = parent.join(format!(".{name}.note-{}.tmp", unique()));
    let result = (|| {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Move `from` over `to` by rename; across volumes (an instrument folder
/// linked to another drive), by an atomic copy beside `to` and a removal.
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            let bytes = std::fs::read(from)?;
            write_atomic(to, &bytes)?;
            std::fs::remove_file(from)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_plain_name_rule() {
        for good in [
            "samples/45-1.wav",
            "a.wav",
            "x/y/z/f.WAV",
            "room-ir.wav",
            "a..b.wav",
        ] {
            assert!(plain_wav_path(good), "{good}");
        }
        for bad in [
            "../x.wav",
            "./x.wav",
            "samples/../x.wav",
            "/abs.wav",
            "samples//x.wav",
            ".hidden.wav",
            "samples/.x.wav",
            "with space.wav",
            "ünï.wav",
            "a\\b.wav",
            "a/b/c/d/e.wav",
            "x.aiff",
            "",
        ] {
            assert!(!plain_wav_path(bad), "{bad}");
        }
        assert!(!plain_wav_path(&format!("{}.wav", "a".repeat(197))));
        assert!(plain_wav_path(&format!("{}.wav", "a".repeat(196))));
        assert_eq!(
            character_id(&"a".repeat(64), Field::Environment).len(),
            64,
            "a capture's character ids stay valid"
        );
        assert!(crate::set::valid_id(&character_id(
            &"b".repeat(60),
            Field::Attitude
        )));
    }
}
