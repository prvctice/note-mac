//! The strict WAV reader every library reader shares: the app's loader
//! and its audio tracks, the MCP server's upload check and the lab's
//! folder reads (zones and impulse files). One behaviour, chosen once:
//!
//! - PCM 8/16/24/32-bit integer or 32/64-bit IEEE float, plain or
//!   `WAVE_FORMAT_EXTENSIBLE` (whose subformat GUID must be the standard
//!   PCM/float one); anything else is refused, naming the encoding.
//! - 1 to 8 channels ([`MAX_CHANNELS`]); a library recording is mono or
//!   stereo ([`recording`]).
//! - A chunk that runs past the end of the file is a truncation (a writer
//!   still at work), never silently cut: [`WavError::truncated`].
//! - Non-finite float samples read as 0 (a single bad sample never makes a
//!   whole instrument unplayable).
//! - Files over 2 GiB are refused.
//!
//! [`info`] reads only the chunk headers (a file is probed without reading
//! its samples) and applies exactly the checks [`parse`] does, so a probe
//! and a decode never disagree.
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Most channels a WAV may have.
pub const MAX_CHANNELS: u16 = 8;
/// Largest WAV file read.
pub const MAX_BYTES: u64 = 2 << 30;
/// Highest sample rate accepted.
pub const MAX_RATE: u32 = 1_536_000;
/// The tail of the standard PCM / IEEE float subformat GUIDs
/// (`xxxxxxxx-0000-0010-8000-00AA00389B71`).
const SUBFORMAT_TAIL: [u8; 14] = [
    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// Why a WAV was refused. `truncated` marks a file that ends early (a
/// writer still at work, worth a quiet retry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavError {
    pub message: String,
    pub truncated: bool,
}
impl WavError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            truncated: false,
        }
    }
    fn truncated(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            truncated: true,
        }
    }
}
impl std::fmt::Display for WavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for WavError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Pcm,
    Float,
}

/// What a WAV's headers say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavInfo {
    pub encoding: Encoding,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub frames: usize,
    /// Where the samples start and how many bytes they take.
    pub data_at: u64,
    pub data_len: u64,
}
impl WavInfo {
    /// Seconds of audio.
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate)
    }
    /// Frames once converted to `rate` (the engine rate).
    pub fn frames_at(&self, rate: u32) -> usize {
        (self.frames as f64 * f64::from(rate) / f64::from(self.rate)).round() as usize
    }
}

/// A decoded WAV: interleaved samples in [-1, 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    pub frames: usize,
    /// Interleaved; non-finite float samples are 0.
    pub samples: Vec<f32>,
}
impl Wav {
    /// One plane per channel.
    pub fn planes(&self) -> Vec<Vec<f32>> {
        let channels = usize::from(self.channels);
        (0..channels)
            .map(|c| {
                self.samples
                    .iter()
                    .skip(c)
                    .step_by(channels)
                    .copied()
                    .collect()
            })
            .collect()
    }
}

