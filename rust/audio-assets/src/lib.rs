//! Audio preparation from encoded bytes, shared by both hosts. All decoding,
//! allocation and sample-rate conversion happen outside the audio callback.
pub mod cache;
pub mod pending;
mod resample;
#[cfg(test)]
mod tests;
mod wasm;

use note_dsp::sample::{Pcm, MAX_FRAMES};
use std::{fmt, io::Cursor};

pub const MAX_ENCODED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    EncodedSize,
    Metadata,
    UnsupportedFormat,
    Capacity,
    SampleRate,
    Decode(claxon::Error),
    Pcm(note_dsp::Error),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EncodedSize => f.write_str("encoded audio exceeds preparation bounds"),
            Self::Metadata => f.write_str("invalid or incomplete FLAC metadata"),
            Self::UnsupportedFormat => f.write_str("unsupported FLAC geometry"),
            Self::Capacity => f.write_str("decoded audio exceeds preparation bounds"),
            Self::SampleRate => f.write_str("invalid target sample rate"),
            Self::Decode(e) => write!(f, "FLAC decode: {e}"),
            Self::Pcm(e) => write!(f, "prepared PCM: {e}"),
        }
    }
}
impl std::error::Error for Error {}

fn rate_valid(rate: f64) -> bool {
    rate.is_finite() && (8000.0..=384000.0).contains(&rate)
}
fn output_frames(input: usize, ratio: f64) -> Result<usize, Error> {
    let frames = (input as f64 / ratio).floor();
    if !(1.0..=MAX_FRAMES as f64).contains(&frames) {
        return Err(Error::Capacity);
    }
    Ok(frames as usize)
}
fn validate_metadata(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() < 42 || bytes.len() > MAX_ENCODED_BYTES {
        return Err(Error::EncodedSize);
    }
    if &bytes[..4] != b"fLaC" || bytes[4] & 127 != 0 || bytes[5..8] != [0, 0, 34] {
        return Err(Error::Metadata);
    }
    let mut at = 4;
    loop {
        let header = bytes.get(at..at + 4).ok_or(Error::Metadata)?;
        let length =
            usize::from(header[1]) * 65536 + usize::from(header[2]) * 256 + usize::from(header[3]);
        if header[0] & 127 == 127 {
            return Err(Error::Metadata);
        }
        at = at.checked_add(4 + length).ok_or(Error::Metadata)?;
        if at > bytes.len() {
            return Err(Error::Metadata);
        }
        if header[0] & 128 != 0 {
            return Ok(());
        }
    }
}

/// Decode bounded mono/stereo, 4–24-bit FLAC and convert it to the host rate.
/// No file or network access, playback state or cache mutation occurs here.
pub fn decode_flac(bytes: &[u8], target_rate: f64) -> Result<Pcm, Error> {
    if !rate_valid(target_rate) {
        return Err(Error::SampleRate);
    }
    validate_metadata(bytes)?;
    let mut reader = claxon::FlacReader::new_ext(
        Cursor::new(bytes),
        claxon::FlacReaderOptions {
            metadata_only: false,
            read_vorbis_comment: false,
        },
    )
    .map_err(Error::Decode)?;
    let info = reader.streaminfo();
    if !(1..=2).contains(&info.channels)
        || !(4..=24).contains(&info.bits_per_sample)
        || !rate_valid(f64::from(info.sample_rate))
    {
        return Err(Error::UnsupportedFormat);
    }
    let frames = info.samples.ok_or(Error::Metadata)?;
    if frames == 0 || frames > MAX_FRAMES as u64 {
        return Err(Error::Capacity);
    }
    let frames = frames as usize;
    let ratio = f64::from(info.sample_rate) / target_rate;
    output_frames(frames, ratio)?;
    let channels = info.channels as usize;
    let mut left = Vec::with_capacity(frames);
    let mut right = (channels == 2).then(|| Vec::with_capacity(frames));
    let scale = 2.0_f32.powi(1 - info.bits_per_sample as i32);
    // Browser decoding routes <=16-bit FLAC through signed-i16 sample traits:
    // positive full-scale uses 32767 and negative full-scale uses 32768.
    // Wider i32-to-f32 conversion rounds its positive divisor to a power of two.
    let positive_scale = if info.bits_per_sample <= 16 {
        (1.0_f32 / 32767.0) * 2.0_f32.powi(16 - info.bits_per_sample as i32)
    } else {
        scale
    };
    let convert = |value: i32| value as f32 * if value < 0 { scale } else { positive_scale };
    let mut samples = reader.samples();
    for _ in 0..frames {
        left.push(convert(
            samples
                .next()
                .ok_or(Error::Metadata)?
                .map_err(Error::Decode)?,
        ));
        if let Some(r) = &mut right {
            r.push(convert(
                samples
                    .next()
                    .ok_or(Error::Metadata)?
                    .map_err(Error::Decode)?,
            ));
        }
    }
    // Never accept a partial recording or geometry which disagrees with its
    // metadata. The decoder owns the single interleaved iterator throughout.
    if samples.next().transpose().map_err(Error::Decode)?.is_some() {
        return Err(Error::Metadata);
    }
    if f64::from(info.sample_rate) != target_rate {
        left = resample::channel(&left, ratio)?;
        right = right
            .as_deref()
            .map(|r| resample::channel(r, ratio))
            .transpose()?;
    }
    Pcm::new(
        target_rate,
        left.into_boxed_slice(),
        right.map(Vec::into_boxed_slice),
    )
    .map_err(Error::Pcm)
}
