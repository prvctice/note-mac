use note_audio_control::{
    session::{Error, Session},
    Advance, Command, Effect, Reply, Voice,
};
use note_dsp::{instrument::Instrument, live_timing::VoiceToken, voice_control::TimerId};

fn admit<const N: usize>(s: &mut Session<N>, kind: Instrument) -> (u32, VoiceToken) {
    let r = s.reserve().unwrap();
    let (voice, _) = Voice::prepare(
        48000,
        r.token(),
        kind,
        Default::default(),
        0,
        Default::default(),
    )
    .unwrap();
    s.commit(r, voice).unwrap();
    (r.id(), r.token())
}
fn reply(effect: Effect) -> Reply {
    match effect {
        Effect::ReadClock => Reply::Number(0.2),
        Effect::ReadRhodesGain(_) => Reply::RhodesGain(Some(0.4)),
        Effect::StartTimer { .. } => Reply::Timer(TimerId(19)),
        _ => Reply::Done,
    }
}
fn run<const N: usize>(s: &mut Session<N>, id: u32, command: Command) -> Vec<Effect> {
    let mut op = s.begin(id, command).unwrap();
    let mut next = Reply::Done;
    let mut effects = Vec::new();
    loop {
        match s.advance(&mut op, next) {
            Advance::Complete => return effects,
            Advance::Effect(e) => {
                effects.push(e);
                next = reply(e);
            }
            other => panic!("Unexpected session advance: {other:?}"),
        }
    }
}

#[test]
fn reservations_are_scoped_and_abort_does_not_count_as_renderer_retirement() {
    let mut a = Session::<1>::new().unwrap();
    let mut b = Session::<1>::new().unwrap();
    let first = a.reserve().unwrap();
    let foreign = b.reserve().unwrap();
    assert_eq!(first.token(), foreign.token());
    assert!(!a.abort_unsubmitted(foreign));
    assert!(!a.retire(first.token()));
    assert_eq!(a.reserve(), Err(Error::LeasesExhausted));
    assert!(a.abort_unsubmitted(first));
    assert!(!a.abort_unsubmitted(first));
    assert_eq!(a.counts().allocated, 0);
    assert_eq!(a.counts().render_retired, 0);
    let next = a.reserve().unwrap();
    assert!(next.id() > first.id());
    assert_eq!(next.token().slot, first.token().slot);
    assert!(next.token().generation > first.token().generation);
    assert!(!a.abort_unsubmitted(first));
    assert_eq!(a.active_leases(), 1);
}

#[test]
fn wrong_construction_does_not_consume_the_reservation() {
    let mut s = Session::<2>::new().unwrap();
    let a = s.reserve().unwrap();
    let b = s.reserve().unwrap();
    let (wrong, _) = Voice::prepare(
        48000,
        b.token(),
        Instrument::Glass,
        Default::default(),
        0,
        Default::default(),
    )
    .unwrap();
    assert_eq!(s.commit(a, wrong), Err(Error::WrongVoice));
    assert_eq!(s.active_leases(), 2);
    assert_eq!(s.counts().allocated, 0);
    assert!(s.abort_unsubmitted(a));
    assert!(s.abort_unsubmitted(b));
}

#[test]
fn late_source_end_still_finds_its_logical_owner_after_physical_reuse() {
    let mut s = Session::<1>::new().unwrap();
    let (old_id, old_token) = admit(&mut s, Instrument::Glass);
    assert!(s.retire(old_token));
    let (new_id, new_token) = admit(&mut s, Instrument::Felt);
    assert_eq!(s.id_for(old_token), Some(old_id));
    run(&mut s, old_id, Command::Clean);
    assert_eq!(s.id_for(old_token), None);
    assert_eq!(s.id_for(new_token), Some(new_id));
    assert_eq!(s.active_leases(), 1);
    assert_eq!(s.counts().logical_ended, 1);
    assert_eq!(s.counts().render_retired, 1);
}

