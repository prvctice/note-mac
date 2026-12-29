//! A song's mix in the session (`note_core::song_mix`): the mixer, the sound
//! controls and each instrument's own sound, the organ, and the scene the page
//! shows. The session keeps one mix at a time, the open song's:
//!
//! - the page reports its scene as it changes ([`Host::set_song_scene`]), so
//!   the song's saved mix carries the scene that was on screen;
//! - the loop persistence reads [`Host::song_mix`] whenever
//!   [`Host::song_mix_revision`] moves and saves it with the song;
//! - opening a song applies its mix together with its music, in one step
//!   under the open's one guard ([`Host::open_song_document`]). It is not a
//!   preferences restore (which is refused once the looper holds music):
//!   only the mix's parts change, and only as part of the open.
//!
//! A song saved before mixes existed has none: it opens with the session's
//! mix, exactly as before.
use super::*;
use note_core::looper::Document;
use note_core::song_mix::{self, SongMix};
use std::sync::Arc;

/// Read the same envelopes for session playback and offline export. During
/// the two-piano preview a song could have both stashes. Prefer a saved
/// Studio envelope if present, otherwise keep the one stored under II.
pub(crate) fn read_song_mix(
    value: &Value,
    settings: &note_core::music_settings::MusicSettings,
    owns: impl Fn(&str) -> bool,
) -> Option<SongMix> {
    let alias = note_instrument::suite::STUDIO_PREVIEW;
    let mut mix = SongMix::read_for(value, settings, |id| {
        owns(id) || (id == alias.from && owns(alias.to))
    })?;
    if let Some(sound) = mix.sounds.remove(alias.from) {
        mix.sounds.entry(alias.to.to_owned()).or_insert(sound);
    }
    Some(mix)
}

impl Host {
    /// The scene the page shows now (an object within the song mix's cap).
    pub fn set_song_scene(&mut self, scene: &Value) -> Result<()> {
        let scene = song_mix::scene(scene).ok_or("Invalid scene.")?;
        if self.song_scene.as_deref() != Some(&scene) {
            self.song_scene = Some(Arc::new(scene));
            self.song_scene_revision = self.song_scene_revision.wrapping_add(1);
        }
        Ok(())
    }
    /// Moves whenever the mix may have changed (a setting, or the scene).
    pub fn song_mix_revision(&self) -> (u64, u64) {
        (self.settings_revision, self.song_scene_revision)
    }
    /// Run `change`, a change the player made to the mix (a fader, a sound
    /// control, the organ, the scene they chose): if it changed the mix, the
    /// open song's file is due ([`Self::song_mix_edits`]). Restoring the
    /// preferences or a song opening with its own mix is no edit, so an
    /// opened song is not written for being opened.
    pub fn edit_song_mix(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let before = self.song_mix_revision();
        change(self)?;
        if self.song_mix_revision() != before {
            self.song_mix_edits = self.song_mix_edits.wrapping_add(1);
        }
        Ok(())
    }
    /// How many changes the player made to the mix.
    pub fn song_mix_edits(&self) -> u64 {
        self.song_mix_edits
    }
    /// The session's mix now, as a song keeps it.
    pub fn song_mix(&self) -> SongMix {
        let mut mix = SongMix::of(&self.music_settings(), self.song_scene.as_deref().cloned());
        for id in self.song_track_ids().iter().flatten() {
            if let Some(sound) = self.instruments.custom_sounds.get(id) {
                mix.sounds.insert(id.clone(), (*sound).into());
            }
        }
        if let Some(id) = self.instruments.custom() {
            mix.sounds.insert(id.to_owned(), self.sound.into());
        }
        mix
    }
    fn song_track_ids(&self) -> &[Option<String>] {
        let Some(view) = self.looping.as_ref().and_then(|looper| looper.snapshot.as_ref()) else {
            return &[];
        };
        let ids = &view.instrument_ids;
        &ids[..view.state.tracks_in_use.unwrap_or(ids.len()).min(ids.len())]
    }
    /// Open a song: its music (`None`: an empty song, the looper emptied)
    /// under `guard`, then its stored `mix` (absent, or one that cannot be
    /// used: the session's mix stays). The receipt is the looper's own for
    /// the music; the mix follows it in the same command, so nothing the
    /// player does can fall between the two.
    pub fn open_song_document(
        &mut self,
        document: Option<Document>,
        tempo: f64,
        mix: Option<&Value>,
        guard: LoopLoadGuard,
    ) -> Result<LoopLoadReceipt> {
        let mut receipt = match document {
            Some(document) => self.replace_loop_document(document, tempo, guard)?,
            None => self.clear_loop_document(guard)?,
        };
        self.loudness.start_over();
        let mix = mix.and_then(|value| self.loaded_song_mix(value));
        if let Some(mix) = mix {
            // The music is the song's now: a mix that does not go through
            // (a full control queue) leaves the session's, and says so.
            if let Err(error) = self.apply_song_mix(&mix) {
                crate::report!("NOTE: the song opened with the session's mix: {error}");
            }
            receipt.settings_revision = self.settings_revision;
        }
        Ok(receipt)
    }
    // Resolve only instruments that belong to the newly loaded document.
    // This must happen after Load, for both Library opens and cold starts.
    fn loaded_song_mix(&self, value: &Value) -> Option<SongMix> {
        let ids = self.song_track_ids();
        read_song_mix(value, &self.music_settings(), |id| {
            self.instruments.custom() == Some(id) || ids.iter().flatten().any(|track| track == id)
        })
    }

