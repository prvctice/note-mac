//! Take-library lifecycle policy. Hosts own the one mutable collection and media
//! references; Rust owns operation decisions, ordered effects and statistics.
//! Independent operations preserve the original await completion order.
use crate::take::FieldValue as Value;
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Id,
    CreatedAt,
    Downloaded,
    Persistent,
    Saving,
    SaveError,
    Deleting,
    Media,
    Pcm,
    WavBlob,
    ShareFile,
    PcmStats,
    L,
    Size,
    ByteLength,
    Length,
    Name,
    Blob,
    Kept,
    SaveTake,
    UpdateTake,
    GetTake,
    DeleteTakes,
    ListTakes,
    Has,
    Push,
    Splice,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    Library,
    Recording,
    Render,
    StopPlayback,
    Emit,
    Status,
    Download,
    Release,
    Confirm,
    BatchSave,
    BatchDeleteText,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Traversal {
    Ids,
    Persistent,
    Saving,
    Deleting,
    NeedsWarning,
    Pick,
    SetDeleting,
    Release,
    AppendSaved,
    SumBytes,
    SumChunks,
    MarkDownloaded,
}
/// The steps of one save of a take. [`TakeShelf::mark`] alone writes the
/// take's `saving`, `saveError` and `persistent` flags, from the step it
/// reaches, so the flags never disagree: once a take is in the library
/// (`Stored`) its save cannot end `Failed`, whatever its follow-ups do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Save {
    /// The save began: `saving`, and no error yet.
    Started,
    /// The library holds it (`persistent`); downloads and releases follow.
    Stored,
    /// Over, stored.
    Done,
    /// The library refused it (`saveError`); the recording stays for a retry.
    Failed,
}
impl Save {
    /// The flags this step writes, in order (the original host's order).
    fn writes(self) -> &'static [(Field, bool)] {
        match self {
            Self::Started => &[(Field::Saving, true), (Field::SaveError, false)],
            Self::Stored => &[(Field::Persistent, true)],
            Self::Done => &[(Field::Saving, false)],
            Self::Failed => &[(Field::SaveError, true), (Field::Saving, false)],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Initialize,
    MergeSaved(Value),
    InitialFailed,
    Render,
    Warning,
    NeedsWarning,
    Persist(Value),
    MarkDownloaded(Value),
    Content(Value),
    Delete(Value),
    Bytes,
    TakeBytes(Value),
    LastStats,
    Save {
        ids: Value,
        progress: Value,
    },
    Remove(Value),
    Item {
        kind: Traversal,
        item: Value,
        extra: Value,
    },
    Compare {
        a: Value,
        b: Value,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Capture(Method),
    CaptureMember {
        object: Value,
        field: Field,
    },
    Invoke {
        method: Value,
        args: Vec<Value>,
    },
    Get {
        object: Value,
        field: Field,
    },
    Set {
        object: Value,
        field: Field,
        value: Value,
    },
    Shelf,
    Navigator,
    Traverse {
        kind: Traversal,
        collection: Value,
        extra: Value,
    },
    MakeSet(Value),
    SortSaved(Value),
    Index {
        collection: Value,
        index: usize,
    },
    AppendPersistent(Value),
    RemoveWarning,
    AddWarning,
    ObserveInitial(Value),
    IgnoreRejection(Value),
    Await(Value),
    Statistics(Value),
    SaveOptions {
        release: Value,
        navigator: Value,
        progress: Value,
    },
    Saved {
        count: Value,
        name: Value,
    },
    DownloadedPatch,
    /// Preserve the nested async deleteTakes boundary in api.remove().
    Delete(Value),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Value(Value),
    Thrown(Value),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    Disposed,
    InvalidReply,
    MissingContent,
    Recording,
    Saving,
    DeleteFailed,
    Host(Value),
}
impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Disposed => "The Rust take shelf has been disposed.",
            Self::InvalidReply => "Rust take shelf received an invalid host reply.",
            Self::MissingContent => "This recording is no longer in browser storage.",
            Self::Recording => "Finish your recording before deleting recordings.",
            Self::Saving => "Wait until these recordings finish saving.",
            Self::DeleteFailed => {
                "Could not delete these recordings. Nothing was deleted; try again."
            }
            Self::Host(_) => "The take shelf host operation failed.",
        }
    }
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
#[derive(Clone, Default)]
pub struct TakeShelf {
    disposed: Rc<Cell<bool>>,
}
impl TakeShelf {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn dispose(&self) {
        self.disposed.set(true);
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            disposed: self.disposed.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<Value, Failure> {
        let mut op = self.start(command);
        let mut reply = None;
        loop {
            match op.advance(reply.take()) {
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
    Complete(Value),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    mailbox: Rc<RefCell<Mailbox>>,
    future: Pin<Box<dyn Future<Output = Result<Value, Failure>>>>,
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
    mailbox: Rc<RefCell<Mailbox>>,
}
type ResultValue = Result<Value, Failure>;
fn n(value: &Value) -> f64 {
    match value {
        Value::Number(v) => *v,
        Value::Null => 0.0,
        Value::Bool(v) => {
            if *v {
                1.0
            } else {
                0.0
            }
        }
        _ => f64::NAN,
    }
}
fn number(value: f64) -> Value {
    Value::Number(value)
}
fn text(value: &str) -> Value {
    Value::text(value)
}
impl Worker {
    fn check(&self) -> Result<(), Failure> {
        if self.disposed.get() {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> ResultValue {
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
        match reply {
            Reply::Value(value) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn get(&self, object: Value, field: Field) -> ResultValue {
        self.ask(Effect::Get { object, field }).await
    }
    async fn set(&self, object: Value, field: Field, value: Value) -> ResultValue {
        self.ask(Effect::Set {
            object,
            field,
            value,
        })
        .await
    }
    async fn capture(&self, method: Method) -> ResultValue {
        self.ask(Effect::Capture(method)).await
    }
    async fn member(&self, object: Value, field: Field) -> ResultValue {
        self.ask(Effect::CaptureMember { object, field }).await
    }
    async fn invoke(&self, method: Value, args: Vec<Value>) -> ResultValue {
        self.ask(Effect::Invoke { method, args }).await
    }
    async fn call(&self, method: Method, args: Vec<Value>) -> ResultValue {
        let captured = self.capture(method).await?;
        self.invoke(captured, args).await
    }
    async fn traverse(&self, kind: Traversal, collection: Value, extra: Value) -> ResultValue {
        self.ask(Effect::Traverse {
            kind,
            collection,
            extra,
        })
        .await
    }
    async fn emit(&self) -> ResultValue {
        self.call(Method::Emit, vec![text("note-library-change"), Value::Null])
            .await
    }
    async fn warning(&self) -> ResultValue {
        self.ask(Effect::RemoveWarning).await?;
        if self.needs_warning().await?.truthy() {
            self.ask(Effect::AddWarning).await?;
        }
        Ok(Value::Undefined)
    }
    async fn needs_warning(&self) -> ResultValue {
        let recording = self.call(Method::Recording, vec![]).await?;
        if recording.truthy() {
            return Ok(recording);
        }
        let shelf = self.ask(Effect::Shelf).await?;
        self.traverse(Traversal::NeedsWarning, shelf, Value::Undefined)
            .await
    }
    async fn downloaded(&self, take: Value) -> ResultValue {
        self.set(take.clone(), Field::Downloaded, Value::Bool(true))
            .await?;
        self.warning().await?;
        let library = self.call(Method::Library, vec![]).await?;
        if self.get(take.clone(), Field::Persistent).await?.truthy() && library.truthy() {
            let method = self.member(library, Field::UpdateTake).await?;
            let id = self.get(take, Field::Id).await?;
            let patch = self.ask(Effect::DownloadedPatch).await?;
            let pending = self.invoke(method, vec![id, patch]).await?;
            self.ask(Effect::IgnoreRejection(pending)).await?;
        }
        Ok(Value::Undefined)
    }
    /// The one writer of a take's save flags.
    async fn mark(&self, take: &Value, step: Save) -> Result<(), Failure> {
        for &(field, value) in step.writes() {
            self.set(take.clone(), field, Value::Bool(value)).await?;
        }
        Ok(())
    }
    async fn persist(&self, take: Value) -> ResultValue {
        let library = self.call(Method::Library, vec![]).await?;
        if !library.truthy() || self.get(take.clone(), Field::Saving).await?.truthy() {
            return Ok(Value::Undefined);
        }
        if self.get(take.clone(), Field::Pcm).await?.truthy()
            && !self.get(take.clone(), Field::PcmStats).await?.truthy()
        {
            let pcm = self.get(take.clone(), Field::Pcm).await?;
            let stats = self.ask(Effect::Statistics(pcm)).await?;
            self.set(take.clone(), Field::PcmStats, stats).await?;
        }
        self.mark(&take, Save::Started).await?;
        self.call(Method::Render, vec![]).await?;
        let saved = async {
            let method = self.member(library, Field::SaveTake).await?;
            let pending = self.invoke(method, vec![take.clone()]).await?;
            let record = self.ask(Effect::Await(pending)).await?;
            self.mark(&take, Save::Stored).await?;
            Ok(record)
        }
        .await;
        let end = match saved {
            Ok(record) => {
                // Stored: what follows cannot make it a failed save.
                let after = async {
                    if self.get(take.clone(), Field::Downloaded).await?.truthy()
                        && !(record.truthy() && self.get(record, Field::Downloaded).await?.truthy())
                    {
                        self.downloaded(take.clone()).await?;
                    }
                    for field in [Field::Media, Field::Pcm, Field::WavBlob] {
                        self.set(take.clone(), field, Value::Null).await?;
                    }
                    Ok::<_, Failure>(())
                }
                .await;
                match after {
                    Ok(()) => Save::Done,
                    // The recording stays resident a while longer; it is stored.
                    Err(Failure::Host(_)) if !self.disposed.get() => Save::Done,
                    Err(error) => return Err(error),
                }
            }
            Err(Failure::Host(_)) if !self.disposed.get() => Save::Failed,
            Err(error) => return Err(error),
        };
        self.mark(&take, end).await?;
        self.call(Method::Render, vec![]).await?;
        self.emit().await?;
        Ok(Value::Undefined)
    }
    async fn content(&self, take: Value) -> ResultValue {
        if self.get(take.clone(), Field::Media).await?.truthy()
            && self.get(take.clone(), Field::Pcm).await?.truthy()
        {
            return Ok(take);
        }
        let library = self.call(Method::Library, vec![]).await?;
        let method = self.member(library, Field::GetTake).await?;
        let id = self.get(take, Field::Id).await?;
        let pending = self.invoke(method, vec![id]).await?;
        let stored = self.ask(Effect::Await(pending)).await?;
        if !stored.truthy() {
            return Err(Failure::MissingContent);
        }
        Ok(stored)
    }
    async fn delete(&self, list: Value) -> ResultValue {
        if self.call(Method::Recording, vec![]).await?.truthy() {
            return Err(Failure::Recording);
        }
        if self
            .traverse(Traversal::Saving, list.clone(), Value::Undefined)
            .await?
            .truthy()
        {
            return Err(Failure::Saving);
        }
        let mapped = self
            .traverse(Traversal::Ids, list.clone(), Value::Undefined)
            .await?;
        let ids = self.ask(Effect::MakeSet(mapped)).await?;
        let filtered = self
            .traverse(Traversal::Persistent, list.clone(), Value::Undefined)
            .await?;
        let stored = self
            .traverse(Traversal::Ids, filtered, Value::Undefined)
            .await?;
        self.traverse(Traversal::SetDeleting, list.clone(), Value::Bool(true))
            .await?;
        self.call(Method::StopPlayback, vec![ids.clone()]).await?;
        let deleted = async {
            if self.get(stored.clone(), Field::Length).await?.truthy() {
                let library = self.call(Method::Library, vec![]).await?;
                let method = self.member(library, Field::DeleteTakes).await?;
                let pending = self.invoke(method, vec![stored]).await?;
                self.ask(Effect::Await(pending)).await?;
            }
            Ok(Value::Undefined)
        }
        .await;
        match deleted {
            Ok(_) => (),
            Err(Failure::Host(_)) if !self.disposed.get() => {
                self.traverse(Traversal::SetDeleting, list, Value::Bool(false))
                    .await?;
                return Err(Failure::DeleteFailed);
            }
            Err(error) => return Err(error),
        }
        self.call(Method::StopPlayback, vec![ids.clone()]).await?;
        let shelf = self.ask(Effect::Shelf).await?;
        let length = n(&self.get(shelf.clone(), Field::Length).await?) as usize;
        for index in (0..length).rev() {
            let has = self.member(ids.clone(), Field::Has).await?;
            let take = self
                .ask(Effect::Index {
                    collection: shelf.clone(),
                    index,
                })
                .await?;
            let id = self.get(take, Field::Id).await?;
            if self.invoke(has, vec![id]).await?.truthy() {
                let splice = self.member(shelf.clone(), Field::Splice).await?;
                self.invoke(splice, vec![number(index as f64), number(1.0)])
                    .await?;
            }
        }
        self.traverse(Traversal::Release, list, Value::Undefined)
            .await?;
        self.emit().await?;
        self.call(Method::Render, vec![]).await?;
        Ok(Value::Undefined)
    }
    async fn take_bytes(&self, take: Value) -> ResultValue {
        let media = if self.get(take.clone(), Field::Media).await?.truthy() {
            let v = self.get(take.clone(), Field::Media).await?;
            self.get(v, Field::Size).await?
        } else {
            number(0.0)
        };
        let wav = if self.get(take.clone(), Field::WavBlob).await?.truthy() {
            let v = self.get(take.clone(), Field::WavBlob).await?;
            self.get(v, Field::Size).await?
        } else {
            number(0.0)
        };
        let left = if self.get(take.clone(), Field::Pcm).await?.truthy() {
            let pcm = self.get(take, Field::Pcm).await?;
            self.get(pcm, Field::L).await?
        } else {
            Value::List(vec![])
        };
        let chunks = self
            .traverse(Traversal::SumChunks, left, Value::Undefined)
            .await?;
        Ok(number((n(&media) + n(&wav)) + n(&chunks)))
    }
    async fn pick(&self, ids: Value) -> ResultValue {
        let wanted = self.ask(Effect::MakeSet(ids)).await?;
        let shelf = self.ask(Effect::Shelf).await?;
        self.traverse(Traversal::Pick, shelf, wanted).await
    }
    async fn item(&self, kind: Traversal, item: Value, extra: Value) -> ResultValue {
        match kind {
            Traversal::Ids => self.get(item, Field::Id).await,
            Traversal::Persistent => self.get(item, Field::Persistent).await,
            Traversal::Saving => self.get(item, Field::Saving).await,
            Traversal::Deleting => self.get(item, Field::Deleting).await,
            Traversal::NeedsWarning => {
                let needed = !self.get(item.clone(), Field::Downloaded).await?.truthy()
                    && !self.get(item, Field::Persistent).await?.truthy();
                Ok(Value::Bool(needed))
            }
            Traversal::Pick | Traversal::AppendSaved => {
                let has = self.member(extra, Field::Has).await?;
                let id = self.get(item.clone(), Field::Id).await?;
                let contained = self.invoke(has, vec![id]).await?;
                if matches!(kind, Traversal::AppendSaved) {
                    if !contained.truthy() {
                        self.ask(Effect::AppendPersistent(item)).await?;
                    }
                    Ok(Value::Undefined)
                } else {
                    Ok(contained)
                }
            }
            Traversal::SetDeleting => self.set(item, Field::Deleting, extra).await,
            Traversal::Release => {
                for field in [Field::Media, Field::Pcm, Field::WavBlob, Field::ShareFile] {
                    self.set(item.clone(), field, Value::Null).await?;
                }
                Ok(Value::Undefined)
            }
            Traversal::SumBytes => Ok(number(n(&extra) + n(&self.take_bytes(item).await?))),
            Traversal::SumChunks => {
                let bytes = self.get(item, Field::ByteLength).await?;
                Ok(number(n(&extra) + n(&bytes) * 2.0))
            }
            Traversal::MarkDownloaded => self.downloaded(item).await,
        }
    }
    async fn execute(&self, command: Command) -> ResultValue {
        self.check()?;
        match command {
            Command::Initialize => {
                let library = self.call(Method::Library, vec![]).await?;
                if library.truthy() {
                    let method = self.member(library, Field::ListTakes).await?;
                    let pending = self.invoke(method, vec![]).await?;
                    self.ask(Effect::ObserveInitial(pending)).await?;
                }
                Ok(Value::Undefined)
            }
            Command::MergeSaved(saved) => {
                let shelf = self.ask(Effect::Shelf).await?;
                let mapped = self
                    .traverse(Traversal::Ids, shelf, Value::Undefined)
                    .await?;
                let ids = self.ask(Effect::MakeSet(mapped)).await?;
                let sorted = self.ask(Effect::SortSaved(saved)).await?;
                self.traverse(Traversal::AppendSaved, sorted, ids).await?;
                self.call(Method::Render, vec![]).await?;
                Ok(Value::Undefined)
            }
            Command::InitialFailed => {
                self.call(
                    Method::Status,
                    vec![text(
                        "Local storage is unavailable. New takes will need to be downloaded.",
                    )],
                )
                .await?;
                Ok(Value::Undefined)
            }
            Command::Render => {
                self.call(Method::Render, vec![]).await?;
                Ok(Value::Undefined)
            }
            Command::Warning => self.warning().await,
            Command::NeedsWarning => self.needs_warning().await,
            Command::Persist(take) => self.persist(take).await,
            Command::MarkDownloaded(take) => self.downloaded(take).await,
            Command::Content(take) => self.content(take).await,
            Command::Delete(list) => self.delete(list).await,
            Command::Bytes => {
                let shelf = self.ask(Effect::Shelf).await?;
                self.traverse(Traversal::SumBytes, shelf, Value::Undefined)
                    .await
            }
            Command::TakeBytes(take) => self.take_bytes(take).await,
            Command::LastStats => {
                let shelf = self.ask(Effect::Shelf).await?;
                if !self.get(shelf.clone(), Field::Length).await?.truthy() {
                    return Ok(Value::Null);
                }
                let first = self
                    .ask(Effect::Index {
                        collection: shelf.clone(),
                        index: 0,
                    })
                    .await?;
                let stats = self.get(first, Field::PcmStats).await?;
                if stats.truthy() {
                    return Ok(stats);
                }
                let first = self
                    .ask(Effect::Index {
                        collection: shelf.clone(),
                        index: 0,
                    })
                    .await?;
                if self.get(first, Field::Pcm).await?.truthy() {
                    let first = self
                        .ask(Effect::Index {
                            collection: shelf,
                            index: 0,
                        })
                        .await?;
                    let pcm = self.get(first, Field::Pcm).await?;
                    let stats = self.ask(Effect::Statistics(pcm)).await?;
                    if stats.truthy() {
                        return Ok(stats);
                    }
                }
                Ok(Value::Null)
            }
            Command::Save { ids, progress } => {
                let list = self.pick(ids).await?;
                if !self.get(list.clone(), Field::Length).await?.truthy() {
                    return Ok(Value::Null);
                }
                let method = self.capture(Method::BatchSave).await?;
                let release = self.call(Method::Release, vec![]).await?;
                let navigator = self.ask(Effect::Navigator).await?;
                let options = self
                    .ask(Effect::SaveOptions {
                        release,
                        navigator,
                        progress,
                    })
                    .await?;
                let pending = self.invoke(method, vec![list.clone(), options]).await?;
                let result = self.ask(Effect::Await(pending)).await?;
                if self
                    .traverse(Traversal::Deleting, list.clone(), Value::Undefined)
                    .await?
                    .truthy()
                {
                    return Ok(Value::Null);
                }
                let method = self.capture(Method::Download).await?;
                let blob = self.get(result.clone(), Field::Blob).await?;
                let name = self.get(result.clone(), Field::Name).await?;
                self.invoke(method, vec![blob, name]).await?;
                let kept = self.get(result.clone(), Field::Kept).await?;
                self.traverse(Traversal::MarkDownloaded, kept, Value::Undefined)
                    .await?;
                let count = self.get(list, Field::Length).await?;
                let name = self.get(result, Field::Name).await?;
                self.ask(Effect::Saved { count, name }).await
            }
            Command::Remove(ids) => {
                let list = self.pick(ids).await?;
                if !self.get(list.clone(), Field::Length).await?.truthy() {
                    return Ok(number(0.0));
                }
                if self.call(Method::Recording, vec![]).await?.truthy() {
                    return Err(Failure::Recording);
                }
                let confirm = self.capture(Method::Confirm).await?;
                let message = self
                    .call(Method::BatchDeleteText, vec![list.clone()])
                    .await?;
                if !self.invoke(confirm, vec![message]).await?.truthy() {
                    return Ok(number(0.0));
                }
                let pending = self.ask(Effect::Delete(list.clone())).await?;
                self.ask(Effect::Await(pending)).await?;
                self.get(list, Field::Length).await
            }
            Command::Item { kind, item, extra } => self.item(kind, item, extra).await,
            Command::Compare { a, b } => {
                let right = self.get(b, Field::CreatedAt).await?;
                let left = self.get(a, Field::CreatedAt).await?;
                Ok(number(n(&right) - n(&left)))
            }
        }
    }
}

/// Bounded numerical kernel. Browser hosts can submit ordered reads in chunks;
/// native hosts normally call push(left,right) on borrowed PCM directly.
#[derive(Clone, Copy, Debug, Default)]
pub struct PcmAccumulator {
    pub frames: f64,
    pub peak: f64,
    pub sum: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct SampleReads {
    pub peak_left: f64,
    pub peak_right: f64,
    pub left_a: f64,
    pub left_b: f64,
    pub right_a: f64,
    pub right_b: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PcmStatistics {
    pub frames: f64,
    pub rate: f64,
    pub seconds: f64,
    pub peak: f64,
    pub rms: f64,
}
impl PcmAccumulator {
    pub fn add_frames(&mut self, frames: usize) {
        self.frames += frames as f64;
    }
    pub fn push(&mut self, left: f32, right: f32) {
        let l = f64::from(left);
        let r = f64::from(right);
        self.push_reads(SampleReads {
            peak_left: l,
            peak_right: r,
            left_a: l,
            left_b: l,
            right_a: r,
            right_b: r,
        });
    }
    pub fn push_reads(&mut self, s: SampleReads) {
        let l = s.peak_left.abs();
        let r = s.peak_right.abs();
        self.peak = if self.peak.is_nan() || l.is_nan() || r.is_nan() {
            f64::NAN
        } else {
            self.peak.max(l).max(r)
        };
        self.sum += s.left_a * s.left_b + s.right_a * s.right_b;
    }
    pub fn finish(&self, rate: f64, seconds_rate: f64) -> PcmStatistics {
        PcmStatistics {
            frames: self.frames,
            rate,
            seconds: self.frames / seconds_rate,
            peak: self.peak,
            rms: if self.frames != 0.0 {
                (self.sum / (self.frames * 2.0)).sqrt()
            } else {
                0.0
            },
        }
    }
}

// The WASM boundary carries commands, scalar values and opaque host references.
// PCM never enters JSON: a fixed scratch region feeds the shared accumulator.
const STAT_SAMPLES: usize = 1024;
#[derive(Default)]
struct Request {
    owner: u32,
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
struct Stats {
    accumulator: PcmAccumulator,
    scratch: Box<[f64; STAT_SAMPLES * 6]>,
    result: PcmStatistics,
}
impl Default for Stats {
    fn default() -> Self {
        Self {
            accumulator: PcmAccumulator::default(),
            scratch: Box::new([0.0; STAT_SAMPLES * 6]),
            result: PcmAccumulator::default().finish(1.0, 1.0),
        }
    }
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, TakeShelf>,
    requests: BTreeMap<u32, Request>,
    stats: BTreeMap<u32, Stats>,
}
impl Registry {
    fn id(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! { static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default()); }
#[derive(Deserialize)]
struct Input {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_take_shelf_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_take_shelf_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.id() else { return 0 };
        r.owners.insert(id, TakeShelf::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_take_shelf_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(owner) = r.owners.remove(&id) {
            owner.dispose();
        }
        r.requests.retain(|_, v| v.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_shelf_request(owner: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if !r.owners.contains_key(&owner) {
            return 0;
        }
        let Some(id) = r.id() else { return 0 };
        r.requests.insert(
            id,
            Request {
                owner,
                ..Request::default()
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_take_shelf_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().requests.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_shelf_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(v) = r.requests.get_mut(&id) else {
            return 0;
        };
        v.input.resize(len as usize, 0);
        v.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_take_shelf_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut v) = r.requests.remove(&id) else {
            return 0;
        };
        let Ok(input) = serde_json::from_slice::<Input>(&v.input) else {
            r.requests.insert(id, v);
            return 0;
        };
        if let Some(command) = input.command {
            let Some(owner) = r.owners.get(&v.owner) else {
                return 0;
            };
            v.operation = Some(owner.start(command));
        }
        let Some(op) = v.operation.as_mut() else {
            r.requests.insert(id, v);
            return 0;
        };
        v.output =
            serde_json::to_vec(&op.advance(input.reply)).expect("take shelf wire values serialize");
        r.requests.insert(id, v);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_take_shelf_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .requests
            .get(&id)
            .map_or(0, |v| v.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_take_shelf_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().requests.get(&id).map_or(0, |v| v.output.len()))
}
#[no_mangle]
pub extern "C" fn note_take_shelf_live(kind: u32) -> usize {
    REGISTRY.with(|r| {
        let r = r.borrow();
        match kind {
            0 => r.owners.len(),
            1 => r.requests.len(),
            2 => r.stats.len(),
            _ => 0,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.id() else { return 0 };
        r.stats.insert(id, Stats::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().stats.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_stats_capacity() -> usize {
    STAT_SAMPLES
}
#[no_mangle]
pub extern "C" fn note_take_stats_input(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow_mut()
            .stats
            .get_mut(&id)
            .map_or(0, |v| v.scratch.as_mut_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_frames(id: u32, frames: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(v) = r.stats.get_mut(&id) else {
            return 0;
        };
        v.accumulator.add_frames(frames as usize);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_push(id: u32, count: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(v) = r.stats.get_mut(&id) else {
            return 0;
        };
        if count as usize > STAT_SAMPLES {
            return 0;
        }
        for s in v.scratch[..count as usize * 6].as_chunks::<6>().0 {
            v.accumulator.push_reads(SampleReads {
                peak_left: s[0],
                peak_right: s[1],
                left_a: s[2],
                left_b: s[3],
                right_a: s[4],
                right_b: s[5],
            });
        }
        1
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_finish(id: u32, rate: f64, seconds_rate: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(v) = r.stats.get_mut(&id) else {
            return 0;
        };
        v.result = v.accumulator.finish(rate, seconds_rate);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_take_stats_value(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(v) = r.stats.get(&id) else {
            return f64::NAN;
        };
        match field {
            0 => v.result.frames,
            1 => v.result.rate,
            2 => v.result.seconds,
            3 => v.result.peak,
            4 => v.result.rms,
            _ => f64::NAN,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    fn reference(id: u32) -> Value {
        Value::Reference(HostReference { id, truthy: true })
    }
    fn reply(v: Value) -> Reply {
        Reply::Value(v)
    }
    #[derive(Default)]
    struct StorageHost {
        flags: BTreeMap<(u32, String), Value>,
        events: Vec<String>,
        /// Fields whose writes the host refuses (a host error).
        refuse: Vec<Field>,
    }
    impl StorageHost {
        fn id(v: &Value) -> u32 {
            if let Value::Reference(v) = v {
                v.id
            } else {
                panic!("expected reference")
            }
        }
        fn field(f: Field) -> String {
            serde_json::to_value(f).unwrap().as_str().unwrap().into()
        }
        fn field_value(&self, id: u32, field: Field) -> Value {
            self.flags
                .get(&(id, Self::field(field)))
                .cloned()
                .unwrap_or(Value::Undefined)
        }
    }
    impl Host for StorageHost {
        fn effect(&mut self, e: Effect) -> Reply {
            match e {
                Effect::Capture(m) => reply(text(&format!("host:{m:?}"))),
                Effect::CaptureMember { object, field } => {
                    reply(text(&format!("member:{}:{field:?}", Self::id(&object))))
                }
                Effect::Invoke { method, args } => {
                    let Value::Text(m) = method else {
                        panic!("method")
                    };
                    let m = String::from_utf16(&m).unwrap();
                    self.events.push(m.clone());
                    if m == "host:Library" {
                        reply(reference(99))
                    } else if m == "member:99:SaveTake" {
                        reply(reference(Self::id(&args[0]) + 100))
                    } else {
                        reply(Value::Undefined)
                    }
                }
                Effect::Get { object, field } => reply(self.field_value(Self::id(&object), field)),
                Effect::Set {
                    object,
                    field,
                    value,
                } => {
                    let id = Self::id(&object);
                    if self.refuse.iter().any(|f| Self::field(*f) == Self::field(field)) {
                        return Reply::Thrown(reference(500));
                    }
                    let key = Self::field(field);
                    self.events.push(format!("set:{id}:{key}"));
                    self.flags.insert((id, key), value);
                    reply(Value::Undefined)
                }
                _ => panic!("unexpected effect"),
            }
        }
    }
    fn until_await(op: &mut Operation, host: &mut impl Host, mut response: Option<Reply>) -> Value {
        loop {
            match op.advance(response.take()) {
                Advance::Effect(Effect::Await(v)) => return v,
                Advance::Effect(e) => response = Some(host.effect(e)),
                _ => panic!("expected storage await"),
            }
        }
    }
    fn complete(
        op: &mut Operation,
        host: &mut impl Host,
        response: Reply,
    ) -> Result<Value, Failure> {
        let mut response = Some(response);
        loop {
            match op.advance(response.take()) {
                Advance::Effect(e) => response = Some(host.effect(e)),
                Advance::Complete(v) => return Ok(v),
                Advance::Failed(e) => return Err(e),
                Advance::Waiting => panic!("missing effect"),
            }
        }
    }
    #[test]
    fn storage_commit_order_and_independent_completion() {
        let owner = TakeShelf::new();
        let mut host = StorageHost::default();
        for id in [1, 2] {
            host.flags.insert((id, "media".into()), reference(id + 20));
        }
        let mut a = owner.start(Command::Persist(reference(1)));
        let mut b = owner.start(Command::Persist(reference(2)));
        assert_eq!(until_await(&mut a, &mut host, None), reference(101));
        assert_eq!(until_await(&mut b, &mut host, None), reference(102));
        assert_eq!(host.field_value(1, Field::Media), reference(21));
        assert_eq!(host.field_value(1, Field::Saving), Value::Bool(true));
        complete(&mut b, &mut host, reply(Value::Null)).unwrap();
        assert_eq!(host.field_value(2, Field::Media), Value::Null);
        assert_eq!(host.field_value(1, Field::Media), reference(21));
        complete(&mut a, &mut host, reply(Value::Null)).unwrap();
        let persistent = host
            .events
            .iter()
            .position(|v| v == "set:1:persistent")
            .unwrap();
        let released = host.events.iter().position(|v| v == "set:1:media").unwrap();
        assert!(persistent < released);
        assert_eq!(host.field_value(1, Field::Saving), Value::Bool(false));
    }
    #[test]
    fn rejected_save_keeps_payload_and_retry_state() {
        let owner = TakeShelf::new();
        let mut host = StorageHost::default();
        host.flags.insert((1, "media".into()), reference(7));
        let mut op = owner.start(Command::Persist(reference(1)));
        until_await(&mut op, &mut host, None);
        complete(&mut op, &mut host, Reply::Thrown(reference(8))).unwrap();
        assert_eq!(host.field_value(1, Field::Media), reference(7));
        assert_eq!(host.field_value(1, Field::SaveError), Value::Bool(true));
        assert_eq!(host.field_value(1, Field::Saving), Value::Bool(false));
    }
    #[test]
    fn a_stored_take_whose_follow_up_fails_is_saved_never_also_failed() {
        // rust-recording #10: `persistent` was set, then releasing the
        // recording failed, and the take said "save failed" while stored.
        let owner = TakeShelf::new();
        let mut host = StorageHost::default();
        host.flags.insert((1, "media".into()), reference(7));
        host.refuse = vec![Field::Media];
        let mut op = owner.start(Command::Persist(reference(1)));
        until_await(&mut op, &mut host, None);
        complete(&mut op, &mut host, reply(Value::Null)).unwrap();
        let flags = [Field::Saving, Field::SaveError, Field::Persistent]
            .map(|f| host.field_value(1, f));
        assert_eq!(flags, [false, false, true].map(Value::Bool), "stored, not failed");
        assert_eq!(host.field_value(1, Field::Media), reference(7), "still resident");
    }
    #[test]
    fn terminal_owner_does_not_resume_storage_or_start_new_commands() {
        let owner = TakeShelf::new();
        let mut host = StorageHost::default();
        host.flags.insert((1, "media".into()), reference(7));
        let mut op = owner.start(Command::Persist(reference(1)));
        until_await(&mut op, &mut host, None);
        let count = host.events.len();
        owner.dispose();
        assert_eq!(
            complete(&mut op, &mut host, reply(Value::Null)),
            Err(Failure::Disposed)
        );
        assert_eq!(host.events.len(), count);
        assert_eq!(host.field_value(1, Field::Media), reference(7));
        assert_eq!(owner.run(Command::Bytes, &mut host), Err(Failure::Disposed));
    }
    #[test]
    fn stereo_statistics_use_all_chunks_and_double_intermediates() {
        let mut s = PcmAccumulator::default();
        s.add_frames(2);
        s.push(0.5, -0.25);
        s.push(-1.0, 0.75);
        s.add_frames(1);
        s.push(0.125, -0.5);
        let r = s.finish(48_000.0, 24_000.0);
        assert_eq!(r.frames, 3.0);
        assert_eq!(r.rate, 48_000.0);
        assert_eq!(r.seconds, 3.0 / 24_000.0);
        assert_eq!(r.peak, 1.0);
        assert_eq!(
            r.rms,
            ((0.25f64 + 0.0625 + 1.0 + 0.5625 + 0.015625 + 0.25) / 6.0).sqrt()
        );
    }
    #[test]
    fn statistics_preserve_nonfinite_and_ordered_sample_reads() {
        let mut s = PcmAccumulator::default();
        s.add_frames(1);
        s.push_reads(SampleReads {
            peak_left: 0.25,
            peak_right: 0.5,
            left_a: 2.0,
            left_b: 3.0,
            right_a: 4.0,
            right_b: 5.0,
        });
        assert_eq!(s.finish(1.0, 1.0).rms, 13.0f64.sqrt());
        s.push(f32::NAN, 1.0);
        assert!(s.finish(0.0, 0.0).peak.is_nan());
        assert!(s.finish(1.0, 1.0).rms.is_nan());
        let empty = PcmAccumulator::default().finish(0.0, 0.0);
        assert!(empty.seconds.is_nan());
        assert_eq!(empty.rms, 0.0);
    }
}
