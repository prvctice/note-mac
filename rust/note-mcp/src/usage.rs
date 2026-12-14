//! The proof an assistant really reached NOTE: each `initialize` records
//! the client's name (`clientInfo.name`) and the time in the app's own
//! support folder, where Settings → Assistant reads it back ("Last used:
//! Claude Code, today 13:05"). Only that one small file; nothing else.
//!
//! The file (`assistant-used.json`, read by src-tauri/src/assistant.rs):
//! `{"client": "claude-code", "version": "2.1.0", "at": <ms since 1970>,
//!   "skill": {"name": "drums-from-a-song", "title": "Build a drum groove", "at": <ms>}}`.
//! `skill` is the latest skill an assistant read (`get_skill` or the skill's
//! MCP prompt); each skill's own last run is in `skill-runs.json` beside it
//! (note_core::skills). Both are written under the skills' lock, so two
//! assistants at once never lose each other's record.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The record's file name in the support folder.
pub const FILE: &str = "assistant-used.json";
/// Names the app's data folder, as the app reads it (QA and tests set it;
/// an assistant launching the server does not).
pub const ENV_SUPPORT: &str = "NOTE_DESKTOP_DATA_DIR";
/// The longest client name or version kept.
const MOST: usize = 80;

/// The app's support folder: `$NOTE_DESKTOP_DATA_DIR`, else
/// `~/Library/Application Support/NOTE`; None without a home.
pub fn support_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(ENV_SUPPORT).filter(|d| !d.is_empty()) {
        return Some(dir.into());
    }
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|home| PathBuf::from(home).join("Library/Application Support/NOTE"))
}

/// A client's word as it is kept: printable, trimmed, at most 80 characters.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MOST)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The record for an `initialize`'s params at `at` (ms since 1970).
pub fn record(params: &Value, at: u64) -> Value {
    let info = &params["clientInfo"];
    let client = info["name"].as_str().map(clean).filter(|n| !n.is_empty());
    let version = info["version"].as_str().map(clean).filter(|v| !v.is_empty());
    json!({"client": client.unwrap_or_else(|| "an unnamed assistant".into()), "version": version, "at": at})
}

/// Writes the record into `dir` (made if missing): a temporary file, then
/// one rename, so the app never reads half of it.
pub fn write(dir: &Path, record: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join(FILE);
    let temp = dir.join(format!(".{FILE}.{}", std::process::id()));
    std::fs::write(&temp, format!("{record}\n"))?;
    std::fs::rename(&temp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// Now, in ms since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The record in `dir`, if it reads.
fn read(dir: &Path) -> Option<Value> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(FILE)).ok()?)
        .ok()
        .filter(Value::is_object)
}

/// Records an `initialize` in `dir`, keeping the latest skill run.
pub fn note_in(dir: &Path, params: &Value, at: u64) -> std::io::Result<()> {
    note_core::skills::locked(dir, || {
        let mut fresh = record(params, at);
        if let Some(skill) = read(dir).and_then(|old| old.get("skill").cloned()) {
            fresh["skill"] = skill;
        }
        write(dir, &fresh)
    })
}

/// Records that an assistant read `name` (titled `title`) at `at`: the
/// skill's last run, and the latest skill on the record.
pub fn note_skill_in(dir: &Path, name: &str, title: &str, at: u64) -> std::io::Result<()> {
    note_core::skills::locked(dir, || {
        note_core::skills::set_run(dir, name, Some(at))?;
        let mut used = read(dir).unwrap_or_else(|| json!({"client": "an unnamed assistant", "version": null, "at": at}));
        used["skill"] = json!({"name": name, "title": title, "at": at});
        write(dir, &used)
    })
}

/// Records an `initialize` in the support folder. Never fails the server:
/// a folder it cannot write only loses the proof.
pub fn note(params: &Value) {
    let Some(dir) = support_dir() else { return };
    if let Err(e) = note_in(&dir, params, now()) {
        eprintln!("note-mcp: could not record this assistant in {}: {e}", dir.display());
    }
}

/// Records a skill's run in the support folder (never fails the call).
pub fn note_skill(name: &str, title: &str) {
    let Some(dir) = support_dir() else { return };
    if let Err(e) = note_skill_in(&dir, name, title, now()) {
        eprintln!("note-mcp: could not record the skill's run in {}: {e}", dir.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_keeps_the_clients_name_and_the_time() {
        let r = record(&json!({"clientInfo": {"name": "claude-code", "version": "2.1.292"}}), 1_731_590_000_000);
        assert_eq!(r, json!({"client": "claude-code", "version": "2.1.292", "at": 1_731_590_000_000u64}));
        // No clientInfo (a client that skips it): still a record.
        assert_eq!(record(&json!({}), 5), json!({"client": "an unnamed assistant", "version": null, "at": 5}));
        // Control characters go; a long name is cut to 80.
        let long = "x".repeat(200);
        let r = record(&json!({"clientInfo": {"name": format!("bad\nname\u{7}{long}")}}), 1);
        let name = r["client"].as_str().unwrap();
        assert!(name.starts_with("badname") && name.chars().count() == 80, "{name}");
    }

    #[test]
    fn it_is_written_whole_into_a_folder_with_a_space() {
        let dir = std::env::temp_dir().join(format!("note-mcp usage {}", std::process::id())).join("Application Support/NOTE");
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir, &json!({"client": "claude-ai", "version": "1", "at": 7})).unwrap();
        write(&dir, &json!({"client": "cursor", "version": null, "at": 9})).unwrap();
        let read: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(read, json!({"client": "cursor", "version": null, "at": 9}), "the latest record replaces the last");
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from(FILE)], "no temporary file left");
        std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_skill_run_is_kept_across_the_next_initialize() {
        let dir = std::env::temp_dir().join(format!("note-mcp usage skill {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        note_in(&dir, &json!({"clientInfo": {"name": "claude-code"}}), 10).unwrap();
        note_skill_in(&dir, "master-my-song", "Master my song", 20).unwrap();
        note_in(&dir, &json!({"clientInfo": {"name": "codex"}}), 30).unwrap();
        let used = read(&dir).unwrap();
        assert_eq!(used["client"], "codex");
        assert_eq!(used["at"], 30);
        assert_eq!(used["skill"], json!({"name": "master-my-song", "title": "Master my song", "at": 20}));
        assert_eq!(note_core::skills::runs(&dir).get("master-my-song"), Some(&20));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
