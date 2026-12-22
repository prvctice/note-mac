//! Bells (`note-bells`) through the app's engine path, against what a
//! vibraphone, a celesta and glass bars do (see `docs/instruments/bells.md`).
use note_instrument_lab::bells::{
    self, damper, motor, partials, shared_phase, strike, t60, with_macros, DEFINITION,
};
use note_instrument_lab::signature::{aliasing, dry, measure_notes, range_phrase};
use note_instrument_lab::{analysis, render_phrase, Definition, Options, Phrase};
use serde_json::{json, Value};

fn full() -> Definition {
    Definition::Json(DEFINITION.to_owned())
}
fn voice() -> Definition {
    Definition::Json(dry(DEFINITION))
}
fn attitude() -> Definition {
    let mut v: Value = serde_json::from_str(DEFINITION).unwrap();
    v.as_object_mut().unwrap().remove("environment");
    Definition::Json(v.to_string())
}
fn at(changes: &[(&'static str, f64)]) -> Vec<(&'static str, f64)> {
    bells::MACROS
        .iter()
        .map(|m| {
            (
                *m,
                changes
                    .iter()
                    .find(|(n, _)| n == m)
                    .map_or(bells::default(m), |c| c.1),
            )
        })
        .collect()
}
fn ratio_level(p: &Value, ratio: f64) -> Option<f64> {
    p.as_array()
        .unwrap()
        .iter()
        .find(|q| (q["ratio"].as_f64().unwrap() / ratio - 1.0).abs() < 0.01)
        .and_then(|q| q["db"].as_f64())
}

#[test]
fn bells_plays_at_pitch_across_its_range_struck_and_bloomed() {
    let options = Options::default();
    let keys = [53u8, 60, 67, 74, 81, 89, 96];
    for pad_x in [0.0, 0.36, 1.0] {
        let range = range_phrase(&keys, &[0.65], 1.0);
        let mut value = json!({"notes": range.notes.iter().map(|n| json!({"key": n.key, "velocity": n.velocity, "start": n.start, "duration": n.duration})).collect::<Vec<_>>(), "tail": 1.0});
        value = with_macros(value, &at(&[("pad_x", pad_x)]));
        let phrase = Phrase::from_value(&value).unwrap();
        let notes = measure_notes(
            &render_phrase(&voice(), &phrase, &options).unwrap().audio,
            &phrase,
        );
        for n in &notes {
            let cents = 1200.0 * n.harmonic_stretch[0].log2();
            assert!(
                cents.abs() < 10.0,
                "pad_x {pad_x} key {}: {cents:.1} cents",
                n.key
            );
            assert!(
                n.release_click_db <= 1.0,
                "pad_x {pad_x} key {}: click",
                n.key
            );
        }
    }
    assert!(aliasing(&voice(), 96, &options).unwrap() < -60.0);
}

#[test]
fn the_struck_end_is_a_vibraphone_bar_and_the_middle_a_free_bar() {
    let options = Options::default();
    // An undercut vibraphone bar: 1 : 4 : ~9.9 (Fletcher and Rossing).
    let struck = partials(&voice(), &at(&[("pad_x", 0.0)]), 60.0, &options).unwrap();
    assert!(ratio_level(&struck, 4.0).unwrap() > -20.0, "{struck}");
    assert!(ratio_level(&struck, 9.92).is_some(), "{struck}");
    assert!(ratio_level(&struck, 2.756).is_none(), "{struck}");
    // Celesta and glass: a free-free bar's 1 : 2.756 : 5.404 : 8.933.
    let glass = partials(&voice(), &at(&[("pad_x", 0.36)]), 60.0, &options).unwrap();
    for r in [2.756, 5.404, 8.933] {
        assert!(ratio_level(&glass, r).is_some(), "{r}: {glass}");
    }
    assert!(ratio_level(&glass, 4.0).is_none(), "{glass}");
}

#[test]
fn decay_and_the_mallet_change_the_bars_as_their_names_say() {
    let options = Options::default();
    let short = t60(&voice(), &at(&[("k2", 0.0)]), 65.0, &options).unwrap();
    let rest = t60(&voice(), &at(&[]), 65.0, &options).unwrap();
    let long = t60(&voice(), &at(&[("k2", 1.0)]), 65.0, &options).unwrap();
    assert!(
        short < rest && rest < long && long / short > 4.0,
        "{short} {rest} {long}"
    );
    // Low bars ring longer than high ones.
    let high = t60(&voice(), &at(&[]), 89.0, &options).unwrap();
    assert!(rest > 1.3 * high, "{rest} {high}");
    // A hard mallet struck hard is far brighter than a soft one; playing
    // harder brightens more with the hard mallet.
    let (soft_mallet, _) = strike(&voice(), &at(&[("k1", 0.0)]), 1.0, &options).unwrap();
    let (hard_mallet, _) = strike(&voice(), &at(&[("k1", 1.0)]), 1.0, &options).unwrap();
    assert!(
        hard_mallet > 1.5 * soft_mallet,
        "{soft_mallet} {hard_mallet}"
    );
    let (gentle, quiet) = strike(&voice(), &at(&[]), 0.3, &options).unwrap();
    let (firm, loud) = strike(&voice(), &at(&[]), 1.0, &options).unwrap();
    assert!(
        firm > 1.15 * gentle && loud - quiet > 12.0,
        "{gentle} {firm} {quiet} {loud}"
    );
}

#[test]
fn the_motor_turns_one_shaft_and_works_the_fundamental() {
    let options = Options::default();
    let m = motor(&attitude(), &at(&[("pad_x", 0.0)]), 65.0, &options).unwrap();
    let fundamental = m["fundamental_swing_db"].as_f64().unwrap();
    let fourth = m["fourth_partial_swing_db"].as_f64().unwrap();
    assert!(fundamental > 4.5 && fourth < 0.5 * fundamental, "{m}");
    assert!((m["rate_hz"].as_f64().unwrap() - 4.4).abs() < 0.6, "{m}");
    // Up (shimmer) spins it faster.
    let fast = motor(
        &attitude(),
        &at(&[("pad_x", 0.0), ("pad_y", 1.0)]),
        65.0,
        &options,
    )
    .unwrap();
    assert!(fast["rate_hz"].as_f64().unwrap() > 5.5, "{fast}");
    // One rotation for every note; the old vibraphone's voice LFOs do not
    // line up.
    let ours = shared_phase(&attitude(), &at(&[("pad_x", 0.0)]), &options).unwrap();
    let old = shared_phase(&Definition::from_arg("vibraphone").unwrap(), &[], &options).unwrap();
    assert!(ours < 0.1 && old > 0.2, "{ours} {old}");
}

#[test]
fn struck_notes_are_damped_and_the_bloom_rings_on() {
    let options = Options::default();
    let struck = damper(&voice(), &at(&[("pad_x", 0.0)]), &options).unwrap();
    let bloom = damper(&voice(), &at(&[("pad_x", 1.0)]), &options).unwrap();
    assert!(struck < -6.0 && bloom > -3.0, "{struck} {bloom}");
}

#[test]
fn space_and_shimmer_open_the_sound_and_a_loud_chord_stays_under_the_ceiling() {
    let options = Options::default();
    let chord = |macros: &[(&str, f64)]| {
        let notes: Vec<Value> = [41, 53, 60, 64, 67, 71, 74, 79]
            .iter()
            .map(|k| json!({"key": k, "velocity": 1.0, "start": 0.0, "duration": 1.5}))
            .collect();
        let p =
            Phrase::from_value(&with_macros(json!({"notes": notes, "tail": 3.0}), macros)).unwrap();
        render_phrase(&full(), &p, &options).unwrap().audio
    };
    let tail = |a: &note_instrument_lab::Audio| {
        let rate = a.rate as usize;
        let r = |from: usize, to: usize| {
            let p: f64 = a.left[from..to]
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum::<f64>()
                / (to - from) as f64;
            10.0 * (p + 1e-20).log10()
        };
        r(rate * 2, rate * 3) - r(0, rate)
    };
    let room = chord(&at(&[("k3", 0.0)]));
    let hall = chord(&at(&[("k3", 1.0)]));
    assert!(
        tail(&hall) > tail(&room) + 6.0,
        "{} {}",
        tail(&room),
        tail(&hall)
    );
    let wide = |a: &note_instrument_lab::Audio| note_instrument_lab::signature::stereo(a).0;
    let close = chord(&at(&[("pad_y", 0.0)]));
    let shimmer = chord(&at(&[("pad_y", 1.0)]));
    assert!(
        wide(&shimmer) < wide(&close) - 0.1,
        "{} {}",
        wide(&close),
        wide(&shimmer)
    );
    for macros in [
        at(&[]),
        at(&[
            ("pad_x", 1.0),
            ("pad_y", 1.0),
            ("k1", 1.0),
            ("k2", 1.0),
            ("k3", 1.0),
        ]),
        at(&[("pad_x", 0.0), ("k1", 1.0)]),
    ] {
        let a = chord(&macros);
        let tp = analysis::true_peak_db(&a.left, &a.right);
        assert!(tp < -1.0, "{macros:?}: {tp:.2} dBTP");
    }
}
