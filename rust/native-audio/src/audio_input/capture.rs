//! The input-callback side: one persistent processor converts device buffers
//! into timestamped blocks for the take writer and frames for the monitor.
//!
//! `InputProcessor::process` runs on the CPAL input callback: no allocation,
//! lock, I/O or panic. Everything is preallocated by [`input_rings`].
use super::clock::{mono_ns, SeqCell};
use rtrb::{Consumer, Producer, RingBuffer};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

pub const BLOCK_FRAMES: usize = 256;
/// Record ring capacity in blocks (~5.5 s at 48 kHz).
pub const RECORD_BLOCKS: usize = 1024;
/// Monitor ring capacity in frames (~680 ms at 48 kHz): room for the
/// largest Buffer step at 192 kHz (4096-frame callbacks on both sides).
pub const MONITOR_FRAMES: usize = 32768;
/// A sample at or above this magnitude is an over: -0.1 dBFS, the level
/// the track's clip latch uses.
pub const OVER_LEVEL: f32 = 0.988_553_1;
/// `InputShared::switch_first` with no pair change waiting.
pub const NO_SWITCH: u32 = u32::MAX;

/// The device channels (0-based) that become `[ch1, ch2]` when the track
/// asks for the pair starting at `first` on a `channels`-channel device.
/// A first channel the device does not have falls back to channel 1; a pair
/// that runs off the last channel is that channel twice (mono).
pub fn input_pair(first: u32, channels: u32) -> [u32; 2] {
    let first = if first < channels { first } else { 0 };
    let second = if first + 1 < channels {
        first + 1
    } else {
        first
    };
    [first, second]
}

#[derive(Clone, Copy)]
pub struct Block {
    /// Input frame index of the first frame since the processor was created.
    /// Counts every frame the device delivered, recording or not.
    pub index: u64,
    /// Host time the first frame was captured.
    pub capture_ns: u64,
    /// Low 32 bits of `InputShared::stream_generation` when captured, so a
    /// writer can see where one input stream ends and the next begins.
    pub stream: u32,
    pub frames: u16,
    /// `[ch1, ch2]` per frame: the device channels [`input_pair`] chose; a
    /// 1-channel device stores `[ch1, ch1]`.
    pub samples: [[f32; 2]; BLOCK_FRAMES],
}

impl Block {
    pub fn empty() -> Self {
        Self {
            index: 0,
            capture_ns: 0,
            stream: 0,
            frames: 0,
            samples: [[0.0; 2]; BLOCK_FRAMES],
        }
    }
    pub fn frames(&self) -> &[[f32; 2]] {
        &self.samples[..(self.frames as usize).min(BLOCK_FRAMES)]
    }
}

/// The latest input callback: input frame `index` (the first of `frames`)
/// was captured at host time `capture_ns` on a stream running at `rate`,
/// and delivered when the process clock read `mono_ns`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputAnchor {
    pub index: u64,
    pub capture_ns: u64,
    pub rate: u32,
    pub frames: u32,
    pub mono_ns: u64,
}

