//! Portable scene lifecycle and routing. The platform keeps scene/surface/loader
//! objects; Rust owns their logical identities, state, ordering and retirement.
use crate::take::FieldValue as Value;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

// Numeric strings belong only to this ABI; the native API keeps ordinary f64.
mod wire_number {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&number_text(*value))
    }
    pub(super) fn number_text(value: f64) -> String {
        if value == f64::INFINITY {
            "Infinity".into()
        } else if value == f64::NEG_INFINITY {
            "-Infinity".into()
        } else {
            value.to_string()
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
mod wire_optional_number {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
        value
            .map(super::wire_number::number_text)
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<f64>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|v| v.parse().map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryId(pub u32);
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Define(Value),
    Mount,
    Sync,
    Frame(#[serde(with = "wire_number")] f64),
    NoteOn(Value),
    NoteOff(#[serde(with = "wire_number")] f64),
    Move {
        #[serde(with = "wire_number")]
        midi: f64,
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
    },
    Pointer {
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
        event: Value,
    },
    PointerMove {
        entry: EntryId,
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
        event: Value,
    },
    PointerUp {
        entry: EntryId,
        event: Value,
    },
    Action {
        id: Value,
        name: Value,
        args: Value,
    },
    Active,
    Drawing,
    Ready,
    Settled,
    Capture,
    CaptureFrame {
        entry: EntryId,
        cadence: Value,
    },
    IsActive(Value),
    Instance(Value),
    Canvas(Value),
    Stats(Value),
    Loaded(Value),
    Dispose(Value),
    DisposeQuality,
    Quality {
        entry: Option<EntryId>,
        #[serde(with = "wire_optional_number")]
        cap: Option<f64>,
    },
    State,
    ContextLost {
        entry: EntryId,
        element: Value,
    },
    LoadResolved {
        entry: EntryId,
        pending: Value,
        scene: Value,
        element: Value,
    },
    LoadAttached {
        entry: EntryId,
        pending: Value,
    },
    LoadRejected {
        entry: EntryId,
        pending: Value,
        error: Value,
    },
    WatchRejected {
        entry: EntryId,
        scene: Value,
        error: Value,
    },
    Shutdown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StateField {
    /// The entry's phase, published in one commit as
    /// `{scene, loading, failed, stale, attached}`.
    Phase,
    Revived,
    On,
    Element,
    Abort,
    Governor,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum SceneCall {
    Frame(#[serde(with = "wire_number")] f64),
    NoteOn(Value),
    NoteOff(#[serde(with = "wire_number")] f64),
    Move {
        #[serde(with = "wire_number")]
        midi: f64,
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
    },
    SetActive(bool),
    SetRenderScale {
        governor: Value,
    },
    Replay {
        on_load: bool,
    },
    Pointer {
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
        event: Value,
    },
    PointerMove {
        #[serde(with = "wire_number")]
        x: f64,
        #[serde(with = "wire_number")]
        y: f64,
        event: Value,
    },
    PointerUp(Value),
    Action {
        name: Value,
        args: Value,
    },
    FilmFrame,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Define {
        entry: EntryId,
        spec: Value,
        defaults: Vec<(String, Value)>,
    },
    Get {
        object: Value,
        key: String,
    },
    Set {
        object: Value,
        key: String,
        value: Value,
    },
    Commit {
        entry: EntryId,
        field: StateField,
        value: Value,
    },
    Ground,
    MatchesGround {
        entry: Value,
        ground: Value,
    },
    OptionFallback,
    MakeCanvas {
        entry: EntryId,
    },
    Adopt(Value),
    Mount(Value),
    Replace {
        old: Value,
        new: Value,
    },
    DatasetReady(Value),
    DatasetError {
        element: Value,
        error: Value,
    },
    ClearDatasetError(Value),
    MakeAbort,
    Abort(Value),
    BuildLoadHost {
        entry: EntryId,
        element: Value,
        abort: Value,
    },
    InvokeLoad {
        entry: Value,
        method: Value,
        host: Value,
    },
    Thenable(Value),
    Watch {
        entry: EntryId,
        scene: Value,
        ready: Value,
    },
    Resolve(Value),
    LoadChain {
        entry: EntryId,
        result: Value,
        element: Value,
    },
    ObservePending(Value),
    ReadyPromise(Value),
    Call {
        scene: Value,
        call: SceneCall,
    },
    DisposeScene(Value),
    ReleaseContext(Value),
    Log {
        message: Value,
        error: Value,
    },
    Warn(Value),
    HasLoadNotice,
    LoadNotice {
        entry: Value,
        error: Value,
    },
    HasGovernor,
    MakeGovernor(Value),
    RestartGovernor(Value),
    SampleGovernor {
        governor: Value,
        #[serde(with = "wire_number")]
        ms: f64,
    },
    DisposeGovernor(Value),
    RepeatedLossError,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    None,
    Value(Value),
    Thrown(Value),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    Disposed,
    InvalidReply,
    MissingEntry,
    Exhausted,
    Host(Value),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Value(Value),
    Entry(Option<EntryId>),
    Defined {
        entry: EntryId,
        object: Value,
    },
    Pointer(Option<EntryId>),
    Capture {
        entry: EntryId,
        canvas: Value,
        cadence: Value,
    },
    States(Vec<EntrySnapshot>),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EntrySnapshot {
    pub id: Value,
    pub loaded: bool,
    pub loading: bool,
    pub failed: Value,
    pub stale: bool,
    pub active: bool,
    pub recent: i32,
}
/// Where one entry's scene instance is in its life. `Worker::enter` is the only
/// writer, and it publishes the whole phase to the host in one commit.
///
/// `chain` is the load promise `loaded()` hands out. It belongs to the instance
/// it produced, so it stays with that instance until a reset; a synchronous
/// load has none.
#[derive(Clone, Debug, PartialEq)]
enum Phase {
    /// No instance and nothing pending: the entry loads when it is shown.
    Idle,
    /// A load chain is pending.
    Loading { chain: Value },
    /// The chain resolved this instance, which waits to attach (become ready).
    Resolved { chain: Value, scene: Value },
    /// Attached: the instance is drawn and called.
    Live { chain: Value, scene: Value },
    /// The instance lost its context; the next frame or return revives it.
    Stale {
        chain: Value,
        scene: Value,
        attached: bool,
    },
    /// Failed in `at`. While it is the scene shown it is tried again on its own
    /// after a back-off (`RETRY_DELAYS`); once those attempts are spent it is
    /// paused until the player returns. An instance that failed while it ran is
    /// `retained` only to be disposed on reset; it is never called again.
    Failed {
        at: Value,
        chain: Value,
        retained: Value,
    },
}
impl Phase {
    /// The instance this phase owns, live or retained for disposal.
    fn instance(&self) -> &Value {
        match self {
            Self::Resolved { scene, .. } | Self::Live { scene, .. } | Self::Stale { scene, .. } => {
                scene
            }
            Self::Failed { retained, .. } => retained,
            Self::Idle | Self::Loading { .. } => &Value::Null,
        }
    }
    /// The instance that may be called: resolved, live or stale, never failed.
    fn callable(&self) -> Option<&Value> {
        match self {
            Self::Resolved { scene, .. } | Self::Live { scene, .. } | Self::Stale { scene, .. }
                if scene.truthy() =>
            {
                Some(scene)
            }
            _ => None,
        }
    }
    fn chain(&self) -> &Value {
        match self {
            Self::Loading { chain }
            | Self::Resolved { chain, .. }
            | Self::Live { chain, .. }
            | Self::Stale { chain, .. }
            | Self::Failed { chain, .. } => chain,
            Self::Idle => &Value::Null,
        }
    }
    fn failed(&self) -> Value {
        match self {
            Self::Failed { at, .. } => at.clone(),
            _ => Value::Null,
        }
    }
    fn stale(&self) -> bool {
        matches!(self, Self::Stale { .. })
    }
    fn attached(&self) -> bool {
        matches!(self, Self::Live { .. } | Self::Stale { attached: true, .. })
    }
    /// A load that has not attached yet: leaving the scene abandons it.
    fn unattached_load(&self) -> bool {
        self.chain().truthy()
            && matches!(
                self,
                Self::Loading { .. }
                    | Self::Resolved { .. }
                    | Self::Stale {
                        attached: false,
                        ..
                    }
            )
    }
    /// The instance resolved: an attached-or-not instance replaces the pending
    /// chain's slot. A failure keeps the late instance only to dispose it.
    fn resolved(self, scene: Value) -> Self {
        match self {
            Self::Failed { at, chain, .. } => Self::Failed {
                at,
                chain,
                retained: scene,
            },
            other if !scene.truthy() => {
                if other.chain().truthy() {
                    Self::Loading {
                        chain: other.chain().clone(),
                    }
                } else {
                    Self::Idle
                }
            }
            other => Self::Resolved {
                chain: other.chain().clone(),
                scene,
            },
        }
    }
    fn attach(self) -> Self {
        match self {
            Self::Resolved { chain, scene } => Self::Live { chain, scene },
            Self::Stale { chain, scene, .. } => Self::Stale {
                chain,
                scene,
                attached: true,
            },
            other => other,
        }
    }
    fn fail(self, at: Value) -> Self {
        Self::Failed {
            at,
            chain: self.chain().clone(),
            retained: self.instance().clone(),
        }
    }
    /// The projection the host keeps on its entry object.
    fn published(&self) -> Value {
        Value::Object(vec![
            ("scene".into(), self.instance().clone()),
            ("loading".into(), self.chain().clone()),
            ("failed".into(), self.failed()),
            ("stale".into(), Value::Bool(self.stale())),
            ("attached".into(), Value::Bool(self.attached())),
        ])
    }
    fn values(&self) -> [&Value; 2] {
        [self.instance(), self.chain()]
    }
}
/// Context-loss revivals. Three are allowed; a long healthy run earns them back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Revival {
    used: u32,
    /// Seconds drawn live since the last revival.
    healthy: f64,
}
/// Revivals allowed before a scene that keeps losing its context is paused.
const REVIVE_BUDGET: u32 = 3;
/// A scene that draws live this long after its last revival has its budget back.
const REVIVE_REFILL_SECONDS: f64 = 60.0;
/// The most one frame counts toward the refill, so a long hidden pause is not health.
const REVIVE_FRAME_CAP: f64 = 0.25;
/// Automatic retries of a failed scene while it is shown: the seconds drawn after
/// each failure before the next attempt. Once they are spent the scene is paused
/// until the player returns to it (which starts a fresh set). A long healthy run
/// (`REVIVE_REFILL_SECONDS`) also earns them back.
const RETRY_DELAYS: [f64; 3] = [2.0, 6.0, 20.0];
/// Automatic retries of a failed scene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Retry {
    /// Attempts made since the player last entered the scene (or it last ran healthy).
    used: u32,
    /// Seconds waited, frame by frame, since the last failure.
    waited: f64,
    /// Seconds drawn live since the last attempt.
    healthy: f64,
}
#[derive(Clone)]
struct Entry {
    object: Value,
    phase: Phase,
    revival: Revival,
    retry: Retry,
    /// What the scene was last told by `setActive`; the ground setting owns
    /// which scene is active, and `sync` brings this into line with it.
    on: bool,
    element: Value,
    abort: Value,
    governor: Value,
}
impl Entry {
    fn new(object: Value) -> Self {
        Self {
            object,
            phase: Phase::Idle,
            revival: Revival::default(),
            retry: Retry::default(),
            on: false,
            element: Value::Null,
            abort: Value::Null,
            governor: Value::Null,
        }
    }
}
#[derive(Clone)]
struct Retirement {
    entry: EntryId,
    scene: Value,
    element: Value,
}
struct State {
    entries: Vec<EntryId>,
    by_id: Vec<(Value, EntryId)>,
    data: BTreeMap<u32, Entry>,
    recent: Vec<Value>,
    next: u32,
    next_retirement: u32,
    retiring: BTreeMap<u32, Retirement>,
    warm: f64,
    disposing_quality: bool,
    disposed: bool,
}
#[derive(Clone)]
pub struct SceneRegistry {
    state: Rc<RefCell<State>>,
}
type Result<T> = std::result::Result<T, Failure>;
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
impl SceneRegistry {
    pub fn new(warm: f64) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                entries: vec![],
                by_id: vec![],
                data: BTreeMap::new(),
                recent: vec![],
                next: 0,
                next_retirement: 0,
                retiring: BTreeMap::new(),
                warm,
                disposing_quality: false,
                disposed: false,
            })),
        }
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state: self.state.clone(),
            mailbox: mailbox.clone(),
            cleanup: matches!(command, Command::Shutdown),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<Outcome> {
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
    pub fn invalidate(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.entries.clear();
        s.by_id.clear();
        s.recent.clear();
        s.data.clear();
        s.retiring.clear();
    }
    pub fn references(&self) -> Vec<u32> {
        let s = self.state.borrow();
        let mut result = vec![];
        for entry in s.data.values() {
            let [instance, chain] = entry.phase.values();
            let at = entry.phase.failed();
            for value in [
                &entry.object,
                instance,
                chain,
                &at,
                &entry.element,
                &entry.abort,
                &entry.governor,
            ] {
                references(value, &mut result);
            }
        }
        for retired in s.retiring.values() {
            references(&retired.scene, &mut result);
            references(&retired.element, &mut result);
        }
        for value in &s.recent {
            references(value, &mut result);
        }
        result.sort_unstable();
        result.dedup();
        result
    }
}
fn references(value: &Value, out: &mut Vec<u32>) {
    match value {
        Value::Reference(v) => out.push(v.id),
        Value::List(v) => {
            for x in v {
                references(x, out)
            }
        }
        Value::Object(v) => {
            for (_, x) in v {
                references(x, out)
            }
        }
        _ => (),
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
#[derive(Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Advance {
    Effect(Effect),
    Complete(Outcome),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    mailbox: Rc<RefCell<Mailbox>>,
    future: Pin<Box<dyn Future<Output = Result<Outcome>>>>,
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
    state: Rc<RefCell<State>>,
    mailbox: Rc<RefCell<Mailbox>>,
    cleanup: bool,
}
fn text(s: &str) -> Value {
    Value::text(s)
}
fn is(value: &Value, s: &str) -> bool {
    matches!(value,Value::Text(v) if v.iter().copied().eq(s.encode_utf16()))
}
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a == b,
        _ => a == b,
    }
}
fn join_text(parts: &[Value]) -> Result<Value> {
    let mut units = vec![];
    for part in parts {
        let Value::Text(value) = part else {
            return Err(Failure::InvalidReply);
        };
        units.extend(value);
    }
    Ok(Value::Text(units))
}
fn default_fields() -> Vec<(String, Value)> {
    vec![
        ("gl".into(), text("webgl2")),
        ("replay".into(), Value::Bool(false)),
        ("scene".into(), Value::Null),
        ("loading".into(), Value::Null),
        ("failed".into(), Value::Null),
        ("stale".into(), Value::Bool(false)),
        ("revived".into(), Value::Number(0.0)),
        ("on".into(), Value::Bool(false)),
        ("attached".into(), Value::Bool(false)),
        ("element".into(), Value::Null),
        ("abort".into(), Value::Null),
        ("governor".into(), Value::Null),
    ]
}
impl Worker {
    fn check(&self) -> Result<()> {
        if self.state.borrow().disposed && !self.cleanup {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> Result<Reply> {
        self.check()?;
        let reply = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        if let Reply::Thrown(error) = reply {
            return Err(Failure::Host(error));
        }
        self.check()?;
        Ok(reply)
    }
    async fn value(&self, effect: Effect) -> Result<Value> {
        match self.ask(effect).await? {
            Reply::Value(value) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn action(&self, effect: Effect) -> Result<()> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    fn entry(&self, id: EntryId) -> Result<Entry> {
        self.state
            .borrow()
            .data
            .get(&id.0)
            .cloned()
            .ok_or(Failure::MissingEntry)
    }
    fn lookup(&self, id: &Value) -> Option<EntryId> {
        self.state
            .borrow()
            .by_id
            .iter()
            .find(|(key, _)| same(key, id))
            .map(|(_, value)| *value)
    }
    async fn get(&self, object: Value, key: &str) -> Result<Value> {
        self.value(Effect::Get {
            object,
            key: key.into(),
        })
        .await
    }
    async fn meta(&self, id: EntryId, key: &str) -> Result<Value> {
        self.get(self.entry(id)?.object, key).await
    }
    async fn set(&self, id: EntryId, field: StateField, value: Value) -> Result<()> {
        {
            let mut state = self.state.borrow_mut();
            let e = state.data.get_mut(&id.0).ok_or(Failure::MissingEntry)?;
            match field {
                // The phase has one writer, `enter`.
                StateField::Phase => return Err(Failure::InvalidReply),
                StateField::Revived => {
                    let Value::Number(n) = value else {
                        return Err(Failure::InvalidReply);
                    };
                    e.revival = Revival {
                        used: n as u32,
                        healthy: 0.0,
                    };
                }
                StateField::On => e.on = value.truthy(),
                StateField::Element => e.element = value.clone(),
                StateField::Abort => e.abort = value.clone(),
                StateField::Governor => e.governor = value.clone(),
            }
        }
        self.action(Effect::Commit {
            entry: id,
            field,
            value,
        })
        .await
    }
    /// The one phase transition: store the new phase, then publish it whole.
    async fn enter(&self, id: EntryId, change: impl FnOnce(Phase) -> Phase) -> Result<()> {
        let published = {
            let mut state = self.state.borrow_mut();
            let e = state.data.get_mut(&id.0).ok_or(Failure::MissingEntry)?;
            let next = change(std::mem::replace(&mut e.phase, Phase::Idle));
            e.phase = next;
            e.phase.published()
        };
        self.action(Effect::Commit {
            entry: id,
            field: StateField::Phase,
            value: published,
        })
        .await
    }
    async fn active(&self) -> Result<Option<EntryId>> {
        let ground = self.value(Effect::Ground).await?;
        let mut index = 0;
        loop {
            let entry = self.state.borrow().entries.get(index).copied();
            let Some(entry) = entry else {
                return Ok(None);
            };
            index += 1;
            if self
                .value(Effect::MatchesGround {
                    entry: self.entry(entry)?.object,
                    ground: ground.clone(),
                })
                .await?
                .truthy()
            {
                return Ok(Some(entry));
            }
        }
    }
    async fn ready_of(&self, id: EntryId) -> Result<bool> {
        let mut how = self.meta(id, "ready").await?;
        if !how.truthy() {
            how = if self.meta(id, "awaitReady").await?.truthy() {
                text("loaded")
            } else {
                Value::Null
            };
        }
        if !how.truthy() {
            return Ok(true);
        }
        let e = self.entry(id)?;
        if is(&how, "dataset") {
            Ok(e.element.truthy() && self.value(Effect::DatasetReady(e.element)).await?.truthy())
        } else {
            // A failed instance is never ready, even one that ran before it failed.
            Ok(e.phase.instance().truthy() && e.phase.attached())
        }
    }
    async fn drawing(&self) -> Result<Option<EntryId>> {
        let entry = self.active().await?;
        let stand = if let Some(id) = entry {
            if self.meta(id, "fallback").await?.truthy()
                && (self.entry(id)?.phase.failed().truthy() || !self.ready_of(id).await?)
            {
                self.meta(id, "fallback").await?
            } else {
                Value::Null
            }
        } else {
            self.value(Effect::OptionFallback).await?
        };
        Ok(if stand.truthy() {
            self.lookup(&stand).or(entry)
        } else {
            entry
        })
    }
    async fn fail(&self, id: EntryId, where_: Value, error: Value) -> Result<()> {
        if self.entry(id)?.phase.failed().truthy() {
            return Ok(());
        }
        let at = where_.clone();
        self.enter(id, |phase| phase.fail(at)).await?;
        if error.truthy() && self.get(error.clone(), "message").await?.truthy() {
            self.action(Effect::DatasetError {
                element: self.entry(id)?.element,
                error: error.clone(),
            })
            .await?;
        }
        let load = is(&where_, "load");
        let message = if load {
            join_text(&[self.meta(id, "label").await?, text(" could not load")])?
        } else {
            join_text(&[
                text("Scene \""),
                self.meta(id, "id").await?,
                text("\" failed in "),
                where_.clone(),
                text("; it is paused until you return to it."),
            ])?
        };
        self.action(Effect::Log {
            message,
            error: error.clone(),
        })
        .await?;
        // An automatic retry that fails again adds no notice: the first failure gave it.
        let retrying = self.entry(id)?.retry.used > 0;
        if load && !retrying && self.value(Effect::HasLoadNotice).await?.truthy() {
            if let Err(failure) = self
                .action(Effect::LoadNotice {
                    entry: self.entry(id)?.object,
                    error,
                })
                .await
            {
                match failure {
                    Failure::Host(error) if !self.state.borrow().disposed => {
                        let message = join_text(&[
                            text("Scene \""),
                            self.meta(id, "id").await?,
                            text("\" load notice failed"),
                        ])?;
                        self.action(Effect::Log { message, error }).await?;
                    }
                    other => return Err(other),
                }
            }
        }
        Ok(())
    }
    async fn guard(&self, id: EntryId, where_: Value, call: SceneCall) -> Result<Value> {
        let Some(scene) = self.entry(id)?.phase.callable().cloned() else {
            return Ok(Value::Undefined);
        };
        match self.value(Effect::Call { scene, call }).await {
            Ok(value) => Ok(value),
            Err(Failure::Host(error)) if !self.state.borrow().disposed => {
                self.fail(id, where_, error).await?;
                Ok(Value::Undefined)
            }
            Err(error) => Err(error),
        }
    }
    fn retire(&self, entry: EntryId, scene: Value, element: Value) -> Result<u32> {
        if !scene.truthy() && !element.truthy() {
            return Ok(0);
        }
        let mut s = self.state.borrow_mut();
        s.next_retirement = s.next_retirement.checked_add(1).ok_or(Failure::Exhausted)?;
        let token = s.next_retirement;
        s.retiring.insert(
            token,
            Retirement {
                entry,
                scene,
                element,
            },
        );
        Ok(token)
    }
    fn consume_retirement(&self, token: Option<u32>, scene: bool) {
        if let Some(token) = token {
            let mut s = self.state.borrow_mut();
            if let Some(retired) = s.retiring.get_mut(&token) {
                if scene {
                    retired.scene = Value::Null;
                } else {
                    retired.element = Value::Null;
                }
                if !retired.scene.truthy() && !retired.element.truthy() {
                    s.retiring.remove(&token);
                }
            }
        }
    }
    async fn destroy(
        &self,
        id: EntryId,
        scene: Value,
        element: Value,
        retirement: Option<u32>,
    ) -> Result<()> {
        self.consume_retirement(retirement, true);
        if let Err(failure) = self.action(Effect::DisposeScene(scene)).await {
            match failure {
                Failure::Host(error) if !self.state.borrow().disposed || self.cleanup => {
                    let message = join_text(&[
                        text("Scene \""),
                        self.meta(id, "id").await?,
                        text("\" failed to dispose"),
                    ])?;
                    self.action(Effect::Log { message, error }).await?;
                }
                other => return Err(other),
            }
        }
        self.consume_retirement(retirement, false);
        self.action(Effect::ReleaseContext(element)).await
    }
    async fn reset(&self, id: EntryId) -> Result<()> {
        let e = self.entry(id)?;
        if e.abort.truthy() {
            self.action(Effect::Abort(e.abort)).await?;
            self.set(id, StateField::Abort, Value::Null).await?;
        }
        // The instance is retired and the phase emptied in one step, so an
        // interruption after this point leaves only the retirement receipt.
        let scene = e.phase.instance().clone();
        let retirement = self.retire(id, scene.clone(), e.element.clone())?;
        self.enter(id, |_| Phase::Idle).await?;
        if !e.element.truthy() {
            return Ok(());
        }
        if self.meta(id, "adopt").await?.truthy() {
            self.consume_retirement(Some(retirement), false);
            self.action(Effect::ClearDatasetError(e.element)).await?;
            self.destroy(id, scene, Value::Null, Some(retirement))
                .await?;
            return Ok(());
        }
        let new = self.value(Effect::MakeCanvas { entry: id }).await?;
        self.set(id, StateField::Element, new.clone()).await?;
        self.action(Effect::Replace {
            old: e.element.clone(),
            new,
        })
        .await?;
        self.destroy(id, scene, e.element, Some(retirement)).await
    }
    async fn watch(&self, id: EntryId, scene: Value) -> Result<()> {
        let ready = if scene.truthy() {
            self.get(scene.clone(), "ready").await?
        } else {
            scene.clone()
        };
        if self.meta(id, "awaitReady").await?.truthy()
            || !ready.truthy()
            || !self.value(Effect::Thenable(ready.clone())).await?.truthy()
        {
            return Ok(());
        }
        self.action(Effect::Watch {
            entry: id,
            scene,
            ready,
        })
        .await
    }
    async fn attach(&self, id: EntryId) -> Result<()> {
        let on = self.active().await? == Some(id);
        self.enter(id, Phase::attach).await?;
        self.guard(id, text("setActive"), SceneCall::SetActive(on))
            .await?;
        if on && self.meta(id, "replay").await?.truthy() {
            self.guard(id, text("noteOn"), SceneCall::Replay { on_load: true })
                .await?;
        }
        Ok(())
    }
    async fn invoke_load(&self, id: EntryId, element: Value) -> Result<Value> {
        let e = self.entry(id)?;
        let method = self.get(e.object.clone(), "load").await?;
        let abort = self.value(Effect::MakeAbort).await?;
        self.set(id, StateField::Abort, abort.clone()).await?;
        let host = self
            .value(Effect::BuildLoadHost {
                entry: id,
                element,
                abort,
            })
            .await?;
        self.value(Effect::InvokeLoad {
            entry: e.object,
            method,
            host,
        })
        .await
    }
    async fn load(&self, id: EntryId) -> Result<()> {
        let element = self.entry(id)?.element;
        let mut result = match self.invoke_load(id, element.clone()).await {
            Ok(value) => value,
            Err(Failure::Host(error)) if !self.state.borrow().disposed => {
                self.fail(id, text("load"), error).await?;
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let asynchronous =
            result.truthy() && self.value(Effect::Thenable(result.clone())).await?.truthy();
        if !asynchronous && !self.meta(id, "awaitReady").await?.truthy() {
            let scene = result.clone();
            self.enter(id, |phase| phase.resolved(scene)).await?;
            self.watch(id, result).await?;
            self.attach(id).await?;
            return Ok(());
        }
        if !asynchronous {
            result = self.value(Effect::Resolve(result)).await?;
        }
        let pending = self
            .value(Effect::LoadChain {
                entry: id,
                result,
                element,
            })
            .await?;
        let chain = pending.clone();
        self.enter(id, |_| Phase::Loading { chain }).await?;
        self.action(Effect::ObservePending(pending)).await
    }
    async fn revive(&self, id: EntryId) -> Result<()> {
        let count = self.entry(id)?.revival.used;
        if count >= REVIVE_BUDGET {
            let error = self.value(Effect::RepeatedLossError).await?;
            return self.fail(id, text("webglcontextlost"), error).await;
        }
        self.set(id, StateField::Revived, Value::Number(f64::from(count + 1)))
            .await?;
        self.reset(id).await?;
        self.load(id).await
    }
    /// A frame drawn live counts toward earning the revival budget back.
    async fn healthy(&self, id: EntryId, seconds: f64) -> Result<()> {
        let refill = {
            let mut state = self.state.borrow_mut();
            let Some(e) = state.data.get_mut(&id.0) else {
                return Ok(());
            };
            if e.retry.used > 0 && matches!(e.phase, Phase::Live { .. }) {
                if seconds.is_finite() && seconds > 0.0 {
                    e.retry.healthy += seconds.min(REVIVE_FRAME_CAP);
                }
                if e.retry.healthy >= REVIVE_REFILL_SECONDS {
                    e.retry = Retry::default();
                }
            }
            if e.revival.used == 0 || !matches!(e.phase, Phase::Live { .. }) {
                return Ok(());
            }
            if seconds.is_finite() && seconds > 0.0 {
                e.revival.healthy += seconds.min(REVIVE_FRAME_CAP);
            }
            e.revival.healthy >= REVIVE_REFILL_SECONDS
        };
        if refill {
            self.set(id, StateField::Revived, Value::Number(0.0))
                .await?;
        }
        Ok(())
    }
    /// The scene shown (the one `sync` last turned on) that failed waits out its
    /// back-off frame by frame, then is reset and loaded again. Pure bookkeeping
    /// until an attempt is due: no host effect is asked for before then.
    async fn retry(&self, seconds: f64) -> Result<()> {
        let due = {
            let mut state = self.state.borrow_mut();
            let mut due = None;
            for (key, e) in state.data.iter_mut() {
                if !e.on || !e.element.truthy() || !matches!(e.phase, Phase::Failed { .. }) {
                    continue;
                }
                let Some(&delay) = RETRY_DELAYS.get(e.retry.used as usize) else {
                    continue;
                };
                if seconds.is_finite() && seconds > 0.0 {
                    e.retry.waited += seconds.min(REVIVE_FRAME_CAP);
                }
                if e.retry.waited >= delay && due.is_none() {
                    e.retry.used += 1;
                    e.retry.waited = 0.0;
                    e.retry.healthy = 0.0;
                    due = Some(EntryId(*key));
                }
            }
            due
        };
        if let Some(id) = due {
            self.reset(id).await?;
            self.load(id).await?;
        }
        Ok(())
    }
    async fn governor(&self, id: Option<EntryId>) -> Result<Value> {
        if self.state.borrow().disposing_quality {
            return Ok(Value::Null);
        }
        let Some(id) = id else {
            return Ok(Value::Null);
        };
        if !self.meta(id, "quality").await?.truthy()
            || !self.value(Effect::HasGovernor).await?.truthy()
        {
            return Ok(Value::Null);
        }
        let current = self.entry(id)?.governor;
        if current.truthy() {
            return Ok(current);
        }
        let value = self
            .value(Effect::MakeGovernor(self.entry(id)?.object))
            .await?;
        self.set(id, StateField::Governor, value.clone()).await?;
        Ok(value)
    }
    async fn dispose_quality(&self) -> Result<()> {
        if self.state.borrow().disposing_quality {
            return Ok(());
        }
        self.state.borrow_mut().disposing_quality = true;
        let result = async {
            let entries = self.state.borrow().entries.clone();
            let mut governors = vec![];
            for id in entries {
                governors.push(self.entry(id)?.governor);
                self.set(id, StateField::Governor, Value::Null).await?;
            }
            let mut first = None;
            for governor in governors {
                if let Err(error) = self.action(Effect::DisposeGovernor(governor)).await {
                    if first.is_none() {
                        first = Some(error);
                    }
                }
            }
            if let Some(error) = first {
                Err(error)
            } else {
                Ok(())
            }
        }
        .await;
        self.state.borrow_mut().disposing_quality = false;
        result
    }
    async fn sync(&self) -> Result<()> {
        let current = self.active().await?;
        let length = self.state.borrow().entries.len();
        for index in 0..length {
            let id = self.state.borrow().entries[index];
            let e = self.entry(id)?;
            if !e.element.truthy() {
                continue;
            }
            let on = Some(id) == current;
            let entered = on && !e.on;
            let left = !on && e.on;
            if entered || left {
                // Entering (or leaving) a scene starts a fresh set of automatic retries.
                if let Some(e) = self.state.borrow_mut().data.get_mut(&id.0) {
                    e.retry = Retry::default();
                }
            }
            self.set(id, StateField::On, Value::Bool(on)).await?;
            let e = self.entry(id)?;
            if left && e.phase.unattached_load() && !self.meta(id, "adopt").await?.truthy() {
                self.reset(id).await?;
                continue;
            }
            if entered && self.entry(id)?.governor.truthy() {
                self.action(Effect::RestartGovernor(self.entry(id)?.governor))
                    .await?;
            }
            let e = self.entry(id)?;
            let stale = e.phase.stale();
            if (e.phase.failed().truthy() || stale) && (!on || entered) {
                self.reset(id).await?;
            } else if on && stale {
                self.revive(id).await?;
                continue;
            }
            let e = self.entry(id)?;
            if on && e.phase == Phase::Idle {
                self.load(id).await?;
            } else if e.phase.instance().truthy() {
                self.guard(id, text("setActive"), SceneCall::SetActive(on))
                    .await?;
                if entered
                    && self.entry(id)?.phase.attached()
                    && is(&self.meta(id, "replay").await?, "enter")
                {
                    self.guard(id, text("noteOn"), SceneCall::Replay { on_load: false })
                        .await?;
                }
            }
        }
        if let Some(id) = current {
            let recent = self.state.borrow().recent.clone();
            let mut next = vec![];
            for previous in recent {
                if !same(&previous, &self.meta(id, "id").await?) {
                    next.push(previous);
                }
            }
            next.insert(0, self.meta(id, "id").await?);
            self.state.borrow_mut().recent = next;
        }
        let recent = self.state.borrow().recent.clone();
        let mut cold = vec![];
        for value in recent {
            let id = self.lookup(&value).ok_or(Failure::MissingEntry)?;
            if Some(id) != current && self.meta(id, "gl").await?.truthy() {
                cold.push(value);
            }
        }
        let start = slice_start(self.state.borrow().warm, cold.len());
        for value in cold.into_iter().skip(start) {
            let id = self.lookup(&value).ok_or(Failure::MissingEntry)?;
            if !self.meta(id, "keep").await?.truthy() {
                if self.entry(id)?.phase != Phase::Idle {
                    self.reset(id).await?;
                }
            }
        }
        Ok(())
    }
    async fn frame(&self, seconds: f64) -> Result<Value> {
        self.retry(seconds).await?;
        let Some(id) = self.drawing().await? else {
            return Ok(Value::Bool(false));
        };
        if Some(id) != self.active().await? && self.entry(id)?.phase == Phase::Idle {
            self.load(id).await?;
        }
        if self.entry(id)?.phase.stale() {
            self.revive(id).await?;
        }
        let governor = self.governor(Some(id)).await?;
        if governor.truthy() {
            let before = self.get(governor.clone(), "scale").await?;
            self.action(Effect::SampleGovernor {
                governor: governor.clone(),
                ms: seconds * 1000.0,
            })
            .await?;
            if !same(&self.get(governor.clone(), "scale").await?, &before) {
                self.guard(
                    id,
                    text("setRenderScale"),
                    SceneCall::SetRenderScale { governor },
                )
                .await?;
            }
        }
        self.guard(id, text("frame"), SceneCall::Frame(seconds))
            .await?;
        self.healthy(id, seconds).await?;
        Ok(Value::Bool(true))
    }
    async fn shutdown(&self) -> Result<()> {
        if self.state.borrow().disposed {
            return Ok(());
        }
        self.state.borrow_mut().disposed = true;
        let entries = self.state.borrow().entries.clone();
        let mut first = None;
        for id in entries {
            let e = self.entry(id)?;
            let adopt = self.meta(id, "adopt").await;
            let terminal = async {
                if e.abort.truthy() {
                    self.action(Effect::Abort(e.abort.clone())).await?;
                }
                Ok(())
            }
            .await;
            if let Err(error) = terminal {
                if first.is_none() {
                    first = Some(error);
                }
            }
            if let Err(error) = self.enter(id, |_| Phase::Idle).await {
                if first.is_none() {
                    first = Some(error);
                }
            }
            for (field, value) in [
                (StateField::Abort, Value::Null),
                (StateField::On, Value::Bool(false)),
            ] {
                if let Err(error) = self.set(id, field, value).await {
                    if first.is_none() {
                        first = Some(error);
                    }
                }
            }
            let element = match adopt {
                Ok(value) if value.truthy() => Value::Null,
                Ok(_) => {
                    let retiring = self
                        .state
                        .borrow()
                        .retiring
                        .values()
                        .any(|retired| same(&retired.element, &e.element));
                    if retiring {
                        Value::Null
                    } else {
                        e.element.clone()
                    }
                }
                Err(error) => {
                    if first.is_none() {
                        first = Some(error);
                    }
                    Value::Null
                }
            };
            // Explicit shutdown attempts scene and context cleanup independently,
            // even if the ordinary reset destroy path would propagate a log error.
            if let Err(error) = self
                .action(Effect::DisposeScene(e.phase.instance().clone()))
                .await
            {
                if first.is_none() {
                    first = Some(error);
                }
            }
            if let Err(error) = self.action(Effect::ReleaseContext(element)).await {
                if first.is_none() {
                    first = Some(error);
                }
            }
        }
        // A reset can be interrupted after its scene was removed from the live
        // entry but before its old surface was replaced/destroyed. Those native
        // retirement receipts remain owned until the corresponding attempt.
        let retired: Vec<_> = self.state.borrow().retiring.keys().copied().collect();
        for token in retired {
            let Some(retired) = self.state.borrow().retiring.get(&token).cloned() else {
                continue;
            };
            let adopt = self.meta(retired.entry, "adopt").await;
            self.consume_retirement(Some(token), true);
            if let Err(error) = self.action(Effect::DisposeScene(retired.scene)).await {
                if first.is_none() {
                    first = Some(error);
                }
            }
            self.consume_retirement(Some(token), false);
            let element = match adopt {
                Ok(value) if value.truthy() => Value::Null,
                Ok(_) => retired.element,
                Err(error) => {
                    if first.is_none() {
                        first = Some(error);
                    }
                    Value::Null
                }
            };
            if let Err(error) = self.action(Effect::ReleaseContext(element)).await {
                if first.is_none() {
                    first = Some(error);
                }
            }
        }
        if let Err(error) = self.dispose_quality().await {
            if first.is_none() {
                first = Some(error);
            }
        }
        let mut s = self.state.borrow_mut();
        s.entries.clear();
        s.by_id.clear();
        s.recent.clear();
        s.data.clear();
        s.retiring.clear();
        drop(s);
        if let Some(error) = first {
            Err(error)
        } else {
            Ok(())
        }
    }
    async fn execute(&self, command: Command) -> Result<Outcome> {
        self.check()?;
        match command {
            Command::Define(spec) => {
                let id = {
                    let mut s = self.state.borrow_mut();
                    s.next = s.next.checked_add(1).ok_or(Failure::Exhausted)?;
                    EntryId(s.next)
                };
                let object = self
                    .value(Effect::Define {
                        entry: id,
                        spec,
                        defaults: default_fields(),
                    })
                    .await?;
                if same(
                    &self.get(object.clone(), "replay").await?,
                    &Value::Bool(true),
                ) {
                    self.action(Effect::Set {
                        object: object.clone(),
                        key: "replay".into(),
                        value: text("enter"),
                    })
                    .await?;
                }
                // entries.push precedes the id lookup used by byId[e.id] assignment.
                {
                    let mut s = self.state.borrow_mut();
                    s.entries.push(id);
                    s.data.insert(id.0, Entry::new(object.clone()));
                }
                let name = self.get(object.clone(), "id").await?;
                let mut s = self.state.borrow_mut();
                if let Some((_, value)) = s.by_id.iter_mut().find(|(key, _)| same(key, &name)) {
                    *value = id;
                } else {
                    s.by_id.push((name, id));
                }
                return Ok(Outcome::Defined { entry: id, object });
            }
            Command::Mount => {
                let length = self.state.borrow().entries.len();
                for index in 0..length {
                    let id = self.state.borrow().entries[index];
                    if self.entry(id)?.element.truthy() {
                        continue;
                    }
                    let adopt = self.meta(id, "adopt").await?;
                    if adopt.truthy() {
                        let value = self.value(Effect::Adopt(self.entry(id)?.object)).await?;
                        self.set(id, StateField::Element, value).await?;
                    } else {
                        let value = self.value(Effect::MakeCanvas { entry: id }).await?;
                        self.set(id, StateField::Element, value.clone()).await?;
                        self.action(Effect::Mount(value)).await?;
                    }
                }
            }
            Command::Sync => self.sync().await?,
            Command::Frame(seconds) => return Ok(Outcome::Value(self.frame(seconds).await?)),
            Command::NoteOn(note) => {
                if let Some(id) = self.active().await? {
                    self.guard(id, text("noteOn"), SceneCall::NoteOn(note))
                        .await?;
                }
            }
            Command::NoteOff(midi) => {
                let length = self.state.borrow().entries.len();
                for index in 0..length {
                    let id = self.state.borrow().entries[index];
                    self.guard(id, text("noteOff"), SceneCall::NoteOff(midi))
                        .await?;
                }
            }
            Command::Move { midi, x, y } => {
                if let Some(id) = self.active().await? {
                    self.guard(id, text("move"), SceneCall::Move { midi, x, y })
                        .await?;
                }
            }
            Command::Pointer { x, y, event } => {
                let id = self.active().await?;
                let claimed = if let Some(id) = id {
                    self.guard(id, text("pointer"), SceneCall::Pointer { x, y, event })
                        .await?
                        .truthy()
                } else {
                    false
                };
                return Ok(Outcome::Pointer(if claimed { id } else { None }));
            }
            Command::PointerMove { entry, x, y, event } => {
                self.guard(
                    entry,
                    text("pointer"),
                    SceneCall::PointerMove { x, y, event },
                )
                .await?;
            }
            Command::PointerUp { entry, event } => {
                self.guard(entry, text("pointer"), SceneCall::PointerUp(event))
                    .await?;
            }
            Command::Action { id, name, args } => {
                let value = if let Some(entry) = self.lookup(&id) {
                    self.guard(entry, name.clone(), SceneCall::Action { name, args })
                        .await?
                } else {
                    Value::Undefined
                };
                return Ok(Outcome::Value(value));
            }
            Command::Active => return Ok(Outcome::Entry(self.active().await?)),
            Command::Drawing => return Ok(Outcome::Entry(self.drawing().await?)),
            Command::Ready => {
                return Ok(Outcome::Value(Value::Bool(match self.active().await? {
                    Some(id) => self.ready_of(id).await?,
                    None => true,
                })))
            }
            Command::Settled => {
                let original = self.active().await?;
                let ready = match self.active().await? {
                    Some(id) => self.ready_of(id).await?,
                    None => true,
                };
                let failed = if let Some(id) = original {
                    self.entry(id)?.phase.failed().truthy()
                } else {
                    false
                };
                return Ok(Outcome::Value(Value::Bool(ready || failed)));
            }
            Command::Capture => {
                let Some(id) = self.drawing().await? else {
                    return Ok(Outcome::Value(Value::Null));
                };
                let capture = self.meta(id, "capture").await?;
                let mut cadence = if capture.truthy() {
                    let capture = self.meta(id, "capture").await?;
                    self.get(capture, "cadence").await?
                } else {
                    capture
                };
                if !cadence.truthy() {
                    cadence = text("display");
                }
                return Ok(Outcome::Capture {
                    entry: id,
                    canvas: self.entry(id)?.element,
                    cadence,
                });
            }
            Command::CaptureFrame { entry, cadence } => {
                let value = if is(&cadence, "film") {
                    self.guard(entry, text("filmFrame"), SceneCall::FilmFrame)
                        .await?
                } else {
                    Value::Null
                };
                return Ok(Outcome::Value(value));
            }
            Command::IsActive(name) => {
                let value = if let Some(id) = self.active().await? {
                    same(&self.meta(id, "id").await?, &name)
                } else {
                    false
                };
                return Ok(Outcome::Value(Value::Bool(value)));
            }
            Command::Instance(name) => {
                return Ok(Outcome::Value(
                    self.lookup(&name)
                        .map(|id| {
                            self.entry(id).map(|e| {
                                let scene = e.phase.instance();
                                if scene.truthy() {
                                    scene.clone()
                                } else {
                                    Value::Null
                                }
                            })
                        })
                        .transpose()?
                        .unwrap_or(Value::Null),
                ))
            }
            Command::Canvas(name) => {
                return Ok(Outcome::Value(
                    self.lookup(&name)
                        .map(|id| self.entry(id).map(|e| e.element))
                        .transpose()?
                        .unwrap_or(Value::Null),
                ))
            }
            Command::Stats(name) => {
                let scene = self
                    .lookup(&name)
                    .map(|id| self.entry(id).map(|e| e.phase.instance().clone()))
                    .transpose()?
                    .unwrap_or(Value::Null);
                return Ok(Outcome::Value(if scene.truthy() {
                    self.get(scene, "stats").await?
                } else {
                    Value::Undefined
                }));
            }
            Command::Loaded(name) => {
                let value = if let Some(id) = self.lookup(&name) {
                    let e = self.entry(id)?;
                    if e.phase.chain().truthy() {
                        e.phase.chain().clone()
                    } else if e.phase.instance().truthy() {
                        self.value(Effect::Resolve(e.phase.instance().clone()))
                            .await?
                    } else {
                        Value::Null
                    }
                } else {
                    Value::Null
                };
                return Ok(Outcome::Value(value));
            }
            Command::Dispose(name) => {
                if let Some(id) = self.lookup(&name) {
                    if Some(id) != self.active().await? {
                        self.reset(id).await?;
                    }
                }
            }
            Command::DisposeQuality => self.dispose_quality().await?,
            Command::Quality { entry, cap } => {
                let id = match entry {
                    Some(id) => Some(id),
                    None => self.active().await?,
                };
                let g = self.governor(id).await?;
                let scale = if g.truthy() {
                    self.get(g, "scale").await?
                } else {
                    Value::Number(1.0)
                };
                let value = if let Some(cap) = cap {
                    let Value::Number(scale) = scale else {
                        return Err(Failure::InvalidReply);
                    };
                    Value::Number(cap * scale)
                } else {
                    scale
                };
                return Ok(Outcome::Value(value));
            }
            Command::State => {
                let ids = self.state.borrow().entries.clone();
                let mut result = vec![];
                for id in ids {
                    let name = self.meta(id, "id").await?;
                    let e = self.entry(id)?;
                    let recent_name = self.meta(id, "id").await?;
                    let recent = self
                        .state
                        .borrow()
                        .recent
                        .iter()
                        .position(|v| same(v, &recent_name))
                        .map_or(-1, |v| v as i32);
                    result.push(EntrySnapshot {
                        id: name,
                        loaded: e.phase.instance().truthy(),
                        loading: matches!(e.phase, Phase::Loading { .. }),
                        failed: e.phase.failed(),
                        stale: e.phase.stale(),
                        active: e.on,
                        recent,
                    });
                }
                return Ok(Outcome::States(result));
            }
            Command::ContextLost { entry, element } => {
                let e = self.entry(entry)?;
                let live = matches!(e.phase, Phase::Resolved { .. } | Phase::Live { .. });
                if same(&e.element, &element) && live && e.phase.instance().truthy() {
                    let attached = e.phase.attached();
                    self.enter(entry, |phase| Phase::Stale {
                        chain: phase.chain().clone(),
                        scene: phase.instance().clone(),
                        attached,
                    })
                    .await?;
                    let warning = join_text(&[
                        text("Scene \""),
                        self.meta(entry, "id").await?,
                        text("\" lost its WebGL context; it will reload."),
                    ])?;
                    self.action(Effect::Warn(warning)).await?;
                }
            }
            Command::LoadResolved {
                entry,
                pending,
                scene,
                element,
            } => {
                if !same(self.entry(entry)?.phase.chain(), &pending) {
                    self.destroy(entry, scene.clone(), element, None).await?;
                    return Ok(Outcome::Value(scene));
                }
                let resolved = scene.clone();
                self.enter(entry, |phase| phase.resolved(resolved)).await?;
                self.watch(entry, scene.clone()).await?;
                return Ok(Outcome::Value(
                    if self.meta(entry, "awaitReady").await?.truthy() {
                        self.value(Effect::ReadyPromise(scene)).await?
                    } else {
                        scene
                    },
                ));
            }
            Command::LoadAttached { entry, pending } => {
                if same(self.entry(entry)?.phase.chain(), &pending) {
                    self.attach(entry).await?;
                }
            }
            Command::LoadRejected {
                entry,
                pending,
                error,
            } => {
                if same(self.entry(entry)?.phase.chain(), &pending) {
                    self.fail(entry, text("load"), error).await?;
                }
            }
            Command::WatchRejected {
                entry,
                scene,
                error,
            } => {
                if same(self.entry(entry)?.phase.instance(), &scene) {
                    self.fail(entry, text("load"), error).await?;
                }
            }
            Command::Shutdown => self.shutdown().await?,
        }
        Ok(Outcome::None)
    }
}
fn slice_start(start: f64, length: usize) -> usize {
    if start.is_nan() || start == 0.0 {
        return 0;
    }
    if start >= length as f64 {
        return length;
    }
    if start <= -(length as f64) {
        return 0;
    }
    if start < 0.0 {
        (length as f64 + start.trunc()) as usize
    } else {
        start.trunc() as usize
    }
}

// Import-free JSON marshalling of typed commands and scalar host references.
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
    states: BTreeMap<u32, SceneRegistry>,
    buffers: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn id(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Input {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_scene_registry_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_scene_registry_new(warm: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.id() else {
            return 0;
        };
        r.states.insert(id, SceneRegistry::new(warm));
        id
    })
}
#[no_mangle]
pub extern "C" fn note_scene_registry_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(state) = r.states.remove(&id) {
            state.invalidate();
        }
        r.buffers.retain(|_, buffer| buffer.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_scene_registry_request(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if !r.states.contains_key(&owner) {
            return 0;
        }
        let Some(id) = r.id() else {
            return 0;
        };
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
pub extern "C" fn note_scene_registry_input(id: u32, len: u32) -> usize {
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
pub extern "C" fn note_scene_registry_step(id: u32) -> u32 {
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
        buffer.output = serde_json::to_vec(&result).expect("scene registry wire values serialize");
        r.buffers.insert(id, buffer);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_scene_registry_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |v| v.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_scene_registry_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |v| v.output.len()))
}
#[no_mangle]
pub extern "C" fn note_scene_registry_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_scene_registry_roots(id: u32, buffer: u32) -> u32 {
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
pub extern "C" fn note_scene_registry_live_states() -> usize {
    REGISTRY.with(|r| r.borrow().states.len())
}
#[no_mangle]
pub extern "C" fn note_scene_registry_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    fn reference(id: u32) -> Value {
        Value::Reference(HostReference { id, truthy: true })
    }
    #[derive(Default)]
    struct NativeHost {
        objects: BTreeMap<u32, BTreeMap<String, Value>>,
        next: u32,
        ground: String,
        calls: Vec<(Value, SceneCall)>,
        disposed: Vec<Value>,
        replaced: usize,
        loss: Vec<Value>,
        logs: usize,
        load_fail: bool,
        frame_fail: bool,
    }
    impl NativeHost {
        fn object(&mut self, fields: Vec<(&str, Value)>) -> Value {
            self.next += 1;
            self.objects.insert(
                self.next,
                fields.into_iter().map(|(k, v)| (k.into(), v)).collect(),
            );
            reference(self.next)
        }
        fn field(&self, object: &Value, key: &str) -> Value {
            if let Value::Reference(r) = object {
                self.objects
                    .get(&r.id)
                    .and_then(|v| v.get(key))
                    .cloned()
                    .unwrap_or(Value::Undefined)
            } else {
                Value::Undefined
            }
        }
        fn write(&mut self, object: &Value, key: &str, value: Value) {
            let Value::Reference(r) = object else {
                panic!("native host expected an owned handle")
            };
            self.objects
                .get_mut(&r.id)
                .unwrap()
                .insert(key.into(), value);
        }
        fn define(&mut self, registry: &SceneRegistry, id: &str) -> EntryId {
            let spec = self.object(vec![
                ("id", text(id)),
                ("label", text(id)),
                ("gl", text("webgl2")),
                ("load", reference(10_000)),
            ]);
            match registry.run(Command::Define(spec), self).unwrap() {
                Outcome::Defined { entry, .. } => entry,
                _ => panic!("definition"),
            }
        }
        fn go(&mut self, registry: &SceneRegistry, id: &str) {
            self.ground = id.into();
            registry.run(Command::Sync, self).unwrap();
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            match effect {
                Effect::Define { spec, defaults, .. } => {
                    let Value::Reference(r) = spec else {
                        panic!("spec")
                    };
                    let spec = self.objects[&r.id].clone();
                    let object = self.object(vec![]);
                    for (k, v) in defaults {
                        self.write(&object, &k, v);
                    }
                    for (k, v) in spec {
                        self.write(&object, &k, v);
                    }
                    self.write(&object, "adopt", Value::Null);
                    Reply::Value(object)
                }
                Effect::Get { object, key } => Reply::Value(self.field(&object, &key)),
                Effect::Set { object, key, value } => {
                    self.write(&object, &key, value);
                    Reply::None
                }
                Effect::Commit { .. } => Reply::None,
                Effect::Ground => Reply::Value(text(&self.ground)),
                Effect::MatchesGround { entry, ground } => {
                    Reply::Value(Value::Bool(same(&self.field(&entry, "id"), &ground)))
                }
                Effect::OptionFallback => Reply::Value(Value::Undefined),
                Effect::MakeCanvas { .. } | Effect::MakeAbort => Reply::Value(self.object(vec![])),
                Effect::BuildLoadHost { element, .. } => Reply::Value(element),
                Effect::InvokeLoad { .. } => {
                    if self.load_fail {
                        Reply::Thrown(text("failure"))
                    } else {
                        Reply::Value(self.object(vec![]))
                    }
                }
                Effect::Thenable(_) => Reply::Value(Value::Bool(false)),
                Effect::Call { scene, call } => {
                    let fail = self.frame_fail && matches!(call, SceneCall::Frame(_));
                    self.calls.push((scene, call));
                    if fail {
                        Reply::Thrown(text("frame failure"))
                    } else {
                        Reply::Value(Value::Undefined)
                    }
                }
                Effect::DisposeScene(scene) => {
                    if scene.truthy() {
                        self.disposed.push(scene);
                    }
                    Reply::None
                }
                Effect::ReleaseContext(element) => {
                    if element.truthy() {
                        self.loss.push(element);
                    }
                    Reply::None
                }
                Effect::Replace { .. } => {
                    self.replaced += 1;
                    Reply::None
                }
                Effect::HasGovernor | Effect::HasLoadNotice => Reply::Value(Value::Bool(false)),
                Effect::Log { .. } => {
                    self.logs += 1;
                    Reply::None
                }
                Effect::RepeatedLossError => Reply::Value(text("repeated context loss")),
                Effect::Resolve(value) => Reply::Value(value),
                Effect::DatasetReady(_) => Reply::Value(Value::Bool(false)),
                Effect::Mount(_)
                | Effect::Abort(_)
                | Effect::ClearDatasetError(_)
                | Effect::DisposeGovernor(_)
                | Effect::Warn(_) => Reply::None,
                other => panic!("unexpected native effect {other:?}"),
            }
        }
    }
    #[test]
    fn native_lazy_routing_and_warm_retirement() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        for id in ["a", "b", "c"] {
            host.define(&registry, id);
        }
        registry.run(Command::Mount, &mut host).unwrap();
        assert!(host.calls.is_empty());
        host.go(&registry, "a");
        let a = registry
            .run(Command::Instance(text("a")), &mut host)
            .unwrap();
        assert!(matches!(a, Outcome::Value(Value::Reference(_))));
        registry
            .run(Command::NoteOn(reference(50_000)), &mut host)
            .unwrap();
        assert!(
            matches!(host.calls.last(),Some((_,SceneCall::NoteOn(Value::Reference(r)))) if r.id==50_000)
        );
        host.go(&registry, "b");
        host.go(&registry, "c");
        assert_eq!(host.disposed.len(), 1);
        assert_eq!(host.replaced, 1);
        assert_eq!(host.loss.len(), 1);
        assert_eq!(
            registry
                .run(Command::Instance(text("a")), &mut host)
                .unwrap(),
            Outcome::Value(Value::Null)
        );
        registry.run(Command::Shutdown, &mut host).unwrap();
        assert_eq!(host.disposed.len(), 3);
        assert!(registry.references().is_empty());
    }
    #[test]
    fn failure_commits_before_retry_and_keeps_other_scenes_live() {
        let registry = SceneRegistry::new(f64::INFINITY);
        let mut host = NativeHost::default();
        host.define(&registry, "a");
        host.define(&registry, "b");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "b");
        host.go(&registry, "a");
        host.frame_fail = true;
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        assert_eq!(host.logs, 1);
        let before = host.calls.len();
        registry.run(Command::NoteOff(60.0), &mut host).unwrap();
        assert_eq!(host.calls.len(), before + 1);
        host.frame_fail = false;
        host.go(&registry, "b");
        host.go(&registry, "a");
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        assert_eq!(host.logs, 1);
        assert_eq!(host.disposed.len(), 1);
    }
    #[test]
    fn late_resolution_uses_captured_pending_and_surface() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let id = host.define(&registry, "a");
        registry
            .state
            .borrow_mut()
            .data
            .get_mut(&id.0)
            .unwrap()
            .phase = Phase::Loading {
            chain: reference(100),
        };
        let scene = reference(101);
        let old = reference(102);
        let result = registry
            .run(
                Command::LoadResolved {
                    entry: id,
                    pending: reference(99),
                    scene: scene.clone(),
                    element: old.clone(),
                },
                &mut host,
            )
            .unwrap();
        assert_eq!(result, Outcome::Value(scene.clone()));
        assert_eq!(host.disposed, vec![scene]);
        assert_eq!(host.loss, vec![old]);
        assert_eq!(
            registry
                .run(Command::Instance(text("a")), &mut host)
                .unwrap(),
            Outcome::Value(Value::Null)
        );
    }
    #[test]
    fn context_retry_budget_is_retained_across_resets() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let id = host.define(&registry, "a");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        for _ in 0..4 {
            let element = registry.state.borrow().data[&id.0].element.clone();
            registry
                .run(Command::ContextLost { entry: id, element }, &mut host)
                .unwrap();
            registry.run(Command::Frame(0.01), &mut host).unwrap();
        }
        let entry = registry.state.borrow().data[&id.0].clone();
        assert_eq!(entry.revival.used, 3);
        assert!(is(&entry.phase.failed(), "webglcontextlost"));
        assert!(!entry.phase.stale());
        assert_eq!(host.disposed.len(), 3);
        assert_eq!(host.logs, 1);
    }
    #[test]
    fn a_long_healthy_run_earns_the_revival_budget_back() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let id = host.define(&registry, "a");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        let lose = |host: &mut NativeHost| {
            let element = registry.state.borrow().data[&id.0].element.clone();
            registry
                .run(Command::ContextLost { entry: id, element }, host)
                .unwrap();
            registry.run(Command::Frame(0.016), host).unwrap();
        };
        for _ in 0..3 {
            lose(&mut host);
        }
        assert_eq!(registry.state.borrow().data[&id.0].revival.used, 3);
        // One long hidden frame is not a healthy run.
        registry.run(Command::Frame(3600.0), &mut host).unwrap();
        assert_eq!(registry.state.borrow().data[&id.0].revival.used, 3);
        for _ in 0..(REVIVE_REFILL_SECONDS / 0.1) as usize + 1 {
            registry.run(Command::Frame(0.1), &mut host).unwrap();
        }
        assert_eq!(registry.state.borrow().data[&id.0].revival.used, 0);
        // A fourth loss, an hour into the session, revives instead of pausing the scene.
        lose(&mut host);
        let entry = registry.state.borrow().data[&id.0].clone();
        assert_eq!(entry.revival.used, 1);
        assert!(matches!(entry.phase, Phase::Live { .. }));
        assert_eq!(host.logs, 0);
    }
    #[test]
    fn a_scene_that_fails_while_running_is_never_called_again_and_is_disposed_on_return() {
        let registry = SceneRegistry::new(f64::INFINITY);
        let mut host = NativeHost::default();
        let a = host.define(&registry, "a");
        host.define(&registry, "b");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        host.frame_fail = true;
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        let phase = registry.state.borrow().data[&a.0].phase.clone();
        assert!(matches!(&phase, Phase::Failed { retained, .. } if retained.truthy()));
        assert!(phase.callable().is_none());
        assert!(!phase.attached());
        assert_eq!(
            registry.run(Command::Settled, &mut host).unwrap(),
            Outcome::Value(Value::Bool(true))
        );
        let calls = host.calls.len();
        registry
            .run(Command::NoteOn(reference(50_001)), &mut host)
            .unwrap();
        assert_eq!(host.calls.len(), calls);
        host.frame_fail = false;
        host.go(&registry, "b");
        assert_eq!(registry.state.borrow().data[&a.0].phase, Phase::Idle);
        assert_eq!(host.disposed.len(), 1);
    }
    #[test]
    fn a_failed_load_is_paused_until_the_player_returns_and_then_retries() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let a = host.define(&registry, "a");
        host.define(&registry, "b");
        registry.run(Command::Mount, &mut host).unwrap();
        host.load_fail = true;
        host.go(&registry, "a");
        let failed = |registry: &SceneRegistry| registry.state.borrow().data[&a.0].phase.clone();
        assert!(
            matches!(failed(&registry), Phase::Failed { at, retained, .. } if is(&at, "load") && !retained.truthy())
        );
        let Outcome::States(states) = registry.run(Command::State, &mut host).unwrap() else {
            panic!("states")
        };
        assert!(!states[0].loading && !states[0].loaded && is(&states[0].failed, "load"));
        // Staying, syncing and drawing never retry.
        host.go(&registry, "a");
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        assert_eq!(host.logs, 1);
        host.load_fail = false;
        host.go(&registry, "b");
        host.go(&registry, "a");
        assert!(matches!(failed(&registry), Phase::Live { .. }));
    }
    fn frames(registry: &SceneRegistry, host: &mut NativeHost, seconds: f64, count: usize) {
        for _ in 0..count {
            registry.run(Command::Frame(seconds), host).unwrap();
        }
    }
    fn phase(registry: &SceneRegistry, id: EntryId) -> Phase {
        registry.state.borrow().data[&id.0].phase.clone()
    }
    #[test]
    fn a_scene_that_fails_while_shown_is_retried_after_a_back_off() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let a = host.define(&registry, "a");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        host.frame_fail = true;
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        let replaced = host.replaced;
        // Just under 2 s of frames: still paused, nothing reloaded.
        frames(&registry, &mut host, 0.016, 120);
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        assert_eq!(host.replaced, replaced);
        // Past 2 s the scene is rebuilt on a fresh canvas and drawn again (and fails again: the host still throws).
        frames(&registry, &mut host, 0.016, 10);
        assert_eq!(host.replaced, replaced + 1, "the first retry replaces the canvas");
        assert_eq!(host.disposed.len(), 1, "the failed instance is disposed");
        assert_eq!(host.logs, 2);
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        // The next attempts wait longer: 6 s, then 20 s. A long hidden gap counts at most 0.25 s a frame.
        frames(&registry, &mut host, 5.0, 4);
        assert_eq!(host.replaced, replaced + 1, "a frame counts at most a quarter second toward the back-off");
        let mut waited = 1.0;
        while host.replaced == replaced + 1 {
            registry.run(Command::Frame(0.25), &mut host).unwrap();
            waited += 0.25;
            assert!(waited < 7.0, "the second retry comes after 6 s");
        }
        assert!(waited >= 5.9, "not before 6 s ({waited})");
        let mut waited = 0.0;
        while host.replaced == replaced + 2 {
            registry.run(Command::Frame(0.25), &mut host).unwrap();
            waited += 0.25;
            assert!(waited < 21.0, "the third retry comes after 20 s");
        }
        assert!(waited >= 19.9, "not before 20 s ({waited})");
        assert_eq!(host.replaced, replaced + 3);
        // Attempts spent: today's behaviour, paused until the player returns.
        frames(&registry, &mut host, 0.25, 400);
        assert_eq!(host.replaced, replaced + 3);
        assert_eq!(host.logs, 4);
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        // Returning starts over: it loads at once, and a working scene stays live.
        host.frame_fail = false;
        host.go(&registry, "none");
        host.go(&registry, "a");
        frames(&registry, &mut host, 0.016, 10);
        assert!(matches!(phase(&registry, a), Phase::Live { .. }));
        assert_eq!(registry.state.borrow().data[&a.0].retry, Retry::default());
    }
    #[test]
    fn a_retry_that_works_keeps_the_scene_live_and_a_hidden_failure_is_not_retried() {
        let registry = SceneRegistry::new(f64::INFINITY);
        let mut host = NativeHost::default();
        let a = host.define(&registry, "a");
        let b = host.define(&registry, "b");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        host.frame_fail = true;
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        host.frame_fail = false;
        frames(&registry, &mut host, 0.25, 9);
        assert!(matches!(phase(&registry, a), Phase::Live { .. }), "the scene draws again after 2 s");
        let calls = host.calls.len();
        frames(&registry, &mut host, 0.016, 5);
        assert!(host.calls.len() > calls, "the retried scene is called again");
        assert_eq!(registry.state.borrow().data[&a.0].retry.used, 1);
        // A long healthy run earns the retries back.
        frames(&registry, &mut host, 0.25, 240);
        assert_eq!(registry.state.borrow().data[&a.0].retry, Retry::default());
        // Only the scene shown is retried; a failed scene that is not shown waits for the player.
        host.go(&registry, "b");
        host.frame_fail = true;
        registry.run(Command::Frame(0.016), &mut host).unwrap();
        assert!(matches!(phase(&registry, b), Phase::Failed { .. }));
        host.ground = "a".into();
        registry.run(Command::Sync, &mut host).unwrap();
        host.frame_fail = false;
        let replaced = host.replaced;
        frames(&registry, &mut host, 0.25, 40);
        assert!(matches!(phase(&registry, b), Phase::Idle), "leaving b reset it; it loads when shown");
        assert_eq!(host.replaced, replaced);
    }
    #[test]
    fn a_failed_load_is_retried_while_shown_without_a_second_notice() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let a = host.define(&registry, "a");
        registry.run(Command::Mount, &mut host).unwrap();
        host.load_fail = true;
        host.go(&registry, "a");
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        assert_eq!(host.logs, 1);
        frames(&registry, &mut host, 0.25, 9);
        assert_eq!(host.logs, 2, "the retry tried the load again");
        assert!(matches!(phase(&registry, a), Phase::Failed { .. }));
        host.load_fail = false;
        frames(&registry, &mut host, 0.25, 25);
        assert!(matches!(phase(&registry, a), Phase::Live { .. }), "the next retry loads it");
    }
    #[test]
    fn an_asynchronous_load_moves_loading_resolved_live_and_keeps_its_promise() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        let id = host.define(&registry, "a");
        let chain = reference(200);
        registry
            .state
            .borrow_mut()
            .data
            .get_mut(&id.0)
            .unwrap()
            .phase = Phase::Loading {
            chain: chain.clone(),
        };
        let scene = reference(201);
        registry
            .run(
                Command::LoadResolved {
                    entry: id,
                    pending: chain.clone(),
                    scene: scene.clone(),
                    element: Value::Null,
                },
                &mut host,
            )
            .unwrap();
        assert_eq!(
            registry.state.borrow().data[&id.0].phase,
            Phase::Resolved {
                chain: chain.clone(),
                scene: scene.clone()
            }
        );
        let Outcome::States(states) = registry.run(Command::State, &mut host).unwrap() else {
            panic!("states")
        };
        assert!(!states[0].loading && states[0].loaded);
        registry
            .run(
                Command::LoadAttached {
                    entry: id,
                    pending: chain.clone(),
                },
                &mut host,
            )
            .unwrap();
        assert_eq!(
            registry.state.borrow().data[&id.0].phase,
            Phase::Live {
                chain: chain.clone(),
                scene
            }
        );
        assert_eq!(
            registry.run(Command::Loaded(text("a")), &mut host).unwrap(),
            Outcome::Value(chain)
        );
    }
    #[test]
    fn terminal_disposal_rejects_inflight_and_all_new_commands() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        host.define(&registry, "a");
        let mut pending = registry.start(Command::Active);
        assert!(matches!(
            pending.advance(None),
            Advance::Effect(Effect::Ground)
        ));
        registry.run(Command::Shutdown, &mut host).unwrap();
        assert!(matches!(
            pending.advance(Some(Reply::Value(text("a")))),
            Advance::Failed(Failure::Disposed)
        ));
        assert_eq!(
            registry.run(Command::Loaded(text("missing")), &mut host),
            Err(Failure::Disposed)
        );
        registry.run(Command::Shutdown, &mut host).unwrap();
        assert!(registry.references().is_empty());
    }
    #[test]
    fn host_failure_identity_wins_over_disposal_during_effect() {
        let registry = SceneRegistry::new(1.0);
        let mut operation = registry.start(Command::Active);
        assert!(matches!(
            operation.advance(None),
            Advance::Effect(Effect::Ground)
        ));
        registry.invalidate();
        let sentinel = reference(999);
        assert!(
            matches!(operation.advance(Some(Reply::Thrown(sentinel.clone()))),Advance::Failed(Failure::Host(error)) if error==sentinel)
        );
    }
    #[test]
    fn repeated_dispose_of_unmounted_entry_keeps_no_retirement_receipts() {
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        host.define(&registry, "a");
        for _ in 0..100 {
            registry
                .run(Command::Dispose(text("a")), &mut host)
                .unwrap();
        }
        assert!(registry.state.borrow().retiring.is_empty());
        assert_eq!(registry.state.borrow().next_retirement, 0);
    }
    #[test]
    fn shutdown_during_replacement_retires_captured_scene_once() {
        struct Reentrant {
            host: NativeHost,
            registry: SceneRegistry,
            armed: bool,
        }
        impl Host for Reentrant {
            fn effect(&mut self, effect: Effect) -> Reply {
                if self.armed && matches!(effect, Effect::MakeCanvas { .. }) {
                    self.armed = false;
                    self.registry
                        .clone()
                        .run(Command::Shutdown, &mut self.host)
                        .unwrap();
                }
                self.host.effect(effect)
            }
        }
        let registry = SceneRegistry::new(1.0);
        let mut host = NativeHost::default();
        host.define(&registry, "a");
        registry.run(Command::Mount, &mut host).unwrap();
        host.go(&registry, "a");
        host.ground = "none".into();
        let mut host = Reentrant {
            host,
            registry: registry.clone(),
            armed: true,
        };
        assert_eq!(
            registry.run(Command::Dispose(text("a")), &mut host),
            Err(Failure::Disposed)
        );
        assert_eq!(host.host.disposed.len(), 1);
        assert_eq!(host.host.loss.len(), 1);
        assert!(registry.references().is_empty());
    }
    #[test]
    fn abi_numeric_fields_preserve_nonfinite_and_signed_zero() {
        for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0, 0.0, 0.016] {
            let bytes = serde_json::to_vec(&Command::Frame(n)).unwrap();
            let Command::Frame(back) = serde_json::from_slice(&bytes).unwrap() else {
                panic!("frame")
            };
            assert!(n.is_nan() && back.is_nan() || n.to_bits() == back.to_bits());
        }
        assert_eq!(slice_start(-1.0, 4), 3);
        assert_eq!(slice_start(f64::NAN, 4), 0);
        assert_eq!(slice_start(f64::INFINITY, 4), 4);
    }
}
