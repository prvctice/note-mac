//! The original Choose output button opens a native device menu. Enumeration
//! stays off the music worker; menu selection enters its acknowledged owner.
use crate::Desktop;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};
use tauri::{
    menu::{CheckMenuItem, Menu},
    LogicalPosition, Manager,
};
static MENU: AtomicU64 = AtomicU64::new(0);
fn anchor(x: f64, y: f64, width: f64, height: f64) -> Result<LogicalPosition<f64>, String> {
    if [x, y, width, height].iter().any(|n| !n.is_finite())
        || !(0.0..=32768.0).contains(&x)
        || !(0.0..=32768.0).contains(&y)
        || width <= 0.0
        || height <= 0.0
    {
        return Err("Invalid output chooser position.".into());
    }
    Ok(LogicalPosition::new(x.min(width), y.min(height)))
}
fn trace(app: &tauri::AppHandle, stage: &str, value: serde_json::Value) {
    use std::io::Write;
    if let Some(dir) = &app.state::<Desktop>().qa_dir {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("output-menu-events.jsonl"))
        {
            let _ = writeln!(file, "{}", serde_json::json!({"stage":stage,"value":value}));
        }
    }
}
pub async fn show(app: tauri::AppHandle, x: f64, y: f64) -> Result<(), String> {
    // Reject malformed coordinates before starting platform work.
    anchor(x, y, 32768.0, 32768.0)?;
    let devices = tauri::async_runtime::spawn_blocking(note_native_audio::device::output_devices)
        .await
        .map_err(|e| e.to_string())??;
    let window = app
        .get_webview_window("main")
        .ok_or("The NOTE window is closed.")?;
    let state = window.state::<Desktop>();
    if !state.closing.accepting_commands() {
        return Err("NOTE is closing. Keep it open before choosing an output.".into());
    }
    let selected = state
        .handle
        .snapshot()
        .output
        .and_then(|output| output.selected);
    let generation = MENU
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
        .map_err(|_| "Output menu identity exhausted.")?;
    let size = window
        .inner_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(window.scale_factor().map_err(|e| e.to_string())?);
    let position = anchor(x, y, size.width, size.height)?;
    let menu = Menu::new(&app).map_err(|e| e.to_string())?;
    let mut choices = BTreeMap::new();
    for (index, (id, name)) in std::iter::once((None, "System default".to_owned()))
        .chain(devices.into_iter().map(|device| {
            (
                Some(device.id),
                if device.system_default {
                    format!("{} (system default)", device.name)
                } else {
                    device.name
                },
            )
        }))
        .enumerate()
    {
        let key = format!("note-output-{generation}-{index}");
        let item =
            CheckMenuItem::with_id(&app, key.clone(), name, true, id == selected, None::<&str>)
                .map_err(|e| e.to_string())?;
        menu.append(&item).map_err(|e| e.to_string())?;
        choices.insert(key, id);
    }
    // Replaces this window's previous chooser listener rather than accumulating
    // callbacks. Generation-scoped identities ignore a dismissed older menu.
    trace(
        &app,
        "prepared",
        serde_json::json!({"generation":generation,"x":position.x,"y":position.y,"choices":choices}),
    );
    window.on_menu_event(move |window, event| {
        let Some(choice) = choices.get(event.id().as_ref()) else {
            return;
        };
        let state = window.state::<Desktop>();
        if !state.closing.accepting_commands() {
            return;
        }
        if let Ok(receipt) = state.handle.request_output_select(choice.clone()) {
            let app = window.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let result = receipt.recv();
                trace(
                    &app,
                    "selection-completed",
                    serde_json::json!({"success":matches!(result,Ok(Ok(_)))}),
                );
            });
        }
    });
    // An asynchronous IPC call is no longer tied to the initiating mouse event.
    // Anchor to the original button in window logical coordinates instead of
    // querying the global hardware cursor (also wrong for keyboard activation).
    trace(&app, "show", serde_json::json!(generation));
    let result = window
        .popup_menu_at(&menu, position)
        .map_err(|e| e.to_string());
    trace(
        &app,
        "dismissed",
        serde_json::json!({"generation":generation,"error":result.as_ref().err()}),
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooser_uses_button_logical_coordinates_and_clamps_after_resize() {
        assert_eq!(
            anchor(133.25, 412.5, 1440.0, 900.0).unwrap(),
            LogicalPosition::new(133.25, 412.5)
        );
        assert_eq!(
            anchor(1200.0, 850.0, 640.0, 480.0).unwrap(),
            LogicalPosition::new(640.0, 480.0)
        );
        for bad in [f64::NAN, f64::INFINITY, -1.0, 32769.0] {
            assert!(anchor(bad, 10.0, 1440.0, 900.0).is_err());
            assert!(anchor(10.0, bad, 1440.0, 900.0).is_err());
        }
    }
}
