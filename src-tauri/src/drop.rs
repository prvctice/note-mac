//! Files dragged from Finder. A drag over a window is handed to that
//! window's page as it moves (`NoteDesktop.fileDrag({phase, x, y, names, count})`, logical px), and the page says which
//! drum row is under the pointer (`desktop_drop_target`, `voice` or null) while the Drums grid shows there. The drop is
//! routed here, by what the page last said:
//!
//! - over a drum row: the first file goes on that pad (`DrumSampleAction::SetPadSample`, one undo step; a refused file
//!   comes back as the sampler's notice); the page is told the voice and how many files came, to say so;
//! - over the Tracks lanes (the page names the lane and the beat): the audio files come onto tracks there
//!   (`Host::import_audio`), in any window that shows lanes;
//! - song files (`.notesong`) on the main window: they open, as File → Open song file… opens one (they wait for the page
//!   in crate::song_file::waiting); instrument, kit and chain files (`.noteinstrument`, `.notekit`, `.notechain`)
//!   likewise join the library, as File → Import instrument file… / Import kit… / Import chain… add one
//!   (crate::library_files);
//! - anywhere else in the main window: what a drop did before, an instrument from the recording (make.rs);
//! - anywhere else in a panel's window: nothing, as before.
//!
//! The page never sees a path while dragging (only the files' names); the path goes straight to the engine.
//! "Load a sound…" opens the native chooser (`desktop_pick_drum_sound`) with the pad's file types and answers the chosen
//! file's path to the page, which asks for it as Message::DrumSample. "Import audio file…" opens the chooser
//! (`desktop_import_audio`) and brings what was chosen onto the lane the page named; its paths stay here.
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The files a pad takes (the sampler's decoders: WAV, AIFF, FLAC), as the chooser offers them.
pub const PAD_EXTENSIONS: [&str; 6] = ["wav", "wave", "aif", "aiff", "aifc", "flac"];
/// The chooser's one filter.
pub fn pad_filter() -> (&'static str, &'static [&'static str]) {
    ("Sounds (WAV, AIFF, FLAC)", &PAD_EXTENSIONS)
}

/// The files a track takes, as the chooser offers them.
pub const AUDIO_EXTENSIONS: [&str; 10] = ["wav", "wave", "aif", "aiff", "aifc", "flac", "mp3", "m4a", "aac", "caf"];

/// A place on the Tracks lanes: the lane (none over the drum lane: the first empty track) and the song beat.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Lane {
    pub lane: Option<u8>,
    pub at: f64,
}
/// What the page says is under the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Target {
    pub voice: Option<u8>,
    pub lane: Option<Lane>,
}

/// Where a drop goes.
#[derive(Debug, PartialEq)]
pub enum Route {
    /// The first file on this pad; `count` files came.
    Pad { voice: u8, path: PathBuf, count: usize },
    /// These files onto tracks, at this place on the lanes.
    Audio { lane: Lane, paths: Vec<PathBuf> },
    /// Song and instrument files, to open or import (the main window's drop): only those among what came.
    SongFiles(Vec<PathBuf>),
    /// An instrument from the recordings (the main window's drop, as before).
    Maker,
    /// Nothing (a panel's window, away from the grid; or no files).
    Nothing,
}
/// The drop's route: what the page last named under the pointer, else the window's own behaviour.
pub fn route(target: Target, paths: &[PathBuf], main_window: bool) -> Route {
    if paths.is_empty() {
        return Route::Nothing;
    }
    let songs: Vec<PathBuf> = paths.iter().filter(|p| note_file(p)).cloned().collect();
    if !songs.is_empty() {
        return if main_window { Route::SongFiles(songs) } else { Route::Nothing };
    }
    if let Some(lane) = target.lane {
        return Route::Audio { lane, paths: paths.to_vec() };
    }
    match target.voice {
        Some(voice) if usize::from(voice) < 12 => Route::Pad { voice, path: paths[0].clone(), count: paths.len() },
        _ if main_window => Route::Maker,
        _ => Route::Nothing,
    }
}

/// A song or library file (instrument, kit, chain), by its name.
fn note_file(path: &Path) -> bool {
    crate::song_file::waiting::is_song_file(path) || crate::song_file::waiting::is_library_file(path)
}
/// Whether song or instrument files are among the dragged files (no "make an instrument" line for them).
pub fn song_files(paths: &[PathBuf]) -> bool {
    paths.iter().any(|p| note_file(p))
}

/// What the page sees of a dragged file: its name only.
pub fn names(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).take(32).collect()
}
/// The page's call for one phase of a drag (`x`, `y` logical px in the window's page; None: no position), or for a drop
/// the engine could not take (`refused`: the page says so).
pub fn page_call(phase: &str, at: Option<(f64, f64)>, paths: &[PathBuf], voice: Option<u8>, alt: bool) -> String {
    let (x, y) = at.map_or((None, None), |(x, y)| (Some(x), Some(y)));
    let e = json!({"phase": phase, "x": x, "y": y, "names": names(paths), "count": paths.len(), "voice": voice, "alt": alt});
    format!("window.NoteDesktop&&window.NoteDesktop.fileDrag&&window.NoteDesktop.fileDrag({e});")
}

