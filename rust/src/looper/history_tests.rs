//! The one undo history keeps its word: Undo brings back exactly what was
//! there, Redo exactly what was undone, whatever the step was.
use super::recording_tests::{close, Host};
use super::track_count_tests::desktop;
use super::*;
use drum_machine::DrumEdit;
use serde_json::json;

/// The whole song as the history keeps it (not the record target).
fn whole(looper: &Looper) -> String {
    let s = looper.state.borrow();
    let mut song = s.save();
    song.armed = 0;
    song.with_audio = None;
    for l in &mut song.layers {
        l.key = 0;
    }
    format!("{song:#?}")
}
fn undo(host: &mut Host, looper: &Looper) {
    host.run(looper, Command::Undo);
    put_back(host, looper);
}
fn redo(host: &mut Host, looper: &Looper) {
    host.run(looper, Command::Redo);
    put_back(host, looper);
}
/// The host's half of a settings step, for the settings the looper holds.
fn put_back(host: &mut Host, looper: &Looper) {
    let Response::Settings(settings) = host.run(looper, Command::TakeSettings) else {
        panic!("settings")
    };
    for (track, setting) in settings {
        let t = track.unwrap_or(0) as f64;
        match setting {
            Setting::Mute(on) => drop(host.run(looper, Command::Mute(t, on))),
            Setting::Solo(on) => drop(host.run(looper, Command::Solo(t, on))),
            _ => {}
        }
    }
}
/// `edit` is one step: Undo brings back the song before it, Redo the song
/// after it.
fn one_step(host: &mut Host, looper: &Looper, edit: impl FnOnce(&mut Host)) {
    let before = whole(looper);
    edit(host);
    let after = whole(looper);
    assert_ne!(before, after, "the edit changed the song");
    undo(host, looper);
    assert_eq!(whole(looper), before, "Undo");
    redo(host, looper);
    assert_eq!(whole(looper), after, "Redo");
}
fn can_undo(host: &mut Host, looper: &Looper) -> bool {
    host.bool(looper, Command::Query(Query::CanUndo))
}
fn message(host: &Host) -> String {
    host.events
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::Publish(p) if !p.message.is_empty() => Some(p.message.clone()),
            _ => None,
        })
        .unwrap_or_default()
}
fn phase(host: &mut Host, looper: &Looper) -> Phase {
    let Response::Phase(phase) = host.run(looper, Command::Query(Query::Phase)) else {
        panic!("phase")
    };
    phase
}
fn position(host: &mut Host, looper: &Looper) -> f64 {
    let Response::Number(at) = host.run(looper, Command::Query(Query::Position)) else {
        panic!("position")
    };
    at
}
fn load(host: &mut Host, looper: &Looper, value: serde_json::Value) {
    let data = loop_format::sanitize_audio(&value, crate::config::TRACK_COUNT).expect("a song");
    assert!(host.bool(looper, Command::Load(Document::from(data), String::new())));
}
fn note(midi: f64, beat: f64) -> serde_json::Value {
    json!({"id": midi, "beat": beat, "duration": 0.5, "midi": midi, "velocity": 0.5})
}
/// Two tracks, a part each, eight beats.
fn song(host: &mut Host, looper: &Looper) {
    load(
        host,
        looper,
        json!({"version": 5, "length": 8, "tracks": 2, "layers": [
            {"track": 0, "span": [0, 4], "notes": [note(60.0, 0.0), note(62.0, 2.0)]},
            {"track": 1, "span": [4, 8], "notes": [note(64.0, 5.0)]},
        ]}),
    );
}
fn drums(host: &mut Host, looper: &Looper) {
    let on = DrumEdit::Toggle {
        pattern: 0,
        voice: 0,
        step: 0,
    };
    host.run(
        looper,
        Command::Drum {
            edit: on,
            gesture: None,
        },
    );
}
fn wait(host: &mut Host, looper: &Looper, seconds: f64) {
    let to = host.time + seconds;
    host.tick_to(looper, to);
}
/// Half a second's note of `midi` on the armed track.
fn play_note(host: &mut Host, looper: &Looper, midi: f64) {
    host.press(looper, midi);
    wait(host, looper, 0.25);
    host.lift(looper, midi);
    wait(host, looper, 0.25);
}
fn turn(host: &Host, looper: &Looper, to: &str, before: f64, value: f64) -> bool {
    let track = looper.state.borrow().armed;
    looper.capture_move(host.time, host.tempo, track, "note-organ", to, before, value)
}

