//! Undo of instrument, sound, strip, Mute and Solo through the real host and
//! renderer on a simulated clock (nothing reaches a device).
use super::*;
use crate::control::sound::{SoundAction, SoundTarget};
use crate::control::Choice;
use crate::render::{Renderer, BLOCK};
use note_core::drum_machine::{DrumEdit, StripChange};
use note_core::looper::{self, Command};
use note_core::mixer::Key;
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
        for id in ["note-synth", "note-bass"] {
            host.put_instrument(id, note_instrument::suite(id).unwrap())
                .unwrap();
        }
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
        self.host.hand_loop(command).unwrap();
        self.wait(0.05);
    }
    fn undo(&mut self) {
        self.command(Command::Undo);
    }
    fn redo(&mut self) {
        self.command(Command::Redo);
    }
    fn drag(&mut self, value: f64, gesture: u64) {
        self.host
            .hand_sound(SoundAction::Drag {
                target: SoundTarget::Track(0),
                values: vec![("k1".into(), value)],
                gesture,
            })
            .unwrap();
        self.wait(0.05);
    }
    fn knob(&mut self, value: f64) {
        self.host
            .hand_sound(SoundAction::Controls {
                target: SoundTarget::Track(0),
                values: vec![("k1".into(), value)],
            })
            .unwrap();
        self.wait(0.05);
    }
    fn fader(&mut self, strip: usize, value: f64, gesture: Option<u64>) {
        self.host
            .hand_mixer(strip, Key::Level, value, gesture)
            .unwrap();
        self.wait(0.05);
    }
    fn level(&self, strip: usize) -> f64 {
        self.host.mixer.strips()[strip].level
    }
    fn stored(&self) -> Option<f64> {
        self.host
            .sound_fields
            .track_controls(0)
            .and_then(|c| c.values.get("k1").copied())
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
    fn instrument(&mut self) -> String {
        self.host.track_definition(0).unwrap().0.id().to_owned()
    }
    fn view(&self) -> crate::control::LoopSnapshot {
        self.host.snapshot().looper.unwrap()
    }
    fn muted(&self) -> bool {
        self.view().state.tracks[0].muted
    }
    fn note(&mut self) {
        self.command(Command::Record);
        self.midi.packet(&mut self.host, &[0x90, 48, 98]).unwrap();
        self.wait(0.5);
        self.midi.packet(&mut self.host, &[0x80, 48, 0]).unwrap();
        self.wait(0.2);
        self.command(Command::Stop(String::new()));
    }
}

#[test]
fn mute_and_solo_are_steps_and_redo() {
    let mut r = Rig::new();
    assert!(!r.view().can_undo, "nothing set yet");
    r.command(Command::Mute(0.0, true));
    r.command(Command::Solo(0.0, true));
    assert!(r.view().can_undo);
    r.undo();
    assert!(r.muted() && !r.view().state.tracks[0].soloed);
    r.undo();
    assert!(!r.muted());
    assert!(!r.view().can_undo && r.view().can_redo);
    r.redo();
    r.redo();
    assert!(r.muted() && r.view().state.tracks[0].soloed);
}

#[test]
fn a_knob_drag_is_one_step_and_undo_restores_the_exact_setting() {
    let mut r = Rig::new();
    let rest = r.heard();
    r.drag(0.3, 1);
    r.drag(0.6, 1);
    r.drag(0.9, 1);
    r.wait(1.0);
    r.drag(0.2, 2);
    r.undo();
    assert_eq!(r.stored(), Some(0.9));
    r.undo();
    assert_eq!(r.stored(), None, "as before the first drag");
    assert_eq!(r.heard(), rest);
    assert!(!r.view().can_undo);
    r.redo();
    assert_eq!(r.stored(), Some(0.9));
    assert_eq!(r.heard(), 0.9);
}

#[test]
fn turns_with_no_gesture_join_only_when_close_together() {
    let mut r = Rig::new();
    r.knob(0.3);
    r.knob(0.4);
    r.wait(1.0);
    r.knob(0.8);
    r.undo();
    assert_eq!(r.stored(), Some(0.4));
    r.undo();
    assert_eq!(r.stored(), None);
}

