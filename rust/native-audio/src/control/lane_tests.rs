//! Automation of the controls beside the volume, through the real host and
//! renderer on a simulated clock (nothing reaches a device).
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::looper::Command;
use note_core::rack::RackAction;

const RATE: u32 = 48000;
const T0: RackStrip = RackStrip::Track(0);

struct Rig {
    host: Host,
    renderer: Renderer,
}
impl Rig {
    /// One organ chord held for the whole of a 16-beat song (8 seconds), dry.
    fn new() -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(60.0)).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        host.set_sound(SoundSettings { reverb: 0.0, ..host.snapshot().sound }).unwrap();
        let doc = note_core::loop_format::sanitize_audio(&serde_json::json!({
            "version":2, "length":16, "instruments":["organ"],
            "layers":[{"track":0,"notes":[{"id":1,"midi":60,"beat":0,"velocity":0.7,"duration":16}]}]
        }), note_core::config::TRACK_COUNT).unwrap();
        host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
        Self { host, renderer }
    }
    fn run(&mut self, seconds: f64) {
        let end = self.host.now() + seconds;
        while self.host.now() < end {
            let mut output = [0.0f32; BLOCK * 2];
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    /// How loud each side is over the next tenth of a second.
    fn sides(&mut self) -> [f64; 2] {
        let from = self.host.capture.frames().len();
        self.run(0.1);
        let heard = &self.host.capture.frames()[from..];
        [0, 1].map(|c| (heard.iter().map(|f| f64::from(f[c]).powi(2)).sum::<f64>() / heard.len() as f64).sqrt())
    }
    /// Where it sounds from: -1 left to 1 right.
    fn side(&mut self) -> f64 {
        let [l, r] = self.sides();
        assert!(l + r > 1e-4, "it sounds");
        (r - l) / (r + l)
    }
    fn lane(&mut self, strip: RackStrip, to: &str, points: Vec<[f64; 2]>) -> Result<std::sync::Arc<note_core::rack::RackState>> {
        let revision = self.host.loop_revision();
        self.host.rack(RackAction::Lane { strip, to: to.into(), points, revision }, None)
    }
    fn param(&self, key: &str) -> f64 {
        self.host.running_param(T0, "delay", key).unwrap().1.value
    }
    fn close(mut self) {
        self.host.stop("test").unwrap();
        self.run(crate::render::DRAIN_SECONDS);
    }
}

#[test]
fn a_pan_lane_is_followed_over_a_jump_and_lets_go() {
    let mut r = Rig::new();
    // Left for two bars, then right.
    r.lane(T0, "pan", vec![[0.0, 0.0], [8.0, 0.0], [8.01, 1.0]]).unwrap();
    r.host.loop_command(Command::Play).unwrap();
    r.run(1.0);
    assert!(r.side() < -0.95);
    // A turn of the knob under it is kept and not heard.
    r.host.set_mixer(0, note_core::mixer::Key::Pan, 0.5).unwrap();
    r.run(0.2);
    assert!(r.side() < -0.95);
    r.host.loop_command(Command::Locate(12.0)).unwrap();
    r.run(0.3);
    assert!(r.side() > 0.95);
    r.host.loop_command(Command::Locate(4.0)).unwrap();
    r.run(0.3);
    assert!(r.side() < -0.95);
    // Without its lane the control is where the hand left it.
    r.host.loop_command(Command::Undo).unwrap();
    r.run(0.3);
    let side = r.side();
    assert!(side > 0.2 && side < 0.9, "{side}");
    r.close();
}

#[test]
fn an_effects_lane_holds_it_while_its_rack_changes() {
    let mut r = Rig::new();
    let add = |unit_type: &str, at| RackAction::Add { strip: T0, unit_type: unit_type.into(), at };
    let set = |param: &str, value| RackAction::Set { strip: T0, unit: "delay".into(), param: param.into(), value };
    r.host.rack(add("delay", None), None).unwrap();
    r.host.rack(set("mix", 0.0), None).unwrap();
    assert!(r.lane(T0, "fx:delay.shimmer", vec![[0.0, 1.0]]).is_err(), "no such control");
    assert!(r.lane(T0, "send1", vec![[0.0, 1.0]]).is_err(), "no such channel");
    // All echo, an echo longer than the wait: the note is gone.
    r.host.rack(set("time", 1.0), None).unwrap();
    r.lane(T0, "fx:delay.mix", vec![[0.0, 1.0]]).unwrap();
    assert!(r.host.automated(T0, "fx:delay.mix"));
    r.host.loop_command(Command::Play).unwrap();
    r.run(0.3);
    let quiet = r.sides()[0];
    r.run(1.0);
    let echo = r.sides()[0];
    assert!(echo > quiet * 10.0, "{echo} after {quiet}");
    // Turned under its lane: kept for later, not sent.
    r.host.rack(set("mix", 0.25), None).unwrap();
    assert_eq!(r.param("mix"), 0.25);
    // The lane goes on in the rack as it runs anew.
    r.host.rack(add("phaser", Some(0)), None).unwrap();
    r.run(0.2);
    let lanes = r.host.wanted_lanes();
    let (layout, p) = r.host.running_param(T0, "delay", "mix").unwrap();
    let target = LaneTarget::Effect { place: RackPlace::Track(0), layout, index: p.index };
    assert_eq!((lanes.len(), lanes[0].target, lanes[0].rest), (1, target, 0.25));
    assert_eq!(r.host.racks.sent_lanes, lanes);
    // Without the effect there is no lane; undo brings both back.
    r.host.rack(RackAction::Clear { strip: T0 }, None).unwrap();
    r.run(0.1);
    assert!(r.host.wanted_lanes().is_empty() && r.host.racks.sent_lanes.is_empty());
    r.host.loop_command(Command::Undo).unwrap();
    r.run(0.1);
    assert_eq!(r.host.racks.sent_lanes.len(), 1);
    r.close();
}

/// Turned down at the playhead, the reverb stays down while a key is tried
/// at rest; a volume curve lets go for it, as it always has.
#[test]
fn at_rest_lanes_hold_their_controls_at_the_playhead() {
    let mut r = Rig::new();
    r.lane(T0, "pan", vec![[0.0, 1.0]]).unwrap();
    let revision = r.host.loop_revision();
    r.host.rack(RackAction::Volume { strip: T0, points: vec![[0.0, 0.0]], revision }, None).unwrap();
    r.run(0.1);
    r.host.player_on(60, 0.8).unwrap();
    r.run(0.3);
    assert!(r.side() > 0.95);
    assert!(!r.host.racks.automation_clock.1);
    r.close();
}

#[test]
fn a_track_that_sends_by_its_lane_alone_plays_apart() {
    let mut r = Rig::new();
    r.host.rack(RackAction::Shared { edit: note_core::loop_format::SharedEdit::Add }, None).unwrap();
    assert!(!r.host.track_apart(0));
    r.lane(T0, "send1", vec![[4.0, 0.0], [8.0, 1.0]]).unwrap();
    assert!(r.host.track_apart(0));
    r.host.loop_command(Command::Play).unwrap();
    r.run(5.0);
    r.host.loop_command(Command::Undo).unwrap();
    r.run(0.2);
    assert!(!r.host.track_apart(0));
    r.close();
}
