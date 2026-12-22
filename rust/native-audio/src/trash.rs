//! Moving a file or a folder to the Mac's Trash, for the app and the MCP
//! server: what a person deletes or replaces can be taken out of it again.
use std::io::{Error, Result};
use std::path::Path;

/// Move `path` (a link moves as the link) to the Mac's Trash, or into the
/// folder `stand_in` (tests and QA runs, which never touch the Trash).
/// Refused, it stays where it is.
pub fn move_to_trash(path: &Path, stand_in: Option<&Path>) -> Result<()> {
    std::fs::symlink_metadata(path)?;
    let Some(bin) = stand_in else { return macos(path) };
    std::fs::create_dir_all(bin)?;
    let name = path.file_name().ok_or_else(|| Error::other("it has no name"))?;
    let mut to = bin.join(name);
    for n in 2.. {
        if std::fs::symlink_metadata(&to).is_err() {
            break;
        }
        to = bin.join(format!("{} {n}", name.to_string_lossy()));
    }
    std::fs::rename(path, to)
}

#[cfg(target_os = "macos")]
fn macos(path: &Path) -> Result<()> {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use std::os::unix::ffi::OsStrExt;
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}
    let text = std::ffi::CString::new(path.as_os_str().as_bytes())?;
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
            Err(Error::other("macOS couldn't move it to the Trash"))
        }
    })
}
#[cfg(not(target_os = "macos"))]
fn macos(_: &Path) -> Result<()> {
    Err(Error::other("it needs macOS's Trash"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_keeps_everything_and_macos_is_only_asked_about_nothing() {
        let dir = std::env::temp_dir().join(format!("note-trash-{}", std::process::id()));
        let (bin, file) = (dir.join("bin"), dir.join("one.json"));
        std::fs::create_dir_all(&dir).unwrap();
        for text in ["first", "second"] {
            std::fs::write(&file, text).unwrap();
            move_to_trash(&file, Some(&bin)).unwrap();
            assert!(!file.exists());
        }
        assert_eq!(std::fs::read_to_string(bin.join("one.json")).unwrap(), "first");
        assert_eq!(std::fs::read_to_string(bin.join("one.json 2")).unwrap(), "second");
        assert!(move_to_trash(&file, Some(&bin)).is_err(), "already gone");
        // macOS answers for a file that is not there: the call works, and
        // nothing goes to the person's Trash.
        assert!(macos(&file).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
