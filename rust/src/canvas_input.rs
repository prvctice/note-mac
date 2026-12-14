//! Playing-surface input: pointer arbitration, captured musical records and drag
//! geometry. Scene claims, pets, voices and DOM events are opaque host values.
//! The existing note bus remains the single pitch/voice authority.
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
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}
impl Viewport {
    pub fn uv(self, point: Point) -> Point {
        Point {
            x: point.x / self.width,
            y: 1.0 - point.y / self.height,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub midi: f64,
    pub position: Point,
    pub delta: Point,
    pub voice: Reference,
    pub bend: f64,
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
    ClientX,
    ClientY,
    PointerId,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    SetCapture,
    HasCapture,
    ReleaseCapture,
    Tag,
    VoiceAt,
    Drag,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Event(EventField),
    Viewport,
    BendWidth,
    Claim(Point),
    Duck(Point),
    EnsureAudio,
    Capture(Method),
    SetCapture { method: Reference, id: f64 },
    HasCapture { method: Reference, id: f64 },
    ReleaseCapture { method: Reference, id: f64 },
    Cursor(bool),
    PreventDefault,
    Tag { method: Reference, point: Point },
    On(Point),
    NoteMidi(Reference),
    VoiceAt { method: Reference, midi: f64 },
    Drag { method: Reference, value: Drag },
    Off(f64),
    Released,
    ClaimMove { claim: Reference, point: Point },
    ClaimUp(Reference),
    DuckMove { pet: Reference, point: Point },
    DuckEnd(Reference),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    None,
    Number(f64),
    Bool(bool),
    Reference(Option<Reference>),
    Viewport(Viewport),
    Thrown(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Disposed,
    InvalidReply,
    MissingScene,
    MissingDuck,
    Host(u32),
    /// The held-pointer registry cannot issue another ticket.
    Exhausted,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClaimedPointer {
    pub id: f64,
    pub reference: Reference,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleanup {
    pub notes: Vec<f64>,
    pub captures: Vec<f64>,
    pub scene: Option<ClaimedPointer>,
    pub duck: Option<ClaimedPointer>,
}
#[derive(Clone, Copy)]
struct Held {
    midi: f64,
    start: Point,
    bend_distance: f64,
    voice: Reference,
    last: Point,
}
/// Claimed pointers, held note pointers and pointer captures. Notes and
/// captures each live in one shared registry ([`crate::held_notes`]); a
/// capture's value is its token, replaced in place by a newer capture so an
/// older up cannot end it.
#[derive(Default)]
struct State {
    scene: Option<ClaimedPointer>,
    duck: Option<ClaimedPointer>,
    held: HeldNotes<f64, Rc<RefCell<Held>>>,
    captures: HeldNotes<f64, u64>,
    capture_serial: u64,
    disposed: bool,
}
impl State {
    fn held(&self, id: f64) -> Option<Rc<RefCell<Held>>> {
        self.held.get(&id).cloned()
    }
    fn put(&mut self, id: f64, value: Held) -> Result<(), Failure> {
        self.held
            .press(id, Rc::new(RefCell::new(value)))
            .map_err(|_| Failure::Exhausted)?;
        Ok(())
    }
    fn forget(&mut self, id: f64) {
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
    fn release_capture(&mut self, id: f64, token: Option<u64>) {
        if token.is_some() && self.captures.get(&id).copied() == token {
            self.captures.release(&id);
        }
    }
}
#[derive(Clone, Default)]
pub struct CanvasInput {
    state: Rc<RefCell<State>>,
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
impl CanvasInput {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn pointers(&self) -> usize {
        self.state.borrow().held.len()
    }
    pub fn has_reference(&self, reference: Reference) -> bool {
        let s = self.state.borrow();
        s.scene.is_some_and(|v| v.reference == reference)
            || s.duck.is_some_and(|v| v.reference == reference)
            || s.held
                .values()
                .any(|value| value.borrow().voice == reference)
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
                Advance::Failed(error) => return Err(error),
                Advance::Waiting => return Err(Failure::InvalidReply),
            }
        }
    }
    /// Terminal before host callbacks. Every owned resource is detached once;
    /// the host must attempt all returned cleanup even if one callback fails.
    /// Reset is intentionally different: it retains scene claims and captures.
    pub fn dispose(&self) -> Cleanup {
        let mut s = self.state.borrow_mut();
        if s.disposed {
            return Cleanup::default();
        }
        s.disposed = true;
        let cleanup = Cleanup {
            notes: s.held.values().map(|v| v.borrow().midi).collect(),
            captures: s.captures.entries().map(|e| e.key).collect(),
            scene: s.scene.take(),
            duck: s.duck.take(),
        };
        s.held.clear();
        s.captures.clear();
        cleanup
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
fn number(reply: Reply) -> Result<f64, Failure> {
    match reply {
        Reply::Number(value) => Ok(value),
        _ => Err(Failure::InvalidReply),
    }
}
fn optional(reply: Reply) -> Result<Option<Reference>, Failure> {
    match reply {
        Reply::Reference(value) => Ok(value),
        _ => Err(Failure::InvalidReply),
    }
}
fn reference(reply: Reply) -> Result<Reference, Failure> {
    optional(reply)?.ok_or(Failure::InvalidReply)
}
fn boolean(reply: Reply) -> Result<bool, Failure> {
    match reply {
        Reply::Bool(value) => Ok(value),
        _ => Err(Failure::InvalidReply),
    }
}
fn bend_distance(width: f64) -> f64 {
    let value = width * 0.25;
    if value.is_nan() {
        f64::NAN
    } else {
        160.0f64.min(value)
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
    async fn event(&self, field: EventField) -> Result<f64, Failure> {
        number(self.ask(Effect::Event(field)).await?)
    }
    async fn method(&self, method: Method) -> Result<Reference, Failure> {
        reference(self.ask(Effect::Capture(method)).await?)
    }
    async fn uv(&self) -> Result<Point, Failure> {
        let point = Point {
            x: self.event(EventField::ClientX).await?,
            y: self.event(EventField::ClientY).await?,
        };
        let Reply::Viewport(viewport) = self.ask(Effect::Viewport).await? else {
            return Err(Failure::InvalidReply);
        };
        Ok(viewport.uv(point))
    }
    async fn capture(&self) -> Result<(), Failure> {
        let method = self.method(Method::SetCapture).await?;
        let id = self.event(EventField::PointerId).await?;
        // A platform call may capture and then throw or reenter disposal.
        self.state.borrow_mut().capture(id)?;
        self.ask(Effect::SetCapture { method, id }).await?;
        Ok(())
    }
    async fn release_capture(
        &self,
        completed_id: f64,
        completed: Option<u64>,
    ) -> Result<(), Failure> {
        let method = self.method(Method::HasCapture).await?;
        let id = self.event(EventField::PointerId).await?;
        if boolean(self.ask(Effect::HasCapture { method, id }).await?)? {
            let method = self.method(Method::ReleaseCapture).await?;
            let id = self.event(EventField::PointerId).await?;
            let token = self.state.borrow().capture_token(id);
            self.ask(Effect::ReleaseCapture { method, id }).await?;
            self.state.borrow_mut().release_capture(id, token);
        }
        self.state
            .borrow_mut()
            .release_capture(completed_id, completed);
        Ok(())
    }
    async fn tag(&self) -> Result<(), Failure> {
        let method = self.method(Method::Tag).await?;
        let point = Point {
            x: self.event(EventField::ClientX).await?,
            y: self.event(EventField::ClientY).await?,
        };
        self.ask(Effect::Tag { method, point }).await?;
        Ok(())
    }
    async fn down(&self) -> Result<(), Failure> {
        let uv = self.uv().await?;
        let unclaimed = self.state.borrow().scene.is_none();
        if unclaimed {
            if let Some(claim) = optional(self.ask(Effect::Claim(uv)).await?)? {
                let id = self.event(EventField::PointerId).await?;
                self.state.borrow_mut().scene = Some(ClaimedPointer {
                    id,
                    reference: claim,
                });
                self.capture().await?;
                self.ask(Effect::Cursor(true)).await?;
                self.ask(Effect::PreventDefault).await?;
                return Ok(());
            }
        }
        let no_duck = self.state.borrow().duck.is_none();
        if no_duck {
            if let Some(pet) = optional(self.ask(Effect::Duck(uv)).await?)? {
                let id = self.event(EventField::PointerId).await?;
                self.state.borrow_mut().duck = Some(ClaimedPointer { id, reference: pet });
                self.capture().await?;
                self.ask(Effect::Cursor(true)).await?;
                self.ask(Effect::PreventDefault).await?;
                return Ok(());
            }
        }
        self.ask(Effect::EnsureAudio).await?;
        self.capture().await?;
        self.tag().await?;
        let note = reference(self.ask(Effect::On(uv)).await?)?;
        let method = self.method(Method::VoiceAt).await?;
        let midi = number(self.ask(Effect::NoteMidi(note)).await?)?;
        if let Some(voice) = optional(self.ask(Effect::VoiceAt { method, midi }).await?)? {
            let id = self.event(EventField::PointerId).await?;
            let midi = number(self.ask(Effect::NoteMidi(note)).await?)?;
            let start = Point {
                x: self.event(EventField::ClientX).await?,
                y: self.event(EventField::ClientY).await?,
            };
            let distance = bend_distance(number(self.ask(Effect::BendWidth).await?)?);
            self.state.borrow_mut().put(
                id,
                Held {
                    midi,
                    start,
                    bend_distance: distance,
                    voice,
                    last: uv,
                },
            )?;
        }
        self.ask(Effect::PreventDefault).await?;
        Ok(())
    }
    async fn move_pointer(&self) -> Result<(), Failure> {
        let scene_id = self.state.borrow().scene.map(|v| v.id);
        if let Some(id) = scene_id {
            if id == self.event(EventField::PointerId).await? {
                let point = self.uv().await?;
                let claim = self
                    .state
                    .borrow()
                    .scene
                    .ok_or(Failure::MissingScene)?
                    .reference;
                self.ask(Effect::ClaimMove { claim, point }).await?;
                self.ask(Effect::PreventDefault).await?;
                return Ok(());
            }
        }
        let duck_id = self.state.borrow().duck.map(|v| v.id);
        if let Some(id) = duck_id {
            if id == self.event(EventField::PointerId).await? {
                let point = self.uv().await?;
                let pet = self
                    .state
                    .borrow()
                    .duck
                    .ok_or(Failure::MissingDuck)?
                    .reference;
                self.ask(Effect::DuckMove { pet, point }).await?;
                self.ask(Effect::PreventDefault).await?;
                return Ok(());
            }
        }
        let id = self.event(EventField::PointerId).await?;
        let held = self.state.borrow().held(id);
        let Some(held) = held else {
            return Ok(());
        };
        let position = self.uv().await?;
        let method = self.method(Method::Drag).await?;
        let record = *held.borrow();
        let mut value = Drag {
            midi: record.midi,
            position,
            delta: Point {
                x: position.x - record.last.x,
                y: position.y - record.last.y,
            },
            voice: record.voice,
            bend: 0.0,
        };
        let x = self.event(EventField::ClientX).await?;
        let diagonal = x - record.start.x + record.start.y;
        let y = self.event(EventField::ClientY).await?;
        value.bend = (diagonal - y) / record.bend_distance * 2.0;
        self.ask(Effect::Drag { method, value }).await?;
        // This is the originally captured record, even if a nested callback
        // reset the map or installed a different record at the same pointer ID.
        held.borrow_mut().last = position;
        self.tag().await?;
        Ok(())
    }
    async fn up(&self) -> Result<(), Failure> {
        let scene_id = self.state.borrow().scene.map(|v| v.id);
        if let Some(id) = scene_id {
            let actual = self.event(EventField::PointerId).await?;
            if id == actual {
                let capture = self.state.borrow().capture_token(actual);
                let claim = self
                    .state
                    .borrow()
                    .scene
                    .ok_or(Failure::MissingScene)?
                    .reference;
                self.ask(Effect::ClaimUp(claim)).await?;
                self.state.borrow_mut().scene = None;
                self.ask(Effect::Cursor(false)).await?;
                self.release_capture(actual, capture).await?;
                return Ok(());
            }
        }
        let duck_id = self.state.borrow().duck.map(|v| v.id);
        if let Some(id) = duck_id {
            let actual = self.event(EventField::PointerId).await?;
            if id == actual {
                let capture = self.state.borrow().capture_token(actual);
                let pet = self
                    .state
                    .borrow()
                    .duck
                    .ok_or(Failure::MissingDuck)?
                    .reference;
                self.ask(Effect::DuckEnd(pet)).await?;
                self.state.borrow_mut().duck = None;
                self.ask(Effect::Cursor(false)).await?;
                self.release_capture(actual, capture).await?;
                return Ok(());
            }
        }
        let id = self.event(EventField::PointerId).await?;
        let capture = self.state.borrow().capture_token(id);
        let held = self.state.borrow().held(id);
        if let Some(held) = held {
            let midi = held.borrow().midi;
            self.ask(Effect::Off(midi)).await?;
            let delete_id = self.event(EventField::PointerId).await?;
            self.state.borrow_mut().forget(delete_id);
        }
        self.ask(Effect::Released).await?;
        self.state.borrow_mut().release_capture(id, capture);
        Ok(())
    }
    async fn reset(&self) -> Result<(), Failure> {
        self.state.borrow_mut().held.clear();
        let duck = self.state.borrow().duck;
        if let Some(duck) = duck {
            self.ask(Effect::DuckEnd(duck.reference)).await?;
            self.state.borrow_mut().duck = None;
            self.ask(Effect::Cursor(false)).await?;
        }
        Ok(())
    }
    async fn execute(&self, command: Command) -> Result<(), Failure> {
        if self.state.borrow().disposed {
            return Err(Failure::Disposed);
        }
        match command {
            Command::Down => self.down().await,
            Command::Move => self.move_pointer().await,
            Command::Up => self.up().await,
            Command::Reset => self.reset().await,
        }
    }
}

// Browser ABI. Numerical state and decisions above remain independently usable
// by a native Host. Effect packets are copied before entering a host callback.
struct Owner {
    input: CanvasInput,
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
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
fn pack(effect: Effect, out: &mut Vec<f64>) -> i32 {
    let r = |v: Reference| f64::from(v.0);
    match effect {
        Effect::Event(field) => {
            out.push(match field {
                EventField::ClientX => 0.0,
                EventField::ClientY => 1.0,
                EventField::PointerId => 2.0,
            });
            1
        }
        Effect::Viewport => 2,
        Effect::BendWidth => 3,
        Effect::Claim(p) => {
            out.extend([p.x, p.y]);
            4
        }
        Effect::Duck(p) => {
            out.extend([p.x, p.y]);
            5
        }
        Effect::EnsureAudio => 6,
        Effect::Capture(method) => {
            out.push(match method {
                Method::SetCapture => 0.0,
                Method::HasCapture => 1.0,
                Method::ReleaseCapture => 2.0,
                Method::Tag => 3.0,
                Method::VoiceAt => 4.0,
                Method::Drag => 5.0,
            });
            7
        }
        Effect::SetCapture { method, id } => {
            out.extend([r(method), id]);
            8
        }
        Effect::HasCapture { method, id } => {
            out.extend([r(method), id]);
            9
        }
        Effect::ReleaseCapture { method, id } => {
            out.extend([r(method), id]);
            10
        }
        Effect::Cursor(grabbing) => {
            out.push(f64::from(u8::from(grabbing)));
            11
        }
        Effect::PreventDefault => 12,
        Effect::Tag { method, point } => {
            out.extend([r(method), point.x, point.y]);
            13
        }
        Effect::On(p) => {
            out.extend([p.x, p.y]);
            14
        }
        Effect::NoteMidi(note) => {
            out.push(r(note));
            15
        }
        Effect::VoiceAt { method, midi } => {
            out.extend([r(method), midi]);
            16
        }
        Effect::Drag { method, value: v } => {
            out.extend([
                r(method),
                v.midi,
                v.position.x,
                v.position.y,
                v.delta.x,
                v.delta.y,
                r(v.voice),
                v.bend,
            ]);
            17
        }
        Effect::Off(midi) => {
            out.push(midi);
            18
        }
        Effect::Released => 19,
        Effect::ClaimMove { claim, point } => {
            out.extend([r(claim), point.x, point.y]);
            20
        }
        Effect::ClaimUp(claim) => {
            out.push(r(claim));
            21
        }
        Effect::DuckMove { pet, point } => {
            out.extend([r(pet), point.x, point.y]);
            22
        }
        Effect::DuckEnd(pet) => {
            out.push(r(pet));
            23
        }
    }
}
#[no_mangle]
pub extern "C" fn note_canvas_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_canvas_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.allocate() else { return 0 };
        r.owners.insert(
            id,
            Owner {
                input: CanvasInput::new(),
                cleanup: None,
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(owner) = r.owners.remove(&id) {
            owner.input.dispose();
        }
        r.operations.retain(|_, op| op.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_canvas_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.owners.len()
        } else {
            r.operations.len()
        }
    } as u32)
}
#[no_mangle]
pub extern "C" fn note_canvas_pointers(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .map_or(0, |o| o.input.pointers() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_has_reference(id: u32, reference: u32) -> u32 {
    REGISTRY.with(|r| {
        u32::from(
            r.borrow()
                .owners
                .get(&id)
                .is_some_and(|o| o.input.has_reference(Reference(reference))),
        )
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_operation(owner: u32, code: u32) -> u32 {
    let command = match code {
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
        let Some(id) = r.allocate() else { return 0 };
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
pub extern "C" fn note_canvas_advance(id: u32, kind: u32, a: f64, b: f64) -> i32 {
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
                2 => Reply::Bool(a != 0.0),
                3 => Reply::Reference((a != 0.0).then_some(Reference(a as u32))),
                4 => Reply::Viewport(Viewport {
                    width: a,
                    height: b,
                }),
                5 => Reply::Thrown(a as u32),
                _ => return -1,
            })
        };
        match op.operation.advance(reply) {
            Advance::Complete => 0,
            Advance::Waiting => -1,
            Advance::Effect(effect) => pack(effect, &mut op.values),
            Advance::Failed(error) => {
                let (code, reference) = match error {
                    Failure::Disposed => (1, 0),
                    Failure::InvalidReply => (2, 0),
                    Failure::MissingScene => (3, 0),
                    Failure::MissingDuck => (4, 0),
                    Failure::Host(id) => (5, id),
                    Failure::Exhausted => (6, 0),
                };
                op.values.extend([f64::from(code), f64::from(reference)]);
                -1
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_value_len(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map_or(0, |o| o.values.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_value(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|o| o.values.get(index as usize))
            .copied()
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_canvas_dispose(id: u32) {
    REGISTRY.with(|r| {
        if let Some(o) = r.borrow_mut().owners.get_mut(&id) {
            if o.cleanup.is_none() {
                o.cleanup = Some(o.input.dispose());
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn note_canvas_cleanup_len(id: u32, kind: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .and_then(|o| o.cleanup.as_ref())
            .map_or(0, |c| match kind {
                0 => c.notes.len() as u32,
                1 => c.captures.len() as u32,
                2 => u32::from(c.scene.is_some()),
                3 => u32::from(c.duck.is_some()),
                _ => 0,
            })
    })
}
#[no_mangle]
pub extern "C" fn note_canvas_cleanup(id: u32, kind: u32, index: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&id)
            .and_then(|o| o.cleanup.as_ref())
            .map_or(f64::NAN, |c| match kind {
                0 => c.notes.get(index as usize).copied().unwrap_or(f64::NAN),
                1 => c.captures.get(index as usize).copied().unwrap_or(f64::NAN),
                2 | 3 => if kind == 2 { c.scene } else { c.duck }.map_or(f64::NAN, |v| {
                    if field == 0 {
                        v.id
                    } else {
                        f64::from(v.reference.0)
                    }
                }),
                _ => f64::NAN,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct NativeHost {
        event: [f64; 3],
        viewport: Viewport,
        midi: f64,
        voice: Option<Reference>,
        claim: Option<Reference>,
        duck: Option<Reference>,
        effects: Vec<Effect>,
        nested: Option<CanvasInput>,
        nested_release: Option<CanvasInput>,
        throw_off: bool,
    }
    impl Default for NativeHost {
        fn default() -> Self {
            Self {
                event: [400.0, 300.0, 1.0],
                viewport: Viewport {
                    width: 800.0,
                    height: 600.0,
                },
                midi: 60.0,
                voice: Some(Reference(50)),
                claim: None,
                duck: None,
                effects: Vec::new(),
                nested: None,
                nested_release: None,
                throw_off: false,
            }
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            self.effects.push(effect.clone());
            match effect {
                Effect::Event(field) => Reply::Number(
                    self.event[match field {
                        EventField::ClientX => 0,
                        EventField::ClientY => 1,
                        EventField::PointerId => 2,
                    }],
                ),
                Effect::Viewport => Reply::Viewport(self.viewport),
                Effect::BendWidth => Reply::Number(self.viewport.width),
                Effect::Capture(_) => Reply::Reference(Some(Reference(100))),
                Effect::Claim(_) => Reply::Reference(self.claim),
                Effect::Duck(_) => Reply::Reference(self.duck),
                Effect::On(_) => Reply::Reference(Some(Reference(200))),
                Effect::NoteMidi(_) => Reply::Number(self.midi),
                Effect::VoiceAt { .. } => Reply::Reference(self.voice),
                Effect::HasCapture { .. } => Reply::Bool(true),
                Effect::Off(_) if self.throw_off => Reply::Thrown(91),
                Effect::Drag { .. } => {
                    if let Some(input) = self.nested.take() {
                        let event = self.event;
                        self.event = [600.0, 100.0, event[2]];
                        input.run(Command::Down, self).unwrap();
                        self.event = event;
                    }
                    Reply::None
                }
                Effect::Released => {
                    if let Some(input) = self.nested_release.take() {
                        input.run(Command::Down, self).unwrap();
                    }
                    Reply::None
                }
                _ => Reply::None,
            }
        }
    }
    #[test]
    fn native_claim_duck_and_music_have_distinct_ownership() {
        let input = CanvasInput::new();
        let mut h = NativeHost {
            claim: Some(Reference(1)),
            ..NativeHost::default()
        };
        input.run(Command::Down, &mut h).unwrap();
        h.event[2] = 2.0;
        h.duck = Some(Reference(2));
        input.run(Command::Down, &mut h).unwrap();
        h.event[2] = 3.0;
        input.run(Command::Down, &mut h).unwrap();
        assert_eq!(input.pointers(), 1);
        let cleanup = input.dispose();
        assert_eq!(cleanup.notes, [60.0]);
        assert_eq!(cleanup.captures, [1.0, 2.0, 3.0]);
        assert_eq!(cleanup.scene.unwrap().reference, Reference(1));
        assert_eq!(cleanup.duck.unwrap().reference, Reference(2));
        assert_eq!(input.dispose(), Cleanup::default());
    }
    #[test]
    fn reset_forgets_notes_and_ends_only_the_duck() {
        let input = CanvasInput::new();
        let mut h = NativeHost {
            claim: Some(Reference(1)),
            ..NativeHost::default()
        };
        input.run(Command::Down, &mut h).unwrap();
        h.event[2] = 2.0;
        h.duck = Some(Reference(2));
        input.run(Command::Down, &mut h).unwrap();
        h.event[2] = 3.0;
        input.run(Command::Down, &mut h).unwrap();
        h.effects.clear();
        input.run(Command::Reset, &mut h).unwrap();
        assert_eq!(
            h.effects,
            [Effect::DuckEnd(Reference(2)), Effect::Cursor(false)]
        );
        assert_eq!(input.pointers(), 0);
        let cleanup = input.dispose();
        assert!(cleanup.scene.is_some());
        assert!(cleanup.duck.is_none());
        assert!(cleanup.notes.is_empty());
        assert_eq!(cleanup.captures.len(), 3);
    }
    #[test]
    fn resize_changes_uv_but_not_the_pressed_bend_distance() {
        let input = CanvasInput::new();
        let mut h = NativeHost::default();
        input.run(Command::Down, &mut h).unwrap();
        h.viewport = Viewport {
            width: 400.0,
            height: 300.0,
        };
        h.event = [480.0, 220.0, 1.0];
        h.effects.clear();
        input.run(Command::Move, &mut h).unwrap();
        let drag = h
            .effects
            .iter()
            .find_map(|e| {
                if let Effect::Drag { value, .. } = e {
                    Some(value)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(
            drag.position,
            Point {
                x: 1.2,
                y: 1.0 - 220.0 / 300.0
            }
        );
        assert_eq!(drag.bend, 2.0);
        assert_eq!(drag.voice, Reference(50));
    }
    #[test]
    fn nested_replacement_keeps_the_new_records_last_position() {
        let input = CanvasInput::new();
        let mut h = NativeHost::default();
        input.run(Command::Down, &mut h).unwrap();
        h.event = [450.0, 250.0, 1.0];
        h.nested = Some(input.clone());
        input.run(Command::Move, &mut h).unwrap();
        h.event = [640.0, 100.0, 1.0];
        h.effects.clear();
        input.run(Command::Move, &mut h).unwrap();
        let drag = h
            .effects
            .iter()
            .find_map(|e| {
                if let Effect::Drag { value, .. } = e {
                    Some(value)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(drag.delta.x, 640.0 / 800.0 - 600.0 / 800.0);
        assert_eq!(drag.delta.y, 0.0);
    }
    #[test]
    fn thrown_release_keeps_the_pitch_owned_and_missing_voice_is_not_held() {
        let input = CanvasInput::new();
        let mut h = NativeHost::default();
        input.run(Command::Down, &mut h).unwrap();
        h.throw_off = true;
        assert_eq!(input.run(Command::Up, &mut h), Err(Failure::Host(91)));
        assert_eq!(input.pointers(), 1);
        h.throw_off = false;
        input.run(Command::Up, &mut h).unwrap();
        assert_eq!(input.pointers(), 0);
        h.voice = None;
        input.run(Command::Down, &mut h).unwrap();
        assert_eq!(input.pointers(), 0);
        assert!(input.dispose().notes.is_empty());
    }
    #[test]
    fn old_release_cannot_discard_a_reentrant_new_capture() {
        let input = CanvasInput::new();
        let mut host = NativeHost::default();
        input.run(Command::Down, &mut host).unwrap();
        host.nested_release = Some(input.clone());
        input.run(Command::Up, &mut host).unwrap();
        assert_eq!(input.pointers(), 1);
        assert_eq!(input.dispose().captures, [1.0]);
    }
    #[test]
    fn suspended_events_cannot_resume_after_disposal() {
        let input = CanvasInput::new();
        let mut operation = input.start(Command::Down);
        assert_eq!(
            operation.advance(None),
            Advance::Effect(Effect::Event(EventField::ClientX))
        );
        input.dispose();
        assert_eq!(
            operation.advance(Some(Reply::Number(100.0))),
            Advance::Failed(Failure::Disposed)
        );
        assert_eq!(
            input.run(Command::Reset, &mut NativeHost::default()),
            Err(Failure::Disposed)
        );
    }
    #[test]
    fn geometry_preserves_unclamped_and_nonfinite_values() {
        assert_eq!(
            Viewport {
                width: 100.0,
                height: 100.0
            }
            .uv(Point { x: -10.0, y: 110.0 }),
            Point {
                x: -0.1,
                y: 1.0 - 1.1
            }
        );
        assert!(Viewport {
            width: 0.0,
            height: 0.0
        }
        .uv(Point { x: 0.0, y: 0.0 })
        .x
        .is_nan());
        assert_eq!(bend_distance(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(bend_distance(800.0), 160.0);
        assert!(bend_distance(f64::NAN).is_nan());
    }
    #[test]
    fn registry_does_not_wrap_ids() {
        let mut registry = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(registry.allocate(), Some(u32::MAX));
        assert_eq!(registry.allocate(), None);
        assert_eq!(registry.allocate(), None);
    }
}