#[test]
fn undo_without_a_history_does_nothing() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    let before = whole(&looper);
    assert!(!can_undo(&mut host, &looper), "an opened song has none");
    undo(&mut host, &looper);
    assert_eq!(whole(&looper), before);
    assert!(!host.bool(&looper, Command::Query(Query::CanRedo)));
}

#[test]
fn undo_during_a_first_take_ends_it_and_redo_returns_the_take() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::NewSong);
    let empty = whole(&looper);
    host.run(&looper, Command::Record);
    play_note(&mut host, &looper, 60.0);
    undo(&mut host, &looper);
    assert_eq!(message(&host), "Take undone.");
    assert_eq!(phase(&mut host, &looper), Phase::Empty);
    assert_eq!(whole(&looper), empty);
    assert!(!can_undo(&mut host, &looper));
    redo(&mut host, &looper);
    let take = host.document(&looper).layers;
    assert_eq!(take.len(), 1);
    assert_eq!(take[0].notes[0].midi, 60.0);
}

#[test]
fn undo_during_an_overdub_plays_on_and_redo_returns_the_take_with_its_movement() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::AddTrack);
    host.run(&looper, Command::Arm(2.0));
    let before = whole(&looper);
    host.run(&looper, Command::Record);
    assert!(turn(&host, &looper, "k1", 0.2, 0.3));
    play_note(&mut host, &looper, 72.0);
    assert!(turn(&host, &looper, "k1", 0.2, 0.9));
    undo(&mut host, &looper);
    assert_eq!(message(&host), "Overdub undone.");
    assert_eq!(phase(&mut host, &looper), Phase::Playing, "the song plays on");
    assert_eq!(whole(&looper), before);
    redo(&mut host, &looper);
    let take = host.document(&looper).layers.pop().unwrap();
    assert_eq!(take.notes[0].midi, 72.0);
    assert_eq!(take.moves[0].to, "k1", "one Redo brings notes and movement");
    assert!(!host.bool(&looper, Command::Query(Query::CanRedo)));
}

#[test]
fn undo_during_an_overdub_that_kept_nothing_leaves_earlier_work_alone() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Quantize(0.0, 1.0));
    let before = whole(&looper);
    host.run(&looper, Command::Record);
    wait(&mut host, &looper, 0.5);
    undo(&mut host, &looper);
    assert_eq!(message(&host), "Overdub undone.");
    assert_eq!(whole(&looper), before);
    assert!(can_undo(&mut host, &looper), "the quantize is still a step");
}

#[test]
fn undo_during_a_recording_takes_back_what_was_muted_after_the_take_too() {
    let looper = Looper::new(Config {
        variable_tracks: true,
        midi_cycle_takes: true,
        ..Config::default()
    });
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::SetCycle(Some(0.0), Some(4.0)));
    host.run(&looper, Command::Arm(1.0));
    let before = whole(&looper);
    host.run(&looper, Command::Record);
    play_note(&mut host, &looper, 72.0);
    // Past the wrap: the first pass is kept, then track 1 is muted.
    wait(&mut host, &looper, 2.0);
    let change = Change {
        track: Some(0),
        before: Setting::Mute(false),
        after: Setting::Mute(true),
    };
    host.run(&looper, Command::Mute(0.0, true));
    host.run(
        &looper,
        Command::RememberSettings {
            changes: vec![change],
            gesture: None,
            at: host.time,
        },
    );
    undo(&mut host, &looper);
    assert_eq!(whole(&looper), before);
    redo(&mut host, &looper);
    redo(&mut host, &looper);
    assert_eq!(host.document(&looper).layers.len(), 3);
    assert!(host.document(&looper).muted[0]);
}

