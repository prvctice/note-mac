//! The signature instruments through the app's engine path, against the
//! numbers they were tuned to (see `docs/rust/SIGNATURE-SOUNDS.md`), and
//! the modal mode options they rely on, by known answers.
mod support;
use note_instrument_lab::signature::{self, measure_notes, range_phrase};
use note_instrument_lab::{analysis, render_phrase, Definition, Options, Phrase};
use serde_json::{json, Value};

fn modal(modes: Value) -> Definition {
    Definition::Json(
        json!({
            "format": "note.instrument/1", "id": "probe", "name": "Probe", "gm_program": 7,
            "license": "test", "description": "a probe",
            "voice": {
                "sources": [{ "type": "modal", "modes": modes }],
                "chain": [{ "type": "lowpass", "cutoff": 16000 }],
                "envelope": { "level": 0.5 }
            },
            "controls": {
                "attack": { "seconds": 0.002 },
                "release": { "seconds": "0.08 + release * 0", "inverse": "heard * 0 + 0.08" }
            },
            "bus": [{ "type": "compressor", "preset": "suite" }, { "type": "trim", "balance_db": 0 }]
        })
        .to_string(),
    )
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |p, v| p.max(v.abs()))
}

/// An inverted mode cancels its twin; a sine half a cycle on cancels too.
#[test]
fn inverted_and_half_cycle_modes_cancel() {
    let options = Options::default();
    let one = render_phrase(
        &modal(json!([{ "ratio": 1, "level": 0.3, "decay": 3 }])),
        &Phrase::single(60.0, 0.8, 0.5),
        &options,
    )
    .unwrap();
    assert!(peak(&one.audio.left) > 0.01);
    for twin in [
        json!({ "ratio": 1, "level": -0.3, "decay": 3 }),
        json!({ "ratio": 1, "level": 0.3, "phase": 0.5, "decay": 3 }),
    ] {
        let both = render_phrase(
            &modal(json!([{ "ratio": 1, "level": 0.3, "decay": 3 }, twin])),
            &Phrase::single(60.0, 0.8, 0.5),
            &options,
        )
        .unwrap();
        let p = peak(&both.audio.left);
        assert!(p < 1e-5, "{twin}: peak {p}");
    }
}

/// A key-off mode is silent while the key is held and sounds at its own
/// pitch after the key is let go.
#[test]
fn key_off_modes_sound_only_after_the_release() {
    let options = Options::default();
    let hold = 0.5;
    let r = render_phrase(
        &modal(json!([
            { "ratio": 1, "level": 0.0, "decay": 3 },
            { "ratio": 0.8409, "start": "release", "attack": 0.001, "level": 0.4, "decay": 0.3 }
        ])),
        &Phrase::single(69.0, 0.8, hold),
        &options,
    )
    .unwrap();
    let rate = f64::from(r.audio.rate);
    let up = ((hold + 0.0101) * rate) as usize;
    assert!(peak(&r.audio.left[..up - 48]) < 1e-6, "silent while held");
    let after = &r.audio.left[up + 48..up + 48 + 2400];
    assert!(peak(after) > 1e-3, "it sounds after the key up");
    // Its pitch: three semitones under A4 (370 Hz), by zero crossings.
    let crossings: Vec<usize> = after
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] <= 0.0 && w[1] > 0.0)
        .map(|(i, _)| i)
        .collect();
    let hz = (crossings.len() - 1) as f64 * rate
        / (crossings[crossings.len() - 1] - crossings[0]) as f64;
    assert!((hz - 440.0 * 0.8409).abs() < 4.0, "{hz} Hz");
}

/// Across their range, every signature instrument plays at pitch, changes
/// timbre with velocity (not just level), stays within 6 dB of loudness
/// across the keyboard, does not alias and does not click when let go.
#[test]
fn the_signature_instruments_measure_as_tuned() {
    for s in signature::signatures().iter().filter(|s| s.id != "bedroom-felt") {
        check_signature_tuning(s, &Options::default());
    }
}