#[test]
fn all_instruments_keep_physical_admission_until_matching_retirement() {
    for code in 0..9 {
        let kind = Instrument::from_code(code).unwrap();
        let mut s = Session::<1>::new().unwrap();
        let (id, token) = admit(&mut s, kind);
        run(&mut s, id, Command::Initialize);
        assert_eq!(s.id_for(token), Some(id));
        let effects = run(&mut s, id, Command::Clean);
        assert_eq!(
            effects
                .iter()
                .filter(|e| matches!(e, Effect::NotifyEnded))
                .count(),
            1
        );
        assert!(s.is_empty());
        assert_eq!(s.id_for(token), None);
        assert_eq!(s.counts().logical_ended, 1);
        assert_eq!(s.active_leases(), 1);
        assert_eq!(s.reserve(), Err(Error::LeasesExhausted));
        assert!(s.retire(token));
        assert!(!s.retire(token));
        let (next, replacement) = admit(&mut s, kind);
        assert!(next > id);
        assert!(!s.retire(token));
        assert_eq!(s.id_for(token), None);
        assert_eq!(s.id_for(replacement), Some(next));
        assert_eq!(s.active_leases(), 1);
        assert_eq!(s.counts().render_retired, 1);
    }
}

#[test]
fn notify_must_complete_and_reentrant_cleanup_counts_only_once() {
    let mut s = Session::<1>::new().unwrap();
    let (id, token) = admit(&mut s, Instrument::Glass);
    let mut outer = s.begin(id, Command::Clean).unwrap();
    let mut next = Reply::Done;
    loop {
        match s.advance(&mut outer, next) {
            Advance::Effect(Effect::NotifyEnded) => break,
            Advance::Effect(e) => next = reply(e),
            other => panic!("Expected notification, got {other:?}"),
        }
    }
    assert!(s.get(id).unwrap().state().ended);
    assert_eq!(s.len(), 1);
    assert_eq!(s.counts().logical_ended, 0);
    let nested = run(&mut s, id, Command::Clean);
    assert!(!nested.iter().any(|e| matches!(e, Effect::NotifyEnded)));
    assert_eq!(s.len(), 1);
    assert!(matches!(
        s.advance(&mut outer, Reply::Done),
        Advance::Complete
    ));
    assert!(matches!(
        s.advance(&mut outer, Reply::Done),
        Advance::Complete
    ));
    assert!(s.is_empty());
    assert_eq!(s.counts().logical_ended, 1);
    assert_eq!(s.active_leases(), 1);
    assert!(s.retire(token));
}

#[test]
fn an_older_operation_survives_nested_cleanup_without_touching_replacement() {
    let mut s = Session::<1>::new().unwrap();
    let (id, token) = admit(&mut s, Instrument::Glass);
    let mut old = s.begin(id, Command::Volume(0.37)).unwrap();
    let Advance::Effect(first) = s.advance(&mut old, Reply::Done) else {
        panic!("Expected host effect");
    };
    run(&mut s, id, Command::Clean);
    assert!(s.retire(token));
    let (new_id, new_token) = admit(&mut s, Instrument::Glass);
    let mut next = reply(first);
    loop {
        match s.advance(&mut old, next) {
            Advance::Complete => break,
            Advance::Effect(e) => {
                if let Effect::Message(m) = e {
                    assert_eq!(m.token, token);
                }
                next = reply(e);
            }
            other => panic!("Unexpected old operation state: {other:?}"),
        }
    }
    assert_eq!(s.get(new_id).unwrap().token(), new_token);
    assert_eq!(s.counts().logical_ended, 1);
    assert_eq!(s.counts().allocated, 2);
}

#[test]
fn foreign_session_and_renderer_destruction_invalidate_old_operations() {
    let mut a = Session::<2>::new().unwrap();
    let mut b = Session::<2>::new().unwrap();
    let (id, token) = admit(&mut a, Instrument::Rhodes);
    let mut op = a.begin(id, Command::Clean).unwrap();
    assert!(matches!(
        b.advance(&mut op, Reply::Done),
        Advance::StaleOperation
    ));
    assert_eq!(a.len(), 1);
    assert_eq!(a.reserve().unwrap().token().slot, 2);
    a.after_renderer_drop();
    a.after_renderer_drop();
    assert_eq!(a.counts().forced, 2);
    assert_eq!(a.counts().logical_ended, 0);
    assert_eq!(a.counts().render_retired, 0);
    assert_eq!(a.active_leases(), 0);
    assert!(a.is_empty());
    assert!(matches!(
        a.advance(&mut op, Reply::Done),
        Advance::StaleOperation
    ));
    assert_eq!(a.reserve(), Err(Error::Closed));
    assert!(!a.retire(token));
}

