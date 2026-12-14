//! The stock Electric piano's Pedal at the top of its travel: fast repeats
//! and chords at full pedal are never refused, the level does not pile up,
//! and a long pedalled passage stays finite and dies away. (The voice count
//! through the app's player is native-audio's
//! `stock_electric_piano_pedal_knob::a_restruck_tine_holds_one_voice`.)
use note_instrument_lab::{render_phrase, Definition, Options, Phrase};
use serde_json::json;

const EP: &str = include_str!("../../instrument/suite/note-electric-piano.json");

fn render(notes: Vec<serde_json::Value>, k2: f64, tail: f64) -> (Vec<f64>, usize) {
    let phrase = Phrase::from_value(&json!({
        "notes": notes,
        "controls": {"macros": {"k2": k2}},
        "tail": tail
    }))
    .unwrap();
    let r = render_phrase(&Definition::Json(EP.into()), &phrase, &Options::default()).unwrap();
    let x: Vec<f64> = r
        .audio
        .left
        .iter()
        .zip(&r.audio.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect();
    (x, r.report.refused_notes)
}
fn peak(x: &[f64]) -> f64 {
    20.0 * x.iter().fold(0.0f64, |m, v| m.max(v.abs())).log10()
}
fn rms_db(x: &[f64]) -> f64 {
    10.0 * (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64 + 1e-30).log10()
}

#[test]
fn fast_repeats_at_full_pedal_neither_pile_up_nor_grow() {
    let rate = 48000.0;
    // 120 strikes of D4, ten a second, tapped (50 ms), at full pedal; then
    // the same over a C major chord's three keys.
    let mut notes = Vec::new();
    for i in 0..120 {
        notes.push(
            json!({"key": 62, "velocity": 0.7, "start": 0.1 * f64::from(i), "duration": 0.05}),
        );
    }
    let (one, _) = render(
        vec![json!({"key": 62, "velocity": 0.7, "start": 0.0, "duration": 0.05})],
        1.0,
        3.0,
    );
    let (many, refused) = render(notes, 1.0, 6.0);
    assert_eq!(refused, 0);
    assert!(many.iter().all(|v| v.is_finite()));
    eprintln!(
        "one strike peak {:.1}, 120 repeats peak {:.1}",
        peak(&one),
        peak(&many)
    );
    assert!(
        peak(&many) < peak(&one) + 3.0,
        "{} {}",
        peak(&many),
        peak(&one)
    );
    let mut chords = Vec::new();
    for i in 0..60 {
        for key in [60, 64, 67] {
            chords.push(
                json!({"key": key, "velocity": 0.7, "start": 0.1 * f64::from(i), "duration": 0.05}),
            );
        }
    }
    let (x, refused) = render(chords, 1.0, 8.0);
    assert_eq!(refused, 0);
    assert!(x.iter().all(|v| v.is_finite()));
    // It dies away: the last second is far under the passage.
    let n = x.len();
    let passage = rms_db(&x[(1.0 * rate) as usize..(6.0 * rate) as usize]);
    let last = rms_db(&x[n - rate as usize..]);
    eprintln!("passage {passage:.1} dB, last second {last:.1} dB");
    assert!(last < passage - 30.0, "{passage} {last}");
}

/// No cut-off at any Pedal setting, through the app's engine path (its
/// voice controllers and their cleanup timers, the bus, attitude and room).
/// A D4 at 0.7 held 1 s and let go: after the key up no 10 ms window falls
/// more than 4 dB below the one before while the tail is above -70 dBFS,
/// and the tail reaches the floor (-100 dBFS). Before, the release's cleanup
/// timer (the key up's fade, about 0.55 s) cut the ringing tine: at Pedal 1
/// a 9.8 dB step from -31 dBFS, 0.59 s after the key up, the owner's "harsh
/// cut off ... at around the same length of time".
#[test]
fn a_released_note_never_stops_with_a_step_at_any_pedal() {
    let rate = 48000.0;
    for k2 in [0.0, 0.3, 0.5, 0.8, 1.0] {
        let (x, refused) = render(
            vec![json!({"key": 62, "velocity": 0.7, "start": 0.0, "duration": 1.0})],
            k2,
            30.0,
        );
        assert_eq!(refused, 0);
        let win = (0.01 * rate) as usize;
        let db: Vec<f64> = x[rate as usize..]
            .chunks(win)
            .filter(|c| c.len() == win)
            .map(rms_db)
            .collect();
        for (i, w) in db.windows(2).enumerate() {
            if w[0] > -70.0 {
                assert!(
                    w[0] - w[1] < 4.0,
                    "Pedal {k2}: {:.1} dB step {:.2} s after the key up ({:.1} -> {:.1} dBFS)",
                    w[0] - w[1],
                    0.01 * (i + 1) as f64,
                    w[0],
                    w[1]
                );
            }
        }
        let floor = db.iter().position(|d| *d < -100.0);
        assert!(
            floor.is_some(),
            "Pedal {k2}: the tail never reached -100 dBFS"
        );
        eprintln!(
            "Pedal {k2}: 1.5 s after the key up {:.1} dBFS; under -100 dBFS after {:.2} s",
            db[150],
            0.01 * floor.unwrap() as f64
        );
        if k2 == 1.0 {
            // It rings: 1.5 s after the key up it is still loud.
            assert!(db[150] > -45.0, "Pedal 1: {:.1} dBFS", db[150]);
        }
    }
}
