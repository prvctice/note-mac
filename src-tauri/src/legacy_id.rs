//! The one-time move from NOTE's old bundle id (`org.note.desktop`) to its
//! own (`com.prvctice.note`).
//!
//! NOTE's own files (songs, instruments, settings, audio, chains, characters)
//! live in `~/Library/Application Support/NOTE`, a folder named after the app,
//! not its id: the change of id does not touch them. What macOS and WebKit
//! keep under the id does move, once, on the first launch of the new id,
//! before any web view exists:
//!
//! - `WebKit/<id>`: the web view's data store (WKWebsiteDataStore). The page's
//!   localStorage (`…/LocalStorage/localstorage.sqlite3`) and IndexedDB
//!   (`note-library`: recorded takes) live there, under folders hashed from
//!   the origin (`tauri://localhost`) and the store's own `salt` file. The
//!   whole store is copied, salt included, so the same origin finds the same
//!   folders.
//! - `HTTPStorages/<id>`: WebKit's cookie store.
//! - `Application Support/<id>`: Tauri's app data and config folder.
//! - `Preferences/<id>.plist`: the macOS defaults (open and save panel sizes,
//!   the last folder used).
//!
//! `Caches/<id>` is left: it holds only WebKit's network cache, which NOTE
//! rebuilds. Window restoration (`Saved Application State`) is left too.
//!
//! Everything is copied, never moved, so the old id's data stays as a backup.
//! Each place is copied only when the new one is missing or empty, and
//! nothing is ever overwritten. A copy is written beside its target under a
//! temporary name and renamed into place when complete, so an interrupted
//! launch leaves nothing half-copied in the way of the next one. A marker in
//! NOTE's data folder records that the move ran, so it runs once.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const OLD_ID: &str = "org.note.desktop";
pub const NEW_ID: &str = "com.prvctice.note";
/// Written in NOTE's data folder once the move has run (whatever it copied).
pub const MARKER: &str = ".moved-from-org.note.desktop";

/// What one launch did, for the log and the marker.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    /// Places copied, as paths relative to `~/Library`.
    pub copied: Vec<String>,
    /// Places left alone, each with the reason.
    pub skipped: Vec<(String, &'static str)>,
    /// Places that failed to copy, with the error. The old data is untouched.
    pub failed: Vec<(String, String)>,
}

/// The places under `~/Library` that are named by the bundle id, as
/// (old, new) relative paths.
pub fn places(old: &str, new: &str) -> Vec<(String, String)> {
    vec![
        (format!("WebKit/{old}"), format!("WebKit/{new}")),
        (format!("HTTPStorages/{old}"), format!("HTTPStorages/{new}")),
        (format!("Application Support/{old}"), format!("Application Support/{new}")),
        (format!("Preferences/{old}.plist"), format!("Preferences/{new}.plist")),
    ]
}

/// Copy the old id's data under `library` (`~/Library`) to the new id's
/// places, once: does nothing when `marker` exists, and writes it after.
pub fn migrate(library: &Path, marker: &Path, old: &str, new: &str) -> Option<Report> {
    if marker.exists() {
        return None;
    }
    let mut report = Report::default();
    for (from, to) in places(old, new) {
        let (source, target) = (library.join(&from), library.join(&to));
        match fs::symlink_metadata(&source) {
            Err(_) => {
                report.skipped.push((from, "nothing there"));
                continue;
            }
            Ok(meta) if meta.file_type().is_symlink() => {
                report.skipped.push((from, "a link, not data"));
                continue;
            }
            Ok(_) => {}
        }
        if !vacant(&target) {
            report.skipped.push((from, "the new place already has data"));
            continue;
        }
        match copy_into_place(&source, &target) {
            Ok(()) => report.copied.push(from),
            Err(error) => report.failed.push((from, error.to_string())),
        }
    }
    // A failed copy leaves the marker unwritten, so the next launch tries
    // again (places already copied are then skipped as taken).
    if report.failed.is_empty() {
        let note = format!(
            "NOTE copied its data from {old} to {new} on this Mac. The old copies were left as a backup.\ncopied: {:?}\n",
            report.copied
        );
        if let Some(parent) = marker.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(marker, note);
    }
    Some(report)
}