#[test]
fn a_knob_no_part_took_stays_where_the_hand_left_it_as_one_step() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::AddTrack);
    host.run(&looper, Command::Arm(2.0));
    host.run(&looper, Command::Record);
    wait(&mut host, &looper, 0.1);
    assert!(turn(&host, &looper, "k1", 0.2, 0.4));
    wait(&mut host, &looper, 0.1);
    assert!(turn(&host, &looper, "k1", 0.2, 0.7));
    host.run(&looper, Command::Finish(String::new()));
    let sound = |values: &[(&str, f64)]| {
        let controls = (!values.is_empty()).then(|| loop_format::TrackControls {
            instrument: "note-organ".into(),
            values: values.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        });
        let sound = loop_format::TrackSound {
            controls,
            ..Default::default()
        };
        vec![(Some(2), Setting::Sound(sound))]
    };
    let mut left = |command| {
        host.run(&looper, command);
        let Response::Settings(s) = host.run(&looper, Command::TakeSettings) else {
            panic!("settings")
        };
        s
    };
    let turned = sound(&[("k1", 0.7)]);
    assert_eq!(left(Command::TrackInfo), turned, "the host is to set it");
    assert_eq!(left(Command::Undo), sound(&[]));
    assert_eq!(left(Command::Redo), turned);
}

#[test]
fn an_effect_knob_no_part_took_stays_where_the_hand_left_it() {
    use loop_format::{Rack, RackStrip, RackUnit};
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::AddTrack);
    host.run(&looper, Command::Arm(2.0));
    let unit = RackUnit {
        kind: "phaser".into(),
        id: "phaser".into(),
        on: true,
        options: Default::default(),
        values: [("rate".to_owned(), 0.4)].into_iter().collect(),
    };
    let rack = Some(Rack {
        units: vec![unit],
        ..Default::default()
    });
    let strip = RackStrip::Track(2);
    assert!(host.bool(
        &looper,
        Command::Rack {
            strip,
            rack,
            gesture: None
        }
    ));
    one_step(&mut host, &looper, |host| {
        host.run(&looper, Command::Record);
        wait(host, &looper, 0.1);
        assert!(turn(host, &looper, "fx:phaser.rate", 0.4, 0.8));
        host.run(&looper, Command::Finish(String::new()));
        let rack = looper.state.borrow().racks.get(strip).cloned().unwrap();
        assert_eq!(rack.units[0].values["rate"], 0.8);
    });
}

#[test]
fn movement_a_part_took_leaves_the_knob_where_it_was() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Record);
    wait(&mut host, &looper, 0.1);
    assert!(turn(&host, &looper, "k1", 0.2, 0.7));
    host.run(&looper, Command::Finish(String::new()));
    assert!(!looper.settings_waiting());
    assert_eq!(host.document(&looper).layers[0].moves.len(), 1);
}

/// A part with takes, both holding wheels and knob movement.
fn takes(host: &mut Host, looper: &Looper) {
    let part = |take: f64, midi: f64| {
        json!({"track": 0, "span": [4, 8], "group": 1, "take": take, "active": take == 2.0,
            "notes": [note(midi, 5.0)],
            "wheels": [{"beat": 4, "bend": 8192}, {"beat": 6, "bend": 9000 + take as u16, "pad_y": 40}],
            "moves": [{"to": "k1", "points": [[4, 0.1], [7, take / 4.0]]},
                {"to": "fx:phaser.rate", "points": [[5, 0.5]]}]})
    };
    load(
        host,
        looper,
        json!({"version": 9, "length": 16, "tracks": 2, "layers": [part(1.0, 60.0), part(2.0, 64.0)]}),
    );
}
/// `layers` moved `by` beats and to `track`, as they should have been copied.
fn moved(layers: &[Layer], by: f64, track: f64, group: f64) -> Vec<Layer> {
    layers
        .iter()
        .map(|l| Layer {
            track,
            group: l.group.map(|_| group),
            wheels: l.shifted_wheels(by, false),
            moves: l.shifted_moves(by, false),
            span: l.span.map(|[a, b]| [a + by, b + by]),
            notes: vec![],
            ..l.clone()
        })
        .collect()
}
fn without_notes(layers: &[Layer]) -> Vec<Layer> {
    let mut layers = layers.to_vec();
    for l in &mut layers {
        l.notes.clear();
        l.key = 0;
    }
    layers
}
fn same(a: &[Layer], b: &[Layer]) {
    let text = |l: &[Layer]| serde_json::to_value(without_notes(l)).unwrap();
    assert_eq!(text(a), text(b));
}

