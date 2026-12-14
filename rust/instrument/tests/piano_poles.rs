//! Every decaying mode of the stock Piano's voice has its pole inside the
//! unit circle by construction (`resonator_piano::inside`): f32 rounding of
//! a slow aftersound mode's pole once carried it 1-6e-7 past 1, and a held
//! note's slowest mode grew about 0.1 dB/s (docs/piano/LIVE.md, 14).
use note_dsp::resonator_piano::Voice;

#[test]
fn every_mode_of_every_key_is_inside_the_unit_circle_after_its_strike() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let mut worst = (0.0f64, 0u8);
    for key in 21u8..=108 {
        for v in [0.1f32, 0.5, 1.0] {
            let mut voice = Voice::new(48000.0).unwrap();
            assert!(voice.start(tables, key, v));
            // through the arrival and the attack
            let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
            voice.render_add_stereo(&mut l, &mut r);
            let m = voice.max_pole_radius();
            if m > worst.0 {
                worst = (m, key);
            }
            assert!(m < 1.0, "key {key} at {v}: a pole of length {m}");
        }
    }
    eprintln!("longest pole: {:.9} (key {})", worst.0, worst.1);
}

#[test]
fn a_note_held_for_a_minute_never_grows() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    // The keys whose slowest modes are slowest.
    let mut keys: Vec<(f64, u8)> = (21u8..=108)
        .map(|k| {
            let mut v = Voice::new(48000.0).unwrap();
            v.start(tables, k, 0.7);
            (v.max_pole_radius(), k)
        })
        .collect();
    keys.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    for &(_, key) in keys.iter().take(4) {
        let mut v = Voice::new(48000.0).unwrap();
        v.start(tables, key, 0.7);
        let mut levels = Vec::new();
        for _ in 0..60 {
            let (mut l, mut r) = (vec![0.0f32; 48000], vec![0.0f32; 48000]);
            v.render_add_stereo(&mut l, &mut r);
            let e: f64 = l.iter().chain(&r).map(|x| f64::from(*x).powi(2)).sum();
            assert!(e.is_finite(), "key {key}");
            levels.push(10.0 * (e + 1e-300).log10());
        }
        // Unison beating lifts a second now and then by a few dB; a growing
        // mode climbs without end. So: each ten seconds' mean level under
        // the ten before it.
        let blocks: Vec<f64> = levels.chunks(10).map(|c| c.iter().sum::<f64>() / 10.0).collect();
        for w in blocks.windows(2) {
            assert!(w[1] < w[0], "key {key}: {blocks:?}");
        }
        assert!(levels[59] < levels[2], "key {key}: {levels:?}");
    }
}
