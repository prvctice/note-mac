//! Song files (`.notesong`, the format is `rust/note-file`): the open song
//! saved into a file of its own, and a song file opened as a song.
//!
//! - `desktop_song_file_save`: File → Save song as file… ⇧⌘S and the song's
//!   ⋯ menu. The open song is saved first (the session's save barrier),
//!   NOTE asks where, and the file is packed beside the target and renamed
//!   over it ([`save`]).
//! - `desktop_song_file_open`: File → Open song file… ⌘O and the Home
//!   plate's key ask for a file; a file from Finder (a double-click, a drop
//!   on the Dock icon or on the window) waits until the page takes it
//!   ([`waiting`]). Both import it ([`open`]: never over anything in the
//!   data folder) and open it: the song the Library keeps already, or the
//!   new song it becomes (`Songs::adopt`).
//!
//! - `desktop_midi_import`: File → Import MIDI file… makes a new song from a
//!   Standard MIDI File ([`midi`]) and opens it.
//!
//! File work runs off the main thread; the open itself is the song list's
//! one transaction (`Songs::open_song`), as Library → Open runs it.
pub mod midi;
pub mod open;
pub mod save;
pub mod waiting;

pub use waiting::Waiting;

use note_desktop_protocol::{self as wire, MidiImported, SongFileOpened, SongFileSaved, SongFileSource, SONG_FILE_EXTENSION};
use note_file::{About, DataDir, SongAction};
use note_native_window::session::Status;
use note_native_window::songs::{Engine, Songs};
use std::path::{Path, PathBuf};
use tauri_plugin_dialog::DialogExt;

/// The data folder as a song file sees it: takes and samples in the data
/// folder, the library where the app keeps it (`NOTE_LIBRARY_DIR` or the
/// data folder).
fn store(data_dir: &Path) -> DataDir {
    DataDir::with_library(data_dir, note_native_audio::library::Paths::resolve(data_dir).root)
}

/// The commands' shared gate: the bridge's version, and a session that runs.
fn admitted(version: u32, desktop: &crate::Desktop) -> Result<Status, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let lifecycle = desktop.handle.lifecycle().phase();
    if !lifecycle.admits_commands() {
        return Err("NOTE is saving before closing.".into());
    }
    let status = desktop.handle.snapshot();
    if crate::delivery::phase(lifecycle, &status) == wire::SessionPhase::Starting {
        return Err("Your session is still loading. Try again in a moment.".into());
    }
    Ok(status)
}

/// A song file's name from the song's name.
fn file_name(name: &str) -> String {
    format!("{}.{SONG_FILE_EXTENSION}", note_native_audio::bounce::file_stem(name))
}

