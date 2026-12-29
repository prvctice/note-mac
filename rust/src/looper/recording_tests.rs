//! Recording policy: stop grace, MIDI cycle takes and merge, capture at time, MIDI
//! trim, audio replace and punch range.
use super::*;

pub(super) struct Host {
    pub(super) time: f64,
    pub(super) tempo: f64,
    pub(super) count_in: f64,
    pub(super) takes: f64,
    pub(super) events: Vec<Effect>,
}
impl Host {
    pub(super) fn new() -> Self {
        Self {
            time: 0.0,
            tempo: 120.0,
            count_in: 0.0,
            takes: 6.0,
            events: vec![],
        }
    }
    pub(super) fn run(&mut self, looper: &Looper, command: Command) -> Response {
        let mut operation = looper.begin(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(value) => return value,
                Advance::Failed(error) => panic!("host operation failed: {error:?}"),
                Advance::Waiting => panic!("missing effect"),
                Advance::Effect(effect) => {
                    let result = match effect {
                        Effect::Clock => Reply::Number(self.time),
                        Effect::Tempo => Reply::Number(self.tempo),
                        Effect::Meter => Reply::Number(4.0),
                        Effect::CountIn => Reply::Number(self.count_in),
                        Effect::SetTimer(_) => Reply::Timer(Some(1)),
                        Effect::AudioRecord { .. } => {
                            self.takes += 1.0;
                            Reply::Number(self.takes)
                        }
                        _ => Reply::Unit,
                    };
                    self.events.push(effect);
                    reply = Some(Ok(result));
                }
            }
        }
    }
    pub(super) fn tick_to(&mut self, looper: &Looper, to: f64) {
        while self.time < to - 1e-9 {
            self.time = (self.time + 0.01).min(to);
            self.run(looper, Command::Tick);
        }
    }
    pub(super) fn press(&mut self, looper: &Looper, midi: f64) {
        self.run(looper, capture(true, midi, None));
    }
    pub(super) fn lift(&mut self, looper: &Looper, midi: f64) {
        self.run(looper, capture(false, midi, None));
    }
    pub(super) fn document(&mut self, looper: &Looper) -> Document {
        let Response::Document(Some(doc)) = self.run(looper, Command::Snapshot) else {
            panic!("document")
        };
        doc
    }
    pub(super) fn notes(&mut self, looper: &Looper, all: bool) -> Vec<DrawnNote> {
        let Response::Notes(view) = self.run(looper, Command::Notes { all, pass: false }) else {
            panic!("notes")
        };
        view.notes
    }
    pub(super) fn bool(&mut self, looper: &Looper, command: Command) -> bool {
        match self.run(looper, command) {
            Response::Bool(value) => value,
            other => panic!("expected a bool, got {other:?}"),
        }
    }
    pub(super) fn load(&mut self, looper: &Looper, value: serde_json::Value) {
        let data = loop_format::sanitize_audio(&value, 2).expect("valid document");
        assert!(self.bool(looper, Command::Load(Document::from(data), String::new())));
    }
    /// Note-ons the looper scheduled since the last clear, as (midi, when).
    pub(super) fn ons(&self) -> Vec<(f64, f64)> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Effect::NoteOn { midi, when, .. } => Some((*midi, when.unwrap_or(self.time))),
                _ => None,
            })
            .collect()
    }
}
pub(super) fn capture(on: bool, midi: f64, at: Option<f64>) -> Command {
    Command::Capture {
        on,
        midi,
        velocity: if on { 0.6 } else { 0.0 },
        at,
    }
}
pub(super) fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
pub(super) fn audio_config() -> Config {
    Config {
        audio: true,
        lookahead: 0.1,
        // These tests start audio takes at once; the floor has its own test.
        audio_count_in: 0.0,
        ..Config::default()
    }
}

#[test]
fn a_five_bar_ruler_range_records_the_first_notes_as_cycle_takes() {
    // The end grip can set the whole song, or the player can draw a cycle
    // elsewhere. Either starts the clock on Record, before the first note.
    for start in [0.0, 8.0] {
        let looper = Looper::new(Config::default());
        let mut host = Host::new();
        let end = start + 20.0;
        if start == 0.0 {
            host.run(&looper, Command::SetLength(end));
        } else {
            assert!(host.bool(&looper, Command::SetCycle(Some(start), Some(end))));
        }
        host.run(&looper, Command::Record);
        assert!(matches!(
            host.run(&looper, Command::Query(Query::Phase)),
            Response::Phase(Phase::Overdubbing)
        ));
        strike(&mut host, &looper, 0.0, 60.0, 1.0, 1.5);
        strike(&mut host, &looper, 0.0, 67.0, 22.0, 22.5);
        host.run(&looper, Command::Stop(String::new()));
        let doc = host.document(&looper);
        assert_eq!(doc.length, end);
        assert_eq!(doc.cycle, (start != 0.0).then_some([start, end]));
        assert_eq!(doc.layers.len(), 2);
        assert!(close(doc.layers[0].notes[0].beat, start + 1.0));
        assert!(close(doc.layers[1].notes[0].beat, start + 2.0));
        let group = doc.layers[0].group.unwrap();
        assert_eq!(
            takes_of(&mut host, &looper, 0.0),
            [(group, false), (group, true)]
        );
        assert!(host.bool(&looper, Command::ChooseTake(group, 1.0)));
        assert_eq!(track_notes(&mut host, &looper, 0), [60.0]);
        host.run(&looper, Command::Undo);
        host.run(&looper, Command::Undo);
        assert!(matches!(
            host.run(&looper, Command::Snapshot),
            Response::Document(None)
        ));
        assert!(
            matches!(host.run(&looper, Command::Query(Query::Cycle)), Response::Cycle(c) if (c.start, c.end) == (start, end))
        );
    }
}

#[test]
fn a_prepared_audio_cycle_survives_cancel_then_records_within_its_markers() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    host.count_in = 1.0;
    assert!(host.bool(&looper, Command::SetKind(0.0, TrackKind::Audio)));
    assert!(host.bool(&looper, Command::SetCycle(Some(8.0), Some(28.0))));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 0.5);
    host.run(&looper, Command::Stop(String::new()));
    assert!(matches!(
        host.run(&looper, Command::Snapshot),
        Response::Document(None)
    ));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Position)),
        Response::Number(8.0)
    ));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 13.5); // two seconds of count-in, ten seconds per lap
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.cycle, Some([8.0, 28.0]));
    assert_eq!(doc.layers.len(), 2);
    assert_eq!(doc.layers[0].span, Some([8.0, 28.0]));
    let second = doc.layers[1].span.unwrap();
    assert!(close(second[0], 8.0) && close(second[1], 10.0));
    assert!(doc.layers.iter().all(|layer| layer.audio.is_some()));
}

#[test]
fn disabling_repeat_records_past_a_prepared_cycle_without_erasing_it() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    assert!(host.bool(&looper, Command::SetCycle(Some(0.0), Some(20.0))));
    host.run(&looper, Command::SetLoop(false));
    host.run(&looper, Command::Record);
    strike(&mut host, &looper, 0.0, 67.0, 21.0, 21.5);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.cycle, Some([0.0, 20.0]));
    assert_eq!(doc.length, 24.0);
    assert!(close(doc.layers[0].notes[0].beat, 21.0));
    assert!(doc.layers[0].group.is_none());
}

