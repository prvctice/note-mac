//! Rhodes note ownership and ordered host effects. The original Web Audio
//! graph remains a host resource; this model owns guards, release/stop planning,
//! iteration and cleanup. No borrow survives a yielded effect or host callback.
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub ended: bool,
    pub released: bool,
    pub stopped: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Release,
    Stop,
    Bend,
    Volume,
    Clean,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Clock,
    CompareAt(f64),
    ReadAt,
    ReleaseSetting,
    CancelEnvelope(f64),
    ResolveEnvelopeSet,
    ReadEnvelope,
    SetEnvelope { value: f64, at: f64 },
    ExponentialEnvelope { value: f64, at: f64 },
    NodeCount,
    NodeAt(u32),
    CanBend(u32),
    ResolveBend(u32),
    BendValue,
    Bend { cents: f64, at: f64, tau: f64 },
    ResolveVolume,
    Volume { at: f64, tau: f64 },
    StopNode { source: u32, at: f64 },
    DisconnectNode(u32),
    Detach,
    Notify,
    Timer(f64),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Done,
    Number(f64),
    /// The heard release duration in seconds, answering
    /// [`Effect::ReleaseSetting`] directly: a host whose instrument
    /// definition maps its release setting itself (the desktop's compiled
    /// definitions). `Number` answers with the release setting, and the
    /// bundled Rhodes mapping applies (the website).
    Seconds(f64),
    Bool(bool),
    Count(u32),
    Resource(u32),
    Error,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Advance {
    Effect(Effect),
    Complete,
    Failed,
    InvalidReply,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Bend,
    Stop,
    Clean,
}
#[derive(Clone, Copy, Debug)]
struct Cursor {
    purpose: Purpose,
    index: u32,
    limit: u32,
}
#[derive(Clone, Copy, Debug)]
struct End {
    stop: bool,
    clock: f64,
    at: f64,
    duration: f64,
}
#[derive(Clone, Copy, Debug)]
enum Step {
    Begin,
    ReleaseClock,
    StopClock,
    AtCompared(f64),
    AtValue(f64),
    ReleaseSetting { clock: f64, at: f64 },
    Cancel(End),
    ResolveSet(End),
    Gain(End),
    Set(End, f64),
    Exponential(End),
    Count(Purpose),
    Next(Cursor),
    Node(Cursor),
    CanBend(Cursor, u32),
    ResolveBend(Cursor),
    BendValue(Cursor),
    BendClock(Cursor, f64),
    BendCall(Cursor),
    ResolveVolume,
    VolumeClock,
    VolumeCall,
    StopNode(Cursor),
    DisconnectNode(Cursor),
    Detach,
    Notify,
    Timer,
    Done,
}
/// A Rhodes voice's lifecycle. `Releasing` and `Stopping` are in flight:
/// entered when the command begins (so a repeated command is a no-op, as
/// before), committed to `Released` or `Stopped` once the command's envelope
/// is applied, and undone if a host effect fails before that. A failed
/// release therefore leaves the voice held, and a later release runs again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Held,
    Releasing,
    Released,
    Stopping,
    Stopped,
}
/// The phase an operation entered, and the one it came from.
#[derive(Clone, Copy, Debug)]
struct Flight {
    entered: Phase,
    from: Phase,
}
pub struct Operation {
    command: Command,
    step: Step,
    end: Option<End>,
    previous: Option<Effect>,
    flight: Option<Flight>,
}
impl Operation {
    pub fn new(command: Command) -> Self {
        Self {
            command,
            step: Step::Begin,
            end: None,
            previous: None,
            flight: None,
        }
    }
    pub fn command(&self) -> Command {
        self.command
    }
    fn emit(&mut self, next: Step, effect: Effect) -> Advance {
        self.step = next;
        self.previous = Some(effect);
        Advance::Effect(effect)
    }
}
#[derive(Clone, Debug)]
pub struct Control {
    start: f64,
    phase: Phase,
    /// Cleaned: the voice's resources are gone. Independent of the phase (a
    /// held voice can be cleaned).
    ended: bool,
}
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a > b {
        a
    } else {
        b
    }
}
fn min(a: f64, b: f64) -> f64 {
    -max(-a, -b)
}
impl Control {
    pub fn new(start: f64) -> Self {
        Self {
            start,
            phase: Phase::Held,
            ended: false,
        }
    }
    /// Derived from the phase: in flight counts as released (and stopping
    /// as stopped), as it did when the flags were set at a command's start.
    pub fn state(&self) -> State {
        State {
            ended: self.ended,
            released: self.phase != Phase::Held || self.ended,
            stopped: self.stopped(),
        }
    }
    fn stopped(&self) -> bool {
        matches!(self.phase, Phase::Stopping | Phase::Stopped)
    }
    fn terminal(flags: u32) -> Option<Self> {
        if flags & 4 == 0 {
            return None;
        }
        Some(Self {
            start: 0.0,
            phase: if flags & 8 != 0 {
                Phase::Stopped
            } else {
                Phase::Released
            },
            ended: true,
        })
    }
    fn enter(&mut self, op: &mut Operation, entered: Phase) {
        op.flight = Some(Flight {
            entered,
            from: self.phase,
        });
        self.phase = entered;
    }
    /// The operation's envelope is applied: its phase is settled.
    fn commit(&mut self, op: &mut Operation) {
        if let Some(flight) = op.flight.take() {
            if self.phase == flight.entered {
                self.phase = match flight.entered {
                    Phase::Releasing => Phase::Released,
                    Phase::Stopping => Phase::Stopped,
                    other => other,
                };
            }
        }
    }
    /// The operation failed before its envelope was applied: undo its phase
    /// unless a later operation has moved it on.
    fn undo(&mut self, op: &mut Operation) {
        if let Some(flight) = op.flight.take() {
            if self.phase == flight.entered {
                self.phase = flight.from;
            }
        }
    }
    /// Count the voice's nodes to stop them, once the envelope is applied.
    fn stop_nodes(&mut self, op: &mut Operation) -> Advance {
        self.commit(op);
        Self::count(op, Purpose::Stop)
    }
    fn begin_release(&self, op: &mut Operation, clock: f64, chosen: f64) -> Advance {
        op.emit(
            Step::ReleaseSetting {
                clock,
                at: max(chosen, self.start + 0.003),
            },
            Effect::ReleaseSetting,
        )
    }
    fn count(op: &mut Operation, purpose: Purpose) -> Advance {
        op.emit(Step::Count(purpose), Effect::NodeCount)
    }
    fn finish_nodes(op: &mut Operation, purpose: Purpose) -> Advance {
        match purpose {
            Purpose::Bend => {
                op.step = Step::Done;
                Advance::Complete
            }
            Purpose::Clean => op.emit(Step::Detach, Effect::Detach),
            Purpose::Stop => {
                let end = op.end.expect("end plan");
                op.emit(
                    Step::Timer,
                    Effect::Timer(if end.stop {
                        40.0
                    } else {
                        (end.at - end.clock + end.duration + 0.25) * 1000.0
                    }),
                )
            }
        }
    }
    /// The host could not carry out this operation's effect and abandons
    /// it: an in-flight release or stop goes back to where it came from.
    pub fn abort(&mut self, op: &mut Operation) {
        self.undo(op);
        op.step = Step::Done;
    }
    pub fn advance(&mut self, op: &mut Operation, reply: Reply) -> Advance {
        let result = self.step(op, reply);
        if matches!(result, Advance::Failed | Advance::InvalidReply) {
            self.undo(op);
        }
        result
    }
    fn step(&mut self, op: &mut Operation, mut reply: Reply) -> Advance {
        if reply == Reply::Error {
            match op.previous.take() {
                Some(Effect::StopNode { .. } | Effect::DisconnectNode(_) | Effect::Detach) => {
                    reply = Reply::Done
                }
                Some(
                    Effect::CancelEnvelope(_)
                    | Effect::ResolveEnvelopeSet
                    | Effect::ReadEnvelope
                    | Effect::SetEnvelope { .. }
                    | Effect::ExponentialEnvelope { .. },
                ) if op.end.is_some_and(|end| end.stop) => {
                    return self.stop_nodes(op);
                }
                _ => {
                    op.step = Step::Done;
                    return Advance::Failed;
                }
            }
        }
        op.previous = None;
        loop {
            match op.step {
                Step::Begin => match op.command {
                    Command::Release => {
                        if self.phase != Phase::Held || self.ended {
                            return Advance::Complete;
                        }
                        self.enter(op, Phase::Releasing);
                        return op.emit(Step::ReleaseClock, Effect::Clock);
                    }
                    Command::Stop => {
                        if self.stopped() || self.ended {
                            return Advance::Complete;
                        }
                        self.enter(op, Phase::Stopping);
                        return op.emit(Step::StopClock, Effect::Clock);
                    }
                    Command::Bend => {
                        if self.stopped() {
                            return Advance::Complete;
                        }
                        return Self::count(op, Purpose::Bend);
                    }
                    Command::Volume => return op.emit(Step::ResolveVolume, Effect::ResolveVolume),
                    Command::Clean => {
                        if self.ended {
                            return Advance::Complete;
                        }
                        self.ended = true;
                        return Self::count(op, Purpose::Clean);
                    }
                },
                Step::ReleaseClock => {
                    let Reply::Number(clock) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.emit(Step::AtCompared(clock), Effect::CompareAt(clock));
                }
                Step::AtCompared(clock) => {
                    let Reply::Bool(future) = reply else {
                        return Advance::InvalidReply;
                    };
                    return if future {
                        op.emit(Step::AtValue(clock), Effect::ReadAt)
                    } else {
                        self.begin_release(op, clock, clock)
                    };
                }
                Step::AtValue(clock) => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    return self.begin_release(op, clock, at);
                }
                Step::ReleaseSetting { clock, at } => {
                    let duration = match reply {
                        Reply::Number(value) => min(value, 1.2) * 0.55 + 0.06,
                        Reply::Seconds(seconds) => seconds,
                        _ => return Advance::InvalidReply,
                    };
                    let end = End {
                        stop: false,
                        clock,
                        at,
                        duration,
                    };
                    op.end = Some(end);
                    return op.emit(Step::Cancel(end), Effect::CancelEnvelope(at));
                }
                Step::StopClock => {
                    let Reply::Number(clock) = reply else {
                        return Advance::InvalidReply;
                    };
                    let end = End {
                        stop: true,
                        clock,
                        at: clock,
                        duration: 0.006,
                    };
                    op.end = Some(end);
                    return op.emit(Step::Cancel(end), Effect::CancelEnvelope(clock));
                }
                Step::Cancel(end) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return op.emit(Step::ResolveSet(end), Effect::ResolveEnvelopeSet);
                }
                Step::ResolveSet(end) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    if !end.stop && end.at > end.clock {
                        return op.emit(
                            Step::Set(end, 1.0),
                            Effect::SetEnvelope {
                                value: 1.0,
                                at: end.at,
                            },
                        );
                    }
                    return op.emit(Step::Gain(end), Effect::ReadEnvelope);
                }
                Step::Gain(end) => {
                    let Reply::Number(value) = reply else {
                        return Advance::InvalidReply;
                    };
                    let held = max(value, 0.0001);
                    return op.emit(
                        Step::Set(end, held),
                        Effect::SetEnvelope {
                            value: held,
                            at: end.at,
                        },
                    );
                }
                Step::Set(end, _held) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return op.emit(
                        Step::Exponential(end),
                        Effect::ExponentialEnvelope {
                            value: 0.0001,
                            at: end.at + end.duration,
                        },
                    );
                }
                Step::Exponential(_end) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return self.stop_nodes(op);
                }
                Step::Count(purpose) => {
                    let Reply::Count(limit) = reply else {
                        return Advance::InvalidReply;
                    };
                    op.step = Step::Next(Cursor {
                        purpose,
                        index: 0,
                        limit,
                    });
                }
                Step::Next(cursor) => {
                    if cursor.index >= cursor.limit {
                        return Self::finish_nodes(op, cursor.purpose);
                    }
                    return op.emit(Step::Node(cursor), Effect::NodeAt(cursor.index));
                }
                Step::Node(cursor) => {
                    let Reply::Resource(source) = reply else {
                        return Advance::InvalidReply;
                    };
                    if source == 0 {
                        op.step = Step::Next(Cursor {
                            index: cursor.index + 1,
                            ..cursor
                        });
                    } else {
                        return match cursor.purpose {
                            Purpose::Bend => {
                                op.emit(Step::CanBend(cursor, source), Effect::CanBend(source))
                            }
                            Purpose::Clean => op
                                .emit(Step::DisconnectNode(cursor), Effect::DisconnectNode(source)),
                            Purpose::Stop => {
                                let end = op.end.expect("end plan");
                                op.emit(
                                    Step::StopNode(cursor),
                                    Effect::StopNode {
                                        source,
                                        at: if end.stop {
                                            end.at + 0.008
                                        } else {
                                            end.at + end.duration + 0.1
                                        },
                                    },
                                )
                            }
                        };
                    }
                }
                Step::CanBend(cursor, source) => {
                    let Reply::Bool(can) = reply else {
                        return Advance::InvalidReply;
                    };
                    if can {
                        return op.emit(Step::ResolveBend(cursor), Effect::ResolveBend(source));
                    }
                    op.step = Step::Next(Cursor {
                        index: cursor.index + 1,
                        ..cursor
                    });
                }
                Step::ResolveBend(cursor) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return op.emit(Step::BendValue(cursor), Effect::BendValue);
                }
                Step::BendValue(cursor) => {
                    let Reply::Number(value) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.emit(
                        Step::BendClock(cursor, max(-2.0, min(2.0, value)) * 100.0),
                        Effect::Clock,
                    );
                }
                Step::BendClock(cursor, cents) => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.emit(
                        Step::BendCall(cursor),
                        Effect::Bend {
                            cents,
                            at,
                            tau: 0.025,
                        },
                    );
                }
                Step::BendCall(cursor) | Step::StopNode(cursor) | Step::DisconnectNode(cursor) => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    op.step = Step::Next(Cursor {
                        index: cursor.index + 1,
                        ..cursor
                    });
                }
                Step::ResolveVolume => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return op.emit(Step::VolumeClock, Effect::Clock);
                }
                Step::VolumeClock => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.emit(Step::VolumeCall, Effect::Volume { at, tau: 0.03 });
                }
                Step::VolumeCall => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    op.step = Step::Done;
                    return Advance::Complete;
                }
                Step::Detach => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    return op.emit(Step::Notify, Effect::Notify);
                }
                Step::Notify | Step::Timer => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    op.step = Step::Done;
                    return Advance::Complete;
                }
                Step::Done => return Advance::Complete,
            }
            reply = Reply::Done;
        }
    }
}

