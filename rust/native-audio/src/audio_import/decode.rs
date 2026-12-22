//! Any audio file macOS can read, decoded in chunks to interleaved float at
//! the rate asked for, mono or stereo, through `ExtAudioFile`.
//!
//! The file is only ever opened for reading. More than two channels fold to
//! stereo, samples that are not finite numbers become silence, and levels
//! above full scale are kept. The silence an encoder puts before the music
//! is left out: Core Audio does that for M4A and CAF; for MP3 it keeps the
//! encoder's own delay, which is read from the LAME header (`probe`).
#[cfg(not(target_vendor = "apple"))]
use super::ImportError;
use std::path::Path;

/// Frames a [`Reader`] hands over at a time.
const CHUNK: usize = 8192;

#[cfg(target_vendor = "apple")]
pub use apple::Reader;

#[cfg(not(target_vendor = "apple"))]
pub struct Reader;

#[cfg(not(target_vendor = "apple"))]
impl Reader {
    pub fn open(_: &Path, _: Option<u32>) -> Result<Self, ImportError> {
        Err(ImportError::refused("NOTE reads audio files on a Mac."))
    }
    pub fn channels(&self) -> u16 {
        0
    }
    pub fn rate(&self) -> u32 {
        0
    }
    pub fn file_rate(&self) -> u32 {
        0
    }
    pub fn expected_frames(&self) -> Option<u64> {
        None
    }
    pub fn seek(&mut self, _: f64) -> Result<(), ImportError> {
        Err(ImportError::refused("NOTE reads audio files on a Mac."))
    }
    pub fn read(&mut self, _: &mut Vec<f32>) -> Result<bool, ImportError> {
        Ok(false)
    }
}

/// At most `seconds` of stereo (mono doubled) from `start` seconds in, at
/// `rate`: the reference excerpt the MCP server analyses.
#[cfg(target_vendor = "apple")]
pub fn excerpt(path: &Path, start: f64, seconds: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
    let mut reader = Reader::open(path, Some(rate)).map_err(|e| e.to_string())?;
    if start > 0.0 {
        reader.seek(start).map_err(|e| e.to_string())?;
    }
    let limit = (seconds * f64::from(rate)).ceil() as usize;
    let channels = usize::from(reader.channels());
    let mut samples = Vec::with_capacity(limit.min(1 << 23));
    let mut chunk = Vec::new();
    while samples.len() < limit {
        chunk.clear();
        let more = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        samples.extend(
            chunk
                .chunks_exact(channels)
                .take(limit - samples.len())
                .map(|frame| [frame[0], frame[channels - 1]]),
        );
        if !more {
            break;
        }
    }
    Ok(samples)
}

/// Builds elsewhere may use FFmpeg, as in instrument-lab; the demuxers and
/// protocols are restricted to local media.
#[cfg(not(target_vendor = "apple"))]
pub fn excerpt(path: &Path, start: f64, seconds: f64, rate: u32) -> Result<Vec<[f32; 2]>, String> {
    use std::process::{Command, Stdio};
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error"])
        .args(["-protocol_whitelist", "file"])
        .args(["-format_whitelist", "mp3,wav,aiff,flac,mov,aac"])
        .args(["-ss", &start.to_string(), "-i"])
        .arg(path)
        .args([
            "-t",
            &seconds.to_string(),
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "2",
        ])
        .args(["-ar", &rate.to_string(), "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|err| {
            format!("Reading reference audio on this platform requires ffmpeg: {err}")
        })?;
    if !output.status.success() {
        return Err("Could not decode the reference audio.".into());
    }
    Ok(output
        .stdout
        .chunks_exact(8)
        .map(|b| {
            [
                f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            ]
        })
        .collect())
}

#[cfg(target_vendor = "apple")]
mod apple {
    use super::super::{layout, probe, ImportError};
    use super::CHUNK;
    use objc2_audio_toolbox::{
        kAudioConverterQuality_Max, kAudioConverterSampleRateConverterComplexity,
        kAudioConverterSampleRateConverterComplexity_Mastering,
        kAudioConverterSampleRateConverterQuality, kExtAudioFileProperty_AudioConverter,
        kExtAudioFileProperty_ClientDataFormat, kExtAudioFileProperty_ConverterConfig,
        kExtAudioFileProperty_FileChannelLayout, kExtAudioFileProperty_FileDataFormat,
        kExtAudioFileProperty_FileLengthFrames, AudioConverterRef, AudioConverterSetProperty,
        ExtAudioFileDispose, ExtAudioFileGetProperty, ExtAudioFileGetPropertyInfo,
        ExtAudioFileOpenURL, ExtAudioFileRead, ExtAudioFileRef, ExtAudioFileSeek,
        ExtAudioFileSetProperty,
    };
    use objc2_core_audio_types::{
        kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked, kAudioFormatLinearPCM, AudioBuffer,
        AudioBufferList, AudioStreamBasicDescription,
    };
    use objc2_core_foundation::CFURL;
    use std::{
        ffi::c_void,
        mem::size_of,
        path::Path,
        ptr::{null_mut, NonNull},
    };

