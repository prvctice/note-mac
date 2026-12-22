//! What a file's own bytes say before Core Audio opens it: whether it is
//! audio at all, copy-protected, a video without sound or cut off, and, for
//! an MP3, how much silence its encoder added around the music.
use super::ImportError;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(super) const MISSING: &str = "That file can't be found.";
pub(super) const FORBIDDEN: &str = "NOTE isn't allowed to open that file.";
pub(super) const EMPTY: &str = "That file is empty.";
pub(super) const NOT_AUDIO: &str = "That isn't an audio file NOTE can read.";
pub(super) const DAMAGED: &str = "That file is damaged and can't be read.";
pub(super) const PROTECTED: &str = "That file is copy-protected, so NOTE can't use it.";
pub(super) const NO_SOUND: &str = "That video has no sound in it.";

/// An MP3's encoder delay and padding, and every sample its frames hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gapless {
    pub delay: u64,
    pub padding: u64,
    pub samples: u64,
}

#[derive(Debug, Default)]
pub(super) struct Facts {
    /// The bytes start like a kind of audio file.
    pub known: bool,
    /// The file is shorter than its own header says.
    pub short: bool,
    /// A bare stream of packets (MP3, ADTS AAC): without an MP3's gapless
    /// tag, its length is only Core Audio's estimate from the bit rate.
    pub stream: bool,
    pub gapless: Option<Gapless>,
}
impl Facts {
    /// Why Core Audio could not open it.
    pub fn unreadable(&self) -> ImportError {
        ImportError::refused(if self.known { DAMAGED } else { NOT_AUDIO })
    }
}

