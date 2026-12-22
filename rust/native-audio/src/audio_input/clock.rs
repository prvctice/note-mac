//! Clock anchors shared between device callbacks and ordinary threads.
//!
//! Callbacks publish "device frame N happened at host time T" through a
//! single-writer seqlock of atomics: writing is wait-free, reading retries a
//! bounded number of times and never blocks the writer.
use std::sync::atomic::{fence, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static EPOCH: OnceLock<Instant> = OnceLock::new();

/// Nanoseconds since a process-wide monotonic epoch. The first call fixes the
/// epoch; constructors in this module call it so callbacks only ever read an
/// initialized cell (an atomic load plus `Instant::now`).
pub fn mono_ns() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Device frame `frame` corresponds to host time `ns` nanoseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub frame: u64,
    pub ns: u64,
}

/// Host time (ns, fractional) of `frame` on a clock running at `rate` frames/s.
pub fn ns_at(anchor: Anchor, rate: f64, frame: f64) -> f64 {
    anchor.ns as f64 + (frame - anchor.frame as f64) * 1e9 / rate
}

/// Device frame (fractional) at host time `ns` on a clock running at `rate`.
pub fn frame_at(anchor: Anchor, rate: f64, ns: u64) -> f64 {
    let dt = ns as i128 - anchor.ns as i128;
    anchor.frame as f64 + dt as f64 * rate / 1e9
}

/// Single-writer seqlock over `N` u64 words. `seq == 0` means never written.
pub(crate) struct SeqCell<const N: usize> {
    seq: AtomicU64,
    words: [AtomicU64; N],
}

impl<const N: usize> SeqCell<N> {
    pub(crate) fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            words: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
    /// Wait-free. Only one thread may write at a time (the owning callback).
    pub(crate) fn write(&self, values: [u64; N]) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (word, value) in self.words.iter().zip(values) {
            word.store(value, Ordering::Relaxed);
        }
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }
    /// A consistent snapshot, or None if never written (or a writer kept
    /// interrupting for every bounded retry).
    pub(crate) fn read(&self) -> Option<[u64; N]> {
        for _ in 0..64 {
            let before = self.seq.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let values = std::array::from_fn(|i| self.words[i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == before {
                return Some(values);
            }
        }
        None
    }
}

/// The latest output-stream timing snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputAnchor {
    /// Output frame index of the callback's first frame.
    pub frame: u64,
    /// Device-clock time that frame is heard (`device::timing`).
    pub playback_ns: u64,
    /// The device clock read inside the callback: not a stamp the device
    /// gives the buffer, which lies in the future.
    pub callback_ns: u64,
    /// `mono_ns()` read beside it.
    pub mono_ns: u64,
    pub rate: u32,
}

impl OutputAnchor {
    /// Current host time estimated from a fresh `mono_ns()` reading.
    pub fn host_now_ns(&self, mono_now: u64) -> u64 {
        self.callback_ns
            .saturating_add(mono_now.saturating_sub(self.mono_ns))
    }
    /// The playback anchor: `frame` is heard at `playback_ns`.
    pub fn playback(&self) -> Anchor {
        Anchor {
            frame: self.frame,
            ns: self.playback_ns,
        }
    }
}

/// Seqlock holding the latest [`OutputAnchor`]; written by the output callback.
pub struct AnchorCell(SeqCell<5>);

impl Default for AnchorCell {
    fn default() -> Self {
        Self::new()
    }
}

impl AnchorCell {
    pub fn new() -> Self {
        mono_ns();
        Self(SeqCell::new())
    }
    /// Wait-free; callback-safe. Single writer.
    pub fn write(&self, frame: u64, playback_ns: u64, callback_ns: u64, mono_ns: u64, rate: u32) {
        self.0
            .write([frame, playback_ns, callback_ns, mono_ns, rate as u64]);
    }
    pub fn read(&self) -> Option<OutputAnchor> {
        self.0.read().map(
            |[frame, playback_ns, callback_ns, mono_ns, rate]| OutputAnchor {
                frame,
                playback_ns,
                callback_ns,
                mono_ns,
                rate: rate as u32,
            },
        )
    }
}

/// Streaming least-squares fit of frame = a + b·t over (frame, ns) pairs.
/// Welford-style centred updates, relative to the first point, keep a
/// multi-hour fit precise in f64.
#[derive(Clone, Debug, Default)]
pub struct RateEstimator {
    origin: Option<(u64, u64)>,
    count: f64,
    mean_t: f64,
    mean_x: f64,
    m2_t: f64,
    c_tx: f64,
    span_s: f64,
}

