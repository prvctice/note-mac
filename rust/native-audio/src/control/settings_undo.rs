//! Undo for what a hand sets on a track (its instrument, sound, strip, Mute
//! and Solo) and on the whole song (its room, tempo and Master, an
//! instrument's own Release, Tone and Reverb). Each `hand_*` is the plain
//! change with a step kept in the looper's history; Undo and Redo bring the
//! step back here and it is applied the way a hand would apply it.

use super::*;
use note_core::click_controller as click;
use note_core::drum_machine::{DrumEdit, StripChange};
use sound::{SoundAction, SoundTarget, SoundView};

const TRACKS: usize = crate::render::TRACKS as usize;
use note_core::looper::{Change, Command, InstrumentId, Query, Response, Setting};
use note_core::mixer::{Key, KEYS};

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
    /// The played instrument's own Release, Tone and Reverb.
    Voice,
}
/// Marks a run of taps among the gestures the page numbers.
const TAPS: u64 = 1 << 63;
type Target = (What, Option<usize>);

impl Host {
    fn setting(&mut self, (what, track): Target) -> Result<Option<Setting>> {
        let t = track.unwrap_or(0);
        self.adopt_stored_sound();
        let place = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .and_then(|p| p.tracks.get(t));
        let (muted, soloed) = place.map_or((false, false), |p| (p.muted, p.soloed));
        Ok(Some(match what {
            What::Mute => Setting::Mute(muted),
            What::Solo => Setting::Solo(soloed),
            What::DrumMute => Setting::DrumMute(self.drum_latches()?.is_some_and(|l| l.0)),
            What::DrumSolo => Setting::DrumSolo(self.drum_latches()?.is_some_and(|l| l.1)),
            What::Instrument => {
                let choice = self.instrument_for(bus::Owner::Loop(Some(t as u32)))?;
                Setting::Instrument {
                    id: InstrumentId::from(choice.id()),
                    sound: self.stored_track_sound(t),
                }
            }
            What::Sound => Setting::Sound(self.stored_track_sound(t)),
            What::Room => Setting::Room(self.sound_fields.room().cloned()),
            What::Mix => match self.mixer.strips().get(track.unwrap_or(TRACKS)) {
                Some(strip) => Setting::Mix(*strip),
                None => return Ok(None),
            },
            What::Tempo => Setting::Tempo(self.click_tempo()),
            What::Voice => Setting::Voice {
                id: InstrumentId::from(self.selected_choice().id()),
                sound: self.sound.into(),
            },
        }))
    }
    /// The drums' Mute and Solo (none: the song has no drums).
    fn drum_latches(&mut self) -> Result<Option<(bool, bool)>> {
        let Response::Drums(machine) = self.run_loop(Command::Query(Query::Drums))? else {
            return Err("The looper did not answer for its drums.".into());
        };
        Ok(machine.map(|m| (m.strip.mute, m.strip.solo)))
    }
    /// Run `change` and keep what it changed among `targets` as one step.
    fn undoable<T>(
        &mut self,
        targets: &[Target],
        gesture: Option<u64>,
        change: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        if self.looping.is_none() || self.stopped() {
            return change(self);
        }
        // A strip kept for undo names the room it has: following, it would
        // come back to whatever is played by then.
        for &(what, track) in targets {
            if let (What::Mix, Some(track)) = (what, track) {
                self.settle_room(track);
            }
        }
        let mut before = Vec::with_capacity(targets.len());
        for &target in targets {
            before.push(self.setting(target)?);
        }
        let done = change(self)?;
        self.flush_instrument_follow()?;
        let mut changes = Vec::new();
        for (&target, before) in targets.iter().zip(before) {
            if let (Some(before), Some(after)) = (before, self.setting(target)?) {
                if before != after {
                    changes.push(Change {
                        track: target.1,
                        before,
                        after,
                    });
                }
            }
        }
        if !changes.is_empty() {
            let at = self.wall;
            // The looper's own song sound first, so the step's track is in it.
            self.flush_sound_document()?;
            self.loop_command(Command::RememberSettings {
                changes,
                gesture,
                at,
            })?;
        }
        Ok(done)
    }
    /// A loop command from the page: Mute and Solo are steps.
    pub fn hand_loop(&mut self, command: Command) -> Result<Response> {
        let target = match command {
            Command::Mute(t, _) => (What::Mute, track_of(t)),
            Command::Solo(t, _) => (What::Solo, track_of(t)),
            _ => return self.loop_command(command),
        };
        if target.1.is_none() {
            return self.loop_command(command);
        }
        self.undoable(&[target], None, |h| h.loop_command(command))
    }
    /// A drum edit from the page: its Mute and Solo are steps as a track's
    /// are (every other drum edit already is one).
    pub fn hand_drum(
        &mut self,
        edit: DrumEdit,
        gesture: Option<u64>,
    ) -> Result<(Option<f64>, u64)> {
        let latch = matches!(&edit, DrumEdit::SetStrip { change }
            if change.level.is_none() && change.pan.is_none() && change.reverb.is_none());
        // The edit that makes the song's drums is the looper's own step.
        let step = latch && self.drum_latches()?.is_some();
        let latches = match &edit {
            DrumEdit::SetStrip { change } if step => [
                change.mute.map(|_| (What::DrumMute, None)),
                change.solo.map(|_| (What::DrumSolo, None)),
            ],
            _ => [None; 2],
        };
        let targets: Vec<Target> = latches.into_iter().flatten().collect();
        self.undoable(&targets, None, |h| h.drum_edit(edit, gesture))
    }
    /// An instrument chosen for `track` (`None`: the armed one).
    pub fn hand_instrument(&mut self, track: Option<usize>, choice: Choice) -> Result<()> {
        let at = track.unwrap_or_else(|| self.armed_track());
        if at >= TRACKS {
            return Err("There is no such track.".into());
        }
        self.settle_rooms();
        self.undoable(&[(What::Instrument, Some(at)), (What::Mix, Some(at))], None, |h| {
            let plays = h.instrument_for(bus::Owner::Loop(Some(at as u32)))?;
            if plays != choice && !h.track_is_audio(at) {
                h.open_track_sound(at)?;
            }
            match track {
                Some(t) => h.set_track_instrument(t, choice),
                None => h.select_instrument(choice),
            }
        })
    }
    fn track_is_audio(&self, track: usize) -> bool {
        self.looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .and_then(|p| p.tracks.get(track))
            .is_some_and(|t| t.kind.is_audio())
    }
    /// The played instrument's Release, Tone and Reverb. The monitor level
    /// that comes with them is no edit of the song.
    pub fn hand_voice(&mut self, sound: SoundSettings, gesture: Option<u64>) -> Result<()> {
        if self.sound.volume != sound.volume {
            let level = SoundSettings {
                volume: sound.volume,
                ..self.sound
            };
            self.edit_song_mix(|h| h.set_sound(level))?;
        }
        self.settle_rooms();
        let armed = self.looping.is_some().then(|| self.armed_track());
        let mut targets = vec![(What::Voice, None)];
        targets.extend(armed.map(|t| (What::Mix, Some(t))));
        self.undoable(&targets, gesture, |h| {
            h.edit_song_mix(|h| h.set_sound(sound))
        })
    }
    /// The song's tempo, by hand.
    pub fn hand_tempo(&mut self, bpm: f64, gesture: Option<u64>) -> Result<()> {
        self.undoable(&[(What::Tempo, None)], gesture, |h| h.change_loop_tempo(bpm))
    }
    /// A click action from the page: a run of taps of the tempo is a step.
    pub fn hand_click(&mut self, command: click::Command) -> Result<()> {
        if command != click::Command::TapTempo {
            return self.click_command(command).map(|_| ());
        }
        // A run's first tap changes nothing, so the run the controller
        // counts now is the one a tap that does belongs to.
        let run = Some(TAPS | self.click.tap_run());
        self.undoable(&[(What::Tempo, None)], run, |h| {
            h.click_command(command).map(|_| ())
        })
    }
    pub fn hand_sound(&mut self, action: SoundAction) -> Result<SoundView> {
        let (target, gesture) = match &action {
            SoundAction::Describe { .. } | SoundAction::LetGo { .. } => return self.sound(action),
            SoundAction::Drag {
                target, gesture, ..
            } => (*target, Some(*gesture)),
            SoundAction::Controls { target, .. }
            | SoundAction::Choose { target, .. }
            | SoundAction::Own { target, .. }
            | SoundAction::Axes { target, .. }
            | SoundAction::Set { target, .. }
            | SoundAction::Reset { target, .. } => (*target, None),
        };
        let target = match target {
            SoundTarget::Track(t) if t < TRACKS => (What::Sound, Some(t)),
            SoundTarget::Track(_) => return self.sound(action),
            SoundTarget::Song => (What::Room, None),
        };
        self.undoable(&[target], gesture, |h| h.sound(action))
    }
    /// A fader, pan or EQ.
    pub fn hand_mixer(
        &mut self,
        strip: usize,
        key: Key,
        value: f64,
        gesture: Option<u64>,
    ) -> Result<()> {
        if key == Key::Reverb {
            self.settle_rooms();
        }
        self.undoable(&[strip_target(strip)], gesture, |h| {
            h.edit_song_mix(|h| h.set_mixer(strip, key, value))
        })
    }
    pub fn hand_reset_mixer(&mut self, strip: Option<usize>) -> Result<()> {
        let targets: Vec<Target> = (0..=TRACKS)
            .filter(|&s| strip.is_none_or(|only| only == s))
            .map(strip_target)
            .collect();
        self.undoable(&targets, None, |h| {
            h.edit_song_mix(|h| h.reset_mixer(strip))
        })
    }
    /// Apply what an Undo or Redo brought back, or a take left. What cannot
    /// be brought back is said, and the rest is.
    pub(super) fn apply_settings(&mut self) -> Result<()> {
        let Response::Settings(settings) = self.run_loop(Command::TakeSettings)? else {
            return Err("The looper did not answer its undo step.".into());
        };
        // Strips last: putting an instrument or its sound back gives the
        // track that instrument's room, the strip the room it had.
        let mut strips = Vec::new();
        for (track, setting) in settings {
            let t = track.unwrap_or(0);
            match setting {
                Setting::Mute(on) => {
                    self.loop_command(Command::Mute(t as f64, on))?;
                }
                Setting::Solo(on) => {
                    self.loop_command(Command::Solo(t as f64, on))?;
                }
                Setting::DrumMute(on) => {
                    let change = StripChange {
                        mute: Some(on),
                        ..Default::default()
                    };
                    self.drum_edit(DrumEdit::SetStrip { change }, None)?;
                }
                Setting::DrumSolo(on) => {
                    let change = StripChange {
                        solo: Some(on),
                        ..Default::default()
                    };
                    self.drum_edit(DrumEdit::SetStrip { change }, None)?;
                }
                Setting::Instrument { id, sound } => {
                    let id = String::from_utf16_lossy(&id.0);
                    let Some(choice) =
                        Choice::from_id(&id).filter(|_| !self.library_instrument_gone(&id))
                    else {
                        let present = self.instrument_for(bus::Owner::Loop(Some(t as u32)))?;
                        let present = self.choice_name(&present);
                        self.refuse_audio(format!(
                            "The earlier instrument is no longer here. Track {} keeps {present}.",
                            t + 1
                        ));
                        continue;
                    };
                    if t == self.armed_track() {
                        self.select_instrument(choice)?;
                    } else {
                        self.set_track_instrument(t, choice)?;
                    }
                    self.flush_instrument_follow()?;
                    self.restore_track_sound(t, sound)?;
                }
                Setting::Sound(sound) => self.restore_track_sound(t, sound)?,
                Setting::Room(room) => self.restore_room(room)?,
                Setting::Mix(strip) => strips.push((track.unwrap_or(TRACKS), strip)),
                Setting::Tempo(bpm) => self.change_loop_tempo(bpm)?,
                Setting::Voice { id, sound } => {
                    if let Some(choice) = Choice::from_id(&String::from_utf16_lossy(&id.0)) {
                        self.edit_song_mix(|h| h.restore_voice(choice, sound.into()))?;
                    }
                }
            }
        }
        for (at, strip) in strips {
            self.restore_strip(at, strip)?;
        }
        Ok(())
    }
    fn restore_strip(&mut self, at: usize, strip: note_core::mixer::Strip) -> Result<()> {
        for key in KEYS {
            // The Master has no pan.
            let Some(value) = strip.value(key) else {
                continue;
            };
            self.edit_song_mix(|h| h.set_mixer(at, key, value))?;
        }
        self.edit_song_mix(|h| h.set_mixer(at, Key::LowCut, strip.low_cut))?;
        self.edit_song_mix(|h| {
            if h.mixer.set_room(at, strip.reverb, strip.reverb_added) {
                h.settings_changed()?;
                h.sync_rooms()?;
            }
            Ok(())
        })
    }
}

fn strip_target(strip: usize) -> Target {
    (What::Mix, Some(strip).filter(|&s| s < TRACKS))
}

fn track_of(t: f64) -> Option<usize> {
    (t.fract() == 0.0 && t >= 0.0 && t < TRACKS as f64).then_some(t as usize)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
