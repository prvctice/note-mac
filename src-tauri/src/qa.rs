//! The test hooks: NOTE_DESKTOP_QA_* and NOTE_UPDATE_FIXTURE. They steer a QA
//! or preview copy of NOTE from a test driver, down to running a script in its
//! window. The NOTE people install (com.prvctice.note) has their microphone,
//! camera and Library, so there the hooks do nothing: read them only here.
use crate::legacy_id::NEW_ID;
use std::{ffi::OsString, io, sync::OnceLock};

/// The Info.plist of the bundle this executable is in. Links are resolved
/// first: a link elsewhere still runs the copy it leads to.
fn plist() -> io::Result<String> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let contents = exe.ancestors().nth(2).ok_or(io::ErrorKind::NotFound)?;
    std::fs::read_to_string(contents.join("Info.plist"))
}
fn id_in(plist: &str) -> Option<&str> {
    let (_, after) = plist.split_once("<key>CFBundleIdentifier</key>")?;
    let (id, _) = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?;
    Some(id)
}
/// This copy's bundle identifier; None for an executable outside a bundle.
pub fn bundle_id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| id_in(&plist().ok()?).map(str::to_owned)).as_deref()
}
/// `NOTE QA.app` (`package-desktop.mjs --qa`).
pub fn in_qa_bundle() -> bool {
    bundle_id() == Some("com.prvctice.note.qa")
}
/// NOTE.app itself, whose web view data and defaults macOS files under that id.
pub fn in_note_bundle() -> bool {
    bundle_id() == Some(NEW_ID)
}
fn hooks_work(plist: io::Result<String>) -> bool {
    match plist {
        Ok(text) => id_in(&text).is_some_and(|id| id != NEW_ID),
        // Outside a bundle: a development build, never a copy of the release.
        Err(e) => cfg!(debug_assertions) && e.kind() == io::ErrorKind::NotFound,
    }
}
/// A test hook's value, for a QA or preview copy.
pub fn var(name: &str) -> Option<OsString> {
    static WORK: OnceLock<bool> = OnceLock::new();
    std::env::var_os(name).filter(|_| *WORK.get_or_init(|| hooks_work(plist())))
}
pub fn text(name: &str) -> Option<String> {
    var(name)?.into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hooks_work_in_qa_and_preview_copies_and_never_in_note_itself() {
        // As package-desktop.mjs writes it: the song type's id is in there too.
        let packager = include_str!("../../scripts/package-desktop.mjs");
        assert!(packager.contains("<key>CFBundleIdentifier</key><string>com.prvctice.note${qa?'.qa':''}</string>"));
        let bundle = |id: &str| {
            Ok(format!(
                "<dict><key>CFBundleName</key><string>NOTE</string>\n<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\
                 <key>UTTypeIdentifier</key><string>com.prvctice.note.song</string></dict>"
            ))
        };
        assert!(hooks_work(bundle("com.prvctice.note.qa")));
        assert!(hooks_work(bundle("com.prvctice.note.phase-sessions")));
        assert!(!hooks_work(bundle("com.prvctice.note")));
        // Nothing to tell which copy it is.
        assert!(!hooks_work(Ok("bplist00".into())));
        assert!(!hooks_work(Err(io::ErrorKind::PermissionDenied.into())));
        assert!(!hooks_work(Err(io::ErrorKind::InvalidData.into())));
        // This test runs outside a bundle, in a development build.
        assert!(hooks_work(Err(io::ErrorKind::NotFound.into())));
        assert!(!in_qa_bundle() && !in_note_bundle());
    }
}
