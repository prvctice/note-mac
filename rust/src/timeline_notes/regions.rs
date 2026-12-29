//! Region gesture lifecycle and stable selection, composed into the existing
//! editor. Looper owns region membership, take groups, normalization and history.
//!
//! The host hands the editor the song's parts ([`NoteEditor::observe_parts`]):
//! a selection names a part by its layer and its Looper key, so a part with
//! no notes (audio) selects like any other, and the selection follows its
//! part when another is deleted, split or undone. Moves, loops and trims
//! land on the shared zoom grid (`timeline_edit::grid_step`), or on a
//! neighbour's edge near it, or exactly with ⌥.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionBounds {
    pub layer: usize,
    /// The Looper's name for the part (`Region::key`); 0 when unknown.
    pub key: u64,
    pub track: usize,
    pub start: f64,
    pub end: f64,
    /// A live loop: the part repeats from `end` to here.
    pub loop_end: Option<f64>,
    /// An audio part (it holds no notes).
    pub audio: bool,
    /// A take group's inactive take, which never selects.
    pub inactive: bool,
    /// The part being recorded, which never selects.
    pub live: bool,
    pub move_limits: Option<[f64; 2]>,
    pub reach: Option<f64>,
    pub bar: f64,
    pub repeat_limit: Option<usize>,
}
impl RegionBounds {
    fn movement_limits(self) -> [f64; 2] {
        let mut limits = [-self.start, crate::loop_format::MAX_BEATS - self.extent()];
        if let Some([lo, hi]) = self.move_limits {
            limits[0] = limits[0].max(lo);
            limits[1] = limits[1].min(hi);
        }
        limits
    }
    pub(super) fn movement_limits_min(self) -> f64 {
        self.movement_limits()[0]
    }
    pub(super) fn movement_limits_max(self) -> f64 {
        self.movement_limits()[1]
    }
    /// Where the part's last repeat ends.
    pub fn extent(self) -> f64 {
        self.loop_end.unwrap_or(self.end).max(self.end)
    }
    /// Repeats after the part (a fraction: part of the last one).
    pub fn times(self) -> f64 {
        let width = self.end - self.start;
        self.loop_end
            .filter(|_| width > 0.0)
            .map_or(0.0, |e| (e - self.end) / width)
    }
    fn selectable(&self) -> bool {
        !self.inactive && !self.live
    }
    fn valid(&self) -> bool {
        self.track < crate::config::TRACK_COUNT
            && [self.start, self.end].into_iter().all(f64::is_finite)
            && self.start >= 0.0
            && self.end > self.start
            && self.extent() <= crate::loop_format::MAX_BEATS
            && self.bar.is_finite()
            && (1.0..=16.0).contains(&self.bar)
            && (self.bar * 2.0).fract() == 0.0
            && self
                .repeat_limit
                .is_none_or(|limit| limit <= crate::looper::MAX_REGION_REPEATS)
            && self.reach.is_none_or(|r| r.is_finite() && r >= self.end)
            && self
                .move_limits
                .is_none_or(|v| v.into_iter().all(f64::is_finite) && v[0] <= 0.0 && v[1] >= 0.0)
    }
}
impl From<&crate::looper::Region> for RegionBounds {
    fn from(r: &crate::looper::Region) -> Self {
        Self {
            layer: r.layer,
            key: if r.key.is_finite() && r.key >= 0.0 {
                r.key as u64
            } else {
                0
            },
            track: r.track,
            start: r.start,
            end: r.end,
            loop_end: r.loop_end,
            audio: r.audio.is_some(),
            inactive: !r.active,
            live: r.live == Some(true),
            move_limits: Some(r.move_limits),
            reach: Some(r.reach),
            bar: r.bar,
            repeat_limit: Some(r.repeat_limit),
        }
    }
}
/// What a press on a part drags: the part (its strip), its loop grip (its
/// end: repeat it live), or one of its edges (trim it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionGesture {
    Move,
    Loop,
    TrimStart,
    TrimEnd,
}
impl RegionGesture {
    pub const ALL: [Self; 4] = [Self::Move, Self::Loop, Self::TrimStart, Self::TrimEnd];
}
#[derive(Clone, Copy, Debug)]
pub struct RegionBegin {
    pub point: [f64; 2],
    pub pixels_per_beat: f64,
    pub gesture: RegionGesture,
    /// A trim's reach: the earliest start and latest end the part may take
    /// (an audio part: its take's own audio). None: the song.
    pub limits: Option<[f64; 2]>,
    pub context: Context,
}
#[derive(Clone, Copy, Debug)]
pub struct RegionPreview {
    pub source: RegionBounds,
    pub delta: f64,
    pub track: usize,
    /// A loop drag: the repeats after the part (0: none).
    pub times: f64,
    pub moved: bool,
    pub gesture: RegionGesture,
    pub revision: u64,
    pub length: f64,
    /// A trim: the part's span as it would be.
    pub trim: [f64; 2],
    /// The grid the gesture snaps to.
    pub grid: f64,
}
impl RegionPreview {
    pub fn repeat(&self) -> bool {
        self.gesture == RegionGesture::Loop
    }
}
/// The shortest a trim leaves a part, in beats.
pub const MIN_PART: f64 = 1.0 / 16.0;
#[derive(Clone, Copy)]
struct Selection {
    layer: usize,
    key: u64,
}
pub(super) struct Drag {
    begin: RegionBegin,
    preview: RegionPreview,
    reach: f64,
    repeat_limit: usize,
}
impl Drag {
    pub(super) fn revision(&self) -> u64 {
        self.begin.context.revision
    }
}
/// The selected part. Its gesture is the editor's one `Gesture`.
#[derive(Default)]
pub(super) struct Regions {
    selected: Option<Selection>,
}
impl Regions {
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
    }
}
impl NoteEditor {
    pub(super) fn clear_region_selection(&mut self) {
        self.regions.clear_selection();
    }
    /// The song's parts as the Looper lists them (`regions()`), each time
    /// they may have changed. A selected part is found again by its key (its
    /// layer index moves when an earlier part is deleted or split); one that
    /// is gone, or no longer selectable, clears the selection. A gesture
    /// whose part changed under it is dropped without an edit.
    pub fn observe_parts(&mut self, parts: impl IntoIterator<Item = RegionBounds>) {
        self.parts = parts.into_iter().filter(RegionBounds::valid).collect();
        if let Some(selected) = self.regions.selected {
            self.regions.selected = self
                .part_named(selected.key, selected.layer)
                .filter(|p| p.selectable())
                .map(|p| Selection {
                    layer: p.layer,
                    key: p.key,
                });
        }
        let stale = self.region_drag().is_some_and(|d| {
            let source = d.preview.source;
            let now = self
                .parts
                .iter()
                .find(|p| p.key == source.key && p.layer == source.layer);
            // Its bounds, limits, reach, bar or loop: anything the
            // gesture measured.
            now != Some(&source)
        });
        if stale {
            self.gesture = Gesture::Idle;
        }
    }
    /// The part gesture under way or awaiting its answer.
    fn region_drag(&self) -> Option<&Drag> {
        match &self.gesture {
            Gesture::Region(d) | Gesture::Committing(Submitted::Region(d)) => Some(d),
            _ => None,
        }
    }
    /// The part named `key` (by `layer` when keys are unknown).
    fn part_named(&self, key: u64, layer: usize) -> Option<RegionBounds> {
        self.parts
            .iter()
            .find(|p| {
                if key != 0 {
                    p.key == key
                } else {
                    p.layer == layer
                }
            })
            .copied()
    }
    /// The observed part at `layer`, if it can be selected.
    pub fn part(&self, layer: usize) -> Option<RegionBounds> {
        self.parts
            .iter()
            .find(|p| p.layer == layer && p.selectable())
            .copied()
    }
    pub fn region_layer(&self) -> Option<usize> {
        self.regions.selected.as_ref().map(|r| r.layer)
    }
    /// The selected part's key (see `Region::key`).
    pub fn region_key(&self) -> Option<u64> {
        self.regions.selected.as_ref().map(|r| r.key)
    }
    /// The selected part's bounds.
    pub fn selected_part(&self) -> Option<RegionBounds> {
        self.region_layer().and_then(|layer| self.part(layer))
    }
    pub fn region_dragging(&self) -> bool {
        matches!(self.gesture, Gesture::Region(_))
    }
    pub fn region_pending(&self) -> bool {
        matches!(self.gesture, Gesture::Committing(Submitted::Region(_)))
    }
    pub fn region_preview(&self) -> Option<RegionPreview> {
        self.region_drag().map(|d| d.preview)
    }
    /// The original note in the projected transaction. A repeat can re-quantize
    /// this note too, since Looper covers the copies before retargeting the part.
    pub fn region_note_preview(&self, note: &DrawnNote) -> Option<DrawnNote> {
        self.region_note_copy(note, 0)
    }
    /// Where a note of the dragged part would sound: moved (copy 0), or in
    /// each repeat of a loop drag (copies 1…), up to the loop's end.
    pub fn region_note_copies<'a>(
        &'a self,
        note: &'a DrawnNote,
    ) -> impl Iterator<Item = (usize, DrawnNote)> + 'a {
        let count = self
            .region_preview()
            .filter(|p| {
                p.moved
                    && editable(note)
                    && note.layer == p.source.layer
                    && (p.gesture == RegionGesture::Move
                        || p.gesture == RegionGesture::Loop && p.times > 0.0)
            })
            .map_or(0, |p| {
                if p.repeat() {
                    p.times.ceil() as usize + 1
                } else {
                    1
                }
            });
        (0..count).filter_map(move |copy| self.region_note_copy(note, copy).map(|n| (copy, n)))
    }
    fn region_note_copy(&self, note: &DrawnNote, copy: usize) -> Option<DrawnNote> {
        let drag = self.region_drag()?;
        let p = drag.preview;
        let width = p.source.end - p.source.start;
        if !p.moved
            || !editable(note)
            || note.layer != p.source.layer
            || !matches!(p.gesture, RegionGesture::Move | RegionGesture::Loop)
            || (p.repeat() && copy > p.times.ceil() as usize)
            || (!p.repeat() && copy > 0)
        {
            return None;
        }
        let original = LoopNote {
            id: note.id?,
            beat: note.beat,
            duration: note.duration,
            midi: note.midi,
            velocity: note.velocity,
            raw: note.raw,
        };
        let (beat, raw) = (note.beat, note.raw);
        let mut result = note.clone();
        result.track = p.track;
        if p.repeat() {
            // A live loop's repeat plays the notes that start inside the
            // part, moved by whole repeats, up to the loop's end: as the
            // Looper expands it (nothing is re-quantized).
            let inside = beat >= p.source.start - 1e-9 && beat < p.source.end - 1e-9;
            let offset = copy as f64 * width;
            if copy > 0 && (!inside || beat + offset >= p.source.end + p.times * width - 1e-9) {
                return None;
            }
            result.beat = beat + offset;
            result.raw = raw.map(|r| r + offset);
            return Some(result);
        }
        // A move lands as the Looper moves it, then on the target's grid.
        let mut fitted = crate::looper::moved_note(&original, p.delta)?;
        let context = drag.begin.context;
        crate::looper::retarget_note(
            &mut fitted,
            context.quant(p.track),
            p.length,
            context.looping,
        );
        result.beat = fitted.beat;
        result.raw = fitted.raw;
        Some(result)
    }
    /// Select the part at `layer` (notes, or an audio part with none).
    pub fn select_region(&mut self, layer: usize) -> bool {
        self.clear();
        let Some(part) = self.part(layer) else {
            return false;
        };
        self.regions.selected = Some(Selection {
            layer,
            key: part.key,
        });
        true
    }
    /// The edges a dragged part's ends are pulled to: every other part's
    /// start and last end on `track`, and the song's start.
    /// Where the notes a part's live loop repeats start, in beats from its
    /// start: its own sounding notes (its take group's) inside its span.
    fn repeated_onsets(&self, source: RegionBounds) -> Vec<f64> {
        let group = self
            .onsets
            .iter()
            .find(|o| o.0 == source.layer)
            .and_then(|o| o.1);
        self.onsets
            .iter()
            .filter(|(layer, g, _)| *layer == source.layer || (group.is_some() && *g == group))
            .map(|o| o.2)
            .filter(|beat| *beat >= source.start - 1e-9 && *beat < source.end - 1e-9)
            .map(|beat| beat - source.start)
            .collect()
    }
    fn neighbour_edges(&self, source: RegionBounds, track: usize) -> Vec<f64> {
        let mut edges = vec![0.0];
        for p in &self.parts {
            if p.track != track || p.layer == source.layer || p.live {
                continue;
            }
            if p.key != 0 && p.key == source.key {
                continue;
            }
            edges.push(p.start);
            edges.push(p.extent());
        }
        edges
    }
    /// Press on the part at `layer`: select it and begin `begin.gesture`.
    pub fn press_region(&mut self, layer: usize, begin: RegionBegin) -> bool {
        let source = self.part(layer);
        if self.committing()
            || self.seen_revision != Some(begin.context.revision)
            || !begin.point.into_iter().all(f64::is_finite)
            || !begin.pixels_per_beat.is_finite()
            || begin.pixels_per_beat <= 0.0
            || begin
                .limits
                .is_some_and(|[lo, hi]| !(lo.is_finite() && hi.is_finite() && lo < hi))
        {
            return false;
        }
        let Some(source) = source else {
            return false;
        };
        if !self.select_region(layer) {
            return false;
        }
        let grid = begin.context.zoom_grid(begin.pixels_per_beat, source.bar);
        self.gesture = Gesture::Region(Drag {
            begin,
            repeat_limit: source
                .repeat_limit
                .unwrap_or(crate::looper::MAX_REGION_REPEATS),
            reach: source.reach.unwrap_or(source.extent()),
            preview: RegionPreview {
                source,
                delta: 0.0,
                track: source.track,
                times: source.times(),
                moved: false,
                gesture: begin.gesture,
                revision: begin.context.revision,
                length: begin.context.length,
                trim: [source.start, source.end],
                grid,
            },
        });
        true
    }
    pub fn region_motion(&mut self, point: [f64; 2], track: Option<usize>, free: bool) {
        if !point.into_iter().all(f64::is_finite) {
            return;
        }
        let Gesture::Region(drag) = &self.gesture else {
            return;
        };
        let dx = point[0] - drag.begin.point[0];
        let dy = point[1] - drag.begin.point[1];
        let beats = dx / drag.begin.pixels_per_beat;
        if !beats.is_finite() || (!drag.preview.moved && dx.hypot(dy) < 3.0) {
            return;
        }
        let source = drag.preview.source;
        let grid = drag.preview.grid;
        let magnet = edit::MAGNET_PX / drag.begin.pixels_per_beat;
        let target = match drag.begin.gesture {
            RegionGesture::Move => track
                .filter(|t| *t < crate::config::TRACK_COUNT)
                .unwrap_or(drag.preview.track),
            _ => source.track,
        };
        let edges = self.neighbour_edges(source, target);
        let onsets = self.repeated_onsets(source);
        let Gesture::Region(drag) = &mut self.gesture else {
            unreachable!()
        };
        drag.preview.moved = true;
        let width = source.end - source.start;
        match drag.begin.gesture {
            RegionGesture::Loop => {
                // The loop's end lands on the grid or a neighbour's start;
                // dragged back over the part, the loop ends.
                let end = edit::snap_beat(source.extent() + beats, grid, &edges, magnet, free);
                // A sliver past a barline ends on it, as the Looper ends it.
                let end = if source.audio {
                    end
                } else {
                    crate::loop_format::settle_loop_end(
                        [source.start, source.end],
                        end,
                        source.bar,
                        onsets,
                    )
                };
                let room = (crate::loop_format::MAX_BEATS - source.end) / width;
                drag.preview.times = ((end - source.end) / width)
                    .max(0.0)
                    .min(crate::looper::MAX_REGION_REPEATS as f64)
                    .min(drag.repeat_limit as f64)
                    .min(room.max(0.0));
                if drag.preview.times < 1e-9 {
                    drag.preview.times = 0.0;
                }
                drag.preview.length = crate::looper::covered_length(
                    drag.begin.context.length,
                    drag.reach.max(source.end + drag.preview.times * width),
                    source.bar,
                );
            }
            RegionGesture::Move => {
                let start = edit::snap_part(
                    source.start + beats,
                    source.extent() - source.start,
                    grid,
                    &edges,
                    magnet,
                    free,
                );
                let limits = source.movement_limits();
                drag.preview.delta = (start - source.start).clamp(limits[0], limits[1]);
                drag.preview.track = target;
                drag.preview.length = crate::looper::covered_length(
                    drag.begin.context.length,
                    drag.reach + drag.preview.delta,
                    source.bar,
                );
            }
            gesture => {
                let [lo, hi] = drag
                    .begin
                    .limits
                    .unwrap_or([0.0, crate::loop_format::MAX_BEATS]);
                let lo = lo.max(0.0).min(source.start);
                let hi = hi.min(crate::loop_format::MAX_BEATS).max(source.end);
                let [mut start, mut end] = [source.start, source.end];
                if gesture == RegionGesture::TrimStart {
                    let at = edit::snap_beat(source.start + beats, grid, &edges, magnet, free);
                    start = at.clamp(lo, end - MIN_PART);
                } else {
                    let at = edit::snap_beat(source.end + beats, grid, &edges, magnet, free);
                    end = at.clamp(start + MIN_PART, hi);
                }
                // A shorter source must still reach the last repeat within
                // the engine limit, even for a drag far past the other grip.
                if let Some(to) = source.loop_end {
                    let repeats = crate::loop_format::MAX_REPEATS as f64;
                    if gesture == RegionGesture::TrimStart {
                        start = start.min(end - (to - end) / repeats);
                    } else {
                        end = end.max(start + (to - start) / (1. + repeats));
                    }
                }
                drag.preview.trim = [start, end];
                drag.preview.length =
                    crate::looper::covered_length(drag.begin.context.length, end, source.bar);
            }
        }
    }
    pub fn finish_region(&mut self) -> Option<CommandPlan> {
        self.finish_region_drag(false)
    }

    /// Copy uses the same grid, destination, revision and no-op rules as moving.
    pub fn finish_region_drag(&mut self, copy: bool) -> Option<CommandPlan> {
        if !self.region_dragging() {
            return None;
        }
        let Gesture::Region(drag) = std::mem::take(&mut self.gesture) else {
            unreachable!()
        };
        let p = drag.preview;
        let action = if !p.moved {
            None
        } else {
            match p.gesture {
                RegionGesture::Loop => {
                    ((p.times - p.source.times()).abs() > 1e-9).then_some(NoteAction::RegionLoop {
                        layer: p.source.layer,
                        times: p.times,
                    })
                }
                RegionGesture::Move => (p.delta.abs() > 1e-9 || p.track != p.source.track)
                    .then_some(if copy {
                        NoteAction::RegionDuplicateAt {
                            layer: p.source.layer,
                            track: p.track,
                            at: p.source.start + p.delta,
                        }
                    } else {
                        NoteAction::RegionMove {
                            layer: p.source.layer,
                            delta: p.delta,
                            track: (p.track != p.source.track).then_some(p.track),
                        }
                    }),
                RegionGesture::TrimStart | RegionGesture::TrimEnd => {
                    ((p.trim[0] - p.source.start).abs() > 1e-9
                        || (p.trim[1] - p.source.end).abs() > 1e-9)
                        .then_some(NoteAction::RegionTrim {
                            layer: p.source.layer,
                            start: p.trim[0],
                            end: p.trim[1],
                        })
                }
            }
        }?;
        self.gesture = Gesture::Committing(Submitted::Region(drag));
        Some(CommandPlan {
            revision: p.revision,
            status: CommandStatus::Done,
            action: Some(action),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn notes() -> Vec<DrawnNote> {
        [1.0, 2.0, 3.0]
            .into_iter()
            .enumerate()
            .map(|(i, id)| DrawnNote {
                id: Some(id),
                layer: usize::from(i == 2),
                track: usize::from(i == 2),
                beat: id,
                duration: 0.5,
                midi: 60.0,
                velocity: 0.7,
                raw: None,
                active: None,
                open: None,
                draft: None,
                group: None,
                take: None,
            })
            .collect()
    }
    fn context() -> Context {
        Context {
            revision: 1,
            length: 16.0,
            looping: true,
            quantize: [0.0; crate::config::TRACK_COUNT],
            strength: [1.0; crate::config::TRACK_COUNT],
            snap_step: 0.0,
            bar: 4.0,
            beat: 1.0,
        }
    }
    fn begin(gesture: RegionGesture) -> RegionBegin {
        RegionBegin {
            point: [100.0, 100.0],
            pixels_per_beat: 50.0,
            gesture,
            limits: None,
            context: context(),
        }
    }
    fn part(layer: usize, key: u64, track: usize, start: f64, end: f64) -> RegionBounds {
        RegionBounds {
            layer,
            key,
            track,
            start,
            end,
            loop_end: None,
            audio: false,
            inactive: false,
            live: false,
            move_limits: None,
            reach: None,
            bar: 4.0,
            repeat_limit: None,
        }
    }
    fn source() -> RegionBounds {
        part(0, 10, 0, 0.0, 4.0)
    }
    fn editor() -> NoteEditor {
        let mut e = NoteEditor::default();
        e.synchronize(&notes(), 1);
        e.observe_parts([source(), part(1, 11, 1, 0.0, 4.0)]);
        e
    }
    #[test]
    fn region_moves_land_on_the_grid_and_wait_for_canonical_revision() {
        let mut e = editor();
        let data = notes();
        e.select(&data, [1.0, 3.0]);
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        assert_eq!(e.ids().count(), 0);
        assert_eq!(e.region_layer(), Some(0));
        assert!(e.interacting());
        e.region_motion([102.0, 101.0], Some(1), false);
        assert!(!e.region_preview().unwrap().moved);
        // 50 px a beat: a sixteenth grid. 49 px is 0.98 beats: 1.0.
        assert_eq!(e.region_preview().unwrap().grid, 0.25);
        e.region_motion([149.0, 150.0], Some(1), false);
        let p = e.region_preview().unwrap();
        assert_eq!(p.delta, 1.0);
        assert_eq!(p.track, 1);
        e.region_motion([149.0, 180.0], None, true);
        assert_eq!(e.region_preview().unwrap().delta, 0.98);
        assert_eq!(e.region_preview().unwrap().track, 1);
        let plan = e.finish_region().unwrap();
        assert!(matches!(
            plan.action,
            Some(NoteAction::RegionMove {
                layer: 0,
                delta: 0.98,
                track: Some(1)
            })
        ));
        assert!(!e.interacting());
        assert!(e.region_pending());
        e.synchronize(&data, 1);
        assert!(e.region_pending());
        e.synchronize(&data, 2);
        assert!(!e.region_pending());
        assert_eq!(e.region_layer(), Some(0));
    }
    #[test]
    fn a_part_butts_against_its_neighbours_edge() {
        let mut e = NoteEditor::default();
        e.synchronize(&notes(), 1);
        // A neighbour on the same track ends at 6.13, off the grid.
        e.observe_parts([source(), part(1, 11, 0, 2.5, 6.13)]);
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        // Dragged to start near 6.13 (within 8 px): it lands on it exactly.
        e.region_motion([100.0 + 50.0 * 6.05, 100.0], None, false);
        assert!((e.region_preview().unwrap().delta - 6.13).abs() < 1e-12);
        // Its end lands on the neighbour's start just as well.
        e.region_motion([100.0 + 50.0 * -1.45, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().delta, 0.0, "the song's start");
        e.cancel();
        e.observe_parts([part(0, 10, 0, 8.0, 12.0), part(1, 11, 0, 14.6, 16.0)]);
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        e.region_motion([100.0 + 50.0 * 2.55, 100.0], None, false);
        let p = e.region_preview().unwrap();
        assert!((p.source.end + p.delta - 14.6).abs() < 1e-12, "{p:?}");
        // To beat 0, though the part starts at bar 3.
        e.region_motion([100.0 + 50.0 * -8.0, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().delta, -8.0);
    }
    #[test]
    fn loop_drags_set_a_live_loops_end_and_can_take_it_back() {
        let mut e = editor();
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        assert!(e.finish_region().is_none());
        assert!(!e.region_pending());
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        // A bar and a half past the end: one and a half repeats.
        e.region_motion([100.0 + 50.0 * 6.0, 100.0], Some(1), false);
        assert_eq!(e.region_preview().unwrap().times, 1.5);
        e.region_motion([1e308, 100.0], None, false);
        assert_eq!(
            e.region_preview().unwrap().times,
            crate::looper::MAX_REGION_REPEATS as f64
        );
        e.region_motion([100.0 + 50.0 * 4.0, 100.0], None, false);
        assert!(matches!(
            e.finish_region().unwrap().action,
            Some(NoteAction::RegionLoop {
                layer: 0,
                times: 1.0
            })
        ));
        e.settle();
        // A looping part dragged back to its end stops looping.
        let mut looped = source();
        looped.loop_end = Some(12.0);
        e.observe_parts([looped]);
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        e.region_motion([100.0 - 50.0 * 9.0, 100.0], None, false);
        assert!(matches!(
            e.finish_region().unwrap().action,
            Some(NoteAction::RegionLoop {
                layer: 0,
                times: 0.0
            })
        ));
    }
    /// A loop dragged freely (⌥) to a sliver past a barline previews ending
    /// on it, as the Looper ends it, with the song's length unchanged; a
    /// sliver that starts a repeated note keeps the end dragged to.
    #[test]
    fn a_loop_dragged_a_sliver_past_a_barline_previews_ending_on_it() {
        let mut e = editor();
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        e.region_motion([100.0 + 50.0 * 12.15, 100.0], None, true);
        let p = e.region_preview().unwrap();
        assert_eq!((p.times, p.length), (3.0, 16.0), "{p:?}");
        assert!(matches!(
            e.finish_region().unwrap().action,
            Some(NoteAction::RegionLoop { layer: 0, times: 3.0 })
        ));
        // A note on the part's first beat starts again at 16.
        let mut e = NoteEditor::default();
        let mut data = notes();
        data[0].beat = 0.0;
        e.synchronize(&data, 1);
        e.observe_parts([source(), part(1, 11, 1, 0.0, 4.0)]);
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        e.region_motion([100.0 + 50.0 * 12.15, 100.0], None, true);
        let p = e.region_preview().unwrap();
        assert!((p.times - 3.0375).abs() < 1e-12 && p.length == 20.0, "{p:?}");
    }
    #[test]
    fn trims_snap_either_edge_within_their_limits() {
        let mut e = editor();
        let mut b = begin(RegionGesture::TrimEnd);
        b.limits = Some([0.0, 5.0]);
        assert!(e.press_region(0, b));
        e.region_motion([100.0 + 50.0 * 0.6, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().trim, [0.0, 4.5]);
        e.region_motion([100.0 + 50.0 * 3.0, 100.0], None, false);
        assert_eq!(
            e.region_preview().unwrap().trim,
            [0.0, 5.0],
            "the take ends"
        );
        assert!(matches!(
            e.finish_region().unwrap().action,
            Some(NoteAction::RegionTrim {
                layer: 0,
                start: 0.0,
                end: 5.0
            })
        ));
        e.settle();
        assert!(e.press_region(0, begin(RegionGesture::TrimStart)));
        e.region_motion([100.0 + 50.0 * 1.13, 100.0], None, true);
        assert_eq!(e.region_preview().unwrap().trim, [1.13, 4.0]);
        e.region_motion([100.0 + 50.0 * 9.0, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().trim, [4.0 - MIN_PART, 4.0]);
    }
    #[test]
    fn whole_part_move_and_repeat_previews_respect_the_song_limit() {
        let mut e = NoteEditor::default();
        e.synchronize(&notes(), 1);
        e.observe_parts([part(0, 10, 0, 4092.0, 4096.0)]);
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        e.region_motion([301.0, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().delta, 0.0);
        assert!(e.finish_region().is_none());
        assert!(e.press_region(0, begin(RegionGesture::Loop)));
        e.region_motion([301.0, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().times, 0.0);
        assert!(e.finish_region().is_none());
    }
    #[test]
    fn a_selection_follows_its_part_by_key_and_audio_parts_select() {
        let mut e = editor();
        assert!(e.select_region(1));
        // The part before it was deleted: its layer is now 0.
        e.observe_parts([part(0, 11, 1, 0.0, 4.0)]);
        assert_eq!(e.region_layer(), Some(0));
        assert_eq!(e.region_key(), Some(11));
        // Gone (or an inactive take now): the selection clears.
        e.observe_parts([part(0, 12, 1, 0.0, 4.0)]);
        assert_eq!(e.region_layer(), None);
        // An audio part has no notes and selects like any other.
        let mut audio = part(2, 13, 1, 4.0, 6.0);
        audio.audio = true;
        e.observe_parts([source(), audio]);
        assert!(e.select_region(2));
        assert!(e.press_region(2, begin(RegionGesture::Move)));
        e.region_motion([100.0 - 50.0 * 4.0, 100.0], None, false);
        assert_eq!(e.region_preview().unwrap().delta, -4.0);
        e.cancel();
        let mut inactive = audio;
        inactive.inactive = true;
        e.observe_parts([source(), inactive]);
        assert_eq!(e.region_layer(), None);
        assert!(!e.select_region(2));
    }
    #[test]
    fn a_part_that_changes_under_a_gesture_drops_it() {
        for pending in [false, true] {
            let mut e = editor();
            assert!(e.press_region(0, begin(RegionGesture::Move)));
            e.region_motion([301.0, 100.0], Some(1), false);
            if pending {
                assert!(e.finish_region().is_some());
            }
            e.observe_parts([source(), part(1, 11, 1, 0.0, 4.0)]);
            assert!(e.region_preview().is_some());
            e.observe_parts([part(0, 10, 0, 1.0, 4.0)]);
            assert!(e.region_preview().is_none());
            assert!(e.finish_region().is_none());
            assert_eq!(e.region_layer(), Some(0));
        }
    }
    #[test]
    fn cancellation_and_note_selection_share_one_gesture_owner() {
        let mut e = editor();
        let data = notes();
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        e.region_motion([150.0, 100.0], None, false);
        assert!(e.cancel());
        assert!(e.finish_region().is_none());
        assert_eq!(e.region_layer(), Some(0));
        assert!(e.begin_marquee(&data, 1, [0.0, 0.0], false));
        assert_eq!(e.region_layer(), Some(0));
        e.marquee_motion(&data, &[], [20.0, 20.0]);
        assert_eq!(e.region_layer(), None);
        e.cancel();
        e.select_region(0);
        e.select(&data, [3.0]);
        assert_eq!(e.region_layer(), None);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![3.0]);
        assert!(e.press_region(0, begin(RegionGesture::Move)));
        e.synchronize(&data, 2);
        assert!(!e.region_dragging());
        assert!(e.finish_region().is_none());
    }
}
