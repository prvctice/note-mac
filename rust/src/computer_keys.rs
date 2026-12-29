//! Computer-key piano bindings and held-pitch ownership. Event properties and
//! platform callbacks are requested in order; normalization remains the shared
//! note bus's job. Reset forgets ownership after the composition releases notes.
use crate::held_notes::HeldNotes;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub key: char,
    pub offset: u8,
}
pub const BINDINGS: [Binding; 18] = [
    Binding {
        key: 'a',
        offset: 0,
    },
    Binding {
        key: 'w',
        offset: 1,
    },
    Binding {
        key: 's',
        offset: 2,
    },
    Binding {
        key: 'e',
        offset: 3,
    },
    Binding {
        key: 'd',
        offset: 4,
    },
    Binding {
        key: 'f',
        offset: 5,
    },
    Binding {
        key: 't',
        offset: 6,
    },
    Binding {
        key: 'g',
        offset: 7,
    },
    Binding {
        key: 'y',
        offset: 8,
    },
    Binding {
        key: 'h',
        offset: 9,
    },
    Binding {
        key: 'u',
        offset: 10,
    },
    Binding {
        key: 'j',
        offset: 11,
    },
    Binding {
        key: 'k',
        offset: 12,
    },
    Binding {
        key: 'o',
        offset: 13,
    },
    Binding {
        key: 'l',
        offset: 14,
    },
    Binding {
        key: 'p',
        offset: 15,
    },
    Binding {
        key: ';',
        offset: 16,
    },
    Binding {
        key: '\'',
        offset: 17,
    },
];
pub fn binding(key: &[u16]) -> Option<usize> {
    if key.len() != 1 {
        return None;
    }
    BINDINGS.iter().position(|b| b.key as u16 == key[0])
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventFlag {
    Repeat,
    Meta,
    Control,
    Alt,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Down,
    Up,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldKey {
    pub binding: usize,
    pub midi: Option<f64>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Flag(EventFlag),
    RawKey,
    EditableTarget,
    LowerKey,
    Escape,
    Octave(i8),
    EnsureAudio,
    Normalize(u8),
    ReadMidi(u32),
    SetHeld(HeldKey),
    Play(u32),
    DeleteHeld(usize),
    Release(f64),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    None,
    Bool(bool),
    Key(Vec<u16>),
    Reference(u32),
    Midi(Option<f64>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Reply,
    Disposed,
    /// The held-key registry cannot issue another ticket.
    Exhausted,
}
/// Bindings down, in press order, in the shared registry
/// ([`crate::held_notes`]).
#[derive(Default)]
struct State {
    held: HeldNotes<usize, Option<f64>>,
    disposed: bool,
}
impl State {
    fn held(&self) -> Vec<HeldKey> {
        self.held
            .entries()
            .map(|e| HeldKey {
                binding: e.key,
                midi: e.value,
            })
            .collect()
    }
}
#[derive(Clone, Default)]
pub struct ComputerKeys {
    state: Rc<RefCell<State>>,
}
impl ComputerKeys {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn held(&self) -> Vec<HeldKey> {
        self.state.borrow().held()
    }
    pub fn reset(&self) {
        self.state.borrow_mut().held.clear();
    }
    pub fn operation(&self, command: Command) -> Operation {
        Operation {
            state: self.state.clone(),
            step: match command {
                Command::Down => Step::StartDown,
                Command::Up => Step::StartUp,
            },
        }
    }
    /// Mark terminal before the host unregisters listeners or releases notes.
    /// Already suspended events cannot restart after this boundary.
    pub fn dispose(&self) -> Vec<HeldKey> {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        let held = s.held();
        s.held.clear();
        held
    }
}
enum Step {
    StartDown,
    StartUp,
    Repeat,
    Meta,
    Control,
    Alt,
    RawKey,
    Editable,
    DownKey,
    UpKey,
    Ensured(usize),
    Normalized(usize),
    Midi { binding: usize, note: u32 },
    Held(u32),
    Released(Option<f64>),
    Done,
}
pub struct Operation {
    state: Rc<RefCell<State>>,
    step: Step,
}
fn boolean(reply: Reply) -> Result<bool, Error> {
    match reply {
        Reply::Bool(v) => Ok(v),
        _ => Err(Error::Reply),
    }
}
fn key(reply: Reply) -> Result<Vec<u16>, Error> {
    match reply {
        Reply::Key(v) => Ok(v),
        _ => Err(Error::Reply),
    }
}
impl Operation {
    fn effect(&mut self, next: Step, effect: Effect) -> Result<Option<Effect>, Error> {
        self.step = next;
        Ok(Some(effect))
    }
    pub fn advance(&mut self, reply: Reply) -> Result<Option<Effect>, Error> {
        if self.state.borrow().disposed {
            return Err(Error::Disposed);
        }
        match std::mem::replace(&mut self.step, Step::Done) {
            Step::StartDown => self.effect(Step::Repeat, Effect::Flag(EventFlag::Repeat)),
            Step::StartUp => self.effect(Step::UpKey, Effect::LowerKey),
            Step::Repeat => {
                if boolean(reply)? {
                    Ok(None)
                } else {
                    self.effect(Step::Meta, Effect::Flag(EventFlag::Meta))
                }
            }
            Step::Meta => {
                if boolean(reply)? {
                    Ok(None)
                } else {
                    self.effect(Step::Control, Effect::Flag(EventFlag::Control))
                }
            }
            Step::Control => {
                if boolean(reply)? {
                    Ok(None)
                } else {
                    self.effect(Step::Alt, Effect::Flag(EventFlag::Alt))
                }
            }
            Step::Alt => {
                if boolean(reply)? {
                    Ok(None)
                } else {
                    self.effect(Step::RawKey, Effect::RawKey)
                }
            }
            Step::RawKey => {
                if key(reply)?.iter().copied().eq("Escape".encode_utf16()) {
                    self.effect(Step::Done, Effect::Escape)
                } else {
                    self.effect(Step::Editable, Effect::EditableTarget)
                }
            }
            Step::Editable => {
                if boolean(reply)? {
                    Ok(None)
                } else {
                    self.effect(Step::DownKey, Effect::LowerKey)
                }
            }
            Step::DownKey => {
                let key = key(reply)?;
                if key == [b'z' as u16] {
                    return self.effect(Step::Done, Effect::Octave(-1));
                }
                if key == [b'x' as u16] {
                    return self.effect(Step::Done, Effect::Octave(1));
                }
                let Some(binding) = binding(&key) else {
                    return Ok(None);
                };
                if self.state.borrow().held.contains(&binding) {
                    return Ok(None);
                }
                self.effect(Step::Ensured(binding), Effect::EnsureAudio)
            }
            Step::Ensured(binding) => self.effect(
                Step::Normalized(binding),
                Effect::Normalize(BINDINGS[binding].offset),
            ),
            Step::Normalized(binding) => {
                let Reply::Reference(note) = reply else {
                    return Err(Error::Reply);
                };
                self.effect(Step::Midi { binding, note }, Effect::ReadMidi(note))
            }
            Step::Midi { binding, note } => {
                let Reply::Midi(midi) = reply else {
                    return Err(Error::Reply);
                };
                let held = HeldKey { binding, midi };
                self.state
                    .borrow_mut()
                    .held
                    .press(binding, midi)
                    .map_err(|_| Error::Exhausted)?;
                self.effect(Step::Held(note), Effect::SetHeld(held))
            }
            Step::Held(note) => self.effect(Step::Done, Effect::Play(note)),
            Step::UpKey => {
                let Some(binding) = binding(&key(reply)?) else {
                    return Ok(None);
                };
                let held = self.state.borrow_mut().held.release(&binding);
                match held {
                    Some(midi) => self.effect(Step::Released(midi), Effect::DeleteHeld(binding)),
                    None => Ok(None),
                }
            }
            Step::Released(midi) => match midi {
                // Two keys can snap to one pitch (In key): the last one up ends it.
                Some(midi) if !self.state.borrow().held.entries().any(|e| e.value == Some(midi)) => {
                    self.effect(Step::Done, Effect::Release(midi))
                }
                _ => Ok(None),
            },
            Step::Done => Ok(None),
        }
    }
}

struct BridgeOperation {
    owner: u32,
    operation: Operation,
    effect: Option<Effect>,
    key: Vec<u16>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    states: BTreeMap<u32, ComputerKeys>,
    operations: BTreeMap<u32, BridgeOperation>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        match self.next.checked_add(1) {
            Some(id) => {
                self.next = id;
                id
            }
            None => 0,
        }
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_computer_keys_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_computer_keys_binding(index: u32, field: u32) -> i32 {
    BINDINGS
        .get(index as usize)
        .map(|b| {
            if field == 0 {
                b.key as i32
            } else {
                i32::from(b.offset)
            }
        })
        .unwrap_or(-1)
}
#[no_mangle]
pub extern "C" fn note_computer_keys_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.states.insert(id, ComputerKeys::new());
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_reset(id: u32) {
    REGISTRY.with(|r| {
        if let Some(state) = r.borrow().states.get(&id) {
            state.reset();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_computer_keys_held(id: u32, index: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(model) = r.states.get(&id) else {
            return f64::NAN;
        };
        let state = model.state.borrow();
        if field == 0 {
            return state.held.len() as f64;
        }
        let Some(held) = state.held.entries().nth(index as usize).map(|e| HeldKey {
            binding: e.key,
            midi: e.value,
        }) else {
            return f64::NAN;
        };
        match field {
            1 => held.binding as f64,
            2 => {
                if held.midi.is_some() {
                    1.0
                } else {
                    0.0
                }
            }
            3 => held.midi.unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(state) = r.states.remove(&id) {
            state.dispose();
        }
        r.operations.retain(|_, op| op.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_computer_keys_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.states.len() as u32
        } else {
            r.operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_operation(owner: u32, up: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(model) = r.states.get(&owner).cloned() else {
            return 0;
        };
        let id = r.id();
        if id != 0 {
            r.operations.insert(
                id,
                BridgeOperation {
                    owner,
                    operation: model.operation(if up != 0 { Command::Up } else { Command::Down }),
                    effect: None,
                    key: vec![],
                },
            );
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_key(id: u32, unit: u32) {
    REGISTRY.with(|r| {
        if let Some(op) = r.borrow_mut().operations.get_mut(&id) {
            op.key.push(unit as u16);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_computer_keys_advance(id: u32, kind: u32, a: f64, b: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return 101;
        };
        let reply = match kind {
            0 => Reply::None,
            1 => Reply::Bool(a != 0.0),
            2 => Reply::Key(std::mem::take(&mut op.key)),
            3 => Reply::Reference(a as u32),
            4 => Reply::Midi(if b != 0.0 { Some(a) } else { None }),
            _ => return 99,
        };
        match op.operation.advance(reply) {
            Ok(Some(effect)) => {
                let code = match &effect {
                    Effect::Flag(_) => 1,
                    Effect::RawKey => 2,
                    Effect::EditableTarget => 3,
                    Effect::LowerKey => 4,
                    Effect::Escape => 5,
                    Effect::Octave(_) => 6,
                    Effect::EnsureAudio => 7,
                    Effect::Normalize(_) => 8,
                    Effect::ReadMidi(_) => 9,
                    Effect::SetHeld(_) => 10,
                    Effect::Play(_) => 11,
                    Effect::DeleteHeld(_) => 12,
                    Effect::Release(_) => 13,
                };
                op.effect = Some(effect);
                code
            }
            Ok(None) => 100,
            Err(Error::Disposed) => 101,
            Err(Error::Reply) => 99,
            Err(Error::Exhausted) => 102,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_value(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        match r.operations.get(&id).and_then(|op| op.effect.as_ref()) {
            Some(Effect::Flag(flag)) => *flag as u32 as f64,
            Some(Effect::Octave(d)) => f64::from(*d),
            Some(Effect::Normalize(offset)) => f64::from(*offset),
            Some(Effect::ReadMidi(reference) | Effect::Play(reference)) => f64::from(*reference),
            Some(Effect::SetHeld(held)) => match field {
                0 => held.binding as f64,
                1 => {
                    if held.midi.is_some() {
                        1.0
                    } else {
                        0.0
                    }
                }
                2 => held.midi.unwrap_or(f64::NAN),
                _ => f64::NAN,
            },
            Some(Effect::DeleteHeld(binding)) => *binding as f64,
            Some(Effect::Release(midi)) => *midi,
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_computer_keys_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(model: &ComputerKeys, command: Command, text: &str, midi: Option<f64>) -> Vec<Effect> {
        let mut op = model.operation(command);
        let mut reply = Reply::None;
        let mut effects = vec![];
        while let Some(effect) = op.advance(reply).unwrap() {
            reply = match &effect {
                Effect::Flag(_) | Effect::EditableTarget => Reply::Bool(false),
                Effect::RawKey => Reply::Key(text.encode_utf16().collect()),
                Effect::LowerKey => Reply::Key(text.to_lowercase().encode_utf16().collect()),
                Effect::Normalize(_) => Reply::Reference(1),
                Effect::ReadMidi(_) => Reply::Midi(midi),
                _ => Reply::None,
            };
            effects.push(effect);
        }
        effects
    }
    #[test]
    fn catalog_and_captured_pitch_survive_octave_changes() {
        assert_eq!(BINDINGS.len(), 18);
        assert_eq!(
            BINDINGS[0],
            Binding {
                key: 'a',
                offset: 0
            }
        );
        assert_eq!(
            BINDINGS[17],
            Binding {
                key: '\'',
                offset: 17
            }
        );
        let keys = ComputerKeys::new();
        let down = run(&keys, Command::Down, "A", Some(48.0));
        assert!(down.contains(&Effect::Normalize(0)));
        assert_eq!(
            keys.held(),
            vec![HeldKey {
                binding: 0,
                midi: Some(48.0)
            }]
        );
        assert!(!run(&keys, Command::Down, "a", Some(60.0)).contains(&Effect::EnsureAudio));
        assert!(run(&keys, Command::Down, "x", Some(60.0)).contains(&Effect::Octave(1)));
        assert!(run(&keys, Command::Up, "A", Some(60.0)).contains(&Effect::Release(48.0)));
        assert!(keys.held().is_empty());
    }
    #[test]
    fn repeat_and_modifier_gates_read_only_required_fields() {
        let keys = ComputerKeys::new();
        let mut repeated = keys.operation(Command::Down);
        assert_eq!(
            repeated.advance(Reply::None).unwrap(),
            Some(Effect::Flag(EventFlag::Repeat))
        );
        assert_eq!(repeated.advance(Reply::Bool(true)).unwrap(), None);
        let mut modified = keys.operation(Command::Down);
        modified.advance(Reply::None).unwrap();
        assert_eq!(
            modified.advance(Reply::Bool(false)).unwrap(),
            Some(Effect::Flag(EventFlag::Meta))
        );
        assert_eq!(modified.advance(Reply::Bool(true)).unwrap(), None);
        let escape = run(&keys, Command::Down, "Escape", None);
        assert_eq!(escape.last(), Some(&Effect::Escape));
        assert!(!escape.contains(&Effect::EditableTarget));
    }
    #[test]
    fn keyup_removes_before_release_and_reset_never_releases() {
        let keys = ComputerKeys::new();
        run(&keys, Command::Down, "a", Some(50.0));
        let mut up = keys.operation(Command::Up);
        assert_eq!(up.advance(Reply::None).unwrap(), Some(Effect::LowerKey));
        assert_eq!(
            up.advance(Reply::Key(vec![b'a' as u16])).unwrap(),
            Some(Effect::DeleteHeld(0))
        );
        assert!(keys.held().is_empty());
        assert_eq!(
            up.advance(Reply::None).unwrap(),
            Some(Effect::Release(50.0))
        );
        run(&keys, Command::Down, "s", Some(52.0));
        keys.reset();
        assert!(keys.held().is_empty());
        assert!(!run(&keys, Command::Up, "s", None)
            .iter()
            .any(|e| matches!(e, Effect::Release(_))));
    }
    #[test]
    fn held_commit_precedes_note_on_and_reset_does_not_cancel_pending_press() {
        let keys = ComputerKeys::new();
        let mut op = keys.operation(Command::Down);
        let mut reply = Reply::None;
        loop {
            match op.advance(reply).unwrap().unwrap() {
                Effect::Flag(_) | Effect::EditableTarget => reply = Reply::Bool(false),
                Effect::RawKey | Effect::LowerKey => reply = Reply::Key(vec![b'a' as u16]),
                Effect::EnsureAudio => {
                    run(&keys, Command::Down, "s", Some(52.0));
                    reply = Reply::None;
                }
                Effect::Normalize(_) => {
                    keys.reset();
                    reply = Reply::Reference(4);
                }
                Effect::ReadMidi(4) => reply = Reply::Midi(Some(60.0)),
                Effect::SetHeld(held) => {
                    assert_eq!(keys.held(), vec![held]);
                    assert_eq!(op.advance(Reply::None).unwrap(), Some(Effect::Play(4)));
                    break;
                }
                _ => panic!("unexpected input effect"),
            }
        }
    }
    #[test]
    fn missing_pitch_is_still_owned_until_keyup() {
        let keys = ComputerKeys::new();
        run(&keys, Command::Down, "a", None);
        assert_eq!(keys.held().len(), 1);
        assert!(!run(&keys, Command::Down, "a", Some(60.0)).contains(&Effect::EnsureAudio));
        assert_eq!(
            run(&keys, Command::Up, "a", None),
            vec![Effect::LowerKey, Effect::DeleteHeld(0)]
        );
        assert!(keys.held().is_empty());
    }
    #[test]
    fn disposed_events_cannot_resume_and_instances_are_independent() {
        let a = ComputerKeys::new();
        let b = ComputerKeys::new();
        run(&a, Command::Down, "a", Some(60.0));
        run(&b, Command::Down, "s", Some(62.0));
        let mut pending = a.operation(Command::Down);
        pending.advance(Reply::None).unwrap();
        assert_eq!(
            a.dispose(),
            vec![HeldKey {
                binding: 0,
                midi: Some(60.0)
            }]
        );
        assert_eq!(pending.advance(Reply::Bool(false)), Err(Error::Disposed));
        assert_eq!(b.held().len(), 1);
        let mut ids = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(ids.id(), u32::MAX);
        assert_eq!(ids.id(), 0);
        assert_eq!(ids.id(), 0);
    }
}