/// Whether ⌥ is held now (it places a file off the grid, as it does a dragged part): a drag from Finder brings the
/// page no modifiers of its own.
pub fn option_down() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2::{class, msg_send};
        const OPTION: usize = 1 << 19;
        let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
        flags & OPTION != 0
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// Each window's drag: the row its page names, and the files held over it.
#[derive(Default)]
pub struct Drags {
    windows: Mutex<HashMap<String, Drag>>,
}
#[derive(Default)]
struct Drag {
    target: Target,
    paths: Vec<PathBuf>,
}
impl Drags {
    pub fn enter(&self, window: &str, paths: &[PathBuf]) {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        w.insert(window.to_owned(), Drag { target: Target::default(), paths: paths.to_vec() });
    }
    pub fn paths(&self, window: &str) -> Vec<PathBuf> {
        self.windows.lock().unwrap_or_else(|e| e.into_inner()).get(window).map(|d| d.paths.clone()).unwrap_or_default()
    }
    /// The page named a row or a lane (or neither). Answers whether there being one changed.
    pub fn target(&self, window: &str, target: Target) -> bool {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let d = w.entry(window.to_owned()).or_default();
        let named = |t: &Target| t.voice.is_some() || t.lane.is_some();
        let changed = named(&d.target) != named(&target);
        d.target = target;
        changed
    }
    /// The drag ended (a drop or a leave): what the page last named.
    pub fn end(&self, window: &str) -> Target {
        self.windows.lock().unwrap_or_else(|e| e.into_inner()).remove(window).map(|d| d.target).unwrap_or_default()
    }
}

/// The page names the drum row or the lane under a dragged file (null: neither).
#[tauri::command]
pub fn desktop_drop_target(
    webview: tauri::Webview,
    state: tauri::State<'_, crate::Desktop>,
    version: u32,
    voice: Option<u8>,
    lane: Option<Lane>,
) -> Result<(), String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    if voice.is_some_and(|v| v >= 12) {
        return Err("That is not a drum pad.".into());
    }
    if lane.is_some_and(|l| l.lane.is_some_and(|t| usize::from(t) >= note_core::config::TRACK_COUNT) || !l.at.is_finite()) {
        return Err("That is not a lane.".into());
    }
    let label = webview.label().to_owned();
    if state.drags.target(&label, Target { voice, lane }) && label == "main" {
        // Over a row or a lane the instrument maker's "Drop to make an instrument" hint steps aside; off it, it comes back.
        if voice.is_some() || lane.is_some() {
            state.maker.left();
        } else {
            state.maker.hovering(&state.drags.paths(&label));
        }
    }
    Ok(())
}

/// "Load a sound…": the native chooser with the pad's file types. Answers the chosen file's path (null: cancelled).
#[tauri::command]
pub async fn desktop_pick_drum_sound(app: tauri::AppHandle, webview: tauri::Webview, version: u32) -> Result<Option<String>, String> {
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let (what, extensions) = pad_filter();
    let mut dialog = app.dialog().file().set_title("Load a sound").add_filter(what, extensions);
    if let Some(window) = app.get_webview_window(webview.label()) {
        dialog = dialog.set_parent(&window);
    }
    let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file()).await.map_err(|e| e.to_string())?;
    Ok(chosen.and_then(|f| f.into_path().ok()).map(|p: PathBuf| p.to_string_lossy().into_owned()))
}

/// "Import audio file…": the native chooser, several files at once; what is chosen comes onto the named lane.
#[tauri::command]
pub async fn desktop_import_audio(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    state: tauri::State<'_, crate::Desktop>,
    version: u32,
    target: Lane,
) -> Result<(), String> {
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let mut dialog = app.dialog().file().set_title("Import audio file").add_filter("Audio", &AUDIO_EXTENSIONS);
    if let Some(window) = app.get_webview_window(webview.label()) {
        dialog = dialog.set_parent(&window);
    }
    let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_files()).await.map_err(|e| e.to_string())?;
    let paths: Vec<PathBuf> = chosen.into_iter().flatten().filter_map(|f| f.into_path().ok()).collect();
    if paths.is_empty() {
        return Ok(());
    }
    state.handle.request_audio_import(paths, target.lane.map(usize::from), target.at)
}

