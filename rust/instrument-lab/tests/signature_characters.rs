//! The five signature characters on built-in instruments through
//! `render_phrase` (the app's renderer, plans and mixer), measured for
//! what each claims: the bounced 4-track narrows, darkens, wobbles and
//! hisses; the Sunday-morning console glues, rounds the lows and softens
//! the top; the boom-bap sampler pumps on the transport's beat and leaves
//! dust in the gaps; the night-drive chorus widens and trails a dark echo;
//! the church hall blooms early and rings long. Every render keeps its
//! level near the dry one and never clips.
mod support;
use note_dsp::biquad::Kind;
use note_instrument::chain::{character, ApplyMode};
use note_instrument::{apply_character, bundled};
use note_instrument_lab::{render_phrase, Definition, Phrase, PhraseRender};
use support::measure::*;

const SR: f64 = 48000.0;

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
fn render(definition: &Definition, phrase: &str) -> PhraseRender {
    render_phrase(
        definition,
        &Phrase::from_json(phrase).unwrap(),
        &support::sampled_options(),
    )
    .unwrap()
}
fn sane(name: &str, r: &PhraseRender, dry: &PhraseRender, spread: f64) {
    let (a, b) = (
        r.report.analysis.integrated_lufs.unwrap(),
        dry.report.analysis.integrated_lufs.unwrap(),
    );
    let tp = r.report.analysis.true_peak_db;
    println!("  {name}: {a:.1} LUFS (dry {b:.1}), true peak {tp:.1} dBTP");
    assert!(tp <= -1.0, "{name} clips: {tp:.2} dBTP");
    assert!((a - b).abs() < spread, "{name}: {a:.1} LUFS vs dry {b:.1}");
    assert_eq!(r.report.refused_notes, 0);
}
/// Energy above `hz` relative to all (dB) between `t0` and `t1`.
fn top_db(x: &[f64], hz: f64, t0: f64, t1: f64) -> f64 {
    rms_db(window(&filtered(x, SR, Kind::Highpass, hz, 8), SR, t0, t1))
        - rms_db(window(x, SR, t0, t1))
}
fn low_db(x: &[f64], hz: f64, t0: f64, t1: f64) -> f64 {
    rms_db(window(&filtered(x, SR, Kind::Lowpass, hz, 8), SR, t0, t1))
        - rms_db(window(x, SR, t0, t1))
}
fn crest_db(x: &[f64]) -> f64 {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    20.0 * peak.log10() - rms_db(x)
}
/// Pitch spread (%) of a held A4 between 0.5 and 2.8 s, from the zero
/// crossings of its band-passed fundamental.
fn pitch_spread(r: &PhraseRender) -> f64 {
    let x: Vec<f64> = r.audio.left.iter().map(|v| f64::from(*v)).collect();
    let b = band(&x, SR, 400.0, 480.0);
    let w = window(&b, SR, 0.5, 2.8);
    let mut crossings = Vec::new();
    for n in 1..w.len() {
        if w[n - 1] < 0.0 && w[n] >= 0.0 {
            crossings.push(n as f64 - 1.0 + w[n - 1] / (w[n - 1] - w[n]));
        }
    }
    let hz: Vec<f64> = crossings.windows(2).map(|c| SR / (c[1] - c[0])).collect();
    let mean = hz.iter().sum::<f64>() / hz.len() as f64;
    (hz.iter().map(|h| (h - mean).powi(2)).sum::<f64>() / hz.len() as f64).sqrt() / mean * 100.0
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
const HELD: &str =
    r#"{"tail": 0.5, "notes": [{"key": 69, "velocity": 0.8, "start": 0.0, "duration": 3.0}]}"#;
/// A short stab, then a long tail.
const STAB: &str = r#"{"tail": 6.0, "notes": [
  {"key": 60, "velocity": 0.8, "start": 0.0, "duration": 0.08},
  {"key": 67, "velocity": 0.8, "start": 0.0, "duration": 0.08}
]}"#;

