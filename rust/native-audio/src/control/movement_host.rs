//! Recorded knob movement on the control thread: what the parts play over the
//! song's own settings, and what a hand holds. A control is heard at what the
//! hand holds, else at its movement, else at the song's setting, which
//! playback never changes.
use super::{Host, Result};
use note_core::loop_format::{rack_target, Rack};
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq)]
struct Moved {
    track: usize,
    to: String,
    value: f64,
}
#[derive(Clone, Debug)]
struct Hold {
    moved: Moved,
    /// The drag it belongs to, while the hand is still on.
    gesture: Option<u64>,
    /// Let go in this cycle: it lasts until the loop starts again or stops.
    let_go: Option<i64>,
}
#[derive(Default)]
pub(super) struct Movement {
    playing: Vec<Moved>,
    held: Vec<Hold>,
}

impl Movement {
    fn playing(&self, track: usize) -> impl Iterator<Item = (&str, f64)> {
        self.playing
            .iter()
            .filter(move |m| m.track == track)
            .map(|m| (m.to.as_str(), m.value))
    }
    fn held(&self, track: usize) -> impl Iterator<Item = (&str, f64)> {
        self.held
            .iter()
            .filter(move |h| h.moved.track == track)
            .map(|h| (h.moved.to.as_str(), h.moved.value))
    }
    pub(super) fn played(&self, track: usize) -> impl Iterator<Item = (&str, f64)> {
        self.playing(track)
    }
    pub(super) fn hands(&self, track: usize) -> impl Iterator<Item = (&str, f64)> {
        self.held(track)
    }
    /// What every control that is not at its setting is heard at.
    fn heard(&self) -> Vec<Moved> {
        let mut out: Vec<Moved> = Vec::new();
        for moved in self
            .playing
            .iter()
            .chain(self.held.iter().map(|h| &h.moved))
        {
            match out
                .iter_mut()
                .find(|m| m.track == moved.track && m.to == moved.to)
            {
                Some(m) => m.value = moved.value,
                None => out.push(moved.clone()),
            }
        }
        out
    }
}

impl Host {
    /// Read what plays and what is still held, and move the held notes of
    /// every track whose controls changed. Racks follow in `sync_racks`.
    pub(super) fn sync_movement(&mut self) -> Result<()> {
        let before = self.movement.heard();
        let now = self.now();
        let mut playing: Vec<Moved> = Vec::new();
        let mut cycle = None;
        if let Some(l) = self.looping.as_ref().filter(|l| !l.disposed) {
            cycle = l.core().move_cycle();
            l.core().moves_at(now, l.tempo, |track, to, value| {
                match playing.iter_mut().find(|m| m.track == track && m.to == to) {
                    Some(m) => m.value = value,
                    None => playing.push(Moved {
                        track,
                        to: to.to_owned(),
                        value,
                    }),
                }
            });
        }
        self.movement.playing = playing;
        self.movement
            .held
            .retain(|h| cycle.is_some() && h.let_go.is_none_or(|c| Some(c) == cycle));
        self.follow_moves(&before)
    }
    /// The held notes follow every control heard differently from `before`.
    fn follow_moves(&mut self, before: &[Moved]) -> Result<()> {
        let after = self.movement.heard();
        for track in 0..crate::render::TRACKS as usize {
            let controls = |list: &[Moved]| -> Vec<Moved> {
                list.iter()
                    .filter(|m| m.track == track && rack_target(&m.to).is_none())
                    .cloned()
                    .collect()
            };
            if controls(before) != controls(&after) {
                self.refresh_wheel_pad(track)?;
            }
        }
        Ok(())
    }
    /// A hand moved control `to` of `track` from `before` to `value`
    /// (`gesture`: a drag still on it). True when the recording pass took it
    /// as movement, so the song's setting stays as it was. `instrument`:
    /// whose pad or knob it is (empty: an effect's).
    pub(super) fn hand_on(
        &mut self,
        track: usize,
        instrument: &str,
        to: &str,
        before: f64,
        value: f64,
        gesture: Option<u64>,
    ) -> bool {
        let at = self.strike_at().unwrap_or_else(|| self.now());
        let Some(l) = &self.looping else { return false };
        let captured = l
            .core()
            .capture_move(at, l.tempo, track, instrument, to, before, value);
        if captured && gesture.is_none() {
            l.core().release_moves(track, Some(to));
        }
        let cycle = l.core().move_cycle();
        if !captured {
            self.remember_turn(at, track, to, before, value);
        }
        let playing = self
            .movement
            .playing
            .iter()
            .any(|m| m.track == track && m.to == to);
        self.movement
            .held
            .retain(|h| h.moved.track != track || h.moved.to != to);
        // Held only over movement: without it the setting itself is heard.
        if let Some(cycle) = cycle.filter(|_| captured || playing) {
            self.movement.held.push(Hold {
                moved: Moved {
                    track,
                    to: to.to_owned(),
                    value,
                },
                gesture,
                let_go: gesture.is_none().then_some(cycle),
            });
        }
        captured
    }
    /// A drag let go: what it held stays until the loop starts again or
    /// stops, then movement plays on.
    pub fn release_hands(&mut self, gesture: u64) {
        let Some(l) = &self.looping else { return };
        let cycle = l.core().move_cycle();
        for h in &mut self.movement.held {
            if h.gesture == Some(gesture) {
                h.gesture = None;
                h.let_go = cycle;
                l.core().release_moves(h.moved.track, Some(&h.moved.to));
            }
        }
        self.movement
            .held
            .retain(|h| h.gesture.is_some() || h.let_go.is_some());
    }
    /// Hands off: an undo, a load or a change of tracks or instruments must
    /// be heard as it is.
    pub(super) fn drop_hands(&mut self) {
        self.movement.held.clear();
    }
    /// The pad and knob values heard in place of the song's own, per track.
    pub(super) fn moving_controls(&self) -> Vec<std::collections::BTreeMap<String, f64>> {
        let mut out = vec![std::collections::BTreeMap::new(); crate::render::TRACKS as usize];
        for m in self.movement.heard() {
            if rack_target(&m.to).is_none() {
                if let Some(track) = out.get_mut(m.track) {
                    track.insert(m.to, m.value);
                }
            }
        }
        if let Some((track, y)) = self.live_pad {
            if let Some(track) = out.get_mut(track) {
                track.insert("pad_y".into(), y);
            }
        }
        out
    }
    /// `stored`, track `track`'s rack, at the values heard now.
    pub(super) fn heard_rack<'a>(&self, track: usize, stored: &'a Rack) -> Cow<'a, Rack> {
        let mut rack = Cow::Borrowed(stored);
        for (to, value) in self
            .movement
            .playing(track)
            .chain(self.movement.held(track))
        {
            let Some((unit, param)) = rack_target(to) else {
                continue;
            };
            // Automation of the same control is what is heard.
            if self.automated(note_core::loop_format::RackStrip::Track(track), to) {
                continue;
            }
            // A lane for an effect that was removed is left alone.
            let Some(k) = stored.units.iter().position(|u| u.id == unit) else {
                continue;
            };
            rack.to_mut().units[k]
                .values
                .insert(param.to_owned(), value);
        }
        rack
    }
}

#[cfg(test)]
#[path = "movement_tests.rs"]
mod tests;
