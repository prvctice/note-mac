//! Setup capture/apply/recall policy, shared by native and browser hosts.
//! No settings, voices, tracks or callbacks are owned here. Each operation owns
//! only its continuation and host references. A restore is one transaction
//! ([`Recall`]): a second restore while one runs is refused with a reason
//! (rust-core #5), so a rollback never captures another restore's half-applied
//! setup. A false instrument result rolls back;
//! a thrown/rejected host operation propagates without starting a new rollback.
//! Transactional hosts opt in at construction and own their native preparation,
//! revision checks and atomic application. Their refusal must not start a stale
//! frontend rollback over newer music.
use crate::take::{FieldValue as Value, HostReference};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Capture,
    Apply {
        setup: Value,
        open: bool,
    },
    Restore(Value),
    ReadTrack {
        looper: Value,
        track: f64,
    },
    RestoreTrack {
        looper: Value,
        track: f64,
        instrument: Value,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
/// The codes are the host bridge's (src/record/rust-setup.ts); a retired
/// method's code stays unused rather than renumbering the rest.
pub enum Method {
    ReleaseAll = 0,
    ClickStop = 1,
    Looper = 2,
    Settings = 3,
    KeepTrackInstruments = 4,
    Adopt = 5,
    Save = 7,
    ApplyGround = 8,
    BuildKeyboard = 9,
    ApplyKeyboardMin = 10,
    ApplySound = 11,
    PublishMixer = 12,
    RefreshControls = 13,
    ShowTempo = 14,
    SelectInstrument = 15,
    ArmedInstrument = 16,
    SetMuted = 17,
    HardMuted = 18,
    ClickStart = 19,
    ClickSync = 20,
    Muted = 23,
    Recording = 24,
    ApplyTransaction = 25,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
/// The codes index the bridge's field names (src/record/rust-setup.ts); a
/// retired field's code stays unused.
pub enum Field {
    Loop = 0,
    Settings = 1,
    MetronomeOn = 2,
    Instrument = 5,
    Muted = 9,
    Version = 10,
    Tracks = 11,
    Load = 12,
    Snapshot = 13,
    Clear = 14,
    SetInstrument = 15,
}
/// A setup as captured. A setup saved before the accompaniment was retired
/// also carries an `accompaniment` field; nothing reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupSnapshot {
    pub muted: Value,
    pub settings: Value,
    pub looper: Value,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Call(Method),
    Capture(Method),
    Get {
        object: Value,
        field: Field,
    },
    CaptureMember {
        object: Value,
        field: Field,
    },
    Invoke {
        method: Value,
        args: Vec<Value>,
    },
    Set {
        object: Value,
        field: Field,
        value: Value,
    },
    CloneJson(Value),
    MakeSetup(SetupSnapshot),
    /// One actual host promise boundary. Native hosts may await their own future.
    Await(Value),
    /// Starts this same controller's Apply command. The browser host uses its
    /// async driver, retaining the original nested async-function boundary.
    Apply {
        setup: Value,
        open: bool,
    },
    /// Host collection traversal dispatches ReadTrack/RestoreTrack commands;
    /// these preserve the browser's original Array.from/map/forEach semantics.
    CollectTracks {
        looper: Value,
        count: f64,
    },
    RestoreTracks {
        looper: Value,
        tracks: Value,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Value(Value),
    Thrown(u32),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Disposed,
    InvalidSetup,
    Recording,
    InstrumentUnavailable,
    TransactionRefused,
    InvalidReply,
    Host(u32),
    /// Another restore is still running.
    Busy,
}
impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Disposed => "The Rust setup controller has been disposed.",
            Self::InvalidSetup => "This setup cannot be opened.",
            Self::Recording => "Finish your recording before opening a setup.",
            Self::InstrumentUnavailable => "This setup could not open because the piano samples did not load. Your current setup is unchanged; try again.",
            Self::TransactionRefused => "This setup could not open. Your current setup is unchanged; try again.",
            Self::InvalidReply => "Rust setup received an invalid host reply.",
            Self::Host(_) => "The setup host operation failed.",
            Self::Busy => "Another setup is still opening. Try again in a moment.",
        }
    }
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
/// Where setup recall stands: one restore at a time, from its checks to its
/// commit or rollback. It ends on every exit (an error, a rollback, or the
/// operation dropped), so it can never stay latched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Recall {
    #[default]
    Idle,
    Restoring {
        id: u64,
    },
}
#[derive(Clone, Default)]
pub struct Controller {
    disposed: Rc<Cell<bool>>,
    transactional: bool,
    recall: Rc<Cell<Recall>>,
    restores: Rc<Cell<u64>>,
}
/// Ends a restore's [`Recall::Restoring`] however the restore ends.
struct Restoring {
    recall: Rc<Cell<Recall>>,
    id: u64,
}
impl Drop for Restoring {
    fn drop(&mut self) {
        if self.recall.get() == (Recall::Restoring { id: self.id }) {
            self.recall.set(Recall::Idle);
        }
    }
}
impl Controller {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn transactional() -> Self {
        Self {
            transactional: true,
            ..Self::default()
        }
    }
    pub fn dispose(&self) {
        self.disposed.set(true);
    }
    pub fn recall(&self) -> Recall {
        self.recall.get()
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            disposed: self.disposed.clone(),
            transactional: self.transactional,
            recall: self.recall.clone(),
            restores: self.restores.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    /// Synchronous native driver; hosts may resolve their own awaited operation
    /// here. An event-loop host can instead retain Operation and resume it later.
    pub fn run<H: Host>(&self, command: Command, host: &mut H) -> Result<Value, Failure> {
        let mut operation = self.start(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(effect) => reply = Some(host.effect(effect)),
                Advance::Complete(value) => return Ok(value),
                Advance::Failed(error) => return Err(error),
                Advance::Waiting => return Err(Failure::InvalidReply),
            }
        }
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
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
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
    Complete(Value),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    future: Pin<Box<dyn Future<Output = Result<Value, Failure>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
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
                    Ok(value) => Advance::Complete(value),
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
    disposed: Rc<Cell<bool>>,
    transactional: bool,
    recall: Rc<Cell<Recall>>,
    restores: Rc<Cell<u64>>,
    mailbox: Rc<RefCell<Mailbox>>,
}
fn nullish(value: &Value) -> bool {
    matches!(value, Value::Null | Value::Undefined)
}
fn track_count(value: &Value) -> f64 {
    match value {
        Value::Number(n) if n.is_finite() && *n >= 1.0 && n.fract() == 0.0 => *n,
        _ => 2.0,
    }
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Result<Value, Failure> {
        if self.disposed.get() {
            return Err(Failure::Disposed);
        }
        let reply = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        if self.disposed.get() {
            return Err(Failure::Disposed);
        }
        match reply {
            Reply::Value(value) => Ok(value),
            Reply::Thrown(id) => Err(Failure::Host(id)),
        }
    }
    async fn call(&self, method: Method) -> Result<Value, Failure> {
        self.ask(Effect::Call(method)).await
    }
    async fn capture_method(&self, method: Method) -> Result<Value, Failure> {
        self.ask(Effect::Capture(method)).await
    }
    async fn get(&self, object: Value, field: Field) -> Result<Value, Failure> {
        self.ask(Effect::Get { object, field }).await
    }
    async fn member(&self, object: Value, field: Field) -> Result<Value, Failure> {
        self.ask(Effect::CaptureMember { object, field }).await
    }
    async fn invoke(&self, method: Value, args: Vec<Value>) -> Result<Value, Failure> {
        self.ask(Effect::Invoke { method, args }).await
    }
    async fn capture_setup(&self) -> Result<Value, Failure> {
        let looper = self.call(Method::Looper).await?;
        let muted = self.call(Method::Muted).await?;
        let settings = self.call(Method::Settings).await?;
        let settings = self.ask(Effect::CloneJson(settings)).await?;
        let snapshot = if nullish(&looper) {
            Value::Undefined
        } else {
            let method = self.member(looper, Field::Snapshot).await?;
            if nullish(&method) {
                Value::Undefined
            } else {
                self.invoke(method, vec![]).await?
            }
        };
        self.ask(Effect::MakeSetup(SetupSnapshot {
            muted,
            settings,
            looper: if snapshot.truthy() {
                snapshot
            } else {
                Value::Null
            },
        }))
        .await
    }
    async fn apply(&self, setup: Value, open: bool) -> Result<Value, Failure> {
        if self.transactional {
            return self.apply_transaction(setup, open).await;
        }
        self.call(Method::ReleaseAll).await?;
        self.call(Method::ClickStop).await?;
        let looper = self.call(Method::Looper).await?;
        if self.get(setup.clone(), Field::Loop).await?.truthy() {
            if !nullish(&looper) {
                let method = self.member(looper, Field::Load).await?;
                if !nullish(&method) {
                    let snapshot = self.get(setup.clone(), Field::Loop).await?;
                    self.invoke(
                        method,
                        vec![snapshot, Value::text("Setup loop ready · paused")],
                    )
                    .await?;
                }
            }
        } else {
            let method = self.capture_method(Method::KeepTrackInstruments).await?;
            let settings = self.call(Method::Settings).await?;
            let instrument = self.get(settings, Field::Instrument).await?;
            self.invoke(method, vec![instrument]).await?;
        }
        let adopt = self.capture_method(Method::Adopt).await?;
        let saved = self.get(setup.clone(), Field::Settings).await?;
        let settings = self.invoke(adopt, vec![saved]).await?;
        let saved = self.get(setup.clone(), Field::Settings).await?;
        let enabled = self.get(saved, Field::MetronomeOn).await?.truthy();
        self.ask(Effect::Set {
            object: settings,
            field: Field::MetronomeOn,
            value: Value::Bool(enabled),
        })
        .await?;
        for method in [
            Method::Save,
            Method::ApplyGround,
            Method::BuildKeyboard,
            Method::ApplyKeyboardMin,
            Method::ApplySound,
            Method::PublishMixer,
            Method::RefreshControls,
            Method::ShowTempo,
        ] {
            self.call(method).await?;
        }
        let select = self.capture_method(Method::SelectInstrument).await?;
        let instrument = if self.get(setup.clone(), Field::Loop).await?.truthy() {
            self.call(Method::ArmedInstrument).await?
        } else {
            Value::Null
        };
        let instrument = if instrument.truthy() {
            instrument
        } else {
            let settings = self.call(Method::Settings).await?;
            self.get(settings, Field::Instrument).await?
        };
        let selection = self.invoke(select, vec![instrument]).await?;
        let ready = !matches!(
            self.ask(Effect::Await(selection)).await?,
            Value::Bool(false)
        );
        if !ready && open {
            return Ok(Value::Bool(false));
        }
        let set_muted = self.capture_method(Method::SetMuted).await?;
        let muted = if self.get(setup, Field::Muted).await?.truthy() {
            Value::Bool(true)
        } else {
            self.call(Method::HardMuted).await?
        };
        self.invoke(set_muted, vec![muted]).await?;
        let settings = self.call(Method::Settings).await?;
        if self.get(settings, Field::MetronomeOn).await?.truthy() {
            self.call(Method::ClickStart).await?;
        }
        self.call(Method::ClickSync).await?;
        Ok(Value::Bool(ready))
    }
    async fn apply_transaction(&self, setup: Value, open: bool) -> Result<Value, Failure> {
        let method = self.capture_method(Method::ApplyTransaction).await?;
        let pending = self.invoke(method, vec![setup, Value::Bool(open)]).await?;
        match self.ask(Effect::Await(pending)).await? {
            value @ Value::Bool(_) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn restore(&self, setup: Value) -> Result<Value, Failure> {
        if !setup.truthy()
            || !matches!(
                self.get(setup.clone(), Field::Version).await?,
                Value::Number(1.0)
            )
            || !self.get(setup.clone(), Field::Settings).await?.truthy()
        {
            return Err(Failure::InvalidSetup);
        }
        if self.call(Method::Recording).await?.truthy() {
            return Err(Failure::Recording);
        }
        if self.recall.get() != Recall::Idle {
            return Err(Failure::Busy);
        }
        let id = self.restores.get() + 1;
        self.restores.set(id);
        self.recall.set(Recall::Restoring { id });
        let _restoring = Restoring {
            recall: self.recall.clone(),
            id,
        };
        if self.transactional {
            return match self.apply_transaction(setup, true).await? {
                Value::Bool(true) => Ok(Value::Undefined),
                _ => Err(Failure::TransactionRefused),
            };
        }
        let previous = self.capture_setup().await?;
        let had_loop = self.get(previous.clone(), Field::Loop).await?.truthy();
        let looper = self.call(Method::Looper).await?;
        let instrument = if nullish(&looper) {
            Value::Undefined
        } else {
            self.get(looper.clone(), Field::Instrument).await?
        };
        let tracks = if instrument.truthy() {
            let count = track_count(&self.get(looper.clone(), Field::Tracks).await?);
            self.ask(Effect::CollectTracks {
                looper: looper.clone(),
                count,
            })
            .await?
        } else {
            Value::Null
        };
        let applying = self
            .ask(Effect::Apply {
                setup: setup.clone(),
                open: true,
            })
            .await?;
        if self.ask(Effect::Await(applying)).await?.truthy() {
            return Ok(Value::Undefined);
        }
        let rollback = self
            .ask(Effect::Apply {
                setup: previous,
                open: false,
            })
            .await?;
        self.ask(Effect::Await(rollback)).await?;
        if !had_loop {
            if self.get(setup, Field::Loop).await?.truthy() && !nullish(&looper) {
                let clear = self.member(looper.clone(), Field::Clear).await?;
                if !nullish(&clear) {
                    self.invoke(clear, vec![]).await?;
                }
            }
            if tracks.truthy() {
                self.ask(Effect::RestoreTracks { looper, tracks }).await?;
            }
        }
        Err(Failure::InstrumentUnavailable)
    }
    async fn execute(&self, command: Command) -> Result<Value, Failure> {
        if self.disposed.get() {
            return Err(Failure::Disposed);
        }
        match command {
            Command::Capture => self.capture_setup().await,
            Command::Apply { setup, open } => self.apply(setup, open).await,
            Command::Restore(setup) => self.restore(setup).await,
            Command::ReadTrack { looper, track } => {
                let method = self.member(looper, Field::Instrument).await?;
                self.invoke(method, vec![Value::Number(track)]).await
            }
            Command::RestoreTrack {
                looper,
                track,
                instrument,
            } => {
                let method = self.member(looper, Field::SetInstrument).await?;
                self.invoke(method, vec![Value::Number(track), instrument])
                    .await?;
                Ok(Value::Undefined)
            }
        }
    }
}

// Numeric WASM boundary. Host objects stay in each operation's host arena;
// only primitive tags, UTF-16 text and reference IDs cross this interface.
struct Buffer {
    owner: u32,
    operation: Operation,
    started: bool,
    fields: Vec<f64>,
    text: Vec<u16>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    controllers: BTreeMap<u32, Controller>,
    operations: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn id(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
fn reference(id: u32, truthy: bool) -> Value {
    Value::Reference(HostReference { id, truthy })
}
fn pack(value: &Value, out: &mut Vec<f64>) {
    match value {
        Value::Undefined => out.push(0.0),
        Value::Null => out.push(1.0),
        Value::Bool(v) => out.extend([2.0, f64::from(u8::from(*v))]),
        Value::Number(v) => out.extend([3.0, *v]),
        Value::Reference(v) => out.extend([if v.truthy { 5.0 } else { 4.0 }, f64::from(v.id)]),
        Value::Text(v) => {
            out.extend([6.0, v.len() as f64]);
            out.extend(v.iter().map(|v| f64::from(*v)));
        }
        // Setup policy never sends host payload contents through this boundary.
        Value::List(_) | Value::Object(_) => {
            unreachable!("setup host values must be primitive or opaque references")
        }
    }
}
fn fields(effect: Effect, out: &mut Vec<f64>) -> i32 {
    match effect {
        Effect::Call(method) => {
            out.push(method as u32 as f64);
            1
        }
        Effect::Capture(method) => {
            out.push(method as u32 as f64);
            2
        }
        Effect::Get { object, field } => {
            pack(&object, out);
            out.push(field as u32 as f64);
            3
        }
        Effect::CaptureMember { object, field } => {
            pack(&object, out);
            out.push(field as u32 as f64);
            4
        }
        Effect::Invoke { method, args } => {
            pack(&method, out);
            out.push(args.len() as f64);
            for arg in args {
                pack(&arg, out);
            }
            5
        }
        Effect::Set {
            object,
            field,
            value,
        } => {
            pack(&object, out);
            out.push(field as u32 as f64);
            pack(&value, out);
            6
        }
        Effect::CloneJson(value) => {
            pack(&value, out);
            7
        }
        // Codes 8 and 9 (the accompaniment's) are retired.
        Effect::MakeSetup(v) => {
            for x in [v.muted, v.settings, v.looper] {
                pack(&x, out);
            }
            10
        }
        Effect::Await(value) => {
            pack(&value, out);
            11
        }
        Effect::Apply { setup, open } => {
            pack(&setup, out);
            out.push(f64::from(u8::from(open)));
            12
        }
        Effect::CollectTracks { looper, count } => {
            pack(&looper, out);
            out.push(count);
            13
        }
        Effect::RestoreTracks { looper, tracks } => {
            pack(&looper, out);
            pack(&tracks, out);
            14
        }
    }
}
fn failure_code(error: &Failure) -> u32 {
    match error {
        Failure::Disposed => 1,
        Failure::InvalidSetup => 2,
        Failure::Recording => 3,
        Failure::InstrumentUnavailable => 4,
        Failure::TransactionRefused => 7,
        Failure::InvalidReply => 5,
        Failure::Host(_) => 6,
        Failure::Busy => 8,
    }
}
fn failure(code: u32) -> Failure {
    match code {
        1 => Failure::Disposed,
        2 => Failure::InvalidSetup,
        3 => Failure::Recording,
        4 => Failure::InstrumentUnavailable,
        7 => Failure::TransactionRefused,
        8 => Failure::Busy,
        _ => Failure::InvalidReply,
    }
}
#[no_mangle]
pub extern "C" fn note_setup_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_setup_new() -> u32 {
    new_controller(false)
}
/// Optional ABI extension. Existing hosts retain version 1 and their exact
/// effect/await ordering; only explicitly transactional hosts use this entry.
#[no_mangle]
pub extern "C" fn note_setup_new_transactional() -> u32 {
    new_controller(true)
}
fn new_controller(transactional: bool) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.id() else {
            return 0;
        };
        r.controllers.insert(
            id,
            if transactional {
                Controller::transactional()
            } else {
                Controller::new()
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_setup_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(c) = r.controllers.remove(&id) {
            c.dispose();
        }
        r.operations.retain(|_, v| v.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_setup_live(kind: u32) -> usize {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.controllers.len()
        } else {
            r.operations.len()
        }
    })
}
#[no_mangle]
pub extern "C" fn note_setup_operation(
    owner: u32,
    code: u32,
    truthy: u32,
    open: u32,
    track: f64,
) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(controller) = r.controllers.get(&owner).cloned() else {
            return 0;
        };
        let setup = reference(1, truthy != 0);
        let command = match code {
            0 => Command::Capture,
            1 => Command::Apply {
                setup,
                open: open != 0,
            },
            2 => Command::Restore(setup),
            3 => Command::ReadTrack {
                looper: setup,
                track,
            },
            4 => Command::RestoreTrack {
                looper: setup,
                track,
                instrument: reference(2, true),
            },
            _ => return 0,
        };
        let Some(id) = r.id() else {
            return 0;
        };
        r.operations.insert(
            id,
            Buffer {
                owner,
                operation: controller.start(command),
                started: false,
                fields: vec![],
                text: vec![],
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_setup_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_setup_text(id: u32, length: usize) -> *mut u16 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.operations.get_mut(&id) else {
            return std::ptr::null_mut();
        };
        b.text.resize(length, 0);
        b.text.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn note_setup_advance(id: u32, kind: u32, value: f64) -> i32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.operations.get_mut(&id) else {
            return -1;
        };
        let reply = if !b.started {
            b.started = true;
            None
        } else {
            Some(if kind == 7 {
                Reply::Thrown(value as u32)
            } else {
                Reply::Value(match kind {
                    0 => Value::Undefined,
                    1 => Value::Null,
                    2 => Value::Bool(value != 0.0),
                    3 => Value::Number(value),
                    4 | 5 => reference(value as u32, kind == 5),
                    6 => Value::Text(b.text.clone()),
                    _ => return -1,
                })
            })
        };
        b.fields.clear();
        match b.operation.advance(reply) {
            Advance::Effect(effect) => fields(effect, &mut b.fields),
            Advance::Complete(value) => {
                pack(&value, &mut b.fields);
                0
            }
            Advance::Failed(error) => {
                b.fields.extend([
                    f64::from(failure_code(&error)),
                    if let Failure::Host(id) = error {
                        f64::from(id)
                    } else {
                        0.0
                    },
                ]);
                -1
            }
            Advance::Waiting => {
                b.fields.push(5.0);
                -1
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn note_setup_value_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().operations.get(&id).map_or(0, |b| b.fields.len()))
}
#[no_mangle]
pub extern "C" fn note_setup_value(id: u32, index: usize) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|b| b.fields.get(index))
            .copied()
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_setup_error_ptr(code: u32) -> *const u8 {
    failure(code).message().as_ptr()
}
#[no_mangle]
pub extern "C" fn note_setup_error_len(code: u32) -> usize {
    failure(code).message().len()
}

#[cfg(test)]
mod tests {
    use super::*;
    struct NativeHost {
        controller: Controller,
        next: u32,
        objects: BTreeMap<u32, Vec<(Field, Value)>>,
        members: BTreeMap<u32, (Value, Field)>,
        settings: Value,
        looper: Value,
        snapshot: Value,
        tracks: Vec<Value>,
        muted: bool,
        hard_muted: bool,
        enabled: bool,
        fail_instrument: Option<String>,
        throw_select: bool,
        log: Vec<String>,
        selection: Vec<Value>,
    }
    impl NativeHost {
        fn object(&mut self, fields: Vec<(Field, Value)>) -> Value {
            self.next += 1;
            self.objects.insert(self.next, fields);
            reference(self.next, true)
        }
        fn get(&self, object: &Value, field: Field) -> Value {
            let Value::Reference(id) = object else {
                panic!("expected native arena object");
            };
            self.objects[&id.id]
                .iter()
                .find(|(key, _)| *key == field)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Undefined)
        }
        fn set(&mut self, object: &Value, field: Field, value: Value) {
            let Value::Reference(id) = object else {
                panic!()
            };
            let entries = self.objects.get_mut(&id.id).unwrap();
            if let Some((_, slot)) = entries.iter_mut().find(|(key, _)| *key == field) {
                *slot = value;
            } else {
                entries.push((field, value));
            }
        }
        fn copy(&mut self, value: Value) -> Value {
            if let Value::Reference(id) = &value {
                if let Some(entries) = self.objects.get(&id.id).cloned() {
                    let copied = entries
                        .into_iter()
                        .map(|(key, v)| (key, self.copy(v)))
                        .collect();
                    return self.object(copied);
                }
            }
            value
        }
        fn new() -> Self {
            let mut h = Self {
                controller: Controller::new(),
                next: 100,
                objects: BTreeMap::new(),
                members: BTreeMap::new(),
                settings: Value::Null,
                looper: Value::Null,
                snapshot: Value::Null,
                tracks: vec![Value::text("glass"), Value::Null, Value::text("organ")],
                muted: false,
                hard_muted: false,
                enabled: false,
                fail_instrument: None,
                throw_select: false,
                log: vec![],
                selection: vec![],
            };
            h.settings = h.object(vec![
                (Field::Instrument, Value::text("rhodes")),
                (Field::MetronomeOn, Value::Bool(false)),
            ]);
            h.looper = h.object(vec![
                (Field::Instrument, reference(99, true)),
                (Field::Tracks, Value::Number(3.0)),
            ]);
            h
        }
        fn setup(&mut self, instrument: &str, looped: bool) -> Value {
            let settings = self.object(vec![
                (Field::Instrument, Value::text(instrument)),
                (Field::MetronomeOn, Value::Bool(true)),
            ]);
            let loop_value = if looped {
                self.object(vec![(
                    Field::Instrument,
                    Value::List(vec![
                        Value::text(instrument),
                        Value::text("organ"),
                        Value::Null,
                    ]),
                )])
            } else {
                Value::Null
            };
            self.object(vec![
                (Field::Version, Value::Number(1.0)),
                (Field::Settings, settings),
                (Field::Loop, loop_value),
                (Field::Muted, Value::Bool(false)),
            ])
        }
        fn invoke(&mut self, method: Method, args: Vec<Value>) -> Reply {
            self.log.push(format!("{method:?}"));
            let value = match method {
                Method::ReleaseAll => Value::Undefined,
                Method::ClickStop => {
                    self.enabled = false;
                    Value::Undefined
                }
                Method::Looper => self.looper.clone(),
                Method::Settings => self.settings.clone(),
                Method::Muted => Value::Bool(self.muted),
                Method::Recording => Value::Bool(false),
                Method::KeepTrackInstruments => {
                    for track in self.tracks.iter_mut().skip(1) {
                        if nullish(track) {
                            *track = args[0].clone();
                        }
                    }
                    Value::Undefined
                }
                Method::Adopt => {
                    self.settings = self.copy(args[0].clone());
                    let settings = self.settings.clone();
                    self.set(&settings, Field::MetronomeOn, Value::Bool(false));
                    settings
                }
                Method::SelectInstrument => {
                    self.selection.push(args[0].clone());
                    if self.throw_select {
                        return Reply::Thrown(77);
                    }
                    Value::Bool(
                        !self
                            .fail_instrument
                            .as_ref()
                            .is_some_and(|name| args[0] == Value::text(name)),
                    )
                }
                Method::ArmedInstrument => self.tracks[0].clone(),
                Method::SetMuted => {
                    self.muted = args[0].truthy();
                    Value::Undefined
                }
                Method::HardMuted => Value::Bool(self.hard_muted),
                Method::ClickStart => {
                    self.enabled = true;
                    Value::Undefined
                }
                _ => Value::Undefined,
            };
            Reply::Value(value)
        }
        fn run(&mut self, command: Command) -> Result<Value, Failure> {
            self.controller.clone().run(command, self)
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            let value = match effect {
                Effect::Call(method) => return self.invoke(method, vec![]),
                Effect::Capture(method) => Value::Number(method as u32 as f64),
                Effect::Get { object, field } => self.get(&object, field),
                Effect::Set {
                    object,
                    field,
                    value,
                } => {
                    self.set(&object, field, value);
                    Value::Undefined
                }
                Effect::CaptureMember { object, field } => {
                    self.next += 1;
                    self.members.insert(self.next, (object, field));
                    reference(self.next, true)
                }
                Effect::Invoke { method, args } => {
                    if let Value::Number(code) = method {
                        let methods = [
                            Method::ReleaseAll,
                            Method::ClickStop,
                            Method::Looper,
                            Method::Settings,
                            Method::KeepTrackInstruments,
                            Method::Adopt,
                            Method::Save,
                            Method::ApplyGround,
                            Method::BuildKeyboard,
                            Method::ApplyKeyboardMin,
                            Method::ApplySound,
                            Method::PublishMixer,
                            Method::RefreshControls,
                            Method::ShowTempo,
                            Method::SelectInstrument,
                            Method::ArmedInstrument,
                            Method::SetMuted,
                            Method::HardMuted,
                            Method::ClickStart,
                            Method::ClickSync,
                            Method::Muted,
                            Method::Recording,
                        ];
                        let method = *methods
                            .iter()
                            .find(|m| **m as u32 as f64 == code)
                            .unwrap();
                        return self.invoke(method, args);
                    }
                    let Value::Reference(id) = method else {
                        panic!()
                    };
                    let (_, field) = self.members[&id.id].clone();
                    self.log.push(format!("{field:?}"));
                    match field {
                        Field::Snapshot => self.snapshot.clone(),
                        Field::Load => {
                            self.snapshot = args[0].clone();
                            if let Value::List(tracks) = self.get(&args[0], Field::Instrument) {
                                self.tracks = tracks;
                            }
                            Value::Undefined
                        }
                        Field::Clear => {
                            self.snapshot = Value::Null;
                            Value::Undefined
                        }
                        Field::Instrument => {
                            let Value::Number(track) = args[0] else {
                                panic!()
                            };
                            self.tracks[track as usize].clone()
                        }
                        Field::SetInstrument => {
                            let Value::Number(track) = args[0] else {
                                panic!()
                            };
                            self.tracks[track as usize] = args[1].clone();
                            Value::Undefined
                        }
                        _ => panic!(),
                    }
                }
                Effect::CloneJson(value) => self.copy(value),
                Effect::MakeSetup(v) => self.object(vec![
                    (Field::Version, Value::Number(1.0)),
                    (Field::Muted, v.muted),
                    (Field::Settings, v.settings),
                    (Field::Loop, v.looper),
                ]),
                Effect::Await(value) => value,
                Effect::Apply { setup, open } => match self.run(Command::Apply { setup, open }) {
                    Ok(value) => value,
                    Err(Failure::Host(id)) => return Reply::Thrown(id),
                    other => panic!("unexpected nested native result {other:?}"),
                },
                Effect::CollectTracks { looper, count } => {
                    let mut tracks = vec![];
                    for i in 0..count as usize {
                        tracks.push(
                            self.run(Command::ReadTrack {
                                looper: looper.clone(),
                                track: i as f64,
                            })
                            .unwrap(),
                        );
                    }
                    Value::List(tracks)
                }
                Effect::RestoreTracks { looper, tracks } => {
                    let Value::List(tracks) = tracks else {
                        panic!()
                    };
                    for (i, instrument) in tracks.into_iter().enumerate() {
                        self.run(Command::RestoreTrack {
                            looper: looper.clone(),
                            track: i as f64,
                            instrument,
                        })
                        .unwrap();
                    }
                    Value::Undefined
                }
            };
            Reply::Value(value)
        }
    }
    #[test]
    fn native_capture_clones_saved_inputs_but_retains_loop_identity() {
        let mut host = NativeHost::new();
        let snapshot = host.object(vec![(Field::Version, Value::text("original loop"))]);
        host.snapshot = snapshot.clone();
        let captured = host.run(Command::Capture).unwrap();
        assert_ne!(host.get(&captured, Field::Settings), host.settings);
        assert_eq!(host.get(&captured, Field::Loop), snapshot);
        assert_eq!(host.log, vec!["Looper", "Muted", "Settings", "Snapshot"]);
    }
    #[test]
    fn native_apply_keeps_view_order_hard_mute_and_open_false_semantics() {
        let mut host = NativeHost::new();
        host.hard_muted = true;
        let setup = host.setup("piano", false);
        host.fail_instrument = Some("piano".into());
        assert_eq!(
            host.run(Command::Apply { setup, open: false }),
            Ok(Value::Bool(false))
        );
        assert!(host.muted && host.enabled);
        let at = host.log.iter().position(|v| v == "Save").unwrap();
        assert_eq!(
            &host.log[at..at + 8],
            &[
                "Save",
                "ApplyGround",
                "BuildKeyboard",
                "ApplyKeyboardMin",
                "ApplySound",
                "PublishMixer",
                "RefreshControls",
                "ShowTempo"
            ]
        );
    }
    /// rust-core #5: a second restore while one is applying is refused with
    /// a reason (before, both ran, and a rollback could restore a hybrid of
    /// the two). The restore's phase ends however it ends, even dropped.
    #[test]
    fn a_restore_is_one_transaction_and_a_second_is_refused_until_it_ends() {
        let mut host = NativeHost::new();
        let setup = host.setup("organ", true);
        let mut first = host.controller.start(Command::Restore(setup.clone()));
        let mut reply = None;
        loop {
            match first.advance(reply.take()) {
                Advance::Effect(Effect::Apply { .. }) => break,
                Advance::Effect(effect) => reply = Some(host.effect(effect)),
                _ => panic!("the restore should reach its apply"),
            }
        }
        assert_eq!(host.controller.recall(), Recall::Restoring { id: 1 });
        let other = host.setup("glass", true);
        assert_eq!(host.run(Command::Restore(other.clone())), Err(Failure::Busy));
        assert_eq!(
            Failure::Busy.message(),
            "Another setup is still opening. Try again in a moment."
        );
        // Dropped mid-way (its page went away): the phase ends with it.
        drop(first);
        assert_eq!(host.controller.recall(), Recall::Idle);
        assert_eq!(host.run(Command::Restore(other)), Ok(Value::Undefined));
        assert_eq!(host.controller.recall(), Recall::Idle);
        // A refused restore (recording) never enters the phase.
        assert_eq!(failure(failure_code(&Failure::Busy)), Failure::Busy);
    }
    #[test]
    fn native_false_selection_rolls_back_tracks_but_rejection_does_not() {
        let mut host = NativeHost::new();
        let previous = host.tracks.clone();
        let setup = host.setup("piano", true);
        host.fail_instrument = Some("piano".into());
        assert_eq!(
            host.run(Command::Restore(setup)),
            Err(Failure::InstrumentUnavailable)
        );
        assert_eq!(host.tracks, previous);
        assert_eq!(host.snapshot, Value::Null);
        assert_eq!(
            host.get(&host.settings, Field::Instrument),
            Value::text("rhodes")
        );
        assert_eq!(
            host.selection,
            vec![Value::text("piano"), Value::text("rhodes")]
        );
        let mut host = NativeHost::new();
        host.throw_select = true;
        let setup = host.setup("piano", false);
        assert_eq!(host.run(Command::Restore(setup)), Err(Failure::Host(77)));
        assert_eq!(host.selection.len(), 1);
        assert_eq!(
            host.get(&host.settings, Field::Instrument),
            Value::text("piano")
        );
    }
    #[test]
    fn disposed_entry_rejects_before_setup_validation_or_host_effects() {
        let controller = Controller::new();
        for value in [Value::Undefined, Value::Null, Value::Number(0.0)] {
            assert_eq!(
                controller.start(Command::Restore(value)).advance(None),
                Advance::Failed(Failure::InvalidSetup)
            );
        }
        let mut not_started = controller.start(Command::Restore(Value::Null));
        controller.dispose();
        assert_eq!(
            not_started.advance(None),
            Advance::Failed(Failure::Disposed)
        );
        for command in [
            Command::Capture,
            Command::Restore(Value::Null),
            Command::Restore(Value::Undefined),
            Command::Apply {
                setup: Value::Null,
                open: true,
            },
            Command::ReadTrack {
                looper: Value::Null,
                track: 0.0,
            },
            Command::RestoreTrack {
                looper: Value::Null,
                track: 0.0,
                instrument: Value::Null,
            },
        ] {
            assert_eq!(
                controller.start(command).advance(None),
                Advance::Failed(Failure::Disposed)
            );
        }
    }
    #[test]
    fn independent_pending_operations_and_disposal_have_no_voice_authority() {
        let controller = Controller::new();
        let mut first = controller.start(Command::Capture);
        let mut second = controller.start(Command::Capture);
        assert_eq!(
            first.advance(None),
            Advance::Effect(Effect::Call(Method::Looper))
        );
        assert_eq!(
            second.advance(None),
            Advance::Effect(Effect::Call(Method::Looper))
        );
        controller.dispose();
        controller.dispose();
        assert_eq!(
            first.advance(Some(Reply::Value(Value::Null))),
            Advance::Failed(Failure::Disposed)
        );
        assert_eq!(
            second.advance(Some(Reply::Value(Value::Null))),
            Advance::Failed(Failure::Disposed)
        );
        for value in [
            Value::Undefined,
            Value::Null,
            Value::Number(f64::NAN),
            Value::Number(0.0),
            Value::Number(1.5),
        ] {
            assert_eq!(track_count(&value), 2.0);
        }
        assert_eq!(track_count(&Value::Number(4.0)), 4.0);
    }
}
