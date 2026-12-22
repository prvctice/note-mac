//! The drum machine on the looper's clock: drums count as music, play,
//! save, undo and record with the song.
use super::*;
use crate::drum_machine::{DrumEdit, Mode as DrumMode, PatternChange, Quantize, StepChange};

/// A host at 120 bpm in 4/4 that keeps the drum hits it was given and
/// withdraws the ones a `Cancel(now)` takes back (those after `now`).
struct Host {
    time: f64,
    count_in: f64,
    events: Vec<Effect>,
    hits: Vec<(f64, usize, f64)>,
}
impl Host {
    fn new() -> Self {
        Self {
            time: 0.0,
            count_in: 0.0,
            events: vec![],
            hits: vec![],
        }
    }
    fn run_at(&mut self, looper: &Looper, command: Command, moment: Option<f64>) -> Response {
        let mut operation = looper.begin_at(command, moment);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(value) => return value,
                Advance::Failed(error) => panic!("host operation failed: {error:?}"),
                Advance::Waiting => panic!("missing effect"),
                Advance::Effect(effect) => {
                    let result = match &effect {
                        Effect::Clock => Reply::Number(self.time),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::Meter => Reply::Number(4.0),
                        Effect::CountIn => Reply::Number(self.count_in),
                        Effect::SetTimer(_) => Reply::Timer(Some(1)),
                        Effect::Cancel(now) => {
                            let now = *now;
                            self.hits.retain(|(when, _, _)| *when <= now);
                            Reply::Unit
                        }
                        Effect::Hit {
                            when, voice, beat, ..
                        } => {
                            self.hits.push((*when, *voice, *beat));
                            Reply::Unit
                        }
                        _ => Reply::Unit,
                    };
                    self.events.push(effect);
                    reply = Some(Ok(result));
                }
            }
        }
    }
    fn run(&mut self, looper: &Looper, command: Command) -> Response {
        self.run_at(looper, command, None)
    }
    fn tick_to(&mut self, looper: &Looper, to: f64) {
        while self.time < to - 1e-9 {
            self.time = (self.time + 0.01).min(to);
            self.run(looper, Command::Tick);
        }
    }
    fn drum(&mut self, looper: &Looper, edit: DrumEdit) -> Option<f64> {
        self.drum_in(looper, edit, None)
    }
    fn drum_in(&mut self, looper: &Looper, edit: DrumEdit, gesture: Option<u64>) -> Option<f64> {
        match self.run(looper, Command::Drum { edit, gesture }) {
            Response::OptionalNumber(n) => n,
            other => panic!("expected an optional number, got {other:?}"),
        }
    }
    fn document(&mut self, looper: &Looper) -> Option<Document> {
        match self.run(looper, Command::Snapshot) {
            Response::Document(doc) => doc,
            _ => panic!("document"),
        }
    }
    fn phase(&mut self, looper: &Looper) -> Phase {
        match self.run(looper, Command::Query(Query::Phase)) {
            Response::Phase(p) => p,
            _ => panic!("phase"),
        }
    }
    fn length(&mut self, looper: &Looper) -> f64 {
        match self.run(looper, Command::Query(Query::Length)) {
            Response::Number(n) => n,
            _ => panic!("length"),
        }
    }
    fn drums(&mut self, looper: &Looper) -> Option<Box<DrumMachine>> {
        match self.run(looper, Command::Query(Query::Drums)) {
            Response::Drums(d) => d,
            _ => panic!("drums"),
        }
    }
    fn publication(&self) -> Option<&Publication> {
        self.events.iter().rev().find_map(|e| match e {
            Effect::Publish(p) => Some(p),
            _ => None,
        })
    }
    /// The hits that sounded (or will): (when, voice), sorted.
    fn played(&self) -> Vec<(f64, usize)> {
        let mut hits: Vec<_> = self.hits.iter().map(|(w, v, _)| (*w, *v)).collect();
        hits.sort_by(|a, b| a.partial_cmp(b).unwrap());
        hits
    }
}
fn config() -> Config {
    Config {
        lookahead: 0.1,
        ..Config::default()
    }
}
fn toggle(pattern: u16, voice: u8, step: u8) -> DrumEdit {
    DrumEdit::Toggle {
        pattern,
        voice,
        step,
    }
}
/// A one-bar pattern 0 with the kick on every beat.
fn four_on_the_floor(host: &mut Host, looper: &Looper) {
    for step in [0, 4, 8, 12] {
        host.drum(looper, toggle(0, 0, step));
    }
}
fn whens(host: &Host, voice: usize) -> Vec<f64> {
    host.played()
        .into_iter()
        .filter(|(_, v)| *v == voice)
        .map(|(w, _)| (w * 1e6).round() / 1e6)
        .collect()
}
fn no_duplicates(host: &Host) {
    let played = host.played();
    for pair in played.windows(2) {
        assert!(
            !(pair[0].1 == pair[1].1 && (pair[0].0 - pair[1].0).abs() < 1e-9),
            "a hit sounded twice: {played:?}"
        );
    }
}

#[test]
fn record_uses_the_visible_pattern_cycle_even_when_its_grips_were_never_moved() {
    for playing in [false, true] {
        let looper = Looper::new(config());
        let mut host = Host::new();
        four_on_the_floor(&mut host, &looper);
        let cycle = Cycle { start: 0.0, end: 4.0 };
        assert_eq!(host.publication().unwrap().cycle, cycle);
        assert!(host.document(&looper).unwrap().cycle.is_none());
        host.count_in = 1.0;
        if playing {
            host.run(&looper, Command::Play);
            host.tick_to(&looper, 0.25);
        }
        host.run(&looper, Command::Record);
        let start = if playing {
            // Punched into the running one-bar pattern, at its playhead.
            assert_eq!(host.phase(&looper), Phase::Overdubbing);
            0.0
        } else {
            assert_eq!(host.phase(&looper), Phase::CountIn);
            assert_eq!(host.publication().unwrap().cycle, cycle);
            2.0
        };
        for (lap, pitch) in [60.0, 67.0].into_iter().enumerate() {
            let on = start + lap as f64 * 2.0 + 0.5;
            host.tick_to(&looper, on);
            host.run(&looper, super::recording_tests::capture(true, pitch, None));
            host.tick_to(&looper, on + 0.25);
            host.run(&looper, super::recording_tests::capture(false, pitch, None));
            assert_eq!(host.publication().unwrap().cycle, cycle);
        }
        host.run(&looper, Command::Stop(String::new()));
        let doc = host.document(&looper).unwrap();
        assert_eq!(doc.length, 4.0);
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.layers[0].group, doc.layers[1].group);
        assert!(doc.layers[0].group.is_some());
        for (index, layer) in doc.layers.iter().enumerate() {
            assert!((layer.notes[0].beat - 1.0).abs() < 1e-6);
            assert_eq!(layer.notes[0].midi, [60.0, 67.0][index]);
            assert_eq!(layer.active, Some(index == 1));
        }
        no_duplicates(&host);
    }
}

#[test]
fn a_pattern_keeps_the_ruler_range_before_the_first_instrument_take() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    host.run(&looper, Command::SetCycle(Some(4.0), Some(24.0)));
    host.drum(&looper, toggle(0, 0, 4));
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.5);
    host.run(&looper, Command::Record);
    assert_eq!(host.publication().unwrap().phase, Phase::Overdubbing);
    host.tick_to(&looper, 1.0);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper).unwrap();
    assert_eq!((doc.length, doc.cycle), (24.0, Some([4.0, 24.0])));
    assert!(doc.layers.is_empty());
}

