//! The history and refusals through the real host, recorder and import
//! worker: a refusal is a notice and the session plays on, an import or a
//! tempo change is one step, and audio parts follow the tempo through Undo
//! and Redo.
use super::*;
use crate::control::sound::{Field, SoundAction, SoundTarget};
use crate::control::Choice;
use note_core::click_controller as click;
use note_core::looper::Response;
use note_core::rack::{RackAction, RackStrip};

fn undo(rig: &mut Rig) {
    rig.host.hand_loop(Command::Undo).unwrap();
    rig.step(0.05);
}
fn redo(rig: &mut Rig) {
    rig.host.hand_loop(Command::Redo).unwrap();
    rig.step(0.05);
}
fn tempo(rig: &Rig) -> f64 {
    rig.host.looping.as_ref().unwrap().tempo
}
fn notice(rig: &Rig) -> String {
    input(&rig.host).notice.unwrap_or_default()
}
fn steps(rig: &Rig) -> (bool, bool) {
    let view = rig.host.snapshot().looper.unwrap();
    (view.can_undo, view.can_redo)
}
/// The session is well: it plays a song and answers.
fn alive(rig: &mut Rig) {
    rig.step(0.1);
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.host.player_on(60, 0.8).unwrap();
    rig.step(0.05);
    rig.host.player_off(60).unwrap();
    rig.step(0.05);
    assert_eq!(rig.host.port.shared.fault.load(Ordering::Acquire), 0);
}

#[test]
fn a_track_too_heavy_to_duplicate_is_refused_and_the_session_plays_on() {
    let (mut rig, dir) = import_rig("too-heavy");
    let mut full = false;
    'fill: for strip in (0..5).map(RackStrip::Track).chain([RackStrip::Drums, RackStrip::Master]) {
        for _ in 0..note_instrument::rack::MAX_UNITS {
            if let RackStrip::Track(t) = strip {
                while rig.host.snapshot().looper.unwrap().state.tracks_in_use.unwrap() <= t {
                    rig.host.loop_command(Command::AddTrack).unwrap();
                }
            }
            let add = RackAction::Add { strip, unit_type: "reverb".into(), at: None };
            if rig.host.rack(add, None).is_err() {
                full = true;
                break 'fill;
            }
            rig.step(0.01);
        }
    }
    assert!(full, "the song's effects are at their limit");
    let before = json!(document(&rig.host));
    let used = rig.host.snapshot().looper.unwrap().state.tracks_in_use;
    let duplicate = Command::DuplicateTrack { track: 0, content: true };
    let answer = rig.host.hand_loop(duplicate).unwrap();
    assert!(matches!(answer, Response::Bool(false)), "{answer:?}");
    assert!(notice(&rig).contains("effects limit"), "{}", notice(&rig));
    assert_eq!(rig.host.snapshot().looper.unwrap().state.tracks_in_use, used);
    assert_eq!(json!(document(&rig.host)), before);
    alive(&mut rig);
    finish(rig, dir);
}

#[test]
fn a_character_that_is_gone_is_said_and_undo_goes_on() {
    let (mut rig, dir) = import_rig("character");
    let folder = dir.join("library");
    std::fs::create_dir_all(&folder).unwrap();
    rig.host
        .set_library_characters(vec![json!({
            "format": "note.character/1", "field": "attitude", "id": "my-pump",
            "name": "My pump", "description": "Ducks.", "words": ["pumping"],
            "chain": [{ "type": "compressor", "threshold_db": -30, "ratio": 4 }]
        })])
        .unwrap();
    let target = SoundTarget::Track(0);
    let choose = |character: Option<&str>| SoundAction::Choose {
        target,
        field: Field::Attitude,
        character: character.map(str::to_owned),
    };
    rig.host.hand_sound(choose(Some("my-pump"))).unwrap();
    rig.step(0.6);
    rig.host.hand_sound(choose(None)).unwrap();
    rig.step(0.6);
    rig.host.set_library_characters(vec![]).unwrap();
    undo(&mut rig);
    assert_eq!(rig.host.stored_track_sound(0).attitude, None);
    let said = rig.host.sound_snapshot().notice.unwrap_or_default();
    assert!(said.contains("my-pump"), "{said}");
    alive(&mut rig);
    // The history is whole on both sides of it.
    undo(&mut rig);
    assert_eq!(steps(&rig), (false, true));
    redo(&mut rig);
    redo(&mut rig);
    alive(&mut rig);
    finish(rig, dir);
}

