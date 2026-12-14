//! Portable score sequencer (the native audition tools play a score through it).
//! Hosts execute one action and resume the operation, so callbacks can reenter
//! without a Rust borrow spanning host code.
use crate::transport::TIMING;
use std::collections::VecDeque;
use std::rc::Rc;

pub type TimerId = u32;
pub type RequestId = u32;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ScoreEvent {
    pub beat: f64,
    pub on: bool,
    pub midi: f64,
    pub velocity: f64,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Score {
    pub bpm: f64,
    pub meter: Option<f64>,
    pub loop_beats: Option<f64>,
    pub events: Vec<ScoreEvent>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Loading,
    Playing,
    Finished,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct BeatGrid {
    pub start: f64,
    pub bpm: f64,
    pub meter: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Publication {
    pub state: State,
    pub elapsed: f64,
    pub duration: f64,
    pub load_failed: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    MissingLoopBoundary,
    EmptyScore,
}
#[derive(Clone, Debug)]
pub enum Action {
    ReadClock,
    ClearTimer(TimerId),
    NoteOn {
        midi: f64,
        velocity: f64,
        when: Option<f64>,
    },
    NoteOff {
        midi: f64,
        when: Option<f64>,
    },
    Cancel(f64),
    Publish(Publication),
    StartTimer {
        interval_ms: f64,
    },
    Fail(Error),
}
#[derive(Clone, Copy, Debug, Default)]
pub enum Reply {
    #[default]
    None,
    Clock(f64),
    Timer(Option<TimerId>),
}
pub enum Command {
    Stop {
        finished: bool,
    },
    Load,
    Prepared(Rc<Score>),
    LoadFailed,
    Tick,
    /// Release playback without publishing state to a UI being torn down.
    Shutdown,
}
#[derive(Clone)]
struct Held {
    midi: f64,
    velocity: f64,
    order: u64,
}
#[derive(Clone)]
struct Queued {
    when: f64,
    midi: f64,
    previous: Option<f64>,
    index: usize,
    cycle: f64,
}
#[derive(Clone)]
struct Tick {
    events: Rc<Score>,
    now: f64,
    spb: f64,
    horizon: f64,
}
enum Step {
    Stop(bool),
    ClearTimer,
    ClearTimerDone,
    Rewind,
    RewindClock,
    RewindCancel(f64),
    RewindDone(f64),
    Release {
        cursor: u64,
        finished: bool,
    },
    StopDone(bool),
    Load,
    Prepared(Rc<Score>),
    StartClock,
    LastClock,
    Playing,
    StartTimer,
    TimerDone,
    Failed,
    Publish(f64, bool),
    Tick,
    TickClock,
    Pass(Tick, usize),
    Events(Tick, usize, f64, f64),
    EndCycle(Tick, usize, Vec<f64>, usize, f64),
    CycleDone(Tick, usize),
    Emit {
        on: bool,
        midi: f64,
        velocity: f64,
        when: f64,
        now: f64,
        index: usize,
    },
    TickDone(Tick),
}
pub struct Operation {
    steps: VecDeque<Step>,
    result: Option<RequestId>,
    silent: bool,
}
impl Operation {
    pub fn request(&self) -> Option<RequestId> {
        self.result
    }
    fn prepend(&mut self, steps: impl IntoIterator<Item = Step>) {
        let steps: Vec<_> = steps.into_iter().collect();
        for step in steps.into_iter().rev() {
            self.steps.push_front(step);
        }
    }
}

pub struct Sequencer {
    looping: bool,
    lookahead: f64,
    interval_ms: f64,
    generation: RequestId,
    timer: Option<TimerId>,
    state: State,
    score: Option<Rc<Score>>,
    index: usize,
    start: f64,
    last_tick: f64,
    last_second: f64,
    cycle: f64,
    held: Vec<Held>,
    next_order: u64,
    queued: VecDeque<Queued>,
}
impl Sequencer {
    pub fn new(looping: bool, lookahead: f64, interval_ms: f64) -> Self {
        Self {
            looping,
            lookahead,
            interval_ms,
            generation: 0,
            timer: None,
            state: State::Idle,
            score: None,
            index: 0,
            start: 0.0,
            last_tick: 0.0,
            last_second: -1.0,
            cycle: 0.0,
            held: Vec::new(),
            next_order: 0,
            queued: VecDeque::new(),
        }
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn is_current(&self, request: RequestId) -> bool {
        request == self.generation
    }
    pub fn beat_grid(&self) -> Option<BeatGrid> {
        if self.state != State::Playing {
            return None;
        }
        let score = self.score.as_ref()?;
        let meter = score.meter.filter(|m| *m != 0.0 && !m.is_nan())?;
        Some(BeatGrid {
            start: self.start,
            bpm: score.bpm,
            meter,
        })
    }
    pub fn begin(&mut self, command: Command) -> Operation {
        let silent = matches!(&command, Command::Shutdown);
        let step = match command {
            Command::Stop { finished } => Step::Stop(finished),
            Command::Load => Step::Load,
            Command::Prepared(score) => Step::Prepared(score),
            Command::LoadFailed => Step::Failed,
            Command::Tick => Step::Tick,
            Command::Shutdown => Step::Stop(false),
        };
        Operation {
            steps: VecDeque::from([step]),
            result: None,
            silent,
        }
    }
    fn same_midi(a: f64, b: f64) -> bool {
        a == b || (a.is_nan() && b.is_nan())
    }
    fn held(&self, midi: f64) -> Option<&Held> {
        self.held.iter().find(|h| Self::same_midi(h.midi, midi))
    }
    fn set_held(&mut self, midi: f64, velocity: f64) {
        if let Some(h) = self.held.iter_mut().find(|h| Self::same_midi(h.midi, midi)) {
            h.velocity = velocity;
        } else {
            self.next_order += 1;
            self.held.push(Held {
                midi,
                velocity,
                order: self.next_order,
            });
        }
    }
    fn delete_held(&mut self, midi: f64) {
        self.held.retain(|h| !Self::same_midi(h.midi, midi));
    }
    fn next_held(&self, cursor: u64) -> Option<Held> {
        self.held.iter().find(|h| h.order > cursor).cloned()
    }
    fn loop_beats(&self) -> f64 {
        self.score
            .as_ref()
            .and_then(|s| s.loop_beats)
            .unwrap_or(f64::NAN)
    }
    fn publish(&self, elapsed: f64, load_failed: bool) -> Action {
        let duration = match &self.score {
            Some(score) => match score.events.last() {
                Some(event) => event.beat * 60.0 / score.bpm,
                None => return Action::Fail(Error::EmptyScore),
            },
            None => 0.0,
        };
        Action::Publish(Publication {
            state: self.state,
            elapsed,
            duration,
            load_failed,
        })
    }
    pub fn advance(&mut self, op: &mut Operation, reply: Reply) -> Option<Action> {
        while let Some(step) = op.steps.pop_front() {
            match step {
                Step::Stop(finished) => {
                    self.generation = self.generation.wrapping_add(1);
                    op.prepend([
                        Step::ClearTimer,
                        Step::Rewind,
                        Step::Release {
                            cursor: 0,
                            finished,
                        },
                    ]);
                }
                Step::ClearTimer => {
                    op.steps.push_front(Step::ClearTimerDone);
                    if let Some(timer) = self.timer {
                        return Some(Action::ClearTimer(timer));
                    }
                }
                Step::ClearTimerDone => self.timer = None,
                Step::Rewind => {
                    if !self.queued.is_empty() {
                        op.steps.push_front(Step::RewindClock);
                        return Some(Action::ReadClock);
                    }
                }
                Step::RewindClock => {
                    let Reply::Clock(now) = reply else {
                        panic!("clock reply required")
                    };
                    op.steps.push_front(Step::RewindCancel(now));
                }
                Step::RewindCancel(now) => {
                    op.steps.push_front(Step::RewindDone(now));
                    return Some(Action::Cancel(now));
                }
                Step::RewindDone(now) => {
                    let mut first = None;
                    for q in self
                        .queued
                        .iter()
                        .rev()
                        .take_while(|q| q.when > now)
                        .cloned()
                        .collect::<Vec<_>>()
                    {
                        if let Some(value) = q.previous {
                            self.set_held(q.midi, value);
                        } else {
                            self.delete_held(q.midi);
                        }
                        first = Some(q);
                    }
                    if let Some(first) = first {
                        self.index = first.index;
                        self.cycle = first.cycle;
                    }
                    self.queued.clear();
                }
                Step::Release { cursor, finished } => {
                    if let Some(h) = self.next_held(cursor) {
                        op.steps.push_front(Step::Release {
                            cursor: h.order,
                            finished,
                        });
                        return Some(Action::NoteOff {
                            midi: h.midi,
                            when: None,
                        });
                    }
                    op.steps.push_front(Step::StopDone(finished));
                }
                Step::StopDone(finished) => {
                    self.held.clear();
                    self.state = if finished {
                        State::Finished
                    } else {
                        State::Idle
                    };
                    if !op.silent {
                        return Some(self.publish(0.0, false));
                    }
                }
                Step::Load => {
                    self.generation = self.generation.wrapping_add(1);
                    op.result = Some(self.generation);
                    self.state = State::Loading;
                    return Some(self.publish(0.0, false));
                }
                Step::Prepared(score) => {
                    if self.looping && !score.loop_beats.is_some_and(|n| n.is_finite() && n > 0.0) {
                        return Some(Action::Fail(Error::MissingLoopBoundary));
                    }
                    self.score = Some(score);
                    self.cycle = 0.0;
                    self.index = 0;
                    op.steps.push_front(Step::StartClock);
                    return Some(Action::ReadClock);
                }
                Step::StartClock => {
                    let Reply::Clock(now) = reply else {
                        panic!("clock reply required")
                    };
                    self.start = now + TIMING[5];
                    op.steps.push_front(Step::LastClock);
                    return Some(Action::ReadClock);
                }
                Step::LastClock => {
                    let Reply::Clock(now) = reply else {
                        panic!("clock reply required")
                    };
                    self.last_tick = now;
                    self.last_second = -1.0;
                    self.state = State::Playing;
                    op.prepend([Step::Playing, Step::StartTimer]);
                }
                Step::Playing => return Some(self.publish(0.0, false)),
                Step::StartTimer => {
                    op.steps.push_front(Step::TimerDone);
                    return Some(Action::StartTimer {
                        interval_ms: self.interval_ms,
                    });
                }
                Step::TimerDone => {
                    let Reply::Timer(timer) = reply else {
                        panic!("timer reply required")
                    };
                    self.timer = timer;
                }
                Step::Failed => {
                    self.state = State::Idle;
                    return Some(self.publish(0.0, true));
                }
                Step::Publish(elapsed, failed) => return Some(self.publish(elapsed, failed)),
                Step::Tick => {
                    op.steps.push_front(Step::TickClock);
                    return Some(Action::ReadClock);
                }
                Step::TickClock => {
                    let Reply::Clock(now) = reply else {
                        panic!("clock reply required")
                    };
                    if now - self.last_tick > TIMING[4] {
                        op.steps.push_front(Step::Stop(false));
                        continue;
                    }
                    self.last_tick = now;
                    while self.queued.front().is_some_and(|q| q.when <= now) {
                        self.queued.pop_front();
                    }
                    let Some(score) = self.score.clone() else {
                        return Some(Action::Fail(Error::EmptyScore));
                    };
                    let tick = Tick {
                        spb: 60.0 / score.bpm,
                        events: score,
                        now,
                        horizon: now + self.lookahead,
                    };
                    op.steps.push_front(Step::Pass(tick, 0));
                }
                Step::Pass(tick, pass) => {
                    if pass == 64 {
                        op.steps.push_front(Step::TickDone(tick));
                        continue;
                    }
                    let base = self.start
                        + if self.looping {
                            self.cycle * self.loop_beats()
                        } else {
                            0.0
                        } * tick.spb;
                    let until = (tick.horizon - base) / tick.spb;
                    op.steps.push_front(Step::Events(tick, pass, base, until));
                }
                Step::Events(tick, pass, base, until) => {
                    if let Some(event) = tick
                        .events
                        .events
                        .get(self.index)
                        .filter(|event| {
                            event.beat <= until && (!self.looping || event.beat < self.loop_beats())
                        })
                        .copied()
                    {
                        let index = self.index;
                        self.index += 1;
                        let when = base + event.beat * tick.spb;
                        let mut steps = Vec::new();
                        if event.on {
                            if self.held(event.midi).is_some() {
                                steps.push(Step::Emit {
                                    on: false,
                                    midi: event.midi,
                                    velocity: 0.0,
                                    when,
                                    now: tick.now,
                                    index,
                                });
                            }
                            steps.push(Step::Emit {
                                on: true,
                                midi: event.midi,
                                velocity: event.velocity,
                                when,
                                now: tick.now,
                                index,
                            });
                        } else if self.held(event.midi).is_some() {
                            steps.push(Step::Emit {
                                on: false,
                                midi: event.midi,
                                velocity: 0.0,
                                when,
                                now: tick.now,
                                index,
                            });
                        }
                        steps.push(Step::Events(tick, pass, base, until));
                        op.prepend(steps);
                    } else if !self.looping || until < self.loop_beats() {
                        op.steps.push_front(Step::TickDone(tick));
                    } else {
                        let end = base + self.loop_beats() * tick.spb;
                        op.steps.push_front(Step::EndCycle(
                            tick,
                            pass,
                            self.held.iter().map(|h| h.midi).collect(),
                            0,
                            end,
                        ));
                    }
                }
                Step::EndCycle(tick, pass, held, index, end) => {
                    if let Some(midi) = held.get(index).copied() {
                        op.prepend([
                            Step::Emit {
                                on: false,
                                midi,
                                velocity: 0.0,
                                when: end,
                                now: tick.now,
                                index: self.index,
                            },
                            Step::EndCycle(tick, pass, held, index + 1, end),
                        ]);
                    } else {
                        op.steps.push_front(Step::CycleDone(tick, pass));
                    }
                }
                Step::CycleDone(tick, pass) => {
                    self.cycle += 1.0;
                    self.index = 0;
                    op.steps.push_front(Step::Pass(tick, pass + 1));
                }
                Step::Emit {
                    on,
                    midi,
                    velocity,
                    when,
                    now,
                    index,
                } => {
                    if when > now {
                        self.queued.push_back(Queued {
                            when,
                            midi,
                            previous: self.held(midi).map(|h| h.velocity),
                            index,
                            cycle: self.cycle,
                        });
                    }
                    if on {
                        self.set_held(midi, velocity);
                        return Some(Action::NoteOn {
                            midi,
                            velocity,
                            when: Some(when),
                        });
                    }
                    self.delete_held(midi);
                    return Some(Action::NoteOff {
                        midi,
                        when: Some(when),
                    });
                }
                Step::TickDone(tick) => {
                    if !self.looping
                        && self.index == tick.events.events.len()
                        && self.queued.is_empty()
                    {
                        op.steps.push_front(Step::Stop(true));
                        continue;
                    }
                    let elapsed = if (tick.now - self.start).is_nan() {
                        f64::NAN
                    } else {
                        (tick.now - self.start).max(0.0)
                    };
                    if elapsed.floor() != self.last_second {
                        self.last_second = elapsed.floor();
                        op.steps.push_front(Step::Publish(elapsed, false));
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn score() -> Rc<Score> {
        Rc::new(Score {
            bpm: 120.0,
            meter: Some(4.0),
            loop_beats: Some(4.0),
            events: vec![
                ScoreEvent {
                    beat: 0.0,
                    on: true,
                    midi: 60.0,
                    velocity: 0.8,
                },
                ScoreEvent {
                    beat: 1.0,
                    on: false,
                    midi: 60.0,
                    velocity: 0.0,
                },
            ],
        })
    }
    fn run(s: &mut Sequencer, command: Command, now: f64) -> (Vec<Action>, Option<RequestId>) {
        let mut op = s.begin(command);
        let mut reply = Reply::None;
        let mut actions = Vec::new();
        while let Some(action) = s.advance(&mut op, reply) {
            reply = match action {
                Action::ReadClock => Reply::Clock(now),
                Action::StartTimer { .. } => Reply::Timer(Some(1)),
                _ => Reply::None,
            };
            actions.push(action);
        }
        (actions, op.request())
    }
    #[test]
    fn generation_cancels_async_load_and_grid_tracks_state() {
        let mut s = Sequencer::new(false, 0.1, 25.0);
        let (_, request) = run(&mut s, Command::Load, 0.0);
        assert!(s.is_current(request.unwrap()));
        run(&mut s, Command::Stop { finished: false }, 0.0);
        assert!(!s.is_current(request.unwrap()));
        run(&mut s, Command::Prepared(score()), 1.0);
        assert_eq!(s.beat_grid().unwrap().start, 1.05);
        run(&mut s, Command::Stop { finished: false }, 1.0);
        assert!(s.beat_grid().is_none());
    }
    #[test]
    fn scheduling_uses_origin() {
        let mut s = Sequencer::new(false, 0.1, 25.0);
        run(&mut s, Command::Prepared(score()), 0.0);
        let (actions, _) = run(&mut s, Command::Tick, 0.0);
        assert!(actions
            .iter()
            .any(|a| matches!(a, Action::NoteOn { when: Some(t), .. } if *t == 0.05)));
        run(&mut s, Command::Tick, 1.0);
        assert_eq!(s.state(), State::Idle);
    }
    #[test]
    fn loop_boundary_is_a_native_decision() {
        let mut s = Sequencer::new(true, 0.1, 25.0);
        let mut invalid = (*score()).clone();
        invalid.loop_beats = None;
        let (actions, _) = run(&mut s, Command::Prepared(Rc::new(invalid)), 0.0);
        assert!(matches!(
            actions.as_slice(),
            [Action::Fail(Error::MissingLoopBoundary)]
        ));
    }

    #[test]
    fn shutdown_does_not_publish_an_invalid_or_disappearing_ui() {
        let mut s = Sequencer::new(false, 0.1, 25.0);
        let mut empty = (*score()).clone();
        empty.events.clear();
        run(&mut s, Command::Prepared(Rc::new(empty)), 0.0);
        let (actions, _) = run(&mut s, Command::Shutdown, 0.0);
        assert!(!actions
            .iter()
            .any(|a| matches!(a, Action::Publish(_) | Action::Fail(_))));
        assert_eq!(s.state(), State::Idle);
    }
}