struct Pending {
    owner: u32,
    control: Rc<RefCell<Control>>,
    operation: Operation,
    result: Advance,
}
#[derive(Default)]
struct Registry {
    next: u32,
    controls: BTreeMap<u32, Rc<RefCell<Control>>>,
    operations: BTreeMap<u32, Pending>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next.checked_add(1).map_or(0, |id| {
            self.next = id;
            id
        })
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_rhodes_control_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_initial(start: f64, field: u32) -> f64 {
    match field {
        0 => 0.0001,
        1 => start,
        2 => 1.0,
        3 => start + 0.002,
        _ => f64::NAN,
    }
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_new(start: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        if id != 0 {
            r.controls
                .insert(id, Rc::new(RefCell::new(Control::new(start))));
        }
        id
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_state(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow().controls.get(&id).map_or(0, |c| {
            let s = c.borrow().state();
            1 | u32::from(s.released) << 1 | u32::from(s.ended) << 2 | u32::from(s.stopped) << 3
        })
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        if kind == 0 {
            r.borrow().controls.len() as u32
        } else {
            r.borrow().operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_retire(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if r.operations.values().any(|p| p.owner == id)
            || !r
                .controls
                .get(&id)
                .is_some_and(|c| c.borrow().state().ended)
        {
            return 0;
        }
        r.controls.remove(&id);
        1
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_free(id: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.controls.remove(&id);
        r.operations.retain(|_, p| p.owner != id);
    });
}
fn command(code: u32) -> Option<Command> {
    Some(match code {
        0 => Command::Release,
        1 => Command::Stop,
        2 => Command::Bend,
        3 => Command::Volume,
        4 => Command::Clean,
        _ => return None,
    })
}
fn pending(r: &mut Registry, owner: u32, control: Rc<RefCell<Control>>, code: u32) -> u32 {
    let Some(command) = command(code) else {
        return 0;
    };
    let id = r.id();
    if id != 0 {
        r.operations.insert(
            id,
            Pending {
                owner,
                control,
                operation: Operation::new(command),
                result: Advance::Complete,
            },
        );
    }
    id
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_operation(owner: u32, code: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(control) = r.controls.get(&owner).cloned() else {
            return 0;
        };
        pending(&mut r, owner, control, code)
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_terminal(flags: u32, code: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(control) = Control::terminal(flags) else {
            return 0;
        };
        pending(&mut r, 0, Rc::new(RefCell::new(control)), code)
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_advance(id: u32, kind: u32, value: f64, index: u32) -> u32 {
    let reply = match kind {
        0 => Reply::Done,
        1 => Reply::Number(value),
        2 => Reply::Bool(index != 0),
        3 => Reply::Count(index),
        4 => Reply::Resource(index),
        5 => Reply::Error,
        _ => return 99,
    };
    let Some(mut op) = REGISTRY.with(|r| r.borrow_mut().operations.remove(&id)) else {
        return 99;
    };
    op.result = op.control.borrow_mut().advance(&mut op.operation, reply);
    let code = match op.result {
        Advance::Complete => 0,
        Advance::Failed => 98,
        Advance::InvalidReply => 99,
        Advance::Effect(effect) => match effect {
            Effect::Clock => 1,
            Effect::CompareAt(_) => 2,
            Effect::ReadAt => 3,
            Effect::ReleaseSetting => 4,
            Effect::CancelEnvelope(_) => 5,
            Effect::ResolveEnvelopeSet => 6,
            Effect::ReadEnvelope => 7,
            Effect::SetEnvelope { .. } => 8,
            Effect::ExponentialEnvelope { .. } => 9,
            Effect::NodeCount => 10,
            Effect::NodeAt(_) => 11,
            Effect::CanBend(_) => 12,
            Effect::ResolveBend(_) => 13,
            Effect::BendValue => 14,
            Effect::Bend { .. } => 15,
            Effect::ResolveVolume => 16,
            Effect::Volume { .. } => 17,
            Effect::StopNode { .. } => 18,
            Effect::DisconnectNode(_) => 19,
            Effect::Detach => 20,
            Effect::Notify => 21,
            Effect::Timer(_) => 22,
        },
    };
    REGISTRY.with(|r| {
        r.borrow_mut().operations.insert(id, op);
    });
    code
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_value(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let Some(Advance::Effect(effect)) = r.operations.get(&id).map(|p| p.result) else {
            return f64::NAN;
        };
        match (effect, field) {
            (Effect::CompareAt(v) | Effect::CancelEnvelope(v) | Effect::Timer(v), 0) => v,
            (
                Effect::NodeAt(v)
                | Effect::CanBend(v)
                | Effect::ResolveBend(v)
                | Effect::DisconnectNode(v),
                0,
            ) => v as f64,
            (Effect::SetEnvelope { value, .. } | Effect::ExponentialEnvelope { value, .. }, 0) => {
                value
            }
            (Effect::SetEnvelope { at, .. } | Effect::ExponentialEnvelope { at, .. }, 1) => at,
            (Effect::Bend { cents, .. }, 0) => cents,
            (Effect::Bend { at, .. } | Effect::Volume { at, .. }, 1) => at,
            (Effect::Bend { tau, .. } | Effect::Volume { tau, .. }, 2) => tau,
            (Effect::StopNode { source, .. }, 0) => source as f64,
            (Effect::StopNode { at, .. }, 1) => at,
            _ => f64::NAN,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_rhodes_control_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_guards_commit_before_clock_and_bend_remains_live() {
        let mut c = Control::new(1.0);
        let mut op = Operation::new(Command::Release);
        assert_eq!(
            c.advance(&mut op, Reply::Done),
            Advance::Effect(Effect::Clock)
        );
        assert!(c.state().released);
        assert_eq!(
            c.advance(&mut Operation::new(Command::Release), Reply::Done),
            Advance::Complete
        );
        assert_eq!(
            c.advance(&mut Operation::new(Command::Bend), Reply::Done),
            Advance::Effect(Effect::NodeCount)
        );
        assert_eq!(
            c.advance(&mut Operation::new(Command::Stop), Reply::Done),
            Advance::Effect(Effect::Clock)
        );
        assert!(c.state().stopped);
        assert_eq!(
            c.advance(&mut Operation::new(Command::Bend), Reply::Done),
            Advance::Complete
        );
    }
    #[test]
    fn stopped_envelope_failure_is_caught_but_release_failure_is_not() {
        for code in [Command::Release, Command::Stop] {
            let mut c = Control::new(1.0);
            let mut op = Operation::new(code);
            let mut next = c.advance(&mut op, Reply::Done);
            while !matches!(next, Advance::Effect(Effect::CancelEnvelope(_))) {
                next = c.advance(
                    &mut op,
                    match next {
                        Advance::Effect(Effect::Clock) => Reply::Number(2.0),
                        Advance::Effect(Effect::CompareAt(_)) => Reply::Bool(false),
                        Advance::Effect(Effect::ReleaseSetting) => Reply::Number(0.7),
                        _ => panic!("unexpected {next:?}"),
                    },
                );
            }
            assert_eq!(
                c.advance(&mut op, Reply::Error),
                if code == Command::Stop {
                    Advance::Effect(Effect::NodeCount)
                } else {
                    Advance::Failed
                }
            );
        }
    }
    /// Drive `op` with ordinary replies until it asks for `until`.
    fn drive_to(c: &mut Control, op: &mut Operation, until: fn(&Effect) -> bool) -> Advance {
        let mut next = c.advance(op, Reply::Done);
        loop {
            match next {
                Advance::Effect(effect) if until(&effect) => return next,
                Advance::Effect(effect) => {
                    next = c.advance(
                        op,
                        match effect {
                            Effect::Clock | Effect::ReadAt | Effect::ReadEnvelope => {
                                Reply::Number(2.0)
                            }
                            Effect::CompareAt(_) => Reply::Bool(false),
                            Effect::ReleaseSetting => Reply::Number(0.7),
                            Effect::NodeCount => Reply::Count(0),
                            _ => Reply::Done,
                        },
                    )
                }
                other => return other,
            }
        }
    }
    #[test]
    fn a_release_that_fails_before_its_envelope_leaves_the_voice_held() {
        // The first host effect (the clock) fails: no envelope was applied.
        let mut c = Control::new(1.0);
        let mut op = Operation::new(Command::Release);
        assert_eq!(
            c.advance(&mut op, Reply::Done),
            Advance::Effect(Effect::Clock)
        );
        assert_eq!(c.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(!c.state().released, "the voice is still held");
        // So a later release runs again and applies its envelope.
        let mut again = Operation::new(Command::Release);
        assert_eq!(
            drive_to(&mut c, &mut again, |e| matches!(
                e,
                Effect::ExponentialEnvelope { .. }
            )),
            Advance::Effect(Effect::ExponentialEnvelope {
                value: 0.0001,
                at: 2.0 + 0.7 * 0.55 + 0.06
            })
        );
        assert_eq!(drive_to(&mut c, &mut again, |_| false), Advance::Complete);
        assert!(c.state().released);
        // A failure after the envelope (the cleanup timer) keeps it released.
        let mut late = Control::new(1.0);
        let mut op = Operation::new(Command::Release);
        assert!(matches!(
            drive_to(&mut late, &mut op, |e| matches!(e, Effect::Timer(_))),
            Advance::Effect(Effect::Timer(_))
        ));
        assert_eq!(late.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(late.state().released);
        // A stop whose clock fails goes back to the phase it came from.
        let mut stop = Control::new(1.0);
        let mut op = Operation::new(Command::Stop);
        assert_eq!(
            stop.advance(&mut op, Reply::Done),
            Advance::Effect(Effect::Clock)
        );
        assert!(stop.state().stopped);
        assert_eq!(stop.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(!stop.state().stopped && !stop.state().released);
    }
    #[test]
    fn terminal_state_preserves_post_cleanup_volume_and_unstopped_bends() {
        let mut c = Control::terminal(7).unwrap();
        assert_eq!(
            c.advance(&mut Operation::new(Command::Volume), Reply::Done),
            Advance::Effect(Effect::ResolveVolume)
        );
        assert_eq!(
            c.advance(&mut Operation::new(Command::Bend), Reply::Done),
            Advance::Effect(Effect::NodeCount)
        );
        assert_eq!(
            c.advance(&mut Operation::new(Command::Stop), Reply::Done),
            Advance::Complete
        );
        let mut stopped = Control::terminal(15).unwrap();
        assert_eq!(
            stopped.advance(&mut Operation::new(Command::Bend), Reply::Done),
            Advance::Complete
        );
    }
}
