//! Alerts (docs/ui-pass/DIRECTION.md, Alerts and toasts): anything that failed, was refused or needs a decision is a
//! native macOS alert attached to the window that asked (a sheet-like NSAlert with that window as its parent), its
//! sentence as the message and what to do next as the informative text, with the standard OK. The page asks for one
//! through `desktop_alert` (src/ui/notify.ts) and the call resolves once it is dismissed. Short news that needs no answer
//! is a toast drawn by the page itself, not this.
//!
//! A QA run never shows one (nobody is there to answer it): the request is written to `<qa_dir>/alerts.jsonl` instead.
use crate::Desktop;
use serde::Deserialize;
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// The longest message and informative text an alert takes (characters).
pub const MAX_MESSAGE: usize = 400;
pub const MAX_DETAIL: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Info,
    #[default]
    Warning,
    Error,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    /// The sentence: what failed or was refused.
    pub message: String,
    /// What to do next (the informative text).
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    /// A decision: the word on its default key ("Delete"), beside Cancel. Absent: OK only.
    #[serde(default)]
    pub confirm: Option<String>,
}
impl Request {
    /// Plain text within its limits: no control characters, not empty.
    pub fn checked(self) -> Result<(String, String, Kind), String> {
        self.checked_with_confirm().map(|(m, d, k, _)| (m, d, k))
    }
    /// As checked, with the decision's key word (a short plain word, or none).
    pub fn checked_with_confirm(self) -> Result<(String, String, Kind, Option<String>), String> {
        let confirm = match &self.confirm {
            None => None,
            Some(word) => {
                let w: String = word.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_owned();
                if w.is_empty() {
                    return Err("A decision needs its key's word.".into());
                }
                Some(w)
            }
        };
        let clean = |s: &str, most: usize| -> String { s.chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect::<String>().trim().to_owned() };
        let message = clean(&self.message, MAX_MESSAGE);
        if message.is_empty() {
            return Err("An alert needs a message.".into());
        }
        Ok((message, clean(self.detail.as_deref().unwrap_or(""), MAX_DETAIL), self.kind, confirm))
    }
}

#[tauri::command]
pub async fn desktop_alert(app: tauri::AppHandle, webview: tauri::Webview, version: u32, request: Request) -> Result<bool, String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let (message, detail, kind, confirm) = request.checked_with_confirm()?;
    if let Some(dir) = &app.state::<Desktop>().qa_dir {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("alerts.jsonl")) {
            let _ = writeln!(file, "{}", serde_json::json!({"window": webview.label(), "message": message, "detail": detail, "confirm": confirm}));
        }
        // Nobody answers a decision in a QA run: it is declined.
        return Ok(false);
    }
    let mut dialog = app
        .dialog()
        .message(detail)
        .title(message)
        .kind(match kind {
            Kind::Info => MessageDialogKind::Info,
            Kind::Warning => MessageDialogKind::Warning,
            Kind::Error => MessageDialogKind::Error,
        })
        .buttons(match &confirm {
            Some(word) => MessageDialogButtons::OkCancelCustom(word.clone(), "Cancel".into()),
            None => MessageDialogButtons::Ok,
        });
    // Attached to the window that asked (the main window, or a panel's own).
    if let Some(window) = app.get_webview_window(webview.label()) {
        dialog = dialog.parent(&window);
    }
    tauri::async_runtime::spawn_blocking(move || dialog.blocking_show() && confirm.is_some())
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_are_strict_and_clean() {
        let r: Request = serde_json::from_value(serde_json::json!({"message": "Record something before exporting.", "detail": "Play a few notes, then export again."})).unwrap();
        assert_eq!(r.checked().unwrap(), ("Record something before exporting.".into(), "Play a few notes, then export again.".into(), Kind::Warning));
        let r: Request = serde_json::from_value(serde_json::json!({"message": "x\u{7}y", "kind": "error"})).unwrap();
        assert_eq!(r.checked().unwrap(), ("xy".into(), String::new(), Kind::Error));
        let long: Request = serde_json::from_value(serde_json::json!({"message": "a".repeat(900)})).unwrap();
        assert_eq!(long.checked().unwrap().0.len(), MAX_MESSAGE);
        assert!(serde_json::from_value::<Request>(serde_json::json!({"message": "  "})).unwrap().checked().is_err());
        assert!(serde_json::from_value::<Request>(serde_json::json!({"message": "a", "path": "/etc"})).is_err());
        assert!(serde_json::from_value::<Request>(serde_json::json!({"message": "a", "kind": "sheet"})).is_err());
    }
    #[test]
    fn a_decision_names_its_key() {
        let r: Request = serde_json::from_value(serde_json::json!({"message": "Delete the kit?", "confirm": "Delete"})).unwrap();
        assert_eq!(r.checked_with_confirm().unwrap().3.as_deref(), Some("Delete"));
        let r: Request = serde_json::from_value(serde_json::json!({"message": "a"})).unwrap();
        assert_eq!(r.checked_with_confirm().unwrap().3, None);
        assert!(serde_json::from_value::<Request>(serde_json::json!({"message": "a", "confirm": " \u{7} "})).unwrap().checked_with_confirm().is_err());
    }
}