#[test]
#[ignore = "the retired sampled Felt's acoustic targets require the original external NOTE_PIANO_ASSETS"]
fn the_historical_sampled_felt_measures_as_tuned() {
    let felt = signature::signatures()
        .into_iter()
        .find(|s| s.id == "bedroom-felt")
        .unwrap();
    check_signature_tuning(&felt, &Options::default());
}

fn check_signature_tuning(s: &signature::Signature, options: &Options) {
    let json = note_instrument::signature(s.id).unwrap();
    let voice = Definition::Json(signature::dry(json));
    let range = range_phrase(s.keys, &[0.3, 0.65, 1.0], 1.6);
    let render = render_phrase(&voice, &range, options).unwrap();
    assert_eq!(render.report.refused_notes, 0, "{}", s.id);
    let notes = measure_notes(&render.audio, &range);
    // The first harmonic's frequency 40-210 ms after the onset (beating
    // and blooming partners come later) against equal temperament, from
    // E2 up (a piano's lowest fundamentals are too weak to read).
    for n in notes.iter().filter(|n| n.key >= 40.0) {
        let cents = 1200.0 * n.harmonic_stretch[0].log2();
        // A piano's top octaves are tuned sharp (the Railsback stretch:
        // about +15 cents at A6 in the felt's grand recordings).
        let tolerance = if n.key > 84.0 { 25.0 } else { 10.0 };
        assert!(
            cents.abs() < tolerance,
            "{} key {}: {cents:.1} cents",
            s.id,
            n.key
        );
    }
    let summary = signature::summarize(&notes);
    let brightness = summary["velocity_brightness_ratio"].as_f64().unwrap();
    let harmonics = summary["velocity_harmonics_db"].as_f64().unwrap();
    assert!(
        brightness > 1.15 || harmonics > 6.0,
        "{}: velocity changes the timbre ({summary})",
        s.id
    );
    let spread = summary["loudness_spread_across_range_db"].as_f64().unwrap();
    assert!(spread < 6.0, "{}: loudness spread {spread} dB", s.id);
    let click = summary["release_click_db_max"].as_f64().unwrap();
    assert!(click < 6.0, "{}: release click {click} dB", s.id);
    let alias = signature::aliasing(&voice, s.keys[s.keys.len() - 1] - 12, options).unwrap();
    assert!(alias < -60.0, "{}: an alias at {alias} dB", s.id);
}

/// A loud chord with the full sound (attitude and environment) stays under
/// -1 dBTP, and the clav's key-off and pickup comb are there: the second
/// partial above the first by more than 3 dB and a notch at the fifth.
#[test]
fn loud_chords_stay_under_the_ceiling_and_the_clav_has_its_comb() {
    let options = support::sampled_options();
    for s in signature::signatures() {
        let full = signature::definition(s.id).unwrap();
        let notes: Vec<Value> = [36, 48, 55, 60, 64, 67, 72, 76]
            .iter()
            .map(|k| json!({ "key": k, "velocity": 1.0, "start": 0.0, "duration": 1.5 }))
            .collect();
        let chord = Phrase::from_value(&json!({ "notes": notes, "tail": 2.0 })).unwrap();
        let a = render_phrase(&full, &chord, &options).unwrap().audio;
        let tp = analysis::true_peak_db(&a.left, &a.right);
        assert!(tp < -1.0, "{}: {tp:.2} dBTP", s.id);
    }
    let voice = Definition::Json(signature::dry(
        note_instrument::signature("funk-clav").unwrap(),
    ));
    let range = range_phrase(&[34, 41, 46, 53], &[0.65], 1.0);
    let notes = measure_notes(
        &render_phrase(&voice, &range, &options).unwrap().audio,
        &range,
    );
    for n in notes {
        let h = n.harmonics_db;
        assert!(
            h[1] - h[0] > 3.0,
            "key {}: second {:.1} vs first {:.1}",
            n.key,
            h[1],
            h[0]
        );
        assert!(
            h[4] < h[3] - 30.0,
            "key {}: the fifth is notched ({h:?})",
            n.key
        );
        assert!(
            n.at_release_db > 0.0 || n.after_release_db < -5.0,
            "key {}",
            n.key
        );
    }
}
