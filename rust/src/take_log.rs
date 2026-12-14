//! The shared recording journal. Audio clocks, settings/catalog reads and media
//! measurement are host effects. Each operation yields before a host callback;
//! no Rust borrow is held while the browser or a native host calls back in.
use crate::session::{KeySignature, LogEvent};
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

mod number {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &f64, s: S) -> Result<S::Ok, S::Error> {
        if value.is_finite() && (*value != 0.0 || !value.is_sign_negative()) {
            s.serialize_f64(*value)
        } else {
            use serde::ser::SerializeMap;
            let mut m = s.serialize_map(Some(1))?;
            m.serialize_entry("__noteJournalNumber", &value.to_string())?;
            m.end()
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input {
            Number(f64),
            Special {
                #[serde(rename = "__noteJournalNumber")]
                number: String,
            },
        }
        match Input::deserialize(d)? {
            Input::Number(n) => Ok(n),
            Input::Special { number } => number.parse().map_err(serde::de::Error::custom),
        }
    }
}
mod optional_number {
    use super::number;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    #[derive(Deserialize, Serialize)]
    struct N(#[serde(with = "number")] f64);
    pub fn serialize<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
        v.map(N).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
        Ok(Option::<N>::deserialize(d)?.map(|v| v.0))
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
struct WireNumber(#[serde(with = "number")] f64);
fn truthy(n: f64) -> bool {
    n != 0.0 && !n.is_nan()
}
fn round(n: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        n
    } else if (-0.5..0.0).contains(&n) {
        -0.0
    } else {
        let floor = n.floor();
        if n - floor < 0.5 {
            floor
        } else {
            floor + 1.0
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EventFields {
    pub on: Option<bool>,
    #[serde(with = "optional_number")]
    pub midi: Option<f64>,
    #[serde(with = "optional_number")]
    pub vel: Option<f64>,
    #[serde(with = "optional_number")]
    pub cc: Option<f64>,
    #[serde(with = "optional_number")]
    pub value: Option<f64>,
    #[serde(with = "optional_number")]
    pub bend: Option<f64>,
    pub key_up: Option<bool>,
    #[serde(with = "optional_number")]
    pub track: Option<f64>,
    pub inst: Option<String>,
}
impl EventFields {
    fn serialize_into<M: serde::ser::SerializeMap>(&self, m: &mut M) -> Result<(), M::Error> {
        if let Some(v) = self.on {
            m.serialize_entry("on", &v)?;
        }
        if let Some(v) = self.midi {
            m.serialize_entry("midi", &WireNumber(v))?;
        }
        if let Some(v) = self.vel {
            m.serialize_entry("vel", &WireNumber(v))?;
        }
        if let Some(v) = self.cc {
            m.serialize_entry("cc", &WireNumber(v))?;
        }
        if let Some(v) = self.value {
            m.serialize_entry("value", &WireNumber(v))?;
        }
        if let Some(v) = self.bend {
            m.serialize_entry("bend", &WireNumber(v))?;
        }
        if let Some(v) = self.key_up {
            m.serialize_entry("keyUp", &v)?;
        }
        if let Some(v) = self.track {
            m.serialize_entry("track", &WireNumber(v))?;
        }
        if let Some(v) = &self.inst {
            m.serialize_entry("inst", v)?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default)]
enum EventOrder {
    #[default]
    Note,
    Control,
    KeyUp,
    Bend,
}
#[derive(Clone, Debug, Deserialize)]
pub struct TimedEvent {
    #[serde(with = "number")]
    pub at: f64,
    pub src: String,
    #[serde(flatten)]
    pub fields: EventFields,
    #[serde(skip)]
    order: EventOrder,
}
impl TimedEvent {
    pub fn new(at: f64, src: impl Into<String>, fields: EventFields) -> Self {
        Self {
            at,
            src: src.into(),
            fields,
            order: EventOrder::Note,
        }
    }
}
impl Serialize for TimedEvent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        let f = &self.fields;
        match self.order {
            EventOrder::Note => {
                if let Some(v) = f.on {
                    m.serialize_entry("on", &v)?;
                }
                if let Some(v) = f.midi {
                    m.serialize_entry("midi", &WireNumber(v))?;
                }
                if let Some(v) = f.vel {
                    m.serialize_entry("vel", &WireNumber(v))?;
                }
            }
            EventOrder::Control => {
                if let Some(v) = f.cc {
                    m.serialize_entry("cc", &WireNumber(v))?;
                }
                if let Some(v) = f.value {
                    m.serialize_entry("value", &WireNumber(v))?;
                }
            }
            EventOrder::KeyUp => {
                if let Some(v) = f.key_up {
                    m.serialize_entry("keyUp", &v)?;
                }
                if let Some(v) = f.midi {
                    m.serialize_entry("midi", &WireNumber(v))?;
                }
            }
            EventOrder::Bend => {
                if let Some(v) = f.bend {
                    m.serialize_entry("bend", &WireNumber(v))?;
                }
            }
        }
        m.serialize_entry("src", &self.src)?;
        if let Some(v) = f.track {
            m.serialize_entry("track", &WireNumber(v))?;
        }
        if let Some(v) = &f.inst {
            m.serialize_entry("inst", v)?;
        }
        m.serialize_entry("at", &WireNumber(self.at))?;
        m.end()
    }
}
#[derive(Clone, Debug)]
pub struct FramedEvent {
    pub t: f64,
    pub f: f64,
    pub src: String,
    pub fields: EventFields,
}
impl FramedEvent {
    /// Feed the existing typed session/MIDI exporter without an intermediate file.
    pub fn session_event(&self) -> LogEvent {
        let v = &self.fields;
        LogEvent {
            f: Some(self.f),
            t: Some(self.t),
            on: v.on.unwrap_or(false),
            midi: v.midi,
            vel: v.vel,
            src: Some(self.src.clone()),
            track: v.track,
            inst: v.inst.clone(),
            key_up: v.key_up.unwrap_or(false),
            cc: v.cc,
            value: v.value,
            bend: v.bend,
        }
    }
}
impl Serialize for FramedEvent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("t", &WireNumber(self.t))?;
        m.serialize_entry("f", &WireNumber(self.f))?;
        m.serialize_entry("src", &self.src)?;
        self.fields.serialize_into(&mut m)?;
        m.end()
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PcmClock {
    #[serde(with = "number")]
    pub rate: f64,
    #[serde(with = "number")]
    pub start: f64,
    #[serde(with = "number")]
    pub delay: f64,
}
pub fn frame(events: &[TimedEvent], pcm: PcmClock) -> Vec<FramedEvent> {
    events
        .iter()
        .map(|e| {
            let f = round(e.at * pcm.rate) + pcm.delay - pcm.start;
            FramedEvent {
                t: f / pcm.rate * 1000.0,
                f,
                src: e.src.clone(),
                fields: e.fields.clone(),
            }
        })
        .collect()
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Grid {
    pub source: String,
    #[serde(with = "number")]
    pub downbeat: f64,
    #[serde(with = "number")]
    pub bar: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreRoll {
    pub source: String,
    #[serde(with = "number")]
    pub pre_roll_frames: f64,
}
pub fn pre_roll(grid: &Grid, pcm: PcmClock) -> PreRoll {
    let heard = grid.downbeat + pcm.delay / pcm.rate;
    let mut pre = ((pcm.start / pcm.rate - heard) % grid.bar + grid.bar) % grid.bar;
    if grid.bar - pre < 0.002 {
        pre = 0.0;
    }
    PreRoll {
        source: grid.source.clone(),
        pre_roll_frames: round(pre * pcm.rate),
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SessionGrid {
    Clock(Grid),
    Frames(PreRoll),
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BeatGrid {
    #[serde(with = "number")]
    pub start: f64,
    #[serde(with = "number")]
    pub bpm: f64,
    #[serde(with = "number")]
    pub meter: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LoopState {
    pub state: String,
    #[serde(with = "optional_number")]
    pub length: Option<f64>,
    #[serde(with = "optional_number")]
    pub beat: Option<f64>,
    #[serde(with = "optional_number")]
    pub layer_count: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoopInfo {
    #[serde(with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub beats: Option<f64>,
    #[serde(with = "number")]
    pub layers: f64,
}
fn loop_info(loop_state: Option<LoopState>) -> Option<LoopInfo> {
    loop_state.and_then(|v| {
        v.layer_count.filter(|n| truthy(*n)).map(|layers| LoopInfo {
            beats: v.length,
            layers,
        })
    })
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub look: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Voice {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scale {
    pub root: Option<String>,
    pub scale: FieldValue,
    pub snap: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    #[serde(with = "number")]
    pub bpm: f64,
    #[serde(with = "number")]
    pub meter: f64,
    pub key: Option<KeySignature>,
    pub scale: Scale,
    pub voice: Voice,
    pub scene: Scene,
    pub r#loop: Option<LoopInfo>,
    pub grid: Option<SessionGrid>,
    pub release: String,
    #[serde(
        with = "optional_number",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub sample_rate: Option<f64>,
    #[serde(
        with = "optional_number",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub bus_delay_frames: Option<f64>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptureTiming {
    pub r#loop: Option<LoopState>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Presentation {
    #[serde(with = "optional_number")]
    pub root: Option<f64>,
    pub scale: FieldValue,
    pub snap: bool,
    pub instrument: String,
    pub instruments: Vec<Voice>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct ParsedOwner {
    pub kind: String,
    #[serde(with = "optional_number", default)]
    pub track: Option<f64>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct HeldNote {
    #[serde(with = "number")]
    pub midi: f64,
    pub owner: String,
}

/// CapturedSettings/Loop retain the host's live objects in an operation
/// context. Later reads occur at their original callback boundaries, not at begin.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Action {
    HasClock,
    Clock,
    Parse(String),
    Instrument(String),
    InitialTempo,
    CaptureSettings,
    CaptureLoop,
    CaptureTempo,
    CaptureTiming,
    CaptureLength,
    CaptureBeat,
    CapturePhase,
    CaptureKeyInputs,
    KeySignature {
        #[serde(with = "number")]
        root: f64,
        mode: Option<String>,
    },
    Scene,
    Presentation,
    LoopInfo,
    LoopInfoValues,
    Release,
    PublishSession(Box<Session>),
    ClearSession,
    LoopForBeat,
    CurrentGrid,
    LoopRecording,
    TransportGrid,
    CaptureGridTarget,
    SettingsTempo,
    ClampTempo(#[serde(with = "number")] f64),
    SetLoopGrid(Grid),
    SetFinishClock(PcmClock),
    FinishLoop,
    FinishGrid,
    SetLoop(Option<LoopInfo>),
    SetPreRoll(PreRoll),
    NextHeld,
    Complete(Outcome),
    TypeError(String),
    Disposed,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Bool(bool),
    Number(#[serde(with = "number")] f64),
    MaybeNumber(#[serde(with = "optional_number")] Option<f64>),
    Text(String),
    Owner(ParsedOwner),
    Timing(CaptureTiming),
    Phase {
        #[serde(with = "number")]
        beat: f64,
        #[serde(with = "number")]
        length: f64,
    },
    KeyInputs {
        #[serde(default, with = "optional_number")]
        root: Option<f64>,
        scale: String,
    },
    Key(Option<KeySignature>),
    Scene(Scene),
    Presentation(Presentation),
    Loop(Option<LoopState>),
    BeatGrid(Option<BeatGrid>),
    Grid(Option<Grid>),
    Held(Option<HeldNote>),
}
impl Reply {
    fn number(self) -> f64 {
        if let Self::Number(v) = self {
            v
        } else {
            f64::NAN
        }
    }
    fn boolean(self) -> bool {
        matches!(self, Self::Bool(true))
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Command {
    Begin,
    Abort,
    End,
    CloseHeld,
    Note {
        on: bool,
        #[serde(with = "number")]
        midi: f64,
        #[serde(with = "number")]
        velocity: f64,
        #[serde(default)]
        owner: Option<String>,
        #[serde(default, with = "optional_number")]
        at: Option<f64>,
    },
    Control {
        #[serde(with = "number")]
        cc: f64,
        #[serde(with = "number")]
        value: f64,
    },
    KeyUp {
        #[serde(with = "number")]
        midi: f64,
    },
    Bend {
        #[serde(with = "number")]
        semitones: f64,
    },
    LoopBeat {
        #[serde(with = "number")]
        when: f64,
        #[serde(with = "number")]
        beat: f64,
    },
    Finish {
        events: Vec<TimedEvent>,
        pcm: PcmClock,
        #[serde(rename = "hasSession")]
        has_session: bool,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    End {
        events: Vec<TimedEvent>,
        #[serde(with = "number")]
        bpm: f64,
        #[serde(rename = "hasSession")]
        has_session: bool,
        #[serde(skip)]
        session: Option<Rc<RefCell<Session>>>,
    },
    Frames(Vec<FramedEvent>),
}
#[derive(Default)]
struct Capture {
    bpm: f64,
    meter: f64,
    loop_on: bool,
    downbeat: Option<f64>,
    source: Option<String>,
    key: Option<KeySignature>,
    presentation: Presentation,
    scene: Scene,
    r#loop: Option<LoopInfo>,
}
#[derive(Clone, Debug)]
struct PendingNote {
    on: bool,
    midi: f64,
    velocity: f64,
    owner: String,
    at: Option<f64>,
}
enum Step {
    Begin,
    InitialTempo,
    CaptureSettings,
    CaptureLoop,
    CaptureTempo,
    CaptureTiming,
    CaptureLength,
    CaptureBeat,
    CaptureClock,
    CapturePhase(f64),
    CaptureKeyInputs,
    CaptureKey,
    CaptureScene,
    CapturePresentation,
    CaptureLoopInfo,
    CaptureInfoValues,
    CaptureRelease,
    PublishDone,
    Note(PendingNote),
    NoteGuard(PendingNote),
    NoteParsed(PendingNote),
    NoteInstrument(Option<f64>),
    EventGuard(TimedEvent),
    BendGuard(f64),
    EventClock,
    Push,
    Held,
    HeldReply,
    LoopBeat(f64, f64),
    LoopRead(f64, f64),
    LoopGrid(f64),
    LoopRecording(f64),
    LoopTransport(f64),
    LoopTarget(f64, f64),
    LoopSettings(f64, f64),
    LoopTempo(f64, f64),
    LoopDone,
    FinishClock,
    FinishLoop,
    FinishLoopInfo,
    FinishLoopSet,
    FinishLoopValues,
    FinishGrid,
    FinishDone,
    Done,
}
pub struct Operation {
    step: Step,
    capture: Capture,
    catching: bool,
    event: Option<TimedEvent>,
    held: bool,
    frames: Vec<FramedEvent>,
    pcm: PcmClock,
    target: Option<Rc<RefCell<Session>>>,
    outcome: Option<Outcome>,
}
impl Operation {
    fn new(step: Step) -> Self {
        Self {
            step,
            capture: Capture::default(),
            catching: false,
            event: None,
            held: false,
            frames: vec![],
            pcm: PcmClock {
                rate: 0.0,
                start: 0.0,
                delay: 0.0,
            },
            target: None,
            outcome: None,
        }
    }
    fn next(&mut self, step: Step, action: Action) -> Action {
        self.step = step;
        action
    }
    fn logged(&mut self) {
        self.step = if self.held { Step::Held } else { Step::Done };
    }
}
/// Owns the actual ordered journal and note-owner/bend state. A session is shared
/// so a UI or native host can retain and edit it after end; abort only detaches it.
pub struct Journal {
    events: Option<Vec<TimedEvent>>,
    bpm: f64,
    session: Option<Rc<RefCell<Session>>>,
    open_notes: BTreeMap<(String, u64), String>,
    bend_now: f64,
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            events: None,
            bpm: 100.0,
            session: None,
            open_notes: BTreeMap::new(),
            bend_now: 0.0,
        }
    }
}
impl Journal {
    pub fn is_open(&self) -> bool {
        self.events.is_some()
    }
    pub fn session(&self) -> Option<Rc<RefCell<Session>>> {
        self.session.clone()
    }
    pub fn begin_operation(&mut self, command: Command) -> Operation {
        match command {
            Command::Begin => Operation::new(Step::Begin),
            Command::Abort => {
                self.events = None;
                self.session = None;
                Operation::new(Step::Done)
            }
            Command::End => {
                let mut op = Operation::new(Step::Done);
                op.outcome = Some(Outcome::End {
                    events: self.events.take().unwrap_or_default(),
                    bpm: self.bpm,
                    has_session: self.session.is_some(),
                    session: self.session.take(),
                });
                op
            }
            Command::Note {
                on,
                midi,
                velocity,
                owner,
                at,
            } => Operation::new(Step::Note(PendingNote {
                on,
                midi,
                velocity,
                owner: owner
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "player".into()),
                at,
            })),
            Command::Control { cc, value } => Operation::new(Step::EventGuard(TimedEvent {
                at: 0.0,
                src: "player".into(),
                fields: EventFields {
                    cc: Some(cc),
                    value: Some(value),
                    ..EventFields::default()
                },
                order: EventOrder::Control,
            })),
            Command::KeyUp { midi } => Operation::new(Step::EventGuard(TimedEvent {
                at: 0.0,
                src: "player".into(),
                fields: EventFields {
                    key_up: Some(true),
                    midi: Some(midi),
                    ..EventFields::default()
                },
                order: EventOrder::KeyUp,
            })),
            Command::Bend { semitones } => {
                let n = if semitones.is_nan() {
                    f64::NAN
                } else {
                    semitones.clamp(-2.0, 2.0)
                };
                Operation::new(Step::BendGuard(round(n * 4096.0) / 4096.0))
            }
            Command::LoopBeat { when, beat } => Operation::new(Step::LoopBeat(when, beat)),
            Command::CloseHeld => {
                let mut op = Operation::new(if self.is_open() {
                    Step::Held
                } else {
                    Step::Done
                });
                op.held = true;
                op
            }
            Command::Finish {
                events,
                pcm,
                has_session,
            } => {
                let mut op = Operation::new(if has_session {
                    Step::FinishClock
                } else {
                    Step::FinishDone
                });
                op.frames = frame(&events, pcm);
                op.pcm = pcm;
                op
            }
        }
    }
    /// True means the failed host read was inside begin's capture catch scope.
    /// The host then executes ClearSession and resumes; other exceptions propagate.
    pub fn host_failed(&mut self, op: &mut Operation) -> bool {
        if op.catching {
            self.session = None;
            op.catching = false;
            op.step = Step::Done;
            true
        } else {
            false
        }
    }
    pub fn advance(&mut self, op: &mut Operation, mut reply: Reply) -> Action {
        loop {
            let step = std::mem::replace(&mut op.step, Step::Done);
            match step {
                Step::Begin => {
                    self.events = Some(vec![]);
                    self.open_notes.clear();
                    self.bend_now = 0.0;
                    return op.next(Step::InitialTempo, Action::InitialTempo);
                }
                Step::InitialTempo => {
                    self.bpm = reply.number();
                    op.catching = true;
                    return op.next(Step::CaptureSettings, Action::CaptureSettings);
                }
                Step::CaptureSettings => return op.next(Step::CaptureLoop, Action::CaptureLoop),
                Step::CaptureLoop => return op.next(Step::CaptureTempo, Action::CaptureTempo),
                Step::CaptureTempo => {
                    op.capture.bpm = reply.number();
                    return op.next(Step::CaptureTiming, Action::CaptureTiming);
                }
                Step::CaptureTiming => {
                    let Reply::Timing(t) = reply else {
                        return Action::TypeError("Missing capture timing".into());
                    };
                    op.capture.loop_on = t
                        .r#loop
                        .as_ref()
                        .is_some_and(|l| l.state == "playing" || l.state == "overdubbing");
                    op.capture.meter = 4.0;
                    if op.capture.loop_on {
                        return op.next(Step::CaptureLength, Action::CaptureLength);
                    }
                    return op.next(Step::CaptureKeyInputs, Action::CaptureKeyInputs);
                }
                Step::CaptureLength => {
                    if truthy(reply.number()) {
                        return op.next(Step::CaptureBeat, Action::CaptureBeat);
                    }
                    return op.next(Step::CaptureKeyInputs, Action::CaptureKeyInputs);
                }
                Step::CaptureBeat => {
                    if matches!(reply, Reply::MaybeNumber(Some(_))) {
                        return op.next(Step::CaptureClock, Action::Clock);
                    }
                    return op.next(Step::CaptureKeyInputs, Action::CaptureKeyInputs);
                }
                Step::CaptureClock => {
                    let now = reply.number();
                    return op.next(Step::CapturePhase(now), Action::CapturePhase);
                }
                Step::CapturePhase(now) => {
                    let Reply::Phase { beat, length } = reply else {
                        return Action::TypeError("Missing loop phase".into());
                    };
                    op.capture.downbeat = Some(now - (beat % length) * 60.0 / op.capture.bpm);
                    op.capture.source = Some("loop".into());
                    return op.next(Step::CaptureKeyInputs, Action::CaptureKeyInputs);
                }
                Step::CaptureKeyInputs => {
                    let Reply::KeyInputs { root, scale } = reply else {
                        return Action::TypeError("Missing key settings".into());
                    };
                    let mode = match scale.as_str() {
                        "major" | "majorPentatonic" => Some("major".into()),
                        "naturalMinor" | "minorPentatonic" => Some("minor".into()),
                        _ => None,
                    };
                    return op.next(
                        Step::CaptureKey,
                        Action::KeySignature {
                            root: root.filter(|r| truthy(*r)).unwrap_or(0.0),
                            mode,
                        },
                    );
                }
                Step::CaptureKey => {
                    if let Reply::Key(k) = reply {
                        op.capture.key = k;
                    }
                    return op.next(Step::CaptureScene, Action::Scene);
                }
                Step::CaptureScene => {
                    if let Reply::Scene(s) = reply {
                        op.capture.scene = s;
                    }
                    return op.next(Step::CapturePresentation, Action::Presentation);
                }
                Step::CapturePresentation => {
                    if let Reply::Presentation(p) = reply {
                        op.capture.presentation = p;
                    }
                    if op.capture.loop_on {
                        return op.next(Step::CaptureLoopInfo, Action::LoopInfo);
                    }
                    op.step = Step::CaptureLoopInfo;
                }
                Step::CaptureLoopInfo => {
                    if let Reply::Loop(l) = reply {
                        if loop_info(l).is_some() {
                            return op.next(Step::CaptureInfoValues, Action::LoopInfoValues);
                        }
                    }
                    return op.next(Step::CaptureRelease, Action::Release);
                }
                Step::CaptureInfoValues => {
                    if let Reply::Loop(Some(l)) = reply {
                        op.capture.r#loop = Some(LoopInfo {
                            beats: l.length,
                            layers: l.layer_count.unwrap_or(f64::NAN),
                        });
                    }
                    return op.next(Step::CaptureRelease, Action::Release);
                }
                Step::CaptureRelease => {
                    let release = if let Reply::Text(v) = reply {
                        v
                    } else {
                        String::new()
                    };
                    let c = &op.capture;
                    let p = &c.presentation;
                    let root = p.root.filter(|r| truthy(*r)).unwrap_or(0.0) % 12.0;
                    let root = if (0.0..12.0).contains(&root) && root.fract() == 0.0 {
                        Some(
                            [
                                "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
                            ][root as usize]
                                .into(),
                        )
                    } else {
                        None
                    };
                    let voice = p
                        .instruments
                        .iter()
                        .find(|v| v.id == p.instrument)
                        .cloned()
                        .unwrap_or_else(|| Voice {
                            id: p.instrument.clone(),
                            name: p.instrument.clone(),
                        });
                    let session = Session {
                        bpm: c.bpm,
                        meter: c.meter,
                        key: c.key.clone(),
                        scale: Scale {
                            root,
                            scale: p.scale.clone(),
                            snap: p.snap,
                        },
                        voice,
                        scene: c.scene.clone(),
                        r#loop: c.r#loop.clone(),
                        grid: c.source.as_ref().map(|source| {
                            SessionGrid::Clock(Grid {
                                source: source.clone(),
                                downbeat: c.downbeat.unwrap_or(f64::NAN),
                                bar: c.meter * 60.0 / c.bpm,
                            })
                        }),
                        release,
                        sample_rate: None,
                        bus_delay_frames: None,
                    };
                    self.bpm = session.bpm;
                    self.session = Some(Rc::new(RefCell::new(session.clone())));
                    op.catching = false;
                    return op.next(Step::PublishDone, Action::PublishSession(Box::new(session)));
                }
                Step::PublishDone => op.step = Step::Done,
                Step::Note(note) => {
                    if !self.is_open() {
                        op.logged();
                    } else {
                        return op.next(Step::NoteGuard(note), Action::HasClock);
                    }
                }
                Step::NoteGuard(note) => {
                    if !reply.boolean() {
                        op.logged();
                    } else {
                        let owner = note.owner.clone();
                        return op.next(Step::NoteParsed(note), Action::Parse(owner));
                    }
                }
                Step::NoteParsed(note) => {
                    let Reply::Owner(who) = reply else {
                        return Action::TypeError("Missing note owner".into());
                    };
                    let bits = if note.midi == 0.0 {
                        0
                    } else if note.midi.is_nan() {
                        f64::NAN.to_bits()
                    } else {
                        note.midi.to_bits()
                    };
                    let key = (note.owner.clone(), bits);
                    let src = self
                        .open_notes
                        .get(&key)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or(who.kind);
                    if note.on {
                        self.open_notes.insert(key, src.clone());
                    } else {
                        self.open_notes.remove(&key);
                    }
                    if !note.on
                        && src == "player"
                        && !self.open_notes.values().any(|s| s == "player")
                    {
                        self.bend_now = 0.0;
                    }
                    op.event = Some(TimedEvent {
                        at: 0.0,
                        src,
                        fields: EventFields {
                            on: Some(note.on),
                            midi: Some(note.midi),
                            vel: Some(round(
                                (if truthy(note.velocity) {
                                    note.velocity
                                } else {
                                    0.7
                                }) * 127.0,
                            )),
                            track: who.track,
                            ..EventFields::default()
                        },
                        order: EventOrder::Note,
                    });
                    if who.track.is_some() && note.on {
                        return op.next(
                            Step::NoteInstrument(note.at),
                            Action::Instrument(note.owner),
                        );
                    }
                    if let Some(at) = note.at {
                        op.event.as_mut().unwrap().at = at;
                        op.step = Step::Push;
                    } else {
                        return op.next(Step::EventClock, Action::Clock);
                    }
                }
                Step::NoteInstrument(at) => {
                    if let Reply::Text(v) = reply {
                        op.event.as_mut().unwrap().fields.inst = Some(v);
                    }
                    if let Some(at) = at {
                        op.event.as_mut().unwrap().at = at;
                        op.step = Step::Push;
                    } else {
                        return op.next(Step::EventClock, Action::Clock);
                    }
                }
                Step::EventGuard(event) => {
                    if !self.is_open() {
                        op.logged();
                    } else {
                        op.event = Some(event);
                        return op.next(Step::EventClock, Action::HasClock);
                    }
                }
                Step::BendGuard(bend) => {
                    if !self.is_open() {
                        op.logged();
                    } else {
                        op.event = Some(TimedEvent {
                            at: 0.0,
                            src: "player".into(),
                            fields: EventFields {
                                bend: Some(bend),
                                ..EventFields::default()
                            },
                            order: EventOrder::Bend,
                        });
                        return op.next(Step::EventClock, Action::HasClock);
                    }
                }
                Step::EventClock => {
                    if let Reply::Bool(has_clock) = reply {
                        if !has_clock {
                            op.logged();
                        } else {
                            if let Some(bend) = op.event.as_ref().and_then(|e| e.fields.bend) {
                                if bend == self.bend_now {
                                    op.logged();
                                    continue;
                                }
                                self.bend_now = bend;
                            }
                            return op.next(Step::EventClock, Action::Clock);
                        }
                    } else {
                        op.event.as_mut().unwrap().at = reply.number();
                        op.step = Step::Push;
                    }
                }
                Step::Push => {
                    let Some(events) = self.events.as_mut() else {
                        return Action::TypeError(
                            "Cannot read properties of null (reading 'push')".into(),
                        );
                    };
                    events.push(op.event.take().unwrap());
                    op.logged();
                }
                Step::Held => return op.next(Step::HeldReply, Action::NextHeld),
                Step::HeldReply => {
                    if let Reply::Held(Some(held)) = reply {
                        op.step = Step::Note(PendingNote {
                            on: false,
                            midi: held.midi,
                            velocity: 0.0,
                            owner: if held.owner.is_empty() {
                                "player".into()
                            } else {
                                held.owner
                            },
                            at: None,
                        });
                    } else {
                        op.step = Step::Done;
                    }
                }
                Step::LoopBeat(when, beat) => {
                    return op.next(Step::LoopRead(when, beat), Action::LoopForBeat)
                }
                Step::LoopRead(when, beat) => {
                    if beat == 0.0 && self.session.is_some() && reply.boolean() {
                        return op.next(Step::LoopGrid(when), Action::CurrentGrid);
                    }
                    op.step = Step::Done;
                }
                Step::LoopGrid(when) => {
                    if reply.boolean() {
                        return op.next(Step::LoopRecording(when), Action::LoopRecording);
                    }
                    op.step = Step::Done;
                }
                Step::LoopRecording(when) => {
                    if reply.boolean() {
                        return op.next(Step::LoopTransport(when), Action::TransportGrid);
                    }
                    op.step = Step::Done;
                }
                Step::LoopTransport(when) => {
                    let meter = if let Reply::BeatGrid(Some(g)) = reply {
                        if truthy(g.meter) {
                            g.meter
                        } else {
                            4.0
                        }
                    } else {
                        4.0
                    };
                    // Assignment retains its base before evaluating the RHS, but
                    // reports a null base only after settings and tempo callbacks.
                    op.target = self.session.clone();
                    return op.next(Step::LoopTarget(when, meter), Action::CaptureGridTarget);
                }
                Step::LoopTarget(when, meter) => {
                    return op.next(Step::LoopSettings(when, meter), Action::SettingsTempo)
                }
                Step::LoopSettings(when, meter) => {
                    return op.next(
                        Step::LoopTempo(when, meter),
                        Action::ClampTempo(reply.number()),
                    )
                }
                Step::LoopTempo(when, meter) => {
                    let grid = Grid {
                        source: "loop".into(),
                        downbeat: when,
                        bar: meter * 60.0 / reply.number(),
                    };
                    let Some(target) = &op.target else {
                        return Action::TypeError(
                            "Cannot set properties of null (setting 'grid')".into(),
                        );
                    };
                    target.borrow_mut().grid = Some(SessionGrid::Clock(grid.clone()));
                    return op.next(Step::LoopDone, Action::SetLoopGrid(grid));
                }
                Step::LoopDone => op.step = Step::Done,
                Step::FinishClock => {
                    return op.next(Step::FinishLoop, Action::SetFinishClock(op.pcm))
                }
                Step::FinishLoop => return op.next(Step::FinishLoopInfo, Action::FinishLoop),
                Step::FinishLoopInfo => {
                    if reply.boolean() && op.frames.iter().any(|e| e.src == "loop") {
                        return op.next(Step::FinishLoopSet, Action::LoopInfo);
                    }
                    return op.next(Step::FinishGrid, Action::FinishGrid);
                }
                Step::FinishLoopSet => {
                    if let Reply::Loop(l) = reply {
                        if loop_info(l).is_some() {
                            return op.next(Step::FinishLoopValues, Action::LoopInfoValues);
                        }
                        return op.next(Step::FinishLoopSet, Action::SetLoop(None));
                    }
                    return op.next(Step::FinishGrid, Action::FinishGrid);
                }
                Step::FinishLoopValues => {
                    if let Reply::Loop(Some(l)) = reply {
                        return op.next(
                            Step::FinishLoopSet,
                            Action::SetLoop(Some(LoopInfo {
                                beats: l.length,
                                layers: l.layer_count.unwrap_or(f64::NAN),
                            })),
                        );
                    }
                    return op.next(Step::FinishGrid, Action::FinishGrid);
                }
                Step::FinishGrid => {
                    if let Reply::Grid(Some(g)) = reply {
                        let value = pre_roll(&g, op.pcm);
                        return op.next(Step::FinishDone, Action::SetPreRoll(value));
                    }
                    op.step = Step::FinishDone;
                }
                Step::FinishDone => {
                    return Action::Complete(Outcome::Frames(std::mem::take(&mut op.frames)))
                }
                Step::Done => return Action::Complete(op.outcome.take().unwrap_or(Outcome::None)),
            }
            reply = Reply::None;
        }
    }
}
// WASM marshalling. Registries are never borrowed across a yielded host effect.
#[derive(Default)]
struct RequestBuffer {
    journal: u32,
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    journals: BTreeMap<u32, Journal>,
    requests: BTreeMap<u32, RequestBuffer>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next = self
            .next
            .checked_add(1)
            .expect("journal handle IDs exhausted");
        self.next
    }
}
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    #[serde(default)]
    reply: Reply,
}
#[no_mangle]
pub extern "C" fn note_take_log_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_take_log_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.journals.insert(id, Journal::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().journals.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_log_open(id: u32) -> u32 {
    REGISTRY.with(|r| u32::from(r.borrow().journals.get(&id).is_some_and(Journal::is_open)))
}
#[no_mangle]
pub extern "C" fn note_take_log_request(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if !r.journals.contains_key(&id) {
            return 0;
        }
        let request = r.id();
        r.requests.insert(
            request,
            RequestBuffer {
                journal: id,
                ..RequestBuffer::default()
            },
        );
        request
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.requests.get_mut(&id) else {
            return 0;
        };
        b.input.resize(len as usize, 0);
        b.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut b) = r.requests.remove(&id) else {
            return 0;
        };
        let result = if let Ok(request) = serde_json::from_slice::<Request>(&b.input) {
            let action = if let Some(journal) = r.journals.get_mut(&b.journal) {
                if let Some(command) = request.command {
                    b.operation = Some(journal.begin_operation(command));
                }
                b.operation
                    .as_mut()
                    .map(|op| journal.advance(op, request.reply))
            } else {
                Some(Action::Disposed)
            };
            if let Some(action) = action {
                if let Ok(output) = serde_json::to_vec(&action) {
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
        r.requests.insert(id, b);
        result
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_failed(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut b) = r.requests.remove(&id) else {
            return 0;
        };
        let caught = r
            .journals
            .get_mut(&b.journal)
            .is_some_and(|j| b.operation.as_mut().is_some_and(|op| j.host_failed(op)));
        r.requests.insert(id, b);
        u32::from(caught)
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .requests
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_take_log_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().requests.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_take_log_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().requests.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_log_live_journals() -> usize {
    REGISTRY.with(|r| r.borrow().journals.len())
}
#[no_mangle]
pub extern "C" fn note_take_log_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().requests.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(
        j: &mut Journal,
        command: Command,
        mut host: impl FnMut(Action, &mut Journal) -> Reply,
    ) -> Outcome {
        let mut op = j.begin_operation(command);
        let mut reply = Reply::None;
        loop {
            match j.advance(&mut op, reply) {
                Action::Complete(out) => return out,
                Action::TypeError(error) => panic!("{error}"),
                action => reply = host(action, j),
            }
        }
    }
    fn capture_host(action: Action, _: &mut Journal) -> Reply {
        match action {
            Action::InitialTempo | Action::CaptureTempo => Reply::Number(120.0),
            Action::CaptureTiming => Reply::Timing(CaptureTiming::default()),
            Action::CaptureKeyInputs => Reply::KeyInputs {
                root: Some(2.0),
                scale: "majorPentatonic".into(),
            },
            Action::KeySignature { root, mode } => Reply::Key(crate::session::key_signature(
                root,
                mode.as_deref().unwrap_or(""),
            )),
            Action::Scene => Reply::Scene(Scene {
                id: "signal".into(),
                name: "Signal".into(),
                look: None,
            }),
            Action::Presentation => Reply::Presentation(Presentation {
                root: Some(2.0),
                scale: FieldValue::text("majorPentatonic"),
                snap: true,
                instrument: "glass".into(),
                instruments: vec![Voice {
                    id: "glass".into(),
                    name: "Glass".into(),
                }],
            }),
            Action::Release => Reply::Text("native-fixture".into()),
            _ => Reply::None,
        }
    }
    fn note_host(action: Action, _: &mut Journal) -> Reply {
        match action {
            Action::HasClock => Reply::Bool(true),
            Action::Clock => Reply::Number(2.0),
            Action::Parse(owner) => Reply::Owner(ParsedOwner {
                kind: if owner == "player" { "player" } else { "loop" }.into(),
                track: (owner != "player").then_some(3.0),
            }),
            Action::Instrument(_) => Reply::Text("glass".into()),
            _ => Reply::None,
        }
    }
    #[test]
    fn journal_keeps_delivery_order_owners_and_a_retained_native_session() {
        let mut j = Journal::default();
        run(&mut j, Command::Begin, capture_host);
        let session = j.session().unwrap();
        assert_eq!(session.borrow().scale.root.as_deref(), Some("D"));
        assert_eq!(session.borrow().key.as_ref().unwrap().name, "D major");
        for (on, owner, at) in [
            (true, "player", 3.0),
            (true, "loop:3", 1.0),
            (false, "player", 3.0),
        ] {
            run(
                &mut j,
                Command::Note {
                    on,
                    midi: 60.0,
                    velocity: 0.0,
                    owner: Some(owner.into()),
                    at: Some(at),
                },
                note_host,
            );
        }
        let Outcome::End {
            events,
            session: returned,
            ..
        } = run(&mut j, Command::End, note_host)
        else {
            panic!("end")
        };
        assert!(Rc::ptr_eq(&session, &returned.unwrap()));
        assert!(!j.is_open());
        assert!(j.session().is_none());
        assert_eq!(
            events.iter().map(|e| e.at).collect::<Vec<_>>(),
            vec![3.0, 1.0, 3.0]
        );
        assert_eq!(events[0].fields.vel, Some(89.0));
        assert_eq!(events[1].fields.track, Some(3.0));
        assert_eq!(events[1].fields.inst.as_deref(), Some("glass"));
        let framed = frame(
            &events,
            PcmClock {
                rate: 48000.0,
                start: 48000.0,
                delay: 480.0,
            },
        );
        assert_eq!(framed[1].f, 480.0);
        assert_eq!(framed[1].session_event().track, Some(3.0));
    }
    #[test]
    fn capture_catches_only_capture_reads_and_reentrant_abort_never_panics() {
        let mut j = Journal::default();
        run(&mut j, Command::Begin, capture_host);
        let old = j.session().unwrap();
        let mut begin = j.begin_operation(Command::Begin);
        assert!(matches!(
            j.advance(&mut begin, Reply::None),
            Action::InitialTempo
        ));
        assert!(!j.host_failed(&mut begin));
        assert!(Rc::ptr_eq(&old, &j.session().unwrap()));
        assert!(matches!(
            j.advance(&mut begin, Reply::Number(99.0)),
            Action::CaptureSettings
        ));
        assert!(j.host_failed(&mut begin));
        assert!(j.session().is_none());
        assert!(j.is_open());
        let mut note = j.begin_operation(Command::Note {
            on: true,
            midi: 60.0,
            velocity: 0.5,
            owner: None,
            at: None,
        });
        assert!(matches!(
            j.advance(&mut note, Reply::None),
            Action::HasClock
        ));
        assert!(matches!(
            j.advance(&mut note, Reply::Bool(true)),
            Action::Parse(_)
        ));
        assert!(matches!(
            j.advance(
                &mut note,
                Reply::Owner(ParsedOwner {
                    kind: "player".into(),
                    track: None
                })
            ),
            Action::Clock
        ));
        run(&mut j, Command::Abort, note_host);
        assert!(matches!(
            j.advance(&mut note, Reply::Number(1.0)),
            Action::TypeError(_)
        ));
    }
    #[test]
    fn shared_frame_math_matches_negative_rounding_and_near_bar_tolerance() {
        assert!(round(-0.5).is_sign_negative());
        assert_eq!(round(-1.5), -1.0);
        let g = Grid {
            source: "loop".into(),
            downbeat: 2.0,
            bar: 2.0,
        };
        assert_eq!(
            pre_roll(
                &g,
                PcmClock {
                    rate: 48000.0,
                    start: 95952.0,
                    delay: 0.0
                }
            )
            .pre_roll_frames,
            0.0
        );
        assert_eq!(
            pre_roll(
                &g,
                PcmClock {
                    rate: 48000.0,
                    start: 120000.0,
                    delay: 480.0
                }
            )
            .pre_roll_frames,
            23520.0
        );
    }
}