#[test]
fn faders_the_master_and_the_reset_are_steps() {
    let mut r = Rig::new();
    let master = r.host.mixer.strips().len() - 1;
    let was = r.level(0);
    r.fader(master, -20.0, Some(9));
    r.host.hand_mixer(master, Key::High, 3.0, Some(10)).unwrap();
    r.wait(0.05);
    r.undo();
    assert_eq!((r.level(master), r.host.mixer.strips()[master].high), (-20.0, 0.0));
    r.undo();
    assert_eq!(r.level(master), was);
    assert!(!r.view().can_undo);
    r.fader(0, -6.0, Some(1));
    r.fader(0, -12.0, Some(1));
    r.fader(1, -3.0, Some(2));
    r.host.hand_reset_mixer(None).unwrap();
    r.wait(0.05);
    r.undo();
    assert_eq!(
        (r.level(0), r.level(1)),
        (-12.0, -3.0),
        "one step for the whole Reset"
    );
    r.undo();
    assert_eq!(r.level(1), was);
    r.undo();
    assert_eq!(r.level(0), was);
    r.redo();
    assert_eq!(r.level(0), -12.0);
}

#[test]
fn choosing_an_instrument_is_a_step() {
    let mut r = Rig::new();
    r.knob(0.7);
    r.wait(1.0);
    r.host
        .hand_instrument(None, Choice::Custom("note-bass".into()))
        .unwrap();
    r.wait(0.1);
    assert_eq!(r.instrument(), "note-bass");
    r.undo();
    assert_eq!(r.instrument(), "note-synth");
    assert_eq!(r.stored(), Some(0.7));
    assert_eq!(r.heard(), 0.7);
    r.redo();
    assert_eq!(r.instrument(), "note-bass");
    r.host
        .hand_instrument(Some(1), Choice::Custom("note-bass".into()))
        .unwrap();
    r.wait(0.1);
}

#[test]
fn steps_come_off_in_the_order_they_happened_around_a_take() {
    let mut r = Rig::new();
    r.command(Command::Mute(0.0, true));
    r.command(Command::Mute(0.0, false));
    r.note();
    r.fader(0, -9.0, None);
    r.undo();
    assert_eq!(r.view().notes.len(), 1, "the fader first");
    r.undo();
    assert_eq!(r.view().notes.len(), 0, "then the take");
    r.undo();
    assert!(r.muted(), "then the unmute");
    r.undo();
    assert!(!r.muted());
}

#[test]
fn undo_during_a_recording_takes_the_take_and_leaves_the_settings() {
    let mut r = Rig::new();
    r.command(Command::Mute(0.0, true));
    r.command(Command::Record);
    r.midi.packet(&mut r.host, &[0x90, 48, 98]).unwrap();
    r.wait(0.5);
    r.undo();
    assert!(r.view().notes.is_empty());
    assert!(!r.view().state.phase.in_pass(), "the recording ended");
    r.undo();
    assert!(r.muted(), "as it was before recording turned the Mute off");
    r.undo();
    assert!(!r.muted());
    r.redo();
    r.redo();
    r.redo();
    assert_eq!(r.view().notes.len(), 1, "Redo returns the take");
}

#[test]
fn undo_leaves_playback_running_and_playback_makes_no_steps() {
    let mut r = Rig::new();
    r.command(Command::Record);
    r.midi.packet(&mut r.host, &[0x90, 48, 98]).unwrap();
    r.wait(0.3);
    r.drag(0.9, 1);
    r.host
        .hand_sound(SoundAction::LetGo {
            target: SoundTarget::Track(0),
            gesture: 1,
        })
        .unwrap();
    r.wait(0.3);
    r.midi.packet(&mut r.host, &[0x80, 48, 0]).unwrap();
    r.command(Command::Stop(String::new()));
    r.command(Command::Locate(0.0));
    r.command(Command::Play);
    r.fader(0, -9.0, None);
    r.wait(2.0);
    r.undo();
    assert_eq!(r.view().state.state, looper::Mode::Playing);
    assert_ne!(
        r.level(0),
        -9.0,
        "playback added nothing on top of the fader"
    );
}

#[test]
fn a_step_follows_its_track_and_a_new_song_forgets_them() {
    let mut r = Rig::new();
    r.note();
    r.command(Command::AddTrack);
    r.fader(1, -9.0, None);
    r.command(Command::RemoveTrackAt(0.0));
    r.undo();
    r.undo();
    assert_eq!(r.level(1), r.level(0));
    r.command(Command::Mute(0.0, true));
    r.command(Command::NewSong);
    assert!(!r.view().can_undo && !r.view().can_redo);
}

