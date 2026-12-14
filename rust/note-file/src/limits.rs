//! The caps and the name rule every NOTE file is held to, writing and
//! reading alike.
//!
//! A name inside a file is only a key to look an entry up by: NOTE
//! computes every path it writes itself. Still, a name must be plain
//! ([`plain_name`]), so no name can even look like `..`, an absolute path
//! or a Windows path, and it must be one of the names a NOTE file holds
//! ([`cap`]), each with its own size cap.
use note_instrument::library::{MAX_JSON_BYTES, MAX_WAV_BYTES};

/// Most entries in one file.
pub const MAX_ENTRIES: usize = 4096;
/// Most bytes of all entries together: what a ZIP without its 64-bit
/// extension can address (4 GiB).
pub const MAX_TOTAL_BYTES: u64 = u32::MAX as u64;
/// Longest entry name.
pub const MAX_NAME: usize = 255;
/// Most parts (folders and the file) of an entry name: an instrument's
/// file (`instruments/<id>/` and the library's four parts).
pub const MAX_NAME_PARTS: usize = 6;
/// The largest song document (the app's own cap on a saved song).
pub const MAX_SONG_BYTES: u64 = 16 * 1024 * 1024;
/// The largest recorded take: what a WAV can address.
pub const MAX_TAKE_BYTES: u64 = u32::MAX as u64;
/// The largest `mimetype` entry.
pub const MAX_MIMETYPE_BYTES: u64 = 64;
/// The largest JSON entry other than the song (the library's cap).
pub const MAX_JSON: u64 = MAX_JSON_BYTES;
/// Most bytes of JSON assets one file holds (they are read into memory
/// when it opens).
pub const MAX_JSON_TOTAL: u64 = 64 * 1024 * 1024;
/// The largest WAV entry other than a take (the library's cap).
pub const MAX_WAV: u64 = MAX_WAV_BYTES;

/// One part of a name: `[A-Za-z0-9._-]+`, not starting with `.`.
fn plain_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
/// A plain entry name: plain parts joined by `/`, at most [`MAX_NAME`]
/// bytes and [`MAX_NAME_PARTS`] parts.
pub fn plain_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.split('/').count() <= MAX_NAME_PARTS
        && name.split('/').all(plain_part)
}
/// Whether `name` names a WAV file (any letter case, as the library reads).
pub fn is_wav(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".wav")
}

/// The size cap of the entry called `name`, or `None` when a NOTE file
/// never holds such a name (it is refused).
pub fn cap(name: &str) -> Option<u64> {
    if !plain_name(name) {
        return None;
    }
    let json = name.ends_with(".json");
    match name.split('/').next() {
        _ if name == "mimetype" => Some(MAX_MIMETYPE_BYTES),
        _ if name == "song.json" => Some(MAX_SONG_BYTES),
        _ if name == "manifest.json" => Some(MAX_JSON),
        // An instrument file's document: it only names its instrument.
        _ if name == "instrument.json" => Some(MAX_JSON),
        // A kit file's document: its name and sound.
        _ if name == "kit.json" => Some(MAX_JSON),
        Some("audio") if is_wav(name) => Some(MAX_TAKE_BYTES),
        Some("audio" | "instruments" | "characters") if json => Some(MAX_JSON),
        Some("samples" | "instruments") if is_wav(name) => Some(MAX_WAV),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain_and_known() {
        for good in [
            "mimetype",
            "song.json",
            "instrument.json",
            "kit.json",
            "audio/abc.wav",
            "audio/abc.json",
            "samples/abc.wav",
            "instruments/my-reed/samples/c4.WAV",
            "characters/my-room.json",
        ] {
            assert!(cap(good).is_some(), "{good}");
        }
        for bad in [
            "../song.json",
            "audio/../song.json",
            "/song.json",
            "audio\\x.wav",
            "C:/song.json",
            "audio//x.wav",
            ".hidden.json",
            "audio/x.mp3",
            "readme.txt",
            "audio/",
            "samples/x.json",
            "a/b/c/d/e/f/g.json",
        ] {
            assert!(cap(bad).is_none(), "{bad}");
        }
        assert_eq!(cap("audio/x.wav"), Some(MAX_TAKE_BYTES));
        assert_eq!(cap("samples/x.wav"), Some(MAX_WAV));
    }
}
