//! Portable note ownership and synchronous lifecycle. A host executes one action
//! at a time, then resumes the operation. No Rust borrow crosses a host callback:
//! a callback may reenter the bus or throw, leaving the already-performed state.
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
    /// The bass that follows the chords (desktop host). Its notes never enter
    /// the bus's pitch groups either: the player's are left as they are.
    Bass,
}
impl Owner {
    fn number(self) -> u32 {
        match self {
            Self::Player => 0,
            Self::Demo => 1,
            Self::Loop(None) => 2,
            Self::Loop(Some(t)) => t + 3,
            Self::Drums => u32::MAX,
            Self::Bass => u32::MAX - 1,
        }
    }
    fn from_number(n: u32) -> Self {
        match n {
            0 => Self::Player,
            1 => Self::Demo,
            2 => Self::Loop(None),
            u32::MAX => Self::Drums,
            0xffff_fffe => Self::Bass,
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
/// A host that runs one operation at a time keeps one and starts each command
/// in it ([`NoteBus::begin_in`]): its storage is reused, so running a command
/// allocates nothing.
pub struct Operation {
    steps: VecDeque<Step>,
    note: Option<Note>,
    previous: Option<Lit>,
    group: Option<Voices>,
    voice: VoiceId,
}
/// An operation with no storage yet (nothing allocated until it runs).
impl Default for Operation {
    fn default() -> Self {
        Self::blank(0)
    }
}
impl Operation {
    fn blank(capacity: usize) -> Self {
        Self {
            steps: VecDeque::with_capacity(capacity),
            note: None,
            previous: None,
            group: None,
            voice: 0,
        }
    }
    fn prepend<const K: usize>(&mut self, steps: [Step; K]) {
        for step in steps.into_iter().rev() {
            self.steps.push_front(step);
        }
    }
}

/// Lights and voice groups the bus makes ahead, beyond its voice cap: a lit
/// pitch holds at least one voice, and the cap keeps the held voices at
/// `max_voices` (one more for a moment, while a note past the cap is
/// placed); the rest cover the ones an operation still holds after its
/// pitch went dark (a retrigger's previous light). Past them a cell is
/// made, as before: nothing is refused.
const SPARE_CELLS: usize = 8;
/// Owners one pitch's group holds before its storage grows (the player,
/// the song's tracks, Recall and an audition).
const GROUP_VOICES: usize = crate::config::TRACK_COUNT + 3;

/// Shared cells (`Rc<RefCell<T>>`) kept for reuse: a cell nothing else
/// holds (its count is one, the pool's) is free. An operation that still
/// holds one keeps it out of reuse, so a held cell is never another's.
struct Cells<T> {
    cells: Vec<Rc<RefCell<T>>>,
}
impl<T> Cells<T> {
    fn new(count: usize, make: impl Fn() -> T) -> Self {
        let mut cells = Vec::with_capacity(count * 2);
        for _ in 0..count {
            cells.push(Rc::new(RefCell::new(make())));
        }
        Self { cells }
    }
    /// A free cell, set by `set`; made (an allocation) when none is free.
    fn take(&mut self, set: impl FnOnce(&mut T), make: impl FnOnce() -> T) -> Rc<RefCell<T>> {
        if let Some(cell) = self.cells.iter().find(|c| Rc::strong_count(c) == 1) {
            set(&mut cell.borrow_mut());
            return cell.clone();
        }
        let cell = Rc::new(RefCell::new(make()));
        self.cells.push(cell.clone());
        cell
    }
}

pub struct NoteBus {
    /// The lit pitches, in the shared held-note registry: a pitch lit again
    /// while lit keeps its place, a release always removes it.
    held: HeldNotes<f64, Lit>,
    pulses: Vec<Pulse>,
    destinations: Vec<DestinationId>,
    max_voices: usize,
    protect_player: bool,
    next: u32,
    order: u64,
    /// Lights and groups made ahead ([`SPARE_CELLS`]).
    lights: Cells<Light>,
    groups: Cells<Group>,
    /// The group a free light points at, so a group it held is free.
    unused: Voices,
}
impl NoteBus {
    /// A bus holding `max_voices` voices before its cap lets the oldest
    /// pitch go. Its lights, groups and held registry are made ahead for
    /// that many voices: below the cap, a note on or off allocates nothing.
    pub fn new(max_voices: usize) -> Self {
        let cells = max_voices + SPARE_CELLS;
        let group = || Group {
            id: 0,
            next: 0,
            voices: Vec::with_capacity(GROUP_VOICES),
        };
        let unused = Rc::new(RefCell::new(group()));
        let lights = {
            let unused = unused.clone();
            Cells::new(cells, move || Light {
                id: 0,
                midi: 0.0,
                group: unused.clone(),
                x: 0.0,
                y: 0.0,
                order: 0,
            })
        };
        Self {
            held: HeldNotes::with_capacity(cells),
            pulses: Vec::new(),
            destinations: Vec::new(),
            max_voices,
            protect_player: false,
            next: 1,
            order: 0,
            lights,
            groups: Cells::new(cells, group),
            unused,
        }
    }
    /// Desktop and web playback share this policy, each with its own limit.
    /// When the player and song compete for a slot, release one backing voice through its normal
    /// envelope. Keep the usual oldest-pitch rule for song-only, player-only
    /// or no eligible backing voice. Never take the incoming pitch.
    pub fn for_playback(max_voices: usize) -> Self {
        let mut bus = Self::new(max_voices);
        bus.protect_player = true;
        bus
    }
    /// Called only at the cap. Prefer the most doubled pitch, so the note
    /// remains audible on its other parts. Ties go to the oldest lit pitch,
    /// then its earliest remaining backing voice. A pedal-held key is still
    /// owned by the player. Scan the bounded registry without a scratch list.
    fn backing_voice(&self, incoming: Note) -> Option<(f64, Owner)> {
        if !self.protect_player {
            return None;
        }
        match incoming.owner {
            Owner::Player => {}
            Owner::Loop(Some(_))
                if self.held.values().any(|lit| {
                    lit.borrow()
                        .group
                        .borrow()
                        .voices
                        .iter()
                        .any(|v| v.owner == Owner::Player)
                }) => {}
            _ => return None,
        }
        let mut best = None;
        let mut layers = 0;
        for light in self.held.values() {
            let pitch = light.borrow();
            let group = pitch.group.borrow();
            if pitch.midi != incoming.midi && group.voices.len() > layers {
                if let Some(v) = group.voices.iter().find(|v| {
                    matches!(v.owner, Owner::Loop(Some(_)))
                        && incoming.voice != Some(v.id)
                        && !self.shared_voice(pitch.midi, v)
                }) {
                    best = Some((pitch.midi, v.owner));
                    layers = group.voices.len();
                }
            }
        }
        best
    }
    /// Mono legato can put several keys, including the player's, on one
    /// renderer voice. Releasing such a voice would cut them all.
    fn shared_voice(&self, midi: f64, voice: &Voice) -> bool {
        self.held.values().any(|lit| {
            let pitch = lit.borrow();
            let group = pitch.group.borrow();
            group.voices.iter().any(|other| {
                other.id == voice.id && (other.owner != voice.owner || pitch.midi != midi)
            })
        })
    }
    /// An operation whose storage holds what a command of this bus needs
    /// (a release of every lit pitch, each subscriber's call): keep it and
    /// start each command in it with [`Self::begin_in`].
    pub fn operation(&self) -> Operation {
        Operation::blank(2 * (self.max_voices + SPARE_CELLS) + 4 * self.destinations.len() + 16)
    }
    /// A new group for a pitch lit afresh: a free one, emptied.
    fn new_group(&mut self, id: u32) -> Voices {
        // A free light no longer holds the group it lit.
        for light in &self.lights.cells {
            if Rc::strong_count(light) == 1 && !Rc::ptr_eq(&light.borrow().group, &self.unused) {
                light.borrow_mut().group = self.unused.clone();
            }
        }
        self.groups.take(
            |g| {
                g.id = id;
                g.next = 0;
                g.voices.clear();
            },
            || Group {
                id,
                next: 0,
                voices: Vec::with_capacity(GROUP_VOICES),
            },
        )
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
    /// Song tracks moved (a track before them was removed, or its undo):
    /// every held voice of `Loop(Some(from))` is `Loop(Some(to))`'s from
    /// now on, for each `(from, to)` at once, so the moved track's key-up
    /// finds it. Nothing sounds, stops or strikes: the voice plays on.
    pub fn move_tracks(&mut self, moves: &[(u32, u32)]) {
        for light in self.held.values() {
            let light = light.borrow();
            for voice in light.group.borrow_mut().voices.iter_mut() {
                if let Owner::Loop(Some(track)) = voice.owner {
                    if let Some(&(_, to)) = moves.iter().find(|(from, _)| *from == track) {
                        voice.owner = Owner::Loop(Some(to));
                    }
                }
            }
        }
    }
    pub fn begin(&self, command: Command) -> Operation {
        let mut op = Operation::blank(0);
        self.begin_in(&mut op, command);
        op
    }
    /// Start `command` in `op`, whatever it held before (its storage kept):
    /// the same operation [`Self::begin`] makes.
    pub fn begin_in(&self, op: &mut Operation, command: Command) {
        op.steps.clear();
        op.note = None;
        op.previous = None;
        op.group = None;
        op.voice = 0;
        let steps = &mut op.steps;
        match command {
            Command::On(note) => {
                op.note = Some(note);
                steps.push_back(Step::Emit(Event::Request(note)));
                steps.push_back(Step::Gate);
            }
            Command::Off { midi, owner, at } => {
                steps.push_back(Step::ReleaseStart(midi, owner, false, at))
            }
            Command::ReleaseAll { keep_playback } => {
                for n in self.held.values() {
                    steps.push_back(Step::ReleaseStart(
                        n.borrow().midi,
                        Owner::Player,
                        !keep_playback,
                        None,
                    ));
                }
            }
            Command::Drag {
                midi,
                x,
                y,
                voice,
                bend,
            } => {
                steps.push_back(Step::Emit(Event::Drag));
                steps.push_back(Step::Drag(midi, x, y, voice, bend));
            }
            Command::Bend { midis, semitones } => steps.push_back(Step::Bend(midis, 0, semitones)),
            Command::BendStream { semitones } => steps.push_back(Step::BendStream(semitones)),
            Command::Signal(signal) => steps.push_back(Step::Emit(match signal {
                Signal::KeyUp => Event::KeyUp,
                Signal::Pedal => Event::Pedal,
                Signal::Control => Event::Control,
            })),
            Command::Pulse(input) => {
                steps.push_back(Step::PulseGate);
                steps.push_back(Step::PreparePulse(input));
            }
            Command::ExpirePulse(id) => steps.push_back(Step::Expire(id)),
            Command::ClearPulses => steps.push_back(Step::ClearNext(0)),
        }
    }
    pub fn advance(&mut self, op: &mut Operation, reply: Reply) -> Option<Action> {
        while let Some(step) = op.steps.pop_front() {
            match step {
                Step::Yield(action) => return Some(action),
                Step::Call(id, emission, e) => return Some(Action::Call(id, emission, e)),
                Step::Emit(e) => {
                    // One call per subscriber, in order (reversed for the
                    // hooks that unwind), ahead of the rest.
                    let reverse = e.hook().reverse();
                    let emission = self.identity();
                    let count = self.destinations.len();
                    for k in 0..count {
                        let i = if reverse { k } else { count - 1 - k };
                        op.steps
                            .push_front(Step::Call(self.destinations[i], emission, e.clone()));
                    }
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
                    op.prepend([Step::Emit(Event::Press(n)), Step::PrepareOn]);
                }
                Step::PrepareOn => {
                    let n = op.note.unwrap();
                    op.previous = self.light(n.midi);
                    let group = op
                        .previous
                        .as_ref()
                        .map(|p| p.borrow().group.clone())
                        .unwrap_or_else(|| {
                            let id = self.identity();
                            self.new_group(id)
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
                        op.prepend([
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
                        if let Some((midi, owner)) = self.backing_voice(n) {
                            // End that voice only. As for a forced pitch release,
                            // do not emit a physical key-up to the recorder.
                            op.prepend([
                                Step::ReleaseLookup(midi, owner, false, None),
                                Step::Cap(cursor),
                            ]);
                            continue;
                        }
                        self.held.after(Ticket(cursor)).map(|e| e.value.clone())
                    } else {
                        None
                    };
                    if let Some(p) = next {
                        let p = p.borrow();
                        if p.midi == n.midi {
                            op.steps.push_front(Step::Cap(p.order));
                        } else {
                            op.prepend([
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
                    op.prepend([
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
                        op.prepend([Step::Unlight(previous), Step::Position]);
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
                    let light = || Light {
                        id,
                        midi: n.midi,
                        group: group.clone(),
                        x,
                        y,
                        order: 0,
                    };
                    let lit = self.lights.take(|l| *l = light(), &light);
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
                        op.prepend([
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
                        op.prepend([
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
                    op.prepend([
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
                        op.prepend([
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
        // Finished: what it held goes back to the bus's cells.
        op.previous = None;
        op.group = None;
        None
    }
}

// Numeric WebAssembly adapter only. Native callers use NoteBus/Command/Action
// above directly, without a global registry or knowledge of the C ABI.
struct Entry {
    bus: u32,
    operation: Operation,
    action: Option<Action>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    buses: BTreeMap<u32, NoteBus>,
    operations: BTreeMap<u32, Entry>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
    fn begin(&mut self, bus: u32, command: Command) -> u32 {
        let Some(b) = self.buses.get(&bus) else {
            return 0;
        };
        let operation = b.begin(command);
        let id = self.id();
        self.operations.insert(
            id,
            Entry {
                bus,
                operation,
                action: None,
            },
        );
        id
    }
}
thread_local! { static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default()); }
#[no_mangle]
pub extern "C" fn note_bus_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_bus_new(max_voices: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.buses.insert(id, NoteBus::new(max_voices as usize));
        id
    })
}
#[no_mangle]
pub extern "C" fn note_bus_free(bus: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.buses.remove(&bus);
        r.operations.retain(|_, o| o.bus != bus);
    });
}
#[no_mangle]
pub extern "C" fn note_bus_subscribe(bus: u32, id: u32) {
    REGISTRY.with(|r| {
        if let Some(b) = r.borrow_mut().buses.get_mut(&bus) {
            b.subscribe(id)
        }
    });
}
#[no_mangle]
pub extern "C" fn note_bus_unsubscribe(bus: u32, id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut()
            .buses
            .get_mut(&bus)
            .map_or(0, |b| u32::from(b.unsubscribe(id)))
    })
}
#[no_mangle]
pub extern "C" fn note_bus_count(bus: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .buses
            .get(&bus)
            .map_or(0, |b| b.held_voices() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_bus_voice(bus: u32, midi: f64, owner: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .buses
            .get(&bus)
            .and_then(|b| b.voice_at(midi, Owner::from_number(owner)))
            .unwrap_or(0)
    })
}
#[no_mangle]
pub extern "C" fn note_bus_on(
    bus: u32,
    source: u32,
    track: f64,
    midi: f64,
    velocity: f64,
    x: f64,
    y: f64,
    voice: u32,
) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().begin(
            bus,
            Command::On(Note {
                midi,
                velocity,
                owner: Owner::for_source(
                    Source::from_number(source),
                    if track.is_nan() {
                        None
                    } else {
                        Some(track as u32)
                    },
                ),
                x: if x.is_nan() { None } else { Some(x) },
                y: if y.is_nan() { None } else { Some(y) },
                voice: if voice == 0 { None } else { Some(voice) },
            }),
        )
    })
}
#[no_mangle]
pub extern "C" fn note_bus_off(bus: u32, source: u32, track: f64, midi: f64, at: f64) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().begin(
            bus,
            Command::Off {
                midi,
                owner: Owner::for_source(
                    Source::from_number(source),
                    if track.is_nan() {
                        None
                    } else {
                        Some(track as u32)
                    },
                ),
                at: if at.is_nan() { None } else { Some(at) },
            },
        )
    })
}
#[no_mangle]
pub extern "C" fn note_bus_release_all(bus: u32, keep: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().begin(
            bus,
            Command::ReleaseAll {
                keep_playback: keep != 0,
            },
        )
    })
}
#[no_mangle]
pub extern "C" fn note_bus_drag(bus: u32, midi: f64, x: f64, y: f64, voice: u32, bend: f64) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().begin(
            bus,
            Command::Drag {
                midi,
                x,
                y,
                voice: if voice == 0 { None } else { Some(voice) },
                bend,
            },
        )
    })
}
#[no_mangle]
pub extern "C" fn note_bus_bend(bus: u32, semitones: f64) -> u32 {
    REGISTRY.with(|r| r.borrow_mut().begin(bus, Command::BendStream { semitones }))
}
#[no_mangle]
pub extern "C" fn note_bus_signal(bus: u32, hook: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().begin(
            bus,
            Command::Signal(match hook {
                11 => Signal::KeyUp,
                12 => Signal::Pedal,
                _ => Signal::Control,
            }),
        )
    })
}
#[no_mangle]
pub extern "C" fn note_bus_pulse(bus: u32, band: f64, energy: f64, x: f64, y: f64) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut()
            .begin(bus, Command::Pulse(PulseInput { band, energy, x, y }))
    })
}
#[no_mangle]
pub extern "C" fn note_bus_expire(bus: u32, id: f64) -> u32 {
    REGISTRY.with(|r| r.borrow_mut().begin(bus, Command::ExpirePulse(id)))
}
#[no_mangle]
pub extern "C" fn note_bus_clear_pulses(bus: u32) -> u32 {
    REGISTRY.with(|r| r.borrow_mut().begin(bus, Command::ClearPulses))
}
#[no_mangle]
pub extern "C" fn note_bus_drop_operation(op: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&op);
    });
}
#[no_mangle]
pub extern "C" fn note_bus_step(op: u32, first: f64, second: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(mut e) = r.operations.remove(&op) else {
            return 0;
        };
        let reply = match e.action.as_ref() {
            Some(Action::Ready | Action::PulseReady) => Reply::Ready(first != 0.0),
            Some(Action::BuildVoice(_)) => Reply::Voice(first as u32),
            Some(Action::Position(_)) => Reply::Position {
                x: first,
                y: second,
            },
            Some(Action::NextBendTarget) => {
                Reply::NextPitch(if first != 0.0 { Some(second) } else { None })
            }
            _ => Reply::None,
        };
        e.action = r
            .buses
            .get_mut(&e.bus)
            .and_then(|b| b.advance(&mut e.operation, reply));
        let code = e.action.as_ref().map_or(0, |a| encode(a)[0] as u32);
        r.operations.insert(op, e);
        code
    })
}
#[no_mangle]
pub extern "C" fn note_bus_action(op: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&op)
            .and_then(|e| e.action.as_ref())
            .and_then(|a| encode(a).get(field as usize).copied())
            .unwrap_or(f64::NAN)
    })
}
fn encode(action: &Action) -> [f64; 10] {
    let mut out = [f64::NAN; 10];
    let mut put = |values: &[f64]| out[..values.len()].copy_from_slice(values);
    match action {
        Action::Call(id, emission, e) => {
            put(&[1.0, e.hook() as u32 as f64, f64::from(*id)]);
            let mut args = [f64::NAN; 6];
            let mut fields = |values: &[f64]| args[..values.len()].copy_from_slice(values);
            match e {
                Event::Press(n) => fields(&[f64::from(n.owner.number())]),
                Event::Release { midi, owner } => fields(&[*midi, f64::from(owner.number())]),
                Event::VoiceOn {
                    midi,
                    owner,
                    voice,
                    velocity,
                } => fields(&[
                    *midi,
                    f64::from(owner.number()),
                    f64::from(*voice),
                    *velocity,
                ]),
                Event::VoiceOff {
                    midi,
                    owner,
                    voice,
                    end,
                } => {
                    let (at, scheduled) = match end {
                        VoiceEnd::Retrigger => (f64::NAN, 0.0),
                        VoiceEnd::Release { at } => (at.unwrap_or(f64::NAN), 1.0),
                    };
                    fields(&[
                        *midi,
                        f64::from(owner.number()),
                        f64::from(*voice),
                        0.0,
                        at,
                        scheduled,
                    ]);
                }
                Event::LightOn {
                    light,
                    owner,
                    positioned,
                } => fields(&[
                    f64::from(*light),
                    f64::from(owner.number()),
                    f64::from(u8::from(*positioned)),
                ]),
                Event::LightOff { light, midi } => fields(&[f64::from(*light), *midi]),
                Event::Bend { semitones } => fields(&[*semitones]),
                Event::Move { midi, x, y } => fields(&[*midi, *x, *y]),
                Event::PulseOn {
                    token,
                    id,
                    velocity,
                } => fields(&[f64::from(*token), *id, *velocity]),
                Event::PulseCut { id } | Event::PulseOff { id } => fields(&[*id]),
                Event::Request(_) | Event::Drag | Event::KeyUp | Event::Pedal | Event::Control => {}
            }
            out[3..9].copy_from_slice(&args);
            out[9] = f64::from(*emission);
        }
        Action::Ready => put(&[2.0]),
        Action::BuildVoice(n) => put(&[3.0, n.midi, f64::from(n.owner.number()), n.velocity]),
        Action::ReleaseVoice(v) => put(&[4.0, f64::from(*v)]),
        Action::VoiceAdded {
            group,
            owner,
            voice,
        } => put(&[
            5.0,
            f64::from(*group),
            f64::from(owner.number()),
            f64::from(*voice),
        ]),
        Action::VoiceRemoved { group, owner } => {
            put(&[6.0, f64::from(*group), f64::from(owner.number())])
        }
        Action::LightAdded {
            id,
            group,
            midi,
            x,
            y,
            velocity,
        } => put(&[
            7.0,
            f64::from(*id),
            f64::from(*group),
            *midi,
            *x,
            *y,
            *velocity,
        ]),
        Action::LightRemoved(m) => put(&[8.0, *m]),
        Action::Position(m) => put(&[9.0, *m]),
        Action::PositionChanged { midi, x, y } => put(&[10.0, *midi, *x, *y]),
        Action::BendVoice(v, b) => put(&[11.0, f64::from(*v), *b]),
        Action::PulseReady => put(&[12.0]),
        Action::ClearTimer(t) => put(&[13.0, f64::from(*t)]),
        Action::PulseAdded {
            token,
            id,
            x,
            y,
            velocity,
        } => put(&[14.0, f64::from(*token), *id, *x, *y, *velocity]),
        Action::StartTimer {
            token,
            id,
            delay_ms,
        } => put(&[15.0, f64::from(*token), *id, f64::from(*delay_ms)]),
        Action::PulseRemoved(id) => put(&[16.0, *id]),
        Action::PulsesCleared => put(&[17.0]),
        Action::NextBendTarget => put(&[18.0]),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(bus: &mut NoteBus, command: Command, voice: &mut u32) -> Vec<Action> {
        let mut op = bus.begin(command);
        let mut reply = Reply::None;
        let mut out = Vec::new();
        while let Some(a) = bus.advance(&mut op, reply) {
            reply = Reply::None;
            match &a {
                Action::Ready | Action::PulseReady => reply = Reply::Ready(true),
                Action::BuildVoice(_) => {
                    *voice += 1;
                    reply = Reply::Voice(*voice)
                }
                Action::Position(_) => reply = Reply::Position { x: 0.5, y: 0.4 },
                _ => {}
            }
            out.push(a);
        }
        out
    }
    fn note(midi: f64, owner: Owner) -> Command {
        Command::On(Note {
            midi,
            owner,
            velocity: 0.7,
            x: None,
            y: None,
            voice: None,
        })
    }
    #[test]
    fn owners_layer_and_release_independently() {
        let mut b = NoteBus::new(32);
        let mut v = 0;
        run(&mut b, note(60.0, Owner::Player), &mut v);
        run(&mut b, note(60.0, Owner::Demo), &mut v);
        assert_eq!(b.held_voices(), 2);
        run(
            &mut b,
            Command::Off {
                midi: 60.0,
                owner: Owner::Player,
                at: None,
            },
            &mut v,
        );
        assert_eq!(b.voice_at(60.0, Owner::Demo), Some(2));
    }
    #[test]
    fn cap_evicts_oldest_pitch_but_never_incoming_pitch() {
        let mut b = NoteBus::new(2);
        let mut v = 0;
        run(&mut b, note(60.0, Owner::Player), &mut v);
        run(&mut b, note(60.0, Owner::Demo), &mut v);
        run(&mut b, note(60.0, Owner::Loop(Some(0))), &mut v);
        assert_eq!(b.held_voices(), 3);
        run(&mut b, note(62.0, Owner::Player), &mut v);
        assert_eq!(b.held_voices(), 1);
        assert_eq!(b.voice_at(60.0, Owner::Player), None);
    }
    #[test]
    fn a_live_entry_costs_only_one_doubled_backing_voice() {
        use Owner::{Loop, Player};
        let mut b = NoteBus::for_playback(4);
        b.subscribe(1);
        let mut v = 0;
        for (key, owner) in [
            (36., Loop(Some(0))),
            (60., Loop(Some(1))),
            (60., Loop(Some(2))),
            (67., Loop(Some(3))),
        ] {
            run(&mut b, note(key, owner), &mut v);
        }
        let on = run(&mut b, note(67., Player), &mut v);
        assert!(!on
            .iter()
            .any(|a| matches!(a, Action::Call(_, _, Event::Release { .. }))));
        assert_eq!(b.held_voices(), 4);
        assert_eq!(b.voice_at(36., Loop(Some(0))), Some(1));
        assert_eq!(b.voice_at(60., Loop(Some(1))), None);
        assert_eq!(b.voice_at(60., Loop(Some(2))), Some(3));
        assert_eq!(b.voice_at(67., Loop(Some(3))), Some(4));
        assert_eq!(b.voice_at(67., Player), Some(5));

        // The sacrificed part's later key-up cannot cut the surviving part.
        // A player retrigger at capacity reuses its slot; a subsequent
        // backing key-up on that pitch must leave the new live key alone.
        let off = |midi, track| Command::Off {
            midi,
            owner: Loop(Some(track)),
            at: None,
        };
        run(&mut b, off(60., 1), &mut v);
        run(&mut b, note(67., Player), &mut v);
        assert_eq!(b.held_voices(), 4);
        run(&mut b, off(67., 3), &mut v);
        assert_eq!(b.voice_at(60., Loop(Some(2))), Some(3));
        assert_eq!(b.voice_at(67., Player), Some(6));
        run(
            &mut b,
            Command::ReleaseAll {
                keep_playback: false,
            },
            &mut v,
        );
        assert_eq!(b.held_voices(), 0);
    }

    #[test]
    fn the_cap_skips_a_backing_key_sharing_a_legato_voice_with_the_player() {
        let mut b = NoteBus::for_playback(4);
        let mut v = 0;
        run(&mut b, note(36., Owner::Player), &mut v);
        // A mono track took the player's voice over for another pitch.
        let mut slide = note(38., Owner::Loop(Some(0)));
        if let Command::On(n) = &mut slide {
            n.voice = Some(1);
        }
        run(&mut b, slide, &mut v);
        run(&mut b, note(39., Owner::Loop(None)), &mut v); // Recall
        run(&mut b, note(60., Owner::Loop(Some(1))), &mut v);
        let on = run(&mut b, note(72., Owner::Loop(Some(2))), &mut v);
        assert!(!on.iter().any(|a| matches!(a, Action::ReleaseVoice(1))));
        assert_eq!(b.voice_at(36., Owner::Player), Some(1));
        assert_eq!(b.voice_at(38., Owner::Loop(Some(0))), Some(1));
        assert_eq!(b.voice_at(39., Owner::Loop(None)), Some(2));
        assert_eq!(b.voice_at(60., Owner::Loop(Some(1))), None);
        assert_eq!(b.held_voices(), 4);
    }

    #[test]
    fn playback_keeps_the_original_cap_for_player_only_and_song_only() {
        for player in [false, true] {
            let mut b = NoteBus::for_playback(32);
            let mut v = 0;
            for i in 0..33 {
                let (key, owner) = if player {
                    (36. + f64::from(i), Owner::Player)
                } else {
                    (36. + f64::from(i / 2), Owner::Loop(Some(i % 2)))
                };
                run(&mut b, note(key, owner), &mut v);
            }
            // The oldest pitch is one live voice, or two song voices.
            assert_eq!(b.held_voices(), if player { 32 } else { 31 });
            assert!(b.light(36.).is_none());
            assert!(b.light(37.).is_some());
        }
    }

    #[test]
    fn hooks_have_forward_setup_reverse_teardown() {
        let mut b = NoteBus::new(32);
        b.subscribe(10);
        b.subscribe(20);
        let mut v = 0;
        let on = run(&mut b, note(60.0, Owner::Player), &mut v);
        let off = run(
            &mut b,
            Command::Off {
                midi: 60.0,
                owner: Owner::Player,
                at: None,
            },
            &mut v,
        );
        let ids = |actions: Vec<Action>, hook| {
            actions
                .into_iter()
                .filter_map(|a| match a {
                    Action::Call(id, _, e) if e.hook() == hook => Some(id),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(on, Hook::LightOn), vec![10, 20]);
        assert_eq!(ids(off, Hook::LightOff), vec![20, 10]);
    }

    /// Random commands of every kind on a few pitches and owners (so
    /// retriggers, the cap, takeovers by the player and the song's notes
    /// collide), with operations interleaved as reentrant callbacks may
    /// interleave them (several in flight, any advanced next), some ready
    /// gates refused: the bus with its storage made ahead answers every step
    /// exactly as the bus it replaced (`note_bus_reference`, 019dd91e).
    #[test]
    fn storage_made_ahead_answers_as_the_bus_it_replaced() {
        use crate::note_bus_reference as r;
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let owners = [
            (Owner::Player, r::Owner::Player),
            (Owner::Demo, r::Owner::Demo),
            (Owner::Loop(None), r::Owner::Loop(None)),
            (Owner::Loop(Some(0)), r::Owner::Loop(Some(0))),
            (Owner::Loop(Some(2)), r::Owner::Loop(Some(2))),
        ];
        let mut steps = 0;
        for case in 0..240 {
            let max = [2usize, 3, 8, 32][case % 4];
            let (mut a, mut b) = (NoteBus::new(max), r::NoteBus::new(max));
            for d in 0..(case % 3) as u32 {
                a.subscribe(d + 1);
                b.subscribe(d + 1);
            }
            // In flight: (ours, theirs, the reply each is owed).
            let mut ops: Vec<(Operation, r::Operation, Reply, r::Reply)> = Vec::new();
            let mut kept = a.operation();
            let mut voice = 0u32;
            for _ in 0..400 {
                if ops.len() < 3 && (ops.is_empty() || next(4) == 0) {
                    let midi = 58.0 + next(6) as f64;
                    let (o, ro) = owners[next(owners.len() as u64) as usize];
                    let (command, theirs) = match next(11) {
                        0..=3 => {
                            let given = (next(4) == 0).then(|| {
                                voice += 1;
                                1000 + voice
                            });
                            let (x, y) = (next(3) == 0).then_some((0.25, 0.75)).unzip();
                            (
                                Command::On(Note {
                                    midi,
                                    velocity: 0.6,
                                    owner: o,
                                    x,
                                    y,
                                    voice: given,
                                }),
                                r::Command::On(r::Note {
                                    midi,
                                    velocity: 0.6,
                                    owner: ro,
                                    x,
                                    y,
                                    voice: given,
                                }),
                            )
                        }
                        4..=6 => {
                            let at = (next(2) == 0).then_some(1.5);
                            (
                                Command::Off { midi, owner: o, at },
                                r::Command::Off {
                                    midi,
                                    owner: ro,
                                    at,
                                },
                            )
                        }
                        7 => {
                            let keep = next(2) == 0;
                            (
                                Command::ReleaseAll {
                                    keep_playback: keep,
                                },
                                r::Command::ReleaseAll {
                                    keep_playback: keep,
                                },
                            )
                        }
                        8 => {
                            let v = Some(next(8) as u32 + 1);
                            (
                                Command::Drag {
                                    midi,
                                    x: 0.3,
                                    y: 0.6,
                                    voice: v,
                                    bend: 0.5,
                                },
                                r::Command::Drag {
                                    midi,
                                    x: 0.3,
                                    y: 0.6,
                                    voice: v,
                                    bend: 0.5,
                                },
                            )
                        }
                        9 => (
                            Command::Bend {
                                midis: vec![midi, 60.0],
                                semitones: -1.0,
                            },
                            r::Command::Bend {
                                midis: vec![midi, 60.0],
                                semitones: -1.0,
                            },
                        ),
                        _ => {
                            let band = next(3) as f64;
                            let input = PulseInput {
                                band,
                                energy: 0.5,
                                x: 0.1,
                                y: 0.2,
                            };
                            let theirs = r::PulseInput {
                                band,
                                energy: 0.5,
                                x: 0.1,
                                y: 0.2,
                            };
                            match next(3) {
                                0 => (Command::Pulse(input), r::Command::Pulse(theirs)),
                                1 => (
                                    Command::ExpirePulse(48.5 + band * 4.0),
                                    r::Command::ExpirePulse(48.5 + band * 4.0),
                                ),
                                _ => (Command::ClearPulses, r::Command::ClearPulses),
                            }
                        }
                    };
                    // One at a time: the kept operation (a host's); nested:
                    // a fresh one (the browser adapter's).
                    let ours = if ops.is_empty() {
                        a.begin_in(&mut kept, command);
                        std::mem::replace(&mut kept, Operation::blank(0))
                    } else {
                        a.begin(command)
                    };
                    ops.push((ours, b.begin(theirs), Reply::None, r::Reply::None));
                }
                let n = next(ops.len() as u64) as usize;
                let (op, theirs, reply, their_reply) = &mut ops[n];
                let (x, y) = (a.advance(op, *reply), b.advance(theirs, *their_reply));
                steps += 1;
                assert_eq!(format!("{x:?}"), format!("{y:?}"), "case {case}");
                (*reply, *their_reply) = match &x {
                    Some(Action::Ready) | Some(Action::PulseReady) => {
                        let ready = next(5) != 0;
                        (Reply::Ready(ready), r::Reply::Ready(ready))
                    }
                    Some(Action::BuildVoice(_)) => {
                        voice += 1;
                        (Reply::Voice(voice), r::Reply::Voice(voice))
                    }
                    Some(Action::Position(_)) => (
                        Reply::Position { x: 0.5, y: 0.4 },
                        r::Reply::Position { x: 0.5, y: 0.4 },
                    ),
                    _ => (Reply::None, r::Reply::None),
                };
                if x.is_none() {
                    let (done, _, _, _) = ops.remove(n);
                    if done.steps.capacity() > 0 {
                        kept = done;
                    }
                }
                assert_eq!(a.held_voices(), b.held_voices());
                for m in 58..64 {
                    for (o, ro) in owners {
                        assert_eq!(a.voice_at(f64::from(m), o), b.voice_at(f64::from(m), ro));
                    }
                }
            }
        }
        assert!(steps > 50_000, "{steps} steps compared");
    }

    /// Below the cap, a host that keeps its operation runs the player's and
    /// the song's notes, retriggers, the cap and releases without
    /// allocating (counted in `rust/web-session/tests/allocations.rs`);
    /// here: the cells it reuses are the ones it made.
    #[test]
    fn a_kept_operation_reuses_the_cells_made_ahead() {
        let mut b = NoteBus::new(4);
        b.subscribe(1);
        let mut op = b.operation();
        let (lights, groups) = (b.lights.cells.len(), b.groups.cells.len());
        let mut v = 0;
        for k in 0..200 {
            let midi = 50.0 + f64::from(k % 9);
            let owner = if k % 3 == 0 {
                Owner::Player
            } else {
                Owner::Loop(Some(k % 2))
            };
            for command in [
                note(midi, owner),
                Command::Off {
                    midi: midi - 2.0,
                    owner,
                    at: None,
                },
            ] {
                b.begin_in(&mut op, command);
                let mut reply = Reply::None;
                while let Some(a) = b.advance(&mut op, reply) {
                    reply = match a {
                        Action::Ready => Reply::Ready(true),
                        Action::BuildVoice(_) => {
                            v += 1;
                            Reply::Voice(v)
                        }
                        _ => Reply::None,
                    };
                }
            }
        }
        assert!(b.held_voices() <= 5);
        assert_eq!(
            (b.lights.cells.len(), b.groups.cells.len()),
            (lights, groups)
        );
    }
}