/// The loop shown on the ruler: (start, end).
fn ruler(host: &mut Host, looper: &Looper) -> (f64, f64) {
    match host.run(looper, Command::Query(Query::Cycle)) {
        Response::Cycle(c) => (c.start, c.end),
        _ => panic!("cycle"),
    }
}
/// A take of one key held to just before `bars` bars from its first note.
fn record_bars(host: &mut Host, looper: &Looper, bars: f64) {
    host.run(looper, Command::Record);
    host.run(looper, super::recording_tests::capture(true, 60.0, None));
    host.tick_to(looper, host.time + bars * 2.0 - 0.5);
    host.run(looper, super::recording_tests::capture(false, 60.0, None));
    host.run(looper, Command::Stop(String::new()));
}

/// Deleting the last recording takes the loop bar with it, however the song
/// came by it and however the recording is deleted. Undo and Redo move both.
#[test]
fn the_loop_leaves_the_ruler_with_the_last_recording() {
    let kit = || DrumEdit::SetKit { kit: "note-kit-dust".into() };
    for blank_kit in [false, true] {
        for by_hand in ["never", "end", "cycle", "drawn first"] {
            for delete in ["part", "notes", "track's parts", "track", "last track"] {
                let case = format!("{blank_kit} {by_hand} {delete}");
                let looper = Looper::new(Config { variable_tracks: true, ..config() });
                let mut host = Host::new();
                if blank_kit {
                    host.drum(&looper, kit());
                    assert_eq!(ruler(&mut host, &looper), (0.0, 0.0), "{case}: a kit alone has no loop");
                }
                host.run(&looper, Command::AddTrack);
                if delete == "last track" {
                    host.run(&looper, Command::Arm(1.0));
                }
                if by_hand == "drawn first" {
                    host.run(&looper, Command::SetCycle(Some(4.0), Some(16.0)));
                }
                record_bars(&mut host, &looper, 3.0);
                match by_hand {
                    "end" => drop(host.run(&looper, Command::SetLength(24.0))),
                    "cycle" => drop(host.run(&looper, Command::SetCycle(Some(4.0), Some(24.0)))),
                    _ => {}
                }
                let song = host.document(&looper).unwrap();
                let range = ruler(&mut host, &looper);
                let expected = match by_hand {
                    "never" => (0.0, 12.0),
                    "end" => (0.0, 24.0),
                    "cycle" => (4.0, 24.0),
                    _ => (4.0, 16.0),
                };
                assert_eq!(range, expected, "{case}");
                host.run(
                    &looper,
                    match delete {
                        "part" => Command::RegionDelete(0.0),
                        "notes" => Command::DeleteNotes(
                            song.layers.iter().flat_map(|l| l.notes.iter().map(|n| n.id)).collect(),
                        ),
                        "track's parts" => Command::ClearTrack(0.0),
                        "track" => Command::RemoveTrackAt(0.0),
                        _ => Command::RemoveTrack,
                    },
                );
                let gone = |host: &mut Host| {
                    assert_eq!(ruler(host, &looper), (0.0, 0.0), "{case}");
                    assert_eq!(host.length(&looper), 0.0, "{case}");
                    let view = host.publication().unwrap();
                    assert_eq!((view.beats, view.cycle.end, view.playable), (0.0, 0.0, false), "{case}");
                    assert_eq!(host.document(&looper).is_some(), blank_kit, "{case}");
                };
                gone(&mut host);
                host.run(&looper, Command::Undo);
                assert_eq!(ruler(&mut host, &looper), range, "{case}");
                let back = host.document(&looper).unwrap();
                assert_eq!((back.length, back.end_set, back.cycle), (song.length, song.end_set, song.cycle), "{case}");
                assert_eq!(back.layers, song.layers, "{case}");
                host.run(&looper, Command::Redo);
                gone(&mut host);
                // What was kept opens the same way, and the next take makes
                // the song its own length.
                if let Some(doc) = host.document(&looper) {
                    assert!(doc.length >= 1.0, "{case}: a length the format reads");
                    let opened = host.run(&looper, Command::Load(doc, String::new()));
                    assert!(matches!(opened, Response::Bool(true)), "{case}");
                    assert_eq!(ruler(&mut host, &looper), (0.0, 0.0), "{case}");
                }
                host.run(&looper, Command::Arm(0.0));
                record_bars(&mut host, &looper, 2.0);
                assert_eq!(ruler(&mut host, &looper), (0.0, 8.0), "{case}");
            }
        }
    }
}

#[test]
fn a_loop_stays_while_the_song_has_music_or_gets_some_back() {
    // The drums' own beat goes on without the recording.
    let looper = Looper::new(config());
    let mut host = Host::new();
    record_bars(&mut host, &looper, 3.0);
    host.drum(&looper, toggle(0, 0, 0));
    host.run(&looper, Command::RegionDelete(0.0));
    assert_eq!(ruler(&mut host, &looper), (0.0, 4.0));
    // Its last step taken out, stopped, leaves nothing to loop. Undo brings
    // the step and its bar back. While it plays, the bar stays under it.
    host.drum(&looper, toggle(0, 0, 0));
    assert_eq!(ruler(&mut host, &looper), (0.0, 0.0));
    host.run(&looper, Command::Undo);
    assert_eq!(ruler(&mut host, &looper), (0.0, 4.0));
    host.run(&looper, Command::Play);
    host.tick_to(&looper, host.time + 0.5);
    host.drum(&looper, toggle(0, 0, 0));
    assert_eq!(ruler(&mut host, &looper), (0.0, 4.0));
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(ruler(&mut host, &looper), (0.0, 0.0));

    // One edit that takes the last note out and puts another in keeps the
    // end and the loop set by hand; one that only takes it out does not.
    for back in [true, false] {
        let looper = Looper::new(config());
        let mut host = Host::new();
        record_bars(&mut host, &looper, 1.0);
        host.run(&looper, Command::SetCycle(Some(4.0), Some(24.0)));
        host.run(&looper, Command::BatchBegin);
        host.run(&looper, Command::RegionDelete(0.0));
        if back {
            let note = AddedNote { beat: Some(1.0), midi: Some(64.0), duration: Some(1.0), velocity: Some(0.8) };
            host.run(&looper, Command::AddNote(0.0, note));
        }
        host.run(&looper, Command::BatchEnd);
        let expected = if back { (4.0, 24.0) } else { (0.0, 0.0) };
        assert_eq!(ruler(&mut host, &looper), expected);
        assert_eq!(host.publication().unwrap().cycle.end, expected.1);
        host.run(&looper, Command::Undo);
        assert_eq!(ruler(&mut host, &looper), (4.0, 24.0));
    }

    // A song saved with a loop left over nothing opens without it.
    let left = serde_json::json!({"version": 4, "length": 148, "cycle": [0, 148], "endSet": true, "layers": [],
        "drums": {"kit": "note-kit-basement", "mode": "pattern", "selected": 0, "patterns": []}});
    let looper = Looper::new(Config { audio: true, ..config() });
    let mut host = Host::new();
    let doc = loop_format::sanitize_audio(&left, 2).expect("valid document");
    assert!(matches!(host.run(&looper, Command::Load(Document::from(doc), String::new())), Response::Bool(true)));
    assert_eq!(ruler(&mut host, &looper), (0.0, 0.0));
    assert!(host.drums(&looper).is_some(), "the kit stays");
}

