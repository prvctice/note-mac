//! Real OS input acceptance, restricted to the separate hard-muted QA process.
use crate::Desktop;
use serde_json::Value;
#[tauri::command]
pub fn desktop_qa_midi(
    state: tauri::State<Desktop>,
    action: String,
    port: u8,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    if !state.qa_auto
        || state.qa_close.as_deref() != Some("midi")
        || !state.handle.snapshot().monitor_locked
    {
        return Err("Native MIDI fixture is disabled.".into());
    }
    state
        .qa_midi
        .lock()
        .map_err(|_| "QA MIDI fixture lock")?
        .command(&action, port, &bytes)
}