#[test]
fn a_part_with_takes_duplicates_completely() {
    let looper = desktop();
    let mut host = Host::new();
    takes(&mut host, &looper);
    one_step(&mut host, &looper, |host| {
        let duplicate = Command::RegionDuplicate {
            index: 1.0,
            to: Some(8.0),
            track: None,
        };
        assert!(matches!(
            host.run(&looper, duplicate),
            Response::OptionalNumber(Some(n)) if n == 3.0
        ));
    });
    let layers = host.document(&looper).layers;
    let group = layers[2].group.unwrap();
    assert_ne!(Some(group), layers[0].group);
    same(&layers[2..], &moved(&layers[..2], 4.0, 0.0, group));
    assert_eq!(layers[3].notes[0].midi, 64.0);
}

#[test]
fn a_copied_part_carries_its_wheels_and_knob_movement() {
    let looper = desktop();
    let mut host = Host::new();
    takes(&mut host, &looper);
    let Response::Clip(Some(clip)) = host.run(&looper, Command::RegionsCopy(vec![0.0])) else {
        panic!("clip")
    };
    // Through the page's clipboard and back.
    let value = serde_json::to_value(&clip).unwrap();
    let clip = Clip::from_value(&value, crate::config::TRACK_COUNT).expect("a valid clip");
    one_step(&mut host, &looper, |host| {
        let paste = Command::RegionsPaste {
            clip: Some(PastedClip {
                regions: vec![],
                complete: Some(clip),
            }),
            track: Some(1.0),
            beat: Some(10.0),
        };
        assert!(matches!(host.run(&looper, paste), Response::Indexes(Some(_))));
    });
    let layers = host.document(&looper).layers;
    let group = layers[2].group.unwrap();
    same(&layers[2..], &moved(&layers[..2], 6.0, 1.0, group));
}

#[test]
fn a_trimmed_part_copies_the_movement_heard_in_it() {
    let looper = desktop();
    let mut host = Host::new();
    load(
        &mut host,
        &looper,
        json!({"version": 9, "length": 8, "tracks": 1, "layers": [
            {"track": 0, "span": [2, 6], "trimmed": true, "notes": [note(60.0, 0.0), note(62.0, 3.0)],
             "wheels": [{"beat": 0, "bend": 100}, {"beat": 3, "bend": 200}],
             "moves": [{"to": "k1", "points": [[0, 0.0], [8, 0.8]]}]}]}),
    );
    let Response::Clip(Some(clip)) = host.run(&looper, Command::RegionsCopy(vec![0.0])) else {
        panic!("clip")
    };
    let part = &clip.regions[0];
    assert_eq!(part.notes.len(), 1);
    let wheels: Vec<_> = part.wheels.iter().map(|w| (w.beat, w.bend)).collect();
    assert_eq!(wheels, [(0.0, 100), (1.0, 200)]);
    let points = &part.moves[0].points;
    assert!(close(points[0][1], 0.2) && close(points[1][1], 0.6), "{points:?}");
    assert_eq!((points[0][0], points[1][0]), (0.0, 4.0));
}

#[test]
fn clear_all_is_a_step_and_keeps_the_history_before_it() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::SetInstrument(1.0, Some("note-organ".into())));
    let opened = whole(&looper);
    host.run(&looper, Command::RenameTrack(1.0, Some("Organ".into())));
    host.run(&looper, Command::Quantize(1.0, 0.5));
    host.run(&looper, Command::SetLength(16.0));
    host.run(&looper, Command::SetCycle(Some(0.0), Some(4.0)));
    host.run(&looper, Command::Solo(1.0, true));
    host.run(&looper, Command::Mute(0.0, true));
    drums(&mut host, &looper);
    one_step(&mut host, &looper, |host| {
        host.run(&looper, Command::Clear);
        assert!(looper.state.borrow().is_clear());
    });
    // Everything before Clear all is still there to undo.
    for _ in 0..6 {
        undo(&mut host, &looper);
    }
    host.run(&looper, Command::Solo(1.0, false));
    host.run(&looper, Command::Mute(0.0, false));
    assert_eq!(whole(&looper), opened);
    for _ in 0..6 {
        redo(&mut host, &looper);
    }
    assert!(looper.state.borrow().is_clear());
}

#[test]
fn clear_all_empties_a_song_of_drums_alone_and_undo_returns_them() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::NewSong);
    drums(&mut host, &looper);
    one_step(&mut host, &looper, |host| {
        host.run(&looper, Command::Clear);
        assert_eq!(phase(host, &looper), Phase::Empty);
    });
    // With nothing left to take out it is no step.
    let steps = looper.state.borrow().undos.len();
    host.run(&looper, Command::Clear);
    assert_eq!(looper.state.borrow().undos.len(), steps);
}

