//! A library instrument as a file of its own (`.noteinstrument`; the format
//! is `rust/note-file`, `note_file::kinds::instrument`), and deleting one.
//!
//! - `desktop_instrument_file_export`: its row's Menu → Export as file…
//!   NOTE asks where, and the instrument's folder (definition, recordings,
//!   impulse files, its own characters) is packed beside the target and
//!   renamed over it (`song_file::save::write_replacing`).
//! - `desktop_instrument_file_import`: File → Import instrument file…, or
//!   the next file that came from Finder (a double-click, a drop on the
//!   Dock icon or on the window; they wait in `songs::State::instruments`).
//!   Imported as a song file's instruments are: checked whole, never over
//!   anything in the library (its id taken by another instrument: it
//!   arrives as `<id>-2` …), and the same file twice gives the one already
//!   there. The library's watcher then lists it like any new folder.
//! - `desktop_instrument_delete`: its row's Menu → Delete…, once the page
//!   has asked. The tracks of the open song that play it and the selection
//!   move to the stock Piano first (`Host::leave_instrument`: their notes
//!   stay), then its folder goes to the macOS Trash (recoverable). The
//!   library sees the folder gone and lets the engine release it (sounding
//!   notes finish, its recordings and its last good version go, its
//!   live-state entry goes); the audio never stops. Stock instruments are
//!   never deleted.
//!
//! QA runs and tests never touch the person's Trash: with
//! `NOTE_DESKTOP_QA_TRASH` set in a QA run the folder moves there instead.
use crate::song_file::{save, waiting};
use note_desktop_protocol::{
    self as wire, InstrumentDeleteQuestion, InstrumentDeleted, InstrumentFileImported, InstrumentFileSaved, SongFileSource, INSTRUMENT_FILE_EXTENSION,
};
use note_file::{About, DataDir, Error};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri_plugin_dialog::DialogExt;

/// The data folder as an instrument file sees it: the library where the app
/// keeps it (`NOTE_LIBRARY_DIR` or the data folder).
fn store(data_dir: &Path) -> DataDir {
    DataDir::with_library(data_dir, note_native_audio::library::Paths::resolve(data_dir).root)
}
fn instruments_dir(data_dir: &Path) -> PathBuf {
    note_native_audio::library::Paths::resolve(data_dir).instruments
}

/// An instrument file's failure in one sentence for the person.
pub fn sentence(error: &Error) -> String {
    match error {
        Error::Refused { entry, reason } if entry == "archive" => {
            format!("This file can't be imported: it {reason}.")
        }
        Error::Refused { entry, reason } => format!("This file can't be imported: {entry} {reason}."),
        Error::Newer { .. } => "This instrument was made with a newer NOTE. Update NOTE to import it.".into(),
        Error::Io { path, message } => format!("This file couldn't be read ({path}: {message})."),
    }
}

/// A file name from the instrument's name.
pub fn file_name(name: &str) -> String {
    format!("{}.{INSTRUMENT_FILE_EXTENSION}", note_native_audio::bounce::file_stem(name))
}

/// What the library lists for `id`, if it may be exported or deleted: a
/// library instrument of the person's own (never a stock one).
fn own_entry(desktop: &crate::Desktop, id: &str) -> Result<note_native_audio::library::Entry, String> {
    if !note_instrument::set::valid_id(id) {
        return Err("That is not an instrument in your library.".into());
    }
    let entry = desktop
        .library
        .as_ref()
        .and_then(|catalog| catalog.snapshot().entry(id).cloned())
        .ok_or("That instrument is no longer in your library.")?;
    if entry.bundled {
        return Err(format!("{} ships with NOTE and can't be changed here.", entry.name));
    }
    Ok(entry)
}