/// State shared between the input callback, the monitor and control. Atomics only.
pub struct InputShared {
    /// The recorder thread has a take open (its only writer: the recorder).
    /// Blocks go to the record ring while it has one, or while a Begin is
    /// on its way to it ([`InputShared::recording`]).
    pub takes_active: AtomicBool,
    /// Take starts the control thread has sent (its only writer).
    begins: AtomicU64,
    /// Take starts the recorder thread has answered (its only writer).
    begun: AtomicU64,
    /// Frames go to the monitor ring only while true.
    pub monitoring: AtomicBool,
    pub rate: AtomicU32,
    pub channels: AtomicU32,
    /// Bumped by `attach`; the monitor resampler resets when it changes.
    pub stream_generation: AtomicU64,
    /// Total frames seen (the next block's index).
    pub frames: AtomicU64,
    /// Frames lost because the record ring was full.
    pub dropped_frames: AtomicU64,
    /// Callbacks whose frames did not all fit in the monitor ring.
    pub monitor_overflows: AtomicU64,
    /// Device buffers rejected as malformed (no channels, ragged length).
    pub malformed_buffers: AtomicU64,
    /// Largest device buffer (frames) since the last attach; the monitor sizes
    /// its target fill from it.
    pub callback_frames: AtomicU32,
    pub xruns: AtomicU64,
    pub disconnected: AtomicBool,
    /// Per-channel max-hold peaks, f32 bits of a non-negative value.
    pub peak: [AtomicU32; 2],
    /// First device channel (0-based) of the pair that becomes `[ch1, ch2]`:
    /// 0 is inputs 1/2, 2 is inputs 3/4, 1 is inputs 2/3. Control writes it
    /// at any time; the input callback reads it once per buffer. It is kept
    /// across `attach`, and resolved against the device by [`input_pair`]
    /// (see [`InputShared::pair`] for the pair in use).
    pub first_channel: AtomicU32,
    /// A pair change waiting for its moment ([`InputShared::set_first_channel_at`]):
    /// the first channel it chooses ([`NO_SWITCH`]: none), from the frame
    /// captured at host time `switch_at` on.
    pub switch_first: AtomicU32,
    pub switch_at: AtomicU64,
    /// Overs since the processor was created: runs of consecutive frames
    /// with a sample of the chosen pair at or above [`OVER_LEVEL`]; a run
    /// counts once, also across buffers. Never reset: diff two reads.
    pub overs: AtomicU64,
    /// One past the input frame index (`Block::index` domain) of the last
    /// over's first frame; 0 before any over.
    pub last_over: AtomicU64,
    /// Each audio track's input gain ([`super::gain`]): the take writer
    /// and the monitor apply it; the raw input here never has it.
    pub gain: super::gain::GainTable<{ super::clips::TRACKS }>,
    anchor: SeqCell<5>,
}

