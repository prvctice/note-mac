//! Section moves: a range of bars across every track, taken as one thing.
//! Each operation is a map from the song's old time to its new time, made of
//! pieces that each move by one amount. Everything placed in time goes through
//! the same map: parts (their notes, audio, recorded movement), the drums'
//! chain and every automation lane.

use super::*;
use loop_format::{Layer, LoopNote, MAX_BEATS, MAX_NOTES};

/// A range on the ruler moved, repeated, opened or removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum SectionOp {
    /// The range starts at another bar line; what it passes closes over.
    Move,
    /// The range again, right after itself.
    Duplicate,
    /// As many empty bars as the range, where it starts.
    Insert,
    /// The range goes, and what follows closes the gap.
    Delete,
}

const END: f64 = 4.0 * MAX_BEATS;
/// The width of a jump in an automation curve (its points may not share a
/// beat).
const JUMP: f64 = 1e-6;

/// The old stretch `from`–`to` moves by `shift` beats.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    from: f64,
    to: f64,
    shift: f64,
}

/// The map of an operation on `a`–`b` (`dest`: where a moved range goes, an
/// old beat outside it); `None` when there is nothing to do.
fn pieces(op: SectionOp, a: f64, b: f64, dest: f64) -> Option<Vec<Piece>> {
    let n = b - a;
    let p = |from: f64, to: f64, shift: f64| Piece { from, to, shift };
    let list = match op {
        SectionOp::Delete => vec![p(0.0, a, 0.0), p(b, END, -n)],
        SectionOp::Insert => vec![p(0.0, a, 0.0), p(a, END, n)],
        SectionOp::Duplicate => vec![p(0.0, b, 0.0), p(a, b, n), p(b, END, n)],
        SectionOp::Move if dest < a => vec![p(0.0, dest, 0.0), p(a, b, dest - a), p(dest, a, n), p(b, END, 0.0)],
        SectionOp::Move if dest > b => vec![p(0.0, a, 0.0), p(b, dest, -n), p(a, b, dest - n - a), p(dest, END, 0.0)],
        SectionOp::Move => return None,
    };
    Some(list.into_iter().filter(|p| p.to - p.from > 1e-9).collect())
}

/// The stretches of `start`–`end` as the pieces carry them, neighbours that
/// move together joined again.
fn cuts(map: &[Piece], start: f64, end: f64) -> Vec<Piece> {
    let mut out: Vec<Piece> = map
        .iter()
        .map(|p| Piece { from: p.from.max(start), to: p.to.min(end), shift: p.shift })
        .filter(|p| p.to - p.from > 1e-9)
        .collect();
    out.sort_by(|x, y| x.from.total_cmp(&y.from).then(x.shift.total_cmp(&y.shift)));
    let mut joined: Vec<Piece> = vec![];
    for piece in out {
        match joined.iter_mut().find(|j| (j.to - piece.from).abs() < 1e-9 && (j.shift - piece.shift).abs() < 1e-9) {
            Some(j) => j.to = piece.to,
            None => joined.push(piece),
        }
    }
    joined
}

/// Whether a cut takes all of `start`–`end`.
fn whole(cut: &Piece, start: f64, end: f64) -> bool {
    (cut.from - start).abs() < 1e-9 && (cut.to - end).abs() < 1e-9
}

