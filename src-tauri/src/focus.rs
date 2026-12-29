//! Held notes and focus. The app's windows (the main one, popped-out panels,
//! the video window) are one instrument: focus moving among them leaves what
//! sounds alone, and leaving NOTE releases every player note and the pedal.
use tauri::{AppHandle, Manager};

/// macOS takes focus from one window before it gives it to the next: how long
/// the next one has to arrive before this counts as leaving.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(60);

/// A window lost focus: once it has settled, call `left` if none of the app's
/// windows has it.
pub fn lost(app: &AppHandle, left: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let inside = handle.webview_windows().values().any(|w| w.is_focused().unwrap_or(false));
            if !inside {
                left(&handle);
            }
        });
    });
}
