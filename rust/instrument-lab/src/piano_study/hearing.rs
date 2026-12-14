//! What a listener would hear differ between a render and its recording
//! (BASS2.md): a small auditory model, so the remaining differences are
//! ranked by how audible they are, not by how many dB they are off.
//!
//! - **Filterbank**: 4th-order gammatone filters one ERB wide, one per
//!   ERB-number (Cam) from 25 Hz to 16 kHz (39 bands), run as complex
//!   one-pole cascades on the signal shifted to baseband; each band's
//!   power is its envelope's square, twice (a sinusoid's mean square).
//! - **Level**: a full-scale sinusoid plays at [`FULL_SCALE_SPL`] dB SPL
//!   (a loud bass note then peaks near 90 dB SPL, a soft one near 65).
//! - **Time**: 1 ms frames, each band's power smoothed by a one-pole of
//!   [`TAU_S`] (loudness's temporal window).
//! - **Masking**: each band's excitation is its own power plus its
//!   neighbours', spread by 27 dB per Cam downwards and
//!   `24 + 230 / f - 0.2 L` dB per Cam upwards (a loud low partial masks
//!   further up than down).
//! - **Loudness**: Zwicker's specific loudness against the threshold in
//!   quiet (Terhardt's formula), `0.08 (E_thr / E_0)^0.23 ((0.5 + 0.5 E /
//!   E_thr)^0.23 - 1)`, in sone per band: a component under the
//!   threshold or masked by a neighbour adds nothing; a loud one is
//!   compressed.
//!
//! The distance is the specific loudness's absolute difference, render
//! against recording, summed over bands (sone), averaged over each window's
//! frames and both channels. The windows run from the recording's first
//! sound and main (see [`super::arrival::first_and_main`]): the lead-in
//! (first sound - 40 ms to main, so a render's earlier start counts), the attack (main to +50 ms), the early
//! sound (+50 to +300 ms) and the sustain (+0.3 to +2 s); the band groups
//! are under 60 Hz, 60-250 Hz, 250 Hz-1 kHz, 1-4 kHz and over 4 kHz.
//!
//! Beside it the **buzz**: per band over 500 Hz, how much its power
//! (1 ms frames, a 1 ms window) swings about its own 30 ms mean over main
//! +20..+300 ms (standard deviation over mean), averaged over the bands
//! weighted by the recording's loudness there. A phase-locked pulse train
//! (every partial in step) reads high: several unresolved partials beat
//! into one spike a period.
use super::{db, Signal};

/// The level of a full-scale sinusoid, dB SPL.
pub const FULL_SCALE_SPL: f64 = 95.0;
/// The loudness's temporal window, seconds (one-pole): long enough that a
/// bass note's swing within each period (which [`Heard::buzz`] reads on
/// its own) does not count as a loudness difference, short enough to keep
/// the attack's shape.
pub const TAU_S: f64 = 0.008;
/// The buzz's window, seconds.
pub const BUZZ_TAU_S: f64 = 0.001;
/// The band groups' edges, Hz.
pub const GROUPS: [(f64, f64); 5] = [
    (0.0, 60.0),
    (60.0, 250.0),
    (250.0, 1000.0),
    (1000.0, 4000.0),
    (4000.0, 30000.0),
];
pub const GROUP_NAMES: [&str; 5] = ["<60", "60-250", "250-1k", "1-4k", ">4k"];
/// The windows: (name, from, to) in seconds; `from` and `to` are read from
/// the first sound (`lead`, to main) or from main.
pub const WINDOWS: [&str; 4] = ["lead-in", "attack", "early", "sustain"];

pub fn cam(hz: f64) -> f64 {
    21.4 * (4.37e-3 * hz + 1.0).log10()
}

pub fn cam_hz(c: f64) -> f64 {
    (10f64.powf(c / 21.4) - 1.0) / 4.37e-3
}

pub fn erb(hz: f64) -> f64 {
    24.7 * (4.37e-3 * hz + 1.0)
}

/// The bands' centres, Hz: one per Cam from 25 Hz to 16 kHz.
pub fn centres() -> Vec<f64> {
    let (a, b) = (cam(25.0), cam(16000.0));
    let mut out = Vec::new();
    let mut c = a;
    while c <= b + 1e-9 {
        out.push(cam_hz(c));
        c += 1.0;
    }
    out
}

/// The threshold in quiet, dB SPL (Terhardt).
pub fn threshold_db(hz: f64) -> f64 {
    let k = hz.max(20.0) / 1000.0;
    3.64 * k.powf(-0.8) - 6.5 * (-0.6 * (k - 3.3) * (k - 3.3)).exp() + 1e-3 * k.powi(4)
}

