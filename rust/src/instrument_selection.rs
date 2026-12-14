//! Instrument-selection policy. The looper owns track assignments, the application
//! owns its settings object, and this controller owns selection requests and deferred
//! armed-track follow. Operations yield typed effects before every host callback.
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePolicy {
    pub id: String,
    pub name: String,
    pub samples: bool,
    pub min_attack_ms: f64,
    pub defaults: Option<[f64; 4]>,
}
/// Immutable data supplied by either host; no browser catalog is imported here.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Catalog {
    pub voices: Vec<VoicePolicy>,
    pub fallback: String,
}
impl Catalog {
    pub fn has(&self, id: &str) -> bool {
        self.voices.iter().any(|v| v.id == id)
    }
    pub fn resolve(&self, id: &str) -> Option<&VoicePolicy> {
        self.voices
            .iter()
            .find(|v| v.id == id)
            .or_else(|| self.voices.iter().find(|v| v.id == self.fallback))
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SoundKey {
    AttackMs,
    ReleaseMs,
    Brightness,
    Reverb,
}
pub const SOUND_KEYS: [SoundKey; 4] = [
    SoundKey::AttackMs,
    SoundKey::ReleaseMs,
    SoundKey::Brightness,
    SoundKey::Reverb,
];
/// These are operation-local host references, not independently copied loop state.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LoopRef {
    Selection,
    Keep,
    Query,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Select(String),
    SetTrack { track: FieldValue, id: String },
    Track(FieldValue),
    Armed,
    Keep(String),
    ForOwner(String),
    InUse,
    UsesSamples,
    Follow,
    FollowNow,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    CaptureLoop(LoopRef),
    Armed(LoopRef),
    Track {
        slot: LoopRef,
        track: FieldValue,
    },
    SetTrack {
        slot: LoopRef,
        track: FieldValue,
        id: String,
    },
    CaptureSettings,
    Selected,
    CurrentSelected,
    ReleasePlayer,
    EnsureSounds,
    CaptureStash,
    ReadSound(SoundKey),
    Stash([FieldValue; 4]),
    StoredSound(String),
    DefaultSound(String),
    ReadIncoming(SoundKey),
    WriteSound {
        key: SoundKey,
        value: FieldValue,
    },
    SelectSetting(String),
    ResolveName(String),
    ResolveSamples(String),
    Has(String),
    Sound(String),
    EngineSelect(String),
    ApplyMinimums,
    Save,
    Refresh,
    EnsureAudio,
    Status(String),
    Range,
    Root,
    BeginPrepare,
    Prepare {
        low: FieldValue,
        high: FieldValue,
    },
    Parse(String),
    QueueFollow,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Undefined,
    Bool(bool),
    Text(String),
    OptionalText(Option<String>),
    Value(FieldValue),
    Range([FieldValue; 2]),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Undefined,
    Bool(bool),
    Text(String),
    OptionalText(Option<String>),
    Texts(Vec<String>),
    Select(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
    Disposed,
}
type Result<T> = std::result::Result<T, Failure>;
/// The selection under way (rust-core #4): the newest choice and its
/// generation. A newer choice supersedes an older one, which stops at its next
/// step (it never selects the engine, prepares samples or says anything after
/// that); the one step it never stops inside is the swap of the sound values
/// (from releasing the outgoing instrument to naming the incoming one), so the
/// settings are never left half swapped.
#[derive(Clone, Debug, PartialEq)]
struct Selecting {
    generation: u64,
    target: String,
}
#[derive(Default)]
struct State {
    /// Generations only grow.
    generation: u64,
    selecting: Option<Selecting>,
    follow_pending: bool,
    disposed: bool,
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct AwaitEffect {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for AwaitEffect {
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
    state: Rc<RefCell<State>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if self.state.borrow().disposed {
            self.complete = true;
            return Advance::Failed(Failure::Disposed);
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        let mut context = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut context) {
            Poll::Ready(out) => {
                self.complete = true;
                match out {
                    Ok(out) => Advance::Complete(out),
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
#[derive(Clone)]
pub struct Selection {
    state: Rc<RefCell<State>>,
    catalog: Rc<Catalog>,
    tracks: u32,
}
impl Selection {
    pub fn new(tracks: u32, catalog: Catalog) -> Self {
        Self {
            state: Rc::new(RefCell::new(State::default())),
            catalog: Rc::new(catalog),
            tracks: tracks.max(1),
        }
    }
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    /// Native hosts can answer catalog queries from the same injected metadata.
    /// The browser executes the existing catalog methods at these boundaries to
    /// retain warning, exception and callback behavior of custom catalog hosts.
    pub fn catalog_reply(&self, effect: &Effect) -> Option<Reply> {
        match effect {
            Effect::Has(id) => Some(Reply::Bool(self.catalog.has(id))),
            Effect::ResolveName(id) => self
                .catalog
                .resolve(id)
                .map(|v| Reply::Text(v.name.clone())),
            Effect::ResolveSamples(id) => self.catalog.resolve(id).map(|v| Reply::Bool(v.samples)),
            _ => None,
        }
    }
    pub fn dispose(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.follow_pending = false;
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            selection: self.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            state: self.state.clone(),
            complete: false,
        }
    }
}
struct Worker {
    selection: Selection,
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Reply {
        AwaitEffect {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await
    }
    async fn unit(&self, effect: Effect) -> Result<()> {
        match self.ask(effect).await {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn boolean(&self, effect: Effect) -> Result<bool> {
        match self.ask(effect).await {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn text(&self, effect: Effect) -> Result<String> {
        match self.ask(effect).await {
            Reply::Text(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn optional(&self, effect: Effect) -> Result<Option<String>> {
        match self.ask(effect).await {
            Reply::OptionalText(v) => Ok(v),
            Reply::Undefined => Ok(None),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue> {
        match self.ask(effect).await {
            Reply::Value(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn range(&self) -> Result<[FieldValue; 2]> {
        match self.ask(Effect::Range).await {
            Reply::Range(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn armed(&self) -> Result<Option<String>> {
        if !self.boolean(Effect::CaptureLoop(LoopRef::Query)).await? {
            return Ok(None);
        }
        let track = self.value(Effect::Armed(LoopRef::Query)).await?;
        self.optional(Effect::Track {
            slot: LoopRef::Query,
            track,
        })
        .await
    }
    async fn track(&self, track: FieldValue) -> Result<String> {
        if self.boolean(Effect::CaptureLoop(LoopRef::Query)).await? {
            if let Some(id) = self
                .optional(Effect::Track {
                    slot: LoopRef::Query,
                    track,
                })
                .await?
            {
                if !id.is_empty() {
                    return Ok(id);
                }
            }
        }
        self.text(Effect::CurrentSelected).await
    }
    async fn keep(&self, outgoing: String) -> Result<()> {
        if self.boolean(Effect::CaptureLoop(LoopRef::Keep)).await? {
            for track in 0..self.selection.tracks {
                let armed = self.value(Effect::Armed(LoopRef::Keep)).await?;
                if !number_equals(&armed, track as f64) {
                    let index = FieldValue::Number(track as f64);
                    if self
                        .optional(Effect::Track {
                            slot: LoopRef::Keep,
                            track: index.clone(),
                        })
                        .await?
                        .is_none()
                    {
                        self.unit(Effect::SetTrack {
                            slot: LoopRef::Keep,
                            track: index,
                            id: outgoing.clone(),
                        })
                        .await?;
                    }
                }
            }
        }
        Ok(())
    }
    async fn uses_samples(&self) -> Result<bool> {
        let selected = self.text(Effect::CurrentSelected).await?;
        self.boolean(Effect::ResolveSamples(selected)).await
    }
    /// This selection is still the newest.
    fn current(&self, mine: u64) -> bool {
        self.selection
            .state
            .borrow()
            .selecting
            .as_ref()
            .is_some_and(|s| s.generation == mine)
    }
    async fn select(&self, id: String) -> Result<Outcome> {
        let mine = {
            let mut s = self.selection.state.borrow_mut();
            s.generation += 1;
            s.selecting = Some(Selecting {
                generation: s.generation,
                target: id.clone(),
            });
            s.generation
        };
        let result = self.select_steps(id, mine).await;
        let mut s = self.selection.state.borrow_mut();
        if s.selecting.as_ref().is_some_and(|x| x.generation == mine) {
            s.selecting = None;
        }
        result
    }
    async fn select_steps(&self, id: String, mine: u64) -> Result<Outcome> {
        let superseded = || Ok(Outcome::Bool(false));
        let looper = self
            .boolean(Effect::CaptureLoop(LoopRef::Selection))
            .await?;
        self.unit(Effect::CaptureSettings).await?;
        if !self.current(mine) {
            return superseded();
        }
        if self.text(Effect::Selected).await? != id {
            self.unit(Effect::ReleasePlayer).await?;
            let outgoing = self.text(Effect::Selected).await?;
            self.keep(outgoing).await?;
            self.unit(Effect::CaptureSettings).await?;
            self.unit(Effect::EnsureSounds).await?;
            self.unit(Effect::CaptureStash).await?;
            let mut values = std::array::from_fn(|_| FieldValue::Undefined);
            for (key, value) in SOUND_KEYS.into_iter().zip(&mut values) {
                *value = self.value(Effect::ReadSound(key)).await?;
            }
            self.unit(Effect::Stash(values)).await?;
            if !self.boolean(Effect::StoredSound(id.clone())).await? {
                self.unit(Effect::DefaultSound(id.clone())).await?;
            }
            for key in SOUND_KEYS {
                let value = self.value(Effect::ReadIncoming(key)).await?;
                self.unit(Effect::WriteSound { key, value }).await?;
            }
        }
        self.unit(Effect::SelectSetting(id.clone())).await?;
        if !self.current(mine) {
            return superseded();
        }
        if looper {
            let track = self.value(Effect::Armed(LoopRef::Selection)).await?;
            if self
                .optional(Effect::Track {
                    slot: LoopRef::Selection,
                    track,
                })
                .await?
                .as_deref()
                != Some(id.as_str())
            {
                let track = self.value(Effect::Armed(LoopRef::Selection)).await?;
                self.unit(Effect::SetTrack {
                    slot: LoopRef::Selection,
                    track,
                    id: id.clone(),
                })
                .await?;
            }
        }
        if !self.current(mine) {
            return superseded();
        }
        let name = self.text(Effect::ResolveName(id.clone())).await?;
        self.unit(Effect::Sound(name)).await?;
        if !self.current(mine) {
            return superseded();
        }
        self.unit(Effect::EngineSelect(id)).await?;
        self.unit(Effect::ApplyMinimums).await?;
        self.unit(Effect::Save).await?;
        self.unit(Effect::Refresh).await?;
        self.unit(Effect::EnsureAudio).await?;
        if !self.current(mine) {
            return superseded();
        }
        if self.uses_samples().await? {
            self.unit(Effect::Status("Loading piano…".into())).await?;
            let [low, high] = self.range().await?;
            let root = numeric(&self.value(Effect::Root).await?);
            let root = if root == 0.0 || root.is_nan() {
                0.0
            } else {
                root
            };
            // Resolving the prepare method is inside the original preparation
            // catch scope; range/root reads are outside.
            let ready = if !self.boolean(Effect::BeginPrepare).await? {
                false
            } else {
                let high = maximum(81.0 + root, numeric(&high));
                self.boolean(Effect::Prepare {
                    low: FieldValue::Number(numeric(&low)),
                    high: FieldValue::Number(high),
                })
                .await?
            };
            // A newer choice while the samples loaded: this one says nothing
            // more; its caller still learns whether its own samples loaded
            // (the original contract: only the latest choice speaks).
            if !self.current(mine) {
                return Ok(Outcome::Bool(ready));
            }
            if !ready {
                self.unit(Effect::Status(
                    "Piano could not load. Select it again to retry.".into(),
                ))
                .await?;
                return Ok(Outcome::Bool(false));
            }
        }
        if !self.current(mine) {
            return superseded();
        }
        self.unit(Effect::Status(String::new())).await?;
        Ok(Outcome::Bool(true))
    }
    async fn set_track(&self, track: FieldValue, id: String) -> Result<Outcome> {
        if !self.boolean(Effect::CaptureLoop(LoopRef::Query)).await?
            || !self.boolean(Effect::Has(id.clone())).await?
        {
            return Ok(Outcome::Bool(false));
        }
        let armed = self.value(Effect::Armed(LoopRef::Query)).await?;
        if equal_numbers(&track, &armed) {
            return Ok(Outcome::Select(id));
        }
        self.unit(Effect::SetTrack {
            slot: LoopRef::Query,
            track,
            id,
        })
        .await?;
        self.unit(Effect::EnsureAudio).await?;
        let [low, high] = self.range().await?;
        let ready = self.boolean(Effect::BeginPrepare).await?
            && self.boolean(Effect::Prepare { low, high }).await?;
        if !ready {
            self.unit(Effect::Status(
                "Piano could not load. Select it again to retry.".into(),
            ))
            .await?;
        }
        Ok(Outcome::Bool(ready))
    }
    async fn execute(self, command: Command) -> Result<Outcome> {
        match command {
            Command::Select(id) => self.select(id).await,
            Command::SetTrack { track, id } => self.set_track(track, id).await,
            Command::Track(track) => self.track(track).await.map(Outcome::Text),
            Command::Armed => {
                if !self.boolean(Effect::CaptureLoop(LoopRef::Query)).await? {
                    return Ok(Outcome::OptionalText(None));
                }
                let track = self.value(Effect::Armed(LoopRef::Query)).await?;
                match self
                    .ask(Effect::Track {
                        slot: LoopRef::Query,
                        track,
                    })
                    .await
                {
                    Reply::Undefined => Ok(Outcome::Undefined),
                    Reply::OptionalText(value) => Ok(Outcome::OptionalText(value)),
                    _ => Err(Failure::InvalidReply),
                }
            }
            Command::Keep(outgoing) => {
                self.keep(outgoing).await?;
                Ok(Outcome::None)
            }
            Command::ForOwner(owner) => {
                let track = self.value(Effect::Parse(owner)).await?;
                let id = if matches!(track, FieldValue::Undefined | FieldValue::Null) {
                    self.text(Effect::CurrentSelected).await?
                } else {
                    self.track(track).await?
                };
                Ok(Outcome::Text(id))
            }
            Command::InUse => {
                let mut ids = vec![self.text(Effect::CurrentSelected).await?];
                for track in 0..self.selection.tracks {
                    ids.push(self.track(FieldValue::Number(track as f64)).await?);
                }
                Ok(Outcome::Texts(ids))
            }
            Command::UsesSamples => self.uses_samples().await.map(Outcome::Bool),
            Command::Follow => {
                let pending = self.selection.state.borrow().follow_pending;
                if !pending {
                    self.selection.state.borrow_mut().follow_pending = true;
                    // A follow the host could not queue is not pending: the
                    // next one queues again (never latched off).
                    if let Err(error) = self.unit(Effect::QueueFollow).await {
                        self.selection.state.borrow_mut().follow_pending = false;
                        return Err(error);
                    }
                }
                Ok(Outcome::None)
            }
            Command::FollowNow => {
                self.selection.state.borrow_mut().follow_pending = false;
                if let Some(id) = self.armed().await? {
                    if !id.is_empty()
                        && id != self.text(Effect::CurrentSelected).await?
                        && self.boolean(Effect::Has(id.clone())).await?
                    {
                        return Ok(Outcome::Select(id));
                    }
                }
                Ok(Outcome::None)
            }
        }
    }
}
fn numeric(v: &FieldValue) -> f64 {
    if let FieldValue::Number(n) = v {
        *n
    } else {
        f64::NAN
    }
}
fn number_equals(v: &FieldValue, n: f64) -> bool {
    matches!(v, FieldValue::Number(v) if *v == n)
}
fn equal_numbers(a: &FieldValue, b: &FieldValue) -> bool {
    matches!((a,b), (FieldValue::Number(a),FieldValue::Number(b)) if a == b)
}
fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

// The WASM boundary owns initialized input/output buffers. No pointers are adopted
// from the host, and an operation releases its buffers independently of its owner.
#[derive(Default)]
struct Buffer {
    owner: u32,
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    selections: BTreeMap<u32, Selection>,
    buffers: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next = self
            .next
            .checked_add(1)
            .expect("instrument selection handles exhausted");
        self.next
    }
}
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
#[derive(Deserialize)]
struct Config {
    tracks: u32,
    catalog: Catalog,
}
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_instruments_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_instruments_buffer(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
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
pub extern "C" fn note_instruments_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get_mut(&id) else {
            return 0;
        };
        b.input.resize(len as usize, 0);
        b.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_instruments_new(buffer: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get(&buffer) else {
            return 0;
        };
        let Ok(c) = serde_json::from_slice::<Config>(&b.input) else {
            return 0;
        };
        if c.tracks == 0 || c.catalog.resolve(&c.catalog.fallback).is_none() {
            return 0;
        };
        let id = r.id();
        r.selections.insert(id, Selection::new(c.tracks, c.catalog));
        id
    })
}
#[no_mangle]
pub extern "C" fn note_instruments_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(s) = r.selections.remove(&id) {
            s.dispose();
        }
        r.buffers.retain(|_, b| b.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_instruments_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut b) = r.buffers.remove(&id) else {
            return 0;
        };
        let status = if let Ok(request) = serde_json::from_slice::<Request>(&b.input) {
            let result = if let Some(selection) = r.selections.get(&b.owner) {
                if let Some(command) = request.command {
                    b.operation = Some(selection.start(command));
                }
                b.operation.as_mut().map(|op| op.advance(request.reply))
            } else {
                Some(Advance::Failed(Failure::Disposed))
            };
            if let Some(result) = result {
                if let Ok(output) = serde_json::to_vec(&result) {
                    b.output = output;
                    1
                } else {
                    0
                }
            } else {
                0
            }
        } else {
            0
        };
        r.buffers.insert(id, b);
        status
    })
}
#[no_mangle]
pub extern "C" fn note_instruments_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_instruments_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_instruments_buffer_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_instruments_live_states() -> usize {
    REGISTRY.with(|r| r.borrow().selections.len())
}
#[no_mangle]
pub extern "C" fn note_instruments_live_buffers() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn catalog() -> Catalog {
        Catalog {
            fallback: "rhodes".into(),
            voices: vec![
                VoicePolicy {
                    id: "rhodes".into(),
                    name: "Rhodes".into(),
                    samples: false,
                    min_attack_ms: 0.0,
                    defaults: None,
                },
                VoicePolicy {
                    id: "piano".into(),
                    name: "Grand piano".into(),
                    samples: true,
                    min_attack_ms: 0.0,
                    defaults: None,
                },
            ],
        }
    }
    struct Host {
        selected: String,
        status: Vec<String>,
        effects: Vec<Effect>,
    }
    impl Host {
        fn new() -> Self {
            Self {
                selected: "rhodes".into(),
                status: vec![],
                effects: vec![],
            }
        }
        fn reply(&mut self, core: &Selection, effect: Effect) -> Reply {
            self.effects.push(effect.clone());
            if let Some(reply) = core.catalog_reply(&effect) {
                return reply;
            }
            match effect {
                Effect::CaptureLoop(_) | Effect::StoredSound(_) => Reply::Bool(false),
                Effect::BeginPrepare => Reply::Bool(true),
                Effect::Selected | Effect::CurrentSelected => Reply::Text(self.selected.clone()),
                Effect::SelectSetting(id) => {
                    self.selected = id;
                    Reply::None
                }
                Effect::ReadSound(_) | Effect::ReadIncoming(_) => {
                    Reply::Value(FieldValue::Number(16.0))
                }
                Effect::Root => Reply::Value(FieldValue::Number(2.0)),
                Effect::Range => Reply::Range([FieldValue::Number(48.0), FieldValue::Number(72.0)]),
                Effect::Status(value) => {
                    self.status.push(value);
                    Reply::None
                }
                _ => Reply::None,
            }
        }
        fn drive(
            &mut self,
            core: &Selection,
            op: &mut Operation,
            mut reply: Option<Reply>,
        ) -> Advance {
            loop {
                match op.advance(reply.take()) {
                    Advance::Effect(effect @ Effect::Prepare { .. }) => {
                        return Advance::Effect(effect)
                    }
                    Advance::Effect(effect) => reply = Some(self.reply(core, effect)),
                    result => return result,
                }
            }
        }
    }
    #[test]
    fn selection_preserves_the_sync_prefix_and_the_latest_loading_result() {
        let core = Selection::new(2, catalog());
        let mut host = Host::new();
        let mut first = core.start(Command::Select("piano".into()));
        match host.drive(&core, &mut first, None) {
            Advance::Effect(Effect::Prepare { low, high }) => {
                assert_eq!(numeric(&low), 48.0);
                assert_eq!(numeric(&high), 83.0);
            }
            _ => panic!("piano should request samples"),
        }
        assert_eq!(host.selected, "piano");
        assert_eq!(host.status, vec!["Loading piano…"]);
        let mut second = core.start(Command::Select("rhodes".into()));
        assert!(matches!(
            host.drive(&core, &mut second, None),
            Advance::Complete(Outcome::Bool(true))
        ));
        assert_eq!(host.status, vec!["Loading piano…", ""]);
        assert!(matches!(
            host.drive(&core, &mut first, Some(Reply::Bool(false))),
            Advance::Complete(Outcome::Bool(false))
        ));
        assert_eq!(host.status, vec!["Loading piano…", ""]);
        let first_reads = host
            .effects
            .iter()
            .take_while(|e| !matches!(e, Effect::SelectSetting(_)))
            .filter_map(|e| {
                if let Effect::ReadSound(k) = e {
                    Some(*k)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(first_reads, SOUND_KEYS);
    }
    /// rust-core #4: a choice superseded by a newer one stops at its next
    /// step: it never selects the engine after the newer one (before, only
    /// its status was guarded; any host step could interleave the rest).
    #[test]
    fn a_superseded_selection_stops_and_never_selects_the_engine_after_the_newer_one() {
        let core = Selection::new(2, catalog());
        let mut host = Host::new();
        let mut first = core.start(Command::Select("piano".into()));
        // The first stops (as an asynchronous host would) right before it
        // names its sound, past the swap of the sound values.
        let mut reply = None;
        let pending = loop {
            match first.advance(reply.take()) {
                Advance::Effect(effect @ Effect::Sound(_)) => break effect,
                Advance::Effect(effect) => reply = Some(host.reply(&core, effect)),
                _ => panic!("the selection should reach its sound"),
            }
        };
        assert_eq!(host.selected, "piano");
        let mut second = core.start(Command::Select("rhodes".into()));
        assert!(matches!(
            host.drive(&core, &mut second, None),
            Advance::Complete(Outcome::Bool(true))
        ));
        let engine = |host: &Host| {
            host.effects
                .iter()
                .filter_map(|e| match e {
                    Effect::EngineSelect(id) => Some(id.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(engine(&host), ["rhodes"]);
        let reply = host.reply(&core, pending);
        assert!(matches!(
            host.drive(&core, &mut first, Some(reply)),
            Advance::Complete(Outcome::Bool(false))
        ));
        assert_eq!(engine(&host), ["rhodes"], "the older choice never reaches the engine");
        assert_eq!(host.selected, "rhodes");
        // Superseded while its samples load, and they load: it says nothing
        // (its caller still learns its samples loaded, as before).
        let mut first = core.start(Command::Select("piano".into()));
        assert!(matches!(
            host.drive(&core, &mut first, None),
            Advance::Effect(Effect::Prepare { .. })
        ));
        let mut second = core.start(Command::Select("rhodes".into()));
        assert!(matches!(
            host.drive(&core, &mut second, None),
            Advance::Complete(Outcome::Bool(true))
        ));
        let said = host.status.len();
        assert!(matches!(
            host.drive(&core, &mut first, Some(Reply::Bool(true))),
            Advance::Complete(Outcome::Bool(true))
        ));
        assert_eq!(host.status.len(), said, "it says nothing");
    }
    /// rust-core #4: a follow the host could not queue does not latch
    /// `follow_pending` (before, follow was off for good).
    #[test]
    fn a_follow_that_could_not_queue_queues_again() {
        let core = Selection::new(2, catalog());
        let mut follow = core.start(Command::Follow);
        assert!(matches!(follow.advance(None), Advance::Effect(Effect::QueueFollow)));
        assert!(matches!(
            follow.advance(Some(Reply::Bool(true))),
            Advance::Failed(Failure::InvalidReply)
        ));
        let mut again = core.start(Command::Follow);
        assert!(matches!(again.advance(None), Advance::Effect(Effect::QueueFollow)));
    }
    #[test]
    fn synchronous_preparation_reads_have_the_preparation_failure_boundary() {
        {
            let core = Selection::new(2, catalog());
            let mut host = Host::new();
            let mut op = core.start(Command::Select("piano".into()));
            let mut reply = None;
            loop {
                match op.advance(reply.take()) {
                    Advance::Effect(Effect::BeginPrepare) => reply = Some(Reply::Bool(false)),
                    Advance::Effect(Effect::Prepare { .. }) => {
                        panic!("failed preparation read must not call the engine")
                    }
                    Advance::Effect(effect) => reply = Some(host.reply(&core, effect)),
                    Advance::Complete(outcome) => {
                        assert_eq!(outcome, Outcome::Bool(false));
                        break;
                    }
                    _ => panic!("unexpected preparation outcome"),
                }
            }
            assert_eq!(
                host.status,
                vec![
                    "Loading piano…",
                    "Piano could not load. Select it again to retry."
                ]
            );
        }
    }

    #[test]
    fn unknown_ids_use_the_injected_catalog_without_rewriting_the_selection() {
        let core = Selection::new(3, catalog());
        let mut host = Host::new();
        let mut op = core.start(Command::Select("future-voice".into()));
        assert!(matches!(
            host.drive(&core, &mut op, None),
            Advance::Complete(Outcome::Bool(true))
        ));
        assert_eq!(host.selected, "future-voice");
        assert!(host
            .effects
            .iter()
            .any(|e| matches!(e,Effect::Sound(name) if name=="Rhodes")));
        assert!(!core.catalog().has("future-voice"));
        assert_eq!(core.catalog().resolve("future-voice").unwrap().id, "rhodes");
    }
    #[test]
    fn deferred_follow_coalesces_and_disposal_aborts_suspended_work() {
        let core = Selection::new(2, catalog());
        let mut host = Host::new();
        for _ in 0..4 {
            let mut op = core.start(Command::Follow);
            assert!(matches!(
                host.drive(&core, &mut op, None),
                Advance::Complete(Outcome::None)
            ));
        }
        assert_eq!(
            host.effects
                .iter()
                .filter(|e| matches!(e, Effect::QueueFollow))
                .count(),
            1
        );
        let mut flush = core.start(Command::FollowNow);
        assert!(matches!(
            host.drive(&core, &mut flush, None),
            Advance::Complete(Outcome::None)
        ));
        let mut again = core.start(Command::Follow);
        host.drive(&core, &mut again, None);
        assert_eq!(
            host.effects
                .iter()
                .filter(|e| matches!(e, Effect::QueueFollow))
                .count(),
            2
        );
        let mut pending = core.start(Command::Select("piano".into()));
        assert!(matches!(
            host.drive(&core, &mut pending, None),
            Advance::Effect(Effect::Prepare { .. })
        ));
        let before = host.effects.len();
        core.dispose();
        assert!(matches!(
            pending.advance(Some(Reply::Bool(true))),
            Advance::Failed(Failure::Disposed)
        ));
        assert_eq!(host.effects.len(), before);
    }
    #[test]
    fn keep_rechecks_armed_track_after_each_write_and_retains_empty_ids() {
        let core = Selection::new(4, catalog());
        let mut op = core.start(Command::Keep("rhodes".into()));
        let mut reply = None;
        let mut armed = 0.0;
        let mut writes = vec![];
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(Effect::CaptureLoop(LoopRef::Keep)) => {
                    reply = Some(Reply::Bool(true))
                }
                Advance::Effect(Effect::Armed(LoopRef::Keep)) => {
                    reply = Some(Reply::Value(FieldValue::Number(armed)))
                }
                Advance::Effect(Effect::Track { track, .. }) => {
                    reply = Some(if number_equals(&track, 2.0) {
                        Reply::OptionalText(Some(String::new()))
                    } else {
                        Reply::OptionalText(None)
                    })
                }
                Advance::Effect(Effect::SetTrack { track, id, .. }) => {
                    writes.push((numeric(&track), id));
                    armed = 3.0;
                    reply = Some(Reply::None);
                }
                Advance::Complete(Outcome::None) => break,
                _ => panic!("unexpected keep effect"),
            }
        }
        assert_eq!(writes, vec![(1.0, "rhodes".into())]);
    }
}
