//! The sampled Piano (version 2, kept for A/B in
//! `data/note-piano-v2.json`) through the app's engine path on the real
//! Salamander recordings, against what a good piano does and what the old
//! built-ins did: crescendos without layer seams, repeated strikes that
//! differ without changing character, dampers by key with an undamped top,
//! the Pedal knob's open strings, a stable stereo image. Version 3 (the
//! resonator piano) has its own checks in `piano_v3.rs`.
use note_instrument_lab::piano::{
    builtin, damper, default, fullness, pedal_halo, repetition, steady, velocity,
    without_environment, DEFINITION_V1, DEFINITION_V2 as DEFINITION, MACROS,
};
use note_instrument_lab::render::Definition;
use note_instrument_lab::signature::dry;
use note_instrument_lab::{render_phrase, Options, Phrase};
use serde_json::{json, Value};

fn rest() -> Vec<(&'static str, f64)> {
    MACROS.iter().map(|m| (*m, default(m))).collect()
}
fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap()
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn a_crescendo_rises_without_the_old_layer_seams() {
    let options = Options::default();
    let seams = Definition::Json(steady(&dry(DEFINITION)));
    for key in [36.0, 60.0] {
        let new = velocity(&seams, key, &rest(), &options).unwrap();
        let old = velocity(&builtin("lofi"), key, &[], &options).unwrap();
        // The old Felt fell 3.9 dB (C4) and 5.5 dB (C2) inside its blends.
        assert!(f(&old, "largest_dip_db") > 3.0, "{old}");
        assert!(f(&new, "largest_dip_db") < 1.5, "{key}: {new}");
        assert!(f(&new, "range_db") > 16.0, "{key}: {new}");
    }
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn eight_repeated_strikes_differ_and_keep_their_character() {
    let options = Options::default();
    let piano = Definition::Json(dry(DEFINITION));
    // Eight strikes of E4 (between roots) at one velocity, 0.6 s apart.
    let notes: Vec<Value> = (0..8)
        .map(|i| json!({"key": 64, "velocity": 0.62, "start": 0.6 * f64::from(i), "duration": 0.3}))
        .collect();
    let mut phrase = json!({"notes": notes, "tail": 1.0});
    let mut map = serde_json::Map::new();
    for (k, v) in rest() {
        map.insert(k.into(), json!(v));
    }
    phrase["controls"]["macros"] = Value::Object(map);
    let phrase = Phrase::from_value(&phrase).unwrap();
    let audio = render_phrase(&piano, &phrase, &options).unwrap().audio;
    let rate = f64::from(audio.rate);
    let x: Vec<f64> = audio
        .left
        .iter()
        .zip(&audio.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect();
    let len = (0.15 * rate) as usize;
    let strike = |i: usize| &x[(0.6 * i as f64 * rate) as usize..][..len];
    let level = |s: &[f64]| 10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).log10();
    let levels: Vec<f64> = (0..8).map(|i| level(strike(i))).collect();
    let spread = levels.iter().cloned().fold(f64::MIN, f64::max)
        - levels.iter().cloned().fold(f64::MAX, f64::min);
    // Not one of the seven repeats is a copy of the first strike...
    let first = strike(0);
    let mut distinct = 0;
    for i in 1..8 {
        let s = strike(i);
        let c: f64 = s.iter().zip(first).map(|(a, b)| a * b).sum();
        let e: f64 = (s.iter().map(|v| v * v).sum::<f64>()
            * first.iter().map(|v| v * v).sum::<f64>())
        .sqrt();
        let similarity = c / e;
        assert!(
            similarity < 0.9999,
            "strike {i} copies the first ({similarity})"
        );
        if similarity < 0.99 {
            distinct += 1;
        }
    }
    assert!(distinct >= 2, "{distinct} clearly different strikes");
    // ...and they stay one instrument: levels within 2 dB of each other.
    assert!(spread < 2.0, "{levels:?}");
    // The old Felt repeats itself exactly.
    let old = repetition(&builtin("lofi"), 64.0, &[], &options).unwrap();
    assert!(old["similarity_to_first"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s.as_f64().unwrap() > 0.999));
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn dampers_follow_the_key_the_top_rings_and_the_pedal_knob_lifts_them() {
    let options = Options::default();
    let piano = Definition::Json(dry(DEFINITION));
    let keys = [36.0, 60.0, 84.0, 96.0];
    let rows = damper(&piano, &keys, &rest(), &options).unwrap();
    let fall = |i: usize| f(&rows[i], "fall_250_350ms_db");
    // Bass rings longer than the middle, the middle than the treble.
    assert!(fall(0) > fall(1) && fall(1) > fall(2), "{rows}");
    assert!(fall(2) < -40.0, "{rows}");
    // Above the dampers the string keeps ringing.
    assert!(fall(3) > -12.0, "{rows}");
    let mut lifted = rest();
    lifted[3].1 = 1.0;
    let up = damper(&piano, &keys, &lifted, &options).unwrap();
    assert!(f(&up[1], "fall_250_350ms_db") > fall(1) + 6.0, "{up}");
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn the_pedal_knob_opens_the_strings() {
    let options = Options::default();
    let halo = Definition::Json(without_environment(DEFINITION));
    let at = |pedal: f64| {
        let mut m = rest();
        m[3].1 = pedal;
        m[4].1 = 0.0;
        pedal_halo(&halo, 60.0, &m, &options).unwrap()
    };
    let (closed, open) = (at(0.0), at(1.0));
    assert!(
        f(&open, "tail_vs_head_db") > f(&closed, "tail_vs_head_db") + 3.0,
        "{closed} {open}"
    );
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn the_image_stays_in_phase_across_the_keyboard() {
    let options = Options::default();
    let image =
        note_instrument_lab::piano::image(&Definition::Json(dry(DEFINITION)), &rest(), &options)
            .unwrap();
    let old = note_instrument_lab::piano::image(&builtin("lofi"), &[], &options).unwrap();
    let worst = |v: &Value| {
        v["correlation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_f64().unwrap())
            .fold(f64::MAX, f64::min)
    };
    // The old Felt went out of phase on some keys (-0.7 at C5).
    assert!(worst(&old) < -0.5);
    assert!(worst(&image) > 0.2, "{image}");
    let balance: Vec<f64> = image["balance_db"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_f64().unwrap())
        .collect();
    // The bass sits left of the treble (the player's seat).
    assert!(
        balance[..3].iter().sum::<f64>() > balance[8..].iter().sum::<f64>() + 6.0,
        "{balance:?}"
    );
}

#[test]
#[ignore = "historical sampled piano v2 comparison; requires external NOTE_PIANO_ASSETS"]
fn no_corner_is_a_dry_sample_and_velocity_changes_the_tone() {
    let options = Options::default();
    let piano = Definition::Json(DEFINITION.to_owned());
    let v1 = Definition::Json(DEFINITION_V1.to_owned());
    let v1_rest = [
        ("pad_x", 0.22),
        ("pad_y", 0.38),
        ("k1", 0.42),
        ("k2", 0.4),
        ("k3", 0.32),
    ];
    let old = fullness(&v1, &v1_rest, &options).unwrap();
    let old_clean = fullness(
        &v1,
        &[
            ("pad_x", 1.0),
            ("pad_y", 0.0),
            ("k1", 0.42),
            ("k2", 0.0),
            ("k3", 0.0),
        ],
        &options,
    )
    .unwrap();
    let rest = fullness(&piano, &rest(), &options).unwrap();
    let mut clean = rest_with(&[("pad_x", 1.0), ("pad_y", 0.0), ("k2", 0.0), ("k3", 0.0)]);
    let cleanest = fullness(&piano, &clean, &options).unwrap();
    clean.clear();
    // The open strings and the body ring on, even in the cleanest corner.
    assert!(
        f(&rest, "pedal_tail_db") > f(&old, "pedal_tail_db") + 6.0,
        "{rest} {old}"
    );
    assert!(
        f(&cleanest, "pedal_tail_db") > f(&old_clean, "pedal_tail_db") + 3.0,
        "{cleanest} {old_clean}"
    );
    // A fuller image than the first Piano at rest.
    assert!(
        f(&rest, "correlation") < f(&old, "correlation") - 0.15,
        "{rest} {old}"
    );
    // Harder playing changes the tone, not just the level.
    assert!(
        f(&rest, "velocity_harmonics_db") > f(&old, "velocity_harmonics_db") + 6.0,
        "{rest} {old}"
    );
}

fn rest_with(changes: &[(&'static str, f64)]) -> Vec<(&'static str, f64)> {
    let mut m = rest();
    for (k, v) in changes {
        m.iter_mut().find(|(n, _)| n == k).unwrap().1 = *v;
    }
    m
}
