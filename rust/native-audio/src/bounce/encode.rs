//! The bounce's audio files: one render ([`Bounce::render`]) into the
//! encoder the player chose, as the frames arrive, on the export's own
//! thread.
//!
//! - WAV: 24-bit with TPDF dither, or float32 ([`WavFile`]).
//! - AIFF: 24-bit, big-endian ([`AiffFile`]).
//! - FLAC: 24-bit, lossless ([`FlacFile`], written here: fixed predictors,
//!   stereo decorrelation, Rice codes, the MD5 of its samples).
//! - M4A: AAC at 256 kbps through macOS's own encoder (AudioToolbox's
//!   ExtAudioFile; [`M4aFile`]). Not available on other systems.
//! - MP3: 320 kbps CBR through NOTE's MP3 add-on, LAME in a separate,
//!   replaceable dylib loaded at run time ([`Mp3File`], `bounce/mp3.rs`).
//!
//! Every 24-bit format quantizes with the same [`Dither`] from the same
//! seed, so a song's WAV, AIFF and FLAC hold the same samples.
use super::mp3::{Mp3Addon, Mp3File};
use super::publish::publish_at;
use super::finish::{self, Finish, CEILING_DBTP, LOSSY_CEILING_DBTP};
use super::{publish, Bounce, Dither, Format, Rendered, Result, Setup, Song, WavFile};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// A bounce file's format, as the player chooses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Wav(Format),
    Aiff,
    Flac,
    M4a,
    Mp3,
}
impl Codec {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav(_) => "wav",
            Self::Aiff => "aiff",
            Self::Flac => "flac",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
        }
    }
}

/// What a bounce reports while it writes: how much of the song it rendered
/// (0 to 1, in 1 % steps, 1 always), then that the file is being finished.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Rendering(f64),
    Finishing,
}

