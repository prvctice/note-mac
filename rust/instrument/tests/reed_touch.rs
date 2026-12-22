//! Strike calibration for the bundled Reed 71. Measure the voice ahead of
//! its shared amp and room so a different effect mix cannot mask a spike.
mod common;
use common::host::{render, Played};
use note_dsp::instrument::Instrument;
use note_instrument::{compile_value, CompiledInstrument};

fn reed(x: f64) -> CompiledInstrument {
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("../suite/note-reed-71.json")).unwrap();
    assert_eq!(doc["macros"][0]["name"], "pad_x");
    doc["macros"][0]["default"] = x.into();
    compile_value(&doc).unwrap()
}
fn play(def: &CompiledInstrument, notes: &[Played], rate: f64) -> Vec<f32> {
    let samples = render(Instrument::Rhodes, def, notes, rate, true);
    assert!(samples.iter().all(|x| x.is_finite()));
    samples
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}
fn levels(def: &CompiledInstrument, key: f64, v: f64) -> (f64, f64, f64) {
    let rate = 48000.;
    let stereo = play(def, &[Played::new(key, v, 0.05, 0.42)], rate);
    let x = &stereo[2 * 2400..];
    let early = &x[..96 * 12];
    let peak = early.iter().map(|s| s.abs() as f64).fold(0., f64::max);
    (rms(early), peak, rms(&x[96 * 130..96 * 250]))
}
#[test]
fn round_can_feather_the_front_and_rasp_keeps_its_bite() {
    let (round, stock, rasp) = (reed(0.), reed(0.44), reed(1.));
    for key in [41., 60., 76.] {
        let mut previous_body = 0.;
        for v in [0.27, 0.57, 0.88] {
            let (a, _, b) = levels(&round, key, v);
            let (front, peak, body) = levels(&stock, key, v);
            let (c, _, d) = levels(&rasp, key, v);
            println!(
                "key={key} velocity={v} round={} stock={} rasp={} stock peak={} body={body}",
                a / b,
                front / body,
                c / d,
                peak / body
            );
            assert!(body > previous_body && front > 0.001 * body);
            previous_body = body;
            assert!(a / b < front / body && front / body < c / d);
            assert!(
                peak / body < 3.0,
                "opening spike on key {key} at velocity {v}"
            );
        }
    }
}
#[test]
fn short_taps_and_restrikes_play_across_the_pad() {
    for x in [0., 0.44, 1.] {
        let def = reed(x);
        for rate in [44100., 48000., 96000.] {
            let pcm = play(
                &def,
                &[
                    Played::new(60., 0.86, 0.05, 0.003),
                    Played::new(60., 0.40, 0.14, 0.005),
                    Played::new(60., 0.65, 0.23, 0.008),
                ],
                rate,
            );
            for t in [0.05, 0.14, 0.23] {
                let i = (t * rate) as usize * 2;
                assert!(rms(&pcm[i..i + 2 * (0.01 * rate) as usize]) > 1e-5);
            }
        }
    }
}