#[test]
fn the_drums_mute_is_a_step() {
    let mut r = Rig::new();
    let latch = |on| DrumEdit::SetStrip {
        change: StripChange {
            mute: Some(on),
            ..Default::default()
        },
    };
    // In a song without drums it makes them: one step, back to none.
    r.host.hand_drum(latch(true), None).unwrap();
    r.wait(0.05);
    r.undo();
    assert!(r.view().document.is_none() && !r.view().can_undo);
    let hit = DrumEdit::Toggle { pattern: 0, voice: 0, step: 0 };
    r.host.hand_drum(hit, None).unwrap();
    r.host.hand_drum(latch(true), None).unwrap();
    r.wait(0.05);
    let muted = |r: &Rig| {
        let view = r.view();
        let doc: &looper::Document = view.document.as_ref().as_ref().unwrap();
        doc.drums.as_ref().unwrap().strip.mute
    };
    assert!(muted(&r));
    r.undo();
    assert!(!muted(&r));
}

#[test]
fn a_knob_no_part_took_while_recording_stays_where_the_hand_left_it() {
    let mut r = Rig::new();
    let start = r.heard();
    r.command(Command::Record);
    r.drag(0.8, 5);
    r.drag(0.3, 5);
    let let_go = SoundAction::LetGo {
        target: SoundTarget::Track(0),
        gesture: 5,
    };
    r.host.hand_sound(let_go).unwrap();
    r.command(Command::Stop(String::new()));
    assert!((r.heard() - 0.3).abs() < 1e-9, "{}", r.heard());
    assert_eq!(r.stored(), Some(0.3));
    r.undo();
    assert!((r.heard() - start).abs() < 1e-9 && r.stored().is_none());
    assert!(!r.view().can_undo, "one step");
    r.redo();
    assert_eq!(r.stored(), Some(0.3));
}

/// Everything a track and the song had comes back.
#[test]
fn clear_all_is_a_step_that_brings_back_every_setting() {
    use note_core::rack::{RackAction, RackStrip};
    let mut r = Rig::new();
    r.note();
    r.command(Command::AddTrack);
    let bass = Choice::Custom("note-bass".into());
    r.host.hand_instrument(Some(1), bass).unwrap();
    let knob = SoundAction::Drag {
        target: SoundTarget::Track(1),
        values: vec![("k1".into(), 0.7)],
        gesture: 3,
    };
    r.host.hand_sound(knob).unwrap();
    r.wait(0.05);
    r.fader(1, -9.0, Some(4));
    r.command(Command::Solo(1.0, true));
    r.command(Command::RenameTrack(1.0, Some("Low".into())));
    let strip = RackStrip::Track(1);
    let add = RackAction::Add {
        strip,
        unit_type: "delay".into(),
        at: None,
    };
    r.host.rack(add, None).unwrap();
    r.wait(0.05);
    let whole = |r: &mut Rig| {
        r.host.flush_sound_document().unwrap();
        r.host.adopt_stored_sound();
        let view = r.view();
        (
            serde_json::to_string(&*view.document).unwrap(),
            view.state.tracks[1].name.clone(),
            view.state.tracks[1].soloed,
            r.host.stored_track_sound(1),
            r.host.mixer.strips()[1],
        )
    };
    let before = whole(&mut r);
    assert_eq!(before.1.as_deref(), Some("Low"));
    r.command(Command::Clear);
    let view = r.view();
    assert!(view.document.is_none() && view.state.tracks_in_use == Some(1));
    assert_eq!(r.level(1), 0.0, "nothing of it stays behind");
    r.undo();
    assert_eq!(whole(&mut r), before);
    let owner = bus::Owner::Loop(Some(1));
    assert_eq!(r.host.instrument_for(owner).unwrap().id(), "note-bass");
    r.redo();
    assert!(r.view().document.is_none());
}

