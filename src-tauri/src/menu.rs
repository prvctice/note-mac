//! The menu bar (macOS): every command, with its shortcut.
//! NOTE (About, Settings… ⌘,, Services, Hide, Hide Others, Show All,
//! Quit); File (New song, Open song file… ⌘O, Import MIDI file… (no key), Import instrument file… (no key),
//! Import kit… (no key), Import chain… (no key), Save song as file… ⇧⌘S, Export audio… ⇧⌘E, Export MIDI… ⌥⇧⌘E, Export universal folder…, Export DAWproject…, Export video… (no
//! key), Close Window); Edit (Undo ⌘Z, Redo ⇧⌘Z, Cut, Copy, Paste,
//! Duplicate ⌘D, Split ⌘E, Delete, Select All ⌘A); Transport (Play / Stop,
//! Record ⌘R, To start, Click, Loop, Count-in); View (Home ⇧⌘H, the panels,
//! Drums ⌘B, the Tracks band, the Keys, Enter Full Screen); Window (the system's: its
//! list names the pop-out panels' windows); Help (NOTE help, Keyboard
//! shortcuts, Tutorials on the web).
//!
//! Keys reach the page first. WebKit hands every key-down to the focused
//! page and gives a key equivalent to this menu only when the page did not
//! handle it (`preventDefault`): `WebViewImpl::doneWithKeyEvent` re-sends an
//! unhandled event to `NSApp`, a handled one never. So the page's own ⌘Z
//! (the song's undo), ⌘C, ⌘V, ⌘A, ⌘D (Duplicate), ⌘E (Split), ⌘R (Record,
//! never the webview's reload) and ⌘B (Drums) keep working exactly as they
//! did: this menu shows the same keys for the same commands, and runs them
//! only when the page left the key alone or the item is chosen with the
//! pointer. No item takes a bare key (the keyboard is the instrument): Play /
//! Stop (Space), To start (Return) and Delete (⌫) show none.
//!
//! Routing. Every item of NOTE's own calls the main window's page,
//! `NoteDesktop.menu(<action>)` (src/desktop/client.ts `onMenu`), whichever
//! window is in front: [`action`] names it and [`page_call`] writes the call.
//! The page that has not connected, or has no handler for an action, ignores
//! it. Three Edit items act on a focused text field first ([`Item::edit`]):
//! Undo, Redo, Delete and Select All run in the window in front, as
//! `document.execCommand('undo' | 'redo' | 'delete' | 'selectAll')` when its
//! focus is in a text field, else as that page's `NoteDesktop.menu`
//! ([`edit_call`]): in the main window that is the song's, or the focused
//! drum panel's; a floating panel window's page takes the ones that are its
//! own (the Drums window) and hands the rest to the main window
//! ([`desktop_menu`]). Duplicate goes to the window in front the same way.
//! Cut, Copy and Paste stay the system's (`cut:`, `copy:`, `paste:` to the
//! first responder: the text field, or the page's own clipboard events, which
//! the page asks for: src/ui/edit-menu.ts), since a page cannot write or read
//! the clipboard from script.
//!
//! An export item asks the main window's page to export
//! (src/desktop/export.ts): the page names the song and the format and says
//! how it went, as Library → Songs → Export… does. All are disabled while
//! the song has nothing to play or records; Click, Loop and Count-in show the
//! engine's state ([`sync`], each state read), disabled until it is
//! published. Duplicate, Split and Delete are disabled while the page of the
//! window in front says they would do nothing ([`desktop_edit_menu`]).
use std::sync::Mutex;
use tauri::menu::{
    AboutMetadata, CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    HELP_SUBMENU_ID, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Manager, Runtime};