#[test]
fn a_song_of_drums_alone_plays_its_hits_on_the_one_clock() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    assert_eq!(host.drum(&looper, toggle(0, 0, 0)), Some(0.0));
    for step in [4, 8, 12] {
        host.drum(&looper, toggle(0, 0, step));
    }
    // Drums are music: the looper is paused with a one-bar song.
    assert_eq!(host.phase(&looper), Phase::Paused);
    assert_eq!(host.length(&looper), 4.0);
    let doc = host.document(&looper).expect("a song of drums alone saves");
    assert_eq!(doc.version, 4);
    assert!(doc.layers.is_empty());
    host.run(&looper, Command::Play);
    assert_eq!(host.phase(&looper), Phase::Playing);
    host.tick_to(&looper, 4.05);
    // 120 bpm: a beat every half second, looping every bar.
    let kick = whens(&host, 0);
    assert_eq!(kick, (0..=8).map(|b| b as f64 * 0.5).collect::<Vec<_>>());
    no_duplicates(&host);
    // The playhead is published with every state.
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!(view.pattern, Some(0));
    assert_eq!(view.steps[0], Some(0), "{view:?}");
    // Hits carry the voice's sound and its pad.
    let hit = host
        .events
        .iter()
        .find_map(|e| match e {
            Effect::Hit {
                pad,
                sound,
                velocity,
                ..
            } => Some((*pad, *sound, *velocity)),
            _ => None,
        })
        .unwrap();
    assert_eq!(hit.0, 36);
    assert_eq!(hit.1.level, 0.8);
    assert_eq!(hit.2, 0.8);
    // Stop, locate and play again: no hit sounds twice.
    host.run(&looper, Command::Stop(String::new()));
    host.hits.clear();
    host.run(&looper, Command::Locate(2.0));
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 5.2);
    assert_eq!(whens(&host, 0), vec![4.05, 4.55, 5.05]);
    no_duplicates(&host);
}

#[test]
fn locate_and_edits_while_playing_withdraw_and_reschedule_hits() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.93);
    // The hit on beat 2 (1.0 s) is already scheduled; moving to beat 3
    // withdraws it and the hit on beat 3 sounds at once.
    host.run(&looper, Command::Locate(3.0));
    host.tick_to(&looper, 1.6);
    assert_eq!(whens(&host, 0), vec![0.0, 0.5, 0.93, 1.43]);
    no_duplicates(&host);
    // An edit while playing reschedules what is ahead: the snare now
    // plays on beat 2 of the next pass.
    host.drum(&looper, toggle(0, 2, 4));
    host.tick_to(&looper, 2.5);
    assert_eq!(whens(&host, 2), vec![1.93]);
    no_duplicates(&host);
    // Voice mute is the drum machine's: the track mute leaves drums alone.
    host.run(&looper, Command::Mute(0.0, true));
    host.drum(
        &looper,
        DrumEdit::SetVoice {
            voice: 2,
            change: crate::drum_machine::VoiceChange {
                mute: Some(true),
                ..Default::default()
            },
        },
    );
    host.hits.clear();
    host.tick_to(&looper, 4.5);
    assert!(!whens(&host, 0).is_empty());
    assert!(whens(&host, 2).is_empty());
}

/// The song's drums name the kit they were loaded or
/// saved as, with their sound then; the song keeps it, undoes it, and
/// another song does not inherit it.
#[test]
fn the_song_names_its_saved_kit_and_whether_its_pads_moved_since() {
    use crate::drum_machine::{KitSource, VoiceChange};
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    let m = host.drums(&looper).unwrap();
    assert_eq!(m.kit_source, None);
    assert!(!m.kit_changed(), "the stock kit as it comes");
    let tune = |host: &mut Host, looper: &Looper, tune: f64| {
        host.drum(
            looper,
            DrumEdit::SetVoice {
                voice: 1,
                change: VoiceChange {
                    tune: Some(tune),
                    ..Default::default()
                },
            },
        );
    };
    tune(&mut host, &looper, 3.0);
    assert!(host.drums(&looper).unwrap().kit_changed(), "pads moved from the stock kit");
    // Saved as the player's kit "k1": named, unchanged; no undo step of its own.
    host.drum(&looper, DrumEdit::KeepKit { id: "k1".into() });
    let m = host.drums(&looper).unwrap();
    assert_eq!(m.saved_kit(), Some("k1"));
    assert!(!m.kit_changed());
    tune(&mut host, &looper, 4.0);
    assert!(host.drums(&looper).unwrap().kit_changed(), "moved since it was saved");
    assert_eq!(host.drums(&looper).unwrap().saved_kit(), Some("k1"));
    host.run(&looper, Command::Undo);
    let m = host.drums(&looper).unwrap();
    assert_eq!((m.voices[1].tune, m.saved_kit(), m.kit_changed()), (3.0, Some("k1"), false));
    // A stock kit chosen by name: the song names none of the player's.
    host.drum(&looper, DrumEdit::SetKit { kit: "note-kit-dust".into() });
    let m = host.drums(&looper).unwrap();
    assert!(matches!(m.kit_source, Some(KitSource::Stock { .. })));
    assert!(!m.kit_changed());
    // Loaded as "k2": named; its undo names "k1" again.
    let sound = m.kit_sound();
    host.drum(&looper, DrumEdit::LoadKit { sound, id: Some("k2".into()) });
    assert_eq!(host.drums(&looper).unwrap().saved_kit(), Some("k2"));
    host.run(&looper, Command::Undo);
    assert!(matches!(host.drums(&looper).unwrap().kit_source, Some(KitSource::Stock { .. })));
    host.run(&looper, Command::Redo);
    // The song saves it and reads it back.
    let doc = host.document(&looper).unwrap();
    let value = serde_json::to_value(&doc).unwrap();
    assert_eq!(value["drums"]["kitSource"]["kind"], "saved");
    assert_eq!(value["drums"]["kitSource"]["id"], "k2");
    let read = crate::drum_machine::DrumMachine::read(&value["drums"]).unwrap();
    assert_eq!(read.saved_kit(), Some("k2"));
    assert!(!read.kit_changed());
    // Another song opened in its place (its drums name no kit) names none:
    // the source is the song's, nothing of it stays with the looper.
    let mut plain = value.clone();
    plain["drums"].as_object_mut().unwrap().remove("kitSource");
    let read = loop_format::sanitize_audio(&plain, 2).unwrap();
    let desktop = Looper::new(Config {
        audio: true,
        ..config()
    });
    assert!(matches!(
        host.run(&desktop, Command::Load(Document::from(read.clone()), String::new())),
        Response::Bool(true)
    ));
    assert_eq!(host.drums(&desktop).unwrap().kit_source, None);
    host.run(&desktop, Command::Load(Document::from(loop_format::sanitize_audio(&value, 2).unwrap()), String::new()));
    assert_eq!(host.drums(&desktop).unwrap().saved_kit(), Some("k2"));
    host.run(&desktop, Command::Load(Document::from(read), String::new()));
    assert_eq!(host.drums(&desktop).unwrap().kit_source, None, "the next song names none");
}

#[test]
fn reference_placement_is_one_undo_and_redo_for_the_pattern_and_its_bars() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    let original = host.drums(&looper).unwrap();
    let mut pattern = drum_machine::Pattern::new(0);
    pattern.lanes[2].put(drum_machine::Step::new(4));
    let edit = DrumEdit::PlaceReference { pattern, start_bar: Some(1), bars: 1, song_bars: 1 };
    assert_eq!(host.drum(&looper, edit), Some(1.0));
    let placed = host.drums(&looper).unwrap();
    assert_eq!(placed.chain, vec![Some(0), Some(1)]);
    host.run(&looper, Command::Undo);
    assert_eq!(host.drums(&looper), Some(original));
    host.run(&looper, Command::Redo);
    assert_eq!(host.drums(&looper), Some(placed));
}

