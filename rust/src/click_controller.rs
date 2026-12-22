//! Shared click/tempo controller. The metronome owns its audio cursor and DSP;
//! this model owns transport selection, UI/session transitions and tap history.
//! Effects yield without a state borrow so callbacks can reenter this controller.
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

pub const TAP_RESET_MS: f64 = 2500.0;
/// Shared Tracks choice: off, one bar, two bars. Match the website's missing
/// setting default and return unrecognized finite settings to off.
pub fn next_count_in(bars: f64) -> u8 {
    if bars == 0.0 || bars.is_nan() {
        1
    } else if bars == 1.0 {
        2
    } else {
        0
    }
}
#[no_mangle]
pub extern "C" fn note_click_next_count_in(bars: f64) -> u32 {
    next_count_in(bars) as u32
}
#[no_mangle]
pub extern "C" fn note_click_valid_count_in(bars: f64) -> u32 {
    crate::settings::valid_count_in(bars) as u32
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickState {
    Off,
    Armed,
    Sounding,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Meter,
    TracksRunning,
    Tick {
        tick: HostRef,
    },
    LoopClick {
        when: f64,
        accent: bool,
        beat: f64,
        count: bool,
    },
    Beat,
    State,
    Start,
    Stop,
    Sync,
    Set(bool),
    Tap,
    ShowTempo,
    TapTempo,
    SetTempo(f64),
    Started,
    LoopTiming,
    CountIn,
    LedElapsed {
        token: u32,
        led: HostRef,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The codes are the host bridge's (src/audio/rust-click-controller.ts); 3
/// is retired.
pub enum Object {
    Settings = 0,
    Context = 1,
    Looper = 2,
    TransportGrid = 4,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The codes are the host bridge's; 6 and 7 are retired.
pub enum Field {
    Enabled = 0,
    Bpm = 1,
    CountIn = 2,
    CurrentTime = 3,
    LoopBeat = 4,
    GridMeter = 5,
    TickAccent = 8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetroField {
    Free,
    Running,
    Beat,
    Next,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Led,
    Toggle,
    Rail,
    BpmNumber,
    BpmDisplay,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    ClampTempo,
    ShowBpm,
    DisplayValue(HostRef),
    BeatStyle(HostRef),
    SetTimer,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Invocation {
    Number(f64),
    Display(f64),
    Seconds(f64),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Get(Object),
    Read {
        object: HostRef,
        field: Field,
    },
    SetEnabled {
        settings: HostRef,
        on: bool,
    },
    SetBpm {
        settings: HostRef,
        bpm: f64,
    },
    Save,
    EnsureAudio,
    MetroStart {
        free: bool,
    },
    MetroStop,
    MetroQuiet,
    MetroRead(MetroField),
    MetroAt {
        when: f64,
        accent: bool,
    },
    LoopBeat {
        when: f64,
        beat: f64,
    },
    PublishEnabled(bool),
    Find(Element),
    Toggle {
        button: HostRef,
        on: bool,
    },
    Pressed {
        button: HostRef,
        on: bool,
    },
    Text {
        element: HostRef,
        value: f64,
    },
    Capture(Method),
    Invoke {
        call: HostRef,
        args: Invocation,
    },
    Now,
    AddTick(HostRef),
    RemoveTick(HostRef),
    ScheduleLed {
        token: u32,
        led: HostRef,
        milliseconds: f64,
        call: HostRef,
    },
    CaptureLoopCancel,
    Timing(u8),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    None,
    Number(f64),
    Boolean(bool),
    Reference(HostRef),
    Null,
    Undefined,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Void,
    Number(f64),
    Boolean(bool),
    Reference(HostRef),
    Null,
    Undefined,
    State(ClickState),
    Timing {
        cancel: HostRef,
        lookahead: f64,
        lead: f64,
        interval: f64,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Reply,
    Disposed,
    TimerExhausted,
}
pub trait Host {
    type Error;
    fn apply(&mut self, effect: Effect) -> Result<Reply, Self::Error>;
}
#[derive(Debug)]
pub enum RunError<E> {
    Model(Error),
    Host(E),
}
#[derive(Default)]
struct State {
    taps: Vec<f64>,
    /// Which run of taps those are, counted as runs begin.
    tap_run: u64,
    timers: BTreeSet<u32>,
    next_timer: u32,
    disposed: bool,
}
#[derive(Clone, Default)]
pub struct Controller {
    state: Rc<RefCell<State>>,
}
impl Controller {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn operation(&self, command: Command) -> Operation {
        Operation {
            state: self.state.clone(),
            frames: vec![Frame::new(command)],
            result: Outcome::Void,
            returns_value: matches!(
                command,
                Command::Meter
                    | Command::TracksRunning
                    | Command::Beat
                    | Command::State
                    | Command::LoopTiming
                    | Command::CountIn
            ),
        }
    }
    pub fn run<H: Host>(
        &self,
        command: Command,
        host: &mut H,
    ) -> Result<Outcome, RunError<H::Error>> {
        let mut operation = self.operation(command);
        let mut reply = Reply::None;
        while let Some(effect) = operation.advance(reply).map_err(RunError::Model)? {
            reply = host.apply(effect).map_err(RunError::Host)?;
        }
        Ok(operation.result())
    }
    pub fn tap_times(&self) -> Vec<f64> {
        self.state.borrow().taps.clone()
    }
    /// The run of taps the tempo was last set by (one undo step). A run's
    /// first tap sets nothing.
    pub fn tap_run(&self) -> u64 {
        self.state.borrow().tap_run
    }
    pub fn pending_timers(&self) -> Vec<u32> {
        self.state.borrow().timers.iter().copied().collect()
    }
    /// The platform clears returned timers and retires its metronome. In-flight
    /// operations and retained timer callbacks become inert before host cleanup.
    pub fn dispose(&self) -> Vec<u32> {
        let mut state = self.state.borrow_mut();
        state.disposed = true;
        state.taps.clear();
        std::mem::take(&mut state.timers).into_iter().collect()
    }
}
#[derive(Clone, Copy)]
struct Frame {
    command: Command,
    pc: u8,
    refs: [HostRef; 4],
    numbers: [f64; 4],
    flags: [bool; 2],
}
impl Frame {
    fn new(command: Command) -> Self {
        Self {
            command,
            pc: 0,
            refs: [HostRef(0); 4],
            numbers: [0.0; 4],
            flags: [false; 2],
        }
    }
}
pub struct Operation {
    state: Rc<RefCell<State>>,
    frames: Vec<Frame>,
    result: Outcome,
    returns_value: bool,
}
fn reference(reply: Reply) -> Result<HostRef, Error> {
    if let Reply::Reference(v) = reply {
        Ok(v)
    } else {
        Err(Error::Reply)
    }
}
fn number(reply: Reply) -> Result<f64, Error> {
    if let Reply::Number(v) = reply {
        Ok(v)
    } else {
        Err(Error::Reply)
    }
}
fn boolean(reply: Reply) -> Result<bool, Error> {
    if let Reply::Boolean(v) = reply {
        Ok(v)
    } else {
        Err(Error::Reply)
    }
}
fn round(value: f64) -> f64 {
    if (-0.5..0.0).contains(&value) {
        -0.0
    } else if !value.is_finite() || value.abs() >= 4_503_599_627_370_496.0 {
        value
    } else {
        let floor = value.floor();
        if value - floor < 0.5 {
            floor
        } else {
            floor + 1.0
        }
    }
}
fn maximum_zero(value: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else {
        value
    }
}
fn pass(reply: Reply) -> Result<Outcome, Error> {
    Ok(match reply {
        Reply::Number(v) => Outcome::Number(v),
        Reply::Boolean(v) => Outcome::Boolean(v),
        Reply::Reference(v) => Outcome::Reference(v),
        Reply::Null => Outcome::Null,
        Reply::Undefined => Outcome::Undefined,
        Reply::None => return Err(Error::Reply),
    })
}
impl Operation {
    pub fn result(&self) -> Outcome {
        self.result
    }
    fn effect(&mut self, mut frame: Frame, next: u8, effect: Effect) -> Option<Effect> {
        frame.pc = next;
        self.frames.push(frame);
        Some(effect)
    }
    fn child(&mut self, mut frame: Frame, next: u8, command: Command) {
        frame.pc = next;
        self.frames.push(frame);
        self.frames.push(Frame::new(command));
    }
    fn child_bool(&self) -> Result<bool, Error> {
        if let Outcome::Boolean(v) = self.result {
            Ok(v)
        } else {
            Err(Error::Reply)
        }
    }
    pub fn advance(&mut self, mut reply: Reply) -> Result<Option<Effect>, Error> {
        if self.state.borrow().disposed {
            return Err(Error::Disposed);
        }
        while let Some(mut f) = self.frames.pop() {
            use Command::*;
            let read = |object, field| Effect::Read { object, field };
            match (f.command, f.pc) {
                (Meter, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::TransportGrid))),
                (Meter, 1) => {
                    let grid = reference(reply)?;
                    if grid.0 == 0 {
                        self.result = Outcome::Number(4.0);
                    } else {
                        return Ok(self.effect(f, 2, read(grid, Field::GridMeter)));
                    }
                }
                (Meter, 2) => {
                    let meter = number(reply)?;
                    self.result = Outcome::Number(if meter == 0.0 || meter.is_nan() {
                        4.0
                    } else {
                        meter
                    });
                }
                (TracksRunning, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Looper))),
                (TracksRunning, 1) => {
                    let looper = reference(reply)?;
                    if looper.0 == 0 {
                        self.result = Outcome::Boolean(false);
                    } else {
                        return Ok(self.effect(f, 2, read(looper, Field::LoopBeat)));
                    }
                }
                (TracksRunning, 2) => {
                    self.result = Outcome::Boolean(!matches!(reply, Reply::Null | Reply::Undefined))
                }
                (Tick { .. }, 0) => return Ok(self.effect(f, 1, Effect::Find(Element::Led))),
                (Tick { .. }, 1) => {
                    f.refs[0] = reference(reply)?;
                    if f.refs[0].0 != 0 {
                        return Ok(self.effect(f, 2, Effect::Get(Object::Settings)));
                    }
                }
                (Tick { .. }, 2) => {
                    return Ok(self.effect(f, 3, read(reference(reply)?, Field::Enabled)))
                }
                (Tick { .. }, 3) => {
                    if boolean(reply)? {
                        return Ok(self.effect(f, 4, Effect::AddTick(f.refs[0])));
                    }
                }
                (Tick { .. }, 4) => {
                    return Ok(self.effect(f, 5, Effect::Capture(Method::SetTimer)))
                }
                (Tick { tick }, 5) => {
                    f.refs[1] = reference(reply)?;
                    return Ok(self.effect(f, 6, read(tick, Field::TickAccent)));
                }
                (Tick { .. }, 6) => {
                    let accent = boolean(reply)?;
                    let token = {
                        let mut state = self.state.borrow_mut();
                        state.next_timer = state
                            .next_timer
                            .checked_add(1)
                            .ok_or(Error::TimerExhausted)?;
                        let token = state.next_timer;
                        state.timers.insert(token);
                        token
                    };
                    return Ok(self.effect(
                        f,
                        7,
                        Effect::ScheduleLed {
                            token,
                            led: f.refs[0],
                            milliseconds: if accent { 110.0 } else { 60.0 },
                            call: f.refs[1],
                        },
                    ));
                }
                (Tick { .. }, 7) => {}
                (LedElapsed { token, led }, 0) => {
                    self.state.borrow_mut().timers.remove(&token);
                    return Ok(self.effect(f, 1, Effect::RemoveTick(led)));
                }
                (LedElapsed { .. }, 1) => {}
                (LoopClick { when, beat, .. }, 0) => {
                    return Ok(self.effect(f, 1, Effect::LoopBeat { when, beat }))
                }
                (LoopClick { .. }, 1) => {
                    return Ok(self.effect(f, 2, Effect::Get(Object::Settings)))
                }
                (LoopClick { .. }, 2) => {
                    return Ok(self.effect(f, 3, read(reference(reply)?, Field::Enabled)))
                }
                (LoopClick { count, .. }, 3) => {
                    if boolean(reply)? || count {
                        return Ok(self.effect(f, 4, Effect::Get(Object::Context)));
                    }
                }
                (LoopClick { .. }, 4) => {
                    if reference(reply)?.0 != 0 {
                        return Ok(self.effect(f, 5, Effect::MetroRead(MetroField::Free)));
                    }
                }
                (LoopClick { when, accent, .. }, 5) => {
                    if boolean(reply)? {
                        return Ok(self.effect(f, 6, Effect::MetroStop));
                    } else {
                        return Ok(self.effect(f, 7, Effect::MetroAt { when, accent }));
                    }
                }
                (LoopClick { when, accent, .. }, 6) => {
                    return Ok(self.effect(f, 7, Effect::MetroAt { when, accent }))
                }
                (LoopClick { .. }, 7) => {}
                (Beat, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Context))),
                (Beat, 1) => {
                    f.refs[0] = reference(reply)?;
                    return Ok(self.effect(f, 2, Effect::Get(Object::Settings)));
                }
                (Beat, 2) => return Ok(self.effect(f, 3, read(reference(reply)?, Field::Enabled))),
                (Beat, 3) => {
                    if !boolean(reply)? || f.refs[0].0 == 0 {
                        self.result = Outcome::Null;
                    } else {
                        self.child(f, 4, TracksRunning);
                    }
                }
                (Beat, 4) => {
                    if self.child_bool()? {
                        return Ok(self.effect(f, 5, Effect::Get(Object::Looper)));
                    } else {
                        return Ok(self.effect(f, 7, Effect::MetroRead(MetroField::Running)));
                    }
                }
                (Beat, 5) => {
                    return Ok(self.effect(f, 6, read(reference(reply)?, Field::LoopBeat)))
                }
                (Beat, 6) => self.result = pass(reply)?,
                (Beat, 7) => {
                    if boolean(reply)? {
                        return Ok(self.effect(f, 8, Effect::MetroRead(MetroField::Beat)));
                    } else {
                        self.result = Outcome::Null;
                    }
                }
                (Beat, 8) => {
                    f.numbers[0] = number(reply)?;
                    return Ok(self.effect(f, 9, Effect::MetroRead(MetroField::Next)));
                }
                (Beat, 9) => {
                    f.numbers[1] = number(reply)?;
                    return Ok(self.effect(f, 10, read(f.refs[0], Field::CurrentTime)));
                }
                (Beat, 10) => {
                    f.numbers[2] = number(reply)?;
                    return Ok(self.effect(f, 11, Effect::Capture(Method::ClampTempo)));
                }
                (Beat, 11) => {
                    f.refs[1] = reference(reply)?;
                    return Ok(self.effect(f, 12, Effect::Get(Object::Settings)));
                }
                (Beat, 12) => return Ok(self.effect(f, 13, read(reference(reply)?, Field::Bpm))),
                (Beat, 13) => {
                    return Ok(self.effect(
                        f,
                        14,
                        Effect::Invoke {
                            call: f.refs[1],
                            args: Invocation::Number(number(reply)?),
                        },
                    ))
                }
                (Beat, 14) => {
                    self.result = Outcome::Number(maximum_zero(
                        f.numbers[0] - (f.numbers[1] - f.numbers[2]) * number(reply)? / 60.0,
                    ))
                }
                (State, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (State, 1) => {
                    return Ok(self.effect(f, 2, read(reference(reply)?, Field::Enabled)))
                }
                (State, 2) => {
                    if boolean(reply)? {
                        self.child(f, 3, TracksRunning);
                    } else {
                        self.result = Outcome::State(ClickState::Off);
                    }
                }
                (State, 3) => {
                    if self.child_bool()? {
                        self.result = Outcome::State(ClickState::Sounding);
                    } else {
                        return Ok(self.effect(f, 4, Effect::MetroRead(MetroField::Running)));
                    }
                }
                (State, 4) => {
                    self.result = Outcome::State(if boolean(reply)? {
                        ClickState::Sounding
                    } else {
                        ClickState::Armed
                    })
                }
                (Start, 0) => return Ok(self.effect(f, 1, Effect::MetroStart { free: false })),
                (Stop, 0) => return Ok(self.effect(f, 1, Effect::MetroStop)),
                (Start | Stop, 1) => {}
                (Sync, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (Sync, 1) => return Ok(self.effect(f, 2, read(reference(reply)?, Field::Enabled))),
                (Sync, 2) => {
                    f.flags[0] = boolean(reply)?;
                    return Ok(self.effect(f, 3, Effect::PublishEnabled(f.flags[0])));
                }
                (Sync, 3) => return Ok(self.effect(f, 4, Effect::Find(Element::Toggle))),
                (Sync, 4 | 8) => {
                    f.refs[0] = reference(reply)?;
                    let next = if f.pc == 4 { 5 } else { 9 };
                    if f.refs[0].0 != 0 {
                        return Ok(self.effect(
                            f,
                            next,
                            Effect::Toggle {
                                button: f.refs[0],
                                on: f.flags[0],
                            },
                        ));
                    } else if f.pc == 4 {
                        return Ok(self.effect(f, 8, Effect::Find(Element::Rail)));
                    }
                }
                (Sync, 5 | 9) => {
                    return Ok(self.effect(
                        f,
                        f.pc + 1,
                        Effect::Pressed {
                            button: f.refs[0],
                            on: f.flags[0],
                        },
                    ))
                }
                (Sync, 6) => return Ok(self.effect(f, 8, Effect::Find(Element::Rail))),
                (Sync, 10) => {}
                (Set(_), 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (Set(on), 1) => {
                    return Ok(self.effect(
                        f,
                        2,
                        Effect::SetEnabled {
                            settings: reference(reply)?,
                            on,
                        },
                    ))
                }
                (Set(_), 2) => return Ok(self.effect(f, 3, Effect::Save)),
                (Set(on), 3) => {
                    if on {
                        return Ok(self.effect(f, 4, Effect::EnsureAudio));
                    } else {
                        return Ok(self.effect(f, 5, Effect::MetroQuiet));
                    }
                }
                (Set(_), 4) => return Ok(self.effect(f, 5, Effect::MetroStart { free: false })),
                (Set(_), 5) => self.child(f, 6, Sync),
                (Set(_), 6) => {}
                (Tap, 0) => self.child(f, 1, State),
                (Tap, 1) => {
                    if self.result == Outcome::State(ClickState::Sounding) {
                        self.child(f, 7, Set(false));
                    } else {
                        return Ok(self.effect(f, 2, Effect::Get(Object::Settings)));
                    }
                }
                (Tap, 2) => {
                    return Ok(self.effect(
                        f,
                        3,
                        Effect::SetEnabled {
                            settings: reference(reply)?,
                            on: true,
                        },
                    ))
                }
                (Tap, 3) => return Ok(self.effect(f, 4, Effect::Save)),
                (Tap, 4) => return Ok(self.effect(f, 5, Effect::EnsureAudio)),
                (Tap, 5) => self.child(f, 6, TracksRunning),
                (Tap, 6) => {
                    if !self.child_bool()? {
                        return Ok(self.effect(f, 8, Effect::MetroStart { free: true }));
                    } else {
                        self.child(f, 7, Sync);
                    }
                }
                (Tap, 8) => self.child(f, 7, Sync),
                (Tap, 7) => {}
                (ShowTempo, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (ShowTempo, 1) => {
                    f.refs[1] = reference(reply)?;
                    return Ok(self.effect(f, 5, Effect::Find(Element::BpmNumber)));
                }
                (ShowTempo, 5) => {
                    f.refs[2] = reference(reply)?;
                    if f.refs[2].0 != 0 {
                        return Ok(self.effect(f, 6, read(f.refs[1], Field::Bpm)));
                    } else {
                        return Ok(self.effect(f, 8, Effect::Find(Element::BpmDisplay)));
                    }
                }
                (ShowTempo, 6) => {
                    return Ok(self.effect(
                        f,
                        7,
                        Effect::Text {
                            element: f.refs[2],
                            value: round(number(reply)?),
                        },
                    ))
                }
                (ShowTempo, 7) => return Ok(self.effect(f, 8, Effect::Find(Element::BpmDisplay))),
                (ShowTempo, 8) => {
                    let display = reference(reply)?;
                    if display.0 != 0 {
                        return Ok(self.effect(
                            f,
                            9,
                            Effect::Capture(Method::DisplayValue(display)),
                        ));
                    } else {
                        return Ok(self.effect(f, 12, Effect::Capture(Method::ShowBpm)));
                    }
                }
                (ShowTempo, 9) => {
                    f.refs[2] = reference(reply)?;
                    return Ok(self.effect(f, 10, read(f.refs[1], Field::Bpm)));
                }
                (ShowTempo, 10) => {
                    return Ok(self.effect(
                        f,
                        11,
                        Effect::Invoke {
                            call: f.refs[2],
                            args: Invocation::Display(round(number(reply)?)),
                        },
                    ))
                }
                (ShowTempo, 11) => return Ok(self.effect(f, 12, Effect::Capture(Method::ShowBpm))),
                (ShowTempo, 12) => {
                    f.refs[2] = reference(reply)?;
                    return Ok(self.effect(f, 13, read(f.refs[1], Field::Bpm)));
                }
                (ShowTempo, 13) => {
                    return Ok(self.effect(
                        f,
                        14,
                        Effect::Invoke {
                            call: f.refs[2],
                            args: Invocation::Number(round(number(reply)?)),
                        },
                    ))
                }
                (ShowTempo, 14) => return Ok(self.effect(f, 15, Effect::Find(Element::Toggle))),
                (ShowTempo, 15) => {
                    let toggle = reference(reply)?;
                    if toggle.0 != 0 {
                        return Ok(self.effect(f, 16, Effect::Capture(Method::BeatStyle(toggle))));
                    }
                }
                (ShowTempo, 16) => {
                    f.refs[2] = reference(reply)?;
                    return Ok(self.effect(f, 17, Effect::Capture(Method::ClampTempo)));
                }
                (ShowTempo, 17) => {
                    f.refs[3] = reference(reply)?;
                    return Ok(self.effect(f, 18, read(f.refs[1], Field::Bpm)));
                }
                (ShowTempo, 18) => {
                    return Ok(self.effect(
                        f,
                        19,
                        Effect::Invoke {
                            call: f.refs[3],
                            args: Invocation::Number(number(reply)?),
                        },
                    ))
                }
                (ShowTempo, 19) => {
                    return Ok(self.effect(
                        f,
                        20,
                        Effect::Invoke {
                            call: f.refs[2],
                            args: Invocation::Seconds(60.0 / number(reply)?),
                        },
                    ))
                }
                (ShowTempo, 20) => {}
                (TapTempo, 0) => return Ok(self.effect(f, 1, Effect::Now)),
                (TapTempo, 1) => {
                    let time = number(reply)?;
                    let average = {
                        let mut state = self.state.borrow_mut();
                        if state
                            .taps
                            .last()
                            .is_some_and(|last| time - *last > TAP_RESET_MS)
                        {
                            state.taps.clear();
                        }
                        if state.taps.is_empty() {
                            state.tap_run += 1;
                        }
                        state.taps.push(time);
                        if state.taps.len() > 5 {
                            state.taps.remove(0);
                        }
                        if state.taps.len() < 2 {
                            None
                        } else {
                            let mut sum = 0.0;
                            for pair in state.taps.windows(2) {
                                sum += pair[1] - pair[0];
                            }
                            Some(sum / (state.taps.len() - 1) as f64)
                        }
                    };
                    if let Some(average) = average {
                        f.numbers[0] = round(60000.0 / average);
                        return Ok(self.effect(f, 2, Effect::Get(Object::Settings)));
                    }
                }
                (TapTempo, 2) => {
                    f.refs[0] = reference(reply)?;
                    return Ok(self.effect(f, 3, Effect::Capture(Method::ClampTempo)));
                }
                (TapTempo, 3) => {
                    return Ok(self.effect(
                        f,
                        4,
                        Effect::Invoke {
                            call: reference(reply)?,
                            args: Invocation::Number(f.numbers[0]),
                        },
                    ))
                }
                (TapTempo, 4) => {
                    return Ok(self.effect(
                        f,
                        5,
                        Effect::SetBpm {
                            settings: f.refs[0],
                            bpm: number(reply)?,
                        },
                    ))
                }
                (TapTempo, 5) => return Ok(self.effect(f, 6, Effect::Save)),
                (TapTempo, 6) => self.child(f, 7, ShowTempo),
                (TapTempo, 7) => {}
                (SetTempo(_), 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (SetTempo(_), 1) => {
                    f.refs[0] = reference(reply)?;
                    return Ok(self.effect(f, 2, Effect::Capture(Method::ClampTempo)));
                }
                (SetTempo(bpm), 2) => {
                    return Ok(self.effect(
                        f,
                        3,
                        Effect::Invoke {
                            call: reference(reply)?,
                            args: Invocation::Number(bpm),
                        },
                    ))
                }
                (SetTempo(_), 3) => {
                    return Ok(self.effect(
                        f,
                        4,
                        Effect::SetBpm {
                            settings: f.refs[0],
                            bpm: number(reply)?,
                        },
                    ))
                }
                (SetTempo(_), 4) => return Ok(self.effect(f, 5, Effect::Save)),
                (SetTempo(_), 5) => self.child(f, 6, ShowTempo),
                (SetTempo(_), 6) => {}
                (Started, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (Started, 1) => {
                    return Ok(self.effect(f, 2, read(reference(reply)?, Field::Enabled)))
                }
                (Started, 2) => {
                    if boolean(reply)? {
                        return Ok(self.effect(f, 3, Effect::MetroStart { free: false }));
                    }
                }
                (Started, 3) => {}
                (LoopTiming, 0) => return Ok(self.effect(f, 1, Effect::CaptureLoopCancel)),
                (LoopTiming, 1) => {
                    f.refs[0] = reference(reply)?;
                    return Ok(self.effect(f, 2, Effect::Timing(0)));
                }
                (LoopTiming, 2) => {
                    f.numbers[0] = number(reply)?;
                    return Ok(self.effect(f, 3, Effect::Timing(1)));
                }
                (LoopTiming, 3) => {
                    f.numbers[1] = number(reply)?;
                    return Ok(self.effect(f, 4, Effect::Timing(2)));
                }
                (LoopTiming, 4) => {
                    self.result = Outcome::Timing {
                        cancel: f.refs[0],
                        lookahead: f.numbers[0],
                        lead: f.numbers[1],
                        interval: number(reply)?,
                    }
                }
                (CountIn, 0) => return Ok(self.effect(f, 1, Effect::Get(Object::Settings))),
                (CountIn, 1) => {
                    return Ok(self.effect(f, 2, read(reference(reply)?, Field::CountIn)))
                }
                (CountIn, 2) => self.result = pass(reply)?,
                _ => return Err(Error::Reply),
            }
            reply = Reply::None;
        }
        if !self.returns_value {
            self.result = Outcome::Void;
        }
        Ok(None)
    }
}

// Scalar encoding is confined to this boundary; native hosts use the enums.
struct Bridge {
    owner: u32,
    operation: Operation,
    effect: Option<Effect>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    controllers: BTreeMap<u32, Controller>,
    operations: BTreeMap<u32, Bridge>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        if let Some(id) = self.next.checked_add(1) {
            self.next = id;
            id
        } else {
            0
        }
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_click_controller_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_click_controller_reset_ms() -> f64 {
    TAP_RESET_MS
}
#[no_mangle]
pub extern "C" fn note_click_controller_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.controllers.insert(id, Controller::new());
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_click_controller_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(model) = r.controllers.remove(&id) {
            model.dispose();
        }
        r.operations.retain(|_, op| op.owner != id);
    });
}
#[no_mangle]
pub extern "C" fn note_click_controller_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.controllers.len() as u32
        } else {
            r.operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_click_controller_operation(
    owner: u32,
    code: u32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
) -> u32 {
    let command = match code {
        0 => Command::Meter,
        1 => Command::TracksRunning,
        2 => Command::Tick {
            tick: HostRef(a as u32),
        },
        3 => Command::LoopClick {
            when: a,
            accent: b != 0.0,
            beat: c,
            count: d != 0.0,
        },
        4 => Command::Beat,
        5 => Command::State,
        6 => Command::Start,
        7 => Command::Stop,
        8 => Command::Sync,
        9 => Command::Set(a != 0.0),
        10 => Command::Tap,
        11 => Command::ShowTempo,
        12 => Command::TapTempo,
        13 => Command::SetTempo(a),
        // 14 (the accompaniment's grid) is retired.
        15 => Command::Started,
        16 => Command::LoopTiming,
        17 => Command::CountIn,
        18 => Command::LedElapsed {
            token: a as u32,
            led: HostRef(b as u32),
        },
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(model) = r.controllers.get(&owner).cloned() else {
            return 0;
        };
        let id = r.id();
        if id != 0 {
            r.operations.insert(
                id,
                Bridge {
                    owner,
                    operation: model.operation(command),
                    effect: None,
                },
            );
        }
        id
    })
}
fn encode(effect: Effect) -> (u32, [f64; 4]) {
    let r = |value: HostRef| f64::from(value.0);
    let b = |value: bool| f64::from(u8::from(value));
    match effect {
        Effect::Get(object) => (1, [object as u8 as f64, 0.0, 0.0, 0.0]),
        Effect::Read { object, field } => (2, [r(object), field as u8 as f64, 0.0, 0.0]),
        Effect::SetEnabled { settings, on } => (3, [r(settings), b(on), 0.0, 0.0]),
        Effect::SetBpm { settings, bpm } => (4, [r(settings), bpm, 0.0, 0.0]),
        Effect::Save => (5, [0.0; 4]),
        Effect::EnsureAudio => (6, [0.0; 4]),
        Effect::MetroStart { free } => (7, [b(free), 0.0, 0.0, 0.0]),
        Effect::MetroStop => (8, [0.0; 4]),
        Effect::MetroQuiet => (9, [0.0; 4]),
        Effect::MetroRead(field) => (10, [field as u8 as f64, 0.0, 0.0, 0.0]),
        Effect::MetroAt { when, accent } => (11, [when, b(accent), 0.0, 0.0]),
        Effect::LoopBeat { when, beat } => (12, [when, beat, 0.0, 0.0]),
        Effect::PublishEnabled(on) => (13, [b(on), 0.0, 0.0, 0.0]),
        Effect::Find(element) => (14, [element as u8 as f64, 0.0, 0.0, 0.0]),
        Effect::Toggle { button, on } => (15, [r(button), b(on), 0.0, 0.0]),
        Effect::Pressed { button, on } => (16, [r(button), b(on), 0.0, 0.0]),
        Effect::Text { element, value } => (17, [r(element), value, 0.0, 0.0]),
        Effect::Capture(method) => {
            let (kind, object) = match method {
                Method::ClampTempo => (0, HostRef(0)),
                Method::ShowBpm => (1, HostRef(0)),
                Method::DisplayValue(v) => (2, v),
                Method::BeatStyle(v) => (3, v),
                Method::SetTimer => (4, HostRef(0)),
            };
            (18, [kind as f64, r(object), 0.0, 0.0])
        }
        Effect::Invoke { call, args } => {
            let (kind, value) = match args {
                Invocation::Number(v) => (0, v),
                Invocation::Display(v) => (1, v),
                Invocation::Seconds(v) => (2, v),
            };
            (19, [r(call), kind as f64, value, 0.0])
        }
        Effect::Now => (20, [0.0; 4]),
        Effect::AddTick(led) => (21, [r(led), 0.0, 0.0, 0.0]),
        Effect::RemoveTick(led) => (22, [r(led), 0.0, 0.0, 0.0]),
        Effect::ScheduleLed {
            token,
            led,
            milliseconds,
            call,
        } => (23, [f64::from(token), r(led), milliseconds, r(call)]),
        Effect::CaptureLoopCancel => (24, [0.0; 4]),
        Effect::Timing(field) => (25, [f64::from(field), 0.0, 0.0, 0.0]),
    }
}
#[no_mangle]
pub extern "C" fn note_click_controller_advance(id: u32, kind: u32, value: f64) -> u32 {
    let reply = match kind {
        0 => Reply::None,
        1 => Reply::Number(value),
        2 => Reply::Boolean(value != 0.0),
        3 => Reply::Reference(HostRef(value as u32)),
        4 => Reply::Null,
        5 => Reply::Undefined,
        _ => return 99,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return 99;
        };
        match op.operation.advance(reply) {
            Ok(effect) => {
                op.effect = effect;
                effect.map_or(0, |e| encode(e).0)
            }
            Err(_) => 99,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_click_controller_value(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|op| op.effect)
            .and_then(|e| encode(e).1.get(field as usize).copied())
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_click_controller_result(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(op) = r.operations.get(&id) else {
            return f64::NAN;
        };
        let values = match op.operation.result() {
            Outcome::Void => [0.0, 0.0, 0.0, 0.0, 0.0],
            Outcome::Number(v) => [1.0, v, 0.0, 0.0, 0.0],
            Outcome::Boolean(v) => [2.0, f64::from(u8::from(v)), 0.0, 0.0, 0.0],
            Outcome::Reference(v) => [3.0, f64::from(v.0), 0.0, 0.0, 0.0],
            Outcome::Null => [4.0, 0.0, 0.0, 0.0, 0.0],
            Outcome::Undefined => [5.0, 0.0, 0.0, 0.0, 0.0],
            Outcome::State(state) => [6.0, state as u8 as f64, 0.0, 0.0, 0.0],
            Outcome::Timing {
                cancel,
                lookahead,
                lead,
                interval,
            } => [7.0, f64::from(cancel.0), lookahead, lead, interval],
        };
        values.get(field as usize).copied().unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_click_controller_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    struct NativeHost {
        enabled: bool,
        bpm: f64,
        time: f64,
        beat: Option<f64>,
        grid: Option<(f64, f64, f64)>,
        free: bool,
        running: bool,
        cursor_beat: f64,
        next: f64,
        led: bool,
        accent: bool,
        fail_stop: bool,
        effects: Vec<Effect>,
        timers: Vec<(u32, f64)>,
    }
    impl Default for NativeHost {
        fn default() -> Self {
            Self {
                enabled: false,
                bpm: 100.0,
                time: 0.0,
                beat: None,
                grid: None,
                free: false,
                running: false,
                cursor_beat: 0.0,
                next: 0.0,
                led: false,
                accent: false,
                fail_stop: false,
                effects: Vec::new(),
                timers: Vec::new(),
            }
        }
    }
    impl Host for NativeHost {
        type Error = &'static str;
        fn apply(&mut self, effect: Effect) -> Result<Reply, Self::Error> {
            self.effects.push(effect);
            Ok(match effect {
                Effect::Get(object) => Reply::Reference(HostRef(match object {
                    Object::Settings => 1,
                    Object::Context => 2,
                    Object::Looper => 3,
                    Object::TransportGrid => {
                        if self.grid.is_some() {
                            4
                        } else {
                            0
                        }
                    }
                })),
                Effect::Read { field, .. } => match field {
                    Field::Enabled => Reply::Boolean(self.enabled),
                    Field::Bpm => Reply::Number(self.bpm),
                    Field::CountIn => Reply::Number(1.0),
                    Field::CurrentTime => Reply::Number(self.time),
                    Field::LoopBeat => self.beat.map_or(Reply::Null, Reply::Number),
                    Field::GridMeter => Reply::Number(self.grid.unwrap().2),
                    Field::TickAccent => Reply::Boolean(self.accent),
                },
                Effect::SetEnabled { on, .. } => {
                    self.enabled = on;
                    Reply::None
                }
                Effect::SetBpm { bpm, .. } => {
                    self.bpm = bpm;
                    Reply::None
                }
                Effect::MetroRead(field) => match field {
                    MetroField::Free => Reply::Boolean(self.free),
                    MetroField::Running => Reply::Boolean(self.running),
                    MetroField::Beat => Reply::Number(self.cursor_beat),
                    MetroField::Next => Reply::Number(self.next),
                },
                Effect::MetroStart { free } => {
                    self.running = true;
                    self.free = free;
                    Reply::None
                }
                Effect::MetroStop => {
                    if self.fail_stop {
                        return Err("stop failed");
                    }
                    self.running = false;
                    self.free = false;
                    Reply::None
                }
                Effect::MetroQuiet => {
                    self.running = false;
                    self.free = false;
                    Reply::None
                }
                Effect::Find(Element::Led) if self.led => Reply::Reference(HostRef(10)),
                Effect::Find(_) => Reply::Reference(HostRef(0)),
                Effect::Capture(method) => Reply::Reference(HostRef(match method {
                    Method::ClampTempo => 20,
                    Method::ShowBpm => 21,
                    Method::DisplayValue(_) => 22,
                    Method::BeatStyle(_) => 23,
                    Method::SetTimer => 24,
                })),
                Effect::Invoke {
                    call: HostRef(20),
                    args: Invocation::Number(value),
                } => Reply::Number(crate::transport::clamp_tempo(value)),
                Effect::Now => Reply::Number(self.time),
                Effect::ScheduleLed {
                    token,
                    milliseconds,
                    ..
                } => {
                    self.timers.push((token, milliseconds));
                    Reply::None
                }
                Effect::CaptureLoopCancel => Reply::Reference(HostRef(30)),
                Effect::Timing(field) => Reply::Number([0.1, 0.012, 25.0][field as usize]),
                _ => Reply::None,
            })
        }
    }
    #[test]
    fn native_state_handoff_beat_and_loop_timing_share_one_controller() {
        let model = Controller::new();
        let mut host = NativeHost::default();
        assert_eq!(
            model.run(Command::State, &mut host).unwrap(),
            Outcome::State(ClickState::Off)
        );
        assert_eq!(model.run(Command::Tap, &mut host).unwrap(), Outcome::Void);
        assert!(host.enabled && host.free && host.running);
        host.cursor_beat = 3.0;
        host.next = 2.0;
        host.time = 1.7;
        assert_eq!(
            model.run(Command::Beat, &mut host).unwrap(),
            Outcome::Number(3.0 - (2.0 - 1.7) * 100.0 / 60.0)
        );
        model
            .run(
                Command::LoopClick {
                    when: 1.8,
                    accent: true,
                    beat: 0.0,
                    count: false,
                },
                &mut host,
            )
            .unwrap();
        assert!(!host.free && !host.running);
        assert!(host.effects.ends_with(&[
            Effect::MetroStop,
            Effect::MetroAt {
                when: 1.8,
                accent: true
            }
        ]));
        assert_eq!(
            model.run(Command::State, &mut host).unwrap(),
            Outcome::State(ClickState::Armed)
        );
        host.beat = Some(-1.5);
        assert_eq!(
            model.run(Command::State, &mut host).unwrap(),
            Outcome::State(ClickState::Sounding)
        );
        assert_eq!(
            model.run(Command::Beat, &mut host).unwrap(),
            Outcome::Number(-1.5)
        );
        assert_eq!(
            model.run(Command::LoopTiming, &mut host).unwrap(),
            Outcome::Timing {
                cancel: HostRef(30),
                lookahead: 0.1,
                lead: 0.012,
                interval: 25.0
            }
        );
        model.run(Command::Tap, &mut host).unwrap();
        assert!(!host.enabled);
        assert_eq!(model.run(Command::Beat, &mut host).unwrap(), Outcome::Null);
    }
    #[test]
    fn native_tap_history_caps_at_five_and_resets_only_after_threshold() {
        let model = Controller::new();
        let mut host = NativeHost::default();
        for time in [0.0, 500.0, 1000.0, 1500.0, 2000.0, 2500.0] {
            host.time = time;
            model.run(Command::TapTempo, &mut host).unwrap();
        }
        assert_eq!(
            model.tap_times(),
            vec![500.0, 1000.0, 1500.0, 2000.0, 2500.0]
        );
        assert_eq!(host.bpm, 120.0);
        host.time = 5000.0;
        model.run(Command::TapTempo, &mut host).unwrap();
        assert_eq!(model.tap_times().len(), 5);
        host.time = 7500.001;
        model.run(Command::TapTempo, &mut host).unwrap();
        assert_eq!(model.tap_times(), vec![7500.001]);
        assert_eq!(round(f64::from_bits(0.5_f64.to_bits() - 1)), 0.0);
        assert_eq!(round(-0.5).to_bits(), (-0.0_f64).to_bits());
        assert_eq!(maximum_zero(-0.0).to_bits(), 0.0_f64.to_bits());
    }
    #[test]
    fn led_timer_durations_and_disposal_are_explicit_native_ownership() {
        let model = Controller::new();
        let mut host = NativeHost {
            enabled: true,
            led: true,
            ..NativeHost::default()
        };
        model
            .run(Command::Tick { tick: HostRef(40) }, &mut host)
            .unwrap();
        host.accent = true;
        model
            .run(Command::Tick { tick: HostRef(40) }, &mut host)
            .unwrap();
        assert_eq!(host.timers, vec![(1, 60.0), (2, 110.0)]);
        model
            .run(
                Command::LedElapsed {
                    token: 1,
                    led: HostRef(10),
                },
                &mut host,
            )
            .unwrap();
        assert_eq!(model.pending_timers(), vec![2]);
        let mut in_flight = model.operation(Command::Tap);
        assert!(in_flight.advance(Reply::None).unwrap().is_some());
        assert_eq!(model.dispose(), vec![2]);
        assert_eq!(in_flight.advance(Reply::None), Err(Error::Disposed));
        assert!(model.dispose().is_empty());
    }
}
