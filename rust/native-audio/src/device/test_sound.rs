//! The original 440 Hz output test, after the music/monitor graph. It creates no
//! note, recording sample, mixer-meter event or voice lease. Preparation owns all
//! storage; the callback reads atomics and mixes a single finite tone.
use super::Lifecycle;
use crate::render::Shared;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

pub(super) struct Signal {
    sequence: AtomicU64,
    until_frame: AtomicU64,
    route: AtomicU64,
    request_route: AtomicU64,
    request_gate: AtomicU64,
    request_cut: AtomicU64,
    rate: u32,
    hard_muted: bool,
}
impl Signal {
    pub fn new(rate: u32, hard_muted: bool) -> Self {
        Self {
            sequence: AtomicU64::new(0),
            until_frame: AtomicU64::new(0),
            route: AtomicU64::new(0),
            request_route: AtomicU64::new(0),
            request_gate: AtomicU64::new(0),
            request_cut: AtomicU64::new(0),
            rate,
            hard_muted,
        }
    }
    pub fn cancel(&self) {
        self.route.fetch_add(1, Ordering::AcqRel);
    }
    pub fn request(&self, shared: &Shared, control: &Lifecycle) -> Result<(), String> {
        if self.hard_muted {
            return Err("Sound is locked off in this test session.".into());
        }
        let gate = control.admit()?;
        let cut = control.cut_revision();
        if shared.fault().is_some() {
            return Err("Audio output is unavailable. Check the output device.".into());
        }
        if let Some(notice) = control.monitor_notice() {
            return Err(format!("{notice}. Test sound is unavailable while muted."));
        }
        if !shared.monitor_enabled.load(Ordering::Acquire) {
            return Err("Sound is muted. Turn on sound before testing the output.".into());
        }
        if control.output_cut() {
            return Err(
                "Stop silenced the output. Play a note or resume playback before testing sound."
                    .into(),
            );
        }
        let route = self.route.load(Ordering::Acquire);
        let (frame, until) = (
            shared.frame.load(Ordering::Acquire),
            self.until_frame.load(Ordering::Acquire),
        );
        // Coalesce repeated taps only for the same uninterrupted output.
        // A cancelled tone must never consume a new test's time window.
        if frame < until
            && self.request_route.load(Ordering::Acquire) == route
            && self.request_gate.load(Ordering::Acquire) == gate
            && self.request_cut.load(Ordering::Acquire) == cut
        {
            return Ok(());
        }
        let next = frame
            .checked_add((f64::from(self.rate) * 0.42).ceil() as u64)
            .ok_or("Output test clock exhausted.")?;
        if self
            .until_frame
            .compare_exchange(until, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(());
        }
        self.request_route.store(route, Ordering::Release);
        self.request_gate.store(gate, Ordering::Release);
        self.request_cut.store(cut, Ordering::Release);
        self.sequence
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .map_err(|_| "Output test identity exhausted.".to_owned())?;
        Ok(())
    }
}
pub(super) struct Diagnostic {
    signal: Arc<Signal>,
    shared: Arc<Shared>,
    control: Lifecycle,
    seen: u64,
    frame: u32,
    active: bool,
    route: u64,
    gate: u64,
    cut: u64,
}
impl Diagnostic {
    pub fn new(signal: Arc<Signal>, shared: Arc<Shared>, control: Lifecycle) -> Self {
        let seen = signal.sequence.load(Ordering::Acquire);
        Self {
            signal,
            shared,
            control,
            seen,
            frame: 0,
            active: false,
            route: 0,
            gate: 0,
            cut: 0,
        }
    }
    pub fn mix<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
    ) where
        f32: cpal::FromSample<T>,
    {
        let sequence = self.signal.sequence.load(Ordering::Acquire);
        if sequence != self.seen {
            self.seen = sequence;
            self.frame = 0;
            self.active = true;
            self.route = self.signal.request_route.load(Ordering::Acquire);
            self.gate = self.signal.request_gate.load(Ordering::Acquire);
            self.cut = self.signal.request_cut.load(Ordering::Acquire);
        }
        if !self.active || channels == 0 {
            return;
        }
        if self.signal.hard_muted
            || self.shared.fault.load(Ordering::Acquire) != 0
            || !self.shared.monitor_enabled.load(Ordering::Acquire)
            || self.control.monitor_notice().is_some()
            || self.control.output_cut()
            || self.control.cut_revision() != self.cut
            || self.control.render_epoch() != Some(self.gate)
            || self.signal.route.load(Ordering::Acquire) != self.route
        {
            self.active = false;
            return;
        }
        for frame in output.chunks_exact_mut(channels) {
            let time = f64::from(self.frame) / f64::from(self.signal.rate);
            if time >= 0.42 {
                self.active = false;
                break;
            }
            let gain = if time < 0.03 {
                0.05 * time / 0.03
            } else {
                0.05 * ((0.4 - time) / 0.37).max(0.0)
            };
            let tone = ((std::f64::consts::TAU * 440.0 * time).sin() * gain) as f32;
            self.frame += 1;
            for output in frame.iter_mut().take(2) {
                let before = *output != T::EQUILIBRIUM;
                *output = T::from_sample((output.to_sample::<f32>() + tone).clamp(-1.0, 1.0));
                let after = *output != T::EQUILIBRIUM;
                match (before, after) {
                    (false, true) => {
                        self.shared.device_nonzero.fetch_add(1, Ordering::Relaxed);
                    }
                    (true, false) => {
                        self.shared.device_nonzero.fetch_sub(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn enabled() -> Arc<Shared> {
        let shared = Arc::new(Shared::default());
        shared.monitor_enabled.store(true, Ordering::Release);
        shared
    }
    #[test]
    fn test_tone_has_the_original_frequency_envelope_and_silent_tail() {
        for rate in [44100, 48000, 96000] {
            let shared = enabled();
            let signal = Arc::new(Signal::new(rate, false));
            let mut tone = Diagnostic::new(signal.clone(), shared.clone(), Lifecycle::default());
            signal.request(&shared, &tone.control).unwrap();
            let mut samples = vec![0.0f32; rate as usize];
            tone.mix(&mut samples, 2);
            let left: Vec<_> = samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| {
                    assert_eq!(s[0], s[1]);
                    s[0]
                })
                .collect();
            assert!(left.iter().all(|s| s.abs() <= 0.050001));
            assert!(left.iter().any(|s| s.abs() > 0.04));
            assert!(left[(f64::from(rate) * 0.4).ceil() as usize..]
                .iter()
                .all(|s| *s == 0.0));
            let cycles = left
                .windows(2)
                .filter(|s| s[0] < 0.0 && s[1] >= 0.0)
                .count();
            assert!((174..=177).contains(&cycles));
            assert_eq!(
                shared.device_nonzero.load(Ordering::Acquire),
                samples.iter().filter(|s| **s != 0.0).count() as u64
            );
        }
    }
    #[test]
    fn hard_mute_and_close_keep_open_cannot_emit_or_revive_a_tone() {
        let shared = enabled();
        let locked = Arc::new(Signal::new(48000, true));
        assert!(locked.request(&shared, &Lifecycle::default()).is_err());
        let mut masked = Diagnostic::new(locked.clone(), shared.clone(), Lifecycle::default());
        locked.sequence.store(1, Ordering::Release);
        let mut out = [0.0f32; 512];
        masked.mix(&mut out, 2);
        assert!(out.iter().all(|s| *s == 0.0));
        let signal = Arc::new(Signal::new(48000, false));
        let gate = Lifecycle::default();
        let mut tone = Diagnostic::new(signal.clone(), shared.clone(), gate.clone());
        signal.request(&shared, &tone.control).unwrap();
        tone.mix(&mut out, 2);
        assert!(out.iter().any(|s| *s != 0.0));
        gate.keep_open_cycle();
        out.fill(0.0);
        tone.mix(&mut out, 2);
        assert!(out.iter().all(|s| *s == 0.0));
    }
    #[test]
    fn test_sound_respects_stop_and_monitor_mutes_without_reopening_them() {
        let shared = enabled();
        let signal = Arc::new(Signal::new(48000, false));
        let gate = Lifecycle::default();
        let mut tone = Diagnostic::new(signal.clone(), shared.clone(), gate.clone());
        let mut out = [0.0f32; 512];

        signal.request(&shared, &gate).unwrap();
        gate.cut_output();
        assert!(signal.request(&shared, &gate).unwrap_err().contains("Stop"));
        assert!(gate.output_cut());
        assert_eq!(signal.sequence.load(Ordering::Acquire), 1);
        // A new strike arrived before the next callback. The pre-Stop
        // diagnostic must stay cancelled, even when music can play again.
        gate.resume_output_after(u64::MAX);
        tone.mix(&mut out, 2);
        assert!(out.iter().all(|x| *x == 0.0));
        assert_eq!(shared.device_nonzero.load(Ordering::Acquire), 0);

        signal.request(&shared, &gate).unwrap();
        tone.mix(&mut out, 2);
        assert!(out.iter().any(|x| *x != 0.0));
        shared.monitor_enabled.store(false, Ordering::Release);
        assert!(signal
            .request(&shared, &gate)
            .unwrap_err()
            .contains("muted"));
        assert!(!shared.monitor_enabled.load(Ordering::Acquire));
        gate.monitor_trip(true);
        assert!(signal
            .request(&shared, &gate)
            .unwrap_err()
            .contains("delay"));
        assert!(gate.monitor_notice().is_some());
        out.fill(0.0);
        tone.mix(&mut out, 2);
        assert!(out.iter().all(|x| *x == 0.0));
    }
    #[test]
    fn test_sound_bypasses_the_music_capture_and_never_starts_a_voice() {
        let (mut renderer, mut port) = crate::render::Renderer::new(48000).unwrap();
        let signal = Arc::new(Signal::new(48000, false));
        let mut tone = Diagnostic::new(signal.clone(), port.shared.clone(), Lifecycle::default());
        port.shared.monitor_enabled.store(true, Ordering::Release);
        signal.request(&port.shared, &tone.control).unwrap();
        let mut out = [0.0f32; 512];
        renderer.output_to_device(&mut out, 2);
        tone.mix(&mut out, 2);
        assert!(out.iter().any(|s| *s != 0.0));
        let pcm = port.capture.pop().unwrap();
        assert!(pcm.left[..pcm.len]
            .iter()
            .chain(pcm.right[..pcm.len].iter())
            .all(|s| *s == 0.0));
        assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
        assert!(port.acknowledgments.pop().is_err());
    }
    #[test]
    fn rapid_requests_coalesce_and_route_change_cancels_the_test() {
        let shared = enabled();
        let signal = Arc::new(Signal::new(48000, false));
        let mut tone = Diagnostic::new(signal.clone(), shared.clone(), Lifecycle::default());
        for _ in 0..1000 {
            signal.request(&shared, &tone.control).unwrap();
        }
        assert_eq!(signal.sequence.load(Ordering::Acquire), 1);
        signal.cancel();
        let mut out = [0.0f32; 512];
        tone.mix(&mut out, 2);
        assert!(out.iter().all(|s| *s == 0.0));
        signal.request(&shared, &tone.control).unwrap();
        tone.mix(&mut out, 2);
        assert!(out.iter().any(|s| *s != 0.0), "retry on the new route");
    }
    #[test]
    fn device_formats_and_channel_layouts_preserve_the_diagnostic_boundary() {
        fn check<T: cpal::Sample + cpal::FromSample<f32> + PartialEq>()
        where
            f32: cpal::FromSample<T>,
        {
            for channels in [1, 2, 6] {
                let shared = enabled();
                let signal = Arc::new(Signal::new(48000, false));
                let mut tone =
                    Diagnostic::new(signal.clone(), shared.clone(), Lifecycle::default());
                signal.request(&shared, &tone.control).unwrap();
                let mut out = vec![T::EQUILIBRIUM; 512 * channels];
                tone.mix(&mut out, channels);
                assert!(out.iter().any(|s| *s != T::EQUILIBRIUM));
                for frame in out.chunks_exact(channels) {
                    if channels > 1 {
                        assert!(frame[0] == frame[1]);
                    }
                    assert!(frame.iter().skip(2).all(|s| *s == T::EQUILIBRIUM));
                }
                assert_eq!(
                    shared.device_nonzero.load(Ordering::Acquire),
                    out.iter().filter(|s| **s != T::EQUILIBRIUM).count() as u64
                );
            }
        }
        check::<f32>();
        check::<i16>();
        check::<u16>();
    }
}
