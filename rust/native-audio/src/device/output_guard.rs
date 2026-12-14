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
        // Never deliver the prefix of a damaged block. The monitor must be
        // explicitly enabled again after an invalid or severely late buffer.
        let mut bad = stale;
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
            self.gate.monitor_trip(stale);
            shared.monitor_enabled.store(false, Ordering::Release);
        }
        // Stop may have arrived while rendering or converting the buffer.
        if bad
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
    fn invalid_clipped_or_late_buffer_mutes_even_after_play() {
        for (x, delay) in [
            (f32::NAN, 0),
            (f32::INFINITY, 0),
            (-1., 0),
            (1., 0),
            (0.4, 15),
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
            assert!(gate.monitor_notice().is_some());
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
