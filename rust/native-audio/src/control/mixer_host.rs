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
use note_core::mixer::Strip;
use note_dsp::mixer::{DRUM_SEND, ROOM_SENDS};

impl Host {
    /// Before anything that changes which room amount is heard (another
    /// instrument chosen or followed, its Reverb moved), every track with
    /// parts and no amount of its own yet takes the one being heard now,
    /// so the change reaches only the track it is made on. (An empty track
    /// goes on following: there is nothing on it to change.)
    pub(super) fn settle_rooms(&mut self) {
        let parts: Vec<usize> = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .map_or_else(Vec::new, |d| d.layers.iter().map(|l| l.track as usize).collect());
        for track in parts {
            self.settle_room(track);
        }
    }
    /// Track `track` holds an amount of its own from now. (A track in a
    /// room of its own sends nothing: there is no amount to keep.)
    pub(super) fn settle_room(&mut self, track: usize) {
        if self.mixer.strips().get(track).is_some_and(|s| s.reverb.is_none()) && !self.track_own_room(track) {
            self.mixer.set_room(track, Some(self.sound.reverb), false);
        }
    }
    /// The amount a track takes when `choice` is put on it: the
    /// instrument's own Reverb.
    pub(super) fn set_instrument_room(&mut self, track: usize, choice: &Choice) -> Result<()> {
        // (An instrument with a room of its own sends nothing of its
        // Reverb: the track goes back to following.)
        let own = self.instrument_has_room(choice.id());
        let reverb = (!own).then(|| self.sound_for_choice(choice).reverb);
        if self.mixer.set_room(track, reverb, false) {
            self.settings_changed()?;
        }
        Ok(())
    }
    /// Run `change`, which puts an equal instrument on tracks (a takeover or
    /// migration, no choice of the player's): their room amounts stay.
    pub(super) fn keeping_rooms<T>(&mut self, change: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.settle_rooms();
        let before: Vec<Strip> = self.mixer.strips().to_vec();
        let done = change(self)?;
        for (t, strip) in before.iter().enumerate() {
            self.mixer.set_room(t, strip.reverb, strip.reverb_added);
        }
        Ok(done)
    }
    /// Whether track `t` plays in a room of its own: its instrument brings
    /// one, or an environment was chosen on it.
    fn track_own_room(&self, t: usize) -> bool {
        if self.stored_track_sound(t).environment.is_some() {
            return true;
        }
        let view = self.looping.as_ref().and_then(|l| l.snapshot.as_ref());
        if view.and_then(|s| s.state.tracks.get(t)).is_some_and(|t| t.kind.is_audio()) {
            return false;
        }
        let id = view
            .and_then(|s| s.instrument_ids.get(t).cloned().flatten())
            .unwrap_or_else(|| self.selected_choice().id().to_owned());
        self.instrument_has_room(&id)
    }
    /// Whether instrument `id` brings a room of its own.
    fn instrument_has_room(&self, id: &str) -> bool {
        self.custom.set.read(|set| {
            set.custom(id)
                .and_then(|i| i.compiled().chain())
                .is_some_and(|c| c.has_environment())
        })
    }
    /// The mixer as it is shown: each track's room amount as it is heard
    /// (none into the song's room for a track in a room of its own, unless
    /// one was set on it by hand).
    pub(super) fn mixer_view(&self) -> MixerState {
        let mut view = self.mixer.clone();
        for t in 0..crate::render::TRACKS as usize {
            let strip = view.strips()[t];
            if !strip.reverb_added {
                let heard = if self.track_own_room(t) { 0.0 } else { strip.reverb.unwrap_or(self.sound.reverb) };
                view.set_room(t, Some(heard), false);
            }
        }
        view
    }
    /// Send the renderer whatever room amounts it has not got: each track's
    /// that is its own, and the drums'. Called on every pump, so a song
    /// opened, an undo, a moved track and a full queue all come to the same.
    pub(super) fn sync_rooms(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        for t in 0..crate::render::TRACKS as usize {
            self.own_rooms[t] = self.track_own_room(t);
        }
        // The Sound panel's Reverb is the armed track's.
        let armed = self.armed_track();
        if let Some(reverb) = self.mixer.strips().get(armed).and_then(|s| s.reverb) {
            if armed < crate::render::TRACKS as usize && !self.own_rooms[armed] && reverb != self.sound.reverb {
                self.settle_rooms();
                self.apply_sound(SoundSettings { reverb, ..self.sound })?;
            }
        }
        let mut wanted: [Option<(f64, f64)>; ROOM_SENDS] = [None; ROOM_SENDS];
        for (t, strip) in self.mixer.strips()[..crate::render::TRACKS as usize].iter().enumerate() {
            // Once told of a track, the renderer is told when it goes back
            // to following. A lane that goes gives it back its amount.
            wanted[t] = strip
                .room_send()
                .or_else(|| {
                    let lane = self.automated(note_core::loop_format::RackStrip::Track(t), "reverb");
                    (lane || self.rooms_sent[t].is_some()).then_some((self.sound.reverb, 0.0))
                });
        }
        let drums = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .and_then(|d| d.drums.as_deref())
            .map_or(0.0, |m| m.strip.reverb);
        // Told even when it is nothing: from its first pump the renderer
        // sends strips into the room one by one, so what a track plays does
        // not turn on whether some other has an amount of its own.
        wanted[DRUM_SEND] = Some((drums, drums));
        for (slot, wanted) in wanted.into_iter().enumerate() {
            let Some((plain, own)) = wanted else { continue };
            // A full command queue: still wanted, sent on a later pump.
            if self.rooms_sent[slot] == wanted || self.port.commands.room() == 0 {
                continue;
            }
            self.send_mixer(crate::render::MixerControl::Room { slot, plain, own })?;
            self.rooms_sent[slot] = wanted;
        }
        Ok(())
    }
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
            if key == Key::Reverb {
                self.settle_rooms();
                self.mixer
                    .keep(&change)
                    .map_err(|e| format!("Mixer: {e:?}"))?;
                self.settings_changed()?;
                return self.sync_rooms();
            }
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
        // A reset track takes its instrument's room again (an audio track:
        // none). Where nothing is heard of the difference (an empty place,
        // or a track in its own room never set by hand) the amount stays,
        // so no step is made of nothing.
        let used = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.state.tracks_in_use)
            .unwrap_or(crate::render::TRACKS as usize);
        for t in 0..crate::render::TRACKS as usize {
            if strip.is_some_and(|only| only != t) {
                continue;
            }
            let now = self.mixer.strips()[t];
            if !now.reverb_added && (t >= used || self.track_own_room(t)) {
                next.set_room(t, now.reverb, false);
                continue;
            }
            let audio = self
                .looping
                .as_ref()
                .and_then(|l| l.publication.as_ref())
                .and_then(|p| p.tracks.get(t))
                .is_some_and(|t| t.kind.is_audio());
            let reverb = if t >= used {
                None
            } else if audio {
                Some(0.0)
            } else {
                let choice = self.instrument_for(bus::Owner::Loop(Some(t as u32)))?;
                Some(self.sound_for_choice(&choice).reverb)
            };
            next.set_room(t, reverb, false);
        }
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
        // Flat again, each track back in its instrument's room.
        let flat: Vec<_> = host.snapshot().mixer.strips().iter()
            .map(|s| note_core::mixer::Strip { reverb: None, ..*s }).collect();
        assert_eq!(
            &flat[..],
            &(0..=crate::render::TRACKS as usize)
                .map(|s| note_core::mixer::Strip::defaults(s == crate::render::TRACKS as usize))
                .collect::<Vec<_>>()[..]
        );
    }
}

#[cfg(test)]
#[path = "mixer_meter_tests.rs"]
mod meter_tests;