pub(super) fn inspect(path: &Path) -> Result<Facts, ImportError> {
    let io = |e: std::io::Error| {
        ImportError::refused(match e.kind() {
            std::io::ErrorKind::NotFound => MISSING,
            std::io::ErrorKind::PermissionDenied => FORBIDDEN,
            _ => DAMAGED,
        })
    };
    let metadata = std::fs::metadata(path).map_err(io)?;
    // A folder or a pipe is not opened: reading a pipe would wait for ever.
    if !metadata.is_file() {
        return Err(ImportError::refused(NOT_AUDIO));
    }
    let length = metadata.len();
    if length == 0 {
        return Err(ImportError::refused(EMPTY));
    }
    let mut file = File::open(path).map_err(io)?;
    let mut head = Vec::new();
    (&mut file)
        .take(64 << 10)
        .read_to_end(&mut head)
        .map_err(io)?;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut facts = Facts {
        known: true,
        ..Facts::default()
    };
    let at = |i: usize| head.get(i..i + 4).unwrap_or_default();
    let size = |bytes: [u8; 4], big: bool| {
        u64::from(if big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let word = <[u8; 4]>::try_from(at(4)).unwrap_or_default();
    match at(0) {
        b"RIFF" if at(8) == b"WAVE" => facts.short = size(word, false) + 8 > length + 1,
        b"FORM" if at(8) == b"AIFF" || at(8) == b"AIFC" => {
            facts.short = size(word, true) + 8 > length + 1
        }
        b"RF64" | b"BW64" | b"fLaC" | b"caff" => {}
        _ if at(4) == b"ftyp" => movie(&mut file, length, at(8) == b"M4P ")?,
        [b'I', b'D', b'3', _] => {
            facts.stream = true;
            facts.gapless = gapless(&mut file, id3_length(&head));
        }
        [0xff, second, ..] if second & 0xe0 == 0xe0 => {
            facts.stream = true;
            facts.gapless = gapless(&mut file, 0);
        }
        // An MP3 may start with some other junk; only its name says so.
        _ if extension == "mp3" || extension == "aac" => {
            facts.stream = true;
            facts.known = head.windows(2).any(|w| w[0] == 0xff && w[1] & 0xe0 == 0xe0);
        }
        _ => facts.known = false,
    }
    if !facts.known {
        return Err(ImportError::refused(NOT_AUDIO));
    }
    Ok(facts)
}

fn id3_length(head: &[u8]) -> u64 {
    let Some(header) = head.get(..10) else {
        return 0;
    };
    let size = header[6..10]
        .iter()
        .fold(0u64, |n, &b| (n << 7) | u64::from(b & 0x7f));
    let footer = if header[5] & 0x10 != 0 { 10 } else { 0 };
    10 + size + footer
}

/// The LAME (or FFmpeg) tag in an MP3's first frame, which starts at `start`.
fn gapless(file: &mut File, start: u64) -> Option<Gapless> {
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut frame = [0u8; 200];
    file.read_exact(&mut frame).ok()?;
    parse_gapless(&frame)
}

pub(super) fn parse_gapless(frame: &[u8]) -> Option<Gapless> {
    if frame.len() < 4 || frame[0] != 0xff || frame[1] & 0xe0 != 0xe0 {
        return None;
    }
    // Layer III only; MPEG 1 has twice the samples of MPEG 2 and 2.5.
    if (frame[1] >> 1) & 3 != 1 {
        return None;
    }
    let first_version = (frame[1] >> 3) & 3 == 3;
    let mono = frame[3] >> 6 == 3;
    let side = match (first_version, mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let mut at = 4 + side;
    let tag = frame.get(at..at + 8)?;
    if &tag[..4] != b"Xing" && &tag[..4] != b"Info" {
        return None;
    }
    let flags = tag[7];
    at += 8;
    if flags & 1 == 0 {
        return None;
    }
    let count = u32::from_be_bytes(frame.get(at..at + 4)?.try_into().ok()?);
    at += 4;
    for (bit, bytes) in [(2, 4), (4, 100), (8, 4)] {
        if flags & bit != 0 {
            at += bytes;
        }
    }
    let lame = frame.get(at..at + 24)?;
    if !lame[..4].iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let delay = (u64::from(lame[21]) << 4) | u64::from(lame[22] >> 4);
    let padding = (u64::from(lame[22] & 0x0f) << 8) | u64::from(lame[23]);
    Some(Gapless {
        delay,
        padding,
        samples: u64::from(count) * if first_version { 1152 } else { 576 },
    })
}

/// Refuse an MP4-family file that is protected, or that has pictures and no
/// sound. One without a readable index is left for Core Audio to refuse.
fn movie(file: &mut File, length: u64, protected_brand: bool) -> Result<(), ImportError> {
    const LARGEST_INDEX: u64 = 64 << 20;
    if protected_brand {
        return Err(ImportError::refused(PROTECTED));
    }
    let mut at = 0u64;
    while at + 8 <= length {
        let mut header = [0u8; 16];
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut header[..8]).is_err() {
            break;
        }
        let mut size = u64::from(u32::from_be_bytes(
            header[..4].try_into().unwrap_or_default(),
        ));
        let mut body = 8;
        if size == 1 && file.read_exact(&mut header[8..]).is_ok() {
            size = u64::from_be_bytes(header[8..].try_into().unwrap_or_default());
            body = 16;
        }
        if size == 0 {
            size = length - at;
        }
        if size < body {
            break;
        }
        if &header[4..8] == b"moov" && size - body <= LARGEST_INDEX {
            let mut index = Vec::new();
            if file.take(size - body).read_to_end(&mut index).is_err() {
                break;
            }
            let mut tracks = Tracks::default();
            walk(&index, &mut tracks, 0);
            if tracks.protected {
                return Err(ImportError::refused(PROTECTED));
            }
            if tracks.pictures && !tracks.sound {
                return Err(ImportError::refused(NO_SOUND));
            }
            break;
        }
        at = at.saturating_add(size);
    }
    Ok(())
}

#[derive(Default)]
struct Tracks {
    sound: bool,
    pictures: bool,
    protected: bool,
}

fn walk(mut boxes: &[u8], tracks: &mut Tracks, depth: usize) {
    while boxes.len() >= 8 {
        let size = u32::from_be_bytes([boxes[0], boxes[1], boxes[2], boxes[3]]) as usize;
        if size < 8 || size > boxes.len() {
            return;
        }
        let body = &boxes[8..size];
        match &boxes[4..8] {
            b"trak" | b"mdia" | b"minf" | b"stbl" if depth < 8 => walk(body, tracks, depth + 1),
            b"hdlr" => match body.get(8..12) {
                Some(b"soun") => tracks.sound = true,
                Some(b"vide") => tracks.pictures = true,
                _ => {}
            },
            // The first sample entry's type: `drms` and `enca` are locked.
            b"stsd" => {
                tracks.protected |= matches!(body.get(12..16), Some(b"drms" | b"enca"));
            }
            _ => {}
        }
        boxes = &boxes[size..];
    }
}
