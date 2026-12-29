//! Shared channels through the real host and renderer on a simulated clock
//! (nothing reaches a device).
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::loop_format::SharedControl;
use note_core::looper::Command;
use note_core::rack::RackAction;

const RATE: u32 = 48000;
const T0: RackStrip = RackStrip::Track(0);

struct Rig {
    host: Host,
    renderer: Renderer,
}
impl Rig {
    /// Organ chords on tracks 1 and 2, the room off, playing.
    fn new() -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(60.0)).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        host.set_sound(SoundSettings { reverb: 0.0, ..host.snapshot().sound }).unwrap();
        let note = |id, midi, beat: f64| serde_json::json!({"id":id,"midi":midi,"beat":beat,"velocity":0.7,"duration":0.25});
        let doc = note_core::loop_format::sanitize_audio(&serde_json::json!({
            "version":2, "length":16, "instruments":["organ","organ"],
            "layers":[
                {"track":0,"notes":[note(1, 60, 0.0), note(2, 64, 4.0), note(3, 67, 8.0)]},
                {"track":1,"notes":[note(4, 48, 2.0), note(5, 52, 6.0), note(6, 55, 10.0)]}]
        }), note_core::config::TRACK_COUNT).unwrap();
        host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
        host.loop_command(Command::Play).unwrap();
        Self { host, renderer }
    }
    fn until(&mut self, time: f64) {
        while self.host.now() < time {
            let mut output = [0.0f32; BLOCK * 2];
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn level(&self, from: f64, to: f64) -> f64 {
        let frames = self.host.capture.frames();
        let at = |t: f64| (t * f64::from(RATE)) as usize;
        let x = &frames[at(from)..at(to)];
        let rms = (x.iter().map(|f| f64::from(f[0] + f[1]).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        20.0 * rms.max(1e-12).log10()
    }
    fn edit(&mut self, edit: SharedEdit) -> Arc<RackState> {
        self.host.rack(RackAction::Shared { edit }, None).unwrap()
    }
    fn send(&mut self, id: u32, strip: RackStrip, value: f64) {
        self.edit(SharedEdit::Send { id, strip, value });
    }
    fn close(mut self) {
        self.host.stop("test").unwrap();
        self.until(self.host.now() + crate::render::DRAIN_SECONDS);
    }
}

/// An echo on a shared channel answers the track that sends to it and no
/// other, whatever shared bus their instrument plays through.
#[test]
fn a_shared_echo_answers_only_what_is_sent_to_it() {
    let mut r = Rig::new();
    let state = r.edit(SharedEdit::Add);
    let id = r.host.song_shared()[0].id;
    let strip = RackStrip::Shared(id);
    assert!(state.strip(strip).unwrap().units.is_empty());
    let state = r.host.rack(RackAction::Add { strip, unit_type: "delay".into(), at: None }, None).unwrap();
    let unit = &state.strip(strip).unwrap().units[0];
    let mix = unit.params.iter().find(|p| p.key == "mix").unwrap();
    assert_eq!(mix.value, 1.0, "the effect alone");
    for (param, value) in [("time", 0.5), ("feedback", 0.0)] {
        r.host.rack(RackAction::Set { strip, unit: "delay".into(), param: param.into(), value }, None).unwrap();
    }
    r.send(id, T0, 1.0);
    assert!(r.host.track_apart(0) && !r.host.track_apart(1));
    r.host.port.shared.meters_requested.store(true, Ordering::Release);
    // Track 1 strikes at 2 s (heard again at 2.5 s), track 2 at 3 s (not).
    r.until(2.6);
    let meter = r.host.snapshot().shared_meters[0];
    assert_eq!(meter.id, id);
    r.until(4.0);
    let (note, echo) = (r.level(2.05, 2.15), r.level(2.55, 2.65));
    assert!(echo > note - 12.0, "{echo} after {note}");
    let (other, after) = (r.level(3.05, 3.15), r.level(3.55, 3.65));
    assert!(after < other - 40.0, "{after} after {other}");
    // Muted, the echo is gone; the track plays on.
    r.edit(SharedEdit::Mute { id, on: true });
    r.until(5.0);
    assert!(r.level(4.55, 4.65) < r.level(4.05, 4.15) - 40.0);
    r.close();
}

/// A shared rack with look-ahead holds the whole mix back, undo and a
/// removal give it up again, and a flurry of edits never faults.
#[test]
fn channels_come_and_go_with_the_song() {
    let mut r = Rig::new();
    r.until(0.5);
    let latency = |r: &Rig| r.host.port.shared.monitor_latency.load(Ordering::Acquire);
    let before = latency(&r);
    r.edit(SharedEdit::Add);
    let id = r.host.song_shared()[0].id;
    let strip = RackStrip::Shared(id);
    r.host.rack(RackAction::Add { strip, unit_type: "limiter".into(), at: None }, None).unwrap();
    r.send(id, T0, 0.5);
    r.until(1.0);
    assert!(latency(&r) > before);
    assert!(r.host.racks_settled());
    for _ in 0..3 {
        r.host.loop_command(Command::Undo).unwrap();
    }
    r.until(1.5);
    assert_eq!(latency(&r), before);
    assert!(r.host.song_shared().is_empty() && r.host.shared.running.is_empty());
    assert!(r.host.rack_state().strip(strip).is_none());
    for _ in 0..20 {
        r.edit(SharedEdit::Add);
        r.edit(SharedEdit::Remove { id });
    }
    for _ in 0..12 {
        r.edit(SharedEdit::Add);
    }
    r.until(2.0);
    assert_eq!(r.host.shared.running.len(), 12);
    assert!(r.host.shared.leaving.is_empty(), "everything came back");
    assert!(r.host.racks_settled());
    let set = SharedEdit::Set { id: 99, control: SharedControl::Level, value: 0.0 };
    r.edit(set);
    assert!(r.host.rack(RackAction::Clear { strip: RackStrip::Shared(99) }, None).is_err());
    // An empty song forgets them.
    r.host.loop_command(Command::Clear).unwrap();
    r.until(2.5);
    assert!(r.host.shared.running.is_empty());
    r.close();
}

/// A full command queue: the channel, its settings and its rack are sent
/// once there is room.
#[test]
fn a_full_queue_only_delays_a_shared_channel() {
    let mut r = Rig::new();
    r.until(0.5);
    while r.host.port.commands.sustain(false).is_ok() {}
    r.edit(SharedEdit::Add);
    let id = r.host.song_shared()[0].id;
    let strip = RackStrip::Shared(id);
    r.host.rack(RackAction::Add { strip, unit_type: "delay".into(), at: None }, None).unwrap();
    assert!(!r.host.racks_settled());
    assert!(r.host.racks.notice.is_none());
    r.until(0.7);
    assert!(r.host.racks_settled());
    assert_eq!(r.host.rack_state().strip(strip).unwrap().units.len(), 1);
    r.close();
}
