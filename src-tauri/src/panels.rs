//! Floating side-panel windows: a side panel (src/ui/side-panel.ts) popped out of the main window into a second webview
//! window of its own, `panel-<id>`, loading the same frontend as `panel.html?desktop=1&panel=<id>` (src/panel-app.ts:
//! the panel and its casing; no scene, no rail).
//!
//! The main window's page owns where a panel shows (`{closed} | {docked} | {floating}`); this side owns the windows:
//! at most one per panel (a second open focuses the first), each window's bounds while it lives, and how each one ended
//! (its "Put back", or closed) since the main page last asked, which it reads once through
//! `desktop_panel {action: 'status'}`: a list, since several windows can end between two polls.
//!
//! A dialog window (`kind: dialog`) is the same machinery for a small window the app opens itself, not a popped-out
//! panel: the Export window (`panel-export`, panel.html?desktop=1&panel=export: src/ui/export-window.ts). It has a fixed
//! size of its own (`dialog_size`; the panels' 360 x 400 minimum does not apply), is not resizable or minimisable, opens
//! centred over the window that asked (the main window, or a popped-out Library's) as its child (macOS `addChildWindow`: it stays in front of the main window and moves with
//! it, not above other apps), and is no panel: it never docks, has no Put back, and is not in the book the main page's
//! side-panel host polls. Whether the Export window is open is published on the state lane instead
//! (`songs.exportWindow`, songs.rs), since the main window's voice keeps quiet about the export while it is. The
//! instrument window (`panel-instrument`: making an instrument from a recording) is the second dialog, its open flag
//! `instrumentCapture.window` (make.rs).
//!
//! A panel window is not the app: closing it closes only it (no close gate, no session close), its page load never
//! resets the session (main.rs `on_page_load`), it never answers the close handshake (main.rs `desktop_close_ready`),
//! and it gets its own copy of the visual events (delivery.rs `EventFan`). It speaks the same app commands as the main
//! window (`desktop_command`, `desktop_events`, `desktop_state`, `desktop_meters`): app commands are not ACL-gated for
//! the app's own local pages (no app ACL manifest), so it needs no capability file of its own.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LABEL_PREFIX: &str = "panel-";

/// A floating window's place on screen, in logical px.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Bounds {
    /// Finite, and big enough to hold a panel (the window's minimum).
    pub fn valid(self) -> Option<Self> {
        let finite = [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite());
        (finite && self.width >= MIN_WIDTH && self.height >= MIN_HEIGHT).then_some(self)
    }
}
pub const MIN_WIDTH: f64 = 360.0;
pub const MIN_HEIGHT: f64 = 400.0;
pub const DEFAULT_WIDTH: f64 = 720.0;
pub const DEFAULT_HEIGHT: f64 = 760.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Its "Put back": the panel docks in the main window.
    Dock,
    /// Closed: the panel closes (it opens docked next time).
    Closed,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ended {
    pub panel: String,
    pub outcome: Outcome,
    pub bounds: Option<Bounds>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub open: Vec<String>,
    /// The windows that ended since the last status, oldest first (each once).
    pub ended: Vec<Ended>,
    pub bounds: BTreeMap<String, Bounds>,
}

/// What kind of window an open asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A side panel popped out of the main window (sized and placed by its owner, at least 360 x 400).
    #[default]
    Panel,
    /// A small fixed window the app opens over the main window (the Export window).
    Dialog,
}

