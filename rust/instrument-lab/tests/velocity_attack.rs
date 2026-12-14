//! A lower velocity gives a softer front of the note, not only a quieter
//! one (the owner on his export `runaway05`: "there's no way to fix the
//! attack on some of these ... if I want to edit that note later in
//! post"). Each instrument the pass changed, through the app's engine path
//! and `note_instrument_lab::attack` (one measure for all: the first 30
//! ms's spectral centroid, the 10-90 % rise, the front over the sustain),
//! from velocity 1 down to 0.1: never brighter, never quicker, as the
//! velocity falls. Plus the Analog synth's first note at the owner's
//! settings in `runaway05`, the one he heard as hard.
use note_instrument_lab::attack::{note, Attack, COMPUTER_KEYS};
use note_instrument_lab::Definition;

fn suite(id: &str) -> Definition {
    Definition::Json(note_instrument::suite(id).unwrap().to_owned())
}
/// The front at velocities 1.0, 0.9, ... 0.1 (`key`, `macros`).
fn sweep(id: &str, key: f64, macros: &[(&str, f64)]) -> Vec<(f64, Attack)> {
    let d = suite(id);
    (0..10)
        .map(|i| {
            let v = 1.0 - 0.1 * f64::from(i);
            (v, note(&d, key, v, macros).unwrap())
        })
        .collect()
}
/// Each step down in velocity: the first 30 ms no brighter (2 % slack)
/// and, with `each_rise`, the rise no quicker (0.3 ms slack); and from 1.0
/// to 0.1 the front at least `darker` octaves duller and `slower` ms
/// slower. Returns the sweep.
fn softens(
    id: &str,
    key: f64,
    macros: &[(&str, f64)],
    darker: f64,
    slower: f64,
    each_rise: bool,
) -> Vec<(f64, Attack)> {
    let s = sweep(id, key, macros);
    for w in s.windows(2) {
        let ((v0, a), (v1, b)) = (w[0], w[1]);
        assert!(
            b.bright_hz <= a.bright_hz * 1.02,
            "{id} {key}: brighter at {v1:.1} ({:.0} Hz) than at {v0:.1} ({:.0} Hz)",
            b.bright_hz,
            a.bright_hz
        );
        assert!(
            !each_rise || b.rise_ms >= a.rise_ms - 0.3,
            "{id} {key}: quicker at {v1:.1} ({:.1} ms) than at {v0:.1} ({:.1} ms)",
            b.rise_ms,
            a.rise_ms
        );
    }
    let (hard, soft) = (s[0].1, s[9].1);
    let octaves = (hard.bright_hz / soft.bright_hz).log2();
    assert!(
        octaves >= darker,
        "{id} {key}: 0.1 only {octaves:.2} octaves duller than 1.0"
    );
    assert!(
        soft.rise_ms - hard.rise_ms >= slower,
        "{id} {key}: rise {:.1} ms at 1.0, {:.1} at 0.1",
        hard.rise_ms,
        soft.rise_ms
    );
    s
}

/// The owner's Analog synth track in `runaway05`.
const HIS_SYNTH: [(&str, f64); 5] = [
    ("pad_x", 0.226_678_318_733_153_64),
    ("pad_y", 0.097_201_643_318_965_52),
    ("k1", 0.665),
    ("k2", 0.295),
    ("k3", 0.84),
];

/// The Analog synth: the filter envelope's depth and both envelopes'
/// attacks follow velocity (docs/instruments/analog-synth.md, "Velocity
/// and the front of the note"), at rest and at his settings.
#[test]
fn the_analog_synth_softens_its_front_with_velocity() {
    softens("note-synth", 60.0, &[], 1.0, 8.0, true);
    softens("note-synth", 36.0, &[], 1.0, 8.0, true);
    softens("note-synth", 52.0, &HIS_SYNTH, 0.8, 8.0, true);
}

/// The Organ: a tonewheel organ has no velocity, so from the computer
/// keys' 0.7 up nothing moves (the same front at 0.7, 0.8, 0.9 and 1.0)
/// and its level never follows velocity; below, a slower press (the bars
/// coming in from the 16' up, the click rounded, the percussion lighter)
/// gives a duller, slower front (docs/instruments/organ.md, "Velocity").
/// Its rise is read only end to end: the nine bars' phases make it
/// uneven step by step.
#[test]
fn the_organ_softens_its_front_below_the_computer_keys() {
    let s = softens("note-organ", 60.0, &[], 0.15, 2.0, false);
    let rest = s[3].1;
    for (v, a) in &s {
        if *v >= 0.69 {
            assert_eq!(*a, rest, "the organ at {v:.1} differs from 0.7");
        }
        assert!(
            (a.level_db - rest.level_db).abs() < 0.2,
            "the organ's level follows velocity: {:.2} dB at {v:.1}",
            a.level_db - rest.level_db
        );
    }
}

/// His first note of `runaway05` (E3 at the computer keys' velocity, his
/// pluck-side settings): before this pass its front stood 8.5 dB over the
/// note with a 2.6 ms rise; now under 7 dB with a rise over 4 ms, the
/// level of the note within half a dB of what it was (-23.6 dB).
#[test]
fn his_first_synth_note_is_not_hard() {
    let a = note(&suite("note-synth"), 52.0, COMPUTER_KEYS, &HIS_SYNTH).unwrap();
    assert!(a.onset_db < 7.0, "front {:.1} dB over the note", a.onset_db);
    assert!(a.rise_ms > 4.0, "rise {:.1} ms", a.rise_ms);
    assert!((a.level_db + 23.6).abs() < 0.5, "level {:.1} dB", a.level_db);
}

/// A note recorded from the computer keys (89 of 127) and then edited down
/// in the timeline to 32 (the note menu's Velocity…, or Option-drag) plays
/// with a softer front through the app's engine path, not only in the
/// editor: a slower rise and a front that stands less far out of the note.
/// The Analog synth at rest and at his `runaway05` settings.
#[test]
fn a_note_edited_down_in_the_timeline_plays_with_a_softer_front() {
    let synth = suite("note-synth");
    for (key, macros) in [(60.0, &[][..]), (52.0, &HIS_SYNTH[..])] {
        let keys = note(&synth, key, 89.0 / 127.0, macros).unwrap();
        let edited = note(&synth, key, 32.0 / 127.0, macros).unwrap();
        println!(
            "synth {key}: 89 rise {:.1} ms front {:.2} dB level {:.1} dB | 32 rise {:.1} ms front {:.2} dB level {:.1} dB",
            keys.rise_ms, keys.onset_db, keys.level_db, edited.rise_ms, edited.onset_db, edited.level_db
        );
        assert!(
            edited.rise_ms > keys.rise_ms,
            "synth {key}: rise {:.1} ms at 32, {:.1} ms at 89",
            edited.rise_ms,
            keys.rise_ms
        );
        assert!(
            edited.onset_db < keys.onset_db,
            "synth {key}: front {:.2} dB at 32, {:.2} dB at 89",
            edited.onset_db,
            keys.onset_db
        );
        assert!(edited.level_db < keys.level_db, "synth {key}: 32 is not quieter");
    }
}