/// At 120 bpm a bar of 4/4 is 2 s and the grace window is 0.3 beats.
#[test]
fn a_first_take_stopped_just_past_a_barline_ends_at_that_barline() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.run(&looper, Command::Record);
    host.press(&looper, 60.0);
    host.tick_to(&looper, 7.0);
    // A held note and one struck after the barline, in the grace window.
    host.press(&looper, 64.0);
    host.tick_to(&looper, 8.03);
    host.press(&looper, 67.0);
    host.tick_to(&looper, 8.06);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(
        doc.length, 16.0,
        "a stop 60 ms past bar 5 gives 4 bars, not 5"
    );
    let notes: Vec<_> = doc.layers.iter().flat_map(|l| l.notes.iter()).collect();
    assert_eq!(
        notes.len(),
        2,
        "the note struck after the barline is clipped away"
    );
    assert!(notes.iter().all(|n| n.beat + n.duration <= 16.0 + 1e-9));
    assert!(close(notes[1].beat, 14.0) && close(notes[1].duration, 2.0));
}

#[test]
fn a_first_take_stopped_well_past_a_barline_keeps_the_bar() {
    // 8.16 s is 0.32 beats past bar 5 (past the 0.3-beat grace); 4.2 beats
    // is within grace of bar 2; under one bar never shortens.
    for (stop, length) in [
        (8.14, 16.0),
        (8.16, 20.0),
        (8.2, 20.0),
        (1.0, 4.0),
        (2.1, 4.0),
    ] {
        let looper = Looper::new(Config::default());
        let mut host = Host::new();
        host.run(&looper, Command::Record);
        host.press(&looper, 60.0);
        host.tick_to(&looper, 0.5);
        host.lift(&looper, 60.0);
        host.tick_to(&looper, stop);
        host.run(&looper, Command::Stop(String::new()));
        assert_eq!(host.document(&looper).length, length, "stop at {stop} s");
    }
}

#[test]
fn the_grace_window_is_the_larger_of_a_quarter_beat_or_150_ms() {
    assert!(close(loop_format::stop_grace(60.0), 0.25));
    assert!(close(loop_format::stop_grace(120.0), 0.3));
    assert!(close(loop_format::stop_grace(200.0), 0.5));
    assert_eq!(loop_format::first_take_length(16.24, 4.0, 0.25), 16.0);
    assert_eq!(loop_format::first_take_length(16.26, 4.0, 0.25), 20.0);
    assert_eq!(loop_format::first_take_length(4.1, 4.0, 0.25), 4.0);
    assert_eq!(loop_format::first_take_length(3.9, 4.0, 0.25), 4.0);
    assert_eq!(loop_format::first_take_length(0.1, 4.0, 0.25), 4.0);
    assert_eq!(loop_format::first_take_length(16.0, 4.0, 0.25), 16.0);
}

#[test]
fn grace_never_empties_a_take() {
    // After a count-in the only note can come just after a barline; a take
    // whose every note would be clipped keeps the bar instead.
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.count_in = 1.0;
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 4.1);
    host.press(&looper, 60.0);
    host.tick_to(&looper, 4.12);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.length, 8.0);
    assert_eq!(doc.layers[0].notes.len(), 1);
}

#[test]
fn an_audio_first_take_stopped_just_past_a_barline_ends_at_that_barline() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    assert!(host.bool(&looper, Command::SetKind(0.0, TrackKind::Audio)));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 8.06);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.length, 16.0);
    assert_eq!(doc.layers[0].span, Some([0.0, 16.0]));
}

fn one_bar_song(host: &mut Host, looper: &Looper) {
    host.load(
        looper,
        serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
    );
}
/// Three cycle passes on track 1 of a one-bar (2 s) loop: notes 1, 2 and 1.
fn three_passes(host: &mut Host, looper: &Looper) {
    host.run(looper, Command::Arm(1.0));
    host.run(looper, Command::Record);
    for (on, off, midi) in [
        (0.25, 0.5, 67.0),
        (2.3, 2.4, 69.0),
        (2.7, 2.85, 71.0),
        (4.2, 4.4, 72.0),
    ] {
        host.tick_to(looper, on);
        host.press(looper, midi);
        host.tick_to(looper, off);
        host.lift(looper, midi);
    }
    host.tick_to(looper, 4.5);
    host.run(looper, Command::Finish(String::new()));
}
fn track_notes(host: &mut Host, looper: &Looper, track: usize) -> Vec<f64> {
    host.notes(looper, false)
        .iter()
        .filter(|n| n.track == track)
        .map(|n| n.midi)
        .collect()
}

#[test]
fn midi_cycle_passes_merge_into_one_region_that_all_sounds() {
    let looper = Looper::new(Config {
        midi_cycle_takes: false,
        ..Config::default()
    });
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    three_passes(&mut host, &looper);
    let doc = host.document(&looper);
    let layers: Vec<_> = doc.layers.iter().filter(|l| l.track == 1.0).collect();
    assert_eq!(layers.len(), 1, "one region");
    assert!(layers[0].group.is_none() && layers[0].active.is_none());
    let midis: Vec<f64> = layers[0].notes.iter().map(|n| n.midi).collect();
    assert_eq!(midis, [67.0, 69.0, 71.0, 72.0]);
    for (note, beat) in layers[0].notes.iter().zip([0.5, 0.6, 1.4, 0.4]) {
        assert!(close(note.beat, beat), "cycle-relative placement");
    }
    assert!(matches!(host.run(&looper, Command::Takes(1.0)), Response::Takes(t) if t.is_empty()));
    assert_eq!(track_notes(&mut host, &looper, 1), [67.0, 69.0, 71.0, 72.0]);
    // Three undos peel the three passes off, one at a time.
    host.run(&looper, Command::Undo);
    assert_eq!(track_notes(&mut host, &looper, 1), [67.0, 69.0, 71.0]);
    host.run(&looper, Command::Undo);
    assert_eq!(track_notes(&mut host, &looper, 1), [67.0]);
    host.run(&looper, Command::Undo);
    assert!(track_notes(&mut host, &looper, 1).is_empty());
    assert_eq!(
        track_notes(&mut host, &looper, 0),
        [60.0],
        "the song is untouched"
    );
    // Redo brings them back the same way.
    for _ in 0..3 {
        host.run(&looper, Command::Redo);
    }
    assert_eq!(host.document(&looper).layers, doc.layers);

    let reopened = Looper::new(Config::default());
    assert!(host.bool(&reopened, Command::Load(doc, String::new())));
    assert_eq!(
        track_notes(&mut host, &reopened, 1),
        [67.0, 69.0, 71.0, 72.0]
    );
    assert!(matches!(host.run(&reopened, Command::Takes(1.0)), Response::Takes(t) if t.is_empty()));
}

#[test]
fn a_merged_pass_plays_on_the_next_pass_while_recording() {
    let looper = Looper::new(Config {
        midi_cycle_takes: false,
        lookahead: 0.1,
        ..Config::default()
    });
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 0.25);
    host.press(&looper, 67.0);
    host.tick_to(&looper, 0.5);
    host.lift(&looper, 67.0);
    host.events.clear();
    // Pass 2 starts at 2 s; the pass-1 note (beat 0.5) sounds at 2.25 s,
    // and again at 4.25 s on pass 3.
    host.tick_to(&looper, 4.3);
    let ons: Vec<f64> = host
        .ons()
        .into_iter()
        .filter(|(midi, _)| *midi == 67.0)
        .map(|(_, when)| when)
        .collect();
    assert_eq!(ons.len(), 2, "{ons:?}");
    assert!(close(ons[0], 2.25) && close(ons[1], 4.25), "{ons:?}");
}