/// The Export window's panel id (a dialog).
pub const EXPORT: &str = "export";
/// The Export window's inner size, logical px: the display's name, figures and lamp bar read at a glance, the keys sit
/// under it with their air (tests/desktop-ui/export.mjs and panel-fit.mjs check every state fits it).
pub const EXPORT_WIDTH: f64 = 460.0;
pub const EXPORT_HEIGHT: f64 = 264.0;
/// The instrument window's panel id (a dialog): making an instrument from a recording, its progress and how it ended
/// (src/ui/instrument-window.ts; make.rs reports the steps).
pub const INSTRUMENT: &str = "instrument";
/// A skill's own window (src/ui/skill-window.ts: Settings → Skills → Open…): its recipe to read beside the assistant
/// you talk to. One at a time: the skill it shows is the shared store's (`note.skill-window.v1`), so a second Open…
/// brings it back showing the new one.
pub const SKILL: &str = "skill";
pub const SKILL_WIDTH: f64 = 560.0;
pub const SKILL_HEIGHT: f64 = 640.0;
/// Settings → Skills → Add… → Ask your assistant…: the pop-up that waits for the assistant to save a skill
/// (src/ui/skill-add-window.ts). The Export window's kind, a little wider so the phrase fits on two lines.
pub const SKILL_ADD: &str = "skill-add";
pub const SKILL_ADD_WIDTH: f64 = 520.0;
pub const SKILL_ADD_HEIGHT: f64 = 280.0;
/// A dialog's fixed inner size (None: no dialog of that id). The instrument window is the Export window's size: the same
/// display (the recording's name, the step, the lamp bar, the time) and its keys.
pub fn dialog_size(panel: &str) -> Option<(f64, f64)> {
    match panel {
        EXPORT | INSTRUMENT => Some((EXPORT_WIDTH, EXPORT_HEIGHT)),
        SKILL => Some((SKILL_WIDTH, SKILL_HEIGHT)),
        SKILL_ADD => Some((SKILL_ADD_WIDTH, SKILL_ADD_HEIGHT)),
        _ => None,
    }
}
/// Whether a dialog stays over the window that asked, as its child (a progress screen, the add pop-up). A skill's
/// window does not: it is read beside another app's chat, and stays when Settings closes.
pub fn dialog_child(panel: &str) -> bool {
    panel != SKILL
}
/// Where a dialog of `size` stands centred over the main window's `main` bounds (logical px).
pub fn centred(main: Bounds, size: (f64, f64)) -> (f64, f64) {
    ((main.x + (main.width - size.0) / 2.0).round(), (main.y + (main.height - size.1) / 2.0).round())
}
/// A dialog's window title: its own name alone (the Export window is "Export").
pub fn dialog_title(title: &str) -> String {
    let clean: String = title.chars().filter(|c| !c.is_control()).take(48).collect();
    let clean = clean.trim();
    if clean.is_empty() { "NOTE".into() } else { clean.into() }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Open {
        panel: String,
        title: String,
        bounds: Option<Bounds>,
        /// A panel (absent) or a dialog.
        #[serde(default)]
        kind: Kind,
    },
    Focus { panel: String },
    Close { panel: String, dock: bool },
    Status,
    /// The panels' ground (black, or a light case's paper: Settings → Look), for the windows' title bars.
    Paint { color: [u8; 3], light: bool },
}

/// A panel window's title bar: the page's ground carried up through it, and its title and buttons drawn for a light or a
/// dark one. The main window's page says it as it starts, so a window opens in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    pub color: [u8; 3],
    pub light: bool,
}
impl Default for Paint {
    fn default() -> Self {
        Self { color: [0x0d, 0x0d, 0x0c], light: false }
    }
}
impl Paint {
    pub fn ground(self) -> tauri::window::Color {
        let [r, g, b] = self.color;
        tauri::window::Color(r, g, b, 255)
    }
}

