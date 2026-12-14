//! Bells' motor (`note-bells`), in its own binary: stock_bells.rs counts
//! allocations process-wide while its starts run, so a test that renders
//! into a growing buffer must not share its process.
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::compile;

const BELLS: &str = include_str!("../suite/note-bells.json");

/// The motor turns each bar's tube: the bar's fundamental (the mode the
/// tube carries) swings, its tuned overtone does not, at every pitch. The
/// motor used to split the summed sound at 1100 Hz, so a high bar's
/// fundamental (D6: 1175 Hz) barely swung (0.9 dB peak to peak at the
/// motor's rate; the voice's fundamental now 5-7 dB) and a low bar's 4x
/// overtone swung with the fundamentals below the split.
#[test]
fn the_motor_swings_each_bars_fundamental_and_not_its_overtone() {
    let def = compile(BELLS).unwrap();
    let mut controls = def.default_controls();
    def.set_macro(&mut controls, "pad_x", 0.0).unwrap();
    let rate = 48000.0;
    for midi in [53.0, 86.0] {
        let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
        engine.prepare_waveforms().unwrap();
        let route = common::on(&def);
        // The shaft: 4 Hz, depth 0.5 (the engine turns it on its own).
        engine.set_bus_motor(route.bus, Some((0.0, 4.0, 0.5))).unwrap();
        let params = VoiceParams {
            midi,
            velocity: 0.7,
            ..VoiceParams::default()
        };
        def.start(&mut engine, VoiceId(1), params, &controls, route).unwrap();
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        let mut x = Vec::new();
        for _ in 0..(2.0 * rate / 128.0) as usize {
            engine.process(&mut l, &mut r).unwrap();
            x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
        }
        let f0 = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
        // A partial's level every 5 ms (20 ms Hann), detrended; the swing
        // at the shaft's 4 Hz, as dB peak to peak.
        let swing = |f: f64| {
            let n = (0.02 * rate) as usize;
            let times: Vec<f64> = (0..300).map(|i| 0.3 + 0.005 * i as f64).collect();
            let lv: Vec<f64> = times
                .iter()
                .map(|t| {
                    let a = (t * rate) as usize - n / 2;
                    let (mut re, mut im) = (0.0, 0.0);
                    for i in 0..n {
                        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                        let ph = std::f64::consts::TAU * f * (a + i) as f64 / rate;
                        re += x[a + i] * w * ph.cos();
                        im += x[a + i] * w * ph.sin();
                    }
                    20.0 * (re.hypot(im) + 1e-12).log10()
                })
                .collect();
            let k = times.len() as f64;
            let (mt, ml) = (times.iter().sum::<f64>() / k, lv.iter().sum::<f64>() / k);
            let b = times.iter().zip(&lv).map(|(t, l)| (t - mt) * (l - ml)).sum::<f64>()
                / times.iter().map(|t| (t - mt).powi(2)).sum::<f64>();
            let (mut c, mut s) = (0.0, 0.0);
            for (t, l) in times.iter().zip(&lv) {
                let y = l - ml - b * (t - mt);
                c += y * (std::f64::consts::TAU * 4.0 * t).cos();
                s += y * (std::f64::consts::TAU * 4.0 * t).sin();
            }
            4.0 * c.hypot(s) / k
        };
        let (fundamental, overtone) = (swing(f0), swing(4.0 * f0));
        assert!((4.0..=8.0).contains(&fundamental), "{midi}: fundamental {fundamental:.1} dB");
        assert!(overtone < 0.6, "{midi}: overtone {overtone:.1} dB");
    }
}