#[test]
fn midi_cycle_passes_are_selectable_takes_by_default() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    three_passes(&mut host, &looper);
    let Response::Takes(groups) = host.run(&looper, Command::Takes(1.0)) else {
        panic!("takes")
    };
    assert_eq!(groups.len(), 1);
    let counts: Vec<usize> = groups[0].takes.iter().map(|t| t.notes).collect();
    assert_eq!(counts, [1, 2, 1]);
    assert_eq!(track_notes(&mut host, &looper, 1), [72.0]);
    let second = groups[0].takes[1].take.unwrap();
    assert!(host.bool(&looper, Command::ChooseTake(groups[0].group, second)));
    assert_eq!(track_notes(&mut host, &looper, 1), [69.0, 71.0]);
    assert_eq!(track_notes(&mut host, &looper, 0), [60.0]);

    let reopened = Looper::new(Config::default());
    let mut playback = Host::new();
    let doc = host.document(&looper);
    assert!(playback.bool(&reopened, Command::Load(doc, String::new())));
    let group = groups[0].group;
    assert_eq!(
        takes_of(&mut playback, &reopened, 1.0),
        [(group, false), (group, true), (group, false)]
    );
    playback.run(&reopened, Command::Play);
    playback.tick_to(&reopened, 1.8);
    let heard: Vec<_> = playback.ons().iter().map(|&(midi, _)| midi).collect();
    assert_eq!(heard, [60.0, 69.0, 71.0]);

    host.run(&looper, Command::Undo);
    assert_eq!(track_notes(&mut host, &looper, 1), [72.0]);
    host.run(&looper, Command::Undo);
    assert!(
        track_notes(&mut host, &looper, 1).is_empty(),
        "one history step"
    );
}

#[test]
fn separate_midi_recordings_on_a_loop_keep_independent_takes() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    for pitches in [&[64.0, 65.0][..], &[67.0, 69.0], &[71.0]] {
        host.run(&looper, Command::Locate(0.0));
        host.run(&looper, Command::Record);
        let start = host.time;
        for (pass, pitch) in pitches.iter().enumerate() {
            let beat = 1.0 + 4.0 * pass as f64;
            strike(&mut host, &looper, start, *pitch, beat, beat + 0.5);
        }
        host.run(&looper, Command::Stop(String::new()));
    }
    let Response::Takes(groups) = host.run(&looper, Command::Takes(1.0)) else {
        panic!("takes")
    };
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].takes.len(), 2);
    assert_eq!(groups[1].takes.len(), 2);
    assert_ne!(groups[0].group, groups[1].group);
    assert_eq!(track_notes(&mut host, &looper, 1), [65.0, 69.0, 71.0]);
    assert!(host.bool(&looper, Command::ChooseTake(groups[0].group, 1.0)));
    assert_eq!(track_notes(&mut host, &looper, 1), [64.0, 69.0, 71.0]);
    let doc = host.document(&looper);
    let single = doc.layers.last().unwrap();
    assert!(single.group.is_none() && single.take.is_none() && single.active.is_none());
}

/// A small deterministic generator for the timestamp tests.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}
fn live_beat(host: &mut Host, looper: &Looper) -> f64 {
    let Response::OptionalNumber(Some(beat)) = host.run(looper, Command::Query(Query::Beat)) else {
        panic!("beat")
    };
    beat
}
fn position(host: &mut Host, looper: &Looper) -> f64 {
    let Response::Number(at) = host.run(looper, Command::Query(Query::Position)) else {
        panic!("position")
    };
    at
}
fn pass(host: &mut Host, looper: &Looper) -> Vec<DrawnNote> {
    let Response::Pass(notes) = host.run(looper, Command::Pass) else {
        panic!("pass")
    };
    notes
}

#[test]
fn capture_at_time_places_notes_exactly_without_moving_the_transport() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.tempo = 97.0;
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":64,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":36,"velocity":0.5}]}]}),
    );
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    let mut random = Lcg(0x5eed);
    let k = host.tempo / 60.0;
    for i in 0..100 {
        host.tick_to(&looper, 1.0 + i as f64 * 0.137);
        let midi = 20.0 + i as f64;
        let on = random.next() * 0.4;
        let off = random.next() * on;
        let now = host.time;
        let beat = live_beat(&mut host, &looper);
        let before = position(&mut host, &looper);
        host.run(&looper, capture(true, midi, Some(now - on)));
        host.run(&looper, capture(false, midi, Some(now - off)));
        assert_eq!(
            position(&mut host, &looper),
            before,
            "the transport does not move"
        );
        let notes = pass(&mut host, &looper);
        let note = notes.iter().find(|n| n.midi == midi).unwrap();
        let expected = (beat - on * k) % 64.0;
        assert!(
            (note.beat - expected).abs() < 1e-9,
            "offset {on}: {} vs {expected}",
            note.beat
        );
        assert!(close(note.duration, ((on - off) * k).max(0.02)));
    }
}

#[test]
fn capture_without_a_time_keeps_the_current_beat() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 0.75);
    let beat = live_beat(&mut host, &looper);
    host.press(&looper, 70.0);
    host.tick_to(&looper, 1.0);
    host.lift(&looper, 70.0);
    let note = pass(&mut host, &looper)[0].clone();
    assert!(close(note.beat, beat) && close(note.duration, 0.5));
}

#[test]
fn a_timestamped_first_note_starts_the_take_at_its_moment() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 1.0);
    host.run(&looper, capture(true, 60.0, Some(0.97)));
    // The transport runs from 0.97 s: at 1.0 s it is 0.06 beats in.
    assert!(close(live_beat(&mut host, &looper), 0.06));
    host.tick_to(&looper, 1.5);
    host.run(&looper, capture(false, 60.0, Some(1.47)));
    host.run(&looper, capture(true, 62.0, Some(1.48)));
    host.run(&looper, capture(false, 62.0, Some(1.49)));
    let notes = pass(&mut host, &looper);
    assert!(close(notes[0].beat, 0.0) && close(notes[0].duration, 1.0));
    assert!(close(notes[1].beat, 1.02) && close(notes[1].duration, 0.02));
}

pub(super) fn four_note_part(host: &mut Host, looper: &Looper) {
    host.load(
        looper,
        serde_json::json!({"version":2,"length":8,"layers":[{"track":0,"notes":[
            {"beat":0,"duration":1,"midi":60,"velocity":0.5},
            {"beat":2,"duration":1,"midi":62,"velocity":0.5},
            {"beat":5,"duration":1,"midi":65,"velocity":0.5},
            {"beat":7,"duration":0.5,"midi":67,"velocity":0.5}]}]}),
    );
}
pub(super) fn trim(host: &mut Host, looper: &Looper, index: f64, start: f64, end: f64) -> bool {
    host.bool(looper, Command::RegionTrim { index, start, end })
}
pub(super) fn sounding(host: &mut Host, looper: &Looper) -> Vec<f64> {
    host.notes(looper, false).iter().map(|n| n.midi).collect()
}
/// Note-ons over one pass of the loop from the start.
pub(super) fn played(host: &mut Host, looper: &Looper) -> Vec<f64> {
    host.run(looper, Command::Locate(0.0));
    host.events.clear();
    host.run(looper, Command::Play);
    let to = host.time + 3.9;
    host.tick_to(looper, to);
    host.run(looper, Command::Stop(String::new()));
    host.ons().into_iter().map(|(midi, _)| midi).collect()
}

