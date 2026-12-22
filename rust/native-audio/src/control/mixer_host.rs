//! Ordered graph controls use the same bounded queue as voices and sample owns.
use super::*;
impl Host {
    /// Presentation-only subscription. Music keeps rendering and analyser
    /// history keeps advancing after first connection, independently of reads.
    pub fn set_metering(&mut self, requested: bool) {
        let requested = requested && !self.stopped();
        let changed = self
            .port
            .shared
            .meters_requested
            .swap(requested, std::sync::atomic::Ordering::AcqRel)
            != requested;
        if !requested || changed {
            self.mixer_meters = None;
        }
        if requested && changed {
            self.meter_start = self
                .port
                .shared
                .frame
                .load(std::sync::atomic::Ordering::Acquire);
        }
    }
    /// The strip the Mixer display analyses for its live spectrum (a track, or the master at the track count), or
    /// none. Presentation only: the renderer analyses it while metering, as a tap off the strip's output.
    pub fn set_spectrum(&mut self, strip: Option<usize>) {
        let value = crate::render::spectrum_request(strip);
        self.port
            .shared
            .spectrum_strip
            .store(value, std::sync::atomic::Ordering::Release);
    }
    pub(super) fn send_mixer(&mut self, control: crate::render::MixerControl) -> Result<()> {
        self.port
            .commands
            .mixer(control)
            .map_err(|_| "Control queue full; mixer settings were not changed.".to_owned())?;
        self.sent += 1;
        if matches!(control, crate::render::MixerControl::Strips { .. }) {
            self.strips_sent.push_back(self.mixer.clone());
        }
        Ok(())
    }
    /// A refused initial configuration goes again as a glide; with the
    /// command queue full it waits for the next pump (`Publish::Busy`)
    /// instead of ending the session. It goes as the mixer is when it
    /// goes: a move made while it waited is not undone by the values that
    /// were refused.
    pub(super) fn resend_strips(&mut self) -> Result<()> {
        let Some(retry) = self.strips_retry.take() else {
            return Ok(());
        };
        let (_refused, previous) = *retry;
        let values = parameters(&self.mixer);
        let strips = crate::render::MixerControl::Strips { values, initial: false };
        if self.port.commands.mixer(strips).is_err() {
            self.strips_retry = Some(Box::new((values, previous)));
            return Ok(());
        }
        self.sent += 1;
        self.strips_sent.push_back(previous);
        Ok(())
    }
    /// The renderer answered the oldest whole mixer configuration. Refused,
    /// the renderer's mixer is unchanged, so audio keeps running: a
    /// before-start preparation it can no longer take (`initial`) goes
    /// again as a glide (the same values); any other is put back, the
    /// host's mixer as it was, and the person is told.
    pub(super) fn strips_answered(
        &mut self,
        values: [Parameters; crate::render::TRACKS as usize + 1],
        initial: bool,
        refused: bool,
    ) -> Result<()> {
        let before = self.strips_sent.pop_front();
        if !refused {
            return Ok(());
        }
        if initial {
            self.event(json!({"kind":"mixer-strips","refused":"initial","then":"glide"}));
            let previous = before.unwrap_or_else(|| self.mixer.clone());
            self.strips_retry = Some(Box::new((values, previous)));
            return self.resend_strips();
        }
        if let Some(previous) = before {
            if self.mixer != previous {
                self.mixer = previous;
                self.settings_changed()?;
            }
        }
        self.event(json!({"kind":"mixer-strips","refused":"values","then":"kept"}));
        self.sound_fields.set_notice(
            "A mixer setting could not be applied, so the mixer stays as it was.".into(),
        );
        Ok(())
    }
}

