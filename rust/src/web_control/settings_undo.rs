//! Undo on the website for what a hand sets on a track or on the whole
//! song, as the desktop host's `settings_undo.rs`: each is the plain change
//! with a step kept in the looper's one history, and Undo and Redo bring the
//! step back here to be applied the way a hand would apply it.

use super::*;
use crate::drum_machine::StripChange;
use crate::loop_format::{FieldSound, SongSound, TrackSound};
use crate::looper::{Change, InstrumentId, Query, Setting};
use crate::music_settings::Sound;

#[derive(Clone, Copy)]
enum What {
    Mute,
    Solo,
    DrumMute,
    DrumSolo,
    Instrument,
    Sound,
    Room,
    /// A strip (no track: the Master).
    Mix,
    Tempo,
}
type Target = (What, Option<usize>);
/// Marks a run of taps among the gestures the page numbers.
const TAPS: u64 = 1 << 63;

impl WebControl {
    fn setting(&mut self, (what, track): Target) -> Result<Setting> {
        let t = track.unwrap_or(0);
        let drums = self
            .view
            .document
            .as_ref()
            .and_then(|d| d.drums.as_deref())
            .map_or((false, false), |m| (m.strip.mute, m.strip.solo));
        let place = self.view.publication.as_ref().and_then(|p| p.tracks.get(t));
        Ok(match what {
            What::Mute => Setting::Mute(place.is_some_and(|p| p.muted)),
            What::Solo => Setting::Solo(place.is_some_and(|p| p.soloed)),
            What::DrumMute => Setting::DrumMute(drums.0),
            What::DrumSolo => Setting::DrumSolo(drums.1),
            What::Instrument => Setting::Instrument {
                id: InstrumentId::from(self.plays(t)),
                sound: self.track_sound(t)?,
            },
            What::Sound => Setting::Sound(self.track_sound(t)?),
            What::Room => Setting::Room(self.song_sound()?.environment),
            What::Mix => Setting::Mix(
                self.mixer
                    .strips()
                    .get(track.unwrap_or(TRACK_COUNT))
                    .copied()
                    .ok_or("There is no such strip.")?,
            ),
            What::Tempo => Setting::Tempo(self.tempo),
        })
    }
    /// The instrument `track` plays: its own, else the player's.
    fn plays(&self, track: usize) -> &str {
        let own = self.view.instruments.get(track).and_then(Option::as_deref);
        own.unwrap_or(&self.selection)
    }
    fn song_sound(&mut self) -> Result<SongSound> {
        let Response::Sound(sound) = self.run_loop(Command::Query(Query::Sound))? else {
            return Err("The looper did not answer for the song's sound.".into());
        };
        Ok(sound.map(|s| *s).unwrap_or_default())
    }
    fn track_sound(&mut self, track: usize) -> Result<TrackSound> {
        Ok(self.song_sound()?.tracks.get(track).cloned().unwrap_or_default())
    }
    fn put_track_sound(&mut self, track: usize, sound: TrackSound) -> Result<()> {
        self.change_song_sound(|song| {
            if song.tracks.len() <= track {
                song.tracks.resize(track + 1, TrackSound::default());
            }
            song.tracks[track] = sound;
        })
    }
    fn put_room(&mut self, room: Option<FieldSound>) -> Result<()> {
        self.change_song_sound(|song| song.environment = room)
    }
    fn change_song_sound(&mut self, change: impl FnOnce(&mut SongSound)) -> Result<()> {
        let before = self.song_sound()?;
        let mut song = before.clone();
        change(&mut song);
        self.loop_command(Command::SetSound((!song.is_empty()).then_some(song)))?;
        let song = self.song_sound()?;
        if song != before {
            // Told once a call, as the whole call leaves it.
            self.ops.retain(|op| !matches!(op, Op::SongSound { .. }));
            let sound = (!song.is_empty()).then(|| Box::new(song));
            self.ops.push(Op::SongSound { sound });
        }
        Ok(())
    }
    /// Run `change` and keep what it changed among `targets` as one step.
    fn undoable<T>(
        &mut self,
        targets: &[Target],
        gesture: Option<u64>,
        change: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut before = Vec::with_capacity(targets.len());
        for &target in targets {
            before.push(self.setting(target)?);
        }
        let done = change(self)?;
        let mut changes = Vec::new();
        for (&target, before) in targets.iter().zip(before) {
            let after = self.setting(target)?;
            if before != after {
                changes.push(Change {
                    track: target.1,
                    before,
                    after,
                });
            }
        }
        self.remember(changes, gesture)?;
        Ok(done)
    }
    fn remember(&mut self, changes: Vec<Change>, gesture: Option<u64>) -> Result<()> {
        if !changes.is_empty() {
            let at = self.wall;
            self.loop_command(Command::RememberSettings {
                changes,
                gesture,
                at,
            })?;
        }
        Ok(())
    }

    // ===== What the page's messages do.

