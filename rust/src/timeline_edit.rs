//! Tracks editing policy shared by browser and native editors. The looper still
//! owns notes and undo; this model plans gestures and orders calls to that API.
//! Host reads are yielded separately so live selections, method capture and
//! batches keep their existing reentrant behavior. No UI or clock is required.
use crate::looper::{AddedNote, ClipNote, NoteChange, NoteEdit};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

pub const EPS: f64 = 1e-3;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub beat: f64,
    pub pitch: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}
#[derive(Clone, Debug)]
pub struct NoteClip {
    pub notes: Vec<ClipNote>,
    pub span: f64,
    pub from: Option<f64>,
}
/// Field projections requested from a live selection, in original read order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Bounds,
    ClipStarts,
    ClipEnds,
    PlacedNote,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    NotesLength,
    IdsLength,
    ClipLength,
    Beat,
    Duration,
    Id,
    FirstTrack,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Quantized,
    DeleteNotes,
    EditNotes,
    PublicMove,
    PublicGrid,
    AddNote,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Batch {
    Remove,
    Place { track: f64, at: f64 },
}
/// Numeric host input; unused fields are zero. Bounds has four separately read
/// fields (beat, beat, midi, midi), preserving accessor order without doing
/// arithmetic in the platform. Changes is id/beat/midi; ClipNotes is beat/midi/
/// duration/velocity. ClipEnds contains already projected end positions (the
/// browser uses the Rust offset primitive inside its observable map callback).
/// Native hosts may project ordinary typed note slices.
pub type Sample = [f64; 4];
#[derive(Clone, Debug)]
pub enum Call {
    Quantized(f64),
    DeleteNotes,
    DeleteNote(f64),
    Edits {
        captured: u32,
        notes: Vec<NoteEdit>,
    },
    HostEdits {
        captured: u32,
        notes: u32,
    },
    Add {
        captured: Option<u32>,
        track: f64,
        note: AddedNote,
    },
    ClearTrack(f64),
    RegionMove {
        layer: f64,
        beat: f64,
        track: Option<f64>,
    },
    RegionDelete(f64),
    RegionDuplicate(f64),
    RegionSplit(f64, f64),
    RegionLoop(f64, f64),
    PublicGrid {
        captured: u32,
        track: f64,
    },
    PublicMove {
        captured: u32,
        movement: Movement,
    },
}
#[derive(Clone, Debug)]
pub enum Effect {
    Read(Input),
    Length,
    Capability(Method),
    Capture(Method),
    Project(Projection),
    ProjectChanges(Movement),
    ProjectClip(f64),
    ClampSelection {
        movement: Movement,
        length: f64,
    },
    Call(Call),
    Batch(Batch),
    BeginIds,
    NextId,
    MapPlace {
        track: f64,
        at: f64,
    },
    /// Execute the host map result's filter with the supplied optional-ID rule.
    /// The resulting collection remains the host's object (custom map/filter
    /// receivers are observable); native hosts filter Option IDs equivalently.
    FilterPlacedIds(u32),
    TrackNotes(f64),
}
#[derive(Clone, Debug)]
pub enum Reply {
    None,
    Number(f64),
    Bool(bool),
    Reference(u32),
    Movement(Movement),
    Samples(Vec<Sample>),
    NextId(Option<f64>),
}
#[derive(Clone, Debug)]
pub enum Outcome {
    Number(f64),
    Bool(bool),
    Null,
    Movement(Movement),
    Range(Range),
    Clip(NoteClip),
    HostClip { notes: u32, span: f64, from: f64 },
    Reference(u32),
    EmptyIds,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Reply,
}
#[derive(Clone, Debug)]
pub enum Command {
    Grid(f64),
    ClampMove {
        movement: Movement,
        length: f64,
    },
    DragMove {
        beats: f64,
        rows: f64,
        grid: f64,
        free: bool,
    },
    DragResize {
        beats: f64,
        grid: f64,
        free: bool,
    },
    DragRegion {
        start: f64,
        beats: f64,
        step: f64,
        free: bool,
    },
    LoopTimes {
        span: f64,
        beats: f64,
    },
    CycleBars {
        a: f64,
        b: f64,
        bar: f64,
    },
    Move(Movement),
    Resize(f64),
    Remove,
    Add {
        track: f64,
        beat: f64,
        midi: Option<f64>,
        grid: f64,
    },
    Place {
        track: f64,
        at: f64,
    },
    Clip,
    Nudge {
        key: String,
        big: bool,
    },
    ClearTrack(f64),
    RegionMove {
        layer: f64,
        beat: f64,
        track: Option<f64>,
    },
    RegionDelete(f64),
    RegionDuplicate(f64),
    RegionSplit(f64, f64),
    RegionLoop(f64, f64),
    /// Batch bodies remain Rust operations; hosts run them inside their own
    /// looper batch callback, so exceptions and return values keep that boundary.
    RemoveBatch,
    PlaceBatch {
        track: f64,
        at: f64,
    },
    PlaceOne {
        track: f64,
        at: f64,
    },
}
pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}
pub(crate) fn min(a: f64, b: f64) -> f64 {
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
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() {
            0.0
        } else {
            -0.0
        }
    } else {
        a.max(b)
    }
}
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}
/// ECMAScript's tie direction and negative zero, without an extra +0.5 ULP.
pub fn round(v: f64) -> f64 {
    if !v.is_finite() || v == 0.0 {
        return v;
    }
    let floor = v.floor();
    let out = if v - floor < 0.5 { floor } else { floor + 1.0 };
    if out == 0.0 && v.is_sign_negative() {
        -0.0
    } else {
        out
    }
}
pub fn lane(track: f64, lanes: usize) -> f64 {
    if track.is_finite() && track.fract() == 0.0 && track > 0.0 && track < lanes as f64 {
        track
    } else {
        0.0
    }
}
pub fn clamp_move(notes: &[Sample], mut movement: Movement, length: f64) -> Movement {
    if notes.is_empty() {
        return Movement {
            beat: 0.0,
            pitch: 0.0,
        };
    }
    let (mut lo, mut hi, mut ml, mut mh) = (f64::INFINITY, f64::NEG_INFINITY, 127.0, 0.0);
    for n in notes {
        lo = min(lo, n[0]);
        hi = max(hi, n[1]);
        ml = min(ml, n[2]);
        mh = max(mh, n[3]);
    }
    if lo + movement.beat < 0.0 {
        movement.beat = -lo;
    }
    if truthy(length) && hi + movement.beat > length - EPS {
        movement.beat = max(-lo, length - EPS - hi);
    }
    movement.pitch = clamp(round(movement.pitch), -ml, 127.0 - mh);
    movement
}
/// The fewest pixels between two lines of the editing grid.
pub const GRID_PX: f64 = 12.0;
/// How near (pixels) a neighbouring part's edge pulls a dragged edge onto it.
pub const MAGNET_PX: f64 = 8.0;
/// The editing grid at a zoom, shared by notes, parts, trims, loops,
/// paste, split and the grid lines drawn: a sixteenth, an eighth, a felt
/// beat (`beat`: a quarter note, a dotted one in 6/8, an eighth in 7/8) or a
/// bar (`bar` beats), the finest whose lines stand [`GRID_PX`] apart.
pub fn grid_step(pixels_per_beat: f64, bar: f64, beat: f64) -> f64 {
    let bar = if bar.is_finite() && bar >= 1.0 {
        bar
    } else {
        4.0
    };
    if !(pixels_per_beat.is_finite() && pixels_per_beat > 0.0) {
        return 0.25;
    }
    let beat = if beat == 0.5 || beat == 1.5 { beat } else { 1.0 };
    [0.25, 0.5, beat]
        .into_iter()
        .find(|step| step * pixels_per_beat >= GRID_PX - 1e-9)
        .unwrap_or(bar)
}
/// Where a dragged beat lands: with `free` (⌥) exactly where it is;
/// else on the nearest of `edges` (neighbouring parts' edges) within
/// `magnet` beats; else on the nearest line of `grid`.
pub fn snap_beat(beat: f64, grid: f64, edges: &[f64], magnet: f64, free: bool) -> f64 {
    if free || !beat.is_finite() {
        return beat;
    }
    let near = edges
        .iter()
        .copied()
        .filter(|e| e.is_finite() && (e - beat).abs() <= magnet)
        .min_by(|a, b| (a - beat).abs().total_cmp(&(b - beat).abs()));
    match near {
        Some(edge) => edge,
        None if grid > 0.0 && grid.is_finite() => round(beat / grid) * grid,
        None => beat,
    }
}
/// Where a part of `width` beats lands when dragged to start at `start`
/// its start or its end on a neighbour's edge within `magnet`
/// (whichever is nearer), else its start on the grid; ⌥ (`free`) moves it
/// exactly. Returns the new start.
pub fn snap_part(start: f64, width: f64, grid: f64, edges: &[f64], magnet: f64, free: bool) -> f64 {
    if free {
        return start;
    }
    let pull = |beat: f64| {
        edges
            .iter()
            .copied()
            .filter(|e| e.is_finite() && (e - beat).abs() <= magnet)
            .min_by(|a, b| (a - beat).abs().total_cmp(&(b - beat).abs()))
    };
    // An edge lands exactly on the neighbour's (no drift from the travel).
    let end = start + width;
    match (pull(start), pull(end)) {
        (Some(a), Some(b)) if (a - start).abs() <= (b - end).abs() => a,
        (Some(_), Some(b)) | (None, Some(b)) => b - width,
        (Some(a), None) => a,
        (None, None) => snap_beat(start, grid, &[], 0.0, false),
    }
}
pub fn drag_region(start: f64, beats: f64, step: f64, free: bool) -> f64 {
    max(
        -start,
        if free {
            beats
        } else {
            round(beats / step) * step
        },
    )
}
pub fn loop_times(span: f64, beats: f64) -> f64 {
    if span > 0.0 {
        max(0.0, round(beats / span))
    } else {
        0.0
    }
}
pub fn cycle_bars(a: f64, b: f64, bar: f64) -> Range {
    let mut start = (min(a, b) / bar + 1e-9).floor() * bar;
    let mut end = (max(a, b) / bar - 1e-9).ceil() * bar;
    start = max(0.0, start);
    if end - start < bar {
        end = start + bar;
    }
    Range { start, end }
}