/// Random access to a WAV's bytes (a slice in memory or a file).
trait Source {
    fn len(&self) -> u64;
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<(), WavError>;
}
impl Source for &[u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<(), WavError> {
        let at = at as usize;
        let bytes = self
            .get(at..at + buf.len())
            .ok_or_else(|| WavError::truncated("WAV header is truncated."))?;
        buf.copy_from_slice(bytes);
        Ok(())
    }
}
struct FileSource {
    file: std::fs::File,
    len: u64,
}
impl Source for FileSource {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<(), WavError> {
        if at + buf.len() as u64 > self.len {
            return Err(WavError::truncated("WAV header is truncated."));
        }
        self.file
            .seek(SeekFrom::Start(at))
            .and_then(|_| self.file.read_exact(buf))
            .map_err(|e| WavError::new(format!("cannot read: {e}")))
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Walk the chunks up to `data` and check the format.
fn walk(source: &mut dyn Source) -> Result<WavInfo, WavError> {
    let len = source.len();
    if len > MAX_BYTES {
        return Err(WavError::new("WAV file is larger than 2 GB."));
    }
    let mut head = [0u8; 12];
    if len < 12 {
        return Err(WavError::new("Not a RIFF/WAVE file."));
    }
    source.read_at(0, &mut head)?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(WavError::new("Not a RIFF/WAVE file."));
    }
    let mut at = 12u64;
    let mut format: Option<(Encoding, u16, u32, u16, u16)> = None;
    let mut data: Option<(u64, u64)> = None;
    while at + 8 <= len {
        let mut chunk = [0u8; 8];
        source.read_at(at, &mut chunk)?;
        let size = u64::from(u32_at(&chunk, 4));
        let body_at = at + 8;
        if body_at + size > len {
            return Err(WavError::truncated(
                "WAV chunk runs past the end of the file (truncated).",
            ));
        }
        match &chunk[0..4] {
            b"fmt " => {
                if size < 16 {
                    return Err(WavError::new("WAV fmt chunk is too short."));
                }
                let mut body = vec![0u8; size.min(64) as usize];
                source.read_at(body_at, &mut body)?;
                let mut tag = u16_at(&body, 0);
                let channels = u16_at(&body, 2);
                let rate = u32_at(&body, 4);
                let align = u16_at(&body, 12);
                let bits = u16_at(&body, 14);
                if tag == 0xFFFE {
                    if size < 40 || u16_at(&body, 16) < 22 {
                        return Err(WavError::new("WAV extensible fmt chunk is too short."));
                    }
                    if body[26..40] != SUBFORMAT_TAIL {
                        return Err(WavError::new("Unsupported WAV extensible subformat."));
                    }
                    tag = u16_at(&body, 24);
                }
                let encoding = match (tag, bits) {
                    (1, 8 | 16 | 24 | 32) => Encoding::Pcm,
                    (3, 32 | 64) => Encoding::Float,
                    _ => {
                        return Err(WavError::new(format!(
                            "Unsupported WAV encoding (tag {tag}, {bits} bits)."
                        )))
                    }
                };
                if channels == 0 || channels > MAX_CHANNELS {
                    return Err(WavError::new(format!(
                        "WAV has {channels} channels; 1 to {MAX_CHANNELS} are supported."
                    )));
                }
                if rate == 0 || rate > MAX_RATE {
                    return Err(WavError::new(format!(
                        "WAV sample rate {rate} is out of range."
                    )));
                }
                if u32::from(align) != u32::from(channels) * (u32::from(bits) / 8) {
                    return Err(WavError::new(
                        "WAV block alignment does not match its format.",
                    ));
                }
                format = Some((encoding, channels, rate, align, bits));
            }
            b"data" => {
                if format.is_none() {
                    return Err(WavError::new("WAV data chunk precedes its fmt chunk."));
                }
                data = Some((body_at, size));
                break;
            }
            _ => {}
        }
        at = body_at + size + (size & 1);
    }
    // No fmt or data chunk is never a finished WAV: most likely a writer
    // that has not written them yet, so it is retried like a truncation.
    let (encoding, channels, rate, align, bits) =
        format.ok_or_else(|| WavError::truncated("WAV has no fmt chunk."))?;
    let (data_at, data_len) = data.ok_or_else(|| WavError::truncated("WAV has no data chunk."))?;
    let frames = (data_len / u64::from(align)) as usize;
    Ok(WavInfo {
        encoding,
        rate,
        channels,
        bits,
        frames,
        data_at,
        data_len: frames as u64 * u64::from(align),
    })
}

/// The headers of a WAV in memory.
pub fn info_of(bytes: &[u8]) -> Result<WavInfo, WavError> {
    walk(&mut &bytes[..])
}
/// The headers of a WAV file, without reading its samples.
pub fn info(path: &Path) -> Result<WavInfo, WavError> {
    let file = std::fs::File::open(path).map_err(|e| WavError::new(format!("cannot read: {e}")))?;
    let len = file
        .metadata()
        .map_err(|e| WavError::new(format!("cannot read: {e}")))?
        .len();
    walk(&mut FileSource { file, len })
}

/// Decode `data`, whole samples of the WAV `info` describes, as [`Wav`] keeps
/// them.
pub fn samples(info: &WavInfo, data: &[u8]) -> Vec<f32> {
    let width = usize::from(info.bits / 8);
    let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
    data.chunks_exact(width)
        .map(|s| match (info.encoding, info.bits) {
            (Encoding::Pcm, 8) => (f32::from(s[0]) - 128.0) / 128.0,
            (Encoding::Pcm, 16) => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
            (Encoding::Pcm, 24) => {
                (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0
            }
            (Encoding::Pcm, _) => {
                i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0
            }
            (Encoding::Float, 32) => finite(f32::from_le_bytes([s[0], s[1], s[2], s[3]])),
            (Encoding::Float, _) => {
                finite(f64::from_le_bytes(s.try_into().unwrap_or([0; 8])) as f32)
            }
        })
        .collect()
}

/// Decode a WAV in memory.
pub fn parse(bytes: &[u8]) -> Result<Wav, WavError> {
    let info = info_of(bytes)?;
    let start = info.data_at as usize;
    let data = &bytes[start..start + info.data_len as usize];
    let samples = samples(&info, data);
    Ok(Wav {
        rate: info.rate,
        channels: info.channels,
        frames: info.frames,
        samples,
    })
}
/// Read and decode a WAV file (at most [`MAX_BYTES`]).
pub fn read(path: &Path) -> Result<Wav, WavError> {
    let len = std::fs::metadata(path)
        .map_err(|e| WavError::new(format!("cannot read: {e}")))?
        .len();
    if len > MAX_BYTES {
        return Err(WavError::new("WAV file is larger than 2 GB."));
    }
    let bytes = std::fs::read(path).map_err(|e| WavError::new(format!("cannot read: {e}")))?;
    parse(&bytes)
}

/// The library's rule for a recording (a zone or an impulse response): a
/// WAV this reader accepts, mono or stereo, with audio in it.
pub fn recording_rule(info: &WavInfo) -> Result<(), WavError> {
    if !(1..=2).contains(&info.channels) {
        return Err(WavError::new(format!(
            "has {} channels; recordings are mono or stereo",
            info.channels
        )));
    }
    if info.frames == 0 {
        // A header with no samples yet: a writer at work, or an empty file.
        return Err(WavError::truncated("has no audio"));
    }
    Ok(())
}
/// [`parse`] with the [`recording_rule`].
pub fn recording(bytes: &[u8]) -> Result<Wav, WavError> {
    recording_rule(&info_of(bytes)?)?;
    parse(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(
        tag: u16,
        channels: u16,
        rate: u32,
        bits: u16,
        extensible: bool,
        data: &[u8],
    ) -> Vec<u8> {
        let align = channels * bits / 8;
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&(if extensible { 0xFFFE } else { tag }).to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
        fmt.extend_from_slice(&align.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        if extensible {
            fmt.extend_from_slice(&22u16.to_le_bytes());
            fmt.extend_from_slice(&bits.to_le_bytes());
            fmt.extend_from_slice(&0u32.to_le_bytes());
            fmt.extend_from_slice(&tag.to_le_bytes());
            fmt.extend_from_slice(&SUBFORMAT_TAIL);
        }
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&((4 + 8 + fmt.len() + 8 + data.len()) as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        b.extend_from_slice(&fmt);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    #[test]
    fn a_probe_and_a_decode_agree_and_truncation_is_flagged() {
        let pcm: Vec<u8> = (0..400u16).flat_map(|i| (i * 50).to_le_bytes()).collect();
        let good = header(1, 2, 48000, 16, false, &pcm);
        let probed = info_of(&good).unwrap();
        let wav = parse(&good).unwrap();
        assert_eq!(
            (probed.frames, probed.channels, probed.rate),
            (200, 2, 48000)
        );
        assert_eq!(wav.frames, probed.frames);
        assert_eq!(wav.planes().len(), 2);
        // A data chunk that runs past the end is a truncation, not a short file.
        for cut in [good.len() - 1, good.len() - 300, 40] {
            let e = info_of(&good[..cut]).unwrap_err();
            assert!(e.truncated, "{cut}: {e}");
            assert_eq!(parse(&good[..cut]).unwrap_err(), e);
        }
        // The same answer from a file.
        let dir = std::env::temp_dir().join(format!("note-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.wav");
        std::fs::write(&path, &good[..good.len() - 2]).unwrap();
        assert!(info(&path).unwrap_err().truncated);
        std::fs::write(&path, &good).unwrap();
        assert_eq!(info(&path).unwrap(), probed);
        assert_eq!(read(&path).unwrap(), wav);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rules_are_strict_and_named() {
        // Extensible float with the standard GUID reads; another GUID does not.
        let float: Vec<u8> = [0.5f32, f32::NAN, -0.25, f32::INFINITY]
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        let ext = header(3, 1, 44100, 32, true, &float);
        let wav = parse(&ext).unwrap();
        assert_eq!(
            wav.samples,
            vec![0.5, 0.0, -0.25, 0.0],
            "non-finite reads as 0"
        );
        let mut odd = ext.clone();
        let guid = odd.windows(14).position(|w| w == SUBFORMAT_TAIL).unwrap();
        odd[guid + 13] ^= 1;
        assert!(parse(&odd).unwrap_err().message.contains("subformat"));
        // Nine channels, a 12-bit PCM, a bad alignment, not RIFF at all.
        assert!(parse(&header(1, 9, 48000, 16, false, &[0; 18]))
            .unwrap_err()
            .message
            .contains("9 channels"));
        assert!(parse(&header(1, 1, 48000, 12, false, &[0; 4])).is_err());
        let mut bad = header(1, 1, 48000, 16, false, &[0; 4]);
        bad[32] = 7;
        assert!(parse(&bad).unwrap_err().message.contains("alignment"));
        assert!(parse(b"RIFF\0\0\0\0WAVE").is_err());
        // The library's recording rule: mono or stereo, with audio.
        let three = header(1, 3, 48000, 16, false, &[0; 12]);
        assert!(recording(&three)
            .unwrap_err()
            .message
            .contains("3 channels"));
        let empty = header(1, 1, 48000, 16, false, &[]);
        assert!(recording(&empty).unwrap_err().truncated);
    }
}
