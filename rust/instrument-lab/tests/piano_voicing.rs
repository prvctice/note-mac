//! The stock piano through its own processing and room. Each note starts
//! from silence. Listen to a 700 ms hold without key-up or a master strip.
use note_instrument_lab::{
    analysis::integrated_loudness, hearing, render, Audio, Definition, Phrase,
};

fn note(key: u8, velocity: f64) -> (f64, f64, f64) {
    let mut p = Phrase::single(key as f64, velocity, 0.7);
    p.tail = 0.0;
    let def = Definition::from_arg("note-piano").unwrap();
    let r = render::render(&def, &p, &render::default_samples()).unwrap();
    assert_eq!(r.refused, 0);
    let a = Audio {
        rate: r.rate,
        left: r.left,
        right: r.right,
    };
    let mono: Vec<_> = a
        .left
        .iter()
        .zip(&a.right)
        .map(|(l, r)| 0.5 * (l + r))
        .collect();
    let level = integrated_loudness(&a.left, &a.right, a.rate as f64).unwrap();
    let fold = integrated_loudness(&mono, &mono, a.rate as f64).unwrap();
    (level, level - fold, hearing::analyze(&a).width)
}

#[test]
fn strong_notes_survive_mono_and_keep_a_stereo_image() {
    for key in [61, 78, 87, 96, 108] {
        let mut previous = f64::NEG_INFINITY;
        for velocity in [0.35, 0.7, 1.0] {
            let (level, loss, side) = note(key, velocity);
            assert!(level > previous, "{key} at {velocity} reversed the dynamic");
            previous = level;
            assert!(
                (0.10..0.5).contains(&side),
                "{key} at {velocity} had {side} side power"
            );
            assert!(loss < 3.4, "{key} at {velocity} lost {loss} LU in mono");
        }
    }
}

#[test]
fn adjacent_steps_are_smaller_than_the_old_six_to_ten_lu_jumps() {
    for key in [21, 36, 65, 84, 86] {
        for velocity in [0.35, 0.7, 1.0] {
            let step = (note(key, velocity).0 - note(key + 1, velocity).0).abs();
            let bound = if key == 21 { 6.0 } else { 4.2 };
            assert!(step < bound, "{key} at {velocity} jumped {step} LU");
        }
    }
}
