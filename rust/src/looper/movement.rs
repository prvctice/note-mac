//! Recorded knob movement: what a recording pass takes from the hand, how it
//! joins the parts and what plays.
//!
//! A pass latches: from the first time a control is touched until the pass
//! ends, what was heard replaces the part's earlier movement of that control.
use super::*;
use crate::loop_format::{MoveLane, MAX_MOVE_LANES, MAX_MOVE_POINTS};

/// Closer together than this (seconds), a later value replaces the last one.
const SPACING: f64 = 0.01;
/// A knob that sat still longer than this moves on in a step, not a slow ramp.
const STILL: f64 = 0.06;

/// One control's movement in the running pass. `lane.points` starts with the
/// value before the touch and the first value, both at the touch.
#[derive(Clone, Debug)]
pub(super) struct Captured {
    lane: MoveLane,
    held: bool,
    /// The instrument whose pad or knob it is.
    instrument: String,
}

/// A control the running recording moved: where it stood before and where the
/// hand left it. `taken`: some part holds the movement.
#[derive(Clone, Debug)]
pub(super) struct Left {
    to: String,
    instrument: String,
    before: f64,
    value: f64,
    taken: bool,
}

/// The movement the song had before the running recording wrote any, by part
/// ([`Layer::key`]), and the first history step that could hold some of it.
#[derive(Clone, Debug)]
pub(super) struct Before {
    mark: u64,
    moves: BTreeMap<u64, Vec<MoveLane>>,
}

/// `points` between `lo` and `hi`, with the values they pass through at both.
pub(super) fn clip(lane: &MoveLane, lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    if lane.points.first().is_some_and(|p| p[0] < lo) {
        out.extend(lane.at(lo).map(|v| [lo, v]));
    }
    out.extend(lane.points.iter().filter(|p| p[0] >= lo && p[0] <= hi));
    if lane.points.last().is_some_and(|p| p[0] > hi) {
        out.extend(lane.at(hi).map(|v| [hi, v]));
    }
    out
}

/// Lay `new` over `layer`'s movement of the same control, from its first beat
/// to `end`; what stood before and after stays.
fn lay(layer: &mut Layer, to: &str, new: &[[f64; 2]], end: f64) {
    let (Some(&[first, _]), Some(&[_, last])) = (new.first(), new.last()) else {
        return;
    };
    let index = match layer.moves.iter().position(|l| l.to == to) {
        Some(index) => index,
        None if layer.moves.len() < MAX_MOVE_LANES => {
            layer.moves.push(MoveLane {
                to: to.to_owned(),
                points: vec![],
            });
            layer.moves.len() - 1
        }
        None => return,
    };
    let old = &layer.moves[index];
    let end = max(end, new[new.len() - 1][0]);
    let resume = old.at(end);
    let tail: Vec<_> = old
        .points
        .iter()
        .copied()
        .filter(|p| p[0] > end + 1e-9)
        .collect();
    let mut points: Vec<_> = old
        .points
        .iter()
        .copied()
        .filter(|p| p[0] < first - 1e-9)
        .collect();
    points.extend_from_slice(new);
    if resume.is_some() || !tail.is_empty() {
        if points[points.len() - 1][0] < end {
            points.push([end, last]);
        }
        points.extend(resume.filter(|&v| v != last).map(|v| [end, v]));
        points.extend(tail);
    }
    layer.moves[index].points = points;
    // A part a file could not hold would cost the whole song: thin instead.
    while layer.moves.iter().map(|l| l.points.len()).sum::<usize>() > MAX_MOVE_POINTS {
        let Some(longest) = layer.moves.iter_mut().max_by_key(|l| l.points.len()) else {
            break;
        };
        let count = longest.points.len();
        let mut i = 0;
        longest.points.retain(|_| {
            i += 1;
            i % 2 == 1 || i == count
        });
    }
}

