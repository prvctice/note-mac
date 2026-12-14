//! Dependency-free WAV files: 32-bit float out (stereo, or any channel
//! count); in, 8/16/24/32-bit integer PCM and 32/64-bit float, plain or
//! `WAVE_FORMAT_EXTENSIBLE`, mono, stereo or multichannel (downmixed to
//! stereo). Compressed formats are refused with a message naming them.
use std::fmt;

/// Decoded audio, as analysis reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}
impl Audio {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / f64::from(self.rate)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavError(pub String);
impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for WavError {}
pub(crate) fn error(message: impl Into<String>) -> WavError {
    WavError(message.into())
}

/// A 32-bit float stereo WAV file of `left`/`right` at `rate`.
pub fn encode_f32(rate: u32, left: &[f32], right: &[f32]) -> Vec<u8> {
    assert_eq!(left.len(), right.len());
    let data = left.len() * 8;
    let mut out = Vec::with_capacity(58 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((50 + data) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&18u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    // A fact chunk, as float WAVs carry one.
    out.extend_from_slice(b"fact");
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&(left.len() as u32).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for (l, r) in left.iter().zip(right) {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}
/// A 32-bit float WAV file with one channel per slice of `channels` (all
/// the same length): a mono sample or IR is written as one channel.
pub fn encode_f32_channels(rate: u32, channels: &[&[f32]]) -> Vec<u8> {
    let count = channels.len();
    assert!(count >= 1);
    let frames = channels[0].len();
    assert!(channels.iter().all(|c| c.len() == frames));
    let data = frames * 4 * count;
    let mut out = Vec::with_capacity(58 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((50 + data) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&18u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4 * count as u32).to_le_bytes());
    out.extend_from_slice(&(4 * count as u16).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(b"fact");
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&(frames as u32).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for f in 0..frames {
        for c in channels {
            out.extend_from_slice(&c[f].to_le_bytes());
        }
    }
    out
}
/// A 24-bit PCM stereo WAV file of `left`/`right` at `rate` (samples
/// clamped to full scale, rounded to the nearest step): listening copies,
/// a third smaller than float.
pub fn encode_pcm24(rate: u32, left: &[f32], right: &[f32]) -> Vec<u8> {
    assert_eq!(left.len(), right.len());
    let data = left.len() * 6;
    let mut out = Vec::with_capacity(44 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 6).to_le_bytes());
    out.extend_from_slice(&6u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    let full = 8_388_607.0f64;
    for (l, r) in left.iter().zip(right) {
        for v in [l, r] {
            let q = (f64::from(*v).clamp(-1.0, 1.0) * full).round() as i32;
            out.extend_from_slice(&q.to_le_bytes()[..3]);
        }
    }
    out
}
pub fn write_f32(
    path: &std::path::Path,
    rate: u32,
    left: &[f32],
    right: &[f32],
) -> std::io::Result<()> {
    std::fs::write(path, encode_f32(rate, left, right))
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// One PCM sample layout: integer (8-bit unsigned, 16/24/32-bit signed) or
/// IEEE float (32/64-bit), in either byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    Int { bits: u16, unsigned: bool },
    Float { bits: u16 },
}
impl Sample {
    pub(crate) fn width(self) -> usize {
        match self {
            Sample::Int { bits, .. } | Sample::Float { bits } => usize::from(bits.div_ceil(8)),
        }
    }
    /// The sample at `b` (exactly `width()` bytes) as a float in [-1, 1).
    pub(crate) fn read(self, b: &[u8], big_endian: bool) -> f64 {
        let mut le = [0u8; 8];
        let w = b.len();
        for (i, byte) in b.iter().enumerate() {
            le[if big_endian { w - 1 - i } else { i }] = *byte;
        }
        match self {
            Sample::Int { unsigned: true, .. } => (f64::from(le[0]) - 128.0) / 128.0,
            Sample::Int { .. } => {
                // Left-justify into an i64, then scale by its full range.
                let raw = u64::from_le_bytes(le) << (64 - 8 * w);
                (raw as i64) as f64 / 9_223_372_036_854_775_808.0
            }
            Sample::Float { bits: 32 } => {
                f64::from(f32::from_le_bytes([le[0], le[1], le[2], le[3]]))
            }
            Sample::Float { .. } => f64::from_le_bytes(le),
        }
    }
}

/// Speaker positions of the `WAVE_FORMAT_EXTENSIBLE` channel-mask bits, as
/// (left, right) downmix gains: front left/right whole, centres at -3 dB to
/// both, surrounds and backs at -3 dB to their side, LFE dropped.
const SPEAKER_GAINS: [(f64, f64); 18] = {
    const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
    [
        (1.0, 0.0),     // front left
        (0.0, 1.0),     // front right
        (H, H),         // front centre
        (0.0, 0.0),     // LFE
        (H, 0.0),       // back left
        (0.0, H),       // back right
        (H, 0.0),       // front left of centre
        (0.0, H),       // front right of centre
        (H * H, H * H), // back centre
        (H, 0.0),       // side left
        (0.0, H),       // side right
        (H * H, H * H), // top centre
        (H, 0.0),       // top front left
        (H * H, H * H), // top front centre
        (0.0, H),       // top front right
        (H, 0.0),       // top back left
        (H * H, H * H), // top back centre
        (0.0, H),       // top back right
    ]
};

/// Downmix gains for `channels` channels: mono plays on both sides, stereo
/// stays as it is, more channels mix by their speaker positions (the
/// extensible channel mask, else the standard WAV order).
pub(crate) fn downmix_gains(channels: usize, mask: Option<u32>) -> Vec<(f64, f64)> {
    match channels {
        1 => vec![(1.0, 1.0)],
        2 => vec![(1.0, 0.0), (0.0, 1.0)],
        _ => {
            let mut bits: Vec<usize> = match mask {
                Some(m) if m != 0 => (0..32).filter(|b| m & (1 << b) != 0).collect(),
                _ => Vec::new(),
            };
            if bits.len() < channels {
                bits = (0..channels).collect();
            }
            bits.iter()
                .take(channels)
                .map(|&b| SPEAKER_GAINS.get(b).copied().unwrap_or((0.5, 0.5)))
                .collect()
        }
    }
}

/// Interleaved samples to stereo by `gains`.
pub(crate) fn deinterleave(
    data: &[u8],
    channels: usize,
    sample: Sample,
    big_endian: bool,
    gains: &[(f64, f64)],
) -> (Vec<f32>, Vec<f32>) {
    let width = sample.width();
    let frame = width * channels;
    let frames = data.len().checked_div(frame).unwrap_or(0);
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for f in 0..frames {
        let (mut l, mut r) = (0.0, 0.0);
        for (c, (gl, gr)) in gains.iter().enumerate() {
            let at = f * frame + c * width;
            let v = sample.read(&data[at..at + width], big_endian);
            l += gl * v;
            r += gr * v;
        }
        left.push(l as f32);
        right.push(r as f32);
    }
    (left, right)
}

/// Decode a WAV file's bytes (`RIFF`/`WAVE`, plain or
/// `WAVE_FORMAT_EXTENSIBLE`): 8-bit unsigned, 16/24/32-bit signed integer
/// PCM or 32/64-bit float; mono plays on both channels and more than two
/// channels are downmixed to stereo by their speaker positions. Compressed
/// formats are refused by name.
pub fn decode(bytes: &[u8]) -> Result<Audio, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(error("not a WAV file (no RIFF/WAVE header)"));
    }
    let mut format: Option<(u16, u16, u32, u16, Option<u32>)> = None;
    let mut data: Option<&[u8]> = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4) as usize;
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " => {
                if end - body < 16 {
                    return Err(error("WAV fmt chunk is too short"));
                }
                let mut tag = u16_at(bytes, body);
                let channels = u16_at(bytes, body + 2);
                let rate = u32_at(bytes, body + 4);
                let bits = u16_at(bytes, body + 14);
                let mut mask = None;
                if tag == 0xfffe {
                    if end - body < 40 {
                        return Err(error("WAV extensible fmt chunk is too short"));
                    }
                    mask = Some(u32_at(bytes, body + 20));
                    // The sub-format GUID's first two bytes are the format tag.
                    tag = u16_at(bytes, body + 24);
                }
                format = Some((tag, channels, rate, bits, mask));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    let (tag, channels, rate, bits, mask) =
        format.ok_or_else(|| error("WAV file has no fmt chunk"))?;
    let data = data.ok_or_else(|| error("WAV file has no data chunk"))?;
    if !(1..=32).contains(&channels) {
        return Err(error(format!("WAV file has {channels} channels")));
    }
    if !(8000..=384000).contains(&rate) {
        return Err(error(format!(
            "WAV sample rate {rate} Hz is outside 8-384 kHz"
        )));
    }
    let sample = match (tag, bits) {
        (1, 8) => Sample::Int {
            bits: 8,
            unsigned: true,
        },
        (1, b @ (16 | 24 | 32)) => Sample::Int {
            bits: b,
            unsigned: false,
        },
        (3, b @ (32 | 64)) => Sample::Float { bits: b },
        (1, b) => {
            return Err(error(format!(
                "{b}-bit integer PCM WAV is not read; use 8/16/24/32-bit PCM or 32/64-bit float"
            )))
        }
        (3, b) => {
            return Err(error(format!(
                "{b}-bit float WAV is not read; use 32/64-bit float or 8/16/24/32-bit PCM"
            )))
        }
        (t, _) => {
            return Err(error(format!(
                "WAV format tag {t:#06x} (compressed or unknown) is not read; use PCM or float"
            )))
        }
    };
    let gains = downmix_gains(usize::from(channels), mask);
    let (left, right) = deinterleave(data, usize::from(channels), sample, false, &gains);
    finish(rate, left, right)
}
pub(crate) fn finish(rate: u32, left: Vec<f32>, right: Vec<f32>) -> Result<Audio, WavError> {
    if left.iter().chain(&right).any(|s| !s.is_finite()) {
        return Err(error("audio file contains non-finite samples"));
    }
    Ok(Audio { rate, left, right })
}
pub fn read(path: &std::path::Path) -> Result<Audio, WavError> {
    let bytes =
        std::fs::read(path).map_err(|e| error(format!("cannot read {}: {e}", path.display())))?;
    decode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wav(tag: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&44100u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }
    #[test]
    fn float_round_trip_and_pcm_16_24_decode() {
        let left = [0.0, 0.5, -1.0, 0.25];
        let right = [1.0, -0.5, 0.125, 0.0];
        let audio = decode(&encode_f32(48000, &left, &right)).unwrap();
        assert_eq!(
            (audio.rate, &audio.left[..], &audio.right[..]),
            (48000, &left[..], &right[..])
        );
        let pcm16 = wav(1, 1, 16, &[0x00, 0x40, 0x00, 0x80]);
        let a = decode(&pcm16).unwrap();
        assert_eq!(a.left, [0.5, -1.0]);
        assert_eq!(a.right, a.left);
        let pcm24 = wav(1, 2, 24, &[0x00, 0x00, 0x40, 0x00, 0x00, 0xc0]);
        let a = decode(&pcm24).unwrap();
        assert_eq!((a.left[0], a.right[0]), (0.5, -0.5));
    }
    #[test]
    fn pcm24_round_trips_within_a_step_and_clamps() {
        let left = [0.0, 0.5, -0.999, 0.123_456];
        let right = [1.5, -0.25, 0.01, -2.0];
        let a = decode(&encode_pcm24(44100, &left, &right)).unwrap();
        assert_eq!(a.rate, 44100);
        for (x, y) in left.iter().zip(&a.left).chain(right.iter().zip(&a.right)) {
            assert!(
                (x.clamp(-1.0, 1.0) - y).abs() < 2.0 / 8_388_607.0,
                "{x} -> {y}"
            );
        }
    }
    #[test]
    fn eight_and_thirty_two_bit_pcm_and_float64_decode() {
        let a = decode(&wav(1, 1, 8, &[0x80, 0xc0, 0x00])).unwrap();
        assert_eq!(a.left, [0.0, 0.5, -1.0]);
        let a = decode(&wav(1, 1, 32, &(-1_073_741_824i32).to_le_bytes())).unwrap();
        assert_eq!(a.left, [-0.5]);
        let mut d = Vec::new();
        d.extend_from_slice(&0.25f64.to_le_bytes());
        d.extend_from_slice(&(-0.75f64).to_le_bytes());
        let a = decode(&wav(3, 2, 64, &d)).unwrap();
        assert_eq!((a.left[0], a.right[0]), (0.25, -0.75));
    }
    #[test]
    fn multichannel_downmixes_by_speaker_position() {
        // 5.1 in the standard order: FL FR FC LFE BL BR, one frame.
        let frame: Vec<u8> = [0.5f32, 0.25, 0.4, 1.0, 0.2, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let a = decode(&wav(3, 6, 32, &frame)).unwrap();
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!((f64::from(a.left[0]) - (0.5 + 0.4 * h + 0.2 * h)).abs() < 1e-6);
        assert!((f64::from(a.right[0]) - (0.25 + 0.4 * h)).abs() < 1e-6);
    }
    #[test]
    fn channel_writer_round_trips_mono() {
        let x = [0.5f32, -0.25, 0.125];
        let a = decode(&encode_f32_channels(44100, &[&x])).unwrap();
        assert_eq!((a.rate, &a.left[..], &a.right[..]), (44100, &x[..], &x[..]));
    }
    #[test]
    fn other_formats_are_refused_by_name() {
        for (tag, channels, bits, expect) in [
            (1, 2, 12, "12-bit integer PCM"),
            (3, 2, 16, "16-bit float"),
            (2, 2, 4, "compressed"),
        ] {
            let e = decode(&wav(tag, channels, bits, &[0; 64])).unwrap_err();
            assert!(e.0.contains(expect), "{e}");
        }
        assert!(decode(b"not a wav").is_err());
    }
}
