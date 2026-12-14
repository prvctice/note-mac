//! Seek to the chosen downbeat and bound the decode to the requested excerpt.
use std::path::Path;

pub(super) const RATE: usize = 22_050;

#[cfg(target_os = "macos")]
pub(super) fn excerpt(path: &Path, start: f64, seconds: f64) -> Result<Vec<[f32; 2]>, String> {
    use objc2_audio_toolbox::{
        kExtAudioFileProperty_ClientDataFormat, kExtAudioFileProperty_FileDataFormat,
        ExtAudioFileDispose, ExtAudioFileGetProperty, ExtAudioFileOpenURL, ExtAudioFileRead,
        ExtAudioFileRef, ExtAudioFileSeek, ExtAudioFileSetProperty,
    };
    use objc2_core_audio_types::{
        kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked, kAudioFormatLinearPCM, AudioBuffer,
        AudioBufferList, AudioStreamBasicDescription,
    };
    use objc2_core_foundation::CFURL;
    use std::{
        mem::size_of,
        ptr::{null_mut, NonNull},
    };

    struct OpenFile(ExtAudioFileRef);
    impl Drop for OpenFile {
        fn drop(&mut self) {
            unsafe { ExtAudioFileDispose(self.0) };
        }
    }
    let check = |status, action| match status {
        0 => Ok(()),
        code => Err(format!(
            "Could not {action} the reference audio (Core Audio error {code})."
        )),
    };
    let url = CFURL::from_file_path(path).ok_or("Invalid reference audio path.")?;
    let mut raw = null_mut();
    check(
        unsafe { ExtAudioFileOpenURL(&url, NonNull::from(&mut raw)) },
        "open",
    )?;
    let file = OpenFile(raw);
    let mut format = std::mem::MaybeUninit::<AudioStreamBasicDescription>::uninit();
    let mut size = size_of::<AudioStreamBasicDescription>() as u32;
    check(
        unsafe {
            ExtAudioFileGetProperty(
                file.0,
                kExtAudioFileProperty_FileDataFormat,
                NonNull::from(&mut size),
                NonNull::from(&mut format).cast(),
            )
        },
        "inspect",
    )?;
    if size as usize != size_of::<AudioStreamBasicDescription>() {
        return Err("Invalid stream description in reference audio.".into());
    }
    // A successful property read of the full structure initialized each field.
    let format = unsafe { format.assume_init() };
    if !format.mSampleRate.is_finite() || format.mSampleRate <= 0.0 {
        return Err("Invalid sample rate in reference audio.".into());
    }
    let channels = format.mChannelsPerFrame.clamp(1, 2);
    let mut pcm = AudioStreamBasicDescription {
        mSampleRate: RATE as f64,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 4 * channels,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4 * channels,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    check(
        unsafe {
            ExtAudioFileSetProperty(
                file.0,
                kExtAudioFileProperty_ClientDataFormat,
                size_of::<AudioStreamBasicDescription>() as u32,
                NonNull::from(&mut pcm).cast(),
            )
        },
        "convert",
    )?;
    if start > 0.0 {
        check(
            unsafe { ExtAudioFileSeek(file.0, (start * format.mSampleRate).round() as i64) },
            "seek in",
        )?;
    }
    let limit = (seconds * RATE as f64).ceil() as usize;
    let mut samples = Vec::with_capacity(limit);
    let mut chunk = vec![0.0f32; 4096 * channels as usize];
    while samples.len() < limit {
        let mut frames = 4096.min(limit - samples.len()) as u32;
        let mut buffers = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: channels,
                mDataByteSize: frames * 4 * channels,
                mData: chunk.as_mut_ptr().cast(),
            }],
        };
        check(
            unsafe {
                ExtAudioFileRead(
                    file.0,
                    NonNull::from(&mut frames),
                    NonNull::from(&mut buffers),
                )
            },
            "read",
        )?;
        if frames == 0 {
            break;
        }
        samples.extend(
            chunk
                .chunks_exact(channels as usize)
                .take(frames as usize)
                .map(|frame| [frame[0], frame[channels as usize - 1]]),
        );
    }
    Ok(samples)
}

// The app currently ships on macOS. Standalone builds elsewhere may use
// FFmpeg, as in instrument-lab; restrict the demuxer and protocols to local media.
#[cfg(not(target_os = "macos"))]
pub(super) fn excerpt(path: &Path, start: f64, seconds: f64) -> Result<Vec<[f32; 2]>, String> {
    use std::process::{Command, Stdio};
    let output = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "mp3,wav,aiff,flac,mov,aac",
            "-ss",
            &start.to_string(),
            "-i",
        ])
        .arg(path)
        .args([
            "-t",
            &seconds.to_string(),
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "2",
            "-ar",
            &RATE.to_string(),
            "-f",
            "f32le",
            "pipe:1",
        ])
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
                f32::from_le_bytes(b[..4].try_into().unwrap()),
                f32::from_le_bytes(b[4..].try_into().unwrap()),
            ]
        })
        .collect())
}
