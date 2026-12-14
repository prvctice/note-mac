//! Settings → Skills and a skill's own window (the store is
//! note_core::skills, shared with note-mcp). Every answer is camelCase JSON:
//!
//! - `skills_list` → `[Summary]`: NOTE's own in their order, then Yours by title.
//! - `skill_read {name}` → `Full`: the summary plus `intro`, `steps`, `notes`
//!   (`[{kind: "paragraph" | "bullet" | "heading", text}]`, plain text) and
//!   `path` (Yours' SKILL.md; null for NOTE's own).
//! - `skill_copy {name}` → the copy's `Summary` (`<name>-mine`, “<Title>, my version”).
//! - `skill_remove {name}` → null: one of Yours to the Trash (NOTE's own refuse).
//! - `skill_reveal {name}` → null: Yours' SKILL.md selected in Finder; NOTE's own show nothing.
//! - `skill_import {path}` → the new skill's `Summary`, or a plain sentence why not.
//! - `skills_folder` → Yours' folder (made if missing), as a full path.
//!
//! The list is read from disk on every ask: an edit in a text editor shows at once.
use note_core::skills::{self, Skill};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub name: String,
    pub title: String,
    pub summary: String,
    pub description: String,
    pub say: Option<String>,
    pub icon: String,
    pub built_in: bool,
    /// When an assistant last read it (ms since 1970); None: never.
    pub last_run: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub kind: &'static str,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Full {
    #[serde(flatten)]
    pub summary: Summary,
    pub intro: String,
    pub steps: Vec<String>,
    pub notes: Vec<Note>,
    pub path: Option<String>,
}

pub fn summary(s: &Skill, runs: &BTreeMap<String, u64>) -> Summary {
    Summary {
        name: s.name.clone(),
        title: s.title.clone(),
        summary: s.summary.clone(),
        description: s.description.clone(),
        say: s.say.clone(),
        icon: s.icon.clone(),
        built_in: s.built_in,
        last_run: runs.get(&s.name).copied(),
    }
}
pub fn list(support: &Path) -> Vec<Summary> {
    let runs = skills::runs(support);
    skills::list(support).iter().map(|s| summary(s, &runs)).collect()
}
pub fn read(support: &Path, name: &str) -> Result<Full, String> {
    let s = skills::find(support, name)?;
    let parts = s.sections();
    Ok(Full {
        summary: summary(&s, &skills::runs(support)),
        intro: parts.intro,
        steps: parts.steps,
        notes: parts.notes.into_iter().map(|n| Note { kind: n.kind, text: n.text }).collect(),
        path: s.path().map(|p| p.display().to_string()),
    })
}
fn summary_of(support: &Path, s: Result<Skill, String>) -> Result<Summary, String> {
    s.map(|s| summary(&s, &skills::runs(support)))
}

/// Moves one of Yours to the Trash (`trash_in`: QA's stand-in) and forgets its runs.
pub fn remove(support: &Path, name: &str, trash_in: Option<&Path>) -> Result<(), String> {
    let folder = skills::removable(support, name)?;
    crate::instrument_file::trash(&folder, trash_in)
        .map_err(|_| "macOS couldn't move the skill to the Trash. Nothing was removed.".to_string())?;
    let _ = skills::locked(support, || skills::set_run(support, name, None));
    Ok(())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}
fn support(state: &crate::Desktop) -> PathBuf {
    state.data_dir.clone()
}

