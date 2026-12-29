//! Streaming float WAV writer and a strict multi-format WAV reader.
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;

/// RIFF + fmt(16) + fact + data headers.
const HEADER_BYTES: u64 = 56;
const MAX_BYTES: u64 = note_instrument::library::wav::MAX_BYTES;
/// Seconds of audio before a take is first put on the disk itself, then
/// between the times after that: what a power cut can take from a take.
const FIRST_SYNC_SECONDS: u64 = 1;
const SYNC_SECONDS: u64 = 5;

/// Streaming IEEE float32 WAV (format tag 3 with a `fact` chunk).
///
/// The header is rewritten about once per second of audio (and on `finish`),
/// so a process that dies mid-take leaves a valid file holding everything up
/// to the last patch; any later bytes sit after the declared data chunk and
/// readers ignore them. A patched header only reaches the drive's cache: the
/// recorder syncs the file every few seconds ([`Self::begin_sync`]) so a power
/// cut leaves the take too.
pub struct WavWriter {
    file: BufWriter<File>,
    path: PathBuf,
    rate: u32,
    channels: u16,
    frames: u64,
    unpatched: u64,
    /// The frame count from which the next sync is due.
    sync_at: u64,
    bytes: Vec<u8>,
}

impl WavWriter {
    /// Creates a new file; never overwrites an existing one.
    pub fn create(path: &Path, rate: u32, channels: u16) -> Result<Self> {
        if !(1..=2).contains(&channels) || rate == 0 {
            return Err("WAV takes need 1 or 2 channels and a sample rate.".into());
        }
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| format!("Create {}: {e}", path.display()))?;
        let mut writer = Self {
            file: BufWriter::with_capacity(1 << 16, file),
            path: path.to_path_buf(),
            rate,
            channels,
            frames: 0,
            unpatched: 0,
            sync_at: FIRST_SYNC_SECONDS * rate as u64,
            bytes: Vec::new(),
        };
        writer.write_header()?;
        Ok(writer)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn frames(&self) -> u64 {
        self.frames
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Takes the rate from the first captured block; patched with the header.
    pub fn set_rate(&mut self, rate: u32) -> Result<()> {
        if rate == 0 {
            return Err("WAV rate must be positive.".into());
        }
        self.rate = rate;
        self.patch()
    }

    fn data_bytes(&self, frames: u64) -> Result<u32> {
        frames
            .checked_mul(4 * self.channels as u64)
            .and_then(|b| u32::try_from(b).ok())
            .filter(|&b| b as u64 + HEADER_BYTES - 8 <= u32::MAX as u64)
            .ok_or_else(|| "Take is too long for a WAV file.".to_string())
    }

    fn write_header(&mut self) -> Result<()> {
        let h = header(self.rate, self.channels, self.frames)?;
        self.file.write_all(&h).map_err(|e| e.to_string())
    }

    fn patch(&mut self) -> Result<()> {
        let name = self.path.display().to_string();
        let io = |e: std::io::Error| format!("Write {name}: {e}");
        self.file.flush().map_err(io)?;
        self.file.seek(SeekFrom::Start(0)).map_err(io)?;
        self.write_header()?;
        self.file.flush().map_err(io)?;
        self.file.seek(SeekFrom::End(0)).map_err(io)?;
        self.unpatched = 0;
        Ok(())
    }

    /// Whether enough audio arrived since the last sync.
    pub fn sync_due(&self) -> bool {
        self.frames >= self.sync_at
    }

    /// The header says all the take holds, and the file is ready to be put on
    /// the drive: [`Syncing::run`], on a thread that may wait for it. Until it
    /// is done nothing may be written here, or the drive could be left with a
    /// header that says more than it holds.
    pub fn begin_sync(&mut self) -> Result<Syncing> {
        self.sync_at = self.frames + SYNC_SECONDS * self.rate as u64;
        self.patch()?;
        let file = self
            .file
            .get_ref()
            .try_clone()
            .map_err(|e| format!("Sync {}: {e}", self.path.display()))?;
        Ok(Syncing {
            file,
            path: self.path.clone(),
        })
    }

    /// Appends interleaved frames (length must be a multiple of `channels`).
    pub fn write_frames(&mut self, interleaved: &[f32]) -> Result<()> {
        let ch = self.channels as usize;
        if !interleaved.len().is_multiple_of(ch) {
            return Err("WAV write is not a whole number of frames.".into());
        }
        let frames = (interleaved.len() / ch) as u64;
        self.data_bytes(self.frames + frames)?;
        #[cfg(test)]
        if let Some(limit) = tests::write_limit(&self.path) {
            if self.frames + frames > limit {
                // A disk that fills mid-write: the frames that fit reach
                // the file, then the write fails.
                let fit = limit.saturating_sub(self.frames) as usize * ch;
                for s in &interleaved[..fit] {
                    let _ = self.file.write_all(&s.to_le_bytes());
                }
                let _ = self.file.flush();
                return Err(format!(
                    "Write {}: No space left on device",
                    self.path.display()
                ));
            }
        }
        self.bytes.clear();
        self.bytes.reserve(interleaved.len() * 4);
        for s in interleaved {
            self.bytes.extend_from_slice(&s.to_le_bytes());
        }
        self.file
            .write_all(&self.bytes)
            .map_err(|e| format!("Write {}: {e}", self.path.display()))?;
        self.frames += frames;
        self.unpatched += frames;
        if self.unpatched >= self.rate as u64 {
            self.patch()?;
        }
        Ok(())
    }

    /// Drops frames past `frames` (a stop that arrived after they were written).
    pub fn truncate(&mut self, frames: u64) -> Result<()> {
        if frames >= self.frames {
            return Ok(());
        }
        let io = |e: std::io::Error| format!("Truncate {}: {e}", self.path.display());
        self.file.flush().map_err(io)?;
        self.file
            .get_ref()
            .set_len(HEADER_BYTES + frames * 4 * self.channels as u64)
            .map_err(io)?;
        self.frames = frames;
        self.patch()
    }

    /// After a failed write: keep every whole frame that reached the file,
    /// cut any partial frame, patch the header and
    /// `sync_all`. Buffered bytes that never reached the file are dropped
    /// unwritten. Returns the frames kept.
    pub fn salvage(self) -> Result<u64> {
        let name = self.path.display().to_string();
        let io = |e: std::io::Error| format!("Salvage {name}: {e}");
        let (mut file, _unwritten) = self.file.into_parts();
        let align = 4 * self.channels as u64;
        let len = file.metadata().map_err(io)?.len();
        // The file is the truth: a failed write may have put part of its
        // frames on disk before it failed.
        let frames = len.saturating_sub(HEADER_BYTES) / align;
        file.set_len(HEADER_BYTES + frames * align).map_err(io)?;
        file.seek(SeekFrom::Start(0)).map_err(io)?;
        file.write_all(&header(self.rate, self.channels, frames)?)
            .map_err(io)?;
        file.sync_all().map_err(io)?;
        Ok(frames)
    }

    /// Final header patch and `sync_all`; returns the frame count.
    pub fn finish(mut self) -> Result<u64> {
        self.patch()?;
        let file = self
            .file
            .into_inner()
            .map_err(|e| format!("Write {}: {e}", self.path.display()))?;
        file.sync_all()
            .map_err(|e| format!("Sync {}: {e}", self.path.display()))?;
        Ok(self.frames)
    }
}

/// A take's file on its way to the drive ([`WavWriter::begin_sync`]).
pub struct Syncing {
    file: File,
    path: PathBuf,
}

impl Syncing {
    /// Tens of milliseconds as a rule, seconds on a drive that stalls.
    pub fn run(self) -> Result<()> {
        #[cfg(test)]
        tests::stall(&self.path);
        self.file
            .sync_data()
            .map_err(|e| format!("Sync {}: {e}", self.path.display()))
    }
}

/// The 56-byte float32 header this writer uses, for `frames` frames.
fn header(rate: u32, channels: u16, frames: u64) -> Result<Vec<u8>> {
    let data = frames
        .checked_mul(4 * channels as u64)
        .and_then(|b| u32::try_from(b).ok())
        .filter(|&b| b as u64 + HEADER_BYTES - 8 <= u32::MAX as u64)
        .ok_or_else(|| "Take is too long for a WAV file.".to_string())?;
    let align = 4 * channels;
    let mut h = Vec::with_capacity(HEADER_BYTES as usize);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(HEADER_BYTES as u32 - 8 + data).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&3u16.to_le_bytes());
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * align as u32).to_le_bytes());
    h.extend_from_slice(&align.to_le_bytes());
    h.extend_from_slice(&32u16.to_le_bytes());
    h.extend_from_slice(b"fact");
    h.extend_from_slice(&4u32.to_le_bytes());
    h.extend_from_slice(&(frames as u32).to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data.to_le_bytes());
    Ok(h)
}

