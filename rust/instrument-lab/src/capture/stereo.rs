//! Stereo image over the sounding parts (50 ms frames 10 dB above the noise
//! floor): inter-channel correlation, width as the side-to-mid amplitude
//! ratio (0 mono, 1 for uncorrelated channels of equal level), and balance
//! (right against left, dB). Also the correlation in three bands, so a
//! fitter can tell a wide top from a mono bass.
use super::dsp::{db, filter_bands, log_step};
use super::Signal;

#[derive(Clone, Debug)]
pub struct Stereo {
    pub is_stereo: bool,
    pub correlation: f64,
    pub width: f64,
    pub side_to_mid_db: f64,
    pub balance_db: f64,
    /// Correlation below 300 Hz, 300 Hz - 3 kHz, above 3 kHz.
    pub band_correlation: [f64; 3],
    pub confidence: f64,
}

pub fn analyze(sig: &Signal, noise_db: f64) -> Stereo {
    if !sig.stereo {
        return Stereo {
            is_stereo: false,
            correlation: 1.0,
            width: 0.0,
            side_to_mid_db: f64::NEG_INFINITY,
            balance_db: 0.0,
            band_correlation: [1.0; 3],
            // Identical channels: a fact, not an estimate.
            confidence: 1.0,
        };
    }
    let frame = (0.05 * sig.rate) as usize;
    let floor = if noise_db.is_finite() {
        noise_db + 10.0
    } else {
        -100.0
    };
    let frames = sig.mono.len() / frame;
    let active: Vec<usize> = (0..frames)
        .filter(|&i| {
            let a = i * frame;
            let p = (a..a + frame)
                .map(|j| 0.5 * (sig.left[j].powi(2) + sig.right[j].powi(2)))
                .sum::<f64>()
                / frame as f64;
            db(p) > floor
        })
        .collect();
    let stats = |l: &[f64], r: &[f64]| {
        let (mut ll, mut rr, mut lr) = (0.0, 0.0, 0.0);
        for &i in &active {
            for j in i * frame..(i + 1) * frame {
                ll += l[j] * l[j];
                rr += r[j] * r[j];
                lr += l[j] * r[j];
            }
        }
        (ll, rr, lr)
    };
    let (ll, rr, lr) = stats(&sig.left, &sig.right);
    let correlation = lr / (ll * rr).sqrt().max(1e-300);
    let mid = 0.25 * (ll + rr + 2.0 * lr);
    let side = 0.25 * (ll + rr - 2.0 * lr);
    let mut band_correlation = [f64::NAN; 3];
    let low = |f: f64| (1.0 - log_step(f, 300.0, 0.25)).sqrt();
    let midb = |f: f64| (log_step(f, 300.0, 0.25) * (1.0 - log_step(f, 3000.0, 0.25))).sqrt();
    let high = |f: f64| log_step(f, 3000.0, 0.25).sqrt();
    filter_bands(
        &sig.left,
        &sig.right,
        sig.rate,
        &[&low, &midb, &high],
        |b, l, r| {
            let (a, c, x) = stats(l, r);
            band_correlation[b] = x / (a * c).sqrt().max(1e-300);
        },
    );
    Stereo {
        is_stereo: true,
        correlation,
        width: (side / mid.max(1e-300)).sqrt(),
        side_to_mid_db: db(side) - db(mid),
        balance_db: db(rr) - db(ll),
        band_correlation,
        // The image settles over a few seconds of sound (50 ms frames).
        confidence: (active.len() as f64 * 0.05 / 5.0).min(1.0) * 0.95,
    }
}
