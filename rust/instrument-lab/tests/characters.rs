//! The signature characters on built-in instruments, through
//! `render_phrase` (the app's renderer, plans and mixer): each measures as
//! it is meant to sound, with sensible levels and no clipping.
mod support;
use note_instrument::chain::{character, ApplyMode};
use note_instrument::{apply_character, bundled};
use note_instrument_lab::{render_phrase, Definition, Phrase, PhraseRender};
use std::f64::consts::TAU;

const RATE: f64 = 48000.0;

/// `base` as a custom definition with the named characters applied.
fn dressed(base: &str, characters: &[&str]) -> Definition {
    let mut json = bundled(base).unwrap().replacen(
        &format!("\"id\": \"{base}\""),
        &format!("\"id\": \"{base}_dressed\""),
        1,
    );
    for id in characters {
        json = apply_character(&json, character(id).unwrap(), ApplyMode::Replace).unwrap();
    }
    Definition::Json(json)
}
fn plain(base: &str) -> Definition {
    dressed(base, &[])
}
fn render(definition: &Definition, phrase: &str) -> PhraseRender {
    render_phrase(
        definition,
        &Phrase::from_json(phrase).unwrap(),
        &support::sampled_options(),
    )
    .unwrap()
}
fn mono(r: &PhraseRender) -> Vec<f64> {
    r.audio
        .left
        .iter()
        .zip(&r.audio.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect()
}
fn window(x: &[f64], t0: f64, t1: f64) -> &[f64] {
    &x[((t0 * RATE) as usize).min(x.len())..((t1 * RATE) as usize).min(x.len())]
}
fn rms_db(x: &[f64]) -> f64 {
    10.0 * (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64)
        .max(1e-30)
        .log10()
}
/// An 8th-order high-pass (steep, so energy below `hz` does not leak in).
fn highpassed(x: &[f64], hz: f64) -> Vec<f64> {
    let c = note_dsp::biquad::Coefficients::rbj(
        note_dsp::biquad::Kind::Highpass,
        RATE,
        hz,
        std::f64::consts::FRAC_1_SQRT_2,
        0.0,
    )
    .unwrap();
    let mut f = [note_dsp::biquad::Biquad::new(c); 4];
    x.iter()
        .map(|v| {
            let mut y = *v as f32;
            for s in f.iter_mut() {
                y = s.process(y);
            }
            f64::from(y)
        })
        .collect()
}
fn lowpassed(x: &[f32], hz: f64) -> Vec<f64> {
    let c = note_dsp::biquad::Coefficients::rbj(
        note_dsp::biquad::Kind::Lowpass,
        RATE,
        hz,
        std::f64::consts::FRAC_1_SQRT_2,
        0.0,
    )
    .unwrap();
    let (mut a, mut b) = (
        note_dsp::biquad::Biquad::new(c),
        note_dsp::biquad::Biquad::new(c),
    );
    x.iter()
        .map(|v| f64::from(b.process(a.process(*v))))
        .collect()
}
/// Energy above `hz` relative to all (dB) between `t0` and `t1` (the
/// whole signal is filtered first, so the window's edges add nothing).
fn top_db(x: &[f64], hz: f64, t0: f64, t1: f64) -> f64 {
    rms_db(window(&highpassed(x, hz), t0, t1)) - rms_db(window(x, t0, t1))
}
/// RT60 of the decay after `from` seconds: the Schroeder curve's -5 to
/// -25 dB slope, times three.
fn rt60(x: &[f64], from: f64) -> f64 {
    let tail = window(x, from, x.len() as f64 / RATE);
    let mut edc = vec![0.0; tail.len()];
    let mut acc = 0.0;
    for i in (0..tail.len()).rev() {
        acc += tail[i] * tail[i];
        edc[i] = acc;
    }
    let level = |i: usize| 10.0 * (edc[i] / edc[0]).log10();
    let a = (0..tail.len()).find(|&i| level(i) < -5.0).unwrap();
    let b = (0..tail.len()).find(|&i| level(i) < -25.0).unwrap();
    (b - a) as f64 / RATE * 3.0
}
/// `phrase` with chain parameters set directly (`"id": value` pairs).
fn with_parameters(phrase: &str, parameters: &str) -> String {
    phrase.replacen(
        "{\"tail\"",
        &format!("{{\"controls\": {{\"parameters\": {{{parameters}}}}}, \"tail\""),
        1,
    )
}
fn crest_db(x: &[f64]) -> f64 {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    20.0 * peak.log10() - rms_db(x)
}
struct Level {
    lufs: f64,
    true_peak: f64,
}
fn level(r: &PhraseRender) -> Level {
    Level {
        lufs: r.report.analysis.integrated_lufs.unwrap(),
        true_peak: r.report.analysis.true_peak_db,
    }
}
fn sane(name: &str, r: &PhraseRender, dry: &PhraseRender, spread: f64) {
    let (a, b) = (level(r), level(dry));
    println!(
        "  {name}: {:.1} LUFS (dry {:.1}), true peak {:.1} dBTP",
        a.lufs, b.lufs, a.true_peak
    );
    assert!(a.true_peak < -1.0, "{name} clips: {:.2} dBTP", a.true_peak);
    assert!(
        (-36.0..-12.0).contains(&a.lufs),
        "{name}: {:.1} LUFS",
        a.lufs
    );
    assert!(
        (a.lufs - b.lufs).abs() < spread,
        "{name}: {:.1} LUFS vs dry {:.1}",
        a.lufs,
        b.lufs
    );
    assert_eq!(r.report.refused_notes, 0);
}

const CHORDS: &str = r#"{"tail": 2.5, "notes": [
  {"key": 48, "velocity": 0.7, "start": 0.0, "duration": 1.2},
  {"key": 60, "velocity": 0.7, "start": 0.0, "duration": 1.2},
  {"key": 64, "velocity": 0.65, "start": 0.0, "duration": 1.2},
  {"key": 67, "velocity": 0.65, "start": 0.0, "duration": 1.2},
  {"key": 53, "velocity": 0.75, "start": 1.4, "duration": 1.0},
  {"key": 65, "velocity": 0.7, "start": 1.4, "duration": 1.0},
  {"key": 69, "velocity": 0.7, "start": 1.4, "duration": 1.0},
  {"key": 72, "velocity": 0.65, "start": 1.4, "duration": 1.0},
  {"key": 76, "velocity": 0.6, "start": 2.6, "duration": 0.3},
  {"key": 79, "velocity": 0.6, "start": 2.9, "duration": 0.3}
]}"#;
/// A short stab, then six seconds of tail (decay times).
const STAB: &str = r#"{"tail": 7.0, "notes": [
  {"key": 60, "velocity": 0.8, "start": 0.0, "duration": 0.08},
  {"key": 64, "velocity": 0.8, "start": 0.0, "duration": 0.08}
]}"#;