impl InputShared {
    /// Blocks go to the record ring: a take is open, or one is starting.
    /// Each fact has one writer, so a take that finishes just as the next
    /// begins can never switch recording off under it (native-audio #4).
    pub fn recording(&self) -> bool {
        self.takes_active.load(Ordering::Acquire) || self.begin_pending()
    }
    /// A take start was sent and the recorder has not answered it yet.
    pub fn begin_pending(&self) -> bool {
        self.begins.load(Ordering::Acquire) > self.begun.load(Ordering::Acquire)
    }
    /// Control thread: a take start is on its way to the recorder.
    pub fn send_begin(&self) {
        self.begins.fetch_add(1, Ordering::AcqRel);
    }
    /// Control thread: the take start it announced never reached the
    /// recorder (the send failed), so nobody will answer it. Only the
    /// control thread writes `begins`, so this cannot undo another start.
    pub fn withdraw_begin(&self) {
        self.begins.fetch_sub(1, Ordering::AcqRel);
    }
    /// Recorder thread: it answered a take start (started or failed).
    pub fn answer_begin(&self) {
        self.begun.fetch_add(1, Ordering::AcqRel);
    }
    fn new() -> Self {
        mono_ns();
        Self {
            takes_active: AtomicBool::new(false),
            begins: AtomicU64::new(0),
            begun: AtomicU64::new(0),
            monitoring: AtomicBool::new(false),
            rate: AtomicU32::new(48000),
            channels: AtomicU32::new(2),
            stream_generation: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
            monitor_overflows: AtomicU64::new(0),
            malformed_buffers: AtomicU64::new(0),
            callback_frames: AtomicU32::new(0),
            xruns: AtomicU64::new(0),
            disconnected: AtomicBool::new(false),
            peak: [AtomicU32::new(0), AtomicU32::new(0)],
            first_channel: AtomicU32::new(0),
            switch_first: AtomicU32::new(NO_SWITCH),
            switch_at: AtomicU64::new(0),
            overs: AtomicU64::new(0),
            last_over: AtomicU64::new(0),
            gain: Default::default(),
            anchor: SeqCell::new(),
        }
    }
    /// Stream error callback: an overrun/underrun was reported.
    pub fn note_xrun(&self) {
        self.xruns.fetch_add(1, Ordering::Relaxed);
    }
    /// Stream error callback: the device went away.
    pub fn note_disconnected(&self) {
        self.disconnected.store(true, Ordering::Release);
    }
    /// Ordinary thread: read and reset the max-hold peaks.
    pub fn take_peaks(&self) -> [f32; 2] {
        [0, 1].map(|c| f32::from_bits(self.peak[c].swap(0, Ordering::AcqRel)))
    }
    pub fn anchor(&self) -> Option<InputAnchor> {
        self.anchor
            .read()
            .map(|[index, capture_ns, rate, frames, mono_ns]| InputAnchor {
                index,
                capture_ns,
                rate: rate as u32,
                frames: frames as u32,
                mono_ns,
            })
    }
    pub fn generation(&self) -> u64 {
        self.stream_generation.load(Ordering::Acquire)
    }
    /// Ordinary thread: choose the device channel pair starting at `first`
    /// (0-based). Takes effect from the next input buffer.
    pub fn set_first_channel(&self, first: u32) {
        self.switch_first.store(NO_SWITCH, Ordering::Release);
        self.first_channel.store(first, Ordering::Release);
    }
    /// Ordinary thread: choose the pair starting at `first` from the frame
    /// captured at host time `capture_ns` on (a take that begins while an
    /// earlier one on another pair is still being written: each keeps its
    /// own pair up to the frame where one ends and the next begins).
    pub fn set_first_channel_at(&self, first: u32, capture_ns: u64) {
        self.switch_at.store(capture_ns, Ordering::Release);
        self.switch_first.store(first, Ordering::Release);
    }
    /// The device channels (0-based) in use as `[ch1, ch2]` on the current
    /// stream.
    pub fn pair(&self) -> [u32; 2] {
        input_pair(
            self.first_channel.load(Ordering::Acquire),
            self.channels.load(Ordering::Acquire),
        )
    }
}

/// Owns both ring producers. Lent to one input stream at a time.
pub struct InputProcessor {
    record: Producer<Block>,
    monitor: Producer<[f32; 2]>,
    shared: Arc<InputShared>,
    block: Block,
    index: u64,
    rate: u32,
    stream: u32,
    /// The last frame processed was an over (a run continues across buffers).
    in_over: bool,
}

pub struct RecordConsumer(Consumer<Block>);
pub struct MonitorConsumer(Consumer<[f32; 2]>);

