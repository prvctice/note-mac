//! The bass that follows the chords (`chords::bass`), recorded beside them on
//! a track of its own.
//!
//! What it plays waits in the running [`Pass`], in the transport's own beats,
//! until the pass is kept: then it becomes a part on the bass's track just
//! after the chords become one on theirs, inside the same undo step. A pass
//! that keeps no chords keeps no bass.
use super::*;
use crate::chords::bass::NEAR;

/// Said once a take has ended without its bass.
const NO_TRACK: &str = "The bass was not recorded: every track is in use.";
/// As many notes as a pass keeps of the player's.
const MOST: usize = 4096;

/// A note of the bass, from and to in the transport's beats.
#[derive(Clone, Copy, Debug)]
struct Played {
    from: f64,
    to: f64,
    midi: f64,
    velocity: f64,
}
/// The bass of a running pass.
#[derive(Clone, Debug, Default)]
pub(super) struct Take {
    sound: Option<InstrumentId>,
    open: Option<Played>,
    notes: Vec<Played>,
    /// The track this recording puts it on, once a part is kept.
    track: Option<usize>,
}
impl Take {
    fn close(&mut self, at: f64) {
        if let Some(note) = self.open.take() {
            if at - note.from > 1e-3 && self.notes.len() < MOST {
                self.notes.push(Played { to: at, ..note });
            }
        }
    }
}

impl State {
    /// The pass ended at the transport's beat `until`: the bass it played
    /// becomes a part (a take when `lap`), if `kept` says its chords did.
    /// `cycle` is as in [`State::add_layer`].
    pub(super) fn keep_bass(&mut self, until: f64, kept: bool, cycle: Option<f64>, lap: bool) {
        let (length, first) = (self.length, self.mode() == Mode::Recording);
        let Some(pass) = self.transport.pass_mut() else { return };
        let take = &mut pass.bass;
        // A note still sounding goes on into the next pass as its own.
        let held = take.open;
        take.close(until);
        take.open = held.filter(|n| n.from < until).map(|n| Played { from: until, ..n }).or(held);
        let (played, later): (Vec<_>, Vec<_>) = take.notes.drain(..).partition(|n| n.from < until - 1e-9);
        take.notes = later;
        let Some(sound) = take.sound.clone().filter(|_| kept && !played.is_empty()) else { return };
        // Kept by the rules a played note is (`record_note`).
        let chords = std::mem::take(&mut self.draft);
        for n in played {
            let end = n.to.min(until);
            // A first take stopped just past a bar line ends there.
            let end = if first { end.min(length) } else { end };
            if end - n.from > 1e-3 {
                self.record_note(LoopNote {
                    id: 0.0,
                    beat: self.real(n.from),
                    duration: max(0.02, self.span(end - n.from)),
                    midi: n.midi,
                    velocity: n.velocity,
                    raw: None,
                });
            }
        }
        let notes = std::mem::replace(&mut self.draft, chords);
        if notes.is_empty() {
            return;
        }
        let Some(track) = self.bass_track(&sound) else {
            // A take that Undo is ending has nothing to say of itself.
            let undone = self.pass().is_some_and(|p| p.undone);
            self.unsaid = Some(NO_TRACK).filter(|_| !undone);
            return;
        };
        let take = lap || self.pass().is_some_and(|p| p.runs[track].group != 0.0);
        let armed = std::mem::replace(&mut self.armed, track);
        self.add_layer(notes, take, cycle);
        self.armed = armed;
    }
    /// The track the bass records on: this recording's own, else an empty one
    /// already set to its instrument, else a new one. None when the song has
    /// no room for another.
    fn bass_track(&mut self, sound: &InstrumentId) -> Option<usize> {
        let used = self.tracks_in_use();
        let set = |s: &Self, t: usize| {
            t < used && t != s.armed && !s.kinds[t].is_audio() && s.inst[t].as_ref() == Some(sound)
        };
        let own = self.pass().and_then(|p| p.bass.track).filter(|t| set(self, *t));
        let empty = || (0..used).find(|t| set(self, *t) && !self.layers.iter().any(|l| l.track == *t as f64));
        let track = match own.or_else(empty) {
            Some(track) => track,
            None if self.config.variable_tracks && used < self.config.tracks => {
                self.reset_track(used);
                self.use_tracks(used + 1);
                self.inst[used] = Some(sound.clone());
                used
            }
            None => return None,
        };
        if let Some(pass) = self.transport.pass_mut() {
            pass.bass.track = Some(track);
        }
        Some(track)
    }
}

impl Looper {
    /// The transport's beat at `seconds` while it runs (before zero in a
    /// count-in), and the loop as its first beat and length.
    pub fn bass_clock(&self, seconds: f64, bpm: f64) -> (Option<f64>, Option<(f64, f64)>) {
        let s = self.state.borrow();
        let runs = s.timer.is_some() && (s.length != 0.0 || s.mode() == Mode::Recording) && !s.waiting();
        let (beat, at) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let beat = runs.then(|| beat + (seconds - at) * (bpm + s.rate_trim) / 60.0);
        (beat, (s.looping && s.length > 0.0).then(|| (s.loop_lo(), s.loop_len())))
    }
    /// The bass struck a note at `seconds` (`None`: it let go), on the
    /// instrument `sound`. A recording pass takes it.
    pub fn capture_bass(&self, note: Option<(u8, f64)>, seconds: f64, bpm: f64, sound: &str) {
        let mut s = self.state.borrow_mut();
        if !s.recording() || s.midi_target().is_none() || !seconds.is_finite() {
            return;
        }
        // The take keeps nothing before it began, nor a lap what was played
        // before the loop came round.
        let start = if s.waiting() {
            0.0
        } else if s.length > 0.0 && s.looping {
            s.pass().map_or(0.0, |p| p.cycle * s.loop_len())
        } else {
            s.count_to().unwrap_or(0.0)
        };
        let start = max(start, s.count_to().unwrap_or(start));
        let at = if s.waiting() { start } else { max(start, s.beat + (seconds - s.last_time) * bpm / 60.0) };
        let Some(pass) = s.transport.pass_mut() else { return };
        let take = &mut pass.bass;
        let Some((midi, velocity)) = note else {
            return take.close(at);
        };
        take.close(at);
        // A chord a moment late finds the last one's root just struck: the
        // recording has the new root in its place.
        let struck = take.notes.pop_if(|last| at - last.from < NEAR * bpm / 60.0);
        let from = struck.map_or(at, |last| last.from);
        take.sound = Some(InstrumentId::from(sound));
        take.open = Some(Played { from, to: from, midi: f64::from(midi), velocity });
    }
    /// The notes track `track` plays now, as the ruler's beats from and to.
    pub fn played_notes(&self, track: usize) -> Vec<(f64, f64)> {
        let s = self.state.borrow();
        let mut budget = loop_format::repeat_budget(&s.layers);
        let mut notes = vec![];
        for l in &s.layers {
            if l.track == track as f64 && (l.group.is_none() || l.active == Some(true)) {
                notes.extend(loop_format::sounding_notes(l, &mut budget).map(|(_, n)| (n.beat, n.beat + n.duration)));
            }
        }
        notes
    }
}

#[cfg(test)]
#[path = "bass_tests.rs"]
mod tests;