/// A take [`WavWriter`] left behind (the process died mid-take): its rate,
/// channels and the frames declared at its last header patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovered {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

/// Recover a take file [`WavWriter`] left behind: keep exactly the frames
/// its last header patch declared (bytes after them are cut), rewrite the
/// header, `sync_all` and rename it to `target`, which must not exist.
/// `Ok(None)` when it holds no frames (left as it is). Only this writer's
/// own header layout is accepted.
pub fn recover(partial: &Path, target: &Path) -> Result<Option<Recovered>> {
    let name = partial.display().to_string();
    let io = |e: std::io::Error| format!("Recover {name}: {e}");
    if target.exists() {
        return Err(format!("{} already exists.", target.display()));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(partial)
        .map_err(io)?;
    let len = file.metadata().map_err(io)?.len();
    let mut h = [0u8; HEADER_BYTES as usize];
    file.read_exact(&mut h).map_err(io)?;
    let u16_at = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let (channels, rate) = (u16_at(22), u32_at(24));
    if &h[0..4] != b"RIFF"
        || &h[8..16] != b"WAVEfmt "
        || u32_at(16) != 16
        || u16_at(20) != 3
        || !(1..=2).contains(&channels)
        || rate == 0
        || u16_at(34) != 32
        || &h[36..40] != b"fact"
        || &h[48..52] != b"data"
    {
        return Err(format!("{name} is not a NOTE take."));
    }
    let align = 4 * channels as u64;
    let declared = u32_at(52) as u64 / align;
    let frames = declared.min(len.saturating_sub(HEADER_BYTES) / align);
    if frames == 0 {
        return Ok(None);
    }
    file.set_len(HEADER_BYTES + frames * align).map_err(io)?;
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.write_all(&header(rate, channels, frames)?)
        .map_err(io)?;
    file.sync_all().map_err(io)?;
    drop(file);
    std::fs::rename(partial, target).map_err(io)?;
    Ok(Some(Recovered {
        rate,
        channels,
        frames,
    }))
}

#[derive(Clone, Debug, PartialEq)]
pub struct WavData {
    pub rate: u32,
    pub channels: u16,
    pub frames: usize,
    /// Interleaved; non-finite float samples are replaced with 0.
    pub samples: Vec<f32>,
}

/// Reads PCM 8/16/24/32-bit integer or 32/64-bit float WAV, including
/// `WAVE_FORMAT_EXTENSIBLE`; unknown chunks are skipped. Rejects files over
/// 2 GB, more than 8 channels, and any chunk that runs past the file. The
/// library's one strict reader ([`note_instrument::library::wav`]), shared
/// with the library loader, the MCP server and the lab.
pub fn read_wav(path: &Path) -> Result<WavData> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("Open {}: {e}", path.display()))?
        .len();
    if len > MAX_BYTES {
        return Err("WAV file is larger than 2 GB.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    parse_wav(&bytes)
}

pub fn parse_wav(b: &[u8]) -> Result<WavData> {
    let wav = note_instrument::library::wav::parse(b).map_err(|e| e.message)?;
    Ok(WavData {
        rate: wav.rate,
        channels: wav.channels,
        frames: wav.frames,
        samples: wav.samples,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    const SUBFORMAT_TAIL: [u8; 14] = [
        0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ];

    static WRITE_LIMITS: std::sync::Mutex<Vec<(PathBuf, u64)>> = std::sync::Mutex::new(Vec::new());

    /// Writes to `path` fail once the file would pass `frames` frames, as
    /// on a full disk (test hook; per path, so tests stay independent).
    pub(crate) fn fail_writes_after(path: &Path, frames: u64) {
        WRITE_LIMITS
            .lock()
            .unwrap()
            .push((path.to_path_buf(), frames));
    }
    /// Syncs of these files wait until [`release_syncs`]: a stalled drive.
    static STALLED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    static RELEASED: std::sync::Condvar = std::sync::Condvar::new();
    pub fn stall_syncs(path: &Path) {
        STALLED.lock().unwrap().push(path.to_path_buf());
    }
    pub fn release_syncs(path: &Path) {
        STALLED.lock().unwrap().retain(|p| p != path);
        RELEASED.notify_all();
    }
    pub(super) fn stall(path: &Path) {
        let stalled = STALLED.lock().unwrap();
        // (Bounded, so a failed test ends.)
        let _ = RELEASED
            .wait_timeout_while(stalled, std::time::Duration::from_secs(20), |s| {
                s.iter().any(|p| p == path)
            })
            .unwrap();
    }
    pub(super) fn write_limit(path: &Path) -> Option<u64> {
        WRITE_LIMITS
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, f)| *f)
    }

    #[test]
    fn audio_input_wav_salvage_keeps_what_reached_the_disk() {
        let dir = TempDir::new("wav-salvage");
        let path = dir.path("full.wav");
        fail_writes_after(&path, 2500);
        let mut w = WavWriter::create(&path, 1000, 2).unwrap();
        let mut n = 0u32;
        let error = loop {
            let chunk: Vec<f32> = (0..600).map(|i| (n * 600 + i) as f32).collect();
            match w.write_frames(&chunk) {
                Ok(()) => n += 1,
                Err(e) => break e,
            }
        };
        assert!(error.contains("No space"), "{error}");
        assert_eq!(w.salvage().unwrap(), 2500);
        let back = read_wav(&path).unwrap();
        assert_eq!((back.frames, back.channels, back.rate), (2500, 2, 1000));
        assert!(back.samples.iter().enumerate().all(|(i, x)| *x == i as f32));
    }

    #[test]
    fn audio_input_wav_recovers_a_partial_to_its_last_header_patch() {
        let dir = TempDir::new("wav-recover");
        let partial = dir.path("take-3.wav.partial");
        let target = dir.path("take-3.wav");
        let samples: Vec<f32> = (0..2 * 2700).map(|i| (i as f32 * 0.01).sin()).collect();
        let mut w = WavWriter::create(&partial, 1000, 2).unwrap();
        let mut synced = vec![];
        for chunk in samples.chunks(2 * 300) {
            w.write_frames(chunk).unwrap();
            if w.sync_due() {
                synced.push(w.frames());
                w.begin_sync().unwrap().run().unwrap();
                // Everything up to here is declared, not only the last
                // whole second.
                let header = std::fs::read(&partial).unwrap()[52..56].to_vec();
                assert_eq!(u32::from_le_bytes(header.try_into().unwrap()) as u64, w.frames() * 8);
            }
        }
        // Due after the first second, then every five.
        assert_eq!(synced, [1200]);
        // Killed: no finish; the header was last patched at 2400 frames.
        // Dropping flushes the buffer like a kill after the OS took it.
        drop(w);
        let before = std::fs::read(&partial).unwrap();
        assert_eq!(before.len(), 56 + 2700 * 8);
        let got = recover(&partial, &target).unwrap().unwrap();
        assert_eq!(
            got,
            Recovered {
                rate: 1000,
                channels: 2,
                frames: 2400
            }
        );
        assert!(!partial.exists());
        let after = std::fs::read(&target).unwrap();
        // Byte-exact: the bytes up to the last patch, unchanged.
        assert_eq!(after, before[..56 + 2400 * 8]);
        let back = read_wav(&target).unwrap();
        assert_eq!(back.frames, 2400);
        assert_eq!(
            back.samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            samples[..4800]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        );
        // Never over an existing take; not our header; nothing recorded.
        std::fs::write(&partial, &before).unwrap();
        assert!(recover(&partial, &target).is_err());
        let stranger = dir.path("x.wav.partial");
        std::fs::write(&stranger, super::header(1000, 9, 0).unwrap()).unwrap();
        assert!(recover(&stranger, &dir.path("x.wav")).is_err());
        let empty = dir.path("e.wav.partial");
        drop(WavWriter::create(&empty, 1000, 1).unwrap());
        assert_eq!(recover(&empty, &dir.path("e.wav")).unwrap(), None);
        assert!(empty.exists());
    }

    /// A fresh directory under $TMPDIR, removed on drop.
    pub(crate) struct TempDir(pub PathBuf);
    impl TempDir {
        pub(crate) fn new(tag: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("note-audio-input-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        pub(crate) fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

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
        fmt.extend_from_slice(&(rate * align as u32).to_le_bytes());
        fmt.extend_from_slice(&align.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        if extensible {
            fmt.extend_from_slice(&22u16.to_le_bytes());
            fmt.extend_from_slice(&bits.to_le_bytes());
            fmt.extend_from_slice(&3u32.to_le_bytes());
            fmt.extend_from_slice(&tag.to_le_bytes());
            fmt.extend_from_slice(&SUBFORMAT_TAIL);
        }
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(b"WAVE");
        // An unknown chunk with an odd size exercises the pad byte.
        b.extend_from_slice(b"LIST");
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&[1, 2, 3, 0]);
        b.extend_from_slice(b"fmt ");
        b.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        b.extend_from_slice(&fmt);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(data);
        let riff = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&riff.to_le_bytes());
        b
    }

    #[test]
    fn audio_input_wav_float_round_trip_is_bit_exact() {
        let dir = TempDir::new("wav");
        for channels in [1u16, 2] {
            let path = dir.path(&format!("take-{channels}.wav"));
            let samples: Vec<f32> = (0..48_123 * channels as usize)
                .map(|i| ((i as f32) * 0.37).sin() * 0.9)
                .chain(
                    [f32::MIN_POSITIVE, -0.0, 1.0, -1.0]
                        .into_iter()
                        .cycle()
                        .take(4 * channels as usize),
                )
                .collect();
            let mut w = WavWriter::create(&path, 44100, channels).unwrap();
            for chunk in samples.chunks(1000 * channels as usize) {
                w.write_frames(chunk).unwrap();
            }
            if channels == 2 {
                assert!(w.write_frames(&[0.0; 3]).is_err(), "ragged write");
            }
            let frames = w.finish().unwrap();
            assert_eq!(frames as usize * channels as usize, samples.len());
            let back = read_wav(&path).unwrap();
            assert_eq!(
                (back.rate, back.channels, back.frames),
                (44100, channels, frames as usize)
            );
            assert_eq!(
                back.samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
            );
            assert!(
                WavWriter::create(&path, 44100, channels).is_err(),
                "never overwrites"
            );
        }
    }

    #[test]
    fn audio_input_wav_header_is_valid_mid_take_and_after_truncate() {
        let dir = TempDir::new("wav-mid");
        let path = dir.path("mid.wav");
        let mut w = WavWriter::create(&path, 1000, 1).unwrap();
        for _ in 0..5 {
            w.write_frames(&[0.5; 500]).unwrap();
        }
        // Process "dies" here: the header was patched at 1000 and 2000 frames.
        let mid = parse_wav(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(mid.frames, 2000);
        w.truncate(1500).unwrap();
        w.set_rate(8000).unwrap();
        assert_eq!(w.finish().unwrap(), 1500);
        let done = read_wav(&path).unwrap();
        assert_eq!((done.frames, done.rate), (1500, 8000));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 56 + 1500 * 4);
    }

    #[test]
    fn audio_input_wav_reads_pcm_and_extensible_formats() {
        let pcm16: Vec<u8> = [0i16, 16384, -32768, 32767]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let d = parse_wav(&header(1, 2, 48000, 16, false, &pcm16)).unwrap();
        assert_eq!((d.channels, d.frames), (2, 2));
        assert_eq!(d.samples, [0.0, 0.5, -1.0, 32767.0 / 32768.0]);
        let pcm24 = [0x00, 0x00, 0x40, 0x00, 0x00, 0x80, 0xFF, 0xFF, 0xFF];
        let d = parse_wav(&header(1, 1, 96000, 24, true, &pcm24)).unwrap();
        assert_eq!(d.rate, 96000);
        assert_eq!(d.samples, [0.5, -1.0, -1.0 / 8_388_608.0]);
        let float: Vec<u8> = [0.25f32, f32::NAN]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let d = parse_wav(&header(3, 1, 22050, 32, true, &float)).unwrap();
        assert_eq!(d.samples, [0.25, 0.0], "non-finite samples become silence");
        let pcm32: Vec<u8> = (i32::MIN).to_le_bytes().to_vec();
        assert_eq!(
            parse_wav(&header(1, 1, 8000, 32, false, &pcm32))
                .unwrap()
                .samples,
            [-1.0]
        );
        let pcm8 = [0u8, 128, 255];
        assert_eq!(
            parse_wav(&header(1, 1, 8000, 8, false, &pcm8))
                .unwrap()
                .samples[..2],
            [-1.0, 0.0]
        );
    }

    #[test]
    fn audio_input_wav_rejects_corrupt_files_without_panicking() {
        let good = header(1, 2, 48000, 16, false, &[0; 400]);
        assert!(parse_wav(&good).is_ok());
        // Every truncation either parses a shorter valid prefix or errors.
        for cut in 0..good.len() {
            if let Ok(d) = parse_wav(&good[..cut]) {
                panic!("truncated at {cut} parsed {} frames", d.frames);
            }
        }
        let nine = header(1, 9, 48000, 16, false, &[0; 36]);
        assert!(parse_wav(&nine).unwrap_err().contains("channels"));
        let mut huge = good.clone();
        let data_size_at = good.len() - 400 - 4;
        huge[data_size_at..data_size_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_wav(&huge).is_err());
        assert!(
            parse_wav(&header(2, 1, 48000, 16, false, &[0; 4])).is_err(),
            "ADPCM"
        );
        assert!(parse_wav(&header(1, 1, 48000, 12, false, &[0; 4])).is_err());
        assert!(parse_wav(b"RIFF\0\0\0\0WAVE").is_err());
        assert!(parse_wav(&[0xFF; 64]).is_err());
        let mut bad_align = good.clone();
        bad_align[12 + 12 + 8 + 12] = 3;
        assert!(parse_wav(&bad_align).is_err());
        assert!(read_wav(Path::new("/nonexistent/take.wav")).is_err());
    }
}