#[test]
fn undo_to_an_instrument_that_is_gone_keeps_the_present_one_and_says_so() {
    let (mut rig, dir) = import_rig("gone");
    let folder = dir.join("library");
    std::fs::create_dir_all(&folder).unwrap();
    rig.host.set_library_folder(Some(folder));
    for (id, stock) in [("mine", "note-bass"), ("note-synth", "note-synth")] {
        let json = note_instrument::suite(stock).unwrap();
        let named = json.replacen(&format!("\"{stock}\""), &format!("\"{id}\""), 1);
        rig.host.put_instrument(id, &named).unwrap();
    }
    rig.step(0.05);
    rig.host.set_track_instrument(0, Choice::Custom("mine".into())).unwrap();
    rig.step(0.05);
    rig.host.hand_instrument(Some(0), Choice::Custom("note-synth".into())).unwrap();
    rig.step(0.05);
    rig.host.remove_instrument("mine").unwrap();
    rig.step(0.05);
    undo(&mut rig);
    let plays = rig.host.instrument_for(bus::Owner::Loop(Some(0))).unwrap();
    assert_eq!(plays.id(), "note-synth");
    let said = notice(&rig);
    assert!(said.contains("no longer here") && said.contains("Track 1 keeps"), "{said}");
    alive(&mut rig);
    finish(rig, dir);
}

#[test]
fn a_file_still_coming_in_when_the_song_changes_is_named() {
    let (mut rig, dir) = import_rig("late");
    let from = dir.join("from");
    let files = ["Take 3.wav", "Take 4.wav"].map(|n| song_file(&from, n, 100.0, 8, 48_000));
    let hold = |rig: &mut Rig| {
        let held = Arc::new(AtomicBool::new(true));
        rig.host.audio.as_mut().unwrap().imports.held = Some(held);
    };
    let song = {
        rig.host.hand_loop(Command::AddNote(0.0, looper::AddedNote {
            beat: Some(0.0), midi: Some(60.0), duration: Some(1.0), velocity: Some(0.5),
        })).unwrap();
        document(&rig.host).unwrap()
    };
    let changes = [
        ("open", Command::Load(song, String::new())),
        ("clear", Command::Clear),
        ("new", Command::NewSong),
    ];
    for (what, change) in changes {
        hold(&mut rig);
        rig.host.import_audio(vec![files[0].clone()], Some(1), 0.0).unwrap();
        rig.step(0.02);
        assert_eq!(input(&rig.host).imports.len(), 1, "{what}");
        rig.host.hand_loop(change).unwrap();
        assert_eq!(notice(&rig), "Take 3.wav was not added: the song changed.", "{what}");
        rig.step(0.1);
        assert!(input(&rig.host).imports.is_empty(), "{what}");
        assert!(audio_layers(&rig.host).is_empty(), "{what}");
    }
    hold(&mut rig);
    rig.host.import_audio(files.to_vec(), Some(1), 0.0).unwrap();
    rig.step(0.02);
    rig.host.hand_loop(Command::NewSong).unwrap();
    assert_eq!(notice(&rig), "Take 3.wav, Take 4.wav were not added: the song changed.");
    // With nothing coming in, there is nothing to say.
    let (mut quiet, other) = import_rig("late-quiet");
    quiet.host.hand_loop(Command::NewSong).unwrap();
    assert_eq!(notice(&quiet), "");
    alive(&mut rig);
    finish(quiet, other);
    finish(rig, dir);
}

