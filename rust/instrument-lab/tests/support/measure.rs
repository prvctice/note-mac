//! Level and band measurements the character tests share: mono sums,
//! windows, RMS, steep band filters, levels over labelled spans, loudness
//! and true peak.
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_instrument_lab::Audio;
use std::f64::consts::FRAC_1_SQRT_2;

pub fn mono(a: &Audio) -> Vec<f64> {
    a.left
        .iter()
        .zip(&a.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect()
}
pub fn window(x: &[f64], rate: f64, t0: f64, t1: f64) -> &[f64] {
    let a = ((t0 * rate) as usize).min(x.len());
    let b = ((t1 * rate) as usize).clamp(a, x.len());
    &x[a..b]
}
pub fn rms_db(x: &[f64]) -> f64 {
    10.0 * (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64)
        .max(1e-30)
        .log10()
}
/// `x` through `order` / 2 Butterworth sections of `kind` at `hz`.
pub fn filtered(x: &[f64], rate: f64, kind: Kind, hz: f64, order: usize) -> Vec<f64> {
    let c = Coefficients::rbj(kind, rate, hz, FRAC_1_SQRT_2, 0.0).unwrap();
    let mut f = vec![Biquad::new(c); order / 2];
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
/// The `lo`..`hi` Hz band of `x` (8th-order edges).
pub fn band(x: &[f64], rate: f64, lo: f64, hi: f64) -> Vec<f64> {
    let h = filtered(x, rate, Kind::Highpass, lo, 8);
    filtered(&h, rate, Kind::Lowpass, hi, 8)
}
/// The mean power over `spans` (seconds, shifted by `shift`), in dB.
pub fn spans_db(x: &[f64], rate: f64, spans: &[(f64, f64)], shift: f64) -> f64 {
    let (mut e, mut n) = (0.0, 0usize);
    for (a, b) in spans {
        for v in window(x, rate, a + shift, b + shift) {
            e += v * v;
            n += 1;
        }
    }
    10.0 * (e / n.max(1) as f64).max(1e-30).log10()
}
pub fn lufs(a: &Audio) -> f64 {
    note_instrument_lab::analysis::integrated_loudness(&a.left, &a.right, f64::from(a.rate))
        .unwrap()
}
pub fn true_peak(a: &Audio) -> f64 {
    note_instrument_lab::analysis::true_peak_db(&a.left, &a.right)
}
/// Pearson correlation of left and right below `hz` (1 = mono).
pub fn low_correlation(a: &Audio, hz: f64, t0: f64, t1: f64) -> f64 {
    let rate = f64::from(a.rate);
    let to = |x: &[f32]| {
        filtered(
            &x.iter().map(|v| f64::from(*v)).collect::<Vec<_>>(),
            rate,
            Kind::Lowpass,
            hz,
            4,
        )
    };
    let (l, r) = (to(&a.left), to(&a.right));
    correlation(window(&l, rate, t0, t1), window(&r, rate, t0, t1))
}
pub fn correlation(l: &[f64], r: &[f64]) -> f64 {
    let lr: f64 = l.iter().zip(r).map(|(a, b)| a * b).sum();
    let ll: f64 = l.iter().map(|a| a * a).sum();
    let rr: f64 = r.iter().map(|a| a * a).sum();
    lr / (ll * rr).sqrt().max(1e-30)
}
/// Side (L - R) energy over mid (L + R) energy, dB: lower is narrower.
pub fn side_db(a: &Audio, t0: f64, t1: f64) -> f64 {
    let rate = f64::from(a.rate);
    let side: Vec<f64> = a
        .left
        .iter()
        .zip(&a.right)
        .map(|(l, r)| 0.5 * f64::from(l - r))
        .collect();
    rms_db(window(&side, rate, t0, t1)) - rms_db(window(&mono(a), rate, t0, t1))
}
