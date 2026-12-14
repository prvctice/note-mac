//! Isolated packaged-app tests. Never available to a normal session.
use crate::{closing, Desktop};
use serde_json::{json, Value};
use tauri::Manager;
fn enabled(state: &Desktop) -> Result<(), String> {
    if state.qa_auto && state.qa_close.is_some() {
        Ok(())
    } else {
        Err("Close QA is disabled.".into())
    }
}
#[tauri::command]
pub fn desktop_qa_close(
    app: tauri::AppHandle,
    state: tauri::State<Desktop>,
    action: String,
) -> Result<Value, String> {
    enabled(&state)?;
    match action.as_str() {
        "close" => {
            app.get_webview_window("main")
                .ok_or("QA window missing")?
                .close()
                .map_err(|e| e.to_string())?;
        }
        "quit" => closing::request(&app, note_native_audio::lifecycle::Intent::Quit),
        "status" => {}
        choice => closing::decide(&app, choice)?,
    }
    Ok(json!({"phase":state.closing.phase(),"nativeError":state.handle.snapshot().error}))
}
#[tauri::command]
pub fn desktop_qa_storage_fault(state: tauri::State<Desktop>, blocked: bool) -> Result<(), String> {
    enabled(&state)?;
    let qa = state
        .qa_dir
        .as_ref()
        .ok_or("QA directory missing")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let dir = state.data_dir.canonicalize().map_err(|e| e.to_string())?;
    if !dir.starts_with(&qa) {
        return Err("Fault injection requires data inside this QA directory.".into());
    }
    let live = dir.join("current-loop.json");
    let backup = dir.join("qa-preserved-current-loop.json");
    if blocked {
        if backup.exists() || !live.is_file() {
            return Err("A regular QA loop file is required.".into());
        }
        std::fs::rename(&live, &backup).map_err(|e| e.to_string())?;
        if let Err(error) = std::fs::create_dir(&live) {
            let _ = std::fs::rename(&backup, &live);
            return Err(error.to_string());
        }
    } else {
        if !backup.is_file() {
            return Err("No QA storage fault is active.".into());
        }
        std::fs::remove_dir(&live).map_err(|e| e.to_string())?;
        std::fs::rename(&backup, &live).map_err(|e| e.to_string())?;
    }
    Ok(())
}
