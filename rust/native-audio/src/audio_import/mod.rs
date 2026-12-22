//! Bringing a person's audio file in as a take, and fitting it to the song's
//! tempo. Offline work for a worker thread.
//!
//! [`import`] reads WAV, AIFF, AIFF-C, FLAC, MP3, M4A/AAC and CAF (anything
//! Core Audio does), streaming, and writes an ordinary take: `take-N.wav`
//! (float32 at the engine's rate) and its `take-N.json`, which the audio
//! track loader reads like a recording. The original is only read, and the
//! take never refers back to it. [`stretch_take`] makes a new take at
//! another tempo.
pub mod decode;
mod layout;
mod probe;
mod stretch;
mod take;
pub mod tempo;

pub use decode::excerpt;
pub use stretch::{stretch_take, Stretched, MAX_SPEED, MIN_SPEED};
pub use take::sweep;
pub use tempo::TempoGuess;

use crate::audio_input::free_bytes;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The longest file a track takes.
pub const MAX_SECONDS: f64 = 30.0 * 60.0;
const TOO_LONG: &str = "That file is longer than a track can take (30 minutes).";
const CUT_OFF: &str = "That file is cut off and has less than a second of sound.";
const SILENT_FILE: &str = "There's no sound in that file.";

/// Told how far along the work is (0 to 1); returns `false` to cancel it.
pub type Progress<'a> = &'a mut dyn FnMut(f32) -> bool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The progress callback asked to stop.
    Cancelled,
    /// Why not, in a sentence for the person.
    Refused(String),
}
impl ImportError {
    fn refused(why: &str) -> Self {
        Self::Refused(why.into())
    }
}
impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Cancelled.",
            Self::Refused(why) => why,
        })
    }
}
impl std::error::Error for ImportError {}

/// A take made from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub path: PathBuf,
    /// Frames at `rate`.
    pub frames: u64,
    pub channels: u16,
    /// The take's rate: the engine's.
    pub rate: u32,
    /// The file's own rate.
    pub source_rate: u32,
    /// Largest sample magnitude; above 1 when the file goes over full scale.
    pub peak: f32,
    /// The file was cut off and the take holds what could be read.
    pub truncated: bool,
    pub tempo: Option<TempoGuess>,
}

/// Copy the sound of `source` into take `id` in `dir` at the engine's
/// `rate`. `song_bpm` is the tempo that half and double time are folded
/// toward. A cancel or failure leaves nothing behind.
pub fn import(
    source: &Path,
    dir: &Path,
    id: &str,
    rate: u32,
    song_bpm: Option<f64>,
    progress: Progress<'_>,
) -> Result<Imported, ImportError> {
    import_with(source, dir, id, rate, song_bpm, progress, free_bytes(dir))
}

