//! Recording lifecycle shared by web and native hosts. Media streams, encoders,
//! PCM arrays and journals remain host resources. Replies are explicit resource
//! completions; they do not make a platform encoder's state the lifecycle owner.
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};
pub const RECORD_MAX_BYTES: f64 = 1536.0 * 1024.0 * 1024.0;
pub const SHELF_MAX_BYTES: f64 = 3072.0 * 1024.0 * 1024.0;
pub const PCM_DEADLINE_MS: u32 = 1500;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Video,
    Audio,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Idle,
    Starting,
    Recording,
    Stopping,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub state: Phase,
    pub mode: Option<Mode>,
    pub active: bool,
    pub starting: bool,
    pub stopping: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resource(pub u32);
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journal {
    pub events: Resource,
    pub session: Resource,
    pub bpm: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pcm {
    pub data: Resource,
    pub rate: f64,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeMetadata {
    pub id: String,
    pub created_at: f64,
    pub scene: String,
    pub mode: Option<Mode>,
    pub container_label: String,
    pub container_ext: String,
    pub duration: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Start(Mode),
    Stop(String),
    Track(f64),
    EncoderStopped(Resource),
    PcmStarted(f64),
    PcmGuess(f64),
    PcmReady,
    PcmReleased,
    PcmIncomplete,
    CheckScene,
    SourceChanged,
    Status(String),
    Budget,
    Background,
    GraphicsLost,
    EncoderError,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    EncoderAvailable,
    CaptureSession,
    CaptureEmit,
    PublishRecording {
        method: Resource,
        snapshot: Snapshot,
    },
    EmitRecording {
        method: Resource,
        snapshot: Snapshot,
    },
    SyncWarning,
    Status(String),
    EnsureAudio,
    ResumeAudio,
    AwaitReady,
    Hidden,
    Interrupted,
    AudioContext,
    ContextRate(Resource),
    ShelfBytes,
    PrepareAudio(Resource),
    PrepareFilm,
    PickMime(Mode),
    World,
    ClearChunks,
    CreateEncoder {
        mime: String,
    },
    CreatePcm,
    AsyncBoundary,
    Now,
    JournalBegin,
    InstallEncoderHandlers(Resource),
    StartEncoder {
        encoder: Resource,
        slice: u32,
    },
    EncoderActive,
    StopEncoder,
    SourceChanged,
    StopTracks,
    ClearSurface,
    DisconnectDestination,
    ClearEncoder,
    EncoderMime(Resource),
    MediaBlob {
        mime: String,
    },
    CloseHeld,
    EndJournal,
    FlushPcm {
        deadline: u32,
    },
    BusDelay(f64),
    CaptureFinish,
    FinishEvents {
        method: Resource,
        journal: Resource,
        session: Resource,
        rate: f64,
        start: f64,
        delay: Resource,
    },
    TakeId,
    DateNow,
    Stamp,
    MakeTake {
        metadata: TakeMetadata,
        media: Resource,
        pcm: Resource,
        events: Resource,
        session: Resource,
        bpm: Option<f64>,
        stamp: Resource,
    },
    InsertTake(Resource),
    RenderShelf,
    PersistTake(Resource),
    ShowTakes,
    AbortJournal,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Unit,
    Bool(bool),
    Number(f64),
    Text(String),
    Resource(Resource),
    Journal(Journal),
    Pcm(Pcm),
    Thrown(Resource),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    Disposed,
    InvalidReply,
    Interrupted,
    /// A Stop arrived while the take was starting (never leaves the worker).
    Cancelled,
    Host(Resource),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    Unit,
    Number(f64),
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
/// The recorder's one stored phase (rust-recording #2). `Snapshot` and every
/// check read it; the worker's transitions are its only writers.
#[derive(Clone, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    /// A take is starting: `encoder` once the host made one; `stop` holds a
    /// Stop (or Background, a lost source, the limit) that arrived meanwhile,
    /// with its notice, honoured as soon as the start can take it.
    Starting {
        encoder: bool,
        stop: Option<String>,
    },
    Recording,
    Stopping,
}
#[derive(Default)]
struct State {
    disposed: bool,
    stage: Stage,
    mode: Option<Mode>,
    bytes: f64,
    start_ms: f64,
    stop_ms: f64,
    notice: String,
    scene: String,
    pcm: bool,
    pcm_start: Option<f64>,
    pcm_guess: f64,
    last_frame: Option<u32>,
    fit: [f64; 6],
}
#[derive(Clone)]
pub struct Recorder {
    state: Rc<RefCell<State>>,
}
impl Default for Recorder {
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                scene: "pool".into(),
                ..State::default()
            })),
        }
    }
}
fn minimum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.min(b)
    }
}
pub fn required_bytes(mode: Mode, rate: f64) -> f64 {
    300.0
        * (rate * 8.0
            + (if mode == Mode::Video {
                12256000.0
            } else {
                256000.0
            }) / 8.0
                * 3.0)
}
pub fn budget(shelf_bytes: f64) -> f64 {
    minimum(RECORD_MAX_BYTES, SHELF_MAX_BYTES - shelf_bytes)
}
pub fn even_dimension(value: f64) -> f64 {
    let v = (value / 2.0).floor() * 2.0;
    if v.is_nan() {
        v
    } else {
        v.max(2.0)
    }
}
pub fn frame_rate(film: bool, fallback: bool) -> u32 {
    if !film {
        60
    } else if fallback {
        24
    } else {
        0
    }
}
const LIMIT:&str="Take reached the recording buffer limit. Finishing your take; download it before recording again.";
const SCENE: &str = "Film ended when the scene changed. Your take is ready to download.";
const BACKGROUND:&str="Recording stopped because the app went into the background. Download your take before leaving.";
const GRAPHICS: &str = "Graphics were interrupted. Download your take before reloading.";
const CANCELLED: &str = "Recording stopped before it began. No take was made.";
const LOST: &str = "The take could not be saved. Try recording again.";
const ENCODER: &str = "Recording was interrupted. Download and check the partial take.";
const INCOMPLETE: &str =
    "Audio was interrupted; the end of this take may be incomplete. Download and check it.";
