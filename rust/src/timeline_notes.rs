//! Shared note selection and drag transaction. Hosts supply hit tests and pointer
//! coordinates; Timeline Edit plans music changes and Looper normalizes previews.
//! No document mutation occurs until the host submits the returned commit.
use crate::{
    loop_format::{LoopNote, GRID},
    looper::{fit_note, DrawnNote, NoteChange, NoteEdit},
    timeline_edit::{self as edit, Call, Command, Effect, Input, Method, Outcome, Reply},
};
use std::collections::{BTreeMap, BTreeSet};
mod abi;
mod commands;
mod marquee;
mod ranges;
mod regions;
pub mod wire;
pub use commands::{CommandInput, CommandPlan, CommandStatus, NoteAction, NoteCommand};
use marquee::Marquee;
pub use marquee::{MarqueeState, NoteBox};
pub use ranges::{RangeBegin, RangeContext, RangeKind, RangePreview};
pub use regions::{RegionBegin, RegionBounds, RegionGesture, RegionPreview, MIN_PART};

#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub revision: u64,
    pub length: f64,
    pub looping: bool,
    pub quantize: [f64; crate::config::TRACK_COUNT],
    /// How far each track's quantize moves a note, 0–1.
    pub strength: [f64; crate::config::TRACK_COUNT],
    /// Beats a bar (the meter): the coarsest line of the editing grid.
    pub bar: f64,
    /// The beats of one felt beat ([`edit::grid_step`]).
    pub beat: f64,
    /// A snap grid the player chose (a triplet's beats); 0: the zoom's.
    pub snap_step: f64,
}
impl Context {
    /// Track `track`'s quantize.
    pub fn quant(&self, track: usize) -> crate::loop_format::Quant {
        crate::loop_format::Quant {
            step: self.quantize.get(track).copied().unwrap_or(0.0),
            strength: self.strength.get(track).copied().unwrap_or(1.0),
        }
    }
    /// The grid at a zoom: the chosen snap grid, else `timeline_edit::grid_step`.
    pub fn zoom_grid(&self, pixels_per_beat: f64, bar: f64) -> f64 {
        if self.snap_step > 0.0 {
            self.snap_step
        } else {
            edit::grid_step(pixels_per_beat, bar, self.beat)
        }
    }
    /// The grid a note on `track` moves on at `pixels_per_beat`: the chosen
    /// snap grid, else its track's quantize, else the zoom's.
    pub fn note_grid(&self, track: usize, pixels_per_beat: f64) -> f64 {
        let q = self.quantize.get(track).copied().unwrap_or(0.0);
        if q > 0.0 && self.snap_step <= 0.0 {
            q
        } else {
            self.zoom_grid(pixels_per_beat, self.bar)
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Begin {
    pub point: [f64; 2],
    /// Pixels per beat, then pixels per semitone at the press location.
    pub scale: [f64; 2],
    pub resize: bool,
    pub context: Context,
}
#[derive(Clone, Debug)]
pub struct Commit {
    pub revision: u64,
    pub edits: Vec<NoteEdit>,
}
pub(crate) struct Drag {
    begin: Begin,
    anchor: DrawnNote,
    notes: Vec<DrawnNote>,
    moved: bool,
    /// A velocity drag (⌥ at the press, then up or down): up louder, down
    /// softer. Travel that starts sideways is the free move ⌥ always was.
    velocity: bool,
    changes: BTreeMap<u64, NoteChange>,
}
/// A velocity drag's pixels per velocity step (of 127).
pub const VELOCITY_PX: f64 = 1.0;
/// The editor's one gesture. At most one pointer gesture runs at a time; a
/// finished gesture or a submitted command is `Committing`, its preview still
/// drawn, until the host settles it or the document moves to a new revision.
/// Every press, command and key checks this one value.
#[derive(Default)]
enum Gesture {
    #[default]
    Idle,
    Note(Drag),
    Marquee(Marquee),
    Region(regions::Drag),
    Range(ranges::Drag),
    Committing(Submitted),
}
/// What a `Committing` editor sent, kept for its preview and its revision.
enum Submitted {
    Note(Drag),
    Region(regions::Drag),
    Range(ranges::Drag),
    /// A key or menu command, planned against `revision`.
    Command {
        revision: u64,
    },
}
impl Submitted {
    fn revision(&self) -> u64 {
        match self {
            Self::Note(d) => d.begin.context.revision,
            Self::Region(d) => d.revision(),
            Self::Range(d) => d.revision(),
            Self::Command { revision } => *revision,
        }
    }
}
#[derive(Default)]
pub struct NoteEditor {
    selected: BTreeSet<u64>,
    order: Vec<u64>,
    gesture: Gesture,
    seen_revision: Option<u64>,
    clipboard: Option<commands::Clipboard>,
    regions: regions::Regions,
    /// The song's parts, as last observed (see `observe_parts`).
    parts: Vec<RegionBounds>,
    /// Where the song's sounding notes start, by layer (and take group), as
    /// last synchronized: a loop drag's preview ends where the Looper will
    /// end it (`loop_format::settle_loop_end`).
    onsets: Vec<(usize, Option<f64>, f64)>,
}
pub fn editable(note: &DrawnNote) -> bool {
    note.id.is_some()
        && note.active != Some(false)
        && note.draft != Some(true)
        && note.open != Some(true)
}
impl NoteEditor {
    pub fn selected(&self, id: f64) -> bool {
        self.selected.contains(&id.to_bits())
    }
    pub fn ids(&self) -> impl Iterator<Item = f64> + '_ {
        self.order.iter().map(|id| f64::from_bits(*id))
    }
    pub fn dragging(&self) -> bool {
        matches!(self.gesture, Gesture::Note(_))
    }
    /// A finished gesture or a submitted command awaits its host's answer.
    pub fn committing(&self) -> bool {
        matches!(self.gesture, Gesture::Committing(_))
    }
    /// A finished note drag awaits its host's answer (its preview holds).
    pub fn note_pending(&self) -> bool {
        matches!(self.gesture, Gesture::Committing(Submitted::Note(_)))
    }
    /// The note drag under way or awaiting its answer.
    pub(crate) fn note_drag(&self) -> Option<&Drag> {
        match &self.gesture {
            Gesture::Note(d) | Gesture::Committing(Submitted::Note(d)) => Some(d),
            _ => None,
        }
    }
    /// Drops the pointer gesture under way (never a commit awaiting its answer).
    pub fn cancel(&mut self) -> bool {
        if matches!(self.gesture, Gesture::Marquee(_)) {
            return self.cancel_marquee();
        }
        if matches!(
            self.gesture,
            Gesture::Note(_) | Gesture::Region(_) | Gesture::Range(_)
        ) {
            self.gesture = Gesture::Idle;
            return true;
        }
        false
    }
    /// Drops a gesture that would change the song (a note or part drag, a
    /// cycle or length drag); a marquee only selects, so it stays.
    pub fn cancel_edits(&mut self) -> bool {
        !matches!(self.gesture, Gesture::Marquee(_)) && self.cancel()
    }
    pub fn clear(&mut self) {
        self.cancel();
        self.gesture = Gesture::Idle;
        self.regions = Default::default();
        self.selected.clear();
        self.order.clear();
    }
    /// The host sends a key or menu command planned against `revision`: the
    /// editor commits until the host settles it. False while anything else is
    /// under way or awaiting its answer.
    pub fn submit(&mut self, revision: u64) -> bool {
        if !matches!(self.gesture, Gesture::Idle) {
            return false;
        }
        self.gesture = Gesture::Committing(Submitted::Command { revision });
        true
    }
    /// External selection commands (including marquee hit results) share the
    /// same authority. Retain first-selection order for command target/clipboard.
    pub fn select(&mut self, notes: &[DrawnNote], ids: impl IntoIterator<Item = f64>) {
        self.clear();
        let available: BTreeSet<_> = notes
            .iter()
            .filter(|n| editable(n))
            .filter_map(|n| n.id.map(f64::to_bits))
            .collect();
        for id in ids {
            let key = id.to_bits();
            if available.contains(&key) && self.selected.insert(key) {
                self.order.push(key);
            }
        }
    }
    /// A synchronous host has completed (or failed) its submitted transaction.
    /// Asynchronous hosts instead retain preview until a document revision arrives.
    pub fn settle(&mut self) {
        if self.committing() {
            self.gesture = Gesture::Idle;
        }
    }
    /// A different document/grid invalidates the transaction, even if the
    /// platform is still holding the pointer. Existing selected IDs survive.
    pub fn synchronize(&mut self, notes: &[DrawnNote], revision: u64) {
        if self.seen_revision == Some(revision) {
            return;
        }
        self.seen_revision = Some(revision);
        let stale = match &self.gesture {
            Gesture::Idle => false,
            Gesture::Note(d) => d.begin.context.revision != revision,
            Gesture::Marquee(m) => m.revision != revision,
            Gesture::Region(d) => d.revision() != revision,
            Gesture::Range(d) => d.revision() != revision,
            Gesture::Committing(s) => s.revision() != revision,
        };
        if stale {
            if matches!(self.gesture, Gesture::Marquee(_)) {
                self.cancel_marquee();
            } else {
                self.gesture = Gesture::Idle;
            }
        }
        self.onsets = notes
            .iter()
            .filter(|n| n.active != Some(false) && n.draft != Some(true) && n.open != Some(true))
            .map(|n| (n.layer, n.group.filter(|g| *g != 0.0), n.beat))
            .collect();
        let available: BTreeSet<_> = notes
            .iter()
            .filter(|n| editable(n))
            .filter_map(|n| n.id.map(f64::to_bits))
            .collect();
        self.selected.retain(|id| available.contains(id));
        self.order.retain(|id| self.selected.contains(id));
    }
    pub fn press(&mut self, notes: &[DrawnNote], id: f64, begin: Begin, extend: bool) -> bool {
        self.synchronize(notes, begin.context.revision);
        if self.committing() {
            return false;
        }
        self.cancel();
        let Some(anchor) = notes.iter().find(|n| n.id == Some(id) && editable(n)) else {
            return false;
        };
        if !begin.point.into_iter().all(f64::is_finite)
            || !begin.scale.into_iter().all(|v| v.is_finite() && v > 0.0)
            || !begin.context.length.is_finite()
            || !begin
                .context
                .quantize
                .into_iter()
                .all(|q| GRID.contains(&q))
        {
            return false;
        }
        self.clear_region_selection();
        if extend {
            if !self.selected.remove(&id.to_bits()) {
                self.selected.insert(id.to_bits());
                self.order.push(id.to_bits());
            } else {
                self.order.retain(|key| *key != id.to_bits());
            }
            return false;
        }
        if !self.selected(id) {
            self.selected.clear();
            self.selected.insert(id.to_bits());
            self.order.clear();
            self.order.push(id.to_bits());
        }
        let available: BTreeMap<_, _> = notes
            .iter()
            .filter(|n| editable(n))
            .filter_map(|n| n.id.map(|id| (id.to_bits(), n)))
            .collect();
        let originals = self
            .order
            .iter()
            .filter(|key| !begin.resize || **key == id.to_bits())
            .filter_map(|key| available.get(key).map(|n| (**n).clone()))
            .collect();
        self.gesture = Gesture::Note(Drag {
            begin,
            anchor: anchor.clone(),
            notes: originals,
            moved: false,
            velocity: false,
            changes: BTreeMap::new(),
        });
        true
    }
    /// A press that drags the velocity of the note and the selection it is
    /// part of (the same selection rules as a move) when it travels up or
    /// down; travelling sideways first, it is a move.
    pub fn press_velocity(&mut self, notes: &[DrawnNote], id: f64, begin: Begin) -> bool {
        let begin = Begin {
            resize: false,
            ..begin
        };
        if !self.press(notes, id, begin, false) {
            return false;
        }
        if let Gesture::Note(drag) = &mut self.gesture {
            drag.velocity = true;
        }
        true
    }
    /// Whether the gesture under way (or awaiting its commit) is a velocity drag.
    pub fn velocity_drag(&self) -> bool {
        self.note_drag().is_some_and(|d| d.velocity)
    }
    pub fn motion(&mut self, point: [f64; 2], free: bool) {
        if !point.into_iter().all(f64::is_finite) {
            return;
        }
        let Gesture::Note(drag) = &mut self.gesture else {
            return;
        };
        let dx = point[0] - drag.begin.point[0];
        let dy = point[1] - drag.begin.point[1];
        if !(dx / drag.begin.scale[0]).is_finite() || !(dy / drag.begin.scale[1]).is_finite() {
            return;
        }
        if drag.velocity && !drag.moved && dx.hypot(dy) >= 3.0 && dx.abs() >= dy.abs() {
            drag.velocity = false;
        }
        if drag.velocity {
            if !drag.moved && dx.hypot(dy) < 3.0 {
                return;
            }
            drag.moved = true;
            let steps = (-dy / VELOCITY_PX).round();
            drag.changes = drag
                .notes
                .iter()
                .filter_map(|n| {
                    let v = commands::velocity_by(n.velocity, steps);
                    Some((
                        n.id?.to_bits(),
                        NoteChange {
                            velocity: Some(v),
                            ..NoteChange::default()
                        },
                    ))
                    .filter(|_| (v - n.velocity).abs() > 1e-9)
                })
                .collect();
            return;
        }
        if !drag.moved && dx.hypot(dy) < 3.0 {
            return;
        }
        drag.moved = true;
        let grid = drag
            .begin
            .context
            .note_grid(drag.anchor.track, drag.begin.scale[0]);
        let gesture = if drag.begin.resize {
            Command::DragResize {
                beats: dx / drag.begin.scale[0],
                grid,
                free,
            }
        } else {
            Command::DragMove {
                beats: dx / drag.begin.scale[0],
                rows: -dy / drag.begin.scale[1],
                grid,
                free,
            }
        };
        let (outcome, _) = plan(gesture, drag);
        let command = match outcome {
            Outcome::Number(duration) => Command::Resize(duration),
            Outcome::Movement(movement) => Command::Move(movement),
            _ => unreachable!(),
        };
        let (_, edits) = plan(command, drag);
        drag.changes = edits
            .into_iter()
            .filter_map(|e| e.id.map(|id| (id.to_bits(), e.change)))
            .collect();
    }
    /// Predict Looper's final note as well as the gesture: quantization on any
    /// selected track still applies to Alt/free movement and differing grids.
    pub fn preview(&self, note: &DrawnNote) -> DrawnNote {
        let mut result = note.clone();
        let Some(drag) = self.note_drag() else {
            return result;
        };
        if let Some(change) = note.id.and_then(|id| drag.changes.get(&id.to_bits())) {
            let mut fitted = LoopNote {
                id: note.id.unwrap(),
                beat: note.beat,
                duration: note.duration,
                midi: note.midi,
                velocity: note.velocity,
                raw: note.raw,
            };
            let context = drag.begin.context;
            fit_note(
                &mut fitted,
                *change,
                context.quant(note.track),
                context.length,
                context.looping,
            );
            result.beat = fitted.beat;
            result.duration = fitted.duration;
            result.midi = fitted.midi;
            result.velocity = fitted.velocity;
            result.raw = fitted.raw;
        }
        result
    }
    pub fn finish(&mut self) -> Option<Commit> {
        if !self.dragging() {
            return None;
        }
        let Gesture::Note(drag) = std::mem::take(&mut self.gesture) else {
            unreachable!()
        };
        if !drag.moved {
            if !drag.begin.resize {
                self.selected.clear();
                self.selected.insert(drag.anchor.id.unwrap().to_bits());
                self.order.clear();
                self.order.push(drag.anchor.id.unwrap().to_bits());
            }
            return None;
        }
        if drag.changes.is_empty() {
            return None;
        }
        let commit = Commit {
            revision: drag.begin.context.revision,
            edits: drag
                .notes
                .iter()
                .filter_map(|note| Some((note.id?, drag.changes.get(&note.id?.to_bits())?)))
                .map(|(id, change)| NoteEdit {
                    id: Some(id),
                    change: *change,
                })
                .collect(),
        };
        self.gesture = Gesture::Committing(Submitted::Note(drag));
        Some(commit)
    }
}

// Typed projections of the existing Timeline Edit protocol, not another editor
// algorithm. The captured EditNotes call becomes a plan; only finish submits it.
fn plan(command: Command, drag: &Drag) -> (Outcome, Vec<NoteEdit>) {
    typed_plan(command, &drag.notes, Some(&drag.anchor), drag.begin.context)
}
fn typed_plan(
    command: Command,
    notes: &[DrawnNote],
    anchor: Option<&DrawnNote>,
    context: Context,
) -> (Outcome, Vec<NoteEdit>) {
    let mut operation = edit::Operation::new(command, crate::config::TRACK_COUNT);
    let mut reply = Reply::None;
    let mut edits = Vec::new();
    loop {
        match operation
            .advance(reply)
            .expect("typed note gesture replies")
        {
            edit::Progress::Done(outcome) => return (outcome, edits),
            edit::Progress::Effect(effect) => {
                reply = match effect {
                    Effect::Read(input) => Reply::Number(match input {
                        Input::Beat => anchor.unwrap().beat,
                        Input::Duration => anchor.unwrap().duration,
                        Input::Id => anchor.unwrap().id.unwrap(),
                        Input::NotesLength => notes.len() as f64,
                        Input::FirstTrack => notes.first().map_or(0.0, |n| n.track as f64),
                        _ => unreachable!(),
                    }),
                    Effect::Capability(Method::Quantized) => Reply::Bool(true),
                    Effect::Call(Call::Quantized(track)) => {
                        Reply::Number(context.quantize.get(track as usize).copied().unwrap_or(0.0))
                    }
                    Effect::Length => Reply::Number(context.length),
                    Effect::ClampSelection { movement, length } => {
                        Reply::Movement(edit::clamp_move(
                            &notes
                                .iter()
                                .map(|n| [n.beat, n.beat, n.midi, n.midi])
                                .collect::<Vec<_>>(),
                            movement,
                            length,
                        ))
                    }
                    Effect::Capture(
                        Method::EditNotes | Method::PublicMove | Method::PublicGrid,
                    ) => Reply::Reference(0),
                    Effect::ProjectChanges(_) => Reply::Samples(
                        notes
                            .iter()
                            .map(|n| [n.id.unwrap(), n.beat, n.midi, 0.0])
                            .collect(),
                    ),
                    Effect::Call(Call::Edits { notes, .. }) => {
                        edits = notes;
                        Reply::Reference(1)
                    }
                    Effect::Project(edit::Projection::ClipStarts) => {
                        Reply::Samples(notes.iter().map(|n| [n.beat, 0.0, 0.0, 0.0]).collect())
                    }
                    Effect::Project(edit::Projection::ClipEnds) => Reply::Samples(
                        notes
                            .iter()
                            .map(|n| [edit::offset(n.beat, n.duration, false), 0.0, 0.0, 0.0])
                            .collect(),
                    ),
                    Effect::ProjectClip(_) => Reply::Samples(
                        notes
                            .iter()
                            .map(|n| [n.beat, n.midi, n.duration, n.velocity])
                            .collect(),
                    ),
                    Effect::Call(Call::PublicGrid { track, .. }) => {
                        let (Outcome::Number(grid), _) =
                            typed_plan(Command::Grid(track), notes, anchor, context)
                        else {
                            unreachable!()
                        };
                        Reply::Number(grid)
                    }
                    Effect::Call(Call::PublicMove { movement, .. }) => {
                        let (_, made) = typed_plan(Command::Move(movement), notes, anchor, context);
                        let changed = !made.is_empty();
                        edits = made;
                        Reply::Reference(changed as u32)
                    }
                    _ => unreachable!("unsupported note gesture effect"),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(id: f64, track: usize, beat: f64, midi: f64) -> DrawnNote {
        DrawnNote {
            id: Some(id),
            track,
            beat,
            midi,
            duration: 0.4,
            velocity: 0.7,
            layer: track,
            raw: None,
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        }
    }
    fn begin(resize: bool) -> Begin {
        Begin {
            point: [100.0, 100.0],
            scale: [100.0, 10.0],
            resize,
            context: Context {
                revision: 1,
                length: 4.0,
                looping: true,
                quantize: [0.0; crate::config::TRACK_COUNT],
                strength: [1.0; crate::config::TRACK_COUNT],
                snap_step: 0.0,
                bar: 4.0,
                beat: 1.0,
            },
        }
    }
    #[test]
    fn selection_preview_and_commit_are_separate_transactions() {
        let notes = vec![note(1.0, 0, 0.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        assert!(e.press(&notes, 1.0, begin(false), false));
        e.motion([102.0, 100.0], false);
        assert!(e.finish().is_none());
        assert!(e.selected(1.0));
        assert!(!e.press(&notes, 2.0, begin(false), true));
        assert!(e.selected(2.0));
        e.press(&notes, 1.0, begin(false), false);
        e.motion([150.0, 80.0], false);
        assert_eq!(
            (e.preview(&notes[0]).beat, e.preview(&notes[0]).midi),
            (0.5, 62.0)
        );
        e.motion([175.0, 70.0], false);
        assert_eq!(
            (e.preview(&notes[1]).beat, e.preview(&notes[1]).midi),
            (1.75, 67.0)
        );
        assert_eq!((notes[0].beat, notes[0].midi), (0.0, 60.0));
        let c = e.finish().unwrap();
        assert_eq!(c.revision, 1);
        assert_eq!(c.edits.len(), 2);
        assert_eq!(c.edits[0].change.beat, Some(0.75));
        assert_eq!(c.edits[1].change.midi, Some(67.0));
        assert_eq!(
            e.preview(&notes[0]).beat,
            0.75,
            "Keep the preview until the document acknowledgement."
        );
        assert!(e.finish().is_none());
    }
    #[test]
    fn a_velocity_drag_changes_only_velocity_of_the_selection() {
        let notes = vec![note(1.0, 0, 0.0, 60.0), note(2.0, 0, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.select(&notes, [1.0, 2.0]);
        assert!(e.press_velocity(&notes, 1.0, begin(false)));
        assert!(e.velocity_drag());
        // Sideways travel first is the free move ⌥ always was.
        e.motion([140.0, 101.0], true);
        assert!(!e.velocity_drag());
        let moved = e.finish().unwrap();
        assert!(moved
            .edits
            .iter()
            .all(|e| e.change.velocity.is_none() && e.change.beat.is_some()));
        e.settle();
        e.select(&notes, [1.0, 2.0]);
        assert!(e.press_velocity(&notes, 1.0, begin(false)));
        // 0.7 is 89 of 127; 7 px up is 96.
        e.motion([100.0, 93.0], false);
        let p = e.preview(&notes[0]);
        assert_eq!((p.beat, p.midi, p.velocity), (0.0, 60.0, 96.0 / 127.0));
        assert_eq!(e.preview(&notes[1]).velocity, 96.0 / 127.0);
        let c = e.finish().unwrap();
        assert_eq!(c.edits.len(), 2);
        assert!(c.edits.iter().all(|e| e.change.beat.is_none()
            && e.change.midi.is_none()
            && e.change.velocity == Some(96.0 / 127.0)));
        // Clamped to 1 at the bottom.
        e.settle();
        assert!(e.press_velocity(&notes, 2.0, begin(false)));
        e.motion([100.0, 900.0], false);
        assert_eq!(e.preview(&notes[1]).velocity, 1.0 / 127.0);
    }
    #[test]
    fn one_gesture_at_a_time_and_a_submitted_command_commits_until_settled() {
        let notes = vec![note(1.0, 0, 0.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.synchronize(&notes, 1);
        // A key command submitted against revision 1 holds the editor.
        assert!(e.submit(1));
        assert!(e.committing() && !e.interacting());
        assert!(!e.submit(1), "one commit at a time");
        assert!(!e.press(&notes, 1.0, begin(false), false));
        assert!(!e.begin_marquee(&notes, 1, [0.0, 0.0], false));
        assert!(
            !e.cancel(),
            "Escape never drops a commit awaiting its answer"
        );
        assert!(e.committing());
        // A refused or no-op answer settles it; nothing waits for a revision.
        e.settle();
        assert!(!e.committing());
        assert!(e.press(&notes, 1.0, begin(false), false));
        // A second gesture replaces nothing while one runs: the press drops
        // the drag first, and a marquee cancels the note drag.
        assert!(e.begin_marquee(&notes, 1, [0.0, 0.0], false));
        assert!(!e.dragging() && e.marquee().is_some());
        assert!(!e.submit(1), "no command while a gesture runs");
        e.cancel();
        // A finished drag that moved commits; the document moving on settles it.
        e.press(&notes, 1.0, begin(false), false);
        e.motion([150.0, 80.0], false);
        assert!(e.finish().is_some());
        assert!(e.committing() && e.note_pending());
        e.synchronize(&notes, 2);
        assert!(!e.committing());
        assert_eq!(e.preview(&notes[0]).beat, 0.0);
    }
    #[test]
    fn cancellation_and_document_change_cannot_commit_a_preview() {
        let notes = vec![note(1.0, 0, 0.0, 60.0)];
        for reason in 0..3 {
            let mut e = NoteEditor::default();
            e.press(&notes, 1.0, begin(false), false);
            e.motion([150.0, 80.0], false);
            match reason {
                0 => {
                    assert!(e.cancel());
                }
                1 => e.synchronize(&notes, 2),
                _ => e.clear(),
            }
            assert!(e.finish().is_none());
            assert_eq!(e.preview(&notes[0]).beat, 0.0);
        }
        let mut e = NoteEditor::default();
        e.press(&notes, 1.0, begin(false), false);
        e.synchronize(&[], 2);
        assert_eq!(e.ids().count(), 0);
        assert!(!e.dragging());
    }
    #[test]
    fn movement_clamps_as_a_group_and_preserves_durations() {
        let notes = vec![note(1.0, 0, 0.5, 1.0), note(2.0, 1, 3.0, 126.0)];
        let mut e = NoteEditor::default();
        e.press(&notes, 2.0, begin(false), true);
        e.press(&notes, 1.0, begin(false), true);
        e.press(&notes, 1.0, begin(false), false);
        e.motion([-200.0, 1000.0], false);
        assert_eq!(
            (e.preview(&notes[0]).beat, e.preview(&notes[0]).midi),
            (0.0, 0.0)
        );
        assert_eq!(
            (e.preview(&notes[1]).beat, e.preview(&notes[1]).midi),
            (2.5, 125.0)
        );
        e.motion([1100.0, -1000.0], false);
        assert!((e.preview(&notes[1]).beat - 3.999).abs() < 1e-12);
        assert_eq!(e.preview(&notes[1]).midi, 127.0);
        assert_eq!(e.preview(&notes[0]).duration, 0.4);
    }
    #[test]
    fn resize_uses_shared_end_snap_and_free_minimum_for_only_the_anchor() {
        let notes = vec![note(1.0, 0, 0.25, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.press(&notes, 2.0, begin(false), true);
        e.press(&notes, 1.0, begin(false), true);
        e.press(&notes, 1.0, begin(true), false);
        assert!(e.finish().is_none());
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        e.press(&notes, 1.0, begin(true), false);
        e.motion([150.0, 40.0], false);
        assert_eq!(e.preview(&notes[0]).duration, 1.0);
        assert_eq!(e.preview(&notes[0]).midi, 60.0);
        assert_eq!(e.preview(&notes[1]).duration, 0.4);
        e.motion([-300.0, 100.0], false);
        assert_eq!(e.preview(&notes[0]).duration, 0.25);
        e.motion([-300.0, 100.0], true);
        assert_eq!(e.preview(&notes[0]).duration, 1.0 / 32.0);
        assert_eq!(e.finish().unwrap().edits.len(), 1);
    }
    #[test]
    fn preview_includes_each_tracks_quantization_even_during_free_movement() {
        let notes = vec![note(1.0, 0, 0.13, 60.0), note(2.0, 1, 1.37, 64.0)];
        let mut e = NoteEditor::default();
        let mut b = begin(false);
        b.context.quantize[..2].copy_from_slice(&[0.5, 1.0]);
        e.press(&notes, 2.0, b, true);
        e.press(&notes, 1.0, b, true);
        e.press(&notes, 1.0, b, false);
        e.motion([120.0, 100.0], true);
        assert_eq!(e.preview(&notes[0]).beat, 0.5);
        assert_eq!(e.preview(&notes[1]).beat, 2.0);
        assert_eq!(e.preview(&notes[0]).raw, Some(0.33));
        assert_eq!(e.preview(&notes[1]).duration, 0.4);
        assert!(
            (e.finish()
                .unwrap()
                .edits
                .iter()
                .find(|e| e.id == Some(2.0))
                .unwrap()
                .change
                .beat
                .unwrap()
                - 1.57)
                .abs()
                < 1e-12
        );
    }
    #[test]
    fn external_selection_retains_first_selection_order_through_group_edits() {
        let notes = vec![note(1.0, 0, 0.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.select(&notes, [2.0, 1.0, 2.0, 999.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        e.press(&notes, 2.0, begin(false), false);
        e.motion([150.0, 90.0], false);
        assert_eq!(
            e.finish()
                .unwrap()
                .edits
                .iter()
                .map(|e| e.id.unwrap())
                .collect::<Vec<_>>(),
            vec![2.0, 1.0]
        );
        e.settle();
        assert_eq!(e.preview(&notes[0]).beat, 0.0);
        e.synchronize(&notes[..1], 2);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
    }
    #[test]
    fn inactive_takes_live_passes_and_invalid_geometry_never_begin_edits() {
        for flags in 0..4 {
            let mut n = note(1.0, 0, 0.0, 60.0);
            match flags {
                0 => n.active = Some(false),
                1 => n.draft = Some(true),
                2 => n.open = Some(true),
                _ => n.id = None,
            }
            assert!(!NoteEditor::default().press(&[n], 1.0, begin(false), false));
        }
        let notes = [note(1.0, 0, 0.0, 60.0)];
        for scale in [[0.0, 10.0], [100.0, f64::NAN], [f64::INFINITY, 10.0]] {
            let mut b = begin(false);
            b.scale = scale;
            assert!(!NoteEditor::default().press(&notes, 1.0, b, false));
        }
    }
}
