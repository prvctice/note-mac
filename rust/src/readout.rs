//! Shared musical readout and first-note hint. Rust owns debounce/silence,
//! naming, change suppression and callback order. A host supplies held notes,
//! timers and view/publication effects one at a time, without a borrow spanning
//! a callback. Labels use UTF-16 so browser names retain their exact identity.
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

pub const SETTLE_MS: f64 = 60.0;
pub const SILENCE_MS: f64 = 1200.0;
pub type Label = Vec<u16>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    pub id: u32,
    pub truthy: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerPurpose {
    Paint,
    Silence,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Note,
    Key,
    Sound,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Update(bool),
    LightOn,
    Paint,
    Silence,
    Key(Label),
    Sound(Label),
    MoveTag { x: f64, y: f64 },
    HideHint,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    FindGuide,
    CaptureGuideToggle(u32),
    ReadPointers,
    ToggleGuide {
        call: u32,
        visible: bool,
    },
    CaptureClearTimer,
    ClearTimer {
        call: u32,
        timer: Option<Timer>,
    },
    HeldSize,
    StartTimer {
        purpose: TimerPurpose,
        milliseconds: f64,
    },
    HeldNotes,
    FindTag,
    PaintTag {
        tag: u32,
        text: Label,
    },
    Publish {
        field: Field,
        text: Label,
    },
    MoveTag {
        tag: u32,
        x: f64,
        y: f64,
    },
    HideHint,
    HintGone,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    None,
    Number(f64),
    Reference(u32),
    Timer(Timer),
    Notes(Vec<f64>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Reply,
    Disposed,
}

#[derive(Default)]
struct State {
    readout_timer: Option<Timer>,
    silence_timer: Option<Timer>,
    note: Label,
    key: Label,
    sound: Label,
    hidden: bool,
    disposed: bool,
}
#[derive(Clone, Default)]
pub struct Readout {
    state: Rc<RefCell<State>>,
}
impl Readout {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn note(&self) -> Label {
        self.state.borrow().note.clone()
    }
    pub fn hidden(&self) -> bool {
        self.state.borrow().hidden
    }
    pub fn timers(&self) -> [Option<Timer>; 2] {
        let state = self.state.borrow();
        [state.readout_timer, state.silence_timer]
    }
    pub fn operation(&self, command: Command) -> Operation {
        Operation {
            state: self.state.clone(),
            step: Step::Start(command),
            named: Vec::new(),
        }
    }
    /// The host clears returned timers, and any timer it owns from a reentrant
    /// callback. Suspended operations become terminal before more host effects.
    pub fn dispose(&self) -> [Option<Timer>; 2] {
        let mut state = self.state.borrow_mut();
        state.disposed = true;
        [state.readout_timer.take(), state.silence_timer.take()]
    }
}
enum Step {
    Start(Command),
    Done,
    LightOnSize,
    Update(bool),
    GuideFound(bool),
    GuideCaptured(bool),
    Pointers { now: bool, call: u32 },
    ClearSilence(bool),
    SilenceCaptured(bool),
    SilenceCleared(bool),
    UpdateSize(bool),
    SilenceStarted(bool),
    ClearReadout(bool),
    ReadoutCaptured(bool),
    SelectPaint(bool),
    ReadoutStarted,
    Paint,
    PaintNotes,
    TagFound,
    Painted,
    SilenceSize,
    MoveFound { x: f64, y: f64 },
    HintHidden,
}
pub struct Operation {
    state: Rc<RefCell<State>>,
    step: Step,
    named: Label,
}
fn number(reply: Reply) -> Result<f64, Error> {
    if let Reply::Number(n) = reply {
        Ok(n)
    } else {
        Err(Error::Reply)
    }
}
fn reference(reply: Reply) -> Result<u32, Error> {
    if let Reply::Reference(id) = reply {
        Ok(id)
    } else {
        Err(Error::Reply)
    }
}
fn timer(reply: Reply) -> Result<Timer, Error> {
    if let Reply::Timer(id) = reply {
        Ok(id)
    } else {
        Err(Error::Reply)
    }
}
fn empty(value: f64) -> bool {
    value == 0.0 || value.is_nan()
}
impl Operation {
    fn effect(&mut self, next: Step, effect: Effect) -> Result<Option<Effect>, Error> {
        self.step = next;
        Ok(Some(effect))
    }
    pub fn advance(&mut self, mut reply: Reply) -> Result<Option<Effect>, Error> {
        if self.state.borrow().disposed {
            return Err(Error::Disposed);
        }
        loop {
            let step = std::mem::replace(&mut self.step, Step::Done);
            match step {
                Step::Done => return Ok(None),
                Step::Start(command) => match command {
                    Command::Update(now) => self.step = Step::Update(now),
                    Command::LightOn => return self.effect(Step::LightOnSize, Effect::HeldSize),
                    Command::Paint => self.step = Step::Paint,
                    Command::Silence => {
                        self.state.borrow_mut().silence_timer = None;
                        return self.effect(Step::SilenceSize, Effect::HeldSize);
                    }
                    Command::Key(ref text) | Command::Sound(ref text) => {
                        let field = if matches!(&command, Command::Key(_)) {
                            Field::Key
                        } else {
                            Field::Sound
                        };
                        let changed = {
                            let mut state = self.state.borrow_mut();
                            let current = if field == Field::Key {
                                &mut state.key
                            } else {
                                &mut state.sound
                            };
                            if *current == *text {
                                false
                            } else {
                                *current = text.clone();
                                true
                            }
                        };
                        if changed {
                            return self.effect(
                                Step::Done,
                                Effect::Publish {
                                    field,
                                    text: text.clone(),
                                },
                            );
                        }
                    }
                    Command::MoveTag { x, y } => {
                        return self.effect(Step::MoveFound { x, y }, Effect::FindTag)
                    }
                    Command::HideHint => {
                        let changed = {
                            let mut state = self.state.borrow_mut();
                            if state.hidden {
                                false
                            } else {
                                state.hidden = true;
                                true
                            }
                        };
                        if changed {
                            return self.effect(Step::HintHidden, Effect::HideHint);
                        }
                    }
                },
                Step::LightOnSize => self.step = Step::Update(number(reply)? == 1.0),
                Step::Update(now) => return self.effect(Step::GuideFound(now), Effect::FindGuide),
                Step::GuideFound(now) => {
                    let guide = reference(reply)?;
                    if guide != 0 {
                        return self
                            .effect(Step::GuideCaptured(now), Effect::CaptureGuideToggle(guide));
                    }
                    self.step = Step::ClearSilence(now);
                }
                Step::GuideCaptured(now) => {
                    let call = reference(reply)?;
                    return self.effect(Step::Pointers { now, call }, Effect::ReadPointers);
                }
                Step::Pointers { now, call } => {
                    return self.effect(
                        Step::ClearSilence(now),
                        Effect::ToggleGuide {
                            call,
                            visible: number(reply)? > 0.0,
                        },
                    )
                }
                Step::ClearSilence(now) => {
                    return self.effect(Step::SilenceCaptured(now), Effect::CaptureClearTimer)
                }
                Step::SilenceCaptured(now) => {
                    let call = reference(reply)?;
                    let timer = self.state.borrow().silence_timer;
                    return self.effect(
                        Step::SilenceCleared(now),
                        Effect::ClearTimer { call, timer },
                    );
                }
                Step::SilenceCleared(now) => {
                    self.state.borrow_mut().silence_timer = None;
                    return self.effect(Step::UpdateSize(now), Effect::HeldSize);
                }
                Step::UpdateSize(now) => {
                    if empty(number(reply)?) {
                        return self.effect(
                            Step::SilenceStarted(now),
                            Effect::StartTimer {
                                purpose: TimerPurpose::Silence,
                                milliseconds: SILENCE_MS,
                            },
                        );
                    }
                    self.step = Step::ClearReadout(now);
                }
                Step::SilenceStarted(now) => {
                    self.state.borrow_mut().silence_timer = Some(timer(reply)?);
                    self.step = Step::ClearReadout(now);
                }
                Step::ClearReadout(now) => {
                    let timer = self.state.borrow().readout_timer;
                    if timer.is_some_and(|timer| timer.truthy) {
                        return self.effect(Step::ReadoutCaptured(now), Effect::CaptureClearTimer);
                    }
                    self.step = Step::SelectPaint(now);
                }
                Step::ReadoutCaptured(now) => {
                    let call = reference(reply)?;
                    let timer = self.state.borrow().readout_timer;
                    return self.effect(Step::SelectPaint(now), Effect::ClearTimer { call, timer });
                }
                Step::SelectPaint(now) => {
                    if now {
                        self.state.borrow_mut().readout_timer = None;
                        self.step = Step::Paint;
                    } else {
                        return self.effect(
                            Step::ReadoutStarted,
                            Effect::StartTimer {
                                purpose: TimerPurpose::Paint,
                                milliseconds: SETTLE_MS,
                            },
                        );
                    }
                }
                Step::ReadoutStarted => {
                    self.state.borrow_mut().readout_timer = Some(timer(reply)?);
                }
                Step::Paint => {
                    self.state.borrow_mut().readout_timer = None;
                    return self.effect(Step::PaintNotes, Effect::HeldNotes);
                }
                Step::PaintNotes => {
                    let Reply::Notes(notes) = reply else {
                        return Err(Error::Reply);
                    };
                    if let Some(name) =
                        crate::music::sounding_name(&notes).filter(|name| !name.is_empty())
                    {
                        self.named = name.encode_utf16().collect();
                        return self.effect(Step::TagFound, Effect::FindTag);
                    }
                }
                Step::TagFound => {
                    let tag = reference(reply)?;
                    if tag != 0 {
                        return self.effect(
                            Step::Painted,
                            Effect::PaintTag {
                                tag,
                                text: self.named.clone(),
                            },
                        );
                    }
                    self.step = Step::Painted;
                }
                Step::Painted => {
                    let changed = {
                        let mut state = self.state.borrow_mut();
                        if state.note == self.named {
                            false
                        } else {
                            state.note = self.named.clone();
                            true
                        }
                    };
                    if changed {
                        return self.effect(
                            Step::Done,
                            Effect::Publish {
                                field: Field::Note,
                                text: self.named.clone(),
                            },
                        );
                    }
                }
                Step::SilenceSize => {
                    let silent = empty(number(reply)?);
                    let changed = {
                        let mut state = self.state.borrow_mut();
                        if silent && !state.note.is_empty() {
                            state.note.clear();
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        return self.effect(
                            Step::Done,
                            Effect::Publish {
                                field: Field::Note,
                                text: Vec::new(),
                            },
                        );
                    }
                }
                Step::MoveFound { x, y } => {
                    let tag = reference(reply)?;
                    if tag != 0 {
                        return self.effect(Step::Done, Effect::MoveTag { tag, x, y });
                    }
                }
                Step::HintHidden => return self.effect(Step::Done, Effect::HintGone),
            }
            reply = Reply::None;
        }
    }
}

struct BridgeOperation {
    owner: u32,
    operation: Operation,
    effect: Option<Effect>,
    notes: Vec<f64>,
    text: Label,
}
#[derive(Default)]
struct Registry {
    next: u32,
    states: BTreeMap<u32, Readout>,
    operations: BTreeMap<u32, BridgeOperation>,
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
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
#[no_mangle]
pub extern "C" fn note_readout_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_readout_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.states.insert(id, Readout::new());
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_readout_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(state) = r.states.remove(&id) {
            state.dispose();
        }
        r.operations.retain(|_, op| op.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_readout_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        if kind == 0 {
            r.borrow().states.len() as u32
        } else {
            r.borrow().operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_readout_operation(owner: u32, code: u32, a: f64, b: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(state) = r.states.get(&owner).cloned() else {
            return 0;
        };
        let command = match code {
            0 => Command::Update(a != 0.0),
            1 => Command::LightOn,
            2 => Command::Paint,
            3 => Command::Silence,
            4 => Command::Key(Vec::new()),
            5 => Command::Sound(Vec::new()),
            6 => Command::MoveTag { x: a, y: b },
            7 => Command::HideHint,
            _ => return 0,
        };
        let id = r.id();
        if id != 0 {
            r.operations.insert(
                id,
                BridgeOperation {
                    owner,
                    operation: state.operation(command),
                    effect: None,
                    notes: Vec::new(),
                    text: Vec::new(),
                },
            );
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_readout_push(id: u32, kind: u32, value: f64) {
    REGISTRY.with(|r| {
        if let Some(op) = r.borrow_mut().operations.get_mut(&id) {
            if kind == 0 {
                op.notes.push(value);
            } else {
                op.text.push(value as u16);
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn note_readout_advance(id: u32, kind: u32, a: f64, b: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return 99;
        };
        if let Step::Start(Command::Key(text) | Command::Sound(text)) = &mut op.operation.step {
            *text = std::mem::take(&mut op.text);
        }
        let reply = match kind {
            0 => Reply::None,
            1 => Reply::Number(a),
            2 => Reply::Reference(a as u32),
            3 => Reply::Timer(Timer {
                id: a as u32,
                truthy: b != 0,
            }),
            4 => Reply::Notes(std::mem::take(&mut op.notes)),
            _ => return 99,
        };
        op.effect = match op.operation.advance(reply) {
            Ok(effect) => effect,
            Err(_) => return 99,
        };
        match op.effect {
            None => 0,
            Some(Effect::FindGuide) => 1,
            Some(Effect::CaptureGuideToggle(_)) => 2,
            Some(Effect::ReadPointers) => 3,
            Some(Effect::ToggleGuide { .. }) => 4,
            Some(Effect::ClearTimer { .. }) => 5,
            Some(Effect::CaptureClearTimer) => 15,
            Some(Effect::HeldSize) => 6,
            Some(Effect::StartTimer { .. }) => 7,
            Some(Effect::HeldNotes) => 8,
            Some(Effect::FindTag) => 9,
            Some(Effect::PaintTag { .. }) => 10,
            Some(Effect::Publish { .. }) => 11,
            Some(Effect::MoveTag { .. }) => 12,
            Some(Effect::HideHint) => 13,
            Some(Effect::HintGone) => 14,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_readout_value(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(op) = r.operations.get(&id) else {
            return f64::NAN;
        };
        match (&op.effect, field) {
            (Some(Effect::CaptureGuideToggle(id)), 0) => f64::from(*id),
            (Some(Effect::ToggleGuide { call, .. }), 0) => f64::from(*call),
            (Some(Effect::ToggleGuide { visible, .. }), 1) => f64::from(u8::from(*visible)),
            (Some(Effect::ClearTimer { call, .. }), 0) => f64::from(*call),
            (Some(Effect::ClearTimer { timer, .. }), 1) => timer.map_or(0.0, |t| f64::from(t.id)),
            (Some(Effect::StartTimer { purpose, .. }), 0) => {
                f64::from(u8::from(*purpose == TimerPurpose::Silence))
            }
            (Some(Effect::StartTimer { milliseconds, .. }), 1) => *milliseconds,
            (Some(Effect::PaintTag { tag, .. } | Effect::MoveTag { tag, .. }), 0) => {
                f64::from(*tag)
            }
            (Some(Effect::Publish { field, .. }), 0) => match field {
                Field::Note => 0.0,
                Field::Key => 1.0,
                Field::Sound => 2.0,
            },
            (Some(Effect::MoveTag { x, .. }), 1) => *x,
            (Some(Effect::MoveTag { y, .. }), 2) => *y,
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_readout_text(id: u32, field: u32, index: u32) -> u32 {
    let read = |text: &[u16]| {
        if field == 0 {
            text.len() as u32
        } else {
            text.get(index as usize).map_or(0, |unit| u32::from(*unit))
        }
    };
    REGISTRY.with(|r| {
        let r = r.borrow();
        if let Some(op) = r.operations.get(&id) {
            match &op.effect {
                Some(Effect::PaintTag { text, .. } | Effect::Publish { text, .. }) => read(text),
                _ => 0,
            }
        } else if let Some(state) = r.states.get(&id) {
            read(&state.state.borrow().note)
        } else {
            0
        }
    })
}
#[no_mangle]
pub extern "C" fn note_readout_timer(id: u32, field: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .and_then(|state| state.timers().get(field as usize).copied().flatten())
            .map_or(0, |timer| timer.id)
    })
}
#[no_mangle]
pub extern "C" fn note_readout_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Host {
        held: Vec<f64>,
        next_timer: u32,
        timer_truthy: bool,
        publications: Vec<(Field, Label)>,
        effects: Vec<Effect>,
    }
    impl Host {
        fn drive(&mut self, model: &Readout, command: Command) {
            let mut operation = model.operation(command);
            let mut reply = Reply::None;
            while let Some(effect) = operation.advance(reply).unwrap() {
                self.effects.push(effect.clone());
                reply = match effect {
                    Effect::FindGuide | Effect::FindTag => Reply::Reference(1),
                    Effect::CaptureGuideToggle(_) | Effect::CaptureClearTimer => {
                        Reply::Reference(2)
                    }
                    Effect::ReadPointers => Reply::Number(0.0),
                    Effect::HeldSize => Reply::Number(self.held.len() as f64),
                    Effect::HeldNotes => Reply::Notes(self.held.clone()),
                    Effect::StartTimer { .. } => {
                        self.next_timer += 1;
                        Reply::Timer(Timer {
                            id: self.next_timer,
                            truthy: self.timer_truthy,
                        })
                    }
                    Effect::Publish { field, text } => {
                        self.publications.push((field, text));
                        Reply::None
                    }
                    _ => Reply::None,
                };
            }
        }
    }
    fn label(text: &str) -> Label {
        text.encode_utf16().collect()
    }
    #[test]
    fn native_note_chord_settle_and_silence_are_one_model() {
        let model = Readout::new();
        let mut host = Host {
            timer_truthy: true,
            ..Host::default()
        };
        host.held.push(60.0);
        host.drive(&model, Command::LightOn);
        assert_eq!(model.note(), label("C4"));
        host.held.extend([64.0, 67.0]);
        host.drive(&model, Command::Update(false));
        assert_eq!(model.note(), label("C4"));
        assert!(host.effects.contains(&Effect::StartTimer {
            purpose: TimerPurpose::Paint,
            milliseconds: 60.0
        }));
        host.drive(&model, Command::Paint);
        assert_eq!(model.note(), label("C"));
        host.held.clear();
        host.drive(&model, Command::Update(false));
        host.drive(&model, Command::Paint);
        assert_eq!(model.note(), label("C"));
        assert!(host.effects.contains(&Effect::StartTimer {
            purpose: TimerPurpose::Silence,
            milliseconds: 1200.0
        }));
        host.drive(&model, Command::Silence);
        assert!(model.note().is_empty());
        assert_eq!(
            host.publications,
            vec![
                (Field::Note, label("C4")),
                (Field::Note, label("C")),
                (Field::Note, Vec::new())
            ]
        );
    }
    #[test]
    fn clear_method_capture_observes_reentrant_latest_timer() {
        let model = Readout::new();
        let mut host = Host {
            held: vec![60.0],
            timer_truthy: true,
            ..Host::default()
        };
        host.drive(&model, Command::Update(false));
        let old = model.timers()[0].unwrap();
        let mut operation = model.operation(Command::Update(false));
        let mut reply = Reply::None;
        let mut captures = 0;
        loop {
            let effect = operation.advance(reply).unwrap().unwrap();
            reply = match effect {
                Effect::FindGuide => Reply::Reference(0),
                Effect::CaptureClearTimer => {
                    captures += 1;
                    if captures == 2 {
                        host.drive(&model, Command::Update(false));
                        let current = model.timers()[0].unwrap();
                        assert_ne!(current, old);
                        assert_eq!(
                            operation.advance(Reply::Reference(8)).unwrap(),
                            Some(Effect::ClearTimer {
                                call: 8,
                                timer: Some(current)
                            })
                        );
                        break;
                    }
                    Reply::Reference(7)
                }
                Effect::HeldSize => Reply::Number(1.0),
                Effect::ClearTimer { .. } => Reply::None,
                _ => panic!("unexpected effect {effect:?}"),
            };
        }
    }
    #[test]
    fn falsy_timer_identity_and_hint_failures_keep_original_commits() {
        let model = Readout::new();
        let mut host = Host {
            held: vec![60.0],
            ..Host::default()
        };
        host.drive(&model, Command::Update(false));
        host.drive(&model, Command::Update(false));
        assert_eq!(
            host.effects
                .iter()
                .filter(|effect| matches!(effect, Effect::ClearTimer { timer: Some(_), .. }))
                .count(),
            0
        );
        let mut hint = model.operation(Command::HideHint);
        assert_eq!(hint.advance(Reply::None).unwrap(), Some(Effect::HideHint));
        // A platform exception drops this operation before HintGone. Hidden is
        // already committed and a retry cannot announce or mutate the DOM again.
        drop(hint);
        assert!(model.hidden());
        assert_eq!(
            model
                .operation(Command::HideHint)
                .advance(Reply::None)
                .unwrap(),
            None
        );
    }
    #[test]
    fn change_suppression_utf16_and_disposal_are_native_contracts() {
        let model = Readout::new();
        let mut host = Host::default();
        let name = vec![0xD800, 0x20, 0x43];
        host.drive(&model, Command::Key(name.clone()));
        host.drive(&model, Command::Key(name.clone()));
        host.drive(&model, Command::Sound(label("Glass")));
        assert_eq!(
            host.publications,
            vec![(Field::Key, name), (Field::Sound, label("Glass"))]
        );
        let mut paint = model.operation(Command::Paint);
        assert_eq!(paint.advance(Reply::None).unwrap(), Some(Effect::HeldNotes));
        model.dispose();
        assert_eq!(
            paint.advance(Reply::Notes(vec![60.0])),
            Err(Error::Disposed)
        );
        assert!(model.note().is_empty());
    }
}
