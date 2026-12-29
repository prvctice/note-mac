//! The bounce's WAV file ([`WavFile`]): 24-bit with TPDF dither (the
//! policy of `src/record/note-wav.ts`) or float32, written as the frames
//! arrive.
use super::{write_audio, Codec, Rendered, Result, Setup, Song};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// A bounce file's sample format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 24-bit PCM with TPDF dither (`src/record/note-wav.ts`'s policy).
    Pcm24,
    /// IEEE float32: the render's own samples, unclipped.
    Float32,
}
/// The dither's seed and generator: `note-wav.ts`'s mulberry32 seeded
/// with 'NOTE', so a bounce dithers exactly as the website's exports do.
pub const DITHER_SEED: u32 = 0x4e4f_5445;
pub struct Dither(u32);
impl Dither {
    pub fn new() -> Self {
        Self(DITHER_SEED)
    }
    /// The next uniform value in [0, 1).
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
    /// One sample to signed 24-bit: clamped to [-1, 1], scaled by
    /// 8388607, TPDF dither added (one uniform less another), rounded half
    /// up as `Math.round` does, then saturated. NaN writes silence.
    pub fn quantize(&mut self, x: f32) -> i32 {
        let x = f64::from(x);
        let v = x.clamp(-1.0, 1.0) * 8388607.0 + self.next() - self.next();
        if v.is_nan() {
            return 0;
        }
        let floor = v.floor();
        let rounded = if v - floor >= 0.5 { floor + 1.0 } else { floor };
        rounded.clamp(-8388608.0, 8388607.0) as i32
    }
}
impl Default for Dither {
    fn default() -> Self {
        Self::new()
    }
}
/// A stereo WAV written as the frames arrive; sizes patched at the end.
pub struct WavFile<W: Write + Seek> {
    out: BufWriter<W>,
    format: Format,
    rate: u32,
    frames: u64,
    dither: Dither,
    bytes: Vec<u8>,
}
impl<W: Write + Seek> WavFile<W> {
    pub fn new(out: W, format: Format, rate: u32) -> Result<Self> {
        let mut file = Self {
            out: BufWriter::with_capacity(1 << 20, out),
            format,
            rate,
            frames: 0,
            dither: Dither::new(),
            bytes: Vec::new(),
        };
        let header = Self::header(format, rate, 0)?;
        file.out.write_all(&header).map_err(|e| e.to_string())?;
        Ok(file)
    }
    fn header(format: Format, rate: u32, frames: u64) -> Result<Vec<u8>> {
        let (tag, bits, fact) = match format {
            Format::Pcm24 => (1u16, 24u16, false),
            Format::Float32 => (3, 32, true),
        };
        let align = 2 * bits / 8;
        let data = frames
            .checked_mul(u64::from(align))
            .and_then(|b| u32::try_from(b).ok())
            .filter(|b| u64::from(*b) + 56 <= u64::from(u32::MAX))
            .ok_or("The song is too long for a WAV file.")?;
        let mut h = Vec::with_capacity(56);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&((if fact { 48 } else { 36 }) + data).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&tag.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
        h.extend_from_slice(&align.to_le_bytes());
        h.extend_from_slice(&bits.to_le_bytes());
        if fact {
            h.extend_from_slice(b"fact");
            h.extend_from_slice(&4u32.to_le_bytes());
            h.extend_from_slice(&(frames as u32).to_le_bytes());
        }
        h.extend_from_slice(b"data");
        h.extend_from_slice(&data.to_le_bytes());
        Ok(h)
    }
    pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.bytes.clear();
        for frame in frames {
            for sample in frame {
                match self.format {
                    Format::Pcm24 => {
                        let v = self.dither.quantize(*sample);
                        self.bytes.extend_from_slice(&v.to_le_bytes()[..3]);
                    }
                    Format::Float32 => self.bytes.extend_from_slice(&sample.to_le_bytes()),
                }
            }
        }
        self.frames += frames.len() as u64;
        self.out.write_all(&self.bytes).map_err(|e| e.to_string())
    }
    /// Patch the sizes; the writer back, flushed.
    pub fn finish(mut self) -> Result<W> {
        let header = Self::header(self.format, self.rate, self.frames)?;
        self.out.flush().map_err(|e| e.to_string())?;
        let mut out = self.out.into_inner().map_err(|e| e.to_string())?;
        out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        out.write_all(&header).map_err(|e| e.to_string())?;
        out.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

impl WavFile<std::fs::File> {
    /// Make one of NOTE's own float32 WAVs 24-bit: the samples a 24-bit
    /// render of the same audio writes, byte for byte.
    pub(super) fn float_to_pcm24(path: &Path, rate: u32) -> Result<()> {
        let mut float = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?);
        float
            .seek(SeekFrom::Start(Self::header(Format::Float32, rate, 0)?.len() as u64))
            .map_err(|e| e.to_string())?;
        let beside = path.with_extension("24.tmp");
        let file = std::fs::File::create(&beside).map_err(|e| e.to_string())?;
        let mut out = Self::new(file, Format::Pcm24, rate)?;
        let mut bytes = vec![0u8; 8 * 4096];
        let mut frames = Vec::with_capacity(4096);
        loop {
            let mut filled = 0;
            while filled < bytes.len() {
                match float.read(&mut bytes[filled..]).map_err(|e| e.to_string())? {
                    0 => break,
                    n => filled += n,
                }
            }
            if filled == 0 {
                break;
            }
            let sample = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            frames.clear();
            frames.extend(bytes[..filled].chunks_exact(8).map(|f| [sample(&f[..4]), sample(&f[4..])]));
            out.write(&frames)?;
        }
        out.finish()?.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(beside, path).map_err(|e| e.to_string())
    }
    /// Extend a shorter staged stem with silence, without decoding or
    /// quantizing its samples a second time. Only NOTE's own WAVs use this.
    pub(super) fn pad_to(path: &Path, format: Format, rate: u32, frames: u64) -> Result<()> {
        let header = Self::header(format, rate, frames)?;
        let bytes = match format {
            Format::Pcm24 => 6,
            Format::Float32 => 8,
        };
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.set_len(header.len() as u64 + frames * bytes)
            .and_then(|_| file.write_all(&header))
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())
    }
}

/// Bounce `song` to a WAV at `path` (atomically: nothing is there until
/// the whole file is). An ordinary worker thread; seconds for a song of
/// minutes.
pub fn write_wav(
    song: Song,
    setup: &Setup,
    format: Format,
    path: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<Rendered> {
    write_audio(song, setup, Codec::Wav(format), path, progress)
}
