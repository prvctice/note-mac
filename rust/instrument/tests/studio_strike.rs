use note_dsp::resonator_piano::{Voice, HAMMER_NODES};
use note_instrument::piano_tables;

#[test]
fn studio_strike_preserves_the_instrument_and_reshapes_only_the_strike() {
    let raw = serde_json::from_str(include_str!("../tables/note-overtone.json")).unwrap();
    let (original, _) = piano_tables::from_json(&raw).unwrap();
    let second = piano_tables::prepare("note-overtone").unwrap();
    assert!(second.overtone);
    assert!(!original.overtone && !piano_tables::prepare("note-grand").unwrap().overtone);
    assert!(std::ptr::eq(
        second,
        piano_tables::get("note-overtone").unwrap()
    ));
    for midi in 21..=108 {
        let a = original.key(midi).unwrap();
        let b = second.key(midi).unwrap();
        assert_eq!(a.partials, b.partials);
        assert_eq!(a.body, b.body);
        assert_eq!(a.damper, b.damper);
        assert!(a.hammer.is_empty() && !b.hammer.is_empty());
        assert!(b.knock.pulse_seconds >= a.knock.pulse_seconds);
        let e = a.excitation;
        for node in 1..=HAMMER_NODES {
            let v = node as f64 / HAMMER_NODES as f64;
            let impulse = e.slope_db as f64 * (v - original.reference_velocity() as f64);
            for (i, partial) in a.partials.iter().enumerate() {
                let hz = partial.hz as f64;
                let before = impulse + e.spectrum_db(hz, e.contact_at(impulse))
                    - e.spectrum_db(hz, e.contact_s as f64);
                let after = b.hammer.gain(i, v);
                let diff = after - before;
                assert!((-2.501..=0.601).contains(&diff), "{midi} {i} {v} {diff}");
                if i == 0 || hz <= 650. || v <= 0.2 {
                    assert!(diff.abs() < 0.001);
                }
                if midi == 84 && i == 3 && v == 1. {
                    assert!(diff < -0.75);
                }
            }
        }
    }
}

#[test]
fn studio_strike_is_stable_under_dampers_and_at_extreme_velocities() {
    let tables = piano_tables::prepare("note-overtone").unwrap();
    for rate in [44100., 48000.] {
        let mut voice = Voice::new(rate).unwrap();
        for midi in 21..=108 {
            for v in [1. / 127., 0.52, 1.] {
                assert!(voice.start(tables, midi, v));
                let (mut left, mut right) = ([0.; 3072], [0.; 3072]);
                voice.render_add_stereo(&mut left, &mut right);
                assert!(voice.max_pole_radius() < 1.);
                voice.release_lifted(0.08, 0.2);
                voice.render_add_stereo(&mut left, &mut right);
                assert!(voice.max_pole_radius() < 1.);
                assert!(left.iter().chain(&right).all(|s| s.is_finite()));
            }
        }
    }
}
