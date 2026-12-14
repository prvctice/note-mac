//! Cycle and song-length pointer transactions. Hosts own hit testing/capture;
//! Looper remains the writer and supplies the canonical normalization rules.
use super::*;
use crate::looper::Cycle;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeContext {
    pub revision: u64,
    pub length: f64,
    pub looping: bool,
    pub meter: f64,
    pub cycle: Option<[f64; 2]>,
    pub enabled: bool,
}
impl RangeContext {
    fn valid(self) -> bool {
        self.enabled
            && self.length.is_finite()
            && self.length >= 0.0
            && self.length <= crate::loop_format::MAX_BEATS
            && self.meter.is_finite()
            && (1.0..=16.0).contains(&self.meter)
            && self.meter.fract() == 0.0
            && self.cycle.is_none_or(|[a, b]| {
                a.is_finite()
                    && b.is_finite()
                    && a >= 0.0
                    && (b > a || (self.length == 0.0 && a == 0.0 && b == 0.0))
                    && b <= crate::loop_format::MAX_BEATS
            })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeKind {
    New,
    Body,
    Start,
    End,
    Length,
}
impl RangeKind {
    pub const ALL: [Self; 5] = [Self::New, Self::Body, Self::Start, Self::End, Self::Length];
}
#[derive(Clone, Copy, Debug)]
pub struct RangeBegin {
    pub kind: RangeKind,
    pub x: f64,
    pub beat: f64,
    pub pixels_per_beat: f64,
    pub context: RangeContext,
}
#[derive(Clone, Copy, Debug)]
pub struct RangePreview {
    pub kind: RangeKind,
    pub moved: bool,
    pub start: f64,
    pub end: f64,
    pub length: f64,
    pub revision: u64,
}
pub(super) struct Drag {
    begin: RangeBegin,
    preview: RangePreview,
}
impl Drag {
    pub(super) fn revision(&self) -> u64 {
        self.begin.context.revision
    }
}
impl NoteEditor {
    /// The ruler gesture under way or awaiting its answer.
    fn range_drag(&self) -> Option<&Drag> {
        match &self.gesture {
            Gesture::Range(d) | Gesture::Committing(Submitted::Range(d)) => Some(d),
            _ => None,
        }
    }
    pub fn range_dragging(&self) -> bool {
        matches!(self.gesture, Gesture::Range(_))
    }
    pub fn range_pending(&self) -> bool {
        matches!(self.gesture, Gesture::Committing(Submitted::Range(_)))
    }
    pub fn range_preview(&self) -> Option<RangePreview> {
        self.range_drag().map(|d| d.preview)
    }
    pub fn observe_range(&mut self, context: RangeContext) {
        if self
            .range_drag()
            .is_some_and(|d| d.begin.context != context || !context.valid())
        {
            self.gesture = Gesture::Idle;
        }
    }
    pub fn press_range(&mut self, mut begin: RangeBegin) -> bool {
        // With the loop off the ruler's bar over the whole song (a cycle that
        // follows it) is the song's own: its end grip sets the song's end
        // (`Looper::set_length`, which an export keeps), not a loop that
        // would not play.
        if begin.kind == RangeKind::End
            && !begin.context.looping
            && begin.context.cycle == Some([0.0, begin.context.length])
        {
            begin.kind = RangeKind::Length;
        }
        if self.interacting()
            || self.committing()
            || !begin.context.valid()
            || (begin.context.length == 0.0 && begin.kind != RangeKind::New)
            || !begin.x.is_finite()
            || !begin.beat.is_finite()
            || !begin.pixels_per_beat.is_finite()
            || begin.pixels_per_beat <= 0.0
            || (begin.kind != RangeKind::Length && begin.context.cycle.is_none())
        {
            return false;
        }
        let [start, end] = begin.context.cycle.unwrap_or([0.0, begin.context.length]);
        self.gesture = Gesture::Range(Drag {
            preview: RangePreview {
                kind: begin.kind,
                moved: false,
                start,
                end,
                length: begin.context.length,
                revision: begin.context.revision,
            },
            begin,
        });
        true
    }
    pub fn range_motion(&mut self, x: f64, beat: f64) {
        let Gesture::Range(d) = &mut self.gesture else {
            return;
        };
        if !x.is_finite() || !beat.is_finite() {
            return;
        }
        let b = d.begin;
        if b.kind == RangeKind::Length {
            let Some(length) = crate::looper::normalized_length(beat, b.context.meter) else {
                return;
            };
            d.preview.moved = length != b.context.length;
            d.preview.length = length;
            d.preview.end = length;
            return;
        }
        if !d.preview.moved && (x - b.x).abs() < 3.0 {
            return;
        }
        d.preview.moved = true;
        let [start, end] = b.context.cycle.unwrap();
        let bar = b.context.meter;
        let range = match b.kind {
            RangeKind::Body => {
                let delta = edit::round((beat - b.beat) / bar) * bar;
                let top = (crate::loop_format::MAX_BEATS / bar).floor() * bar;
                let a = edit::clamp(start + delta, 0.0, (top - (end - start)).max(0.0));
                edit::Range {
                    start: a,
                    end: a + end - start,
                }
            }
            RangeKind::Start => edit::cycle_bars(beat.min(end - bar), end, bar),
            RangeKind::End => edit::cycle_bars(start, beat.max(start + bar), bar),
            RangeKind::New => edit::cycle_bars(b.beat, beat, bar),
            RangeKind::Length => unreachable!(),
        };
        if let Some(Cycle { start, end }) =
            crate::looper::normalized_cycle(range.start, range.end, bar)
        {
            d.preview.start = start;
            d.preview.end = end;
            d.preview.length = b.context.length.max(end);
        }
    }
    pub fn finish_range(&mut self) -> Option<CommandPlan> {
        if !self.range_dragging() {
            return None;
        }
        let Gesture::Range(d) = std::mem::take(&mut self.gesture) else {
            unreachable!()
        };
        let p = d.preview;
        let c = d.begin.context;
        let action = if p.kind == RangeKind::Length {
            (p.length != c.length).then_some(NoteAction::Length { length: p.length })
        } else if p.moved {
            (c.cycle != Some([p.start, p.end])).then_some(NoteAction::Cycle {
                start: p.start,
                end: p.end,
            })
        } else if p.kind == RangeKind::New {
            locate(c, d.begin.beat, d.begin.pixels_per_beat).map(|at| NoteAction::Locate { at })
        } else {
            None
        };
        if action.is_some() {
            self.gesture = Gesture::Committing(Submitted::Range(d));
        }
        action.map(|action| CommandPlan {
            revision: c.revision,
            status: CommandStatus::Done,
            action: Some(action),
        })
    }
    pub fn locate_plan(
        &self,
        context: RangeContext,
        beat: f64,
        pixels_per_beat: f64,
    ) -> Option<CommandPlan> {
        locate(context, beat, pixels_per_beat).map(|at| CommandPlan {
            revision: context.revision,
            status: CommandStatus::Done,
            action: Some(NoteAction::Locate { at }),
        })
    }
}
fn locate(context: RangeContext, beat: f64, pixels_per_beat: f64) -> Option<f64> {
    if !context.valid()
        || context.length == 0.0
        || !beat.is_finite()
        || !pixels_per_beat.is_finite()
        || pixels_per_beat <= 0.0
    {
        return None;
    }
    Some(if beat < 24.0 / pixels_per_beat {
        0.0
    } else {
        edit::clamp(edit::round(beat), 0.0, context.length - 1e-9)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> RangeContext {
        RangeContext {
            revision: 1,
            length: 16.0,
            looping: true,
            meter: 4.0,
            cycle: Some([4.0, 8.0]),
            enabled: true,
        }
    }
    fn begin(kind: RangeKind) -> RangeBegin {
        RangeBegin {
            kind,
            x: 100.0,
            beat: 5.0,
            pixels_per_beat: 36.0,
            context: context(),
        }
    }
    #[test]
    fn range_parts_make_complete_bar_previews_and_only_release_returns_an_action() {
        for (kind, beat, want) in [
            (RangeKind::Body, 9.0, [8.0, 12.0]),
            (RangeKind::Start, 1.0, [0.0, 8.0]),
            (RangeKind::End, 13.0, [4.0, 16.0]),
            (RangeKind::New, 14.0, [4.0, 16.0]),
        ] {
            let mut e = NoteEditor::default();
            assert!(e.press_range(begin(kind)));
            e.range_motion(102.0, beat);
            assert!(!e.range_preview().unwrap().moved);
            e.range_motion(140.0, beat);
            let p = e.range_preview().unwrap();
            assert_eq!([p.start, p.end], want);
            let plan = e.finish_range().unwrap();
            assert!(matches!(plan.action,Some(NoteAction::Cycle {start,end}) if [start,end]==want));
            assert!(e.range_pending() && !e.range_dragging());
            e.observe_range(context());
            assert!(e.range_pending());
            e.settle();
            assert!(e.range_preview().is_none());
        }
    }
    #[test]
    fn draw_the_first_cycle_on_an_empty_ruler() {
        let empty = RangeContext {
            length: 0.0,
            cycle: Some([0.0, 0.0]),
            ..context()
        };
        let mut editor = NoteEditor::default();
        let new_range = RangeBegin {
            beat: 0.2,
            context: empty,
            ..begin(RangeKind::New)
        };
        assert!(editor.press_range(new_range));
        assert!(editor.finish_range().is_none(), "a click alone leaves the song empty");
        assert!(editor.press_range(new_range));
        editor.range_motion(500.0, 19.8);
        editor.observe_range(empty);
        let preview = editor.range_preview().unwrap();
        assert_eq!([preview.start, preview.end, preview.length], [0.0, 20.0, 20.0]);
        assert!(matches!(
            editor.finish_range().unwrap().action,
            Some(NoteAction::Cycle { start: 0.0, end: 20.0 })
        ));
    }
    #[test]
    fn context_changes_cancel_without_a_commit_and_clock_only_observation_keeps_it() {
        for field in 0..7 {
            let mut e = NoteEditor::default();
            assert!(e.press_range(begin(RangeKind::Body)));
            e.range_motion(150.0, 9.0);
            e.observe_range(context());
            assert!(e.range_dragging());
            let mut changed = context();
            match field {
                0 => changed.revision += 1,
                1 => changed.length += 4.0,
                2 => changed.meter = 3.0,
                3 => changed.cycle = Some([0.0, 8.0]),
                4 => changed.enabled = false,
                5 => changed.looping = false,
                _ => changed.cycle = None,
            }
            e.observe_range(changed);
            assert!(!e.range_dragging());
            assert!(e.finish_range().is_none());
        }
    }
    #[test]
    fn click_and_no_change_release_do_not_leave_a_pending_gesture() {
        let mut e = NoteEditor::default();
        assert!(e.press_range(begin(RangeKind::Body)));
        assert!(e.finish_range().is_none());
        assert!(!e.range_pending());
        assert!(e.press_range(begin(RangeKind::New)));
        let plan = e.finish_range().unwrap();
        assert!(matches!(plan.action, Some(NoteAction::Locate { at: 5.0 })));
        e.settle();
        let plan = e.locate_plan(context(), 0.5, 36.0).unwrap();
        assert!(matches!(plan.action, Some(NoteAction::Locate { at: 0.0 })));
        let plan = e.locate_plan(context(), 99.0, 36.0).unwrap();
        assert!(matches!(plan.action,Some(NoteAction::Locate {at}) if at<16.0 && at>15.999));
        assert!(e.press_range(begin(RangeKind::Length)));
        e.range_motion(150.0, 10.0);
        assert_eq!(e.range_preview().unwrap().length, 12.0);
        assert!(matches!(
            e.finish_range().unwrap().action,
            Some(NoteAction::Length { length: 12.0 })
        ));
        e.clear();
        assert!(!e.range_pending());
    }
    /// With the loop off, the end grip of the bar over the whole song sets
    /// the song's end (exports keep it); over a cycle of its own, or with
    /// the loop on, it moves the cycle's end as before.
    #[test]
    fn with_the_loop_off_the_whole_songs_end_grip_sets_the_songs_end() {
        let whole = RangeContext {
            looping: false,
            cycle: Some([0.0, 16.0]),
            ..context()
        };
        for (to, want) in [(9.0, 8.0), (27.0, 28.0)] {
            let mut e = NoteEditor::default();
            assert!(e.press_range(RangeBegin {
                context: whole,
                ..begin(RangeKind::End)
            }));
            e.range_motion(150.0, to);
            let p = e.range_preview().unwrap();
            assert_eq!((p.kind, p.start, p.end, p.length), (RangeKind::Length, 0.0, want, want));
            assert!(matches!(
                e.finish_range().unwrap().action,
                Some(NoteAction::Length { length }) if length == want
            ));
        }
        for context in [
            RangeContext { looping: true, ..whole },
            RangeContext { cycle: Some([0.0, 8.0]), ..whole },
        ] {
            let mut e = NoteEditor::default();
            assert!(e.press_range(RangeBegin {
                context,
                ..begin(RangeKind::End)
            }));
            e.range_motion(150.0, 9.0);
            assert_eq!(e.range_preview().unwrap().kind, RangeKind::End);
            assert!(matches!(
                e.finish_range().unwrap().action,
                Some(NoteAction::Cycle { start: 0.0, end: 12.0 })
            ));
        }
    }
    #[test]
    fn malformed_inputs_and_song_limit_keep_complete_ranges() {
        for meter in [0.0, 1.5, 17.0, f64::NAN] {
            let mut b = begin(RangeKind::Body);
            b.context.meter = meter;
            assert!(!NoteEditor::default().press_range(b));
        }
        let mut b = begin(RangeKind::Body);
        b.context = RangeContext {
            length: 4095.0,
            meter: 7.0,
            cycle: Some([4081.0, 4088.0]),
            ..context()
        };
        let mut e = NoteEditor::default();
        assert!(e.press_range(b));
        e.range_motion(200.0, 9999.0);
        let p = e.range_preview().unwrap();
        assert_eq!([p.start, p.end], [4088.0, 4095.0]);
        e.range_motion(f64::NAN, 0.0);
        assert_eq!(e.range_preview().unwrap().start, 4088.0);
        assert!(e.cancel());
        assert!(e.finish_range().is_none());
    }
}