/// Missing, or an empty folder.
fn vacant(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Err(_) => true,
        Ok(meta) if meta.is_dir() => fs::read_dir(path).map(|mut d| d.next().is_none()).unwrap_or(false),
        Ok(_) => false,
    }
}

fn copy_into_place(source: &Path, target: &Path) -> io::Result<()> {
    let parent = target.parent().ok_or_else(|| io::Error::other("no parent folder"))?;
    fs::create_dir_all(parent)?;
    let name = target.file_name().ok_or_else(|| io::Error::other("no name"))?;
    let staging: PathBuf = parent.join(format!(".{}.copying-{}", name.to_string_lossy(), std::process::id()));
    let _ = remove(&staging);
    let copied = copy_tree(source, &staging).and_then(|()| {
        // An empty folder in the way (vacant) is replaced; anything else
        // stops the rename (rename never replaces a non-empty folder).
        if target.is_dir() {
            fs::remove_dir(target)?;
        } else if target.exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the new place filled up meanwhile"));
        }
        fs::rename(&staging, target)
    });
    if copied.is_err() {
        let _ = remove(&staging);
    }
    copied
}

/// Copy regular files and folders; links and anything else are left out.
fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(source)?;
    if meta.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.is_file() {
        fs::copy(source, target).map(|_| ())
    } else {
        Ok(())
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("note-legacy-id-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }
    /// The old id's library as the owner's Mac has it (2026-12-09).
    fn old_library(lib: &Path) {
        let site = lib.join("WebKit/org.note.desktop/WebsiteData/Default/abc/abc");
        write(&lib.join("WebKit/org.note.desktop/WebsiteData/Default/salt"), "salt");
        write(&site.join("origin"), "tauri localhost");
        write(&site.join("LocalStorage/localstorage.sqlite3"), "local storage");
        write(&site.join("LocalStorage/localstorage.sqlite3-wal"), "wal");
        write(&site.join("IndexedDB/94AD/IndexedDB.sqlite3"), "takes");
        write(&lib.join("Preferences/org.note.desktop.plist"), "prefs");
        write(&lib.join("Caches/org.note.desktop/WebKit/NetworkCache/salt"), "cache");
    }

    #[test]
    fn copies_every_place_once_and_keeps_the_old_data() {
        let t = Temp::new("copies");
        let (lib, marker) = (t.0.join("Library"), t.0.join("Library/Application Support/NOTE").join(MARKER));
        old_library(&lib);
        let report = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        assert_eq!(report.copied, vec!["WebKit/org.note.desktop", "Preferences/org.note.desktop.plist"]);
        assert!(report.failed.is_empty());
        let site = lib.join("WebKit/com.prvctice.note/WebsiteData/Default/abc/abc");
        assert_eq!(read(&lib.join("WebKit/com.prvctice.note/WebsiteData/Default/salt")), "salt");
        assert_eq!(read(&site.join("LocalStorage/localstorage.sqlite3")), "local storage");
        assert_eq!(read(&site.join("LocalStorage/localstorage.sqlite3-wal")), "wal");
        assert_eq!(read(&site.join("IndexedDB/94AD/IndexedDB.sqlite3")), "takes");
        assert_eq!(read(&lib.join("Preferences/com.prvctice.note.plist")), "prefs");
        // Copied, not moved.
        assert_eq!(read(&lib.join("WebKit/org.note.desktop/WebsiteData/Default/abc/abc/IndexedDB/94AD/IndexedDB.sqlite3")), "takes");
        assert_eq!(read(&lib.join("Preferences/org.note.desktop.plist")), "prefs");
        // Caches are NOTE's to rebuild; nothing is left staged.
        assert!(!lib.join("Caches/com.prvctice.note").exists());
        assert!(fs::read_dir(lib.join("WebKit")).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
        assert!(marker.exists());
        // Once: a second launch does nothing, even after the new data is gone.
        fs::remove_dir_all(lib.join("WebKit/com.prvctice.note")).unwrap();
        assert_eq!(migrate(&lib, &marker, OLD_ID, NEW_ID), None);
        assert!(!lib.join("WebKit/com.prvctice.note").exists());
    }

    #[test]
    fn never_overwrites_what_the_new_id_already_has() {
        let t = Temp::new("keeps");
        let (lib, marker) = (t.0.join("Library"), t.0.join("marker"));
        old_library(&lib);
        write(&lib.join("WebKit/com.prvctice.note/WebsiteData/Default/salt"), "new salt");
        write(&lib.join("Preferences/com.prvctice.note.plist"), "new prefs");
        fs::create_dir_all(lib.join("Application Support/com.prvctice.note")).unwrap();
        let report = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        assert!(report.copied.is_empty());
        assert_eq!(read(&lib.join("WebKit/com.prvctice.note/WebsiteData/Default/salt")), "new salt");
        assert_eq!(read(&lib.join("Preferences/com.prvctice.note.plist")), "new prefs");
        assert!(!lib.join("WebKit/com.prvctice.note/WebsiteData/Default/abc").exists());
        assert!(report.skipped.contains(&("WebKit/org.note.desktop".into(), "the new place already has data")));
    }

    #[test]
    fn an_empty_new_folder_counts_as_empty() {
        let t = Temp::new("empty");
        let (lib, marker) = (t.0.join("Library"), t.0.join("marker"));
        old_library(&lib);
        fs::create_dir_all(lib.join("WebKit/com.prvctice.note")).unwrap();
        let report = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        assert!(report.copied.contains(&"WebKit/org.note.desktop".to_string()));
        assert_eq!(read(&lib.join("WebKit/com.prvctice.note/WebsiteData/Default/salt")), "salt");
    }

    #[test]
    fn a_fresh_mac_copies_nothing_and_marks_it_done() {
        let t = Temp::new("fresh");
        let (lib, marker) = (t.0.join("Library"), t.0.join("data/marker"));
        fs::create_dir_all(&lib).unwrap();
        let report = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        assert!(report.copied.is_empty() && report.failed.is_empty());
        assert_eq!(report.skipped.len(), places(OLD_ID, NEW_ID).len());
        assert!(marker.exists());
        assert!(!lib.join("WebKit").exists(), "nothing is created for the new id");
    }

    #[test]
    fn a_failed_copy_leaves_no_partial_store_and_tries_again_next_launch() {
        let t = Temp::new("fails");
        let (lib, marker) = (t.0.join("Library"), t.0.join("marker"));
        old_library(&lib);
        // A folder NOTE cannot read inside the web view's store: its copy fails.
        let unreadable = lib.join("WebKit/org.note.desktop/WebsiteData/Default/locked");
        fs::create_dir_all(&unreadable).unwrap();
        write(&unreadable.join("x"), "x");
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
        let report = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).unwrap();
        if report.failed.is_empty() {
            return; // Running as root: permissions do not stop the copy.
        }
        assert_eq!(report.failed[0].0, "WebKit/org.note.desktop");
        assert!(!lib.join("WebKit/com.prvctice.note").exists(), "no half-copied store");
        assert!(fs::read_dir(lib.join("WebKit")).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
        assert!(!marker.exists());
        // The next launch completes it; the plist copied before is not redone.
        let again = migrate(&lib, &marker, OLD_ID, NEW_ID).unwrap();
        assert_eq!(again.copied, vec!["WebKit/org.note.desktop"]);
        assert!(again.skipped.contains(&("Preferences/org.note.desktop.plist".into(), "the new place already has data")));
        assert!(marker.exists());
    }
}