#[test]
fn the_basement_four_track_narrows_darkens_wobbles_and_hisses() {
    let quiet = CHORDS.replacen(
        "{\"tail\"",
        r#"{"controls": {"parameters": {"attitude.deck.hiss_db": -120, "attitude.bounce_deck.hiss_db": -120}}, "tail""#,
        1,
    );
    let worn_out = quiet.replacen(
        "\"controls\": {",
        "\"controls\": {\"attitude\": {\"x\": 1, \"y\": 0.4}, ",
        1,
    );
    for base in ["piano", "rhodes"] {
        let dry = render(&dressed(base, &[]), CHORDS);
        let tape = render(&dressed(base, &["basement-tape-4track"]), CHORDS);
        sane(&format!("{base} + basement-tape-4track"), &tape, &dry, 3.0);
        let band_limited = render(&dressed(base, &["basement-tape-4track"]), &quiet);
        let (d, t, q) = (
            mono(&dry.audio),
            mono(&tape.audio),
            mono(&band_limited.audio),
        );
        let (side_dry, side_tape) = (
            side_db(&dry.audio, 0.0, 2.4),
            side_db(&tape.audio, 0.0, 2.4),
        );
        let gap = |x: &[f64]| rms_db(window(x, SR, 4.4, 4.7));
        println!(
            "  {base}: side/mid {side_dry:.1} -> {side_tape:.1} dB; >5 kHz {:.1} -> {:.1} dB (hiss off); gap {:.1} -> {:.1} dBFS",
            top_db(&d, 5000.0, 0.1, 1.1),
            top_db(&q, 5000.0, 0.1, 1.1),
            gap(&d),
            gap(&t)
        );
        assert!(side_tape < side_dry - 4.0, "{base}: narrow");
        // Two tape generations: darker at once, much darker fully worn
        // (the two saturation stages' harmonics give back part of the top
        // on a piano).
        if base == "piano" {
            let w = mono(&render(&dressed(base, &["basement-tape-4track"]), &worn_out).audio);
            let (top_d, top_q) = (top_db(&d, 5000.0, 0.1, 1.1), top_db(&q, 5000.0, 0.1, 1.1));
            // Fully worn, above 8 kHz where the losses bite.
            let (air_d, air_w) = (top_db(&d, 8000.0, 0.1, 1.1), top_db(&w, 8000.0, 0.1, 1.1));
            println!("  {base}: >8 kHz fully worn {air_w:.1} dB (dry {air_d:.1})");
            assert!(top_q < top_d - 1.5, "{base}: darker at its default");
            assert!(air_w < air_d - 5.0, "{base}: much darker fully worn");
        }
        assert!(gap(&t) > gap(&d) + 10.0 && gap(&t) > -84.0, "{base}: hiss");
    }
    let (dry, tape) = (
        pitch_spread(&render(&dressed("glass", &[]), HELD)),
        pitch_spread(&render(&dressed("glass", &["basement-tape-4track"]), HELD)),
    );
    println!("  glass held A4 pitch spread {dry:.3} % -> {tape:.3} %");
    assert!(dry < 0.01 && tape > 0.08, "two tape passes wobble");
}

#[test]
fn sunday_morning_soul_glues_rounds_and_softens() {
    for base in ["rhodes", "piano"] {
        let dry = render(&dressed(base, &[]), CHORDS);
        let soul = render(&dressed(base, &["sunday-morning-soul"]), CHORDS);
        sane(&format!("{base} + sunday-morning-soul"), &soul, &dry, 3.0);
        let (d, s) = (mono(&dry.audio), mono(&soul.audio));
        let (cd, cs) = (
            crest_db(window(&d, SR, 0.0, 2.4)),
            crest_db(window(&s, SR, 0.0, 2.4)),
        );
        // Glue on a struck piano: the held chord falls less from its attack
        // to its body (its transients dominate the crest factor).
        let depth = |x: &[f64]| rms_db(window(x, SR, 0.05, 0.15)) - rms_db(window(x, SR, 0.9, 1.1));
        let (dd, ds) = (depth(&d), depth(&s));
        let (ld, ls) = (low_db(&d, 200.0, 0.0, 2.4), low_db(&s, 200.0, 0.0, 2.4));
        let (td, ts) = (top_db(&d, 6000.0, 0.1, 2.3), top_db(&s, 6000.0, 0.1, 2.3));
        println!("  {base}: crest {cd:.1} -> {cs:.1} dB, attack-to-body {dd:.1} -> {ds:.1} dB, lows {ld:.1} -> {ls:.1} dB, top {td:.1} -> {ts:.1} dB");
        assert!(cs < cd - 0.5 || ds < dd - 0.5, "{base}: glue");
        assert!(ls > ld + 1.0, "{base}: round lows");
        // The Rhodes has almost nothing up there to soften.
        if base == "piano" {
            assert!(ts < td - 1.0, "{base}: a soft top");
        }
    }
}

