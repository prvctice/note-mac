//! The knock: what is left of a note when its partials are taken out.
//!
//! Each partial found in the series is demodulated at its measured
//! frequency, its complex envelope smoothed by three boxcars one period of
//! f0 long (zero phase; neighbours, at least f0 away, fall 40 dB or more),
//! remodulated and subtracted, channel by channel. The smoothing cannot
//! follow a step, so the partial is taken to start at full strength at the
//! onset: before the onset it is zero, and until the smoother has a full
//! window after the onset (1.5 periods) it holds the envelope it has there.
//! What is left is the hammer and keybed knock, the attack the partials'
//! own build-up does not explain, unresolved partials, the room and noise.
//!
//! The subtraction also removes the noise near each partial. The loss is
//! calibrated per octave band by passing white noise through the same
//! subtraction and divided out of the knock's band levels.
use super::{band_powers, centroid, db, octave_centres, Signal, Stft};
use rustfft::num_complex::Complex;
use std::f64::consts::PI;

/// Seconds after the onset the residual is computed over.
pub const SECONDS: f64 = 3.0;

fn subtract(x: &[f64], onset: usize, partials: &[f64], f0: f64, rate: f64) -> Vec<f64> {
    let len = x.len();
    let m = ((rate / f0).round() as usize).max(8);
    let hold = onset + (3 * m) / 2;
    let mut out = x.to_vec();
    let mut re = vec![0.0; len];
    let mut im = vec![0.0; len];
    let mut tmp_re = vec![0.0; len];
    let mut tmp_im = vec![0.0; len];
    for &hz in partials {
        if hz <= 0.0 || hz >= 0.5 * rate {
            continue;
        }
        let w = 2.0 * PI * hz / rate;
        // Baseband, by a rotating phasor renormalized now and then.
        let (step_c, step_s) = (w.cos(), -w.sin());
        let (mut c, mut s) = (1.0f64, 0.0f64);
        for i in 0..len {
            if i % 4096 == 0 {
                let ph = -w * i as f64;
                c = ph.cos();
                s = ph.sin();
            }
            re[i] = x[i] * c;
            im[i] = x[i] * s;
            let nc = c * step_c - s * step_s;
            s = c * step_s + s * step_c;
            c = nc;
        }
        for _ in 0..3 {
            boxcar(&re, &mut tmp_re, m);
            boxcar(&im, &mut tmp_im, m);
            std::mem::swap(&mut re, &mut tmp_re);
            std::mem::swap(&mut im, &mut tmp_im);
        }
        // Start at the onset at the strength it has once the smoother sees
        // only the note.
        let (hr, hi) = if hold < len {
            (re[hold], im[hold])
        } else {
            (0.0, 0.0)
        };
        for i in 0..len.min(hold) {
            if i < onset {
                re[i] = 0.0;
                im[i] = 0.0;
            } else {
                re[i] = hr;
                im[i] = hi;
            }
        }
        // Remodulate: 2 Re(c(t) e^{jwt}).
        let (mut c, mut s) = (1.0f64, 0.0f64);
        let (step_c, step_s) = (w.cos(), w.sin());
        for i in 0..len {
            if i % 4096 == 0 {
                let ph = w * i as f64;
                c = ph.cos();
                s = ph.sin();
            }
            out[i] -= 2.0 * (re[i] * c - im[i] * s);
            let nc = c * step_c - s * step_s;
            s = c * step_s + s * step_c;
            c = nc;
        }
    }
    out
}

/// The residual of `sig` (both channels) from frame `from` to `to`, with
/// the partials at `partials` taken out as [`knock`] takes them out; the
/// onset is at `onset` (absolute).
pub fn residual(
    sig: &Signal,
    onset: usize,
    from: usize,
    to: usize,
    f0: f64,
    partials: &[f64],
) -> Signal {
    let seg = sig.slice(from, to);
    let local = onset.saturating_sub(from);
    Signal {
        rate: sig.rate,
        left: subtract(&seg.left, local, partials, f0, sig.rate),
        right: subtract(&seg.right, local, partials, f0, sig.rate),
    }
}