pub const EXPORT_AUDIO: &str = "note-export-audio";
pub const EXPORT_MIDI: &str = "note-export-midi";
pub const EXPORT_STEMS: &str = "note-export-stems";
pub const EXPORT_DAWPROJECT: &str = "note-export-dawproject";
pub const EXPORT_VIDEO: &str = "note-export-video";
/// Song files (src-tauri/src/song_file/): ⌘O and ⇧⌘S, as every Mac app's
/// Open… and Save As….
pub const OPEN_SONG_FILE: &str = "note-open-song-file";
pub const SAVE_SONG_FILE: &str = "note-save-song-file";
/// A MIDI file as a new song (song_file/midi.rs); no key.
pub const IMPORT_MIDI_FILE: &str = "note-import-midi-file";
/// Audio files onto a track of the open song (drop.rs); no key.
pub const IMPORT_AUDIO_FILE: &str = "note-import-audio-file";
/// An instrument file into the library (src-tauri/src/instrument_file.rs); no key.
pub const IMPORT_INSTRUMENT_FILE: &str = "note-import-instrument-file";
/// A drum kit file and a saved effects chain file into the library
/// (src-tauri/src/library_files.rs); no key.
pub const IMPORT_KIT_FILE: &str = "note-import-kit-file";
pub const IMPORT_CHAIN_FILE: &str = "note-import-chain-file";
pub const OPEN_KEYS: &str = "CmdOrCtrl+O";
pub const SAVE_KEYS: &str = "Shift+CmdOrCtrl+S";
/// ⇧⌘E and ⌥⇧⌘E, as Photos' Export and Export Unmodified Original.
pub const AUDIO_KEYS: &str = "Shift+CmdOrCtrl+E";
pub const MIDI_KEYS: &str = "Alt+Shift+CmdOrCtrl+E";
/// Home: the plate over the scene (src/ui/home/home.ts), as the title
/// strip's Home key opens it. ⇧⌘H, as Finder's Go → Home.
pub const HOME_KEYS: &str = "Shift+CmdOrCtrl+H";
pub const DUPLICATE: &str = "note-duplicate";
pub const SPLIT: &str = "note-split";
pub const DELETE: &str = "note-delete";
/// Edit → Section: the ruler's range on every track.
pub const SECTION: [&str; 4] = ["note-section-duplicate", "note-section-move", "note-section-insert", "note-section-delete"];
pub const CLICK: &str = "note-click";
pub const LOOP: &str = "note-loop";
/// Count-in: off, one bar, two bars (the engine's `countIn`, in bars).
pub const COUNT_IN: [&str; 3] = ["note-count-in-off", "note-count-in-1", "note-count-in-2"];

/// One of NOTE's items: its menu id, the page's action, its label and keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: &'static str,
    /// What `NoteDesktop.menu` is called with.
    pub action: &'static str,
    pub label: &'static str,
    pub keys: Option<&'static str>,
    /// A check item (its mark follows the engine: [`sync`]).
    pub check: bool,
    /// The editing command it runs in a focused text field instead
    /// (`document.execCommand`), in the window in front.
    pub edit: Option<&'static str>,
    /// It goes to the page of the window in front (every editing item does),
    /// else to the main window's.
    pub front: bool,
}
const fn item(id: &'static str, action: &'static str, label: &'static str, keys: Option<&'static str>) -> Item {
    Item { id, action, label, keys, check: false, edit: None, front: false }
}
const fn check(id: &'static str, action: &'static str, label: &'static str) -> Item {
    Item { check: true, ..item(id, action, label, None) }
}
const fn front(id: &'static str, action: &'static str, label: &'static str, keys: Option<&'static str>, command: Option<&'static str>) -> Item {
    Item { edit: command, front: true, ..item(id, action, label, keys) }
}

