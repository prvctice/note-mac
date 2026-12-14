//! A restruck string is one voice (docs/piano/LIVE.md 16): when a key is
//! struck again while its earlier strike still sounds, the engine folds
//! the earlier strike's motion into the new voice once the new strike has
//! settled, so a key struck again and again under a raised felt or the
//! pedal holds one voice, not one per strike. The strings are linear, so
//! without their longitudinal motion the folded voice sounds as the two
//! voices summed. The longitudinal motion is driven by the square of the
//! strings' motion: one string struck twice has the cross term two
//! separate voices lack, so there the folded voice may differ from the sum
//! in detail, but not in level.
use note_dsp::resonator_piano::Voice;

const S: usize = 48000;

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(*v).powi(2)).sum()
}

/// The two strikes summed and folded, three seconds on: (error dB re the
/// sum, folded level re the sum dB, the fold's counts).
fn fold(key: u8, longitudinal: bool) -> (f64, f64, [usize; 5]) {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let strike = |v: f32| {
        let mut voice = Voice::new(48000.0).unwrap();
        assert!(voice.start(tables, key, v));
        if !longitudinal {
            voice.without_longitudinal();
        }
        voice
    };
    // Two identical pairs: the first played as two voices, the second folded.
    let (mut a1, mut a2) = (strike(0.7), strike(0.7));
    for a in [&mut a1, &mut a2] {
        let (mut l, mut r) = (vec![0.0f32; S / 2], vec![0.0f32; S / 2]);
        a.render_add_stereo(&mut l, &mut r);
    }
    let (mut b1, mut b2) = (strike(0.5), strike(0.5));
    // Both pairs run together until the new strike has settled.
    for (a, b) in [(&mut a1, &mut b1), (&mut a2, &mut b2)] {
        let (mut l, mut r) = (vec![0.0f32; S / 4], vec![0.0f32; S / 4]);
        a.render_add_stereo(&mut l, &mut r);
        b.render_add_stereo(&mut l, &mut r);
    }
    assert!(b2.settled(), "key {key}: the restrike has not settled");
    let counts = b2.absorb(&mut a2, 1.0);
    assert!(!a2.is_active(), "key {key}: the folded voice still sounds");
    let (mut l1, mut r1) = (vec![0.0f32; 3 * S], vec![0.0f32; 3 * S]);
    a1.render_add_stereo(&mut l1, &mut r1);
    b1.render_add_stereo(&mut l1, &mut r1);
    let (mut l2, mut r2) = (vec![0.0f32; 3 * S], vec![0.0f32; 3 * S]);
    b2.render_add_stereo(&mut l2, &mut r2);
    let diff: Vec<f32> = l1.iter().zip(&l2).chain(r1.iter().zip(&r2)).map(|(x, y)| x - y).collect();
    let sum = energy(&l1) + energy(&r1);
    let folded = energy(&l2) + energy(&r2);
    (
        10.0 * (energy(&diff) / sum).log10(),
        10.0 * (folded / sum).log10(),
        counts,
    )
}

const KEYS: [u8; 8] = [24, 36, 43, 52, 60, 72, 84, 96];

#[test]
fn a_folded_restrike_sounds_as_the_two_strikes_summed() {
    // The strings alone: the fold is the sum, to within what folding the
    // modes there was no room for into their own partial changes (the
    // partial decays at the newer strike's rate).
    for key in KEYS {
        let (error, level, counts) = fold(key, false);
        eprintln!("strings, key {key}: error {error:.1} dB, level {level:+.2} dB, modes matched / carried / folded, longitudinal, knock {counts:?}");
        assert!(error < -40.0, "key {key}: folded against summed {error:.1} dB");
    }
    // With the longitudinal motion: the same level.
    for key in KEYS {
        let (error, level, _) = fold(key, true);
        eprintln!("whole voice, key {key}: error {error:.1} dB, level {level:+.2} dB");
        assert!(level.abs() < 1.0, "key {key}: folded level {level:+.2} dB re the sum");
    }
}