/// An automation curve carried by the pieces: its value at each cut is kept,
/// and new empty bars hold the value they were opened at.
fn curve(points: &[[f64; 2]], map: &[Piece]) -> Vec<[f64; 2]> {
    if points.is_empty() {
        return vec![];
    }
    let value = |beat: f64| f64::from(loop_format::volume_at(points, beat));
    let mut order: Vec<&Piece> = map.iter().collect();
    order.sort_by(|x, y| (x.from + x.shift).total_cmp(&(y.from + y.shift)));
    // Each point, and whether a cut added it (only those may be dropped).
    let mut out: Vec<([f64; 2], bool)> = vec![];
    let mut push = |beat: f64, v: f64, added: bool| {
        if out.last().is_none_or(|(p, _)| beat > p[0] + JUMP / 2.0) {
            out.push(([beat, v], added));
        }
    };
    for p in order {
        let start = p.from + p.shift;
        let own = points.iter().find(|q| (q[0] - p.from).abs() < 1e-9);
        push(start, own.map_or_else(|| value(p.from), |q| q[1]), own.is_none());
        for q in points.iter().filter(|q| q[0] > p.from + 1e-9 && q[0] < p.to - 1e-9) {
            push(q[0] + p.shift, q[1], false);
        }
        if p.to < END {
            push(p.to + p.shift - JUMP, value(p.to - JUMP), true);
        }
    }
    // Drop the added points the line runs through anyway.
    let mut i = 0;
    while i < out.len() {
        let (point, added) = out[i];
        let before = i.checked_sub(1).map(|j| out[j].0);
        let after = out.get(i + 1).map(|p| p.0);
        let straight = match (before, after) {
            (Some(x), Some(y)) => {
                let at = x[1] + (y[1] - x[1]) * ((point[0] - x[0]) / (y[0] - x[0]));
                (at - point[1]).abs() < 1e-5
            }
            // Before the first point and after the last the curve holds.
            (None, Some(y)) => (y[1] - point[1]).abs() < 1e-5,
            (Some(x), None) => (x[1] - point[1]).abs() < 1e-5,
            (None, None) => false,
        };
        if added && straight {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out.into_iter().map(|(p, _)| [p[0].clamp(0.0, MAX_BEATS), p[1]]).collect()
}

/// A note of `layer` moved by `shift` beats. Only one a left trim hides may
/// lie before the song (as when the part itself is moved): a note played early
/// and quantized onto the first beat keeps to the song's start.
fn moved(layer: &Layer, note: &LoopNote, shift: f64) -> LoopNote {
    let earliest = if layer.before_trim(note) { -MAX_BEATS } else { 0.0 };
    let at = |beat: f64| (beat + shift).clamp(earliest, MAX_BEATS);
    LoopNote { beat: at(note.beat), raw: note.raw.map(at), ..note.clone() }
}

/// The part of `layer` that `cut` carries, at its new place (`[s, e]`: the
/// layer's span).
fn fragment(layer: &Layer, [s, e]: [f64; 2], cut: Piece) -> Layer {
    let Piece { from, to, shift } = cut;
    let notes: Vec<LoopNote> = layer
        .notes
        .iter()
        .filter(|n| {
            // A note a trim hides goes with the end of the part it is past.
            let at = n.beat.clamp(s, (e - 1e-9).max(s));
            at >= from - 1e-9 && at < to - 1e-9
        })
        .map(|n| {
            let mut n = n.clone();
            // Cut at an edge inside the part: it ends where its bars do.
            if to < e - 1e-9 && n.beat + n.duration > to {
                n.duration = (to - n.beat).max(1.0 / 64.0);
            }
            moved(layer, &n, shift)
        })
        .collect();
    let audio = layer.audio.as_ref().map(|clip| {
        let mut clip = clip.clone();
        if from > s + 1e-9 {
            clip = clip.halves(from).1;
        }
        if to < e - 1e-9 {
            clip = clip.halves(to).0;
        }
        clip.at += shift;
        clip
    });
    Layer {
        track: layer.track,
        notes,
        wheels: layer.shifted_wheels(shift, layer.trimmed == Some(true)),
        moves: layer.shifted_moves(shift, layer.trimmed == Some(true)),
        group: layer.group,
        take: layer.take,
        active: layer.active,
        span: Some([from + shift, (to + shift).min(MAX_BEATS)]),
        trimmed: layer.trimmed,
        audio,
        ..Layer::default()
    }
}

impl Worker {
    /// Move, duplicate, insert or delete the bars on the cycle range, on
    /// every track at once, as one undo step. `to`: where a moved range is
    /// to start. With no range set it is the whole song, as the ruler shows it.
    /// Refused while recording or past the song's limits.
    pub(super) async fn section(&self, op: SectionOp, to: Option<f64>) -> Result<bool> {
        let bar = self.bar().await?;
        let plan = {
            let s = self.state.borrow();
            if s.recording() || s.length <= 0.0 {
                return Ok(false);
            }
            // The song in whole bars: a new time signature can leave it
            // ending inside one.
            let end = loop_format::bar_length(s.length, bar).min(MAX_BEATS);
            // The bar on the ruler, on its bar lines (the drums' chain can
            // only move by whole bars): the whole song while no range is set.
            let range = match s.cycle {
                Some(c) => normalized_cycle(c.start, c.end, bar),
                None => Some(Cycle { start: 0.0, end }),
            };
            let Some(range) = range else {
                return Ok(false);
            };
            let (a, b) = (range.start, range.end);
            let n = b - a;
            // Where a moved range is to start, and the old beat it goes in
            // at: earlier, that bar line; later, past as much as it passes.
            let (start, dest) = match (op, to) {
                (SectionOp::Move, Some(to)) if to.is_finite() => {
                    let start = (to / bar).round().max(0.0) * bar;
                    if (start - a).abs() < 1e-9 {
                        return Ok(false);
                    }
                    (start, if start < a { start } else { start + n })
                }
                (SectionOp::Move, _) => return Ok(false),
                _ => (a, 0.0),
            };
            // Nothing lies past the end to delete, and a song keeps a bar.
            if n <= 0.0 || op == SectionOp::Delete && (a >= end || a <= 0.0 && b >= end) {
                return Ok(false);
            }
            let Some(map) = pieces(op, a, b, dest) else {
                return Ok(false);
            };
            let length = match op {
                SectionOp::Delete => (end - (b.min(end) - a)).max(bar),
                SectionOp::Insert | SectionOp::Duplicate => end.max(a) + n,
                SectionOp::Move => end.max(b).max(start + n),
            };
            let cycle = match op {
                SectionOp::Move => Some(Cycle { start, end: start + n }),
                SectionOp::Duplicate => Some(Cycle { start: b, end: b + n }),
                SectionOp::Insert => Some(range),
                SectionOp::Delete => (a < length).then(|| Cycle { start: a, end: b.min(length) }),
            };
            if length > MAX_BEATS {
                return Ok(false);
            }
            (map, length, cycle)
        };
        let (map, length, cycle) = plan;
        let before = self.state.borrow().save();
        let place = self.leave_place().await?;
        let (done, emptied) = {
            let mut s = self.state.borrow_mut();
            let parts = !s.layers.is_empty();
            let kept = (s.layers.clone(), s.next_group, s.next_id);
            let fits = s.carry(&map, bar);
            if fits {
                s.remember("section", Some(before));
                s.length = length;
                s.cycle = cycle;
            } else {
                (s.layers, s.next_group, s.next_id) = kept;
            }
            (fits, parts && s.layers.is_empty())
        };
        if !done {
            return Ok(false);
        }
        // The deleted bars held every part, as when the last one is deleted:
        // an empty song, or its drums alone.
        if !self.state.borrow().has_music() {
            self.empty(String::new(), false).await?;
            return Ok(true);
        }
        self.fix_cycle().await?;
        self.state.borrow_mut().rebuild();
        self.take_place(place).await?;
        if emptied {
            self.fit_drums().await?;
        }
        self.state.borrow_mut().last_published = -1.0;
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
}

impl State {
    /// Put everything placed in time through the map; false (with the layers
    /// to be put back) when the result would pass a limit of the song.
    fn carry(&mut self, map: &[Piece], bar: f64) -> bool {
        // A live loop that a cut or a move would tear becomes its repeats,
        // as parts of their own.
        loop {
            let torn = (0..self.layers.len()).find(|&i| {
                let l = &self.layers[i];
                let (Some([s, _]), Some(end)) = (l.span, l.loop_end) else {
                    return false;
                };
                !cuts(map, s, end).iter().all(|c| whole(c, s, end))
            });
            let Some(i) = torn else { break };
            let members = self.group_members(i);
            self.materialize(&members);
        }
        let mut layers = vec![];
        // A take group's pieces are groups of their own.
        let mut groups: Vec<(u64, u64, u64, Option<f64>)> = vec![];
        let old = std::mem::take(&mut self.layers);
        // Stretches of a take group whose playing take has nothing there: the
        // other takes go too, rather than one of them starting to sound.
        let silent = |group: f64, cut: Piece| {
            old.iter().filter(|l| l.group == Some(group) && l.active == Some(true)).all(|l| {
                let span = l.span.unwrap_or([0.0, MAX_BEATS]);
                let (from, to) = (cut.from.max(span[0]), cut.to.min(span[1]));
                to - from <= 1e-9 || {
                    let part = fragment(l, span, Piece { from, to, shift: cut.shift });
                    part.notes.is_empty() && part.audio.is_none()
                }
            })
        };
        for layer in &old {
            let Some([s, e]) = layer.span else {
                layers.push(layer.clone());
                continue;
            };
            let end = layer.loop_end.unwrap_or(e);
            let pieces = cuts(map, s, end);
            // Whole where it was, or moved whole: the part itself, its loop
            // and its name kept. Duplicated whole: the part and a copy.
            if !pieces.is_empty() && pieces.iter().all(|c| whole(c, s, end)) {
                for (k, c) in pieces.iter().enumerate() {
                    let mut part = layer.clone();
                    if c.shift != 0.0 {
                        for n in &mut part.notes {
                            *n = moved(layer, n, c.shift);
                        }
                        part.wheels = layer.shifted_wheels(c.shift, layer.trimmed == Some(true));
                        part.moves = layer.shifted_moves(c.shift, layer.trimmed == Some(true));
                        part.span = Some([s + c.shift, e + c.shift]);
                        part.loop_end = layer.loop_end.map(|v| v + c.shift);
                        if let Some(clip) = &mut part.audio {
                            clip.at += c.shift;
                        }
                    }
                    if k > 0 {
                        part.key = 0;
                        for n in &mut part.notes {
                            n.id = self.next_id;
                            self.next_id += 1.0;
                        }
                        if let Some(group) = part.group {
                            part.group = Some(self.group_for(&mut groups, group, c));
                        }
                    }
                    layers.push(part);
                }
                continue;
            }
            let mut first = true;
            let group = layer.group.filter(|g| *g != 0.0);
            for c in pieces {
                let mut part = fragment(layer, [s, e], c);
                if part.notes.is_empty() && part.audio.is_none() {
                    continue;
                }
                if let Some(group) = group {
                    if silent(group, c) {
                        continue;
                    }
                    part.group = Some(self.group_for(&mut groups, group, &c));
                }
                // The first piece keeps the part's name and its notes' ids.
                if first {
                    part.key = layer.key;
                    first = false;
                } else {
                    for n in &mut part.notes {
                        n.id = self.next_id;
                        self.next_id += 1.0;
                    }
                }
                layers.push(part);
            }
        }
        let notes: usize = layers.iter().map(loop_format::expanded_len).sum();
        let past = layers.iter().any(|l| l.span.is_some_and(|s| l.loop_end.unwrap_or(s[1]) > MAX_BEATS + 1e-9));
        self.layers = layers;
        if notes > MAX_NOTES || past {
            return false;
        }
        // Every automation lane there is.
        let mut racks = self.racks.clone();
        for points in racks.lanes_mut() {
            *points = curve(points, map);
            if !loop_format::valid_volume(points) {
                return false;
            }
        }
        // The drums' chain, one entry a bar.
        let drums = match &self.drums {
            Some(d) if !d.chain.is_empty() => {
                let mut chain = vec![];
                for p in map {
                    let from = (p.from / bar).round() as usize;
                    let to = ((p.to.min(MAX_BEATS) / bar).round() as usize).min(d.chain.len());
                    for i in from..to {
                        let at = (i as f64 + p.shift / bar).round() as usize;
                        if d.chain[i].is_some() {
                            if at >= crate::drum_machine::MAX_CHAIN {
                                return false;
                            }
                            chain.resize(chain.len().max(at + 1), None);
                            chain[at] = d.chain[i];
                        }
                    }
                }
                let mut next = (**d).clone();
                next.chain = chain;
                Some(Box::new(next))
            }
            _ => None,
        };
        self.racks = racks;
        if let Some(drums) = drums {
            self.drums = Some(drums);
        }
        true
    }
    /// The new group for the piece `cut` of take group `old`, the same for
    /// every take of it.
    fn group_for(&mut self, made: &mut Vec<(u64, u64, u64, Option<f64>)>, old: f64, cut: &Piece) -> f64 {
        let key = (old.to_bits(), cut.from.to_bits(), cut.shift.to_bits());
        if let Some(g) = made.iter().find(|m| (m.0, m.1, m.2) == key).and_then(|m| m.3) {
            return g;
        }
        let g = self.next_group;
        self.next_group += 1.0;
        made.push((key.0, key.1, key.2, Some(g)));
        g
    }
}
