//! Convert immutable native receipts on an ordinary IPC worker. No later poll
//! can change which preferences or document were captured.
use note_desktop_protocol as wire;
use note_native_window::session::{CapturedLoop, CapturedMusic};
pub fn arrangement(captured: CapturedLoop) -> Result<wire::LoopCapture, String> {
    let view = captured.arrangement;
    let document = view
        .document
        .as_ref()
        .as_ref()
        .map(note_native_window::persistence::public_loop_document)
        .transpose()?;
    Ok(wire::LoopCapture {
        revision: view.revision,
        settings_revision: captured.settings_revision,
        tempo: view.tempo,
        document,
    })
}
pub fn music(captured: CapturedMusic) -> Result<wire::MusicCapture, String> {
    // Persistence intentionally writes the click off for a quiet startup.
    // A live receipt instead retains the state at its native capture point.
    let mut preferences = captured.preferences.merge(serde_json::json!({}))?;
    preferences["metronomeOn"] = serde_json::json!(captured.metronome_on);
    Ok(wire::MusicCapture {
        arrangement: arrangement(captured.arrangement)?,
        preferences,
        muted: captured.muted,
        hard_muted: captured.hard_muted,
    })
}
