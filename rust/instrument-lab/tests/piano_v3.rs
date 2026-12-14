//! The stock Piano (the resonator piano, version 3 on), through the app's
//! engine path: a crescendo rises with no seam and brightens; repeated
//! strikes differ (each its own knock noise) and keep one level; the
//! dampers stop every damped key within a third of a second, the top keys
//! ring, and the Pedal knob lifts them; the Hammer brightens while the
//! music's loudness holds; the bass sits in the middle (version 5); and at rest the ballad
//! is as loud as version 2's (within 1 dB). `compare`'s "v3" rows are the
//! current resonator definition.
use note_instrument_lab::piano::{
    compare, damper, default, piano_dry, repetition, steady, velocity, DEFINITION, MACROS,
};
use note_instrument_lab::render::Definition;
use note_instrument_lab::signature::dry;
use note_instrument_lab::Options;
use serde_json::Value;

fn rest() -> Vec<(&'static str, f64)> {
    MACROS.iter().map(|m| (*m, default(m))).collect()
}
fn with(changes: &[(&'static str, f64)]) -> Vec<(&'static str, f64)> {
    let mut m = rest();
    for (k, v) in changes {
        m.iter_mut().find(|(n, _)| n == k).unwrap().1 = *v;
    }
    m
}
fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap()
}

#[test]
fn a_crescendo_rises_without_a_seam_and_brightens() {
    let options = Options::default();
    let piano = Definition::Json(steady(&dry(DEFINITION)));
    // How much brighter the loudest strike is than the softest (the
    // sweep's centroid over its first 60 ms, mono): what the reference's
    // own layers 1 and 16 do, less a margin (docs/piano/LIVE.md, pass 7).
    // C2: 143 -> 264 Hz, 1.85x. C4: 388 -> 514 Hz, 1.32x: a C4 does not get
    // 1.5x brighter in its first 60 ms, so 1.5 there asked for more than the
    // instrument does.
    for (key, brighter) in [(36.0, 1.5), (60.0, 1.25)] {
        let v = velocity(&piano, key, &rest(), &options).unwrap();
        // The fitted velocity law: no layers, so no dips and no jumps.
        assert!(f(&v, "largest_dip_db") < 0.5, "{key}: {v}");
        assert!(f(&v, "largest_level_step_db") < 1.5, "{key}: {v}");
        assert!(f(&v, "range_db") > 10.0, "{key}: {v}");
        assert!(f(&v, "brightness_ratio") > brighter, "{key}: {v}");
    }
}

#[test]
fn repeated_strikes_differ_and_keep_one_level() {
    let options = Options::default();
    let r = repetition(&piano_dry(), 64.0, &rest(), &options).unwrap();
    let similarity: Vec<f64> = r["similarity_to_first"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_f64().unwrap())
        .collect();
    // Each strike's knock is its own noise (seeded by its onset): no copy.
    assert!(similarity.iter().all(|s| *s < 0.99999), "{r}");
    assert!(f(&r, "level_spread_db") < 1.0, "{r}");
}

#[test]
fn the_dampers_stop_the_strings_the_top_rings_and_the_pedal_lifts_them() {
    let options = Options::default();
    let keys = [36.0, 60.0, 84.0, 96.0];
    // The felts resting (Pedal 0): the natural damping the reference's
    // key ups show (the knob's default is a light pedal, problem 12).
    let rows = damper(&piano_dry(), &keys, &with(&[("k2", 0.0)]), &options).unwrap();
    let fall = |rows: &Value, i: usize| f(&rows[i], "fall_250_350ms_db");
    // The fitted felt (LIVE.md problem 11): the reference's key ups fall
    // 10 dB in 0.13-0.27 s and 20 in 0.27-0.51 s; so -12 dB or more by
    // 0.25-0.35 s (it was -30, M5's felt, 2-4 times too fast).
    for i in 0..3 {
        assert!(fall(&rows, i) < -12.0, "{rows}");
    }
    // Above the dampers (key 89 up) the string keeps ringing.
    assert!(fall(&rows, 3) > -12.0, "{rows}");
    let lifted = damper(&piano_dry(), &keys, &with(&[("k2", 1.0)]), &options).unwrap();
    for i in 0..3 {
        assert!(fall(&lifted, i) > -6.0, "{lifted}");
    }
    let half = damper(&piano_dry(), &keys, &with(&[("k2", 0.8)]), &options).unwrap();
    assert!(fall(&half, 1) > fall(&rows, 1) + 6.0, "{half}");
}

/// The share of energy above 2 kHz in the first `secs` (dB, both
/// channels) and the integrated loudness.
fn top_and_loudness(s: &note_instrument_lab::piano_study::Signal, secs: f64) -> (f64, f64) {
    use note_instrument_lab::analysis::{fft, integrated_loudness};
    let (n, rate) = (4096, 48000.0);
    let end = ((secs * rate) as usize).min(s.left.len());
    let (mut all, mut top) = (0.0, 0.0);
    let mut at = 0;
    while at + n <= end {
        for ch in [&s.left, &s.right] {
            let mut re: Vec<f64> = (0..n)
                .map(|i| ch[at + i] * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()))
                .collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im);
            for k in 1..n / 2 {
                let e = re[k] * re[k] + im[k] * im[k];
                all += e;
                if k as f64 * rate / n as f64 >= 2000.0 {
                    top += e;
                }
            }
        }
        at += n / 2;
    }
    let l: Vec<f32> = s.left.iter().map(|v| *v as f32).collect();
    let r: Vec<f32> = s.right.iter().map(|v| *v as f32).collect();
    (
        10.0 * (top / all).log10(),
        integrated_loudness(&l, &r, rate).unwrap(),
    )
}