#[test]
fn a_midi_trim_hides_notes_without_deleting_them() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    four_note_part(&mut host, &looper);
    assert!(trim(&mut host, &looper, 0.0, 0.0, 4.0));
    assert_eq!(sounding(&mut host, &looper), [60.0, 62.0]);
    assert_eq!(host.notes(&looper, true).len(), 4, "hidden, not deleted");
    assert_eq!(played(&mut host, &looper), [60.0, 62.0]);
    let Response::Regions(view) = host.run(&looper, Command::Regions) else {
        panic!("regions")
    };
    assert_eq!((view.regions[0].start, view.regions[0].end), (0.0, 4.0));
    // The left edge too.
    assert!(trim(&mut host, &looper, 0.0, 2.0, 6.0));
    assert_eq!(sounding(&mut host, &looper), [62.0, 65.0]);
    assert_eq!(played(&mut host, &looper), [62.0, 65.0]);
    // Trimming back out reveals them; undo returns each trim.
    assert!(trim(&mut host, &looper, 0.0, 0.0, 8.0));
    assert_eq!(sounding(&mut host, &looper), [60.0, 62.0, 65.0, 67.0]);
    host.run(&looper, Command::Undo);
    assert_eq!(sounding(&mut host, &looper), [62.0, 65.0]);
    host.run(&looper, Command::Undo);
    assert_eq!(sounding(&mut host, &looper), [60.0, 62.0]);
    // Refused: unchanged, too short or out of range.
    assert!(!trim(&mut host, &looper, 0.0, 0.0, 4.0));
    assert!(!trim(&mut host, &looper, 0.0, 1.0, 1.0));
    assert!(!trim(&mut host, &looper, 0.0, -1.0, 4.0));
    assert!(!trim(&mut host, &looper, 3.0, 0.0, 4.0));
}

#[test]
fn a_midi_trim_survives_save_and_reopen() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    four_note_part(&mut host, &looper);
    assert!(trim(&mut host, &looper, 0.0, 1.0, 6.0));
    let doc = host.document(&looper);
    assert_eq!(doc.version, 2, "no format version change");
    assert_eq!(doc.layers[0].span, Some([1.0, 6.0]));
    assert_eq!(doc.layers[0].trimmed, Some(true));
    assert_eq!(doc.layers[0].notes.len(), 4);
    let value = serde_json::to_value(&doc).unwrap();
    assert_eq!(value["layers"][0]["trimmed"], true);
    // The website's reader and the desktop's both keep it.
    assert_eq!(loop_format::sanitize(&value, 2).unwrap().layers, doc.layers);
    let fresh = Looper::new(Config::default());
    host.load(&fresh, value);
    assert_eq!(sounding(&mut host, &fresh), [62.0, 65.0]);
    assert_eq!(played(&mut host, &fresh), [62.0, 65.0]);
}

#[test]
fn a_trimmed_take_group_trims_every_take() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":8,"layers":[
            {"track":0,"group":3,"take":1,"active":false,"notes":[{"beat":1,"duration":1,"midi":60,"velocity":0.5},{"beat":6,"duration":1,"midi":61,"velocity":0.5}]},
            {"track":0,"group":3,"take":2,"active":true,"notes":[{"beat":1,"duration":1,"midi":62,"velocity":0.5},{"beat":6,"duration":1,"midi":63,"velocity":0.5}]}]}),
    );
    assert!(trim(&mut host, &looper, 1.0, 0.0, 4.0));
    let doc = host.document(&looper);
    assert!(doc.layers.iter().all(|l| l.span == Some([0.0, 4.0])));
    assert_eq!(sounding(&mut host, &looper), [62.0]);
    assert!(host.bool(&looper, Command::ChooseTake(3.0, 1.0)));
    assert_eq!(sounding(&mut host, &looper), [60.0]);
}

#[test]
fn repeats_and_copies_of_a_trimmed_part_carry_what_sounds() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    four_note_part(&mut host, &looper);
    assert!(trim(&mut host, &looper, 0.0, 0.0, 4.0));
    // A live loop repeats what sounds: the notes the trim hid past the
    // end stay hidden, and the part's notes are not copied.
    let before = host.document(&looper);
    assert!(host.bool(&looper, Command::RegionLoop(0.0, 1.0)));
    let doc = host.document(&looper);
    assert_eq!(doc.layers[0].loop_end, Some(8.0));
    assert_eq!(doc.layers[0].notes, before.layers[0].notes);
    assert_eq!(sounding(&mut host, &looper), [60.0, 62.0]);
    assert_eq!(played(&mut host, &looper), [60.0, 62.0, 60.0, 62.0]);
    // An edit to the part sounds in its repeat too.
    let id = doc.layers[0].notes[1].id;
    assert!(host.bool(
        &looper,
        Command::EditNote(
            id,
            NoteChange {
                midi: Some(64.0),
                ..NoteChange::default()
            }
        )
    ));
    assert_eq!(played(&mut host, &looper), [60.0, 64.0, 60.0, 64.0]);
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Undo);
    assert_eq!(host.document(&looper).layers[0].loop_end, None);
    // The clipboard holds the sounding notes only.
    let Response::Clip(Some(clip)) = host.run(&looper, Command::RegionsCopy(vec![0.0])) else {
        panic!("clip")
    };
    let copied: Vec<f64> = clip.regions[0].notes.iter().map(|n| n.midi).collect();
    assert_eq!(copied, [60.0, 62.0]);
    // A duplicate keeps the trim, hidden notes and all.
    let Response::OptionalNumber(Some(copy)) = host.run(
        &looper,
        Command::RegionDuplicate {
            index: 0.0,
            to: Some(8.0),
            track: None,
        },
    ) else {
        panic!("duplicate")
    };
    let doc = host.document(&looper);
    assert_eq!(doc.layers[copy as usize].span, Some([8.0, 12.0]));
    assert_eq!(sounding(&mut host, &looper), [60.0, 62.0, 60.0, 62.0]);
}

#[test]
fn an_authored_span_hides_nothing_until_the_part_is_trimmed() {
    // Notes may sit outside an untrimmed part's span (quantize off after a
    // snap, take groups): they keep sounding as they always have.
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":8,"layers":[{"track":0,"span":[4,8],"notes":[
            {"beat":3.8,"duration":0.5,"midi":60,"velocity":0.5},
            {"beat":6,"duration":0.5,"midi":64,"velocity":0.5}]}]}),
    );
    assert_eq!(sounding(&mut host, &looper), [60.0, 64.0]);
    assert!(host.document(&looper).layers[0].trimmed.is_none());
    // Trimming to the same span makes it a trim.
    assert!(trim(&mut host, &looper, 0.0, 4.0, 8.0));
    assert_eq!(sounding(&mut host, &looper), [64.0]);
    // A stored flag without a span, or on an audio part, is dropped.
    let clean = loop_format::sanitize(
        &serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"trimmed":true,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
        2,
    )
    .unwrap();
    assert!(clean.layers[0].trimmed.is_none());
}

