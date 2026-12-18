//! Live playing can release a key before its strings arrive, or reuse a
//! stopped voice for a different key. Check the stock grand before any
//! effects or output limiting can conceal a burst.
use note_dsp::resonator_piano::{Tables, Voice, Voicing};

#[test]
fn a_hard_bass_tap_keeps_the_damper_below_the_strings() {
    let stock = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let mut keys = stock.keys().to_vec();
    for key in &mut keys {
        key.damper.buzz = 0.0;
    }
    let quiet = Tables::new(stock.reference_velocity(), keys).unwrap();
    for rate in [44100, 48000] {
        for key in [21, 24, 33, 35, 36, 39, 43] {
            // In the same callback, during the rise, and after settling.
            for held in [0, 128, 256, 512, 768, rate / 10] {
                let render = |tables: &Tables| {
                    let mut voice = Voice::new(rate as f32).unwrap();
                    assert!(voice.start(tables, key, 1.0));
                    let mut out = vec![0.0; 2 * (held + rate / 16)];
                    let (l, r) = out.split_at_mut(held + rate / 16);
                    voice.render_add_stereo(&mut l[..held], &mut r[..held]);
                    voice.release(1.4);
                    voice.render_add_stereo(&mut l[held..], &mut r[held..]);
                    out
                };
                let dry = render(&quiet);
                let wet = render(stock);
                assert!(wet.iter().all(|s| s.is_finite()));
                let peak = dry.iter().copied().map(f32::abs).fold(0.0, f32::max);
                let buzz = wet
                    .iter()
                    .zip(&dry)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                assert!(
                    buzz < peak,
                    "key {key}, {held} frames at {rate} Hz: buzz {buzz}, note {peak}"
                );
            }
        }
    }
}

#[test]
fn a_hard_restrike_sounds_the_same_in_a_reused_voice() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    for (bass, key) in [(26, 72), (52, 84)] {
        let render = |reuse: bool| {
            let mut older = Voice::new(44100.0).unwrap();
            let mut newer = Voice::new(44100.0).unwrap();
            let mut scratch = vec![0.0; 44100 / 8];
            if reuse {
                assert!(newer.start(tables, bass, 1.0));
                newer.render_add(&mut scratch);
                newer.stop();
            }
            assert!(older.start(tables, key, 0.4));
            older.render_add(&mut scratch);
            // Seed the hammer noise independently of the previous key.
            assert!(newer.start_with(tables, key, 1.0, Voicing::NEUTRAL, Some(42)));
            for _ in 0..20 {
                if newer.settled() {
                    break;
                }
                older.render_add(&mut scratch[..256]);
                newer.render_add(&mut scratch[..256]);
            }
            assert!(newer.settled());
            assert!(newer.absorb(&mut older, 1.0)[1] > 0);
            let mut out = [0.0; 512];
            let (l, r) = out.split_at_mut(256);
            newer.render_add_stereo(l, r);
            out
        };
        assert!(
            render(true) == render(false),
            "key {key} retained sound from key {bass}"
        );
    }
}