/// Every item of NOTE's own, menu by menu. Ids are stable: the page maps the
/// actions (src/ui/menu-actions.ts, a later stage).
pub const ITEMS: &[Item] = &[
    // NOTE
    item("note-settings", "settings", "Settings…", Some("CmdOrCtrl+,")),
    // File
    item("note-new-song", "new-song", "New song", None),
    item(OPEN_SONG_FILE, "open-song-file", "Open song file…", Some(OPEN_KEYS)),
    item(SAVE_SONG_FILE, "save-song-file", "Save song as file…", Some(SAVE_KEYS)),
    item(IMPORT_MIDI_FILE, "import-midi-file", "Import MIDI file…", None),
    item(IMPORT_AUDIO_FILE, "import-audio-file", "Import audio file…", None),
    item(IMPORT_INSTRUMENT_FILE, "import-instrument-file", "Import instrument file…", None),
    item(IMPORT_KIT_FILE, "import-kit-file", "Import kit…", None),
    item(IMPORT_CHAIN_FILE, "import-chain-file", "Import chain…", None),
    item(EXPORT_AUDIO, "export-audio", "Export audio…", Some(AUDIO_KEYS)),
    item(EXPORT_MIDI, "export-midi", "Export MIDI…", Some(MIDI_KEYS)),
    // ⇧⌘E stays the mix's: stems take no key.
    item(EXPORT_STEMS, "export-stems", "Export universal folder…", None),
    item(EXPORT_DAWPROJECT, "export-dawproject", "Export DAWproject…", None),
    // A film of the open song and its visual (export/video.rs): no key.
    item(EXPORT_VIDEO, "export-video", "Export video…", None),
    // Edit
    front("note-undo", "undo", "Undo", Some("CmdOrCtrl+Z"), Some("undo")),
    front("note-redo", "redo", "Redo", Some("Shift+CmdOrCtrl+Z"), Some("redo")),
    front(DUPLICATE, "duplicate", "Duplicate", Some("CmdOrCtrl+D"), None),
    item(SPLIT, "split", "Split", Some("CmdOrCtrl+E")),
    item(SECTION[0], "section-duplicate", "Duplicate section", None),
    item(SECTION[1], "section-move", "Move section to bar…", None),
    item(SECTION[2], "section-insert", "Insert empty bars", None),
    item(SECTION[3], "section-delete", "Delete section", None),
    front(DELETE, "delete", "Delete", None, Some("delete")),
    front("note-select-all", "select-all", "Select All", Some("CmdOrCtrl+A"), Some("selectAll")),
    // Transport
    item("note-play-stop", "play-stop", "Play / Stop", None),
    item("note-record", "record", "Record", Some("CmdOrCtrl+R")),
    item("note-to-start", "to-start", "To start", None),
    check(CLICK, "click", "Click"),
    check(LOOP, "loop", "Loop"),
    check(COUNT_IN[0], "count-in-off", "Off"),
    check(COUNT_IN[1], "count-in-1", "1 bar"),
    check(COUNT_IN[2], "count-in-2", "2 bars"),
    // View
    item("note-home", "home", "Home", Some(HOME_KEYS)),
    item("note-view-play", "view-play", "Play", None),
    item("note-view-sound", "view-sound", "Sound", None),
    item("note-view-visual", "view-visual", "Visual", None),
    item("note-view-mixer", "view-mixer", "Mixer", None),
    item("note-view-drums", "view-drums", "Drums", Some("CmdOrCtrl+B")),
    item("note-view-library", "view-library", "Library", None),
    item("note-view-tracks", "view-tracks", "Tracks", None),
    item("note-view-keys", "view-keys", "Keys", None),
    // Help
    item("note-help", "help", "NOTE help", None),
    item("note-shortcuts", "shortcuts", "Keyboard shortcuts", None),
    // Opened here, in the person's browser: no page takes it.
    item(TUTORIALS, "tutorials", "Tutorials on the web", None),
];
const TUTORIALS: &str = "note-tutorials";
/// The help section of the website: what the Tutorials item opens, and the
/// only address a page can have opened ([`desktop_menu`]).
pub const TUTORIALS_URL: &str = "https://prvctice.com/note/help/";
fn open_tutorials() -> Result<(), String> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg(TUTORIALS_URL)
        .status()
        .map_err(|e| format!("The tutorials could not be opened: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("The tutorials could not be opened. They are at {TUTORIALS_URL}"))
    }
}
/// The item with this menu id.
pub fn find(id: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|item| item.id == id)
}

/// What the menu shows of the engine's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// There is a song to export ([`exportable`]).
    pub exportable: bool,
    /// The click is on (None: not published yet).
    pub click: Option<bool>,
    /// The song loops.
    pub looping: Option<bool>,
    /// Count-in bars.
    pub count_in: Option<u8>,
}

/// Which of Duplicate, Split and Delete would do something in a window's page
/// now (src/ui/edit-menu.ts watchEdits). One it leaves out is the main
/// window's to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Edits {
    pub duplicate: Option<bool>,
    pub split: Option<bool>,
    pub delete: Option<bool>,
}
/// What each window's page last said, and which window is in front.
#[derive(Debug, Default)]
pub struct Fronts {
    said: std::collections::HashMap<String, Edits>,
    front: Option<String>,
}
impl Fronts {
    /// Duplicate, Split, Delete: as the window in front says, else the main
    /// window; off until one has.
    pub fn now(&self) -> [bool; 3] {
        let of = |label: &str| self.said.get(label).copied().unwrap_or_default();
        let (front, main) = (of(self.front.as_deref().unwrap_or("main")), of("main"));
        [
            front.duplicate.or(main.duplicate),
            front.split.or(main.split),
            front.delete.or(main.delete),
        ]
        .map(|on| on == Some(true))
    }
}

/// The items [`sync`] keeps up to date, and what they last showed (None:
/// not yet, or a check item was chosen and marked itself).
pub struct Synced<R: Runtime> {
    audio: MenuItem<R>,
    midi: MenuItem<R>,
    stems: MenuItem<R>,
    dawproject: MenuItem<R>,
    video: MenuItem<R>,
    save: MenuItem<R>,
    click: CheckMenuItem<R>,
    looping: CheckMenuItem<R>,
    count_in: [CheckMenuItem<R>; 3],
    shown: Mutex<Option<Shown>>,
    /// Duplicate, Split and Delete, and what they follow.
    edits: [MenuItem<R>; 3],
    fronts: Mutex<Fronts>,
}

