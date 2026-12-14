//! Focused on-screen key activation. Hosts supply focus/element identities and
//! note normalization; the shared note bus remains the sole voice authority.
use crate::held_notes::{HeldNotes, NoteKey, Ticket};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference(pub u32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub key: KeyId,
    pub midi: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Press(KeyId),
    Release(KeyId),
    ReleaseAll,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Ready,
    EnsureAudio,
    Normalize(KeyId),
    NoteMidi(Reference),
    SetHeld(Held),
    DeleteHeld(KeyId),
    On {
        note: Reference,
        midi: Option<f64>,
    },
    Off(f64),
    /// Invoke the current public release callback. A native host normally runs
    /// Command::Release; the browser preserves its public receiver and lookup.
    ReleaseKey(KeyId),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    None,
    Bool(bool),
    Reference(Reference),
    Midi(Option<f64>),
    Thrown(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Disposed,
    InvalidReply,
    Exhausted,
    Host(u32),
}
impl NoteKey for KeyId {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}
/// Focused keys down, in press order, in the shared registry
/// ([`crate::held_notes`]).
#[derive(Default)]
struct State {
    held: HeldNotes<KeyId, Option<f64>>,
    disposed: bool,
}
impl State {
    fn get(&self, key: KeyId) -> Option<Held> {
        self.held.get(&key).map(|midi| Held { key, midi: *midi })
    }
    fn set(&mut self, held: Held) -> Result<(), Failure> {
        self.held
            .press(held.key, held.midi)
            .map_err(|_| Failure::Exhausted)?;
        Ok(())
    }
}
#[derive(Clone, Default)]
pub struct KeyActivation {
    state: Rc<RefCell<State>>,
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
impl KeyActivation {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn held(&self) -> Vec<Held> {
        self.state
            .borrow()
            .held
            .entries()
            .map(|e| Held {
                key: e.key,
                midi: e.value,
            })
            .collect()
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state: self.state.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<(), Failure> {
        let mut operation = self.start(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(effect) => reply = Some(host.effect(effect)),
                Advance::Complete => return Ok(()),
                Advance::Failed(e) => return Err(e),
                Advance::Waiting => return Err(Failure::InvalidReply),
            }
        }
    }
    /// Invalidate first; the host attempts every returned note release outside
    /// the model borrow. Shared-pitch cleanup may be coalesced by the bus host.
    pub fn dispose(&self) -> Vec<Held> {
        let mut state = self.state.borrow_mut();
        state.disposed = true;
        let held = state
            .held
            .entries()
            .map(|e| Held {
                key: e.key,
                midi: e.value,
            })
            .collect();
        state.held.clear();
        held
    }
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Yield {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for Yield {
    type Output = Reply;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Reply> {
        if let Some(effect) = self.effect.take() {
            self.mailbox.borrow_mut().effect = Some(effect);
            return Poll::Pending;
        }
        self.mailbox
            .borrow_mut()
            .reply
            .take()
            .map(Poll::Ready)
            .unwrap_or(Poll::Pending)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Advance {
    Effect(Effect),
    Complete,
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    mailbox: Rc<RefCell<Mailbox>>,
    future: Pin<Box<dyn Future<Output = Result<(), Failure>>>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        match self
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(out) => {
                self.complete = true;
                match out {
                    Ok(()) => Advance::Complete,
                    Err(error) => Advance::Failed(error),
                }
            }
            Poll::Pending => self
                .mailbox
                .borrow_mut()
                .effect
                .take()
                .map(Advance::Effect)
                .unwrap_or(Advance::Waiting),
        }
    }
}
struct Worker {
    state: Rc<RefCell<State>>,
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    fn check(&self) -> Result<(), Failure> {
        if self.state.borrow().disposed {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        self.check()?;
        let reply = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        self.check()?;
        match reply {
            Reply::Thrown(id) => Err(Failure::Host(id)),
            other => Ok(other),
        }
    }
    async fn action(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn execute(&self, command: Command) -> Result<(), Failure> {
        self.check()?;
        match command {
            Command::Press(key) => {
                if self.state.borrow().get(key).is_some() {
                    return Ok(());
                }
                match self.ask(Effect::Ready).await? {
                    Reply::Bool(false) => return Ok(()),
                    Reply::Bool(true) => (),
                    _ => return Err(Failure::InvalidReply),
                }
                self.action(Effect::EnsureAudio).await?;
                let note = match self.ask(Effect::Normalize(key)).await? {
                    Reply::Reference(note) => note,
                    _ => return Err(Failure::InvalidReply),
                };
                let midi = match self.ask(Effect::NoteMidi(note)).await? {
                    Reply::Midi(midi) => midi,
                    _ => return Err(Failure::InvalidReply),
                };
                let held = Held { key, midi };
                self.state.borrow_mut().set(held)?;
                self.action(Effect::SetHeld(held)).await?;
                self.action(Effect::On { note, midi }).await?;
            }
            Command::Release(key) => {
                // A held key always ends here, even one whose note normalized
                // to nothing: there is no sound to stop, but the key must not
                // stay down (a later press of it would be ignored).
                let held = self.state.borrow().get(key);
                if let Some(held) = held {
                    if let Some(midi) = held.midi {
                        self.action(Effect::Off(midi)).await?;
                    }
                    self.state.borrow_mut().held.release(&key);
                    self.action(Effect::DeleteHeld(key)).await?;
                }
            }
            Command::ReleaseAll => {
                // An insertion cursor matches the live Map iterator: deleting a
                // later entry skips it; deleting/reinserting appends a new visit.
                let mut after = Ticket::default();
                loop {
                    let next = self
                        .state
                        .borrow()
                        .held
                        .after(after)
                        .map(|e| (e.ticket, e.key));
                    let Some((ticket, key)) = next else {
                        break;
                    };
                    after = ticket;
                    self.action(Effect::ReleaseKey(key)).await?;
                }
            }
        }
        Ok(())
    }
}
// Numeric ABI wraps the typed controller; no DOM objects/JSON enter the model.
struct Owner {
    model: KeyActivation,
    cleanup: Vec<Held>,
}
struct Packet {
    owner: u32,
    operation: Operation,
    started: bool,
    values: Vec<f64>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, Owner>,
    operations: BTreeMap<u32, Packet>,
}
impl Registry {
    fn allocate(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! {static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());}
fn optional(out: &mut Vec<f64>, midi: Option<f64>) {
    out.extend([f64::from(u8::from(midi.is_some())), midi.unwrap_or(0.0)]);
}
fn pack(effect: Effect, out: &mut Vec<f64>) -> i32 {
    match effect {
        Effect::Ready => 1,
        Effect::EnsureAudio => 2,
        Effect::Normalize(key) => {
            out.push(f64::from(key.0));
            3
        }
        Effect::NoteMidi(note) => {
            out.push(f64::from(note.0));
            4
        }
        Effect::SetHeld(held) => {
            out.push(f64::from(held.key.0));
            optional(out, held.midi);
            5
        }
        Effect::DeleteHeld(key) => {
            out.push(f64::from(key.0));
            6
        }
        Effect::On { note, midi } => {
            out.push(f64::from(note.0));
            optional(out, midi);
            7
        }
        Effect::Off(midi) => {
            out.push(midi);
            8
        }
        Effect::ReleaseKey(key) => {
            out.push(f64::from(key.0));
            9
        }
    }
}
#[no_mangle]
pub extern "C" fn note_key_activation_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_key_activation_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.owners.insert(
            id,
            Owner {
                model: KeyActivation::new(),
                cleanup: Vec::new(),
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_free(owner: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(owner) = r.owners.remove(&owner) {
            let _ = owner.model.dispose();
        }
        r.operations.retain(|_, op| op.owner != owner);
    });
}
#[no_mangle]
pub extern "C" fn note_key_activation_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.owners.len() as u32
        } else {
            r.operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_operation(owner: u32, command: u32, key: u32) -> u32 {
    let command = match command {
        0 => Command::Press(KeyId(key)),
        1 => Command::Release(KeyId(key)),
        2 => Command::ReleaseAll,
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(owner_state) = r.owners.get(&owner) else {
            return 0;
        };
        let operation = owner_state.model.start(command);
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.operations.insert(
            id,
            Packet {
                owner,
                operation,
                started: false,
                values: Vec::new(),
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_advance(id: u32, kind: u32, a: f64, b: f64) -> i32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return -1;
        };
        op.values.clear();
        let reply = if !op.started {
            op.started = true;
            None
        } else {
            Some(match kind {
                0 => Reply::None,
                1 => Reply::Bool(a != 0.0),
                2 if (0.0..=f64::from(u32::MAX)).contains(&a) && a.fract() == 0.0 => {
                    Reply::Reference(Reference(a as u32))
                }
                3 => Reply::Midi(if b != 0.0 { Some(a) } else { None }),
                _ => return -1,
            })
        };
        match op.operation.advance(reply) {
            Advance::Effect(e) => pack(e, &mut op.values),
            Advance::Complete => 0,
            _ => -1,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_value_len(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map_or(0, |p| p.values.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_value(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|p| p.values.get(index as usize))
            .copied()
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_key_activation_dispose(owner: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(owner) = r.owners.get_mut(&owner) {
            owner.cleanup = owner.model.dispose();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_key_activation_cleanup_len(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&owner)
            .map_or(0, |o| o.cleanup.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_key_activation_cleanup(owner: u32, index: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&owner)
            .and_then(|o| o.cleanup.get(index as usize))
            .map_or(f64::NAN, |h| match field {
                0 => f64::from(h.key.0),
                1 => f64::from(u8::from(h.midi.is_some())),
                _ => h.midi.unwrap_or(0.0),
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct NativeHost {
        model: KeyActivation,
        ready: bool,
        trace: Vec<Effect>,
        fail_on: bool,
        fail_off: bool,
        reinsert: bool,
    }
    impl NativeHost {
        fn new() -> Self {
            Self {
                model: KeyActivation::new(),
                ready: true,
                trace: Vec::new(),
                fail_on: false,
                fail_off: false,
                reinsert: false,
            }
        }
        fn run(&mut self, command: Command) -> Result<(), Failure> {
            self.model.clone().run(command, self)
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            self.trace.push(effect.clone());
            match effect {
                Effect::Ready => Reply::Bool(self.ready),
                Effect::Normalize(key) => Reply::Reference(Reference(key.0)),
                Effect::NoteMidi(note) if note.0 == 9 => Reply::Midi(None),
                Effect::NoteMidi(note) => Reply::Midi(Some(if note.0 < 3 { 64.0 } else { 67.0 })),
                Effect::On { .. } if self.fail_on => Reply::Thrown(7),
                Effect::Off(_) if self.fail_off => Reply::Thrown(8),
                Effect::ReleaseKey(key) => {
                    self.run(Command::Release(key)).unwrap();
                    if self.reinsert {
                        self.reinsert = false;
                        self.run(Command::Press(key)).unwrap();
                    }
                    Reply::None
                }
                _ => Reply::None,
            }
        }
    }
    #[test]
    fn a_key_whose_note_normalized_to_nothing_releases_and_plays_again() {
        // Key 9 normalizes to no note (an out-of-range or refused pitch).
        let mut host = NativeHost::new();
        host.run(Command::Press(KeyId(9))).unwrap();
        assert_eq!(
            host.model.held(),
            vec![Held {
                key: KeyId(9),
                midi: None
            }]
        );
        host.trace.clear();
        host.run(Command::Release(KeyId(9))).unwrap();
        assert!(host.model.held().is_empty(), "the key is up");
        assert_eq!(host.trace, vec![Effect::DeleteHeld(KeyId(9))]);
        host.trace.clear();
        host.run(Command::Press(KeyId(9))).unwrap();
        assert!(
            host.trace.contains(&Effect::Normalize(KeyId(9))),
            "a second press is heard, not ignored as already down"
        );
    }
    #[test]
    fn readiness_duplicate_and_shared_pitch_keep_one_bus_authority() {
        let mut h = NativeHost::new();
        h.ready = false;
        h.run(Command::Press(KeyId(1))).unwrap();
        assert_eq!(h.trace, vec![Effect::Ready]);
        assert!(h.model.held().is_empty());
        h.ready = true;
        h.run(Command::Press(KeyId(1))).unwrap();
        let length = h.trace.len();
        h.run(Command::Press(KeyId(1))).unwrap();
        assert_eq!(h.trace.len(), length);
        h.run(Command::Press(KeyId(2))).unwrap();
        assert_eq!(h.model.held().len(), 2);
        h.trace.clear();
        h.run(Command::Release(KeyId(1))).unwrap();
        assert_eq!(
            h.trace,
            vec![Effect::Off(64.0), Effect::DeleteHeld(KeyId(1))]
        );
        assert_eq!(
            h.model.held(),
            vec![Held {
                key: KeyId(2),
                midi: Some(64.0)
            }]
        );
    }
    #[test]
    fn callback_failures_preserve_committed_hold_and_release_order() {
        let mut h = NativeHost::new();
        h.fail_on = true;
        assert_eq!(h.run(Command::Press(KeyId(1))), Err(Failure::Host(7)));
        assert_eq!(
            h.model.held(),
            vec![Held {
                key: KeyId(1),
                midi: Some(64.0)
            }]
        );
        h.fail_off = true;
        assert_eq!(h.run(Command::Release(KeyId(1))), Err(Failure::Host(8)));
        assert_eq!(h.model.held().len(), 1);
        h.fail_off = false;
        h.run(Command::Release(KeyId(1))).unwrap();
        assert!(h.model.held().is_empty());
    }
    #[test]
    fn release_all_visits_reinserted_key_after_surviving_older_keys() {
        let mut h = NativeHost::new();
        h.run(Command::Press(KeyId(1))).unwrap();
        h.run(Command::Press(KeyId(2))).unwrap();
        h.trace.clear();
        h.reinsert = true;
        h.run(Command::ReleaseAll).unwrap();
        let visited: Vec<_> = h
            .trace
            .iter()
            .filter_map(|e| {
                if let Effect::ReleaseKey(key) = e {
                    Some(*key)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(visited, vec![KeyId(1), KeyId(2), KeyId(1)]);
        assert!(h.model.held().is_empty());
    }
    #[test]
    fn replacement_keeps_original_insertion_order_and_undefined_pitch_releases_silently() {
        let model = KeyActivation::new();
        {
            let mut state = model.state.borrow_mut();
            state
                .set(Held {
                    key: KeyId(1),
                    midi: None,
                })
                .unwrap();
            state
                .set(Held {
                    key: KeyId(2),
                    midi: Some(64.0),
                })
                .unwrap();
            state
                .set(Held {
                    key: KeyId(1),
                    midi: None,
                })
                .unwrap();
        }
        let mut h = NativeHost::new();
        h.model = model;
        h.run(Command::ReleaseAll).unwrap();
        assert!(
            h.model.held().is_empty(),
            "every key is up, the silent one too"
        );
        assert_eq!(
            h.trace
                .iter()
                .filter(|e| matches!(e, Effect::ReleaseKey(_)))
                .cloned()
                .collect::<Vec<_>>(),
            vec![Effect::ReleaseKey(KeyId(1)), Effect::ReleaseKey(KeyId(2))],
            "the replaced key keeps its first place"
        );
        assert_eq!(
            h.trace
                .iter()
                .filter(|e| matches!(e, Effect::Off(_)))
                .count(),
            1
        );
    }
    #[test]
    fn disposal_returns_owned_holds_and_invalidates_suspended_operations() {
        let mut h = NativeHost::new();
        h.run(Command::Press(KeyId(1))).unwrap();
        let mut op = h.model.start(Command::Press(KeyId(3)));
        assert_eq!(op.advance(None), Advance::Effect(Effect::Ready));
        assert_eq!(
            h.model.dispose(),
            vec![Held {
                key: KeyId(1),
                midi: Some(64.0)
            }]
        );
        assert_eq!(
            op.advance(Some(Reply::Bool(true))),
            Advance::Failed(Failure::Disposed)
        );
        assert!(h.model.dispose().is_empty());
        assert_eq!(h.run(Command::ReleaseAll), Err(Failure::Disposed));
    }
    #[test]
    fn abi_free_reclaims_operations_and_identity_allocation_never_wraps() {
        let mut r = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(r.allocate(), Some(u32::MAX));
        assert_eq!(r.allocate(), None);
        assert_eq!(r.next, u32::MAX);
        let owner = note_key_activation_new();
        let op = note_key_activation_operation(owner, 0, 1);
        assert_ne!(op, 0);
        assert_eq!(note_key_activation_advance(op, 0, 0.0, 0.0), 1);
        note_key_activation_free(owner);
        assert_eq!(note_key_activation_live(0), 0);
        assert_eq!(note_key_activation_live(1), 0);
        assert_eq!(note_key_activation_advance(op, 1, 1.0, 0.0), -1);
    }
}
