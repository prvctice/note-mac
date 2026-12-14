//! The song's control rules as tables: every host that runs the looper is
//! held to these (the desktop's `Host`, the browser's session).
use super::*;
use crate::looper::{ClipNote, NoteChange, NoteEdit};

fn debug<T: std::fmt::Debug>(value: T) -> String {
    format!("{value:?}")
}

#[test]
fn the_looper_runs_as_the_app_runs_it() {
    for audio in [true, false] {
        let config = looper_config(audio);
        assert_eq!(config.tracks, TRACK_COUNT);
        assert_eq!(config.lookahead, transport::TIMING[0]);
        assert_eq!(config.lead, transport::TIMING[2]);
        assert_eq!(config.interval, transport::TIMING[1]);
        assert!(config.click);
        assert_eq!(config.audio, audio);
        assert!(config.variable_tracks);
        // The rest as the looper's defaults.
        let defaults = looper::Config::default();
        assert_eq!(config.looping, defaults.looping);
        assert_eq!(config.midi_cycle_takes, defaults.midi_cycle_takes);
        assert_eq!(config.audio_count_in, defaults.audio_count_in);
    }
}

#[test]
fn each_transport_and_track_message_is_one_looper_command() {
    let cases: &[(&str, Option<u8>, Option<f64>, &str)] = &[
        ("record", None, None, "Record"),
        ("play", None, None, "Play"),
        ("finish", None, None, "Finish(\"\")"),
        ("stop", None, None, "Stop(\"\")"),
        ("undo", None, None, "Undo"),
        ("redo", None, None, "Redo"),
        ("clear", None, None, "Clear"),
        ("addTrack", None, None, "AddTrack"),
        ("removeTrack", None, None, "RemoveTrack"),
        ("removeTrack", Some(2), None, "RemoveTrackAt(2.0)"),
        ("arm", Some(1), None, "Arm(1.0)"),
        ("mute", Some(3), Some(1.0), "Mute(3.0, true)"),
        ("mute", Some(3), Some(0.0), "Mute(3.0, false)"),
        ("mute", Some(3), None, "Mute(3.0, false)"),
        ("solo", Some(0), Some(1.0), "Solo(0.0, true)"),
        ("solo", Some(0), Some(0.5), "Solo(0.0, false)"),
        ("clearTrack", Some(2), None, "ClearTrack(2.0)"),
        ("quantize", Some(1), Some(0.25), "Quantize(1.0, 0.25)"),
        ("quantize", Some(1), Some(0.0), "Quantize(1.0, 0.0)"),
        (
            "targets",
            Some(1),
            Some(2.0),
            "RecordTargets { midi: Some(1.0), audio: Some(2.0) }",
        ),
        (
            "targets",
            None,
            Some(2.0),
            "RecordTargets { midi: None, audio: Some(2.0) }",
        ),
        // A track the engine does not have is no MIDI target.
        (
            "targets",
            Some(9),
            None,
            "RecordTargets { midi: None, audio: None }",
        ),
        (
            "targets",
            Some(0),
            Some(f64::NAN),
            "RecordTargets { midi: Some(0.0), audio: None }",
        ),
        ("loop", None, Some(1.0), "SetLoop(true)"),
        ("loop", None, Some(0.0), "SetLoop(false)"),
        ("loop", None, None, "SetLoop(false)"),
        ("length", None, Some(0.0), "SetLength(0.0)"),
        ("length", None, Some(4096.0), "SetLength(4096.0)"),
        ("locate", None, Some(12.5), "Locate(12.5)"),
        ("locate", None, Some(0.0), "Locate(0.0)"),
    ];
    for (action, track, value, expected) in cases {
        let command = loop_command(action, *track, *value)
            .unwrap_or_else(|why| panic!("{action} {track:?} {value:?}: {why}"));
        assert_eq!(debug(command), *expected, "{action} {track:?} {value:?}");
    }
}

