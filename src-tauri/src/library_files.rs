//! Everything else a person makes as a file of its own, beside the song files
//! (`song_file/`) and instrument files (`instrument_file.rs`):
//!
//! - **Drum kits** (`.notekit`, `note_file::kinds::kit`): the kit's Menu → Export kit… packs one of the person's kits
//!   with the samples its pads play; File → Import kit… (and the kit Menu's Import kit…, a Finder double-click, a drop
//!   on the window) adds one. Its samples join the data folder's store by hash (a sample a song file brought is the
//!   same sample: reused), then the session adopts the kit (`DrumSampleAction::AdoptKit`): the kept kit with the very
//!   same sound is the answer, else a new kit, never over another, its name made unique. Delete kit… moves its file to the
//!   macOS Trash.
//! - **Saved rack chains** (`.notechain`, plain `note.chain/1` JSON, `note_file::kinds::chain`): the Mixer's chain
//!   chooser gives each of the person's chains a Menu (Rename…, Export as file…, Delete…) and an Import chain… (also
//!   File → Import chain…, Finder, a drop). After each change the session reads the folder again
//!   (`RackAction::ReadChains`); a strip that loaded a chain holds its own copy of the units, so no song changes.
//!   Delete… moves the file to the macOS Trash (recoverable). Shipped chains are never renamed or deleted.
//! - **Characters** (`.notecharacter`, plain `note.character/1` JSON, `note_file::kinds::character`): exported and
//!   imported where characters are listed (the hidden pro view's sound page) and nowhere else; the library watcher and
//!   the MCP server read the folder they land in.
//! - **Save sound as instrument…** (a track's ⋯ Menu): the session turns the track's sound into a definition
//!   (`Host::saved_sound`) and `note_native_audio::saved_instrument::install` writes it as a new library folder.
//! - **Files from Finder** wait with the instrument files (`songs::State::instruments`); the page takes the next with
//!   `desktop_library_file_import`.
//!
//! Every refusal is one plain sentence. QA runs never ask: `NOTE_DESKTOP_QA_IMPORT_KIT` / `_CHAIN` / `_CHARACTER`
//! name the file an import takes, `NOTE_DESKTOP_QA_EXPORT_DIR` the folder an export writes to, and
//! `NOTE_DESKTOP_QA_TRASH` stands in for the Trash.
use crate::song_file::{save, waiting};
use note_desktop_protocol::{
    self as wire, InstrumentFileSaved, LibraryFileImported, LibraryFileKind, SongFileSource, CHAIN_FILE_EXTENSION,
    CHARACTER_FILE_EXTENSION, KIT_FILE_EXTENSION,
};
use note_file::kinds::{chain, character};
use note_file::{About, DataDir};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri_plugin_dialog::DialogExt;

fn checked(version: u32) -> Result<(), String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    Ok(())
}
fn paths(data_dir: &Path) -> note_native_audio::library::Paths {
    note_native_audio::library::Paths::resolve(data_dir)
}
/// The person's saved chains (`<library>/chains`).
pub fn chains_dir(data_dir: &Path) -> PathBuf {
    paths(data_dir).root.join("chains")
}
fn kits(data_dir: &Path) -> note_native_audio::drum_sample::Kits {
    note_native_audio::drum_sample::Kits::new(data_dir.join("drum-kits"))
}
/// A file name from a thing's name and its kind's extension.
pub fn file_name(name: &str, extension: &str) -> String {
    format!("{}.{extension}", note_native_audio::bounce::file_stem(name))
}
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(extension))
}
/// QA only: the file an unattended import of `kind` takes instead of asking.
fn qa_import(kind: &str) -> Option<PathBuf> {
    crate::qa::var(&format!("NOTE_DESKTOP_QA_IMPORT_{kind}"))
        .filter(|_| crate::qa::in_qa_bundle() || crate::qa::var("NOTE_DESKTOP_QA_DIR").is_some())
        .map(PathBuf::from)
}