/// Clips the looper scheduled since the last clear: (id, when, offset, until).
pub(super) fn clips(host: &Host) -> Vec<(String, f64, f64, f64)> {
    host.events
        .iter()
        .filter_map(|e| match e {
            Effect::Clip {
                id,
                when,
                offset,
                until,
                ..
            } => Some((id.clone(), *when, *offset, *until)),
            _ => None,
        })
        .collect()
}
/// Play the song once from beat 0 and return what each clip played, as
/// (id, song beat it starts, file offset in beats, song beat it ends).
pub(super) fn played_audio(
    host: &mut Host,
    looper: &Looper,
    seconds: f64,
) -> Vec<(String, f64, f64, f64)> {
    host.run(looper, Command::Locate(0.0));
    host.events.clear();
    let start = host.time;
    host.run(looper, Command::Play);
    host.tick_to(looper, start + seconds);
    host.run(looper, Command::Stop(String::new()));
    let k = host.tempo / 60.0;
    clips(host)
        .into_iter()
        .map(|(id, when, offset, until)| {
            ((id), (when - start) * k, offset * k, (until - start) * k)
        })
        .collect()
}
/// An 8-beat audio take on track 0, then a linear audio overdub over beats 2–4.
fn audio_over_audio(host: &mut Host, looper: &Looper) {
    assert!(host.bool(looper, Command::SetKind(0.0, TrackKind::Audio)));
    host.run(looper, Command::Record);
    host.tick_to(looper, 4.0);
    host.run(looper, Command::Stop(String::new()));
    host.run(looper, Command::SetLoop(false));
    host.run(looper, Command::Locate(2.0));
    host.run(looper, Command::Record);
    let to = host.time + 1.0;
    host.tick_to(looper, to);
    host.run(looper, Command::Stop(String::new()));
}

#[test]
fn new_audio_replaces_what_it_was_recorded_over() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    audio_over_audio(&mut host, &looper);
    let doc = host.document(&looper);
    let spans: Vec<_> = doc
        .layers
        .iter()
        .map(|l| (l.audio.as_ref().unwrap().id.clone(), l.span.unwrap()))
        .collect();
    assert_eq!(spans.len(), 2);
    for ((id, [start, end]), (eid, estart, eend)) in spans
        .iter()
        .zip([("take-7", 0.0, 8.0), ("take-8", 2.0, 4.0)])
    {
        assert_eq!(id, eid);
        assert!(
            (start - estart).abs() < 1e-6 && (end - eend).abs() < 1e-6,
            "the older take is kept whole: {spans:?}"
        );
    }
    // Only the newest sounds where they overlap.
    let played = played_audio(&mut host, &looper, 3.9);
    assert_eq!(played.len(), 3, "{played:?}");
    let expect = [
        ("take-7", 0.0, 0.0, 2.0),
        ("take-8", 2.0, 0.0, 4.0),
        ("take-7", 4.0, 4.0, 8.0),
    ];
    for ((id, from, offset, to), (eid, efrom, eoffset, eto)) in played.iter().zip(expect) {
        assert_eq!(id, eid);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(
            near(*from, efrom) && near(*offset, eoffset) && near(*to, eto),
            "{played:?}"
        );
    }
    // Undo restores the old take whole.
    host.run(&looper, Command::Undo);
    let played = played_audio(&mut host, &looper, 3.9);
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(played[0].0, "take-7");
    assert!(played[0].1.abs() < 1e-6 && played[0].2.abs() < 1e-6);
    assert!((played[0].3 - 8.0).abs() < 1e-6);
}

#[test]
fn audio_cover_is_per_track_and_newest_on_top() {
    let layer = |track: f64, span: [f64; 2], id: &str| loop_format::Layer {
        track,
        span: Some(span),
        audio: Some(loop_format::AudioClip::new(id, span[0])),
        ..Default::default()
    };
    let layers = [
        layer(0.0, [0.0, 8.0], "a"),
        layer(1.0, [0.0, 8.0], "other-track"),
        layer(0.0, [2.0, 4.0], "b"),
        layer(0.0, [3.0, 6.0], "c"),
    ];
    let cover = loop_format::audio_cover(&layers, |_| true);
    assert_eq!(
        cover,
        [
            (0, 0.0, vec![[0.0, 2.0], [6.0, 8.0]]),
            (1, 0.0, vec![[0.0, 8.0]]),
            (2, 0.0, vec![[2.0, 3.0]]),
            (3, 0.0, vec![[3.0, 6.0]]),
        ]
    );
    // A silent layer covers nothing.
    let cover = loop_format::audio_cover(&layers, |l| l.audio.as_ref().unwrap().id != "c");
    assert_eq!(cover[0], (0, 0.0, vec![[0.0, 2.0], [4.0, 8.0]]));
    // A live loop's repeats are instances of their part, stacked with it:
    // a newer part covers a repeat as it would the part.
    let mut looped = layer(0.0, [0.0, 2.0], "d");
    looped.loop_end = Some(7.0);
    let layers = [looped, layer(0.0, [4.0, 5.0], "e")];
    assert_eq!(
        loop_format::audio_cover(&layers, |_| true),
        [
            (0, 0.0, vec![[0.0, 2.0]]),
            (0, 2.0, vec![[2.0, 4.0]]),
            (0, 4.0, vec![[5.0, 6.0]]),
            (0, 6.0, vec![[6.0, 7.0]]),
            (1, 0.0, vec![[4.0, 5.0]]),
        ]
    );
}

fn punch(host: &mut Host, looper: &Looper, range: Option<[f64; 2]>) -> bool {
    host.bool(looper, Command::SetPunch(range))
}
/// Strike `midi` from song beat `on` to `off` (120 bpm, from a start at 0).
fn strike(host: &mut Host, looper: &Looper, start: f64, midi: f64, on: f64, off: f64) {
    host.tick_to(looper, start + on / 2.0);
    host.press(looper, midi);
    host.tick_to(looper, start + off / 2.0);
    host.lift(looper, midi);
}

#[test]
fn a_punch_range_records_only_between_its_beats() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":36,"velocity":0.5}]}]}),
    );
    host.run(&looper, Command::SetLoop(false));
    assert!(punch(&mut host, &looper, Some([4.0, 8.0])));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Punch)),
        Response::Punch(Some([4.0, 8.0]))
    ));
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    let start = host.time;
    strike(&mut host, &looper, start, 60.0, 2.0, 3.0);
    // Held across punch-in: started outside, so not recorded.
    host.tick_to(&looper, start + 3.5 / 2.0);
    host.press(&looper, 61.0);
    strike(&mut host, &looper, start, 62.0, 5.0, 6.0);
    host.lift(&looper, 61.0);
    strike(&mut host, &looper, start, 64.0, 7.5, 9.0);
    strike(&mut host, &looper, start, 65.0, 9.0, 10.0);
    host.tick_to(&looper, start + 5.5);
    host.run(&looper, Command::Stop(String::new()));
    let notes: Vec<_> = host
        .notes(&looper, true)
        .into_iter()
        .filter(|n| n.track == 1)
        .collect();
    assert_eq!(
        notes.iter().map(|n| n.midi).collect::<Vec<_>>(),
        [62.0, 64.0]
    );
    let near = |a: f64, b: f64| (a - b).abs() < 0.03;
    assert!(near(notes[0].beat, 5.0) && near(notes[0].duration, 1.0));
    assert!(
        near(notes[1].beat, 7.5) && close(notes[1].beat + notes[1].duration, 8.0),
        "ends at the out point"
    );
    // Cleared, it records everywhere again.
    assert!(punch(&mut host, &looper, None));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Punch)),
        Response::Punch(None)
    ));
}