use note_core::mixer::{Key, MixerState, Shape, StripRefusal};
use note_dsp::strip::Parameters;
use crate::render::strip_parameters as parameters;
impl Host {
    pub fn set_mixer(&mut self, strip: usize, key: Key, amount: f64) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        // The shared rule (note_core::mixer::strip_change), then the
        // renderer's control (note_audio_render::strip_control).
        let change = note_core::mixer::strip_change(&self.mixer, strip, key, amount).map_err(
            |refusal| match refusal {
                StripRefusal::Invalid => "Invalid native mixer control.".to_owned(),
                StripRefusal::Mixer(e) => format!("Mixer: {e:?}"),
            },
        )?;
        if let Some(change) = change {
            self.send_mixer(crate::render::strip_control(change.strip, change.key, change.value))?;
            self.mixer
                .keep(&change)
                .map_err(|e| format!("Mixer: {e:?}"))?;
            self.settings_changed()?;
        }
        Ok(())
    }
    pub fn reset_mixer(&mut self, strip: Option<usize>) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if strip.is_some_and(|s| s > crate::render::TRACKS as usize) {
            return Err("Invalid native mixer channel.".into());
        }
        let mut next = self.mixer.clone();
        let name = strip.map(|s| next.shape().name(s as u32));
        next.reset(name.as_deref())
            .map_err(|e| format!("Mixer: {e:?}"))?;
        if next != self.mixer {
            self.send_mixer(crate::render::MixerControl::Strips {
                values: parameters(&next),
                initial: false,
            })?;
            self.mixer = next;
            self.settings_changed()?;
        }
        Ok(())
    }
    /// Take a whole saved mixer. `initial`: the preferences restore before
    /// any music, whose strips start at their values with no glide; the
    /// renderer refuses that once it has played (or routes a voice), so
    /// anything later (a song opening with its own mix) glides there as a
    /// fader move does.
    pub(super) fn restore_mixer(&mut self, next: MixerState, initial: bool) -> Result<()> {
        if next.shape() != Shape::new(crate::render::TRACKS) {
            return Err("Saved mixer has an incompatible channel shape.".into());
        }
        if self.mixer != next {
            self.send_mixer(crate::render::MixerControl::Strips {
                values: parameters(&next),
                initial,
            })?;
            self.mixer = next;
            self.settings_changed()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{MixerControl, Renderer, BLOCK};
    use note_core::mixer::Patch;
    #[test]
    fn a_full_queue_or_invalid_control_cannot_change_mixer_values_or_revision() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_mixer(0, Key::Level, -12.0).unwrap();
        let before = host.music_settings();
        let revision = host.settings_revision();
        // The master (after the tracks) has no pan.
        assert!(host
            .set_mixer(crate::render::TRACKS as usize, Key::Pan, 0.2)
            .is_err());
        assert!(host.set_mixer(0, Key::Mid, f64::NAN).is_err());
        while host
            .port
            .commands
            .mixer(MixerControl::Warm(Instrument::Glass))
            .is_ok()
        {}
        assert!(host.set_mixer(0, Key::Level, -6.0).is_err());
        assert!(host.reset_mixer(None).is_err());
        assert_eq!(host.music_settings(), before);
        assert_eq!(host.settings_revision(), revision);
    }
    #[test]
    fn saved_master_silence_has_no_first_note_glide_after_a_running_device_clock() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        for _ in 0..5 {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
        }
        let mut saved = host.music_settings();
        saved
            .mixer
            .set(
                "master",
                &Patch {
                    level: Some(-60.0),
                    ..Default::default()
                },
            )
            .unwrap();
        host.restore_music_settings(saved).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        for _ in 0..80 {
            renderer.output(&mut output, 2, false);
            let pcm = host.port.capture.pop().unwrap();
            assert!(pcm.left.iter().chain(&pcm.right).all(|s| *s == 0.0));
            host.pump(host.now()).unwrap();
        }
        assert_eq!(host.snapshot().held, 1);
        assert_eq!(host.snapshot().mixer.get("master").unwrap().level, -60.0);
        host.set_mixer(crate::render::TRACKS as usize, Key::Level, 0.0)
            .unwrap();
        let mut heard = false;
        for _ in 0..80 {
            renderer.output(&mut output, 2, false);
            let pcm = host.port.capture.pop().unwrap();
            heard |= pcm.left.iter().any(|s| s.abs() > 0.0001);
            host.pump(host.now()).unwrap();
        }
        assert!(heard);
        host.reset_mixer(None).unwrap();
        assert_eq!(
            host.snapshot().mixer.strips(),
            &(0..=crate::render::TRACKS as usize)
                .map(|s| note_core::mixer::Strip::defaults(s == crate::render::TRACKS as usize))
                .collect::<Vec<_>>()[..]
        );
    }
}

#[cfg(test)]
#[path = "mixer_meter_tests.rs"]
mod meter_tests;