/// Bounce `song` into a `codec` file at `path`, atomically (nothing is
/// there until the whole file is). An ordinary worker thread.
pub fn write_audio(
    song: Song,
    setup: &Setup,
    codec: Codec,
    path: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<Rendered> {
    write_audio_stoppable(song, setup, codec, path, None, &mut |stage| {
        if let Stage::Rendering(done) = stage {
            progress(done)
        }
    })
}

/// [`write_audio`] that `stop` ends with [`super::STOPPED`] (in its
/// preparation, its render or before its file is finished), leaving nothing
/// behind; `progress` hears its [`Stage`]s.
pub fn write_audio_stoppable(
    song: Song,
    setup: &Setup,
    codec: Codec,
    path: &Path,
    stop: Option<super::Stop>,
    progress: &mut dyn FnMut(Stage),
) -> Result<Rendered> {
    write_audio_finished(song, setup, codec, Finish::AsIs, path, stop, progress)
}

/// [`write_audio_stoppable`] wearing `finish` (As is: the same file, byte
/// for byte).
pub fn write_audio_finished(
    song: Song,
    setup: &Setup,
    codec: Codec,
    finish: Finish,
    path: &Path,
    stop: Option<super::Stop>,
    progress: &mut dyn FnMut(Stage),
) -> Result<Rendered> {
    #[cfg(not(target_vendor = "apple"))]
    if codec == Codec::M4a {
        return Err("M4A export needs macOS.".into());
    }
    // The MP3 add-on before any work: without it, say so at once.
    let mp3 = if codec == Codec::Mp3 {
        Some(Mp3Addon::shared()?)
    } else {
        None
    };
    let bounce = Bounce::prepare_stoppable(song, setup, stop.clone())?;
    let rate = setup.rate;
    let stopped = || match &stop {
        Some(s) if s.load(std::sync::atomic::Ordering::Acquire) => Err(super::STOPPED.to_owned()),
        _ => Ok(()),
    };
    // The render, then the stop's last word and the file's finish.
    let mut render = |bounce: Bounce, sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>| -> Result<Rendered> {
        // Measured as it is written: a reading only.
        let mut loudness = note_dsp::loudness::Loudness::new(f64::from(rate));
        let mut peak = note_dsp::loudness::TruePeak::new();
        let mut measured = |frames: &[[f32; 2]]| {
            for &[l, r] in frames {
                loudness.push(l, r);
                peak.push(l, r);
            }
            sink(frames)
        };
        let mut rendered = finish::render(bounce, finish, rate, ceiling(codec), stop.clone(), &mut measured, &mut |done| {
            progress(Stage::Rendering(done))
        })?;
        rendered.loudness = loudness.integrated().map(|v| v as f32);
        rendered.true_peak = Some(peak.db() as f32).filter(|v| *v > -100.0);
        stopped()?;
        progress(Stage::Finishing);
        Ok(rendered)
    };
    match codec {
        Codec::Wav(format) => publish(path, |file| {
            let mut wav = WavFile::new(file, format, rate)?;
            let rendered = render(bounce, &mut |frames| wav.write(frames))?;
            Ok((rendered, wav.finish()?))
        }),
        Codec::Aiff => publish(path, |file| {
            let mut aiff = AiffFile::new(file, rate)?;
            let rendered = render(bounce, &mut |frames| aiff.write(frames))?;
            Ok((rendered, aiff.finish()?))
        }),
        Codec::Flac => publish(path, |file| {
            let mut flac = FlacFile::new(file, rate)?;
            let rendered = render(bounce, &mut |frames| flac.write(frames))?;
            Ok((rendered, flac.finish()?))
        }),
        Codec::Mp3 => publish(path, |file| {
            let addon = mp3.ok_or(super::mp3::MISSING)?;
            let mut mp3 = Mp3File::new(addon, file, rate)?;
            let rendered = render(bounce, &mut |frames| mp3.write(frames))?;
            Ok((rendered, mp3.finish()?))
        }),
        #[cfg(target_vendor = "apple")]
        Codec::M4a => publish_at(path, |temp| {
            let mut m4a = M4aFile::create(temp, rate)?;
            let rendered = render(bounce, &mut |frames| m4a.write(frames))?;
            m4a.finish()?;
            File::open(temp)
                .and_then(|f| f.sync_all())
                .map_err(|e| e.to_string())?;
            Ok(rendered)
        }),
        #[cfg(not(target_vendor = "apple"))]
        Codec::M4a => Err("M4A export needs macOS.".into()),
    }
}

/// The true-peak ceiling a finish holds into `codec`.
fn ceiling(codec: Codec) -> f64 {
    match codec {
        Codec::M4a | Codec::Mp3 => LOSSY_CEILING_DBTP,
        Codec::Wav(_) | Codec::Aiff | Codec::Flac => CEILING_DBTP,
    }
}
#[cfg(test)]
mod ceiling_tests {
    use super::*;

    /// MP3 (whose add-on tests run without) and M4A are mastered under the
    /// lossy ceiling; the lossless files under the other.
    #[test]
    fn lossy_codecs_are_finished_under_the_lossy_ceiling() {
        for codec in [Codec::Mp3, Codec::M4a] {
            assert_eq!(ceiling(codec), LOSSY_CEILING_DBTP);
        }
        for codec in [Codec::Wav(Format::Pcm24), Codec::Wav(Format::Float32), Codec::Aiff, Codec::Flac] {
            assert_eq!(ceiling(codec), CEILING_DBTP);
        }
    }
}

// ===== AIFF

/// A stereo 24-bit AIFF written as the frames arrive; sizes patched at the end.
pub struct AiffFile<W: Write + Seek> {
    out: BufWriter<W>,
    rate: u32,
    frames: u64,
    dither: Dither,
    bytes: Vec<u8>,
}
/// An 80-bit IEEE extended number (AIFF's sample rate).
pub(super) fn extended(rate: u32) -> [u8; 10] {
    let mut out = [0u8; 10];
    if rate == 0 {
        return out;
    }
    let e = 31 - rate.leading_zeros();
    out[..2].copy_from_slice(&((16383 + e) as u16).to_be_bytes());
    out[2..].copy_from_slice(&(u64::from(rate) << (63 - e)).to_be_bytes());
    out
}
impl<W: Write + Seek> AiffFile<W> {
    pub fn new(out: W, rate: u32) -> Result<Self> {
        let mut file = Self {
            out: BufWriter::with_capacity(1 << 20, out),
            rate,
            frames: 0,
            dither: Dither::new(),
            bytes: Vec::new(),
        };
        let header = file.header()?;
        file.out.write_all(&header).map_err(|e| e.to_string())?;
        Ok(file)
    }
    fn header(&self) -> Result<Vec<u8>> {
        let data = self
            .frames
            .checked_mul(6)
            .and_then(|b| u32::try_from(b).ok())
            .filter(|b| u64::from(*b) + 54 <= u64::from(u32::MAX))
            .ok_or("The song is too long for an AIFF file.")?;
        let frames = u32::try_from(self.frames).map_err(|e| e.to_string())?;
        let mut h = Vec::with_capacity(54);
        h.extend_from_slice(b"FORM");
        h.extend_from_slice(&(4 + 26 + 16 + data).to_be_bytes());
        h.extend_from_slice(b"AIFFCOMM");
        h.extend_from_slice(&18u32.to_be_bytes());
        h.extend_from_slice(&2u16.to_be_bytes());
        h.extend_from_slice(&frames.to_be_bytes());
        h.extend_from_slice(&24u16.to_be_bytes());
        h.extend_from_slice(&extended(self.rate));
        h.extend_from_slice(b"SSND");
        h.extend_from_slice(&(8 + data).to_be_bytes());
        h.extend_from_slice(&[0; 8]);
        Ok(h)
    }
    pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.bytes.clear();
        for frame in frames {
            for sample in frame {
                let v = self.dither.quantize(*sample);
                self.bytes.extend_from_slice(&v.to_be_bytes()[1..]);
            }
        }
        self.frames += frames.len() as u64;
        self.out.write_all(&self.bytes).map_err(|e| e.to_string())
    }
    /// Patch the sizes; the writer back, flushed.
    pub fn finish(mut self) -> Result<W> {
        let header = self.header()?;
        self.out.flush().map_err(|e| e.to_string())?;
        let mut out = self.out.into_inner().map_err(|e| e.to_string())?;
        out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        out.write_all(&header).map_err(|e| e.to_string())?;
        out.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

// ===== FLAC

const BLOCK: usize = 4096;
const BPS: u32 = 24;

/// Bits written most significant first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    /// The low `bits` (at most 32) of `v`.
    fn put(&mut self, v: u64, bits: u32) {
        if bits == 0 {
            return;
        }
        self.acc = (self.acc << bits) | (v & ((1u64 << bits) - 1));
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
        self.acc &= (1u64 << self.n) - 1;
    }
    fn signed(&mut self, v: i64, bits: u32) {
        self.put(v as u64, bits);
    }
    fn unary(&mut self, mut zeros: u64) {
        while zeros >= 32 {
            self.put(0, 32);
            zeros -= 32;
        }
        self.put(1, zeros as u32 + 1);
    }
    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }
}
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in bytes {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in bytes {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}
fn zigzag(r: i64) -> u64 {
    ((r << 1) ^ (r >> 63)) as u64
}
/// The fixed predictor of `order`'s residual at `i` (i >= order).
fn residual(x: &[i64], order: usize, i: usize) -> i64 {
    match order {
        0 => x[i],
        1 => x[i] - x[i - 1],
        2 => x[i] - 2 * x[i - 1] + x[i - 2],
        3 => x[i] - 3 * x[i - 1] + 3 * x[i - 2] - x[i - 3],
        _ => x[i] - 4 * x[i - 1] + 6 * x[i - 2] - 4 * x[i - 3] + x[i - 4],
    }
}
/// How a subframe is coded.
#[derive(Clone, Copy)]
enum Plan {
    Constant,
    Verbatim,
    /// A fixed predictor and its residual's partition order.
    Fixed {
        order: usize,
        partitions: u32,
    },
}
/// The Rice parameter for `count` residuals summing to `sum`, and its bits
/// (the usual estimate: `count * (k + 1) + sum >> k`).
fn rice(sum: u64, count: u64) -> (u32, u64) {
    let mut best = (0, u64::MAX);
    let guess = if count == 0 || sum < count {
        0
    } else {
        63 - (sum / count).leading_zeros()
    };
    for k in guess.saturating_sub(1)..=(guess + 1).min(30) {
        let bits = count * (u64::from(k) + 1) + (sum >> k);
        if bits < best.1 {
            best = (k, bits);
        }
    }
    best
}
/// The cheapest coding of one channel's block (`bps` bits a sample), and
/// its estimated size in bits.
fn plan(x: &[i64], bps: u32) -> (Plan, u64) {
    let n = x.len();
    if x.iter().all(|&v| v == x[0]) {
        return (Plan::Constant, 8 + u64::from(bps));
    }
    let mut best = (Plan::Verbatim, 8 + n as u64 * u64::from(bps));
    let max_partitions = (0..=8u32)
        .take_while(|p| n % (1 << p) == 0)
        .last()
        .unwrap_or(0);
    let mut u = vec![0u64; n];
    for order in 0..=4usize.min(n.saturating_sub(1)) {
        for (i, slot) in u.iter_mut().enumerate().skip(order) {
            *slot = zigzag(residual(x, order, i));
        }
        let mut p = max_partitions;
        while p > 0 && (n >> p) <= order {
            p -= 1;
        }
        // Sums at the finest order, merged upward.
        let mut sums: Vec<u64> = (0..1usize << p)
            .map(|j| {
                let size = n >> p;
                let from = if j == 0 { order } else { j * size };
                u[from..(j + 1) * size].iter().sum()
            })
            .collect();
        loop {
            let size = (n >> p) as u64;
            let bits: u64 = sums
                .iter()
                .enumerate()
                .map(|(j, &sum)| {
                    let count = if j == 0 { size - order as u64 } else { size };
                    5 + rice(sum, count).1
                })
                .sum::<u64>()
                + 8
                + order as u64 * u64::from(bps)
                + 6;
            if bits < best.1 {
                best = (
                    Plan::Fixed {
                        order,
                        partitions: p,
                    },
                    bits,
                );
            }
            if p == 0 {
                break;
            }
            p -= 1;
            sums = sums.chunks(2).map(|c| c.iter().sum()).collect();
        }
    }
    best
}
fn write_subframe(bits: &mut Bits, x: &[i64], bps: u32, plan: Plan) {
    match plan {
        Plan::Constant => {
            bits.put(0, 8);
            bits.signed(x[0], bps);
        }
        Plan::Verbatim => {
            bits.put(0b0000_0010, 8);
            for &v in x {
                bits.signed(v, bps);
            }
        }
        Plan::Fixed { order, partitions } => {
            bits.put((0b00_1000 | order as u64) << 1, 8);
            for &v in &x[..order] {
                bits.signed(v, bps);
            }
            // RICE2 (5-bit parameters), then the partition order.
            bits.put(0b01, 2);
            bits.put(u64::from(partitions), 4);
            let size = x.len() >> partitions;
            for j in 0..1usize << partitions {
                let from = if j == 0 { order } else { j * size };
                let r: Vec<i64> = (from..(j + 1) * size)
                    .map(|i| residual(x, order, i))
                    .collect();
                let sum: u64 = r.iter().map(|&v| zigzag(v)).sum();
                let (k, _) = rice(sum, r.len() as u64);
                let exact: u64 = r.iter().map(|&v| (zigzag(v) >> k) + 1 + u64::from(k)).sum();
                // An escaped partition: plain signed numbers of `width` bits.
                let width = r
                    .iter()
                    .map(|&v| 65 - (if v < 0 { !v } else { v }).leading_zeros())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let escaped = 5 + r.len() as u64 * u64::from(width);
                if width <= 31 && escaped < exact {
                    bits.put(31, 5);
                    bits.put(u64::from(width), 5);
                    for &v in &r {
                        bits.signed(v, width);
                    }
                } else {
                    bits.put(u64::from(k), 5);
                    for &v in &r {
                        let z = zigzag(v);
                        bits.unary(z >> k);
                        bits.put(z, k);
                    }
                }
            }
        }
    }
}
/// FLAC's frame number (UTF-8-like).
fn coded_number(bits: &mut Bits, n: u64) {
    if n < 0x80 {
        bits.put(n, 8);
        return;
    }
    let extra = match n {
        _ if n < 0x800 => 1,
        _ if n < 0x1_0000 => 2,
        _ if n < 0x20_0000 => 3,
        _ if n < 0x400_0000 => 4,
        _ => 5,
    };
    let lead = (0xFF00u64 >> (extra + 1)) & 0xFF;
    bits.put(lead | (n >> (6 * extra)), 8);
    for i in (0..extra).rev() {
        bits.put(0x80 | ((n >> (6 * i)) & 0x3F), 8);
    }
}
fn rate_code(rate: u32) -> u64 {
    match rate {
        88200 => 1,
        176400 => 2,
        192000 => 3,
        8000 => 4,
        16000 => 5,
        22050 => 6,
        24000 => 7,
        32000 => 8,
        44100 => 9,
        48000 => 10,
        96000 => 11,
        _ => 0,
    }
}
/// One stereo frame of 24-bit samples.
fn frame(number: u64, rate: u32, left: &[i64], right: &[i64]) -> Vec<u8> {
    let n = left.len();
    let mid: Vec<i64> = left.iter().zip(right).map(|(l, r)| (l + r) >> 1).collect();
    let side: Vec<i64> = left.iter().zip(right).map(|(l, r)| l - r).collect();
    let (pl, pr, pm, ps) = (
        plan(left, BPS),
        plan(right, BPS),
        plan(&mid, BPS),
        plan(&side, BPS + 1),
    );
    // Independent, left/side, right/side, mid/side: the smallest.
    let modes = [
        (0b0001u64, (left, BPS, pl), (right, BPS, pr)),
        (0b1000, (left, BPS, pl), (&side[..], BPS + 1, ps)),
        (0b1001, (&side[..], BPS + 1, ps), (right, BPS, pr)),
        (0b1010, (&mid[..], BPS, pm), (&side[..], BPS + 1, ps)),
    ];
    let (assignment, a, b) = modes
        .into_iter()
        .min_by_key(|(_, a, b)| a.2 .1 + b.2 .1)
        .unwrap();
    let mut bits = Bits::default();
    bits.put(0xFFF8, 16);
    let block_code = if n == BLOCK { 0b1100 } else { 0b0111 };
    bits.put(block_code, 4);
    bits.put(rate_code(rate), 4);
    bits.put(assignment, 4);
    bits.put(0b110, 3);
    bits.put(0, 1);
    coded_number(&mut bits, number);
    if block_code == 0b0111 {
        bits.put(n as u64 - 1, 16);
    }
    let crc = crc8(&bits.out);
    bits.put(u64::from(crc), 8);
    for (x, bps, (plan, _)) in [a, b] {
        write_subframe(&mut bits, x, bps, plan);
    }
    bits.align();
    let crc = crc16(&bits.out);
    bits.put(u64::from(crc), 16);
    bits.out
}

/// A stereo 24-bit FLAC written as the frames arrive (blocks of 4096);
/// its stream info (length, frame sizes, MD5) patched at the end.
pub struct FlacFile<W: Write + Seek> {
    out: BufWriter<W>,
    rate: u32,
    frames: u64,
    blocks: u64,
    dither: Dither,
    left: Vec<i64>,
    right: Vec<i64>,
    md5: Md5,
    min_frame: u32,
    max_frame: u32,
}
impl<W: Write + Seek> FlacFile<W> {
    pub fn new(out: W, rate: u32) -> Result<Self> {
        if !(1..(1 << 20)).contains(&rate) {
            return Err("The sample rate is out of range for FLAC.".into());
        }
        let mut file = Self {
            out: BufWriter::with_capacity(1 << 20, out),
            rate,
            frames: 0,
            blocks: 0,
            dither: Dither::new(),
            left: Vec::with_capacity(BLOCK),
            right: Vec::with_capacity(BLOCK),
            md5: Md5::new(),
            min_frame: u32::MAX,
            max_frame: 0,
        };
        let header = file.header();
        file.out.write_all(&header).map_err(|e| e.to_string())?;
        Ok(file)
    }
    fn header(&self) -> Vec<u8> {
        let mut bits = Bits::default();
        bits.out.extend_from_slice(b"fLaC");
        // The last metadata block, STREAMINFO, 34 bytes.
        bits.put(0x80, 8);
        bits.put(34, 24);
        bits.put(BLOCK as u64, 16);
        bits.put(BLOCK as u64, 16);
        let (min, max) = if self.max_frame == 0 {
            (0, 0)
        } else {
            (self.min_frame, self.max_frame)
        };
        bits.put(u64::from(min), 24);
        bits.put(u64::from(max), 24);
        bits.put(u64::from(self.rate), 20);
        bits.put(1, 3);
        bits.put(u64::from(BPS - 1), 5);
        bits.put(self.frames >> 32, 4);
        bits.put(self.frames & 0xFFFF_FFFF, 32);
        let digest = self.md5.clone().digest();
        bits.out.extend_from_slice(&digest);
        bits.out
    }
    fn flush_block(&mut self) -> Result<()> {
        if self.left.is_empty() {
            return Ok(());
        }
        let bytes = frame(self.blocks, self.rate, &self.left, &self.right);
        self.blocks += 1;
        let size = bytes.len() as u32;
        self.min_frame = self.min_frame.min(size);
        self.max_frame = self.max_frame.max(size);
        self.left.clear();
        self.right.clear();
        self.out.write_all(&bytes).map_err(|e| e.to_string())
    }
    pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        let mut raw = Vec::with_capacity(frames.len() * 6);
        for frame in frames {
            let l = self.dither.quantize(frame[0]);
            let r = self.dither.quantize(frame[1]);
            raw.extend_from_slice(&l.to_le_bytes()[..3]);
            raw.extend_from_slice(&r.to_le_bytes()[..3]);
            self.left.push(i64::from(l));
            self.right.push(i64::from(r));
            if self.left.len() == BLOCK {
                self.flush_block()?;
            }
        }
        self.md5.update(&raw);
        self.frames += frames.len() as u64;
        if self.frames >= 1 << 36 {
            return Err("The song is too long for a FLAC file.".into());
        }
        Ok(())
    }
    /// The last block, then the stream info; the writer back, flushed.
    pub fn finish(mut self) -> Result<W> {
        self.flush_block()?;
        let header = self.header();
        self.out.flush().map_err(|e| e.to_string())?;
        let mut out = self.out.into_inner().map_err(|e| e.to_string())?;
        out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        out.write_all(&header).map_err(|e| e.to_string())?;
        out.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// MD5 (RFC 1321), for FLAC's stream info.
#[derive(Clone)]
pub(super) struct Md5 {
    state: [u32; 4],
    length: u64,
    buffer: Vec<u8>,
}
impl Md5 {
    pub(super) fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            length: 0,
            buffer: Vec::with_capacity(64),
        }
    }
    pub(super) fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if !self.buffer.is_empty() {
            let take = (64 - self.buffer.len()).min(data.len());
            self.buffer.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buffer.len() == 64 {
                let block: [u8; 64] = self.buffer[..].try_into().unwrap();
                self.block(&block);
                self.buffer.clear();
            }
        }
        let mut chunks = data.chunks_exact(64);
        for chunk in &mut chunks {
            self.block(chunk.try_into().unwrap());
        }
        self.buffer.extend_from_slice(chunks.remainder());
    }
    pub(super) fn digest(mut self) -> [u8; 16] {
        let bits = self.length.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        while (self.buffer.len() + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bits.to_le_bytes());
        let length = self.length;
        self.update(&pad);
        self.length = length;
        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }
    fn block(&mut self, block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        let k = |i: usize| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32;
        let m: Vec<u32> = block
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k(i)).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
}