/// Save the open song as a song file. `name`: the song's name (the file's
/// default name and its title). `None`: the save sheet was cancelled.
#[tauri::command]
pub async fn desktop_song_file_save(
    version: u32,
    name: String,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<Option<SongFileSaved>, String> {
    let status = admitted(version, &desktop)?;
    if crate::songs::passing(&status) {
        return Err("Stop recording before saving the song.".into());
    }
    let mut engine = desktop.song_engine();
    let document = songs
        .with_list(move |list| list.save_open_song(&mut engine))
        .await?
        .ok_or("This song is empty: record something first.")?;

    let file = file_name(&name);
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Save song as file")
        .set_file_name(&file)
        .add_filter("NOTE song", &[SONG_FILE_EXTENSION])
        .set_can_create_directories(true);
    if let Some(window) = tauri::Manager::get_webview_window(&app, "main") {
        dialog = dialog.set_parent(&window);
    }
    let chosen = match crate::export::qa_folder().await? {
        Some(dir) => Some(dir.join(&file)),
        None => tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
            .await
            .map_err(|e| e.to_string())?
            .map(|f| f.into_path().map_err(|e| e.to_string()))
            .transpose()?,
    };
    let Some(mut target) = chosen else { return Ok(None) };
    if !waiting::is_song_file(&target) {
        target.as_mut_os_string().push(format!(".{SONG_FILE_EXTENSION}"));
    }

    let data_dir = desktop.data_dir.clone();
    let about = About { title: name.trim().to_owned(), app_version: app.package_info().version.to_string() };
    let path = target.clone();
    let (bytes, left_out) = tauri::async_runtime::spawn_blocking(move || {
        let store = store(&data_dir);
        let mut packed = None;
        let bytes = save::write_replacing(&path, |out| {
            packed = Some(note_file::pack_song(&document, &store, &about, out)?);
            Ok::<(), note_file::Error>(())
        })?;
        Ok::<_, String>((bytes, packed.map(|p| p.left_out).unwrap_or_default()))
    })
    .await
    .map_err(|e| e.to_string())??;
    let folder = target.parent().and_then(|p| p.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Some(SongFileSaved {
        path: target.to_string_lossy().into_owned(),
        folder,
        bytes,
        left_out: save::left_out_names(&left_out),
    }))
}

/// QA only: an unattended QA launch cannot answer the open sheet. With
/// NOTE_DESKTOP_QA_OPEN_SONG set it opens that file; a normal launch asks.
fn qa_song_file() -> Option<PathBuf> {
    crate::qa::var("NOTE_DESKTOP_QA_OPEN_SONG")
        .filter(|_| crate::qa::in_qa_bundle() || crate::qa::var("NOTE_DESKTOP_QA_DIR").is_some())
        .map(PathBuf::from)
}

/// Open a song file: one NOTE asks for, or the next one waiting from
/// Finder. `None`: the sheet was cancelled, or none was waiting.
#[tauri::command]
pub async fn desktop_song_file_open(
    version: u32,
    source: SongFileSource,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<Option<SongFileOpened>, String> {
    admitted(version, &desktop)?;
    let path = match source {
        SongFileSource::Waiting => songs.files.next(),
        SongFileSource::Choose => match qa_song_file() {
            Some(path) => Some(path),
            None => {
                let mut dialog = app
                    .dialog()
                    .file()
                    .set_title("Open song file")
                    .add_filter("NOTE song", &[SONG_FILE_EXTENSION]);
                if let Some(window) = tauri::Manager::get_webview_window(&app, "main") {
                    dialog = dialog.set_parent(&window);
                }
                tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
                    .await
                    .map_err(|e| e.to_string())?
                    .map(|f| f.into_path().map_err(|e| e.to_string()))
                    .transpose()?
            }
        },
    };
    let Some(path) = path else { return Ok(None) };
    let handle = desktop.handle.clone();
    let mut engine = desktop.song_engine();
    let data_dir = desktop.data_dir.clone();
    songs
        .with_list(move |list| {
            // Before anything is imported: the open song can be left now.
            crate::songs::admit_open(list, &handle)?;
            let imported = open::import(&path, &mut store(&data_dir))?;
            let mut opened = open_imported(list, &mut engine, imported)?;
            opened.notice = engine.notice();
            Ok(opened)
        })
        .await
        .map(Some)
}

/// Import a MIDI file as a new song and open it. `None`: the sheet was
/// cancelled.
#[tauri::command]
pub async fn desktop_midi_import(
    version: u32,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<Option<MidiImported>, String> {
    admitted(version, &desktop)?;
    let path = match crate::qa::var("NOTE_DESKTOP_QA_MIDI_SONG")
        .filter(|_| crate::qa::in_qa_bundle() || crate::qa::var("NOTE_DESKTOP_QA_DIR").is_some())
    {
        Some(path) => Some(PathBuf::from(path)),
        None => {
            let mut dialog = app.dialog().file().set_title("Import MIDI file").add_filter("MIDI file", &midi::EXTENSIONS);
            if let Some(window) = tauri::Manager::get_webview_window(&app, "main") {
                dialog = dialog.set_parent(&window);
            }
            tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
                .await
                .map_err(|e| e.to_string())?
                .map(|f| f.into_path().map_err(|e| e.to_string()))
                .transpose()?
        }
    };
    let Some(path) = path else { return Ok(None) };
    let handle = desktop.handle.clone();
    let mut engine = desktop.song_engine();
    songs
        .with_list(move |list| {
            crate::songs::admit_open(list, &handle)?;
            let song = midi::read(&path)?;
            midi::keep_and_open(list, &mut engine, song, &midi::title(&path))
        })
        .await
        .map(Some)
}

/// Open what an import left: the song the Library keeps already, or a new
/// song kept from its document. A new song that is kept but cannot open
/// yet stays in the Library, and the sentence says so.
pub fn open_imported(
    songs: &mut Songs,
    engine: &mut dyn Engine,
    imported: open::Imported,
) -> Result<SongFileOpened, String> {
    let open::Imported { document, song, title } = imported;
    let listed = |songs: &Songs, id: &str| songs.list().iter().any(|l| l.entry.id == id);
    let existing = match song {
        SongAction::Existing(id) if listed(songs, &id) => Some(id),
        _ => None,
    };
    let opened = |song: String, existing: bool, revision: Option<u64>| SongFileOpened { song, existing, title: title.clone(), revision, notice: None };
    if let Some(id) = existing {
        if id == songs.current() {
            return Ok(opened(id, true, None));
        }
        let revision = songs.open_song(&id, engine)?;
        return Ok(opened(id, true, Some(revision)));
    }
    let name = (!title.trim().is_empty()).then_some(title.as_str());
    let id = songs.adopt(&document, name)?;
    match songs.open_song(&id, engine) {
        Ok(revision) => Ok(opened(id, false, Some(revision))),
        Err(error) => Err(format!(
            "{} was added to your songs, but it couldn't open yet: {error}",
            name.map_or_else(|| "The song".to_owned(), |n| format!("“{n}”"))
        )),
    }
}

#[cfg(test)]
mod tests;