#[derive(Default)]
struct Channel {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Ask {
    channel: Rc<RefCell<Channel>>,
    effect: Option<Effect>,
}
impl Future for Ask {
    type Output = Reply;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Reply> {
        if let Some(effect) = self.effect.take() {
            self.channel.borrow_mut().effect = Some(effect);
            return Poll::Pending;
        }
        match self.channel.borrow_mut().reply.take() {
            Some(reply) => Poll::Ready(reply),
            None => Poll::Pending,
        }
    }
}
#[derive(Clone)]
struct Worker {
    channel: Rc<RefCell<Channel>>,
    lanes: usize,
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Reply {
        Ask {
            channel: self.channel.clone(),
            effect: Some(effect),
        }
        .await
    }
    async fn number(&self, effect: Effect) -> Result<f64, Error> {
        match self.ask(effect).await {
            Reply::Number(v) => Ok(v),
            _ => Err(Error::Reply),
        }
    }
    async fn boolean(&self, effect: Effect) -> Result<bool, Error> {
        match self.ask(effect).await {
            Reply::Bool(v) => Ok(v),
            _ => Err(Error::Reply),
        }
    }
    async fn reference(&self, effect: Effect) -> Result<u32, Error> {
        match self.ask(effect).await {
            Reply::Reference(v) => Ok(v),
            _ => Err(Error::Reply),
        }
    }
    async fn samples(&self, projection: Projection) -> Result<Vec<Sample>, Error> {
        match self.ask(Effect::Project(projection)).await {
            Reply::Samples(v) => Ok(v),
            _ => Err(Error::Reply),
        }
    }
    async fn forward(&self, call: Call) -> Result<Outcome, Error> {
        Ok(Outcome::Reference(
            self.reference(Effect::Call(call)).await?,
        ))
    }
    async fn run(self, command: Command) -> Result<Outcome, Error> {
        use Command::*;
        Ok(match command {
            Grid(track) => {
                let q = if self.boolean(Effect::Capability(Method::Quantized)).await? {
                    let q = self.number(Effect::Call(Call::Quantized(track))).await?;
                    if truthy(q) {
                        q
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                Outcome::Number(if q > 0.0 { q } else { 0.25 })
            }
            ClampMove { movement, length } => {
                if !truthy(self.number(Effect::Read(Input::NotesLength)).await?) {
                    Outcome::Movement(Movement {
                        beat: 0.0,
                        pitch: 0.0,
                    })
                } else {
                    Outcome::Movement(clamp_move(
                        &self.samples(Projection::Bounds).await?,
                        movement,
                        length,
                    ))
                }
            }
            DragMove {
                beats,
                rows,
                grid,
                free,
            } => {
                let beat = self.number(Effect::Read(Input::Beat)).await?;
                let to = if free {
                    beat + beats
                } else {
                    round((beat + beats) / grid) * grid
                };
                let beat = self.number(Effect::Read(Input::Beat)).await?;
                Outcome::Movement(Movement {
                    beat: to - beat,
                    pitch: round(rows),
                })
            }
            DragResize { beats, grid, free } => {
                let beat = self.number(Effect::Read(Input::Beat)).await?;
                let duration = self.number(Effect::Read(Input::Duration)).await?;
                let end = beat + duration + beats;
                let to = if free { end } else { round(end / grid) * grid };
                let beat = self.number(Effect::Read(Input::Beat)).await?;
                Outcome::Number(max(if free { 1.0 / 32.0 } else { grid }, to - beat))
            }
            DragRegion {
                start,
                beats,
                step,
                free,
            } => Outcome::Number(drag_region(start, beats, step, free)),
            LoopTimes { span, beats } => Outcome::Number(loop_times(span, beats)),
            CycleBars { a, b, bar } => Outcome::Range(cycle_bars(a, b, bar)),
            Move(movement) => {
                let length = self.number(Effect::Length).await?;
                let length = if truthy(length) { length } else { 0.0 };
                let Reply::Movement(m) =
                    self.ask(Effect::ClampSelection { movement, length }).await
                else {
                    return Err(Error::Reply);
                };
                if m.beat.abs() < 1e-9 && !truthy(m.pitch) {
                    Outcome::Number(0.0)
                } else {
                    let captured = self.reference(Effect::Capture(Method::EditNotes)).await?;
                    let call = match self.ask(Effect::ProjectChanges(m)).await {
                        Reply::Samples(samples) => Call::Edits {
                            captured,
                            notes: samples
                                .iter()
                                .map(|n| NoteEdit {
                                    id: Some(n[0]),
                                    change: NoteChange {
                                        beat: Some(n[1] + m.beat),
                                        midi: Some(n[2] + m.pitch),
                                        duration: None,
                                        velocity: None,
                                    },
                                })
                                .collect(),
                        },
                        Reply::Reference(notes) => Call::HostEdits { captured, notes },
                        _ => return Err(Error::Reply),
                    };
                    self.forward(call).await?
                }
            }
            Resize(duration) => {
                let before = self.number(Effect::Read(Input::Duration)).await?;
                if (duration - before).abs() > 1e-6 {
                    let captured = self.reference(Effect::Capture(Method::EditNotes)).await?;
                    let id = self.number(Effect::Read(Input::Id)).await?;
                    self.forward(Call::Edits {
                        captured,
                        notes: vec![NoteEdit {
                            id: Some(id),
                            change: NoteChange {
                                duration: Some(duration),
                                ..NoteChange::default()
                            },
                        }],
                    })
                    .await?
                } else {
                    Outcome::Number(0.0)
                }
            }
            Remove => {
                if !truthy(self.number(Effect::Read(Input::IdsLength)).await?) {
                    Outcome::Number(0.0)
                } else if self
                    .boolean(Effect::Capability(Method::DeleteNotes))
                    .await?
                {
                    self.forward(Call::DeleteNotes).await?
                } else {
                    Outcome::Reference(self.reference(Effect::Batch(Batch::Remove)).await?)
                }
            }
            RemoveBatch => {
                self.ask(Effect::BeginIds).await;
                let mut count = 0.0;
                loop {
                    match self.ask(Effect::NextId).await {
                        Reply::NextId(Some(id)) => {
                            if self.boolean(Effect::Call(Call::DeleteNote(id))).await? {
                                count += 1.0;
                            }
                        }
                        Reply::NextId(None) => break,
                        _ => return Err(Error::Reply),
                    }
                }
                Outcome::Number(count)
            }
            Add {
                track,
                beat,
                midi,
                grid,
            } => {
                let length = self.number(Effect::Length).await?;
                if !truthy(length) || midi.is_none() {
                    Outcome::Null
                } else {
                    self.forward(Call::Add {
                        captured: None,
                        track,
                        note: AddedNote {
                            beat: Some(clamp(
                                (beat / grid + 1e-9).floor() * grid,
                                0.0,
                                max(0.0, length - grid),
                            )),
                            midi,
                            duration: Some(grid),
                            velocity: Some(0.8),
                        },
                    })
                    .await?
                }
            }
            Place { track, at } => {
                if !truthy(self.number(Effect::Read(Input::ClipLength)).await?) {
                    Outcome::EmptyIds
                } else {
                    Outcome::Reference(
                        self.reference(Effect::Batch(Batch::Place { track, at }))
                            .await?,
                    )
                }
            }
            PlaceBatch { track, at } => {
                let mapped = self.reference(Effect::MapPlace { track, at }).await?;
                Outcome::Reference(self.reference(Effect::FilterPlacedIds(mapped)).await?)
            }
            PlaceOne { track, at } => {
                let captured = self.reference(Effect::Capture(Method::AddNote)).await?;
                let n = self.samples(Projection::PlacedNote).await?;
                let Some(n) = n.first() else {
                    return Err(Error::Reply);
                };
                self.forward(Call::Add {
                    captured: Some(captured),
                    track,
                    note: AddedNote {
                        beat: Some(at + n[0]),
                        midi: Some(n[1]),
                        duration: Some(n[2]),
                        velocity: Some(n[3]),
                    },
                })
                .await?
            }
            Clip => {
                if !truthy(self.number(Effect::Read(Input::NotesLength)).await?) {
                    Outcome::Clip(NoteClip {
                        notes: vec![],
                        span: 0.0,
                        from: None,
                    })
                } else {
                    let lo = self
                        .samples(Projection::ClipStarts)
                        .await?
                        .iter()
                        .fold(f64::INFINITY, |v, n| min(v, n[0]));
                    let hi = self
                        .samples(Projection::ClipEnds)
                        .await?
                        .iter()
                        .fold(f64::NEG_INFINITY, |v, n| max(v, n[0]));
                    match self.ask(Effect::ProjectClip(lo)).await {
                        Reply::Samples(samples) => Outcome::Clip(NoteClip {
                            notes: samples
                                .iter()
                                .map(|n| ClipNote {
                                    beat: n[0] - lo,
                                    midi: n[1],
                                    duration: n[2],
                                    velocity: n[3],
                                })
                                .collect(),
                            span: hi - lo,
                            from: Some(lo),
                        }),
                        Reply::Reference(notes) => Outcome::HostClip {
                            notes,
                            span: hi - lo,
                            from: lo,
                        },
                        _ => return Err(Error::Reply),
                    }
                }
            }
            Nudge { key, big } => {
                let direction = match key.as_str() {
                    "ArrowLeft" => Some((-1.0, 0.0)),
                    "ArrowRight" => Some((1.0, 0.0)),
                    "ArrowUp" => Some((0.0, 1.0)),
                    "ArrowDown" => Some((0.0, -1.0)),
                    _ => None,
                };
                if let Some((beat, pitch)) = direction {
                    if truthy(self.number(Effect::Read(Input::NotesLength)).await?) {
                        let movement = self.reference(Effect::Capture(Method::PublicMove)).await?;
                        let grid = self.reference(Effect::Capture(Method::PublicGrid)).await?;
                        let track = lane(
                            self.number(Effect::Read(Input::FirstTrack)).await?,
                            self.lanes,
                        );
                        let grid = self
                            .number(Effect::Call(Call::PublicGrid {
                                captured: grid,
                                track,
                            }))
                            .await?;
                        self.forward(Call::PublicMove {
                            captured: movement,
                            movement: Movement {
                                beat: beat * grid,
                                pitch: pitch * if big { 12.0 } else { 1.0 },
                            },
                        })
                        .await?
                    } else {
                        Outcome::Number(0.0)
                    }
                } else {
                    Outcome::Number(0.0)
                }
            }
            ClearTrack(track) => {
                let had = self.number(Effect::TrackNotes(track)).await? > 0.0;
                if had {
                    self.ask(Effect::Call(Call::ClearTrack(track))).await;
                }
                Outcome::Bool(had)
            }
            RegionMove { layer, beat, track } => {
                self.forward(Call::RegionMove { layer, beat, track })
                    .await?
            }
            RegionDelete(layer) => self.forward(Call::RegionDelete(layer)).await?,
            RegionDuplicate(layer) => self.forward(Call::RegionDuplicate(layer)).await?,
            RegionSplit(layer, beat) => self.forward(Call::RegionSplit(layer, beat)).await?,
            RegionLoop(layer, times) => {
                if times > 0.0 {
                    self.forward(Call::RegionLoop(layer, times)).await?
                } else {
                    Outcome::Bool(false)
                }
            }
        })
    }
}
pub struct Operation {
    channel: Rc<RefCell<Channel>>,
    future: Pin<Box<dyn Future<Output = Result<Outcome, Error>>>>,
    started: bool,
    done: bool,
}
pub enum Progress {
    Effect(Effect),
    Done(Outcome),
}
impl Operation {
    pub fn new(command: Command, lanes: usize) -> Self {
        let channel = Rc::new(RefCell::new(Channel::default()));
        let worker = Worker {
            channel: channel.clone(),
            lanes,
        };
        Self {
            channel,
            future: Box::pin(worker.run(command)),
            started: false,
            done: false,
        }
    }
    pub fn advance(&mut self, reply: Reply) -> Result<Progress, Error> {
        if self.done {
            return Err(Error::Reply);
        }
        if self.started {
            self.channel.borrow_mut().reply = Some(reply);
        }
        self.started = true;
        let mut context = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut context) {
            Poll::Ready(result) => {
                self.done = true;
                result.map(Progress::Done)
            }
            Poll::Pending => self
                .channel
                .borrow_mut()
                .effect
                .take()
                .map(Progress::Effect)
                .ok_or(Error::Reply),
        }
    }
}

// The browser ABI owns only temporary operations. It never borrows browser
// memory, and frees every request in a finally block, including failed effects.
struct Bridge {
    command: Option<Command>,
    operation: Option<Operation>,
    lanes: usize,
    key: Vec<u16>,
    samples: Vec<Sample>,
    progress: Option<Progress>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    operations: BTreeMap<u32, Bridge>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        match self.next.checked_add(1) {
            Some(id) => {
                self.next = id;
                id
            }
            None => 0,
        }
    }
}
thread_local! {static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_timeline_edit_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_lane(track: f64, lanes: u32) -> f64 {
    lane(track, lanes as usize)
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_clamp(v: f64, a: f64, b: f64) -> f64 {
    clamp(v, a, b)
}
/// [`grid_step`]: the editing grid at `pixels_per_beat` with `bar` beats a bar.
#[no_mangle]
pub extern "C" fn note_timeline_edit_grid_step(pixels_per_beat: f64, bar: f64, beat: f64) -> f64 {
    grid_step(pixels_per_beat, bar, beat)
}
/// [`snap_beat`] without neighbours: `beat` on `grid`, or as it is when
/// `free` is nonzero.
#[no_mangle]
pub extern "C" fn note_timeline_edit_snap_beat(beat: f64, grid: f64, free: u32) -> f64 {
    snap_beat(beat, grid, &[], 0.0, free != 0)
}
/// Apply a Rust-planned offset inside a host's observable map callback, so its
/// return objects and custom map result retain their exact browser identities.
pub fn offset(value: f64, amount: f64, subtract: bool) -> f64 {
    if subtract {
        value - amount
    } else {
        value + amount
    }
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_offset(value: f64, amount: f64, subtract: u32) -> f64 {
    offset(value, amount, subtract != 0)
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_new(
    code: u32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    flags: u32,
    lanes: u32,
) -> u32 {
    let command = match code {
        0 => Command::Grid(a),
        1 => Command::ClampMove {
            movement: Movement { beat: a, pitch: b },
            length: c,
        },
        2 => Command::DragMove {
            beats: a,
            rows: b,
            grid: c,
            free: flags != 0,
        },
        3 => Command::DragResize {
            beats: a,
            grid: b,
            free: flags != 0,
        },
        4 => Command::DragRegion {
            start: a,
            beats: b,
            step: c,
            free: flags != 0,
        },
        5 => Command::LoopTimes { span: a, beats: b },
        6 => Command::CycleBars { a, b, bar: c },
        7 => Command::Move(Movement { beat: a, pitch: b }),
        8 => Command::Resize(a),
        9 => Command::Remove,
        10 => Command::Add {
            track: a,
            beat: b,
            midi: if flags != 0 { Some(c) } else { None },
            grid: d,
        },
        11 => Command::Place { track: a, at: b },
        12 => Command::Clip,
        13 => Command::Nudge {
            key: String::new(),
            big: flags != 0,
        },
        14 => Command::ClearTrack(a),
        15 => Command::RegionMove {
            layer: a,
            beat: b,
            track: if flags != 0 { Some(c) } else { None },
        },
        16 => Command::RegionDelete(a),
        17 => Command::RegionDuplicate(a),
        18 => Command::RegionSplit(a, b),
        19 => Command::RegionLoop(a, b),
        20 => Command::RemoveBatch,
        21 => Command::PlaceBatch { track: a, at: b },
        22 => Command::PlaceOne { track: a, at: b },
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.operations.insert(
                id,
                Bridge {
                    command: Some(command),
                    operation: None,
                    lanes: lanes as usize,
                    key: vec![],
                    samples: vec![],
                    progress: None,
                },
            );
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_key(id: u32, unit: u32) {
    REGISTRY.with(|r| {
        if let Some(op) = r.borrow_mut().operations.get_mut(&id) {
            if op.operation.is_none() {
                op.key.push(unit as u16);
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_sample(id: u32, a: f64, b: f64, c: f64, d: f64) {
    REGISTRY.with(|r| {
        if let Some(op) = r.borrow_mut().operations.get_mut(&id) {
            op.samples.push([a, b, c, d]);
        }
    });
}
fn status(progress: &Progress) -> u32 {
    match progress {
        Progress::Effect(effect) => match effect {
            Effect::Read(_) => 1,
            Effect::Length => 2,
            Effect::Capability(_) => 3,
            Effect::Capture(_) => 4,
            Effect::Project(_) | Effect::ProjectChanges(_) | Effect::ProjectClip(_) => 5,
            Effect::ClampSelection { .. } => 6,
            Effect::Call(_) => 7,
            Effect::Batch(_) => 8,
            Effect::BeginIds => 9,
            Effect::NextId => 10,
            Effect::MapPlace { .. } => 11,
            Effect::FilterPlacedIds(_) => 12,
            Effect::TrackNotes(_) => 13,
        },
        Progress::Done(out) => match out {
            Outcome::Number(_) => 100,
            Outcome::Bool(_) => 101,
            Outcome::Null => 102,
            Outcome::Movement(_) => 103,
            Outcome::Range(_) => 104,
            Outcome::Clip(_) => 105,
            Outcome::Reference(_) => 106,
            Outcome::EmptyIds => 107,
            Outcome::HostClip { .. } => 108,
        },
    }
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_advance(id: u32, kind: u32, a: f64, b: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return 99;
        };
        if op.operation.is_none() {
            let Some(mut command) = op.command.take() else {
                return 99;
            };
            if let Command::Nudge { ref mut key, .. } = command {
                *key = String::from_utf16_lossy(&op.key);
            }
            op.operation = Some(Operation::new(command, op.lanes));
        }
        let reply = match kind {
            0 => Reply::None,
            1 => Reply::Number(a),
            2 => Reply::Bool(a != 0.0),
            3 => Reply::Reference(a as u32),
            4 => Reply::Movement(Movement { beat: a, pitch: b }),
            5 => Reply::Samples(std::mem::take(&mut op.samples)),
            6 => Reply::NextId(if b != 0.0 { Some(a) } else { None }),
            _ => return 99,
        };
        match op.operation.as_mut().unwrap().advance(reply) {
            Ok(progress) => {
                let code = status(&progress);
                op.progress = Some(progress);
                code
            }
            Err(_) => 99,
        }
    })
}
fn field(values: &[f64], index: usize) -> f64 {
    values.get(index).copied().unwrap_or(f64::NAN)
}
fn value(progress: &Progress, index: usize) -> f64 {
    match progress {
        Progress::Effect(effect) => match effect {
            Effect::Read(input) => field(&[*input as u32 as f64], index),
            Effect::Capability(method) | Effect::Capture(method) => {
                field(&[*method as u32 as f64], index)
            }
            Effect::Project(projection) => field(
                &[match projection {
                    Projection::Bounds => 0.0,
                    Projection::ClipStarts => 2.0,
                    Projection::ClipEnds => 3.0,
                    Projection::PlacedNote => 5.0,
                }],
                index,
            ),
            Effect::ProjectChanges(m) => field(&[1.0, m.beat, m.pitch], index),
            Effect::ProjectClip(lo) => field(&[4.0, *lo], index),
            Effect::ClampSelection { movement, length } => {
                field(&[movement.beat, movement.pitch, *length], index)
            }
            Effect::Batch(Batch::Remove) => field(&[0.0], index),
            Effect::Batch(Batch::Place { track, at }) => field(&[1.0, *track, *at], index),
            Effect::MapPlace { track, at } => field(&[*track, *at], index),
            Effect::FilterPlacedIds(reference) => field(&[*reference as f64], index),
            Effect::TrackNotes(track) => field(&[*track], index),
            Effect::Call(call) => match call {
                Call::Quantized(t) => field(&[0.0, *t], index),
                Call::DeleteNotes => field(&[1.0], index),
                Call::DeleteNote(id) => field(&[2.0, *id], index),
                Call::Edits { captured, notes } => {
                    field(&[3.0, *captured as f64, notes.len() as f64], index)
                }
                Call::Add {
                    captured,
                    track,
                    note,
                } => field(
                    &[
                        4.0,
                        captured.unwrap_or(0) as f64,
                        *track,
                        note.beat.unwrap_or(f64::NAN),
                        note.midi.unwrap_or(f64::NAN),
                        note.duration.unwrap_or(f64::NAN),
                        note.velocity.unwrap_or(f64::NAN),
                    ],
                    index,
                ),
                Call::ClearTrack(t) => field(&[5.0, *t], index),
                Call::RegionMove { layer, beat, track } => field(
                    &[
                        6.0,
                        *layer,
                        *beat,
                        track.unwrap_or(0.0),
                        if track.is_some() { 1.0 } else { 0.0 },
                    ],
                    index,
                ),
                Call::RegionDelete(layer) => field(&[7.0, *layer], index),
                Call::RegionDuplicate(layer) => field(&[8.0, *layer], index),
                Call::RegionSplit(layer, beat) => field(&[9.0, *layer, *beat], index),
                Call::RegionLoop(layer, times) => field(&[10.0, *layer, *times], index),
                Call::PublicGrid { captured, track } => {
                    field(&[11.0, *captured as f64, *track], index)
                }
                Call::PublicMove { captured, movement } => field(
                    &[12.0, *captured as f64, movement.beat, movement.pitch],
                    index,
                ),
                Call::HostEdits { captured, notes } => {
                    field(&[13.0, *captured as f64, *notes as f64], index)
                }
            },
            _ => f64::NAN,
        },
        Progress::Done(out) => match out {
            Outcome::Number(n) => field(&[*n], index),
            Outcome::Bool(v) => field(&[if *v { 1.0 } else { 0.0 }], index),
            Outcome::Movement(m) => field(&[m.beat, m.pitch], index),
            Outcome::Range(r) => field(&[r.start, r.end], index),
            Outcome::Reference(r) => field(&[*r as f64], index),
            Outcome::Clip(c) => field(
                &[
                    c.span,
                    if c.from.is_some() { 1.0 } else { 0.0 },
                    c.from.unwrap_or(0.0),
                    c.notes.len() as f64,
                ],
                index,
            ),
            Outcome::HostClip { notes, span, from } => field(&[*notes as f64, *span, *from], index),
            _ => f64::NAN,
        },
    }
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_value(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|op| op.progress.as_ref())
            .map(|p| value(p, index as usize))
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_item(id: u32, index: u32, member: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(progress) = r.operations.get(&id).and_then(|op| op.progress.as_ref()) else {
            return f64::NAN;
        };
        match progress {
            Progress::Effect(Effect::Call(Call::Edits { notes, .. })) => notes
                .get(index as usize)
                .map(|n| {
                    field(
                        &[
                            n.id.unwrap_or(f64::NAN),
                            n.change.beat.unwrap_or(f64::NAN),
                            n.change.midi.unwrap_or(f64::NAN),
                            n.change.duration.unwrap_or(f64::NAN),
                            if n.change.duration.is_some() {
                                1.0
                            } else {
                                0.0
                            },
                        ],
                        member as usize,
                    )
                })
                .unwrap_or(f64::NAN),
            Progress::Done(Outcome::Clip(clip)) => clip
                .notes
                .get(index as usize)
                .map(|n| field(&[n.beat, n.midi, n.duration, n.velocity], member as usize))
                .unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_timeline_edit_live() -> u32 {
    REGISTRY.with(|r| r.borrow().operations.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looper;

    fn number_done(command: Command) -> f64 {
        match Operation::new(command, 2).advance(Reply::None).unwrap() {
            Progress::Done(Outcome::Number(n)) => n,
            _ => panic!("expected immediate number"),
        }
    }
    #[test]
    fn group_constraints_and_drag_preview_edges() {
        let notes = [[0.5, 0.5, 2.0, 2.0], [7.0, 7.0, 125.0, 125.0]];
        assert_eq!(
            clamp_move(
                &notes,
                Movement {
                    beat: -3.0,
                    pitch: -9.0
                },
                8.0
            ),
            Movement {
                beat: -0.5,
                pitch: -2.0
            }
        );
        let right = clamp_move(
            &notes,
            Movement {
                beat: 3.0,
                pitch: 9.0,
            },
            8.0,
        );
        assert_eq!(
            right,
            Movement {
                beat: 8.0 - EPS - 7.0,
                pitch: 2.0
            }
        );
        assert_eq!(round(-0.5).to_bits(), (-0.0_f64).to_bits());
        assert_eq!(round(0.49999999999999994), 0.0);
        assert_eq!(drag_region(4.0, -9.0, 4.0, false), -4.0);
        assert_eq!(
            cycle_bars(9.0, 3.0, 4.0),
            Range {
                start: 0.0,
                end: 12.0
            }
        );
        assert_eq!(
            cycle_bars(5.0, 5.5, 4.0),
            Range {
                start: 4.0,
                end: 8.0
            }
        );
        assert_eq!(
            number_done(Command::LoopTimes {
                span: 8.0,
                beats: 17.0
            }),
            2.0
        );
    }
    #[test]
    fn one_grid_follows_the_zoom_and_snaps_where_a_part_lands() {
        // A sixteenth zoomed in, then an eighth, a beat and a bar.
        assert_eq!(grid_step(100.0, 4.0, 1.0), 0.25);
        assert_eq!(grid_step(48.0, 4.0, 1.0), 0.25);
        assert_eq!(grid_step(30.0, 4.0, 1.0), 0.5);
        assert_eq!(grid_step(15.0, 3.0, 1.0), 1.0);
        assert_eq!(grid_step(5.0, 3.0, 1.0), 3.0);
        assert_eq!(grid_step(f64::NAN, 4.0, 1.0), 0.25);
        // 6/8 counts dotted beats, 7/8 eighths: every line falls on a bar line.
        assert_eq!(grid_step(10.0, 3.0, 1.5), 1.5);
        assert_eq!(grid_step(15.0, 3.5, 0.5), 3.5);
        // The landing position snaps, not the travel: an off-grid part lands
        // on the grid.
        assert_eq!(snap_part(1.37, 2.0, 0.25, &[], 0.0, false), 1.25);
        assert_eq!(snap_part(1.37, 2.0, 0.25, &[], 0.0, true), 1.37);
        // A neighbour's edge pulls either end within the magnet.
        assert_eq!(snap_part(3.9, 2.0, 1.0, &[4.13], 0.3, false), 4.13);
        assert!((snap_part(0.05, 2.0, 1.0, &[2.13, 9.0], 0.3, false) - 0.13).abs() < 1e-12);
        assert_eq!(snap_part(5.0, 2.0, 1.0, &[4.13], 0.3, false), 5.0);
        assert_eq!(snap_beat(6.1, 0.5, &[6.3], 0.25, false), 6.3);
        assert_eq!(snap_beat(6.1, 0.5, &[6.6], 0.25, false), 6.0);
    }
    #[test]
    fn live_anchor_is_read_again_after_snapping() {
        let mut op = Operation::new(
            Command::DragMove {
                beats: 0.6,
                rows: -0.5,
                grid: 0.25,
                free: false,
            },
            2,
        );
        assert!(matches!(
            op.advance(Reply::None),
            Ok(Progress::Effect(Effect::Read(Input::Beat)))
        ));
        assert!(matches!(
            op.advance(Reply::Number(1.0)),
            Ok(Progress::Effect(Effect::Read(Input::Beat)))
        ));
        let Progress::Done(Outcome::Movement(m)) = op.advance(Reply::Number(2.0)).unwrap() else {
            panic!("movement")
        };
        assert_eq!(m.beat, -0.5);
        assert_eq!(m.pitch.to_bits(), (-0.0_f64).to_bits());
    }
    fn loop_run(looper: &looper::Looper, command: looper::Command) -> looper::Response {
        let mut op = looper.begin(command);
        let mut reply = None;
        loop {
            match op.advance(reply.take()) {
                looper::Advance::Complete(out) => return out,
                looper::Advance::Effect(effect) => {
                    reply = Some(Ok(match effect {
                        looper::Effect::Clock | looper::Effect::CountIn => {
                            looper::Reply::Number(0.0)
                        }
                        looper::Effect::Tempo => looper::Reply::Number(120.0),
                        looper::Effect::Meter => looper::Reply::Number(4.0),
                        looper::Effect::SetTimer(_) => looper::Reply::Timer(Some(1)),
                        _ => looper::Reply::Unit,
                    }));
                }
                _ => panic!("looper host failed"),
            }
        }
    }
    fn notes(looper: &looper::Looper) -> Vec<looper::DrawnNote> {
        match loop_run(
            looper,
            looper::Command::Notes {
                all: false,
                pass: false,
            },
        ) {
            looper::Response::Notes(v) => v.notes,
            _ => panic!("notes"),
        }
    }
    #[test]
    fn native_edit_operation_drives_shared_looper_and_one_undo() {
        let looper = looper::Looper::new(looper::Config::default());
        for midi in [60.0, 64.0, 67.0] {
            loop_run(
                &looper,
                looper::Command::AddNote(
                    0.0,
                    AddedNote {
                        beat: Some(0.0),
                        midi: Some(midi),
                        duration: Some(2.0),
                        velocity: Some(0.8),
                    },
                ),
            );
        }
        loop_run(&looper, looper::Command::SetLength(8.0));
        let before = notes(&looper);
        let mut op = Operation::new(
            Command::Move(Movement {
                beat: 1.0,
                pitch: 2.0,
            }),
            2,
        );
        let mut reply = Reply::None;
        let mut calls = 0;
        loop {
            match op.advance(reply).unwrap() {
                Progress::Done(Outcome::Reference(1)) => break,
                Progress::Done(_) => panic!("edit result"),
                Progress::Effect(effect) => {
                    reply = match effect {
                        Effect::Length => Reply::Number(8.0),
                        Effect::ClampSelection { movement, length } => Reply::Movement(clamp_move(
                            &before
                                .iter()
                                .map(|n| [n.beat, n.beat, n.midi, n.midi])
                                .collect::<Vec<_>>(),
                            movement,
                            length,
                        )),
                        Effect::Capture(Method::EditNotes) => Reply::Reference(7),
                        Effect::ProjectChanges(_) => Reply::Samples(
                            before
                                .iter()
                                .map(|n| [n.id.unwrap(), n.beat, n.midi, 0.0])
                                .collect(),
                        ),
                        Effect::Call(Call::Edits { captured: 7, notes }) => {
                            assert!(matches!(
                                loop_run(&looper, looper::Command::EditNotes(notes)),
                                looper::Response::Number(3.0)
                            ));
                            calls += 1;
                            Reply::Reference(1)
                        }
                        _ => panic!("unexpected effect"),
                    }
                }
            }
        }
        assert_eq!(calls, 1);
        assert_eq!(
            notes(&looper)
                .iter()
                .map(|n| (n.beat, n.midi))
                .collect::<Vec<_>>(),
            vec![(1.0, 62.0), (1.0, 66.0), (1.0, 69.0)]
        );
        loop_run(&looper, looper::Command::Undo);
        assert_eq!(
            notes(&looper)
                .iter()
                .map(|n| (n.beat, n.midi))
                .collect::<Vec<_>>(),
            before.iter().map(|n| (n.beat, n.midi)).collect::<Vec<_>>()
        );
        loop_run(&looper, looper::Command::Redo);
        assert_eq!(notes(&looper)[0].beat, 1.0);
    }
    #[test]
    fn legacy_delete_body_counts_results_and_preserves_iteration_order() {
        let mut op = Operation::new(Command::RemoveBatch, 2);
        assert!(matches!(
            op.advance(Reply::None),
            Ok(Progress::Effect(Effect::BeginIds))
        ));
        assert!(matches!(
            op.advance(Reply::None),
            Ok(Progress::Effect(Effect::NextId))
        ));
        for (id, deleted) in [(9.0, true), (9.0, false), (3.0, true)] {
            assert!(
                matches!(op.advance(Reply::NextId(Some(id))),Ok(Progress::Effect(Effect::Call(Call::DeleteNote(n)))) if n==id)
            );
            assert!(matches!(
                op.advance(Reply::Bool(deleted)),
                Ok(Progress::Effect(Effect::NextId))
            ));
        }
        assert!(matches!(
            op.advance(Reply::NextId(None)),
            Ok(Progress::Done(Outcome::Number(2.0)))
        ));
    }
    #[test]
    fn native_batch_body_reuses_looper_undo_transaction() {
        let looper = looper::Looper::new(looper::Config::default());
        for midi in [60.0, 64.0, 67.0] {
            loop_run(
                &looper,
                looper::Command::AddNote(
                    0.0,
                    AddedNote {
                        beat: Some(0.0),
                        midi: Some(midi),
                        duration: Some(1.0),
                        velocity: Some(0.8),
                    },
                ),
            );
        }
        let before = notes(&looper);
        let mut ids = before.iter().map(|n| n.id.unwrap());
        loop_run(&looper, looper::Command::BatchBegin);
        let mut op = Operation::new(Command::RemoveBatch, 2);
        let mut reply = Reply::None;
        loop {
            match op.advance(reply).unwrap() {
                Progress::Done(Outcome::Number(3.0)) => break,
                Progress::Done(_) => panic!("batch result"),
                Progress::Effect(effect) => {
                    reply = match effect {
                        Effect::BeginIds => Reply::None,
                        Effect::NextId => Reply::NextId(ids.next()),
                        Effect::Call(Call::DeleteNote(id)) => {
                            match loop_run(&looper, looper::Command::DeleteNote(id)) {
                                looper::Response::Bool(deleted) => Reply::Bool(deleted),
                                _ => panic!("delete result"),
                            }
                        }
                        _ => panic!("batch effect"),
                    }
                }
            }
        }
        loop_run(&looper, looper::Command::BatchEnd);
        assert!(notes(&looper).is_empty());
        loop_run(&looper, looper::Command::Undo);
        assert_eq!(notes(&looper).len(), 3);
        assert_eq!(
            notes(&looper).iter().map(|n| n.midi).collect::<Vec<_>>(),
            before.iter().map(|n| n.midi).collect::<Vec<_>>()
        );
    }
    #[test]
    fn no_op_and_region_guards_do_not_call_host() {
        assert!(matches!(
            Operation::new(Command::RegionLoop(1.0, 0.0), 2).advance(Reply::None),
            Ok(Progress::Done(Outcome::Bool(false)))
        ));
        assert!(matches!(
            Operation::new(
                Command::Nudge {
                    key: "Enter".into(),
                    big: false
                },
                2
            )
            .advance(Reply::None),
            Ok(Progress::Done(Outcome::Number(0.0)))
        ));
        assert_eq!(lane(3.0, 2), 0.0);
        assert_eq!(lane(3.0, 4), 3.0);
        assert_eq!(lane(f64::NAN, 4), 0.0);
    }
    #[test]
    fn operation_ids_never_wrap_or_reuse() {
        let mut registry = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        assert_eq!(registry.id(), u32::MAX);
        assert_eq!(registry.id(), 0);
        assert_eq!(registry.id(), 0);
    }
}