#[test]
fn environments_set_the_decay_in_order_and_the_plate_lengthens_it() {
    let mut table = Vec::new();
    for base in ["rhodes", "glass", "piano"] {
        let dry = render(&plain(base), STAB);
        let dry_rt = rt60(&mono(&dry), 0.3);
        let mut times = Vec::new();
        for env in [
            "close-and-dry",
            "small-wood-room",
            "seventies-plate",
            "big-hall",
            "cathedral",
        ] {
            let r = render(&dressed(base, &[env]), STAB);
            let t = rt60(&mono(&r), 0.3);
            // A stab and a seven-second tail: integrated loudness mostly
            // measures how long the tail is (the gate counts its blocks),
            // so it may fall well under the dry stab's. The stab itself
            // keeps its level.
            sane(&format!("{base} + {env}"), &r, &dry, 8.0);
            let stab = |x: &[f64]| rms_db(window(x, 0.0, 0.12));
            let (sd, sr) = (stab(&mono(&dry)), stab(&mono(&r)));
            assert!(
                (sr - sd).abs() < 2.5,
                "{base} + {env}: the stab {sr:.1} dB vs dry {sd:.1}"
            );
            times.push(t);
            table.push(format!(
                "{base:<7} {env:<16} RT60 {t:.2} s (dry {dry_rt:.2} s)"
            ));
        }
        // Close and dry barely adds; a wood room adds a little; the plate
        // and the hall seconds; the cathedral most.
        assert!(
            times[0] < dry_rt + 0.6,
            "{base}: close-and-dry {:.2} vs dry {dry_rt:.2}",
            times[0]
        );
        assert!(
            times[0] < times[1]
                && times[1] < times[2]
                && times[1] < times[3]
                && times[3] < times[4],
            "{base}: {times:?}"
        );
        assert!(
            times[2] > dry_rt + 1.0 && times[2] > 1.5,
            "{base}: plate RT60 {:.2} vs dry {dry_rt:.2}",
            times[2]
        );
        assert!(times[4] > 3.5, "{base}: cathedral {:.2}", times[4]);
    }
    for line in table {
        println!("{line}");
    }
}