impl State {
    /// The furthest beat the running pass moved a control at.
    pub(super) fn moves_reach(&self) -> f64 {
        self.pass()
            .into_iter()
            .flat_map(|p| &p.moves)
            .filter_map(|c| c.lane.points.last())
            .fold(f64::NEG_INFINITY, |end, p| max(end, p[0]))
    }
    /// Note what the song's movement was, before this recording writes any.
    fn remember_moves(&mut self) {
        if self.pass().is_none_or(|p| p.moves_before.is_some()) {
            return;
        }
        self.adopt_keys();
        let before = Before {
            mark: self.next_serial,
            moves: self
                .layers
                .iter()
                .filter(|l| !l.moves.is_empty())
                .map(|l| (l.key, l.moves.clone()))
                .collect(),
        };
        if let Some(pass) = self.transport.pass_mut() {
            pass.moves_before = Some(before);
        }
    }
    /// The pass's movement, for a part it just recorded.
    fn take_captured(&mut self) -> Vec<Captured> {
        if self.pass().is_none_or(|p| p.moves.is_empty()) {
            return vec![];
        }
        self.remember_moves();
        self.transport
            .pass_mut()
            .map_or_else(Vec::new, |p| std::mem::take(&mut p.moves))
    }
    /// Write the pass's movement into `layer`, up to where the part ends.
    pub(super) fn lay_moves(&mut self, layer: &mut Layer, end: f64) {
        let Some([lo, hi]) = layer.span else { return };
        let end = min(end, hi);
        for c in self.take_captured() {
            let points = clip(&c.lane, lo, end);
            lay(layer, &c.lane.to, &points, end);
            self.took(&c, !points.is_empty());
        }
    }
    /// Note whether a part took the pass's movement `c`.
    fn took(&mut self, c: &Captured, taken: bool) {
        let (Some(first), Some(last)) = (c.lane.points.first(), c.lane.points.last()) else {
            return;
        };
        let Some(pass) = self.transport.pass_mut() else {
            return;
        };
        match pass.left.iter_mut().find(|l| l.to == c.lane.to) {
            Some(left) => {
                left.value = last[1];
                left.taken |= taken;
            }
            None => pass.left.push(Left {
                to: c.lane.to.clone(),
                instrument: c.instrument.clone(),
                before: first[1],
                value: last[1],
                taken,
            }),
        }
    }
    /// The recording ends: a control whose movement no part took stays where
    /// the hand left it, as a turn outside a recording would leave it.
    /// Whether there was one.
    pub(super) fn leave_controls(&mut self) -> bool {
        let track = self.armed;
        let Some(pass) = self.transport.pass_mut() else {
            return false;
        };
        let mark = pass.mark;
        let mut left = std::mem::take(&mut pass.left);
        left.retain(|l| !l.taken && l.before != l.value);
        if left.is_empty() {
            return false;
        }
        let strip = loop_format::RackStrip::Track(track);
        let mut rack = self.racks.get(strip).cloned();
        let was = self
            .sound
            .as_ref()
            .and_then(|s| s.tracks.get(track))
            .cloned()
            .unwrap_or_default();
        let mut sound = was.clone();
        let mut turned = false;
        for l in left {
            let Some((unit, param)) = loop_format::rack_target(&l.to) else {
                let own = sound.controls.take();
                let mut own = own
                    .filter(|c| c.instrument == l.instrument)
                    .unwrap_or_else(|| loop_format::TrackControls {
                        instrument: l.instrument,
                        values: Default::default(),
                    });
                own.values.insert(l.to, l.value);
                sound.controls = Some(own);
                continue;
            };
            let units = rack.iter_mut().flat_map(|r| &mut r.units);
            for unit in units.filter(|u| u.id == unit) {
                unit.values.insert(param.to_owned(), l.value);
                turned = true;
            }
        }
        let before = turned.then(|| self.save());
        if turned {
            let tracks = self.config.tracks;
            self.racks.set(strip, rack, tracks);
        }
        let change = (sound != was).then(|| Change {
            track: Some(track),
            before: Setting::Sound(was),
            after: Setting::Sound(sound),
        });
        self.remember_left(change, before, mark);
        true
    }
    /// A pass without notes moves the parts it played over on its track.
    /// With no part there it belongs to none ([`State::leave_controls`]).
    /// Whether any part changed.
    pub(super) fn lay_moves_on_parts(&mut self, end: f64) -> bool {
        let captured = self.take_captured();
        let track = self.armed as f64;
        let Some(first) = captured
            .iter()
            .filter_map(|c| c.lane.points.first().map(|p| p[0]))
            .reduce(min)
        else {
            return false;
        };
        let mut taken = vec![false; captured.len()];
        for i in 0..self.layers.len() {
            let l = &self.layers[i];
            if l.track != track || l.audio.is_some() || !self.audible(l) {
                continue;
            }
            let Some([lo, hi]) = l.span else { continue };
            if first >= l.loop_end.unwrap_or(hi) || end <= lo {
                continue;
            }
            // Over a live loop's repeat, the movement belongs to the part's
            // own beats: every repeat plays the part as it is.
            let offset = if first >= hi {
                ((first - lo) / (hi - lo)).floor() * (hi - lo)
            } else {
                0.0
            };
            let until = min(end - offset, hi);
            for (c, taken) in captured.iter().zip(&mut taken) {
                let mut lane = c.lane.clone();
                lane.points.iter_mut().for_each(|p| p[0] -= offset);
                let points = clip(&lane, lo, until);
                if points.is_empty() {
                    continue;
                }
                lay(&mut self.layers[i], &lane.to, &points, until);
                *taken = true;
            }
        }
        for (c, &taken) in captured.iter().zip(&taken) {
            self.took(c, taken);
        }
        taken.contains(&true)
    }
    /// The controls still held as a pass wraps: they move on into the next.
    pub(super) fn held_moves(&self, at: f64) -> Vec<Captured> {
        self.pass()
            .into_iter()
            .flat_map(|p| &p.moves)
            .filter(|c| c.held)
            .filter_map(|c| {
                let value = c.lane.points.last()?[1];
                Some(Captured {
                    lane: MoveLane {
                        to: c.lane.to.clone(),
                        points: vec![[at, value], [at, value]],
                    },
                    held: true,
                    instrument: c.instrument.clone(),
                })
            })
            .collect()
    }
    /// The recording ends. When it kept both notes and movement, undo takes
    /// the movement off first: one more step, holding the song without it.
    pub(super) fn step_moves(&mut self, noted: bool) {
        let Some(before) = self
            .transport
            .pass_mut()
            .and_then(|p| p.moves_before.take())
        else {
            return;
        };
        if !noted || self.pass().is_some_and(|p| p.undone) {
            return;
        }
        self.adopt_keys();
        let without = |layers: &mut Vec<Layer>| {
            for l in layers {
                l.moves = before.moves.get(&l.key).cloned().unwrap_or_default();
            }
        };
        // Steps made while it recorded would bring the movement back.
        let made = self.undos.iter_mut().filter(|h| h.serial >= before.mark);
        for state in made.filter_map(|h| h.state.as_mut()) {
            without(&mut state.layers);
        }
        let mut saved = self.save();
        without(&mut saved.layers);
        if saved.layers != self.layers {
            self.remember("movement", Some(saved));
        }
    }
}