// ===== M4A (macOS)

#[cfg(target_vendor = "apple")]
pub use m4a::M4aFile;
#[cfg(target_vendor = "apple")]
mod m4a {
    use super::Result;
    use objc2_audio_toolbox::{
        kAudioConverterEncodeBitRate, kAudioFileM4AType, kExtAudioFileProperty_AudioConverter,
        kExtAudioFileProperty_ClientDataFormat, kExtAudioFileProperty_ConverterConfig,
        AudioConverterRef, AudioConverterSetProperty, AudioFileFlags, ExtAudioFileCreateWithURL,
        ExtAudioFileDispose, ExtAudioFileGetProperty, ExtAudioFileRef, ExtAudioFileSetProperty,
        ExtAudioFileWrite,
    };
    use objc2_core_audio_types::{
        kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked, kAudioFormatLinearPCM,
        kAudioFormatMPEG4AAC, AudioBuffer, AudioBufferList, AudioStreamBasicDescription,
    };
    use objc2_core_foundation::CFURL;
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr::{null, null_mut, NonNull};

    /// AAC's bit rate (stereo).
    pub const BIT_RATE: u32 = 256_000;

    fn check(status: i32, what: &str) -> Result<()> {
        if status == 0 {
            Ok(())
        } else {
            Err(format!(
                "The M4A encoder could not {what} (error {status})."
            ))
        }
    }