#[test]
fn far_and_vast_move_a_rendered_environment() {
    // The plate on the Rhodes: far raises the reverb ratio, vast the RT60.
    let at = |x: f64, y: f64| -> (f64, f64) {
        let phrase = STAB.replacen(
            "{\"tail\"",
            &format!("{{\"controls\": {{\"environment\": {{\"x\": {x}, \"y\": {y}}}}}, \"tail\""),
            1,
        );
        let r = render(&dressed("rhodes", &["seventies-plate"]), &phrase);
        let x = mono(&r);
        (
            rms_db(window(&x, 0.6, 3.0)) - rms_db(window(&x, 0.0, 0.3)),
            rt60(&x, 0.3),
        )
    };
    let near = at(0.0, 0.5);
    let far = at(1.0, 0.5);
    let small = at(0.5, 0.0);
    let vast = at(0.5, 1.0);
    println!(
        "plate: tail ratio {:.1} -> {:.1} dB (far), RT60 {:.2} -> {:.2} s (vast)",
        near.0, far.0, small.1, vast.1
    );
    assert!(far.0 > near.0 + 4.0);
    assert!(vast.1 > small.1 + 0.8);
}

#[test]
fn the_worn_cassette_darkens_wobbles_and_hisses() {
    // The tape's band limit is measured with its hiss set off (hiss is
    // broadband and would brighten the measure); the hiss on its own.
    let quiet = with_parameters(CHORDS, r#""attitude.deck.hiss_db": -120"#);
    let worn_out = quiet.replacen(
        "\"controls\": {",
        "\"controls\": {\"attitude\": {\"x\": 1, \"y\": 0.35}, ",
        1,
    );
    for base in ["piano", "glass", "rhodes"] {
        let dry = render(&plain(base), CHORDS);
        let worn = render(&dressed(base, &["worn-cassette"]), CHORDS);
        sane(&format!("{base} + worn-cassette"), &worn, &dry, 3.0);
        let band = render(&dressed(base, &["worn-cassette"]), &quiet);
        let worn_out = mono(&render(&dressed(base, &["worn-cassette"]), &worn_out));
        let (d, w) = (mono(&dry), mono(&band));
        let top = |x: &[f64]| top_db(x, 5000.0, 0.1, 1.1);
        let centroid = |r: &PhraseRender| {
            let v: Vec<f64> = r.report.analysis.centroid_hz[2..20]
                .iter()
                .flatten()
                .copied()
                .collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        // The gap after the last note's release: the instrument has
        // faded; the cassette's hiss is still under it (it follows the
        // music for 1.5 s).
        let gap = |x: &[f64]| rms_db(window(x, 4.4, 4.7));
        let hiss = mono(&worn);
        println!(
            "  {base}: >5 kHz {:.1} -> {:.1} dB, centroid {:.0} -> {:.0} Hz (hiss off), gap {:.1} -> {:.1} dBFS",
            top(&d), top(&w), centroid(&dry), centroid(&band), gap(&d), gap(&hiss)
        );
        // Glass and Rhodes have almost nothing above 5 kHz to lose (their
        // added tape harmonics outweigh it): the band limit is asserted
        // where there is a top, the hiss everywhere. At its default wear
        // the cassette is a worn Type I (-3 dB near 8 kHz), whose tape
        // harmonics give back what it takes above 5 kHz on a piano; fully
        // worn it is clearly darker.
        // Fully worn, measured above 8 kHz where the loss bites.
        let air = |x: &[f64]| top_db(x, 8000.0, 0.1, 1.1);
        println!(
            "  {base}: >8 kHz fully worn {:.1} dB (dry {:.1})",
            air(&worn_out),
            air(&d)
        );
        if top(&d) > -80.0 {
            assert!(top(&w) < top(&d) + 0.5, "{base}: no brighter than dry");
            assert!(air(&worn_out) < air(&d) - 3.0, "{base}: the high end falls");
        } else {
            assert_ne!(base, "piano");
        }
        assert!(
            gap(&hiss) > -84.0 && gap(&hiss) > gap(&d) + 10.0,
            "{base}: hiss appears"
        );
    }
    // Wow: a held tone's pitch wanders (zero crossings of the fundamental).
    let held =
        r#"{"tail": 0.5, "notes": [{"key": 69, "velocity": 0.8, "start": 0.0, "duration": 3.0}]}"#;
    let spread = |r: &PhraseRender| -> f64 {
        let c = note_dsp::biquad::Coefficients::rbj(
            note_dsp::biquad::Kind::Bandpass,
            RATE,
            440.0,
            6.0,
            0.0,
        )
        .unwrap();
        let (mut f0, mut f1) = (
            note_dsp::biquad::Biquad::new(c),
            note_dsp::biquad::Biquad::new(c),
        );
        let x: Vec<f64> = r
            .audio
            .left
            .iter()
            .map(|v| f64::from(f1.process(f0.process(*v))))
            .collect();
        let x = window(&x, 0.5, 2.8);
        let mut crossings = Vec::new();
        for n in 1..x.len() {
            if x[n - 1] < 0.0 && x[n] >= 0.0 {
                crossings.push(n as f64 - 1.0 + x[n - 1] / (x[n - 1] - x[n]));
            }
        }
        let hz: Vec<f64> = crossings.windows(2).map(|w| RATE / (w[1] - w[0])).collect();
        let mean = hz.iter().sum::<f64>() / hz.len() as f64;
        (hz.iter().map(|h| (h - mean).powi(2)).sum::<f64>() / hz.len() as f64).sqrt() / mean * 100.0
    };
    let (dry, worn) = (
        spread(&render(&plain("glass"), held)),
        spread(&render(&dressed("glass", &["worn-cassette"]), held)),
    );
    println!("  glass held A4 pitch spread: {dry:.3} % -> {worn:.3} %");
    assert!(
        dry < 0.01 && worn > 0.05,
        "wow and flutter: {dry} -> {worn}"
    );
}

#[test]
fn the_lofi_pump_breathes_with_every_note_and_with_the_beat() {
    // Notes key: chords every 0.5 s on the Waves pad. After each onset the
    // pump holds the sound down, then lets it swell.
    let mut notes = Vec::new();
    for k in 0..8 {
        notes.push(format!(
            r#"{{"key": {}, "velocity": 0.8, "start": {}, "duration": 0.45}}"#,
            57 + (k % 4) * 2,
            k as f64 * 0.5
        ));
    }
    let phrase = format!(r#"{{"tail": 1.0, "notes": [{}]}}"#, notes.join(","));
    let swell = |r: &PhraseRender| -> f64 {
        let x = mono(r);
        (1..7)
            .map(|k| {
                let t = k as f64 * 0.5;
                rms_db(window(&x, t + 0.2, t + 0.3)) - rms_db(window(&x, t + 0.01, t + 0.05))
            })
            .sum::<f64>()
            / 6.0
    };
    for base in ["rhodes", "glass"] {
        let dry = render(&plain(base), &phrase);
        let pumped = render(&dressed(base, &["lofi-sampler-pump"]), &phrase);
        sane(&format!("{base} + lofi-sampler-pump"), &pumped, &dry, 5.0);
        println!(
            "  {base}: swell after each note {:.1} -> {:.1} dB",
            swell(&dry),
            swell(&pumped)
        );
        assert!(
            swell(&pumped) > swell(&dry) + 3.0,
            "{base}: the pump swells after each note"
        );
    }
    // Beat key: the same character keyed to the transport at 120 bpm pumps
    // a single held note twice a second.
    let beat_character = character("lofi-sampler-pump")
        .unwrap()
        .replace("\"key\": \"notes\"", "\"key\": \"beat\"");
    let base = bundled("waves")
        .unwrap()
        .replacen("\"id\": \"waves\"", "\"id\": \"waves_beat\"", 1);
    let json = apply_character(&base, &beat_character, ApplyMode::Replace).unwrap();
    let held = r#"{"tail": 0.5, "beat": {"bpm": 120, "start": 0.25}, "notes": [{"key": 57, "velocity": 0.8, "start": 0.0, "duration": 3.2}]}"#;
    let r = render(&Definition::Json(json), held);
    let dry = render(
        &plain("waves"),
        held.replacen(", \"beat\": {\"bpm\": 120, \"start\": 0.25}", "", 1)
            .as_str(),
    );
    let swells = |r: &PhraseRender| -> Vec<f64> {
        let x = mono(r);
        (0..5)
            .map(|k| {
                let t = 0.75 + k as f64 * 0.5;
                rms_db(window(&x, t + 0.25, t + 0.35)) - rms_db(window(&x, t + 0.01, t + 0.05))
            })
            .collect()
    };
    let (pumped, held_dry) = (swells(&r), swells(&dry));
    println!("  waves held note, beat pump at 2 Hz: swell after each beat {pumped:?} dB (dry {held_dry:?})");
    assert!(
        pumped.iter().zip(&held_dry).all(|(p, d)| *p > d + 3.0),
        "pumps on every beat"
    );
}

#[test]
fn the_warm_tube_studio_thickens_and_glues() {
    for base in ["rhodes", "glass"] {
        let dry = render(&plain(base), CHORDS);
        let warm = render(&dressed(base, &["warm-tube-studio"]), CHORDS);
        sane(&format!("{base} + warm-tube-studio"), &warm, &dry, 4.0);
        let (d, w) = (mono(&dry), mono(&warm));
        let (cd, cw) = (
            crest_db(window(&d, 0.0, 2.4)),
            crest_db(window(&w, 0.0, 2.4)),
        );
        let low = |x: &[f32]| rms_db(&lowpassed(x, 200.0)[..(2.4 * RATE) as usize]);
        println!(
            "  {base}: crest {cd:.1} -> {cw:.1} dB, lows {:.1} -> {:.1} dBFS",
            low(&dry.audio.left),
            low(&warm.audio.left)
        );
        assert!(cw < cd - 0.5, "{base}: glued (lower crest factor)");
    }
}

#[test]
fn dusty_vinyl_crackles_between_notes_and_keeps_the_lows_mono() {
    for base in ["piano", "rhodes"] {
        let dry = render(&plain(base), CHORDS);
        let dusty = render(&dressed(base, &["dusty-vinyl"]), CHORDS);
        sane(&format!("{base} + dusty-vinyl"), &dusty, &dry, 3.0);
        // The softened top, measured with the surface noise off.
        let clean = render(
            &dressed(base, &["dusty-vinyl"]),
            &with_parameters(
                CHORDS,
                r#""attitude.surface.hiss_db": -120, "attitude.surface.crackle": 0, "attitude.surface.rumble_db": -120"#,
            ),
        );
        let (d, v) = (mono(&dry), mono(&dusty));
        let quiet = mono(&clean);
        // Clicks in the gap (1.4 s while the noise still follows the
        // music): sharp steps far above the gap's own level. The clicks are
        // seeded, but where they fall depends on when the noise gate first
        // opened, so the count is a handful, not an exact number.
        let clicks = |x: &[f64]| {
            let hp = highpassed(x, 3000.0);
            let hp = window(&hp, 3.6, 5.0);
            let mut n = 0;
            let mut quiet = true;
            for s in hp {
                if s.abs() > 3e-3 && quiet {
                    n += 1;
                    quiet = false;
                } else if s.abs() < 3e-4 {
                    quiet = true;
                }
            }
            n
        };
        let corr = |r: &PhraseRender| -> f64 {
            let (l, rr) = (
                lowpassed(&r.audio.left, 100.0),
                lowpassed(&r.audio.right, 100.0),
            );
            let range = 0..(2.4 * RATE) as usize;
            let lr: f64 = range.clone().map(|i| l[i] * rr[i]).sum();
            lr / (range.clone().map(|i| l[i] * l[i]).sum::<f64>()
                * range.map(|i| rr[i] * rr[i]).sum::<f64>())
            .sqrt()
        };
        let top = |x: &[f64]| top_db(x, 6000.0, 0.1, 1.1);
        println!(
            "  {base}: clicks in the gap {} -> {}, lows L/R correlation {:.3} -> {:.3}, >6 kHz {:.1} -> {:.1} dB",
            clicks(&d), clicks(&v), corr(&dry), corr(&dusty), top(&d), top(&quiet)
        );
        assert!(clicks(&d) == 0 && clicks(&v) >= 2, "{base}: crackle");
        assert!(
            corr(&dusty) > 0.98 && corr(&dusty) > corr(&dry) + 0.05,
            "{base}: mono lows"
        );
        assert!(top(&quiet) < top(&d) - 1.5, "{base}: softened top");
    }
}

#[test]
fn the_clean_studio_polishes_without_changing_the_sound() {
    for base in ["piano", "rhodes"] {
        let dry = render(&plain(base), CHORDS);
        let clean = render(&dressed(base, &["clean-studio"]), CHORDS);
        sane(&format!("{base} + clean-studio"), &clean, &dry, 2.0);
        let (d, c) = (mono(&dry), mono(&clean));
        let air = |x: &[f64]| top_db(x, 10000.0, 0.1, 2.3);
        // Glue: a held chord's level falls a little less from its
        // attack to its body (the loud start is held down), never flat.
        let depth = |x: &[f64]| rms_db(window(x, 0.05, 0.15)) - rms_db(window(x, 0.9, 1.1));
        let (sd, sc) = (depth(&d), depth(&c));
        println!(
            "  {base}: air {:.1} -> {:.1} dB, chord decay {sd:.2} -> {sc:.2} dB",
            air(&d),
            air(&c)
        );
        assert!(air(&c) > air(&d) + 0.5, "{base}: a little air");
        assert!(sc < sd - 0.1 && sc > sd - 4.0, "{base}: gentle glue");
        // No added noise: the gap stays as quiet as the dry render's.
        assert!(rms_db(window(&c, 4.4, 4.7)) < rms_db(window(&d, 4.4, 4.7)) + 3.0);
    }
}

#[test]
fn attitude_and_environment_together_and_automation_moves_the_running_chain() {
    // Cassette + plate on the piano, then automate the attitude's worn axis
    // from clean to worn mid-phrase: no republish, the top end falls after.
    let def = dressed("piano", &["worn-cassette", "seventies-plate"]);
    let both = render(&def, CHORDS);
    let dry = render(&plain("piano"), CHORDS);
    sane("piano + worn-cassette + seventies-plate", &both, &dry, 4.0);
    let report = both.report.to_json();
    let fields = report["chain"]["fields"].as_array().unwrap().clone();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0]["character"], "worn-cassette");
    assert_eq!(fields[1]["character"], "seventies-plate");
    let ids: Vec<String> = report["chain"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        ids.contains(&"attitude.deck.wow".to_owned())
            && ids.contains(&"environment.plate.decay".to_owned())
    );
    let steady = r#"{"tail": 0.5, "controls": {"attitude": {"x": 0.0, "y": 0.3}, "parameters": {"attitude.deck.hiss_db": -120}}, "automation": [{"at": 1.5, "attitude": {"x": 1.0, "y": 0.3}}],
      "notes": [{"key": 72, "velocity": 0.7, "start": 0.0, "duration": 3.0}, {"key": 79, "velocity": 0.7, "start": 0.0, "duration": 3.0}, {"key": 84, "velocity": 0.6, "start": 0.0, "duration": 3.0}]}"#;
    let r = render(&dressed("piano", &["worn-cassette"]), steady);
    let x = mono(&r);
    let (before, after) = (top_db(&x, 5000.0, 0.8, 1.4), top_db(&x, 5000.0, 2.2, 2.9));
    println!("  automation clean -> worn at 1.5 s: >5 kHz {before:.1} -> {after:.1} dB");
    assert!(after < before - 3.0);
    // Directly set parameters override the axes in the render too.
    let set = r#"{"tail": 0.5, "controls": {"parameters": {"attitude.deck.hf_loss": 3000}}, "notes": [{"key": 72, "velocity": 0.7, "start": 0.0, "duration": 1.0}]}"#;
    let r = render(&dressed("rhodes", &["worn-cassette"]), set);
    let p = r.report.to_json()["chain"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "attitude.deck.hf_loss")
        .unwrap()
        .clone();
    assert_eq!(p["value"], 3000.0);
    assert_eq!(p["overridden"], true);
    // Renders repeat bit for bit (seeded noise).
    let again = render(&def, CHORDS);
    assert!(both
        .audio
        .left
        .iter()
        .zip(&again.audio.left)
        .all(|(a, b)| a.to_bits() == b.to_bits()));
    let _ = TAU;
}

