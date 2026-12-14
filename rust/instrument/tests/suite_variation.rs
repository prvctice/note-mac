//! Per-note variation in the stock Organ and Waves: two presses of the same
//! key are never identical, and the same press always is.
//!
//! - Organ: each drawbar's wheel is caught at its own phase, and the key
//!   contacts close at different times (the click changes press to press).
//! - Waves: the saw pair's detune and the glow layers' bloom times move a
//!   little per note.
use note_dsp::VoiceParams;
use note_instrument::{compile, suite};

const RATE: f64 = 48000.0;

fn at(start: f64) -> VoiceParams {
    VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        start_time: start,
        ..VoiceParams::default()
    }
}

#[test]
fn every_organ_press_catches_the_wheels_and_contacts_differently() {
    let organ = compile(suite("note-organ").unwrap()).unwrap();
    let controls = organ.default_controls();
    let press = |start: f64| {
        organ
            .organ_profile(RATE, &at(start), &controls, true)
            .unwrap()
    };
    let (a, b, again) = (press(0.1), press(0.35), press(0.1));
    let phases = |p: &note_dsp::instrument::InstrumentProfile| -> Vec<f64> {
        p.parts().modes[..9].iter().map(|m| m.phase).collect()
    };
    assert_eq!(phases(&a), phases(&again), "the same press repeats");
    assert_eq!(a.contacts(), again.contacts());
    assert_ne!(
        phases(&a),
        phases(&b),
        "another press catches the wheels elsewhere"
    );
    assert_ne!(
        a.contacts(),
        b.contacts(),
        "and closes its contacts differently"
    );
    for p in phases(&a).into_iter().chain(phases(&b)) {
        assert!((0.0..=1.0).contains(&p));
    }
    // Over many presses the phases cover the turn and the spread varies.
    let mut lo = 1.0f64;
    let mut hi = 0.0f64;
    let mut spreads = Vec::new();
    for i in 0..64 {
        let p = press(0.05 + 0.013 * i as f64);
        let ph = p.parts().modes[0].phase;
        lo = lo.min(ph);
        hi = hi.max(ph);
        let c = p.contacts().unwrap();
        spreads.push(c.close[..9].iter().cloned().fold(0.0f32, f32::max));
    }
    assert!(lo < 0.1 && hi > 0.9, "{lo} {hi}");
    let (min, max) = spreads
        .iter()
        .fold((f32::MAX, 0.0f32), |(a, b), s| (a.min(*s), b.max(*s)));
    assert!(max > 1.4 * min, "{min} {max}");
}

#[test]
fn every_waves_note_drifts_and_blooms_a_little_differently() {
    let waves = compile(suite("note-waves").unwrap()).unwrap();
    let controls = waves.default_controls();
    let note = |start: f64| waves.profile(RATE, &at(start), &controls).unwrap();
    let (a, b, again) = (note(0.1), note(0.35), note(0.1));
    let modes = |p: &note_dsp::instrument::InstrumentProfile| -> Vec<(f64, f64)> {
        p.parts().modes[..9]
            .iter()
            .map(|m| (m.detune, m.attack))
            .collect()
    };
    assert_eq!(modes(&a), modes(&again));
    let (ma, mb) = (modes(&a), modes(&b));
    // The saw pair's detune moves by at most +-1.25 cents per note.
    for i in 0..2 {
        assert_ne!(ma[i].0, mb[i].0);
        assert!((ma[i].0 - mb[i].0).abs() <= 2.5 + 1e-9);
    }
    // The glow layers bloom within +-25 % of their set time.
    for i in 6..9 {
        assert_ne!(ma[i].1, mb[i].1);
        assert!(ma[i].1 / mb[i].1 < 1.6 && mb[i].1 / ma[i].1 < 1.6);
    }
}