#[test]
fn undo_and_redo_cover_drum_edits_one_step_per_gesture() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    // A drag's paints are one step.
    for step in [2, 6, 10] {
        host.drum_in(
            &looper,
            DrumEdit::Paint {
                pattern: 0,
                voice: 4,
                steps: vec![step],
                on: true,
                velocity: None,
            },
            Some(9),
        );
    }
    host.drum_in(&looper, toggle(0, 2, 4), Some(10));
    host.run(&looper, Command::Undo);
    assert!(host.drums(&looper).unwrap().pattern(0).lanes[2]
        .steps
        .is_empty());
    assert_eq!(
        host.drums(&looper).unwrap().pattern(0).lanes[4].steps.len(),
        3
    );
    host.run(&looper, Command::Undo);
    assert!(host.drums(&looper).unwrap().pattern(0).lanes[4]
        .steps
        .is_empty());
    // Undoing the first edit leaves no music.
    host.run(&looper, Command::Undo);
    assert!(host.drums(&looper).is_none());
    assert_eq!(host.phase(&looper), Phase::Empty);
    assert!(host.document(&looper).is_none());
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Redo);
    assert_eq!(
        host.drums(&looper).unwrap().pattern(0).lanes[4].steps.len(),
        3
    );
    assert_eq!(host.phase(&looper), Phase::Paused);
    // An edit that changes nothing is no step.
    assert_eq!(host.drum(&looper, toggle(0, 0, 64)), None);
    // Clear takes the drums with the song.
    host.run(&looper, Command::Clear);
    assert!(host.drums(&looper).is_none());
    assert_eq!(host.phase(&looper), Phase::Empty);
}

#[test]
fn a_song_of_drums_saves_reopens_and_one_without_is_unchanged() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.drum(
        &looper,
        DrumEdit::SetSteps {
            pattern: 0,
            voice: 0,
            steps: vec![4],
            change: StepChange {
                probability: Some(50.0),
                ..Default::default()
            },
        },
    );
    let doc = host.document(&looper).unwrap();
    let value = serde_json::to_value(&doc).unwrap();
    assert_eq!(value["version"], 4);
    assert!(value["drums"].is_object());
    let read = loop_format::sanitize_audio(&value, 2).unwrap();
    // Version 4 is a desktop format: an audio host's looper reads it (the
    // website's reads versions 1–2 only).
    let fresh = Looper::new(Config {
        audio: true,
        ..config()
    });
    assert!(matches!(
        host.run(&fresh, Command::Load(Document::from(read), String::new())),
        Response::Bool(true)
    ));
    assert_eq!(host.phase(&fresh), Phase::Paused);
    assert_eq!(host.length(&fresh), 4.0);
    let again = serde_json::to_value(host.document(&fresh).unwrap()).unwrap();
    assert_eq!(again, value);
    // A song without drums: no drums key, its version, no drums in what
    // is published, and no hits.
    let plain = Looper::new(config());
    let mut host = Host::new();
    host.run(&plain, Command::Record);
    host.run(
        &plain,
        Command::Capture {
            on: true,
            midi: 60.0,
            velocity: 0.5,
            at: None,
        },
    );
    host.tick_to(&plain, host.time + 0.5);
    host.run(&plain, Command::Finish(String::new()));
    let value = serde_json::to_value(host.document(&plain).unwrap()).unwrap();
    assert!(value.get("drums").is_none());
    assert_eq!(value["version"], 2);
    let published = serde_json::to_value(host.publication().unwrap()).unwrap();
    assert!(published.get("drums").is_none());
    host.tick_to(&plain, host.time + 3.0);
    assert!(!host.events.iter().any(|e| matches!(e, Effect::Hit { .. })));
}

#[test]
fn a_free_take_over_playing_drums_starts_at_their_bar_line() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.run(&looper, Command::SetLoop(false));
    four_on_the_floor(&mut host, &looper);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.75);
    // Record at beat 1.5: the take waits for the drums' loop to end (2.5
    // beats), the drums playing on.
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::CountIn);
    assert_eq!(host.publication().unwrap().count_beats, Some(2.5));
    host.tick_to(&looper, 2.2);
    assert_eq!(host.phase(&looper), Phase::Recording);
    host.run(
        &looper,
        Command::Capture {
            on: true,
            midi: 64.0,
            velocity: 0.6,
            at: None,
        },
    );
    host.tick_to(&looper, 5.9);
    host.run(
        &looper,
        Command::Capture {
            on: false,
            midi: 64.0,
            velocity: 0.0,
            at: None,
        },
    );
    host.tick_to(&looper, 6.0);
    // The drums kept time through the count-in and the take.
    let kick = whens(&host, 0);
    assert_eq!(kick, (0..=12).map(|b| b as f64 * 0.5).collect::<Vec<_>>());
    no_duplicates(&host);
    host.run(&looper, Command::Finish(String::new()));
    host.tick_to(&looper, 7.1);
    no_duplicates(&host);
    let doc = host.document(&looper).unwrap();
    // The take started on the drums' bar line: its note is at beat 0.4
    // (2.2 s), and the song is the two bars it played.
    assert_eq!(doc.length, 8.0);
    let note = &doc.layers[0].notes[0];
    assert!((note.beat - 0.4).abs() < 1e-9, "{}", note.beat);
    assert_eq!(doc.version, 4);
    assert_eq!(host.phase(&looper), Phase::Playing);
}

#[test]
fn pads_record_in_the_phases_that_take_them_read_from_the_one_phase() {
    // `records_drums` reads the one phase, not the legacy
    // `state`/`waiting`/`count_in` views.
    use crate::song_control::records_drums;
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.run(&looper, Command::SetLoop(false));
    four_on_the_floor(&mut host, &looper);
    assert!(!records_drums(host.publication().unwrap()), "stopped");
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.75);
    assert!(!records_drums(host.publication().unwrap()), "playing");
    host.run(&looper, Command::Record);
    assert_eq!(host.publication().unwrap().phase, Phase::CountIn);
    assert!(!records_drums(host.publication().unwrap()), "counting in");
    host.tick_to(&looper, 2.2);
    let recording = host.publication().unwrap().clone();
    assert_eq!(recording.phase, Phase::Recording);
    assert!(records_drums(&recording), "recording");
    // The phase is the one value read: the older views never decide.
    let mut stale = recording.clone();
    stale.state = Mode::Playing;
    stale.count_in = true;
    assert!(records_drums(&stale), "read from phase");
    let mut stale = recording;
    stale.phase = Phase::CountIn;
    assert!(!records_drums(&stale), "read from phase");
}

#[test]
fn a_free_take_over_stopped_drums_starts_at_once_and_an_empty_one_leaves_them() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.run(&looper, Command::SetLoop(false));
    four_on_the_floor(&mut host, &looper);
    host.run(&looper, Command::Record);
    // The clock runs at once (no wait for a first note): drums play.
    assert_eq!(host.phase(&looper), Phase::Recording);
    host.tick_to(&looper, 1.2);
    assert_eq!(whens(&host, 0), vec![0.0, 0.5, 1.0]);
    // Stopped with nothing played: the song is the drums again.
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.phase(&looper), Phase::Paused);
    assert_eq!(host.length(&looper), 4.0);
    assert!(host.document(&looper).unwrap().layers.is_empty());
    // With a count-in, the drums wait for it.
    host.count_in = 1.0;
    host.hits.clear();
    let start = host.time;
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::CountIn);
    host.tick_to(&looper, start + 2.6);
    let kick = whens(&host, 0);
    assert_eq!(kick, vec![start + 2.0, start + 2.5]);
    host.run(&looper, Command::Undo);
    assert_eq!(host.phase(&looper), Phase::Paused);
    assert_eq!(host.length(&looper), 4.0);
}

