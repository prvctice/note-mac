//! The stock suite's Electric piano and Clav through the app's engine path,
//! against the behaviours they were tuned to (see
//! `docs/instruments/electric-piano.md` and `clav.md`): the bark grows with velocity and turns
//! reedy along the pad, the damper lands at the key up without a click,
//! the tremolo swings the speakers in antiphase at the speed knob's rate;
//! the Clav's second partial leads, its pickup notch holds, its key-off
//! drops the note instead of adding a tone, Mute shortens it and the pad
//! moves it from thump to quack. Both play at pitch without aliasing.
use note_instrument_lab::analysis::fft;
use note_instrument_lab::signature::{aliasing, dry, measure_notes, range_phrase, NoteMeasure};
use note_instrument_lab::{render_phrase, Audio, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::PI;

fn suite(id: &str) -> String {
    note_instrument::suite(id).unwrap().to_owned()
}
fn voice(id: &str) -> Definition {
    Definition::Json(dry(&suite(id)))
}
fn with(mut phrase: Value, macros: Value) -> Phrase {
    phrase["controls"]["macros"] = macros;
    Phrase::from_value(&phrase).unwrap()
}
fn notes(def: &Definition, keys: &[u8], macros: Value) -> Vec<NoteMeasure> {
    let range = range_phrase(keys, &[0.3, 0.65, 1.0], 1.0);
    let value = json!({"tail": range.tail, "notes": range.notes.iter().map(|n| json!({
        "key": n.key, "velocity": n.velocity, "start": n.start, "duration": n.duration})).collect::<Vec<_>>()});
    let phrase = with(value, macros);
    measure_notes(
        &render_phrase(def, &phrase, &Options::default())
            .unwrap()
            .audio,
        &phrase,
    )
}
/// Harmonic n (2..) against the fundamental, dB.
fn over_h1(n: &NoteMeasure, h: usize) -> f64 {
    n.harmonics_db[h - 1] - n.harmonics_db[0]
}
/// Harmonics 2-5 together against the fundamental, dB.
fn upper(n: &NoteMeasure) -> f64 {
    let p: f64 = (2..=5).map(|h| 10f64.powf(over_h1(n, h) / 10.0)).sum();
    10.0 * p.log10()
}
fn mono(a: &Audio) -> Vec<f64> {
    a.left
        .iter()
        .zip(&a.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect()
}
fn power_spectrum(x: &[f64], from: usize, n: usize) -> Vec<f64> {
    let mut re: Vec<f64> = (0..n)
        .map(|i| {
            x.get(from + i).copied().unwrap_or(0.0)
                * (0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}
/// A mezzo-forte C4 held 1 s: (energy between the partials, 100-2000 Hz,
/// in the 43 ms after the key up against the whole note just before it;
/// the same between-partials energy against itself before the key up;
/// level 30-80 ms after the key up against the 50 ms before it).
fn key_off(def: &Definition, macros: Value) -> (f64, f64, f64) {
    let phrase = with(
        json!({"notes": [{"key": 60, "velocity": 0.65, "start": 0.0, "duration": 1.0}], "tail": 1.0}),
        macros,
    );
    let audio = render_phrase(def, &phrase, &Options::default())
        .unwrap()
        .audio;
    let n = measure_notes(&audio, &phrase);
    let x = mono(&audio);
    let rate = f64::from(audio.rate);
    let at = |s: f64| (s * rate) as usize;
    let f0 = 261.6256;
    let size = 2048;
    let bands = |from: f64| {
        let p = power_spectrum(&x, at(from), size);
        let bin = rate / size as f64;
        let (mut between, mut all) = (0.0, 0.0);
        for (k, v) in p.iter().enumerate() {
            let f = k as f64 * bin;
            all += v;
            if (100.0..2000.0).contains(&f) && (f - (f / f0).round() * f0).abs() > f0 / 4.0 {
                between += v;
            }
        }
        (
            10.0 * (between + 1e-30).log10(),
            10.0 * (all + 1e-30).log10(),
        )
    };
    let (after, _) = bands(1.0);
    let (before, whole) = bands(0.955);
    (after - whole, after - before, n[0].after_release_db)
}
/// The tremolo on a held chord with the full sound: (rate Hz, swing of L
/// and of R at that rate in dB peak to peak, L/R envelope correlation).
fn tremolo(macros: Value) -> (f64, f64, f64, f64) {
    tremolo_at(macros, None)
}
/// [`tremolo`], with the swings read at `rate` when given (else at the
/// strongest rate found).
fn tremolo_at(macros: Value, rate_hz: Option<f64>) -> (f64, f64, f64, f64) {
    let chord: Vec<Value> = [53, 57, 60, 64]
        .iter()
        .map(|k| json!({"key": k, "velocity": 0.6, "start": 0.0, "duration": 4.0}))
        .collect();
    let phrase = with(json!({"notes": chord, "tail": 0.3}), macros);
    let def = Definition::Json(suite("note-electric-piano"));
    let a = render_phrase(&def, &phrase, &Options::default())
        .unwrap()
        .audio;
    let rate = f64::from(a.rate);
    let hop = (0.01 * rate) as usize;
    let track = |c: &[f32]| -> Vec<f64> {
        let v: Vec<f64> = (rate as usize..(3.5 * rate) as usize)
            .step_by(hop)
            .map(|i| {
                let p: f64 = c[i..i + hop]
                    .iter()
                    .map(|s| f64::from(*s).powi(2))
                    .sum::<f64>()
                    / hop as f64;
                10.0 * (p + 1e-20).log10()
            })
            .collect();
        let m = v.len() as f64;
        let (mx, my) = ((m - 1.0) / 2.0, v.iter().sum::<f64>() / m);
        let sxy: f64 = v
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 - mx) * (y - my))
            .sum();
        let sxx: f64 = (0..v.len()).map(|i| (i as f64 - mx).powi(2)).sum();
        v.iter()
            .enumerate()
            .map(|(i, y)| y - (my + sxy / sxx * (i as f64 - mx)))
            .collect()
    };
    let (l, r) = (track(&a.left), track(&a.right));
    let dft = |t: &[f64], f: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in t.iter().enumerate() {
            let a = 2.0 * PI * f * i as f64 * 0.01;
            s += v * a.sin();
            c += v * a.cos();
        }
        4.0 * s.hypot(c) / t.len() as f64
    };
    let mut best = (0.0, 0.0);
    let mut f = 0.5;
    while f <= 15.0 {
        let p = dft(&l, f);
        if p > best.1 {
            best = (f, p);
        }
        f += 0.02;
    }
    if let Some(hz) = rate_hz {
        best = (hz, dft(&l, hz));
    }
    let corr = {
        let (ml, mr) = (
            l.iter().sum::<f64>() / l.len() as f64,
            r.iter().sum::<f64>() / r.len() as f64,
        );
        let (mut c, mut vl, mut vr) = (0.0, 0.0, 0.0);
        for (x, y) in l.iter().zip(&r) {
            c += (x - ml) * (y - mr);
            vl += (x - ml).powi(2);
            vr += (y - mr).powi(2);
        }
        c / (vl * vr).sqrt()
    };
    (best.0, dft(&l, best.0), dft(&r, best.0), corr)
}

/// Averages over four keys: a single harmonic of a single note moves a
/// few dB with where the chorus delay's slow comb sits when it is struck.
#[test]
fn the_electric_piano_barks_with_velocity_and_turns_reedy_along_the_pad() {
    let ep = voice("note-electric-piano");
    let keys = [40, 52, 64, 76];
    let rest = notes(&ep, &keys, json!({}));
    let bite = notes(&ep, &keys, json!({"pad_x": 1.0}));
    let mean = |set: &[NoteMeasure], v: usize, f: &dyn Fn(&NoteMeasure) -> f64| {
        (0..keys.len()).map(|k| f(&set[3 * k + v])).sum::<f64>() / keys.len() as f64
    };
    let h2 = |n: &NoteMeasure| over_h1(n, 2);
    let (soft, mid, hard) = (
        mean(&rest, 0, &upper),
        mean(&rest, 1, &upper),
        mean(&rest, 2, &upper),
    );
    let (rest_h2, bite_h2, bite_mid) = (
        mean(&rest, 1, &h2),
        mean(&bite, 1, &h2),
        mean(&bite, 1, &upper),
    );
    eprintln!("rest: harmonics 2-5 soft {soft:.1} mid {mid:.1} hard {hard:.1}, mf h2 {rest_h2:.1}; bite mf h2 {bite_h2:.1}, 2-5 {bite_mid:.1}");
    // Smooth at rest: a mezzo-forte note's second harmonic well under the
    // fundamental; digging in brings the bark.
    assert!(rest_h2 < -16.0, "{rest_h2}");
    assert!(hard > soft + 6.0, "{hard} vs {soft}");
    // Pushed to bite: the reed's nasal second harmonic and much more bark.
    assert!(bite_h2 > -14.0, "{bite_h2}");
    assert!(bite_mid > mid + 8.0, "{bite_mid} vs {mid}");
    // Velocity is expressive (the old Rhodes spans 9 dB soft to hard).
    let span = mean(&rest, 2, &|n| n.peak_db) - mean(&rest, 0, &|n| n.peak_db);
    assert!((12.0..22.0).contains(&span), "{span}");
}

#[test]
fn the_electric_piano_damper_thumps_without_a_click() {
    let ep = voice("note-electric-piano");
    // The Pedal at 0: the felt lands fully (at rest it is a little raised).
    let (vs_note, rise, after) = key_off(&ep, json!({"k2": 0.0}));
    // Noise between the partials rises at the key up (the felt), well
    // under the note, and the note is damped.
    assert!(rise > 4.0, "{rise}");
    assert!(vs_note < -25.0, "{vs_note}");
    assert!(after < -4.0, "{after}");
    for n in notes(&ep, &[29, 52, 76, 88], json!({})) {
        assert!(
            n.release_click_db <= 1.0,
            "{} {}: {}",
            n.key,
            n.velocity,
            n.release_click_db
        );
    }
}

#[test]
fn the_electric_piano_tremolo_swings_the_speakers_at_the_suitcases_rate() {
    // Full tremolo: the two sides swing in antiphase at the suitcase's
    // classic rate, 3.8 Hz (the knob that set it is the Pedal now).
    let (rate, l, r, corr) = tremolo(json!({"pad_y": 1.0}));
    assert!((rate - 3.8).abs() < 0.15, "{rate} Hz, expected 3.8");
    assert!(l > 6.0 && r > 6.0, "{l} {r}");
    assert!(corr < -0.5, "{corr}");
    // Dry: no swing at that rate (the tape's wow and the chorus still move
    // the level a little at their own rates).
    let (_, l, r, _) = tremolo_at(json!({"pad_y": 0.0}), Some(3.8));
    assert!(l < 1.0 && r < 1.0, "{l} {r}");
}

#[test]
fn the_clav_leads_with_its_second_partial_and_quacks_along_the_pad() {
    let clav = voice("note-clav");
    let rest = notes(&clav, &[40, 52, 64], json!({}));
    for n in &rest {
        // The second partial over the first (the Clavinet's signature) and
        // the pickup's notch at the fifth.
        assert!(
            over_h1(n, 2) > 1.5,
            "{} {}: {}",
            n.key,
            n.velocity,
            over_h1(n, 2)
        );
        assert!(
            n.harmonics_db[4] < n.harmonics_db[3] - 40.0,
            "{} {}",
            n.key,
            n.velocity
        );
    }
    let thump = notes(&clav, &[52], json!({"pad_x": 0.0}));
    let quack = notes(&clav, &[52], json!({"pad_x": 1.0}));
    assert!(over_h1(&quack[1], 2) > over_h1(&thump[1], 2) + 8.0);
    assert!(quack[1].centroid_early_hz > 1.5 * thump[1].centroid_early_hz);
}

#[test]
fn the_clav_key_off_drops_the_note_and_mute_shortens_it() {
    let clav = voice("note-clav");
    // The old Funk Clav's key-off tones rose to -9 dB of the note between
    // its partials; the damped drop stays far under it.
    let (vs_note, _, after) = key_off(&clav, json!({}));
    assert!(vs_note < -20.0, "{vs_note}");
    assert!(after < -5.0, "{after}");
    let open = notes(&clav, &[52], json!({"k2": 0.0}));
    let muted = notes(&clav, &[52], json!({"k2": 1.0}));
    assert!(muted[1].attack_to_body_db > open[1].attack_to_body_db + 15.0);
}

#[test]
fn both_play_at_pitch_without_aliasing() {
    let options = Options::default();
    for (id, macros) in [
        ("note-electric-piano", json!({})),
        ("note-electric-piano", json!({"pad_x": 1.0})),
        ("note-clav", json!({"pad_x": 1.0})),
    ] {
        let mut doc: Value = serde_json::from_str(&dry(&suite(id))).unwrap();
        for m in doc["macros"].as_array_mut().unwrap() {
            if let Some(v) = macros.get(m["name"].as_str().unwrap()) {
                m["default"] = v.clone();
            }
        }
        let def = Definition::Json(doc.to_string());
        let alias = aliasing(&def, 84, &options).unwrap();
        assert!(alias < -60.0, "{id} {macros}: {alias}");
        for n in notes(&def, &[36, 60, 84], json!({})) {
            let cents = 1200.0 * (n.harmonic_stretch[0]).log2();
            assert!(cents.abs() < 10.0, "{id} {}: {cents} cents", n.key);
        }
    }
}

/// No machine gun: eight strikes of C4 at the same velocity differ (the
/// per-note `rand` inputs move the strike, the bark, the knock and the
/// key-off) yet stay one instrument; and the same phrase renders the same
/// samples twice.
#[test]
fn repeated_strikes_differ_but_renders_repeat_exactly() {
    let options = Options::default();
    // (floor on the strike-to-strike spread of harmonics 2-4, ceiling on
    // the peak level's spread.) The Electric piano's level already moves
    // about 2.5 dB strike to strike without `rand` (its chorus delay's slow
    // comb, kept from the old Rhodes); the Clav has no motion of its own,
    // so its spread is the per-note variation alone.
    for (id, floor, ceiling) in [("note-clav", 0.5, 1.5), ("note-electric-piano", 0.5, 3.5)] {
        let def = voice(id);
        let strikes: Vec<Value> = (0..8)
            .map(|i| json!({"key": 60, "velocity": 0.7, "start": 1.1 * f64::from(i), "duration": 0.5}))
            .collect();
        let phrase = Phrase::from_value(&json!({"notes": strikes, "tail": 1.0})).unwrap();
        let a = render_phrase(&def, &phrase, &options).unwrap().audio;
        let b = render_phrase(&def, &phrase, &options).unwrap().audio;
        assert_eq!(a.left, b.left, "{id}: renders repeat bit for bit");
        assert_eq!(a.right, b.right);
        let n = measure_notes(&a, &phrase);
        // Spectral spread: harmonics 2-4 (relative to the strongest, dB)
        // and the early centroid, strike to strike.
        let range = |f: &dyn Fn(&NoteMeasure) -> f64| {
            let v: Vec<f64> = n.iter().map(f).collect();
            v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
        };
        let spectral = (1..4)
            .map(|h| range(&|m: &NoteMeasure| m.harmonics_db[h]))
            .fold(0.0, f64::max);
        let level = range(&|m: &NoteMeasure| m.peak_db);
        let centroid = range(&|m: &NoteMeasure| m.centroid_early_hz) / n[0].centroid_early_hz;
        eprintln!("{id}: harmonics spread {spectral:.2} dB, level spread {level:.2} dB, early centroid spread {:.1} %", 100.0 * centroid);
        assert!(
            spectral > floor,
            "{id}: strikes too alike ({spectral:.2} dB)"
        );
        // Musically consistent: the same note, within a dynamic step.
        assert!(level < ceiling, "{id}: level spread {level:.2} dB");
        assert!(centroid < 0.15, "{id}: centroid spread {centroid:.3}");
        // Every strike differs from every other somewhere.
        let rate = f64::from(a.rate);
        let seg = |i: usize| {
            let from = ((1.1 * i as f64 + 0.1) * rate) as usize;
            a.left[from..from + 4800].to_vec()
        };
        for i in 1..8 {
            assert_ne!(seg(0), seg(i), "{id}: strike {i} equals strike 0");
        }
    }
}
