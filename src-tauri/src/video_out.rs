// A separate visual surface. It has no instrument, session client or audio stream.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Monitor, Webview, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "video-out";
const PREVIEW: &str = "preview";

#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub fill: bool,
    pub high: bool,
    pub black: bool,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Request {
    Status,
    Start { target: String, options: Options },
    Change { options: Options },
    Stop,
}

#[derive(Default)]
pub struct Output(Mutex<Option<(String, Options)>>);

#[derive(Serialize)]
pub struct Status {
    displays: Vec<(String, String)>,
    active: Option<String>,
    options: Options,
}

// macOS reports origins in points. Tauri scales each position by that screen's own backing scale.
fn geometry(m: &Monitor) -> (i32, i32, u32, u32) {
    let p = m.position().to_logical::<i32>(m.scale_factor());
    let s = m.size().to_logical::<u32>(m.scale_factor());
    (p.x, p.y, s.width, s.height)
}
fn id(m: &Monitor) -> String {
    format!(
        "{}-{:?}",
        m.name().map_or("Display", String::as_str),
        geometry(m)
    )
}
fn err(e: tauri::Error) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn desktop_video(
    app: AppHandle,
    webview: Webview,
    output: tauri::State<'_, Output>,
    request: Request,
) -> Result<Status, String> {
    let source = webview.label();
    let settings = crate::panels::panel_of(source) == Some("settings");
    if !settings && !(source == LABEL && matches!(request, Request::Status | Request::Stop)) {
        return Err("Open Video Out in Settings.".into());
    }
    let read = || output.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let save = |v| *output.0.lock().unwrap_or_else(|e| e.into_inner()) = v;
    let window = || app.get_webview_window(LABEL);
    let stop = || -> Result<(), String> {
        if let Some(w) = window() {
            w.destroy().map_err(err)?;
        }
        save(None);
        Ok(())
    };
    if matches!(request, Request::Stop) {
        stop()?;
    }
    let main = app
        .get_webview_window("main")
        .ok_or("The main window is closed.")?;
    let local = main.current_monitor().map_err(err)?.as_ref().map(geometry);
    let screens: Vec<_> = app
        .available_monitors()
        .map_err(err)?
        .into_iter()
        .filter(|m| local.is_some_and(|g| g != geometry(m)))
        .collect();
    let displays = screens
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (_, _, w, h) = geometry(m);
            let label = m
                .name()
                .cloned()
                .unwrap_or_else(|| format!("Display {}", i + 1));
            (id(m), format!("{label} · {w} × {h}"))
        })
        .collect();
    // An unplug, mirroring or the performer moving onto the output screen must never cover the controls.
    if let Some((target, _)) = read() {
        if window().is_none() {
            save(None);
        } else if target != PREVIEW && !screens.iter().any(|m| id(m) == target) {
            stop()?;
        }
    }
    match request {
        Request::Start { target, options } => {
            if window().is_some() {
                return Err("Stop the current output first.".into());
            }
            let mut b =
                WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("video-out.html".into()))
                    .title("NOTE Visuals")
                    .visible(false)
                    .focused(false)
                    .background_color(tauri::window::Color(0, 0, 0, 255))
                    .disable_drag_drop_handler();
            if target == PREVIEW {
                b = b.inner_size(800., 450.).min_inner_size(320., 180.);
            } else {
                let m = screens
                    .iter()
                    .find(|m| id(m) == target)
                    .ok_or("That display is no longer available.")?;
                let (x, y, w, h) = geometry(m);
                b = b
                    .decorations(false)
                    .shadow(false)
                    .resizable(false)
                    .focusable(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .position(x as f64, y as f64)
                    .inner_size(w as f64, h as f64);
            }
            let w = b.build().map_err(err)?;
            save(Some((target.clone(), options)));
            let show = || -> Result<(), String> {
                if target != PREVIEW {
                    if w.current_monitor()
                        .map_err(err)?
                        .as_ref()
                        .map(id)
                        .as_deref()
                        != Some(target.as_str())
                    {
                        return Err("Could not place the output on that display.".into());
                    }
                    w.set_ignore_cursor_events(true).map_err(err)?;
                }
                w.show().map_err(err)
            };
            if let Err(e) = show() {
                stop()?;
                return Err(e);
            }
        }
        Request::Change { options } => {
            let (target, _) = read().ok_or("Video output has stopped.")?;
            let w = window().ok_or("Video output has stopped.")?;
            save(Some((target, options)));
            // Apply blackout immediately. Only the three flags above cross this boundary.
            w.eval(format!(
                "window.dispatchEvent(new CustomEvent('note-video',{{detail:{}}}))",
                serde_json::to_string(&options).map_err(|e| e.to_string())?
            ))
            .map_err(err)?;
        }
        Request::Stop | Request::Status => {}
    }
    let active = read();
    Ok(Status {
        displays,
        options: active.as_ref().map(|v| v.1).unwrap_or_default(),
        active: active.map(|v| v.0),
    })
}
