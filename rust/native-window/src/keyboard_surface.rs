//! Native geometry/capture services for the shared pointer-key model. Layout,
//! glissando and strike normalization remain in note_core, not in the painter.
use eframe::egui::{Pos2, Rect, Vec2};
use note_core::{
    keyboard_input::{
        Advance, Command, Effect, EventField, Key, KeyboardInput, Method, Reference, Reply,
    },
    keyboard_view::{KeyKind, KeyboardLayout},
    pitch,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub midi: u8,
    pub velocity: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PointerStep {
    /// Current pointer owners at this specific On/Off effect. This is a short
    /// operation-local projection, never a second retained note catalog.
    pub held: Vec<u8>,
    pub strike: Option<Strike>,
}
#[derive(Clone, Copy, Debug)]
pub struct PaintedKey {
    pub midi: u8,
    pub kind: KeyKind,
    pub rect: Rect,
}
#[derive(Default)]
pub struct KeyboardSurface {
    model: KeyboardInput,
    keys: Vec<PaintedKey>,
    bounds: Option<(f64, Rect)>,
    captures: BTreeSet<u32>,
    disposed: bool,
}
impl KeyboardSurface {
    pub fn layout(&mut self, base: f64, viewport_width: f64, rect: Rect) {
        if self.disposed {
            return;
        }
        self.bounds = Some((viewport_width, rect));
        let layout = KeyboardLayout::new(base, viewport_width)
            .expect("the native octave base is bounded by shared keyboard_view");
        self.keys = layout
            .keys()
            .iter()
            .map(|key| PaintedKey {
                midi: key.midi as u8,
                kind: key.kind,
                rect: Rect::from_min_size(
                    Pos2::new(
                        rect.left() + rect.width() * key.left as f32 / 100.0,
                        rect.top(),
                    ),
                    Vec2::new(
                        rect.width() * key.width as f32 / 100.0,
                        rect.height()
                            * if key.kind == KeyKind::Black {
                                0.58
                            } else {
                                1.0
                            },
                    ),
                ),
            })
            .collect();
    }
    pub fn rebase(&mut self, base: f64) {
        if let Some((viewport_width, rect)) = self.bounds {
            self.layout(base, viewport_width, rect);
        }
    }
    pub fn keys(&self) -> &[PaintedKey] {
        &self.keys
    }
    pub fn held(&self) -> Vec<u8> {
        self.model
            .held()
            .iter()
            .filter_map(|h| h.midi.map(|v| v as u8))
            .collect()
    }
    pub fn captures(&self) -> usize {
        self.captures.len()
    }
    pub fn key_rect(&self, midi: u8) -> Option<Rect> {
        self.keys.iter().find(|k| k.midi == midi).map(|k| k.rect)
    }
    fn hit(&self, point: Pos2) -> Option<Key> {
        // The shared descriptors are white first, black last: reverse hit-test
        // order gives raised black keys the same precedence as the web surface.
        self.keys
            .iter()
            .enumerate()
            .rev()
            .find(|(_, key)| key.rect.contains(point))
            .map(|(index, key)| Key {
                pitch: f64::from(key.midi),
                element: Reference(index as u32 + 1),
            })
    }
    pub fn event(&mut self, command: Command, pointer: u32, point: Pos2) -> Vec<PointerStep> {
        if self.disposed {
            return Vec::new();
        }
        let mut operation = self.model.start(command);
        let mut reply = None;
        let mut strike = None;
        let mut steps = Vec::new();
        loop {
            let effect = match operation.advance(reply.take()) {
                Advance::Complete => break,
                Advance::Effect(effect) => effect,
                Advance::Failed(error) => panic!("native pointer host reply contract: {error:?}"),
                Advance::Waiting => panic!("native pointer host unexpectedly suspended"),
            };
            reply = Some(match effect {
                Effect::Event(field) => Reply::Number(match field {
                    EventField::X => f64::from(point.x),
                    EventField::Y => f64::from(point.y),
                    EventField::Pointer => f64::from(pointer),
                }),
                Effect::HitTest { x, y } => Reply::Key(self.hit(Pos2::new(x as f32, y as f32))),
                Effect::Capture(method) => Reply::Reference(Reference(match method {
                    Method::SetCapture => 1,
                    Method::Normalize => 2,
                    Method::Quantize => 3,
                })),
                Effect::SetCapture { .. } => {
                    self.captures.insert(pointer);
                    Reply::None
                }
                Effect::Bounds(reference) => {
                    let rect = self.keys[reference.0 as usize - 1].rect;
                    Reply::Bounds {
                        top: f64::from(rect.top()),
                        height: f64::from(rect.height()),
                    }
                }
                Effect::Normalize { key, touch, .. } => {
                    strike = Some(Strike {
                        midi: pitch::note_quantize(key, 0.0, 0, 0) as u8,
                        velocity: pitch::note_velocity(0, touch),
                    });
                    Reply::Reference(Reference(1))
                }
                Effect::Quantize { key, .. } => Reply::Number(pitch::note_quantize(key, 0.0, 0, 0)),
                Effect::NoteMidi(_) => Reply::Midi(strike.map(|s| f64::from(s.midi))),
                Effect::On { .. } => {
                    steps.push(PointerStep {
                        held: self.held(),
                        strike,
                    });
                    Reply::None
                }
                Effect::Off(_) => {
                    // The shared model emits Off before updating its held row.
                    // Exclude that row only for this edge, preserving other
                    // contacts and the computer-key owner's identical pitch.
                    let held = self
                        .model
                        .held()
                        .iter()
                        .filter(|h| h.pointer != f64::from(pointer))
                        .filter_map(|h| h.midi.map(|v| v as u8))
                        .collect();
                    steps.push(PointerStep { held, strike: None });
                    Reply::None
                }
                Effect::EnsureAudio
                | Effect::SetHeld(_)
                | Effect::DeleteHeld(_)
                | Effect::ClearHeld
                | Effect::PreventDefault => Reply::None,
            });
        }
        if command == Command::Up {
            self.captures.remove(&pointer);
        }
        steps
    }
    /// Caller already sent ReleasePlayer/Stop. Shared Reset is forget-only;
    /// finish capture receipts with Up after reset, without duplicate note offs.
    pub fn reset(&mut self) {
        self.event(Command::Reset, 0, Pos2::ZERO);
        for pointer in self.captures.iter().copied().collect::<Vec<_>>() {
            self.event(Command::Up, pointer, Pos2::ZERO);
        }
    }
    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.model.dispose();
        self.captures.clear();
        self.keys.clear();
        self.bounds = None;
    }
}
impl Drop for KeyboardSurface {
    fn drop(&mut self) {
        self.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn surface(width: f32) -> KeyboardSurface {
        let mut surface = KeyboardSurface::default();
        surface.layout(
            60.0,
            f64::from(width),
            Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 100.0)),
        );
        surface
    }
    fn point(surface: &KeyboardSurface, midi: u8, depth: f32) -> Pos2 {
        let rect = surface.key_rect(midi).unwrap();
        Pos2::new(rect.center().x, rect.top() + rect.height() * depth)
    }
    #[test]
    fn shared_geometry_resolves_black_overlap_and_resizes_without_losing_contacts() {
        let mut s = surface(600.0);
        assert_eq!(s.keys().len(), 13);
        let black = s.key_rect(61).unwrap();
        assert_eq!(s.hit(black.center()).unwrap().pitch, 61.0);
        assert_eq!(
            s.hit(Pos2::new(black.center().x, 90.0)).unwrap().pitch,
            62.0
        );
        s.event(Command::Down, 7, point(&s, 61, 0.5));
        s.layout(
            48.0,
            800.0,
            Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 100.0)),
        );
        assert_eq!(s.keys().len(), 25);
        assert_eq!(s.held(), [61]);
        assert_eq!(
            s.event(Command::Up, 7, Pos2::ZERO)[0].held,
            Vec::<u8>::new()
        );
        assert_eq!(s.captures(), 0);
        let new = s.event(Command::Down, 8, point(&s, 48, 0.8));
        assert_eq!(new[0].strike.unwrap().midi, 48);
        s.event(Command::Up, 8, Pos2::ZERO);
        assert_eq!(s.captures(), 0);
    }
    #[test]
    fn descending_gliss_emits_off_before_on_and_same_key_ignores_velocity_motion() {
        let mut s = surface(600.0);
        let down = s.event(Command::Down, 1, point(&s, 64, 0.8));
        assert_eq!(
            down[0].strike.unwrap().velocity,
            pitch::note_velocity(0, 0.8)
        );
        assert!(s.event(Command::Move, 1, point(&s, 64, 0.9)).is_empty());
        let slide = s.event(Command::Move, 1, point(&s, 61, 0.5));
        assert_eq!(slide.len(), 2);
        assert_eq!(
            slide[0],
            PointerStep {
                held: vec![],
                strike: None
            }
        );
        assert_eq!(
            slide[1],
            PointerStep {
                held: vec![61],
                strike: Some(Strike {
                    midi: 61,
                    velocity: pitch::note_velocity(0, 0.5)
                })
            }
        );
        assert!(s
            .event(Command::Move, 1, Pos2::new(-20.0, 130.0))
            .is_empty());
        assert_eq!(s.held(), [61]);
        s.event(Command::Up, 1, Pos2::new(-20.0, 130.0));
        assert!(s.held().is_empty());
        assert_eq!(s.captures(), 0);
    }
    #[test]
    fn independent_contacts_reset_and_terminal_cleanup_are_distinct() {
        let mut s = surface(600.0);
        s.event(Command::Down, 1, point(&s, 60, 0.8));
        s.event(Command::Down, 2, point(&s, 64, 0.8));
        assert_eq!(s.captures(), 2);
        assert_eq!(s.event(Command::Up, 1, Pos2::ZERO)[0].held, [64]);
        s.reset();
        assert!(s.held().is_empty());
        assert_eq!(s.captures(), 0);
        assert!(s.event(Command::Up, 2, Pos2::ZERO).is_empty());
        s.event(Command::Down, 3, point(&s, 60, 0.8));
        s.dispose();
        s.dispose();
        assert!(s.event(Command::Down, 4, Pos2::ZERO).is_empty());
        assert_eq!(s.captures(), 0);
        assert!(s.held().is_empty());
    }
}