#[test]
fn a_punch_range_applies_to_every_cycle_pass() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(punch(&mut host, &looper, Some([1.0, 3.0])));
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    for pass in 0..3 {
        let base = pass as f64 * 4.0;
        strike(
            &mut host,
            &looper,
            0.0,
            60.0 + pass as f64,
            base + 0.25,
            base + 0.5,
        );
        strike(
            &mut host,
            &looper,
            0.0,
            70.0 + pass as f64,
            base + 2.0,
            base + 2.5,
        );
    }
    host.tick_to(&looper, 5.9);
    host.run(&looper, Command::Finish(String::new()));
    let captured: Vec<_> = host
        .notes(&looper, true)
        .into_iter()
        .filter(|note| note.track == 1)
        .map(|note| (note.midi, note.active))
        .collect();
    assert_eq!(
        captured,
        [(70.0, Some(false)), (71.0, Some(false)), (72.0, Some(true))]
    );
    assert_eq!(track_notes(&mut host, &looper, 1), [72.0]);
}

#[test]
fn an_audio_punch_keeps_the_part_between_its_beats() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    assert!(host.bool(&looper, Command::SetKind(0.0, TrackKind::Audio)));
    // A first take is never punched: it makes the song.
    assert!(punch(&mut host, &looper, Some([2.0, 4.0])));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 4.0);
    host.run(&looper, Command::Stop(String::new()));
    let first = host.document(&looper).layers[0].span.unwrap();
    assert!(first[0] == 0.0 && (first[1] - 8.0).abs() < 1e-6);
    host.run(&looper, Command::SetLoop(false));
    host.run(&looper, Command::Locate(0.0));
    host.run(&looper, Command::Record);
    let to = host.time + 3.0;
    host.tick_to(&looper, to);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.layers.len(), 2);
    assert_eq!(doc.layers[1].span, Some([2.0, 4.0]));
    assert_eq!(
        doc.layers[1].audio.as_ref().unwrap().at,
        0.0,
        "the take ran throughout"
    );
}

#[test]
fn a_punch_range_must_be_a_forward_span_of_song_beats() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    for bad in [
        [4.0, 4.0],
        [-1.0, 2.0],
        [3.0, 2.0],
        [f64::NAN, 2.0],
        [0.0, 5000.0],
    ] {
        assert!(!punch(&mut host, &looper, Some(bad)), "{bad:?}");
    }
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Punch)),
        Response::Punch(None)
    ));
}

#[test]
fn recording_from_a_stop_at_the_loop_end_starts_at_the_cycle_start() {
    for (stop, from) in [(1.95, 0.0), (1.5, 3.0)] {
        let looper = Looper::new(Config::default());
        let mut host = Host::new();
        host.load(
            &looper,
            serde_json::json!({"version":2,"length":12,"cycle":[4,8],"layers":[{"track":0,"notes":[{"beat":4,"duration":1,"midi":60,"velocity":0.5}]}]}),
        );
        host.run(&looper, Command::Play);
        host.tick_to(&looper, stop);
        host.run(&looper, Command::Stop(String::new()));
        host.run(&looper, Command::Record);
        let at = position(&mut host, &looper);
        assert!(
            close(at, 4.0 + from),
            "stopped at {stop} s: records from {at}"
        );
    }
}

fn targets(host: &mut Host, looper: &Looper, midi: Option<f64>, audio: Option<f64>) -> bool {
    host.bool(looper, Command::RecordTargets { midi, audio })
}
fn kinds_of(doc: &Document) -> Vec<(f64, bool)> {
    doc.layers
        .iter()
        .map(|l| (l.track, l.audio.is_some()))
        .collect()
}
fn audio_records(host: &Host) -> Vec<usize> {
    host.events
        .iter()
        .filter_map(|e| match e {
            Effect::AudioRecord { track, .. } => Some(*track),
            _ => None,
        })
        .collect()
}

#[test]
fn a_first_take_records_notes_and_audio_together_with_one_undo() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::WithAudio)),
        Response::OptionalNumber(Some(1.0))
    ));
    host.run(&looper, Command::Record);
    // Audio has no first note to wait for: both start at once.
    assert_eq!(audio_records(&host), [1]);
    host.tick_to(&looper, 0.5);
    host.press(&looper, 60.0);
    host.tick_to(&looper, 1.0);
    host.lift(&looper, 60.0);
    let Response::Regions(view) = host.run(&looper, Command::Regions) else {
        panic!("regions")
    };
    let live: Vec<_> = view
        .regions
        .iter()
        .filter(|r| r.live == Some(true))
        .map(|r| (r.track, r.audio.is_some()))
        .collect();
    assert_eq!(live, [(0, false), (1, true)], "a live region per target");
    host.tick_to(&looper, 8.03);
    host.press(&looper, 62.0);
    // Stop grace applies to both: a stop 60 ms past bar 5 is 4 bars.
    host.tick_to(&looper, 8.06);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.length, 16.0);
    assert_eq!(kinds_of(&doc), [(0.0, false), (1.0, true)]);
    assert_eq!(
        doc.layers[0].notes.len(),
        1,
        "the late note is clipped away"
    );
    assert!(close(doc.layers[0].notes[0].beat, 1.0));
    assert_eq!(doc.layers[1].span, Some([0.0, 16.0]));
    // One undo takes both back.
    host.run(&looper, Command::Undo);
    assert!(matches!(
        host.run(&looper, Command::Snapshot),
        Response::Document(None)
    ));
    host.run(&looper, Command::Redo);
}

#[test]
fn a_linear_overdub_records_notes_and_audio_together_with_one_undo() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    host.run(&looper, Command::SetLoop(false));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    host.events.clear();
    host.run(&looper, Command::Record);
    assert_eq!(audio_records(&host), [1]);
    let start = host.time;
    strike(&mut host, &looper, start, 64.0, 1.0, 2.0);
    host.tick_to(&looper, start + 2.5);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    assert_eq!(kinds_of(&doc), [(0.0, false), (0.0, false), (1.0, true)]);
    assert!(doc.layers.iter().all(|layer| layer.group.is_none()));
    let span = doc.layers[2].span.unwrap();
    assert!(span[0] == 0.0 && (span[1] - 5.0).abs() < 1e-6, "{span:?}");
    assert_eq!(doc.length, 8.0, "the tape extends the song");
    host.run(&looper, Command::Undo);
    assert_eq!(kinds_of(&host.document(&looper)), [(0.0, false)]);
}

