//! Link Audio publishing lives on its own consumer. Never acquire a sink
//! buffer or call the SDK on NOTE's device callback. No microphone capture,
//! SDK subscription or audio device creation here.
use super::sdk::{AblLink, Sink};
use note_native_audio::{audio_input::mono_ns, audio_send::AudioTap};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::{thread, time::Duration};

#[derive(Default)]
struct Counters {
    stop: AtomicBool,
    frames: AtomicU64,
    dropped: AtomicU64,
    last_ns: AtomicU64,
    /// The bar the blocks are stamped in (an f64's bits).
    quantum: AtomicU64,
}

pub(super) struct SendMix {
    stats: Arc<Counters>,
}

// Translate the timestamp of the first audible sample, not the time the
// sender woke up. Discard stale audio on stalls and discontinuous clocks.
fn timestamp(at_ns: u64, now_ns: u64, clock_us: i64) -> Option<i64> {
    let age = i128::from(now_ns) - i128::from(at_ns);
    if !(-500_000_000..=50_000_000).contains(&age) {
        return None;
    }
    clock_us.checked_sub((age / 1000) as i64)
}

impl SendMix {
    pub(super) fn start(
        sdk: Arc<AblLink>,
        mut tap: AudioTap,
        quantum: f64,
    ) -> Result<Self, String> {
        let stats = Arc::new(Counters::default());
        stats.quantum.store(quantum.to_bits(), Ordering::Relaxed);
        let channel = Self {
            stats: stats.clone(),
        };
        // Once opted in, keep the discovery socket for this Link session.
        // Cycling that socket while staying in the same timing session can
        // leave the SDK's peer handlers addressing an expired endpoint.
        // The lifetime of the sink itself is the sharing switch.
        sdk.enable_audio(true);
        thread::Builder::new()
            .name("note-send-mix".into())
            .spawn(move || {
                let Some(mut sink) = Sink::new(&sdk, &stats.stop) else {
                    return;
                };
                let mut expired = 0_u64;
                while !stats.stop.load(Ordering::Acquire) {
                    let Some(block) = tap.pop() else {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    };
                    let now = mono_ns();
                    if let Some(at) = timestamp(block.at_ns, now, sdk.clock_micros()) {
                        if stats.stop.load(Ordering::Acquire) {
                            break;
                        }
                        let pcm = &block.samples[..block.frames * 2];
                        let quantum = f64::from_bits(stats.quantum.load(Ordering::Relaxed));
                        if sink.send(pcm, block.rate, at, quantum) {
                            stats
                                .frames
                                .fetch_add(block.frames as u64, Ordering::Relaxed);
                            stats.last_ns.store(now, Ordering::Relaxed);
                        }
                    } else {
                        expired = expired.saturating_add(block.frames as u64);
                    }
                    stats
                        .dropped
                        .store(tap.dropped().saturating_add(expired), Ordering::Relaxed);
                }
            })
            .map_err(|e| format!("Couldn’t start Link Audio. {e}"))?;
        Ok(channel)
    }
    pub(super) fn set_quantum(&self, quantum: f64) {
        self.stats.quantum.store(quantum.to_bits(), Ordering::Relaxed);
    }
    pub(super) fn frames(&self) -> u64 {
        self.stats.frames.load(Ordering::Relaxed)
    }
    pub(super) fn dropped(&self) -> u64 {
        self.stats.dropped.load(Ordering::Relaxed)
    }
    pub(super) fn sending(&self) -> bool {
        let last = self.stats.last_ns.load(Ordering::Relaxed);
        last != 0 && mono_ns().saturating_sub(last) < 300_000_000
    }
}

impl Drop for SendMix {
    fn drop(&mut self) {
        // Revoke the producer immediately. The worker removes its channel
        // and private tap, without a join on the control or render path.
        self.stats.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_tracks_samples_and_discards_backlog() {
        assert_eq!(timestamp(20_000_000, 7_000_000, 150_000), Some(163_000));
        assert_eq!(timestamp(20_000_000, 27_000_000, 170_000), Some(163_000));
        assert_eq!(timestamp(20_000_000, 80_000_000, 223_000), None);
        assert_eq!(timestamp(u64::MAX, 1, 0), None);
    }
}
