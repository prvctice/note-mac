//! Undo steps for settings: what a hand chose on a track (its instrument,
//! sound, strip, Mute and Solo) and what the whole song has (its room, tempo
//! and Master, an instrument's own sound). The host applies a
//! setting the way a hand would; the looper only keeps the steps, in the one
//! history, and hands back what to apply on Undo and Redo.

use super::{Batch, History, InstrumentId, Response, Saved, State, HISTORY_STEPS};
use crate::loop_format::{FieldSound, TrackSound};
use crate::mixer::Strip;
use crate::music_settings::Sound;

/// Untimed continuous changes to one target closer together than this are one
/// step (a held key, a MIDI knob).
const JOIN_SECONDS: f64 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Mute(bool),
    Solo(bool),
    DrumMute(bool),
    DrumSolo(bool),
    /// The instrument, with the sound it had on the track.
    Instrument {
        id: InstrumentId,
        sound: TrackSound,
    },
    Sound(TrackSound),
    /// The song's shared room.
    Room(Option<FieldSound>),
    /// The track's strip in the Mixer (no track: the Master).
    Mix(Strip),
    /// The song's tempo.
    Tempo(f64),
    /// An instrument's own Release, Tone and Reverb, on every track it plays.
    Voice {
        id: InstrumentId,
        sound: Sound,
    },
}

impl Setting {
    fn continuous(&self) -> bool {
        matches!(
            self,
            Self::Sound(_) | Self::Room(_) | Self::Mix(_) | Self::Tempo(_) | Self::Voice { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// None: what the whole song has (the drums' latches, the room, the
    /// Master, the tempo, an instrument's own sound).
    pub track: Option<usize>,
    pub before: Setting,
    pub after: Setting,
}

/// A step of settings. Tracks are kept by identity, so a step follows its
/// track when tracks move.
#[derive(Clone, Debug)]
pub(super) struct Step {
    changes: Vec<Kept>,
    gesture: Option<u64>,
    at: f64,
}

impl Step {
    /// Whether `next` is more of this step: one gesture (all it changed),
    /// or untimed continuous changes to the same targets close together.
    fn takes(&self, next: &Step) -> bool {
        match (self.gesture, next.gesture) {
            (Some(a), Some(b)) => a == b,
            (None, None) => {
                next.at - self.at < JOIN_SECONDS
                    && self.changes.len() == next.changes.len()
                    && self
                        .changes
                        .iter()
                        .zip(&next.changes)
                        .all(|(a, b)| same_target(a, b) && b.1.continuous())
            }
            _ => false,
        }
    }
    fn join(&mut self, next: Step) {
        for new in next.changes {
            match self.changes.iter_mut().find(|kept| same_target(kept, &new)) {
                Some(kept) => kept.2 = new.2,
                None => self.changes.push(new),
            }
        }
        self.at = next.at;
    }
}

type Kept = (Option<u64>, Setting, Setting);

fn same_target(a: &Kept, b: &Kept) -> bool {
    a.0 == b.0
        && match (&a.1, &b.1) {
            (Setting::Voice { id: a, .. }, Setting::Voice { id: b, .. }) => a == b,
            (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
        }
}

impl State {
    /// Keep `changes` as one step, or as more of the last one. True: a new step.
    pub(super) fn remember_settings(
        &mut self,
        changes: Vec<Change>,
        gesture: Option<u64>,
        at: f64,
    ) -> bool {
        let changes = self.kept(changes);
        if changes.is_empty() {
            return false;
        }
        self.drum_gesture = None;
        self.rack_gesture = None;
        let next = Step {
            changes,
            gesture,
            at,
        };
        if self.joins_batch() {
            match self.undos.last_mut().map(|h| &mut h.setting) {
                Some(Some(step)) => step.join(next),
                Some(none) => *none = Some(Box::new(next)),
                None => {}
            }
            return false;
        }
        let open = self.redos.is_empty() && self.batch == Batch::Closed;
        if let Some(last) = self
            .undos
            .last_mut()
            .filter(|h| open && h.state.is_none())
            .and_then(|h| h.setting.as_mut())
        {
            if last.takes(&next) {
                last.join(next);
                // A drag back to where it began is no step.
                if last.changes.iter().all(|c| c.1 == c.2) {
                    self.undos.pop();
                }
                return false;
            }
        }
        let mut step = History::new("setting", None);
        step.setting = Some(Box::new(next));
        self.push_step(step);
        // Settings have their own room: they never push recorded work out.
        if self.undos.iter().filter(|h| h.state.is_none()).count() > HISTORY_STEPS {
            if let Some(oldest) = self.undos.iter().position(|h| h.state.is_none()) {
                self.undos.remove(oldest);
            }
        }
        true
    }
    /// The changes that are one, on their tracks' identities.
    fn kept(&self, changes: Vec<Change>) -> Vec<Kept> {
        changes
            .into_iter()
            .filter(|c| c.before != c.after)
            .map(|c| {
                let track = c.track.and_then(|t| self.ids.get(t).copied());
                (track, c.before, c.after)
            })
            .collect()
    }
    /// The knobs a recording left (`sound`, for the host to apply) and
    /// `before`, the song before its effects' knobs were written, if any
    /// were: part of the take's own step when it is on top (`mark`), else a
    /// step of their own.
    pub(super) fn remember_left(
        &mut self,
        sound: Option<Change>,
        before: Option<Saved>,
        mark: u64,
    ) {
        self.to_apply
            .extend(sound.iter().map(|c| (c.track, c.after.clone())));
        let changes = self.kept(sound.into_iter().collect());
        let setting = (!changes.is_empty()).then(|| {
            Box::new(Step {
                changes,
                gesture: None,
                // Nothing a hand does next is more of it.
                at: f64::NEG_INFINITY,
            })
        });
        if setting.is_none() && before.is_none() {
            return;
        }
        if let Some(take) = self
            .undos
            .last_mut()
            .filter(|h| h.kind == "pass" && h.serial >= mark && h.setting.is_none())
        {
            take.setting = setting;
            return;
        }
        let mut step = History::new("turn", before);
        step.setting = setting;
        self.push_step(step);
        self.trim();
    }
    /// What `step` leaves for the host to apply, on its tracks as they are now.
    pub(super) fn settings_of(&self, step: &Step, redo: bool) -> Vec<(Option<usize>, Setting)> {
        step.changes
            .iter()
            .filter_map(|(id, before, after)| {
                let track = match id {
                    Some(id) => Some(self.ids.iter().position(|x| x == id)?),
                    None => None,
                };
                Some((track, if redo { after } else { before }.clone()))
            })
            .collect()
    }
    pub(super) fn take_settings(&mut self) -> Response {
        Response::Settings(std::mem::take(&mut self.to_apply))
    }
}

impl super::Looper {
    /// Whether settings wait for the host to apply ([`super::Command::TakeSettings`]):
    /// what an undo or redo put back, or a control a recording left.
    pub fn settings_waiting(&self) -> bool {
        !self.state.borrow().to_apply.is_empty()
    }
}