/// The menu bar (`tauri::Builder::menu`).
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let package = app.package_info();
    let about = AboutMetadata {
        name: Some(package.name.clone()),
        version: Some(package.version.to_string()),
        copyright: app.config().bundle.copyright.clone(),
        authors: app.config().bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };
    let plain = |id: &str| -> tauri::Result<MenuItem<R>> {
        let it = find(id).expect("a menu item of NOTE's");
        MenuItem::with_id(app, it.id, it.label, true, it.keys)
    };
    let checked = |id: &str| -> tauri::Result<CheckMenuItem<R>> {
        let it = find(id).expect("a menu item of NOTE's");
        CheckMenuItem::with_id(app, it.id, it.label, false, false, it.keys)
    };
    let audio = plain(EXPORT_AUDIO)?;
    let midi = plain(EXPORT_MIDI)?;
    let stems = plain(EXPORT_STEMS)?;
    let dawproject = plain(EXPORT_DAWPROJECT)?;
    let video = plain(EXPORT_VIDEO)?;
    // A song file needs a song: disabled with the exports.
    let save = plain(SAVE_SONG_FILE)?;
    for export in [&audio, &midi, &stems, &dawproject, &video, &save] {
        export.set_enabled(false)?;
    }
    let edits = [plain(DUPLICATE)?, plain(SPLIT)?, plain(DELETE)?];
    for edit in &edits {
        edit.set_enabled(false)?;
    }
    let click = checked(CLICK)?;
    let looping = checked(LOOP)?;
    let count_in = [checked(COUNT_IN[0])?, checked(COUNT_IN[1])?, checked(COUNT_IN[2])?];
    let separator = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                package.name.clone(),
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about))?,
                    &separator()?,
                    &plain("note-settings")?,
                    &separator()?,
                    &PredefinedMenuItem::services(app, None)?,
                    &separator()?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::show_all(app, None)?,
                    &separator()?,
                    &PredefinedMenuItem::quit(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[
                    &plain("note-new-song")?,
                    &plain(OPEN_SONG_FILE)?,
                    &plain(IMPORT_MIDI_FILE)?,
                    &plain(IMPORT_AUDIO_FILE)?,
                    &plain(IMPORT_INSTRUMENT_FILE)?,
                    &plain(IMPORT_KIT_FILE)?,
                    &plain(IMPORT_CHAIN_FILE)?,
                    &separator()?,
                    &save,
                    &separator()?,
                    &audio,
                    &midi,
                    &stems,
                    &dawproject,
                    &video,
                    &separator()?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &plain("note-undo")?,
                    &plain("note-redo")?,
                    &separator()?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &edits[0],
                    &edits[1],
                    &edits[2],
                    &separator()?,
                    &Submenu::with_items(
                        app,
                        "Section",
                        true,
                        &[&plain(SECTION[0])?, &plain(SECTION[1])?, &plain(SECTION[2])?, &separator()?, &plain(SECTION[3])?],
                    )?,
                    &plain("note-select-all")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Transport",
                true,
                &[
                    &plain("note-play-stop")?,
                    &plain("note-record")?,
                    &plain("note-to-start")?,
                    &separator()?,
                    &click,
                    &looping,
                    &Submenu::with_items(
                        app,
                        "Count-in",
                        true,
                        &[&count_in[0], &count_in[1], &count_in[2]],
                    )?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[
                    &plain("note-home")?,
                    &separator()?,
                    &plain("note-view-play")?,
                    &plain("note-view-sound")?,
                    &plain("note-view-visual")?,
                    &plain("note-view-mixer")?,
                    &plain("note-view-drums")?,
                    &plain("note-view-library")?,
                    &separator()?,
                    &plain("note-view-tracks")?,
                    &plain("note-view-keys")?,
                    &separator()?,
                    &PredefinedMenuItem::fullscreen(app, None)?,
                ],
            )?,
            &Submenu::with_id_and_items(
                app,
                WINDOW_SUBMENU_ID,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &separator()?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
            &Submenu::with_id_and_items(
                app,
                HELP_SUBMENU_ID,
                "Help",
                true,
                &[&plain("note-help")?, &plain("note-shortcuts")?, &separator()?, &plain(TUTORIALS)?],
            )?,
        ],
    )?;
    for item in [&click, &looping].into_iter().chain(&count_in) {
        item.set_enabled(false)?;
    }
    app.manage(Synced { audio, midi, stems, dawproject, video, save, click, looping, count_in, shown: Mutex::new(None), edits, fronts: Mutex::default() });
    Ok(menu)
}