#[test]
fn pad_hits_record_into_the_playing_pattern_without_sounding_twice() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.74);
    // A snare played at 0.74 s (beat 1.48): quantized to beat 1.5, which
    // the scheduler has not reached. The pad sounded it, so this pass
    // does not; the next one does.
    let record = |quantize| Command::Drum {
        edit: DrumEdit::RecordHit {
            pad: 38,
            velocity: 0.9,
            quantize,
            strength: 1.0,
            erase: false,
        },
        gesture: Some(1),
    };
    assert!(matches!(
        host.run_at(&looper, record(Quantize::Sixteenth), Some(0.74)),
        Response::OptionalNumber(Some(s)) if s == 6.0
    ));
    host.tick_to(&looper, 3.0);
    assert_eq!(whens(&host, 2), vec![2.75]);
    let step = *host.drums(&looper).unwrap().pattern(0).lanes[2]
        .step(6)
        .unwrap();
    assert_eq!(step.velocity, 0.9);
    // A pad that is not a voice, or a stopped transport, records nothing.
    host.run(&looper, Command::Stop(String::new()));
    assert!(matches!(
        host.run_at(&looper, record(Quantize::Off), Some(3.0)),
        Response::OptionalNumber(None)
    ));
    // The pass is one undo step.
    host.run(&looper, Command::Undo);
    assert!(host.drums(&looper).unwrap().pattern(0).lanes[2]
        .steps
        .is_empty());
}

#[test]
fn a_pattern_chosen_while_playing_waits_for_the_end_of_the_drums_loop() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    // Pattern 1: two bars, the snare on its first beat.
    host.drum(&looper, toggle(1, 2, 0));
    host.drum(
        &looper,
        DrumEdit::SetPattern {
            pattern: 1,
            change: PatternChange {
                length: Some(32),
                ..Default::default()
            },
        },
    );
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.6);
    host.drum(&looper, DrumEdit::Select { pattern: 1 });
    // Pattern 0 plays to the bar's end; the song is still one bar.
    assert_eq!(host.length(&looper), 4.0);
    host.tick_to(&looper, 1.0);
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!((view.pattern, view.queued), (Some(0), Some(1)));
    host.tick_to(&looper, 2.2);
    // At the bar line pattern 1 starts from its first step, and the song
    // takes its two bars.
    assert_eq!(host.length(&looper), 8.0);
    assert_eq!(whens(&host, 0), vec![0.0, 0.5, 1.0, 1.5]);
    assert_eq!(whens(&host, 2), vec![2.0]);
    host.tick_to(&looper, 6.1);
    assert_eq!(whens(&host, 2), vec![2.0, 6.0]);
    no_duplicates(&host);
}

#[test]
fn song_mode_drums_make_the_song_and_record_overdubs() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.drum(
        &looper,
        DrumEdit::SetMode {
            mode: DrumMode::Song,
        },
    );
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 0,
            bars: 3,
            pattern: Some(0),
        },
    );
    assert_eq!(host.length(&looper), 12.0);
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Overdubbing);
    host.run(
        &looper,
        Command::Capture {
            on: true,
            midi: 60.0,
            velocity: 0.6,
            at: None,
        },
    );
    host.tick_to(&looper, 2.0);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper).unwrap();
    assert_eq!((doc.length, doc.layers.len()), (12.0, 1));
    // Clearing the recorded track leaves the drums' song.
    host.run(&looper, Command::ClearTrack(0.0));
    assert_eq!(host.length(&looper), 12.0);
    assert!(matches!(
        host.phase(&looper),
        Phase::Playing | Phase::Paused
    ));
    // Fill is held, not saved.
    host.run(&looper, Command::DrumFill(true));
    assert!(host.publication().unwrap().drums.as_ref().unwrap().fill);
    let value = serde_json::to_value(host.document(&looper).unwrap()).unwrap();
    assert!(value["drums"].get("fill").is_none());
}

#[test]
fn the_wasm_host_names_drum_edits_fill_and_hits() {
    let payload = br#"{"kind":"toggle","pattern":3,"voice":4,"step":5}"#;
    assert!(matches!(
        command(52, 7.0, 0.0, 0.0, 1, payload),
        Some(Command::Drum {
            edit: DrumEdit::Toggle {
                pattern: 3,
                voice: 4,
                step: 5
            },
            gesture: Some(7)
        })
    ));
    assert!(matches!(
        command(52, 7.0, 0.0, 0.0, 0, payload),
        Some(Command::Drum { gesture: None, .. })
    ));
    assert!(command(52, 0.0, 0.0, 0.0, 0, br#"{"kind":"nope"}"#).is_none());
    assert!(matches!(
        command(53, 1.0, 0.0, 0.0, 0, &[]),
        Some(Command::DrumFill(true))
    ));
    assert!(matches!(
        command(50, 16.0, 0.0, 0.0, 0, &[]),
        Some(Command::Query(Query::Drums))
    ));
    let wire = effect_wire(Effect::Hit {
        voice: 2,
        pad: 38,
        velocity: 0.5,
        when: 1.25,
        beat: 3.0,
        step: 7,
        sound: crate::drum_machine::HitSound {
            level: 0.8,
            pan: 0.0,
            tune: 0.0,
            decay: 0.5,
            tone: 0.5,
            drive: 0.0,
            choke: 0,
            sample: None,
        },
    });
    assert_eq!(wire.kind, 16);
    assert_eq!(wire.fields, [2.0, 38.0, 0.5, 1.25, 3.0, 7.0]);
    let sound: serde_json::Value = serde_json::from_slice(&wire.output).unwrap();
    assert_eq!(sound["level"], 0.8);
}

fn steps(pattern: u16, voice: u8, at: &[u8], change: StepChange) -> DrumEdit {
    DrumEdit::SetSteps {
        pattern,
        voice,
        steps: at.to_vec(),
        change,
    }
}
fn swing(pattern: u16, swing: f64) -> DrumEdit {
    DrumEdit::SetPattern {
        pattern,
        change: PatternChange {
            swing: Some(swing),
            ..Default::default()
        },
    }
}
/// A new looper with a song of one layer, `beats` long, and `looper`'s
/// drums: the layer makes the length, the drums play beside it.
fn beside_a_layer(host: &mut Host, looper: &Looper, beats: f64) -> Looper {
    let plain = Looper::new(config());
    let mut h = Host::new();
    h.run(&plain, Command::Record);
    h.run(
        &plain,
        Command::Capture {
            on: true,
            midi: 60.0,
            velocity: 0.5,
            at: None,
        },
    );
    h.tick_to(&plain, 0.5);
    h.run(&plain, Command::Finish(String::new()));
    let mut value = serde_json::to_value(h.document(&plain).unwrap()).unwrap();
    value["length"] = serde_json::json!(beats);
    value["drums"] = serde_json::to_value(host.drums(looper).unwrap()).unwrap();
    value["version"] = serde_json::json!(4);
    let read = loop_format::sanitize_audio(&value, 2).unwrap();
    let fresh = Looper::new(Config {
        audio: true,
        ..config()
    });
    assert!(matches!(
        host.run(&fresh, Command::Load(Document::from(read), String::new())),
        Response::Bool(true)
    ));
    assert_eq!(host.length(&fresh), beats);
    fresh
}

#[test]
fn a_flam_on_the_first_step_keeps_its_main_hit_every_pass() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    host.drum(
        &looper,
        steps(
            0,
            0,
            &[0],
            StepChange {
                flam: Some(true),
                ..Default::default()
            },
        ),
    );
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 4.05);
    // The grace comes a 24th of a beat early: before the first pass it
    // has no time (dropped), then it ends each pass before the downbeat.
    let grace = 2.0 - 0.5 / 24.0;
    let r = |x: f64| (x * 1e6).round() / 1e6;
    assert_eq!(
        whens(&host, 0),
        vec![0.0, r(grace), 2.0, r(grace + 2.0), 4.0]
    );
}