    struct OpenFile(ExtAudioFileRef);
    impl Drop for OpenFile {
        fn drop(&mut self) {
            // SAFETY: the reference ExtAudioFileOpenURL returned, disposed once.
            unsafe { ExtAudioFileDispose(self.0) };
        }
    }

    /// One open file, read front to back.
    pub struct Reader {
        file: OpenFile,
        channels_in: usize,
        channels_out: usize,
        file_rate: f64,
        rate: u32,
        /// Frames of encoder delay at the start, in file frames.
        delay: u64,
        /// Decoded frames still to drop before the first one handed over.
        skip: u64,
        /// Frames still to hand over, when the file says where the music ends.
        left: Option<u64>,
        /// The file's own idea of its length, at `rate`.
        expected: Option<u64>,
        /// Left and right weight of each input channel, when folding.
        fold: Vec<[f32; 2]>,
        raw: Vec<f32>,
    }

    impl Reader {
        /// Open `path` to read at `rate` (`None`: the file's own).
        pub fn open(path: &Path, rate: Option<u32>) -> Result<Self, ImportError> {
            let facts = probe::inspect(path)?;
            let url =
                CFURL::from_file_path(path).ok_or_else(|| ImportError::refused(probe::MISSING))?;
            let mut raw = null_mut();
            // SAFETY: a valid URL and an out pointer; the file opens read-only.
            let status = unsafe { ExtAudioFileOpenURL(&url, NonNull::from(&mut raw)) };
            if status != 0 || raw.is_null() {
                return Err(facts.unreadable());
            }
            let file = OpenFile(raw);
            let mut format = AudioStreamBasicDescription {
                mSampleRate: 0.0,
                mFormatID: 0,
                mFormatFlags: 0,
                mBytesPerPacket: 0,
                mFramesPerPacket: 0,
                mBytesPerFrame: 0,
                mChannelsPerFrame: 0,
                mBitsPerChannel: 0,
                mReserved: 0,
            };
            if !get(&file, kExtAudioFileProperty_FileDataFormat, &mut format) {
                return Err(facts.unreadable());
            }
            let file_rate = format.mSampleRate;
            let channels_in = format.mChannelsPerFrame as usize;
            if !file_rate.is_finite()
                || !(1000.0..=768_000.0).contains(&file_rate)
                || !(1..=64).contains(&channels_in)
            {
                return Err(facts.unreadable());
            }
            let rate = rate.unwrap_or(file_rate.round() as u32).max(1);
            let channels_out = channels_in.min(2);
            let mut client = AudioStreamBasicDescription {
                mSampleRate: f64::from(rate),
                mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 4 * channels_in as u32,
                mFramesPerPacket: 1,
                mBytesPerFrame: 4 * channels_in as u32,
                mChannelsPerFrame: channels_in as u32,
                mBitsPerChannel: 32,
                mReserved: 0,
            };
            if !set(&file, kExtAudioFileProperty_ClientDataFormat, &mut client) {
                return Err(facts.unreadable());
            }
            if f64::from(rate) != file_rate {
                best_conversion(&file);
            }
            let mut declared: i64 = 0;
            let declared = (get(&file, kExtAudioFileProperty_FileLengthFrames, &mut declared)
                && declared > 0)
                .then_some(declared as u64);
            let scale = f64::from(rate) / file_rate;
            let at_rate = |frames: u64| (frames as f64 * scale).round() as u64;
            // An MP3 whose decoded length is every frame it holds still has
            // the encoder's delay and padding in it.
            let (mut delay, mut left, mut expected) = (0, None, declared);
            if let Some(gapless) = facts.gapless {
                let music = gapless
                    .samples
                    .saturating_sub(gapless.delay + gapless.padding);
                if music > 0 && declared != Some(music) {
                    delay = gapless.delay;
                    left = Some(at_rate(music));
                }
                if music > 0 {
                    expected = Some(music);
                }
            }
            let fold = if channels_in > 2 {
                layout::fold(&channel_layout(&file), channels_in)
            } else {
                Vec::new()
            };
            Ok(Self {
                file,
                channels_in,
                channels_out,
                file_rate,
                rate,
                delay,
                skip: at_rate(delay),
                left,
                expected: expected.map(at_rate),
                fold,
                raw: vec![0.0; CHUNK * channels_in],
            })
        }

        /// Channels handed over: 1 or 2.
        pub fn channels(&self) -> u16 {
            self.channels_out as u16
        }
        /// The rate handed over.
        pub fn rate(&self) -> u32 {
            self.rate
        }
        pub fn file_rate(&self) -> u32 {
            self.file_rate.round() as u32
        }
        /// How long the file says it is, in frames at [`Self::rate`]. An
        /// estimate for some formats, and more than a cut-off file holds.
        pub fn expected_frames(&self) -> Option<u64> {
            self.expected
        }