/// A panel id as a window label and an address: lowercase letters, digits and dashes, starting with a letter.
pub fn label(panel: &str) -> Option<String> {
    let ok = (1..=32).contains(&panel.len())
        && panel.starts_with(|c: char| c.is_ascii_lowercase())
        && panel.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then(|| format!("{LABEL_PREFIX}{panel}"))
}
/// The panel a window label names, if it is a panel window's.
pub fn panel_of(label: &str) -> Option<&str> {
    label.strip_prefix(LABEL_PREFIX).filter(|id| self::label(id).is_some())
}
/// The floating window's address: the same frontend, the panel's page.
pub fn url(panel: &str, pro: bool) -> String {
    format!("panel.html?desktop=1&panel={panel}{}", if pro { "&pro=1" } else { "" })
}
/// Whether the panel's window can hold the drum machine's Fill (held while
/// its button or key is down): its end lets Fill go, since no release can
/// come from a window that is gone.
pub fn holds_fill(panel: &str) -> bool {
    panel == "drums"
}
/// A window title: the panel's own (sentence case, short), then the app's name.
pub fn title(title: &str) -> String {
    let clean: String = title.chars().filter(|c| !c.is_control()).take(48).collect();
    let clean = clean.trim();
    if clean.is_empty() { "NOTE".into() } else { format!("{clean} · NOTE") }
}