#[test]
fn a_track_message_out_of_range_is_refused_with_its_reason() {
    let last = TRACK_COUNT as u8;
    let cases: &[(&str, Option<u8>, Option<f64>, &str)] = &[
        ("removeTrack", Some(last), None, "Invalid track"),
        ("arm", None, None, "Invalid track"),
        ("arm", Some(last), None, "Invalid track"),
        ("mute", Some(last), Some(1.0), "Invalid track"),
        ("solo", None, Some(1.0), "Invalid track"),
        ("clearTrack", Some(200), None, "Invalid track"),
        ("quantize", Some(last), Some(0.25), "Invalid track"),
        ("quantize", Some(0), None, "Invalid quantize"),
        ("quantize", Some(0), Some(f64::NAN), "Invalid quantize"),
        ("quantize", Some(0), Some(f64::INFINITY), "Invalid quantize"),
        ("length", None, None, "Invalid length"),
        ("length", None, Some(-0.5), "Invalid length"),
        ("length", None, Some(4096.5), "Invalid length"),
        ("length", None, Some(f64::NAN), "Invalid length"),
        ("locate", None, None, "Invalid position"),
        ("locate", None, Some(-1.0), "Invalid position"),
        ("locate", None, Some(5000.0), "Invalid position"),
        ("locate", None, Some(f64::INFINITY), "Invalid position"),
        (
            "rewind",
            None,
            None,
            "This track action is not connected in Phase 1",
        ),
        (
            "",
            None,
            None,
            "This track action is not connected in Phase 1",
        ),
        // Names are exact.
        (
            "Record",
            None,
            None,
            "This track action is not connected in Phase 1",
        ),
    ];
    for (action, track, value, expected) in cases {
        let why = loop_command(action, *track, *value)
            .map(debug)
            .expect_err(&format!("{action} {track:?} {value:?} was taken"));
        assert_eq!(why, *expected, "{action} {track:?} {value:?}");
    }
}

#[test]
fn a_track_takes_a_name_of_a_few_lines_or_none() {
    assert_eq!(
        rename_track(1, Some("Bass".into())).map(debug).as_deref(),
        Some("RenameTrack(1.0, Some(\"Bass\"))")
    );
    assert_eq!(
        rename_track(0, None).map(debug).as_deref(),
        Some("RenameTrack(0.0, None)")
    );
    assert!(rename_track(3, Some("x".repeat(400))).is_some());
    assert!(rename_track(3, Some("x".repeat(401))).is_none());
    assert!(rename_track(TRACK_COUNT as u8, Some("Bass".into())).is_none());
    assert!(rename_track(TRACK_COUNT as u8, None).is_none());
}

#[test]
fn tempo_and_count_in_are_bounded() {
    for bpm in [30.0, 30.5, 100.0, 240.0] {
        assert!(admits_tempo(bpm), "{bpm}");
    }
    for bpm in [29.99, 240.01, 0.0, -100.0, f64::NAN, f64::INFINITY] {
        assert!(!admits_tempo(bpm), "{bpm}");
    }
    for bars in [0, 1, 2] {
        assert!(admits_count_in(bars), "{bars}");
    }
    for bars in [3, 4, 255] {
        assert!(!admits_count_in(bars), "{bars}");
    }
}

#[test]
fn each_click_message_is_one_click_command() {
    use click_controller::Command as Click;
    let cases: &[(Option<&str>, Option<bool>, Result<Click, &str>)] = &[
        (None, None, Ok(Click::Tap)),
        (Some("tap"), Some(true), Ok(Click::Tap)),
        (Some("tapTempo"), None, Ok(Click::TapTempo)),
        (Some("set"), Some(true), Ok(Click::Set(true))),
        (Some("set"), Some(false), Ok(Click::Set(false))),
        (Some("set"), None, Err("Missing click state")),
        (Some("start"), None, Ok(Click::Start)),
        (Some("stop"), None, Ok(Click::Stop)),
        (Some("sync"), None, Ok(Click::Sync)),
        (Some("meter"), None, Err("Unknown click action")),
        (Some(""), None, Err("Unknown click action")),
    ];
    for (action, enabled, expected) in cases {
        assert_eq!(
            click_command(*action, *enabled),
            *expected,
            "{action:?} {enabled:?}"
        );
    }
}

