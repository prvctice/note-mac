//! The song's time signature: bar lines, the click, the drums' bars and what
//! stays put when it changes.
use super::recording_tests::audio_config;
use super::track_count_tests::{read, Host};
use super::*;
use crate::drum_machine::DrumEdit;
use crate::signature::TimeSignature;
use serde_json::json;

fn desktop() -> Looper {
    Looper::new(Config { variable_tracks: true, ..audio_config() })
}
fn drum(host: &mut Host, looper: &Looper, edit: DrumEdit) {
    host.run(looper, Command::Drum { edit, gesture: None });
}
fn machine(host: &mut Host, looper: &Looper) -> Box<crate::drum_machine::DrumMachine> {
    host.document(looper).unwrap().drums.unwrap()
}
fn song() -> serde_json::Value {
    json!({"version": 3, "length": 16, "kinds": ["midi"], "muted": [false], "soloed": [false],
        "quantize": [0], "instruments": [null], "tracks": 1,
        "layers": [{"track": 0, "span": [0, 16], "notes": [{"id": 1, "beat": 5, "midi": 60, "duration": 1, "velocity": 0.5}]}]})
}

#[test]
fn a_new_time_signature_moves_nothing_and_is_one_undo_step() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&song()), String::new()));
    let before = host.document(&looper).unwrap();
    assert!(host.ok(&looper, Command::Meter(TimeSignature::SevenEight)));
    let after = host.document(&looper).unwrap();
    assert_eq!(looper.meter(), Some(TimeSignature::SevenEight));
    assert_eq!((after.length, after.version), (16.0, crate::loop_format::EDITING_VERSION));
    assert_eq!(after.layers, before.layers);
    // It is saved, read back and undone.
    let saved = serde_json::to_value(&after).unwrap();
    assert_eq!(saved["meter"], "7/8");
    assert_eq!(read(&saved).meter, Some(TimeSignature::SevenEight));
    host.run(&looper, Command::Undo);
    let undone = host.document(&looper).unwrap();
    assert_eq!((undone.meter, undone.version), (None, before.version));
    // 4/4 is what a song says nothing about.
    host.run(&looper, Command::Redo);
    assert!(host.ok(&looper, Command::Meter(TimeSignature::FourFour)));
    assert!(serde_json::to_value(host.document(&looper).unwrap()).unwrap().get("meter").is_none());
}

#[test]
fn the_drums_keep_their_bar_of_four_four() {
    let looper = desktop();
    let mut host = Host::new();
    for (voice, step) in [(0, 0), (0, 13), (2, 8), (0, 16), (0, 30)] {
        if step >= 16 {
            drum(&mut host, &looper, DrumEdit::SetPattern { pattern: 0, change: serde_json::from_value(json!({"length": 32})).unwrap() });
        }
        drum(&mut host, &looper, DrumEdit::Toggle { pattern: 0, voice, step });
    }
    let original = machine(&mut host, &looper);
    let hits = |host: &mut Host, voice: usize| {
        let m = machine(host, &looper);
        (m.pattern(0).length, m.pattern(0).lanes[voice].steps.iter().map(|s| s.at).collect::<Vec<_>>())
    };
    assert!(host.ok(&looper, Command::Meter(TimeSignature::ThreeFour)));
    // Two bars of twelve: step 13 (and 30) wait; bar two starts at step 12.
    assert_eq!(hits(&mut host, 0), (24, vec![0, 12]));
    assert!(host.ok(&looper, Command::Meter(TimeSignature::SevenFour)));
    assert_eq!(hits(&mut host, 0), (56, vec![0, 13, 28, 42]));
    assert!(host.ok(&looper, Command::Meter(TimeSignature::FourFour)));
    assert_eq!(machine(&mut host, &looper), original);
    // Saved in 3/4 and opened again, it still comes back whole.
    assert!(host.ok(&looper, Command::Meter(TimeSignature::ThreeFour)));
    let saved = serde_json::to_value(host.document(&looper).unwrap()).unwrap();
    let mut host = Host::new();
    let looper = desktop();
    host.run(&looper, Command::Load(read(&saved), String::new()));
    assert!(host.ok(&looper, Command::Meter(TimeSignature::FourFour)));
    assert_eq!(machine(&mut host, &looper).patterns, original.patterns);
}

#[test]
fn a_first_take_rounds_to_the_songs_bars() {
    use crate::loop_format::bar_length;
    assert_eq!(bar_length(6.9, TimeSignature::SevenEight.bar()), 7.0);
    assert_eq!(bar_length(7.2, TimeSignature::SevenEight.bar()), 10.5);
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&song()), String::new()));
    assert!(host.ok(&looper, Command::Meter(TimeSignature::SixEight)));
    assert!(host.ok(&looper, Command::SetCycle(Some(0.0), Some(7.0))));
    assert_eq!(host.document(&looper).unwrap().cycle, Some([0.0, 6.0]));
}