#[test]
fn clear_all_during_a_take_keeps_the_take_for_undo() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::NewSong);
    host.run(&looper, Command::Record);
    play_note(&mut host, &looper, 60.0);
    host.run(&looper, Command::Clear);
    assert_eq!(phase(&mut host, &looper), Phase::Empty);
    undo(&mut host, &looper);
    assert_eq!(host.document(&looper).layers[0].notes[0].midi, 60.0);
}

#[test]
fn a_new_song_starts_a_new_history() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Quantize(0.0, 1.0));
    assert!(can_undo(&mut host, &looper));
    host.run(&looper, Command::NewSong);
    assert!(!can_undo(&mut host, &looper));
    let empty = whole(&looper);
    undo(&mut host, &looper);
    assert_eq!(whole(&looper), empty);
}

#[test]
fn deleting_the_last_part_keeps_mute_and_solo() {
    for by_note in [false, true] {
        let looper = desktop();
        let mut host = Host::new();
        song(&mut host, &looper);
        host.run(&looper, Command::RegionDelete(1.0));
        host.run(&looper, Command::Mute(0.0, true));
        host.run(&looper, Command::Solo(1.0, true));
        one_step(&mut host, &looper, |host| {
            if by_note {
                host.run(&looper, Command::DeleteNotes(vec![60.0, 62.0]));
            } else {
                host.run(&looper, Command::RegionDelete(0.0));
            }
            let s = looper.state.borrow();
            assert!(s.layers.is_empty());
            assert!(s.muted[0] && s.soloed[1]);
        });
    }
}

#[test]
fn deleting_the_last_part_while_the_drums_play_neither_stops_nor_moves_them() {
    for by_note in [false, true] {
        let looper = desktop();
        let mut host = Host::new();
        song(&mut host, &looper);
        host.run(&looper, Command::RegionDelete(1.0));
        drums(&mut host, &looper);
        host.run(&looper, Command::Play);
        wait(&mut host, &looper, 0.75);
        let at = position(&mut host, &looper);
        assert!(close(at, 1.5));
        if by_note {
            host.run(&looper, Command::DeleteNotes(vec![60.0, 62.0]));
        } else {
            host.run(&looper, Command::RegionDelete(0.0));
        }
        assert_eq!(phase(&mut host, &looper), Phase::Playing);
        assert_eq!(position(&mut host, &looper), at);
        undo(&mut host, &looper);
        assert_eq!(phase(&mut host, &looper), Phase::Playing);
        assert_eq!(position(&mut host, &looper), at);
    }
}

#[test]
fn the_loop_range_is_a_step_and_undo_while_playing_goes_on_from_the_same_beat() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Play);
    wait(&mut host, &looper, 2.5);
    assert!(close(position(&mut host, &looper), 5.0));
    one_step(&mut host, &looper, |host| {
        assert!(host.bool(&looper, Command::SetCycle(Some(4.0), Some(8.0))));
        assert!(close(position(host, &looper), 5.0));
    });
    assert!(close(position(&mut host, &looper), 5.0));
    // A range past the song's end takes the end with it, and back.
    one_step(&mut host, &looper, |host| {
        assert!(host.bool(&looper, Command::SetCycle(Some(4.0), Some(16.0))));
    });
    // The same range again is no step.
    let steps = looper.state.borrow().undos.len();
    host.run(&looper, Command::SetCycle(Some(4.0), Some(16.0)));
    assert_eq!(looper.state.borrow().undos.len(), steps);
}

#[test]
fn a_tracks_kind_is_a_step() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::AddTrack);
    one_step(&mut host, &looper, |host| {
        assert!(host.bool(&looper, Command::SetKind(2.0, TrackKind::Audio)));
    });
}

#[test]
fn arming_a_muted_track_unmutes_it_as_a_step() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Mute(1.0, true));
    one_step(&mut host, &looper, |host| {
        host.run(&looper, Command::Arm(1.0));
    });
}

