//! Selection geometry is supplied by the renderer. Rust owns the gesture,
//! threshold, ordered union, cancellation and selected IDs; no document is edited.
use super::*;

#[derive(Clone, Copy, Debug)]
pub struct NoteBox {
    pub id: f64,
    /// Left, top, width, height in the host's pointer coordinate space.
    pub rect: [f64; 4],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarqueeState {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub moved: bool,
}
pub(super) struct Marquee {
    pub(super) revision: u64,
    state: MarqueeState,
    base: Vec<u64>,
}
impl NoteEditor {
    pub fn marquee(&self) -> Option<MarqueeState> {
        match &self.gesture {
            Gesture::Marquee(m) => Some(m.state),
            _ => None,
        }
    }
    /// Active pointer gestures, excluding a submitted note edit awaiting revision.
    pub fn interacting(&self) -> bool {
        matches!(
            self.gesture,
            Gesture::Note(_) | Gesture::Marquee(_) | Gesture::Region(_) | Gesture::Range(_)
        )
    }
    pub fn begin_marquee(
        &mut self,
        notes: &[DrawnNote],
        revision: u64,
        point: [f64; 2],
        extend: bool,
    ) -> bool {
        if !point.into_iter().all(f64::is_finite) {
            return false;
        }
        self.synchronize(notes, revision);
        if self.committing() {
            return false;
        }
        self.cancel();
        self.gesture = Gesture::Marquee(Marquee {
            revision,
            state: MarqueeState {
                from: point,
                to: point,
                moved: false,
            },
            base: if extend {
                self.order.clone()
            } else {
                Vec::new()
            },
        });
        true
    }
    pub fn marquee_motion(&mut self, notes: &[DrawnNote], boxes: &[NoteBox], point: [f64; 2]) {
        if !point.into_iter().all(f64::is_finite) {
            return;
        }
        let Gesture::Marquee(marquee) = &mut self.gesture else {
            return;
        };
        marquee.state.to = point;
        let from = marquee.state.from;
        if !marquee.state.moved && (point[0] - from[0]).hypot(point[1] - from[1]) < 3.0 {
            return;
        }
        marquee.state.moved = true;
        let x0 = from[0].min(point[0]);
        let x1 = from[0].max(point[0]);
        let y0 = from[1].min(point[1]);
        let y1 = from[1].max(point[1]);
        let available: BTreeSet<_> = notes
            .iter()
            .filter(|n| editable(n))
            .filter_map(|n| n.id.map(f64::to_bits))
            .collect();
        self.regions.clear_selection();
        self.selected.clear();
        self.order.clear();
        for key in marquee
            .base
            .iter()
            .copied()
            .chain(boxes.iter().filter_map(|b| {
                let [x, y, w, h] = b.rect;
                (b.id.is_finite()
                    && b.rect.into_iter().all(f64::is_finite)
                    && w >= 0.0
                    && h >= 0.0
                    && x <= x1
                    && x + w >= x0
                    && y <= y1
                    && y + h >= y0)
                    .then_some(b.id.to_bits())
            }))
        {
            if available.contains(&key) && self.selected.insert(key) {
                self.order.push(key);
            }
        }
    }
    /// A click has no note selection; the host may select the region under it.
    /// A travelled marquee keeps its selected IDs without a history transaction.
    pub fn finish_marquee(&mut self) -> Option<bool> {
        if self.marquee().is_none() {
            return None;
        }
        let Gesture::Marquee(marquee) = std::mem::take(&mut self.gesture) else {
            unreachable!()
        };
        let moved = marquee.state.moved;
        self.clear_region_selection();
        if !moved {
            self.selected.clear();
            self.order.clear();
        }
        Some(moved)
    }
    pub(super) fn cancel_marquee(&mut self) -> bool {
        if self.marquee().is_none() {
            return false;
        }
        let Gesture::Marquee(marquee) = std::mem::take(&mut self.gesture) else {
            unreachable!()
        };
        self.clear_region_selection();
        self.order = marquee.base;
        self.selected = self.order.iter().copied().collect();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(id: f64) -> DrawnNote {
        DrawnNote {
            id: Some(id),
            beat: id,
            midi: 60.0,
            duration: 0.5,
            velocity: 0.7,
            track: 0,
            layer: 0,
            raw: None,
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        }
    }
    fn boxes() -> Vec<NoteBox> {
        vec![
            NoteBox {
                id: 2.0,
                rect: [50.0, 40.0, 10.0, 10.0],
            },
            NoteBox {
                id: 1.0,
                rect: [10.0, 10.0, 20.0, 10.0],
            },
        ]
    }
    #[test]
    fn threshold_reversal_and_inclusive_edges_preserve_paint_order() {
        let notes = [note(1.0), note(2.0)];
        let mut e = NoteEditor::default();
        e.select(&notes, [1.0]);
        assert!(e.begin_marquee(&notes, 1, [0.0, 0.0], false));
        e.marquee_motion(&notes, &boxes(), [1.0, 1.0]);
        assert!(!e.marquee().unwrap().moved);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
        e.marquee_motion(&notes, &boxes(), [50.0, 40.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        assert_eq!(e.finish_marquee(), Some(true));
        assert!(!e.interacting());
        assert!(e.begin_marquee(&notes, 1, [50.0, 40.0], false));
        e.marquee_motion(&notes, &boxes(), [0.0, 0.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        assert!(
            e.finish().is_none(),
            "Selection never creates a musical transaction"
        );
        e.finish_marquee();
    }
    #[test]
    fn shift_union_cancel_and_a_click_have_explicit_selection_results() {
        let notes = [note(1.0), note(2.0)];
        let mut e = NoteEditor::default();
        e.select(&notes, [1.0]);
        e.begin_marquee(&notes, 1, [40.0, 30.0], true);
        e.marquee_motion(&notes, &boxes(), [60.0, 50.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0, 2.0]);
        e.marquee_motion(&notes, &boxes(), [41.0, 31.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
        assert!(e.cancel());
        assert!(!e.cancel());
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
        e.begin_marquee(&notes, 1, [0.0, 0.0], false);
        e.marquee_motion(&notes, &boxes(), [60.0, 50.0]);
        e.cancel();
        assert_eq!(e.ids().count(), 0);
        e.select(&notes, [2.0]);
        e.begin_marquee(&notes, 1, [0.0, 0.0], true);
        assert_eq!(e.finish_marquee(), Some(false));
        assert_eq!(e.ids().count(), 0);
    }
    #[test]
    fn changed_document_cancels_and_prunes_the_restored_base() {
        let notes = [note(1.0), note(2.0)];
        let mut e = NoteEditor::default();
        e.select(&notes, [2.0, 1.0]);
        e.begin_marquee(&notes, 1, [0.0, 0.0], true);
        e.marquee_motion(&notes, &boxes(), [60.0, 50.0]);
        e.synchronize(&notes[..1], 2);
        assert!(!e.interacting());
        assert_eq!(e.finish_marquee(), None);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
    }
    #[test]
    fn invalid_geometry_live_and_inactive_notes_cannot_join_selection() {
        let mut notes = [note(1.0), note(2.0), note(3.0), note(4.0)];
        notes[1].active = Some(false);
        notes[2].draft = Some(true);
        notes[3].open = Some(true);
        let mut e = NoteEditor::default();
        assert!(!e.begin_marquee(&notes, 1, [f64::NAN, 0.0], false));
        e.begin_marquee(&notes, 1, [0.0, 0.0], false);
        let mut geometry = (1..=5)
            .map(|id| NoteBox {
                id: id as f64,
                rect: [1.0, 1.0, 1.0, 1.0],
            })
            .collect::<Vec<_>>();
        geometry.push(NoteBox {
            id: 1.0,
            rect: [f64::NAN, 1.0, 2.0, 2.0],
        });
        e.marquee_motion(&notes, &geometry, [10.0, 10.0]);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0]);
        let state = e.marquee();
        e.marquee_motion(&notes, &geometry, [f64::INFINITY, 1.0]);
        assert_eq!(e.marquee(), state);
    }
}