impl State {
    /// The host holds an encoder for the take.
    fn encoder(&self) -> bool {
        matches!(
            self.stage,
            Stage::Starting { encoder: true, .. } | Stage::Recording | Stage::Stopping
        )
    }
}
impl Recorder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn snapshot(&self) -> Snapshot {
        let s = self.state.borrow();
        Snapshot {
            state: match s.stage {
                Stage::Idle => Phase::Idle,
                Stage::Starting { .. } => Phase::Starting,
                Stage::Recording => Phase::Recording,
                Stage::Stopping => Phase::Stopping,
            },
            mode: s.mode,
            active: s.stage != Stage::Idle,
            starting: matches!(s.stage, Stage::Starting { .. }),
            stopping: s.stage == Stage::Stopping,
        }
    }
    pub fn dispose(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.stage = Stage::Idle;
        s.mode = None;
        s.pcm = false;
        s.last_frame = None;
    }
    pub fn disposed(&self) -> bool {
        self.state.borrow().disposed
    }
    pub fn frame_eligible(&self, context: bool, same_source: bool) -> bool {
        let s = self.state.borrow();
        !s.disposed && context && same_source && s.stage != Stage::Stopping
    }
    /// The host gives a stable token for its current exposure identity; unstamped
    /// renderers copy every frame. No resource reference or per-frame allocation.
    pub fn accept_frame(&self, stamp: Option<u32>) -> bool {
        let mut s = self.state.borrow_mut();
        if s.disposed {
            return false;
        }
        if stamp.is_some() && stamp == s.last_frame {
            return false;
        }
        s.last_frame = stamp;
        true
    }
    /// Read dimensions in the host's original order, then preserve f64 arithmetic.
    pub fn fit_frame(
        &self,
        width: f64,
        height: f64,
        scale_width: f64,
        scale_height: f64,
        draw_width: f64,
        draw_height: f64,
    ) {
        let scale = minimum(width / scale_width, height / scale_height);
        let dw = draw_width * scale;
        let dh = draw_height * scale;
        self.state.borrow_mut().fit = [
            width,
            height,
            (width - dw) / 2.0,
            (height - dh) / 2.0,
            dw,
            dh,
        ];
    }
    pub fn frame_plan(&self) -> [f64; 6] {
        self.state.borrow().fit
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            recorder: self.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<Outcome, Failure> {
        let mut operation = self.start(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(e) => reply = Some(host.effect(e)),
                Advance::Complete(v) => return Ok(v),
                Advance::Failed(e) => return Err(e),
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
    mailbox: Rc<RefCell<Mailbox>>,
    future: Pin<Box<dyn Future<Output = Result<Outcome, Failure>>>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply)
        }
        match self
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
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
struct Worker {
    recorder: Recorder,
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    fn check(&self) -> Result<(), Failure> {
        if self.recorder.disposed() {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        self.check()?;
        let r = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        self.check()?;
        if let Reply::Thrown(e) = r {
            Err(Failure::Host(e))
        } else {
            Ok(r)
        }
    }
    async fn unit(&self, e: Effect) -> Result<(), Failure> {
        match self.ask(e).await? {
            Reply::Unit => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn boolean(&self, e: Effect) -> Result<bool, Failure> {
        match self.ask(e).await? {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn number(&self, e: Effect) -> Result<f64, Failure> {
        match self.ask(e).await? {
            Reply::Number(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn text(&self, e: Effect) -> Result<String, Failure> {
        match self.ask(e).await? {
            Reply::Text(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn reference(&self, e: Effect) -> Result<Resource, Failure> {
        match self.ask(e).await? {
            Reply::Resource(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn publish(&self) -> Result<(), Failure> {
        let method = self.reference(Effect::CaptureSession).await?;
        self.unit(Effect::PublishRecording {
            method,
            snapshot: self.recorder.snapshot(),
        })
        .await?;
        let method = self.reference(Effect::CaptureEmit).await?;
        self.unit(Effect::EmitRecording {
            method,
            snapshot: self.recorder.snapshot(),
        })
        .await
    }
    async fn cleanup(&self) -> Result<(), Failure> {
        self.unit(Effect::StopTracks).await?;
        self.unit(Effect::ClearSurface).await?;
        self.recorder.state.borrow_mut().last_frame = None;
        self.unit(Effect::DisconnectDestination).await?;
        {
            let mut s = self.recorder.state.borrow_mut();
            s.stage = Stage::Idle;
            s.mode = None;
        }
        self.unit(Effect::ClearEncoder).await?;
        self.publish().await?;
        self.unit(Effect::SyncWarning).await
    }
    /// The take is over whatever failed: the phase is Idle first, then every
    /// release step runs (a failing one does not skip the rest) and the first
    /// error, if any, is returned after the last. Disposal ends it at once.
    async fn recover(&self) -> Result<(), Failure> {
        {
            let mut s = self.recorder.state.borrow_mut();
            s.stage = Stage::Idle;
            s.mode = None;
            s.last_frame = None;
        }
        let mut first = None;
        let pcm = self.recorder.state.borrow().pcm;
        let mut note = |result: Result<(), Failure>| -> Result<(), Failure> {
            match result {
                Err(Failure::Disposed) => Err(Failure::Disposed),
                Err(error) => {
                    first.get_or_insert(error);
                    Ok(())
                }
                Ok(()) => Ok(()),
            }
        };
        if pcm {
            note(self.flush().await.map(|_| ()))?;
        }
        for effect in [
            Effect::AbortJournal,
            Effect::StopTracks,
            Effect::ClearSurface,
            Effect::DisconnectDestination,
            Effect::ClearEncoder,
        ] {
            note(self.unit(effect).await)?;
        }
        note(self.publish().await)?;
        note(self.unit(Effect::SyncWarning).await)?;
        first.map_or(Ok(()), Err)
    }
    /// A stop that arrived while the take was starting: the start ends
    /// here, with no take (README pass 3: Stop always stops).
    fn stop_requested(&self) -> Result<(), Failure> {
        match &self.recorder.state.borrow().stage {
            Stage::Starting { stop: Some(_), .. } => Err(Failure::Cancelled),
            _ => Ok(()),
        }
    }
    async fn flush(&self) -> Result<Pcm, Failure> {
        match self
            .ask(Effect::FlushPcm {
                deadline: PCM_DEADLINE_MS,
            })
            .await?
        {
            Reply::Pcm(v) => {
                self.recorder.state.borrow_mut().pcm = false;
                Ok(v)
            }
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn stop(&self, notice: String) -> Result<(), Failure> {
        let allowed = {
            let mut s = self.recorder.state.borrow_mut();
            if let Stage::Starting { stop, .. } = &mut s.stage {
                // Queued, never dropped: the start honours it.
                stop.get_or_insert(notice);
                return Ok(());
            }
            s.stage == Stage::Recording
        };
        if !allowed {
            return Ok(());
        }
        if !notice.is_empty() {
            self.recorder.state.borrow_mut().notice = notice;
        }
        let now = self.number(Effect::Now).await?;
        self.recorder.state.borrow_mut().stop_ms = now;
        if self.boolean(Effect::EncoderActive).await? {
            self.recorder.state.borrow_mut().stage = Stage::Stopping;
            self.unit(Effect::StopEncoder).await?;
            self.publish().await?;
        }
        Ok(())
    }
    async fn begin(&self, mode: Mode) -> Result<(), Failure> {
        let busy = self.recorder.state.borrow().stage != Stage::Idle;
        if busy {
            return Ok(());
        }
        if !self.boolean(Effect::EncoderAvailable).await? {
            return self
                .unit(Effect::Status(
                    "Recording is unavailable in this browser. Try a current Chrome or Safari."
                        .into(),
                ))
                .await;
        }
        {
            let mut s = self.recorder.state.borrow_mut();
            s.stage = Stage::Starting {
                encoder: false,
                stop: None,
            };
            s.notice.clear();
            s.bytes = 0.0;
            s.stop_ms = 0.0;
        }
        self.publish().await?;
        self.unit(Effect::SyncWarning).await?;
        if let Err(error) = self.begin_inner(mode).await {
            if error == Failure::Disposed {
                return Err(error);
            }
            let cancelled = match &self.recorder.state.borrow().stage {
                Stage::Starting {
                    stop: Some(notice), ..
                } => Some(notice.clone()),
                _ => None,
            };
            self.recover().await?;
            let status = match cancelled {
                Some(notice) if !notice.is_empty() => notice,
                Some(_) => CANCELLED.into(),
                None => {
                    "Recording could not start. Try again, or reload after downloading your takes."
                        .into()
                }
            };
            self.unit(Effect::Status(status)).await?;
        }
        Ok(())
    }
    async fn begin_inner(&self, mode: Mode) -> Result<(), Failure> {
        self.unit(Effect::EnsureAudio).await?;
        self.unit(Effect::ResumeAudio).await?;
        self.unit(Effect::AwaitReady).await?;
        self.stop_requested()?;
        if self.boolean(Effect::Hidden).await? || self.boolean(Effect::Interrupted).await? {
            return Err(Failure::Interrupted);
        }
        let ctx = self.reference(Effect::AudioContext).await?;
        let shelf = self.number(Effect::ShelfBytes).await?;
        let rate = self.number(Effect::ContextRate(ctx)).await?;
        if budget(shelf) < required_bytes(mode, rate) {
            self.cleanup().await?;
            self.unit(Effect::Status("The take shelf is nearly full. Download and delete earlier takes to make room for a full recording.".into())).await?;
            return Ok(());
        }
        self.unit(Effect::PrepareAudio(ctx)).await?;
        if mode == Mode::Video {
            self.unit(Effect::PrepareFilm).await?;
        }
        let mime = self.text(Effect::PickMime(mode)).await?;
        self.unit(Effect::ClearChunks).await?;
        self.recorder.state.borrow_mut().mode = Some(mode);
        let scene = self.text(Effect::World).await?;
        self.recorder.state.borrow_mut().scene = scene;
        self.stop_requested()?;
        let encoder = self.reference(Effect::CreateEncoder { mime }).await?;
        if let Stage::Starting { encoder: made, .. } = &mut self.recorder.state.borrow_mut().stage {
            *made = true;
        }
        self.unit(Effect::AwaitReady).await?;
        self.recorder.state.borrow_mut().pcm_start = None;
        self.unit(Effect::CreatePcm).await?;
        self.recorder.state.borrow_mut().pcm = true;
        self.unit(Effect::AsyncBoundary).await?;
        let now = self.number(Effect::Now).await?;
        self.recorder.state.borrow_mut().start_ms = now;
        self.unit(Effect::JournalBegin).await?;
        self.unit(Effect::InstallEncoderHandlers(encoder)).await?;
        self.stop_requested()?;
        self.unit(Effect::StartEncoder {
            encoder,
            slice: 250,
        })
        .await?;
        let queued = {
            // Started, unless the encoder already ended meanwhile (`ended`
            // owns the take from Stopping on).
            let mut s = self.recorder.state.borrow_mut();
            match std::mem::take(&mut s.stage) {
                Stage::Starting { stop, .. } => {
                    s.stage = Stage::Recording;
                    stop
                }
                other => {
                    s.stage = other;
                    None
                }
            }
        };
        if let Some(notice) = queued {
            // A stop that came while the encoder started ends the take now.
            self.stop(notice).await?;
            return Ok(());
        }
        self.unit(Effect::Status(
            "Recording. Stop to finish your take.".into(),
        ))
        .await?;
        self.publish().await
    }
    /// The encoder stopped (asked to, or by itself). A host error on the way
    /// to the take is caught like a failed start: the recorder never stays
    /// Stopping (rust-recording #2 bug 1).
    async fn ended(&self, encoder: Resource) -> Result<(), Failure> {
        if self.recorder.state.borrow().stage == Stage::Idle {
            return Ok(());
        }
        match self.ended_inner(encoder).await {
            Err(Failure::Disposed) => Err(Failure::Disposed),
            Err(_) => {
                self.recover().await?;
                self.unit(Effect::Status(LOST.into())).await
            }
            Ok(()) => Ok(()),
        }
    }
    async fn ended_inner(&self, encoder: Resource) -> Result<(), Failure> {
        self.recorder.state.borrow_mut().stage = Stage::Stopping;
        self.publish().await?;
        let mime = self.text(Effect::EncoderMime(encoder)).await?;
        let mp4 = mime.contains("mp4");
        let mode = self.recorder.state.borrow().mode;
        let blob_mime = if mime.is_empty() {
            if mode == Some(Mode::Video) {
                "video/webm".into()
            } else {
                "audio/webm".into()
            }
        } else {
            mime
        };
        let media = self
            .reference(Effect::MediaBlob { mime: blob_mime })
            .await?;
        let stop = self.recorder.state.borrow().stop_ms;
        let end = if stop == 0.0 || stop.is_nan() {
            self.number(Effect::Now).await?
        } else {
            stop
        };
        let end_ms = end - self.recorder.state.borrow().start_ms;
        self.unit(Effect::CloseHeld).await?;
        let journal = match self.ask(Effect::EndJournal).await? {
            Reply::Journal(v) => v,
            _ => return Err(Failure::InvalidReply),
        };
        let pcm = self.flush().await?;
        let start = {
            let s = self.recorder.state.borrow();
            s.pcm_start
                .unwrap_or_else(|| crate::timeline_edit::round(s.pcm_guess * pcm.rate))
        };
        let method = self.reference(Effect::CaptureFinish).await?;
        let delay = self.reference(Effect::BusDelay(pcm.rate)).await?;
        let events = self
            .reference(Effect::FinishEvents {
                method,
                journal: journal.events,
                session: journal.session,
                rate: pcm.rate,
                start,
                delay,
            })
            .await?;
        let id = self.text(Effect::TakeId).await?;
        let created_at = self.number(Effect::DateNow).await?;
        let metadata = {
            let s = self.recorder.state.borrow();
            let video = s.mode == Some(Mode::Video);
            TakeMetadata {
                id,
                created_at,
                scene: s.scene.clone(),
                mode: s.mode,
                container_label: if mp4 {
                    if video {
                        "MP4"
                    } else {
                        "M4A"
                    }
                } else {
                    "WEBM"
                }
                .into(),
                container_ext: if mp4 {
                    if video {
                        ".mp4"
                    } else {
                        ".m4a"
                    }
                } else {
                    ".webm"
                }
                .into(),
                duration: end_ms / 1000.0,
            }
        };
        let stamp = self.reference(Effect::Stamp).await?;
        let take = self
            .reference(Effect::MakeTake {
                metadata,
                media,
                pcm: pcm.data,
                events,
                session: journal.session,
                bpm: journal.bpm,
                stamp,
            })
            .await?;
        self.unit(Effect::InsertTake(take)).await?;
        self.cleanup().await?;
        self.unit(Effect::RenderShelf).await?;
        self.unit(Effect::PersistTake(take)).await?;
        self.unit(Effect::ShowTakes).await?;
        let notice = {
            let s = self.recorder.state.borrow();
            if s.notice.is_empty() {
                "Take ready. Check its save status below.".into()
            } else {
                s.notice.clone()
            }
        };
        self.unit(Effect::Status(notice)).await
    }
    async fn execute(&self, command: Command) -> Result<Outcome, Failure> {
        self.check()?;
        match command {
            Command::Start(m) => self.begin(m).await?,
            Command::Stop(s) => self.stop(s).await?,
            Command::Track(bytes) => {
                self.recorder.state.borrow_mut().bytes += bytes;
                let captured = self.recorder.state.borrow().bytes;
                let shelf = self.number(Effect::ShelfBytes).await?;
                let reached = captured >= budget(shelf);
                if reached {
                    self.stop(LIMIT.into()).await?;
                }
            }
            Command::EncoderStopped(e) => self.ended(e).await?,
            Command::PcmStarted(f) => {
                let mut s = self.recorder.state.borrow_mut();
                if s.stage != Stage::Idle {
                    s.pcm_start = Some(f);
                }
            }
            Command::PcmGuess(t) => self.recorder.state.borrow_mut().pcm_guess = t,
            // A late callback after the take ended names no live capture.
            Command::PcmReady => {
                let mut s = self.recorder.state.borrow_mut();
                s.pcm = s.stage != Stage::Idle;
            }
            Command::PcmReleased => self.recorder.state.borrow_mut().pcm = false,
            Command::PcmIncomplete => self.recorder.state.borrow_mut().notice = INCOMPLETE.into(),
            Command::CheckScene => {
                let video = {
                    let s = self.recorder.state.borrow();
                    s.encoder() && s.mode == Some(Mode::Video)
                };
                if video && self.boolean(Effect::SourceChanged).await? {
                    self.stop(SCENE.into()).await?;
                }
            }
            Command::SourceChanged => self.stop(SCENE.into()).await?,
            Command::Status(t) => self.unit(Effect::Status(t)).await?,
            Command::Budget => {
                return Ok(Outcome::Number(budget(
                    self.number(Effect::ShelfBytes).await?,
                )))
            }
            Command::Background => {
                if self.boolean(Effect::Hidden).await? {
                    self.stop(BACKGROUND.into()).await?;
                }
            }
            Command::GraphicsLost => self.stop(GRAPHICS.into()).await?,
            Command::EncoderError => self.stop(ENCODER.into()).await?,
        }
        Ok(Outcome::Unit)
    }
}
// Lifecycle-only request buffers. Frame operations below never create a request.
#[derive(Default)]
struct Request {
    owner: u32,
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, Recorder>,
    requests: BTreeMap<u32, Request>,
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
pub extern "C" fn note_recorder_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_recorder_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.id() else { return 0 };
        r.owners.insert(id, Recorder::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(owner) = r.owners.remove(&id) {
            owner.dispose()
        }
        r.requests.retain(|_, v| v.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_recorder_request(owner: u32) -> u32 {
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
pub extern "C" fn note_recorder_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().requests.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_recorder_input(id: u32, len: u32) -> usize {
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
pub extern "C" fn note_recorder_step(id: u32) -> u32 {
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
        v.output = serde_json::to_vec(&op.advance(input.reply)).expect("recorder wire serializes");
        r.requests.insert(id, v);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .requests
            .get(&id)
            .map_or(0, |v| v.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().requests.get(&id).map_or(0, |v| v.output.len()))
}
#[no_mangle]
pub extern "C" fn note_recorder_live(kind: u32) -> usize {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.owners.len()
        } else {
            r.requests.len()
        }
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_value(owner: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(v) = r.owners.get(&owner) else {
            return f64::NAN;
        };
        let s = v.snapshot();
        match field {
            0 => match s.state {
                Phase::Idle => 0.0,
                Phase::Starting => 1.0,
                Phase::Recording => 2.0,
                Phase::Stopping => 3.0,
            },
            1 => {
                if s.active {
                    1.0
                } else {
                    0.0
                }
            }
            2 => match s.mode {
                None => 0.0,
                Some(Mode::Video) => 1.0,
                Some(Mode::Audio) => 2.0,
            },
            5 => {
                if v.state.borrow().encoder() {
                    1.0
                } else {
                    0.0
                }
            }
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_required(mode: u32, rate: f64) -> f64 {
    required_bytes(if mode == 1 { Mode::Video } else { Mode::Audio }, rate)
}
#[no_mangle]
pub extern "C" fn note_recorder_constant(field: u32) -> f64 {
    match field {
        0 => RECORD_MAX_BYTES,
        1 => SHELF_MAX_BYTES,
        _ => f64::from(PCM_DEADLINE_MS),
    }
}
#[no_mangle]
pub extern "C" fn note_recorder_even(value: f64) -> f64 {
    even_dimension(value)
}
#[no_mangle]
pub extern "C" fn note_recorder_fps(film: u32, fallback: u32) -> u32 {
    frame_rate(film != 0, fallback != 0)
}
#[no_mangle]
pub extern "C" fn note_recorder_frame_gate(owner: u32, context: u32, same: u32) -> u32 {
    REGISTRY.with(|r| {
        u32::from(
            r.borrow()
                .owners
                .get(&owner)
                .is_some_and(|v| v.frame_eligible(context != 0, same != 0)),
        )
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_frame_accept(owner: u32, stamp: u32) -> u32 {
    REGISTRY.with(|r| {
        u32::from(
            r.borrow()
                .owners
                .get(&owner)
                .is_some_and(|v| v.accept_frame((stamp != 0).then_some(stamp))),
        )
    })
}
#[no_mangle]
pub extern "C" fn note_recorder_frame_fit(
    owner: u32,
    w: f64,
    h: f64,
    sw: f64,
    sh: f64,
    dw: f64,
    dh: f64,
) {
    REGISTRY.with(|r| {
        if let Some(v) = r.borrow().owners.get(&owner) {
            v.fit_frame(w, h, sw, sh, dw, dh);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_recorder_frame_value(owner: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&owner)
            .and_then(|v| v.frame_plan().get(field as usize).copied())
            .unwrap_or(f64::NAN)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Platform {
        trace: Vec<String>,
        shelf: f64,
        hidden: bool,
        active: bool,
        clock: f64,
        controller: Recorder,
        fail: Option<&'static str>,
        stop_on_publish: bool,
    }
    impl Platform {
        fn new(controller: Recorder) -> Self {
            Self {
                trace: Vec::new(),
                shelf: 0.0,
                hidden: false,
                active: true,
                clock: 1000.0,
                controller,
                fail: None,
                stop_on_publish: false,
            }
        }
    }
    impl Host for Platform {
        fn effect(&mut self, e: Effect) -> Reply {
            let name = format!("{e:?}");
            self.trace.push(name.clone());
            if self.fail.is_some_and(|f| name.starts_with(f)) {
                self.fail = None;
                return Reply::Thrown(Resource(999));
            }
            match e {
                Effect::EncoderAvailable => Reply::Bool(true),
                Effect::CaptureSession | Effect::CaptureEmit | Effect::CaptureFinish => {
                    Reply::Resource(Resource(10))
                }
                Effect::Hidden => Reply::Bool(self.hidden),
                Effect::Interrupted => Reply::Bool(false),
                Effect::AudioContext => Reply::Resource(Resource(1)),
                Effect::ContextRate(_) => Reply::Number(48000.0),
                Effect::ShelfBytes => Reply::Number(self.shelf),
                Effect::PickMime(_) => Reply::Text("audio/mp4".into()),
                Effect::World => Reply::Text("garden".into()),
                Effect::CreateEncoder { .. } => Reply::Resource(Resource(2)),
                Effect::Now => Reply::Number(self.clock),
                Effect::EncoderActive => Reply::Bool(self.active),
                Effect::SourceChanged => Reply::Bool(false),
                Effect::EncoderMime(_) => Reply::Text("audio/mp4".into()),
                Effect::MediaBlob { .. } => Reply::Resource(Resource(3)),
                Effect::EndJournal => Reply::Journal(Journal {
                    events: Resource(4),
                    session: Resource(5),
                    bpm: Some(120.0),
                }),
                Effect::FlushPcm { deadline } => {
                    assert_eq!(deadline, 1500);
                    Reply::Pcm(Pcm {
                        data: Resource(6),
                        rate: 48000.0,
                    })
                }
                Effect::BusDelay(_) => Reply::Resource(Resource(7)),
                Effect::FinishEvents { .. } => Reply::Resource(Resource(8)),
                Effect::TakeId => Reply::Text("take-1".into()),
                Effect::DateNow => Reply::Number(123456.0),
                Effect::Stamp => Reply::Resource(Resource(9)),
                Effect::MakeTake { metadata, .. } => {
                    assert_eq!(metadata.container_label, "M4A");
                    assert_eq!(metadata.container_ext, ".m4a");
                    Reply::Resource(Resource(11))
                }
                Effect::PublishRecording { snapshot, .. }
                    if snapshot.state == Phase::Recording && self.stop_on_publish =>
                {
                    self.stop_on_publish = false;
                    let c = self.controller.clone();
                    c.run(Command::Stop("nested".into()), self).unwrap();
                    Reply::Unit
                }
                _ => Reply::Unit,
            }
        }
    }
    fn run(r: &Recorder, h: &mut Platform, c: Command) {
        r.run(c, h).unwrap();
    }
    fn position(h: &Platform, name: &str) -> usize {
        h.trace.iter().position(|v| v.starts_with(name)).unwrap()
    }
    #[test]
    fn admission_caps_and_fixed_surface_are_portable() {
        for rate in [44100.0, 48000.0, 96000.0] {
            assert!(required_bytes(Mode::Video, rate) <= RECORD_MAX_BYTES);
            assert!(required_bytes(Mode::Audio, rate) < required_bytes(Mode::Video, rate));
        }
        assert_eq!(budget(SHELF_MAX_BYTES + 1.0), -1.0);
        assert_eq!(even_dimension(1001.0), 1000.0);
        assert_eq!(even_dimension(1.0), 2.0);
        assert_eq!(
            [
                frame_rate(false, false),
                frame_rate(true, false),
                frame_rate(true, true)
            ],
            [60, 0, 24]
        );
    }
    #[test]
    fn complete_take_orders_commit_before_cleanup_and_persistence() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        run(&r, &mut h, Command::Start(Mode::Audio));
        assert_eq!(r.snapshot().state, Phase::Recording);
        h.clock = 3500.0;
        run(&r, &mut h, Command::Stop("".into()));
        assert_eq!(r.snapshot().state, Phase::Stopping);
        run(&r, &mut h, Command::EncoderStopped(Resource(2)));
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(position(&h, "InsertTake") < position(&h, "StopTracks"));
        assert!(position(&h, "StopTracks") < position(&h, "RenderShelf"));
        assert!(position(&h, "PersistTake") < position(&h, "ShowTakes"));
        let made = h.trace.iter().find(|v| v.starts_with("MakeTake")).unwrap();
        assert!(made.contains("duration: 2.5"));
    }
    /// Drive `op` until it yields an effect named `name` (answered by the
    /// platform before it), and return that effect unanswered.
    fn until(op: &mut Operation, h: &mut Platform, name: &str) -> Effect {
        let mut reply = None;
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(e) if format!("{e:?}").starts_with(name) => return e,
                Advance::Effect(e) => reply = Some(h.effect(e)),
                _ => panic!("the operation ended before {name}"),
            }
        }
    }
    fn finish(op: &mut Operation, h: &mut Platform, reply: Reply) {
        let mut reply = Some(reply);
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(e) => reply = Some(h.effect(e)),
                Advance::Complete(_) => return,
                other => panic!(
                    "the operation failed: {}",
                    matches!(other, Advance::Failed(_))
                ),
            }
        }
    }
    /// README pass 3: Stop always stops, even while a take starts. A Stop
    /// during the start is queued, and the start ends with no take; a
    /// second Start meanwhile still does nothing.
    #[test]
    fn a_stop_while_starting_cancels_the_start() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        let mut op = r.start(Command::Start(Mode::Audio));
        until(&mut op, &mut h, "ResumeAudio");
        let count = h.trace.len();
        run(&r, &mut h, Command::Stop(String::new()));
        run(&r, &mut h, Command::Start(Mode::Video));
        assert_eq!(count, h.trace.len());
        assert_eq!(r.snapshot().state, Phase::Starting);
        finish(&mut op, &mut h, Reply::Unit);
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(!h.trace.iter().any(|v| v.starts_with("CreateEncoder")));
        assert!(h.trace.iter().any(|v| v.contains(CANCELLED)));
        // The next Record records.
        run(&r, &mut h, Command::Start(Mode::Audio));
        assert_eq!(r.snapshot().state, Phase::Recording);
    }
    /// The tab hidden while the take starts: Background is queued too, and
    /// its notice says why there is no take.
    #[test]
    fn going_to_the_background_while_starting_is_honoured() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        let mut op = r.start(Command::Start(Mode::Audio));
        until(&mut op, &mut h, "AwaitReady");
        h.hidden = true;
        run(&r, &mut h, Command::Background);
        h.hidden = false;
        finish(&mut op, &mut h, Reply::Unit);
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(h.trace.iter().any(|v| v.contains(BACKGROUND)));
    }
    /// A Stop while the encoder itself starts stops the take as soon as it
    /// runs: Stopping, then a take, never a take that records on.
    #[test]
    fn a_stop_while_the_encoder_starts_stops_it_once_started() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        let mut op = r.start(Command::Start(Mode::Audio));
        let start = until(&mut op, &mut h, "StartEncoder");
        h.trace.push(format!("{start:?}"));
        run(&r, &mut h, Command::Stop(String::new()));
        finish(&mut op, &mut h, Reply::Unit);
        assert_eq!(r.snapshot().state, Phase::Stopping);
        assert_eq!(
            h.trace
                .iter()
                .filter(|v| v.starts_with("StopEncoder"))
                .count(),
            1
        );
        run(&r, &mut h, Command::EncoderStopped(Resource(2)));
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(h.trace.iter().any(|v| v.starts_with("InsertTake")));
    }
    /// rust-recording #2 bug 1: a host error while the take is being made
    /// never leaves the recorder Stopping; it says so and records again.
    #[test]
    fn a_host_error_while_ending_returns_to_idle() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        run(&r, &mut h, Command::Start(Mode::Audio));
        run(&r, &mut h, Command::Stop(String::new()));
        h.fail = Some("MakeTake");
        run(&r, &mut h, Command::EncoderStopped(Resource(2)));
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(h.trace.last().unwrap().contains(LOST));
        assert!(h.trace.iter().any(|v| v.starts_with("ClearEncoder")));
        run(&r, &mut h, Command::Start(Mode::Audio));
        assert_eq!(r.snapshot().state, Phase::Recording);
    }
    /// rust-recording #2 bug 3: a PCM callback after the take ended names
    /// no capture, so a later failed start flushes nothing.
    #[test]
    fn a_late_pcm_callback_after_the_take_is_ignored() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        run(&r, &mut h, Command::PcmReady);
        assert!(!r.state.borrow().pcm);
        h.fail = Some("PrepareAudio");
        run(&r, &mut h, Command::Start(Mode::Audio));
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(!h.trace.iter().any(|v| v.starts_with("FlushPcm")));
    }
    #[test]
    fn rejected_admission_cleans_up_without_encoder() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        h.shelf = SHELF_MAX_BYTES;
        run(&r, &mut h, Command::Start(Mode::Video));
        assert_eq!(r.snapshot().state, Phase::Idle);
        assert!(!h.trace.iter().any(|v| v.starts_with("CreateEncoder")));
        assert!(h.trace.iter().any(|v| v.contains("nearly full")));
    }
    #[test]
    fn reentrant_publish_uses_latest_flags_for_following_event() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        h.stop_on_publish = true;
        run(&r, &mut h, Command::Start(Mode::Audio));
        assert_eq!(r.snapshot().state, Phase::Stopping);
        assert!(h.trace.last().unwrap().contains("stopping: true"));
    }
    #[test]
    fn disposal_abandons_suspended_operations() {
        let r = Recorder::new();
        let mut op = r.start(Command::Start(Mode::Audio));
        assert!(matches!(
            op.advance(None),
            Advance::Effect(Effect::EncoderAvailable)
        ));
        r.dispose();
        assert!(matches!(
            op.advance(Some(Reply::Bool(true))),
            Advance::Failed(Failure::Disposed)
        ));
        assert!(!r.frame_eligible(true, true));
    }
    #[test]
    fn exposure_tokens_and_fit_keep_stable_bounded_frame_state() {
        let r = Recorder::new();
        assert!(r.accept_frame(Some(1)));
        assert!(!r.accept_frame(Some(1)));
        assert!(r.accept_frame(None));
        assert!(r.accept_frame(None));
        r.fit_frame(1000.0, 800.0, 500.0, 800.0, 500.0, 800.0);
        assert_eq!(r.frame_plan(), [1000.0, 800.0, 250.0, 0.0, 500.0, 800.0]);
        r.fit_frame(1000.0, 800.0, 2000.0, 500.0, 2000.0, 500.0);
        assert_eq!(r.frame_plan(), [1000.0, 800.0, 0.0, 275.0, 1000.0, 250.0]);
    }
    #[test]
    fn limit_stops_once_and_preserves_explicit_notice_until_pcm_timeout() {
        let r = Recorder::new();
        let mut h = Platform::new(r.clone());
        run(&r, &mut h, Command::Start(Mode::Audio));
        run(&r, &mut h, Command::Track(RECORD_MAX_BYTES));
        run(&r, &mut h, Command::Track(1.0));
        assert_eq!(
            h.trace
                .iter()
                .filter(|v| v.starts_with("StopEncoder"))
                .count(),
            1
        );
        run(&r, &mut h, Command::PcmIncomplete);
        run(&r, &mut h, Command::EncoderStopped(Resource(2)));
        assert!(h.trace.last().unwrap().contains(INCOMPLETE));
    }
    #[test]
    fn checked_registry_never_reuses_exhausted_owner_ids() {
        let mut r = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(r.id(), Some(u32::MAX));
        assert_eq!(r.id(), None);
        assert_eq!(r.id(), None);
    }
}