    /// AAC in an M4A file through ExtAudioFile, fed float32 frames.
    pub struct M4aFile {
        file: ExtAudioFileRef,
    }
    // The file is used from the one thread that holds it.
    unsafe impl Send for M4aFile {}
    impl M4aFile {
        pub fn create(path: &Path, rate: u32) -> Result<Self> {
            let url = CFURL::from_file_path(path).ok_or("The M4A file's path is invalid.")?;
            let mut format = AudioStreamBasicDescription {
                // AAC plays up to 48 kHz here: a faster session is resampled.
                mSampleRate: f64::from(rate.min(48_000)),
                mFormatID: kAudioFormatMPEG4AAC,
                mFormatFlags: 0,
                mBytesPerPacket: 0,
                mFramesPerPacket: 1024,
                mBytesPerFrame: 0,
                mChannelsPerFrame: 2,
                mBitsPerChannel: 0,
                mReserved: 0,
            };
            let mut file: ExtAudioFileRef = null_mut();
            check(
                unsafe {
                    ExtAudioFileCreateWithURL(
                        &url,
                        kAudioFileM4AType,
                        NonNull::from(&mut format),
                        null(),
                        AudioFileFlags::EraseFile.0,
                        NonNull::from(&mut file),
                    )
                },
                "create the file",
            )?;
            let this = Self { file };
            let mut client = AudioStreamBasicDescription {
                mSampleRate: f64::from(rate),
                mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 8,
                mFramesPerPacket: 1,
                mBytesPerFrame: 8,
                mChannelsPerFrame: 2,
                mBitsPerChannel: 32,
                mReserved: 0,
            };
            check(
                unsafe {
                    ExtAudioFileSetProperty(
                        this.file,
                        kExtAudioFileProperty_ClientDataFormat,
                        std::mem::size_of::<AudioStreamBasicDescription>() as u32,
                        NonNull::from(&mut client).cast(),
                    )
                },
                "take the song's samples",
            )?;
            let mut converter: AudioConverterRef = null_mut();
            let mut size = std::mem::size_of::<AudioConverterRef>() as u32;
            check(
                unsafe {
                    ExtAudioFileGetProperty(
                        this.file,
                        kExtAudioFileProperty_AudioConverter,
                        NonNull::from(&mut size),
                        NonNull::from(&mut converter).cast(),
                    )
                },
                "find its converter",
            )?;
            let mut bit_rate = BIT_RATE;
            check(
                unsafe {
                    AudioConverterSetProperty(
                        converter,
                        kAudioConverterEncodeBitRate,
                        4,
                        NonNull::from(&mut bit_rate).cast(),
                    )
                },
                "set its bit rate",
            )?;
            // The converter changed: the file takes its new settings.
            let mut config: *const c_void = null();
            check(
                unsafe {
                    ExtAudioFileSetProperty(
                        this.file,
                        kExtAudioFileProperty_ConverterConfig,
                        std::mem::size_of::<*const c_void>() as u32,
                        NonNull::from(&mut config).cast(),
                    )
                },
                "apply its bit rate",
            )?;
            Ok(this)
        }
        pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
            for chunk in frames.chunks(4096) {
                let mut list = AudioBufferList {
                    mNumberBuffers: 1,
                    mBuffers: [AudioBuffer {
                        mNumberChannels: 2,
                        mDataByteSize: (chunk.len() * 8) as u32,
                        mData: chunk.as_ptr() as *mut c_void,
                    }],
                };
                check(
                    unsafe {
                        ExtAudioFileWrite(self.file, chunk.len() as u32, NonNull::from(&mut list))
                    },
                    "encode the song",
                )?;
            }
            Ok(())
        }
        /// Close the file (its last packets and its length are written).
        pub fn finish(mut self) -> Result<()> {
            let file = std::mem::replace(&mut self.file, null_mut());
            check(unsafe { ExtAudioFileDispose(file) }, "finish the file")
        }
    }
    impl Drop for M4aFile {
        fn drop(&mut self) {
            if !self.file.is_null() {
                unsafe { ExtAudioFileDispose(self.file) };
            }
        }
    }
}
