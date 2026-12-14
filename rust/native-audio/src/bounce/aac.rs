//! AAC-LC packets from float32 frames through macOS's own encoder (an
//! `AudioConverter`), for a film's sound track ([`super::mp4`]): the
//! packets and what a player needs to decode them (the AudioSpecificConfig
//! and the encoder's priming), never a file. The M4A export writes its file
//! through ExtAudioFile instead (`encode.rs`); both are the OS's codec at the
//! same bit rate.
use super::Result;
use objc2_audio_toolbox::{
    kAudioConverterEncodeBitRate, kAudioConverterPrimeInfo,
    kAudioConverterPropertyMaximumOutputPacketSize, AudioConverterDispose,
    AudioConverterFillComplexBuffer, AudioConverterGetProperty, AudioConverterNew,
    AudioConverterPrimeInfo, AudioConverterRef, AudioConverterSetProperty,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked, kAudioFormatLinearPCM,
    kAudioFormatMPEG4AAC, AudioBuffer, AudioBufferList, AudioStreamBasicDescription,
    AudioStreamPacketDescription,
};
use std::ffi::c_void;
use std::ptr::{null_mut, NonNull};

/// AAC's bit rate (stereo), as the M4A export's.
pub const BIT_RATE: u32 = 256_000;
/// Frames in one AAC packet.
pub const PACKET_FRAMES: u32 = 1024;
/// The input proc's answer while it waits for more frames (not an end).
const WAITING: i32 = 0x6e6f_7465; // 'note'

fn check(status: i32, what: &str) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("The film's sound encoder could not {what} (error {status})."))
    }
}

/// The AudioSpecificConfig of stereo AAC-LC at `rate` (ISO 14496-3): what
/// the file's `esds` hands a decoder. None for a rate AAC has no index for.
pub fn audio_specific_config(rate: u32) -> Option<[u8; 2]> {
    const RATES: [u32; 12] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000];
    let index = RATES.iter().position(|r| *r == rate)? as u16;
    // 5 bits object type (2: LC), 4 bits rate index, 4 bits channels (2),
    // then frame length 1024, no core coder, no extension.
    let bits: u16 = (2 << 11) | (index << 7) | (2 << 3);
    Some(bits.to_be_bytes())
}

/// The frames waiting for the encoder, and whether more will come.
struct Input {
    frames: Vec<f32>,
    /// Frames already handed to the converter (consumed from the front).
    taken: usize,
    /// No more frames will come: the converter may flush.
    ended: bool,
    /// The slice handed out last stays alive until the next call.
    lent: Vec<f32>,
}

/// An AAC-LC encoder: float32 stereo in, packets out.
pub struct AacEncoder {
    converter: AudioConverterRef,
    rate: u32,
    input: Box<Input>,
    max_packet: u32,
    /// Frames the encoder puts ahead of the music (a player skips them: the
    /// film's edit list says so).
    priming: u32,
    frames_in: u64,
}
// The converter is used from the one thread that holds it.
unsafe impl Send for AacEncoder {}

unsafe extern "C-unwind" fn supply(
    _converter: AudioConverterRef,
    packets: NonNull<u32>,
    data: NonNull<AudioBufferList>,
    _descriptions: *mut *mut AudioStreamPacketDescription,
    user: *mut c_void,
) -> i32 {
    let input = &mut *(user as *mut Input);
    let wanted = *packets.as_ptr() as usize;
    let available = input.frames.len() / 2 - input.taken;
    let list = &mut *data.as_ptr();
    if available == 0 {
        *packets.as_ptr() = 0;
        list.mBuffers[0].mDataByteSize = 0;
        list.mBuffers[0].mData = null_mut();
        // At the end, no packets and no error: the converter flushes.
        return if input.ended { 0 } else { WAITING };
    }
    let n = available.min(wanted.max(1));
    input.lent.clear();
    input.lent.extend_from_slice(&input.frames[input.taken * 2..(input.taken + n) * 2]);
    input.taken += n;
    list.mNumberBuffers = 1;
    list.mBuffers[0] = AudioBuffer {
        mNumberChannels: 2,
        mDataByteSize: (n * 8) as u32,
        mData: input.lent.as_mut_ptr() as *mut c_void,
    };
    *packets.as_ptr() = n as u32;
    0
}