#[test]
fn a_late_last_step_carries_over_the_loop_and_the_chain_without_swallowing_hits() {
    // Step 15 swung 75 % and nudged 200/240 late lands past the bar: it
    // sounds there, after the next pass's step-0 kick, which still plays.
    let late = |host: &mut Host, looper: &Looper, pattern: u16| {
        host.drum(looper, toggle(pattern, 0, 15));
        host.drum(looper, swing(pattern, 75.0));
        host.drum(
            looper,
            steps(
                pattern,
                0,
                &[15],
                StepChange {
                    nudge: Some(200.0),
                    ..Default::default()
                },
            ),
        );
    };
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    late(&mut host, &looper, 0);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 4.2);
    // Step 15: beat 3.75 + 0.125 swing + 0.2083 nudge = 4.0833 (2.0417 s).
    let carried = (((3.75 + 0.125 + 200.0 / 240.0 * 0.25) * 0.5) * 1e6_f64).round() / 1e6;
    assert_eq!(
        whens(&host, 0),
        vec![0.0, 2.0, carried, 4.0, carried + 2.0]
    );
    no_duplicates(&host);
    // Song mode: pattern 0's late step carries into pattern 1's bar.
    let looper = Looper::new(config());
    let mut host = Host::new();
    late(&mut host, &looper, 0);
    host.drum(&looper, toggle(1, 0, 0));
    host.drum(
        &looper,
        DrumEdit::SetMode {
            mode: DrumMode::Song,
        },
    );
    for (bar, pattern) in [(0, 0), (1, 1)] {
        host.drum(
            &looper,
            DrumEdit::SetChain {
                bar,
                bars: 1,
                pattern: Some(pattern),
            },
        );
    }
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 3.0);
    assert_eq!(whens(&host, 0), vec![2.0, carried]);
}

#[test]
fn a_pattern_switched_in_beside_layers_starts_at_the_switch_and_counts_from_there() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    // Pattern 1: two bars; snare on its step 0, clap on step 16, rim on
    // step 0 on the first pass only.
    host.drum(&looper, toggle(1, 2, 0));
    host.drum(&looper, toggle(1, 3, 16));
    host.drum(&looper, toggle(1, 1, 0));
    host.drum(
        &looper,
        steps(
            1,
            1,
            &[0],
            StepChange {
                condition: Some(crate::drum_machine::Condition::First),
                ..Default::default()
            },
        ),
    );
    host.drum(
        &looper,
        DrumEdit::SetPattern {
            pattern: 1,
            change: PatternChange {
                length: Some(32),
                ..Default::default()
            },
        },
    );
    let looper = beside_a_layer(&mut host, &looper, 8.0);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.6);
    host.drum(&looper, DrumEdit::Select { pattern: 1 });
    // The song stays the layer's two bars; pattern 1 starts at the bar
    // line (2.0 s) from its step 0 and plays on across the loop.
    host.tick_to(&looper, 7.9);
    assert_eq!(host.length(&looper), 8.0);
    assert_eq!(whens(&host, 2), vec![2.0, 6.0]);
    assert_eq!(whens(&host, 3), vec![4.0]);
    assert_eq!(whens(&host, 1), vec![2.0], "First counts from the switch");
    no_duplicates(&host);
}

#[test]
fn a_pattern_queued_when_the_transport_stops_takes_over_at_once() {
    // A switch queued in transport beats must not outlive Stop, or after Play
    // it waits for as many loops as had played before it.
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    // Pattern 1: two bars, the snare on its first step.
    host.drum(&looper, toggle(1, 2, 0));
    host.drum(
        &looper,
        DrumEdit::SetPattern {
            pattern: 1,
            change: PatternChange {
                length: Some(32),
                ..Default::default()
            },
        },
    );
    let looper = beside_a_layer(&mut host, &looper, 8.0);
    host.run(&looper, Command::Play);
    // Three loops of the two-bar song, then pattern 1 is chosen and
    // queued for the next bar line; Stop comes before it.
    host.tick_to(&looper, 12.6);
    host.drum(&looper, DrumEdit::Select { pattern: 1 });
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!((view.pattern, view.queued), (Some(0), Some(1)));
    host.tick_to(&looper, 12.8);
    host.run(&looper, Command::Stop(String::new()));
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!(
        (view.pattern, view.queued),
        (Some(1), None),
        "stopped, the selected pattern is the one that plays"
    );
    assert!(whens(&host, 2).is_empty());
    host.run(&looper, Command::Play);
    // Play resumes two beats into the loop: pattern 1 plays from the
    // song's start, its snare on the next pass (six beats on, 3 s).
    host.tick_to(&looper, 16.5);
    let snare = whens(&host, 2);
    assert_eq!(snare.len(), 1, "the snare sounds on the next pass: {snare:?}");
    assert!((snare[0] - 15.8).abs() < 0.2, "{snare:?}");
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!((view.pattern, view.queued), (Some(1), None));
    no_duplicates(&host);
}

#[test]
fn a_pattern_queued_during_a_first_take_keeps_its_bar_line_as_the_loop_restarts() {
    // C1: the first take's end restarts the transport at 0 without a
    // stop; a queued switch moves with it instead of waiting a whole
    // take's length for its bar line.
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.run(&looper, Command::SetLoop(false));
    four_on_the_floor(&mut host, &looper);
    host.drum(&looper, toggle(1, 2, 0));
    // Record from stopped: a first take over the drums, at once.
    host.run(&looper, Command::Record);
    host.run(
        &looper,
        Command::Capture {
            on: true,
            midi: 60.0,
            velocity: 0.5,
            at: None,
        },
    );
    host.tick_to(&looper, 3.7);
    host.drum(&looper, DrumEdit::Select { pattern: 1 });
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!(view.queued, Some(1), "queued for the bar line at 4 s");
    host.tick_to(&looper, 3.9);
    host.run(&looper, Command::Finish(String::new()));
    host.run(&looper, Command::SetLoop(true));
    let length = host.length(&looper);
    host.tick_to(&looper, 3.9 + length / 2.0 + 0.3);
    let snare = whens(&host, 2);
    assert!(
        !snare.is_empty() && snare[0] < 4.5,
        "pattern 1 takes over within the first loop after the take: {snare:?} (song {length} beats)"
    );
    let view = host.publication().unwrap().drums.clone().unwrap();
    assert_eq!((view.pattern, view.queued), (Some(1), None));
    no_duplicates(&host);
}

#[test]
fn the_drums_strip_mutes_and_solos_beside_the_tracks() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    let looper = beside_a_layer(&mut host, &looper, 4.0);
    let strip = |host: &mut Host, looper: &Looper, change: crate::drum_machine::StripChange| {
        host.drum(looper, DrumEdit::SetStrip { change });
    };
    let notes = |host: &Host| {
        host.events
            .iter()
            .filter(|e| matches!(e, Effect::NoteOn { .. }))
            .count()
    };
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.85);
    assert_eq!(whens(&host, 0), vec![0.0, 0.5]);
    // A soloed track silences the drums.
    host.run(&looper, Command::Solo(0.0, true));
    host.hits.clear();
    host.tick_to(&looper, 2.9);
    assert!(whens(&host, 0).is_empty(), "{:?}", whens(&host, 0));
    // Soloed too, they play again.
    strip(
        &mut host,
        &looper,
        crate::drum_machine::StripChange {
            solo: Some(true),
            ..Default::default()
        },
    );
    host.tick_to(&looper, 3.9);
    assert!(!whens(&host, 0).is_empty());
    // Drums soloed alone silence the tracks.
    host.run(&looper, Command::Solo(0.0, false));
    let before = notes(&host);
    host.tick_to(&looper, 6.0);
    assert_eq!(notes(&host), before, "the track is silent");
    assert!(whens(&host, 0).contains(&4.0));
    // Muted, the drums give no hits.
    strip(
        &mut host,
        &looper,
        crate::drum_machine::StripChange {
            solo: Some(false),
            mute: Some(true),
            ..Default::default()
        },
    );
    host.hits.clear();
    host.tick_to(&looper, 8.0);
    assert!(whens(&host, 0).is_empty());
    assert!(notes(&host) > before, "the track plays again");
    // The strip is saved in the drums section.
    let value = serde_json::to_value(host.document(&looper).unwrap()).unwrap();
    assert_eq!(value["drums"]["strip"]["mute"], true);
}