#[test]
fn dusty_boom_bap_pumps_on_the_beat_and_crackles_in_the_gaps() {
    // A held chord under a 90 bpm transport: the pump ducks on each beat
    // and lets the chord swell back up.
    let beat = 60.0 / 90.0;
    let held = format!(
        r#"{{"tail": 1.5, "beat": {{"bpm": 90, "start": {beat}}}, "notes": [
          {{"key": 50, "velocity": 0.8, "start": 0.0, "duration": 4.2}},
          {{"key": 57, "velocity": 0.75, "start": 0.0, "duration": 4.2}},
          {{"key": 62, "velocity": 0.7, "start": 0.0, "duration": 4.2}}]}}"#
    );
    let unbeat = held.replacen(
        &format!(", \"beat\": {{\"bpm\": 90, \"start\": {beat}}}"),
        "",
        1,
    );
    for base in ["rhodes", "waves"] {
        let dry = render(&dressed(base, &[]), &unbeat);
        let dusty = render(&dressed(base, &["dusty-boom-bap"]), &held);
        sane(&format!("{base} + dusty-boom-bap"), &dusty, &dry, 3.0);
        let swells = |r: &PhraseRender| -> Vec<f64> {
            let x = mono(&r.audio);
            (1..5)
                .map(|k| {
                    let t = k as f64 * beat;
                    rms_db(window(&x, SR, t + 0.3, t + 0.4))
                        - rms_db(window(&x, SR, t + 0.01, t + 0.05))
                })
                .collect()
        };
        let (p, q) = (swells(&dusty), swells(&dry));
        // Crackle clicks in the gap after the music (they follow it for
        // 2 s): sharp steps far above the gap's own level.
        let clicks = |r: &PhraseRender| {
            let hp = filtered(&mono(&r.audio), SR, Kind::Highpass, 3000.0, 8);
            let hp = window(&hp, SR, 4.6, 5.6);
            let (mut n, mut quiet) = (0, true);
            for s in hp {
                if s.abs() > 1.5e-3 && quiet {
                    n += 1;
                    quiet = false;
                } else if s.abs() < 5e-4 {
                    quiet = true;
                }
            }
            n
        };
        let (d, s) = (mono(&dry.audio), mono(&dusty.audio));
        println!(
            "  {base}: swell after each beat {:?} dB (dry {:?}); clicks in the gap {} -> {}; lows {:.1} -> {:.1} dB",
            p.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>(),
            q.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>(),
            clicks(&dry),
            clicks(&dusty),
            low_db(&d, 150.0, 0.0, 4.0),
            low_db(&s, 150.0, 0.0, 4.0)
        );
        assert!(
            p.iter().zip(&q).all(|(a, b)| *a > b + 2.5),
            "{base}: pumps on every beat"
        );
        assert!(
            low_db(&s, 150.0, 0.0, 4.0) > low_db(&d, 150.0, 0.0, 4.0),
            "{base}: boom"
        );
        // The pad is still ringing in the gap; the Rhodes has stopped.
        if base == "rhodes" {
            assert!(clicks(&dry) == 0 && clicks(&dusty) >= 2, "{base}: dust");
        }
    }
}

