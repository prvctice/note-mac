//! The stock Clav (`note-clav`): its string loses its upper partials first
//! (docs/instruments/clav.md).
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::compile;
use std::f64::consts::TAU;

const CLAV: &str = include_str!("../suite/note-clav.json");

/// A held E4: after the strike the partials above 2 kHz die faster than the
/// lowest four, as a steel string's do (the D6 study: "T60 decreases with increasing partial
/// number"; the loss law's b3 from a steel piano string). With one rate for every partial after
/// 0.3 s, h8-h12 fall only 2 dB/s faster than h1-h4; with the loss law, about 8.
#[test]
fn a_held_note_darkens_as_its_upper_partials_die_first() {
    let def = compile(CLAV).unwrap();
    let controls = def.default_controls();
    let rate = 48000.0;
    let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
    engine.prepare_waveforms().unwrap();
    let params = VoiceParams {
        midi: 64.0,
        velocity: 0.7,
        ..VoiceParams::default()
    };
    def.start(&mut engine, VoiceId(1), params, &controls, common::on(&def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    for _ in 0..(2.6 * rate / 128.0) as usize {
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    let f0 = 329.63;
    // A partial's slope (dB/s, least squares, 0.3-2.4 s, 40 ms Hann).
    let slope = |f: f64| {
        let n = (0.04 * rate) as usize;
        let ts: Vec<f64> = (0..43).map(|i| 0.3 + 0.05 * i as f64).collect();
        let ls: Vec<f64> = ts
            .iter()
            .map(|t| {
                let a = (t * rate) as usize - n / 2;
                let (mut re, mut im) = (0.0, 0.0);
                for i in 0..n {
                    let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
                    let ph = TAU * f * (a + i) as f64 / rate;
                    re += x[a + i] * w * ph.cos();
                    im += x[a + i] * w * ph.sin();
                }
                20.0 * (re.hypot(im) + 1e-12).log10()
            })
            .collect();
        let k = ts.len() as f64;
        let (mt, ml) = (ts.iter().sum::<f64>() / k, ls.iter().sum::<f64>() / k);
        ts.iter().zip(&ls).map(|(t, l)| (t - mt) * (l - ml)).sum::<f64>()
            / ts.iter().map(|t| (t - mt).powi(2)).sum::<f64>()
    };
    let low = [1.0, 2.0, 3.0, 4.0].iter().map(|h| slope(h * f0)).sum::<f64>() / 4.0;
    let high = [8.0, 9.0, 11.0, 12.0].iter().map(|h| slope(h * f0)).sum::<f64>() / 4.0;
    assert!(high < low - 5.0, "h8-h12 {high:.1} dB/s, h1-h4 {low:.1}");
}
