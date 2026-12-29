//! Native application of the shared musical-preference projection. Restore is
//! admitted only before musical input or loop loading; it does not assign a
//! track or manufacture a document while its saved loop is still being read.
use super::*;
use note_core::music_settings::{MusicSettings, Sound};
impl From<SoundSettings> for Sound {
    fn from(s: SoundSettings) -> Self {
        Self {
            attack: s.attack,
            release: s.release,
            brightness: s.brightness,
            volume: s.volume,
            reverb: s.reverb,
        }
    }
}
impl From<Sound> for SoundSettings {
    fn from(s: Sound) -> Self {
        Self {
            attack: s.attack,
            release: s.release,
            brightness: s.brightness,
            volume: s.volume,
            reverb: s.reverb,
        }
    }
}
impl Host {
    pub fn settings_revision(&self) -> u64 {
        self.settings_revision
    }
    pub(super) fn settings_changed(&mut self) -> Result<()> {
        self.settings_revision = self
            .settings_revision
            .checked_add(1)
            .ok_or("Native settings revision exhausted.")?;
        Ok(())
    }
    pub fn music_settings(&self) -> MusicSettings {
        let click = self.click.snapshot(self.port.click.volume());
        MusicSettings {
            instrument: self.instruments.builtin().id().into(),
            bpm: self
                .looping
                .as_ref()
                .and_then(|s| s.snapshot.as_ref())
                .map_or(100.0, |s| s.tempo),
            count_in: click.count_in,
            metronome_volume: click.volume,
            accompaniment_volume: self.accompaniment_volume,
            sound: self.sound.into(),
            sounds: AVAILABLE_INSTRUMENTS
                .iter()
                .filter_map(|kind| {
                    self.instruments.sounds[kind.code() as usize]
                        .map(|s| (kind.id().into(), s.into()))
                })
                .collect(),
            organ: self.organ.clone(),
            mixer: self.mixer.clone(),
            loop_playback: self.loop_playback(),
        }
    }
    pub fn restore_music_settings(&mut self, saved: MusicSettings) -> Result<()> {
        self.restore_settings(saved, true)
    }
    fn restore_settings(&mut self, saved: MusicSettings, by_player: bool) -> Result<()> {
        if self.stopped()
            || self.voices.counts().allocated != 0
            || self.looping.as_ref().is_none_or(|s| s.disposed)
            || self.bus.held_voices() != 0
            || self.sequencer.state() == demo::State::Playing
            || self
                .looping
                .as_ref()
                .and_then(|s| s.snapshot.as_ref())
                .is_none_or(|s| s.state.state != note_core::looper::Mode::Empty)
        {
            return Err(
                "Native preferences restore is no longer available in this musical session.".into(),
            );
        }
        if !saved.valid() || saved.mixer.shape().tracks != crate::render::TRACKS {
            return Err("Invalid musical preferences.".into());
        }
        let selected = Instrument::from_id(&saved.instrument)
            .filter(|i| AVAILABLE_INSTRUMENTS.contains(i))
            .ok_or("Saved instrument is not yet available in the native renderer.")?;
        let mut sounds = [None; AVAILABLE_INSTRUMENTS.len()];
        for kind in AVAILABLE_INSTRUMENTS {
            sounds[kind.code() as usize] = saved.sounds.get(kind.id()).copied().map(Into::into);
        }
        if self.instruments.builtin() != selected || self.instruments.sounds != sounds {
            self.instruments.set_builtin(selected);
            self.instruments.sounds = sounds;
            self.settings_changed()?;
        }
        if self.accompaniment_volume != saved.accompaniment_volume {
            self.accompaniment_volume = saved.accompaniment_volume;
            self.settings_changed()?;
        }
        self.restore_mixer(saved.mixer, true)?;
        // Saved with one room amount for all: every track had that one.
        self.send_mixer(crate::render::MixerControl::Warm(selected))?;
        self.apply_sound(saved.sound.into())?;
        self.set_organ(saved.organ)?;
        self.set_count_in(saved.count_in)?;
        self.set_click_volume(saved.metronome_volume)?;
        self.set_loop_tempo(saved.bpm)?;
        if self.loop_playback() != saved.loop_playback {
            self.loop_command(note_core::looper::Command::SetLoop(saved.loop_playback))?;
        }
        self.settings_restored_at = Some(self.settings_revision);
        if recorded_piano_allowed() && matches!(selected, Instrument::Piano | Instrument::Felt) {
            self.warm_piano()?;
        }
        self.instruments.saved_selection = by_player;
        // With the suite in, the restored built-in opens as its suite
        // instrument (desktop).
        if self.instruments.suite_adopted {
            // Switching to the built-in loads its stash; the restored sound
            // is the player's current one, and the stashes stay as restored.
            let (sound, sounds) = (self.sound, self.instruments.sounds);
            self.keeping_rooms(|h| h.select_instrument(selected))?;
            self.instruments.sounds = sounds;
            self.apply_sound(sound)?;
            self.migrate_selection(by_player)?;
        }
        Ok(())
    }
    /// First frontend attachment uses defaults only before a song was restored.
    /// A loop-only save keeps the native preferences already accompanying it.
    pub fn initialize_music_settings(&mut self, defaults: MusicSettings) -> Result<()> {
        if self.settings_restored_at.is_some() {
            return Ok(());
        }
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if self
            .looping
            .as_ref()
            .and_then(|s| s.snapshot.as_ref())
            .is_some_and(|s| s.document.is_some())
        {
            self.settings_restored_at = Some(self.settings_revision);
            return Ok(());
        }
        self.restore_settings(defaults, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;
    #[test]
    fn revisions_track_preferences_without_following_the_audio_clock() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let start = host.settings_revision();
        let sound = host.snapshot().sound;
        host.set_sound(sound).unwrap();
        host.set_count_in(0).unwrap();
        host.set_loop_tempo(100.0).unwrap();
        host.pump(0.5).unwrap();
        assert_eq!(host.settings_revision(), start);
        host.set_count_in(2).unwrap();
        assert!(host.settings_revision() > start);
        let revision = host.settings_revision();
        host.set_count_in(2).unwrap();
        assert_eq!(host.settings_revision(), revision);
        host.select_instrument(Instrument::Rhodes).unwrap();
        assert!(host.settings_revision() > revision);
    }
    #[test]
    fn click_volume_is_independent_and_restores_zero() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let start = host.settings_revision();
        let mut expected = host.music_settings();
        assert_eq!(expected.metronome_volume, 25);
        assert!(host.set_click_volume(101).is_err());
        host.set_click_volume(25).unwrap();
        assert_eq!(start, host.settings_revision());
        host.set_click_volume(0).unwrap();
        assert!(host.settings_revision() > start);
        expected.metronome_volume = 0;
        assert_eq!(host.music_settings(), expected);
        host.set_click_volume(100).unwrap();
        assert_eq!(host.snapshot().click.volume, 100);
        host.restore_music_settings(expected).unwrap();
        assert_eq!(host.snapshot().click.volume, 0);
        assert_eq!(host.port.click.volume(), 0);
    }
    #[test]
    fn unsupported_or_late_restore_cannot_mutate_preferences_or_release_a_player_note() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let before = host.music_settings();
        let mut unsupported = before.clone();
        unsupported.instrument = "Unknown sound".into();
        assert!(host.restore_music_settings(unsupported).is_err());
        assert_eq!(host.music_settings(), before);
        assert!(host.snapshot().settings_restored_at.is_none());
        host.player_on(64, 0.8).unwrap();
        let mut changed = before.clone();
        changed.count_in = 2;
        assert!(host.restore_music_settings(changed).is_err());
        assert_eq!(host.snapshot().held, 1);
        assert_eq!(host.music_settings(), before);
    }
}