fn clip() -> Clip {
    Clip {
        kind: "note-region-clip".into(),
        version: 2,
        regions: vec![],
    }
}
fn edit(id: f64) -> NoteEdit {
    NoteEdit {
        id: Some(id),
        change: NoteChange {
            beat: Some(2.0),
            ..NoteChange::default()
        },
    }
}
fn note(beat: f64, midi: f64) -> ClipNote {
    ClipNote {
        beat,
        duration: 0.5,
        midi,
        velocity: 0.75,
    }
}
fn place(initialize_length: Option<f64>) -> NoteAction {
    NoteAction::Place {
        track: 1,
        at: 4.0,
        notes: vec![note(0.0, 60.0), note(1.0, 64.0), note(2.0, 67.0)],
        initialize_length,
    }
}
/// One of each timeline edit, by name.
fn every_action() -> Vec<(&'static str, NoteAction)> {
    vec![
        ("edit", NoteAction::Edit(vec![edit(3.0)])),
        ("delete", NoteAction::Delete(vec![3.0, 4.0])),
        ("place", place(None)),
        ("place+length", place(Some(16.0))),
        (
            "regionMove",
            NoteAction::RegionMove {
                layer: 2,
                delta: -1.0,
                track: Some(3),
            },
        ),
        (
            "regionLoop",
            NoteAction::RegionLoop {
                layer: 2,
                times: 3.0,
            },
        ),
        ("regionCopy", NoteAction::RegionCopy { layer: 1 }),
        (
            "regionPaste",
            NoteAction::RegionPaste {
                clip: clip(),
                track: 2,
                at: 8.0,
            },
        ),
        ("regionDuplicate", NoteAction::RegionDuplicate { layer: 0 }),
        (
            "regionDuplicateAt",
            NoteAction::RegionDuplicateAt {
                layer: 1,
                track: 2,
                at: 8.5,
            },
        ),
        ("regionDelete", NoteAction::RegionDelete { layer: 5 }),
        (
            "regionTrim",
            NoteAction::RegionTrim {
                layer: 4,
                start: 1.0,
                end: 3.0,
            },
        ),
        ("regionSplit", NoteAction::RegionSplit { layer: 4, at: 2.0 }),
        ("clearTrack", NoteAction::ClearTrack { track: 3 }),
        ("length", NoteAction::Length { length: 32.0 }),
        ("locate", NoteAction::Locate { at: 6.0 }),
        (
            "chooseTake",
            NoteAction::ChooseTake {
                group: 7.0,
                take: 2.0,
            },
        ),
        (
            "deleteTake",
            NoteAction::DeleteTake {
                group: 7.0,
                take: 2.0,
            },
        ),
        (
            "cycle",
            NoteAction::Cycle {
                start: 4.0,
                end: 8.0,
            },
        ),
    ]
}

#[test]
fn every_edit_runs_while_paused_or_playing_at_its_revision() {
    for mode in [Mode::Paused, Mode::Playing] {
        for (name, action) in every_action() {
            assert_eq!(
                admit_note_action(mode, 9, 9, &action),
                None,
                "{name} {mode:?}"
            );
            assert_eq!(
                admit_note_action(mode, 9, 8, &action),
                Some(EditRefusal::Revision),
                "{name} {mode:?}"
            );
        }
    }
}