    /// The current song at launch. A track may be following a different
    /// instrument than the one last used. Finish that switch before restoring
    /// envelopes so its outgoing sound can't overwrite a freshly read one.
    /// Keep the existing startup scene protocol, without an explicit Open
    /// notification. The caller holds autosave until restoration succeeds.
    pub fn restore_startup_mix(&mut self, value: &Value) -> Result<()> {
        self.flush_instrument_follow()?;
        if let Some(mut mix) = self.loaded_song_mix(value) {
            let scene = mix.scene.take();
            self.apply_song_mix(&mix)?;
            if let Some(scene) = scene {
                self.set_song_scene(&scene)?;
            }
        }
        Ok(())
    }

    pub(crate) fn apply_song_mix(&mut self, mix: &SongMix) -> Result<()> {
        let mut sounds = [None; AVAILABLE_INSTRUMENTS.len()];
        for kind in AVAILABLE_INSTRUMENTS {
            sounds[kind.code() as usize] = mix.sounds.get(kind.id()).copied().map(Into::into);
        }
        let custom_sounds = mix.sounds.iter()
            .filter(|(id, _)| note_core::instrument_catalog::by_id(id).is_none() && note_instrument::set::valid_id(id))
            .map(|(id, sound)| (id.clone(), (*sound).into()))
            .collect();
        if self.instruments.sounds != sounds || self.instruments.custom_sounds != custom_sounds {
            self.instruments.sounds = sounds;
            self.instruments.custom_sounds = custom_sounds;
            self.settings_changed()?;
        }
        // The session has been running (music may have played): the strips
        // glide to the song's, never a before-start preparation.
        self.restore_mixer(mix.mixer.clone(), false)?;
        let mut active = self.instruments.custom().and_then(|id| mix.sounds.get(id)).copied().unwrap_or(mix.sound);
        active.volume = mix.sound.volume;
        // A track saved with no amount of its own was heard at the
        // session's (the instrument played last, not the one selected on
        // opening): it takes that before the selected one's is applied.
        // (The same amount: it goes on following, and the song is as saved.)
        if active.reverb != mix.sound.reverb {
            self.apply_sound(mix.sound.into())?;
            self.settle_rooms();
        }
        self.apply_sound(active.into())?;
        self.sync_rooms()?;
        self.set_organ(mix.organ.clone())?;
        if let Some(scene) = &mix.scene {
            self.song_scene = Some(Arc::new(scene.clone()));
            self.song_scene_revision = self.song_scene_revision.wrapping_add(1);
            self.song_scene_opened = self.song_scene_opened.wrapping_add(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;
    use note_core::mixer::Key;

    fn host() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        (renderer, Host::interactive(port, 48000, None).unwrap())
    }
    fn song(midi: f64) -> Document {
        note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":midi,"velocity":0.7,"beat":0,"duration":1}]}],
                "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"]}),
            2,
        )
        .unwrap()
        .into()
    }
    fn guard(host: &Host) -> LoopLoadGuard {
        LoopLoadGuard { revision: host.snapshot().looper.unwrap().revision, settings_revision: host.settings_revision() }
    }

    /// A song saved with one room amount for all gives every track that
    /// amount, whatever the session had; one saved since keeps each track's.
    #[test]
    fn a_song_saved_with_one_room_opens_with_it_on_every_track() {
        let rooms = |h: &Host| -> Vec<(Option<f64>, bool)> {
            h.snapshot().mixer.strips()[..h.mixer.strips().len() - 1].iter().map(|s| (s.reverb, s.reverb_added)).collect()
        };
        let (mut renderer, mut host) = host();
        host.set_mixer(1, Key::Reverb, 0.9).unwrap();
        run(&mut renderer, &mut host, 4).unwrap();
        let old = json!({"mixer": {"track0": {"level": -3}, "master": {}},
            "sound": {"attackMs": 16, "releaseMs": 700, "brightness": 8500, "volume": 0.85, "reverb": 0.2}});
        let g = guard(&host);
        host.open_song_document(Some(song(60.0)), 100.0, Some(&old), g).unwrap();
        run(&mut renderer, &mut host, 4).unwrap();
        assert!(rooms(&host).iter().all(|r| *r == (Some(0.2), false)), "{:?}", rooms(&host));
        host.set_mixer(1, Key::Reverb, 0.6).unwrap();
        run(&mut renderer, &mut host, 4).unwrap();
        let saved = host.song_mix().to_value();
        assert_eq!(saved["mixer"]["track1"]["reverb"], 0.6);
        assert_eq!(saved["mixer"]["track1"]["reverbAdded"], true);
        let (mut renderer, mut again) = self::host();
        let g = guard(&again);
        again.open_song_document(Some(song(60.0)), 100.0, Some(&saved), g).unwrap();
        run(&mut renderer, &mut again, 4).unwrap();
        assert_eq!(rooms(&again), rooms(&host));
    }

    /// A recorded track with no amount of its own opens at the room it was
    /// heard in when the song was saved, whichever instrument opens selected.
    #[test]
    fn a_recorded_track_opens_in_the_room_it_was_saved_in() {
        let doc: Document = note_core::loop_format::sanitize_audio(
            &json!({"version": 3, "length": 8, "instruments": ["note-bells", null], "kinds": ["midi", "audio"],
                "layers": [
                    {"track": 0, "notes": [{"id": 1, "midi": 60, "beat": 0, "duration": 2, "velocity": 0.8}]},
                    {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
                ]}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap()
        .into();
        let installed = || {
            let (mut renderer, mut host) = host();
            for id in ["note-bells", "note-piano"] {
                host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
            }
            run(&mut renderer, &mut host, 80).unwrap();
            (renderer, host)
        };
        let heard = |h: &Host| h.snapshot().mixer.strips()[1].reverb;
        let (mut renderer, mut source) = installed();
        source.open_song_document(Some(doc.clone()), 100.0, None, guard(&source)).unwrap();
        source.set_sound(SoundSettings { reverb: 0.3, ..source.sound }).unwrap();
        source.loop_command(note_core::looper::Command::Arm(1.0)).unwrap();
        source.select_instrument(Choice::Custom("note-piano".into())).unwrap();
        source.set_sound(SoundSettings { reverb: 0.08, ..source.sound }).unwrap();
        run(&mut renderer, &mut source, 4).unwrap();
        // As a song recorded with nothing chosen since is saved.
        source.mixer.set_room(1, None, false);
        assert_eq!(heard(&source), Some(0.08));
        let stored = source.song_mix().to_value();
        assert_eq!(stored["sounds"]["note-bells"]["reverb"], 0.3);
        assert!(stored["mixer"]["track1"].get("reverb").is_none());

        for startup in [false, true] {
            let (mut renderer, mut again) = installed();
            let g = guard(&again);
            if startup {
                again.replace_loop_document(doc.clone(), 100.0, g).unwrap();
                again.restore_startup_mix(&stored).unwrap();
            } else {
                again.open_song_document(Some(doc.clone()), 100.0, Some(&stored), g).unwrap();
            }
            assert_eq!(again.selected_choice().id(), "note-bells");
            run(&mut renderer, &mut again, 4).unwrap();
            assert_eq!(heard(&again), Some(0.08), "startup: {startup}");
            assert_eq!(again.sound.reverb, 0.3, "the selected instrument keeps its own");
        }
    }

    #[test]
    fn suite_envelopes_follow_their_instruments_through_a_song_file() {
        let mut doc = song(60.0);
        doc.instruments = vec![Some("note-bass".into()), Some("note-piano".into())];
        doc.tracks = Some(2);
        let installed = || {
            let (mut renderer, mut host) = host();
            for id in ["note-bass", "note-piano"] {
                host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
            }
            run(&mut renderer, &mut host, 80).unwrap();
            (renderer, host)
        };
        let (_source_renderer, mut source) = installed();
        source.open_song_document(Some(doc.clone()), 100.0, None, guard(&source)).unwrap();
        assert_eq!(source.selected_choice().id(), "note-bass");
        let bass = SoundSettings { attack: 0.31, release: 1.21, brightness: 0.62, reverb: 0.14, volume: 0.55 };
        source.set_sound(bass).unwrap();
        source.loop_command(note_core::looper::Command::Arm(1.0)).unwrap();
        source.settle_selection().unwrap();
        assert_eq!(source.selected_choice().id(), "note-piano");
        let piano = SoundSettings { attack: 0.07, release: 0.95, brightness: 0.81, reverb: 0.41, volume: 0.37 };
        source.set_sound(piano).unwrap();

        let mut stored = source.song_mix().to_value();
        assert_eq!(stored["sounds"]["note-bass"]["attackMs"], 310.0);
        assert_eq!(stored["sounds"]["note-piano"]["attackMs"], 70.0);
        assert!(stored["sounds"]["note-bass"].get("volume").is_none());
        assert!(!source.music_settings().sounds.contains_key("note-bass"));
        stored["sounds"]["unused-personal"] = json!({"attackMs": 500});
        stored["sounds"]["note-bass"]["volume"] = json!(0.99);

        let (_target_renderer, mut target) = installed();
        target.open_song_document(Some(doc), 100.0, Some(&stored), guard(&target)).unwrap();
        assert_eq!(target.selected_choice().id(), "note-bass");
        assert_eq!(target.sound, SoundSettings { volume: piano.volume, ..bass });
        assert_eq!(target.sound_for_choice(&Choice::Custom("note-piano".into())), piano);
        assert!(!target.instruments.custom_sounds.contains_key("unused-personal"));
        assert!(!target.music_settings().sounds.contains_key("note-piano"));
    }

    /// A song opens with its own mix while the looper holds music (where a
    /// preferences restore is refused), and its scene with it; a song with
    /// no mix keeps the session's.
    #[test]
    fn a_song_opens_with_its_own_mix() {
        let (_renderer, mut host) = host();
        host.loop_command(note_core::looper::Command::Load(song(60.0), String::new())).unwrap();
        host.set_song_scene(&json!({"id": "cloud"})).unwrap();
        // The song's mix, made in another session: track 1 at -9 dB, a wetter
        // room, a fast rotor, another scene.
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(0, Key::Level, -9.0).unwrap();
        other.set_sound(SoundSettings { reverb: 0.6, ..other.snapshot().sound }).unwrap();
        other.set_organ(OrganSettings { rotary: "fast".into(), ..other.snapshot().organ }).unwrap();
        other.set_song_scene(&json!({"id": "constellation", "look": "amber"})).unwrap();
        let settings = other.music_settings();
        let stored = other.song_mix().to_value();
        assert_ne!(host.song_mix().to_value(), stored);
        assert!(host.restore_music_settings(settings.clone()).is_err(), "a restore is refused while the looper holds music");
        let (before, opened) = (host.song_mix_revision(), host.snapshot().song_scene_opened);
        host.open_song_document(Some(song(64.0)), 96.0, Some(&stored), guard(&host)).unwrap();
        let now = host.song_mix();
        assert_eq!(now.mixer, settings.mixer);
        assert_eq!(now.sound, settings.sound);
        assert_eq!(now.organ, settings.organ);
        assert_eq!(now.scene, Some(json!({"id": "constellation", "look": "amber"})));
        assert_eq!(now.to_value(), stored, "the session's mix is the song's");
        assert_ne!(host.song_mix_revision(), before);
        assert_eq!(host.snapshot().song_scene_opened, opened + 1, "the page is told to show the song's scene");
        assert_eq!(host.snapshot().looper.unwrap().document.as_ref().as_ref().unwrap().layers[0].notes[0].midi, 64.0);

        // An old song (no mix): the session's mix stays, and so does the scene.
        let (mix, revision) = (host.song_mix(), host.song_mix_revision());
        host.open_song_document(Some(song(67.0)), 96.0, None, guard(&host)).unwrap();
        assert_eq!(host.song_mix(), mix);
        assert_eq!(host.song_mix_revision().1, revision.1, "the scene is not touched");
        assert_eq!(host.snapshot().song_scene_opened, opened + 1);
        // A mix that cannot be read is no mix.
        host.open_song_document(Some(song(69.0)), 96.0, Some(&json!("loud")), guard(&host)).unwrap();
        assert_eq!(host.song_mix(), mix);
    }

    /// The open's guard covers the mix: a change since the capture refuses
    /// the whole open, music and mix.
    #[test]
    fn a_stale_open_changes_neither_music_nor_mix() {
        let (_renderer, mut host) = host();
        host.loop_command(note_core::looper::Command::Load(song(60.0), String::new())).unwrap();
        let stale = guard(&host);
        host.set_mixer(1, Key::Level, -3.0).unwrap();
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(0, Key::Level, -20.0).unwrap();
        let mix = host.song_mix();
        assert!(host.open_song_document(Some(song(70.0)), 96.0, Some(&other.song_mix().to_value()), stale).is_err());
        assert_eq!(host.song_mix(), mix);
        assert_eq!(host.snapshot().looper.unwrap().document.as_ref().as_ref().unwrap().layers[0].notes[0].midi, 60.0);
    }

    /// Only the player's own changes are edits: a restore, a song opening
    /// with its mix, a change to nothing, and a refused change are not.
    #[test]
    fn only_the_players_mix_changes_are_edits() {
        let (_renderer, mut host) = host();
        host.loop_command(note_core::looper::Command::Load(song(60.0), String::new())).unwrap();
        assert_eq!(host.song_mix_edits(), 0);
        host.edit_song_mix(|h| h.set_mixer(0, Key::Level, -4.0)).unwrap();
        assert_eq!(host.song_mix_edits(), 1);
        host.edit_song_mix(|h| h.set_mixer(0, Key::Level, -4.0)).unwrap();
        assert_eq!(host.song_mix_edits(), 1, "the same value is no edit");
        assert!(host.edit_song_mix(|h| h.set_mixer(0, Key::Mid, f64::NAN)).is_err());
        assert_eq!(host.song_mix_edits(), 1, "a refused change is no edit");
        host.edit_song_mix(|h| h.set_song_scene(&json!({"id": "cloud"}))).unwrap();
        assert_eq!(host.song_mix_edits(), 2, "a scene the player chose");
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(1, Key::Level, -12.0).unwrap();
        host.open_song_document(Some(song(62.0)), 90.0, Some(&other.song_mix().to_value()), guard(&host)).unwrap();
        assert_eq!(host.song_mix_edits(), 2, "a song opening with its mix is no edit");
    }

    /// Render `blocks` blocks and let the host read every acknowledgement:
    /// a renderer rejection is the host's error here, as in the app.
    fn run(renderer: &mut Renderer, host: &mut Host, blocks: usize) -> Result<()> {
        let mut output = [0.0f32; crate::render::BLOCK * 2];
        for _ in 0..blocks {
            renderer.output(&mut output, 2, false);
            while host.port.capture.pop().is_ok() {}
            host.pump(host.now())?;
        }
        Ok(())
    }

    /// Opening a song with its own mix after music has played (deleting the
    /// open song opens another): the renderer takes the mix and audio keeps
    /// running. A renderer that has played refuses the strips as a
    /// before-start preparation, which would stop the audio.
    #[test]
    fn a_song_opens_with_its_mix_after_music_has_played() {
        let (mut renderer, mut host) = host();
        run(&mut renderer, &mut host, 4).unwrap();
        host.loop_command(note_core::looper::Command::Load(song(60.0), String::new())).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        host.player_off(60).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        // Another song's mix: different faders on a track and the master.
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(0, Key::Level, -9.0).unwrap();
        other.set_mixer(2, Key::Pan, -0.4).unwrap();
        other.set_mixer(crate::render::TRACKS as usize, Key::Level, -3.0).unwrap();
        // Its sound controls and organ differ too.
        other.set_sound(SoundSettings { reverb: 0.6, volume: 0.5, ..other.snapshot().sound }).unwrap();
        other.set_organ(OrganSettings { rotary: "fast".into(), ..other.snapshot().organ }).unwrap();
        let stored = other.song_mix().to_value();
        host.open_song_document(Some(song(64.0)), 96.0, Some(&stored), guard(&host)).unwrap();
        run(&mut renderer, &mut host, 80).expect("the renderer takes the song's mix");
        assert_eq!(host.song_mix().to_value(), stored);
        // And back to a mix of defaults (an empty song after the open one).
        let (_fresh_renderer, fresh) = self::host();
        host.open_song_document(None, 96.0, Some(&fresh.song_mix().to_value()), guard(&host)).unwrap();
        run(&mut renderer, &mut host, 80).expect("the renderer takes the default mix");
        assert_eq!(host.song_mix().mixer, fresh.song_mix().mixer);
        assert!(!host.stopped());
    }

    /// A whole mixer configuration the renderer refuses never stops audio:
    /// a before-start preparation sent after music glides there instead
    /// (the values apply), and refused values leave the mixer as it was,
    /// with a notice.
    #[test]
    fn a_refused_mixer_configuration_keeps_audio_running() {
        let (mut renderer, mut host) = host();
        run(&mut renderer, &mut host, 4).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        host.player_off(60).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(1, Key::Level, -7.0).unwrap();
        let wanted = other.music_settings().mixer;
        host.restore_mixer(wanted.clone(), true).unwrap();
        run(&mut renderer, &mut host, 80).expect("a late preparation glides, audio runs on");
        assert_eq!(host.music_settings().mixer, wanted);
        assert!(host.events.iter().any(|e| e["kind"] == "mixer-strips" && e["then"] == "glide"));
        // Values the renderer refuses: the mixer stays as it was, said plainly.
        let before = host.music_settings().mixer;
        let mut bad = [note_dsp::strip::Parameters { gain: 1.0, pan: 0.0, eq: [0.0; 3], cut: 0.0 }; crate::render::TRACKS as usize + 1];
        bad[0].gain = f64::NAN;
        host.send_mixer(crate::render::MixerControl::Strips { values: bad, initial: false }).unwrap();
        run(&mut renderer, &mut host, 40).expect("refused values do not stop audio");
        assert_eq!(host.music_settings().mixer, before);
        assert!(host.sound_snapshot().notice.is_some_and(|n| n.contains("mixer stays as it was")));
        host.player_on_normalized(64, 0.7).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        assert!(!host.stopped());
        assert_eq!(host.port.shared.fault.load(std::sync::atomic::Ordering::Acquire), 0, "no renderer fault");
    }

    /// A refused before-start configuration that waits for room in a full
    /// command queue (`Publish::Busy`) goes again as the mixer is when it
    /// goes, never as it was refused: a fader moved meanwhile keeps its
    /// place in the sound, as the Mixer shows it (second-pass review).
    #[test]
    fn a_retried_mixer_configuration_never_undoes_a_later_move() {
        let (mut renderer, mut host) = host();
        run(&mut renderer, &mut host, 4).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        host.player_off(60).unwrap();
        run(&mut renderer, &mut host, 40).unwrap();
        let (_other_renderer, mut other) = self::host();
        other.set_mixer(1, Key::Level, -7.0).unwrap();
        host.restore_mixer(other.music_settings().mixer, true).unwrap();
        let mut output = [0.0f32; crate::render::BLOCK * 2];
        // The renderer refuses it (it has played); the queue is full when
        // the host hears that, so the glide waits.
        renderer.output(&mut output, 2, false);
        while host.port.commands.sustain(false).is_ok() {}
        host.pump(host.now()).unwrap();
        assert!(host.strips_retry.is_some(), "the glide waits for room");
        // Room again, and the person moves the same fader before it goes.
        renderer.output(&mut output, 2, false);
        while host.port.capture.pop().is_ok() {}
        host.set_mixer(1, Key::Level, -3.0).unwrap();
        run(&mut renderer, &mut host, 20).unwrap();
        assert!(host.strips_retry.is_none());
        let glide = host
            .commands
            .iter()
            .rev()
            .find(|c| c["intent"]["operation"] == "strips" && c["intent"]["initial"] == false)
            .expect("the glide went")
            .clone();
        let want = crate::render::strip_parameters(&host.music_settings().mixer);
        assert_eq!(glide["intent"]["values"][1][0].as_f64(), Some(want[1].gain), "{glide}");
    }

    #[test]
    fn the_page_reports_its_scene() {
        let (_renderer, mut host) = host();
        assert_eq!(host.song_mix().scene, None);
        let revision = host.song_mix_revision();
        host.set_song_scene(&json!({"id": "night-passage"})).unwrap();
        assert_eq!(host.song_mix().scene, Some(json!({"id": "night-passage"})));
        assert_ne!(host.song_mix_revision(), revision);
        let again = host.song_mix_revision();
        host.set_song_scene(&json!({"id": "night-passage"})).unwrap();
        assert_eq!(host.song_mix_revision(), again, "the same scene is no change");
        assert!(host.set_song_scene(&json!("cloud")).is_err(), "a scene is an object");
        assert!(host.set_song_scene(&json!({"x": "y".repeat(70_000)})).is_err(), "within its cap");
    }
}