/// What the main window's page is asked to do for a menu item (None: not one
/// of NOTE's).
pub fn action(id: &str) -> Option<&'static str> {
    find(id).map(|item| item.action)
}
/// The item that asks the page for `action`.
pub fn by_action(action: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|item| item.action == action)
}
/// `desktop_menu {version, action}`: a floating panel window hands the main
/// window's page a menu action it does not take itself (an Edit item chosen
/// while that window is in front: src/desktop/client.ts). Only NOTE's own
/// actions pass; the call is the menu's own ([`page_call`]).
#[tauri::command]
pub fn desktop_menu<R: Runtime>(version: u32, action: String, app: AppHandle<R>) -> Result<(), String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let item = by_action(&action).ok_or("Unknown menu action.")?;
    if item.id == TUTORIALS {
        return open_tutorials();
    }
    if let Some(main) = app.get_webview_window("main") {
        main.eval(page_call(item.action)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// `desktop_edit_menu {version, edits}`: which edits would do something now
/// in the page that asks.
#[tauri::command]
pub fn desktop_edit_menu<R: Runtime>(version: u32, edits: Edits, window: tauri::WebviewWindow<R>) -> Result<(), String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let label = window.label().to_owned();
    follow(window.app_handle(), |fronts| {
        fronts.said.insert(label, edits);
    });
    Ok(())
}
/// The window `label` came to the front (`gone`: it closed).
pub fn window_front<R: Runtime>(app: &AppHandle<R>, label: &str, gone: bool) {
    follow(app, |fronts| {
        if !gone {
            fronts.front = Some(label.to_owned());
        } else {
            fronts.said.remove(label);
            if fronts.front.as_deref() == Some(label) {
                fronts.front = None;
            }
        }
    });
}
/// Duplicate, Split and Delete after a change to what they follow.
fn follow<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut Fronts)) {
    let Some(items) = app.try_state::<Synced<R>>() else {
        return;
    };
    let now = {
        let mut fronts = items.fronts.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut fronts);
        fronts.now()
    };
    for (item, on) in items.edits.iter().zip(now) {
        let _ = item.set_enabled(on);
    }
}
/// The page call for `action`: a no-op until the page has connected.
pub fn page_call(action: &str) -> String {
    let action = serde_json::to_string(action).unwrap_or_default();
    format!("window.NoteDesktop&&window.NoteDesktop.menu&&window.NoteDesktop.menu({action});")
}
/// The text fields an Edit item acts in (transport-ui.ts's `TEXT`).
pub const TEXT_FIELDS: &str = r#"input,textarea,select,[contenteditable]:not([contenteditable="false"])"#;
/// The call for an editing item: `command` in a focused text field, else the
/// page's `action` ([`page_call`]).
pub fn edit_call(action: &str, command: &str) -> String {
    let fields = serde_json::to_string(TEXT_FIELDS).unwrap_or_default();
    let command = serde_json::to_string(command).unwrap_or_default();
    format!(
        "(function(){{var e=document.activeElement;if(e&&e.closest&&e.closest({fields})){{document.execCommand({command});return;}}{}}})();",
        page_call(action)
    )
}