/// The drums' Mute and Solo (the Tracks band's Drums lane, the Mixer's Drums
/// strip) behave as a track's: not an undo step of their own, so ⌘Z after them
/// undoes the edit before, as it does after a track's Mute.
#[test]
fn the_drums_mute_and_solo_are_no_undo_step_as_a_tracks_are_not() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, toggle(0, 0, 0));
    host.drum_in(&looper, toggle(0, 2, 4), Some(3));
    let latch = |host: &mut Host, mute: Option<bool>, solo: Option<bool>| {
        host.drum_in(
            &looper,
            DrumEdit::SetStrip {
                change: crate::drum_machine::StripChange {
                    mute,
                    solo,
                    ..Default::default()
                },
            },
            Some(4),
        );
    };
    latch(&mut host, Some(true), None);
    latch(&mut host, None, Some(true));
    let strip = |host: &mut Host| host.drums(&looper).unwrap().strip;
    assert!(strip(&mut host).mute && strip(&mut host).solo);
    // ⌘Z undoes the second toggle (the step before the latches), and the latches stay as a track's do.
    host.run(&looper, Command::Undo);
    assert!(host.drums(&looper).unwrap().pattern(0).lanes[2].steps.is_empty(), "the edit before the latches is undone");
    let now = strip(&mut host);
    assert!(now.mute && now.solo, "Mute and Solo stay: {now:?}");
    // A level is a step of its own.
    host.drum_in(
        &looper,
        DrumEdit::SetStrip {
            change: crate::drum_machine::StripChange {
                level: Some(-6.0),
                ..Default::default()
            },
        },
        Some(5),
    );
    host.run(&looper, Command::Undo);
    assert_eq!(strip(&mut host).level, 0.0, "the level undone");
    assert!(host.drums(&looper).unwrap().pattern(0).lanes[0].steps.len() == 1, "and nothing before it");
}

/// A song of drums alone keeps its tracks' sound and instruments as any
/// song does: setting them marks it changed, so the host reads the stored
/// document back (and saves it) rather than a stale one whose sound would
/// snap the tracks' pads and knobs back.
#[test]
fn a_song_of_drums_alone_marks_its_tracks_sound_and_instruments_changed() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    assert!(host.document(&looper).is_some_and(|d| d.layers.is_empty()));
    let changed = |host: &Host| {
        host.events
            .iter()
            .filter(|e| matches!(e, Effect::Changed))
            .count()
    };
    let before = changed(&host);
    let mut sound = loop_format::SongSound::default();
    sound.tracks = vec![loop_format::TrackSound::default(); 2];
    sound.tracks[1].controls = Some(loop_format::TrackControls {
        instrument: "note-piano".into(),
        values: [("pad_x".to_owned(), 0.9)].into_iter().collect(),
    });
    host.run(&looper, Command::SetSound(Some(sound.clone())));
    assert_eq!(changed(&host), before + 1, "the sound marks the song changed");
    assert_eq!(
        host.document(&looper).unwrap().sound.map(|s| s.tracks[1].clone()),
        Some(sound.tracks[1].clone())
    );
    host.run(
        &looper,
        Command::SetInstrument(1.0, Some(InstrumentId::from("note-organ"))),
    );
    assert_eq!(changed(&host), before + 2, "so does a track's instrument");
}

/// A song of drums alone is a document (it saves and is published), so
/// every change to what the document keeps beside its layers (a track's
/// mute, solo, quantize grid and instrument, and the song's sound: the
/// player's pad and knobs) tells the host it changed, with layers or
/// without: a host that never sees the new document puts its last sound
/// back over the player's pad every pump, and nothing saves.
#[test]
fn a_song_of_drums_alone_announces_every_change_to_its_document() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    assert!(host.document(&looper).is_some(), "drums alone are a song");
    let controls = |pad_x: f64| loop_format::SongSound {
        environment: None,
        tracks: vec![
            loop_format::TrackSound {
                controls: Some(loop_format::TrackControls {
                    instrument: "note-piano".into(),
                    values: [("pad_x".to_owned(), pad_x)].into_iter().collect(),
                }),
                ..Default::default()
            },
            Default::default(),
        ],
    };
    let changes: Vec<(&str, Command)> = vec![
        ("sound", Command::SetSound(Some(controls(0.2)))),
        ("sound again", Command::SetSound(Some(controls(0.8)))),
        (
            "instrument",
            Command::SetInstrument(1.0, Some(InstrumentId::from("note-organ"))),
        ),
        ("mute", Command::Mute(0.0, true)),
        ("solo", Command::Solo(1.0, true)),
        ("quantize", Command::Quantize(0.0, 0.25)),
    ];
    for (what, command) in changes {
        host.events.clear();
        host.run(&looper, command);
        assert!(
            host.events.iter().any(|e| matches!(e, Effect::Changed)),
            "{what}: the host hears the document changed"
        );
    }
    let document = host.document(&looper).unwrap();
    assert_eq!(
        document.instruments[1],
        Some(InstrumentId::from("note-organ"))
    );
    let doc = serde_json::to_value(document).unwrap();
    assert_eq!(
        doc["sound"]["tracks"][0]["controls"]["values"]["pad_x"],
        0.8
    );
    assert_eq!(doc["muted"][0], true);
    assert_eq!(doc["soloed"][1], true);
    assert_eq!(doc["quantize"][0], 0.25);
}

// ===== Play with drums alone: one owner of "can it play" (`playable`).

fn playable(host: &mut Host, looper: &Looper) -> bool {
    match host.run(looper, Command::Query(Query::Playable)) {
        Response::Bool(b) => b,
        other => panic!("expected a bool, got {other:?}"),
    }
}
fn length_steps(pattern: u16, length: u8) -> DrumEdit {
    DrumEdit::SetPattern {
        pattern,
        change: PatternChange {
            length: Some(length),
            ..Default::default()
        },
    }
}
fn note(host: &mut Host, looper: &Looper, on: bool) {
    host.run(
        looper,
        Command::Capture {
            on,
            midi: 60.0,
            velocity: if on { 0.6 } else { 0.0 },
            at: None,
        },
    );
}

#[test]
fn an_empty_song_or_drums_without_a_step_refuse_play_and_publish_why() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    // Nothing at all: Play does nothing.
    assert!(!playable(&mut host, &looper));
    host.run(&looper, Command::Play);
    assert_eq!(host.phase(&looper), Phase::Empty);
    // A step, then none: the song keeps its drum machine, but it has no
    // beat, so Play still has nothing to play.
    host.drum(&looper, toggle(0, 0, 0));
    assert!(host.publication().unwrap().playable);
    assert!(playable(&mut host, &looper));
    host.drum(&looper, toggle(0, 0, 0));
    assert!(host.drums(&looper).is_some());
    assert!(!host.publication().unwrap().playable);
    assert!(!playable(&mut host, &looper));
    host.run(&looper, Command::Play);
    assert_eq!(host.phase(&looper), Phase::Paused);
    // Another pattern holding a step is not what Pattern mode plays.
    host.drum(&looper, toggle(1, 0, 0));
    assert!(!host.publication().unwrap().playable);
    host.drum(&looper, DrumEdit::Select { pattern: 1 });
    assert!(host.publication().unwrap().playable);
    host.run(&looper, Command::Play);
    assert_eq!(host.phase(&looper), Phase::Playing);
    // Song mode: playable when the chain plays a pattern with a step.
    host.run(&looper, Command::Stop(String::new()));
    host.drum(
        &looper,
        DrumEdit::SetMode {
            mode: DrumMode::Song,
        },
    );
    assert!(!host.publication().unwrap().playable, "an empty chain");
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 0,
            bars: 1,
            pattern: Some(0),
        },
    );
    assert!(!host.publication().unwrap().playable, "pattern 0 is empty");
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 1,
            bars: 1,
            pattern: Some(1),
        },
    );
    assert!(host.publication().unwrap().playable);
    // A song with notes is playable whatever its drums hold.
    let plain = Looper::new(config());
    let mut h = Host::new();
    h.run(&plain, Command::Record);
    note(&mut h, &plain, true);
    h.tick_to(&plain, 0.5);
    h.run(&plain, Command::Finish(String::new()));
    assert!(h.publication().unwrap().playable);
    assert!(h.document(&plain).unwrap().playable());
}