#[test]
fn a_pass_holds_every_edit_but_a_locate_while_overdubbing() {
    for (name, action) in every_action() {
        assert_eq!(
            admit_note_action(Mode::Recording, 9, 9, &action),
            Some(EditRefusal::Pass),
            "{name} recording"
        );
        let overdub = admit_note_action(Mode::Overdubbing, 9, 9, &action);
        if name == "locate" {
            assert_eq!(overdub, None);
            // A stale locate is still stale.
            assert_eq!(
                admit_note_action(Mode::Overdubbing, 9, 8, &action),
                Some(EditRefusal::Revision)
            );
        } else {
            assert_eq!(overdub, Some(EditRefusal::Pass), "{name} overdubbing");
        }
        // The pass is the reason, whatever the revision.
        assert_eq!(
            admit_note_action(Mode::Recording, 9, 1, &action),
            Some(EditRefusal::Pass),
            "{name}"
        );
    }
}

#[test]
fn an_empty_song_accepts_a_ruler_range_or_a_paste_that_gives_it_a_length() {
    for (name, action) in every_action() {
        let taken = matches!(name, "cycle" | "length" | "place+length" | "regionPaste");
        assert_eq!(
            admit_note_action(Mode::Empty, 0, 0, &action),
            (!taken).then_some(EditRefusal::Engine),
            "{name}"
        );
        if taken {
            assert_eq!(
                admit_note_action(Mode::Empty, 1, 0, &action),
                Some(EditRefusal::Revision),
                "{name}"
            );
        }
    }
}

#[test]
fn each_edit_is_its_looper_command() {
    let expected = [
        ("edit", "EditNotes([NoteEdit { id: Some(3.0), change: NoteChange { beat: Some(2.0), midi: None, duration: None, velocity: None } }])"),
        ("delete", "DeleteNotes([3.0, 4.0])"),
        ("regionMove", "RegionMove { index: 2.0, delta: -1.0, track: Some(3.0) }"),
        ("regionLoop", "RegionLoop(2.0, 3.0)"),
        ("regionCopy", "RegionsCopy([1.0])"),
        ("regionPaste", "RegionsPaste { clip: Some(PastedClip { regions: [], complete: Some(Clip { kind: \"note-region-clip\", version: 2, regions: [] }) }), track: Some(2.0), beat: Some(8.0) }"),
        ("regionDuplicate", "RegionDuplicate { index: 0.0, to: None, track: None }"),
        ("regionDuplicateAt", "RegionDuplicate { index: 1.0, to: Some(8.5), track: Some(2.0) }"),
        ("regionDelete", "RegionDelete(5.0)"),
        ("regionTrim", "RegionTrim { index: 4.0, start: 1.0, end: 3.0 }"),
        ("regionSplit", "RegionSplit(4.0, 2.0)"),
        ("clearTrack", "ClearTrack(3.0)"),
        ("length", "SetLength(32.0)"),
        ("locate", "Locate(6.0)"),
        ("chooseTake", "ChooseTake(7.0, 2.0)"),
        ("deleteTake", "DeleteTake(7.0, 2.0)"),
        ("cycle", "SetCycle(Some(4.0), Some(8.0))"),
    ];
    let actions = every_action();
    for (name, command) in expected {
        let (_, action) = actions.iter().find(|(n, _)| *n == name).unwrap();
        match note_plan(action) {
            NotePlan::One(c) => assert_eq!(debug(c), command, "{name}"),
            NotePlan::Place(_) => panic!("{name} planned as a placing"),
        }
    }
}

