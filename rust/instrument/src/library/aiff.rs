//! The AIFF reader every app reader shares (the drum machine's sampler, the
//! lab's recordings): AIFF and uncompressed AIFF-C (`NONE`/`twos`, `sowt`,
//! `fl32`, `fl64`, `raw `), 1 to 32 channels, 8 to 384 kHz, into the same
//! interleaved [`Wav`] the WAV reader gives. Compressed AIFF-C (`ulaw`,
//! `ima4`, ...) is refused, naming its compression.
use super::wav::{Wav, WavError};

fn error(message: impl Into<String>) -> WavError {
    WavError {
        message: message.into(),
        truncated: false,
    }
}
fn be16(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}
fn be32(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
/// An IEEE 754 80-bit extended float (AIFF's sample rate).
fn extended(b: &[u8]) -> f64 {
    let exponent = i32::from(be16(b, 0) & 0x7fff);
    let mantissa = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if exponent == 0 && mantissa == 0 {
        return 0.0;
    }
    let value = mantissa as f64 * 2f64.powi(exponent - 16383 - 63);
    if be16(b, 0) & 0x8000 != 0 {
        -value
    } else {
        value
    }
}

/// How one sample is stored.
#[derive(Clone, Copy)]
enum Layout {
    /// Signed (or 8-bit unsigned) integer of `bits`, big- or little-endian.
    Int {
        bits: u16,
        unsigned: bool,
        big: bool,
    },
    Float32,
    Float64,
}
impl Layout {
    fn width(self) -> usize {
        match self {
            Layout::Int { bits, .. } => usize::from(bits.div_ceil(8)),
            Layout::Float32 => 4,
            Layout::Float64 => 8,
        }
    }
    fn read(self, b: &[u8]) -> f32 {
        match self {
            Layout::Int { unsigned: true, .. } => (f32::from(b[0]) - 128.0) / 128.0,
            Layout::Int { big, .. } => {
                let w = b.len();
                let mut le = [0u8; 8];
                for (i, byte) in b.iter().enumerate() {
                    le[if big { w - 1 - i } else { i }] = *byte;
                }
                // Left-justified into an i64, scaled by its full range.
                let raw = u64::from_le_bytes(le) << (64 - 8 * w);
                ((raw as i64) as f64 / 9_223_372_036_854_775_808.0) as f32
            }
            Layout::Float32 => {
                let x = f32::from_be_bytes([b[0], b[1], b[2], b[3]]);
                if x.is_finite() {
                    x
                } else {
                    0.0
                }
            }
            Layout::Float64 => {
                let x = f64::from_be_bytes(b.try_into().unwrap_or([0; 8])) as f32;
                if x.is_finite() {
                    x
                } else {
                    0.0
                }
            }
        }
    }
}

/// Decode AIFF or uncompressed AIFF-C bytes (the rate rounded to a whole
/// number of Hz).
pub fn parse(bytes: &[u8]) -> Result<Wav, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" {
        return Err(error("not an AIFF file (no FORM header)"));
    }
    let aifc = match &bytes[8..12] {
        b"AIFF" => false,
        b"AIFC" => true,
        _ => return Err(error("FORM file is neither AIFF nor AIFF-C")),
    };
    let mut comm: Option<(u16, u16, f64, [u8; 4])> = None;
    let mut ssnd: Option<&[u8]> = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = be32(bytes, at + 4) as usize;
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"COMM" => {
                if end - body < 18 {
                    return Err(error("AIFF COMM chunk is too short"));
                }
                let channels = be16(bytes, body);
                let bits = be16(bytes, body + 6);
                let rate = extended(&bytes[body + 8..body + 18]);
                let mut kind = *b"NONE";
                if aifc {
                    if end - body < 22 {
                        return Err(error("AIFF-C COMM chunk is too short"));
                    }
                    kind.copy_from_slice(&bytes[body + 18..body + 22]);
                }
                comm = Some((channels, bits, rate, kind));
            }
            b"SSND" => {
                if end - body < 8 {
                    return Err(error("AIFF SSND chunk is too short"));
                }
                let offset = be32(bytes, body) as usize;
                let start = (body + 8).saturating_add(offset).min(end);
                ssnd = Some(&bytes[start..end]);
            }
            _ => {}
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    let (channels, bits, rate, kind) = comm.ok_or_else(|| error("AIFF file has no COMM chunk"))?;
    let data = ssnd.ok_or_else(|| error("AIFF file has no SSND chunk"))?;
    if !(1..=32).contains(&channels) {
        return Err(error(format!("AIFF file has {channels} channels")));
    }
    if !(8000.0..=384000.0).contains(&rate) {
        return Err(error(format!(
            "AIFF sample rate {rate} Hz is outside 8-384 kHz"
        )));
    }
    let layout = match (&kind, bits) {
        (b"NONE" | b"twos", b @ (8 | 16 | 24 | 32)) => Layout::Int {
            bits: b,
            unsigned: false,
            big: true,
        },
        (b"raw ", 8) => Layout::Int {
            bits: 8,
            unsigned: true,
            big: true,
        },
        (b"sowt", b @ (16 | 24 | 32)) => Layout::Int {
            bits: b,
            unsigned: false,
            big: false,
        },
        (b"fl32" | b"FL32", _) => Layout::Float32,
        (b"fl64" | b"FL64", _) => Layout::Float64,
        (k, b) => {
            return Err(error(format!(
                "AIFF-C compression '{}' at {b} bits is not read; use uncompressed AIFF",
                String::from_utf8_lossy(k)
            )))
        }
    };
    let width = layout.width();
    let frame = width * usize::from(channels);
    let frames = data.len() / frame;
    let samples = data[..frames * frame]
        .chunks_exact(width)
        .map(|s| layout.read(s))
        .collect();
    Ok(Wav {
        rate: rate.round() as u32,
        channels,
        frames,
        samples,
    })
}