impl RateEstimator {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn push(&mut self, frame: u64, ns: u64) {
        let (f0, n0) = *self.origin.get_or_insert((frame, ns));
        let t = (ns as i128 - n0 as i128) as f64 * 1e-9;
        let x = (frame as i128 - f0 as i128) as f64;
        self.count += 1.0;
        let dt = t - self.mean_t;
        self.mean_t += dt / self.count;
        let dx = x - self.mean_x;
        self.mean_x += dx / self.count;
        self.m2_t += dt * (t - self.mean_t);
        self.c_tx += dt * (x - self.mean_x);
        self.span_s = self.span_s.max(t.abs());
    }
    /// The fitted slope once the points span at least one second of host time.
    pub fn frames_per_second(&self) -> Option<f64> {
        if self.count < 2.0 || self.span_s < 1.0 || self.m2_t <= 0.0 {
            return None;
        }
        Some(self.c_tx / self.m2_t)
    }
    pub fn points(&self) -> u64 {
        self.count as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};

    #[test]
    fn audio_input_seqlock_never_returns_a_torn_snapshot() {
        let cell = Arc::new(AnchorCell::new());
        assert!(cell.read().is_none(), "never written");
        let stop = Arc::new(AtomicBool::new(false));
        let writer = {
            let (cell, stop) = (cell.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut i = 1u64;
                while !stop.load(Ordering::Relaxed) {
                    // Every field derives from i so a torn read is detectable.
                    cell.write(i, i * 2, i * 3, i * 4, (i % 1000) as u32);
                    i += 1;
                }
                i
            })
        };
        let mut seen = 0;
        let deadline = Instant::now() + std::time::Duration::from_millis(150);
        while Instant::now() < deadline {
            if let Some(a) = cell.read() {
                let i = a.frame;
                assert_eq!(
                    (a.playback_ns, a.callback_ns, a.mono_ns, a.rate),
                    (i * 2, i * 3, i * 4, (i % 1000) as u32)
                );
                seen += 1;
            }
        }
        stop.store(true, Ordering::Relaxed);
        assert!(writer.join().unwrap() > 1);
        assert!(seen > 100);
        cell.write(7, 8, 1_000, 500, 48000);
        let a = cell.read().unwrap();
        assert_eq!(a.host_now_ns(800), 1_300);
        assert_eq!(a.host_now_ns(100), 1_000, "stale mono reading saturates");
        assert_eq!(a.playback(), Anchor { frame: 7, ns: 8 });
    }

    #[test]
    fn audio_input_rate_estimator_recovers_drifted_rate_from_jittery_timestamps() {
        let true_rate = 48000.0 * (1.0 + 50e-6);
        let mut est = RateEstimator::new();
        let mut seed = 0x1234_5678_u64;
        let base = 5_000_000_000_000u64; // Large host epoch: precision must hold.
        let mut frame = 1_000_000u64;
        assert!(est.frames_per_second().is_none());
        for _ in 0..(60 * 48000 / 256) {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let jitter = ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 1e6; // ±0.5 ms
            let ns = base as f64 + (frame - 1_000_000) as f64 / true_rate * 1e9 + jitter;
            est.push(frame, ns as u64);
            frame += 256;
        }
        let fit = est.frames_per_second().unwrap();
        let ppm = (fit / true_rate - 1.0) * 1e6;
        assert!(ppm.abs() < 2.0, "fit {fit} off by {ppm} ppm");
        est.reset();
        assert!(est.frames_per_second().is_none());
        assert_eq!(est.points(), 0);
    }

    #[test]
    fn audio_input_rate_estimator_needs_a_second_of_host_time() {
        let mut est = RateEstimator::new();
        for i in 0..100u64 {
            est.push(i * 480, i * 9_000_000); // 0.891 s span
        }
        assert!(est.frames_per_second().is_none());
        est.push(100 * 480, 100 * 10_000_000);
        assert!(est.frames_per_second().is_some());
    }

    #[test]
    fn audio_input_frame_and_ns_round_trip_with_signed_offsets() {
        let anchor = Anchor {
            frame: 96_000,
            ns: 2_000_000_000,
        };
        let rate = 48000.0 * (1.0 - 30e-6);
        for ns in [
            0u64,
            1_000_000_000,
            2_000_000_000,
            2_500_000_123,
            90_000_000_000,
        ] {
            let f = frame_at(anchor, rate, ns);
            let back = ns_at(anchor, rate, f);
            assert!((back - ns as f64).abs() < 1e-3, "{ns} -> {f} -> {back}");
        }
        assert!((frame_at(anchor, 48000.0, 1_000_000_000) - 48_000.0).abs() < 1e-9);
        assert!((ns_at(anchor, 48000.0, 0.0) - 0.0).abs() < 1e-6);
        assert!((ns_at(anchor, 48000.0, 96_048.0) - 2_001_000_000.0).abs() < 1e-6);
    }
}