#[test]
fn cycle_passes_merge_the_notes_and_keep_the_audio_as_takes_one_step_a_pass() {
    let looper = Looper::new(Config {
        midi_cycle_takes: false,
        ..audio_config()
    });
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    host.run(&looper, Command::Record);
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5); // pass 1
    strike(&mut host, &looper, 0.0, 67.0, 9.0, 9.5); // pass 3
    host.tick_to(&looper, 5.0);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    let notes: Vec<Vec<f64>> = doc
        .layers
        .iter()
        .filter(|l| l.audio.is_none())
        .map(|l| l.notes.iter().map(|n| n.midi).collect())
        .collect();
    assert_eq!(notes, [vec![60.0], vec![64.0, 67.0]], "MIDI passes merge");
    let Response::Takes(midi_takes) = host.run(&looper, Command::Takes(0.0)) else {
        panic!("takes")
    };
    assert!(midi_takes.is_empty());
    let Response::Takes(audio) = host.run(&looper, Command::Takes(1.0)) else {
        panic!("takes")
    };
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].takes.len(), 3, "audio passes stay takes");
    assert!(audio[0].takes[2].active);
    // Each pass is one undo step: its notes and its audio take together.
    let count = |host: &mut Host| {
        let doc = host.document(&looper);
        let notes = doc.layers.iter().map(|l| l.notes.len()).sum::<usize>();
        let audio = doc.layers.iter().filter(|l| l.audio.is_some()).count();
        (notes, audio)
    };
    assert_eq!(count(&mut host), (3, 3));
    host.run(&looper, Command::Undo);
    assert_eq!(count(&mut host), (2, 2));
    host.run(&looper, Command::Undo);
    assert_eq!(count(&mut host), (2, 1));
    let doc = host.document(&looper);
    assert!(
        doc.layers.iter().all(|l| l.group.is_none()),
        "a lone take is a plain part"
    );
    host.run(&looper, Command::Undo);
    assert_eq!(count(&mut host), (1, 0));
}

#[test]
fn midi_and_audio_cycle_recordings_keep_separate_take_groups() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    host.run(&looper, Command::Record);
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5);
    strike(&mut host, &looper, 0.0, 65.0, 5.0, 5.5);
    host.tick_to(&looper, 3.0);
    host.run(&looper, Command::Finish(String::new()));
    let group = |host: &mut Host, track: f64| {
        let Response::Takes(groups) = host.run(&looper, Command::Takes(track)) else {
            panic!("takes")
        };
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].takes.iter().filter(|t| t.active).count(), 1);
        (groups[0].group, groups[0].takes.len())
    };
    let (midi, midi_count) = group(&mut host, 0.0);
    let (audio, audio_count) = group(&mut host, 1.0);
    assert_ne!(midi, audio);
    assert_eq!((midi_count, audio_count), (2, 2));
}

#[test]
fn record_targets_are_checked_and_arm_returns_to_one_target() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(!targets(&mut host, &looper, None, None));
    assert!(
        !targets(&mut host, &looper, Some(1.0), None),
        "MIDI into an audio track"
    );
    assert!(
        !targets(&mut host, &looper, Some(0.0), Some(0.0)),
        "audio into a MIDI track"
    );
    assert!(!targets(&mut host, &looper, Some(0.0), Some(5.0)));
    assert!(targets(&mut host, &looper, None, Some(1.0)));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::Armed)),
        Response::Number(1.0)
    ));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    host.run(&looper, Command::Record);
    assert!(
        !targets(&mut host, &looper, Some(0.0), None),
        "not while recording"
    );
    host.run(&looper, Command::Stop(String::new()));
    host.run(&looper, Command::Arm(0.0));
    assert!(matches!(
        host.run(&looper, Command::Query(Query::WithAudio)),
        Response::OptionalNumber(None)
    ));
    // A host without audio records no audio, so it takes no audio target.
    let web = Looper::new(Config::default());
    assert!(host.bool(&web, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(!targets(&mut host, &web, Some(0.0), Some(1.0)));
}

#[test]
fn arming_one_track_mid_take_ends_the_two_target_pass() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
    host.run(&looper, Command::Record);
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5);
    host.events.clear();
    host.run(&looper, Command::Arm(0.0));
    // Both layers committed; recording carries on into track 0 alone.
    assert!(host
        .events
        .iter()
        .any(|e| matches!(e, Effect::AudioStop { .. })));
    assert!(audio_records(&host).is_empty());
    let doc = host.document(&looper);
    assert_eq!(kinds_of(&doc), [(0.0, false), (0.0, false), (1.0, true)]);
    host.run(&looper, Command::Stop(String::new()));
}

/// Two whole cycle passes of an audio take on track 1 over the one-bar
/// (2 s) song, stopped `past` seconds after the second wrap.
fn audio_cycle_stopped_after_wrap(past: f64) -> (Host, Looper) {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 4.0 + past);
    host.run(&looper, Command::Stop(String::new()));
    (host, looper)
}
fn takes_of(host: &mut Host, looper: &Looper, track: f64) -> Vec<(f64, bool)> {
    let Response::Takes(groups) = host.run(looper, Command::Takes(track)) else {
        panic!("takes")
    };
    groups
        .iter()
        .flat_map(|g| g.takes.iter().map(|t| (g.group, t.active)))
        .collect()
}

#[test]
fn an_audio_cycle_stopped_just_after_the_wrap_keeps_the_last_whole_take() {
    // 0.13 s is 0.26 beats past the wrap, inside the 0.3-beat window.
    let (mut host, looper) = audio_cycle_stopped_after_wrap(0.13);
    let takes = takes_of(&mut host, &looper, 1.0);
    assert_eq!(takes.len(), 2, "no sliver take: {takes:?}");
    assert!(
        !takes[0].1 && takes[1].1,
        "the second pass plays: {takes:?}"
    );
    let doc = host.document(&looper);
    let spans: Vec<_> = doc
        .layers
        .iter()
        .filter(|l| l.audio.is_some())
        .map(|l| l.span.unwrap())
        .collect();
    assert_eq!(spans, [[0.0, 4.0], [0.0, 4.0]], "two whole passes");
    // One undo removes the recording.
    host.run(&looper, Command::Undo);
    assert!(host
        .document(&looper)
        .layers
        .iter()
        .all(|l| l.audio.is_none()));
}

#[test]
fn an_audio_cycle_stopped_past_the_grace_window_keeps_the_new_take() {
    // 0.2 s is 0.4 beats past the wrap: the singer meant a third pass.
    let (mut host, looper) = audio_cycle_stopped_after_wrap(0.2);
    let takes = takes_of(&mut host, &looper, 1.0);
    assert_eq!(takes.len(), 3, "{takes:?}");
    assert!(takes[2].1, "the newest pass plays: {takes:?}");
}

#[test]
fn a_single_audio_pass_stopped_after_one_wrap_is_one_plain_part() {
    // The first pass is whole; the sliver after the wrap is dropped, so
    // there is no take group, just the one part.
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 2.1);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    let audio: Vec<_> = doc.layers.iter().filter(|l| l.audio.is_some()).collect();
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].span, Some([0.0, 4.0]));
    assert!(audio[0].group.is_none() && audio[0].active.is_none());
}

#[test]
fn midi_cycle_takes_stopped_just_after_the_wrap_keep_the_last_whole_take() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    // A note in pass 1, one in pass 2, and a stray note on the downbeat
    // as the player stops, 0.05 beats into pass 3.
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5);
    strike(&mut host, &looper, 0.0, 65.0, 5.0, 5.5);
    strike(&mut host, &looper, 0.0, 66.0, 8.05, 8.2);
    host.tick_to(&looper, 4.12);
    host.run(&looper, Command::Finish(String::new()));
    let takes = takes_of(&mut host, &looper, 1.0);
    assert_eq!(takes.len(), 2, "{takes:?}");
    assert!(takes[1].1, "the second pass plays");
    assert_eq!(track_notes(&mut host, &looper, 1), [65.0]);
}