#[test]
fn placed_notes_are_added_at_the_edit_and_the_length_follows_the_first() {
    let NotePlan::Place(commands) = note_plan(&place(None)) else {
        panic!("not a placing");
    };
    let names: Vec<String> = commands.iter().map(debug).collect();
    assert_eq!(names.len(), 3);
    assert!(
        names.iter().all(|c| c.starts_with("AddNote(1.0, ")),
        "{names:?}"
    );
    // Each note at the edit's beat plus its own offset.
    for (command, beat) in names.iter().zip([4.0, 5.0, 6.0]) {
        assert!(
            command.contains(&format!("beat: Some({beat:?})")),
            "{command}"
        );
    }
    let NotePlan::Place(commands) = note_plan(&place(Some(16.0))) else {
        panic!("not a placing");
    };
    let names: Vec<String> = commands.iter().map(debug).collect();
    assert_eq!(names.len(), 4);
    assert!(names[0].starts_with("AddNote("));
    assert_eq!(names[1], "SetLength(16.0)");
    assert!(names[2].starts_with("AddNote(") && names[3].starts_with("AddNote("));
    // Nothing to place: nothing runs (and no length).
    let NotePlan::Place(commands) = note_plan(&NoteAction::Place {
        track: 0,
        at: 0.0,
        notes: vec![],
        initialize_length: Some(8.0),
    }) else {
        panic!("not a placing");
    };
    assert!(commands.is_empty());
    let out = placed(vec![11.0, 12.0]);
    assert!(out.accepted);
    assert_eq!(out.selection, Some(vec![11.0, 12.0]));
    assert_eq!(out.region, None);
    assert!(out.clipboard.is_none());
}

/// (accepted, selection, region, has clipboard)
type Seen = (bool, Option<Vec<f64>>, Option<Option<usize>>, bool);
fn seen(out: NoteOutcome) -> Seen {
    (
        out.accepted,
        out.selection,
        out.region,
        out.clipboard.is_some(),
    )
}

#[test]
fn each_edit_reads_the_engines_answer() {
    let actions = every_action();
    let action = |name: &str| actions.iter().find(|(n, _)| *n == name).unwrap().1.clone();
    let cases: Vec<(&str, Response, Seen)> = vec![
        ("edit", Response::Number(1.0), (true, None, None, false)),
        (
            "delete",
            Response::Number(2.0),
            (true, Some(vec![]), None, false),
        ),
        (
            "regionCopy",
            Response::Clip(Some(clip())),
            (true, None, None, true),
        ),
        (
            "regionCopy",
            Response::Clip(None),
            (false, None, None, false),
        ),
        (
            "regionPaste",
            Response::Indexes(Some(vec![6, 7])),
            (true, Some(vec![]), Some(Some(6)), false),
        ),
        (
            "regionPaste",
            Response::Indexes(Some(vec![])),
            (true, Some(vec![]), Some(None), false),
        ),
        (
            "regionPaste",
            Response::Indexes(None),
            (false, None, None, false),
        ),
        (
            "regionDuplicate",
            Response::OptionalNumber(Some(3.0)),
            (true, Some(vec![]), Some(Some(3)), false),
        ),
        (
            "regionDuplicate",
            Response::OptionalNumber(None),
            (false, None, None, false),
        ),
        (
            "regionDuplicateAt",
            Response::OptionalNumber(Some(4.0)),
            (true, Some(vec![]), Some(Some(4)), false),
        ),
        (
            "regionDuplicateAt",
            Response::OptionalNumber(None),
            (false, None, None, false),
        ),
        (
            "regionDelete",
            Response::Bool(true),
            (true, Some(vec![]), Some(None), false),
        ),
        (
            "regionDelete",
            Response::Bool(false),
            (false, None, None, false),
        ),
        (
            "regionTrim",
            Response::Bool(true),
            (true, Some(vec![]), Some(Some(4)), false),
        ),
        (
            "regionTrim",
            Response::Bool(false),
            (false, None, None, false),
        ),
        (
            "regionSplit",
            Response::Bool(true),
            (true, Some(vec![]), Some(None), false),
        ),
        (
            "regionSplit",
            Response::Bool(false),
            (false, None, None, false),
        ),
        (
            "clearTrack",
            Response::Unit,
            (true, Some(vec![]), Some(None), false),
        ),
        (
            "regionMove",
            Response::Bool(true),
            (true, None, None, false),
        ),
        (
            "regionMove",
            Response::Bool(false),
            (false, None, None, false),
        ),
        (
            "regionLoop",
            Response::Bool(true),
            (true, None, None, false),
        ),
        (
            "regionLoop",
            Response::Bool(false),
            (false, None, None, false),
        ),
        ("cycle", Response::Bool(true), (true, None, None, false)),
        ("cycle", Response::Bool(false), (false, None, None, false)),
        (
            "chooseTake",
            Response::Bool(true),
            (true, None, None, false),
        ),
        (
            "chooseTake",
            Response::Bool(false),
            (false, None, None, false),
        ),
        (
            "deleteTake",
            Response::Bool(true),
            (true, Some(vec![]), Some(None), false),
        ),
        (
            "deleteTake",
            Response::Bool(false),
            (false, None, None, false),
        ),
        // Not a yes-or-no answer: refused where the engine's word counts.
        ("regionMove", Response::Unit, (false, None, None, false)),
        ("length", Response::Unit, (true, None, None, false)),
        ("locate", Response::Unit, (true, None, None, false)),
    ];
    for (name, response, expected) in cases {
        let label = format!("{name} {response:?}");
        assert_eq!(
            seen(note_outcome(&action(name), response)),
            expected,
            "{label}"
        );
    }
}

