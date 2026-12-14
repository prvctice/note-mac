//! Application store policy shared by browser and native hosts. The host retains
//! live object containers and callbacks; Rust owns batching, change stamps,
//! subscription order, comparison rules and selector/key delivery decisions.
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
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub scene: Option<String>,
    pub look: Option<String>,
    pub readout: Readout,
    pub muted: bool,
    pub metronome_on: bool,
    pub recording: Recording,
    pub midi: Midi,
    pub panel: Option<String>,
    pub input_ready: bool,
    pub loading: bool,
    pub played: bool,
    pub record_status: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Readout {
    pub note: String,
    pub bpm: Option<f64>,
    pub key: String,
    pub sound: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Recording {
    pub state: &'static str,
    pub mode: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Midi {
    pub status: String,
    pub device: Option<String>,
}
pub fn initial_session() -> SessionState {
    SessionState {
        scene: None,
        look: None,
        readout: Readout {
            note: String::new(),
            bpm: None,
            key: String::new(),
            sound: String::new(),
        },
        muted: false,
        metronome_on: false,
        recording: Recording {
            state: "idle",
            mode: None,
        },
        midi: Midi {
            status: String::new(),
            device: None,
        },
        panel: None,
        input_ready: false,
        loading: false,
        played: false,
        record_status: String::new(),
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    InitialSession,
    Get,
    Set(FieldValue),
    SetSession(FieldValue),
    Commit(FieldValue),
    Adopt(FieldValue),
    SubscribeKeys,
    SubscribeSelect,
    Unsubscribe(u32),
    Notify,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    Settings,
    Session,
    State,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Fetch(Container),
    Keys(FieldValue),
    Read {
        object: FieldValue,
        key: String,
    },
    HasOwn {
        object: FieldValue,
        key: String,
    },
    IsObject(FieldValue),
    IsArray(FieldValue),
    Fingerprint(FieldValue),
    AssignSettings {
        target: FieldValue,
        patch: FieldValue,
    },
    MergeSession(FieldValue),
    ReplaceSettings(FieldValue),
    Persist(FieldValue),
    Schedule,
    PrepareKeys(u32),
    PrepareSelect(u32),
    SetSince {
        id: u32,
        version: f64,
    },
    Remove(u32),
    CaptureEntry(u32),
    EntryKind(u32),
    EntrySince(u32),
    EntryPaths(u32),
    PathLength(FieldValue),
    PathHas {
        paths: FieldValue,
        index: usize,
    },
    PathGet {
        paths: FieldValue,
        index: usize,
    },
    PathStarts {
        path: FieldValue,
        prefix: String,
    },
    PathPrefix {
        path: FieldValue,
        suffix: String,
    },
    Select(u32),
    Last(u32),
    Equals {
        id: u32,
        last: FieldValue,
        value: FieldValue,
    },
    SetLast {
        id: u32,
        value: FieldValue,
    },
    NotifyKeys {
        id: u32,
        changed: Vec<String>,
    },
    NotifySelect {
        id: u32,
        value: FieldValue,
        previous: FieldValue,
    },
    Rethrow(FieldValue),
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Bool(bool),
    Value(FieldValue),
    Keys(Vec<String>),
    Thrown(FieldValue),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Value(FieldValue),
    Subscription(u32),
    Session(Box<SessionState>),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
    Disposed,
    MissingSnapshot(String),
    Host(FieldValue),
}
/// Where the store's notification stands (rust-core #3). A schedule that the
/// host refused, or a delivery that failed part way, goes back to `Idle` with
/// its changes kept, so the next change delivers them; nothing stays latched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Delivery {
    /// Nothing is scheduled; the next change asks the host for a notify.
    #[default]
    Idle,
    /// The host has a notify scheduled.
    Scheduled,
    /// A notify is delivering; a change made meanwhile schedules another.
    Delivering,
}
#[derive(Default)]
struct State {
    subscribers: Vec<u32>,
    changed: Vec<(String, f64)>,
    seen: Option<Vec<(String, FieldValue)>>,
    dirty: bool,
    delivery: Delivery,
    version: f64,
    settings_at: f64,
    next_sub: u32,
    disposed: bool,
}
impl State {
    fn change(&mut self, path: String, at: f64) {
        if let Some((_, stamp)) = self.changed.iter_mut().find(|(key, _)| *key == path) {
            *stamp = at;
        } else {
            self.changed.push((path, at));
        }
    }
    /// A delivery failed: its changes are owed again (a newer stamp for the
    /// same path wins).
    fn owe(&mut self, list: Vec<(String, f64)>) {
        for (path, at) in list {
            if let Some((_, stamp)) = self.changed.iter_mut().find(|(key, _)| *key == path) {
                *stamp = stamp.max(at);
            } else {
                self.changed.push((path, at));
            }
        }
    }
}
#[derive(Clone, Default)]
pub struct Store {
    state: Rc<RefCell<State>>,
}
impl Store {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn start(&self, command: Command) -> Operation {
        Operation::new(self.state.clone(), command)
    }
    pub fn dispose(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.subscribers.clear();
        s.changed.clear();
        s.seen = None;
    }
    pub fn is_disposed(&self) -> bool {
        self.state.borrow().disposed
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
    future: Pin<Box<dyn Future<Output = Result<Outcome, Failure>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
    complete: bool,
}
impl Operation {
    fn new(state: Rc<RefCell<State>>, command: Command) -> Self {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state,
            mailbox: mailbox.clone(),
        };
        Self {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            complete: false,
        }
    }
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        let mut c = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut c) {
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
/// A native host implements object storage, selector callbacks, persistence and
/// task scheduling. It receives exactly the same effects as the website.
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
pub fn run<H: Host>(store: &Store, command: Command, host: &mut H) -> Result<Outcome, Failure> {
    let mut operation = store.start(command);
    let mut reply = None;
    loop {
        match operation.advance(reply.take()) {
            Advance::Effect(effect) => reply = Some(host.effect(effect)),
            Advance::Complete(out) => return Ok(out),
            Advance::Failed(error) => return Err(error),
            Advance::Waiting => return Err(Failure::InvalidReply),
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
        let reply = Await {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        self.check()?;
        match reply {
            Reply::Thrown(value) => Err(Failure::Host(value)),
            v => Ok(v),
        }
    }
    async fn unit(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue, Failure> {
        match self.ask(effect).await? {
            Reply::Value(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn boolean(&self, effect: Effect) -> Result<bool, Failure> {
        match self.ask(effect).await? {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn keys(&self, effect: Effect) -> Result<Vec<String>, Failure> {
        match self.ask(effect).await? {
            Reply::Keys(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn read(&self, object: FieldValue, key: &str) -> Result<FieldValue, Failure> {
        self.value(Effect::Read {
            object,
            key: key.into(),
        })
        .await
    }
    async fn fetch(&self, container: Container) -> Result<FieldValue, Failure> {
        self.value(Effect::Fetch(container)).await
    }
    async fn queue(&self) -> Result<(), Failure> {
        let queue = {
            let mut state = self.state.borrow_mut();
            if state.delivery == Delivery::Scheduled {
                false
            } else {
                state.delivery = Delivery::Scheduled;
                true
            }
        };
        if queue {
            // Scheduled only once the host has taken it: a refused schedule
            // leaves nothing latched (the next change asks again).
            if let Err(error) = self.unit(Effect::Schedule).await {
                let mut state = self.state.borrow_mut();
                if state.delivery == Delivery::Scheduled {
                    state.delivery = Delivery::Idle;
                }
                return Err(error);
            }
        }
        Ok(())
    }
    async fn same_value(&self, a: FieldValue, b: FieldValue) -> Result<bool, Failure> {
        if object_is(&a, &b) {
            return Ok(true);
        }
        if !a.truthy()
            || !b.truthy()
            || !self.boolean(Effect::IsObject(a.clone())).await?
            || !self.boolean(Effect::IsObject(b.clone())).await?
            || self.boolean(Effect::IsArray(a.clone())).await?
            || self.boolean(Effect::IsArray(b.clone())).await?
        {
            return Ok(false);
        }
        let ka = self.keys(Effect::Keys(a.clone())).await?;
        let kb = self.keys(Effect::Keys(b.clone())).await?;
        if ka.len() != kb.len() {
            return Ok(false);
        }
        for key in ka {
            if !self
                .boolean(Effect::HasOwn {
                    object: b.clone(),
                    key: key.clone(),
                })
                .await?
            {
                return Ok(false);
            }
            let av = self.read(a.clone(), &key).await?;
            let bv = self.read(b.clone(), &key).await?;
            if !object_is(&av, &bv) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    async fn snapshot(&self) -> Result<Vec<(String, FieldValue)>, Failure> {
        let settings = self.fetch(Container::Settings).await?;
        let keys = self.keys(Effect::Keys(settings)).await?;
        let mut out = Vec::new();
        for key in keys {
            let current = self.fetch(Container::Settings).await?;
            let value = self.read(current, &key).await?;
            let print = if self.boolean(Effect::IsObject(value.clone())).await? {
                self.value(Effect::Fingerprint(value)).await?
            } else {
                value
            };
            out.push((key, print));
        }
        Ok(out)
    }
    async fn settings_changes(&self) -> Result<Vec<String>, Failure> {
        if self.state.borrow().seen.is_none() {
            return Ok(vec!["settings".into()]);
        }
        let now = self.snapshot().await?;
        let mut out = Vec::new();
        {
            let state = self.state.borrow();
            let seen = state.seen.as_ref().ok_or_else(|| {
                Failure::MissingSnapshot(if now.is_empty() { "keys" } else { "has" }.into())
            })?;
            for (k, v) in &now {
                if seen
                    .iter()
                    .find(|(key, _)| key == k)
                    .is_none_or(|(_, old)| !strict_equal(old, v))
                {
                    out.push(format!("settings.{k}"));
                }
            }
            for (k, _) in seen {
                if !now.iter().any(|(key, _)| key == k) {
                    out.push(format!("settings.{k}"));
                }
            }
        }
        self.state.borrow_mut().seen = Some(now);
        Ok(out)
    }
    async fn set_session(&self, patch: FieldValue) -> Result<(), Failure> {
        let keys = self.keys(Effect::Keys(patch.clone())).await?;
        let mut any = false;
        for key in keys {
            let session = self.fetch(Container::Session).await?;
            let a = self.read(session, &key).await?;
            let b = self.read(patch.clone(), &key).await?;
            if !self.same_value(a, b).await? {
                any = true;
                let mut s = self.state.borrow_mut();
                s.version += 1.0;
                let at = s.version;
                s.change(format!("session.{key}"), at);
            }
        }
        if !any {
            return Ok(());
        }
        self.unit(Effect::MergeSession(patch)).await?;
        {
            let mut s = self.state.borrow_mut();
            let at = s.version;
            s.change("session".into(), at);
        }
        self.queue().await
    }
    async fn commit(&self, now: FieldValue) -> Result<(), Failure> {
        {
            let mut s = self.state.borrow_mut();
            s.dirty = true;
            s.version += 1.0;
            s.settings_at = s.version;
        }
        self.unit(Effect::Persist(now)).await?;
        self.queue().await
    }
    async fn is_keys(&self, id: u32) -> Result<bool, Failure> {
        Ok(
            matches!(self.value(Effect::EntryKind(id)).await?,FieldValue::Text(v) if v.iter().copied().eq("keys".encode_utf16())),
        )
    }
    async fn some_path(&self, paths: FieldValue, change: Option<&str>) -> Result<bool, Failure> {
        let length = self.value(Effect::PathLength(paths.clone())).await?;
        let length = match length {
            FieldValue::Number(v) if v.is_finite() && v > 0.0 => v.floor() as usize,
            _ => 0,
        };
        for index in 0..length {
            if !self
                .boolean(Effect::PathHas {
                    paths: paths.clone(),
                    index,
                })
                .await?
            {
                continue;
            }
            let path = self
                .value(Effect::PathGet {
                    paths: paths.clone(),
                    index,
                })
                .await?;
            let matched = if let FieldValue::Text(units) = path {
                let path = wire_text(&units);
                match change {
                    Some(change) => path == change || change.starts_with(&format!("{path}.")),
                    None => path.starts_with("settings."),
                }
            } else if let Some(change) = change {
                let prefix = self
                    .value(Effect::PathPrefix {
                        path,
                        suffix: ".".into(),
                    })
                    .await?;
                let FieldValue::Text(units) = prefix else {
                    return Err(Failure::InvalidReply);
                };
                change.starts_with(&wire_text(&units))
            } else {
                self.boolean(Effect::PathStarts {
                    path,
                    prefix: "settings.".into(),
                })
                .await?
            };
            if matched {
                return Ok(true);
            }
        }
        Ok(false)
    }
    async fn wants_settings_keys(&self) -> Result<bool, Failure> {
        let length = self.state.borrow().subscribers.len();
        for index in 0..length {
            let id = self.state.borrow().subscribers.get(index).copied();
            let Some(id) = id else { continue };
            if self.is_keys(id).await? {
                let paths = self.value(Effect::EntryPaths(id)).await?;
                if self.some_path(paths, None).await? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    async fn subscribe(&self, select: bool) -> Result<u32, Failure> {
        let id = {
            let mut s = self.state.borrow_mut();
            s.next_sub = s
                .next_sub
                .checked_add(1)
                .expect("store subscriptions exhausted");
            s.next_sub
        };
        if select {
            self.unit(Effect::PrepareSelect(id)).await?;
        } else {
            self.keys(Effect::PrepareKeys(id)).await?;
            let since = self.state.borrow().version;
            self.unit(Effect::SetSince { id, version: since }).await?;
        }
        self.state.borrow_mut().subscribers.push(id);
        let missing = self.state.borrow().seen.is_none();
        if missing && self.wants_settings_keys().await? {
            let seen = self.snapshot().await?;
            self.state.borrow_mut().seen = Some(seen);
        }
        Ok(id)
    }
    async fn notify_entry(&self, id: u32, list: &[(String, f64)]) -> Result<(), Failure> {
        self.unit(Effect::CaptureEntry(id)).await?;
        if self.is_keys(id).await? {
            let mut heard = Vec::new();
            for (key, at) in list {
                let since = self.value(Effect::EntrySince(id)).await?;
                let since = match since {
                    FieldValue::Number(v) => v,
                    _ => f64::NAN,
                };
                if *at > since {
                    heard.push(key.clone());
                }
            }
            let paths = self.value(Effect::EntryPaths(id)).await?;
            let mut matches = false;
            for change in &heard {
                if self.some_path(paths.clone(), Some(change)).await? {
                    matches = true;
                    break;
                }
            }
            if matches {
                self.unit(Effect::NotifyKeys { id, changed: heard }).await?;
            }
        } else {
            let value = self.value(Effect::Select(id)).await?;
            let last = self.value(Effect::Last(id)).await?;
            if !self
                .boolean(Effect::Equals {
                    id,
                    last,
                    value: value.clone(),
                })
                .await?
            {
                let previous = self.value(Effect::Last(id)).await?;
                self.unit(Effect::SetLast {
                    id,
                    value: value.clone(),
                })
                .await?;
                self.unit(Effect::NotifySelect {
                    id,
                    value,
                    previous,
                })
                .await?;
            }
        }
        Ok(())
    }
    async fn notify(&self) -> Result<(), Failure> {
        let dirty = {
            let mut s = self.state.borrow_mut();
            s.delivery = Delivery::Delivering;
            std::mem::take(&mut s.dirty)
        };
        let result = self.deliver(dirty).await;
        let mut s = self.state.borrow_mut();
        if s.delivery == Delivery::Delivering {
            s.delivery = Delivery::Idle;
        }
        result
    }
    /// Every change goes to every subscriber, or, when a step fails, stays
    /// owed: the settings stay dirty and the change list is kept, so the next
    /// notify delivers them (a subscriber that already heard may hear again;
    /// none misses it).
    async fn deliver(&self, dirty: bool) -> Result<(), Failure> {
        if dirty {
            let changes = match self.settings_changes().await {
                Ok(changes) => changes,
                Err(error) => {
                    self.state.borrow_mut().dirty = true;
                    return Err(error);
                }
            };
            let mut s = self.state.borrow_mut();
            let at = s.settings_at;
            for change in changes {
                s.change(change, at);
            }
            s.change("settings".into(), at);
        }
        let (list, subscribers) = {
            let mut s = self.state.borrow_mut();
            if s.changed.is_empty() {
                return Ok(());
            }
            let list = std::mem::take(&mut s.changed);
            let subscribers = s.subscribers.clone();
            (list, subscribers)
        };
        for entry in subscribers {
            let exists = self.state.borrow().subscribers.contains(&entry);
            if !exists {
                continue;
            }
            let delivered = match self.notify_entry(entry, &list).await {
                Ok(()) => Ok(()),
                Err(Failure::Host(error)) => self.unit(Effect::Rethrow(error)).await,
                Err(error) => Err(error),
            };
            if let Err(error) = delivered {
                self.state.borrow_mut().owe(list);
                return Err(error);
            }
        }
        Ok(())
    }
    async fn execute(self, command: Command) -> Result<Outcome, Failure> {
        self.check()?;
        match command {
            Command::InitialSession => Ok(Outcome::Session(Box::new(initial_session()))),
            Command::Get => self.fetch(Container::State).await.map(Outcome::Value),
            Command::Set(patch) => {
                let session = self.read(patch.clone(), "session").await?;
                if session.truthy() {
                    let session = self.read(patch.clone(), "session").await?;
                    self.set_session(session).await?;
                }
                let settings = self.read(patch.clone(), "settings").await?;
                if settings.truthy() {
                    let target = self.fetch(Container::Settings).await?;
                    let patch = self.read(patch, "settings").await?;
                    self.unit(Effect::AssignSettings { target, patch }).await?;
                    self.commit(FieldValue::Bool(false)).await?;
                }
                Ok(Outcome::None)
            }
            Command::SetSession(patch) => {
                self.set_session(patch).await?;
                Ok(Outcome::None)
            }
            Command::Commit(now) => {
                self.commit(now).await?;
                Ok(Outcome::None)
            }
            Command::Adopt(next) => {
                let current = self.fetch(Container::Settings).await?;
                if !strict_equal(&next, &current) {
                    self.unit(Effect::ReplaceSettings(next.clone())).await?;
                    {
                        let mut s = self.state.borrow_mut();
                        s.dirty = true;
                        s.version += 1.0;
                        s.settings_at = s.version;
                    }
                    self.queue().await?;
                }
                Ok(Outcome::Value(next))
            }
            Command::SubscribeKeys => self.subscribe(false).await.map(Outcome::Subscription),
            Command::SubscribeSelect => self.subscribe(true).await.map(Outcome::Subscription),
            Command::Unsubscribe(id) => {
                self.state
                    .borrow_mut()
                    .subscribers
                    .retain(|entry| *entry != id);
                self.unit(Effect::Remove(id)).await?;
                if !self.wants_settings_keys().await? {
                    self.state.borrow_mut().seen = None;
                }
                Ok(Outcome::None)
            }
            Command::Notify => {
                self.notify().await?;
                Ok(Outcome::None)
            }
        }
    }
}
fn wire_text(units: &[u16]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < units.len() {
        let unit = units[i];
        if unit == 0xfdd0 {
            out.push_str("\u{fdd0}e");
        } else if (0xd800..=0xdbff).contains(&unit)
            && i + 1 < units.len()
            && (0xdc00..=0xdfff).contains(&units[i + 1])
        {
            let scalar =
                0x10000 + ((u32::from(unit) - 0xd800) << 10) + (u32::from(units[i + 1]) - 0xdc00);
            out.push(char::from_u32(scalar).expect("valid UTF16 pair"));
            i += 1;
        } else if (0xd800..=0xdfff).contains(&unit) {
            out.push_str(&format!("\u{fdd0}u{unit:04x}"));
        } else {
            out.push(char::from_u32(u32::from(unit)).expect("non-surrogate unit"));
        }
        i += 1;
    }
    out
}
fn strict_equal(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(a), FieldValue::Number(b)) => a == b,
        (FieldValue::Reference(a), FieldValue::Reference(b)) => a.id == b.id,
        _ => a == b,
    }
}
fn object_is(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(a), FieldValue::Number(b)) => {
            (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
        }
        _ => strict_equal(a, b),
    }
}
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
    stores: BTreeMap<u32, Store>,
    buffers: BTreeMap<u32, Buffer>,
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_store_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_store_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.next = r.next.checked_add(1).expect("store handles exhausted");
        let id = r.next;
        r.stores.insert(id, Store::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_store_free(id: u32) {
    REGISTRY.with(|r| {
        if let Some(store) = r.borrow_mut().stores.remove(&id) {
            store.dispose();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_store_request(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if !r.stores.contains_key(&owner) {
            return 0;
        }
        r.next = r.next.checked_add(1).expect("store handles exhausted");
        let id = r.next;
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
pub extern "C" fn note_store_input(id: u32, len: u32) -> usize {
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
pub extern "C" fn note_store_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut b) = r.buffers.remove(&id) else {
            return 0;
        };
        let result = (|| {
            let Ok(request) = serde_json::from_slice::<Request>(&b.input) else {
                return 0;
            };
            if let Some(command) = request.command {
                let Some(store) = r.stores.get(&b.owner) else {
                    return 0;
                };
                b.operation = Some(store.start(command));
            }
            let Some(operation) = b.operation.as_mut() else {
                return 0;
            };
            let out = operation.advance(request.reply);
            let Ok(output) = serde_json::to_vec(&out) else {
                return 0;
            };
            b.output = output;
            1
        })();
        r.buffers.insert(id, b);
        result
    })
}
#[no_mangle]
pub extern "C" fn note_store_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_store_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_store_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_store_live_states() -> usize {
    REGISTRY.with(|r| r.borrow().stores.len())
}
#[no_mangle]
pub extern "C" fn note_store_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    type Object = Vec<(String, FieldValue)>;
    struct MemoryHost {
        objects: Vec<Object>,
        settings: u32,
        session: u32,
        state: u32,
        paths: Vec<String>,
        last: BTreeMap<u32, FieldValue>,
        key_paths: BTreeMap<u32, Vec<String>>,
        since: BTreeMap<u32, f64>,
        events: Vec<(u32, Vec<String>)>,
        selected: Vec<(FieldValue, FieldValue)>,
        scheduled: usize,
        persisted: usize,
        throws: bool,
        rethrown: usize,
        /// The host refuses this many schedules.
        refuse_schedule: usize,
        /// The host answers this many entry captures wrongly.
        bad_capture: usize,
    }
    impl MemoryHost {
        fn new() -> Self {
            Self {
                objects: vec![
                    vec![("bpm".into(), FieldValue::Number(100.0))],
                    vec![("scene".into(), FieldValue::Null)],
                ],
                settings: 0,
                session: 1,
                state: 1,
                paths: vec!["session".into()],
                last: BTreeMap::new(),
                key_paths: BTreeMap::new(),
                since: BTreeMap::new(),
                events: vec![],
                selected: vec![],
                scheduled: 0,
                persisted: 0,
                throws: false,
                rethrown: 0,
                refuse_schedule: 0,
                bad_capture: 0,
            }
        }
        fn object(&mut self, fields: Object) -> FieldValue {
            let id = self.objects.len() as u32;
            self.objects.push(fields);
            Self::reference(id)
        }
        fn reference(id: u32) -> FieldValue {
            FieldValue::Reference(HostReference { id, truthy: true })
        }
        fn id(value: &FieldValue) -> usize {
            match value {
                FieldValue::Reference(reference) => reference.id as usize,
                _ => panic!("object required"),
            }
        }
        fn get(&self, id: usize, key: &str) -> FieldValue {
            self.objects[id]
                .iter()
                .find(|(name, _)| name == key)
                .map_or(FieldValue::Undefined, |(_, v)| v.clone())
        }
        fn set(&mut self, id: usize, key: &str, value: FieldValue) {
            if let Some((_, v)) = self.objects[id].iter_mut().find(|(name, _)| name == key) {
                *v = value;
            } else {
                self.objects[id].push((key.into(), value));
            }
        }
        fn assign(&mut self, target: usize, patch: Object) {
            for (key, value) in patch {
                self.set(target, &key, value);
            }
        }
    }
    impl Host for MemoryHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            match effect {
                Effect::Fetch(container) => Reply::Value(Self::reference(match container {
                    Container::Settings => self.settings,
                    Container::Session => self.session,
                    Container::State => self.state,
                })),
                Effect::Keys(object) => Reply::Keys(
                    self.objects[Self::id(&object)]
                        .iter()
                        .map(|(key, _)| key.clone())
                        .collect(),
                ),
                Effect::Read { object, key } => Reply::Value(self.get(Self::id(&object), &key)),
                Effect::HasOwn { object, key } => Reply::Bool(
                    self.objects[Self::id(&object)]
                        .iter()
                        .any(|(name, _)| *name == key),
                ),
                Effect::IsObject(value) => Reply::Bool(matches!(value, FieldValue::Reference(_))),
                Effect::IsArray(_) => Reply::Bool(false),
                Effect::Fingerprint(value) => Reply::Value(FieldValue::text(&format!(
                    "{:?}",
                    self.objects[Self::id(&value)]
                ))),
                Effect::AssignSettings { target, patch } => {
                    self.assign(Self::id(&target), self.objects[Self::id(&patch)].clone());
                    Reply::None
                }
                Effect::MergeSession(patch) => {
                    let fields = self.objects[self.session as usize].clone();
                    let next = self.object(fields);
                    self.session = Self::id(&next) as u32;
                    self.assign(
                        self.session as usize,
                        self.objects[Self::id(&patch)].clone(),
                    );
                    self.state = self.session;
                    Reply::None
                }
                Effect::ReplaceSettings(next) => {
                    self.settings = Self::id(&next) as u32;
                    Reply::None
                }
                Effect::Persist(_) => {
                    self.persisted += 1;
                    Reply::None
                }
                Effect::Schedule => {
                    if self.refuse_schedule > 0 {
                        self.refuse_schedule -= 1;
                        return Reply::Thrown(FieldValue::text("no timer"));
                    }
                    self.scheduled += 1;
                    Reply::None
                }
                Effect::PrepareKeys(id) => {
                    self.key_paths.insert(id, self.paths.clone());
                    Reply::Keys(self.paths.clone())
                }
                Effect::SetSince { id, version } => {
                    self.since.insert(id, version);
                    Reply::None
                }
                Effect::CaptureEntry(_) if self.bad_capture > 0 => {
                    self.bad_capture -= 1;
                    Reply::Bool(true)
                }
                Effect::CaptureEntry(_) | Effect::Remove(_) => Reply::None,
                Effect::EntryKind(id) => {
                    Reply::Value(FieldValue::text(if self.last.contains_key(&id) {
                        "select"
                    } else {
                        "keys"
                    }))
                }
                Effect::EntrySince(id) => Reply::Value(FieldValue::Number(self.since[&id])),
                Effect::EntryPaths(id) => Reply::Value(FieldValue::List(
                    self.key_paths[&id]
                        .iter()
                        .map(|s| FieldValue::text(s))
                        .collect(),
                )),
                Effect::PathLength(FieldValue::List(paths)) => {
                    Reply::Value(FieldValue::Number(paths.len() as f64))
                }
                Effect::PathHas {
                    paths: FieldValue::List(paths),
                    index,
                } => Reply::Bool(index < paths.len()),
                Effect::PathGet {
                    paths: FieldValue::List(paths),
                    index,
                } => Reply::Value(paths[index].clone()),
                Effect::PathLength(_) | Effect::PathHas { .. } | Effect::PathGet { .. } => {
                    panic!("path list required")
                }
                Effect::PathStarts { .. } | Effect::PathPrefix { .. } => {
                    panic!("native paths are strings")
                }
                Effect::PrepareSelect(id) => {
                    self.last
                        .insert(id, self.get(self.session as usize, "scene"));
                    Reply::None
                }
                Effect::Select(_) => Reply::Value(self.get(self.session as usize, "scene")),
                Effect::Last(id) => Reply::Value(self.last[&id].clone()),
                Effect::Equals { last, value, .. } => Reply::Bool(object_is(&last, &value)),
                Effect::SetLast { id, value } => {
                    self.last.insert(id, value);
                    Reply::None
                }
                Effect::NotifyKeys { id, changed } => {
                    self.events.push((id, changed));
                    if self.throws {
                        self.throws = false;
                        Reply::Thrown(FieldValue::text("callback failed"))
                    } else {
                        Reply::None
                    }
                }
                Effect::NotifySelect {
                    value, previous, ..
                } => {
                    self.selected.push((value, previous));
                    Reply::None
                }
                Effect::Rethrow(_) => {
                    self.rethrown += 1;
                    Reply::None
                }
            }
        }
    }
    #[test]
    fn session_defaults_are_native_typed_values() {
        let value = initial_session();
        assert_eq!(value.recording.state, "idle");
        assert!(!value.loading);
        assert_eq!(value.readout.bpm, None);
    }
    #[test]
    fn native_store_batches_and_filters_late_subscriptions() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        let patch = host.object(vec![("scene".into(), FieldValue::text("ink"))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        let patch = host.object(vec![("muted".into(), FieldValue::Bool(true))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        assert_eq!(host.scheduled, 1);
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(
            host.events,
            vec![
                (
                    1,
                    vec![
                        "session.scene".into(),
                        "session".into(),
                        "session.muted".into()
                    ]
                ),
                (2, vec!["session".into(), "session.muted".into()])
            ]
        );
    }
    /// rust-core #3: a schedule the host refused never latches `scheduled`
    /// (before, every later change was silently never delivered).
    #[test]
    fn a_refused_schedule_does_not_stop_later_notifications() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        host.refuse_schedule = 1;
        let patch = host.object(vec![("scene".into(), FieldValue::text("ink"))]);
        assert!(run(&store, Command::SetSession(patch), &mut host).is_err());
        assert_eq!(host.scheduled, 0);
        let patch = host.object(vec![("muted".into(), FieldValue::Bool(true))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        assert_eq!(host.scheduled, 1, "the next change schedules a notify");
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(host.events.len(), 1);
        assert!(host.events[0].1.contains(&"session.scene".to_string()));
        assert!(host.events[0].1.contains(&"session.muted".to_string()));
    }
    /// rust-core #3: a delivery that fails part way keeps its changes owed
    /// (before, `changed` was taken first and lost, so later subscribers never
    /// heard it).
    #[test]
    fn a_failed_delivery_keeps_its_changes_for_the_next_notify() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        let patch = host.object(vec![("scene".into(), FieldValue::text("ink"))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        host.bad_capture = 1;
        assert!(run(&store, Command::Notify, &mut host).is_err());
        assert!(host.events.is_empty());
        let patch = host.object(vec![("muted".into(), FieldValue::Bool(true))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        assert_eq!(host.scheduled, 2, "a failed delivery leaves nothing latched");
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(host.events.len(), 2, "both subscribers hear it");
        for (_, changed) in &host.events {
            assert!(changed.contains(&"session.scene".to_string()));
            assert!(changed.contains(&"session.muted".to_string()));
        }
    }
    #[test]
    fn native_store_selector_previous_and_equal_session_identity() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        run(&store, Command::SubscribeSelect, &mut host).unwrap();
        let original = host.session;
        let patch = host.object(vec![("scene".into(), FieldValue::Null)]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        assert_eq!(host.session, original);
        assert_eq!(host.scheduled, 0);
        let patch = host.object(vec![("scene".into(), FieldValue::text("pool"))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(
            host.selected,
            vec![(FieldValue::text("pool"), FieldValue::Null)]
        );
    }
    #[test]
    fn native_store_fingerprints_settings_only_when_requested() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        host.paths = vec!["settings.bpm".into()];
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        host.set(host.settings as usize, "bpm", FieldValue::Number(120.0));
        run(&store, Command::Commit(FieldValue::Bool(false)), &mut host).unwrap();
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(host.persisted, 1);
        assert_eq!(
            host.events,
            vec![(1, vec!["settings.bpm".into(), "settings".into()])]
        );
    }
    #[test]
    fn native_store_reports_callback_failure_and_keeps_delivery_order() {
        let store = Store::new();
        let mut host = MemoryHost::new();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        run(&store, Command::SubscribeKeys, &mut host).unwrap();
        host.throws = true;
        let patch = host.object(vec![("scene".into(), FieldValue::text("cloud"))]);
        run(&store, Command::SetSession(patch), &mut host).unwrap();
        run(&store, Command::Notify, &mut host).unwrap();
        assert_eq!(
            host.events.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(host.rethrown, 1);
    }
    #[test]
    fn native_dispose_cancels_suspended_operations() {
        let store = Store::new();
        let mut operation = store.start(Command::Commit(FieldValue::Bool(false)));
        assert!(matches!(
            operation.advance(None),
            Advance::Effect(Effect::Persist(_))
        ));
        store.dispose();
        assert!(matches!(
            operation.advance(Some(Reply::None)),
            Advance::Failed(Failure::Disposed)
        ));
        assert!(store.is_disposed());
    }
    #[test]
    fn session_and_fingerprint_number_equality_differ() {
        assert!(object_is(
            &FieldValue::Number(f64::NAN),
            &FieldValue::Number(f64::NAN)
        ));
        assert!(!strict_equal(
            &FieldValue::Number(f64::NAN),
            &FieldValue::Number(f64::NAN)
        ));
        assert!(!object_is(
            &FieldValue::Number(-0.0),
            &FieldValue::Number(0.0)
        ));
        assert!(strict_equal(
            &FieldValue::Number(-0.0),
            &FieldValue::Number(0.0)
        ));
    }
}