/// Centred moving average of length m (zero outside).
#[allow(clippy::needless_range_loop)] // the window's first fill, by index
fn boxcar(x: &[f64], out: &mut [f64], m: usize) {
    let len = x.len();
    let half = m / 2;
    let mut acc = 0.0;
    // Window for output i covers i - half .. i - half + m.
    for j in 0..m.saturating_sub(half).min(len) {
        acc += x[j];
    }
    for i in 0..len {
        out[i] = acc / m as f64;
        let add = i + m - half;
        if add < len {
            acc += x[add];
        }
        if i >= half {
            acc -= x[i - half];
        }
    }
}

/// The knock and the residual's floor.
#[derive(Clone, Debug, PartialEq)]
pub struct Knock {
    /// Highest 2 ms residual level in the first 100 ms, dBFS (power of both
    /// channels), and against the note's own highest 2 ms level there.
    pub peak_dbfs: f64,
    pub peak_vs_note_db: f64,
    /// Residual energy against the note's energy over the first 100 ms, dB.
    pub energy_vs_note_db: f64,
    /// From the onset until the residual stays 20 dB under its peak (or
    /// 3 dB over its late floor), ms.
    pub duration_ms: f64,
    /// Until it stays 10 dB under its peak, ms.
    pub duration_10db_ms: f64,
    /// Arrival difference of the knock between the microphones (the
    /// residual's cross-correlation peak within +-1.5 ms over -5..100 ms;
    /// positive: right later), ms, and the correlation there.
    pub lag_ms: f64,
    pub lag_correlation: f64,
    /// M4: the same over +-3 ms (the +-1.5 ms search clips in the middle
    /// of the keyboard), ms, and the correlation there.
    pub lag_wide_ms: f64,
    pub lag_wide_correlation: f64,
    /// M4: each channel's octave bands over -5..45 ms, dBFS, corrected as
    /// `bands_db` is (the mean of their powers is `bands_db`'s power).
    pub bands_left_db: Vec<f64>,
    pub bands_right_db: Vec<f64>,
    /// Residual level 1-2 s after the onset against the note's peak, dB:
    /// room, noise and anything the partials do not explain.
    pub late_floor_vs_note_db: f64,
    /// Octave bands (31.5 Hz-16 kHz) of the residual -5..45 ms, dBFS,
    /// corrected for the subtraction's loss of noise near the partials.
    pub bands_db: Vec<f64>,
    /// The loss the correction divided out, per band, dB.
    pub band_loss_db: Vec<f64>,
    pub centroid_hz: f64,
}

fn env_db(x: &Signal, from: usize, to: usize, frame: usize) -> Vec<f64> {
    let mut out = Vec::new();
    let mut i = from;
    while i + frame <= to.min(x.len()) {
        out.push(db(x.power(i, i + frame)));
        i += frame;
    }
    out
}