#[test]
fn a_gesture_commits_only_against_the_revision_it_previewed() {
    for (mode, open) in [
        (Mode::Paused, true),
        (Mode::Playing, true),
        (Mode::Empty, false),
        (Mode::Recording, false),
        (Mode::Overdubbing, false),
    ] {
        assert_eq!(gestures_open(mode), open, "{mode:?}");
    }
    let commit = |revision, edits: Vec<NoteEdit>| Commit { revision, edits };
    assert!(admit_commit(Some(4), &commit(4, vec![edit(1.0)])));
    assert!(!admit_commit(Some(5), &commit(4, vec![edit(1.0)])));
    assert!(!admit_commit(None, &commit(4, vec![edit(1.0)])));
    assert!(!admit_commit(Some(4), &commit(4, vec![])));
}

#[test]
fn the_heard_moment_maps_through_the_output_clock() {
    let clock = OutputClock {
        frame: 48_000,
        playback_ns: 10_020_000_000,
        callback_ns: 10_000_000_000,
        mono_ns: 7_000_000_000,
        rate: 48_000,
    };
    // Struck as the clock's frame reaches the speaker: that frame was heard,
    // and the music in it entered the mixer `latency` frames earlier.
    let at = heard_at(clock, 7_020_000_000, 240).unwrap();
    assert!((at - (48_000.0 - 240.0) / 48_000.0).abs() < 1e-12);
    // Before the clock's own callback (a timestamp from earlier).
    let at = heard_at(clock, 6_990_000_000, 0).unwrap();
    assert!((at - (1.0 - 0.03)).abs() < 1e-12, "{at}");
    assert_eq!(heard_at(OutputClock { rate: 0, ..clock }, 1, 0), None);
    // A moment older than a second is not a played note's.
    assert_eq!(strike_moment(4.0, 4.5), Some(4.0));
    assert_eq!(strike_moment(4.0, 5.0), Some(4.0));
    assert_eq!(strike_moment(4.0, 5.001), None);
    assert_eq!(strike_moment(4.0, 3.0), Some(4.0));
}

