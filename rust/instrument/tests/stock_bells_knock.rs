//! The stock Bells' mallet knock (docs/instruments/bells.md): a firm
//! strike starts with a short broadband knock (the yarn mallet on the bar,
//! as Iowa's vibraphone shows) that is gone in tens of milliseconds and
//! grows with the strike. The voice alone.
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::compile;

const BELLS: &str = include_str!("../suite/note-bells.json");
const RATE: f64 = 48000.0;

fn note(midi: f64, v: f64) -> Vec<f64> {
    let def = compile(BELLS).unwrap();
    let mut controls = def.default_controls();
    def.set_macro(&mut controls, "pad_x", 0.0).unwrap();
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    let p = VoiceParams {
        midi,
        velocity: v,
        start_time: 0.0,
        ..VoiceParams::default()
    };
    def.start(&mut engine, VoiceId(1), p, &controls, common::on(&def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    while (x.len() as f64) < 0.1 * RATE {
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    x
}
/// The top's power (dB) over `a..b` s: the third difference, a crude
/// high-pass rising 18 dB an octave (the bar's low modes barely count).
fn top(x: &[f64], a: f64, b: f64) -> f64 {
    let (i0, i1) = ((a * RATE) as usize + 3, (b * RATE) as usize);
    let p: f64 = (i0..i1)
        .map(|i| (x[i] - 3.0 * x[i - 1] + 3.0 * x[i - 2] - x[i - 3]).powi(2))
        .sum::<f64>()
        / (i1 - i0) as f64;
    10.0 * (p + 1e-30).log10()
}

/// At A4, a firm strike's top in its first 5 ms is at least 10 dB over its
/// 20-40 ms (the knock gone), and at least 6 dB over a soft strike's first
/// 5 ms against each strike's own 20-40 ms.
#[test]
fn a_firm_strike_knocks_and_the_knock_dies() {
    let (firm, soft) = (note(69.0, 0.85), note(69.0, 0.35));
    let knock = |x: &[f64]| top(x, 0.0, 0.005) - top(x, 0.02, 0.04);
    let (kf, ks) = (knock(&firm), knock(&soft));
    assert!(kf > 10.0, "firm: first 5 ms {kf:.1} dB over 20-40 ms");
    assert!(kf > ks + 6.0, "firm {kf:.1} dB, soft {ks:.1}");
}
