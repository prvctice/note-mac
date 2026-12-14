//! The transport's one phase (README pass 3): what it publishes, the takes
//! it refuses, the targets it moves, the edits it refuses mid-take, and the
//! scheduler and timer it keeps.
use super::recording_tests::{audio_config, capture};
use super::*;

/// A host that can refuse an audio take (`takes: None`) and fail one
/// effect once (`fail`).
struct PhaseHost {
    time: f64,
    count_in: f64,
    takes: Option<f64>,
    fail: Option<fn(&Effect) -> bool>,
    events: Vec<Effect>,
    published: Vec<Publication>,
}
impl PhaseHost {
    fn new() -> Self {
        Self {
            time: 0.0,
            count_in: 0.0,
            takes: Some(0.0),
            fail: None,
            events: vec![],
            published: vec![],
        }
    }
    fn reply(&mut self, effect: Effect) -> std::result::Result<Reply, HostError> {
        if self.fail.is_some_and(|f| f(&effect)) {
            self.fail = None;
            self.events.push(effect);
            return Err(HostError::Thrown(1));
        }
        let reply = match &effect {
            Effect::Clock => Reply::Number(self.time),
            Effect::Tempo => Reply::Number(120.0),
            Effect::Meter => Reply::Number(4.0),
            Effect::CountIn => Reply::Number(self.count_in),
            Effect::SetTimer(_) => Reply::Timer(Some(1)),
            Effect::AudioRecord { .. } => Reply::Number(match &mut self.takes {
                Some(n) => {
                    *n += 1.0;
                    *n
                }
                None => 0.0,
            }),
            Effect::Publish(p) => {
                self.published.push(p.clone());
                Reply::Unit
            }
            _ => Reply::Unit,
        };
        self.events.push(effect);
        Ok(reply)
    }
    fn drive(&mut self, operation: &mut Operation) -> std::result::Result<Response, HostError> {
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(value) => return Ok(value),
                Advance::Failed(error) => return Err(error),
                Advance::Waiting => panic!("missing effect"),
                Advance::Effect(effect) => reply = Some(self.reply(effect)),
            }
        }
    }
    fn run(&mut self, looper: &Looper, command: Command) -> Response {
        self.drive(&mut looper.begin(command)).expect("operation")
    }
    fn tick_to(&mut self, looper: &Looper, to: f64) {
        while self.time < to - 1e-9 {
            self.time = (self.time + 0.01).min(to);
            self.run(looper, Command::Tick);
        }
    }
    fn phase(&mut self, looper: &Looper) -> Phase {
        match self.run(looper, Command::Query(Query::Phase)) {
            Response::Phase(phase) => phase,
            other => panic!("phase, got {other:?}"),
        }
    }
    fn take(&mut self, looper: &Looper) -> Option<String> {
        match self.run(looper, Command::Query(Query::AudioTake)) {
            Response::Take(take) => take,
            other => panic!("take, got {other:?}"),
        }
    }
    fn count(&self, f: impl Fn(&Effect) -> bool) -> usize {
        self.events.iter().filter(|e| f(e)).count()
    }
    fn last(&self) -> &Publication {
        self.published.last().expect("a publication")
    }
}
fn record_one_bar(host: &mut PhaseHost, looper: &Looper) {
    host.run(looper, Command::Record);
    host.run(looper, capture(true, 60.0, None));
    host.tick_to(looper, 2.0);
    host.run(looper, capture(false, 60.0, None));
    host.run(looper, Command::Finish(String::new()));
}

#[test]
fn the_published_phase_names_every_state_of_a_take() {
    let looper = Looper::new(Config::default());
    let mut host = PhaseHost::new();
    assert_eq!(host.phase(&looper), Phase::Empty);
    host.run(&looper, Command::Record);
    assert_eq!(host.last().phase, Phase::Waiting);
    assert!(host.last().phase.in_pass());
    host.run(&looper, capture(true, 60.0, None));
    assert_eq!(host.last().phase, Phase::Recording);
    host.tick_to(&looper, 2.0);
    host.run(&looper, capture(false, 60.0, None));
    host.run(&looper, Command::Finish(String::new()));
    assert_eq!(host.last().phase, Phase::Playing);
    assert!(!Phase::Playing.in_pass());
    host.count_in = 1.0;
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.last().phase, Phase::Paused);
    host.run(&looper, Command::Record);
    assert_eq!(host.last().phase, Phase::CountIn);
    assert_eq!(host.last().state, Mode::Overdubbing);
    host.tick_to(&looper, host.time + 2.1);
    assert_eq!(host.phase(&looper), Phase::Overdubbing);
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.phase(&looper), Phase::Paused);
}