/// Pack library instrument `id` from `data_dir` into `target` (replacing it
/// whole, or leaving it as it was). Answers the file's length. File work.
pub fn export_to(id: &str, name: &str, data_dir: &Path, target: &Path, app_version: &str) -> Result<u64, String> {
    let store = store(data_dir);
    let about = About { title: name.trim().to_owned(), app_version: app_version.to_owned() };
    save::write_replacing(target, |out| note_file::pack_instrument(id, &store, &about, out).map(|_| ())).map_err(|e| {
        if e.contains("does not pass the library's check") {
            format!("“{name}” can't be saved as a file: it doesn't play now (see its row). Fix it, then try again.")
        } else {
            e.replace("The song file could not be written", "The instrument file could not be written")
        }
    })
}

/// Import the instrument file at `path` into `data_dir`'s library. File work.
pub fn import_from(path: &Path, data_dir: &Path) -> Result<InstrumentFileImported, String> {
    let file = File::open(path).map_err(|e| format!("This file couldn't be opened: {e}."))?;
    let mut store = store(data_dir);
    let run = || -> Result<InstrumentFileImported, Error> {
        let mut opened = note_file::inspect_instrument(BufReader::new(file))?;
        opened.verify()?;
        let plan = note_file::plan_import(&opened, &store)?;
        let existing = plan.reuses_everything();
        let done = note_file::apply_import(&mut opened, &plan, &mut store)?;
        let id = note_file::instrument_id(&done.document).ok_or_else(|| Error::refused("instrument.json", "names no instrument"))?;
        let definition = instruments_dir(data_dir).join(&id).join("definition.json");
        let name = std::fs::read(&definition)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|doc| doc["name"].as_str().map(str::to_owned))
            .unwrap_or_else(|| opened.manifest.title.clone());
        Ok(InstrumentFileImported { id, name, existing })
    };
    run().map_err(|e| sentence(&e))
}

/// Move `folder` to the Trash: the macOS Trash, or `scratch` (QA and tests).
pub fn trash(folder: &Path, scratch: Option<&Path>) -> Result<(), String> {
    match std::fs::symlink_metadata(folder) {
        Ok(_) => {}
        Err(_) => return Err("That instrument's folder is already gone.".into()),
    }
    if let Some(bin) = scratch {
        std::fs::create_dir_all(bin).map_err(|e| e.to_string())?;
        let name = folder.file_name().ok_or("That folder has no name.")?;
        let mut to = bin.join(name);
        for n in 2.. {
            if std::fs::symlink_metadata(&to).is_err() {
                break;
            }
            to = bin.join(format!("{} {n}", name.to_string_lossy()));
        }
        return std::fs::rename(folder, &to).map_err(|e| format!("The instrument couldn't be moved to the Trash: {e}."));
    }
    macos_trash(folder)
}

#[cfg(target_os = "macos")]
fn macos_trash(path: &Path) -> Result<(), String> {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    let text = std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "That folder's name can't be read.")?;
    objc2::rc::autoreleasepool(|_| unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: string];
        let manager: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let moved: Bool = msg_send![
            manager,
            trashItemAtURL: url,
            resultingItemURL: std::ptr::null_mut::<*mut AnyObject>(),
            error: &mut error
        ];
        if moved.as_bool() {
            Ok(())
        } else {
            Err("macOS couldn't move the instrument to the Trash. Nothing was deleted.".into())
        }
    })
}
#[cfg(not(target_os = "macos"))]
fn macos_trash(_path: &Path) -> Result<(), String> {
    Err("Deleting instruments needs macOS's Trash.".into())
}

/// QA only: a folder that stands in for the Trash.
pub(crate) fn qa_trash() -> Option<PathBuf> {
    std::env::var_os("NOTE_DESKTOP_QA_TRASH")
        .filter(|_| crate::in_qa_bundle() || std::env::var_os("NOTE_DESKTOP_QA_DIR").is_some())
        .map(PathBuf::from)
}
/// QA only: the instrument file an unattended import takes instead of asking.
fn qa_import() -> Option<PathBuf> {
    std::env::var_os("NOTE_DESKTOP_QA_IMPORT_INSTRUMENT")
        .filter(|_| crate::in_qa_bundle() || std::env::var_os("NOTE_DESKTOP_QA_DIR").is_some())
        .map(PathBuf::from)
}

fn checked(version: u32) -> Result<(), String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    Ok(())
}