#[test]
fn a_take_whose_recorder_is_gone_ends_with_a_notice_and_the_session_plays_on() {
    use crate::audio_input::RecorderCommand;
    let (mut rig, dir) = lifecycle_rig("recorder-gone");
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.hand_loop(Command::Record).unwrap();
    rig.step(0.4);
    assert!(input(&rig.host).recording.is_some());
    // It goes while it is writing. The writer is a thread of its own, and on a
    // busy machine it may not have read a block yet: that take would be empty.
    let lease = rig.lease.as_ref().unwrap();
    while lease.record_room() < crate::audio_input::RECORD_BLOCKS {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let recorder = &rig.host.audio.as_ref().unwrap().recorder;
    recorder.send(RecorderCommand::Shutdown).unwrap();
    while recorder.send(RecorderCommand::Abort).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rig.host.hand_loop(Command::Stop(String::new())).unwrap();
    rig.step(0.1);
    let said = notice(&rig);
    assert!(said.starts_with("The take could not be recorded"), "{said}");
    assert!(input(&rig.host).recording.is_none());
    assert!(!matches!(mode(&rig), looper::Mode::Recording | looper::Mode::Overdubbing));
    alive(&mut rig);
    finish(rig, dir);
}

/// What `follow_imports` and `follow_song_tempo` answer through, as every
/// command does.
#[test]
fn only_a_fault_ends_the_session() {
    use crate::control::Stopped;
    let (mut rig, dir) = import_rig("boundary");
    let declined: std::result::Result<(), _> = Err(Stopped::Declined("Not now.".into()));
    assert_eq!(rig.host.settled(declined), Ok(None));
    assert_eq!(notice(&rig), "Not now.");
    alive(&mut rig);
    let fault: std::result::Result<(), _> = Err(Stopped::Fault("The queue is full.".into()));
    assert!(rig.host.settled(fault).is_err());
    finish(rig, dir);
}

/// "Use its tempo".
#[test]
fn using_a_files_tempo_is_one_step_with_the_parts_length() {
    let (mut rig, dir) = import_rig("use-step");
    let file = song_file(&dir.join("from"), "loop.wav", 100.0, 16, 48_000);
    import_one(&mut rig, file, 0, 4.0);
    rig.step(0.05);
    let (before, was) = (layers(&rig), tempo(&rig));
    rig.host.answer_tempo_offer(TempoAnswer::Use).unwrap();
    rig.step(0.05);
    rig.until(follows);
    let (after, now) = (layers(&rig), tempo(&rig));
    assert!((now - 100.0).abs() < 1.0 && was == 120.0, "{was} to {now}");
    assert_ne!(before, after);
    undo(&mut rig);
    rig.until(follows);
    assert_eq!((layers(&rig), tempo(&rig)), (before.clone(), was));
    redo(&mut rig);
    rig.until(follows);
    assert_eq!((layers(&rig), tempo(&rig)), (after, now));
    // The step before it is the import.
    undo(&mut rig);
    undo(&mut rig);
    assert!(audio_layers(&rig.host).is_empty());
    assert_eq!(steps(&rig), (false, true));
    finish(rig, dir);
}

/// Typed, dragged and tapped.
#[test]
fn a_typed_a_dragged_and_a_tapped_tempo_are_a_step_each() {
    let (mut rig, dir) = import_rig("tempo-steps");
    let mut set = vec![tempo(&rig)];
    rig.host.hand_tempo(90.0, None).unwrap();
    set.push(90.0);
    rig.step(0.6);
    for bpm in 91..=99 {
        rig.host.hand_tempo(f64::from(bpm), Some(7)).unwrap();
        rig.step(0.02);
    }
    set.push(99.0);
    // Two runs of taps, half a second and three quarters apart.
    for gap in [0.5, 0.75] {
        rig.step(4.0);
        for _ in 0..5 {
            rig.host.hand_click(click::Command::TapTempo).unwrap();
            rig.step(gap);
        }
        let tapped = tempo(&rig);
        assert!((tapped - 60.0 / gap).abs() < 2.0, "{tapped}");
        set.push(tapped);
    }
    // Setting it to what it is is none.
    rig.host.hand_tempo(tempo(&rig), None).unwrap();
    for bpm in set.iter().rev().skip(1) {
        undo(&mut rig);
        assert_eq!(tempo(&rig), *bpm);
    }
    assert_eq!(steps(&rig), (false, true));
    for bpm in set.iter().skip(1) {
        redo(&mut rig);
        assert_eq!(tempo(&rig), *bpm);
    }
    assert_eq!(steps(&rig), (true, false));
    finish(rig, dir);
}

/// The parts say nothing about the tempo, and follow it.
#[test]
fn audio_follows_an_undone_and_redone_tempo_at_rest_and_while_playing() {
    let (mut rig, dir, _) = one_part("tempo-undo");
    let song = layers(&rig);
    rig.host.hand_tempo(140.0, None).unwrap();
    rig.step(0.02);
    rig.until(follows);
    on_the_beats(&hits(&mut rig, 0.0, 8.0), 0..8, 140.0, "typed");
    undo(&mut rig);
    rig.until(follows);
    assert_eq!(tempo(&rig), TAKE);
    on_the_beats(&hits(&mut rig, 0.0, 8.0), 0..8, TAKE, "undone");
    redo(&mut rig);
    rig.until(follows);
    on_the_beats(&hits(&mut rig, 0.0, 8.0), 0..8, 140.0, "redone");
    assert_eq!(layers(&rig), song, "a tempo change is no edit of the parts");
    // While it plays: the song goes on, and the hits land on its beats.
    for (step, bpm) in [(Command::Undo, TAKE), (Command::Redo, 140.0)] {
        rig.host.loop_command(Command::Stop(String::new())).unwrap();
        rig.step(0.3);
        rig.host.loop_command(Command::Locate(0.0)).unwrap();
        rig.host.loop_command(Command::Play).unwrap();
        rig.step(0.8);
        rig.host.hand_loop(step).unwrap();
        assert_eq!(tempo(&rig), bpm);
        rig.step(0.05);
        rig.until(follows);
        assert!(matches!(mode(&rig), looper::Mode::Playing));
        rig.step(0.4);
        let (now, beat) = position(&rig);
        let next = (beat.ceil() - beat) * 60.0 / bpm;
        rig.step(next + 3.0 * 60.0 / bpm);
        let found = heard_hits(&rig, now + next - 0.1, now + next + 2.5 * 60.0 / bpm);
        assert_eq!(found.len(), 3, "{bpm}: {found:?}");
        for (n, at) in found.iter().enumerate() {
            let off = (at - now - next - n as f64 * 60.0 / bpm).abs();
            assert!(off < TIGHT, "{bpm}: hit {n} is {:.2} ms off", off * 1000.0);
        }
    }
    assert_eq!(layers(&rig), song);
    finish(rig, dir);
}

/// Clear all with takes, their input, effects and drums.
#[test]
fn clear_all_is_one_step_with_takes_and_drums() {
    use note_core::drum_machine::DrumEdit;
    let (mut rig, dir) = import_rig("clear-all");
    let file = song_file(&dir.join("from"), "loop.wav", 120.0, 8, 48_000);
    import_one(&mut rig, file, 1, 0.0);
    let toggle = DrumEdit::Toggle { pattern: 0, voice: 0, step: 4 };
    rig.host.hand_drum(toggle, None).unwrap();
    let add = RackAction::Add { strip: RackStrip::Track(1), unit_type: "delay".into(), at: None };
    rig.host.rack(add, None).unwrap();
    rig.step(0.05);
    let song = json!(document(&rig.host));
    let take = take_of(&rig.host);
    rig.host.hand_loop(Command::Clear).unwrap();
    rig.step(0.1);
    assert!(document(&rig.host).is_none());
    assert_eq!(rig.host.snapshot().looper.unwrap().state.message, "Song cleared.");
    undo(&mut rig);
    rig.until(follows);
    assert_eq!(json!(document(&rig.host)), song);
    assert_eq!(take_of(&rig.host), take);
    assert!(take_path(&dir, &take).is_file(), "its file was never let go");
    assert!(input(&rig.host).takes.iter().any(|t| t.id == take && t.loaded));
    redo(&mut rig);
    assert!(document(&rig.host).is_none());
    // The drums alone can be cleared too.
    rig.host.hand_drum(DrumEdit::Toggle { pattern: 0, voice: 1, step: 0 }, None).unwrap();
    rig.host.hand_loop(Command::Clear).unwrap();
    assert!(document(&rig.host).is_none());
    undo(&mut rig);
    assert!(document(&rig.host).unwrap().drums.is_some());
    finish(rig, dir);
}