/// README row 4: an audio-only first take whose input does not start never
/// runs with nothing capturing; the transport goes back and says why.
#[test]
fn an_audio_only_first_take_the_host_cannot_start_is_refused() {
    let looper = Looper::new(audio_config());
    let mut host = PhaseHost::new();
    host.takes = None;
    assert!(matches!(
        host.run(&looper, Command::SetKind(0.0, TrackKind::Audio)),
        Response::Bool(true)
    ));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Empty);
    assert_eq!(host.last().phase, Phase::Empty);
    assert_eq!(host.last().message, TAKE_REFUSED);
    // Its timer is gone: no clock runs and nothing ticks on.
    assert_eq!(host.count(|e| matches!(e, Effect::SetTimer(_))), 1);
    assert_eq!(host.count(|e| matches!(e, Effect::ClearTimer(_))), 1);
    host.tick_to(&looper, 1.0);
    assert_eq!(host.phase(&looper), Phase::Empty);
    // With the input back, Record records.
    host.takes = Some(0.0);
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Recording);
    assert_eq!(host.take(&looper).as_deref(), Some("take-1"));
}

#[test]
fn an_audio_only_overdub_the_host_cannot_start_returns_to_where_it_was() {
    let looper = Looper::new(audio_config());
    let mut host = PhaseHost::new();
    record_one_bar(&mut host, &looper);
    assert!(matches!(
        host.run(&looper, Command::SetKind(1.0, TrackKind::Audio)),
        Response::Bool(true)
    ));
    host.run(&looper, Command::Arm(1.0));
    host.takes = None;
    // From Playing: it keeps playing.
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Playing);
    assert_eq!(host.last().message, TAKE_REFUSED);
    // From Paused: it stays paused where it was.
    host.run(&looper, Command::Stop(String::new()));
    host.run(&looper, Command::Locate(1.0));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Paused);
    let Response::Number(at) = host.run(&looper, Command::Query(Query::Position)) else {
        panic!("position")
    };
    assert!((at - 1.0).abs() < 1e-9, "{at}");
    // A two-target pass still records its notes without the audio.
    assert!(matches!(
        host.run(
            &looper,
            Command::RecordTargets {
                midi: Some(0.0),
                audio: Some(1.0)
            }
        ),
        Response::Bool(true)
    ));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Overdubbing);
    assert_eq!(host.take(&looper), None);
}

/// README row 18: arming another track during a first take's count-in
/// moves the input target; the take is never left on the old track.
#[test]
fn arming_another_track_during_the_count_in_moves_the_audio_take() {
    let looper = Looper::new(audio_config());
    let mut host = PhaseHost::new();
    host.count_in = 1.0;
    for t in [0.0, 1.0] {
        assert!(matches!(
            host.run(&looper, Command::SetKind(t, TrackKind::Audio)),
            Response::Bool(true)
        ));
    }
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::CountIn);
    assert_eq!(host.take(&looper).as_deref(), Some("take-1"));
    host.tick_to(&looper, 0.5);
    host.run(&looper, Command::Arm(1.0));
    // The old take stopped and the new one records the new target.
    assert_eq!(host.count(|e| matches!(e, Effect::AudioStop { .. })), 1);
    let tracks: Vec<usize> = host
        .events
        .iter()
        .filter_map(|e| match e {
            Effect::AudioRecord { track, .. } => Some(*track),
            _ => None,
        })
        .collect();
    assert_eq!(tracks, [0, 1]);
    assert_eq!(host.take(&looper).as_deref(), Some("take-2"));
    assert_eq!(host.phase(&looper), Phase::CountIn);
    assert_eq!(host.last().armed, 1);
    // The take lands on the track it recorded.
    host.tick_to(&looper, 7.0);
    host.run(&looper, Command::Stop(String::new()));
    let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot) else {
        panic!("document")
    };
    let audio: Vec<_> = doc.layers.iter().filter(|l| l.audio.is_some()).collect();
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].track, 1.0);
    assert_eq!(audio[0].audio.as_ref().unwrap().id, "take-2");
}

#[test]
fn arming_an_audio_track_while_a_first_take_waits_starts_its_take() {
    let looper = Looper::new(audio_config());
    let mut host = PhaseHost::new();
    assert!(matches!(
        host.run(&looper, Command::SetKind(1.0, TrackKind::Audio)),
        Response::Bool(true)
    ));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Waiting);
    host.run(&looper, Command::Arm(1.0));
    // An audio take has no first note to wait for.
    assert_eq!(host.phase(&looper), Phase::Recording);
    assert_eq!(host.take(&looper).as_deref(), Some("take-1"));
    // A MIDI track armed while it waits just changes the target, as before.
    let looper = Looper::new(Config::default());
    let mut host = PhaseHost::new();
    host.run(&looper, Command::Record);
    host.run(&looper, Command::Arm(1.0));
    assert_eq!(host.phase(&looper), Phase::Waiting);
    assert_eq!(host.count(|e| matches!(e, Effect::SetTimer(_))), 1);
}

