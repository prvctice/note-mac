//! Dynamics: peak, RMS and crest factor of the sounding parts, integrated
//! loudness and loudness range (EBU Tech 3342), and an estimate of the
//! compression applied.
//!
//! Compression leaves a mark on decays. A note that dies away at a steady
//! rate (a straight line in dB) comes out of a compressor flattened by the
//! ratio while it is above the threshold and at its own rate below, so the
//! decay *steepens* at the threshold. Natural double decays (piano) do the
//! opposite: they get shallower. Each decay (peak envelope, before any
//! release) is fitted with two joined lines; steepening knees that agree in
//! level across notes give the threshold (at the output, so threshold plus
//! any makeup gain) and the slope ratio gives the ratio. The release time
//! comes from simulating a log-domain compressor on the straight-line dry
//! decay and fitting its release to the knee's rounding; it is reported only
//! when the fit can tell release times apart.
//!
//! "Detected" takes two or more knees that agree within 5 dB and outnumber
//! the straight decays that pass through the same level where a knee could
//! show; fewer or scattered knees are "possible" (a natural double decay can
//! steepen once), never a compressor.
use super::dsp::{db, least_squares, line_fit, median, quantile};
use super::notes::Note;
use super::{Issue, Signal};

#[derive(Clone, Debug)]
pub struct Compression {
    /// "detected", "possible" (some decays steepen, too few or too
    /// scattered to tell), "none" or "unknown" (too few free decays).
    pub verdict: &'static str,
    pub threshold_db: Option<f64>,
    pub ratio: Option<f64>,
    pub release_ms: Option<f64>,
    /// The range of release times that fit nearly as well.
    pub release_range_ms: Option<(f64, f64)>,
    pub decays_used: usize,
    pub confidence: f64,
    pub evidence: String,
}
#[derive(Clone, Debug)]
pub struct Dynamics {
    pub peak_db: f64,
    pub rms_db: f64,
    pub crest_db: f64,
    pub integrated_lufs: Option<f64>,
    pub loudness_range: Option<f64>,
    pub compression: Compression,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}

const HOP: f64 = 0.01;

/// EBU Tech 3342 loudness range: short-term (3 s) K-weighted loudness every
/// 100 ms, absolute gate -70 LUFS, relative gate -20 LU, 10th to 95th
/// percentile. `None` under 3 s or when nothing passes the gates.
pub fn loudness_range(left: &[f64], right: &[f64], rate: f64) -> Option<f64> {
    let block = (0.1 * rate) as usize;
    if left.len() < 30 * block {
        return None;
    }
    let weigh = |x: &[f64]| -> Vec<f64> {
        let mut f = crate::analysis::k_weighting(rate);
        x.iter()
            .map(|v| {
                let a = f[0].process(*v);
                f[1].process(a)
            })
            .collect()
    };
    let (l, r) = (weigh(left), weigh(right));
    let blocks: Vec<f64> = (0..left.len() / block)
        .map(|i| {
            let a = i * block;
            (a..a + block)
                .map(|j| l[j] * l[j] + r[j] * r[j])
                .sum::<f64>()
                / block as f64
        })
        .collect();
    let st: Vec<f64> = (0..=blocks.len() - 30)
        .map(|i| blocks[i..i + 30].iter().sum::<f64>() / 30.0)
        .collect();
    let lufs = |p: f64| -0.691 + 10.0 * p.max(1e-30).log10();
    let gated: Vec<f64> = st.iter().copied().filter(|p| lufs(*p) > -70.0).collect();
    if gated.is_empty() {
        return None;
    }
    let mean = gated.iter().sum::<f64>() / gated.len() as f64;
    let rel = lufs(mean) - 20.0;
    let vals: Vec<f64> = gated
        .iter()
        .map(|p| lufs(*p))
        .filter(|v| *v > rel)
        .collect();
    if vals.is_empty() {
        return None;
    }
    Some(quantile(&vals, 0.95) - quantile(&vals, 0.1))
}

/// Peak envelope: max |x| over both channels in 20 ms windows every 10 ms.
fn peak_envelope(sig: &Signal) -> Vec<f64> {
    let hop = (HOP * sig.rate) as usize;
    let n = sig.mono.len() / hop;
    (0..n)
        .map(|i| {
            let a = (i * hop).saturating_sub(hop / 2);
            let b = (i * hop + hop + hop / 2).min(sig.mono.len());
            let m = (a..b)
                .map(|j| sig.left[j].abs().max(sig.right[j].abs()))
                .fold(0.0, f64::max);
            20.0 * m.max(1e-15).log10()
        })
        .collect()
}

struct Knee {
    level: f64,
    ratio: f64,
    times: Vec<f64>,
    obs: Vec<f64>,
    late_slope: f64,
    late_intercept: f64,
}