    pub(super) fn hand_loop(&mut self, command: Command) -> Result<Response> {
        let target = match command {
            Command::Mute(t, _) => (What::Mute, t),
            Command::Solo(t, _) => (What::Solo, t),
            _ => return self.loop_command(command),
        };
        let track = target.1;
        if !(track.fract() == 0.0 && (0.0..TRACK_COUNT as f64).contains(&track)) {
            return self.loop_command(command);
        }
        self.undoable(&[(target.0, Some(track as usize))], None, |c| {
            c.loop_command(command)
        })
    }
    pub(super) fn hand_drum(&mut self, edit: DrumEdit, gesture: Option<u64>) -> Result<Value> {
        // The edit that makes the song's drums is the looper's own step.
        let drums = self.view.document.as_ref().is_some_and(|d| d.drums.is_some());
        let latches = match &edit {
            DrumEdit::SetStrip { change } if drums && change.level.is_none() && change.pan.is_none() => [
                change.mute.map(|_| (What::DrumMute, None)),
                change.solo.map(|_| (What::DrumSolo, None)),
            ],
            _ => [None; 2],
        };
        let targets: Vec<Target> = latches.into_iter().flatten().collect();
        self.undoable(&targets, None, |c| c.drum_edit(edit, gesture))
    }
    /// An instrument chosen for `track` (`None`: the armed one): it opens as
    /// itself, without the last one's square. The pad and knobs name the
    /// instrument they belong to, which has them again when chosen again.
    pub(super) fn hand_instrument(&mut self, track: Option<usize>, id: &str) -> Result<()> {
        let at = track.unwrap_or_else(|| self.armed());
        self.undoable(&[(What::Instrument, Some(at)), (What::Mix, Some(at))], None, |c| {
            if c.plays(at) != id {
                // Another instrument opens as itself: with its own room.
                c.set_room(at, None, false);
                let controls = c.track_sound(at)?.controls;
                c.put_track_sound(at, TrackSound { controls, ..Default::default() })?;
            }
            c.set_track(at, id)
        })
    }
    pub(super) fn hand_mixer(
        &mut self,
        strip: usize,
        key: mixer::Key,
        value: f64,
        gesture: Option<u64>,
    ) -> Result<()> {
        let target = (What::Mix, Some(strip).filter(|&s| s < TRACK_COUNT));
        self.undoable(&[target], gesture, |c| c.set_mixer(strip, key, value))
    }
    pub(super) fn hand_tempo(&mut self, bpm: f64, gesture: Option<u64>) -> Result<()> {
        self.undoable(&[(What::Tempo, None)], gesture, |c| c.change_tempo(bpm))
    }
    /// A click action: a run of taps of the tempo is a step.
    pub(super) fn hand_click(&mut self, command: click::Command) -> Result<()> {
        if command != click::Command::TapTempo {
            return self.click_command(command).map(|_| ());
        }
        // A run's first tap changes nothing, so the run the controller
        // counts now is the one a tap that does belongs to.
        let run = Some(TAPS | self.controller.tap_run());
        self.undoable(&[(What::Tempo, None)], run, |c| {
            c.click_command(command).map(|_| ())
        })
    }
    /// The page changed the song's sound (its pad, knobs, square or room).
    pub fn hand_song_sound(&mut self, sound: Value, gesture: Option<u64>) -> Result<()> {
        let targets: Vec<Target> = (0..TRACK_COUNT)
            .map(|t| (What::Sound, Some(t)))
            .chain([(What::Room, None)])
            .collect();
        self.undoable(&targets, gesture, |c| c.set_song_sound(sound))
    }
    /// The page changed instrument `id`'s own Release, Tone and Reverb,
    /// which it keeps: only the step is kept here.
    pub(super) fn hand_voice(
        &mut self,
        id: &str,
        before: Sound,
        after: Sound,
        gesture: Option<u64>,
    ) -> Result<()> {
        let id = InstrumentId::from(id);
        let voice = |sound| Setting::Voice {
            id: id.clone(),
            sound,
        };
        let change = Change {
            track: None,
            before: voice(before),
            after: voice(after),
        };
        self.remember(vec![change], gesture)
    }

    /// Apply what an Undo or Redo brought back.
    pub(super) fn apply_settings(&mut self) -> Result<()> {
        let Response::Settings(settings) = self.run_loop(Command::TakeSettings)? else {
            return Err("The looper did not answer its undo step.".into());
        };
        // Strips last: putting an instrument back opens it as itself.
        let mut strips = Vec::new();
        for (track, setting) in settings {
            let t = track.unwrap_or(0);
            let latch = |mute, solo| DrumEdit::SetStrip {
                change: StripChange {
                    mute,
                    solo,
                    ..Default::default()
                },
            };
            match setting {
                Setting::Mute(on) => {
                    self.loop_command(Command::Mute(t as f64, on))?;
                }
                Setting::Solo(on) => {
                    self.loop_command(Command::Solo(t as f64, on))?;
                }
                Setting::DrumMute(on) => {
                    self.drum_edit(latch(Some(on), None), None)?;
                }
                Setting::DrumSolo(on) => {
                    self.drum_edit(latch(None, Some(on)), None)?;
                }
                Setting::Instrument { id, sound } => {
                    self.set_track(t, &String::from_utf16_lossy(&id.0))?;
                    self.put_track_sound(t, sound)?;
                }
                Setting::Sound(sound) => self.put_track_sound(t, sound)?,
                Setting::Room(room) => self.put_room(room)?,
                Setting::Mix(strip) => strips.push((track.unwrap_or(TRACK_COUNT), strip)),
                Setting::Tempo(bpm) => self.change_tempo(bpm)?,
                Setting::Voice { id, sound } => self.ops.push(Op::Voice {
                    id: String::from_utf16_lossy(&id.0),
                    attack: sound.attack,
                    release: sound.release,
                    brightness: sound.brightness,
                    reverb: sound.reverb,
                }),
            }
        }
        for (at, strip) in strips {
            for key in mixer::KEYS {
                // The Master has no pan.
                if let Some(value) = strip.value(key) {
                    self.set_mixer(at, key, value)?;
                }
            }
            self.set_room(at, strip.reverb, strip.reverb_added);
            self.set_mixer(at, mixer::Key::LowCut, strip.low_cut)?;
        }
        Ok(())
    }
}