#[test]
fn merged_midi_passes_keep_a_note_struck_just_after_the_wrap() {
    // Merging replaces nothing, so a downbeat note is the player's.
    let looper = Looper::new(Config {
        midi_cycle_takes: false,
        ..Config::default()
    });
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5);
    strike(&mut host, &looper, 0.0, 66.0, 4.05, 4.2);
    host.tick_to(&looper, 2.12);
    host.run(&looper, Command::Finish(String::new()));
    assert_eq!(track_notes(&mut host, &looper, 1), [64.0, 66.0]);
}

#[test]
fn a_note_played_just_before_the_wrap_and_handled_after_it_joins_the_take_it_sounds_in() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    one_bar_song(&mut host, &looper);
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    // A note in pass 1, then one played at 1.98 s (beat 3.96 of pass 1)
    // and handled at 2.01 s, after the wrap.
    strike(&mut host, &looper, 0.0, 64.0, 1.0, 1.5);
    host.tick_to(&looper, 2.01);
    host.run(&looper, capture(true, 66.0, Some(1.98)));
    host.tick_to(&looper, 2.1);
    host.run(&looper, capture(false, 66.0, Some(2.08)));
    strike(&mut host, &looper, 0.0, 65.0, 5.0, 5.5); // pass 2
    host.tick_to(&looper, 3.0);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    let takes: Vec<Vec<(f64, f64, f64)>> = doc
        .layers
        .iter()
        .filter(|l| l.track == 1.0)
        .map(|l| {
            l.notes
                .iter()
                .map(|n| (n.midi, n.beat, n.duration))
                .collect()
        })
        .collect();
    // It sounds to beat 4.16, mostly after the wrap: it is pass 2's downbeat.
    assert_eq!(takes.len(), 2, "{takes:?}");
    assert_eq!(takes[0].iter().map(|n| n.0).collect::<Vec<_>>(), [64.0]);
    assert_eq!(takes[1].iter().map(|n| n.0).collect::<Vec<_>>(), [66.0, 65.0]);
    let (_, beat, duration) = takes[1][0];
    assert!(close(beat, 0.0) && close(duration, 0.16), "{takes:?}");
}

#[test]
fn an_audio_record_target_always_counts_in_at_least_a_bar() {
    let audio = Config {
        audio: true,
        lookahead: 0.1,
        ..Config::default()
    };
    let starts = |config: Config, kind: TrackKind, count_in: f64, two: bool| {
        let looper = Looper::new(config);
        let mut host = Host::new();
        host.count_in = count_in;
        assert!(host.bool(&looper, Command::SetKind(1.0, TrackKind::Audio)));
        if two {
            assert!(targets(&mut host, &looper, Some(0.0), Some(1.0)));
        } else {
            host.run(
                &looper,
                Command::Arm(if kind.is_audio() { 1.0 } else { 0.0 }),
            );
        }
        host.run(&looper, Command::Record);
        let counting = host.bool(&looper, Command::Query(Query::CountIn));
        let audio_beat = host.events.iter().find_map(|e| match e {
            Effect::AudioRecord { beat, .. } => Some(*beat),
            _ => None,
        });
        (counting, audio_beat)
    };
    // Count-in off: an audio take still counts in one bar (4 beats), its
    // file starting with the count-in.
    let (counting, beat) = starts(audio.clone(), TrackKind::Audio, 0.0, false);
    assert!(counting);
    assert!(beat.is_some_and(|b| b <= -4.0 + 1e-9), "{beat:?}");
    // Singing while playing counts in too.
    assert!(starts(audio.clone(), TrackKind::Audio, 0.0, true).0);
    // The setting raises it: two bars.
    let (_, beat) = starts(audio.clone(), TrackKind::Audio, 2.0, false);
    assert!(beat.is_some_and(|b| b <= -8.0 + 1e-9), "{beat:?}");
    // A MIDI record target keeps the setting: off waits for the first note.
    assert!(!starts(audio.clone(), TrackKind::Midi, 0.0, false).0);
    // A host without audio has no floor.
    let (counting, beat) = starts(Config::default(), TrackKind::Audio, 0.0, false);
    assert!(!counting && beat.is_none());
}

/// The recovery copy of a running pass is what Stop would keep at that
/// moment, and taking it changes nothing the player hears, keeps or undoes.
#[test]
fn a_copy_of_a_running_pass_is_what_stop_keeps_and_leaves_the_pass_alone() {
    let song = serde_json::json!({
        "version": 2, "length": 8, "layers": [{
            "track": 0, "span": [0, 8],
            "notes": [{"beat": 1, "duration": 0.5, "midi": 48, "velocity": 0.5}]
        }], "cycle": [0, 4]
    });
    for case in ["first take", "cycle", "tape", "with audio"] {
        let perform = |copies: bool| {
            let looper = Looper::new(audio_config());
            let mut host = Host::new();
            let audio = case == "with audio";
            if case != "first take" {
                host.load(&looper, song.clone());
                host.run(&looper, Command::Arm(1.0));
            }
            if case == "tape" {
                host.run(&looper, Command::SetLoop(false));
            }
            if audio {
                host.run(&looper, Command::ClearTrack(0.0));
                assert!(host.bool(&looper, Command::SetKind(0.0, TrackKind::Audio)));
                assert!(targets(&mut host, &looper, Some(1.0), Some(0.0)));
            }
            host.run(&looper, Command::Record);
            assert!(looper.pass_document(host.tempo, 4.0).is_none());
            host.events.clear();
            // Through a wrap of the cycle, ending with a key still down.
            for (i, midi) in [60.0, 64.0, 67.0, 71.0, 72.0].into_iter().enumerate() {
                let at = 0.6 * i as f64;
                host.tick_to(&looper, at + 0.2);
                host.press(&looper, midi);
                if copies {
                    assert!(looper.pass_document(host.tempo, 4.0).is_some(), "{case}");
                }
                host.tick_to(&looper, at + 0.5);
                if i < 4 {
                    host.lift(&looper, midi);
                }
            }
            let copy = looper.pass_document(host.tempo, 4.0).unwrap();
            let heard = format!("{:?}", host.events);
            host.run(&looper, Command::Stop(String::new()));
            assert!(looper.pass_document(host.tempo, 4.0).is_none());
            let kept = host.document(&looper);
            host.run(&looper, Command::Undo);
            let Response::Document(undone) = host.run(&looper, Command::Snapshot) else {
                panic!("document")
            };
            (copy, kept, format!("{undone:?}"), heard)
        };
        let (copy, kept, undone, heard) = perform(true);
        // The take being written is left to the audio recovery.
        let midi = |doc: &Document| -> Vec<_> {
            let notes = doc.layers.iter().filter(|layer| layer.audio.is_none());
            notes.map(|l| (l.track, l.notes.clone(), l.span, l.active)).collect()
        };
        assert_eq!(midi(&copy), midi(&kept), "{case}");
        assert_eq!(copy.layers.len() < kept.layers.len(), case == "with audio");
        assert_eq!((copy.length, copy.cycle), (kept.length, kept.cycle), "{case}");
        let (_, plain, plain_undone, plain_heard) = perform(false);
        assert_eq!(format!("{kept:?}"), format!("{plain:?}"), "{case}");
        assert_eq!(undone, plain_undone, "{case}");
        assert_eq!(heard, plain_heard, "{case}");
    }
}
