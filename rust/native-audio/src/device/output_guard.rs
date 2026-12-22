//! Last operation before handing an interactive device its buffer. This is
//! downstream of the renderer, inserts, input monitoring and diagnostic tone.
//! It has no path to captured audio, the song mix, export or the system volume.
use crate::{lifecycle::Lifecycle, render::Shared};
use std::{sync::atomic::Ordering, time::Duration};

pub(super) struct OutputGuard {
    gate: Lifecycle,
    ramp: f32,
    cut: u64,
}
impl OutputGuard {
    pub(super) fn new(gate: Lifecycle) -> Self {
        Self {
            cut: gate.cut_revision(),
            gate,
            ramp: 0.0,
        }
    }

    /// Returns the number of non-silent samples actually sent to the device.
    pub(super) fn finish<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        rate: u32,
        elapsed: Duration,
        shared: &Shared,
    ) -> u64
    where
        f32: cpal::FromSample<T>,
    {
        if output.is_empty() {
            return 0;
        }
        // A complete Stop / Play can happen between two callbacks.
        // The first resumed block still needs a fresh ramp.
        let cut = self.gate.cut_revision();
        if self.cut != cut {
            self.cut = cut;
            self.ramp = 0.0;
        }
        if channels == 0
            || rate == 0
            || !output.len().is_multiple_of(channels)
            || shared.fault().is_some()
            || self.gate.output_cut()
            || self.gate.monitor_notice().is_some()
            || !shared.monitor_enabled.load(Ordering::Acquire)
        {
            self.ramp = 0.0;
            output.fill(T::EQUILIBRIUM);
            return 0;
        }

        let frames = output.len() / channels;
        let stale = elapsed.as_secs_f64() * f64::from(rate) > (2 * frames) as f64;
        // A missed deadline invalidates only this block. Still scan it to
        // latch unsafe samples even if the callback also ran late.
        let mut bad = false;
        let mut nonzero = 0;
        let rise = 1.0 / (rate as f32 * 0.010);
        for frame in output.chunks_exact_mut(channels) {
            self.ramp = (self.ramp + rise).min(1.0);
            for sample in frame {
                let x = sample.to_sample::<f32>();
                if !x.is_finite() || x.abs() >= 0.9999 {
                    bad = true;
                    break;
                }
                *sample = T::from_sample(x * self.ramp);
                nonzero += u64::from(*sample != T::EQUILIBRIUM);
            }
            if bad {
                break;
            }
        }
        if bad {
            self.gate.monitor_trip();
            shared.monitor_enabled.store(false, Ordering::Release);
        }
        // Deliver no prefix. After a delay, the next on-time block ramps
        // from zero. Never re-enable monitoring or clear a Stop here.
        if stale
            || bad
            || self.gate.output_cut()
            || self.gate.cut_revision() != cut
            || !shared.monitor_enabled.load(Ordering::Acquire)
        {
            self.ramp = 0.0;
            output.fill(T::EQUILIBRIUM);
            return 0;
        }
        nonzero
    }
}