impl Looper {
    /// A hand moved control `to` of track `track` from `before` to `value`
    /// at `seconds`. True when the recording pass takes it as movement: the
    /// setting itself then stays as it was. `instrument`: whose pad or knob
    /// it is (empty: an effect's).
    #[allow(clippy::too_many_arguments)]
    pub fn capture_move(
        &self,
        seconds: f64,
        tempo: f64,
        track: usize,
        instrument: &str,
        to: &str,
        before: f64,
        value: f64,
    ) -> bool {
        let mut s = self.state.borrow_mut();
        if !s.recording()
            || s.midi_target() != Some(track)
            || s.waiting()
            || s.counting()
            || !seconds.is_finite()
            || !loop_format::valid_move(to, value)
            || !loop_format::valid_move(to, before)
        {
            return false;
        }
        let start = s.pass().map_or(0.0, |p| p.start.max(0.0));
        let (origin, time) = s
            .launch
            .map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let at = origin + (seconds - time) * tempo / 60.;
        let mut beat = if at < 0.0 { start } else { s.beat_in_pass(at) };
        if let Some([lo, hi]) = s.punch_window() {
            if beat < lo || beat >= hi {
                return false;
            }
        }
        beat = beat.clamp(0.0, MAX_BEATS);
        let Some(pass) = s.transport.pass_mut() else {
            return false;
        };
        let full = pass
            .moves
            .iter()
            .map(|c| c.lane.points.len())
            .sum::<usize>()
            >= MAX_MOVE_POINTS / 4;
        let Some(captured) = pass.moves.iter_mut().find(|c| c.lane.to == to) else {
            if pass.moves.len() >= MAX_MOVE_LANES {
                return false;
            }
            pass.moves.push(Captured {
                lane: MoveLane {
                    to: to.to_owned(),
                    points: vec![[beat, before], [beat, value]],
                },
                held: true,
                instrument: instrument.to_owned(),
            });
            return true;
        };
        captured.held = true;
        let points = &mut captured.lane.points;
        let n = points.len();
        let [last_beat, last] = points[n - 1];
        if value == last {
            return true;
        }
        let beat = max(beat, last_beat);
        let per_second = tempo / 60.0;
        if full || (n > 2 && beat - points[n - 2][0] < SPACING * per_second) {
            points[n - 1] = [beat, value];
        } else {
            if beat - last_beat > STILL * per_second {
                points.push([beat, last]);
            }
            points.push([beat, value]);
        }
        true
    }
    /// The hand let go of track `track`'s controls (all of them, or `to`):
    /// a pass that wraps no longer carries them on.
    pub fn release_moves(&self, track: usize, to: Option<&str>) {
        let mut s = self.state.borrow_mut();
        if s.midi_target() != Some(track) {
            return;
        }
        if let Some(pass) = s.transport.pass_mut() {
            for c in pass.moves.iter_mut() {
                if to.is_none_or(|to| c.lane.to == to) {
                    c.held = false;
                }
            }
        }
    }
    /// What recorded movement plays at `seconds`, part by part: a later
    /// call for the same control wins, as a later part does.
    pub fn moves_at(&self, seconds: f64, tempo: f64, mut play: impl FnMut(usize, &str, f64)) {
        let s = self.state.borrow();
        if s.move_layers.is_empty() || s.timer.is_none() || s.waiting() {
            return;
        }
        let (origin, time) = s
            .launch
            .map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let at = origin + (seconds - time) * (tempo + s.rate_trim) / 60.;
        if at < 0. || s.launch.is_some_and(|l| seconds < l.when) || !s.running() {
            return;
        }
        let beat = s.real(at);
        for &i in &s.move_layers {
            let Some(layer) = s.layers.get(i) else {
                continue;
            };
            if !s.audible(layer) {
                continue;
            }
            let Some(local) = layer.local_beat(beat) else {
                continue;
            };
            for lane in &layer.moves {
                if let Some(value) = lane.at(local) {
                    play(layer.track as usize, &lane.to, value);
                }
            }
        }
    }
    /// How much movement the running pass holds, for a host that keeps a
    /// recovery copy of it.
    pub fn pass_movement(&self) -> usize {
        let s = self.state.borrow();
        s.pass()
            .map_or(0, |p| p.moves.iter().map(|c| c.lane.points.len()).sum())
    }
    /// The cycle the transport is in: it changes when the song starts its
    /// loop again, or stops (a hand's hold on a knob ends there).
    pub fn move_cycle(&self) -> Option<i64> {
        let s = self.state.borrow();
        if !s.running() || s.timer.is_none() {
            return None;
        }
        let len = s.loop_len();
        Some(if s.looping && len > 0.0 {
            (s.beat / len).floor() as i64
        } else {
            0
        })
    }
}

impl Worker {
    pub(super) async fn region_clear_movement(&self, index: f64) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        {
            let mut s = self.state.borrow_mut();
            if s.recording() {
                return Ok(false);
            }
            if members.iter().all(|&i| s.layers[i].moves.is_empty()) {
                return Ok(false);
            }
            s.remember("movement", None);
            for i in members {
                s.layers[i].moves.clear();
            }
        }
        self.changed().await?;
        Ok(true)
    }
}