#[test]
fn drum_messages_are_admitted_as_the_desktop_shell_and_host_admit_them() {
    use crate::drum_machine::{DrumEdit, Quantize};
    // Live pads: a pad's note, a velocity 0–1, a strength 0–1 if given.
    assert!(admits_drum_hit(36, 0.9, None));
    assert!(admits_drum_hit(56, 0.0, Some(1.0)));
    assert!(!admits_drum_hit(60, 0.9, None), "not a pad");
    assert!(!admits_drum_hit(38, 1.5, None));
    assert!(!admits_drum_hit(38, f64::NAN, None));
    assert!(!admits_drum_hit(38, 0.5, Some(-0.1)));
    assert!(!admits_drum_hit(38, 0.5, Some(f64::INFINITY)));
    assert_eq!(drum_hit_strength(0.4), 0.4);
    assert_eq!(drum_hit_strength(3.0), 1.0);
    assert_eq!(drum_hit_strength(f64::NAN), 1.0);
    // A live pad is never an edit; a kit the host has not got is refused.
    let pad = DrumEdit::RecordHit {
        pad: 36,
        velocity: 0.8,
        quantize: Quantize::Sixteenth,
        strength: 1.0,
        erase: false,
    };
    assert_eq!(
        admits_drum_edit(&pad),
        Err("A live pad is a drumHit, not an edit.")
    );
    let kit = DrumEdit::SetKit { kit: "nope".into() };
    assert_eq!(admits_drum_edit(&kit), Ok(()));
    assert_eq!(
        drum_kit_refusal(&kit, |k| k == "note-kit-tight").as_deref(),
        Some("There is no drum kit called nope.")
    );
    assert_eq!(
        drum_kit_refusal(
            &DrumEdit::SetKit {
                kit: "note-kit-tight".into()
            },
            |k| k == "note-kit-tight"
        ),
        None
    );
    // One undo gesture a recording pass.
    let mut g = PadGestures::default();
    let first = g.gesture();
    assert_eq!(first, PAD_GESTURE_BASE);
    assert_eq!(g.gesture(), first, "the pass's pads share it");
    g.follow(true);
    assert_eq!(g.gesture(), first, "still recording");
    g.follow(false);
    g.follow(false);
    assert_eq!(g.gesture(), PAD_GESTURE_BASE | 1, "the next pass, its own");
}

#[test]
fn mixer_messages_are_admitted_as_the_desktop_shell_admits_them() {
    use crate::mixer::Key;
    for (key, want) in [("level", Key::Level), ("pan", Key::Pan), ("low", Key::Low), ("mid", Key::Mid), ("high", Key::High)] {
        assert_eq!(mixer_message(0, key, -3.0), Ok((0, want, -3.0)));
        assert_eq!(mixer_message(TRACK_COUNT, key, 99.0), Ok((TRACK_COUNT, want, 99.0)), "clamped later, by the mixer");
    }
    assert_eq!(mixer_message(TRACK_COUNT + 1, "level", 0.0), Err("Invalid desktop command"));
    assert_eq!(mixer_message(0, "level", f64::NAN), Err("Invalid desktop command"));
    assert_eq!(mixer_message(0, "level", f64::INFINITY), Err("Invalid desktop command"));
    assert_eq!(mixer_message(TRACK_COUNT + 1, "volume", 0.0), Err("Invalid desktop command"), "the strip first");
    assert_eq!(mixer_message(0, "volume", 0.0), Err("Unknown mixer key"));
    assert_eq!(spectrum_message(Some(0)), Some(0));
    assert_eq!(spectrum_message(Some(TRACK_COUNT)), Some(TRACK_COUNT));
    assert_eq!(spectrum_message(Some(TRACK_COUNT + 1)), None);
    assert_eq!(spectrum_message(None), None);
}

