//! Writing a song file where the person chose: the whole file is packed into
//! a hidden file beside the target, flushed to the disk, then renamed over
//! the target in one step. A failure or a crash part way leaves whatever
//! was at the target as it was (and at most the hidden part file, which a
//! failure removes).
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The hidden file a save writes first, beside `target`.
fn part_file(target: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let folder = target.parent().ok_or("That file has no folder.")?;
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "song".into());
    Ok(folder.join(format!(".{name}.{}.{}.part", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
}

/// Write `target` from `fill` (which writes the whole file): to a part file
/// in the same folder, flushed and synced, then renamed over `target`.
/// Answers the file's length.
pub fn write_replacing<E: std::fmt::Display>(
    target: &Path,
    fill: impl FnOnce(&mut dyn Write) -> Result<(), E>,
) -> Result<u64, String> {
    let part = part_file(target)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    let file = options.open(&part).map_err(|e| format!("The song file could not be written: {e}"))?;
    let written = (|| -> Result<u64, String> {
        let mut out = BufWriter::new(file);
        fill(&mut out).map_err(|e| e.to_string())?;
        let file = out.into_inner().map_err(|e| e.into_error().to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        let bytes = file.metadata().map_err(|e| e.to_string())?.len();
        drop(file);
        fs::rename(&part, target).map_err(|e| e.to_string())?;
        Ok(bytes)
    })();
    match written {
        Ok(bytes) => {
            // The rename itself reaches the disk with its folder.
            if let Some(folder) = target.parent() {
                let _ = File::open(folder).and_then(|f| f.sync_all());
            }
            Ok(bytes)
        }
        Err(error) => {
            let _ = fs::remove_file(&part);
            Err(format!("The song file could not be written: {error}"))
        }
    }
}

/// The left-out sounds as the person reads them (`instruments/<id>` and
/// `characters/<id>.json` from `note_file::Packed::left_out`): their ids.
pub fn left_out_names(left_out: &[String]) -> Vec<String> {
    left_out
        .iter()
        .map(|key| {
            let tail = key.rsplit('/').next().unwrap_or(key);
            tail.strip_suffix(".json").unwrap_or(tail).to_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("note-song-file-save-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// The file appears whole, in one rename, and replaces what was there;
    /// no part file is left behind.
    #[test]
    fn a_song_file_is_written_beside_then_renamed_over_the_target() {
        let dir = temp("rename");
        let target = dir.join("Night drive.notesong");
        fs::write(&target, b"the old file").unwrap();
        let bytes = write_replacing(&target, |out| {
            // While it is written, the old file is still the target.
            assert_eq!(fs::read(dir.join("Night drive.notesong")).unwrap(), b"the old file");
            out.write_all(b"PK the new song").map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(bytes, 15);
        assert_eq!(fs::read(&target).unwrap(), b"PK the new song");
        assert_eq!(names(&dir), vec!["Night drive.notesong".to_owned()], "no part file left");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A pack that fails part way leaves the target as it was and removes
    /// its part file.
    #[test]
    fn a_failed_pack_leaves_the_target_untouched() {
        let dir = temp("fail");
        let target = dir.join("Song.notesong");
        fs::write(&target, b"kept").unwrap();
        let error = write_replacing(&target, |out| {
            out.write_all(b"half a song").map_err(|e| e.to_string())?;
            Err::<(), _>("the disk is full".to_owned())
        })
        .unwrap_err();
        assert!(error.contains("could not be written") && error.contains("the disk is full"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"kept");
        assert_eq!(names(&dir), vec!["Song.notesong".to_owned()]);
        // A new file that fails leaves nothing at all.
        let fresh = dir.join("New.notesong");
        assert!(write_replacing(&fresh, |_| Err::<(), _>("no")).is_err());
        assert!(!fresh.exists());
        assert_eq!(names(&dir), vec!["Song.notesong".to_owned()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn left_out_sounds_are_named_by_their_ids() {
        assert_eq!(
            left_out_names(&["instruments/my-guitar".into(), "characters/warm-room.json".into()]),
            vec!["my-guitar".to_owned(), "warm-room".to_owned()]
        );
        assert!(left_out_names(&[]).is_empty());
    }
}