/// Save library instrument `id` as a file. `None`: the save sheet was cancelled.
#[tauri::command]
pub async fn desktop_instrument_file_export(
    version: u32,
    id: String,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
) -> Result<Option<InstrumentFileSaved>, String> {
    checked(version)?;
    let entry = own_entry(&desktop, &id)?;
    let file = file_name(&entry.name);
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Export instrument as file")
        .set_file_name(&file)
        .add_filter("NOTE instrument", &[INSTRUMENT_FILE_EXTENSION])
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
    if !waiting::is_instrument_file(&target) {
        target.as_mut_os_string().push(format!(".{INSTRUMENT_FILE_EXTENSION}"));
    }
    let data_dir = desktop.data_dir.clone();
    let app_version = app.package_info().version.to_string();
    let path = target.clone();
    let name = entry.name.clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || export_to(&id, &name, &data_dir, &path, &app_version))
        .await
        .map_err(|e| e.to_string())??;
    let folder = target.parent().and_then(|p| p.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Some(InstrumentFileSaved { path: target.to_string_lossy().into_owned(), folder, bytes }))
}

/// Add an instrument file to the library: one NOTE asks for, or the next
/// one waiting from Finder. `None`: cancelled, or none was waiting.
#[tauri::command]
pub async fn desktop_instrument_file_import(
    version: u32,
    source: SongFileSource,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<Option<InstrumentFileImported>, String> {
    checked(version)?;
    let path = match source {
        SongFileSource::Waiting => songs.instruments.next(),
        SongFileSource::Choose => match qa_import() {
            Some(path) => Some(path),
            None => {
                let mut dialog = app
                    .dialog()
                    .file()
                    .set_title("Import instrument file")
                    .add_filter("NOTE instrument", &[INSTRUMENT_FILE_EXTENSION]);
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
    // The library's queue holds kit and chain files too (crate::library_files).
    if !waiting::is_instrument_file(&path) {
        let done = crate::library_files::import_any(path, &desktop).await?;
        return Ok(Some(InstrumentFileImported { id: done.id, name: done.name, existing: done.existing }));
    }
    let data_dir = desktop.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || import_from(&path, &data_dir))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
}

/// The open song's tracks (0-based, those it uses) that play instrument
/// `id`, as the session last published them: what Delete… moves to the
/// Piano (`Host::leave_instrument`).
pub fn tracks_playing(status: &note_native_window::session::Status, id: &str) -> Vec<usize> {
    let Some(looper) = status.audio.as_ref().and_then(|a| a.looper.as_ref()) else {
        return Vec::new();
    };
    let ids = &looper.instrument_ids;
    let in_use = looper.state.tracks_in_use.unwrap_or(ids.len()).min(ids.len());
    ids[..in_use]
        .iter()
        .enumerate()
        .filter(|(_, named)| named.as_deref() == Some(id))
        .map(|(track, _)| track)
        .collect()
}
fn track_words(tracks: &[usize]) -> String {
    match tracks {
        [one] => format!("Track {}", one + 1),
        [rest @ .., last] => format!(
            "Tracks {} and {}",
            rest.iter().map(|t| (t + 1).to_string()).collect::<Vec<_>>().join(", "),
            last + 1
        ),
        [] => String::new(),
    }
}
/// What Delete… asks about instrument `name`, which `tracks` of the open
/// song play.
pub fn delete_question(name: &str, tracks: &[usize]) -> InstrumentDeleteQuestion {
    let playing = match tracks.len() {
        0 => String::new(),
        1 => format!("{} of this song plays it and will play the Piano instead, keeping its notes. ", track_words(tracks)),
        _ => format!("{} of this song play it and will play the Piano instead, keeping their notes. ", track_words(tracks)),
    };
    InstrumentDeleteQuestion {
        message: format!("Delete the instrument “{name}”?"),
        detail: format!("{playing}It goes to the Trash, so you can still get it back from there."),
        tracks: tracks.iter().map(|t| *t as u32).collect(),
    }
}

/// The session did not answer the delete's track move in time: the move is
/// admitted and may still run (a song open can hold it), so the answer never
/// says that nothing happened (E4, second audit).
pub const LEAVE_TIMED_OUT: &str =
    "The session did not answer in time. The instrument was not deleted, but tracks that play it may still move to the Piano; try again.";
/// The Trash refused the folder after `moved` tracks had already gone to
/// the Piano: say so, instead of the Trash's own "Nothing was deleted."
pub fn trash_failed(error: &str, moved: &[usize]) -> String {
    if moved.is_empty() {
        return error.to_owned();
    }
    let error = error.trim_end_matches(" Nothing was deleted.");
    let verb = if moved.len() == 1 { "plays" } else { "play" };
    format!("{error} The instrument is still in your library; {} now {verb} the Piano.", track_words(moved))
}

/// What Delete… asks for library instrument `id`, worded here from the
/// session (any window can ask: a popped-out Sound panel does not know
/// the song's tracks).
#[tauri::command]
pub async fn desktop_instrument_delete_question(
    version: u32,
    id: String,
    desktop: tauri::State<'_, crate::Desktop>,
) -> Result<InstrumentDeleteQuestion, String> {
    checked(version)?;
    let entry = own_entry(&desktop, &id)?;
    Ok(delete_question(&entry.name, &tracks_playing(&desktop.handle.snapshot(), &id)))
}

/// Delete library instrument `id` (the page has asked first).
#[tauri::command]
pub async fn desktop_instrument_delete(
    version: u32,
    id: String,
    desktop: tauri::State<'_, crate::Desktop>,
) -> Result<InstrumentDeleted, String> {
    checked(version)?;
    let status = desktop.handle.snapshot();
    if crate::songs::passing(&status) {
        return Err("Stop recording before deleting an instrument.".into());
    }
    let entry = own_entry(&desktop, &id)?;
    let folder = instruments_dir(&desktop.data_dir).join(&id);
    if std::fs::symlink_metadata(&folder).is_err() {
        return Err(format!("“{}” is no longer in your library folder.", entry.name));
    }
    // Its tracks and the selection move to the Piano before it goes.
    let receiver = desktop.handle.request_leave_instrument(id.clone())?;
    let moved = tauri::async_runtime::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(5)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| LEAVE_TIMED_OUT.to_owned())??;
    let left = moved.clone();
    tauri::async_runtime::spawn_blocking(move || trash(&folder, qa_trash().as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| trash_failed(&e, &left))?;
    Ok(InstrumentDeleted { id, name: entry.name, tracks: moved.into_iter().map(|t| t as u32).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!("note-instrument-file-{name}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// A synthesized library instrument `id` in data folder `data`.
    fn instrument(data: &Path, id: &str, name: &str) {
        let mut doc: serde_json::Value = serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
        doc["id"] = json!(id);
        doc["name"] = json!(name);
        let dir = data.join("instruments").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("definition.json"), serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    }

    /// Delete…'s question names the tracks that play it, in plain words.
    /// E4 (second audit): a delete that fails after the tracks moved, or
    /// whose session answer came too late, never says nothing happened.
    #[test]
    fn a_failed_delete_says_what_already_moved() {
        let trashed = trash_failed("macOS couldn't move the instrument to the Trash. Nothing was deleted.", &[0, 2]);
        assert!(!trashed.contains("Nothing was deleted"), "{trashed}");
        assert!(trashed.contains("Tracks 1 and 3") && trashed.contains("Piano"), "{trashed}");
        let alone = trash_failed("macOS couldn't move the instrument to the Trash. Nothing was deleted.", &[]);
        assert!(alone.contains("Nothing was deleted"), "{alone}");
        assert!(LEAVE_TIMED_OUT.contains("may still") && !LEAVE_TIMED_OUT.contains("Nothing was deleted;"), "{LEAVE_TIMED_OUT}");
    }
    #[test]
    fn the_delete_question_names_the_tracks_that_play_it() {
        let none = delete_question("My reed", &[]);
        assert_eq!(none.message, "Delete the instrument “My reed”?");
        assert_eq!(none.detail, "It goes to the Trash, so you can still get it back from there.");
        let one = delete_question("My reed", &[1]);
        assert_eq!(
            one.detail,
            "Track 2 of this song plays it and will play the Piano instead, keeping its notes. It goes to the Trash, so you can still get it back from there."
        );
        assert_eq!(one.tracks, [1]);
        let three = delete_question("My reed", &[0, 2, 3]);
        assert!(three.detail.starts_with("Tracks 1, 3 and 4 of this song play it and will play the Piano instead, keeping their notes."), "{}", three.detail);
    }

    /// Exported in one data folder, imported in another: the same files;
    /// imported again: the one already there; into a library whose id is
    /// another instrument: renamed, that one untouched.
    #[test]
    fn an_instrument_exports_and_imports_without_overwriting() {
        let temp = Temp::new("round-trip");
        let (a, b) = (temp.0.join("a"), temp.0.join("b"));
        instrument(&a, "my-tines", "My tines");
        let file = temp.0.join(file_name("My tines"));
        assert!(file.ends_with("My tines.noteinstrument"));
        let bytes = export_to("my-tines", "My tines", &a, &file, "test").unwrap();
        assert_eq!(bytes, std::fs::metadata(&file).unwrap().len());
        let first = import_from(&file, &b).unwrap();
        assert_eq!(first, InstrumentFileImported { id: "my-tines".into(), name: "My tines".into(), existing: false });
        assert_eq!(
            std::fs::read(b.join("instruments/my-tines/definition.json")).unwrap(),
            std::fs::read(a.join("instruments/my-tines/definition.json")).unwrap()
        );
        assert!(import_from(&file, &b).unwrap().existing, "the same file twice: the one already there");
        let c = temp.0.join("c");
        instrument(&c, "my-tines", "Their tines");
        let renamed = import_from(&file, &c).unwrap();
        assert_eq!((renamed.id.as_str(), renamed.existing), ("my-tines-2", false));
        let theirs: serde_json::Value =
            serde_json::from_slice(&std::fs::read(c.join("instruments/my-tines/definition.json")).unwrap()).unwrap();
        assert_eq!(theirs["name"], "Their tines");
        // A stock id is never exported (it ships with every NOTE).
        let error = export_to("note-piano", "Piano", &a, &temp.0.join("Piano.noteinstrument"), "test").unwrap_err();
        assert!(error.contains("could not be written") || error.contains("can't"), "{error}");
        assert!(!temp.0.join("Piano.noteinstrument").exists());
    }

    #[test]
    fn a_file_that_is_not_an_instrument_file_is_refused_in_one_sentence() {
        let temp = Temp::new("refused");
        let path = temp.0.join("x.noteinstrument");
        std::fs::write(&path, b"not a NOTE file").unwrap();
        let said = import_from(&path, &temp.0.join("data")).unwrap_err();
        assert!(said.starts_with("This file can't be imported: ") && said.ends_with('.') && !said.contains('\n'), "{said}");
        assert!(!temp.0.join("data/instruments").exists() || std::fs::read_dir(temp.0.join("data/instruments")).unwrap().next().is_none());
        assert_eq!(
            sentence(&Error::Newer { what: "instrument".into() }),
            "This instrument was made with a newer NOTE. Update NOTE to import it."
        );
    }

    /// Deleting moves the folder whole (a scratch Trash here; never the
    /// person's): nothing is removed for good, and a second one with the
    /// same name is kept beside the first.
    #[test]
    fn a_deleted_instrument_goes_to_the_trash_whole() {
        let temp = Temp::new("trash");
        let bin = temp.0.join("Trash");
        for round in 0..2 {
            instrument(&temp.0, "my-tines", "My tines");
            trash(&temp.0.join("instruments/my-tines"), Some(&bin)).unwrap();
            assert!(!temp.0.join("instruments/my-tines").exists(), "round {round}");
        }
        assert!(bin.join("my-tines/definition.json").is_file());
        assert!(bin.join("my-tines 2/definition.json").is_file());
        assert!(trash(&temp.0.join("instruments/my-tines"), Some(&bin)).is_err(), "already gone");
    }
}