impl RecordConsumer {
    pub fn pop(&mut self) -> Option<Block> {
        self.0.pop().ok()
    }
    pub fn len(&self) -> usize {
        self.0.slots()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl MonitorConsumer {
    pub fn pop(&mut self) -> Option<[f32; 2]> {
        self.0.pop().ok()
    }
    pub fn len(&self) -> usize {
        self.0.slots()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Discard up to `frames` frames; returns how many were discarded.
    pub fn skip(&mut self, frames: usize) -> usize {
        let n = frames.min(self.0.slots());
        if let Ok(chunk) = self.0.read_chunk(n) {
            chunk.commit_all();
        }
        n
    }
}

/// Creates the persistent processor and its rings (ordinary thread).
pub fn input_rings() -> (
    InputProcessor,
    RecordConsumer,
    MonitorConsumer,
    Arc<InputShared>,
) {
    let (record, record_rx) = RingBuffer::new(RECORD_BLOCKS);
    let (monitor, monitor_rx) = RingBuffer::new(MONITOR_FRAMES);
    let shared = Arc::new(InputShared::new());
    (
        InputProcessor {
            record,
            monitor,
            shared: shared.clone(),
            block: Block::empty(),
            index: 0,
            rate: 48000,
            stream: 0,
            in_over: false,
        },
        RecordConsumer(record_rx),
        MonitorConsumer(monitor_rx),
        shared,
    )
}

#[inline]
fn clean(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

impl InputProcessor {
    /// Control thread, before lending to a new stream.
    pub fn attach(&mut self, rate: u32, channels: usize) {
        self.rate = rate.max(1);
        let s = &self.shared;
        s.rate.store(self.rate, Ordering::Release);
        s.channels.store(channels as u32, Ordering::Release);
        s.callback_frames.store(0, Ordering::Release);
        s.disconnected.store(false, Ordering::Release);
        let generation = s.stream_generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.stream = generation as u32;
        self.in_over = false;
    }

    pub fn shared(&self) -> &Arc<InputShared> {
        &self.shared
    }

    /// Tests: free blocks in the record ring, so a simulation that runs
    /// faster than real time can give the take writer the time a real
    /// device clock would.
    #[cfg(test)]
    pub fn record_room(&self) -> usize {
        self.record.slots()
    }

    /// Input callback. `data` is interleaved with `channels` channels; the
    /// first frame was captured at host time `capture_ns`.
    pub fn process<T>(&mut self, data: &[T], channels: usize, capture_ns: u64)
    where
        T: cpal::Sample,
        f32: cpal::FromSample<T>,
    {
        self.process_at(data, channels, capture_ns, mono_ns());
    }

    /// `process` with an explicit delivery-time `mono_ns()` reading, for
    /// simulations that run faster than real time.
    pub fn process_at<T>(&mut self, data: &[T], channels: usize, capture_ns: u64, mono_now: u64)
    where
        T: cpal::Sample,
        f32: cpal::FromSample<T>,
    {
        let shared = &*self.shared;
        if channels == 0 || !data.len().is_multiple_of(channels) {
            shared.malformed_buffers.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let total = data.len() / channels;
        if total == 0 {
            return;
        }
        shared
            .callback_frames
            .fetch_max(total.min(u32::MAX as usize) as u32, Ordering::Relaxed);
        // Published before the pushes: a reader that sees the new frames in
        // the ring between two equal anchor reads also sees this anchor.
        shared.anchor.write([
            self.index,
            capture_ns,
            self.rate as u64,
            total.min(u32::MAX as usize) as u64,
            mono_now,
        ]);
        let recording = shared.recording();
        let monitoring = shared.monitoring.load(Ordering::Acquire);
        let device_channels = channels.min(u32::MAX as usize) as u32;
        let [mut a, mut b] = input_pair(
            shared.first_channel.load(Ordering::Acquire),
            device_channels,
        )
        .map(|c| c as usize);
        // A pair change scheduled for a capture time: the buffer frame it
        // falls on (frame 0 once that time has passed).
        let switch = shared.switch_first.load(Ordering::Acquire);
        let switch_frame = if switch == NO_SWITCH {
            u64::MAX
        } else {
            let at = shared.switch_at.load(Ordering::Acquire);
            let ns = at.saturating_sub(capture_ns) as f64;
            (ns * self.rate as f64 / 1e9).round() as u64
        };
        let mut peak = [0.0f32; 2];
        let mut overflowed = false;
        let (mut overs, mut last_over) = (0u64, None);
        for (chunk_no, chunk) in data.chunks(BLOCK_FRAMES * channels).enumerate() {
            let frames = chunk.len() / channels;
            let offset = (chunk_no * BLOCK_FRAMES) as u64;
            let block = &mut self.block;
            block.index = self.index;
            block.capture_ns = capture_ns.saturating_add(offset * 1_000_000_000 / self.rate as u64);
            block.stream = self.stream;
            block.frames = frames as u16;
            for (k, (out, frame)) in block
                .samples
                .iter_mut()
                .zip(chunk.chunks_exact(channels))
                .enumerate()
            {
                if offset + k as u64 == switch_frame {
                    [a, b] = input_pair(switch, device_channels).map(|c| c as usize);
                    shared.first_channel.store(switch, Ordering::Release);
                    let _ = shared.switch_first.compare_exchange(
                        switch,
                        NO_SWITCH,
                        Ordering::AcqRel,
                        Ordering::Relaxed,
                    );
                }
                let left = clean(frame[a].to_sample::<f32>());
                let right = clean(frame[b].to_sample::<f32>());
                *out = [left, right];
                peak[0] = peak[0].max(left.abs());
                peak[1] = peak[1].max(right.abs());
                let over = left.abs() >= OVER_LEVEL || right.abs() >= OVER_LEVEL;
                if over && !self.in_over {
                    overs += 1;
                    last_over = Some(self.index + k as u64);
                }
                self.in_over = over;
            }
            if monitoring {
                for frame in &block.samples[..frames] {
                    if self.monitor.push(*frame).is_err() {
                        overflowed = true;
                        break;
                    }
                }
            }
            if recording && self.record.push(*block).is_err() {
                shared
                    .dropped_frames
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
            self.index += frames as u64;
        }
        if overflowed {
            shared.monitor_overflows.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(index) = last_over {
            shared.last_over.store(index + 1, Ordering::Relaxed);
            shared.overs.fetch_add(overs, Ordering::Release);
        }
        // Non-negative finite f32 bits order like the values they encode.
        for (meter, value) in shared.peak.iter().zip(peak) {
            meter.fetch_max(value.to_bits(), Ordering::Relaxed);
        }
        shared.frames.store(self.index, Ordering::Release);
    }
}

/// A stream borrows the processor; dropping the callback returns it.
pub struct InputLease {
    processor: Option<InputProcessor>,
    returned: Producer<InputProcessor>,
}
pub struct InputReturned(Consumer<InputProcessor>);

pub fn lend(processor: InputProcessor) -> (InputLease, InputReturned) {
    let (returned, receiver) = RingBuffer::new(1);
    (
        InputLease {
            processor: Some(processor),
            returned,
        },
        InputReturned(receiver),
    )
}

impl Deref for InputLease {
    type Target = InputProcessor;
    fn deref(&self) -> &InputProcessor {
        // Only Drop takes this value; no caller can empty a live lease.
        self.processor.as_ref().unwrap()
    }
}
impl DerefMut for InputLease {
    fn deref_mut(&mut self) -> &mut InputProcessor {
        self.processor.as_mut().unwrap()
    }
}
impl Drop for InputLease {
    fn drop(&mut self) {
        if let Some(processor) = self.processor.take() {
            // Private single-slot ring with exactly one push: cannot be full.
            let _ = self.returned.push(processor);
        }
    }
}
impl InputReturned {
    pub fn take(&mut self) -> Option<InputProcessor> {
        self.0.pop().ok()
    }
    /// Ordinary thread: waits up to 500 ms for the stream to drop its callback.
    pub fn reclaim(&mut self) -> Result<InputProcessor, String> {
        self.reclaim_within(std::time::Duration::from_millis(500))
    }
    /// Ordinary thread: waits up to `wait` for the stream to drop its callback.
    pub fn reclaim_within(&mut self, wait: std::time::Duration) -> Result<InputProcessor, String> {
        let deadline = std::time::Instant::now() + wait;
        loop {
            if let Some(processor) = self.take() {
                return Ok(processor);
            }
            if self.0.is_abandoned() || std::time::Instant::now() >= deadline {
                return Err("The input stream did not return its processor.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(frames: usize, start: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| [(start + i) as f32 * 1e-4, -((start + i) as f32) * 1e-4])
            .collect()
    }

    #[test]
    fn audio_input_stereo_buffers_split_into_timestamped_blocks() {
        let (mut p, mut rec, _mon, shared) = input_rings();
        p.attach(48000, 2);
        shared.takes_active.store(true, Ordering::Release);
        p.process(&stereo(600, 0), 2, 1_000_000);
        p.process(
            &stereo(100, 600),
            2,
            1_000_000 + 600 * 1_000_000_000 / 48000,
        );
        let blocks: Vec<Block> = std::iter::from_fn(|| rec.pop()).collect();
        let sizes: Vec<u16> = blocks.iter().map(|b| b.frames).collect();
        assert_eq!(sizes, [256, 256, 88, 100]);
        let mut next = 0u64;
        for b in &blocks {
            assert_eq!(b.index, next, "index continuity");
            assert_eq!(b.capture_ns, 1_000_000 + b.index * 1_000_000_000 / 48000);
            assert_eq!(b.stream, 1);
            for (k, f) in b.frames().iter().enumerate() {
                let i = (b.index as usize + k) as f32 * 1e-4;
                assert_eq!(*f, [i, -i]);
            }
            next += b.frames as u64;
        }
        assert_eq!(shared.frames.load(Ordering::Acquire), 700);
        let anchor = shared.anchor().unwrap();
        assert_eq!(
            (anchor.index, anchor.rate, anchor.frames),
            (600, 48000, 100)
        );
        assert_eq!(shared.callback_frames.load(Ordering::Acquire), 600);
        let peaks = shared.take_peaks();
        assert_eq!(peaks, [699e-4, 699e-4]);
        assert_eq!(shared.take_peaks(), [0.0, 0.0], "take resets");
    }

    #[test]
    fn audio_input_mono_and_integer_devices_fill_both_sides() {
        let (mut p, mut rec, mut mon, shared) = input_rings();
        p.attach(44100, 1);
        shared.takes_active.store(true, Ordering::Release);
        shared.monitoring.store(true, Ordering::Release);
        p.process(&[i16::MIN, 0, 16384], 1, 5);
        let b = rec.pop().unwrap();
        assert_eq!(b.frames(), &[[-1.0, -1.0], [0.0, 0.0], [0.5, 0.5]]);
        assert_eq!(mon.len(), 3);
        assert_eq!(mon.pop(), Some([-1.0, -1.0]));
        // Four-channel device: the first two channels are kept.
        p.process(&[0.1f32, 0.2, 0.3, 0.4], 4, 10);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.1, 0.2]]);
        assert_eq!(shared.take_peaks(), [1.0, 1.0]);
    }

    #[test]
    fn audio_input_bad_buffers_are_sanitized_or_ignored() {
        let (mut p, mut rec, _mon, shared) = input_rings();
        p.attach(48000, 2);
        shared.takes_active.store(true, Ordering::Release);
        p.process(&[f32::NAN, f32::INFINITY, 0.5, f32::NEG_INFINITY], 2, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.0, 0.0], [0.5, 0.0]]);
        p.process(&[0.1f32, 0.2, 0.3], 2, 0);
        p.process(&[0.1f32, 0.2], 0, 0);
        p.process::<f32>(&[], 2, 0);
        assert!(rec.pop().is_none());
        assert_eq!(shared.malformed_buffers.load(Ordering::Relaxed), 2);
        assert_eq!(shared.frames.load(Ordering::Relaxed), 2);
        assert_eq!(shared.take_peaks(), [0.5, 0.0]);
    }

    #[test]
    fn audio_input_full_rings_count_drops_and_keep_the_index_moving() {
        let (mut p, mut rec, _mon, shared) = input_rings();
        p.attach(48000, 2);
        shared.takes_active.store(true, Ordering::Release);
        shared.monitoring.store(true, Ordering::Release);
        let buf = stereo(BLOCK_FRAMES, 0);
        for _ in 0..RECORD_BLOCKS + 3 {
            p.process(&buf, 2, 0);
        }
        assert_eq!(
            shared.dropped_frames.load(Ordering::Relaxed),
            3 * BLOCK_FRAMES as u64
        );
        assert!(shared.monitor_overflows.load(Ordering::Relaxed) > 0);
        assert_eq!(rec.len(), RECORD_BLOCKS);
        for _ in 0..RECORD_BLOCKS {
            rec.pop();
        }
        p.process(&buf, 2, 0);
        let b = rec.pop().unwrap();
        assert_eq!(
            b.index,
            ((RECORD_BLOCKS + 3) * BLOCK_FRAMES) as u64,
            "gap visible"
        );
        // Not recording: nothing reaches the ring, the index still counts.
        shared.takes_active.store(false, Ordering::Release);
        p.process(&buf, 2, 0);
        assert!(rec.pop().is_none());
        assert_eq!(
            shared.frames.load(Ordering::Relaxed),
            ((RECORD_BLOCKS + 5) * BLOCK_FRAMES) as u64
        );
    }

    #[test]
    fn audio_input_any_channel_pair_becomes_the_track_input() {
        assert_eq!(input_pair(0, 2), [0, 1]);
        assert_eq!(input_pair(0, 1), [0, 0]);
        assert_eq!(input_pair(2, 8), [2, 3]);
        assert_eq!(input_pair(1, 8), [1, 2]);
        assert_eq!(input_pair(7, 8), [7, 7], "the last channel is mono");
        assert_eq!(input_pair(8, 8), [0, 1], "a missing channel falls back");
        assert_eq!(input_pair(3, 0), [0, 0]);
        let (mut p, mut rec, mut mon, shared) = input_rings();
        p.attach(48000, 4);
        shared.takes_active.store(true, Ordering::Release);
        shared.monitoring.store(true, Ordering::Release);
        let quad = [0.1f32, 0.2, 0.3, 0.4, -0.1, -0.2, -0.3, -0.4];
        p.process(&quad, 4, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.1, 0.2], [-0.1, -0.2]]);
        assert_eq!(shared.pair(), [0, 1]);
        // Inputs 3/4, from the next buffer, to the record ring and the monitor.
        shared.set_first_channel(2);
        assert_eq!(shared.pair(), [2, 3]);
        mon.skip(MONITOR_FRAMES);
        p.process(&quad, 4, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.3, 0.4], [-0.3, -0.4]]);
        assert_eq!(mon.pop(), Some([0.3, 0.4]));
        assert_eq!(shared.take_peaks(), [0.3, 0.4]);
        // Input 4 alone: mono on both sides.
        shared.set_first_channel(3);
        p.process(&quad, 4, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.4, 0.4], [-0.4, -0.4]]);
        // A stereo device without input 4: inputs 1/2, and the choice is kept.
        p.attach(48000, 2);
        assert_eq!(shared.pair(), [0, 1]);
        p.process(&[0.5f32, 0.6], 2, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.5, 0.6]]);
        assert_eq!(shared.first_channel.load(Ordering::Acquire), 3);
        p.attach(48000, 4);
        assert_eq!(shared.pair(), [3, 3]);
        // Integer devices too.
        shared.set_first_channel(1);
        p.process(&[0i16, 16384, -16384, 0], 4, 0);
        assert_eq!(rec.pop().unwrap().frames(), &[[0.5, -0.5]]);
    }

    #[test]
    fn audio_input_a_pair_change_can_wait_for_its_capture_frame() {
        let (mut p, mut rec, _mon, shared) = input_rings();
        p.attach(48000, 4);
        shared.takes_active.store(true, Ordering::Release);
        // Inputs 3/4 from the frame captured 1 ms (48 frames) into the
        // second buffer; the first buffer keeps inputs 1/2.
        let buffer: Vec<f32> = (0..96).flat_map(|_| [0.1f32, 0.2, 0.3, 0.4]).collect();
        let ms = 1_000_000u64;
        let start = 1_000 * ms;
        shared.set_first_channel_at(2, start + 3 * ms);
        p.process(&buffer, 4, start);
        assert!(rec.pop().unwrap().frames().iter().all(|f| *f == [0.1, 0.2]));
        assert_eq!(shared.pair(), [0, 1], "not yet");
        p.process(&buffer, 4, start + 2 * ms);
        let frames = rec.pop().unwrap();
        assert!(frames.frames()[..48].iter().all(|f| *f == [0.1, 0.2]));
        assert!(frames.frames()[48..].iter().all(|f| *f == [0.3, 0.4]));
        assert_eq!(shared.pair(), [2, 3], "it applied, once");
        assert_eq!(shared.switch_first.load(Ordering::Acquire), NO_SWITCH);
        // A time already past applies from the next buffer's first frame;
        // an immediate choice cancels one still waiting.
        shared.set_first_channel_at(0, 0);
        p.process(&buffer, 4, start + 4 * ms);
        assert!(rec.pop().unwrap().frames().iter().all(|f| *f == [0.1, 0.2]));
        shared.set_first_channel_at(2, start + 100 * ms);
        shared.set_first_channel(3);
        p.process(&buffer, 4, start + 100 * ms);
        assert!(rec.pop().unwrap().frames().iter().all(|f| *f == [0.4, 0.4]));
    }

    #[test]
    fn audio_input_overs_count_runs_of_clipped_frames_once() {
        let (mut p, _rec, _mon, shared) = input_rings();
        p.attach(48000, 2);
        let overs = || shared.overs.load(Ordering::Acquire);
        // -0.2 dBFS is not an over; -0.1 dBFS and full scale are.
        p.process(&[0.977f32, -0.977, 0.5, 0.5], 2, 0);
        assert_eq!(overs(), 0);
        assert_eq!(shared.last_over.load(Ordering::Acquire), 0);
        p.process(&[0.2f32, 0.2, OVER_LEVEL, 0.0, 0.1, -1.0, 0.0, 0.0], 2, 0);
        assert_eq!(overs(), 1, "two clipped frames in a row are one over");
        assert_eq!(shared.last_over.load(Ordering::Acquire), 2 + 1 + 1);
        // A run that crosses a buffer boundary still counts once.
        p.process(&[1.0f32, 0.0], 2, 0);
        p.process(&[0.0f32, 1.5, 0.0, 0.0], 2, 0);
        assert_eq!(overs(), 2);
        assert_eq!(
            shared.last_over.load(Ordering::Acquire),
            6 + 1,
            "the run began at frame 6"
        );
        // Two separate clipped frames are two overs.
        p.process(&[1.0f32, 1.0, 0.0, 0.0, -1.0, 0.0], 2, 0);
        assert_eq!(overs(), 4);
        // Only the chosen pair counts.
        p.attach(48000, 4);
        p.process(&[0.0f32, 0.0, 1.0, 1.0], 4, 0);
        assert_eq!(overs(), 4);
        shared.set_first_channel(2);
        p.process(&[0.0f32, 0.0, 1.0, 1.0], 4, 0);
        assert_eq!(overs(), 5);
        // Mono and integer devices: i16::MIN is full scale; a non-finite
        // sample is silence, not an over.
        p.attach(44100, 1);
        p.process(&[0i16, i16::MIN], 1, 0);
        p.process(&[f32::INFINITY], 1, 0);
        assert_eq!(overs(), 6);
    }

    #[test]
    fn audio_input_lease_returns_the_same_processor_on_drop() {
        let (mut p, _rec, _mon, shared) = input_rings();
        p.attach(48000, 2);
        let (mut lease, mut returned) = lend(p);
        lease.process(&[0.25f32, 0.25], 2, 0);
        assert!(returned.take().is_none(), "live stream owns it");
        let callback = move || drop(lease);
        callback();
        let mut p = returned.reclaim().unwrap();
        assert!(returned.take().is_none(), "returns exactly once");
        assert_eq!(shared.frames.load(Ordering::Relaxed), 1);
        shared.note_disconnected();
        p.attach(44100, 1);
        assert_eq!(shared.generation(), 2);
        assert!(
            !shared.disconnected.load(Ordering::Acquire),
            "attach clears"
        );
        assert_eq!(shared.rate.load(Ordering::Acquire), 44100);
        shared.note_xrun();
        assert_eq!(shared.xruns.load(Ordering::Relaxed), 1);
        let (lease, mut returned) = lend(p);
        drop(lease);
        assert!(returned.reclaim().is_ok());
    }
}
