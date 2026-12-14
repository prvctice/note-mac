//! Publishing an export's files: each appears whole or not at all
//! ([`publish`]), under a name made safe from the player's ([`file_stem`]).
use super::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Publish a file at `path` atomically: `write` fills a new file beside it,
/// which replaces `path` only once it is complete and on disk. A
/// destination that is a directory or a link is refused; on any error the
/// destination is as it was and nothing is left behind.
pub fn publish<T>(path: &Path, write: impl FnOnce(File) -> Result<(T, File)>) -> Result<T>
where
    T: Sized,
{
    publish_at(path, |temp| {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temp)
            .map_err(|e| format!("The file could not be written: {e}"))?;
        let (value, file) = write(file)?;
        file.sync_all().map_err(|e| e.to_string())?;
        Ok(value)
    })
}
/// [`publish`] for a writer that makes the file itself: `write` fills the
/// new file at the path it is given (and puts it on disk), which then
/// replaces `path`. On any error nothing is left behind.
#[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
pub(crate) fn publish_at<T>(path: &Path, write: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() || m.file_type().is_symlink() => {
            return Err("Choose a regular file as the destination.".into())
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = parent.join(format!(
        ".note-export-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = write(&temp).and_then(|value| {
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok(value)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
/// [`publish`] for bytes in memory (a MIDI file).
pub fn publish_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    publish(path, |mut file| {
        file.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(((), file))
    })
}
/// A file name (without its extension) from a name the player gave a song
/// or track (`note_core::session::song_midi::file_stem`, shared with the web).
pub use note_core::session::song_midi::file_stem;

/// Publish a finished file under a new name on its own volume. A competing
/// creator wins the name without losing its data. `check` runs after a copy
/// on filesystems without exclusive rename, before keeping that copy.
#[cfg(target_os = "macos")]
pub fn publish_new(
    from: &Path,
    to: &Path,
    check: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(from.as_os_str().as_bytes())?;
    let target = CString::new(to.as_os_str().as_bytes())?;
    // Both C strings live for the call. Filesystems such as APFS can publish
    // the finished export in one step without replacing an existing name.
    if unsafe { libc::renamex_np(source.as_ptr(), target.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOTSUP | libc::EOPNOTSUPP) => copy_new(from, to, check),
        _ => Err(error),
    }
}

/// Exclusively copy a finished file on a volume without exclusive rename.
/// Shared by the exporter and the external-drive mastering regression tests.
#[cfg(target_os = "macos")]
pub fn copy_new(from: &Path, to: &Path, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let mut source = File::open(from)?;
    let size = source.metadata()?.len();
    // exFAT lacks exclusive rename. Claim the name atomically and write only
    // through this handle, even if another process later replaces the path.
    let mut target = File::create_new(to)?;
    let copied = (|| {
        if io::copy(&mut source, &mut target)? != size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete export",
            ));
        }
        target.sync_all()?;
        check()
    })();
    let still_ours = || -> io::Result<bool> {
        let ours = target.metadata()?;
        let named = fs::symlink_metadata(to)?;
        Ok((ours.dev(), ours.ino()) == (named.dev(), named.ino()))
    };
    if let Err(error) = copied {
        if still_ours().unwrap_or(false) {
            fs::remove_file(to)?;
        }
        return Err(error);
    }
    if !still_ours()? {
        return Err(io::Error::other("The export was replaced while saving."));
    }
    Ok(())
}
#[cfg(not(target_os = "macos"))]
pub fn publish_new(
    from: &Path,
    to: &Path,
    _check: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    fs::hard_link(from, to)
}
