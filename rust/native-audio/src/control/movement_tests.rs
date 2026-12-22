//! Recorded knob movement through the real host and renderer on a simulated
//! clock (nothing reaches a device).
use super::*;
use crate::control::sound::{SoundAction, SoundTarget};
use crate::control::Choice;
use crate::render::{Renderer, BLOCK};
use note_core::looper::{self, Command};
use note_core::rack::RackAction;
use std::sync::atomic::Ordering;

const RATE: u32 = 48000;

struct Rig {
    host: Host,
    renderer: Renderer,
    midi: crate::control::MidiPlayer,
}
impl Rig {
    fn new() -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(60.0)).unwrap();
        let json = note_instrument::suite("note-synth").unwrap();
        host.put_instrument("note-synth", json).unwrap();
        let mut midi = crate::control::MidiPlayer::default();
        midi.set_minilab(true);
        let mut rig = Self {
            host,
            renderer,
            midi,
        };
        rig.until(0.05);
        rig.host
            .select_instrument(Choice::Custom("note-synth".into()))
            .unwrap();
        rig.host.set_loop_tempo(120.).unwrap();
        rig.until(0.25);
        rig
    }
    fn until(&mut self, time: f64) {
        while self.host.now() < time {
            let mut output = [0.0f32; BLOCK * 2];
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn wait(&mut self, seconds: f64) {
        self.until(self.host.now() + seconds);
    }
    fn command(&mut self, command: Command) {
        self.host.loop_command(command).unwrap();
    }
    fn packet(&mut self, bytes: &[u8]) {
        self.midi.packet(&mut self.host, bytes).unwrap();
    }
    fn drag(&mut self, value: f64, gesture: u64) {
        self.host
            .sound(SoundAction::Drag {
                target: SoundTarget::Track(0),
                values: vec![("k1".into(), value)],
                gesture,
            })
            .unwrap();
    }
    fn let_go(&mut self, gesture: u64) {
        self.host
            .sound(SoundAction::LetGo {
                target: SoundTarget::Track(0),
                gesture,
            })
            .unwrap();
    }
    /// `k1` as the held notes and new notes get it.
    fn heard(&mut self) -> f64 {
        let (choice, compiled) = self.host.track_definition(0).unwrap();
        let compiled = compiled.unwrap();
        let macros = self
            .host
            .controls_on_track(choice.id(), &compiled, 0)
            .macros();
        let at = compiled
            .macros()
            .iter()
            .position(|m| m.name == "k1")
            .unwrap();
        macros[at]
    }
    fn stored(&self) -> Option<f64> {
        self.host
            .sound_fields
            .track_controls(0)
            .and_then(|c| c.values.get("k1").copied())
    }
    fn document(&self) -> looper::Document {
        let view = self.host.snapshot().looper.unwrap();
        view.document.as_ref().as_ref().unwrap().clone()
    }
    fn notes(&self) -> usize {
        self.host.snapshot().looper.unwrap().notes.len()
    }
    fn layer(&self) -> usize {
        self.host.snapshot().looper.unwrap().regions[0].layer
    }
    /// The first pass: a long note and a short one, `k1` dragged from rest to 0.9 half a
    /// second in and to 0.1 a second in. Two seconds, then stopped.
    fn take(&mut self) {
        self.command(Command::Record);
        self.packet(&[0x90, 48, 98]);
        self.wait(0.5);
        self.drag(0.9, 1);
        self.wait(0.5);
        self.drag(0.1, 1);
        self.let_go(1);
        self.wait(0.5);
        self.packet(&[0x80, 48, 0]);
        self.wait(0.1);
        self.packet(&[0x90, 55, 98]);
        self.wait(0.2);
        self.packet(&[0x80, 55, 0]);
        self.wait(0.2);
        self.command(Command::Stop(String::new()));
        self.wait(0.1);
    }
    /// Play from the top; returns the host time beat 0 sounds.
    fn play(&mut self) -> f64 {
        self.command(Command::Locate(0.0));
        self.command(Command::Play);
        let start = self.host.now() + note_core::transport::TIMING[2];
        self.until(start);
        start
    }
}

#[test]
fn a_turn_during_a_pass_is_recorded_played_back_and_leaves_the_setting() {
    let mut r = Rig::new();
    let rest = r.heard();
    r.take();
    assert_eq!(r.stored(), None, "the setting is not the take's");
    assert_eq!(r.heard(), rest, "stopped, the setting is heard");
    let doc = r.document();
    let lane = &doc.layers[0].moves[0];
    assert_eq!(lane.to, "k1");
    assert!(lane.points.iter().any(|p| p[1] == 0.9), "{:?}", lane.points);
    assert_eq!(
        lane.points.last().unwrap()[1],
        0.1,
        "latched to the end of the pass"
    );
    assert!(r.host.snapshot().looper.unwrap().regions[0].movement);

    let start = r.play();
    r.until(start + 0.3);
    assert!((r.heard() - rest).abs() < 1e-9, "before the turn");
    r.until(start + 0.75);
    assert!((r.heard() - 0.9).abs() < 1e-9);
    let heard = r.heard();
    assert_eq!(r.host.sound_snapshot().moving[0]["k1"], heard);
    assert_eq!(r.stored(), None, "playback changes no setting");
    r.until(start + 1.25);
    assert!((r.heard() - 0.1).abs() < 1e-9);
    r.command(Command::Stop(String::new()));
    r.wait(0.1);
    assert_eq!(r.heard(), rest);
    assert!(r.host.sound_snapshot().moving.iter().all(|m| m.is_empty()));
}

#[test]
fn a_hand_on_a_knob_wins_until_it_lets_go_and_the_loop_starts_again() {
    let mut r = Rig::new();
    r.take();
    let cycle = r.host.snapshot().looper.unwrap().state.cycle;
    let seconds = (cycle.end - cycle.start) * 0.5;
    let start = r.play();
    r.until(start + 0.75);
    r.drag(0.3, 7);
    r.until(start + 1.25);
    assert_eq!(r.heard(), 0.3, "the held hand wins over 0.1");
    assert_eq!(r.stored(), Some(0.3), "and it is the setting, as ever");
    r.until(start + seconds + 0.75);
    assert_eq!(r.heard(), 0.3, "still held after the loop came round");
    r.let_go(7);
    r.until(start + seconds + 1.25);
    assert_eq!(r.heard(), 0.3, "released: still the hand this cycle");
    r.until(start + 2. * seconds + 0.75);
    assert!((r.heard() - 0.9).abs() < 1e-9, "movement again");
    r.until(start + 2. * seconds + 1.25);
    assert!((r.heard() - 0.1).abs() < 1e-9);
}

#[test]
fn undo_takes_the_movement_first_then_the_notes() {
    let mut r = Rig::new();
    r.take();
    let moves = r.document().layers[0].moves.clone();
    r.command(Command::Undo);
    assert_eq!(r.notes(), 2);
    assert!(r.document().layers[0].moves.is_empty());
    r.command(Command::Undo);
    assert_eq!(r.notes(), 0);
    r.command(Command::Redo);
    assert!(r.document().layers[0].moves.is_empty());
    assert_eq!(r.notes(), 2);
    r.command(Command::Redo);
    assert_eq!(r.document().layers[0].moves, moves);
}

#[test]
fn a_song_keeps_its_movement_through_save_load_split_duplicate_and_clear() {
    let mut r = Rig::new();
    r.take();
    let saved = r.document();
    assert_eq!(saved.version, note_core::loop_format::MOVES_VERSION);
    let bytes = serde_json::to_vec(&saved).unwrap();
    let loaded: looper::Document = serde_json::from_slice(&bytes).unwrap();
    let mut fresh = Rig::new();
    fresh.command(Command::Load(loaded, String::new()));
    assert_eq!(fresh.document().layers[0].moves, saved.layers[0].moves);
    let start = fresh.play();
    fresh.until(start + 0.75);
    assert!((fresh.heard() - 0.9).abs() < 1e-9);
    fresh.command(Command::Stop(String::new()));
    fresh.wait(0.1);

    let layer = fresh.layer();
    fresh.command(Command::RegionSplit(layer as f64, 3.0));
    fresh.wait(0.05);
    let doc = fresh.document();
    assert_eq!(doc.layers.len(), 2);
    assert!(doc.layers.iter().all(|l| l.moves == saved.layers[0].moves));
    fresh.command(Command::Undo);
    fresh.wait(0.05);

    let layer = fresh.layer();
    fresh.command(Command::RegionDuplicate {
        index: layer as f64,
        to: Some(8.0),
        track: None,
    });
    fresh.wait(0.05);
    let doc = fresh.document();
    assert_eq!(doc.layers.len(), 2);
    let (a, b) = (&doc.layers[0].moves[0], &doc.layers[1].moves[0]);
    for (p, q) in a.points.iter().zip(&b.points) {
        assert!(
            (q[0] - p[0] - 8.0).abs() < 1e-9 && p[1] == q[1],
            "{a:?} {b:?}"
        );
    }
    fresh.command(Command::Undo);
    fresh.wait(0.05);

    let layer = fresh.layer();
    fresh.command(Command::RegionClearMovement(layer as f64));
    fresh.wait(0.05);
    assert!(fresh.document().layers[0].moves.is_empty());
    assert!(fresh.document().version < note_core::loop_format::MOVES_VERSION);
    assert_eq!(fresh.notes(), 2);
    fresh.command(Command::Undo);
    fresh.wait(0.05);
    assert_eq!(fresh.document().layers[0].moves, saved.layers[0].moves);
}

#[test]
fn a_later_pass_replaces_the_movement_from_its_first_touch() {
    let mut r = Rig::new();
    r.take();
    let first = r.document().layers[0].moves.clone();
    let start = r.play();
    r.command(Command::Record);
    r.until(start + 1.5);
    r.drag(0.6, 3);
    r.let_go(3);
    r.wait(0.3);
    r.command(Command::Stop(String::new()));
    r.wait(0.1);
    let lane = r.document().layers[0].moves[0].clone();
    assert!(
        lane.points.iter().any(|p| p[1] == 0.9),
        "kept before the touch: {lane:?}"
    );
    assert!(lane.points.iter().any(|p| p[1] == 0.6), "{lane:?}");
    assert_eq!(r.notes(), 2);
    r.command(Command::Undo);
    assert_eq!(
        r.document().layers[0].moves,
        first,
        "undo gives the first take's back"
    );
    assert_eq!(r.notes(), 2);
}

#[test]
fn a_rack_knob_records_movement_and_the_rack_follows_it() {
    let mut r = Rig::new();
    let strip = note_core::loop_format::RackStrip::Track(0);
    let racks = r
        .host
        .rack(
            RackAction::Add {
                strip,
                unit_type: "eq".into(),
                at: None,
            },
            None,
        )
        .unwrap();
    let unit = racks.strip(strip).unwrap().units[0].clone();
    let param = unit.params[0].clone();
    let to = if param.value < param.max {
        param.max
    } else {
        param.min
    };
    let value = |r: &mut Rig| r.host.rack_state().strip(strip).unwrap().units[0].params[0].value;
    r.wait(0.3);
    r.command(Command::Record);
    r.packet(&[0x90, 48, 98]);
    r.wait(0.5);
    r.host
        .rack(
            RackAction::Set {
                strip,
                unit: unit.id.clone(),
                param: param.key.clone(),
                value: to,
            },
            Some(11),
        )
        .unwrap();
    r.host.rack(RackAction::LetGo, Some(11)).unwrap();
    r.wait(0.5);
    r.packet(&[0x80, 48, 0]);
    r.wait(0.5);
    r.command(Command::Stop(String::new()));
    r.wait(0.3);
    assert_eq!(value(&mut r), param.value, "stopped, the song's rack");
    assert_eq!(
        r.document().layers[0].moves[0].to,
        format!("fx:{}.{}", unit.id, param.key)
    );
    let start = r.play();
    r.until(start + 0.3);
    assert_eq!(value(&mut r), param.value);
    r.until(start + 0.8);
    assert_eq!(value(&mut r), to);
    r.command(Command::Stop(String::new()));
    r.wait(0.3);
    assert_eq!(value(&mut r), param.value);
}

#[test]
fn recall_keeps_the_knob_turns_played_with_the_phrase() {
    use crate::control::recall_host::RecallResult;
    use note_core::recall::RecallAction as Action;
    let mut r = Rig::new();
    r.host.set_count_in(0).unwrap();
    let rest = r.heard();
    r.packet(&[0x90, 48, 98]);
    r.wait(0.5);
    r.drag(0.9, 1);
    r.let_go(1);
    r.wait(0.5);
    r.packet(&[0x80, 48, 0]);
    r.wait(0.2);
    r.packet(&[0x90, 55, 98]);
    r.wait(0.2);
    r.packet(&[0x80, 55, 0]);
    r.wait(0.1);
    let RecallResult::View(view) = r.host.recall(Action::Open).unwrap() else {
        panic!("a view")
    };
    r.host.recall(Action::Keep { token: view.token }).unwrap();
    r.wait(0.1);
    let doc = r.document();
    let lane = &doc.layers[0].moves[0];
    assert_eq!(lane.to, "k1");
    assert_eq!(lane.points[0][1], rest, "{lane:?}");
    assert_eq!(lane.points.last().unwrap()[1], 0.9, "{lane:?}");
    assert!(
        (lane.points.last().unwrap()[0] - 1.0).abs() < 0.1,
        "{lane:?}"
    );
}