/// Measure the knock of `sig` given the partial frequencies found.
#[allow(clippy::manual_clamp)] // min then max: a NaN loss reads 0, as it always has
pub fn knock(sig: &Signal, onset: usize, end: usize, f0: f64, partials: &[f64]) -> Knock {
    let rate = sig.rate;
    let pre = (0.02 * rate) as usize;
    let from = onset.saturating_sub(pre);
    let to = (onset + (SECONDS * rate) as usize).min(end).min(sig.len());
    let seg = sig.slice(from, to);
    let local_onset = onset - from;
    let res = Signal {
        rate,
        left: subtract(&seg.left, local_onset, partials, f0, rate),
        right: subtract(&seg.right, local_onset, partials, f0, rate),
    };
    let frame = (0.002 * rate) as usize;
    let first = (0.1 * rate) as usize;
    let a = local_onset.saturating_sub(frame);
    let res_env = env_db(&res, a, local_onset + first, frame);
    let note_env = env_db(&seg, a, local_onset + first, frame);
    let peak_res = res_env.iter().cloned().fold(-200.0, f64::max);
    let peak_note = note_env.iter().cloned().fold(-200.0, f64::max);
    let energy_vs_note = db(res.power(local_onset, local_onset + first))
        - db(seg.power(local_onset, local_onset + first));
    let late_from = local_onset + (1.0 * rate) as usize;
    let late_to = local_onset + (2.0 * rate) as usize;
    let late = if late_to <= res.len() {
        db(res.power(late_from, late_to))
    } else if late_from + frame * 10 <= res.len() {
        db(res.power(late_from, res.len()))
    } else {
        f64::NAN
    };
    // Duration on a 10 ms smoothed envelope from the onset.
    let long_env = env_db(&res, local_onset, res.len(), frame);
    let smooth: Vec<f64> = (0..long_env.len())
        .map(|k| {
            let lo = k.saturating_sub(2);
            let hi = (k + 3).min(long_env.len());
            db(long_env[lo..hi]
                .iter()
                .map(|d| 10f64.powf(d / 10.0))
                .sum::<f64>()
                / (hi - lo) as f64)
        })
        .collect();
    let speak = smooth
        .iter()
        .take(first / frame)
        .cloned()
        .fold(-200.0, f64::max);
    let ipeak = smooth.iter().position(|&v| v == speak).unwrap_or(0);
    let threshold = if late.is_finite() {
        (speak - 20.0).max(late + 3.0)
    } else {
        speak - 20.0
    };
    let below = (ipeak..smooth.len())
        .find(|&k| smooth[k] < threshold)
        .unwrap_or(smooth.len());
    let duration_ms = below as f64 * frame as f64 / rate * 1000.0;
    let below10 = (ipeak..smooth.len())
        .find(|&k| smooth[k] < speak - 10.0)
        .unwrap_or(smooth.len());
    let duration_10db_ms = below10 as f64 * frame as f64 / rate * 1000.0;
    let lag_search = |max_s: f64| {
        let a = local_onset.saturating_sub((0.005 * rate) as usize);
        let b = (local_onset + first).min(res.len());
        let max_lag = (max_s * rate) as isize;
        let el: f64 = res.left[a..b].iter().map(|v| v * v).sum();
        let er: f64 = res.right[a..b].iter().map(|v| v * v).sum();
        let norm = (el * er).sqrt().max(1e-30);
        let (mut best_d, mut best) = (0isize, 0.0f64);
        for d in -max_lag..=max_lag {
            // sum r[i + d] l[i]: positive d means right later.
            let mut acc = 0.0;
            for i in a..b {
                let j = i as isize + d;
                if j >= 0 && (j as usize) < res.len() {
                    acc += res.right[j as usize] * res.left[i];
                }
            }
            let v = acc / norm;
            if v > best {
                best = v;
                best_d = d;
            }
        }
        (best_d as f64 / rate * 1000.0, best)
    };
    let (lag_ms, lag_correlation) = lag_search(0.0015);
    let (lag_wide_ms, lag_wide_correlation) = lag_search(0.003);

    // Spectrum of -5..45 ms, corrected by the same subtraction on noise.
    let n = 4096;
    let stft = Stft::new((0.05 * rate) as usize, n);
    let start = local_onset as isize - (0.005 * rate) as isize;
    let (mut ba, mut bb): (Vec<Complex<f64>>, Vec<Complex<f64>>) = (Vec::new(), Vec::new());
    let p = stft.power(&res, start, &mut ba, &mut bb);
    let bin = stft.bin_hz(rate);
    let centres = octave_centres();
    let raw = band_powers(&p, bin, &centres, 1.0);
    // Calibration noise (a fixed LCG), the same length and onset.
    let mut state = 0x2545F4914F6CDD1Du64;
    let mut noise = vec![0.0; seg.len()];
    for v in noise.iter_mut() {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *v = ((state >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.1;
    }
    let noise_sig = Signal {
        rate,
        left: noise.clone(),
        right: noise.clone(),
    };
    let noise_res_l = subtract(&noise, local_onset, partials, f0, rate);
    let noise_res = Signal {
        rate,
        left: noise_res_l.clone(),
        right: noise_res_l,
    };
    // Calibrate over the same window position, averaged over a few windows
    // later on too (the loss is stationary after the hold).
    let mut loss = vec![0.0; centres.len()];
    let mut count = 0.0;
    for offset in [0.0, 0.3, 0.6, 0.9] {
        let st = start + (offset * rate) as isize;
        if (st as usize) + stft.n > seg.len() {
            continue;
        }
        let pn = band_powers(
            &stft.power(&noise_sig, st, &mut ba, &mut bb),
            bin,
            &centres,
            1.0,
        );
        let pr = band_powers(
            &stft.power(&noise_res, st, &mut ba, &mut bb),
            bin,
            &centres,
            1.0,
        );
        for k in 0..centres.len() {
            loss[k] += db(pr[k]) - db(pn[k]);
        }
        count += 1.0;
    }
    let band_loss: Vec<f64> = loss
        .iter()
        .map(|l| if count > 0.0 { l / count } else { 0.0 })
        .collect();
    let bands: Vec<f64> = raw
        .iter()
        .zip(&band_loss)
        .map(|(p, l)| db(*p) - l.min(0.0).max(-10.0))
        .collect();
    // Each channel alone, through the same window and correction.
    let mut channel = |x: &[f64]| -> Vec<f64> {
        let one = Signal {
            rate,
            left: x.to_vec(),
            right: x.to_vec(),
        };
        let p = stft.power(&one, start, &mut ba, &mut bb);
        band_powers(&p, bin, &centres, 1.0)
            .iter()
            .zip(&band_loss)
            .map(|(p, l)| db(*p) - l.min(0.0).max(-10.0))
            .collect()
    };
    let bands_left_db = channel(&res.left);
    let bands_right_db = channel(&res.right);
    Knock {
        peak_dbfs: peak_res,
        peak_vs_note_db: peak_res - peak_note,
        energy_vs_note_db: energy_vs_note,
        duration_ms,
        duration_10db_ms,
        lag_ms,
        lag_correlation,
        lag_wide_ms,
        lag_wide_correlation,
        bands_left_db,
        bands_right_db,
        late_floor_vs_note_db: late - peak_note,
        bands_db: bands,
        band_loss_db: band_loss,
        centroid_hz: centroid(&p, bin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::needless_range_loop)] // synthesis by sample index
    fn partials_go_and_a_click_stays() {
        let rate = 48000.0;
        let len = (1.5 * rate) as usize;
        let onset = 2400;
        let f0 = 110.0;
        let mut x = vec![0.0; len];
        let hz: Vec<f64> = (1..=20)
            .map(|n| n as f64 * f0 * (1.0 + 2e-4 * (n * n) as f64).sqrt())
            .collect();
        for (k, &f) in hz.iter().enumerate() {
            for i in onset..len {
                let t = (i - onset) as f64 / rate;
                x[i] += 0.05 / (k + 1) as f64 * (-t).exp() * (2.0 * PI * f * t).sin();
            }
        }
        let note = x.clone();
        // A 3 ms click at the onset.
        for i in onset..onset + 144 {
            x[i] += 0.02 * (2.0 * PI * 2000.0 * (i - onset) as f64 / rate).sin();
        }
        let res = subtract(&note, onset, &hz, f0, rate);
        let late: f64 = res[24000..48000].iter().map(|v| v * v).sum::<f64>();
        let orig: f64 = note[24000..48000].iter().map(|v| v * v).sum::<f64>();
        assert!(
            db(late) - db(orig) < -40.0,
            "partials left {} dB",
            db(late) - db(orig)
        );
        let sig = Signal {
            rate,
            left: x.clone(),
            right: x,
        };
        let k = knock(&sig, onset, len, f0, &hz);
        assert!(k.duration_ms < 25.0, "duration {}", k.duration_ms);
        assert!(k.peak_vs_note_db > -20.0, "peak {}", k.peak_vs_note_db);
    }
}
