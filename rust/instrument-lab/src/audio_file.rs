//! Reading audio files without new dependencies: WAV (see [`crate::wav`]),
//! AIFF and uncompressed AIFF-C (`NONE`/`twos`, `sowt`, `fl32`, `fl64`,
//! `raw `), and FLAC (through `note-audio-assets`' decoder, at the file's own
//! rate). The format is chosen by the file's magic bytes, not its name.
//! Other formats (m4a, mp3, ...) are refused by [`read`];
//! [`read_recording`] converts them with `ffmpeg` when it is installed.
use crate::wav::{self, downmix_gains, error, finish, WavError};
use crate::Audio;

/// Decode WAV, AIFF/AIFF-C or FLAC bytes.
pub fn decode(bytes: &[u8]) -> Result<Audio, WavError> {
    match bytes.get(0..4) {
        Some(b"RIFF") => wav::decode(bytes),
        Some(b"FORM") => decode_aiff(bytes),
        Some(b"fLaC") => decode_flac(bytes),
        _ => Err(error(
            "not a WAV, AIFF or FLAC file (other formats need converting first)",
        )),
    }
}
/// Read and decode a file (see [`decode`]).
pub fn read(path: &std::path::Path) -> Result<Audio, WavError> {
    let bytes =
        std::fs::read(path).map_err(|e| error(format!("cannot read {}: {e}", path.display())))?;
    decode(&bytes)
}

/// Read a recording: WAV, AIFF or FLAC directly; anything else through
/// `ffmpeg` (when installed) into a temporary 32-bit float WAV under
/// `temp_dir`, deleted once read. The temporary name is unique per process
/// and call, so concurrent readers never share one.
pub fn read_recording(path: &std::path::Path, temp_dir: &std::path::Path) -> Result<Audio, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let error = match read(path) {
        Ok(audio) => return Ok(audio),
        Err(e) => e.to_string(),
    };
    let temp = temp_dir.join(format!(
        "note-capture-{}-{}.wav",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let converted = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(path)
        .args(["-vn", "-acodec", "pcm_f32le", "-f", "wav"])
        .arg(&temp)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status();
    let result = match converted {
        Ok(status) if status.success() => {
            read(&temp).map_err(|e| format!("{} (converted by ffmpeg): {e}", path.display()))
        }
        Ok(status) => Err(format!(
            "{}: {error}; ffmpeg could not convert it ({status})",
            path.display()
        )),
        Err(_) => Err(format!(
            "{}: {error}; install ffmpeg to read other formats",
            path.display()
        )),
    };
    let _ = std::fs::remove_file(&temp);
    result
}

/// Decode AIFF or uncompressed AIFF-C bytes: the app's shared reader
/// (`note_instrument::library::aiff`), mixed to stereo as WAVs are.
pub fn decode_aiff(bytes: &[u8]) -> Result<Audio, WavError> {
    let wav = note_instrument::library::aiff::parse(bytes).map_err(|e| error(e.message))?;
    let channels = usize::from(wav.channels);
    let gains = downmix_gains(channels, None);
    let mut left = Vec::with_capacity(wav.frames);
    let mut right = Vec::with_capacity(wav.frames);
    for frame in wav.samples.chunks_exact(channels) {
        let (mut l, mut r) = (0.0f64, 0.0f64);
        for (v, (gl, gr)) in frame.iter().zip(&gains) {
            l += gl * f64::from(*v);
            r += gr * f64::from(*v);
        }
        left.push(l as f32);
        right.push(r as f32);
    }
    finish(wav.rate, left, right)
}

/// Decode FLAC bytes at the file's own sample rate.
pub fn decode_flac(bytes: &[u8]) -> Result<Audio, WavError> {
    if bytes.len() < 42 || &bytes[0..4] != b"fLaC" {
        return Err(error("not a FLAC file"));
    }
    // STREAMINFO follows the 4-byte block header; the rate is 20 bits at 10.
    let rate =
        (u32::from(bytes[18]) << 12) | (u32::from(bytes[19]) << 4) | (u32::from(bytes[20]) >> 4);
    let pcm = note_audio_assets::decode_flac(bytes, f64::from(rate))
        .map_err(|e| error(format!("FLAC: {e}")))?;
    let left = pcm.channel(0).unwrap_or(&[]).to_vec();
    let right = pcm.channel(1).map_or_else(|| left.clone(), <[f32]>::to_vec);
    finish(rate, left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn aiff(kind: Option<&[u8; 4]>, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut comm = Vec::new();
        comm.extend_from_slice(&channels.to_be_bytes());
        comm.extend_from_slice(
            &((data.len() / usize::from(channels * bits.div_ceil(8))) as u32).to_be_bytes(),
        );
        comm.extend_from_slice(&bits.to_be_bytes());
        // 44100 as an 80-bit extended float.
        comm.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]);
        if let Some(k) = kind {
            comm.extend_from_slice(k);
            comm.extend_from_slice(&[0, 0]);
        }
        let mut body = Vec::new();
        body.extend_from_slice(if kind.is_some() { b"AIFC" } else { b"AIFF" });
        body.extend_from_slice(b"COMM");
        body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
        body.extend_from_slice(&comm);
        body.extend_from_slice(b"SSND");
        body.extend_from_slice(&((data.len() + 8) as u32).to_be_bytes());
        body.extend_from_slice(&[0; 8]);
        body.extend_from_slice(data);
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }
    #[test]
    fn aiff_and_aifc_decode() {
        let a = decode(&aiff(None, 1, 16, &[0x40, 0x00, 0x80, 0x00])).unwrap();
        assert_eq!((a.rate, &a.left[..]), (44100, &[0.5, -1.0][..]));
        let a = decode(&aiff(None, 2, 24, &[0x40, 0, 0, 0xc0, 0, 0])).unwrap();
        assert_eq!((a.left[0], a.right[0]), (0.5, -0.5));
        let a = decode(&aiff(Some(b"sowt"), 1, 16, &[0x00, 0x40])).unwrap();
        assert_eq!(a.left, [0.5]);
        let a = decode(&aiff(Some(b"fl32"), 1, 32, &0.25f32.to_be_bytes())).unwrap();
        assert_eq!(a.left, [0.25]);
        let a = decode(&aiff(Some(b"fl64"), 1, 64, &(-0.125f64).to_be_bytes())).unwrap();
        assert_eq!(a.left, [-0.125]);
        let a = decode(&aiff(None, 1, 8, &[0x40, 0xc0])).unwrap();
        assert_eq!(a.left, [0.5, -0.5]);
        let e = decode(&aiff(Some(b"ulaw"), 1, 8, &[0; 4])).unwrap_err();
        assert!(e.0.contains("ulaw"), "{e}");
    }
    #[test]
    fn unknown_magic_is_refused() {
        assert!(decode(b"ID3\x04 an mp3")
            .unwrap_err()
            .0
            .contains("converting"));
    }
}