#[test]
fn release_tone_and_reverb_are_steps_and_the_monitor_level_is_not() {
    let mut r = Rig::new();
    let first = r.host.sound;
    for release in [0.5, 0.9, 1.3] {
        let sound = SoundSettings { release, ..r.host.sound };
        r.host.hand_voice(sound, Some(8)).unwrap();
        r.wait(0.05);
    }
    let sound = SoundSettings { reverb: 0.6, ..r.host.sound };
    r.host.hand_voice(sound, Some(9)).unwrap();
    let louder = SoundSettings { volume: 0.4, ..r.host.sound };
    r.host.hand_voice(louder, None).unwrap();
    r.undo();
    assert!((r.host.sound.release - 1.3).abs() < 1e-9);
    assert_eq!(r.host.sound.reverb, first.reverb);
    r.undo();
    assert!((r.host.sound.release - first.release).abs() < 1e-9);
    assert!(!r.view().can_undo, "one step a drag, none for the level");
    assert_eq!(r.host.sound.volume, 0.4, "which stays");
    r.redo();
    r.redo();
    assert!((r.host.sound.release - 1.3).abs() < 1e-9);
    assert_eq!(r.host.sound.reverb, 0.6);
    // It is the instrument's own: undone while another is played.
    let bass = Choice::Custom("note-bass".into());
    r.host.select_instrument(bass).unwrap();
    r.wait(0.05);
    let playing = r.host.sound;
    r.undo();
    assert_eq!(r.host.sound, playing);
    let synth = Choice::Custom("note-synth".into());
    r.host.select_instrument(synth).unwrap();
    assert_eq!(r.host.sound.reverb, first.reverb);
}

/// The Sound panel (`None`, the armed track) and a track's header.
#[test]
fn an_instrument_chosen_anywhere_opens_as_itself_in_one_step() {
    for from in [None, Some(0)] {
        let mut r = Rig::new();
        r.drag(0.9, 1);
        let choose = SoundAction::Choose {
            target: SoundTarget::Track(0),
            field: crate::control::sound::Field::Attitude,
            character: Some("worn-cassette".into()),
        };
        r.host.hand_sound(choose).unwrap();
        r.wait(0.6);
        let was = r.host.stored_track_sound(0);
        assert!(was.attitude.is_some() && was.controls.is_some());
        r.host
            .hand_instrument(from, Choice::Custom("note-bass".into()))
            .unwrap();
        r.wait(0.05);
        assert_eq!(r.instrument(), "note-bass");
        let opened = r.host.stored_track_sound(0);
        assert!(opened.attitude.is_none(), "{from:?}: {opened:?}");
        let start = r.heard();
        r.host.sound_fields.set_track_controls(0, None);
        assert_eq!(start, r.heard(), "{from:?}: its own starting position");
        r.host.sound_fields.set_track_controls(0, was.controls.clone());
        r.undo();
        assert_eq!(r.instrument(), "note-synth");
        assert_eq!(r.host.stored_track_sound(0), was, "{from:?}: one step");
        r.redo();
        assert_eq!(r.instrument(), "note-bass");
        assert!(r.host.stored_track_sound(0).attitude.is_none());
        // Choosing the one it plays is none.
        r.host
            .hand_instrument(from, Choice::Custom("note-bass".into()))
            .unwrap();
        r.undo();
        assert_eq!(r.instrument(), "note-synth");
    }
}

/// Comparing two instruments in a song costs neither its settings.
#[test]
fn an_instrument_chosen_again_has_its_knobs_as_they_were_left() {
    for from in [None, Some(0)] {
        let mut r = Rig::new();
        r.note();
        let rest = r.heard();
        r.drag(0.9, 1);
        r.wait(0.6);
        for id in ["note-bass", "note-organ", "note-synth"] {
            r.host.hand_instrument(from, Choice::Custom(id.into())).unwrap();
            r.wait(0.05);
        }
        assert_eq!(r.instrument(), "note-synth");
        assert!((r.heard() - 0.9).abs() < 1e-6 && rest != r.heard(), "{from:?}: {}", r.heard());
    }
}