/// Two joined lines through a decay: (knee, or None when one line does).
fn two_lines(t: &[f64], y: &[f64]) -> Option<Knee> {
    let n = t.len();
    if n < 20 {
        return None;
    }
    let (m, c, _) = line_fit(t, y);
    let sse1: f64 = t
        .iter()
        .zip(y)
        .map(|(a, b)| (b - (m * a + c)).powi(2))
        .sum();
    let mut best: Option<(f64, f64, f64, f64, f64)> = None; // sse, tk, c0, c1, c2
    for j in (n / 5)..(4 * n / 5) {
        let tk = t[j];
        let basis = vec![
            vec![1.0; n],
            t.to_vec(),
            t.iter().map(|v| (v - tk).max(0.0)).collect(),
        ];
        let Some(p) = least_squares(&basis, y) else {
            continue;
        };
        let sse: f64 = (0..n)
            .map(|i| (y[i] - (p[0] + p[1] * t[i] + p[2] * (t[i] - tk).max(0.0))).powi(2))
            .sum();
        if best.is_none_or(|b| sse < b.0) {
            best = Some((sse, tk, p[0], p[1], p[2]));
        }
    }
    let (sse2, tk, c0, c1, c2) = best?;
    let (m1, m2) = (c1, c1 + c2);
    if !(m1 < 0.0 && m2 < 0.0 && m2 / m1 >= 1.3 && sse1 >= 3.0 * sse2.max(1e-9)) {
        return None;
    }
    Some(Knee {
        level: c0 + c1 * tk,
        ratio: m2 / m1,
        times: t.to_vec(),
        obs: y.to_vec(),
        late_slope: m2,
        late_intercept: c0 + c1 * tk - m2 * tk,
    })
}

/// A log-domain compressor on the dry line: the output in dB.
fn simulate(k: &Knee, threshold: f64, ratio: f64, release: f64) -> Vec<f64> {
    let a = (-HOP / release).exp();
    let mut gr = 0.0;
    k.times
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let x = k.late_intercept + k.late_slope * t;
            let target = ((x - threshold) * (1.0 - 1.0 / ratio)).max(0.0);
            gr = if i == 0 || target > gr {
                target
            } else {
                a * gr + (1.0 - a) * target
            };
            x - gr
        })
        .collect()
}

