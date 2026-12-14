//! The stock Piano as the app plays it (versions 4 and 5,
//! `docs/piano/M9.md`, `docs/piano/M10.md`): at rest, without its room, it
//! is the bare fitted voice the owner blind-tested. Its notes stop where
//! the voice's dampers stop them (no open-strings halo) and its tone, image
//! and level are the voice's. Version 5's room is the website's, measured
//! (`tools/site-piano`): at rest about its Grand's, toward Muffled its
//! Felt's; the top of the pad is a hall.
use note_instrument_lab::piano::DEFINITION;
use note_instrument_lab::piano_app::{app, clarity, measure, phrases, probe, stages, voice};
use note_instrument_lab::piano_felt::{dry, room};
use note_instrument_lab::Options;
use serde_json::Value;

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_else(|| panic!("{k} in {v}"))
}


#[test]
fn without_its_room_at_rest_it_is_the_tested_voice() {
    let options = Options::default();
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let def = dry(DEFINITION);
    // A staccato C4: as clear as the bare voice, and gone as soon.
    let p = probe();
    let bare = clarity(&voice(tables, &p));
    // The felts resting (Pedal 0): the unpedalled voice (problem 12).
    let rest = clarity(&app(&def, &p, &[("k2", 0.0)], &options).unwrap());
    assert!(
        (f(&rest, "c80_db") - f(&bare, "c80_db")).abs() < 1.5,
        "{bare} {rest}"
    );
    // Gone 40 dB within a second (the fitted felt, LIVE.md problem 11:
    // the reference's own C4 and D#4 take over 2 s with their room).
    assert!(f(&rest, "fall_40db_s") < 1.0, "{rest}");
    // A melody with staccato: the same tone and image, quiet after the
    // last key up.
    let melody = phrases().into_iter().find(|m| m.id == "melody").unwrap();
    let bare = measure(&voice(tables, &melody), melody.end());
    let rest = measure(&app(&def, &melody, &[("k2", 0.0)], &options).unwrap(), melody.end());
    let ratio = f(&rest, "centroid_hz") / f(&bare, "centroid_hz");
    assert!((0.95..1.05).contains(&ratio), "{bare} {rest}");
    assert!(
        (f(&rest, "correlation") - f(&bare, "correlation")).abs() < 0.15,
        "{bare} {rest}"
    );
    assert!(
        (f(&rest, "mono_loss_db") - f(&bare, "mono_loss_db")).abs() < 1.0,
        "{bare} {rest}"
    );
    // The fitted felt (LIVE.md problem 11) lets a note die over a few
    // tenths of a second, as the reference's key ups do.
    assert!(f(&rest, "tail_db") < -32.0, "{rest}");
}

#[test]
fn its_room_is_one_you_hear_from_small_to_big() {
    // The room the owner asked for ("it's just a dry piano"; LIVE.md,
    // night-10 and 11): the website's rooms are no longer the reference. A
    // small, tight room at the bottom of the pad (about 0.5 s), a live room
    // at rest (a little over a second), a big room at the top (near 3 s);
    // what it adds to a passage of chords at rest controls rises evenly
    // from bottom to top.
    let options = Options::default();
    let chords = phrases()
        .into_iter()
        .find(|m| m.id == "keyboard-chords")
        .unwrap();
    let compiled = note_instrument::compile(DEFINITION).unwrap();
    let chain = compiled.chain().expect("an attitude and an environment");
    let y_index = note_instrument::CONTROL_NAMES.iter().position(|n| *n == "pad_y").unwrap();
    let decay = |y: f64| {
        let mut inputs = chain.default_inputs();
        inputs.macros[y_index] = y;
        chain.parameter("environment.room.decay").unwrap().evaluate(48000.0, &inputs)
    };
    for (y, (low, high)) in [(0.0, (0.4, 0.6)), (0.5, (1.0, 1.4)), (1.0, (2.6, 3.4))] {
        assert!((low..high).contains(&decay(y)), "decay at pad y {y}: {}", decay(y));
    }
    let without = dry(DEFINITION);
    let ys: Vec<f64> = (0..=10).map(|i| 0.1 * f64::from(i)).collect();
    let added: Vec<f64> = ys
        .iter()
        .map(|y| {
            let at = [("pad_y", *y)];
            let r = room(
                &app(&without, &chords, &at, &options).unwrap(),
                &app(DEFINITION, &chords, &at, &options).unwrap(),
                &chords,
            );
            f(&r, "added_db")
        })
        .collect();
    println!("the room adds, pad y 0 to 1 by tenths: {added:.2?} dB");
    for (y, target) in [(0usize, ROOM_ADDED[0]), (5, ROOM_ADDED[1]), (10, ROOM_ADDED[2])] {
        assert!((added[y] - target).abs() < 1.5, "at pad y {}: {} against {target}", ys[y], added[y]);
    }
    let steps: Vec<f64> = added.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = (added[10] - added[0]) / 10.0;
    assert!(steps.iter().all(|s| *s > 0.0), "rises along the pad: {added:?}");
    assert!(steps.iter().all(|s| *s <= 2.0 * mean), "even along the pad: {steps:?}, mean {mean}");
}
/// The room against the direct sound at rest controls with pad y at 0, 0.5
/// and 1 (dB, `piano_felt::room`'s added_db on the keyboard chords: the
/// reverberant part against the direct), as measured on night-11's room.
const ROOM_ADDED: [f64; 3] = [-9.4, -5.0, 0.0];