/// Ask where to save (`title`, a `filter` of `extension`), starting at `file`; `None`: cancelled.
async fn ask_save(app: &tauri::AppHandle, title: &str, file: &str, filter: &str, extension: &'static str) -> Result<Option<PathBuf>, String> {
    let mut dialog = app.dialog().file().set_title(title).set_file_name(file).add_filter(filter, &[extension]).set_can_create_directories(true);
    if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
        dialog = dialog.set_parent(&window);
    }
    let chosen = match crate::export::qa_folder().await? {
        Some(dir) => Some(dir.join(file)),
        None => tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
            .await
            .map_err(|e| e.to_string())?
            .map(|f| f.into_path().map_err(|e| e.to_string()))
            .transpose()?,
    };
    Ok(chosen.map(|mut target| {
        if !has_extension(&target, extension) {
            target.as_mut_os_string().push(format!(".{extension}"));
        }
        target
    }))
}
/// Ask which file to import (`title`, a `filter` of `extension`); `None`: cancelled.
async fn ask_open(app: &tauri::AppHandle, title: &str, filter: &str, extension: &'static str, qa: &str) -> Result<Option<PathBuf>, String> {
    if let Some(path) = qa_import(qa) {
        return Ok(Some(path));
    }
    let mut dialog = app.dialog().file().set_title(title).add_filter(filter, &[extension]);
    if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
        dialog = dialog.set_parent(&window);
    }
    tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
        .await
        .map_err(|e| e.to_string())?
        .map(|f| f.into_path().map_err(|e| e.to_string()))
        .transpose()
}
fn saved(target: &Path, bytes: u64) -> InstrumentFileSaved {
    let folder = target.parent().and_then(|p| p.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    InstrumentFileSaved { path: target.to_string_lossy().into_owned(), folder, bytes }
}
fn written_as(error: String, what: &str) -> String {
    error.replace("The song file could not be written", &format!("The {what} file could not be written"))
}

// ===== Kits

/// Pack the person's kit `id` from `data_dir` (its samples from the store) into `target`. File work.
pub fn export_kit(id: &str, data_dir: &Path, target: &Path, app_version: &str) -> Result<u64, String> {
    let kit = kits(data_dir).get(id).ok_or("That kit is no longer one of yours. Built-in kits ship with every NOTE.")?;
    let about = About { title: kit.name.clone(), app_version: app_version.to_owned() };
    let store = DataDir::new(data_dir);
    save::write_replacing(target, |out| note_file::pack_kit(&kit.name, &kit.sound, &store, &about, out).map(|_| ()))
        .map_err(|e| written_as(e, "kit"))
}
/// Read the kit file at `path` and bring its samples into `data_dir`'s store (never over anything): the kit it
/// carries, to adopt. File work.
pub fn import_kit_samples(path: &Path, data_dir: &Path) -> Result<note_file::kinds::kit::Kit, String> {
    let file = File::open(path).map_err(|e| format!("This file couldn't be opened: {e}."))?;
    let mut store = DataDir::new(data_dir);
    let run = || -> Result<note_file::kinds::kit::Kit, note_file::Error> {
        let mut opened = note_file::inspect_kit(BufReader::new(file))?;
        opened.verify()?;
        let plan = note_file::plan_import(&opened, &store)?;
        note_file::apply_import(&mut opened, &plan, &mut store)?;
        Ok(note_file::kit_of(&opened).cloned().expect("a kit file's kit"))
    };
    run().map_err(|e| match e {
        note_file::Error::Newer { .. } => "This kit was made with a newer NOTE. Update NOTE to import it.".into(),
        other => crate::instrument_file::sentence(&other),
    })
}
/// Move the person's kit `id` to the Trash (`scratch`: QA and tests); the session then reads the folder again
/// (`DrumSampleAction::ReadKits`). File work.
pub fn delete_kit(id: &str, data_dir: &Path, scratch: Option<&Path>) -> Result<String, String> {
    kits(data_dir).delete(id, |file| note_native_audio::trash::move_to_trash(file, scratch))
}
/// Import the kit file at `path`: its samples, then the kit through the session (`AdoptKit`).
async fn import_kit(path: PathBuf, desktop: &crate::Desktop) -> Result<LibraryFileImported, String> {
    let data_dir = desktop.data_dir.clone();
    let kit = tauri::async_runtime::spawn_blocking(move || import_kit_samples(&path, &data_dir)).await.map_err(|e| e.to_string())??;
    let name = kit.name.clone();
    let reply = desktop.handle.request_drum_sample(note_native_audio::control::DrumSampleAction::AdoptKit { name: kit.name, sound: kit.sound })?;
    let receipt = tauri::async_runtime::spawn_blocking(move || reply.recv_timeout(Duration::from_secs(5)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "The session did not answer. Try the import again.".to_owned())??;
    let id = receipt.kit.unwrap_or_default();
    let shown = kits(&desktop.data_dir).get(&id).map_or(name, |k| k.name);
    Ok(LibraryFileImported { kind: LibraryFileKind::Kit, id, name: shown, existing: receipt.existed })
}

/// Save the person's kit `id` as a file. `None`: the save sheet was cancelled.
#[tauri::command]
pub async fn desktop_kit_file_export(version: u32, id: String, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<InstrumentFileSaved>, String> {
    checked(version)?;
    let kit = kits(&desktop.data_dir).get(&id).ok_or("That kit is no longer one of yours. Built-in kits ship with every NOTE.")?;
    let file = file_name(&kit.name, KIT_FILE_EXTENSION);
    let Some(target) = ask_save(&app, "Export kit", &file, "NOTE drum kit", KIT_FILE_EXTENSION).await? else { return Ok(None) };
    let (data_dir, app_version, path) = (desktop.data_dir.clone(), app.package_info().version.to_string(), target.clone());
    let bytes = tauri::async_runtime::spawn_blocking(move || export_kit(&id, &data_dir, &path, &app_version)).await.map_err(|e| e.to_string())??;
    Ok(Some(saved(&target, bytes)))
}
/// Add a kit file to the person's kits. `None`: cancelled.
#[tauri::command]
pub async fn desktop_kit_file_import(version: u32, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<LibraryFileImported>, String> {
    checked(version)?;
    let Some(path) = ask_open(&app, "Import kit", "NOTE drum kit", KIT_FILE_EXTENSION, "KIT").await? else { return Ok(None) };
    import_kit(path, &desktop).await.map(Some)
}

// ===== Chains

/// The session reads the chains folder again (best effort: a session not running reads it when it starts).
async fn reread_chains(desktop: &crate::Desktop) {
    let Ok(reply) = desktop.handle.request_rack(note_core::rack::RackAction::ReadChains, None) else { return };
    let _ = tauri::async_runtime::spawn_blocking(move || reply.recv_timeout(Duration::from_secs(5))).await;
}
/// Write the person's chain `id` to `target`. File work.
pub fn export_chain(id: &str, data_dir: &Path, target: &Path) -> Result<u64, String> {
    let doc = chain::get(&chains_dir(data_dir), id).ok_or("That chain is no longer one of yours. Shipped chains come with every NOTE.")?;
    save::write_replacing(target, |out| out.write_all(&chain::file_bytes(&doc))).map_err(|e| written_as(e, "chain"))
}
/// Add the chain file at `path` to `data_dir`'s chains. File work.
pub fn import_chain(path: &Path, data_dir: &Path) -> Result<LibraryFileImported, String> {
    let bytes = read_small(path)?;
    let done = chain::import(&bytes, &chains_dir(data_dir))?;
    Ok(LibraryFileImported { kind: LibraryFileKind::Chain, id: done.id, name: done.name, existing: done.existing })
}
/// Move the person's chain `id` to the Trash (`scratch`: QA and tests). File work.
pub fn delete_chain(id: &str, data_dir: &Path, scratch: Option<&Path>) -> Result<String, String> {
    let dir = chains_dir(data_dir);
    let doc = chain::get(&dir, id).ok_or("That chain is no longer one of yours. Shipped chains can't be deleted.")?;
    crate::instrument_file::trash(&dir.join(format!("{id}.json")), scratch)
        .map_err(|_| "macOS couldn't move the chain to the Trash. Nothing was deleted.".to_owned())?;
    Ok(doc.name)
}
fn read_small(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("This file couldn't be opened: {e}."))?;
    let mut bytes = Vec::new();
    use std::io::Read;
    file.take(note_file::limits::MAX_JSON + 1).read_to_end(&mut bytes).map_err(|e| format!("This file couldn't be read: {e}."))?;
    Ok(bytes)
}

/// Save the person's chain `id` as a file. `None`: cancelled.
#[tauri::command]
pub async fn desktop_chain_file_export(version: u32, id: String, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<InstrumentFileSaved>, String> {
    checked(version)?;
    let doc = chain::get(&chains_dir(&desktop.data_dir), &id).ok_or("That chain is no longer one of yours. Shipped chains come with every NOTE.")?;
    let file = file_name(&doc.name, CHAIN_FILE_EXTENSION);
    let Some(target) = ask_save(&app, "Export chain", &file, "NOTE effects chain", CHAIN_FILE_EXTENSION).await? else { return Ok(None) };
    let (data_dir, path) = (desktop.data_dir.clone(), target.clone());
    let bytes = tauri::async_runtime::spawn_blocking(move || export_chain(&id, &data_dir, &path)).await.map_err(|e| e.to_string())??;
    Ok(Some(saved(&target, bytes)))
}
/// Add a chain file to the person's chains. `None`: cancelled.
#[tauri::command]
pub async fn desktop_chain_file_import(version: u32, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<LibraryFileImported>, String> {
    checked(version)?;
    let Some(path) = ask_open(&app, "Import chain", "NOTE effects chain", CHAIN_FILE_EXTENSION, "CHAIN").await? else { return Ok(None) };
    let data_dir = desktop.data_dir.clone();
    let done = tauri::async_runtime::spawn_blocking(move || import_chain(&path, &data_dir)).await.map_err(|e| e.to_string())??;
    reread_chains(&desktop).await;
    Ok(Some(done))
}
/// Rename the person's chain `id` (its id stays).
#[tauri::command]
pub async fn desktop_chain_rename(version: u32, id: String, name: String, desktop: tauri::State<'_, crate::Desktop>) -> Result<LibraryFileImported, String> {
    checked(version)?;
    let dir = chains_dir(&desktop.data_dir);
    let doc = tauri::async_runtime::spawn_blocking(move || chain::rename(&dir, &id, &name)).await.map_err(|e| e.to_string())??;
    reread_chains(&desktop).await;
    Ok(LibraryFileImported { kind: LibraryFileKind::Chain, id: doc.id, name: doc.name, existing: true })
}
/// Delete the person's chain `id` (the page has asked first): its file goes to the Trash.
#[tauri::command]
pub async fn desktop_chain_delete(version: u32, id: String, desktop: tauri::State<'_, crate::Desktop>) -> Result<LibraryFileImported, String> {
    checked(version)?;
    let data_dir = desktop.data_dir.clone();
    let chain_id = id.clone();
    let name = tauri::async_runtime::spawn_blocking(move || delete_chain(&chain_id, &data_dir, crate::instrument_file::qa_trash().as_deref()))
        .await
        .map_err(|e| e.to_string())??;
    reread_chains(&desktop).await;
    Ok(LibraryFileImported { kind: LibraryFileKind::Chain, id, name, existing: false })
}

// ===== Characters (the pro view)

/// Write library character `id` to `target`, its document as the library keeps it. File work.
pub fn export_character(id: &str, data_dir: &Path, target: &Path) -> Result<u64, String> {
    if !note_core::loop_format::valid_character_id(id) {
        return Err("That is not a character in your library.".into());
    }
    let bytes = std::fs::read(paths(data_dir).characters.join(format!("{id}.json")))
        .map_err(|_| "That character is not in your library (shipped ones come with every NOTE).".to_owned())?;
    character::read(&bytes)?;
    save::write_replacing(target, |out| out.write_all(&bytes)).map_err(|e| written_as(e, "character"))
}
/// Add the character file at `path` to `data_dir`'s library. File work.
pub fn import_character(path: &Path, data_dir: &Path) -> Result<LibraryFileImported, String> {
    let bytes = read_small(path)?;
    let done = character::import(&bytes, &paths(data_dir).characters)?;
    Ok(LibraryFileImported { kind: LibraryFileKind::Character, id: done.id, name: done.name, existing: done.existing })
}

/// Save library character `id` as a file. `None`: cancelled.
#[tauri::command]
pub async fn desktop_character_file_export(version: u32, id: String, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<InstrumentFileSaved>, String> {
    checked(version)?;
    let file = file_name(&id, CHARACTER_FILE_EXTENSION);
    let Some(target) = ask_save(&app, "Export character", &file, "NOTE character", CHARACTER_FILE_EXTENSION).await? else { return Ok(None) };
    let (data_dir, path) = (desktop.data_dir.clone(), target.clone());
    let bytes = tauri::async_runtime::spawn_blocking(move || export_character(&id, &data_dir, &path)).await.map_err(|e| e.to_string())??;
    Ok(Some(saved(&target, bytes)))
}
/// Add a character file to the library. `None`: cancelled.
#[tauri::command]
pub async fn desktop_character_file_import(version: u32, app: tauri::AppHandle, desktop: tauri::State<'_, crate::Desktop>) -> Result<Option<LibraryFileImported>, String> {
    checked(version)?;
    let Some(path) = ask_open(&app, "Import character", "NOTE character", CHARACTER_FILE_EXTENSION, "CHARACTER").await? else { return Ok(None) };
    let data_dir = desktop.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || import_character(&path, &data_dir)).await.map_err(|e| e.to_string())?.map(Some)
}

// ===== A track's sound

/// Save track `track`'s sound as a new library instrument called `name` (the track is not changed).
#[tauri::command]
pub async fn desktop_track_save_instrument(version: u32, track: u32, name: String, desktop: tauri::State<'_, crate::Desktop>) -> Result<LibraryFileImported, String> {
    checked(version)?;
    let status = desktop.handle.snapshot();
    if !status.ready || status.storage.loading {
        return Err("Your session is still loading. Try again in a moment.".into());
    }
    let reply = desktop.handle.request_saved_sound(track as usize)?;
    let sound = tauri::async_runtime::spawn_blocking(move || reply.recv_timeout(Duration::from_secs(5)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "The session did not answer. Nothing was saved; try again.".to_owned())??;
    let data_dir = desktop.data_dir.clone();
    let made = tauri::async_runtime::spawn_blocking(move || {
        let paths = paths(&data_dir);
        let from = sound.library.then(|| paths.instruments.join(&sound.from));
        note_native_audio::saved_instrument::install(&paths, sound.definition, &name, from.as_deref())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(LibraryFileImported { kind: LibraryFileKind::Instrument, id: made.id, name: made.name, existing: false })
}

// ===== Files from Finder

/// Import the next library file that came from Finder (an instrument, kit or chain file). `None`: none waited.
#[tauri::command]
pub async fn desktop_library_file_import(
    version: u32,
    source: SongFileSource,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<Option<LibraryFileImported>, String> {
    checked(version)?;
    if source != SongFileSource::Waiting {
        return Err("Choose what to import from the File menu.".into());
    }
    let Some(path) = songs.instruments.next() else { return Ok(None) };
    import_any(path, &desktop).await.map(Some)
}
/// Import one library file by its kind (its name's extension).
pub async fn import_any(path: PathBuf, desktop: &crate::Desktop) -> Result<LibraryFileImported, String> {
    if waiting::is_kit_file(&path) {
        return import_kit(path, desktop).await;
    }
    let data_dir = desktop.data_dir.clone();
    if waiting::is_chain_file(&path) {
        let done = tauri::async_runtime::spawn_blocking(move || import_chain(&path, &data_dir)).await.map_err(|e| e.to_string())??;
        reread_chains(desktop).await;
        return Ok(done);
    }
    let done = tauri::async_runtime::spawn_blocking(move || crate::instrument_file::import_from(&path, &data_dir)).await.map_err(|e| e.to_string())??;
    Ok(LibraryFileImported { kind: LibraryFileKind::Instrument, id: done.id, name: done.name, existing: done.existing })
}

#[cfg(test)]
mod tests;
