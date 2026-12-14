//! Native projection of the shared computer and pointer keyboard models.
//! Their pitch union reaches the existing bus through one Player owner.
use crate::keyboard_surface::{KeyboardSurface, PaintedKey, Strike};
use eframe::egui::{Key, Modifiers, Pos2, Rect};
use note_core::keyboard_input::Command as PointerCommand;
use note_core::{
    computer_keys::{Command, ComputerKeys, Effect, EventFlag, Reply, BINDINGS},
    keyboard_view, music, pitch,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteEdge {
    On(u8),
    NormalizedOn(Strike),
    Off(u8),
}
#[derive(Default, Debug, PartialEq)]
pub struct InputResult {
    pub edges: Vec<NoteEdge>,
    pub escape: bool,
}
/// Proof that forgetting this keyboard's notes cannot strand a voice: the
/// session was asked to release the player's notes, or is ending, or
/// nothing from this keyboard sounds. [`NativeKeyboard::reset`] spends one,
/// so no caller can forget local ownership and leave a note held.
#[must_use = "a release proof is spent by NativeKeyboard::reset"]
pub struct Released(());
impl Released {
    /// Made only next to the command that releases every player note (the
    /// app's `release_player`, `stop_session` and `close_session`).
    pub(crate) fn sent() -> Self {
        Self(())
    }
}
/// The computer keys and the pointer keyboard, two models in the shared
/// held-note registry. `sounding` is not a third owner: it is the union of
/// the two that was last sent as note edges, kept only to diff the next one.
pub struct NativeKeyboard {
    keys: ComputerKeys,
    base: f64,
    surface: KeyboardSurface,
    sounding: [bool; 128],
}
impl Default for NativeKeyboard {
    fn default() -> Self {
        Self {
            keys: ComputerKeys::new(),
            base: 60.0,
            surface: KeyboardSurface::default(),
            sounding: [false; 128],
        }
    }
}
impl NativeKeyboard {
    pub fn event(
        &mut self,
        key: Key,
        pressed: bool,
        repeat: bool,
        modifiers: Modifiers,
        editable: bool,
    ) -> InputResult {
        // egui's names for these punctuation keys are words, while its logical
        // letter names already match the browser's lowercase conversion.
        let name = match key {
            Key::Semicolon => ";",
            Key::Quote => "'",
            _ => key.name(),
        };
        let mut operation = self
            .keys
            .operation(if pressed { Command::Down } else { Command::Up });
        let mut reply = Reply::None;
        let mut midi = None;
        let mut escape = false;
        while let Some(effect) = operation
            .advance(reply)
            .expect("native computer-key replies match their effects")
        {
            reply = match effect {
                Effect::Flag(flag) => Reply::Bool(match flag {
                    EventFlag::Repeat => repeat,
                    EventFlag::Meta => modifiers.mac_cmd || modifiers.command,
                    EventFlag::Control => modifiers.ctrl,
                    EventFlag::Alt => modifiers.alt,
                }),
                Effect::RawKey => Reply::Key(name.encode_utf16().collect()),
                Effect::EditableTarget => Reply::Bool(editable),
                Effect::LowerKey => Reply::Key(name.to_lowercase().encode_utf16().collect()),
                Effect::Escape => {
                    escape = true;
                    Reply::None
                }
                Effect::Octave(delta) => {
                    self.shift_octave(delta);
                    Reply::None
                }
                Effect::Normalize(offset) => {
                    // This audition host has no key/scale selector yet. Use the
                    // same normalizer in its explicit chromatic, root-zero mode.
                    midi = Some(pitch::note_quantize(
                        self.base + f64::from(offset),
                        0.0,
                        0,
                        0,
                    ));
                    Reply::Reference(1)
                }
                Effect::ReadMidi(_) => Reply::Midi(midi),
                Effect::EnsureAudio
                | Effect::SetHeld(_)
                | Effect::Play(_)
                | Effect::DeleteHeld(_)
                | Effect::Release(_) => Reply::None,
            };
        }
        InputResult {
            edges: self.reconcile(&self.surface.held(), None),
            escape,
        }
    }
    pub fn pointer_event(
        &mut self,
        command: PointerCommand,
        id: u32,
        point: Pos2,
    ) -> Vec<NoteEdge> {
        let mut edges = Vec::new();
        // Reconcile each shared Off and On separately. Final-state-only diffing
        // would reorder descending glissando or erase off/on on the same pitch.
        for step in self.surface.event(command, id, point) {
            edges.extend(self.reconcile(&step.held, step.strike));
        }
        edges
    }
    pub fn layout(&mut self, viewport_width: f64, rect: Rect) {
        self.surface.layout(self.base, viewport_width, rect);
    }
    pub fn shift_octave(&mut self, delta: i8) {
        self.base = keyboard_view::shift_octave(self.base, f64::from(delta));
        self.surface.rebase(self.base);
    }
    pub fn surface_keys(&self) -> &[PaintedKey] {
        self.surface.keys()
    }
    pub fn key_rect(&self, midi: u8) -> Option<Rect> {
        self.surface.key_rect(midi)
    }
    pub fn captures(&self) -> usize {
        self.surface.captures()
    }
    #[cfg(test)]
    pub fn pointer(&mut self, index: usize, down: bool) -> Vec<NoteEdge> {
        // Existing overlap/lifecycle assertions now traverse the real shared
        // pointer model, using the previous fixture's named white pitches.
        const FIXTURE_MIDI: [u8; 8] = [60, 62, 64, 65, 67, 69, 71, 72];
        self.layout(
            800.0,
            Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(600.0, 100.0)),
        );
        let rect = self.key_rect(FIXTURE_MIDI[index]).unwrap();
        self.pointer_event(
            if down {
                PointerCommand::Down
            } else {
                PointerCommand::Up
            },
            index as u32 + 1,
            Pos2::new(rect.center().x, rect.top() + rect.height() * 0.8),
        )
    }
    fn reconcile(&mut self, pointer: &[u8], strike: Option<Strike>) -> Vec<NoteEdge> {
        let mut next = [false; 128];
        for key in self.keys.held() {
            if let Some(midi) = key.midi {
                next[midi as usize] = true;
            }
        }
        for midi in pointer {
            next[usize::from(*midi)] = true;
        }
        let mut edges = Vec::new();
        for (midi, down) in next.into_iter().enumerate() {
            if down != self.sounding[midi] {
                edges.push(if down {
                    match strike.filter(|strike| usize::from(strike.midi) == midi) {
                        Some(strike) => NoteEdge::NormalizedOn(strike),
                        None => NoteEdge::On(midi as u8),
                    }
                } else {
                    NoteEdge::Off(midi as u8)
                });
            }
        }
        self.sounding = next;
        edges
    }
    pub fn active(&self) -> bool {
        self.sounding.iter().any(|down| *down)
    }
    /// Nothing from this keyboard sounds: forgetting it needs no release.
    pub fn silent(&self) -> Option<Released> {
        (!self.active()).then_some(Released(()))
    }
    /// Forget local ownership, once the session has been asked to release
    /// every player note (or none sounds): `released` proves it. Individual
    /// note-offs are not queued again.
    pub fn reset(&mut self, _released: Released) {
        self.keys.reset();
        self.surface.reset();
        self.sounding.fill(false);
    }
    pub fn pad_label(&self, midi: u8) -> String {
        let note = music::note_name(f64::from(midi)).unwrap_or_default();
        match BINDINGS
            .iter()
            .find(|binding| self.base + f64::from(binding.offset) == f64::from(midi))
        {
            Some(binding) => format!("{note}  ·  {}", binding.key.to_ascii_uppercase()),
            None => note,
        }
    }
    pub fn hint(&self) -> String {
        let bindings = BINDINGS
            .iter()
            .map(|binding| binding.key.to_ascii_uppercase().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "Keyboard {bindings} · Z/X octave · {} base. Focus loss releases your notes.",
            music::note_name(self.base).unwrap_or_default()
        )
    }
}
impl Drop for NativeKeyboard {
    fn drop(&mut self) {
        self.keys.dispose();
        self.surface.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(input: &mut NativeKeyboard, key: Key, down: bool) -> InputResult {
        input.event(key, down, false, Modifiers::NONE, false)
    }
    #[test]
    fn all_shared_bindings_reach_the_native_host_without_a_second_mapping() {
        let mut input = NativeKeyboard::default();
        for binding in BINDINGS {
            let event = Key::from_name(&binding.key.to_string()).unwrap();
            assert_eq!(
                key(&mut input, event, true).edges,
                vec![NoteEdge::On(60 + binding.offset)]
            );
            assert!(key(&mut input, event, true).edges.is_empty());
            assert_eq!(
                key(&mut input, event, false).edges,
                vec![NoteEdge::Off(60 + binding.offset)]
            );
        }
        assert!(!input.active());
    }
    #[test]
    fn modifiers_typing_repeat_and_release_use_the_shared_guards() {
        let mut input = NativeKeyboard::default();
        for modifiers in [
            Modifiers::COMMAND,
            Modifiers {
                ctrl: true,
                ..Modifiers::NONE
            },
            Modifiers {
                mac_cmd: true,
                ..Modifiers::NONE
            },
            Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
        ] {
            assert!(input
                .event(Key::W, true, false, modifiers, false)
                .edges
                .is_empty());
        }
        assert!(input
            .event(Key::W, true, true, Modifiers::NONE, false)
            .edges
            .is_empty());
        assert!(input
            .event(Key::W, true, false, Modifiers::NONE, true)
            .edges
            .is_empty());
        assert_eq!(key(&mut input, Key::W, true).edges, vec![NoteEdge::On(61)]);
        assert_eq!(
            input
                .event(
                    Key::W,
                    false,
                    true,
                    Modifiers {
                        ctrl: true,
                        ..Modifiers::NONE
                    },
                    true
                )
                .edges,
            vec![NoteEdge::Off(61)]
        );
        assert!(
            input
                .event(Key::Escape, true, false, Modifiers::NONE, true)
                .escape
        );
        assert!(
            !input
                .event(Key::Escape, true, true, Modifiers::NONE, false)
                .escape
        );
    }
    #[test]
    fn octave_changes_retain_original_pitches_and_shared_octave_limits() {
        let mut input = NativeKeyboard::default();
        assert_eq!(key(&mut input, Key::A, true).edges, vec![NoteEdge::On(60)]);
        key(&mut input, Key::Z, true);
        assert_eq!(key(&mut input, Key::S, true).edges, vec![NoteEdge::On(50)]);
        assert_eq!(
            key(&mut input, Key::A, false).edges,
            vec![NoteEdge::Off(60)]
        );
        assert_eq!(
            key(&mut input, Key::S, false).edges,
            vec![NoteEdge::Off(50)]
        );
        for _ in 0..10 {
            key(&mut input, Key::Z, true);
        }
        assert_eq!(input.base, 24.0);
        for _ in 0..10 {
            key(&mut input, Key::X, true);
        }
        assert_eq!(input.base, 60.0);
    }
    #[test]
    fn pointer_and_keyboard_share_a_pitch_until_both_release_in_either_order() {
        let mut input = NativeKeyboard::default();
        assert_eq!(
            input.pointer(0, true),
            vec![NoteEdge::NormalizedOn(Strike {
                midi: 60,
                velocity: pitch::note_velocity(0, 0.8)
            })]
        );
        assert!(key(&mut input, Key::A, true).edges.is_empty());
        assert!(input.pointer(0, false).is_empty());
        assert_eq!(
            key(&mut input, Key::A, false).edges,
            vec![NoteEdge::Off(60)]
        );
        assert_eq!(key(&mut input, Key::S, true).edges, vec![NoteEdge::On(62)]);
        assert!(input.pointer(1, true).is_empty());
        assert!(key(&mut input, Key::S, false).edges.is_empty());
        assert_eq!(input.pointer(1, false), vec![NoteEdge::Off(62)]);
    }
    #[test]
    fn overlapping_octaves_and_reset_do_not_strand_or_resurrect_notes() {
        let mut input = NativeKeyboard::default();
        key(&mut input, Key::A, true);
        key(&mut input, Key::Z, true);
        assert!(key(&mut input, Key::K, true).edges.is_empty()); // same C4
        assert!(key(&mut input, Key::A, false).edges.is_empty());
        assert_eq!(
            key(&mut input, Key::K, false).edges,
            vec![NoteEdge::Off(60)]
        );
        key(&mut input, Key::W, true);
        input.pointer(1, true);
        assert!(
            input.silent().is_none(),
            "notes sound: a reset needs a release"
        );
        input.reset(Released::sent());
        assert!(!input.active());
        assert!(input.silent().is_some());
        assert!(input
            .event(Key::W, true, true, Modifiers::NONE, false)
            .edges
            .is_empty());
        assert!(key(&mut input, Key::W, false).edges.is_empty());
        assert!(input.pointer(1, false).is_empty());
        assert_eq!(key(&mut input, Key::W, true).edges, vec![NoteEdge::On(49)]);
    }
    #[test]
    fn native_surface_glissando_preserves_union_and_normalized_velocity() {
        let mut input = NativeKeyboard::default();
        input.layout(
            600.0,
            Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(600.0, 100.0)),
        );
        let at = |input: &NativeKeyboard, midi| {
            let rect = input.key_rect(midi).unwrap();
            Pos2::new(rect.center().x, rect.top() + rect.height() * 0.8)
        };
        let down = at(&input, 64);
        assert_eq!(
            input.pointer_event(PointerCommand::Down, 1, down),
            [NoteEdge::NormalizedOn(Strike {
                midi: 64,
                velocity: pitch::note_velocity(0, 0.8)
            })]
        );
        assert!(key(&mut input, Key::D, true).edges.is_empty());
        let next = at(&input, 60);
        assert_eq!(
            input.pointer_event(PointerCommand::Move, 1, next),
            [NoteEdge::NormalizedOn(Strike {
                midi: 60,
                velocity: pitch::note_velocity(0, 0.8)
            })]
        );
        assert_eq!(key(&mut input, Key::D, false).edges, [NoteEdge::Off(64)]);
        let black = input.key_rect(61).unwrap();
        let next = black.center();
        assert_eq!(
            input.pointer_event(PointerCommand::Move, 1, next),
            [
                NoteEdge::Off(60),
                NoteEdge::NormalizedOn(Strike {
                    midi: 61,
                    velocity: pitch::note_velocity(0, 0.5)
                })
            ]
        );
        input.reset(Released::sent());
        assert_eq!(input.captures(), 0);
        assert!(!input.active());
        assert!(input
            .pointer_event(PointerCommand::Up, 1, Pos2::ZERO)
            .is_empty());
    }
    #[test]
    fn octave_reprojects_pointer_hits_in_the_same_batch_without_rewriting_held_notes() {
        let mut input = NativeKeyboard::default();
        input.layout(
            600.0,
            Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(600.0, 100.0)),
        );
        let old = input.key_rect(60).unwrap();
        let point = Pos2::new(old.center().x, old.top() + old.height() * 0.8);
        assert_eq!(key(&mut input, Key::A, true).edges, [NoteEdge::On(60)]);
        assert!(key(&mut input, Key::Z, true).edges.is_empty());
        assert_eq!(
            input.pointer_event(PointerCommand::Down, 1, point),
            [NoteEdge::NormalizedOn(Strike {
                midi: 48,
                velocity: pitch::note_velocity(0, 0.8)
            })]
        );
        assert_eq!(key(&mut input, Key::A, false).edges, [NoteEdge::Off(60)]);
        assert_eq!(
            input.pointer_event(PointerCommand::Up, 1, point),
            [NoteEdge::Off(48)]
        );
    }
}
