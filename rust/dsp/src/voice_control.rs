//! Logical voice ownership, separate from sample rendering and device leases.
//!
//! This control-thread model follows audio-suite's voiceEnvelope. A host executes
//! one yielded effect, then resumes; no borrow spans callbacks. Cleanup timers use
//! wall-clock delays computed from a supplied audio clock. Renderer retirement
//! must never be used as a logical `clean`: a suspended context can still finish
//! its wall-clock cleanup, and silent/reclaimed samples need not end the API voice.
//!
//! Resource IDs are host identities, not pointers. The optional scalar proof ABI
//! uses never-reused control/operation IDs and explicit retirement; it is not an
//! audio-thread API. A generation-safe DSP lease belongs to the audio host and
//! travels alongside these effects, independently of logical cleanup.
use crate::voice_life::Life;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceId(pub u32);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub start: f64,
    pub attack: f64,
    pub level: f64,
    pub release: f64,
    pub has_detach: bool,
    pub has_on_ended: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub ended: bool,
    pub released: bool,
    pub pitch_bend: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Initialize,
    Release { at: Option<f64> },
    Stop,
    PitchBend(f64),
    Volume(f64),
    Clean,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndKind {
    Release,
    Stop,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ending {
    pub kind: EndKind,
    /// The call's audio time, before clamping to a future scheduled onset.
    pub requested_at: f64,
    pub at: f64,
    /// Original logical envelope bookkeeping, not a sample measurement.
    pub held: f64,
    pub duration: f64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePurpose {
    Bend,
    Stop,
    Clean,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    ReadClock,
    /// A host may execute the original two AudioParam calls or initialize its processor.
    InitializeEnvelope {
        at: f64,
        attack: f64,
        level: f64,
    },
    /// Atomic effect boundary: cancel-and-hold, anchor held, then ramp to zero.
    /// Fade bookkeeping commits only after the whole host effect succeeds.
    ApplyEnvelope(Ending),
    SourceCount,
    /// Snapshot array length, but read each element live as Array.forEach does.
    SourceAt {
        index: usize,
        purpose: SourcePurpose,
    },
    ReadDetune(ResourceId),
    TargetDetune {
        source: ResourceId,
        base: f64,
        semitones: f64,
        cents: f64,
        at: f64,
        tau: f64,
    },
    /// Resolve a volume parameter before reading the clock. None skips the clock.
    VolumeTarget,
    TargetVolume {
        target: ResourceId,
        value: f64,
        at: f64,
        tau: f64,
    },
    StopSource {
        source: ResourceId,
        at: f64,
    },
    ClearTimer(Option<TimerId>),
    StartTimer {
        delay_ms: f64,
        audio_deadline: f64,
        serial: u32,
    },
    /// stop() then disconnect(), in one catch scope. No explicit audio clock read.
    CleanSource(ResourceId),
    NodeCount,
    NodeAt(usize),
    DisconnectNode(ResourceId),
    Detach,
    NotifyEnded,
}
impl Effect {
    pub fn suppresses_error(self) -> bool {
        matches!(
            self,
            Self::StopSource { .. } | Self::CleanSource(_) | Self::DisconnectNode(_)
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub id: ResourceId,
    pub has_detune: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Reply {
    #[default]
    Done,
    Number(f64),
    Count(usize),
    Source(Option<Source>),
    Resource(Option<ResourceId>),
    Timer(TimerId),
    /// Keep the original exception in the host; Failed tells it to rethrow it.
    Error,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Advance {
    Effect(Effect),
    Complete,
    Failed,
    InvalidReply,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    start: f64,
    end: f64,
    level: f64,
}
#[derive(Clone, Copy, Debug)]
struct Cursor {
    purpose: SourcePurpose,
    index: usize,
    limit: usize,
    stop_at: f64,
    deadline: f64,
}
#[derive(Clone, Copy, Debug)]
enum Step {
    Begin,
    ReleaseClock,
    StopClock,
    End(EndKind, f64),
    CommitEnd(Ending),
    CountSources(SourcePurpose, f64, f64),
    Sources(Cursor),
    Source(Cursor),
    BendBase(Cursor, ResourceId),
    BendClock(Cursor, ResourceId, f64, f64, f64),
    VolumeTarget(f64),
    VolumeClock(ResourceId, f64),
    EndClearTimer(f64),
    EndClock(f64),
    EndTimer,
    CleanSources,
    CleanNodes,
    Nodes(usize, usize),
    Node(usize, usize),
    Detach,
    Notify,
    Done,
}
pub struct Operation {
    command: Command,
    step: Step,
    previous: Option<Effect>,
    /// This operation started a release that is still in flight.
    releasing: bool,
}
impl Operation {
    pub fn new(command: Command) -> Self {
        Self {
            command,
            step: Step::Begin,
            previous: None,
            releasing: false,
        }
    }
    /// The bridge may inspect aggregate intent, but cannot discard differing
    /// per-resource effects: clock reads and nested callbacks can change targets.
    pub fn command(&self) -> Command {
        self.command
    }
    fn yield_effect(&mut self, next: Step, effect: Effect) -> Advance {
        self.step = next;
        self.previous = Some(effect);
        Advance::Effect(effect)
    }
}
pub struct VoiceControl {
    config: Config,
    initialized: bool,
    /// Shared with the rendered voice's ([`crate::voice_life`]).
    life: Life,
    pitch_bend: f64,
    fade: Option<Fade>,
    timer: Option<TimerId>,
    timer_serial: u32,
    base_detunes: BTreeMap<u32, f64>,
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
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a < b {
        a
    } else {
        b
    }
}
fn clamp(value: f64, lo: f64, hi: f64) -> f64 {
    max(lo, min(hi, value))
}
impl VoiceControl {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            initialized: false,
            life: Life::Held,
            pitch_bend: 0.0,
            fade: None,
            timer: None,
            timer_serial: 0,
            base_detunes: BTreeMap::new(),
        }
    }
    pub fn state(&self) -> State {
        State {
            ended: self.life.finished(),
            released: self.life.released(),
            pitch_bend: self.pitch_bend,
        }
    }
    /// An ended API may outlive its registry entry. Restore only its terminal
    /// snapshot for a transient operation; this keeps default clock reads exact
    /// without retaining resources or a permanent tombstone in the registry.
    pub fn terminal(state: State) -> Option<Self> {
        if !state.ended {
            return None;
        }
        let mut out = Self::new(Config {
            start: 0.0,
            attack: 1.0,
            level: 0.0,
            release: 0.0,
            has_detach: false,
            has_on_ended: false,
        });
        out.initialized = true;
        out.life = Life::Finished;
        out.pitch_bend = state.pitch_bend;
        Some(out)
    }
    fn begin_end(&self, kind: EndKind, requested_at: f64) -> Ending {
        let t = max(requested_at, self.config.start);
        let held = if let Some(fade) = self.fade.filter(|fade| t >= fade.start) {
            fade.level * clamp((fade.end - t) / (fade.end - fade.start), 0.0, 1.0)
        } else {
            self.config.level * clamp((t - self.config.start) / self.config.attack, 0.0, 1.0)
        };
        Ending {
            kind,
            requested_at,
            at: t,
            held,
            duration: if kind == EndKind::Stop {
                0.008
            } else {
                self.config.release
            },
        }
    }
    fn target_bend(&mut self, op: &mut Operation, cursor: Cursor, source: ResourceId) -> Advance {
        let base = self.base_detunes[&source.0];
        let semitones = self.pitch_bend;
        op.yield_effect(
            Step::BendClock(cursor, source, base, semitones, base + semitones * 100.0),
            Effect::ReadClock,
        )
    }
    /// Start a release in flight: it settles once its envelope is applied,
    /// or goes back to held if a host effect fails first.
    fn begin_release(&mut self, op: &mut Operation) -> bool {
        match self.life.begin_release() {
            Some(life) => {
                self.life = life;
                op.releasing = true;
                true
            }
            None => false,
        }
    }
    /// The host could not carry out this operation's effect and abandons
    /// it: an in-flight release it started goes back to held, so a later
    /// release still ends the note.
    pub fn abort(&mut self, op: &mut Operation) {
        if std::mem::take(&mut op.releasing) {
            self.life = self.life.undo_release();
        }
        op.step = Step::Done;
    }
    pub fn advance(&mut self, op: &mut Operation, reply: Reply) -> Advance {
        let result = self.step(op, reply);
        if op.releasing && matches!(result, Advance::Failed | Advance::InvalidReply) {
            op.releasing = false;
            self.life = self.life.undo_release();
        }
        result
    }
    fn step(&mut self, op: &mut Operation, mut reply: Reply) -> Advance {
        if reply == Reply::Error {
            if !op.previous.take().is_some_and(Effect::suppresses_error) {
                op.step = Step::Done;
                return Advance::Failed;
            }
            reply = Reply::Done;
        } else {
            op.previous = None;
        }
        loop {
            let step = std::mem::replace(&mut op.step, Step::Done);
            match step {
                Step::Begin => match op.command {
                    Command::Initialize => {
                        if !self.initialized {
                            self.initialized = true;
                            return op.yield_effect(
                                Step::Done,
                                Effect::InitializeEnvelope {
                                    at: self.config.start,
                                    attack: self.config.attack,
                                    level: self.config.level,
                                },
                            );
                        }
                    }
                    Command::Release { at: None } => {
                        return op.yield_effect(Step::ReleaseClock, Effect::ReadClock)
                    }
                    Command::Release { at: Some(at) } => {
                        if self.begin_release(op) {
                            op.step = Step::End(EndKind::Release, at);
                        }
                    }
                    Command::Stop => {
                        self.life = self.life.release();
                        return op.yield_effect(Step::StopClock, Effect::ReadClock);
                    }
                    Command::PitchBend(value) => {
                        if self.life.held() {
                            self.pitch_bend = clamp(value, -2.0, 2.0);
                            return op.yield_effect(
                                Step::CountSources(SourcePurpose::Bend, 0.0, 0.0),
                                Effect::SourceCount,
                            );
                        }
                    }
                    Command::Volume(value) => {
                        if !self.life.finished() {
                            return op
                                .yield_effect(Step::VolumeTarget(value), Effect::VolumeTarget);
                        }
                    }
                    Command::Clean => {
                        if !self.life.finished() {
                            self.life = self.life.finish();
                            return op
                                .yield_effect(Step::CleanSources, Effect::ClearTimer(self.timer));
                        }
                    }
                },
                Step::ReleaseClock => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    if self.begin_release(op) {
                        op.step = Step::End(EndKind::Release, at);
                    }
                }
                Step::StopClock => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    op.step = Step::End(EndKind::Stop, at);
                }
                Step::End(kind, at) => {
                    if !self.life.finished() {
                        let ending = self.begin_end(kind, at);
                        return op
                            .yield_effect(Step::CommitEnd(ending), Effect::ApplyEnvelope(ending));
                    }
                }
                Step::CommitEnd(ending) => {
                    if std::mem::take(&mut op.releasing) {
                        self.life = self.life.commit_release();
                    }
                    self.fade = Some(Fade {
                        start: ending.at,
                        end: ending.at + ending.duration,
                        level: ending.held,
                    });
                    return op.yield_effect(
                        Step::CountSources(
                            SourcePurpose::Stop,
                            ending.at + ending.duration + 0.02,
                            ending.at + ending.duration + 0.08,
                        ),
                        Effect::SourceCount,
                    );
                }
                Step::CountSources(purpose, stop_at, deadline) => {
                    let Reply::Count(limit) = reply else {
                        return Advance::InvalidReply;
                    };
                    op.step = Step::Sources(Cursor {
                        purpose,
                        index: 0,
                        limit,
                        stop_at,
                        deadline,
                    });
                }
                Step::Sources(cursor) => {
                    if cursor.index < cursor.limit {
                        return op.yield_effect(
                            Step::Source(cursor),
                            Effect::SourceAt {
                                index: cursor.index,
                                purpose: cursor.purpose,
                            },
                        );
                    }
                    match cursor.purpose {
                        SourcePurpose::Bend => op.step = Step::Done,
                        SourcePurpose::Stop => {
                            // This operation's deadline is independent of fade state
                            // that a nested stop/release may have replaced meanwhile.
                            let deadline = cursor.deadline;
                            return op.yield_effect(
                                Step::EndClearTimer(deadline),
                                Effect::ClearTimer(self.timer),
                            );
                        }
                        SourcePurpose::Clean => {
                            return op.yield_effect(Step::CleanNodes, Effect::NodeCount)
                        }
                    }
                }
                Step::Source(mut cursor) => {
                    let Reply::Source(source) = reply else {
                        return Advance::InvalidReply;
                    };
                    cursor.index += 1;
                    if let Some(source) = source {
                        match cursor.purpose {
                            SourcePurpose::Bend if source.has_detune => {
                                if self.base_detunes.contains_key(&source.id.0) {
                                    return self.target_bend(op, cursor, source.id);
                                }
                                return op.yield_effect(
                                    Step::BendBase(cursor, source.id),
                                    Effect::ReadDetune(source.id),
                                );
                            }
                            SourcePurpose::Stop => {
                                return op.yield_effect(
                                    Step::Sources(cursor),
                                    Effect::StopSource {
                                        source: source.id,
                                        at: cursor.stop_at,
                                    },
                                )
                            }
                            SourcePurpose::Clean => {
                                return op.yield_effect(
                                    Step::Sources(cursor),
                                    Effect::CleanSource(source.id),
                                )
                            }
                            _ => {}
                        }
                    }
                    op.step = Step::Sources(cursor);
                }
                Step::BendBase(cursor, source) => {
                    let Reply::Number(value) = reply else {
                        return Advance::InvalidReply;
                    };
                    self.base_detunes.insert(source.0, value);
                    return self.target_bend(op, cursor, source);
                }
                Step::BendClock(cursor, source, base, semitones, cents) => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.yield_effect(
                        Step::Sources(cursor),
                        Effect::TargetDetune {
                            source,
                            base,
                            semitones,
                            cents,
                            at,
                            tau: 0.025,
                        },
                    );
                }
                Step::VolumeTarget(value) => {
                    let Reply::Resource(target) = reply else {
                        return Advance::InvalidReply;
                    };
                    if let Some(target) = target {
                        return op
                            .yield_effect(Step::VolumeClock(target, value), Effect::ReadClock);
                    }
                }
                Step::VolumeClock(target, value) => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    return op.yield_effect(
                        Step::Done,
                        Effect::TargetVolume {
                            target,
                            value,
                            at,
                            tau: 0.03,
                        },
                    );
                }
                Step::EndClearTimer(deadline) => {
                    return op.yield_effect(Step::EndClock(deadline), Effect::ReadClock)
                }
                Step::EndClock(deadline) => {
                    let Reply::Number(now) = reply else {
                        return Advance::InvalidReply;
                    };
                    self.timer_serial = self.timer_serial.wrapping_add(1);
                    return op.yield_effect(
                        Step::EndTimer,
                        Effect::StartTimer {
                            delay_ms: max(0.0, deadline - now) * 1000.0,
                            audio_deadline: deadline,
                            serial: self.timer_serial,
                        },
                    );
                }
                Step::EndTimer => {
                    let Reply::Timer(timer) = reply else {
                        return Advance::InvalidReply;
                    };
                    self.timer = Some(timer);
                }
                Step::CleanSources => {
                    return op.yield_effect(
                        Step::CountSources(SourcePurpose::Clean, 0.0, 0.0),
                        Effect::SourceCount,
                    )
                }
                Step::CleanNodes => {
                    let Reply::Count(count) = reply else {
                        return Advance::InvalidReply;
                    };
                    op.step = Step::Nodes(0, count);
                }
                Step::Nodes(index, count) => {
                    if index < count {
                        return op
                            .yield_effect(Step::Node(index + 1, count), Effect::NodeAt(index));
                    }
                    op.step = Step::Detach;
                }
                Step::Node(index, count) => {
                    let Reply::Resource(node) = reply else {
                        return Advance::InvalidReply;
                    };
                    if let Some(node) = node {
                        return op
                            .yield_effect(Step::Nodes(index, count), Effect::DisconnectNode(node));
                    }
                    op.step = Step::Nodes(index, count);
                }
                Step::Detach => {
                    if self.config.has_detach {
                        return op.yield_effect(Step::Notify, Effect::Detach);
                    }
                    op.step = Step::Notify;
                }
                Step::Notify => {
                    if self.config.has_on_ended {
                        return op.yield_effect(Step::Done, Effect::NotifyEnded);
                    }
                }
                Step::Done => return Advance::Complete,
            }
            reply = Reply::Done;
        }
    }
}