#[tauri::command]
pub async fn skills_list(state: tauri::State<'_, crate::Desktop>) -> Result<Vec<Summary>, String> {
    let dir = support(&state);
    blocking(move || Ok(list(&dir))).await
}
#[tauri::command]
pub async fn skill_read(name: String, state: tauri::State<'_, crate::Desktop>) -> Result<Full, String> {
    let dir = support(&state);
    blocking(move || read(&dir, &name)).await
}
#[tauri::command]
pub async fn skill_copy(name: String, state: tauri::State<'_, crate::Desktop>) -> Result<Summary, String> {
    let dir = support(&state);
    blocking(move || summary_of(&dir, skills::copy(&dir, &name))).await
}
#[tauri::command]
pub async fn skill_remove(name: String, state: tauri::State<'_, crate::Desktop>) -> Result<(), String> {
    let dir = support(&state);
    blocking(move || remove(&dir, &name, crate::instrument_file::qa_trash().as_deref())).await
}
#[tauri::command]
pub async fn skill_reveal(name: String, state: tauri::State<'_, crate::Desktop>) -> Result<(), String> {
    let dir = support(&state);
    blocking(move || match skills::find(&dir, &name)?.path() {
        Some(path) => crate::settings::show(&path, "Finder couldn't show that skill."),
        None => Ok(()),
    })
    .await
}
#[tauri::command]
pub async fn skill_import(path: String, state: tauri::State<'_, crate::Desktop>) -> Result<Summary, String> {
    let dir = support(&state);
    blocking(move || summary_of(&dir, skills::import(&dir, Path::new(&path)))).await
}
/// What Add… → Choose a file… imports: a lone `.md` is itself; a chosen `SKILL.md` is its folder (the open panel takes
/// files, so a skill folder is added by choosing the SKILL.md inside it, and anything beside it comes along).
pub fn chosen_source(path: &Path) -> PathBuf {
    let named = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"));
    match path.parent() {
        Some(dir) if named && dir.file_name().is_some() => dir.to_path_buf(),
        _ => path.to_path_buf(),
    }
}
/// Settings → Skills → Add… → Choose a file…: the system's open panel over the window that asked (Markdown files;
/// a skill folder by its SKILL.md), then the import. None: cancelled.
#[tauri::command]
pub async fn skill_choose(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    state: tauri::State<'_, crate::Desktop>,
) -> Result<Option<Summary>, String> {
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = app.dialog().file().set_title("Add a skill").add_filter("Skill", &["md"]);
    if let Some(window) = app.get_webview_window(webview.label()) {
        dialog = dialog.set_parent(&window);
    }
    let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
        .await
        .map_err(|e| e.to_string())?
        .map(|f| f.into_path().map_err(|e| e.to_string()))
        .transpose()?;
    let Some(path) = chosen else { return Ok(None) };
    let dir = support(&state);
    let source = chosen_source(&path);
    blocking(move || summary_of(&dir, skills::import(&dir, &source)).map(Some)).await
}
#[tauri::command]
pub async fn skills_folder(state: tauri::State<'_, crate::Desktop>) -> Result<String, String> {
    let dir = support(&state);
    blocking(move || skills::ensure_folder(&dir).map(|p| p.display().to_string())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_pages_get_the_contract_shapes() {
        let support = std::env::temp_dir().join(format!("note-desktop skills {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&support);
        let all = list(&support);
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["drums-from-a-song", "make-an-instrument", "instrument-from-a-record", "master-my-song", "edit-my-arrangement"]);
        assert_eq!(
            serde_json::to_value(&all[0]).unwrap(),
            json!({"name": "drums-from-a-song", "title": "Build a drum groove", "summary": "Hear the rhythm and sketch it on your kit",
                   "description": all[0].description, "say": "Build a groove with my kit", "icon": "drums",
                   "builtIn": true, "lastRun": null})
        );
        assert_eq!(all[1].title, "Describe a sound");
        assert_eq!(all[2].title, "Build an instrument");
        skills::locked(&support, || skills::set_run(&support, "drums-from-a-song", Some(42))).unwrap();
        let full = serde_json::to_value(read(&support, "drums-from-a-song").unwrap()).unwrap();
        assert_eq!(full["lastRun"], 42);
        assert_eq!(full["path"], json!(null));
        assert_eq!(full["steps"].as_array().unwrap().len(), 5);
        assert!(full["intro"].as_str().unwrap().starts_with("Use a recording as a rhythm guide."));
        assert_eq!(full["notes"][0], json!({"kind": "heading", "text": "Notes for the assistant"}));
        // A copy is one of Yours, with a file; removing it takes it to the (stand-in) Trash.
        let copy = summary_of(&support, skills::copy(&support, "master-my-song")).unwrap();
        assert_eq!((copy.name.as_str(), copy.title.as_str(), copy.built_in), ("master-my-song-mine", "Master my song, my version", false));
        assert!(read(&support, &copy.name).unwrap().path.unwrap().ends_with("Skills/master-my-song-mine/SKILL.md"));
        assert!(remove(&support, "master-my-song", Some(&support.join("trash"))).is_err());
        remove(&support, &copy.name, Some(&support.join("trash"))).unwrap();
        assert!(support.join("trash/master-my-song-mine/SKILL.md").is_file());
        assert_eq!(list(&support).len(), 5);
        // Choose a file…: a SKILL.md stands for its folder; any other .md is itself.
        assert_eq!(chosen_source(Path::new("/a/tape/SKILL.md")), Path::new("/a/tape"));
        assert_eq!(chosen_source(Path::new("/a/tape/skill.md")), Path::new("/a/tape"));
        assert_eq!(chosen_source(Path::new("/a/tape.md")), Path::new("/a/tape.md"));
        std::fs::remove_dir_all(&support).unwrap();
    }
}