/// The pad's file types, as the chooser and a drop see them (a check for the page's words, not the engine's).
#[cfg(test)]
pub fn pad_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| PAD_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|n| PathBuf::from(format!("/Users/me/Sounds/{n}"))).collect()
    }

    fn row(voice: u8) -> Target {
        Target { voice: Some(voice), lane: None }
    }
    /// A file over a lane comes onto a track there, in any window that shows lanes; a song file still opens.
    #[test]
    fn a_drop_on_a_lane_brings_the_audio_onto_a_track() {
        let lane = Lane { lane: Some(1), at: 8.0 };
        let target = Target { voice: None, lane: Some(lane) };
        let files = p(&["loop.mp3", "vocal.m4a"]);
        assert_eq!(route(target, &files, true), Route::Audio { lane, paths: files.clone() });
        assert_eq!(route(target, &files, false), Route::Audio { lane, paths: files.clone() });
        let song = p(&["Night drive.notesong"]);
        assert_eq!(route(target, &song, true), Route::SongFiles(song.clone()));
    }
    #[test]
    fn a_drop_on_a_row_goes_on_that_pad_the_first_file_only() {
        let files = p(&["clap-07.wav", "kick.aiff", "hat.flac"]);
        assert_eq!(route(row(2), &files, true), Route::Pad { voice: 2, path: files[0].clone(), count: 3 });
        // In a panel's window too (the Drums window popped out).
        assert_eq!(route(row(11), &files[..1], false), Route::Pad { voice: 11, path: files[0].clone(), count: 1 });
    }
    #[test]
    fn a_drop_elsewhere_does_what_it_did() {
        let files = p(&["guitar.wav"]);
        assert_eq!(route(Target::default(), &files, true), Route::Maker);
        assert_eq!(route(Target::default(), &files, false), Route::Nothing);
        // A row that is no pad is no row.
        assert_eq!(route(row(12), &files, true), Route::Maker);
        assert_eq!(route(row(3), &[], true), Route::Nothing);
    }
    /// A song file dropped on the main window opens, wherever it lands (over a drum row too: a song is no pad sound);
    /// in a panel's window it does nothing.
    #[test]
    fn a_dropped_song_file_opens() {
        let files = p(&["Night drive.notesong", "kick.wav", "Two.NoteSong"]);
        let songs = vec![files[0].clone(), files[2].clone()];
        assert_eq!(route(Target::default(), &files, true), Route::SongFiles(songs.clone()));
        assert_eq!(route(row(3), &files, true), Route::SongFiles(songs));
        assert_eq!(route(row(3), &files[..1], false), Route::Nothing);
        assert!(song_files(&files) && !song_files(&files[1..2]));
        // An instrument file is taken the same way (it joins the library).
        let files = p(&["Reed.noteinstrument", "kick.wav"]);
        assert_eq!(route(row(3), &files, true), Route::SongFiles(vec![files[0].clone()]));
        assert!(song_files(&files));
        // Kit and chain files too, even dropped over a drum row (a kit is no pad sound).
        let files = p(&["Basement.notekit", "Late night.notechain", "snare.wav"]);
        assert_eq!(route(row(3), &files, true), Route::SongFiles(files[..2].to_vec()));
    }
    #[test]
    fn the_target_is_per_window_and_ends_with_the_drag() {
        let d = Drags::default();
        d.enter("main", &p(&["a.wav"]));
        assert!(d.target("main", row(4)));
        assert!(!d.target("main", row(4)), "the same row is no change");
        assert!(d.target("panel-drums", row(1)));
        assert_eq!(d.end("main"), row(4));
        assert_eq!(d.end("main"), Target::default(), "a new drag starts with no row");
        assert_eq!(d.end("panel-drums"), row(1));
    }
    #[test]
    fn the_page_sees_names_never_paths() {
        let call = page_call("over", Some((120.0, 340.5)), &p(&["clap-07.wav", "b.wav"]), None, false);
        assert!(call.contains("\"names\":[\"clap-07.wav\",\"b.wav\"]"), "{call}");
        assert!(call.contains("\"count\":2") && call.contains("\"x\":120.0") && call.contains("\"phase\":\"over\""), "{call}");
        assert!(!call.contains("/Users/me"), "{call}");
        assert!(call.starts_with("window.NoteDesktop&&"));
    }
    #[test]
    fn the_chooser_offers_what_a_pad_plays() {
        let (what, extensions) = pad_filter();
        assert!(what.contains("WAV") && what.contains("AIFF") && what.contains("FLAC"));
        for e in ["wav", "aiff", "aif", "flac"] {
            assert!(extensions.contains(&e), "{e}");
            assert!(pad_file(Path::new(&format!("x.{}", e.to_uppercase()))), "{e}");
        }
        for e in ["mp3", "m4a", "ogg", "caf", "txt"] {
            assert!(!extensions.contains(&e) && !pad_file(Path::new(&format!("x.{e}"))), "{e}");
        }
        // The chooser and the instrument maker take the same recordings.
        assert_eq!(extensions, &crate::make::EXTENSIONS[..]);
    }
}