#[cfg(test)]
mod midi_recovery;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_replaces_the_whole_block_and_stays_closed_through_tails() {
        let shared = Shared::default();
        shared.monitor_enabled.store(true, Ordering::Release);
        let gate = Lifecycle::default();
        let mut guard = OutputGuard::new(gate.clone());
        let mut block = [0.5f32; 1024];
        guard.finish(&mut block, 2, 48000, Duration::ZERO, &shared);
        assert_eq!(block[1023], 0.5);
        gate.cut_output();
        for _ in 0..300 {
            block.fill(-0.9);
            guard.finish(&mut block, 2, 48000, Duration::ZERO, &shared);
            assert_eq!(block, [0.; 1024]);
        }
        gate.resume_output_after(u64::MAX);
        block.fill(0.5);
        guard.finish(&mut block, 2, 48000, Duration::ZERO, &shared);
        assert!(block[0] > 0.0 && block[0] < 0.01);
        assert_eq!(block[1023], 0.5);
        gate.cut_output();
        gate.resume_output_after(u64::MAX);
        block.fill(0.5);
        assert_eq!(
            guard.finish(&mut block, 2, 48000, Duration::ZERO, &shared),
            1024
        );
        assert!(block[0] > 0.0 && block[0] < 0.01);
    }
    #[test]
    fn late_buffers_are_silent_and_fresh_audio_fades_back_in() {
        for (rate, frames, late_ms) in [(44_100, 882, 41), (48_000, 256, 15)] {
            let shared = Shared::default();
            shared.monitor_enabled.store(true, Ordering::Release);
            let gate = Lifecycle::default();
            let mut guard = OutputGuard::new(gate.clone());
            let mut block = vec![0.5f32; frames * 2];
            let limit = Duration::from_nanos((2_000_000_000 * frames as u64) / u64::from(rate));
            assert_eq!(
                guard.finish(&mut block, 2, rate, limit, &shared),
                block.len() as u64
            );
            for n in [1, 5, 1] {
                for _ in 0..n {
                    block.fill(0.5);
                    assert_eq!(
                        guard.finish(&mut block, 2, rate, Duration::from_millis(late_ms), &shared),
                        0
                    );
                    assert!(block.iter().all(|&x| x == 0.0));
                    assert!(shared.monitor_enabled.load(Ordering::Acquire));
                    assert_eq!(gate.monitor_notice(), None);
                }
                block.fill(0.5);
                assert_eq!(
                    guard.finish(&mut block, 2, rate, Duration::ZERO, &shared),
                    block.len() as u64
                );
                assert!(block[0] > 0.0 && block[0] < 0.01);
                assert_eq!(block[0], block[1]);
                assert!(*block.last().unwrap() > 0.25);
            }
        }
    }

    #[test]
    fn a_late_buffer_cannot_override_user_mute_or_stop() {
        for stop in [true, false] {
            let shared = Shared::default();
            shared.monitor_enabled.store(true, Ordering::Release);
            let gate = Lifecycle::default();
            let mut guard = OutputGuard::new(gate.clone());
            let mut block = [0.5f32; 1764];
            guard.finish(&mut block, 2, 44100, Duration::from_millis(41), &shared);
            if stop {
                gate.cut_output();
            } else {
                shared.monitor_enabled.store(false, Ordering::Release);
            }
            block.fill(0.5);
            assert_eq!(
                guard.finish(&mut block, 2, 44100, Duration::ZERO, &shared),
                0
            );
            assert_eq!(block, [0.; 1764]);
            assert_eq!(shared.monitor_enabled.load(Ordering::Acquire), stop);
            assert_eq!(gate.output_cut(), stop);
            assert_eq!(gate.monitor_notice(), None);
        }
    }

    #[test]
    fn invalid_or_clipped_buffer_mutes_even_after_play() {
        for (x, delay) in [
            (f32::NAN, 0),
            (f32::INFINITY, 0),
            (-1., 0),
            (1., 0),
            (f32::NAN, 15),
            (-1., 15),
        ] {
            let shared = Shared::default();
            shared.monitor_enabled.store(true, Ordering::Release);
            let gate = Lifecycle::default();
            let mut guard = OutputGuard::new(gate.clone());
            let mut block = [0.7f32; 512];
            block[511] = x;
            guard.finish(&mut block, 2, 48000, Duration::from_millis(delay), &shared);
            assert_eq!(block, [0.; 512]);
            assert!(!shared.monitor_enabled.load(Ordering::Acquire));
            assert_eq!(
                gate.monitor_notice(),
                Some("Sound muted after invalid or clipped output")
            );
            gate.resume_output_after(u64::MAX);
            block.fill(0.7);
            guard.finish(&mut block, 2, 48000, Duration::ZERO, &shared);
            assert_eq!(block, [0.; 512]);
        }
    }
    #[test]
    fn device_formats_and_channel_counts_have_the_same_ceiling() {
        fn check<T: cpal::Sample + cpal::FromSample<f32> + PartialEq>()
        where
            f32: cpal::FromSample<T>,
        {
            let shared = Shared::default();
            shared.monitor_enabled.store(true, Ordering::Release);
            let gate = Lifecycle::default();
            let mut guard = OutputGuard::new(gate.clone());
            for channels in [1, 2, 6] {
                let mut block = vec![T::from_sample(0.98); channels * 2048];
                guard.finish(&mut block, channels, 44100, Duration::ZERO, &shared);
                assert!(block.iter().all(|v| v.to_sample::<f32>().abs() <= 1.0));
                assert!(block.last().unwrap().to_sample::<f32>() > 0.97);
                gate.cut_output();
                guard.finish(&mut block, channels, 44100, Duration::ZERO, &shared);
                assert!(block.iter().all(|&x| x == T::EQUILIBRIUM));
                gate.resume_output_after(u64::MAX);
            }
        }
        check::<f32>();
        check::<i16>();
        check::<u16>();
    }
}