/// Records what `Session::run` asks of a host.
#[derive(Default)]
struct Recorder {
    calls: Vec<String>,
}
impl note_audio_control::session::Effects for Recorder {
    fn now(&mut self) -> f64 {
        self.calls.push("now".into());
        0.2
    }
    fn cancel_pending_samples(&mut self, id: u32) -> Result<(), String> {
        self.calls.push(format!("cancel {id}"));
        Ok(())
    }
    fn release_organ_key(&mut self, _: VoiceToken, _: f64) -> Result<(), String> {
        self.calls.push("organ release".into());
        Ok(())
    }
    fn stop_organ_key(&mut self, _: VoiceToken, _: f64) -> Result<(), String> {
        self.calls.push("organ stop".into());
        Ok(())
    }
    fn rhodes_gain(&mut self, _: VoiceToken) -> Option<f32> {
        self.calls.push("gain".into());
        Some(0.4)
    }
    fn send(&mut self, _: note_audio_render::Message) -> Result<(), String> {
        self.calls.push("send".into());
        Ok(())
    }
    fn start_timer(&mut self, id: u32, _: f64) -> Result<TimerId, String> {
        self.calls.push(format!("timer {id}"));
        Ok(TimerId(19))
    }
    fn clear_timer(&mut self, id: u32, _: TimerId) {
        self.calls.push(format!("clear {id}"));
    }
    fn detach(&mut self, _: VoiceToken) {
        self.calls.push("detach".into());
    }
    fn ended(&mut self, id: u32) {
        self.calls.push(format!("ended {id}"));
    }
}
#[test]
fn run_executes_the_same_effects_as_stepping_and_ends_the_voice() {
    for kind in [Instrument::Glass, Instrument::Rhodes, Instrument::Organ] {
        let mut stepped = Session::<4>::new().unwrap();
        let mut ran = Session::<4>::new().unwrap();
        let (a, _) = admit(&mut stepped, kind);
        let (b, _) = admit(&mut ran, kind);
        let mut host = Recorder::default();
        for command in [
            Command::Initialize,
            Command::Release { at: None },
            Command::Clean,
        ] {
            let effects = run(&mut stepped, a, command);
            let before = host.calls.len();
            assert!(ran.run(b, command, &mut host).unwrap());
            // One host call per effect (clock and gain reads included).
            let timers = effects
                .iter()
                .filter(|e| matches!(e, Effect::ClearTimer(None)))
                .count();
            assert_eq!(
                host.calls.len() - before,
                effects.len() - timers,
                "{kind:?}"
            );
        }
        assert!(host.calls.contains(&format!("ended {b}")));
        assert!(ran.get(b).is_none(), "the logical voice ended");
        assert!(!ran.run(b, Command::Clean, &mut host).unwrap());
    }
}

/// A host whose renderer queue refuses messages while `full` is set.
struct QueueHost {
    full: bool,
    sent: usize,
}
impl note_audio_control::session::Effects for QueueHost {
    fn now(&mut self) -> f64 {
        0.2
    }
    fn cancel_pending_samples(&mut self, _: u32) -> Result<(), String> {
        Ok(())
    }
    fn release_organ_key(&mut self, _: VoiceToken, _: f64) -> Result<(), String> {
        Ok(())
    }
    fn stop_organ_key(&mut self, _: VoiceToken, _: f64) -> Result<(), String> {
        Ok(())
    }
    fn rhodes_gain(&mut self, _: VoiceToken) -> Option<f32> {
        Some(0.4)
    }
    fn send(&mut self, _: note_audio_render::Message) -> Result<(), String> {
        if self.full {
            return Err("Control queue full.".into());
        }
        self.sent += 1;
        Ok(())
    }
    fn start_timer(&mut self, _: u32, _: f64) -> Result<TimerId, String> {
        Ok(TimerId(19))
    }
    fn clear_timer(&mut self, _: u32, _: TimerId) {}
    fn detach(&mut self, _: VoiceToken) {}
    fn ended(&mut self, _: u32) {}
}

#[test]
fn a_release_the_renderer_never_received_leaves_the_voice_held_for_the_next_release() {
    for kind in [Instrument::Glass, Instrument::Rhodes] {
        let mut s = Session::<1>::new().unwrap();
        let (id, _) = admit(&mut s, kind);
        let mut host = QueueHost {
            full: false,
            sent: 0,
        };
        s.run(id, Command::Initialize, &mut host).unwrap();
        host.full = true;
        assert!(s.run(id, Command::Release { at: None }, &mut host).is_err());
        assert!(
            !s.get(id).unwrap().state().released,
            "{kind:?}: no envelope reached the renderer, so the key is still down"
        );
        host.full = false;
        let before = host.sent;
        assert!(s.run(id, Command::Release { at: None }, &mut host).unwrap());
        assert!(host.sent > before, "{kind:?}: the second release is sent");
        assert!(s.get(id).unwrap().state().released);
    }
}