/// The Hammer knob voices the felt (LIVE.md pass 10): its static stiffness
/// a quarter to four times the fitted, at fixed loudness. At C4 (velocity
/// 0.6, the dry voice) the share of energy above 2 kHz rises 6 dB or more
/// from the knob's soft end to its hard end while the loudness stays within
/// 1.5 LU. (This replaces a 1.5x spectral centroid: no felt stiffness in
/// the simulation moves C4's centroid that far at fixed loudness, x1.10 for
/// a sixteenfold stiffness, because the fundamental and the low partials
/// that set the centroid are held by construction; the bound asked for a
/// louder top, not a harder felt.)
#[test]
fn the_hammer_brightens_without_getting_louder() {
    use note_instrument_lab::piano_app::{app, Music};
    let options = Options::default();
    let piano = steady(&dry(DEFINITION));
    let music = Music {
        id: "c4",
        label: "C4",
        dynamic: "0.6",
        notes: vec![(60.0, 0.6, 0.05, 1.5)],
        pedal: Vec::new(),
        tail: 0.3,
    };
    let at = |k1: f64| top_and_loudness(&app(&piano, &music, &with(&[("k1", k1)]), &options).unwrap(), 1.5);
    let ((soft_top, soft_lufs), (hard_top, hard_lufs)) = (at(0.0), at(1.0));
    assert!(hard_top - soft_top >= 6.0, "{soft_top} {hard_top}");
    assert!((hard_lufs - soft_lufs).abs() <= 1.5, "{soft_lufs} {hard_lufs}");
}

/// Version 5 centres the low end (`docs/piano/M10.md`): the recordings'
/// spaced pair put the bass keys' low partials left and out of phase,
/// which swam on headphones; now the lowest keys sit in the middle.
#[test]
fn the_bass_sits_in_the_middle() {
    let options = Options::default();
    let image = note_instrument_lab::piano::image(&piano_dry(), &rest(), &options).unwrap();
    let balance: Vec<f64> = image["balance_db"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_f64().unwrap())
        .collect();
    assert!(balance[..3].iter().all(|b| b.abs() < 1.5), "{balance:?}");
}

#[test]
fn at_rest_it_is_as_loud_as_version_two_and_the_hammer_keeps_the_loudness() {
    let options = Options::default();
    let c = compare(&options).unwrap();
    let rest = &c["rest"];
    let lufs = |name: &str| f(&c[name]["v3"], "ballad_lufs");
    // docs/piano/M8.md records the original sampled piano at -19.9 LUFS.
    // Supplying its external bank also rerenders that version directly.
    let sampled_rest = rest["v2"]["ballad_lufs"].as_f64().unwrap_or(-19.9);
    let d = lufs("rest") - sampled_rest;
    assert!(d.abs() < 1.0, "{rest}");
    for end in ["k1=0", "k1=1"] {
        assert!((lufs(end) - lufs("rest")).abs() < 1.0, "{end}: {}", c[end]);
    }
    for (name, row) in c.as_object().unwrap() {
        assert!(f(&row["v3"], "ballad_true_peak_db") < -1.0, "{name}: {row}");
    }
}
