//! A complete Library snapshot. History refers to immutable takes, so copying
//! just the song documents would not be enough to recover a Library.
use super::{exchange, private_dir, scratch, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// The one place that names the backups folder: a preview copy gives it another
/// name, and must never save to or clear the installed app's.
fn folder(data: &Path) -> Result<PathBuf> {
    let parent = data.parent().ok_or("Missing Library parent.")?;
    Ok(parent.join("NOTE Backups"))
}
pub(super) fn root(data: &Path) -> Result<PathBuf> {
    let path = folder(data)?;
    if data == path {
        return Err("The Library and backups need separate folders.".into());
    }
    private_dir(&path)?;
    if data.try_exists()? {
        // A case-insensitive volume or a path ending in '..' can make the
        // scratch copy part of the Library and recurse through itself.
        let library = data.canonicalize()?;
        let backups = path.canonicalize()?;
        if backups.starts_with(&library) || library.starts_with(&backups) {
            return Err("The Library and backups need separate folders.".into());
        }
    }
    Ok(path)
}

fn require_local_library(data: &Path, instruments_root: &Path) -> Result<()> {
    if data != instruments_root
        && !matches!(
            (data.canonicalize(), instruments_root.canonicalize()),
            (Ok(a), Ok(b)) if a == b
        )
    {
        return Err("NOTE uses a separate instrument Library. Backup and restore require instruments and songs in the same Library folder.".into());
    }
    Ok(())
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
enum Entry {
    Directory,
    File { bytes: u64, sha256: String },
}
type Inventory = BTreeMap<PathBuf, Entry>;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    schema: u32,
    created_ms: u64,
    reader: String,
    entries: Inventory,
}

fn transient(relative: &Path) -> bool {
    // Only known runtime files. A user file with a .lock suffix is still data.
    relative.file_name().is_some_and(|name| name == ".DS_Store")
        || matches!(
            relative.to_str(),
            Some(
                "current-loop.lock"
                    | "settings.lock"
                    | "songs/index.lock"
                    | "skill-runs.lock"
                    | ".import.lock"
                    | "agent-session"
                    | "agent.sock"
                    | "agent-socket"
                    | "agent-session.sock"
            )
        )
}

// Paths in the manifest are only compared with names read from disk. They
// never supply a file name to open or a destination to write.
fn inventory(folder: &Path) -> Result<Inventory> {
    let mut entries = Inventory::new();
    walk(folder, Path::new(""), None, &mut entries)?;
    Ok(entries)
}

fn walk(from: &Path, relative: &Path, to: Option<&Path>, entries: &mut Inventory) -> Result<()> {
    if !fs::symlink_metadata(from)?.is_dir() {
        return Err("Expected a Library folder.".into());
    }
    if let Some(dest) = to {
        private_dir(dest)?;
    }
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = relative.join(entry.file_name());
        let dest = to.map(|folder| folder.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            entries.insert(name.clone(), Entry::Directory);
            walk(&entry.path(), &name, dest.as_deref(), entries)?;
        } else if kind.is_file() && transient(&name) {
            continue;
        } else if kind.is_file() {
            let mut file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(entry.path())?;
            let len = file.metadata()?.len();
            let mut hash = Sha256::new();
            let bytes = std::io::copy(&mut file, &mut hash)?;
            if bytes != len {
                return Err("A Library file changed during backup.".into());
            }
            if let Some(dest) = dest {
                if fs::copy(entry.path(), dest)? != bytes {
                    return Err("The Library copy is incomplete.".into());
                }
            }
            entries.insert(
                name,
                Entry::File {
                    bytes,
                    sha256: format!("{:x}", hash.finalize()),
                },
            );
        } else {
            return Err(format!(
                "Cannot include a link or special file in the Library backup ({name:?})."
            )
            .into());
        }
    }
    Ok(())
}

fn verified_copy(from: &Path, to: &Path, expected: Option<&Inventory>) -> Result<Inventory> {
    let mut entries = Inventory::new();
    walk(from, Path::new(""), Some(to), &mut entries)?;
    if expected.is_some_and(|saved| saved != &entries) || inventory(to)? != entries {
        return Err(
            "A Library file is missing, changed or incomplete. The current Library is unchanged."
                .into(),
        );
    }
    Ok(entries)
}