/// One channel's band powers (mean square, full-scale units) in frames of
/// `hop` samples from `from`, smoothed by a one-pole of `tau` seconds:
/// `[frame][band]`.
pub fn band_powers(
    x: &[f64],
    rate: f64,
    from: isize,
    frames: usize,
    hop: usize,
    tau: f64,
) -> Vec<Vec<f64>> {
    let cs = centres();
    let mut out = vec![vec![0.0; cs.len()]; frames];
    let total = frames * hop;
    let smooth = (-(hop as f64) / (tau * rate)).exp();
    for (j, &fc) in cs.iter().enumerate() {
        let b = 1.019 * erb(fc);
        let p = (-std::f64::consts::TAU * b / rate).exp();
        let w = std::f64::consts::TAU * fc / rate;
        // Run in from 60 ms before (whole frames) so each filter and the
        // smoothing have settled.
        let pre = ((0.06 * rate) as usize).div_ceil(hop) as isize * hop as isize;
        let mut y = [(0.0f64, 0.0f64); 4];
        let mut acc = 0.0;
        let mut s = 0.0;
        for i in (from - pre)..(from + total as isize) {
            let v = if i >= 0 && (i as usize) < x.len() {
                x[i as usize]
            } else {
                0.0
            };
            let ph = w * i as f64;
            let mut re = v * ph.cos();
            let mut im = -v * ph.sin();
            for st in y.iter_mut() {
                st.0 = p * st.0 + (1.0 - p) * re;
                st.1 = p * st.1 + (1.0 - p) * im;
                re = st.0;
                im = st.1;
            }
            acc += 2.0 * (re * re + im * im);
            let k = (i - from + pre) as usize;
            if (k + 1).is_multiple_of(hop) {
                s = smooth * s + (1.0 - smooth) * acc / hop as f64;
                acc = 0.0;
                if i >= from {
                    out[(i - from) as usize / hop][j] = s;
                }
            }
        }
    }
    out
}

/// Specific loudness, sone per band, from one frame's band powers.
pub fn loudness(powers: &[f64]) -> Vec<f64> {
    let cs = centres();
    let levels: Vec<f64> = powers
        .iter()
        .map(|&p| db(p) + FULL_SCALE_SPL - 3.0103)
        .collect();
    let mut out = vec![0.0; cs.len()];
    for (j, o) in out.iter_mut().enumerate() {
        // Excitation: the band's own power and its neighbours' spread.
        let mut e = 0.0;
        for (i, &l) in levels.iter().enumerate() {
            let d = j as f64 - i as f64;
            let att = if d == 0.0 {
                0.0
            } else if d > 0.0 {
                // Masker i below band j: spreads upwards.
                (24.0 + 230.0 / cs[i] - 0.2 * l).clamp(5.0, 40.0) * d
            } else {
                27.0 * -d
            };
            e += 10f64.powf((l - att) / 10.0);
        }
        let thr = 10f64.powf(threshold_db(cs[j]) / 10.0);
        let n = 0.08 * thr.powf(0.23) * ((0.5 + 0.5 * e / thr).powf(0.23) - 1.0);
        *o = n.max(0.0);
    }
    out
}

/// One take's readings: per window and band group, the mean |render -
/// recording| specific loudness (sone), the mean signed difference, and
/// the recording's own loudness; the buzz, render and recording.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    pub abs: [[f64; 5]; 4],
    pub signed: [[f64; 5]; 4],
    pub reference: [[f64; 5]; 4],
    pub buzz: (f64, f64),
    /// When the whole loudness first reaches [`RISE_SHARES`] of its
    /// loudest within main +100 ms, ms re the recording's main: render,
    /// recording.
    pub rise: ([f64; 3], [f64; 3]),
    /// How far the render was slid from the alignment given, ms
    /// (positive: its sound taken later).
    pub slide_ms: f64,
}

/// How far before the recording's first sound the lead-in is read, ms.
pub const LEAD_MS: usize = 40;
/// The shares of the loudest whose times [`Heard::rise`] reads.
pub const RISE_SHARES: [f64; 3] = [0.05, 0.25, 0.5];

impl Heard {
    /// The whole distance in window `w` (sone).
    pub fn window(&self, w: usize) -> f64 {
        self.abs[w].iter().sum()
    }
}

fn groups_of(cs: &[f64]) -> Vec<usize> {
    cs.iter()
        .map(|&f| GROUPS.iter().position(|g| f >= g.0 && f < g.1).unwrap_or(4))
        .collect()
}

/// How far either way [`hear`] slides the render to find where it sounds
/// most like the recording, ms.
pub const SLIDE_MS: usize = 30;