/// A drag of a strip's Reverb is one step, moves only that track, and undo
/// puts the amount back; another instrument brings its own, undone with it.
#[test]
fn a_tracks_room_is_its_own_and_its_changes_are_steps() {
    let mut r = Rig::new();
    r.note();
    r.command(Command::AddTrack);
    r.command(Command::Arm(0.0));
    r.wait(0.05);
    let rooms = |r: &Rig| -> Vec<(Option<f64>, bool)> {
        r.host.mixer.strips()[..2].iter().map(|s| (s.reverb, s.reverb_added)).collect()
    };
    for value in [0.3, 0.5, 0.7] {
        r.host.hand_mixer(1, Key::Reverb, value, Some(4)).unwrap();
        r.wait(0.05);
    }
    assert_eq!(rooms(&r)[1], (Some(0.7), true));
    let armed = rooms(&r)[0];
    assert_eq!(armed, (None, false), "the other track, in a room of its own, has no amount to keep");
    r.undo();
    assert_eq!(rooms(&r), [armed, (None, false)], "one step for the drag: following again");
    assert_eq!(r.host.snapshot().mixer.strips()[1].reverb, Some(0.0), "in its instrument's own room");
    r.redo();
    assert_eq!(rooms(&r)[1], (Some(0.7), true));
    // The armed track's strip and the Sound panel's Reverb are one value.
    r.host.hand_mixer(0, Key::Reverb, 0.4, None).unwrap();
    r.wait(0.05);
    r.host.hand_voice(SoundSettings { reverb: 0.9, ..r.host.sound }, None).unwrap();
    r.wait(0.05);
    assert_eq!(rooms(&r), [(Some(0.9), true), (Some(0.7), true)]);
    r.undo();
    assert_eq!(rooms(&r)[0], (Some(0.4), true));
    // Another instrument on the armed track takes its own room, on that
    // track alone, and undo brings both back.
    r.host.hand_instrument(None, Choice::Custom("note-bass".into())).unwrap();
    r.wait(0.05);
    assert_eq!(rooms(&r), [(None, false), (Some(0.7), true)]);
    assert_eq!(r.host.snapshot().mixer.strips()[0].reverb, Some(0.0), "its own room: nothing sent");
    r.undo();
    assert_eq!(r.instrument(), "note-synth");
    assert_eq!(rooms(&r), [(Some(0.4), true), (Some(0.7), true)]);
}

/// A drag of a strip's Low cut is one step, saved with the song, off again
/// by undo; under its lowest corner it is off.
#[test]
fn a_low_cut_is_a_step_and_is_kept_with_the_song() {
    let mut r = Rig::new();
    r.note();
    let cut = |r: &Rig| r.host.mixer.strips()[0].low_cut;
    for value in [40.0, 90.0, 120.0] {
        r.host.hand_mixer(0, Key::LowCut, value, Some(4)).unwrap();
        r.wait(0.05);
    }
    assert_eq!(cut(&r), 120.0);
    let saved = r.host.music_settings().mixer;
    let mut read = r.host.mixer.clone();
    read.load_json(&saved.merge_json(serde_json::json!({})));
    assert_eq!(read.strips()[0].low_cut, 120.0);
    r.undo();
    assert_eq!(cut(&r), 0.0);
    let off = r.host.music_settings().mixer.merge_json(saved.merge_json(serde_json::json!({})));
    assert!(off["track1"].get("lowCut").is_none(), "off leaves no key: {off}");
    r.redo();
    assert_eq!(cut(&r), 120.0);
    r.host.hand_mixer(0, Key::LowCut, 12.0, None).unwrap();
    assert_eq!(cut(&r), 0.0);
}

/// The Master's loudness reads the finished music while the meters are on,
/// and starts over at Play.
#[test]
fn the_loudness_reading_follows_the_music_and_starts_over_at_play() {
    let mut r = Rig::new();
    assert!(r.host.snapshot().loudness.is_none(), "no meters, no reading");
    r.host.set_metering(true);
    r.wait(0.2);
    assert_eq!(r.host.snapshot().loudness.unwrap().true_peak, None, "silence");
    r.note();
    let read = r.host.snapshot().loudness.unwrap();
    assert!(read.true_peak.is_some_and(|v| v > -60.0 && v < 0.0), "{read:?}");
    assert!(read.integrated.is_some_and(|v| v > -70.0 && v < 0.0), "{read:?}");
    r.wait(3.0);
    r.command(Command::Play);
    let after = r.host.snapshot().loudness.unwrap();
    assert_eq!(after.integrated, None, "started over: {after:?}");
    r.wait(6.0);
    let after = r.host.snapshot().loudness.unwrap();
    assert!(after.true_peak.is_some(), "the loop is heard again: {after:?}");
}

#[path = "history_walk_tests.rs"]
mod walk;
