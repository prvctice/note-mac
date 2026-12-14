//! The note bus before its storage was made ahead (as of 019dd91e, its core
//! only), kept as the oracle `note_bus` tests hold the bus to. Test-only.
#![allow(dead_code, unused_imports)]
use crate::held_notes::{HeldNotes, Ticket};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

pub type VoiceId = u32;
pub type DestinationId = u32;
pub const PULSE_MS: u32 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Keys,
    Computer,
    Midi,
    Canvas,
    Accessibility,
    Facade,
    Demo,
    Loop,
}
impl Source {
    fn from_number(n: u32) -> Self {
        match n {
            0 => Self::Keys,
            1 => Self::Computer,
            2 => Self::Midi,
            3 => Self::Canvas,
            4 => Self::Accessibility,
            6 => Self::Demo,
            7 => Self::Loop,
            _ => Self::Facade,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Player,
    Demo,
    Loop(Option<u32>),
    /// The drum machine's hits and live pads (desktop host). Drum voices
    /// never enter the bus's pitch groups (a kick is not a held C2); the
    /// owner names their voices, lights and mixer destination.
    Drums,
}
impl Owner {
    fn number(self) -> u32 {
        match self {
            Self::Player => 0,
            Self::Demo => 1,
            Self::Loop(None) => 2,
            Self::Loop(Some(t)) => t + 3,
            Self::Drums => u32::MAX,
        }
    }
    fn from_number(n: u32) -> Self {
        match n {
            0 => Self::Player,
            1 => Self::Demo,
            2 => Self::Loop(None),
            u32::MAX => Self::Drums,
            _ => Self::Loop(Some(n - 3)),
        }
    }
    pub fn for_source(source: Source, track: Option<u32>) -> Self {
        match source {
            Source::Demo => Self::Demo,
            Source::Loop => Self::Loop(track),
            _ => Self::Player,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub midi: f64,
    pub velocity: f64,
    pub owner: Owner,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub voice: Option<VoiceId>,
}
#[derive(Clone, Copy, Debug)]
pub struct PulseInput {
    pub band: f64,
    pub energy: f64,
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Hook {
    Request = 1,
    Press,
    Release,
    VoiceOn,
    VoiceOff,
    LightOn,
    LightOff,
    Drag,
    Bend,
    Move,
    KeyUp,
    Pedal,
    Control,
    PulseOn,
    PulseCut,
    PulseOff,
}
impl Hook {
    fn reverse(self) -> bool {
        matches!(self, Self::LightOff | Self::PulseCut | Self::PulseOff)
    }
}

/// Native hosts receive domain events. Numeric field slots exist only in the
/// WebAssembly adapter at the bottom of this module.
#[derive(Clone, Copy, Debug)]
pub enum VoiceEnd {
    Retrigger,
    Release { at: Option<f64> },
}
#[derive(Clone, Debug)]
pub enum Event {
    Request(Note),
    Press(Note),
    Release {
        midi: f64,
        owner: Owner,
    },
    VoiceOn {
        midi: f64,
        owner: Owner,
        voice: VoiceId,
        velocity: f64,
    },
    VoiceOff {
        midi: f64,
        owner: Owner,
        voice: VoiceId,
        end: VoiceEnd,
    },
    LightOn {
        light: u32,
        owner: Owner,
        positioned: bool,
    },
    LightOff {
        light: u32,
        midi: f64,
    },
    Drag,
    Bend {
        semitones: f64,
    },
    Move {
        midi: f64,
        x: f64,
        y: f64,
    },
    KeyUp,
    Pedal,
    Control,
    PulseOn {
        token: u32,
        id: f64,
        velocity: f64,
    },
    PulseCut {
        id: f64,
    },
    PulseOff {
        id: f64,
    },
}
impl Event {
    pub fn hook(&self) -> Hook {
        match self {
            Self::Request(_) => Hook::Request,
            Self::Press(_) => Hook::Press,
            Self::Release { .. } => Hook::Release,
            Self::VoiceOn { .. } => Hook::VoiceOn,
            Self::VoiceOff { .. } => Hook::VoiceOff,
            Self::LightOn { .. } => Hook::LightOn,
            Self::LightOff { .. } => Hook::LightOff,
            Self::Drag => Hook::Drag,
            Self::Bend { .. } => Hook::Bend,
            Self::Move { .. } => Hook::Move,
            Self::KeyUp => Hook::KeyUp,
            Self::Pedal => Hook::Pedal,
            Self::Control => Hook::Control,
            Self::PulseOn { .. } => Hook::PulseOn,
            Self::PulseCut { .. } => Hook::PulseCut,
            Self::PulseOff { .. } => Hook::PulseOff,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    Call(DestinationId, u32, Event),
    Ready,
    BuildVoice(Note),
    ReleaseVoice(VoiceId),
    VoiceAdded {
        group: u32,
        owner: Owner,
        voice: VoiceId,
    },
    VoiceRemoved {
        group: u32,
        owner: Owner,
    },
    LightAdded {
        id: u32,
        group: u32,
        midi: f64,
        x: f64,
        y: f64,
        velocity: f64,
    },
    LightRemoved(f64),
    Position(f64),
    PositionChanged {
        midi: f64,
        x: f64,
        y: f64,
    },
    BendVoice(VoiceId, f64),
    PulseReady,
    ClearTimer(u32),
    PulseAdded {
        token: u32,
        id: f64,
        x: f64,
        y: f64,
        velocity: f64,
    },
    StartTimer {
        token: u32,
        id: f64,
        delay_ms: u32,
    },
    PulseRemoved(f64),
    PulsesCleared,
    NextBendTarget,
}
#[derive(Clone, Copy, Debug, Default)]
pub enum Reply {
    #[default]
    None,
    Ready(bool),
    Voice(VoiceId),
    Position {
        x: f64,
        y: f64,
    },
    NextPitch(Option<f64>),
}
pub enum Signal {
    KeyUp,
    Pedal,
    Control,
}
#[derive(Clone)]
struct Voice {
    owner: Owner,
    id: VoiceId,
    order: u64,
}
struct Group {
    id: u32,
    next: u64,
    voices: Vec<Voice>,
}
type Voices = Rc<RefCell<Group>>;
#[derive(Clone)]
struct Light {
    id: u32,
    midi: f64,
    group: Voices,
    x: f64,
    y: f64,
    /// Its press in the held registry (its place in press order).
    order: u64,
}
type Lit = Rc<RefCell<Light>>;
#[derive(Clone)]
struct Pulse {
    token: u32,
    id: f64,
    order: u64,
}

pub enum Command {
    On(Note),
    Off {
        midi: f64,
        owner: Owner,
        at: Option<f64>,
    },
    ReleaseAll {
        keep_playback: bool,
    },
    Drag {
        midi: f64,
        x: f64,
        y: f64,
        voice: Option<VoiceId>,
        bend: f64,
    },
    Bend {
        midis: Vec<f64>,
        semitones: f64,
    },
    BendStream {
        semitones: f64,
    },
    Signal(Signal),
    Pulse(PulseInput),
    ExpirePulse(f64),
    ClearPulses,
}
enum Step {
    Emit(Event),
    Call(DestinationId, u32, Event),
    Yield(Action),
    Gate,
    GateResult,
    PrepareOn,
    Cap(u64),
    Build,
    Attach,
    FinishOn,
    Position,
    Light,
    Unlight(Lit),
    ReleaseStart(f64, Owner, bool, Option<f64>),
    ReleaseLookup(f64, Owner, bool, Option<f64>),
    ReleaseNext(Lit, Owner, bool, Option<f64>, u64),
    Drag(f64, f64, f64, Option<VoiceId>, f64),
    Bend(Vec<f64>, usize, f64),
    BendStream(f64),
    BendStreamResult(f64),
    PulseGate,
    PulseGateResult,
    PreparePulse(PulseInput),
    PutPulse(PulseInput),
    Expire(f64),
    ClearNext(u64),
    ClearFinish,
}
/// A continuation belongs to its caller, not to a single global pending event.
/// Nested operations can therefore finish before the outer operation resumes.
pub struct Operation {
    steps: VecDeque<Step>,
    note: Option<Note>,
    previous: Option<Lit>,
    group: Option<Voices>,
    voice: VoiceId,
}
impl Operation {
    fn new(steps: Vec<Step>, note: Option<Note>) -> Self {
        Self {
            steps: steps.into(),
            note,
            previous: None,
            group: None,
            voice: 0,
        }
    }
    fn prepend(&mut self, steps: Vec<Step>) {
        for step in steps.into_iter().rev() {
            self.steps.push_front(step);
        }
    }
}

pub struct NoteBus {
    /// The lit pitches, in the shared held-note registry: a pitch lit again
    /// while lit keeps its place, a release always removes it.
    held: HeldNotes<f64, Lit>,
    pulses: Vec<Pulse>,
    destinations: Vec<DestinationId>,
    max_voices: usize,
    next: u32,
    order: u64,
}
impl NoteBus {
    pub fn new(max_voices: usize) -> Self {
        Self {
            held: HeldNotes::new(),
            pulses: Vec::new(),
            destinations: Vec::new(),
            max_voices,
            next: 1,
            order: 0,
        }
    }
    fn identity(&mut self) -> u32 {
        let n = self.next;
        self.next += 1;
        n
    }
    fn order(&mut self) -> u64 {
        self.order += 1;
        self.order
    }
    fn light(&self, midi: f64) -> Option<Lit> {
        self.held.get(&midi).cloned()
    }
    pub fn subscribe(&mut self, destination: DestinationId) {
        self.destinations.push(destination);
    }
    pub fn unsubscribe(&mut self, destination: DestinationId) -> bool {
        if let Some(i) = self.destinations.iter().position(|d| *d == destination) {
            self.destinations.remove(i);
            true
        } else {
            false
        }
    }
    pub fn held_voices(&self) -> usize {
        self.held
            .values()
            .map(|n| n.borrow().group.borrow().voices.len())
            .sum()
    }
    pub fn voice_at(&self, midi: f64, owner: Owner) -> Option<VoiceId> {
        self.light(midi).and_then(|n| {
            n.borrow()
                .group
                .borrow()
                .voices
                .iter()
                .find(|v| v.owner == owner)
                .map(|v| v.id)
        })
    }
    pub fn begin(&self, command: Command) -> Operation {
        match command {
            Command::On(note) => Operation::new(
                vec![Step::Emit(Event::Request(note)), Step::Gate],
                Some(note),
            ),
            Command::Off { midi, owner, at } => {
                Operation::new(vec![Step::ReleaseStart(midi, owner, false, at)], None)
            }
            Command::ReleaseAll { keep_playback } => Operation::new(
                self.held
                    .values()
                    .map(|n| {
                        Step::ReleaseStart(n.borrow().midi, Owner::Player, !keep_playback, None)
                    })
                    .collect(),
                None,
            ),
            Command::Drag {
                midi,
                x,
                y,
                voice,
                bend,
            } => Operation::new(
                vec![Step::Emit(Event::Drag), Step::Drag(midi, x, y, voice, bend)],
                None,
            ),
            Command::Bend { midis, semitones } => {
                Operation::new(vec![Step::Bend(midis, 0, semitones)], None)
            }
            Command::BendStream { semitones } => {
                Operation::new(vec![Step::BendStream(semitones)], None)
            }
            Command::Signal(signal) => Operation::new(
                vec![Step::Emit(match signal {
                    Signal::KeyUp => Event::KeyUp,
                    Signal::Pedal => Event::Pedal,
                    Signal::Control => Event::Control,
                })],
                None,
            ),
            Command::Pulse(input) => {
                Operation::new(vec![Step::PulseGate, Step::PreparePulse(input)], None)
            }
            Command::ExpirePulse(id) => Operation::new(vec![Step::Expire(id)], None),
            Command::ClearPulses => Operation::new(vec![Step::ClearNext(0)], None),
        }
    }
    pub fn advance(&mut self, op: &mut Operation, reply: Reply) -> Option<Action> {
        while let Some(step) = op.steps.pop_front() {
            match step {
                Step::Yield(action) => return Some(action),
                Step::Call(id, emission, e) => return Some(Action::Call(id, emission, e)),
                Step::Emit(e) => {
                    let mut destinations = self.destinations.clone();
                    if e.hook().reverse() {
                        destinations.reverse();
                    }
                    let emission = self.identity();
                    op.prepend(
                        destinations
                            .into_iter()
                            .map(|id| Step::Call(id, emission, e.clone()))
                            .collect(),
                    );
                }
                Step::Gate => {
                    op.steps.push_front(Step::GateResult);
                    return Some(Action::Ready);
                }
                Step::GateResult => {
                    if !matches!(reply, Reply::Ready(true)) {
                        op.steps.clear();
                        continue;
                    }
                    let n = op.note.unwrap();
                    op.prepend(vec![Step::Emit(Event::Press(n)), Step::PrepareOn]);
                }
                Step::PrepareOn => {
                    let n = op.note.unwrap();
                    op.previous = self.light(n.midi);
                    let group = op
                        .previous
                        .as_ref()
                        .map(|p| p.borrow().group.clone())
                        .unwrap_or_else(|| {
                            Rc::new(RefCell::new(Group {
                                id: self.identity(),
                                next: 0,
                                voices: Vec::new(),
                            }))
                        });
                    let own = {
                        let mut g = group.borrow_mut();
                        g.voices
                            .iter()
                            .position(|v| v.owner == n.owner)
                            .map(|i| g.voices.remove(i))
                    };
                    op.group = Some(group.clone());
                    if let Some(v) = own {
                        op.prepend(vec![
                            Step::Yield(Action::VoiceRemoved {
                                group: group.borrow().id,
                                owner: n.owner,
                            }),
                            Step::Emit(Event::VoiceOff {
                                midi: n.midi,
                                owner: n.owner,
                                voice: v.id,
                                end: VoiceEnd::Retrigger,
                            }),
                            Step::Yield(Action::ReleaseVoice(v.id)),
                            Step::Cap(0),
                        ]);
                    } else {
                        op.steps.push_front(Step::Cap(0));
                    }
                }
                Step::Cap(cursor) => {
                    let n = op.note.unwrap();
                    let next = if self.held_voices() >= self.max_voices {
                        self.held.after(Ticket(cursor)).map(|e| e.value.clone())
                    } else {
                        None
                    };
                    if let Some(p) = next {
                        let p = p.borrow();
                        if p.midi == n.midi {
                            op.steps.push_front(Step::Cap(p.order));
                        } else {
                            op.prepend(vec![
                                Step::ReleaseStart(p.midi, Owner::Player, true, None),
                                Step::Cap(p.order),
                            ]);
                        }
                    } else {
                        op.steps.push_front(Step::Build);
                    }
                }
                Step::Build => {
                    let n = op.note.unwrap();
                    op.voice = n.voice.unwrap_or(0);
                    op.steps.push_front(Step::Attach);
                    if n.voice.is_none() {
                        return Some(Action::BuildVoice(n));
                    }
                }
                Step::Attach => {
                    let n = op.note.unwrap();
                    if op.voice == 0 {
                        op.voice = if let Reply::Voice(id) = reply { id } else { 0 };
                    }
                    let group = op.group.as_ref().unwrap().clone();
                    let mut g = group.borrow_mut();
                    if let Some(v) = g.voices.iter_mut().find(|v| v.owner == n.owner) {
                        v.id = op.voice;
                    } else {
                        g.next += 1;
                        let order = g.next;
                        g.voices.push(Voice {
                            owner: n.owner,
                            id: op.voice,
                            order,
                        });
                    }
                    op.prepend(vec![
                        Step::Emit(Event::VoiceOn {
                            midi: n.midi,
                            owner: n.owner,
                            voice: op.voice,
                            velocity: n.velocity,
                        }),
                        Step::FinishOn,
                    ]);
                    return Some(Action::VoiceAdded {
                        group: g.id,
                        owner: n.owner,
                        voice: op.voice,
                    });
                }
                Step::FinishOn => {
                    let n = op.note.unwrap();
                    let player = op
                        .group
                        .as_ref()
                        .unwrap()
                        .borrow()
                        .voices
                        .iter()
                        .any(|v| v.owner == Owner::Player);
                    if op.previous.is_some() && n.owner != Owner::Player && player {
                        continue;
                    }
                    if let Some(previous) = op.previous.clone() {
                        op.prepend(vec![Step::Unlight(previous), Step::Position]);
                    } else {
                        op.steps.push_front(Step::Position);
                    }
                }
                Step::Position => {
                    op.steps.push_front(Step::Light);
                    return Some(Action::Position(op.note.unwrap().midi));
                }
                Step::Light => {
                    let n = op.note.unwrap();
                    let group = op.group.as_ref().unwrap().clone();
                    let id = self.identity();
                    let (px, py) = if let Reply::Position { x, y } = reply {
                        (x, y)
                    } else {
                        (f64::NAN, f64::NAN)
                    };
                    let x = n.x.unwrap_or(px);
                    let y = n.y.unwrap_or(py);
                    // A pitch a reentrant callback lit meanwhile is replaced in
                    // place, keeping its press (as Map.set did).
                    let lit = Rc::new(RefCell::new(Light {
                        id,
                        midi: n.midi,
                        group: group.clone(),
                        x,
                        y,
                        order: 0,
                    }));
                    if let Ok((ticket, _)) = self.held.press(n.midi, lit.clone()) {
                        lit.borrow_mut().order = ticket.0;
                    }
                    op.steps.push_front(Step::Emit(Event::LightOn {
                        light: id,
                        owner: n.owner,
                        positioned: n.y.is_some(),
                    }));
                    return Some(Action::LightAdded {
                        id,
                        group: group.borrow().id,
                        midi: n.midi,
                        x,
                        y,
                        velocity: n.velocity,
                    });
                }
                Step::Unlight(note) => {
                    let n = note.borrow();
                    self.held.release(&n.midi);
                    op.steps.push_front(Step::Emit(Event::LightOff {
                        light: n.id,
                        midi: n.midi,
                    }));
                    return Some(Action::LightRemoved(n.midi));
                }
                Step::ReleaseStart(midi, owner, force, at) => {
                    op.steps
                        .push_front(Step::ReleaseLookup(midi, owner, force, at));
                    if !force {
                        op.steps
                            .push_front(Step::Emit(Event::Release { midi, owner }));
                    }
                }
                Step::ReleaseLookup(midi, owner, force, at) => {
                    if let Some(n) = self.light(midi) {
                        op.steps
                            .push_front(Step::ReleaseNext(n, owner, force, at, 0));
                    }
                }
                Step::ReleaseNext(note, owner, force, at, cursor) => {
                    let n = note.borrow();
                    let mut g = n.group.borrow_mut();
                    let voice = g
                        .voices
                        .iter()
                        .position(|v| v.order > cursor && (force || v.owner == owner))
                        .map(|i| g.voices.remove(i));
                    if let Some(v) = voice {
                        op.prepend(vec![
                            Step::Emit(Event::VoiceOff {
                                midi: n.midi,
                                owner: v.owner,
                                voice: v.id,
                                end: VoiceEnd::Release { at },
                            }),
                            Step::Yield(Action::ReleaseVoice(v.id)),
                            Step::ReleaseNext(note.clone(), owner, force, at, v.order),
                        ]);
                        return Some(Action::VoiceRemoved {
                            group: g.id,
                            owner: v.owner,
                        });
                    }
                    if g.voices.is_empty() {
                        op.steps.push_front(Step::Unlight(note.clone()));
                    }
                }
                Step::Drag(midi, x, y, voice, bend) => {
                    if let Some(voice) =
                        voice.filter(|id| self.voice_at(midi, Owner::Player) == Some(*id))
                    {
                        if let Some(n) = self.light(midi) {
                            let mut n = n.borrow_mut();
                            n.x = x;
                            n.y = y;
                        }
                        op.prepend(vec![
                            Step::Yield(Action::BendVoice(voice, bend)),
                            Step::Emit(Event::Bend { semitones: bend }),
                            Step::Emit(Event::Move { midi, x, y }),
                        ]);
                        return Some(Action::PositionChanged { midi, x, y });
                    }
                    op.steps.push_front(Step::Emit(Event::Move { midi, x, y }));
                }
                Step::Bend(midis, index, semitones) => {
                    if let Some(midi) = midis.get(index) {
                        let voice = self.voice_at(*midi, Owner::Player);
                        op.steps.push_front(Step::Bend(midis, index + 1, semitones));
                        if let Some(v) = voice {
                            return Some(Action::BendVoice(v, semitones));
                        }
                    } else {
                        op.steps.push_front(Step::Emit(Event::Bend { semitones }));
                    }
                }
                Step::BendStream(semitones) => {
                    op.steps.push_front(Step::BendStreamResult(semitones));
                    return Some(Action::NextBendTarget);
                }
                Step::BendStreamResult(semitones) => {
                    if let Reply::NextPitch(Some(midi)) = reply {
                        op.steps.push_front(Step::BendStream(semitones));
                        if let Some(v) = self.voice_at(midi, Owner::Player) {
                            return Some(Action::BendVoice(v, semitones));
                        }
                    } else {
                        op.steps.push_front(Step::Emit(Event::Bend { semitones }));
                    }
                }
                Step::PulseGate => {
                    op.steps.push_front(Step::PulseGateResult);
                    return Some(Action::PulseReady);
                }
                Step::PulseGateResult => {
                    if !matches!(reply, Reply::Ready(true)) {
                        op.steps.clear();
                    }
                }
                Step::PreparePulse(input) => {
                    let id = 48.5 + input.band * 4.0;
                    op.steps.push_front(Step::PutPulse(input));
                    if let Some(old) = self.pulses.iter().find(|p| p.id == id) {
                        op.steps.push_front(Step::Emit(Event::PulseCut { id }));
                        return Some(Action::ClearTimer(old.token));
                    }
                }
                Step::PutPulse(input) => {
                    let token = self.identity();
                    let id = 48.5 + input.band * 4.0;
                    let order = self.order();
                    let mut pulse = Pulse { token, id, order };
                    if let Some(i) = self.pulses.iter().position(|p| p.id == id) {
                        pulse.order = self.pulses[i].order;
                        self.pulses[i] = pulse;
                    } else {
                        self.pulses.push(pulse);
                    }
                    let velocity = if input.energy.is_nan() {
                        f64::NAN
                    } else {
                        input.energy.clamp(0.04, 0.85)
                    };
                    op.prepend(vec![
                        Step::Yield(Action::StartTimer {
                            token,
                            id,
                            delay_ms: PULSE_MS,
                        }),
                        Step::Emit(Event::PulseOn {
                            token,
                            id,
                            velocity,
                        }),
                    ]);
                    return Some(Action::PulseAdded {
                        token,
                        id,
                        x: input.x,
                        y: input.y,
                        velocity,
                    });
                }
                Step::Expire(id) => {
                    self.pulses.retain(|p| p.id != id);
                    op.steps.push_front(Step::Emit(Event::PulseOff { id }));
                    return Some(Action::PulseRemoved(id));
                }
                Step::ClearNext(cursor) => {
                    if let Some(p) = self.pulses.iter().find(|p| p.order > cursor) {
                        op.prepend(vec![
                            Step::Emit(Event::PulseOff { id: p.id }),
                            Step::ClearNext(p.order),
                        ]);
                        return Some(Action::ClearTimer(p.token));
                    } else {
                        op.steps.push_front(Step::ClearFinish);
                    }
                }
                Step::ClearFinish => {
                    self.pulses.clear();
                    return Some(Action::PulsesCleared);
                }
            }
        }
        None
    }
}
