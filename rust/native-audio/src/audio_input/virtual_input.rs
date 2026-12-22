//! A file-fed stand-in for a microphone. It drives the real
//! `InputProcessor::process` with truthful capture times, so every test and QA
//! run exercises the same path as a device, without opening one.
use super::capture::{InputLease, InputProcessor};
use super::wav::WavData;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualOptions {
    /// Delay from capturing a block's last frame to its callback.
    pub latency_ns: u64,
    /// Device clock error: the actual sample period is (1 + ppm·1e-6)/rate.
    pub ppm: f64,
    /// Frames per callback.
    pub block: usize,
}

impl Default for VirtualOptions {
    fn default() -> Self {
        Self {
            latency_ns: 0,
            ppm: 0.0,
            block: 256,
        }
    }
}

pub struct VirtualInput {
    wav: WavData,
    channels: usize,
    latency_ns: f64,
    period_ns: f64,
    block: usize,
    cue_ns: Option<u64>,
    /// Host time of device frame 0: the first pull.
    t0: Option<f64>,
    /// Device frame where file frame 0 sounds.
    cue_frame: i64,
    next: u64,
    scratch: Vec<f32>,
    /// Tests: the capture time a device's own stamps give for a true one.
    #[cfg(test)]
    pub(crate) stamp: Option<Box<dyn Fn(u64) -> u64 + Send>>,
}

impl VirtualInput {
    pub fn new(wav: WavData, options: VirtualOptions) -> Result<Self, String> {
        let channels = wav.channels as usize;
        if !(1..=8).contains(&channels) || wav.rate == 0 {
            return Err("A virtual input needs 1 to 8 channels and a sample rate.".into());
        }
        if wav.samples.len() < wav.frames * channels {
            return Err("Virtual input samples are shorter than their frame count.".into());
        }
        if !options.ppm.is_finite() || options.ppm.abs() >= 1e5 {
            return Err("Virtual input clock error is out of range.".into());
        }
        let block = options.block.clamp(1, 8192);
        Ok(Self {
            period_ns: (1.0 + options.ppm * 1e-6) * 1e9 / wav.rate as f64,
            latency_ns: options.latency_ns as f64,
            channels,
            block,
            cue_ns: None,
            t0: None,
            cue_frame: 0,
            next: 0,
            scratch: vec![0.0; block * channels],
            #[cfg(test)]
            stamp: None,
            wav,
        })
    }

    /// Nominal device rate; attach the processor with this and `channels`.
    pub fn rate(&self) -> u32 {
        self.wav.rate
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn frames_delivered(&self) -> u64 {
        self.next
    }

    /// File frame 0 sounds at host time `start_ns` (silence before and after).
    pub fn cue(&mut self, start_ns: u64) {
        self.cue_ns = Some(start_ns);
        if let Some(t0) = self.t0 {
            self.resolve_cue(t0);
        }
    }

    fn resolve_cue(&mut self, t0: f64) {
        if let Some(start) = self.cue_ns {
            self.cue_frame = ((start as f64 - t0) / self.period_ns).round() as i64;
        }
    }

    /// Delivers every block whose callback time (capture of its last frame
    /// plus latency) is at or before `host_ns`.
    pub fn pull_until(&mut self, host_ns: u64, processor: &mut InputProcessor) {
        let t0 = match self.t0 {
            Some(t0) => t0,
            None => {
                let t0 = host_ns as f64;
                self.t0 = Some(t0);
                self.resolve_cue(t0);
                t0
            }
        };
        let (block, channels) = (self.block, self.channels);
        loop {
            let last = (self.next + block as u64 - 1) as f64;
            if t0 + last * self.period_ns + self.latency_ns > host_ns as f64 {
                return;
            }
            for (n, frame) in self.scratch.chunks_exact_mut(channels).enumerate() {
                let k = (self.next + n as u64) as i64 - self.cue_frame;
                if k >= 0 && (k as usize) < self.wav.frames {
                    let at = k as usize * channels;
                    frame.copy_from_slice(&self.wav.samples[at..at + channels]);
                } else {
                    frame.fill(0.0);
                }
            }
            let capture_ns = (t0 + self.next as f64 * self.period_ns).round() as u64;
            #[cfg(test)]
            let capture_ns = self.stamp.as_ref().map_or(capture_ns, |stamp| stamp(capture_ns));
            processor.process(&self.scratch, channels, capture_ns);
            self.next += block as u64;
        }
    }
}

/// A running virtual device; stopping or dropping it joins the thread and
/// drops the lease, returning the processor.
pub struct VirtualHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<VirtualInput>>,
}

impl VirtualHandle {
    /// Joins the thread; returns the source (with its position) if it ran.
    pub fn stop(mut self) -> Option<VirtualInput> {
        self.join()
    }
    fn join(&mut self) -> Option<VirtualInput> {
        self.stop.store(true, Ordering::Release);
        self.thread.take().and_then(|t| t.join().ok())
    }
}

impl Drop for VirtualHandle {
    fn drop(&mut self) {
        self.join();
    }
}

