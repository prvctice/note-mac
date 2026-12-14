//! The stock Strings (`note-strings`): a section of bowed strings, each
//! player's string driven by stick-slip (docs/instruments/strings.md).
//! The voice alone (no attitude or room).
mod common;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{compile, CompiledInstrument};
use std::f64::consts::TAU;

const STRINGS: &str = include_str!("../suite/note-strings.json");
const RATE: f64 = 48000.0;

fn strings() -> CompiledInstrument {
    compile(STRINGS).unwrap()
}
/// Mono render of one note held `hold` s, `len` s long.
fn note(
    def: &CompiledInstrument,
    set: &[(&str, f64)],
    midi: f64,
    v: f64,
    hold: f64,
    len: f64,
) -> Vec<f64> {
    let mut controls = def.default_controls();
    for (n, x) in set {
        def.set_macro(&mut controls, n, *x).unwrap();
    }
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    let p = VoiceParams {
        midi,
        velocity: v,
        start_time: 0.0,
        ..VoiceParams::default()
    };
    def.start(&mut engine, VoiceId(1), p, &controls, common::on(def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    let mut released = false;
    while (x.len() as f64) < len * RATE {
        if !released && x.len() as f64 >= hold * RATE {
            engine
                .command(Command::Release {
                    id: VoiceId(1),
                    at: None,
                })
                .unwrap();
            released = true;
        }
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    x
}
fn hz(midi: f64) -> f64 {
    440.0 * ((midi - 69.0) / 12.0).exp2()
}
/// Power of the component at `f` over `a..b` s (Hann window).
fn component(x: &[f64], f: f64, a: f64, b: f64) -> f64 {
    let (i0, i1) = ((a * RATE) as usize, (b * RATE) as usize);
    let n = (i1 - i0) as f64;
    let (mut re, mut im, mut ws) = (0.0, 0.0, 0.0);
    for i in i0..i1 {
        let w = 0.5 - 0.5 * (TAU * (i - i0) as f64 / n).cos();
        let ph = TAU * f * i as f64 / RATE;
        re += x[i] * w * ph.cos();
        im += x[i] * w * ph.sin();
        ws += w;
    }
    2.0 * (re * re + im * im) / (ws * ws)
}
fn power(x: &[f64], a: f64, b: f64) -> f64 {
    let s = &x[(a * RATE) as usize..(b * RATE) as usize];
    s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64
}
/// Harmonic-to-noise ratio (dB) over `a..b`: the first 20 harmonics'
/// power against the rest's, in 40 ms frames (fine enough that the
/// players' spread of a few cents stays inside each harmonic), summed.
fn hnr(x: &[f64], f0: f64, a: f64, b: f64) -> f64 {
    let (mut h, mut total) = (0.0, 0.0);
    let mut t = a;
    while t + 0.04 <= b + 1e-9 {
        h += (1..=20)
            .map(|k| component(x, k as f64 * f0, t, t + 0.04))
            .sum::<f64>();
        total += power(x, t, t + 0.04);
        t += 0.04;
    }
    10.0 * (h / (total - h).max(1e-30)).log10()
}
/// When the note's 10 ms power first comes within 3 dB of its level over
/// 1-1.5 s (s from the onset).
fn rise(x: &[f64]) -> f64 {
    let steady = power(x, 1.0, 1.5);
    (0..150)
        .map(|i| i as f64 * 0.01)
        .find(|t| power(x, *t, t + 0.01) > 0.5 * steady)
        .unwrap_or(1.5)
}

/// The bow catches before the string sings: the first 40 ms of a firm
/// note at C4 are far noisier than the held note (the scratch before
/// Helmholtz motion settles; VSCO-2 CE sections: HNR about -3 dB in the
/// first 40 ms, +17 dB held).
#[test]
fn the_bow_catches_before_the_string_sings() {
    let x = note(&strings(), &[("k1", 0.0)], 60.0, 0.85, 2.0, 2.0);
    let (start, held) = (hnr(&x, hz(60.0), 0.0, 0.04), hnr(&x, hz(60.0), 0.8, 1.6));
    assert!(
        held > start + 10.0,
        "HNR first 40 ms {start:.1} dB, held {held:.1}"
    );
    assert!(held > 10.0, "held HNR {held:.1}");
}

/// Softer is slower: a soft note takes longer to speak than a firm one
/// (the references: 490 ms against 100, medians).
#[test]
fn soft_notes_build_slowly() {
    let def = strings();
    let (soft, firm) = (
        rise(&note(&def, &[], 60.0, 0.35, 2.0, 2.0)),
        rise(&note(&def, &[], 60.0, 0.85, 2.0, 2.0)),
    );
    assert!(soft > firm + 0.1, "soft {soft:.2} s, firm {firm:.2} s");
}

/// In tune across the section's range (the players' spread averages out):
/// the strongest component near each note within 10 cents of it.
#[test]
fn it_plays_in_tune() {
    let def = strings();
    for midi in [36.0, 48.0, 60.0, 72.0, 84.0] {
        let x = note(&def, &[("k1", 0.0)], midi, 0.7, 2.0, 2.0);
        let f = hz(midi);
        let best = (-40i32..=40)
            .map(|c| {
                (
                    c,
                    component(&x, f * (f64::from(c) / 1200.0).exp2(), 0.6, 1.9),
                )
            })
            .fold((0, 0.0), |m, c| if c.1 > m.1 { c } else { m });
        assert!(best.0.abs() <= 10, "MIDI {midi}: {} cents", best.0);
    }
}

/// The section is not one player: with four players the second harmonic's
/// level wavers more than a solo player's (beating, players apart).
#[test]
fn players_are_never_together() {
    let def = strings();
    let waver = |k2: f64| {
        let x = note(&def, &[("k2", k2), ("k1", 0.0)], 60.0, 0.7, 2.0, 2.0);
        let f = 2.0 * hz(60.0);
        let l: Vec<f64> = (0..48)
            .map(|i| {
                10.0 * component(&x, f, 0.6 + i as f64 * 0.025, 0.625 + i as f64 * 0.025).log10()
            })
            .collect();
        let m = l.iter().sum::<f64>() / l.len() as f64;
        (l.iter().map(|v| (v - m).powi(2)).sum::<f64>() / l.len() as f64).sqrt()
    };
    let (solo, section) = (waver(0.0), waver(1.0));
    assert!(
        section > solo + 1.0,
        "h2 waver: solo {solo:.1} dB, section {section:.1}"
    );
}

/// Toward the bridge the bow bites: near the bridge the force Schelleng
/// asks for is higher and the start scratchier (40-120 ms of a firm note:
/// HNR at least 3 dB under the fingerboard's), and the held note no cleaner.
/// (Its harmonics brighten only in the top octaves; see the doc's Open.)
#[test]
fn toward_the_bridge_the_bow_bites() {
    let def = strings();
    let at = |x: f64| {
        let s = note(&def, &[("pad_x", x), ("k1", 0.0)], 55.0, 0.85, 2.0, 2.0);
        (hnr(&s, hz(55.0), 0.04, 0.12), hnr(&s, hz(55.0), 0.8, 1.6))
    };
    let ((board0, board), (bridge0, bridge)) = (at(0.0), at(1.0));
    assert!(
        bridge0 < board0 - 3.0,
        "40-120 ms: fingerboard {board0:.1} dB, bridge {bridge0:.1}"
    );
    assert!(
        bridge < board + 1.0,
        "held: fingerboard {board:.1} dB, bridge {bridge:.1}"
    );
}

/// Tone follows the bow: a firm note is brighter than a soft one where
/// the ear hears it (harmonics 5-10 against 1-3, held, in 40 ms frames),
/// as the VSCO-2 sections are (3.4 dB from soft to loud, medians). Over
/// G3, C4 and G4.
#[test]
fn firm_notes_are_brighter_than_soft() {
    let def = strings();
    let tilt = |midi: f64, v: f64| {
        let x = note(&def, &[("k1", 0.0)], midi, v, 2.0, 2.0);
        let f = hz(midi);
        let (mut hi, mut lo) = (0.0, 0.0);
        let mut t = 0.8;
        while t < 1.8 {
            hi += (5..=10)
                .map(|k| component(&x, k as f64 * f, t, t + 0.04))
                .sum::<f64>();
            lo += (1..=3)
                .map(|k| component(&x, k as f64 * f, t, t + 0.04))
                .sum::<f64>();
            t += 0.04;
        }
        10.0 * (hi / lo).log10()
    };
    let mut gap = 0.0;
    for midi in [55.0, 60.0, 67.0] {
        let (soft, firm) = (tilt(midi, 0.35), tilt(midi, 0.85));
        eprintln!("MIDI {midi}: soft {soft:.1} dB, firm {firm:.1}");
        gap += (firm - soft) / 3.0;
    }
    assert!(gap > 1.5, "firm over soft by {gap:.1} dB");
}