impl AacEncoder {
    /// An encoder at `rate` (44.1 or 48 kHz: the film renders at the
    /// encoder's own rate, so nothing is resampled).
    pub fn new(rate: u32) -> Result<Self> {
        if audio_specific_config(rate).is_none() || rate > 48_000 {
            return Err(format!("A film's sound is 44.1 or 48 kHz, not {rate} Hz."));
        }
        let mut source = AudioStreamBasicDescription {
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
        let mut target = AudioStreamBasicDescription {
            mSampleRate: f64::from(rate),
            mFormatID: kAudioFormatMPEG4AAC,
            mFormatFlags: 0,
            mBytesPerPacket: 0,
            mFramesPerPacket: PACKET_FRAMES,
            mBytesPerFrame: 0,
            mChannelsPerFrame: 2,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        let mut converter: AudioConverterRef = null_mut();
        check(
            unsafe { AudioConverterNew(NonNull::from(&mut source), NonNull::from(&mut target), NonNull::from(&mut converter)) },
            "start",
        )?;
        let mut this = Self {
            converter,
            rate,
            input: Box::new(Input { frames: Vec::new(), taken: 0, ended: false, lent: Vec::new() }),
            max_packet: 0,
            priming: 0,
            frames_in: 0,
        };
        let mut bit_rate = BIT_RATE;
        check(
            unsafe { AudioConverterSetProperty(converter, kAudioConverterEncodeBitRate, 4, NonNull::from(&mut bit_rate).cast()) },
            "set its bit rate",
        )?;
        let mut size = 4u32;
        check(
            unsafe {
                AudioConverterGetProperty(
                    converter,
                    kAudioConverterPropertyMaximumOutputPacketSize,
                    NonNull::from(&mut size),
                    NonNull::from(&mut this.max_packet).cast(),
                )
            },
            "size its packets",
        )?;
        let mut prime = AudioConverterPrimeInfo { leadingFrames: 0, trailingFrames: 0 };
        let mut size = std::mem::size_of::<AudioConverterPrimeInfo>() as u32;
        check(
            unsafe { AudioConverterGetProperty(converter, kAudioConverterPrimeInfo, NonNull::from(&mut size), NonNull::from(&mut prime).cast()) },
            "read its priming",
        )?;
        this.priming = prime.leadingFrames;
        this.max_packet = this.max_packet.max(1536);
        Ok(this)
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Frames the encoder puts before the music in its first packets.
    pub fn priming(&self) -> u32 {
        self.priming
    }
    /// Frames handed to [`Self::write`] so far.
    pub fn frames(&self) -> u64 {
        self.frames_in
    }
    /// Encode `frames`; each finished packet goes to `packet`.
    pub fn write(&mut self, frames: &[[f32; 2]], packet: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        self.frames_in += frames.len() as u64;
        self.input.frames.extend(frames.iter().flat_map(|f| [f[0], f[1]]));
        self.drain(packet)?;
        // What the converter took is dropped from the front now and then.
        if self.input.taken > 1 << 16 {
            let taken = self.input.taken;
            self.input.frames.drain(..taken * 2);
            self.input.taken = 0;
        }
        Ok(())
    }
    /// The last frames: the encoder flushes its final packets.
    pub fn finish(mut self, packet: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        self.input.ended = true;
        self.drain(packet)
    }
    fn drain(&mut self, packet: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        const PACKETS: usize = 16;
        let mut bytes = vec![0u8; self.max_packet as usize * PACKETS];
        let mut descriptions = [AudioStreamPacketDescription { mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: 0 }; PACKETS];
        loop {
            // Only whole packets' worth of input, until the end.
            let waiting = self.input.frames.len() / 2 - self.input.taken;
            if !self.input.ended && waiting < PACKET_FRAMES as usize * 2 {
                return Ok(());
            }
            let mut count = PACKETS as u32;
            let mut list = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer { mNumberChannels: 2, mDataByteSize: bytes.len() as u32, mData: bytes.as_mut_ptr() as *mut c_void }],
            };
            let status = unsafe {
                AudioConverterFillComplexBuffer(
                    self.converter,
                    Some(supply),
                    &mut *self.input as *mut Input as *mut c_void,
                    NonNull::from(&mut count),
                    NonNull::from(&mut list),
                    descriptions.as_mut_ptr(),
                )
            };
            if status != 0 && status != WAITING {
                return check(status, "encode the song");
            }
            for d in &descriptions[..count as usize] {
                let start = d.mStartOffset as usize;
                packet(&bytes[start..start + d.mDataByteSize as usize])?;
            }
            if count == 0 && (self.input.ended || status == WAITING) {
                return Ok(());
            }
        }
    }
}
impl Drop for AacEncoder {
    fn drop(&mut self) {
        if !self.converter.is_null() {
            unsafe { AudioConverterDispose(self.converter) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_audio_specific_config_is_stereo_lc_at_the_rate() {
        assert_eq!(audio_specific_config(48_000), Some([0x11, 0x90]));
        assert_eq!(audio_specific_config(44_100), Some([0x12, 0x10]));
        assert_eq!(audio_specific_config(12_345), None);
    }
    /// Every frame comes out as packets of 1024 (the music, the priming and
    /// the flush), each one AAC-sized, whatever the size of the writes.
    #[test]
    fn a_second_of_sound_encodes_to_whole_packets() {
        for rate in [44_100, 48_000] {
            let mut aac = AacEncoder::new(rate).unwrap();
            assert!((1024..=2112 * 2).contains(&aac.priming()), "priming {}", aac.priming());
            let tone: Vec<[f32; 2]> = (0..rate as usize)
                .map(|i| {
                    let x = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.3;
                    [x, -x]
                })
                .collect();
            let mut sizes = Vec::new();
            for chunk in tone.chunks(777) {
                aac.write(chunk, &mut |p| {
                    sizes.push(p.len());
                    Ok(())
                })
                .unwrap();
            }
            let priming = aac.priming();
            aac.finish(&mut |p| {
                sizes.push(p.len());
                Ok(())
            })
            .unwrap();
            let needed = (rate + priming).div_ceil(PACKET_FRAMES) as usize;
            assert!(sizes.len() >= needed && sizes.len() <= needed + 2, "{} packets for {needed}", sizes.len());
            assert!(sizes.iter().all(|s| (1..=1536).contains(s)));
            // At most 256 kbps (a pure tone takes far less).
            let total: usize = sizes.iter().sum();
            assert!((1_000..48_000).contains(&total), "{total} bytes");
        }
    }
    #[test]
    fn a_rate_aac_cannot_take_is_refused_in_words() {
        assert!(AacEncoder::new(96_000).err().unwrap().contains("48 kHz"));
    }
}