fn exclusive(data: &Path) -> Result<Vec<File>> {
    if !fs::symlink_metadata(data)?.is_dir() {
        return Err("Expected a Library folder.".into());
    }
    let mut locks = vec![];
    for name in ["current-loop.lock", "settings.lock", "songs/index.lock"] {
        if name.starts_with("songs/") && !data.join("songs").try_exists()? {
            continue;
        }
        if name.starts_with("songs/") && !fs::symlink_metadata(data.join("songs"))?.is_dir() {
            return Err("Check the songs directory.".into());
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(data.join(name))?;
        file.try_lock()
            .map_err(|_| "Quit NOTE before changing its Library.")?;
        locks.push(file);
    }
    Ok(locks)
}

// Called only after the final save barrier, or with all three locks held.
pub(super) fn snapshot(data: &Path) -> Result<PathBuf> {
    require_local_library(data, &note_native_audio::library::Paths::resolve(data).root)?;
    let root = root(data)?;
    let temp = scratch(&root, ".snapshot")?;
    let folder = temp.path();
    let entries = verified_copy(data, &folder.join("Library"), None)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let final_path = root.join(format!("Library-{stamp}"));
    if final_path.try_exists()? {
        return Err("Another snapshot is being written.".into());
    }
    let manifest = Manifest {
        schema: 2,
        created_ms: stamp as u64,
        reader: env!("CARGO_PKG_VERSION").into(),
        entries,
    };
    fs::write(folder.join("snapshot.json"), serde_json::to_vec(&manifest)?)?;
    fs::rename(folder, &final_path)?;
    Ok(final_path)
}

// Restore through a staging directory on the same volume. Both the selected
// backup and the user's newer work survive the switch.
fn restore(data: &Path, choice: &str) -> Result<PathBuf> {
    require_local_library(data, &note_native_audio::library::Paths::resolve(data).root)?;
    if !is_snapshot(choice) {
        return Err("Specify the Library-… folder name from NOTE Backups.".into());
    }
    let src = root(data)?.join(choice);
    if !fs::symlink_metadata(&src)?.is_dir() {
        return Err("Invalid Library backup.".into());
    }
    let index = src.join("snapshot.json");
    if !fs::symlink_metadata(&index)?.is_file() {
        return Err("Expected a Library backup inventory.".into());
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(index)?).map_err(|_| {
        "This backup has no valid file inventory. Choose a verified Library backup."
    })?;
    if manifest.schema != 2 || format!("Library-{}", manifest.created_ms) != choice {
        return Err("Invalid Library backup inventory.".into());
    }
    // The backup may be all that remains after a disk failure. Create the
    // missing directory privately and take the same locks as an in-place restore.
    private_dir(data)?;
    let _guard = exclusive(data)?;
    let staging = scratch(data.parent().unwrap(), ".restore")?;
    let copy = staging.path().join("Library");
    verified_copy(&src.join("Library"), &copy, Some(&manifest.entries))?;
    let _new = exclusive(&copy)?;
    let retained = snapshot(data)?;
    exchange(&copy, data)?;
    Ok(retained)
}

// ===== Previous apps
//
// An update keeps the app it replaced: Library-<ms>/Previous.app.zip here, or
// Apps/NOTE-<version>-<date>-<time>.<random>/NOTE.app.zip from install.sh.
// Each is most of a gigabyte, so only the newest two stay. Library snapshots
// are never removed.
const KEPT_APPS: usize = 2;
pub(super) const PREVIOUS_APP: &str = "Previous.app.zip";
pub(super) const UNFINISHED_APP: &str = ".Previous.partial";

struct PreviousApp {
    zip: PathBuf,
    made: std::time::SystemTime,
    from: String,
    /// The version that replaced it (install.sh does not say).
    to: Option<String>,
    /// The installer's own folder, holding only the archive.
    folder: Option<PathBuf>,
}

// DirEntry::file_type and symlink_metadata never follow a link, so a linked
// folder or archive is not one an update made.
fn folders(parent: &Path) -> Vec<(String, PathBuf)> {
    let Ok(real) = fs::symlink_metadata(parent) else {
        return vec![];
    };
    if !real.is_dir() {
        return vec![];
    }
    fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|e| Some((e.file_name().to_str()?.to_owned(), e.path())))
        .collect()
}
fn made(file: &Path) -> Option<std::time::SystemTime> {
    let meta = fs::symlink_metadata(file).ok()?;
    meta.is_file().then(|| meta.modified().ok())?
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn is_snapshot(name: &str) -> bool {
    name.strip_prefix("Library-").is_some_and(digits)
}
/// The version in the folder name install.sh gives a previous app.
fn installer_backup(name: &str) -> Option<&str> {
    let (stamp, random) = name.strip_prefix("NOTE-")?.rsplit_once('.')?;
    let mut parts = stamp.split('-');
    let (version, date, time) = (parts.next()?, parts.next()?, parts.next()?);
    (parts.next().is_none()
        && semver::Version::parse(version).is_ok()
        && (date.len(), time.len(), random.len()) == (8, 6, 6)
        && digits(date)
        && digits(time)
        && random.bytes().all(|b| b.is_ascii_alphanumeric()))
    .then_some(version)
}
fn previous_apps(root: &Path) -> Vec<PreviousApp> {
    let mut found = vec![];
    for (name, folder) in folders(root) {
        let zip = folder.join(PREVIOUS_APP);
        let versions = folder.join("versions.json");
        let (true, Some(at), Some(_)) = (is_snapshot(&name), made(&zip), made(&versions)) else {
            continue;
        };
        let versions: serde_json::Value = fs::read(versions)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if let (Some(from), Some(to)) = (versions["from"].as_str(), versions["to"].as_str()) {
            found.push(PreviousApp {
                zip,
                made: at,
                from: from.into(),
                to: Some(to.into()),
                folder: None,
            });
        }
    }
    for (name, folder) in folders(&root.join("Apps")) {
        let zip = folder.join("NOTE.app.zip");
        if let (Some(from), Some(at)) = (installer_backup(&name), made(&zip)) {
            found.push(PreviousApp {
                zip,
                made: at,
                from: from.into(),
                to: None,
                folder: Some(folder),
            });
        }
    }
    found.sort_by(|a, b| b.made.cmp(&a.made));
    found
}

/// Called by the version an update installed, once it is running. After an
/// update that did not take effect nothing is removed.
pub(super) fn keep_newest_apps(data: &Path, running: &str) -> Result<()> {
    let root = folder(data)?;
    let apps = previous_apps(&root);
    if !apps.first().is_some_and(|newest| {
        newest.from != running && newest.to.as_deref().is_none_or(|to| to == running)
    }) {
        return Ok(());
    }
    for old in apps.iter().skip(KEPT_APPS) {
        fs::remove_file(&old.zip)?;
        if let Some(folder) = &old.folder {
            // Only when nothing else was put in it.
            let _ = fs::remove_dir(folder);
        }
    }
    // An archive that was never finished.
    for (name, folder) in folders(&root) {
        let partial = folder.join(UNFINISHED_APP);
        if is_snapshot(&name) && made(&partial).is_some() {
            fs::remove_file(partial)?;
        }
    }
    Ok(())
}

// Match main() before the command-line fast path exits. In particular, an
// isolated QA run without an explicit data folder must stay in its sandbox.
fn cli_data(configured: Option<PathBuf>, qa: Option<PathBuf>) -> Result<PathBuf> {
    configured
        .or_else(|| qa.map(|dir| dir.join("session-data")))
        .or_else(|| {
            note_native_window::persistence::default_directory().map(|d| d.with_file_name("NOTE"))
        })
        .ok_or_else(|| "Library location unavailable.".into())
}

pub fn cli() -> Option<Result<()>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let action = args.first()?.to_str()?;
    if !matches!(action, "--snapshot-library" | "--restore-library") {
        return None;
    }
    Some((|| {
        let data = cli_data(
            std::env::var_os("NOTE_DESKTOP_DATA_DIR").map(PathBuf::from),
            crate::qa::var("NOTE_DESKTOP_QA_DIR").map(PathBuf::from),
        )?;
        require_local_library(
            &data,
            &note_native_audio::library::Paths::resolve(&data).root,
        )?;
        if action == "--snapshot-library" && !data.try_exists()? {
            return Ok(());
        }
        let path = if action == "--snapshot-library" {
            let _guard = exclusive(&data)?;
            snapshot(&data)?
        } else {
            if args.len() != 3 || args[2] != "--keep-current" {
                return Err(
                    "Quit NOTE and supply a snapshot folder name followed by --keep-current."
                        .into(),
                );
            }
            restore(&data, args[1].to_str().ok_or("Invalid snapshot name.")?)?
        };
        println!("Saved the current Library in {}", path.display());
        Ok(())
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_uses_the_same_data_root_as_the_app_and_rejects_separate_instruments() -> Result<()> {
        let temp = scratch(&std::env::temp_dir(), "note-library-roots")?;
        let qa = temp.path().join("qa");
        let data = temp.path().join("NOTE");
        fs::create_dir(&qa)?;
        fs::create_dir(&data)?;
        assert_eq!(cli_data(None, Some(qa.clone()))?, qa.join("session-data"));
        assert_eq!(cli_data(Some(data.clone()), Some(qa.clone()))?, data);
        assert_eq!(cli_data(Some(data.clone()), None)?, data);
        require_local_library(&data, &data)?;
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(&data, &alias)?;
        require_local_library(&data, &alias)?;
        assert!(require_local_library(&data, &qa).is_err());
        assert!(require_local_library(&data, &temp.path().join("absent")).is_err());
        assert!(root(&data.join("..")).is_err());
        Ok(())
    }

    #[test]
    fn changed_or_incomplete_backups_never_replace_the_working_library() -> Result<()> {
        let temp = scratch(&std::env::temp_dir(), "note-library-integrity")?;
        let data = temp.path().join("NOTE");
        fs::create_dir_all(data.join("audio"))?;
        fs::write(data.join("current-loop.json"), b"then")?;
        fs::write(data.join("audio/take.wav"), b"take")?;
        fs::write(data.join("audio/user.lock"), b"keep")?;
        fs::write(data.join("agent-session"), b"transient")?;
        let saved = snapshot(&data)?;
        let choice = saved.file_name().unwrap().to_str().unwrap();
        let backup = saved.join("Library");
        assert_eq!(fs::read(backup.join("audio/user.lock"))?, b"keep");
        assert!(!backup.join("agent-session").exists());

        fs::write(data.join("current-loop.json"), b"now")?;
        let unchanged = || -> Result<()> {
            assert!(restore(&data, choice).is_err());
            assert_eq!(fs::read(data.join("current-loop.json"))?, b"now");
            assert_eq!(fs::read(data.join("audio/take.wav"))?, b"take");
            assert_eq!(fs::read_dir(root(&data)?)?.count(), 1);
            Ok(())
        };
        let take = backup.join("audio/take.wav");
        fs::write(&take, b"fake")?; // Non-truncated damage must be detected too.
        unchanged()?;
        fs::remove_file(&take)?;
        unchanged()?;
        fs::write(&take, b"take")?;
        fs::write(backup.join("unexpected"), b"extra")?;
        unchanged()?;
        fs::remove_file(backup.join("unexpected"))?;
        let moved = saved.join("original");
        fs::rename(&backup, &moved)?;
        fs::create_dir(&backup)?;
        unchanged()?;
        fs::remove_dir(&backup)?;
        std::os::unix::fs::symlink(&moved, &backup)?;
        unchanged()?;
        fs::remove_file(&backup)?;
        fs::rename(&moved, &backup)?;
        fs::write(saved.join("snapshot.json"), br#"{"schema":1}"#)?;
        unchanged()?;
        Ok(())
    }

    #[test]
    fn the_newest_two_previous_apps_stay_after_an_update_and_nothing_else_goes() -> Result<()> {
        use std::{
            os::unix::fs::symlink,
            time::{Duration, SystemTime},
        };
        let temp = scratch(&std::env::temp_dir(), "note-previous-apps")?;
        let data = temp.path().join("NOTE");
        let backups = temp.path().join("NOTE Backups");
        let put = |file: PathBuf, age: u64| -> Result<PathBuf> {
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(&file, "app")?;
            File::open(&file)?.set_modified(SystemTime::now() - Duration::from_secs(age))?;
            Ok(file)
        };
        let update = |stamp: u64, age: u64, from: &str, to: &str| -> Result<PathBuf> {
            let folder = backups.join(format!("Library-{stamp}"));
            put(folder.join("Library/current-loop.json"), age)?;
            fs::write(
                folder.join("versions.json"),
                serde_json::json!({"from": from, "to": to}).to_string(),
            )?;
            put(folder.join("Previous.app.zip"), age)
        };
        let first = update(1, 500, "0.9.27", "0.9.28")?;
        let second = update(2, 400, "0.9.28", "0.9.29")?;
        let by_hand = put(
            backups.join("Apps/NOTE-0.9.29-20261219-120000.a1B2c3/NOTE.app.zip"),
            300,
        )?;
        let newest = update(4, 200, "0.9.30", "0.9.31")?;
        let interrupted = put(backups.join("Library-3/.Previous.partial"), 250)?;
        // The musician's own files, and links, which could lead anywhere.
        let elsewhere = put(temp.path().join("Elsewhere/Previous.app.zip"), 900)?;
        fs::write(elsewhere.with_file_name("versions.json"), r#"{"from":"0.9.1","to":"0.9.2"}"#)?;
        symlink(elsewhere.parent().unwrap(), backups.join("Library-5"))?;
        update(6, 600, "0.9.26", "0.9.27")?;
        fs::remove_file(backups.join("Library-6/Previous.app.zip"))?;
        symlink(&elsewhere, backups.join("Library-6/Previous.app.zip"))?;
        let own = [
            put(backups.join("My copy/Previous.app.zip"), 950)?,
            put(backups.join("Library-7 keep/Previous.app.zip"), 950)?,
            put(backups.join("Library-8/Previous.app.zip"), 950)?, // no record of an update
            put(backups.join("Apps/NOTE-old/NOTE.app.zip"), 950)?,
            put(backups.join("Previous.app.zip"), 950)?,
        ];

        // The update to 0.9.31 did not take effect: 0.9.30 is still running.
        keep_newest_apps(&data, "0.9.30")?;
        assert!(first.exists() && second.exists() && by_hand.exists() && interrupted.exists());

        keep_newest_apps(&data, "0.9.31")?;
        assert!(newest.exists() && by_hand.exists());
        assert!(!first.exists() && !second.exists() && !interrupted.exists());
        for stamp in [1, 2, 4] {
            let folder = backups.join(format!("Library-{stamp}"));
            assert!(folder.join("Library/current-loop.json").exists());
            assert!(folder.join("versions.json").exists());
        }
        assert!(elsewhere.exists() && own.iter().all(|file| file.exists()));

        // An older one the installer made goes with its folder.
        put(newest.clone(), 100)?;
        update(9, 50, "0.9.31", "0.9.32")?;
        keep_newest_apps(&data, "0.9.32")?;
        assert!(newest.exists() && !by_hand.parent().unwrap().exists());
        assert!(elsewhere.exists() && own.iter().all(|file| file.exists()));
        // No backups at all.
        keep_newest_apps(&temp.path().join("New/NOTE"), "0.9.32")?;
        assert!(!temp.path().join("New").exists());
        Ok(())
    }

    #[test]
    fn prior_and_subsequent_work_survive_rollback() -> Result<()> {
        let temp = scratch(&std::env::temp_dir(), "note-restore-test")?;
        let data = temp.path().join("NOTE");
        for name in ["songs/history", "instruments", "audio", "chains"] {
            fs::create_dir_all(data.join(name))?;
        }
        for name in [
            "songs/index.json",
            "songs/history/1.json",
            "audio/take.wav",
            "settings.json",
            "instruments/piano",
            "current-loop.json",
        ] {
            fs::write(data.join(name), b"old")?;
        }
        let first = snapshot(&data)?;
        let choice = first.file_name().unwrap().to_str().unwrap();
        fs::write(data.join("current-loop.json"), b"new")?;
        fs::write(data.join("audio/post.wav"), b"new take")?;
        {
            let _held = exclusive(&data)?;
            assert!(restore(&data, choice).is_err());
        }
        assert!(restore(&data, "../Library-1").is_err());
        std::thread::sleep(std::time::Duration::from_millis(2));
        let later = restore(&data, choice)?;
        assert_eq!(fs::read(data.join("current-loop.json"))?, b"old");
        assert_eq!(fs::read(data.join("audio/take.wav"))?, b"old");
        assert_eq!(fs::read(later.join("Library/audio/post.wav"))?, b"new take");
        assert_eq!(fs::read(later.join("Library/current-loop.json"))?, b"new");
        assert!(first.join("Library/songs/history/1.json").exists());
        fs::rename(&data, temp.path().join("moved"))?;
        std::thread::sleep(std::time::Duration::from_millis(2));
        restore(&data, choice)?;
        assert_eq!(fs::read(data.join("current-loop.json"))?, b"old");
        std::os::unix::fs::symlink("/dev/null", data.join("link"))?;
        assert!(snapshot(&data).is_err());
        Ok(())
    }
}
