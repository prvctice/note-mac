//! The bass recorded beside the chords: its track, its takes and its undo.
use super::super::recording_tests::{capture, close, Host};
use super::*;

const BASS: &str = "note-bass";
/// The desktop's songs: up to six tracks, each its own instrument.
fn song(tracks: usize) -> (Looper, Host) {
    let looper = Looper::new(Config { variable_tracks: true, tracks: 6, lookahead: 0.1, ..Config::default() });
    let mut host = Host::new();
    for _ in 1..tracks {
        assert!(host.bool(&looper, Command::AddTrack));
    }
    host.events.clear();
    (looper, host)
}
impl Host {
    fn bass(&mut self, looper: &Looper, note: Option<u8>) {
        looper.capture_bass(note.map(|m| (m, 0.7)), self.time, self.tempo, BASS);
    }
    /// A chord and its bass from now to `to` seconds (two beats a second),
    /// the bass on each beat.
    fn play(&mut self, looper: &Looper, midi: f64, bass: u8, to: f64) {
        self.press(looper, midi);
        self.bass(looper, Some(bass));
        while self.time + 0.5 < to - 1e-9 {
            self.tick_to(looper, self.time + 0.5);
            self.bass(looper, Some(bass));
        }
        self.tick_to(looper, to);
        self.lift(looper, midi);
        self.bass(looper, None);
    }
    fn track(&mut self, looper: &Looper, track: f64) -> Vec<Layer> {
        self.document(looper).layers.into_iter().filter(|l| l.track == track).collect()
    }
    /// How many parts the song has.
    fn parts(&mut self, looper: &Looper) -> usize {
        match self.run(looper, Command::Snapshot) {
            Response::Document(doc) => doc.map_or(0, |d| d.layers.len()),
            other => panic!("{other:?}"),
        }
    }
    fn in_use(&mut self, looper: &Looper) -> f64 {
        match self.run(looper, Command::Query(Query::TracksInUse)) {
            Response::Number(n) => n,
            other => panic!("{other:?}"),
        }
    }
    fn said(&self) -> Vec<String> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Effect::Publish(p) if !p.message.is_empty() => Some(p.message.clone()),
                _ => None,
            })
            .collect()
    }
}
fn beats(layer: &Layer) -> Vec<(f64, f64, f64)> {
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    layer.notes.iter().map(|n| (n.midi, round(n.beat), round(n.duration))).collect()
}