#[test]
fn the_night_drive_chorus_widens_and_trails_a_dark_echo() {
    for base in ["rhodes", "glass"] {
        let dry = render(&dressed(base, &[]), STAB);
        let neon = render(&dressed(base, &["night-drive-chorus"]), STAB);
        // A stab and a six-second echo tail: integrated loudness mostly
        // measures the tail's length (the gate counts its blocks); the
        // stab itself keeps its level within 2.5 dB (two equal-power sends
        // take the dry down before their wet arrives, 7 ms and 0.38 s
        // after the hit; the level is matched on sustained playing).
        sane(&format!("{base} + night-drive-chorus"), &neon, &dry, 5.0);
        let (d, n) = (mono(&dry.audio), mono(&neon.audio));
        let stab = |x: &[f64]| rms_db(window(x, SR, 0.0, 0.12));
        println!(
            "  {base}: the stab {:.1} dB (dry {:.1})",
            stab(&n),
            stab(&d)
        );
        assert!(
            (stab(&n) - stab(&d)).abs() < 2.5,
            "{base}: the stab keeps its level"
        );
        let corr = |r: &PhraseRender| {
            let l: Vec<f64> = r.audio.left.iter().map(|v| f64::from(*v)).collect();
            let rr: Vec<f64> = r.audio.right.iter().map(|v| f64::from(*v)).collect();
            correlation(window(&l, SR, 0.0, 0.3), window(&rr, SR, 0.0, 0.3))
        };
        // The echo: 0.38 s after the stab there is a repeat far above the
        // dry instrument's own decay there, and each repeat is darker than
        // the one before (the loop's tone filter).
        let echo = |x: &[f64]| rms_db(window(x, SR, 0.39, 0.45));
        // Brightness: the 3-6 kHz band against the 500-1500 Hz band (the
        // loop's low cut takes the fundamentals out, so it is not against
        // everything).
        let centroid = |x: &[f64], t0: f64, t1: f64| {
            let (hi, mid) = (band(x, SR, 3000.0, 6000.0), band(x, SR, 500.0, 1500.0));
            rms_db(window(&hi, SR, t0, t1)) - rms_db(window(&mid, SR, t0, t1))
        };
        println!(
            "  {base}: L/R correlation {:.2} -> {:.2}; at 0.39 s {:.1} -> {:.1} dBFS; 3-6 kHz over 0.5-1.5 kHz: stab {:.1} dB, echoes {:.1}, {:.1}, {:.1} dB",
            corr(&dry),
            corr(&neon),
            echo(&d),
            echo(&n),
            centroid(&n, 0.0, 0.08),
            centroid(&n, 0.39, 0.45),
            centroid(&n, 0.77, 0.83),
            centroid(&n, 1.15, 1.21)
        );
        assert!(corr(&neon) < corr(&dry) - 0.1, "{base}: wider");
        assert!(echo(&n) > echo(&d) + 5.0, "{base}: an echo at 0.38 s");
        assert!(
            centroid(&n, 1.15, 1.21) < centroid(&n, 0.39, 0.45) - 3.0,
            "{base}: the echoes darken as they repeat"
        );
    }
}

#[test]
fn the_church_hall_blooms_early_and_rings_long() {
    for base in ["piano", "rhodes"] {
        let dry = render(&dressed(base, &[]), STAB);
        let church = render(&dressed(base, &["church-hall-gospel"]), STAB);
        let hall = render(&dressed(base, &["big-hall"]), STAB);
        sane(&format!("{base} + church-hall-gospel"), &church, &dry, 4.0);
        let report = note_instrument_lab::capture::analyze(&church.audio, &Default::default());
        let (c, h, d) = (mono(&church.audio), mono(&hall.audio), mono(&dry.audio));
        // The bloom: right after the stab (20-120 ms) the church already
        // carries more of its space than the concert hall at its own axes.
        let early = |x: &[f64]| rms_db(window(x, SR, 0.1, 0.2)) - rms_db(window(&d, SR, 0.1, 0.2));
        println!(
            "  {base}: 0.1-0.2 s over dry: church {:+.1} dB, big hall {:+.1} dB; capture RT60 {:?} s",
            early(&c),
            early(&h),
            report.environment.room.rt60.map(|v| (v * 100.0).round() / 100.0)
        );
        assert!(early(&c) > early(&h) + 1.0, "{base}: early bloom");
        let rt = report.environment.room.rt60.unwrap();
        assert!((2.0..4.5).contains(&rt), "{base}: RT60 {rt}");
    }
}
