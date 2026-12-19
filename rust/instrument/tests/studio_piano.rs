//! The room can get close without muting the instrument. The bright end
//! still needs to react to the player, even on the same key.
use note_dsp::resonator_piano::Voice;
use note_instrument::{compile, piano_tables, suite};

#[test]
fn small_rooms_keep_reflections_and_leave_the_long_tail_for_the_top() {
    let studio = compile(suite("note-overtone").unwrap()).unwrap();
    assert_eq!(studio.piano_tables(), Some("note-overtone"));
    assert_eq!(studio.sample_set(), None);
    let chain = studio.chain().unwrap();
    let mix = chain.parameter("environment.room.mix").unwrap();
    let decay = chain.parameter("environment.room.decay").unwrap();
    for wood in [0.0, 0.465, 1.0] {
        let mut inputs = chain.default_inputs();
        inputs.macros[4] = wood;
        let mut previous = (0.0, 0.0);
        for step in 0..=100 {
            inputs.macros[1] = step as f64 / 100.0;
            let wet = mix.evaluate(48000.0, &inputs);
            let seconds = decay.evaluate(48000.0, &inputs);
            assert!(wet > previous.0 && seconds > previous.1);
            match step {
                0 => assert!(wet >= 0.14 && seconds < 0.8),
                70 => assert!(wet < 0.42 && (1.4..1.7).contains(&seconds)),
                100 => assert!(wet >= 0.50 && seconds > 3.0),
                _ => {}
            }
            previous = (wet, seconds);
        }
    }
}

#[test]
fn studio_modes_stay_stable_across_the_keyboard_and_under_the_dampers() {
    let tables = piano_tables::prepare("note-overtone").unwrap();
    assert!(tables.overtone);
    assert!(!piano_tables::prepare("note-grand").unwrap().overtone);
    for key in 21..=108 {
        for velocity in [0.17, 0.56, 1.0] {
            let mut voice = Voice::new(44100.0).unwrap();
            assert!(voice.start(tables, key, velocity));
            let (mut l, mut r) = ([0.0; 4096], [0.0; 4096]);
            voice.render_add_stereo(&mut l, &mut r);
            assert!(voice.max_pole_radius() < 1.0);
            voice.release_lifted(0.1, 0.1);
            voice.render_add_stereo(&mut l, &mut r);
            assert!(voice.max_pole_radius() < 1.0);
            assert!(l.iter().chain(&r).all(|s| s.is_finite()));
        }
    }
}

#[test]
fn studio_opens_on_the_played_voicing_with_more_presence_available() {
    let studio = compile(suite("note-overtone").unwrap()).unwrap();
    let expected = [
        ("pad_x", 0.7546535326086956),
        ("pad_y", 0.37320814220183485),
        ("k1", 0.255),
        ("k2", 0.5905511811023622),
        ("k3", 0.335),
    ];
    assert_eq!(studio.macros().len(), expected.len());
    for (control, (name, value)) in studio.macros().iter().zip(expected) {
        assert_eq!(control.name, name);
        assert!((control.default - value).abs() < 1e-9);
    }
    let chain = studio.chain().unwrap();
    let presence = chain.parameter("attitude.warmth.bands.4.gain_db").unwrap();
    let mut inputs = chain.default_inputs();
    let at_rest = presence.evaluate(44100.0, &inputs);
    assert!((1.65..1.73).contains(&at_rest));
    // Leave both endpoints alone and keep a little room to brighten the attack.
    for (x, db) in [(0.0, 4.3), (1.0, 6.55)] {
        inputs.macros[0] = x;
        assert!((presence.evaluate(44100.0, &inputs) - 0.335 * db).abs() < 1e-6);
    }
    inputs.macros[4] = 0.0;
    assert_eq!(presence.evaluate(44100.0, &inputs), 0.0);
}
