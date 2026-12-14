//! Adaptive render quality shared by browser and native scene hosts. The model
//! owns windows, refresh learning and scale decisions. Policy/visibility reads
//! are explicit effects so a host can preserve live configuration and reentry;
//! no renderer, browser handle, clock, or callback is retained here.
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Warmup,
    Window,
    Gap,
    Minimum,
    Down,
    Up,
    Recover,
    Engage,
    Engaged,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Threshold {
    Refresh(f64),
    Seconds(f64),
}
impl Threshold {
    pub fn evaluate(self, refresh: f64) -> f64 {
        match self {
            Self::Refresh(factor) => refresh * factor,
            Self::Seconds(seconds) => seconds,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    pub warmup: f64,
    pub window: f64,
    pub gap: f64,
    pub minimum: f64,
    pub down: f64,
    pub up: f64,
    pub recover: f64,
    pub engage: Option<f64>,
    pub engaged: bool,
    pub slow: Threshold,
    pub fast: Threshold,
}
impl Policy {
    pub const fn automatic() -> Self {
        Self {
            warmup: 3.0,
            window: 2.0,
            gap: 0.2,
            minimum: 0.5,
            down: 0.1,
            up: 0.05,
            recover: 4.0,
            engage: Some(3.0),
            engaged: false,
            slow: Threshold::Refresh(1.3),
            fast: Threshold::Refresh(1.1),
        }
    }
    pub const fn garden() -> Self {
        Self {
            warmup: 3.0,
            window: 2.0,
            gap: 0.2,
            minimum: 0.65,
            down: 0.15,
            up: 0.10,
            recover: 4.0,
            engage: None,
            engaged: true,
            slow: Threshold::Seconds(1.0 / 48.0),
            fast: Threshold::Seconds(1.0 / 55.0),
        }
    }
    pub fn read(&self, field: Field) -> Reply {
        Reply::Number(match field {
            Field::Warmup => self.warmup,
            Field::Window => self.window,
            Field::Gap => self.gap,
            Field::Minimum => self.minimum,
            Field::Down => self.down,
            Field::Up => self.up,
            Field::Recover => self.recover,
            Field::Engage => self.engage.unwrap_or(f64::NAN),
            Field::Engaged => return Reply::Bool(self.engaged),
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Initialize,
    Step(f64),
    Restart,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Read(Field),
    Constrained,
    Hidden,
    Slow,
    Fast,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    None,
    Number(f64),
    Bool(bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Reply,
    Disposed,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    Effect(Effect),
    Done(bool),
}
/// A native host can supply a simple typed policy. More dynamic hosts may drive
/// Operation directly; each effect is yielded with no RefCell borrow held.
pub trait Host {
    fn reply(&mut self, effect: Effect, quality: &Quality) -> Reply;
}
#[derive(Clone, Copy, Debug)]
pub struct PolicyHost {
    pub policy: Policy,
    pub constrained: bool,
    pub hidden: bool,
}
impl Host for PolicyHost {
    fn reply(&mut self, effect: Effect, quality: &Quality) -> Reply {
        match effect {
            Effect::Read(field) => self.policy.read(field),
            Effect::Constrained => Reply::Bool(self.constrained),
            Effect::Hidden => Reply::Bool(self.hidden),
            Effect::Slow => Reply::Number(self.policy.slow.evaluate(quality.refresh())),
            Effect::Fast => Reply::Number(self.policy.fast.evaluate(quality.refresh())),
        }
    }
}
struct State {
    max: f64,
    scale: f64,
    warmup: f64,
    seconds: f64,
    frames: f64,
    fast_windows: f64,
    slow_windows: f64,
    engaged: bool,
    refresh: f64,
    intervals: Vec<f64>,
    disposed: bool,
}
#[derive(Clone)]
pub struct Quality {
    state: Rc<RefCell<State>>,
}
impl Quality {
    /// An uninitialized owner supports construction-time policy getters. Native
    /// callers normally use with_policy, then run Step/Restart with PolicyHost.
    pub fn new(max: f64) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                max,
                scale: max,
                warmup: 0.0,
                seconds: 0.0,
                frames: 0.0,
                fast_windows: 0.0,
                slow_windows: 0.0,
                engaged: false,
                refresh: f64::INFINITY,
                intervals: Vec::new(),
                disposed: false,
            })),
        }
    }
    pub fn with_policy(max: f64, host: &mut impl Host) -> Result<Self, Error> {
        let quality = Self::new(max);
        quality.run(Command::Initialize, host)?;
        Ok(quality)
    }
    pub fn scale(&self) -> f64 {
        self.state.borrow().scale
    }
    pub fn engaged(&self) -> bool {
        self.state.borrow().engaged
    }
    pub fn refresh(&self) -> f64 {
        self.state.borrow().refresh
    }
    pub fn dispose(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.intervals.clear();
    }
    pub fn operation(&self, command: Command) -> Operation {
        Operation {
            quality: self.clone(),
            stage: Stage::Start(command),
            average: 0.0,
            before: 0.0,
            slow: false,
            dt: 0.0,
            captured: 0.0,
            minimum: 0.0,
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<bool, Error> {
        let mut operation = self.operation(command);
        let mut reply = Reply::None;
        loop {
            match operation.advance(reply)? {
                Progress::Done(changed) => return Ok(changed),
                Progress::Effect(effect) => reply = host.reply(effect, self),
            }
        }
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
    if let Reply::Bool(v) = reply {
        Ok(v)
    } else {
        Err(Error::Reply)
    }
}
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 && (a.is_sign_negative() || b.is_sign_negative()) {
        -0.0
    } else {
        a.min(b)
    }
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
    } else {
        a.max(b)
    }
}
fn round(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let floor = value.floor();
    let result = if value - floor < 0.5 {
        floor
    } else {
        floor + 1.0
    };
    if result == 0.0 && value.is_sign_negative() {
        -0.0
    } else {
        result
    }
}
/// The browser converts its URL value using its normal string/number rules;
/// the shared model alone decides fixed versus automatic and clamps the scale.
pub fn fixed_scale(off: bool, numeric_mode: f64) -> Option<f64> {
    let value = if off { 1.0 } else { numeric_mode };
    value.is_finite().then(|| min(1.0, max(0.5, value)))
}
#[derive(Clone, Copy)]
enum Stage {
    Start(Command),
    InitWarmup,
    InitEngaged,
    InitConstrained,
    Gap,
    Hidden,
    Collect,
    Window,
    Slow,
    Engage,
    Minimum,
    Down,
    Fast,
    Recover,
    Up,
    Round,
    RestartWarmup,
    RestartConstrained,
    RestartEngaged,
    Done,
}
pub struct Operation {
    quality: Quality,
    stage: Stage,
    average: f64,
    before: f64,
    slow: bool,
    dt: f64,
    captured: f64,
    minimum: f64,
}
impl Operation {
    fn effect(&mut self, stage: Stage, effect: Effect) -> Result<Progress, Error> {
        self.stage = stage;
        Ok(Progress::Effect(effect))
    }
    fn done(&mut self, changed: bool) -> Result<Progress, Error> {
        self.stage = Stage::Done;
        Ok(Progress::Done(changed))
    }
    fn adjust(&mut self) -> Result<Progress, Error> {
        if self.slow {
            self.effect(Stage::Minimum, Effect::Read(Field::Minimum))
        } else {
            self.effect(Stage::Fast, Effect::Fast)
        }
    }
    fn finish_window(&mut self) -> Result<Progress, Error> {
        self.effect(Stage::Round, Effect::Read(Field::Engaged))
    }
    pub fn advance(&mut self, reply: Reply) -> Result<Progress, Error> {
        if self.quality.state.borrow().disposed {
            return Err(Error::Disposed);
        }
        match std::mem::replace(&mut self.stage, Stage::Done) {
            Stage::Start(Command::Initialize) => {
                self.effect(Stage::InitWarmup, Effect::Read(Field::Warmup))
            }
            Stage::Start(Command::Restart) => {
                self.effect(Stage::RestartWarmup, Effect::Read(Field::Warmup))
            }
            Stage::Start(Command::Step(dt)) => {
                if !dt.is_finite() || dt <= 0.0 {
                    return self.done(false);
                }
                self.dt = dt;
                self.effect(Stage::Gap, Effect::Read(Field::Gap))
            }
            Stage::InitWarmup => {
                self.quality.state.borrow_mut().warmup = number(reply)?;
                self.effect(Stage::InitEngaged, Effect::Read(Field::Engaged))
            }
            Stage::InitEngaged => {
                if boolean(reply)? {
                    self.quality.state.borrow_mut().engaged = true;
                    self.done(false)
                } else {
                    self.effect(Stage::InitConstrained, Effect::Constrained)
                }
            }
            Stage::InitConstrained => {
                self.quality.state.borrow_mut().engaged = boolean(reply)?;
                self.done(false)
            }
            Stage::Gap => {
                if self.dt > number(reply)? {
                    self.done(false)
                } else {
                    self.effect(Stage::Hidden, Effect::Hidden)
                }
            }
            Stage::Hidden => {
                if boolean(reply)? {
                    return self.done(false);
                }
                let warming = {
                    let mut s = self.quality.state.borrow_mut();
                    if s.warmup > 0.0 {
                        s.warmup -= self.dt;
                        true
                    } else {
                        s.seconds += self.dt;
                        s.frames += 1.0;
                        false
                    }
                };
                if warming {
                    self.done(false)
                } else {
                    self.effect(Stage::Collect, Effect::Read(Field::Engaged))
                }
            }
            Stage::Collect => {
                {
                    let mut s = self.quality.state.borrow_mut();
                    if !boolean(reply)? {
                        s.intervals.push(self.dt);
                    }
                    self.captured = s.seconds;
                }
                self.effect(Stage::Window, Effect::Read(Field::Window))
            }
            Stage::Window => {
                if self.captured < number(reply)? {
                    return self.done(false);
                }
                {
                    let mut s = self.quality.state.borrow_mut();
                    self.average = s.seconds / s.frames;
                    s.seconds = 0.0;
                    s.frames = 0.0;
                    self.before = s.scale;
                    if !s.intervals.is_empty() {
                        s.intervals.sort_unstable_by(|a, b| a.total_cmp(b));
                        let decile = s.intervals[(s.intervals.len() as f64 * 0.1).floor() as usize];
                        s.refresh = min(min(s.refresh, 1.0 / 60.0), decile);
                        s.intervals.clear();
                    }
                }
                self.effect(Stage::Slow, Effect::Slow)
            }
            Stage::Slow => {
                self.slow = self.average > number(reply)?;
                let engaged = {
                    let mut s = self.quality.state.borrow_mut();
                    if !s.engaged {
                        s.slow_windows = if self.slow { s.slow_windows + 1.0 } else { 0.0 };
                        self.captured = s.slow_windows;
                    }
                    s.engaged
                };
                if engaged {
                    self.adjust()
                } else {
                    self.effect(Stage::Engage, Effect::Read(Field::Engage))
                }
            }
            Stage::Engage => {
                if self.captured >= number(reply)? {
                    self.quality.state.borrow_mut().engaged = true;
                    self.adjust()
                } else {
                    self.done(false)
                }
            }
            Stage::Minimum => {
                self.minimum = number(reply)?;
                self.captured = self.quality.scale();
                self.effect(Stage::Down, Effect::Read(Field::Down))
            }
            Stage::Down => {
                {
                    let mut s = self.quality.state.borrow_mut();
                    s.scale = max(self.minimum, self.captured - number(reply)?);
                    s.fast_windows = 0.0;
                }
                self.finish_window()
            }
            Stage::Fast => {
                if self.average < number(reply)? {
                    {
                        let mut s = self.quality.state.borrow_mut();
                        s.fast_windows += 1.0;
                        self.captured = s.fast_windows;
                    }
                    self.effect(Stage::Recover, Effect::Read(Field::Recover))
                } else {
                    self.quality.state.borrow_mut().fast_windows = 0.0;
                    self.finish_window()
                }
            }
            Stage::Recover => {
                if self.captured >= number(reply)? {
                    self.captured = self.quality.scale();
                    self.effect(Stage::Up, Effect::Read(Field::Up))
                } else {
                    self.finish_window()
                }
            }
            Stage::Up => {
                {
                    let mut s = self.quality.state.borrow_mut();
                    s.scale = min(s.max, self.captured + number(reply)?);
                    s.fast_windows = 0.0;
                }
                self.finish_window()
            }
            Stage::Round => {
                let changed = {
                    let mut s = self.quality.state.borrow_mut();
                    if !boolean(reply)? {
                        s.scale = round(s.scale * 100.0) / 100.0;
                    }
                    s.scale != self.before
                };
                self.done(changed)
            }
            Stage::RestartWarmup => {
                {
                    let mut s = self.quality.state.borrow_mut();
                    s.warmup = number(reply)?;
                    s.seconds = 0.0;
                    s.frames = 0.0;
                    s.fast_windows = 0.0;
                    s.intervals.clear();
                }
                self.effect(Stage::RestartConstrained, Effect::Constrained)
            }
            Stage::RestartConstrained => {
                if boolean(reply)? {
                    self.done(false)
                } else {
                    self.effect(Stage::RestartEngaged, Effect::Read(Field::Engaged))
                }
            }
            Stage::RestartEngaged => {
                if !boolean(reply)? {
                    self.quality.state.borrow_mut().slow_windows = 0.0;
                }
                self.done(false)
            }
            Stage::Done => self.done(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn host(policy: Policy) -> PolicyHost {
        PolicyHost {
            policy,
            constrained: false,
            hidden: false,
        }
    }
    fn frames(q: &Quality, h: &mut PolicyHost, dt: f64, count: usize) {
        for _ in 0..count {
            q.run(Command::Step(dt), h).unwrap();
        }
    }
    #[test]
    fn native_garden_drop_and_four_window_recovery() {
        let mut h = host(Policy {
            warmup: 0.0,
            window: 0.04,
            ..Policy::garden()
        });
        let q = Quality::with_policy(1.25, &mut h).unwrap();
        frames(&q, &mut h, 1.0 / 30.0, 20);
        assert_eq!(q.scale(), 0.65);
        frames(&q, &mut h, 1.0 / 90.0, 12);
        assert_eq!(q.scale(), 0.65);
        frames(&q, &mut h, 1.0 / 90.0, 4);
        assert_eq!(q.scale(), 0.75);
    }
    #[test]
    fn garden_recovers_at_the_capped_sixty_a_second() {
        let mut h = host(Policy {
            warmup: 0.0,
            window: 0.04,
            ..Policy::garden()
        });
        let q = Quality::with_policy(1.25, &mut h).unwrap();
        frames(&q, &mut h, 1.0 / 30.0, 20);
        assert_eq!(q.scale(), 0.65);
        // The main loop draws at most 60 a second: a steady capped frame is headroom.
        frames(&q, &mut h, 1.0 / 60.0, 16);
        assert_eq!(q.scale(), 0.75);
    }
    #[test]
    fn automatic_policy_learns_the_capped_interval_and_still_steps_down() {
        // A 120 Hz screen under the 60-a-second cap: the governor only sees drawn frames, 1/60 s apart. It learns
        // that interval as the refresh and never mistakes the cap for lateness.
        let mut h = host(Policy::automatic());
        let q = Quality::with_policy(1.0, &mut h).unwrap();
        frames(&q, &mut h, 1.0 / 60.0, 2000);
        assert_eq!(q.scale(), 1.0);
        assert!(!q.engaged());
        assert!((q.refresh() - 1.0 / 60.0).abs() < 1e-9);
        // A machine that cannot hold the capped rate (every drawn frame 2.5 refreshes late) steps resolution down.
        frames(&q, &mut h, 1.0 / 24.0, 600);
        assert!(q.engaged());
        assert!(q.scale() < 1.0);
    }
    #[test]
    fn adaptive_refresh_engagement_restart_and_visibility() {
        let mut h = host(Policy::automatic());
        let q = Quality::with_policy(1.0, &mut h).unwrap();
        frames(&q, &mut h, 1.0 / 120.0, 1000);
        assert_eq!(q.scale(), 1.0);
        assert!(!q.engaged());
        // The healthy phase leaves a partial window. Its mixed-rate completion
        // is still fast, so 400 frames contain only two full slow windows.
        frames(&q, &mut h, 1.0 / 60.0, 400);
        assert!(!q.engaged());
        frames(&q, &mut h, 1.0 / 60.0, 200);
        assert!(q.engaged());
        assert!(q.scale() < 1.0);
        let before = q.scale();
        let refresh = q.refresh();
        q.run(Command::Restart, &mut h).unwrap();
        assert!(q.engaged());
        assert_eq!(q.refresh(), refresh);
        h.hidden = true;
        frames(&q, &mut h, 0.1, 1000);
        assert_eq!(q.scale(), before);
        h.hidden = false;
        frames(&q, &mut h, 0.1, 29);
        assert_eq!(q.scale(), before);
    }
    #[test]
    fn invalid_intervals_have_no_host_effect() {
        let q = Quality::new(1.0);
        for dt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, -0.1] {
            assert_eq!(
                q.operation(Command::Step(dt)).advance(Reply::None),
                Ok(Progress::Done(false))
            );
        }
    }
    #[test]
    fn window_comparison_captures_seconds_before_a_reentrant_getter() {
        let mut h = host(Policy {
            warmup: 0.0,
            window: 0.2,
            ..Policy::automatic()
        });
        let q = Quality::with_policy(1.0, &mut h).unwrap();
        let mut op = q.operation(Command::Step(0.1));
        assert_eq!(
            op.advance(Reply::None),
            Ok(Progress::Effect(Effect::Read(Field::Gap)))
        );
        assert_eq!(
            op.advance(Reply::Number(0.2)),
            Ok(Progress::Effect(Effect::Hidden))
        );
        assert_eq!(
            op.advance(Reply::Bool(false)),
            Ok(Progress::Effect(Effect::Read(Field::Engaged)))
        );
        assert_eq!(
            op.advance(Reply::Bool(false)),
            Ok(Progress::Effect(Effect::Read(Field::Window)))
        );
        q.run(Command::Step(0.15), &mut h).unwrap();
        assert_eq!(op.advance(Reply::Number(0.2)), Ok(Progress::Done(false)));
    }
    #[test]
    fn disposed_model_stops_a_suspended_frame() {
        let q = Quality::new(1.0);
        let mut op = q.operation(Command::Step(0.01));
        assert!(matches!(op.advance(Reply::None), Ok(Progress::Effect(_))));
        q.dispose();
        assert_eq!(op.advance(Reply::Number(0.2)), Err(Error::Disposed));
    }
    #[test]
    fn fixed_mode_and_signed_rounding() {
        assert_eq!(fixed_scale(true, f64::NAN), Some(1.0));
        assert_eq!(fixed_scale(false, 0.2), Some(0.5));
        assert_eq!(fixed_scale(false, 0.7), Some(0.7));
        assert_eq!(fixed_scale(false, f64::INFINITY), None);
        assert_eq!(round(-0.5).to_bits(), (-0.0f64).to_bits());
        assert_eq!(round(0.5), 1.0);
    }
}