#[test]
fn a_strip_control_is_refused_kept_or_changed_as_the_desktop_host_did() {
    use crate::mixer::{strip_change, Key, MixerState, Shape, StripRefusal};
    let mut state = MixerState::new(Shape::new(TRACK_COUNT as u32));
    let master = TRACK_COUNT;
    assert_eq!(strip_change(&state, master + 1, Key::Level, 0.0), Err(StripRefusal::Invalid));
    assert_eq!(strip_change(&state, 0, Key::Mid, f64::NAN), Err(StripRefusal::Invalid));
    assert_eq!(strip_change(&state, master, Key::Pan, 0.2), Err(StripRefusal::Invalid), "the master has no pan");
    assert_eq!(strip_change(&state, 0, Key::Level, 0.0), Ok(None), "the value it has");
    let change = strip_change(&state, 1, Key::Level, -80.0).unwrap().unwrap();
    assert_eq!((change.strip, change.key, change.value, change.name.as_str()), (1, Key::Level, -60.0, "track1"), "clamped");
    state.keep(&change).unwrap();
    assert_eq!(state.strips()[1].level, -60.0);
    assert_eq!(strip_change(&state, 1, Key::Level, -100.0), Ok(None), "clamped to what it has");
    let change = strip_change(&state, master, Key::High, 3.5).unwrap().unwrap();
    assert_eq!((change.name.as_str(), change.value), ("master", 3.5));
    state.keep(&change).unwrap();
    assert_eq!(state.get("master").unwrap().high, 3.5);
    assert_eq!(state.get("master").unwrap().pan, None);
}

#[test]
fn track_places_carry_their_settings_where_their_tracks_go() {
    // Settings are a place's number here, so where each went shows.
    let mut places = TrackPlaces::<u32>::default();
    let mut settings = vec![10u32, 11, 12, 13];
    let follow = |places: &mut TrackPlaces<u32>, settings: &mut Vec<u32>, ids: &[u64]| {
        let now = settings.clone();
        match places.follow(ids, |t| now[t]) {
            PlaceMoves::Kept => false,
            PlaceMoves::Changed { next } => {
                *settings = next;
                places.settle(ids);
                true
            }
        }
    };
    assert!(!follow(&mut places, &mut settings, &[]), "nothing published");
    assert!(!follow(&mut places, &mut settings, &[1, 2, 3, 4]), "the first places seen");
    assert!(!follow(&mut places, &mut settings, &[1, 2, 3, 4]), "the same");
    // Track 2 (id 2) removed from the middle: the looper keeps four places,
    // the later tracks moved up, a new one at the end.
    assert!(follow(&mut places, &mut settings, &[1, 3, 4, 5]));
    assert_eq!(settings, vec![10, 12, 13, 0], "each went where its track went; the new place its default");
    assert_eq!(places.stashed, vec![(2, 11)], "the track that left keeps its own aside");
    // Its undo: the old places again; the removed track's settings came back.
    assert!(follow(&mut places, &mut settings, &[1, 2, 3, 4]));
    assert_eq!(settings, vec![10, 11, 12, 13]);
    assert_eq!(places.stashed, vec![(5, 0)], "back in the song: no longer aside; the new one is");
    // A place that only changes its track (the last one removed, none
    // moved): the track that left keeps its own aside, the place takes a
    // new track's default (C2: tracks never share sound).
    settings = vec![20, 21, 22, 23];
    assert!(follow(&mut places, &mut settings, &[1, 2, 3, 9]));
    assert_eq!(settings, vec![20, 21, 22, 0]);
    assert!(places.stashed.contains(&(4, 23)));
    // Its undo brings the removed track's settings back.
    assert!(follow(&mut places, &mut settings, &[1, 2, 3, 4]));
    assert_eq!(settings, vec![20, 21, 22, 23]);
    // Added or removed at the end (another count): nothing moves.
    assert!(!follow(&mut places, &mut settings, &[1, 2, 3]));
    assert_eq!(places.places, vec![1, 2, 3]);
    // The stash holds at most STASHED_PLACES, newest last.
    let mut p = TrackPlaces::<u32> { places: vec![1, 2], stashed: (100..100 + STASHED_PLACES as u64).map(|i| (i, 0)).collect() };
    assert_eq!(p.follow(&[3, 1], |t| [7, 8][t]), PlaceMoves::Changed { next: vec![0, 7] });
    assert_eq!(p.stashed.len(), STASHED_PLACES);
    assert_eq!(p.stashed.last(), Some(&(2, 8)));
    assert_eq!(p.stashed.first(), Some(&(101, 0)));
}