fn import_with(
    source: &Path,
    dir: &Path,
    id: &str,
    rate: u32,
    song_bpm: Option<f64>,
    progress: Progress<'_>,
    free: Option<u64>,
) -> Result<Imported, ImportError> {
    let facts = probe::inspect(source)?;
    let mut reader = decode::Reader::open(source, Some(rate))?;
    let (channels, source_rate) = (reader.channels(), reader.file_rate());
    let limit = (MAX_SECONDS * f64::from(rate)) as u64;
    let expected = reader.expected_frames();
    // A length worked out from a bit rate may be far off either way.
    let exact = expected.filter(|_| !facts.stream || facts.gapless.is_some());
    if exact.is_some_and(|n| n > limit + u64::from(rate)) {
        return Err(ImportError::refused(TOO_LONG));
    }
    let bytes = expected
        .unwrap_or(0)
        .saturating_mul(u64::from(channels) * 4);
    if bytes >= take::MAX_TAKE_BYTES - 1024 {
        return Err(ImportError::refused(TOO_LONG));
    }
    take::room_for(free, bytes)?;
    let mut take = take::NewTake::create(dir, id, rate, channels)?;
    let mut chunk = Vec::new();
    let mut broken = false;
    loop {
        let done = take.frames() as f32 / expected.unwrap_or(limit).max(1) as f32;
        if !progress(done.min(1.0) * 0.9) {
            return Err(ImportError::Cancelled);
        }
        chunk.clear();
        match reader.read(&mut chunk) {
            Ok(true) => take.write(&chunk)?,
            Ok(false) => break,
            // What decoded before the damage is kept, if it is enough.
            Err(_) if take.frames() > 0 => {
                broken = true;
                break;
            }
            Err(error) => return Err(error),
        }
        if take.frames() > limit + u64::from(rate) {
            return Err(ImportError::refused(TOO_LONG));
        }
    }
    let frames = take.finish()?;
    // Compressed files state their length roughly: a second or two percent
    // short of it is not a cut.
    let slack = |n: u64| (n / 50).max(u64::from(rate) / 4);
    let truncated = broken || facts.short || exact.is_some_and(|n| frames + slack(n) < n);
    if truncated && frames <= u64::from(rate) {
        return Err(ImportError::refused(CUT_OFF));
    }
    if frames == 0 {
        return Err(ImportError::refused(SILENT_FILE));
    }
    if !progress(0.92) {
        return Err(ImportError::Cancelled);
    }
    let tempo = decode::excerpt(
        take.path(),
        0.0,
        tempo::ANALYSIS_SECONDS,
        tempo::ANALYSIS_RATE,
    )
    .ok()
    .and_then(|samples| tempo::guess_tempo(&samples, song_bpm));
    let peak = take.peak;
    if !progress(1.0) {
        return Err(ImportError::Cancelled);
    }
    let name = source.file_name().and_then(|n| n.to_str());
    let mut notes = json!({
        "rate": rate, "channels": channels, "frames": frames, "outputRate": rate,
        "drift": 1.0, "offsetMs": 0.0, "truncated": truncated, "error": null,
        "imported": {"name": name, "rate": source_rate},
    });
    // The file's own tempo, absent when unknown.
    if let Some(tempo) = tempo {
        notes["tempo"] = json!(tempo.bpm);
    }
    let path = take.keep(notes)?;
    Ok(Imported {
        path,
        frames,
        channels,
        rate,
        source_rate,
        peak,
        truncated,
        tempo,
    })
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use super::*;
    use crate::audio_input::wav::tests::{fail_writes_after, TempDir};
    use crate::audio_input::WavWriter;

    #[test]
    fn audio_import_a_full_disk_leaves_nothing() {
        let dir = TempDir::new("import-full");
        let source = dir.path("song.wav");
        let mut writer = WavWriter::create(&source, 48_000, 2).unwrap();
        writer.write_frames(&vec![0.1; 48_000 * 2 * 10]).unwrap();
        writer.finish().unwrap();
        let takes = TempDir::new("import-full-takes");
        let left = || std::fs::read_dir(&takes.0).unwrap().count();
        let no_room = ImportError::refused(take::NO_ROOM);
        // Too little free space to begin with.
        let got = import_with(
            &source,
            &takes.0,
            "take-1",
            48_000,
            None,
            &mut |_| true,
            Some(1 << 20),
        );
        assert_eq!(got.unwrap_err(), no_room);
        assert_eq!(left(), 0);
        // The disk fills while the take is being written.
        fail_writes_after(&takes.path("take-2.wav.import"), 100_000);
        let got = import(&source, &takes.0, "take-2", 48_000, None, &mut |_| true);
        assert_eq!(got.unwrap_err(), no_room);
        assert_eq!(left(), 0);
        fail_writes_after(&takes.path("take-3.wav.import"), 100_000);
        let got = stretch_take(&source, &takes.0, "take-3", 0.9, &mut |_| true);
        assert_eq!(got.unwrap_err(), no_room);
        assert_eq!(left(), 0);
    }

    #[test]
    fn audio_import_reads_the_silence_an_mp3_encoder_adds() {
        // MPEG 1 stereo, an Info tag counting 100 frames, delay 576, padding 1000.
        let mut frame = vec![0u8; 200];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
        frame[36..44].copy_from_slice(b"Info\0\0\0\x01");
        frame[44..48].copy_from_slice(&100u32.to_be_bytes());
        frame[48..52].copy_from_slice(b"LAME");
        frame[69..72].copy_from_slice(&[0x24, 0x03, 0xe8]);
        let got = probe::parse_gapless(&frame).unwrap();
        assert_eq!((got.delay, got.padding, got.samples), (576, 1000, 115_200));
        frame[36] = b'Z';
        assert_eq!(probe::parse_gapless(&frame), None);
    }
}