/// The windows' book: which panels have a window, each one's bounds, a requested Put back, and the endings not yet read.
#[derive(Debug, Default)]
pub struct Panels {
    open: BTreeMap<String, Option<Bounds>>,
    docking: BTreeMap<String, bool>,
    ended: Vec<Ended>,
    pub paint: Paint,
}
impl Panels {
    /// A window for the panel exists now: an older ending of it no longer applies (a stale Put back must not dock the
    /// window just opened).
    pub fn opened(&mut self, panel: &str, bounds: Option<Bounds>) {
        self.open.insert(panel.into(), bounds.and_then(Bounds::valid));
        self.docking.remove(panel);
        self.ended.retain(|e| e.panel != panel);
    }
    #[cfg(test)]
    pub fn is_open(&self, panel: &str) -> bool {
        self.open.contains_key(panel)
    }
    /// Its close is on the way; dock: it was its Put back.
    pub fn closing(&mut self, panel: &str, dock: bool) {
        if self.open.contains_key(panel) {
            self.docking.insert(panel.into(), dock);
        }
    }
    pub fn moved(&mut self, panel: &str, bounds: Bounds) {
        if let (Some(slot), Some(bounds)) = (self.open.get_mut(panel), bounds.valid()) {
            *slot = Some(bounds);
        }
    }
    /// The window is gone (closed by its owner, its Put back, or the app ending): how it ended, kept for the main page.
    pub fn destroyed(&mut self, panel: &str) -> Option<Ended> {
        let bounds = self.open.remove(panel)?;
        let outcome = if self.docking.remove(panel).unwrap_or(false) { Outcome::Dock } else { Outcome::Closed };
        let ended = Ended { panel: panel.into(), outcome, bounds };
        self.ended.push(ended.clone());
        Some(ended)
    }
    /// What the main page reads: the open windows, their bounds, and the endings since it last asked (taken once).
    pub fn status(&mut self) -> Status {
        Status {
            open: self.open.keys().cloned().collect(),
            ended: std::mem::take(&mut self.ended),
            bounds: self.open.iter().filter_map(|(k, b)| b.map(|b| (k.clone(), b))).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const B: Bounds = Bounds { x: 80.0, y: 60.0, width: 720.0, height: 760.0 };

    #[test]
    fn labels_are_safe_window_labels_and_addresses() {
        assert_eq!(label("drums").as_deref(), Some("panel-drums"));
        assert_eq!(label("pro-fields2").as_deref(), Some("panel-pro-fields2"));
        for bad in ["", "Drums", "1drums", "drums?x=1", "../x", "drums&scene=pool", "a b", &"x".repeat(33)] {
            assert_eq!(label(bad), None, "{bad:?}");
        }
        assert_eq!(panel_of("panel-drums"), Some("drums"));
        assert_eq!(panel_of("main"), None);
        assert_eq!(panel_of("panel-Bad"), None);
        assert_eq!(url("drums", false), "panel.html?desktop=1&panel=drums");
        assert_eq!(url("drums", true), "panel.html?desktop=1&panel=drums&pro=1");
        assert_eq!(title("Drums"), "Drums · NOTE");
        assert_eq!(title("\u{7}  "), "NOTE");
    }

    #[test]
    fn put_back_and_close_are_told_apart_once_and_a_reopen_forgets_a_stale_ending() {
        let mut p = Panels::default();
        p.opened("drums", Some(B));
        assert!(p.is_open("drums"));
        assert_eq!(p.status(), Status { open: vec!["drums".into()], ended: vec![], bounds: [("drums".into(), B)].into() });
        // Moved: the new bounds are what it ends with.
        let moved = Bounds { x: 300.0, ..B };
        p.moved("drums", moved);
        p.moved("drums", Bounds { width: 10.0, ..B }); // too small: ignored
        // Its Put back.
        p.closing("drums", true);
        let ended = p.destroyed("drums").unwrap();
        assert_eq!(ended, Ended { panel: "drums".into(), outcome: Outcome::Dock, bounds: Some(moved) });
        assert!(p.destroyed("drums").is_none(), "a window ends once");
        let s = p.status();
        assert_eq!(s.ended, vec![ended]);
        assert!(s.open.is_empty());
        assert!(p.status().ended.is_empty(), "the ending is read once");
        // Closed by its owner (no Put back asked): closed.
        p.opened("drums", None);
        assert_eq!(p.destroyed("drums").unwrap().outcome, Outcome::Closed);
        // A stale ending (the main page never read it) does not survive the next open.
        p.opened("drums", Some(B));
        assert!(p.status().ended.is_empty());
        // A Put back asked of a window that is not open is ignored.
        p.closing("settings", true);
        p.opened("settings", None);
        assert_eq!(p.destroyed("settings").unwrap().outcome, Outcome::Closed);
    }

    #[test]
    fn every_window_that_ends_between_two_polls_is_reported() {
        let mut p = Panels::default();
        for panel in ["drums", "settings", "library"] {
            p.opened(panel, Some(B));
        }
        let _ = p.status();
        p.closing("drums", true);
        p.destroyed("drums");
        p.destroyed("settings");
        let s = p.status();
        assert_eq!(s.open, vec!["library".to_owned()]);
        assert_eq!(
            s.ended.iter().map(|e| (e.panel.as_str(), e.outcome)).collect::<Vec<_>>(),
            [("drums", Outcome::Dock), ("settings", Outcome::Closed)]
        );
        assert!(p.status().ended.is_empty());
        // A reopen forgets only its own unread ending.
        p.destroyed("library");
        p.opened("drums", None);
        p.destroyed("drums");
        p.opened("drums", None);
        assert_eq!(p.status().ended.iter().map(|e| e.panel.as_str()).collect::<Vec<_>>(), ["library"]);
    }

    #[test]
    fn the_drum_panel_lets_fill_go_when_its_window_ends() {
        assert!(holds_fill("drums"));
        assert!(!holds_fill("settings"));
    }

    #[test]
    fn the_panels_are_black_until_a_page_paints_them() {
        assert_eq!(Panels::default().paint, Paint { color: [0x0d, 0x0d, 0x0c], light: false });
        let paint: Request = serde_json::from_value(serde_json::json!({"action": "paint", "color": [252, 245, 180], "light": true})).unwrap();
        assert!(matches!(paint, Request::Paint { color: [252, 245, 180], light: true }));
        assert!(serde_json::from_value::<Request>(serde_json::json!({"action": "paint", "color": [300, 0, 0], "light": true})).is_err());
    }

    #[test]
    fn the_export_window_is_a_dialog_of_its_own_size_centred_over_the_main_window() {
        let open: Request = serde_json::from_value(serde_json::json!({"action": "open", "panel": "export", "title": "Export", "bounds": null, "kind": "dialog"})).unwrap();
        assert!(matches!(open, Request::Open { ref panel, kind: Kind::Dialog, bounds: None, .. } if panel == EXPORT));
        // A panel's open names no kind (the main page's pop out, as before).
        let panel: Request = serde_json::from_value(serde_json::json!({"action": "open", "panel": "drums", "title": "Drums", "bounds": null})).unwrap();
        assert!(matches!(panel, Request::Open { kind: Kind::Panel, .. }));
        assert!(serde_json::from_value::<Request>(serde_json::json!({"action": "open", "panel": "export", "title": "Export", "bounds": null, "kind": "sheet"})).is_err());
        // Its own fixed size, under the panels' minimum, wide enough for the display and its keys.
        let (w, h) = dialog_size(EXPORT).unwrap();
        assert!((440.0..=480.0).contains(&w) && (240.0..=300.0).contains(&h), "{w} x {h}");
        assert!(h < MIN_HEIGHT, "the panels' minimum does not apply");
        assert_eq!(dialog_size("drums"), None, "a panel is no dialog");
        assert_eq!(dialog_size(INSTRUMENT), Some((EXPORT_WIDTH, EXPORT_HEIGHT)), "the instrument window is a dialog too");
        assert_eq!(label(INSTRUMENT).as_deref(), Some("panel-instrument"));
        assert_eq!(label(EXPORT).as_deref(), Some("panel-export"));
        // A skill's window and the add pop-up: dialogs of their own sizes; only the pop-up is the asking window's child.
        assert_eq!(dialog_size(SKILL), Some((560.0, 640.0)));
        assert_eq!(dialog_size(SKILL_ADD), Some((520.0, 280.0)));
        assert_eq!(label(SKILL_ADD).as_deref(), Some("panel-skill-add"));
        assert!(!dialog_child(SKILL) && dialog_child(SKILL_ADD) && dialog_child(EXPORT));
        // Centred over the main window, wherever that is.
        let main = Bounds { x: 100.0, y: 50.0, width: 1440.0, height: 900.0 };
        assert_eq!(centred(main, (460.0, 264.0)), (590.0, 368.0));
        assert_eq!(centred(Bounds { x: -1200.0, ..main }, (460.0, 264.0)).0, -710.0, "on a screen to the left too");
        assert_eq!(dialog_title("Export"), "Export");
        assert_eq!(dialog_title("\u{7}"), "NOTE");
        // A dialog is not in the panels' book: the main page's host never sees it open or end.
        let mut p = Panels::default();
        assert!(p.destroyed(EXPORT).is_none());
        assert!(p.status().ended.is_empty());
    }

    #[test]
    fn requests_are_strict() {
        let open: Request = serde_json::from_value(serde_json::json!({"action": "open", "panel": "drums", "title": "Drums", "bounds": null})).unwrap();
        assert!(matches!(open, Request::Open { ref panel, bounds: None, .. } if panel == "drums"));
        let close: Request = serde_json::from_value(serde_json::json!({"action": "close", "panel": "drums", "dock": true})).unwrap();
        assert!(matches!(close, Request::Close { dock: true, .. }));
        assert!(matches!(serde_json::from_value::<Request>(serde_json::json!({"action": "status"})).unwrap(), Request::Status));
        assert!(serde_json::from_value::<Request>(serde_json::json!({"action": "open", "panel": "drums"})).is_err());
        assert!(serde_json::from_value::<Request>(serde_json::json!({"action": "close", "panel": "drums", "dock": true, "extra": 1})).is_err());
        assert!(serde_json::from_value::<Request>(serde_json::json!({"action": "move"})).is_err());
        let status = serde_json::to_value(Status { open: vec![], ended: vec![Ended { panel: "drums".into(), outcome: Outcome::Dock, bounds: None }], bounds: BTreeMap::new() }).unwrap();
        assert_eq!(status["ended"][0]["outcome"], "dock");
        assert_eq!(status["ended"][0]["panel"], "drums");
        let none = serde_json::to_value(Status { open: vec![], ended: vec![], bounds: BTreeMap::new() }).unwrap();
        assert_eq!(none["ended"], serde_json::json!([]));
    }
}