pub fn analyze(sig: &Signal, notes: &[Note], noise_db: f64, release_times: &[f64]) -> Dynamics {
    let env = peak_envelope(sig);
    let rate = sig.rate;
    let mut issues = Vec::new();
    let peak = sig
        .left
        .iter()
        .chain(&sig.right)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    let power = sig.power_envelope(0.05, 0.05);
    let floor = if noise_db.is_finite() {
        noise_db + 10.0
    } else {
        -100.0
    };
    let active: Vec<f64> = power.iter().copied().filter(|p| db(*p) > floor).collect();
    let rms_db = if active.is_empty() {
        f64::NEG_INFINITY
    } else {
        db(active.iter().sum::<f64>() / active.len() as f64)
    };
    let peak_db = 20.0 * peak.max(1e-15).log10();
    let lra = loudness_range(&sig.left, &sig.right, rate);
    if lra.is_none() {
        issues.push(Issue::new(
            "attitude.dynamics",
            "under 3 s of sound, so no loudness range",
        ));
    }
    let f32s = |x: &[f64]| x.iter().map(|v| *v as f32).collect::<Vec<f32>>();
    let integrated =
        crate::analysis::integrated_loudness(&f32s(&sig.left), &f32s(&sig.right), rate);
    // Decays: each a knee, or straight with the level range it covers.
    let mut knees = Vec::new();
    let mut straight: Vec<(f64, f64)> = Vec::new();
    for n in notes {
        let from = n.event.peak + 0.03;
        let release = release_times
            .iter()
            .copied()
            .filter(|r| *r > n.event.rise && *r < n.end)
            .fold(n.end, f64::min);
        let to = (release - 0.15).min(n.end - 0.01);
        let a = (from / HOP) as usize;
        let b = ((to / HOP) as usize).min(env.len());
        if b <= a + 20 {
            continue;
        }
        let top = env[a..b].iter().copied().fold(f64::MIN, f64::max);
        let (t, y): (Vec<f64>, Vec<f64>) = (a..b)
            .take_while(|&i| env[i] > noise_db.max(-120.0) + 15.0)
            .map(|i| (i as f64 * HOP, env[i]))
            .unzip();
        if y.len() < 20 || top - y.last().unwrap() < 15.0 {
            continue;
        }
        match two_lines(&t, &y) {
            Some(k) => knees.push(k),
            None => straight.push((top, *y.last().unwrap())),
        }
    }
    let used = knees.len() + straight.len();
    let compression = if knees.is_empty() {
        if straight.len() >= 2 {
            let straight = straight.len();
            Compression {
                verdict: "none",
                threshold_db: None,
                ratio: None,
                release_ms: None,
                release_range_ms: None,
                decays_used: used,
                // Each straight decay is a chance for a compressor to show.
                confidence: (1.0 - 0.6f64.powi(straight as i32)).min(0.85),
                evidence: format!(
                    "{straight} decays fall without steepening: no sign of compression above {:.0} dBFS",
                    floor + 5.0
                ),
            }
        } else {
            issues.push(Issue::new(
                "attitude.dynamics.compression",
                "too few notes decay freely to tell whether the sound was compressed",
            ));
            Compression {
                verdict: "unknown",
                threshold_db: None,
                ratio: None,
                release_ms: None,
                release_range_ms: None,
                decays_used: used,
                confidence: 0.0,
                evidence: "too few free decays".into(),
            }
        }
    } else {
        let levels: Vec<f64> = knees.iter().map(|k| k.level).collect();
        let ratios: Vec<f64> = knees.iter().map(|k| k.ratio).collect();
        let level = median(&levels);
        let ratio = median(&ratios);
        let spread = if levels.len() >= 2 {
            quantile(&levels, 1.0) - quantile(&levels, 0.0)
        } else {
            f64::NAN
        };
        let consistent = levels.len() >= 2 && spread <= 5.0;
        // Fit threshold and release by simulation.
        let mut grid = Vec::new();
        let releases: Vec<f64> = (0..40)
            .map(|i| 0.005 * 600f64.powf(i as f64 / 39.0))
            .collect();
        let ratios: Vec<f64> = (0..16)
            .map(|i| 1.3 * (12.0f64 / 1.3).powf(i as f64 / 15.0))
            .collect();
        for ti in -16..=16 {
            let th = level + 0.5 * ti as f64;
            for &ri in &ratios {
                for &rel in &releases {
                    let cost: f64 = knees
                        .iter()
                        .map(|k| {
                            simulate(k, th, ri, rel)
                                .iter()
                                .zip(&k.obs)
                                .map(|(a, b)| (a - b).powi(2))
                                .sum::<f64>()
                        })
                        .sum();
                    grid.push((cost, th, ri, rel));
                }
            }
        }
        let best =
            grid.iter().copied().fold(
                (f64::MAX, 0.0, 0.0, 0.0),
                |a, b| if b.0 < a.0 { b } else { a },
            );
        let near: Vec<f64> = grid
            .iter()
            .filter(|g| g.0 <= best.0 * 1.25 + 1e-9)
            .map(|g| g.3)
            .collect();
        let (rlo, rhi) = (quantile(&near, 0.0), quantile(&near, 1.0));
        let detectable = rhi / rlo <= 5.0 && rhi < releases[39] * 0.9 && rlo > releases[0] * 1.1;
        // Straight decays that pass through the knee's level where a knee
        // can be found (the two-line fit places knees in the middle three
        // fifths of a decay) would have steepened there too: they speak
        // against a compressor.
        let against = straight
            .iter()
            .filter(|(top, bottom)| {
                let r = top - bottom;
                level < top - 0.2 * r - 2.0 && level > bottom + 0.2 * r + 2.0
            })
            .count();
        // A compressor shows on every decay that crosses its threshold, at
        // one level: two or more knees that agree within 5 dB and outnumber
        // the straight decays through the same level. One knee, scattered
        // knees or outvoted ones are only possible (a natural double decay
        // can steepen once).
        let detected = consistent && knees.len() > against;
        // Each agreeing knee halves the chance it is a coincidence; their
        // spread (up to 5 dB) and the straight decays through the same
        // level take from it.
        let confidence = if detected {
            let n = knees.len() as f64;
            (1.0 - 0.5f64.powf(n)) * (1.0 - 0.04 * spread) * (n / (n + against as f64))
        } else {
            0.0
        }
        .clamp(0.0, 0.9);
        if !detectable {
            issues.push(Issue::new(
                "attitude.dynamics.compression.release",
                "the decays do not pin down the compressor's release time",
            ));
        }
        if !detected {
            issues.push(Issue::new(
                "attitude.dynamics.compression",
                format!(
                    "{} decay{} steepen{} ({}), {} straight through the same level: possible compression, not enough to tell",
                    knees.len(),
                    if knees.len() == 1 { "" } else { "s" },
                    if knees.len() == 1 { "s" } else { "" },
                    if knees.len() >= 2 && !consistent {
                        format!("knees spread over {spread:.1} dB")
                    } else {
                        "one knee is not a threshold".into()
                    },
                    against
                ),
            ));
        }
        Compression {
            verdict: if detected { "detected" } else { "possible" },
            threshold_db: Some(best.1),
            ratio: Some(best.2),
            release_ms: detectable.then_some(best.3 * 1000.0),
            release_range_ms: detectable.then_some((rlo * 1000.0, rhi * 1000.0)),
            decays_used: used,
            confidence,
            evidence: format!(
                "{} of {} decays steepen at {:.1} dBFS (spread {:.1} dB), slope ratio {:.1}",
                knees.len(),
                used,
                level,
                if spread.is_finite() { spread } else { 0.0 },
                ratio
            ),
        }
    };
    Dynamics {
        peak_db,
        rms_db,
        crest_db: peak_db - rms_db,
        integrated_lufs: integrated,
        loudness_range: lra,
        // Peak, RMS and crest settle over a few seconds of sound.
        confidence: (active.len() as f64 * 0.05 / 5.0).min(1.0) * 0.95,
        compression,
        issues,
    }
}