/// rust-recording #1 bug 2: the cycle and the length cannot change under an
/// overdub (its open audio take keeps the geometry it began with).
#[test]
fn the_cycle_and_the_length_do_not_change_during_an_overdub() {
    let looper = Looper::new(audio_config());
    let mut host = PhaseHost::new();
    record_one_bar(&mut host, &looper);
    host.run(&looper, Command::SetLength(8.0));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Length)),
        Response::Number(n) if n == 8.0
    ));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Overdubbing);
    assert!(matches!(
        host.run(&looper, Command::SetCycle(Some(0.0), Some(4.0))),
        Response::Bool(false)
    ));
    host.run(&looper, Command::SetLength(16.0));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Length)),
        Response::Number(n) if n == 8.0
    ));
    // Once the take ends both apply.
    host.run(&looper, Command::Finish(String::new()));
    assert!(matches!(
        host.run(&looper, Command::SetCycle(Some(0.0), Some(4.0))),
        Response::Bool(true)
    ));
}

/// rust-recording #16: a ClearTimer the host fails must not leave a stale
/// timer that stops every later start from making a new one.
#[test]
fn a_failed_timer_clear_does_not_stop_the_next_play() {
    let looper = Looper::new(Config::default());
    let mut host = PhaseHost::new();
    record_one_bar(&mut host, &looper);
    host.fail = Some(|e| matches!(e, Effect::ClearTimer(_)));
    assert!(host
        .drive(&mut looper.begin(Command::Stop(String::new())))
        .is_err());
    let timers = host.count(|e| matches!(e, Effect::SetTimer(_)));
    host.run(&looper, Command::Stop(String::new()));
    host.run(&looper, Command::Play);
    assert_eq!(host.count(|e| matches!(e, Effect::SetTimer(_))), timers + 1);
    assert_eq!(host.phase(&looper), Phase::Playing);
}

/// rust-recording #6: a jump while stopped leaves the schedule cursor where
/// the transport is, not where it last scheduled.
#[test]
fn a_locate_while_paused_moves_the_schedule_cursor() {
    let looper = Looper::new(Config {
        lookahead: 0.1,
        ..Config::default()
    });
    let mut host = PhaseHost::new();
    record_one_bar(&mut host, &looper);
    host.tick_to(&looper, host.time + 1.5);
    host.run(&looper, Command::Stop(String::new()));
    host.run(&looper, Command::Locate(0.5));
    let s = looper.state.borrow();
    assert!(
        (s.sched.ahead - s.beat).abs() < 1e-9,
        "{} {}",
        s.sched.ahead,
        s.beat
    );
}

/// rust-recording #6: a release suspended on a note-off, while another
/// operation resyncs the sounding keys, clears only the counts it released.
#[test]
fn a_release_never_clears_counts_a_reentrant_resync_made() {
    let looper = Looper::new(Config::default());
    let mut host = PhaseHost::new();
    // One note held across the whole bar: it sounds while the loop plays.
    host.run(&looper, Command::Record);
    host.run(&looper, capture(true, 60.0, None));
    host.tick_to(&looper, 1.99);
    host.run(&looper, capture(false, 60.0, None));
    host.run(&looper, Command::Finish(String::new()));
    let key = 60.0;
    assert!(looper.state.borrow().sched.held.borrow().has(key));
    // Stop until it yields the note-off for the held key.
    let mut stop = looper.begin(Command::Stop(String::new()));
    let mut reply = None;
    loop {
        match stop.advance(reply.take()) {
            Advance::Effect(effect @ Effect::NoteOff { when: None, .. }) => {
                host.events.push(effect);
                break;
            }
            Advance::Effect(effect) => reply = Some(host.reply(effect)),
            _ => panic!("stop must release the held note"),
        }
    }
    // Meanwhile Play starts the loop again: the note sounds anew.
    host.run(&looper, Command::Play);
    assert!(looper.state.borrow().sched.held.borrow().has(key));
    // The stop's release completes; it must not forget Play's note.
    let mut reply = Some(Ok(Reply::Unit));
    loop {
        match stop.advance(reply.take()) {
            Advance::Effect(effect) => reply = Some(host.reply(effect)),
            Advance::Complete(_) => break,
            Advance::Failed(error) => panic!("{error:?}"),
            Advance::Waiting => panic!("missing effect"),
        }
    }
    assert!(looper.state.borrow().sched.held.borrow().has(key));
}
