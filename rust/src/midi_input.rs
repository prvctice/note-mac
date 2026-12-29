//! MIDI input policy shared by Web MIDI and native port hosts. Parsing, wheel
//! arithmetic, note/pedal ownership, selection and connection generations live
//! here. The existing note bus remains the only voice authority. Host effects
//! yield without a state borrow, including during live collection iteration.
use crate::held_notes::{Entry, Forget, HeldNotes, NoteKey, Pedal, Ticket};
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

pub const ACTIVITY_MS: f64 = 120.0;
/// A held key is stored as `source * KEYS_PER_SOURCE + note`.
pub const KEYS_PER_SOURCE: f64 = 256.0;
/// The keyboard and the note a held key stands for.
pub fn source_key(key: f64) -> (u32, u8) {
    ((key / KEYS_PER_SOURCE) as u32, (key % KEYS_PER_SOURCE) as u8)
}
/// Native ingress uses the same musical policy without asking the frontend for
/// pitch or channel settings while a device callback is being consumed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeConfiguration {
    pub root: u8,
    pub scale: u8,
    pub in_key: bool,
    pub channel: Option<u8>,
}
impl NativeConfiguration {
    pub fn valid(self) -> bool {
        self.root < 12 && self.scale <= 4 && self.channel.is_none_or(|v| v < 16)
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NativeEvent {
    /// A drum strike (original key and mapped kit note), or an isolated DAW button.
    Pad {
        key: u8,
        pad: u8,
        velocity: u8,
    },
    DawButton {
        number: u8,
        pressed: bool,
    },
    Press {
        midi: f64,
        raw_velocity: u8,
        velocity: f64,
    },
    Release {
        midi: f64,
    },
    KeyUp {
        midi: f64,
    },
    Pedal {
        value: f64,
    },
    /// Aftertouch, 0..127: the whole channel's, or one key's.
    Pressure {
        channel: u8,
        key: Option<u8>,
        value: u8,
    },
    Bend {
        midi: f64,
        semitones: f64,
    },
    Control {
        program: bool,
        number: f64,
        value: f64,
        channel: f64,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDevice {
    pub id: String,
    pub name: String,
}
/// One open input. `handle` names this connection: events say which one they
/// came from, and a keyboard that returns gets a new one.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NativeInput {
    pub id: String,
    pub name: String,
    pub handle: u32,
    /// The channel this keyboard is heard on (`None`: all).
    pub channel: Option<u8>,
    /// Plugged in (or back) while MIDI was running: worth saying so. False
    /// for what was there when MIDI came on and what the player switched on.
    pub arrived: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NativeState {
    pub enabled: bool,
    /// Every open input, all of them playing.
    pub inputs: Vec<NativeInput>,
    /// The input that played last (0: none has).
    pub current: u32,
    /// The inputs the player turned off.
    pub off: Vec<NativeDevice>,
    /// Ports that are not keyboards (a DAW or control-surface port, a bus)
    /// which the player turned on all the same.
    pub on: Vec<NativeDevice>,
    /// Inputs that were playing and went away: each comes back by itself.
    pub waiting: Vec<NativeDevice>,
    /// The paired MiniLab DAW port's id, when it is open for its buttons.
    pub daw: Option<String>,
    pub devices: Vec<NativeDevice>,
    pub configuration: NativeConfiguration,
    pub status: String,
    pub held: Vec<(u8, u8)>,
    pub pedalled: Vec<u8>,
    pub sustain: bool,
    pub wheel: f64,
    /// The mod wheel: 0 at rest, 1 at the top.
    pub modulation: f64,
    pub messages: u64,
    pub overflows: u64,
    pub error: Option<String>,
}
fn int32(value: f64) -> i32 {
    if !value.is_finite() {
        0
    } else {
        value.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
    }
}
pub fn bend_semitones(lsb: f64, msb: f64) -> f64 {
    let value = (int32(lsb) & 127) | ((int32(msb) & 127) << 7);
    f64::from(value - 8192) / if value >= 8192 { 8191.0 } else { 8192.0 } * 2.0
}
mod numeric {
    use super::*;
    pub fn serialize<S: serde::Serializer>(v: &f64, s: S) -> std::result::Result<S::Ok, S::Error> {
        FieldValue::Number(*v).serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<f64, D::Error> {
        match FieldValue::deserialize(d)? {
            FieldValue::Number(n) => Ok(n),
            _ => Err(serde::de::Error::custom("numeric MIDI value required")),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    #[serde(with = "numeric")]
    pub status: f64,
    #[serde(with = "numeric")]
    pub data1: f64,
    #[serde(with = "numeric")]
    pub data2: f64,
}
/// Single running-status decoder for both the packet API and a native
/// byte stream. The latter can split a message across input callbacks.
#[derive(Clone, Debug, Default)]
pub struct StreamParser {
    running: f64,
    first: Option<f64>,
}
impl StreamParser {
    /// A discontinuity in note ownership must not complete an old message.
    pub fn discard_partial(&mut self) {
        self.first = None;
    }
    pub fn push(&mut self, byte: f64) -> Option<Message> {
        if byte >= 248.0 {
            return None;
        }
        if byte >= 240.0 || int32(byte) & 128 != 0 {
            self.running = if byte >= 240.0 { 0.0 } else { byte };
            self.first = None;
            return None;
        }
        if self.running == 0.0 {
            return None;
        }
        let (data1, data2) = if int32(self.running) & 224 == 192 {
            (byte, 0.0)
        } else if let Some(first) = self.first.take() {
            (first, byte)
        } else {
            self.first = Some(byte);
            return None;
        };
        Some(Message { status: self.running, data1, data2 })
    }
}

#[derive(Clone, Debug)]
pub struct PacketParser {
    decoder: StreamParser,
    messages: Vec<Message>,
}
impl PacketParser {
    pub fn new(running: f64) -> Self {
        Self {
            decoder: StreamParser {
                running: if running == 0.0 || running.is_nan() { 0.0 } else { running },
                first: None,
            },
            messages: vec![],
        }
    }
    pub fn push(&mut self, byte: f64) {
        if let Some(message) = self.decoder.push(byte) {
            self.messages.push(message);
        }
    }
    pub fn finish(self) -> (Vec<Message>, f64) {
        (self.messages, self.decoder.running)
    }
}
pub fn parse_packet(data: &[f64], running: f64) -> (Vec<Message>, f64) {
    let mut parser = PacketParser::new(running);
    for &byte in data {
        parser.push(byte);
    }
    parser.finish()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Initialize,
    Parse {
        data: FieldValue,
        #[serde(with = "numeric")]
        running: f64,
    },
    Message(FieldValue),
    Handle(Message),
    /// The native host publishes activity on its own clock. Musical handling is
    /// identical; no DOM/timer presentation effects are requested here.
    HandleNative(Message),
    /// [`Command::HandleNative`] from one of several keyboards: its held
    /// keys are kept apart from another's same keys, and a pitch ends when
    /// the last of them lets go. Source 0 is `HandleNative`.
    HandleSource(Message, u32),
    Panic,
    /// A native panic that keeps the pedal: release and forget every held
    /// and pedalled note; the player's foot is still where it was.
    ReleaseNotes,
    /// Track a message's pedal and wheel without sounding it (a paused
    /// native input).
    Observe(Message),
    Reset,
    Select(FieldValue),
    Refresh,
    Connect,
    Disconnect,
    Attach,
    SetStatus(FieldValue),
    SetAccess(FieldValue),
    Read(StateField),
    ActivityExpired(FieldValue),
    PermissionGranted {
        generation: u64,
        button: FieldValue,
        access: FieldValue,
    },
    PermissionFailed {
        generation: u64,
        button: FieldValue,
        error: FieldValue,
    },
    PermissionFinished {
        generation: u64,
        button: FieldValue,
    },
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StateField {
    Input,
    Access,
    Sustain,
    Wheel,
    Running,
    Held,
    Pedalled,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Element {
    Status,
    Connect,
    Device,
    DeviceRow,
    Channel,
    Indicator,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BusMethod {
    Normalize,
    On,
    Off,
    KeyUp,
    Bend,
    Pedal,
    Control,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hook {
    Session,
    EnsureAudio,
    ClearTimer,
    SetTimer,
    StorageWrite,
    RequestAccess,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Collection {
    Held,
    Pedalled,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    StorageRead,
    Find(Element),
    CreateOption,
    NewChoice {
        id: FieldValue,
        name: FieldValue,
    },
    Get {
        object: FieldValue,
        key: FieldValue,
    },
    Set {
        object: FieldValue,
        key: String,
        value: FieldValue,
    },
    Capture {
        object: FieldValue,
        key: String,
    },
    CaptureHook(Hook),
    CaptureBus(BusMethod),
    Invoke {
        method: FieldValue,
        args: Vec<FieldValue>,
    },
    BindMessage {
        port: FieldValue,
        enabled: bool,
    },
    BindState {
        access: FieldValue,
        enabled: bool,
    },
    Close(FieldValue),
    Devices(FieldValue),
    Port {
        access: FieldValue,
        id: FieldValue,
    },
    IsMessageHandler(FieldValue),
    SetHeld {
        key: FieldValue,
        value: FieldValue,
    },
    DeleteHeld(FieldValue),
    AddPedalled(FieldValue),
    DeletePedalled(FieldValue),
    Clear(Collection),
    Bend {
        method: FieldValue,
        semitones: FieldValue,
        midis: Vec<FieldValue>,
        set: bool,
    },
    Release {
        token: u64,
        midi: FieldValue,
    },
    StartActivity {
        method: FieldValue,
        lamp: FieldValue,
        #[serde(with = "numeric")]
        milliseconds: f64,
    },
    ClearActivity {
        method: FieldValue,
        timer: FieldValue,
    },
    Request {
        request: FieldValue,
        generation: u64,
        button: FieldValue,
    },
    Listen {
        element: FieldValue,
        event: String,
        connect: bool,
    },
    Number(FieldValue),
    Add {
        left: FieldValue,
        right: FieldValue,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    None,
    Value(FieldValue),
    Thrown(FieldValue),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Value(FieldValue),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
    Disposed,
    Host(FieldValue),
    Exhausted,
}
type Result<T> = std::result::Result<T, Failure>;
fn n(v: f64) -> FieldValue {
    FieldValue::Number(v)
}
fn t(v: &str) -> FieldValue {
    FieldValue::text(v)
}
fn is(v: &FieldValue, s: &str) -> bool {
    matches!(v,FieldValue::Text(a) if a.iter().copied().eq(s.encode_utf16()))
}
fn or(a: FieldValue, b: FieldValue) -> FieldValue {
    if a.truthy() {
        a
    } else {
        b
    }
}
fn strict(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Reference(a), FieldValue::Reference(b)) => a.id == b.id,
        _ => a == b,
    }
}
fn same(a: &FieldValue, b: &FieldValue) -> bool {
    strict(a, b)
        || matches!((a,b),(FieldValue::Number(a),FieldValue::Number(b)) if a.is_nan()&&b.is_nan())
}
fn key(v: FieldValue) -> FieldValue {
    match v {
        FieldValue::Number(0.0) => n(0.0),
        v => v,
    }
}
impl NoteKey for FieldValue {
    fn same(&self, other: &Self) -> bool {
        same(self, other)
    }
    fn canonical(self) -> Self {
        key(self)
    }
}
/// A live-iterable ordered map in the shared held-note registry
/// ([`crate::held_notes`]), keyed and compared as a JavaScript `Map`.
#[derive(Default)]
struct Ordered(HeldNotes<FieldValue, FieldValue>);
impl Ordered {
    fn insert(&mut self, k: FieldValue, v: FieldValue) -> Result<()> {
        self.0.press(k, v).map_err(|_| Failure::Exhausted)?;
        Ok(())
    }
    fn remove(&mut self, k: &FieldValue) -> Option<FieldValue> {
        self.0.release(k)
    }
    fn after(&self, ticket: Ticket) -> Option<Entry<FieldValue, FieldValue>> {
        self.0.after(ticket).cloned()
    }
    fn values(&self) -> Vec<FieldValue> {
        self.0.values().cloned().collect()
    }
    fn entries(&self) -> impl Iterator<Item = &Entry<FieldValue, FieldValue>> {
        self.0.entries()
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}
/// Where the connection to the MIDI keyboard stands (rust-recording #8), as
/// the native side's own: one value in place of the `connecting` and `lost`
/// flags. The access and the open input stay the host's references beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Link {
    /// Not asking for permission, and no chosen keyboard is missing.
    #[default]
    Idle,
    /// Asking for MIDI permission; only the request of the current
    /// `generation` is answered.
    Requesting,
    /// The connected keyboard went away; it reconnects when it comes back.
    Lost,
}
struct State {
    input: FieldValue,
    access: FieldValue,
    chosen: FieldValue,
    activity: FieldValue,
    link: Link,
    /// The permission request's token: Connect and Disconnect move it on, so
    /// a late answer to an older request is ignored.
    generation: u64,
    running: f64,
    wheel: f64,
    /// The player's foot on the sustain pedal: input state, apart from the
    /// held and pedalled notes. Only a reset that forgets the pedal clears it.
    pedal: Pedal,
    held: Ordered,
    pedalled: Ordered,
    release_serial: u64,
    releasing: BTreeMap<u64, FieldValue>,
    disposed: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            input: FieldValue::Null,
            access: FieldValue::Null,
            chosen: FieldValue::Null,
            activity: FieldValue::Undefined,
            link: Link::Idle,
            generation: 0,
            running: 0.0,
            wheel: 0.0,
            pedal: Pedal::Up,
            held: Ordered::default(),
            pedalled: Ordered::default(),
            release_serial: 0,
            releasing: BTreeMap::new(),
            disposed: false,
        }
    }
}
#[derive(Clone, Default)]
pub struct MidiInput {
    state: Rc<RefCell<State>>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Cleanup {
    pub input: FieldValue,
    pub access: FieldValue,
    pub timer: FieldValue,
    pub midis: Vec<FieldValue>,
}
impl MidiInput {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state: self.state.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            complete: false,
        }
    }
    pub fn held(&self) -> Vec<(FieldValue, FieldValue)> {
        self.state
            .borrow()
            .held
            .entries()
            .map(|e| (e.key.clone(), e.value.clone()))
            .collect()
    }
    pub fn pedalled(&self) -> Vec<FieldValue> {
        self.state.borrow().pedalled.values()
    }
    pub fn wheel(&self) -> f64 {
        self.state.borrow().wheel
    }
    pub fn sustain(&self) -> bool {
        self.state.borrow().pedal.is_down()
    }
    pub fn pedal(&self) -> Pedal {
        self.state.borrow().pedal
    }
    pub fn references(&self) -> Vec<u32> {
        let s = self.state.borrow();
        let mut ids = vec![];
        for v in [&s.input, &s.access, &s.chosen, &s.activity]
            .into_iter()
            .chain(s.held.entries().flat_map(|e| [&e.key, &e.value]))
            .chain(s.pedalled.entries().map(|e| &e.value))
            .chain(s.releasing.values())
        {
            references(v, &mut ids);
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }
    pub fn dispose(&self) -> Cleanup {
        let mut s = self.state.borrow_mut();
        let mut midis = s.held.values();
        midis.extend(s.pedalled.values());
        midis.extend(s.releasing.values().cloned());
        let mut unique = vec![];
        for v in midis {
            if !unique.iter().any(|x| same(x, &v)) {
                unique.push(v);
            }
        }
        let cleanup = Cleanup {
            input: s.input.clone(),
            access: s.access.clone(),
            timer: s.activity.clone(),
            midis: unique,
        };
        s.disposed = true;
        s.link = Link::Idle;
        s.input = FieldValue::Null;
        s.access = FieldValue::Null;
        s.chosen = FieldValue::Null;
        s.activity = FieldValue::Undefined;
        s.held.clear();
        s.pedalled.clear();
        s.releasing.clear();
        s.pedal = Pedal::Up;
        cleanup
    }
}
fn references(value: &FieldValue, ids: &mut Vec<u32>) {
    match value {
        FieldValue::Reference(v) => ids.push(v.id),
        FieldValue::List(v) => {
            for x in v {
                references(x, ids)
            }
        }
        FieldValue::Object(v) => {
            for (_, x) in v {
                references(x, ids)
            }
        }
        _ => {}
    }
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Await {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for Await {
    type Output = Reply;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Reply> {
        if let Some(e) = self.effect.take() {
            self.mailbox.borrow_mut().effect = Some(e);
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
#[derive(Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Advance {
    Effect(Effect),
    Complete(Outcome),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    future: Pin<Box<dyn Future<Output = Result<Outcome>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(r) = reply {
            self.mailbox.borrow_mut().reply = Some(r);
        }
        let mut cx = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut cx) {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(v) => Advance::Complete(v),
                    Err(e) => Advance::Failed(e),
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
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
pub fn run<H: Host>(model: &MidiInput, command: Command, host: &mut H) -> Result<Outcome> {
    let mut op = model.start(command);
    let mut reply = None;
    loop {
        match op.advance(reply.take()) {
            Advance::Effect(e) => reply = Some(host.effect(e)),
            Advance::Complete(v) => return Ok(v),
            Advance::Failed(e) => return Err(e),
            Advance::Waiting => return Err(Failure::InvalidReply),
        }
    }
}
struct Worker {
    state: Rc<RefCell<State>>,
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    fn check(&self) -> Result<()> {
        if self.state.borrow().disposed {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> Result<Reply> {
        self.check()?;
        let reply = Await {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        self.check()?;
        match reply {
            Reply::Thrown(e) => Err(Failure::Host(e)),
            v => Ok(v),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue> {
        match self.ask(effect).await? {
            Reply::Value(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn unit(&self, effect: Effect) -> Result<()> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn get(&self, object: FieldValue, key: &str) -> Result<FieldValue> {
        self.value(Effect::Get {
            object,
            key: t(key),
        })
        .await
    }
    async fn set(&self, object: FieldValue, key: &str, value: FieldValue) -> Result<()> {
        self.unit(Effect::Set {
            object,
            key: key.into(),
            value,
        })
        .await
    }
    async fn capture(&self, object: FieldValue, key: &str) -> Result<FieldValue> {
        self.value(Effect::Capture {
            object,
            key: key.into(),
        })
        .await
    }
    async fn invoke(&self, method: FieldValue, args: Vec<FieldValue>) -> Result<FieldValue> {
        self.value(Effect::Invoke { method, args }).await
    }
    async fn numeric(&self, value: FieldValue) -> Result<f64> {
        if let FieldValue::Number(n) = value {
            return Ok(n);
        }
        match self.value(Effect::Number(value)).await? {
            FieldValue::Number(n) => Ok(n),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn add(&self, left: FieldValue, right: FieldValue) -> Result<FieldValue> {
        match (left, right) {
            (FieldValue::Text(mut a), FieldValue::Text(b)) => {
                a.extend(b);
                Ok(FieldValue::Text(a))
            }
            (left, right) => self.value(Effect::Add { left, right }).await,
        }
    }
    fn input(&self) -> FieldValue {
        self.state.borrow().input.clone()
    }
    fn access(&self) -> FieldValue {
        self.state.borrow().access.clone()
    }
    async fn bus(&self, method: BusMethod, args: FieldValue) -> Result<()> {
        let method = self.value(Effect::CaptureBus(method)).await?;
        self.invoke(method, vec![args]).await?;
        Ok(())
    }
    async fn release(&self, midi: FieldValue) -> Result<()> {
        let token = {
            let mut s = self.state.borrow_mut();
            s.release_serial = s.release_serial.checked_add(1).ok_or(Failure::Exhausted)?;
            let token = s.release_serial;
            s.releasing.insert(token, midi.clone());
            token
        };
        let result = self.unit(Effect::Release { token, midi }).await;
        self.state.borrow_mut().releasing.remove(&token);
        result
    }
    async fn clear(&self, which: Collection) -> Result<()> {
        match which {
            Collection::Held => self.state.borrow_mut().held.clear(),
            Collection::Pedalled => self.state.borrow_mut().pedalled.clear(),
        };
        self.unit(Effect::Clear(which)).await
    }
    /// Release every held and pedalled note, then forget them; with
    /// [`Forget::NotesAndPedal`] (the browser's panic: CC120/123, a lost
    /// device) the pedal is forgotten too.
    async fn panic(&self, forget: Forget) -> Result<()> {
        let mut cursor = Ticket::default();
        loop {
            let entry = self.state.borrow().held.after(cursor);
            let Some(e) = entry else {
                break;
            };
            cursor = e.ticket;
            self.release(e.value).await?;
        }
        cursor = Ticket::default();
        loop {
            let entry = self.state.borrow().pedalled.after(cursor);
            let Some(e) = entry else {
                break;
            };
            cursor = e.ticket;
            self.release(e.value).await?;
        }
        self.clear(Collection::Held).await?;
        self.clear(Collection::Pedalled).await?;
        if forget == Forget::NotesAndPedal {
            self.state.borrow_mut().pedal = Pedal::Up;
        }
        Ok(())
    }
    /// Track what a message says about the pedal and the wheel while nothing
    /// may sound (a paused input): no note starts or ends, no effect runs.
    fn observe(
        &self,
        Message {
            status,
            data1,
            data2,
        }: Message,
    ) {
        let st = int32(status) & 240;
        let mut s = self.state.borrow_mut();
        if st == 224 {
            s.wheel = bend_semitones(data1, data2);
        } else if st == 176 && data1 == 64.0 {
            s.pedal = Pedal::from_cc(data2);
        } else if st == 176 && data1 == 121.0 {
            s.wheel = 0.0;
            s.pedal = Pedal::Up;
        }
    }
    async fn status(&self, text: FieldValue) -> Result<()> {
        let el = self.value(Effect::Find(Element::Status)).await?;
        self.set(el, "textContent", text.clone()).await?;
        let call = self.value(Effect::CaptureHook(Hook::Session)).await?;
        let input = self.input();
        let device = if input.truthy() {
            or(self.get(input, "name").await?, t("MIDI keyboard"))
        } else {
            FieldValue::Null
        };
        self.invoke(call, vec![object([("status", text), ("device", device)])])
            .await?;
        Ok(())
    }
    async fn select(&self, id: FieldValue) -> Result<()> {
        let input = self.input();
        if input.truthy() {
            self.unit(Effect::BindMessage {
                port: input,
                enabled: false,
            })
            .await?;
        }
        self.panic(Forget::NotesAndPedal).await?;
        {
            let mut s = self.state.borrow_mut();
            s.wheel = 0.0;
            s.running = 0.0;
        }
        let input = or(
            self.value(Effect::Port {
                access: self.access(),
                id,
            })
            .await?,
            FieldValue::Null,
        );
        self.state.borrow_mut().input = input;
        let input = self.input();
        if input.truthy() && is(&self.get(input, "state").await?, "disconnected") {
            self.state.borrow_mut().input = FieldValue::Null;
        }
        let input = self.input();
        if input.truthy() {
            self.unit(Effect::BindMessage {
                port: input,
                enabled: true,
            })
            .await?;
            {
                let mut s = self.state.borrow_mut();
                if s.link == Link::Lost {
                    s.link = Link::Idle;
                }
            }
            let id = self.get(self.input(), "id").await?;
            let name = or(self.get(self.input(), "name").await?, t(""));
            // Host storage may retain/mutate this exact object; keep it as an
            // opaque reference rather than a detached native copy.
            let chosen = self.value(Effect::NewChoice { id, name }).await?;
            self.state.borrow_mut().chosen = chosen;
            let call = self.value(Effect::CaptureHook(Hook::StorageWrite)).await?;
            let chosen = self.state.borrow().chosen.clone();
            self.invoke(call, vec![t("midiDevice"), chosen]).await?;
        }
        let input = self.input();
        let text = if input.truthy() {
            let name = or(self.get(input, "name").await?, t("MIDI keyboard"));
            self.add(t("Connected · "), name).await?
        } else {
            t("No keyboard connected. Plug one in to continue.")
        };
        self.status(text).await
    }
    async fn refresh(&self) -> Result<()> {
        let raw = self.value(Effect::Devices(self.access())).await?;
        let FieldValue::List(raw) = raw else {
            return Err(Failure::InvalidReply);
        };
        let mut devices = vec![];
        for port in raw {
            if !is(&self.get(port.clone(), "state").await?, "disconnected") {
                devices.push(port);
            }
        }
        let list = self.value(Effect::Find(Element::Device)).await?;
        let call = self.capture(list.clone(), "replaceChildren").await?;
        self.invoke(call, vec![]).await?;
        for port in &devices {
            let option = self.value(Effect::CreateOption).await?;
            let id = self.get(port.clone(), "id").await?;
            self.set(option.clone(), "value", id).await?;
            let name = or(self.get(port.clone(), "name").await?, t("MIDI keyboard"));
            self.set(option.clone(), "textContent", name).await?;
            let call = self.capture(list.clone(), "appendChild").await?;
            self.invoke(call, vec![option]).await?;
        }
        let input = self.input();
        if input.truthy() && !devices.iter().any(|p| strict(p, &input)) {
            self.state.borrow_mut().link = Link::Lost;
        }
        let want = self.state.borrow().chosen.clone();
        let mut found = None;
        if want.truthy() {
            for port in &devices {
                let id = self.get(port.clone(), "id").await?;
                let want_id = self.get(want.clone(), "id").await?;
                if strict(&id, &want_id) {
                    found = Some(port.clone());
                    break;
                }
            }
            if found.is_none() {
                for port in &devices {
                    if self.get(want.clone(), "name").await?.truthy() {
                        let name = self.get(port.clone(), "name").await?;
                        let want_name = self.get(want.clone(), "name").await?;
                        if strict(&name, &want_name) {
                            found = Some(port.clone());
                            break;
                        }
                    }
                }
            }
        }
        let next = found.unwrap_or_else(|| {
            if self.state.borrow().link == Link::Lost {
                FieldValue::Null
            } else {
                devices.first().cloned().unwrap_or(FieldValue::Null)
            }
        });
        let id = if next.truthy() {
            self.get(next.clone(), "id").await?
        } else {
            t("")
        };
        self.set(list, "value", id).await?;
        let row = self.value(Effect::Find(Element::DeviceRow)).await?;
        self.set(row, "hidden", FieldValue::Bool(devices.is_empty()))
            .await?;
        let changed = !strict(&self.input(), &next);
        let handler_changed = if !changed && next.truthy() {
            !self
                .value(Effect::IsMessageHandler(next.clone()))
                .await?
                .truthy()
        } else {
            false
        };
        if changed || handler_changed {
            let id = if next.truthy() {
                self.get(next.clone(), "id").await?
            } else {
                t("")
            };
            self.select(id).await?;
        }
        if !next.truthy() && self.state.borrow().link == Link::Lost {
            let chosen = self.state.borrow().chosen.clone();
            let name = if chosen.truthy() {
                self.get(chosen, "name").await?
            } else {
                chosen
            };
            let text = self
                .add(
                    or(name, t("Your keyboard")),
                    t(" disconnected. Plug it back in, or choose another keyboard."),
                )
                .await?;
            self.status(text).await?;
        }
        Ok(())
    }
    async fn apply_wheel(&self, semitones: f64) -> Result<()> {
        self.state.borrow_mut().wheel = semitones;
        let method = self.value(Effect::CaptureBus(BusMethod::Bend)).await?;
        let mut midis = self.state.borrow().held.values();
        midis.extend(self.state.borrow().pedalled.values());
        self.unit(Effect::Bend {
            method,
            semitones: n(semitones),
            midis,
            set: true,
        })
        .await
    }
    async fn handle(
        &self,
        Message {
            status,
            data1,
            data2: mut d2,
        }: Message,
        presentation: bool,
        source: u32,
    ) -> Result<()> {
        // A key is this keyboard's own: `source_key` splits it again.
        let held_key = n(f64::from(source) * KEYS_PER_SOURCE + data1);
        if presentation {
            let lamp = self.value(Effect::Find(Element::Indicator)).await?;
            let class = self.get(lamp.clone(), "classList").await?;
            let call = self.capture(class, "add").await?;
            self.invoke(call, vec![t("on")]).await?;
            let call = self.value(Effect::CaptureHook(Hook::ClearTimer)).await?;
            let timer = self.state.borrow().activity.clone();
            self.unit(Effect::ClearActivity {
                method: call,
                timer,
            })
            .await?;
            let method = self.value(Effect::CaptureHook(Hook::SetTimer)).await?;
            let timer = self
                .value(Effect::StartActivity {
                    method,
                    lamp,
                    milliseconds: ACTIVITY_MS,
                })
                .await?;
            self.state.borrow_mut().activity = timer;
        }
        let st = int32(status) & 240;
        if st == 144 && d2 > 0.0 {
            let call = self.value(Effect::CaptureHook(Hook::EnsureAudio)).await?;
            self.invoke(call, vec![]).await?;
            let method = self.value(Effect::CaptureBus(BusMethod::Normalize)).await?;
            let note = self
                .invoke(
                    method,
                    vec![object([
                        ("source", t("midi")),
                        ("note", n(data1)),
                        ("velocity", n(d2)),
                    ])],
                )
                .await?;
            let midi = self.get(note.clone(), "midi").await?;
            self.state
                .borrow_mut()
                .held
                .insert(held_key.clone(), midi.clone())?;
            self.unit(Effect::SetHeld {
                key: key(held_key),
                value: midi,
            })
            .await?;
            let midi = self.get(note.clone(), "midi").await?;
            self.state.borrow_mut().pedalled.remove(&midi);
            self.unit(Effect::DeletePedalled(midi)).await?;
            let method = self.value(Effect::CaptureBus(BusMethod::On)).await?;
            self.invoke(method, vec![note.clone()]).await?;
            if self.state.borrow().wheel != 0.0 && !self.state.borrow().wheel.is_nan() {
                let method = self.value(Effect::CaptureBus(BusMethod::Bend)).await?;
                let wheel = self.state.borrow().wheel;
                let midi = self.get(note, "midi").await?;
                self.unit(Effect::Bend {
                    method,
                    semitones: n(wheel),
                    midis: vec![midi],
                    set: false,
                })
                .await?;
            }
        } else if st == 128 || (st == 144 && d2 == 0.0) {
            let was = self.state.borrow_mut().held.remove(&held_key);
            self.unit(Effect::DeleteHeld(held_key)).await?;
            let Some(was) = was else {
                // The key is not held: a reset forgot it (an instrument or
                // track change released its note already). Releasing the raw
                // key number instead would end whatever other note sounds at
                // that pitch, so a key-up the model does not know ends nothing.
                return Ok(());
            };
            let target = if matches!(was, FieldValue::Undefined) {
                n(data1)
            } else {
                was
            };
            if self.state.borrow().pedal.is_down() {
                let target = key(target);
                self.state
                    .borrow_mut()
                    .pedalled
                    .insert(target.clone(), target.clone())?;
                self.unit(Effect::AddPedalled(target.clone())).await?;
                self.bus(
                    BusMethod::KeyUp,
                    object([("source", t("midi")), ("midi", target)]),
                )
                .await?;
            } else if !self.state.borrow().held.values().iter().any(|v| same(v, &target)) {
                // Two keys can snap to one pitch (In key): the last one up ends it.
                self.release(target).await?;
            }
        } else if st == 224 {
            self.apply_wheel(bend_semitones(data1, d2)).await?;
        } else if st == 176 && (data1 == 120.0 || data1 == 123.0) {
            self.panic(Forget::NotesAndPedal).await?;
        } else if st == 176 && (data1 == 64.0 || data1 == 121.0) {
            if data1 == 121.0 {
                let wheel = self.state.borrow().wheel;
                if wheel != 0.0 && !wheel.is_nan() {
                    self.apply_wheel(0.0).await?;
                }
                if !self.state.borrow().pedal.is_down() {
                    return Ok(());
                }
                d2 = 0.0;
            }
            self.state.borrow_mut().pedal = Pedal::from_cc(d2);
            self.bus(
                BusMethod::Pedal,
                object([("source", t("midi")), ("value", n(d2))]),
            )
            .await?;
            if !self.state.borrow().pedal.is_down() {
                let mut cursor = Ticket::default();
                loop {
                    let entry = self.state.borrow().pedalled.after(cursor);
                    let Some(e) = entry else {
                        break;
                    };
                    cursor = e.ticket;
                    if !self
                        .state
                        .borrow()
                        .held
                        .values()
                        .iter()
                        .any(|v| same(v, &e.value))
                    {
                        self.release(e.value).await?;
                    }
                }
                self.clear(Collection::Pedalled).await?;
            }
        } else if st == 176 || st == 192 {
            self.bus(
                BusMethod::Control,
                object([
                    ("source", t("midi")),
                    ("type", t(if st == 192 { "program" } else { "cc" })),
                    ("number", n(data1)),
                    ("value", n(d2)),
                    ("channel", n(f64::from(int32(status) & 15))),
                ]),
            )
            .await?;
        }
        Ok(())
    }
    async fn parse(&self, data: FieldValue, running: f64) -> Result<(Vec<Message>, f64)> {
        let mut parser = PacketParser::new(running);
        let mut index = 0usize;
        loop {
            let length = self.get(data.clone(), "length").await?;
            let length = self.numeric(length).await?;
            if length.is_nan() || index as f64 >= length {
                break;
            }
            let value = self
                .value(Effect::Get {
                    object: data.clone(),
                    key: n(index as f64),
                })
                .await?;
            parser.push(self.numeric(value).await?);
            index = index.checked_add(1).ok_or(Failure::Exhausted)?;
        }
        Ok(parser.finish())
    }
    async fn execute(&self, command: Command) -> Result<Outcome> {
        self.check()?;
        match command {
            Command::Initialize => {
                let chosen = self.value(Effect::StorageRead).await?;
                self.state.borrow_mut().chosen = chosen;
            }
            Command::Parse { data, running } => {
                let (messages, running) = self.parse(data, running).await?;
                return Ok(Outcome::Value(parsed(messages, running)));
            }
            Command::Message(event) => {
                let data = self.get(event, "data").await?;
                let running = self.state.borrow().running;
                let (messages, running) = self.parse(data, running).await?;
                self.state.borrow_mut().running = running;
                let channel = self.value(Effect::Find(Element::Channel)).await?;
                for m in messages {
                    if channel.truthy() {
                        let value = self.get(channel.clone(), "value").await?;
                        if !is(&value, "all") {
                            let value = self.get(channel.clone(), "value").await?;
                            if f64::from(int32(m.status) & 15) != self.numeric(value).await? {
                                continue;
                            }
                        }
                    }
                    self.handle(m, true, 0).await?;
                }
            }
            Command::Handle(m) => self.handle(m, true, 0).await?,
            Command::HandleNative(m) => self.handle(m, false, 0).await?,
            Command::HandleSource(m, source) => self.handle(m, false, source).await?,
            Command::Panic => self.panic(Forget::NotesAndPedal).await?,
            Command::ReleaseNotes => self.panic(Forget::Notes).await?,
            Command::Observe(m) => self.observe(m),
            Command::Reset => {
                self.clear(Collection::Held).await?;
                self.clear(Collection::Pedalled).await?;
            }
            Command::SetStatus(text) => self.status(text).await?,
            Command::Select(id) => self.select(id).await?,
            Command::Refresh => self.refresh().await?,
            Command::SetAccess(access) => self.state.borrow_mut().access = access,
            Command::Read(field) => {
                let s = self.state.borrow();
                return Ok(Outcome::Value(match field {
                    StateField::Input => s.input.clone(),
                    StateField::Access => s.access.clone(),
                    StateField::Sustain => FieldValue::Bool(s.pedal.is_down()),
                    StateField::Wheel => n(s.wheel),
                    StateField::Running => n(s.running),
                    StateField::Held => FieldValue::List(
                        s.held
                            .entries()
                            .map(|e| FieldValue::List(vec![e.key.clone(), e.value.clone()]))
                            .collect(),
                    ),
                    StateField::Pedalled => FieldValue::List(s.pedalled.values()),
                }));
            }
            Command::Connect => {
                let request = self.value(Effect::CaptureHook(Hook::RequestAccess)).await?;
                if self.state.borrow().link == Link::Requesting || !request.truthy() {
                    return Ok(Outcome::None);
                }
                let button = self.value(Effect::Find(Element::Connect)).await?;
                if self.access().truthy() {
                    self.refresh().await?;
                    return Ok(Outcome::None);
                }
                let generation = {
                    let mut s = self.state.borrow_mut();
                    s.generation = s.generation.checked_add(1).ok_or(Failure::Exhausted)?;
                    s.link = Link::Requesting;
                    s.generation
                };
                self.set(button.clone(), "disabled", FieldValue::Bool(true))
                    .await?;
                self.status(t("Waiting for MIDI permission…")).await?;
                self.unit(Effect::Request {
                    request,
                    generation,
                    button,
                })
                .await?;
            }
            Command::PermissionGranted {
                generation,
                button,
                access,
            } => {
                if generation != self.state.borrow().generation {
                    return Ok(Outcome::None);
                }
                self.state.borrow_mut().access = access.clone();
                self.unit(Effect::BindState {
                    access,
                    enabled: true,
                })
                .await?;
                self.set(button, "textContent", t("Refresh devices"))
                    .await?;
                self.refresh().await?;
            }
            Command::PermissionFailed {
                generation,
                button,
                error,
            } => {
                if generation != self.state.borrow().generation {
                    return Ok(Outcome::None);
                }
                let name = self.get(error, "name").await?;
                self.status(t(if is(&name,"NotAllowedError"){"MIDI permission was denied. Allow MIDI in your browser’s site settings, then try again."}else{"Could not connect to MIDI. Check your keyboard and try again."})).await?;
                self.set(button, "textContent", t("Try MIDI again")).await?;
            }
            Command::PermissionFinished { generation, button } => {
                if generation == self.state.borrow().generation {
                    let mut s = self.state.borrow_mut();
                    if s.link == Link::Requesting {
                        s.link = Link::Idle;
                    }
                    drop(s);
                    self.set(button, "disabled", FieldValue::Bool(false))
                        .await?;
                }
            }
            Command::Disconnect => {
                {
                    let mut s = self.state.borrow_mut();
                    s.generation = s.generation.checked_add(1).ok_or(Failure::Exhausted)?;
                    s.link = Link::Idle;
                }
                let input = self.input();
                if input.truthy() {
                    self.unit(Effect::BindMessage {
                        port: input,
                        enabled: false,
                    })
                    .await?;
                    self.unit(Effect::Close(self.input())).await?;
                }
                self.panic(Forget::NotesAndPedal).await?;
                {
                    let mut s = self.state.borrow_mut();
                    s.input = FieldValue::Null;
                }
                let access = self.access();
                if access.truthy() {
                    self.unit(Effect::BindState {
                        access,
                        enabled: false,
                    })
                    .await?;
                }
                self.state.borrow_mut().access = FieldValue::Null;
                self.status(t("MIDI disconnected")).await?;
                let button = self.value(Effect::Find(Element::Connect)).await?;
                self.set(button.clone(), "textContent", t("Connect MIDI keyboard"))
                    .await?;
                let request = self.value(Effect::CaptureHook(Hook::RequestAccess)).await?;
                self.set(button, "disabled", FieldValue::Bool(!request.truthy()))
                    .await?;
                let row = self.value(Effect::Find(Element::DeviceRow)).await?;
                self.set(row, "hidden", FieldValue::Bool(true)).await?;
            }
            Command::Attach => {
                let button = self.value(Effect::Find(Element::Connect)).await?;
                self.unit(Effect::Listen {
                    element: button.clone(),
                    event: "click".into(),
                    connect: true,
                })
                .await?;
                let device = self.value(Effect::Find(Element::Device)).await?;
                self.unit(Effect::Listen {
                    element: device,
                    event: "change".into(),
                    connect: false,
                })
                .await?;
                let request = self.value(Effect::CaptureHook(Hook::RequestAccess)).await?;
                if !request.truthy() {
                    self.set(button, "disabled", FieldValue::Bool(true)).await?;
                    self.status(t("MIDI is unavailable in this browser. Try a browser with Web MIDI support, or use the onscreen keys.")).await?;
                }
            }
            Command::ActivityExpired(lamp) => {
                let class = self.get(lamp, "classList").await?;
                let call = self.capture(class, "remove").await?;
                self.invoke(call, vec![t("on")]).await?;
            }
        }
        Ok(Outcome::None)
    }
}
fn object<const N: usize>(fields: [(&str, FieldValue); N]) -> FieldValue {
    FieldValue::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn parsed(messages: Vec<Message>, running: f64) -> FieldValue {
    object([
        (
            "messages",
            FieldValue::List(
                messages
                    .into_iter()
                    .map(|m| FieldValue::List(vec![n(m.status), n(m.data1), n(m.data2)]))
                    .collect(),
            ),
        ),
        ("running", n(running)),
    ])
}

// JSON/opaque-reference encoding is confined to this WASM boundary.
#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
    owner: u32,
}
#[derive(Default)]
struct Registry {
    next: u32,
    states: BTreeMap<u32, MidiInput>,
    buffers: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next = self
            .next
            .checked_add(1)
            .expect("MIDI handle space exhausted");
        self.next
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Input {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_midi_input_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_midi_input_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.states.insert(id, MidiInput::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(state) = r.states.remove(&id) {
            state.dispose();
        }
        r.buffers.retain(|_, buffer| buffer.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_midi_input_request(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if !r.states.contains_key(&owner) {
            return 0;
        }
        let id = r.id();
        r.buffers.insert(
            id,
            Buffer {
                owner,
                ..Buffer::default()
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(buffer) = r.buffers.get_mut(&id) else {
            return 0;
        };
        buffer.input.resize(len as usize, 0);
        buffer.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut buffer) = r.buffers.remove(&id) else {
            return 0;
        };
        let Ok(input) = serde_json::from_slice::<Input>(&buffer.input) else {
            r.buffers.insert(id, buffer);
            return 0;
        };
        if let Some(command) = input.command {
            let Some(state) = r.states.get(&buffer.owner) else {
                return 0;
            };
            buffer.operation = Some(state.start(command));
        }
        let Some(operation) = buffer.operation.as_mut() else {
            r.buffers.insert(id, buffer);
            return 0;
        };
        let result = operation.advance(input.reply);
        buffer.output = serde_json::to_vec(&result).expect("MIDI input wire values serialize");
        r.buffers.insert(id, buffer);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |v| v.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |v| v.output.len()))
}
#[no_mangle]
pub extern "C" fn note_midi_input_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_midi_input_roots(id: u32, buffer: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(state) = r.states.get(&id) else {
            return 0;
        };
        let roots = state.references();
        let Some(buffer) = r.buffers.get_mut(&buffer) else {
            return 0;
        };
        buffer.output = serde_json::to_vec(&roots).expect("reference identifiers serialize");
        1
    })
}
#[no_mangle]
pub extern "C" fn note_midi_input_live_states() -> usize {
    REGISTRY.with(|r| r.borrow().states.len())
}
#[no_mangle]
pub extern "C" fn note_midi_input_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[no_mangle]
pub extern "C" fn note_midi_input_bend(lsb: f64, msb: f64) -> f64 {
    bend_semitones(lsb, msb)
}
#[no_mangle]
pub extern "C" fn note_midi_input_cleanup(id: u32, buffer: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(state) = r.states.get(&id) else {
            return 0;
        };
        let cleanup = state.dispose();
        let Some(buffer) = r.buffers.get_mut(&buffer) else {
            return 0;
        };
        buffer.output = serde_json::to_vec(&cleanup).expect("MIDI cleanup values serialize");
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    fn reference(id: u32) -> FieldValue {
        FieldValue::Reference(HostReference { id, truthy: true })
    }
    fn text(value: &FieldValue) -> String {
        match value {
            FieldValue::Text(v) => String::from_utf16_lossy(v),
            _ => panic!("expected native text"),
        }
    }
    fn number(value: &FieldValue) -> f64 {
        match value {
            FieldValue::Number(v) => *v,
            _ => panic!("expected native number"),
        }
    }
    fn property(value: &FieldValue, name: &str) -> FieldValue {
        match value {
            FieldValue::Object(v) => v
                .iter()
                .find(|(k, _)| k == name)
                .map_or(FieldValue::Undefined, |(_, v)| v.clone()),
            _ => FieldValue::Undefined,
        }
    }
    struct NativeHost {
        model: MidiInput,
        objects: BTreeMap<u32, Vec<(String, FieldValue)>>,
        next: u32,
        ports: Vec<FieldValue>,
        calls: Vec<(String, FieldValue)>,
        requests: Vec<(u64, FieldValue)>,
        timer: u32,
        add_on_release: bool,
        throw_on: bool,
    }
    impl NativeHost {
        fn new(model: MidiInput) -> Self {
            let mut objects = BTreeMap::new();
            for id in 1..=6 {
                objects.insert(id, vec![]);
            }
            Self {
                model,
                objects,
                next: 20,
                ports: vec![],
                calls: vec![],
                requests: vec![],
                timer: 0,
                add_on_release: false,
                throw_on: false,
            }
        }
        fn object(&mut self, fields: Vec<(String, FieldValue)>) -> FieldValue {
            self.next += 1;
            self.objects.insert(self.next, fields);
            reference(self.next)
        }
        fn port(&mut self, id: &str, name: &str) -> FieldValue {
            self.object(vec![
                ("id".into(), t(id)),
                ("name".into(), t(name)),
                ("state".into(), t("connected")),
            ])
        }
        fn get(&self, object: &FieldValue, key: &FieldValue) -> FieldValue {
            if let FieldValue::Reference(r) = object {
                return property(
                    &FieldValue::Object(self.objects.get(&r.id).cloned().unwrap_or_default()),
                    &text(key),
                );
            }
            if let FieldValue::List(v) = object {
                if is(key, "length") {
                    return n(v.len() as f64);
                }
                if let FieldValue::Number(i) = key {
                    return v.get(*i as usize).cloned().unwrap_or(FieldValue::Undefined);
                }
            }
            property(object, &text(key))
        }
        fn set(&mut self, object: &FieldValue, key: &str, value: FieldValue) {
            let FieldValue::Reference(r) = object else {
                panic!("native object required")
            };
            let fields = self.objects.get_mut(&r.id).unwrap();
            if let Some((_, old)) = fields.iter_mut().find(|(k, _)| k == key) {
                *old = value;
            } else {
                fields.push((key.into(), value));
            }
        }
        fn execute(&mut self, command: Command) -> Outcome {
            let model = self.model.clone();
            run(&model, command, self).unwrap()
        }
        fn handle(&mut self, status: f64, data1: f64, data2: f64) {
            self.execute(Command::Handle(Message {
                status,
                data1,
                data2,
            }));
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, e: Effect) -> Reply {
            match e {
                Effect::StorageRead => Reply::Value(FieldValue::Null),
                Effect::Find(el) => Reply::Value(reference(el as u32 + 1)),
                Effect::CreateOption => Reply::Value(self.object(vec![])),
                Effect::NewChoice { id, name } => {
                    Reply::Value(self.object(vec![("id".into(), id), ("name".into(), name)]))
                }
                Effect::Get { object, key } => Reply::Value(self.get(&object, &key)),
                Effect::Set { object, key, value } => {
                    self.set(&object, &key, value);
                    Reply::None
                }
                Effect::Capture { key, .. } => Reply::Value(t(&key)),
                Effect::CaptureHook(hook) => Reply::Value(t(match hook {
                    Hook::RequestAccess => "request",
                    Hook::Session => "session",
                    Hook::EnsureAudio => "ensure",
                    Hook::ClearTimer => "clear",
                    Hook::SetTimer => "timer",
                    Hook::StorageWrite => "store",
                })),
                Effect::CaptureBus(method) => Reply::Value(t(match method {
                    BusMethod::Normalize => "normalize",
                    BusMethod::On => "on",
                    BusMethod::Off => "off",
                    BusMethod::KeyUp => "keyUp",
                    BusMethod::Bend => "bend",
                    BusMethod::Pedal => "pedal",
                    BusMethod::Control => "control",
                })),
                Effect::Invoke { method, args } => {
                    let name = text(&method);
                    let arg = args.first().cloned().unwrap_or(FieldValue::Undefined);
                    self.calls.push((name.clone(), arg.clone()));
                    if name == "on" && self.throw_on {
                        return Reply::Thrown(t("destination failed"));
                    }
                    if name == "normalize" {
                        return Reply::Value(object([
                            ("midi", property(&arg, "note")),
                            ("velocity", property(&arg, "velocity")),
                        ]));
                    }
                    Reply::Value(FieldValue::Undefined)
                }
                Effect::BindMessage { port, enabled } => {
                    self.set(&port, "handler", FieldValue::Bool(enabled));
                    Reply::None
                }
                Effect::BindState { access, enabled } => {
                    self.calls.push((
                        "bind-state".into(),
                        object([("access", access), ("enabled", FieldValue::Bool(enabled))]),
                    ));
                    Reply::None
                }
                Effect::Close(port) => {
                    self.calls.push(("close".into(), port));
                    Reply::None
                }
                Effect::Devices(_) => Reply::Value(FieldValue::List(self.ports.clone())),
                Effect::Port { id, .. } => Reply::Value(
                    self.ports
                        .iter()
                        .find(|p| strict(&self.get(p, &t("id")), &id))
                        .cloned()
                        .unwrap_or(FieldValue::Undefined),
                ),
                Effect::IsMessageHandler(port) => Reply::Value(self.get(&port, &t("handler"))),
                Effect::Release { midi, .. } => {
                    self.calls.push(("off".into(), midi));
                    if self.add_on_release {
                        self.add_on_release = false;
                        self.handle(144.0, 72.0, 100.0);
                    }
                    Reply::None
                }
                Effect::Bend {
                    semitones,
                    midis,
                    set,
                    ..
                } => {
                    self.calls.push((
                        "bend".into(),
                        object([
                            ("semitones", semitones),
                            ("midis", FieldValue::List(midis)),
                            ("set", FieldValue::Bool(set)),
                        ]),
                    ));
                    Reply::None
                }
                Effect::StartActivity { milliseconds, .. } => {
                    assert_eq!(milliseconds, 120.0);
                    self.timer += 1;
                    Reply::Value(n(f64::from(self.timer)))
                }
                Effect::Request {
                    generation, button, ..
                } => {
                    self.requests.push((generation, button));
                    Reply::None
                }
                Effect::Number(value) => Reply::Value(n(match value {
                    FieldValue::Undefined => f64::NAN,
                    FieldValue::Null => 0.0,
                    FieldValue::Text(v) => String::from_utf16_lossy(&v).parse().unwrap_or(f64::NAN),
                    FieldValue::Number(n) => n,
                    _ => panic!("unexpected native conversion"),
                })),
                Effect::Add { left, right } => Reply::Value(t(&(text(&left) + &text(&right)))),
                _ => Reply::None,
            }
        }
    }
    #[test]
    fn packet_parser_preserves_realtime_running_status_and_discards_partial_packets() {
        let (messages, status) = parse_packet(
            &[
                144.0, 60.0, 248.0, 100.0, 64.0, 90.0, 240.0, 1.0, 2.0, 247.0, 65.0, 80.0,
            ],
            0.0,
        );
        assert_eq!(
            messages,
            vec![
                Message {
                    status: 144.0,
                    data1: 60.0,
                    data2: 100.0
                },
                Message {
                    status: 144.0,
                    data1: 64.0,
                    data2: 90.0
                }
            ]
        );
        assert_eq!(status, 0.0);
        let (messages, status) = parse_packet(&[194.0, 3.0, 4.0, 208.0, 50.0], 0.0);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].data2, 0.0);
        assert_eq!(status, 208.0);
        let (messages, status) = parse_packet(&[144.0, 60.0], 0.0);
        assert!(messages.is_empty());
        assert_eq!(status, 144.0);
        assert!(parse_packet(&[100.0], status).0.is_empty());
    }
    #[test]
    fn wheel_has_asymmetric_denominators_and_byte_masking() {
        assert_eq!(bend_semitones(0.0, 0.0), -2.0);
        assert_eq!(bend_semitones(0.0, 64.0), 0.0);
        assert_eq!(bend_semitones(127.0, 127.0), 2.0);
        assert_eq!(bend_semitones(0.0, 32.0), -1.0);
        assert_eq!(bend_semitones(128.0, 192.0), 0.0);
    }
    #[test]
    fn native_note_pedal_reset_and_disconnect_preserve_distinct_state_contracts() {
        let model = MidiInput::new();
        let mut host = NativeHost::new(model.clone());
        host.execute(Command::Initialize);
        host.handle(224.0, 127.0, 127.0);
        host.handle(144.0, 60.0, 100.0);
        assert_eq!(model.held(), vec![(n(60.0), n(60.0))]);
        assert_eq!(host.calls.last().unwrap().0, "bend");
        host.handle(176.0, 64.0, 127.0);
        host.handle(128.0, 60.0, 0.0);
        assert!(model.held().is_empty());
        assert_eq!(model.pedalled(), vec![n(60.0)]);
        assert_eq!(host.calls.last().unwrap().0, "keyUp");
        host.execute(Command::Reset);
        assert!(model.pedalled().is_empty());
        assert!(model.sustain());
        assert_eq!(model.wheel(), 2.0);
        host.execute(Command::Disconnect);
        assert!(!model.sustain());
        assert_eq!(model.wheel(), 2.0);
        host.execute(Command::SetAccess(reference(99)));
        host.execute(Command::Select(t("")));
        assert_eq!(model.wheel(), 0.0);
    }
    #[test]
    fn a_key_up_after_a_reset_never_releases_another_note_at_its_raw_pitch() {
        // An instrument change resets the model while key 61 is still down.
        let model = MidiInput::new();
        let mut host = NativeHost::new(model.clone());
        host.execute(Command::Initialize);
        host.handle(144.0, 61.0, 100.0);
        host.execute(Command::Reset);
        // Another source holds pitch 61 now; the old key's up must not end it.
        host.calls.clear();
        host.handle(128.0, 61.0, 0.0);
        assert!(
            !host
                .calls
                .iter()
                .any(|(name, _)| name == "off" || name == "keyUp"),
            "{:?}",
            host.calls
        );
        // Under the pedal it is not adopted as a pedalled note either.
        host.handle(176.0, 64.0, 127.0);
        host.handle(144.0, 62.0, 100.0);
        host.execute(Command::Reset);
        host.handle(128.0, 62.0, 0.0);
        assert!(model.pedalled().is_empty());
        // A key the model holds still releases as before.
        host.handle(176.0, 64.0, 0.0);
        host.handle(144.0, 64.0, 100.0);
        host.calls.clear();
        host.handle(128.0, 64.0, 0.0);
        assert!(host
            .calls
            .iter()
            .any(|(name, midi)| name == "off" && *midi == n(64.0)));
    }
    #[test]
    fn native_hotplug_waits_for_chosen_identity_and_reconnects_by_name() {
        let model = MidiInput::new();
        let mut host = NativeHost::new(model.clone());
        host.execute(Command::Initialize);
        host.execute(Command::SetAccess(reference(99)));
        let a = host.port("a", "Keys A");
        let b = host.port("b", "Keys B");
        host.ports = vec![a.clone(), b.clone()];
        host.execute(Command::Refresh);
        assert_eq!(
            host.execute(Command::Read(StateField::Input)),
            Outcome::Value(a.clone())
        );
        host.handle(144.0, 60.0, 100.0);
        host.set(&a, "state", t("disconnected"));
        host.execute(Command::Refresh);
        assert_eq!(
            host.execute(Command::Read(StateField::Input)),
            Outcome::Value(FieldValue::Null)
        );
        assert!(model.held().is_empty());
        let returned = host.port("new-a", "Keys A");
        host.ports = vec![b, returned.clone()];
        host.execute(Command::Refresh);
        assert_eq!(
            host.execute(Command::Read(StateField::Input)),
            Outcome::Value(returned)
        );
    }
    /// rust-recording #8: the connection is one Link value (Idle,
    /// Requesting, Lost), as the native side's, in place of two flags.
    #[test]
    fn the_connection_is_one_link_through_permission_loss_and_return() {
        let model = MidiInput::new();
        let mut host = NativeHost::new(model.clone());
        let link = |model: &MidiInput| model.state.borrow().link;
        host.execute(Command::Initialize);
        assert_eq!(link(&model), Link::Idle);
        host.execute(Command::Connect);
        assert_eq!(link(&model), Link::Requesting);
        let (generation, button) = host.requests[0].clone();
        // A second Connect while asking asks nothing more.
        host.execute(Command::Connect);
        assert_eq!(host.requests.len(), 1);
        // An older request's end never ends a newer one.
        host.execute(Command::PermissionFinished {
            generation: generation - 1,
            button: button.clone(),
        });
        assert_eq!(link(&model), Link::Requesting);
        host.execute(Command::PermissionFinished { generation, button });
        assert_eq!(link(&model), Link::Idle);
        // The keyboard goes, then comes back.
        host.execute(Command::SetAccess(reference(99)));
        let a = host.port("a", "Keys A");
        host.ports = vec![a.clone()];
        host.execute(Command::Refresh);
        assert_eq!(link(&model), Link::Idle);
        host.set(&a, "state", t("disconnected"));
        host.execute(Command::Refresh);
        assert_eq!(link(&model), Link::Lost);
        let back = host.port("a2", "Keys A");
        host.ports = vec![back];
        host.execute(Command::Refresh);
        assert_eq!(link(&model), Link::Idle, "found again");
        host.execute(Command::Disconnect);
        assert_eq!(link(&model), Link::Idle);
    }
    #[test]
    fn native_permission_generation_discards_stale_success_error_and_finally() {
        let model = MidiInput::new();
        let mut host = NativeHost::new(model);
        host.execute(Command::Initialize);
        host.execute(Command::Connect);
        let (generation, button) = host.requests[0].clone();
        host.execute(Command::Disconnect);
        let before = host.calls.len();
        host.execute(Command::PermissionGranted {
            generation,
            button: button.clone(),
            access: reference(99),
        });
        host.execute(Command::PermissionFailed {
            generation,
            button: button.clone(),
            error: object([("name", t("NotAllowedError"))]),
        });
        host.execute(Command::PermissionFinished { generation, button });
        assert_eq!(host.calls.len(), before);
        assert_eq!(
            host.execute(Command::Read(StateField::Access)),
            Outcome::Value(FieldValue::Null)
        );
    }
    #[test]
    fn native_panic_visits_entries_added_during_release_and_note_on_commits_before_failure() {
        let model = MidiInput::new();
        let mut host = NativeHost::new(model.clone());
        host.handle(144.0, 60.0, 100.0);
        host.add_on_release = true;
        host.execute(Command::Panic);
        let released: Vec<_> = host
            .calls
            .iter()
            .filter(|(kind, _)| kind == "off")
            .map(|(_, v)| number(v))
            .collect();
        assert_eq!(released, vec![60.0, 72.0]);
        assert!(model.held().is_empty());
        host.throw_on = true;
        assert!(matches!(
            run(
                &model,
                Command::Handle(Message {
                    status: 144.0,
                    data1: 65.0,
                    data2: 80.0
                }),
                &mut host
            ),
            Err(Failure::Host(_))
        ));
        assert_eq!(model.held(), vec![(n(65.0), n(65.0))]);
        let cleanup = model.dispose();
        assert_eq!(cleanup.midis, vec![n(65.0)]);
        assert!(model.references().is_empty());
    }
}