#[test]
fn drums_alone_loop_their_pattern_and_in_song_mode_their_chain() {
    // Pattern mode: a two-bar pattern (32 steps) loops every 8 beats.
    let looper = Looper::new(config());
    let mut host = Host::new();
    host.drum(&looper, length_steps(0, 32));
    for step in [0, 16] {
        host.drum(&looper, toggle(0, 0, step));
    }
    host.drum(&looper, toggle(0, 2, 28));
    assert_eq!(host.length(&looper), 8.0);
    host.run(&looper, Command::Play);
    assert_eq!(host.phase(&looper), Phase::Playing);
    host.tick_to(&looper, 4.5);
    // 120 bpm: the kick on beats 0 and 4 (0 s, 2 s), the snare on beat 7
    // (3.5 s), then the loop again from 4 s.
    assert_eq!(whens(&host, 0), vec![0.0, 2.0, 4.0]);
    assert_eq!(whens(&host, 2), vec![3.5]);
    // The playhead runs and wraps with the loop.
    let position = match host.run(&looper, Command::Query(Query::Position)) {
        Response::Number(n) => n,
        other => panic!("position: {other:?}"),
    };
    assert!((position - 1.0).abs() < 0.05, "{position}");
    assert!(host.publication().unwrap().playable);
    no_duplicates(&host);

    // Song mode: the chain (pattern 0, pattern 1, pattern 0) loops every
    // three bars.
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.drum(&looper, toggle(1, 2, 0));
    host.drum(
        &looper,
        DrumEdit::SetMode {
            mode: DrumMode::Song,
        },
    );
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 0,
            bars: 3,
            pattern: Some(0),
        },
    );
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 1,
            bars: 1,
            pattern: Some(1),
        },
    );
    assert_eq!(host.length(&looper), 12.0);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 6.3);
    assert_eq!(
        whens(&host, 0),
        vec![0.0, 0.5, 1.0, 1.5, 4.0, 4.5, 5.0, 5.5, 6.0]
    );
    assert_eq!(whens(&host, 2), vec![2.0]);
    no_duplicates(&host);
}

#[test]
fn a_free_take_over_drums_alone_is_at_least_their_loop_and_they_repeat_to_fill() {
    // A two-bar pattern: the kick on beats 0 and 4, the snare on beat 7.
    let two_bars = |host: &mut Host, looper: &Looper| {
        host.drum(looper, length_steps(0, 32));
        for step in [0, 16] {
            host.drum(looper, toggle(0, 0, step));
        }
        host.drum(looper, toggle(0, 2, 28));
    };
    // A one-bar take over it, counted in from stopped: the song is the
    // drums' two bars, not the take's one (before: one bar, which cut the
    // pattern in half).
    let looper = Looper::new(config());
    let mut host = Host::new();
    two_bars(&mut host, &looper);
    host.run(&looper, Command::SetLoop(false));
    host.count_in = 1.0;
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::CountIn);
    // The count-in bar (2 s), then the take from the drums' first beat.
    host.tick_to(&looper, 2.25);
    assert_eq!(host.phase(&looper), Phase::Recording);
    assert_eq!(whens(&host, 0), vec![2.0]);
    note(&mut host, &looper, true);
    host.tick_to(&looper, 3.5);
    note(&mut host, &looper, false);
    host.tick_to(&looper, 3.9);
    host.hits.clear();
    let from = host.time;
    host.run(&looper, Command::Finish(String::new()));
    host.run(&looper, Command::SetLoop(true));
    let doc = host.document(&looper).unwrap();
    assert_eq!((doc.length, doc.layers.len()), (8.0, 1));
    let note0 = &doc.layers[0].notes[0];
    assert!((note0.beat - 0.5).abs() < 1e-6, "{}", note0.beat);
    // Played on, the whole pattern sounds under the take.
    host.tick_to(&looper, from + 4.2);
    let at = |v: usize| -> Vec<f64> {
        whens(&host, v)
            .into_iter()
            .map(|w| ((w - from) * 1e3).round() / 1e3)
            .collect()
    };
    assert_eq!(at(0), vec![0.0, 2.0, 4.0]);
    assert_eq!(at(2), vec![3.5]);
    no_duplicates(&host);

    // A three-bar take over the same two bars: three bars, the pattern
    // starting again in the third (its first bar, the kick on beat 8).
    let looper = Looper::new(config());
    let mut host = Host::new();
    two_bars(&mut host, &looper);
    host.run(&looper, Command::SetLoop(false));
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Recording);
    note(&mut host, &looper, true);
    host.tick_to(&looper, 0.5);
    note(&mut host, &looper, false);
    host.tick_to(&looper, 5.8);
    host.hits.clear();
    let from = host.time;
    host.run(&looper, Command::Finish(String::new()));
    host.run(&looper, Command::SetLoop(true));
    assert_eq!(host.length(&looper), 12.0);
    host.tick_to(&looper, from + 6.2);
    let at = |v: usize| -> Vec<f64> {
        whens(&host, v)
            .into_iter()
            .map(|w| ((w - from) * 1e3).round() / 1e3)
            .collect()
    };
    assert_eq!(at(0), vec![0.0, 2.0, 4.0, 6.0]);
    assert_eq!(at(2), vec![3.5]);
    no_duplicates(&host);

    // Song mode: the chain is the song already; Record overdubs it and the
    // length stays the chain's.
    let looper = Looper::new(config());
    let mut host = Host::new();
    two_bars(&mut host, &looper);
    host.drum(
        &looper,
        DrumEdit::SetMode {
            mode: DrumMode::Song,
        },
    );
    host.drum(
        &looper,
        DrumEdit::SetChain {
            bar: 0,
            bars: 2,
            pattern: Some(0),
        },
    );
    assert_eq!(host.length(&looper), 8.0);
    host.run(&looper, Command::Record);
    assert_eq!(host.phase(&looper), Phase::Overdubbing);
    note(&mut host, &looper, true);
    host.tick_to(&looper, 0.5);
    note(&mut host, &looper, false);
    host.tick_to(&looper, 1.0);
    host.run(&looper, Command::Finish(String::new()));
    assert_eq!(host.length(&looper), 8.0);
}

#[test]
fn dragging_drum_level_keeps_playback_scheduled_and_undoable() {
    let looper = Looper::new(config());
    let mut host = Host::new();
    four_on_the_floor(&mut host, &looper);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, 0.46);
    host.events.clear();
    for i in 1..=60 {
        let change = crate::drum_machine::StripChange {
            level: Some(-(i as f64) / 10.),
            ..Default::default()
        };
        host.drum_in(&looper, DrumEdit::SetStrip { change }, Some(5));
    }
    assert!(!host.events.iter().any(|e| matches!(e, Effect::Cancel(_) | Effect::Hit { .. })));
    assert_eq!(host.drums(&looper).unwrap().strip.level, -6.);
    host.tick_to(&looper, 1.1);
    no_duplicates(&host);
    host.run(&looper, Command::Undo);
    assert_eq!(host.drums(&looper).unwrap().strip.level, 0.);
}
