//! On-screen pointer ownership and ordered glissando decisions. The host owns
//! hit testing, event properties and effects; the existing bus owns pitch/voices.
use crate::held_notes::HeldNotes;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference(pub u32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub pitch: f64,
    pub element: Reference,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub pointer: f64,
    pub midi: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Down,
    Move,
    Up,
    Reset,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventField {
    X,
    Y,
    Pointer,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    SetCapture,
    Normalize,
    Quantize,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    EnsureAudio,
    Event(EventField),
    HitTest {
        x: f64,
        y: f64,
    },
    Capture(Method),
    SetCapture {
        method: Reference,
        pointer: f64,
    },
    Bounds(Reference),
    Normalize {
        method: Reference,
        key: f64,
        touch: f64,
    },
    Quantize {
        method: Reference,
        key: f64,
    },
    NoteMidi(Reference),
    SetHeld(Held),
    DeleteHeld(f64),
    ClearHeld,
    PreventDefault,
    On {
        note: Reference,
        midi: Option<f64>,
    },
    Off(Option<f64>),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    None,
    Number(f64),
    Reference(Reference),
    Key(Option<Key>),
    Bounds { top: f64, height: f64 },
    Midi(Option<f64>),
    Thrown(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Disposed,
    InvalidReply,
    Host(u32),
    /// The held-pointer registry cannot issue another ticket.
    Exhausted,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleanup {
    pub notes: Vec<f64>,
    pub captures: Vec<f64>,
}
/// Held pointers and their pointer captures, each in one shared registry
/// ([`crate::held_notes`]). A capture's value is its token: a newer capture
/// of the same pointer replaces it in place, so an older up cannot end it.
#[derive(Default)]
struct State {
    held: HeldNotes<f64, Option<f64>>,
    captures: HeldNotes<f64, u64>,
    capture_serial: u64,
    disposed: bool,
}
impl State {
    fn get(&self, id: f64) -> Option<Held> {
        self.held.get(&id).map(|midi| Held {
            pointer: id,
            midi: *midi,
        })
    }
    fn set(&mut self, v: Held) -> Result<(), Failure> {
        self.held
            .press(v.pointer, v.midi)
            .map_err(|_| Failure::Exhausted)?;
        Ok(())
    }
    fn delete(&mut self, id: f64) {
        self.held.release(&id);
    }
    fn capture(&mut self, id: f64) -> Result<(), Failure> {
        self.capture_serial = self
            .capture_serial
            .checked_add(1)
            .ok_or(Failure::Exhausted)?;
        self.captures
            .press(id, self.capture_serial)
            .map_err(|_| Failure::Exhausted)?;
        Ok(())
    }
    fn capture_token(&self, id: f64) -> Option<u64> {
        self.captures.get(&id).copied()
    }
    fn end_capture(&mut self, id: f64, token: Option<u64>) {
        if token.is_some() && self.captures.get(&id).copied() == token {
            self.captures.release(&id);
        }
    }
}
#[derive(Clone, Default)]
pub struct KeyboardInput {
    state: Rc<RefCell<State>>,
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
impl KeyboardInput {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn held(&self) -> Vec<Held> {
        self.state
            .borrow()
            .held
            .entries()
            .map(|e| Held {
                pointer: e.key,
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
        let mut op = self.start(command);
        let mut reply = None;
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(e) => reply = Some(host.effect(e)),
                Advance::Complete => return Ok(()),
                Advance::Failed(e) => return Err(e),
                Advance::Waiting => return Err(Failure::InvalidReply),
            }
        }
    }
    /// Terminal before callbacks. Host must attempt every cleanup even when one
    /// callback fails. Reset only forgets held notes; capture lifetime is separate.
    pub fn dispose(&self) -> Cleanup {
        let mut s = self.state.borrow_mut();
        if s.disposed {
            return Cleanup::default();
        }
        s.disposed = true;
        let notes = s.held.clear().into_iter().flatten().collect();
        let captures = s.captures.entries().map(|e| e.key).collect();
        s.captures.clear();
        Cleanup { notes, captures }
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
            Poll::Ready(result) => {
                self.complete = true;
                match result {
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
fn number(r: Reply) -> Result<f64, Failure> {
    if let Reply::Number(v) = r {
        Ok(v)
    } else {
        Err(Failure::InvalidReply)
    }
}
fn reference(r: Reply) -> Result<Reference, Failure> {
    if let Reply::Reference(v) = r {
        Ok(v)
    } else {
        Err(Failure::InvalidReply)
    }
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        if self.state.borrow().disposed {
            return Err(Failure::Disposed);
        }
        let reply = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        if self.state.borrow().disposed {
            return Err(Failure::Disposed);
        }
        if let Reply::Thrown(id) = reply {
            Err(Failure::Host(id))
        } else {
            Ok(reply)
        }
    }
    async fn event(&self, f: EventField) -> Result<f64, Failure> {
        number(self.ask(Effect::Event(f)).await?)
    }
    async fn method(&self, m: Method) -> Result<Reference, Failure> {
        reference(self.ask(Effect::Capture(m)).await?)
    }
    async fn hit(&self) -> Result<Option<Key>, Failure> {
        let x = self.event(EventField::X).await?;
        let y = self.event(EventField::Y).await?;
        if let Reply::Key(key) = self.ask(Effect::HitTest { x, y }).await? {
            Ok(key)
        } else {
            Err(Failure::InvalidReply)
        }
    }
    async fn normalize(&self, key: Key) -> Result<Reference, Failure> {
        let method = self.method(Method::Normalize).await?;
        let y = self.event(EventField::Y).await?;
        let Reply::Bounds { top, height } = self.ask(Effect::Bounds(key.element)).await? else {
            return Err(Failure::InvalidReply);
        };
        reference(
            self.ask(Effect::Normalize {
                method,
                key: key.pitch,
                touch: (y - top) / height,
            })
            .await?,
        )
    }
    async fn hold(&self, note: Reference) -> Result<Option<f64>, Failure> {
        let pointer = self.event(EventField::Pointer).await?;
        let Reply::Midi(midi) = self.ask(Effect::NoteMidi(note)).await? else {
            return Err(Failure::InvalidReply);
        };
        let held = Held { pointer, midi };
        self.state.borrow_mut().set(held)?;
        self.ask(Effect::SetHeld(held)).await?;
        Ok(midi)
    }
    async fn down(&self) -> Result<(), Failure> {
        self.ask(Effect::EnsureAudio).await?;
        let Some(key) = self.hit().await? else {
            return Ok(());
        };
        let method = self.method(Method::SetCapture).await?;
        let pointer = self.event(EventField::Pointer).await?;
        self.state.borrow_mut().capture(pointer)?;
        self.ask(Effect::SetCapture { method, pointer }).await?;
        let note = self.normalize(key).await?;
        let midi = self.hold(note).await?;
        self.ask(Effect::PreventDefault).await?;
        self.ask(Effect::On { note, midi }).await?;
        Ok(())
    }
    async fn move_pointer(&self) -> Result<(), Failure> {
        let pointer = self.event(EventField::Pointer).await?;
        if self.state.borrow().get(pointer).is_none() {
            return Ok(());
        }
        let Some(key) = self.hit().await? else {
            return Ok(());
        };
        let pointer = self.event(EventField::Pointer).await?;
        let current = self.state.borrow().get(pointer).and_then(|v| v.midi);
        let method = self.method(Method::Quantize).await?;
        let quantized = number(
            self.ask(Effect::Quantize {
                method,
                key: key.pitch,
            })
            .await?,
        )?;
        if current.is_some_and(|midi| midi == quantized) {
            return Ok(());
        }
        let note = self.normalize(key).await?;
        // An absent captured value is possible after a reentrant reset. It is
        // represented explicitly; the browser's original off receives undefined.
        self.ask(Effect::Off(current)).await?;
        let midi = self.hold(note).await?;
        self.ask(Effect::On { note, midi }).await?;
        Ok(())
    }
    async fn up(&self) -> Result<(), Failure> {
        let pointer = self.event(EventField::Pointer).await?;
        let capture = self.state.borrow().capture_token(pointer);
        let held = self.state.borrow().get(pointer);
        // A held pointer always ends here, even one whose note normalized to
        // nothing: it has no sound to stop, but it must not stay down.
        if let Some(held) = held {
            if let Some(midi) = held.midi {
                self.ask(Effect::Off(Some(midi))).await?;
            }
            let pointer = self.event(EventField::Pointer).await?;
            self.state.borrow_mut().delete(pointer);
            self.ask(Effect::DeleteHeld(pointer)).await?;
        }
        self.state.borrow_mut().end_capture(pointer, capture);
        Ok(())
    }
    async fn execute(&self, c: Command) -> Result<(), Failure> {
        if self.state.borrow().disposed {
            return Err(Failure::Disposed);
        }
        match c {
            Command::Down => self.down().await,
            Command::Move => self.move_pointer().await,
            Command::Up => self.up().await,
            Command::Reset => {
                // Forget only: the host has already released these notes.
                self.state.borrow_mut().held.clear();
                self.ask(Effect::ClearHeld).await?;
                Ok(())
            }
        }
    }
}

// Numeric ABI only: native callers use the typed controller and Host above.
struct Owner {
    input: KeyboardInput,
    cleanup: Option<Cleanup>,
}
struct Buffer {
    owner: u32,
    operation: Operation,
    started: bool,
    values: Vec<f64>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, Owner>,
    operations: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn allocate(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
fn pack(effect: Effect, out: &mut Vec<f64>) -> i32 {
    let r = |v: Reference| f64::from(v.0);
    match effect {
        Effect::EnsureAudio => 1,
        Effect::Event(f) => {
            out.push(match f {
                EventField::X => 0.0,
                EventField::Y => 1.0,
                EventField::Pointer => 2.0,
            });
            2
        }
        Effect::HitTest { x, y } => {
            out.extend([x, y]);
            3
        }
        Effect::Capture(m) => {
            out.push(match m {
                Method::SetCapture => 0.0,
                Method::Normalize => 1.0,
                Method::Quantize => 2.0,
            });
            4
        }
        Effect::SetCapture { method, pointer } => {
            out.extend([r(method), pointer]);
            5
        }
        Effect::Bounds(el) => {
            out.push(r(el));
            6
        }
        Effect::Normalize { method, key, touch } => {
            out.extend([r(method), key, touch]);
            7
        }
        Effect::Quantize { method, key } => {
            out.extend([r(method), key]);
            8
        }
        Effect::NoteMidi(note) => {
            out.push(r(note));
            9
        }
        Effect::SetHeld(h) => {
            out.extend([
                h.pointer,
                f64::from(u8::from(h.midi.is_some())),
                h.midi.unwrap_or(0.0),
            ]);
            10
        }
        Effect::DeleteHeld(id) => {
            out.push(id);
            11
        }
        Effect::ClearHeld => 12,
        Effect::PreventDefault => 13,
        Effect::On { note, midi } => {
            out.extend([
                r(note),
                f64::from(u8::from(midi.is_some())),
                midi.unwrap_or(0.0),
            ]);
            14
        }
        Effect::Off(midi) => {
            out.extend([f64::from(u8::from(midi.is_some())), midi.unwrap_or(0.0)]);
            15
        }
    }
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.owners.insert(
            id,
            Owner {
                input: KeyboardInput::new(),
                cleanup: None,
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(o) = r.owners.remove(&id) {
            o.input.dispose();
        }
        r.operations.retain(|_, op| op.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_live(kind: u32) -> u32 {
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
pub extern "C" fn note_keyboard_input_operation(owner: u32, command: u32) -> u32 {
    let command = match command {
        0 => Command::Down,
        1 => Command::Move,
        2 => Command::Up,
        3 => Command::Reset,
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(o) = r.owners.get(&owner) else {
            return 0;
        };
        let operation = o.input.start(command);
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.operations.insert(
            id,
            Buffer {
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
pub extern "C" fn note_keyboard_input_advance(id: u32, kind: u32, a: f64, b: f64) -> i32 {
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
                1 => Reply::Number(a),
                2 => Reply::Reference(Reference(a as u32)),
                3 => Reply::Key((b != 0.0).then_some(Key {
                    pitch: a,
                    element: Reference(b as u32),
                })),
                4 => Reply::Bounds { top: a, height: b },
                5 => Reply::Midi((b != 0.0).then_some(a)),
                6 => Reply::Thrown(a as u32),
                _ => return -1,
            })
        };
        match op.operation.advance(reply) {
            Advance::Complete => 0,
            Advance::Waiting => -1,
            Advance::Effect(e) => pack(e, &mut op.values),
            Advance::Failed(e) => {
                let (code, id) = match e {
                    Failure::Disposed => (1, 0),
                    Failure::InvalidReply => (2, 0),
                    Failure::Host(id) => (3, id),
                    Failure::Exhausted => (4, 0),
                };
                op.values.extend([f64::from(code), f64::from(id)]);
                -1
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_value_len(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map_or(0, |op| op.values.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_value(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|op| op.values.get(index as usize))
            .copied()
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_dispose(id: u32) {
    REGISTRY.with(|r| {
        if let Some(o) = r.borrow_mut().owners.get_mut(&id) {
            if o.cleanup.is_none() {
                o.cleanup = Some(o.input.dispose());
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_cleanup_len(id: u32, kind: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .and_then(|o| o.cleanup.as_ref())
            .map_or(0, |c| {
                if kind == 0 {
                    c.notes.len() as u32
                } else {
                    c.captures.len() as u32
                }
            })
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_input_cleanup(id: u32, kind: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .and_then(|o| o.cleanup.as_ref())
            .and_then(|c| {
                if kind == 0 {
                    c.notes.get(index as usize)
                } else {
                    c.captures.get(index as usize)
                }
            })
            .copied()
            .unwrap_or(f64::NAN)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct NativeHost {
        pointer: f64,
        key: Option<f64>,
        y: f64,
        pitch: f64,
        trace: Vec<Effect>,
        fail_on: bool,
        silent: bool,
    }
    impl Default for NativeHost {
        fn default() -> Self {
            Self {
                pointer: 7.0,
                key: Some(60.0),
                y: 200.0,
                pitch: 62.0,
                trace: Vec::new(),
                fail_on: false,
                silent: false,
            }
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, e: Effect) -> Reply {
            self.trace.push(e.clone());
            match e {
                Effect::Event(f) => Reply::Number(match f {
                    EventField::X => 50.0,
                    EventField::Y => self.y,
                    EventField::Pointer => self.pointer,
                }),
                Effect::HitTest { .. } => Reply::Key(self.key.map(|pitch| Key {
                    pitch,
                    element: Reference(1),
                })),
                Effect::Capture(_) => Reply::Reference(Reference(2)),
                Effect::Bounds(_) => Reply::Bounds {
                    top: 100.0,
                    height: 200.0,
                },
                Effect::Normalize { key, touch, .. } => {
                    assert_eq!(touch, 0.5);
                    self.pitch = key + 2.0;
                    Reply::Reference(Reference(3))
                }
                Effect::Quantize { key, .. } => Reply::Number(key + 2.0),
                Effect::NoteMidi(_) => Reply::Midi((!self.silent).then_some(self.pitch)),
                Effect::On { .. } if self.fail_on => Reply::Thrown(91),
                _ => Reply::None,
            }
        }
    }
    #[test]
    fn native_glissando_orders_release_commit_play_and_skips_layout_on_same_pitch() {
        let input = KeyboardInput::new();
        let mut host = NativeHost::default();
        input.run(Command::Down, &mut host).unwrap();
        assert_eq!(
            input.held(),
            vec![Held {
                pointer: 7.0,
                midi: Some(62.0)
            }]
        );
        host.trace.clear();
        input.run(Command::Move, &mut host).unwrap();
        assert!(!host.trace.iter().any(|e| matches!(
            e,
            Effect::Bounds(_) | Effect::Normalize { .. } | Effect::On { .. } | Effect::Off(_)
        )));
        host.trace.clear();
        host.key = Some(61.0);
        input.run(Command::Move, &mut host).unwrap();
        let relevant: Vec<_> = host
            .trace
            .iter()
            .filter(|e| matches!(e, Effect::Off(_) | Effect::SetHeld(_) | Effect::On { .. }))
            .cloned()
            .collect();
        assert_eq!(
            relevant,
            vec![
                Effect::Off(Some(62.0)),
                Effect::SetHeld(Held {
                    pointer: 7.0,
                    midi: Some(63.0)
                }),
                Effect::On {
                    note: Reference(3),
                    midi: Some(63.0)
                }
            ]
        );
        assert_eq!(
            input.dispose(),
            Cleanup {
                notes: vec![63.0],
                captures: vec![7.0]
            }
        );
    }
    #[test]
    fn a_pointer_whose_note_normalized_to_nothing_is_not_held_after_up() {
        let input = KeyboardInput::new();
        let mut host = NativeHost {
            silent: true,
            ..NativeHost::default()
        };
        input.run(Command::Down, &mut host).unwrap();
        assert_eq!(
            input.held(),
            vec![Held {
                pointer: 7.0,
                midi: None
            }]
        );
        host.trace.clear();
        input.run(Command::Up, &mut host).unwrap();
        assert!(input.held().is_empty(), "the pointer is up");
        assert!(host.trace.contains(&Effect::DeleteHeld(7.0)));
        assert!(!host.trace.iter().any(|e| matches!(e, Effect::Off(_))));
        assert_eq!(input.dispose().notes, Vec::<f64>::new());
    }
    #[test]
    fn thrown_play_retains_normalized_pitch_for_release() {
        let input = KeyboardInput::new();
        let mut host = NativeHost {
            fail_on: true,
            ..NativeHost::default()
        };
        assert_eq!(input.run(Command::Down, &mut host), Err(Failure::Host(91)));
        assert_eq!(input.held()[0].midi, Some(62.0));
        host.fail_on = false;
        input.run(Command::Up, &mut host).unwrap();
        assert!(input.held().is_empty());
        assert_eq!(input.dispose(), Cleanup::default());
    }
    #[test]
    fn reset_forgets_without_releasing_and_dispose_is_terminal() {
        let input = KeyboardInput::new();
        let mut host = NativeHost::default();
        input.run(Command::Down, &mut host).unwrap();
        host.trace.clear();
        input.run(Command::Reset, &mut host).unwrap();
        assert_eq!(host.trace, vec![Effect::ClearHeld]);
        assert_eq!(
            input.dispose(),
            Cleanup {
                notes: vec![],
                captures: vec![7.0]
            }
        );
        assert_eq!(input.dispose(), Cleanup::default());
        assert_eq!(input.run(Command::Down, &mut host), Err(Failure::Disposed));
        assert_eq!(input.run(Command::Reset, &mut host), Err(Failure::Disposed));
    }
    #[test]
    fn reentrant_release_keeps_new_capture_but_original_delete_removes_new_held() {
        let input = KeyboardInput::new();
        let mut host = NativeHost::default();
        input.run(Command::Down, &mut host).unwrap();
        let mut old = input.start(Command::Up);
        let mut reply = None;
        loop {
            match old.advance(reply.take()) {
                Advance::Effect(e @ Effect::Off(_)) => {
                    host.effect(e);
                    let mut nested = NativeHost {
                        key: Some(65.0),
                        ..NativeHost::default()
                    };
                    input.run(Command::Down, &mut nested).unwrap();
                    reply = Some(Reply::None);
                }
                Advance::Effect(e) => reply = Some(host.effect(e)),
                Advance::Complete => break,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(input.held().is_empty());
        assert_eq!(
            input.dispose(),
            Cleanup {
                notes: vec![],
                captures: vec![7.0]
            }
        );
    }
    #[test]
    fn suspended_event_cannot_resume_after_dispose() {
        let input = KeyboardInput::new();
        let mut host = NativeHost::default();
        let mut op = input.start(Command::Down);
        let Advance::Effect(effect) = op.advance(None) else {
            panic!("first effect")
        };
        input.dispose();
        assert_eq!(
            op.advance(Some(host.effect(effect))),
            Advance::Failed(Failure::Disposed)
        );
    }
}
