//! The stock Organ's drawbars move under a held note: dragging the pad
//! across changes a sounding note's harmonic balance within 50 ms, without
//! a click, through the app's renderer (the body's `drawbars` block hands
//! its levels to the engine every block). Its cabinet is part of the
//! instrument (the body), not a field.
use note_instrument_lab::{render_phrase, Definition, Options, Phrase};
use serde_json::json;
use std::f64::consts::TAU;

const ORGAN: &str = include_str!("../../instrument/suite/note-organ.json");

/// Hann-windowed amplitude of `hz` in `x[at..at + n]`.
fn amplitude(x: &[f64], at: usize, n: usize, hz: f64, rate: f64) -> f64 {
    let (mut re, mut im, mut w) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let hann = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let (s, c) = (TAU * hz * (at + i) as f64 / rate).sin_cos();
        re += x[at + i] * hann * c;
        im += x[at + i] * hann * s;
        w += hann;
    }
    2.0 * (re * re + im * im).sqrt() / w
}

#[test]
fn a_held_notes_drawbars_follow_the_pad_within_50_ms() {
    let rate = 48000.0;
    let moved = 1.5;
    let phrase = Phrase::from_value(&json!({
        "notes": [{"key": 60, "velocity": 0.8, "start": 0.0, "duration": 3.0}],
        "controls": {
            "macros": {"pad_x": 0.0, "k1": 0.0, "k2": 0.0, "k3": 0.0},
            // The scanner out, the cabinet still and the tape straight, so
            // only the drawbars move.
            "parameters": {"body.scanner.mix": 0.0, "body.cabinet.mix": 0.0, "attitude.tape.mix": 0.0, "environment.room.mix": 0.0}
        },
        "automation": [{"at": moved, "macros": {"pad_x": 1.0}}],
        "tail": 0.3
    }))
    .unwrap();
    let audio = render_phrase(
        &Definition::Json(ORGAN.into()),
        &phrase,
        &Options::default(),
    )
    .unwrap()
    .audio;
    let x: Vec<f64> = audio
        .left
        .iter()
        .zip(&audio.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect();
    let f = 440.0 * 2f64.powf(-9.0 / 12.0);
    // The 2 2/3' (a tempered twelfth) is down at the ballad end and full at
    // the gospel end; the 8' is at 8 at both.
    let twelfth = f * 2f64.powf(19.0 / 12.0);
    let n = (0.02 * rate) as usize;
    let balance = |t: f64| {
        let at = (t * rate) as usize;
        20.0 * (amplitude(&x, at, n, twelfth, rate) / amplitude(&x, at, n, f, rate)).log10()
    };
    // The note starts before the move; find when the automation landed in
    // render time (the note's onset is the phrase's zero).
    let onset = x.iter().position(|v| v.abs() > 1e-4).unwrap() as f64 / rate;
    let before = balance(onset + moved - 0.1);
    let after = balance(onset + moved + 0.6);
    // (The amp's own third harmonic of the 8' sits at about -32 dB.)
    assert!(before < -28.0, "the ballad has no 2 2/3': {before:.1} dB");
    assert!(after > -15.0, "full gospel has it: {after:.1} dB");
    // Within 50 ms of the move (plus the 20 ms window) the balance is most
    // of the way there (90 % of the amplitude is -0.9 dB).
    let soon = balance(onset + moved + 0.05);
    assert!(
        soon > after - 1.0,
        "50 ms after the move: {soon:.1} dB (settles at {after:.1})"
    );
    // No click: the band above 8 kHz does not jump while the bars move.
    let high = |t: f64| {
        let at = (t * rate) as usize;
        let w = (0.01 * rate) as usize;
        let mut prev = 0.0;
        let mut e = 0.0;
        for v in &x[at..at + w] {
            // A first difference is a gentle high-pass.
            e += (v - prev) * (v - prev);
            prev = *v;
        }
        10.0 * (e / w as f64).max(1e-30).log10()
    };
    let steady = high(onset + moved + 0.8);
    let during = (0..8)
        .map(|i| high(onset + moved - 0.01 + 0.01 * i as f64))
        .fold(f64::MIN, f64::max);
    assert!(
        during < steady + 3.0,
        "move {during:.1} dB vs steady {steady:.1} dB"
    );
}

#[test]
fn the_cabinet_belongs_to_the_instrument_not_its_attitude() {
    let doc: serde_json::Value = serde_json::from_str(ORGAN).unwrap();
    let body: Vec<&str> = doc["body"]["chain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert!(body.contains(&"rotary") && body.contains(&"drawbars"));
    for field in ["attitude", "environment"] {
        assert!(
            doc[field]["chain"]
                .as_array()
                .unwrap()
                .iter()
                .all(|b| b["type"] != "rotary" && b["type"] != "drawbars"),
            "{field}"
        );
    }
    // Replacing the attitude with any character keeps the body.
    let replaced = note_instrument::apply_character(
        ORGAN,
        note_instrument::chain::character("worn-cassette").unwrap(),
        note_instrument::ApplyMode::Replace,
    )
    .unwrap();
    let compiled = note_instrument::compile(&replaced).unwrap();
    let chain = compiled.chain().unwrap();
    assert!(chain.blocks().iter().any(|b| b.kind_name == "rotary"));
    assert!(chain.blocks().iter().any(|b| b.kind_name == "drawbars"));
    // And no field lists it.
    for f in chain.fields() {
        assert!(!chain.blocks()[f.blocks.clone()]
            .iter()
            .any(|b| b.kind_name == "rotary"));
    }
}