/// Runs `source` on a `note-virtual-input` thread, pulling up to `clock()`
/// (current host ns, None while unknown) every ~2 ms.
pub fn spawn_virtual_input(
    mut source: VirtualInput,
    mut lease: InputLease,
    clock: impl Fn() -> Option<u64> + Send + 'static,
) -> Result<VirtualHandle, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("note-virtual-input".into())
        .spawn(move || {
            while !flag.load(Ordering::Acquire) {
                if let Some(now) = clock() {
                    source.pull_until(now, &mut lease);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(lease);
            source
        })
        .map_err(|e| format!("Start virtual input: {e}"))?;
    Ok(VirtualHandle {
        stop,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::super::capture::{input_rings, lend, Block};
    use super::super::clock::{mono_ns, RateEstimator};
    use super::*;

    fn click_file(frames: usize, at: usize) -> WavData {
        let mut samples = vec![0.0f32; frames];
        samples[at] = 1.0;
        WavData {
            rate: 48000,
            channels: 1,
            frames,
            samples,
        }
    }

    /// Steps a cued source in 1 ms pulls and returns the click's capture time.
    fn click_capture(ppm: f64) -> (f64, Vec<Block>) {
        let (mut p, mut rec, _mon, shared) = input_rings();
        let mut source = VirtualInput::new(
            click_file(9600, 4800),
            VirtualOptions {
                latency_ns: 12_000_000,
                ppm,
                block: 256,
            },
        )
        .unwrap();
        p.attach(source.rate(), source.channels());
        shared.takes_active.store(true, Ordering::Release);
        let t0 = 1_000_000_000u64;
        let start = t0 + 37_123_457;
        source.pull_until(t0, &mut p);
        source.cue(start);
        let period = (1.0 + ppm * 1e-6) * 1e9 / 48000.0;
        let mut blocks = Vec::new();
        let mut host = t0;
        while host < start + 1_200_000_000 {
            host += 1_000_000;
            source.pull_until(host, &mut p);
            // Nothing is delivered before its callback time.
            let expected = (((host - t0) as f64 - 12e6) / period + 1.0) / 256.0;
            assert_eq!(
                source.frames_delivered(),
                expected.floor().max(0.0) as u64 * 256
            );
            while let Some(b) = rec.pop() {
                let last = b.capture_ns as f64 + 255.0 * period;
                assert!(last + 12e6 <= host as f64 + 1.0);
                blocks.push(b);
            }
        }
        let mut click = None;
        for b in &blocks {
            for (k, f) in b.frames().iter().enumerate() {
                if f[0] == 1.0 {
                    assert_eq!(f[1], 1.0, "mono feeds both sides");
                    click = Some(b.capture_ns as f64 + k as f64 * 1e9 / 48000.0 - start as f64);
                }
            }
        }
        (click.expect("click captured"), blocks)
    }

    #[test]
    fn audio_input_virtual_click_is_captured_at_its_cued_time() {
        let (offset, blocks) = click_capture(0.0);
        let sample = 1e9 / 48000.0;
        assert!(
            (offset - 100e6).abs() <= sample,
            "click at {offset} ns after the cue"
        );
        let mut next = 0;
        for b in &blocks {
            assert_eq!(b.index, next);
            next += b.frames as u64;
        }
    }

    #[test]
    fn audio_input_virtual_clock_error_shows_in_capture_times() {
        let (offset, blocks) = click_capture(200.0);
        // 4800 slow samples take 100 ms · (1 + 200e-6).
        let expected = 100e6 * (1.0 + 200e-6);
        assert!(
            (offset - expected).abs() <= 1e9 / 48000.0,
            "{offset} vs {expected}"
        );
        let mut est = RateEstimator::new();
        for b in &blocks {
            est.push(b.index, b.capture_ns);
        }
        let rate = est.frames_per_second().unwrap();
        let want = 48000.0 / (1.0 + 200e-6);
        assert!((rate / want - 1.0).abs() < 1e-6, "{rate} vs {want}");
    }

    #[test]
    fn audio_input_virtual_uncued_source_starts_at_its_first_pull() {
        let (mut p, mut rec, _mon, shared) = input_rings();
        let mut source = VirtualInput::new(click_file(1000, 0), VirtualOptions::default()).unwrap();
        p.attach(48000, 1);
        shared.takes_active.store(true, Ordering::Release);
        source.pull_until(5_000, &mut p);
        source.pull_until(5_000 + 1_000_000_000, &mut p);
        let first = rec.pop().unwrap();
        assert_eq!(first.capture_ns, 5_000);
        assert_eq!(first.samples[0], [1.0, 1.0]);
        let rest: Vec<Block> = std::iter::from_fn(|| rec.pop()).collect();
        assert!(rest
            .iter()
            .all(|b| b.frames().iter().all(|f| *f == [0.0, 0.0])));
        assert!(VirtualInput::new(
            WavData {
                rate: 0,
                channels: 1,
                frames: 0,
                samples: vec![]
            },
            VirtualOptions::default()
        )
        .is_err());
    }

    #[test]
    fn audio_input_virtual_thread_returns_the_processor_when_stopped() {
        let (mut p, _rec, _mon, shared) = input_rings();
        let source = VirtualInput::new(click_file(48000, 10), VirtualOptions::default()).unwrap();
        p.attach(48000, 1);
        let (lease, mut returned) = lend(p);
        let handle = spawn_virtual_input(source, lease, || Some(mono_ns())).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let source = handle.stop().unwrap();
        assert!(source.frames_delivered() > 0);
        assert_eq!(
            shared.frames.load(Ordering::Acquire),
            source.frames_delivered()
        );
        assert!(returned.reclaim().is_ok());
    }
}