#[test]
fn a_first_take_puts_the_bass_on_a_new_track_and_one_undo_takes_both() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    host.play(&looper, 65.0, 29, 4.0);
    host.run(&looper, Command::Record);
    let doc = host.document(&looper);
    assert_eq!((doc.length, doc.layers.len(), host.in_use(&looper)), (8.0, 2, 2.0));
    assert_eq!(doc.instruments[1], Some(InstrumentId::from(BASS)));
    assert_eq!(doc.layers[0].track, 0.0);
    assert_eq!(
        beats(&doc.layers[1]),
        (0..8).map(|b| (if b < 4 { 36.0 } else { 29.0 }, f64::from(b), 1.0)).collect::<Vec<_>>()
    );
    assert!(host.said().is_empty());
    host.run(&looper, Command::Undo);
    assert_eq!(host.parts(&looper), 0);
    assert_eq!(host.in_use(&looper), 1.0);
    assert!(!host.bool(&looper, Command::Query(Query::CanUndo)));
    host.run(&looper, Command::Redo);
    let doc = host.document(&looper);
    assert_eq!((doc.layers.len(), host.in_use(&looper)), (2, 2.0));
    assert_eq!(doc.instruments[1], Some(InstrumentId::from(BASS)));
}
#[test]
fn an_empty_track_already_on_the_bass_is_used_and_one_with_parts_is_not() {
    let (looper, mut host) = song(4);
    host.run(&looper, Command::SetInstrument(2.0, Some(InstrumentId::from(BASS))));
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    host.run(&looper, Command::Record);
    assert_eq!((host.track(&looper, 2.0).len(), host.in_use(&looper)), (1, 4.0));
    // The next recording finds that track full: a new one.
    host.run(&looper, Command::Record);
    host.play(&looper, 62.0, 38, host.time + 1.0);
    host.run(&looper, Command::Record);
    assert_eq!((host.track(&looper, 2.0).len(), host.track(&looper, 4.0).len(), host.in_use(&looper)), (1, 1, 5.0));
}
#[test]
fn laps_become_takes_on_both_tracks_with_the_last_one_playing() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::SetLength(8.0));
    host.run(&looper, Command::Record);
    let start = host.time;
    for (lap, bass) in [36u8, 33, 31].into_iter().enumerate() {
        let from = start + lap as f64 * 4.0;
        host.tick_to(&looper, from + 0.01);
        host.play(&looper, 60.0, bass, from + 3.9);
        if lap < 2 {
            // Silent until the recording ends, so it never plays under the
            // bass being played.
            host.tick_to(&looper, from + 4.05);
            assert!(looper.played_notes(1).is_empty());
        }
    }
    host.run(&looper, Command::Stop(String::new()));
    let (chords, bass) = (host.track(&looper, 0.0), host.track(&looper, 1.0));
    assert_eq!((chords.len(), bass.len(), host.in_use(&looper)), (3, 3, 2.0));
    for (chord, bass) in chords.iter().zip(&bass) {
        assert_eq!((chord.take, chord.active), (bass.take, bass.active));
    }
    assert_eq!(bass[2].active, Some(true));
    assert!(looper.played_notes(1).iter().all(|n| n.0 < 8.0) && !looper.played_notes(1).is_empty());
    assert!(bass.iter().zip([36.0, 33.0, 31.0]).all(|(l, midi)| l.notes.iter().all(|n| n.midi == midi)));
    host.run(&looper, Command::Undo);
    assert_eq!((host.parts(&looper), host.in_use(&looper)), (0, 1.0));
}
#[test]
fn a_note_held_round_the_loop_ends_there_and_starts_again() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::SetLength(8.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 3.0);
    host.press(&looper, 60.0);
    host.bass(&looper, Some(36));
    host.tick_to(&looper, 4.5);
    host.lift(&looper, 60.0);
    host.bass(&looper, None);
    host.press(&looper, 62.0);
    host.bass(&looper, Some(38));
    host.tick_to(&looper, 5.0);
    host.lift(&looper, 62.0);
    host.bass(&looper, None);
    host.run(&looper, Command::Stop(String::new()));
    let bass = host.track(&looper, 1.0);
    assert_eq!(beats(&bass[0]), [(36.0, 6.0, 2.0)]);
    assert_eq!(beats(&bass[1]), [(36.0, 0.0, 1.0), (38.0, 1.0, 1.0)]);
}
#[test]
fn a_lap_that_keeps_no_chords_keeps_no_bass() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::SetLength(8.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 0.5);
    host.press(&looper, 60.0);
    host.bass(&looper, Some(36));
    // Held on through the next lap, where nothing new is struck.
    host.tick_to(&looper, 6.0);
    host.bass(&looper, Some(43));
    host.tick_to(&looper, 7.0);
    host.run(&looper, Command::Stop(String::new()));
    let (chords, bass) = (host.track(&looper, 0.0), host.track(&looper, 1.0));
    assert_eq!((chords.len(), bass.len()), (1, 1));
    assert_eq!(beats(&bass[0]), [(36.0, 1.0, 7.0)]);
}
#[test]
fn six_tracks_in_use_leave_the_bass_out_and_say_so_once() {
    let (looper, mut host) = song(6);
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    host.run(&looper, Command::Stop(String::new()));
    let doc = host.document(&looper);
    assert_eq!((doc.layers.len(), doc.layers[0].track, host.in_use(&looper)), (1, 0.0, 6.0));
    assert_eq!(host.said(), [NO_TRACK]);
    // A track already set to it still takes it.
    host.events.clear();
    host.run(&looper, Command::SetInstrument(5.0, Some(InstrumentId::from(BASS))));
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, host.time + 2.0);
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.track(&looper, 5.0).len(), 1);
    assert!(host.said().is_empty());
}
#[test]
fn a_root_struck_just_before_a_late_chord_is_not_recorded() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::Record);
    host.press(&looper, 60.0);
    host.bass(&looper, Some(36));
    host.tick_to(&looper, 2.0);
    host.bass(&looper, Some(36));
    host.tick_to(&looper, 2.04);
    host.lift(&looper, 60.0);
    host.press(&looper, 65.0);
    host.bass(&looper, Some(29));
    // The next late one lets the old chord go first.
    host.tick_to(&looper, 4.0);
    host.bass(&looper, Some(29));
    host.tick_to(&looper, 4.04);
    host.lift(&looper, 65.0);
    host.bass(&looper, None);
    host.press(&looper, 67.0);
    host.bass(&looper, Some(31));
    host.tick_to(&looper, 6.0);
    host.run(&looper, Command::Record);
    assert_eq!(
        beats(&host.track(&looper, 1.0)[0]),
        [(36.0, 0.0, 4.0), (29.0, 4.0, 4.0), (31.0, 8.0, 4.0)]
    );
}
#[test]
fn a_count_in_and_a_punch_range_keep_only_what_is_inside_them() {
    let (looper, mut host) = song(1);
    host.count_in = 1.0;
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 1.0);
    host.press(&looper, 60.0);
    host.bass(&looper, Some(36));
    host.tick_to(&looper, 1.5);
    host.bass(&looper, Some(43));
    let (beat, cycle) = looper.bass_clock(host.time, host.tempo);
    assert!(beat.unwrap() < 0.0 && cycle.is_none());
    host.tick_to(&looper, 4.0);
    host.bass(&looper, None);
    host.lift(&looper, 60.0);
    host.run(&looper, Command::Stop(String::new()));
    let bass = host.track(&looper, 1.0);
    assert_eq!(bass[0].notes.len(), 1);
    assert!(close(bass[0].notes[0].beat, 0.0) && bass[0].notes[0].midi == 43.0);

    let (looper, mut host) = song(1);
    host.run(&looper, Command::SetLength(8.0));
    assert!(host.bool(&looper, Command::SetPunch(Some([2.0, 4.0]))));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 1.0);
    host.play(&looper, 60.0, 36, 3.0);
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(beats(&host.track(&looper, 1.0)[0]), [(36.0, 2.0, 1.0), (36.0, 3.0, 1.0)]);
}
#[test]
fn a_recovery_copy_of_a_running_pass_has_the_bass_too() {
    let (looper, mut host) = song(1);
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    let copy = looper.pass_document(120.0, 4.0).unwrap();
    assert_eq!((copy.layers.len(), copy.layers[1].track), (2, 1.0));
    // The pass runs on as it was.
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.document(&looper).layers.len(), 2);
}
#[test]
fn a_recording_that_moves_on_mid_take_and_one_taken_back_keep_nothing_astray() {
    let (looper, mut host) = song(2);
    host.run(&looper, Command::SetLength(8.0));
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 1.0);
    host.run(&looper, Command::Undo);
    assert_eq!(host.parts(&looper), 0);
    // Not recording, nothing is taken.
    host.run(&looper, Command::Play);
    host.bass(&looper, Some(36));
    host.run(&looper, capture(true, 60.0, None));
    host.tick_to(&looper, host.time + 1.0);
    host.run(&looper, Command::Stop(String::new()));
    assert_eq!(host.parts(&looper), 0);
    assert_eq!(host.in_use(&looper), 2.0);
}
#[test]
fn undo_while_it_records_takes_the_chords_and_the_bass_and_redo_returns_both() {
    let (looper, mut host) = song(1);
    // A knob turned as it records comes off with the take, not before it.
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    looper.capture_move(host.time, host.tempo, 0, "note-organ", "k1", 0.5, 0.9);
    host.tick_to(&looper, 2.5);
    host.run(&looper, Command::Undo);
    assert_eq!((host.parts(&looper), host.in_use(&looper)), (0, 1.0));
    assert!(!host.bool(&looper, Command::Query(Query::CanUndo)));
    host.run(&looper, Command::Redo);
    let doc = host.document(&looper);
    assert_eq!((doc.layers.len(), host.in_use(&looper)), (2, 2.0));
    assert_eq!(doc.instruments[1], Some(InstrumentId::from(BASS)));
    // The same over a part already there, and round the loop.
    host.run(&looper, Command::Record);
    let start = host.time;
    host.play(&looper, 62.0, 38, start + 1.0);
    host.tick_to(&looper, start + 5.0);
    host.play(&looper, 64.0, 40, start + 6.0);
    host.run(&looper, Command::Undo);
    assert_eq!((host.document(&looper).layers, host.in_use(&looper)), (doc.layers, 2.0));
    host.run(&looper, Command::Undo);
    assert_eq!((host.parts(&looper), host.in_use(&looper)), (0, 1.0));
}
#[test]
fn an_undo_never_says_again_that_the_bass_was_left_out() {
    let (looper, mut host) = song(6);
    host.run(&looper, Command::Record);
    host.play(&looper, 60.0, 36, 2.0);
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, host.time + 1.0);
    host.run(&looper, Command::Stop(String::new()));
    assert!(host.said().iter().all(|s| s != NO_TRACK), "{:?}", host.said());
    // Said once for a take that was kept, whatever is undone after.
    host.events.clear();
    host.run(&looper, Command::Record);
    host.play(&looper, 62.0, 36, host.time + 2.0);
    host.run(&looper, Command::Stop("Stopped.".into()));
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Play);
    host.tick_to(&looper, host.time + 1.0);
    host.run(&looper, Command::Stop(String::new()));
    let times = host.said().iter().filter(|s| *s == NO_TRACK).count();
    assert_eq!(times, 1, "{:?}", host.said());
}