// Scalar proof boundary. This registry runs on the control thread only. IDs are
// monotonic and never reused; a stale timer/operation cannot target another voice.
// DSP {slot,generation} leases are deliberately outside this registry.
mod boundary {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    struct Pending {
        owner: u32,
        control: Rc<RefCell<VoiceControl>>,
        operation: Operation,
        result: Advance,
    }
    #[derive(Default)]
    struct Registry {
        next: u32,
        controls: BTreeMap<u32, Rc<RefCell<VoiceControl>>>,
        operations: BTreeMap<u32, Pending>,
    }
    impl Registry {
        fn id(&mut self) -> Option<u32> {
            self.next = self.next.checked_add(1)?;
            Some(self.next)
        }
    }
    thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }
    #[no_mangle]
    pub extern "C" fn note_voice_control_version() -> u32 {
        1
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_new(
        start: f64,
        attack: f64,
        level: f64,
        release: f64,
        flags: u32,
    ) -> u32 {
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let Some(id) = r.id() else {
                return 0;
            };
            r.controls.insert(
                id,
                Rc::new(RefCell::new(VoiceControl::new(Config {
                    start,
                    attack,
                    level,
                    release,
                    has_detach: flags & 1 != 0,
                    has_on_ended: flags & 2 != 0,
                }))),
            );
            id
        })
    }
    fn state(id: u32) -> Option<State> {
        REGISTRY.with(|r| r.borrow().controls.get(&id).map(|c| c.borrow().state()))
    }
    /// 0 means invalid, 1 live/unreleased, 3 released, 7 ended (also released).
    #[no_mangle]
    pub extern "C" fn note_voice_control_state(id: u32) -> u32 {
        state(id).map_or(0, |s| {
            1 | u32::from(s.released) << 1 | u32::from(s.ended) << 2
        })
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_bend(id: u32) -> f64 {
        state(id).map_or(f64::NAN, |s| s.pitch_bend)
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_free(id: u32) {
        REGISTRY.with(|r| {
            r.borrow_mut().controls.remove(&id);
        });
    }
    /// Host first retains State, then retires once outermost cleanup has unwound.
    /// Failed cleanup still counts as ended, exactly as the original API does.
    #[no_mangle]
    pub extern "C" fn note_voice_control_retire(id: u32) -> u32 {
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            if r.operations.values().any(|o| o.owner == id)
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
    fn command(opcode: u32, a: f64, flag: u32) -> Option<Command> {
        Some(match opcode {
            0 => Command::Initialize,
            1 => Command::Release {
                at: if flag == 0 { None } else { Some(a) },
            },
            2 => Command::Stop,
            3 => Command::PitchBend(a),
            4 => Command::Volume(a),
            5 => Command::Clean,
            _ => return None,
        })
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_operation(id: u32, opcode: u32, a: f64, flag: u32) -> u32 {
        let Some(command) = command(opcode, a, flag) else {
            return 0;
        };
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let Some(control) = r.controls.get(&id).cloned() else {
                return 0;
            };
            let Some(op) = r.id() else {
                return 0;
            };
            r.operations.insert(
                op,
                Pending {
                    owner: id,
                    control,
                    operation: Operation::new(command),
                    result: Advance::Complete,
                },
            );
            op
        })
    }
    /// A transient terminal operation needs no registry control/tombstone.
    #[no_mangle]
    pub extern "C" fn note_voice_control_terminal(
        pitch_bend: f64,
        opcode: u32,
        a: f64,
        flag: u32,
    ) -> u32 {
        let Some(command) = command(opcode, a, flag) else {
            return 0;
        };
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let Some(op) = r.id() else {
                return 0;
            };
            let control = VoiceControl::terminal(State {
                ended: true,
                released: true,
                pitch_bend,
            })
            .unwrap();
            r.operations.insert(
                op,
                Pending {
                    owner: 0,
                    control: Rc::new(RefCell::new(control)),
                    operation: Operation::new(command),
                    result: Advance::Complete,
                },
            );
            op
        })
    }
    fn effect_code(result: Advance) -> u32 {
        match result {
            Advance::Complete => 0,
            Advance::Failed => 19,
            Advance::InvalidReply => 20,
            Advance::Effect(effect) => match effect {
                Effect::ReadClock => 1,
                Effect::InitializeEnvelope { .. } => 2,
                Effect::ApplyEnvelope(_) => 3,
                Effect::SourceCount => 4,
                Effect::SourceAt { .. } => 5,
                Effect::ReadDetune(_) => 6,
                Effect::TargetDetune { .. } => 7,
                Effect::VolumeTarget => 8,
                Effect::TargetVolume { .. } => 9,
                Effect::StopSource { .. } => 10,
                Effect::ClearTimer(_) => 11,
                Effect::StartTimer { .. } => 12,
                Effect::CleanSource(_) => 13,
                Effect::NodeCount => 14,
                Effect::NodeAt(_) => 15,
                Effect::DisconnectNode(_) => 16,
                Effect::Detach => 17,
                Effect::NotifyEnded => 18,
            },
        }
    }
    /// Read aggregate intent: field 0=opcode, 1=value, 2=explicit release time.
    /// The operation ID groups effects but does not make unequal source targets
    /// interchangeable. Hosts must preserve or prove their aggregate equivalence.
    #[no_mangle]
    pub extern "C" fn note_voice_control_command(op: u32, field: u32) -> f64 {
        REGISTRY.with(|r| {
            let r = r.borrow();
            let Some(p) = r.operations.get(&op) else {
                return f64::NAN;
            };
            let values = match p.operation.command() {
                Command::Initialize => [0.0, 0.0, 0.0],
                Command::Release { at } => {
                    [1.0, at.unwrap_or(0.0), if at.is_some() { 1.0 } else { 0.0 }]
                }
                Command::Stop => [2.0, 0.0, 0.0],
                Command::PitchBend(value) => [3.0, value, 0.0],
                Command::Volume(value) => [4.0, value, 0.0],
                Command::Clean => [5.0, 0.0, 0.0],
            };
            values.get(field as usize).copied().unwrap_or(f64::NAN)
        })
    }
    /// Reply kinds: 0=done, 1=number, 2=count, 3=source(id or0,detune),
    /// 4=resource(id or0), 5=timer(id), 6=original host exception.
    #[no_mangle]
    pub extern "C" fn note_voice_control_advance(op: u32, kind: u32, a: f64, b: u32) -> u32 {
        let reply = match kind {
            0 => Reply::Done,
            1 => Reply::Number(a),
            2 => Reply::Count(a as usize),
            3 => Reply::Source((a != 0.0).then_some(Source {
                id: ResourceId(a as u32),
                has_detune: b != 0,
            })),
            4 => Reply::Resource((a != 0.0).then_some(ResourceId(a as u32))),
            5 => Reply::Timer(TimerId(a as u32)),
            6 => Reply::Error,
            _ => return 20,
        };
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let Some(p) = r.operations.get_mut(&op) else {
                return 20;
            };
            p.result = p.control.borrow_mut().advance(&mut p.operation, reply);
            effect_code(p.result)
        })
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_value(op: u32, field: u32) -> f64 {
        REGISTRY.with(|r| {
            let r = r.borrow();
            let Some(p) = r.operations.get(&op) else {
                return f64::NAN;
            };
            let Advance::Effect(effect) = p.result else {
                return f64::NAN;
            };
            let values = match effect {
                Effect::InitializeEnvelope { at, attack, level } => {
                    [at, attack, level, 0.0, 0.0, 0.0]
                }
                Effect::ApplyEnvelope(e) => [
                    if e.kind == EndKind::Stop { 1.0 } else { 0.0 },
                    e.requested_at,
                    e.at,
                    e.held,
                    e.duration,
                    0.0,
                ],
                Effect::SourceAt { index, purpose } => [
                    index as f64,
                    match purpose {
                        SourcePurpose::Bend => 0.0,
                        SourcePurpose::Stop => 1.0,
                        SourcePurpose::Clean => 2.0,
                    },
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                Effect::ReadDetune(r) | Effect::CleanSource(r) | Effect::DisconnectNode(r) => {
                    [f64::from(r.0), 0.0, 0.0, 0.0, 0.0, 0.0]
                }
                Effect::TargetDetune {
                    source,
                    cents,
                    at,
                    tau,
                    base,
                    semitones,
                } => [f64::from(source.0), cents, at, tau, base, semitones],
                Effect::TargetVolume {
                    target,
                    value,
                    at,
                    tau,
                } => [f64::from(target.0), value, at, tau, 0.0, 0.0],
                Effect::StopSource { source, at } => [f64::from(source.0), at, 0.0, 0.0, 0.0, 0.0],
                Effect::ClearTimer(timer) => [
                    timer.map_or(0.0, |t| f64::from(t.0)),
                    if timer.is_some() { 1.0 } else { 0.0 },
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                Effect::StartTimer {
                    delay_ms,
                    audio_deadline,
                    serial,
                } => [delay_ms, audio_deadline, f64::from(serial), 0.0, 0.0, 0.0],
                Effect::NodeAt(index) => [index as f64, 0.0, 0.0, 0.0, 0.0, 0.0],
                _ => [0.0; 6],
            };
            values.get(field as usize).copied().unwrap_or(f64::NAN)
        })
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_operation_free(op: u32) {
        REGISTRY.with(|r| {
            r.borrow_mut().operations.remove(&op);
        });
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_live() -> usize {
        REGISTRY.with(|r| r.borrow().controls.len())
    }
    #[no_mangle]
    pub extern "C" fn note_voice_control_live_operations() -> usize {
        REGISTRY.with(|r| r.borrow().operations.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config {
            start: 1.0,
            attack: 0.1,
            level: 0.5,
            release: 0.4,
            has_detach: false,
            has_on_ended: true,
        }
    }
    fn run(control: &mut VoiceControl, command: Command, now: f64) -> Vec<Effect> {
        let mut op = Operation::new(command);
        let mut reply = Reply::Done;
        let mut effects = vec![];
        loop {
            match control.advance(&mut op, reply) {
                Advance::Complete => return effects,
                Advance::Effect(effect) => {
                    effects.push(effect);
                    reply = match effect {
                        Effect::ReadClock => Reply::Number(now),
                        Effect::SourceCount | Effect::NodeCount => Reply::Count(0),
                        Effect::StartTimer { serial, .. } => Reply::Timer(TimerId(serial)),
                        Effect::VolumeTarget => Reply::Resource(Some(ResourceId(1))),
                        _ => Reply::Done,
                    };
                }
                result => panic!("unexpected {result:?}"),
            }
        }
    }
    #[test]
    fn a_release_whose_envelope_fails_leaves_the_voice_held_and_playable() {
        let mut control = VoiceControl::new(config());
        run(&mut control, Command::Initialize, 1.0);
        // The host cannot apply the release envelope (a full command ring).
        let mut op = Operation::new(Command::Release { at: Some(1.2) });
        let first = control.advance(&mut op, Reply::Done);
        assert!(matches!(first, Advance::Effect(Effect::ApplyEnvelope(_))));
        assert!(control.state().released, "in flight counts as released");
        assert_eq!(control.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(
            !control.state().released,
            "no envelope was applied: the voice is still held"
        );
        // A later release is heard rather than ignored, so the note ends.
        let effects = run(&mut control, Command::Release { at: Some(1.3) }, 1.3);
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::ApplyEnvelope(ending) if ending.at == 1.3)));
        assert!(control.state().released);
        // A stop that overtakes an in-flight release is not undone by its failure.
        let mut control = VoiceControl::new(config());
        run(&mut control, Command::Initialize, 1.0);
        let mut op = Operation::new(Command::Release { at: Some(1.2) });
        control.advance(&mut op, Reply::Done);
        run(&mut control, Command::Stop, 1.25);
        assert_eq!(control.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(control.state().released);
    }
    #[test]
    fn future_release_is_logical_now_but_wall_cleanup_is_independent() {
        let mut control = VoiceControl::new(config());
        run(&mut control, Command::PitchBend(1.5), 1.01);
        let effects = run(&mut control, Command::Release { at: Some(5.0) }, 1.01);
        assert_eq!(
            control.state(),
            State {
                ended: false,
                released: true,
                pitch_bend: 1.5
            }
        );
        let effect = effects
            .iter()
            .find(|e| matches!(e, Effect::StartTimer { .. }))
            .unwrap();
        let Effect::StartTimer {
            delay_ms,
            audio_deadline,
            ..
        } = effect
        else {
            unreachable!()
        };
        assert_eq!(*audio_deadline, 5.0 + 0.4 + 0.08);
        assert_eq!(*delay_ms, (5.0 + 0.4 + 0.08 - 1.01) * 1000.0);
        assert!(run(&mut control, Command::PitchBend(-2.0), 1.01).is_empty());
        assert!(run(&mut control, Command::Volume(0.2), 1.01)
            .iter()
            .any(|e| matches!(e, Effect::TargetVolume { .. })));
        // An audio host may retire its samples; it cannot mutate this logical state.
        assert!(!control.state().ended);
        let cleaned = run(&mut control, Command::Clean, 1.01);
        assert_eq!(
            cleaned
                .iter()
                .filter(|e| matches!(e, Effect::NotifyEnded))
                .count(),
            1
        );
        assert!(control.state().ended);
        assert!(run(&mut control, Command::Clean, 1.01).is_empty());
        assert_eq!(
            run(&mut control, Command::Release { at: None }, 1.01),
            vec![Effect::ReadClock]
        );
        assert_eq!(
            run(&mut control, Command::Stop, 1.01),
            vec![Effect::ReadClock]
        );
    }
    #[test]
    fn repeated_stop_keeps_its_own_fade_level_and_deadline() {
        let mut control = VoiceControl::new(config());
        let first = run(&mut control, Command::Stop, 1.05);
        let second = run(&mut control, Command::Stop, 1.054);
        let ending = |effects: Vec<Effect>| {
            effects
                .into_iter()
                .find_map(|e| {
                    if let Effect::ApplyEnvelope(v) = e {
                        Some(v)
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        let a = ending(first);
        let b = ending(second);
        assert!((a.held - 0.25).abs() < 1e-12);
        assert!((b.held - 0.125).abs() < 1e-12);
        assert_eq!(b.requested_at, 1.054);
        assert_eq!(b.duration, 0.008);
        let stopped = run(&mut control, Command::Stop, 10.0);
        assert_eq!(ending(stopped).held, 0.0);
    }
    #[test]
    fn cleanup_reentry_and_failure_never_repeat_notification() {
        let mut control = VoiceControl::new(Config {
            has_detach: true,
            ..config()
        });
        let mut op = Operation::new(Command::Clean);
        assert!(matches!(
            control.advance(&mut op, Reply::Done),
            Advance::Effect(Effect::ClearTimer(None))
        ));
        assert!(control.state().ended);
        assert!(run(&mut control, Command::Clean, 1.0).is_empty());
        assert!(matches!(
            control.advance(&mut op, Reply::Done),
            Advance::Effect(Effect::SourceCount)
        ));
        assert!(matches!(
            control.advance(&mut op, Reply::Count(0)),
            Advance::Effect(Effect::NodeCount)
        ));
        assert!(matches!(
            control.advance(&mut op, Reply::Count(0)),
            Advance::Effect(Effect::Detach)
        ));
        assert_eq!(control.advance(&mut op, Reply::Error), Advance::Failed);
        assert!(
            run(&mut control, Command::Clean, 1.0).is_empty(),
            "a throwing detach is not retried and never reaches onEnded"
        );
    }
    #[test]
    fn registry_retirement_releases_entries_without_reusing_stale_ids() {
        use super::boundary::*;
        let id = note_voice_control_new(0.0, 0.004, 0.5, 0.2, 0);
        let op = note_voice_control_operation(id, 5, 0.0, 0);
        assert_eq!(note_voice_control_advance(op, 0, 0.0, 0), 11);
        assert_eq!(note_voice_control_state(id), 7);
        assert_eq!(
            note_voice_control_retire(id),
            0,
            "cannot retire a reentrant operation's control"
        );
        assert_eq!(note_voice_control_advance(op, 0, 0.0, 0), 4);
        assert_eq!(note_voice_control_advance(op, 2, 0.0, 0), 14);
        assert_eq!(note_voice_control_advance(op, 2, 0.0, 0), 0);
        note_voice_control_operation_free(op);
        assert_eq!(note_voice_control_retire(id), 1);
        let other = note_voice_control_new(0.0, 0.004, 0.5, 0.2, 0);
        assert_ne!(id, other);
        assert_eq!(note_voice_control_operation(id, 2, 0.0, 0), 0);
        note_voice_control_free(other);
        note_voice_control_free(other);
        let terminal = note_voice_control_terminal(1.0, 1, 0.0, 0);
        assert_eq!(note_voice_control_advance(terminal, 0, 0.0, 0), 1);
        assert_eq!(note_voice_control_advance(terminal, 1, 99.0, 0), 0);
        note_voice_control_operation_free(terminal);
        assert_eq!(note_voice_control_live(), 0);
        assert_eq!(note_voice_control_live_operations(), 0);
    }
}