/// Compare a render with its recording: the render's frame `or` lines up
/// with the recording's `ox`; `gain` level-matches the render. A listener
/// hears each clip from its own start, not against a clock, so the render
/// is then slid within [`SLIDE_MS`] (1 ms steps) so that both are first
/// heard together: their whole loudness first reaching 5 % of its loudest
/// (`Heard::slide_ms`).
pub fn hear(render: &Signal, reference: &Signal, or: usize, ox: usize, gain: f64) -> Heard {
    let rate = reference.rate;
    let ms = (0.001 * rate) as usize;
    let cs = centres();
    let grp = groups_of(&cs);
    let (first, main) = super::arrival::first_and_main(reference).unwrap_or((ox, ox));
    // From 40 ms before the recording's first sound (silence before its
    // file starts), so a render's earlier lead-in is heard too.
    let lead = (main - first) / ms + LEAD_MS;
    let span_ms = lead + 2000;
    let start = main as isize - (lead * ms) as isize;
    let rstart = start + or as isize - ox as isize - (SLIDE_MS * ms) as isize;
    let mut out = Heard::default();
    let windows = [
        (0usize, lead),
        (lead, lead + 50),
        (lead + 50, lead + 300),
        (lead + 300, span_ms),
    ];
    // Both channels' specific loudness: the render over a span slid either way.
    let mut nr = Vec::new();
    let mut nx = Vec::new();
    let mut pr = Vec::new();
    let mut px = Vec::new();
    for ch in 0..2 {
        let (xr, xx) = if ch == 0 {
            (&render.left, &reference.left)
        } else {
            (&render.right, &reference.right)
        };
        let scaled: Vec<f64> = xr.iter().map(|v| v * gain).collect();
        let r = band_powers(&scaled, rate, rstart, span_ms + 2 * SLIDE_MS, ms, TAU_S);
        let x = band_powers(xx, rate, start, span_ms, ms, TAU_S);
        nr.push(r.iter().map(|p| loudness(p)).collect::<Vec<_>>());
        nx.push(x.iter().map(|p| loudness(p)).collect::<Vec<_>>());
        pr.push(band_powers(
            &scaled,
            rate,
            rstart,
            span_ms + 2 * SLIDE_MS,
            ms,
            BUZZ_TAU_S,
        ));
        px.push(band_powers(xx, rate, start, span_ms, ms, BUZZ_TAU_S));
    }
    // Where each is first heard: its whole loudness at 5 % of its loudest
    // (the render's over its slid span, the recording's to main +300 ms).
    let whole = |n: &[Vec<Vec<f64>>], k: usize| -> f64 {
        0.5 * (n[0][k].iter().sum::<f64>() + n[1][k].iter().sum::<f64>())
    };
    let heard_at = |n: &[Vec<Vec<f64>>], len: usize| -> Option<usize> {
        let t: Vec<f64> = (0..len).map(|k| whole(n, k)).collect();
        let top = t.iter().cloned().fold(0.0, f64::max);
        t.iter().position(|&v| v >= RISE_SHARES[0] * top)
    };
    let fx = heard_at(&nx, lead + 300);
    let fr = heard_at(&nr, lead + 300 + 2 * SLIDE_MS);
    // The render's frame `k + d` sits at the recording's `k`.
    let d = match (fx, fr) {
        (Some(a), Some(b)) => b.saturating_sub(a).min(2 * SLIDE_MS),
        _ => SLIDE_MS,
    };
    out.slide_ms = d as f64 - SLIDE_MS as f64;
    let mut buzz = (0.0, 0.0);
    let mut total = (vec![0.0; lead + 300], vec![0.0; lead + 300]);
    for ch in 0..2 {
        let (nr, nx, pr, px) = (&nr[ch][d..], &nx[ch], &pr[ch][d..], &px[ch]);
        for (w, &(a, b)) in windows.iter().enumerate() {
            let b = b.min(span_ms);
            if b <= a {
                continue;
            }
            let count = (b - a) as f64;
            for k in a..b {
                for j in 0..cs.len() {
                    let g = grp[j];
                    out.abs[w][g] += 0.5 * (nr[k][j] - nx[k][j]).abs() / count;
                    out.signed[w][g] += 0.5 * (nr[k][j] - nx[k][j]) / count;
                    out.reference[w][g] += 0.5 * nx[k][j] / count;
                }
            }
        }
        for k in 0..lead + 300 {
            total.0[k] += 0.5 * nr[k].iter().sum::<f64>();
            total.1[k] += 0.5 * nx[k].iter().sum::<f64>();
        }
        // The buzz: main +20..+300 ms, bands over 500 Hz.
        let a = lead + 20;
        let b = (lead + 300).min(span_ms);
        let fluct = |p: &[Vec<f64>], j: usize| -> f64 {
            let e: Vec<f64> = (a..b).map(|k| p[k][j]).collect();
            if e.len() < 60 {
                return f64::NAN;
            }
            let half = 15usize;
            let (mut num, mut den) = (0.0, 0.0);
            for i in half..e.len() - half {
                let m = e[i - half..=i + half].iter().sum::<f64>() / (2 * half + 1) as f64;
                num += (e[i] - m) * (e[i] - m);
                den += m;
            }
            let n = (e.len() - 2 * half) as f64;
            (num / n).sqrt() / (den / n).max(1e-30)
        };
        let (mut wsum, mut br, mut bx) = (0.0, 0.0, 0.0);
        for j in 0..cs.len() {
            if cs[j] < 500.0 {
                continue;
            }
            let wgt: f64 = (a..b).map(|k| nx[k][j]).sum();
            let (fr, fx) = (fluct(pr, j), fluct(px, j));
            if fr.is_finite() && fx.is_finite() && wgt > 0.0 {
                wsum += wgt;
                br += wgt * fr;
                bx += wgt * fx;
            }
        }
        if wsum > 0.0 {
            buzz.0 += 0.5 * br / wsum;
            buzz.1 += 0.5 * bx / wsum;
        }
    }
    out.buzz = buzz;
    // How each grows: when its whole loudness first reaches each share of
    // its loudest over the first 100 ms after main, ms re main.
    let rise = |t: &[f64]| -> [f64; 3] {
        let top = t[..lead + 100].iter().cloned().fold(0.0, f64::max);
        let mut r = [f64::NAN; 3];
        for (i, share) in RISE_SHARES.iter().enumerate() {
            if let Some(k) = t.iter().position(|&v| v >= share * top) {
                r[i] = k as f64 - lead as f64;
            }
        }
        r
    };
    out.rise = (rise(&total.0), rise(&total.1));
    out
}