#[test]
fn a_wear_macro_drives_the_chain_live_without_republishing() {
    // The piano with a cassette whose age, hiss and drive follow a "wear"
    // macro; the phrase turns wear up mid-phrase through automation.
    let worn = apply_character(
        &bundled("piano")
            .unwrap()
            .replacen("\"id\": \"piano\"", "\"id\": \"piano_wear\"", 1),
        character("worn-cassette").unwrap(),
        ApplyMode::Replace,
    )
    .unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&worn).unwrap();
    doc["macros"] = serde_json::json!([{ "name": "wear", "label": "Wear", "default": 0.0 }]);
    for block in doc["attitude"]["chain"].as_array_mut().unwrap() {
        match block["id"].as_str().unwrap() {
            "deck" => {
                block["age"] = "0.9 * wear".into();
                block["hf_loss"] = "lerp(14000, 4000, wear)".into();
                block["hiss_db"] = (-120).into();
            }
            "record" => block["drive_db"] = "1 + 14 * wear".into(),
            _ => {}
        }
    }
    let definition = Definition::Json(doc.to_string());
    let phrase = r#"{"tail": 0.5, "automation": [{"at": 1.5, "macros": {"wear": 1.0}}],
      "notes": [{"key": 72, "velocity": 0.7, "start": 0.0, "duration": 3.0}, {"key": 79, "velocity": 0.7, "start": 0.0, "duration": 3.0}, {"key": 84, "velocity": 0.6, "start": 0.0, "duration": 3.0}]}"#;
    let r = render(&definition, phrase);
    let x = mono(&r);
    let (before, after) = (top_db(&x, 5000.0, 0.8, 1.4), top_db(&x, 5000.0, 2.2, 2.9));
    println!("  wear 0 -> 1 at 1.5 s: >5 kHz {before:.1} -> {after:.1} dB");
    assert!(after < before - 6.0);
    // The change glides: no step between consecutive samples around it
    // larger than the music's own.
    let around = window(&x, 1.45, 1.75);
    let steady = window(&x, 1.0, 1.3);
    let step = |w: &[f64]| {
        w.windows(2)
            .map(|p| (p[1] - p[0]).abs())
            .fold(0.0f64, f64::max)
    };
    assert!(
        step(around) < 1.5 * step(steady),
        "no zipper: {} vs {}",
        step(around),
        step(steady)
    );
    assert_eq!(r.report.refused_notes, 0);
}