/// `tauri::Builder::on_menu_event`: NOTE's items go to the main window's
/// page, whichever window is in front; an editing item goes to the window in
/// front first (its text field), the main window when none is.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    let (Some(action), Some(item)) = (action(id), find(id)) else {
        return;
    };
    if item.id == TUTORIALS {
        if let Err(e) = open_tutorials() {
            eprintln!("NOTE: {e}");
        }
        return;
    }
    if item.check {
        // The item marked itself; the engine's state is the mark (next sync).
        if let Some(synced) = app.try_state::<Synced<R>>() {
            *synced.shown.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
    let main = || app.get_webview_window("main");
    let window = if item.front {
        app.webview_windows()
            .into_values()
            .find(|w| w.label() != crate::video_out::LABEL && w.is_focused().unwrap_or(false))
            .or_else(main)
    } else {
        main()
    };
    if let Some(window) = window {
        let _ = window.eval(match item.edit {
            Some(command) => edit_call(action, command),
            None => page_call(action),
        });
    }
}

/// Whether there is a song to export now: it has something to play and is
/// not recording (the rules `desktop_export` refuses by).
pub fn exportable(status: &note_native_window::session::Status) -> bool {
    status
        .audio
        .as_ref()
        .and_then(|audio| audio.looper.as_ref())
        .is_some_and(|view| view.state.playable && !note_native_audio::bounce::recording(view))
}
/// What the menu shows of a state read.
pub fn shown(status: &note_native_window::session::Status) -> Shown {
    let audio = status.audio.as_ref();
    Shown {
        exportable: exportable(status),
        click: audio.map(|a| a.click.enabled),
        looping: audio.and_then(|a| a.looper.as_ref()).map(|view| view.state.r#loop),
        count_in: audio.map(|a| a.click.count_in),
    }
}
/// The menu follows the state read (a change only).
pub fn sync<R: Runtime>(app: &AppHandle<R>, now: Shown) {
    let Some(items) = app.try_state::<Synced<R>>() else {
        return;
    };
    let mut last = items.shown.lock().unwrap_or_else(|e| e.into_inner());
    let before = last.replace(now);
    if before.map(|b| b.exportable) != Some(now.exportable) {
        let _ = items.audio.set_enabled(now.exportable);
        let _ = items.midi.set_enabled(now.exportable);
        let _ = items.stems.set_enabled(now.exportable);
        let _ = items.dawproject.set_enabled(now.exportable);
        let _ = items.video.set_enabled(now.exportable);
        let _ = items.save.set_enabled(now.exportable);
    }
    let latch = |item: &CheckMenuItem<R>, on: Option<bool>| {
        let _ = item.set_enabled(on.is_some());
        let _ = item.set_checked(on == Some(true));
    };
    if before.map(|b| b.click) != Some(now.click) {
        latch(&items.click, now.click);
    }
    if before.map(|b| b.looping) != Some(now.looping) {
        latch(&items.looping, now.looping);
    }
    if before.map(|b| b.count_in) != Some(now.count_in) {
        for (bars, item) in items.count_in.iter().enumerate() {
            latch(item, now.count_in.map(|n| usize::from(n) == bars));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muda::accelerator::{Accelerator, Modifiers};
    /// The accelerators parse (tauri drops one that does not, silently).
    #[test]
    fn the_export_keys_parse() {
        for keys in [AUDIO_KEYS, MIDI_KEYS] {
            assert!(keys.parse::<muda::accelerator::Accelerator>().is_ok(), "{keys}");
        }
        assert_ne!(
            AUDIO_KEYS.parse::<muda::accelerator::Accelerator>().unwrap(),
            MIDI_KEYS.parse::<muda::accelerator::Accelerator>().unwrap()
        );
    }
    /// Every ⌘ key the page binds stays the page's: the export items take
    /// none of them. The page's chords (the Tracks band, the drum grid, the
    /// side panel, the keys' switch, a panel window) are plain ⌘ + a key;
    /// the export items hold ⇧, which the page's ⌘E (Split) refuses.
    #[test]
    fn the_export_keys_are_not_the_pages() {
        let transport = include_str!("../../src/ui/transport-ui.ts");
        let chords = transport
            .lines()
            .find(|l| l.contains("const CHORDS: Record<string, string> = {"))
            .expect("the band's chords");
        assert!(chords.contains("e: 'split'"), "⌘E is the band's Split");
        assert!(
            transport.contains("if (name === 'split' && event.shiftKey) return;"),
            "⇧⌘E is not Split: it reaches the menu"
        );
        for keys in [AUDIO_KEYS, MIDI_KEYS] {
            assert!(keys.contains("Shift+"), "{keys}");
        }
        let drums = include_str!("../../src/ui/drum-machine.ts");
        assert!(!drums.contains("k === 'e'"), "the drum grid has no ⌘E");
    }
    /// The page call is a guarded call of a fixed action: nothing runs
    /// before the page connects.
    #[test]
    fn menu_items_call_the_main_pages_menu() {
        assert_eq!(action(EXPORT_AUDIO), Some("export-audio"));
        assert_eq!(action(EXPORT_MIDI), Some("export-midi"));
        assert_eq!(action(EXPORT_STEMS), Some("export-stems"));
        assert_eq!(action(EXPORT_DAWPROJECT), Some("export-dawproject"));
        assert_eq!(action(EXPORT_VIDEO), Some("export-video"));
        assert_eq!(find(EXPORT_VIDEO).unwrap().keys, None, "Export video… takes no key");
        assert_eq!(action(OPEN_SONG_FILE), Some("open-song-file"));
        assert_eq!(action(SAVE_SONG_FILE), Some("save-song-file"));
        assert_eq!(action(IMPORT_MIDI_FILE), Some("import-midi-file"));
        assert_eq!(action(IMPORT_AUDIO_FILE), Some("import-audio-file"));
        assert_eq!(action(IMPORT_INSTRUMENT_FILE), Some("import-instrument-file"));
        assert_eq!(action(IMPORT_KIT_FILE), Some("import-kit-file"));
        assert_eq!(action(IMPORT_CHAIN_FILE), Some("import-chain-file"));
        assert_eq!((find(IMPORT_KIT_FILE).unwrap().keys, find(IMPORT_CHAIN_FILE).unwrap().keys), (None, None));
        assert_eq!(find(IMPORT_MIDI_FILE).unwrap().keys, None, "Import MIDI file… takes no key");
        assert_eq!(find(OPEN_SONG_FILE).unwrap().keys, Some("CmdOrCtrl+O"), "⌘O: Open song file…");
        assert_eq!(find(SAVE_SONG_FILE).unwrap().keys, Some("Shift+CmdOrCtrl+S"), "⇧⌘S: Save song as file…");
        assert_eq!(find(EXPORT_STEMS).unwrap().keys, None, "stems take no key: ⇧⌘E stays the mix's");
        assert_eq!(action("note-home"), Some("home"));
        assert_eq!(find("note-home").unwrap().keys, Some(HOME_KEYS));
        assert_eq!(by_action("tutorials").map(|i| i.id), Some(TUTORIALS), "the Help panel's key asks for it");
        assert!(TUTORIALS_URL.starts_with("https://prvctice.com/note/"));
        assert_eq!(action("quit"), None);
        assert_eq!(by_action("undo").map(|i| i.id), Some("note-undo"));
        assert_eq!(by_action("export-audio").map(|i| i.id), Some(EXPORT_AUDIO));
        assert!(by_action("note-undo").is_none() && by_action("eval(1)").is_none() && by_action("").is_none());
        assert_eq!(
            page_call("export-audio"),
            "window.NoteDesktop&&window.NoteDesktop.menu&&window.NoteDesktop.menu(\"export-audio\");"
        );
    }

    /// Every accelerator parses, none is a bare key (each holds ⌘), and no
    /// two items share one.
    #[test]
    fn every_accelerator_parses_and_holds_command() {
        let mut seen = Vec::new();
        for item in ITEMS {
            let Some(keys) = item.keys else { continue };
            let parsed: Accelerator = keys.parse().unwrap_or_else(|e| panic!("{} {keys}: {e:?}", item.id));
            assert!(
                parsed.modifiers().contains(Modifiers::META),
                "{} {keys}: a bare key or a key without ⌘",
                item.id
            );
            assert!(!seen.contains(&parsed), "{} {keys}: taken twice", item.id);
            seen.push(parsed);
        }
        // The items that must show no key: Space, Return and ⌫ are bare keys.
        for id in ["note-play-stop", "note-to-start", "note-delete"] {
            assert_eq!(find(id).unwrap().keys, None, "{id}");
        }
    }

    /// Ids and actions are stable, unique, and safe in a page call.
    #[test]
    fn ids_are_stable_and_unique() {
        for (i, a) in ITEMS.iter().enumerate() {
            assert_eq!(a.id, format!("note-{}", a.action), "an id is note- and its action");
            assert!(a.action.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{}", a.action);
            assert!(!a.label.is_empty());
            for b in &ITEMS[i + 1..] {
                assert_ne!(a.id, b.id);
            }
            assert_eq!(action(a.id), Some(a.action));
        }
        assert_eq!(ITEMS.iter().filter(|i| i.check).map(|i| i.id).collect::<Vec<_>>(), [CLICK, LOOP, COUNT_IN[0], COUNT_IN[1], COUNT_IN[2]]);
        assert_eq!(
            ITEMS.iter().filter_map(|i| i.edit.map(|c| (i.action, c))).collect::<Vec<_>>(),
            [("undo", "undo"), ("redo", "redo"), ("delete", "delete"), ("select-all", "selectAll")]
        );
        // Split is the Tracks band's, in the main window.
        assert_eq!(
            ITEMS.iter().filter(|i| i.front).map(|i| i.action).collect::<Vec<_>>(),
            ["undo", "redo", "duplicate", "delete", "select-all"]
        );
    }

    /// A key this menu shows that the page also binds means the same command
    /// in both: the band's chords (transport-ui.ts CHORDS), ⇧⌘Z (the band's
    /// redo), ⌘B (the side panel's drums) and the drum grid's ⌘D and ⌘Z.
    #[test]
    fn a_key_the_page_binds_means_the_same_in_the_menu() {
        let transport = include_str!("../../src/ui/transport-ui.ts");
        let chords = transport
            .lines()
            .find(|l| l.contains("const CHORDS: Record<string, string> = {"))
            .expect("the band's chords");
        let body = &chords[chords.find('{').unwrap() + 1..chords.rfind('}').unwrap()];
        let page: Vec<(String, String)> = body
            .split(',')
            .filter_map(|pair| {
                let (key, name) = pair.split_once(':')?;
                Some((key.trim().trim_matches('\'').to_lowercase(), name.trim().trim_matches('\'').to_owned()))
            })
            .collect();
        assert!(page.len() >= 10, "{page:?}");
        // The page's command names as this menu's actions.
        let same = |name: &str| match name {
            "selectAll" => "select-all".to_owned(),
            other => other.to_owned(),
        };
        for item in ITEMS {
            let Some(keys) = item.keys else { continue };
            let Some(key) = keys.strip_prefix("CmdOrCtrl+") else { continue }; // ⌘ alone
            if let Some((_, name)) = page.iter().find(|(k, _)| *k == key.to_lowercase()) {
                assert_eq!(same(name), item.action, "⌘{key}: the page's {name}, the menu's {}", item.action);
            }
        }
        // ⌘, ⌘N and the menu's other ⌘ keys are no chord of the band's.
        for free in [",", "b"] {
            assert!(!page.iter().any(|(k, _)| k == free), "⌘{free} is the band's");
        }
        assert!(transport.contains("if (lower === 'z' && event.shiftKey) name = 'redo';"), "⇧⌘Z is the band's redo");
        assert_eq!(find("note-redo").unwrap().keys, Some("Shift+CmdOrCtrl+Z"));
        // ⌘B and ⌘,: the side panel's drums and Settings.
        let side = include_str!("../../src/ui/side-panel.ts");
        assert!(side.contains("id = k === 'b' ? 'drums' : k === ',' ? 'settings' : null"), "the side panel's ⌘B and ⌘,");
        assert_eq!(find("note-view-drums").unwrap().keys, Some("CmdOrCtrl+B"));
        assert_eq!(find("note-settings").unwrap().keys, Some("CmdOrCtrl+,"));
        // The drum grid's chords: ⌘Z (undo), and the menu's own ⌘X, ⌘C, ⌘V, ⌘D and ⌘A; no ⌘B, ⌘E, ⌘R or ⌘,.
        let drums = include_str!("../../src/ui/drum-machine.ts");
        assert!(drums.contains("{x: 'cut', c: 'copy', v: 'paste', d: 'duplicate', a: 'selectAll'}"));
        for key in ["b", "e", "r", ","] {
            assert!(!drums.contains(&format!("k === '{key}'")), "the drum grid's ⌘{key}");
        }
    }

    #[test]
    fn an_editing_item_acts_in_a_focused_text_field_first() {
        let call = edit_call("undo", "undo");
        assert_eq!(
            call,
            r#"(function(){var e=document.activeElement;if(e&&e.closest&&e.closest("input,textarea,select,[contenteditable]:not([contenteditable=\"false\"])")){document.execCommand("undo");return;}window.NoteDesktop&&window.NoteDesktop.menu&&window.NoteDesktop.menu("undo");})();"#
        );
        assert!(edit_call("select-all", "selectAll").contains(r#"document.execCommand("selectAll")"#));
        // The page's own text-field test, so a key it leaves to a field reaches the field here.
        let page = include_str!("../../src/ui/edit-menu.ts");
        assert!(page.contains(&format!("TEXT_FIELDS = '{TEXT_FIELDS}'")), "edit-menu.ts TEXT_FIELDS");
    }

    /// Duplicate, Split and Delete follow the window in front, and the main
    /// window for what that one leaves out.
    #[test]
    fn the_edits_follow_the_window_in_front() {
        let edits = |duplicate, split, delete| Edits { duplicate, split, delete };
        let mut fronts = Fronts::default();
        assert_eq!(fronts.now(), [false; 3], "off until a page has said");
        fronts.said.insert("main".into(), edits(Some(true), Some(true), Some(false)));
        assert_eq!(fronts.now(), [true, true, false]);
        // The Drums window says its own two; Split stays the main window's.
        fronts.said.insert("panel-drums".into(), edits(Some(false), None, Some(true)));
        assert_eq!(fronts.now(), [true, true, false], "not in front yet");
        fronts.front = Some("panel-drums".into());
        assert_eq!(fronts.now(), [false, true, true]);
        // A window with no edits of its own.
        fronts.front = Some("panel-mixer".into());
        assert_eq!(fronts.now(), [true, true, false]);
        let said: Edits = serde_json::from_str(r#"{"duplicate":true,"delete":false}"#).unwrap();
        assert_eq!(said, edits(Some(true), None, Some(false)));
    }
}