/// Both signals' loudness per band group, 1 ms frames (summed over both
/// channels' mean), from `before` ms ahead of the recording's first sound
/// for `count` ms, as text rows: ms, then render / recording per group.
pub fn dump(
    render: &Signal,
    reference: &Signal,
    or: usize,
    ox: usize,
    gain: f64,
    before: usize,
    count: usize,
) -> String {
    let rate = reference.rate;
    let ms = (0.001 * rate) as usize;
    let cs = centres();
    let grp = groups_of(&cs);
    let (first, main) = super::arrival::first_and_main(reference).unwrap_or((ox, ox));
    let start = first as isize - (before * ms) as isize;
    let rstart = start + or as isize - ox as isize;
    let mut rows = vec![[[0.0f64; 5]; 2]; count];
    for ch in 0..2 {
        let (xr, xx) = if ch == 0 {
            (&render.left, &reference.left)
        } else {
            (&render.right, &reference.right)
        };
        let scaled: Vec<f64> = xr.iter().map(|v| v * gain).collect();
        let pr = band_powers(&scaled, rate, rstart, count, ms, TAU_S);
        let px = band_powers(xx, rate, start, count, ms, TAU_S);
        for k in 0..count {
            let (a, b) = (loudness(&pr[k]), loudness(&px[k]));
            for j in 0..cs.len() {
                rows[k][0][grp[j]] += 0.5 * a[j];
                rows[k][1][grp[j]] += 0.5 * b[j];
            }
        }
    }
    let mut s = format!(
        "first sound at 0 ms, main at {} ms; per group render / recording, sone\nms | {}\n",
        (main as isize - first as isize) / ms as isize,
        GROUP_NAMES.join(" | ")
    );
    for (k, r) in rows.iter().enumerate() {
        s.push_str(&format!("{:4}", k as isize - before as isize));
        for (a, b) in r[0].iter().zip(&r[1]) {
            s.push_str(&format!(" | {a:5.2} {b:5.2}"));
        }
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_under_the_threshold_is_not_heard() {
        // 30 Hz at -70 dBFS: about 25 dB SPL, under the 60 dB threshold.
        let p = vec![10f64.powf(-70.0 / 10.0) / 2.0; centres().len()];
        let mut q = vec![0.0; centres().len()];
        q[0] = p[0];
        assert!(loudness(&q)[0] < 1e-6);
        // At 1 kHz it is heard.
        let j = centres().iter().position(|&f| f > 1000.0).unwrap();
        let mut q = vec![0.0; centres().len()];
        q[j] = 10f64.powf(-50.0 / 10.0) / 2.0;
        assert!(loudness(&q)[j] > 0.05, "{}", loudness(&q)[j]);
    }

    #[test]
    fn a_sinusoid_reads_its_mean_square_in_its_band() {
        let rate = 48000.0;
        let cs = centres();
        let j = cs.iter().position(|&f| f > 1000.0).unwrap();
        let f = cs[j];
        let x: Vec<f64> = (0..48000)
            .map(|i| 0.1 * (std::f64::consts::TAU * f * i as f64 / rate).sin())
            .collect();
        let p = band_powers(&x, rate, 24000, 10, 48, TAU_S);
        let v = p[5][j];
        assert!((db(v) - db(0.005)).abs() < 0.5, "{}", db(v));
    }
}
