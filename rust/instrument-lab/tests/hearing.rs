//! Synthetic known answers for note-relative auditory comparisons.
use note_instrument_lab::{
    hearing::{analyze, compare},
    Audio,
};
use std::f64::consts::TAU;

fn sound(rate: u32, seconds: f64, f: impl Fn(f64) -> (f64, f64)) -> Audio {
    let (left, right) = (0..(seconds * f64::from(rate)) as usize)
        .map(|i| {
            let (a, b) = f(i as f64 / f64::from(rate));
            (a as f32, b as f32)
        })
        .unzip();
    Audio { rate, left, right }
}

fn tone(t: f64) -> f64 {
    0.2 * (440.0 * TAU * t).sin()
}

#[test]
fn silence_empty_and_non_finite_are_unscored() {
    let valid = sound(44100, 0.5, |t| (tone(t), tone(t)));
    for bad in [
        sound(44100, 0.0, |_| (0.0, 0.0)),
        sound(44100, 0.25, |_| (1e-7, 0.0)),
        sound(44100, 0.25, |_| (f64::NAN, 1.0)),
        sound(0, 0.5, |_| (0.0, 0.0)),
    ] {
        assert!(analyze(&bad).silent);
        let diff = compare(&bad, &valid);
        assert!(!diff.valid);
        assert!(!diff.findings.is_empty());
        assert!(diff.to_json().get("distance").is_none());
        assert!(!compare(&valid, &bad).valid);
    }
}

#[test]
fn descriptions_keep_power_in_phase_inverted_stereo() {
    let mono = sound(48000, 0.7, |t| (tone(t), tone(t)));
    let reversed = sound(48000, 0.7, |t| (tone(t), -tone(t)));
    let p = analyze(&reversed);
    assert!((p.level_db + 16.99).abs() < 0.1, "{p:?}");
    assert!((p.brightness_hz - 440.0).abs() < 2.0);
    assert!(p.width > 0.999);
    assert!(p.widths[2].unwrap() > 0.999);
    assert!(p.widths[4].is_none());
    assert!(p.bands_db[2] > -0.1);
    assert!(p.flutter_db < 0.01);
    let c = compare(&reversed, &mono);
    // Spectral error is intentionally phase independent. Width is measured separately.
    assert!(c.valid && c.distance < 1e-8, "{c:?}");
    assert!(c.findings.iter().any(|s| s.contains("side energy")));
}

#[test]
fn gain_and_leading_silence_do_not_count_as_tonal_errors() {
    let m = sound(44100, 0.6, |t| (tone(t), tone(t)));
    let mut r = m.clone();
    for ch in [&mut r.left, &mut r.right] {
        ch.iter_mut().for_each(|x| *x *= 0.5);
        ch.splice(0..0, vec![0.0; 4410]);
    }
    let delta = compare(&r, &m);
    assert!(delta.valid);
    assert!((delta.level_db + 6.0206).abs() < 0.001, "{delta:?}");
    assert!((delta.onset_ms - 100.0).abs() < 0.001);
    assert!(delta.distance < 1e-6);
    assert!(delta.missing_share < 1e-6);
    assert!(delta.windows.iter().all(|d| d.unwrap() < 1e-6));
    assert_eq!(delta.to_json()["distance"], 0.0);
}

#[test]
fn localizes_a_missing_treble_layer_and_slower_attack() {
    let reference = sound(48000, 0.8, |t| {
        let x = tone(t) + 0.1 * (TAU * t * 7000.0).sin();
        (x, x)
    });
    let render = sound(48000, 0.8, |t| {
        let x = tone(t) * (t / 0.1).min(1.0);
        (x, x)
    });
    let c = compare(&render, &reference);
    assert!(
        c.valid && c.distance > 0.2 && c.missing_share > 0.15,
        "{c:?}"
    );
    assert!(
        c.findings
            .iter()
            .any(|s| s.starts_with("Less energy") && s.contains("sustain")),
        "{c:?}"
    );
    assert!(c.findings.iter().any(|s| s.contains("longer")));
    assert!((c.render.attack_ms - 80.0).abs() < 2.0);
    assert!(c.reference.high_db - c.render.high_db > 30.0);
}

#[test]
fn tracks_rapid_changes_during_sustain_and_a_cut_tail() {
    let smooth = sound(48000, 1.0, |t| (tone(t), tone(t)));
    let pulse = sound(48000, 1.0, |t| {
        let y = if t > 0.3 && t % 0.08 < 0.04 {
            0.0
        } else {
            tone(t)
        };
        (y, y)
    });
    assert!(analyze(&pulse).flutter_db > 1.5);
    let short = sound(48000, 0.5, |t| (tone(t), tone(t)));
    let c = compare(&short, &smooth);
    assert!(c.windows[0].unwrap() < 0.01);
    assert!(c.windows[2].unwrap() > 0.5, "{c:?}");
    assert!(c.missing_share > 0.4);
}

#[test]
fn later_modulation_does_not_set_the_attack_peak() {
    let a = sound(44100, 0.7, |t| {
        let x = tone(t)
            * (t / 0.01).min(1.0)
            * if t > 0.09 { 1.4 } else { 1.0 }
            * if t > 0.45 { 1.6 } else { 1.0 };
        (x, x)
    });
    let p = analyze(&a);
    assert!((p.attack_ms - 8.0).abs() < 2.0, "{p:?}");
}

#[test]
fn nearby_loud_tone_masks_a_weak_partial_more_than_a_distant_one() {
    let main = sound(48000, 0.7, |t| (tone(t), tone(t)));
    let with = |hz: f64| {
        sound(48000, 0.7, |t| {
            let x = tone(t) + 0.001 * (TAU * t * hz).sin();
            (x, x)
        })
    };
    let masked = compare(&main, &with(560.0));
    let separate = compare(&main, &with(4500.0));
    assert!(
        masked.distance < 0.2 * separate.distance,
        "{masked:?} {separate:?}"
    );
    assert!(masked.missing_share < separate.missing_share);
    assert!(masked.findings.is_empty());
}

#[test]
fn corresponding_notes_can_have_different_sample_rates() {
    let a = sound(44100, 0.7, |t| (tone(t), tone(t)));
    let b = sound(48000, 0.7, |t| (tone(t), tone(t)));
    let c = compare(&a, &b);
    assert!(c.valid && c.distance < 0.08, "{c:?}");
    assert!(c.findings.is_empty(), "{c:?}");
}