#[test]
fn an_edit_and_a_setting_in_one_batch_are_one_step() {
    let tempo = |bpm| Setting::Solo(bpm);
    let setting = |at| Command::RememberSettings {
        changes: vec![Change {
            track: Some(1),
            before: tempo(false),
            after: tempo(true),
        }],
        gesture: None,
        at,
    };
    for setting_first in [false, true] {
        let looper = desktop();
        let mut host = Host::new();
        song(&mut host, &looper);
        let steps = looper.state.borrow().undos.len();
        one_step(&mut host, &looper, |host| {
            host.run(&looper, Command::BatchBegin);
            if setting_first {
                host.run(&looper, setting(0.0));
            }
            host.run(&looper, Command::RegionDelete(1.0));
            if !setting_first {
                host.run(&looper, setting(0.0));
            }
            host.run(&looper, Command::Solo(1.0, true));
            host.run(&looper, Command::BatchEnd);
        });
        assert_eq!(looper.state.borrow().undos.len(), steps + 1);
    }
}

#[test]
fn settings_never_push_recorded_work_out() {
    let looper = desktop();
    let mut host = Host::new();
    song(&mut host, &looper);
    host.run(&looper, Command::Quantize(0.0, 1.0));
    for i in 0..1000 {
        let change = Change {
            track: Some(0),
            before: Setting::Mute(i % 2 == 1),
            after: Setting::Mute(i % 2 == 0),
        };
        host.run(
            &looper,
            Command::RememberSettings {
                changes: vec![change],
                gesture: Some(i),
                at: 0.0,
            },
        );
    }
    let s = looper.state.borrow();
    assert_eq!(s.undos[0].kind, "quantize");
    assert_eq!(s.undos.len(), 1 + HISTORY_STEPS);
}

/// `cargo test --lib measure_history -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn measure_history_of_a_large_song_and_clear_all() {
    // The most notes a song holds, with no knob movement and the most.
    for points in [0, loop_format::MAX_MOVE_POINTS] {
        measure(loop_format::MAX_NOTES / 6 - 200, points);
    }
    measure(500, 1000);
}
fn measure(notes: usize, points: usize) {
    let resident = || {
        let id = std::process::id().to_string();
        let ps = std::process::Command::new("ps").args(["-o", "rss=", "-p", &id]).output().unwrap();
        String::from_utf8(ps.stdout).unwrap().trim().parse::<f64>().unwrap() / 1024.0
    };
    let looper = desktop();
    let mut host = Host::new();
    let layers: Vec<_> = (0..6)
        .map(|p| {
            let notes: Vec<_> = (0..notes)
                .map(|n| {
                    json!({"id": p * notes + n + 1, "beat": n as f64 * 0.02, "duration": 0.5,
                        "midi": 40 + n % 40, "velocity": 0.5})
                })
                .collect();
            let points: Vec<_> = (0..points)
                .map(|n| json!([n as f64 * 0.003, (n % 100) as f64 / 100.0]))
                .collect();
            let moves = if points.is_empty() { json!([]) } else { json!([{"to": "k1", "points": points}]) };
            json!({"track": p, "span": [0, 256], "notes": notes, "moves": moves})
        })
        .collect();
    load(&mut host, &looper, json!({"version": 9, "length": 256, "layers": layers}));
    let one = looper.state.borrow().save().size();
    let before = resident();
    let (mut most, mut heaviest, mut steps) = (0.0f64, 0, 0);
    for round in 0..90 {
        if round % 3 == 2 {
            host.run(&looper, Command::Clear);
        } else {
            let id = Some(f64::from(round + 1));
            let velocity = Some(0.1 + f64::from(round) / 200.0);
            let change = NoteChange { velocity, ..Default::default() };
            host.run(&looper, Command::EditNotes(vec![NoteEdit { id, change }]));
        }
        let s = looper.state.borrow();
        let kept: usize = s.undos.iter().chain(&s.redos).map(|h| h.size).sum();
        assert!(kept <= HISTORY_NOTES.max(one), "{kept}");
        (heaviest, steps) = (heaviest.max(kept), steps.max(s.undos.len()));
        drop(s);
        if round % 3 == 2 {
            undo(&mut host, &looper);
        }
        host.events.clear();
        most = most.max(resident() - before);
    }
    println!(
        "{} notes, {points} points a part: a step weighs {one}, at most {steps} steps \
         and {heaviest} of {HISTORY_NOTES} kept, {most:.0} MB more in use",
        notes * 6
    );
}