#[test]
fn the_stages_build_the_definition_up_in_signal_order() {
    let s = stages(DEFINITION);
    let names: Vec<&str> = s.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names[0], "voice, its chain and the bus");
    assert_eq!(*names.last().unwrap(), "+ environment (the app)");
    assert_eq!(s.last().unwrap().1, DEFINITION);
    for (name, json) in &s {
        note_instrument::compile(json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// One key at `velocity` on the bare fitted voice, struck at 0.1 s: mono.
fn struck(key: f64, velocity: f64) -> Vec<f64> {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let m = note_instrument_lab::piano_app::Music {
        id: "one",
        label: "one key",
        dynamic: "medium",
        notes: vec![(key, velocity, 0.1, 1.5)],
        pedal: Vec::new(),
        tail: 0.5,
    };
    let s = voice(tables, &m);
    s.left.iter().zip(&s.right).map(|(l, r)| (l + r) / 2.0).collect()
}

/// Power in `lo..hi` Hz (DFT every 0.25 Hz, Hann) of `x[a..b]`.
fn band_power(x: &[f64], a: usize, b: usize, lo: f64, hi: f64) -> f64 {
    let n = b - a;
    let rate = 48000.0;
    let mut e = 0.0;
    let mut f = lo;
    while f <= hi {
        let (mut re, mut im) = (0.0, 0.0);
        for i in 0..n {
            let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (i as f64 + 0.5) / n as f64).cos();
            let ph = 2.0 * std::f64::consts::PI * f * i as f64 / rate;
            re += x[a + i] * w * ph.cos();
            im -= x[a + i] * w * ph.sin();
        }
        e += re * re + im * im;
        f += 0.25;
    }
    e
}

/// The loudest 30 ms of the 80-300 Hz band in the strike's first 150 ms,
/// dB (LIVE.md section 27's onset figure).
fn low_onset_db(x: &[f64]) -> f64 {
    // two 2nd-order high-passes at 80 Hz and two low-passes at 300 Hz
    let biquad = |x: &[f64], hp: bool, f: f64| -> Vec<f64> {
        let w = 2.0 * std::f64::consts::PI * f / 48000.0;
        let (c, al) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        let (b0, b1, b2) = if hp {
            ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0)
        } else {
            ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0)
        };
        let (a0, a1, a2) = (1.0 + al, -2.0 * c, 1.0 - al);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&v| {
                let y = (b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2) / a0;
                (x2, x1, y2, y1) = (x1, v, y1, y);
                y
            })
            .collect()
    };
    let y = biquad(&biquad(&biquad(&biquad(x, true, 80.0), true, 80.0), false, 300.0), false, 300.0);
    let at = 4800; // the strike at 0.1 s
    (0..=12)
        .map(|k| {
            let s = at + k * 480;
            10.0 * (y[s..s + 1440].iter().map(|v| v * v).sum::<f64>() / 1440.0).log10()
        })
        .fold(f64::MIN, f64::max)
}

#[test]
fn c3_speaks_without_a_tom_in_front_of_it() {
    // The owner: "the first hit of the note is so hard, it sounds like
    // there's a drum attached to it ... Especially on C3" (LIVE.md section
    // 27). It was C3's body ring at 162 and 165 Hz, 2 dB under its own
    // fundamental, swelling in the first 30 ms and dying in a second: a
    // pitched thump between the fundamental and the octave that the
    // recording does not have (there, 35-150 ms after the strike, 157-170
    // Hz is 19-20 dB under the fundamental; with the ring it was +3 dB).
    let c3 = struck(48.0, 0.7);
    let (a, b) = (4800 + 1680, 4800 + 7200); // 35-150 ms after the strike
    let ring = band_power(&c3, a, b, 158.0, 170.0);
    let fundamental = band_power(&c3, a, b, 125.0, 136.0);
    let between = 10.0 * (ring / fundamental).log10();
    assert!(between < -12.0, "C3 at 158-170 Hz {between:.1} dB re its fundamental");
    // And its onset in the low band is no louder than its neighbours'
    // (it was 3.8 dB over the mean of B2 and D-flat 3).
    let (b2, db3) = (low_onset_db(&struck(47.0, 0.7)), low_onset_db(&struck(49.0, 0.7)));
    let own = low_onset_db(&c3);
    assert!(
        own - (b2 + db3) / 2.0 < 2.0,
        "C3's low onset {own:.1} dB against B2 {b2:.1} and D-flat 3 {db3:.1}"
    );
}