        /// Continue from `seconds` into the music. Call before reading.
        pub fn seek(&mut self, seconds: f64) -> Result<(), ImportError> {
            let frame = (seconds * self.file_rate).round() as i64 + self.delay as i64;
            // SAFETY: an open file.
            if unsafe { ExtAudioFileSeek(self.file.0, frame) } != 0 {
                return Err(ImportError::refused(probe::DAMAGED));
            }
            self.skip = 0;
            let gone = (seconds * f64::from(self.rate)).round() as u64;
            self.left = self.left.map(|l| l.saturating_sub(gone));
            Ok(())
        }

        /// Append the next chunk of interleaved frames to `out`; `false` at
        /// the end. An error is a file that stops making sense part way.
        pub fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, ImportError> {
            if self.left == Some(0) {
                return Ok(false);
            }
            let mut frames = CHUNK as u32;
            let mut buffers = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: self.channels_in as u32,
                    mDataByteSize: (self.raw.len() * 4) as u32,
                    mData: self.raw.as_mut_ptr().cast(),
                }],
            };
            // SAFETY: the buffer holds `frames` frames of the client format.
            let status = unsafe {
                ExtAudioFileRead(
                    self.file.0,
                    NonNull::from(&mut frames),
                    NonNull::from(&mut buffers),
                )
            };
            if status != 0 {
                return Err(ImportError::refused(probe::DAMAGED));
            }
            if frames == 0 {
                return Ok(false);
            }
            let frames = (frames as usize).min(CHUNK);
            let first = (self.skip as usize).min(frames);
            self.skip -= first as u64;
            let mut count = frames - first;
            if let Some(left) = self.left.as_mut() {
                count = count.min(usize::try_from(*left).unwrap_or(usize::MAX));
                *left -= count as u64;
            }
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let block = &self.raw[first * self.channels_in..(first + count) * self.channels_in];
            if self.fold.is_empty() {
                out.extend(block.iter().map(|&x| clean(x)));
            } else {
                for frame in block.chunks_exact(self.channels_in) {
                    let mut mixed = [0.0f32; 2];
                    for (&x, weight) in frame.iter().zip(&self.fold) {
                        mixed[0] += clean(x) * weight[0];
                        mixed[1] += clean(x) * weight[1];
                    }
                    out.extend_from_slice(&mixed);
                }
            }
            Ok(true)
        }
    }

    fn get<T>(file: &OpenFile, property: u32, value: &mut T) -> bool {
        let mut size = size_of::<T>() as u32;
        // SAFETY: `value` is `size` bytes of the property's type.
        unsafe {
            ExtAudioFileGetProperty(
                file.0,
                property,
                NonNull::from(&mut size),
                NonNull::from(value).cast(),
            ) == 0
        }
    }

    fn set<T>(file: &OpenFile, property: u32, value: &mut T) -> bool {
        // SAFETY: `value` is the property's type, of the size passed.
        unsafe {
            ExtAudioFileSetProperty(
                file.0,
                property,
                size_of::<T>() as u32,
                NonNull::from(value).cast(),
            ) == 0
        }
    }

    /// The system's best sample-rate converter, instead of its default.
    fn best_conversion(file: &OpenFile) {
        let mut converter: AudioConverterRef = null_mut();
        if !get(file, kExtAudioFileProperty_AudioConverter, &mut converter) || converter.is_null() {
            return;
        }
        for (property, value) in [
            (
                kAudioConverterSampleRateConverterComplexity,
                kAudioConverterSampleRateConverterComplexity_Mastering,
            ),
            (
                kAudioConverterSampleRateConverterQuality,
                kAudioConverterQuality_Max,
            ),
        ] {
            let mut value: u32 = value;
            // SAFETY: a UInt32 property of the file's live converter.
            unsafe {
                AudioConverterSetProperty(
                    converter,
                    property,
                    4,
                    NonNull::from(&mut value).cast::<c_void>(),
                )
            };
        }
        // A null configuration tells the file its converter has changed.
        let mut configuration: *const c_void = std::ptr::null();
        set(
            file,
            kExtAudioFileProperty_ConverterConfig,
            &mut configuration,
        );
    }

    /// The file's `AudioChannelLayout` as 32-bit words; empty without one.
    fn channel_layout(file: &OpenFile) -> Vec<u32> {
        let mut size = 0u32;
        // SAFETY: an open file and an out size.
        let status = unsafe {
            ExtAudioFileGetPropertyInfo(
                file.0,
                kExtAudioFileProperty_FileChannelLayout,
                &mut size,
                null_mut(),
            )
        };
        if status != 0 || !(12..=4096).contains(&size) {
            return Vec::new();
        }
        let mut words = vec![0u32; size.div_ceil(4) as usize];
        // SAFETY: `words` holds at least `size` bytes.
        let status = unsafe {
            ExtAudioFileGetProperty(
                file.0,
                kExtAudioFileProperty_FileChannelLayout,
                NonNull::from(&mut size),
                NonNull::new(words.as_mut_ptr())
                    .expect("vector storage")
                    .cast(),
            )
        };
        if status != 0 {
            words.clear();
        }
        words
    }
}
