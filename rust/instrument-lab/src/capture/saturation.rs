//! Saturation: what the fundamental's own decay predicts. A memoryless
//! nonlinearity makes harmonic k grow as the k-th power of the fundamental's
//! amplitude, so as a note dies away a generated harmonic falls k dB for
//! every dB the fundamental falls; a natural partial follows its own decay.
//! Each clean note's harmonics 1-5 are tracked every 50 ms; each harmonic's
//! level is regressed on the fundamental's, and a slope near k (0.65 k -
//! 1.3 k, r >= 0.9) marks it as generated. Even and odd generated
//! harmonics give the character; the third harmonic at the loudest frame
//! gives an equivalent drive (the g for which tanh(g sin) has that H3/H1).
//! An instrument whose upper partials happen to decay about k times faster
//! can mimic this, so a single note is weak evidence ("possible").
//!
//! The verdict is only "none" when notes decayed far enough (8 dB) to test
//! the law and none showed it, and "unknown" when none could be tested. The
//! THD counts the generated harmonics alone: the instrument's own harmonic
//! content (a bright string's partials, a dark tone's lack of them) is not
//! distortion, and is reported apart as `harmonics_db`.
use super::dsp::{line_fit, median};
use super::notes::Note;
use super::pitch::Spectrum;
use super::{Issue, Signal};

#[derive(Clone, Debug)]
pub struct Saturation {
    /// "detected", "possible" (one note, or under half the testable ones,
    /// shows the law), "none" (notes that decay far enough show no
    /// generated harmonic) or "unknown" (no note decays far enough to
    /// test).
    pub verdict: &'static str,
    /// "odd", "even" or "mixed" when detected.
    pub character: Option<&'static str>,
    /// The generated harmonics (those that grow as the k-th power of the
    /// fundamental) against the fundamental at the loudest frame, median
    /// over the notes that show them, dB: the saturation's distortion, not
    /// the instrument's own harmonic content.
    pub thd_db: Option<f64>,
    /// Even over odd generated harmonics, dB.
    pub even_odd_db: Option<f64>,
    /// All of harmonics 2-5 against the fundamental at the loudest frame
    /// (median over notes), dB: the instrument's own tone with whatever
    /// the treatment added, for information.
    pub harmonics_db: Option<f64>,
    pub drive: Option<f64>,
    /// Per harmonic (2-5): median slope against the fundamental (k means
    /// generated).
    pub slopes: Vec<(usize, f64)>,
    pub notes_used: usize,
    pub notes_with_evidence: usize,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}

/// H3/H1 (dB) of tanh(g sin) over one period.
pub fn tanh_h3_db(g: f64) -> f64 {
    let n = 512;
    let (mut b1, mut b3) = (0.0, 0.0);
    for i in 0..n {
        let p = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
        let y = (g * p.sin()).tanh();
        b1 += y * p.sin();
        b3 += y * (3.0 * p).sin();
    }
    20.0 * (b3.abs() / b1.abs()).max(1e-12).log10()
}
/// The g whose tanh(g sin) gives `h3_db`.
pub fn drive_for_h3(h3_db: f64) -> Option<f64> {
    let (mut lo, mut hi) = (0.01f64, 30.0f64);
    if h3_db <= tanh_h3_db(lo) || h3_db >= tanh_h3_db(hi) {
        return None;
    }
    for _ in 0..60 {
        let mid = (lo * hi).sqrt();
        if tanh_h3_db(mid) < h3_db {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo * hi).sqrt())
}

struct Track {
    h: Vec<[f64; 6]>, // dB per harmonic 1..5 (index 1..=5), NaN when absent
}

fn track(sig: &Signal, note: &Note, to: f64) -> Option<Track> {
    let pitch = note.pitch.as_ref()?;
    let f0 = pitch.hz;
    let b = note.timbre.as_ref().map_or(0.0, |t| t.inharmonicity);
    let len = if f0 >= 100.0 { 8192 } else { 16384 };
    let rate = sig.rate;
    let mut out = Vec::new();
    let mut t = note.event.peak + 0.05;
    while t + len as f64 / rate <= to {
        let a = (t * rate) as usize;
        let s = Spectrum::new(&sig.mono[a..a + len], rate, len, 1);
        let mut h = [f64::NAN; 6];
        for (k, slot) in h.iter_mut().enumerate().skip(1) {
            let kf = k as f64;
            let f = kf * f0 * (1.0 + b * kf * kf).sqrt();
            if f > sig.nyquist * 0.9 {
                break;
            }
            let tol = (0.015 * f).max(2.0 * s.bin_hz);
            if let Some((_, level)) = s.peak(f - tol, f + tol) {
                let around = 0.5 * (s.level(f - 0.5 * f0) + s.level(f + 0.5 * f0));
                if level > around + 10.0 {
                    *slot = level;
                }
            }
        }
        out.push(h);
        t += 0.05;
    }
    (out.len() >= 8).then_some(Track { h: out })
}

/// A harmonic's frames this close (dB) to the lowest level it reaches in a
/// note are taken as its floor and left out of its slope.
const FLOOR_DB: f64 = 10.0;

pub fn analyze(sig: &Signal, notes: &[Note], release_times: &[f64]) -> Saturation {
    let mut used = 0;
    let mut tested = 0;
    let mut evidence = 0;
    let mut odd = 0;
    let mut even = 0;
    let mut thd = Vec::new();
    let mut eo = Vec::new();
    let mut content = Vec::new();
    let mut h3 = Vec::new();
    let mut slopes: Vec<Vec<f64>> = vec![Vec::new(); 6];
    for n in notes
        .iter()
        .filter(|n| n.polyphony.monophonic() && n.pitch.is_some())
    {
        let release = release_times
            .iter()
            .copied()
            .filter(|r| *r > n.event.rise && *r < n.end)
            .fold(n.end, f64::min);
        let Some(tr) = track(sig, n, release - 0.1) else {
            continue;
        };
        let h1: Vec<f64> = tr.h.iter().map(|h| h[1]).collect();
        let valid1: Vec<f64> = h1.iter().copied().filter(|v| v.is_finite()).collect();
        if valid1.len() < 8 {
            continue;
        }
        let range = valid1.iter().copied().fold(f64::MIN, f64::max)
            - valid1.iter().copied().fold(f64::MAX, f64::min);
        let loud = tr.h[0];
        if !loud[1].is_finite() {
            continue;
        }
        used += 1;
        let rel = |k: usize| loud[k] - loud[1];
        let p = |k: usize| {
            if loud[k].is_finite() {
                10f64.powf(rel(k) / 10.0)
            } else {
                0.0
            }
        };
        let total: f64 = (2..=5).map(p).sum();
        if total > 0.0 {
            content.push(10.0 * total.log10());
        }
        if range < 8.0 {
            continue;
        }
        // A note that decays far enough to show a slope is a test of the
        // law; one that does not is no evidence either way.
        tested += 1;
        let mut gen = [false; 6];
        for k in 2..=5 {
            // A harmonic that has sunk to its floor (hiss, or a partial
            // left under it) no longer follows the fundamental: frames
            // within FLOOR_DB of the lowest level it reaches are left out.
            let floor =
                tr.h.iter()
                    .filter(|h| h[1].is_finite() && h[k].is_finite())
                    .map(|h| h[k])
                    .fold(f64::INFINITY, f64::min);
            let (xs, ys): (Vec<f64>, Vec<f64>) =
                tr.h.iter()
                    .filter(|h| h[1].is_finite() && h[k].is_finite() && h[k] >= floor + FLOOR_DB)
                    .map(|h| (h[1], h[k]))
                    .unzip();
            if xs.len() < 6 {
                continue;
            }
            let x_range = xs.iter().copied().fold(f64::MIN, f64::max)
                - xs.iter().copied().fold(f64::MAX, f64::min);
            if x_range < 6.0 {
                continue;
            }
            let (s, _, r) = line_fit(&xs, &ys);
            slopes[k].push(s);
            let kf = k as f64;
            gen[k] = s >= 0.65 * kf && s <= 1.3 * kf && r >= 0.9;
        }
        if std::env::var_os("NOTE_CAPTURE_DEBUG").is_some() {
            eprintln!(
                "saturation note {:.2}: gen {:?} rel {:?}",
                n.event.onset,
                gen,
                (2..=5).map(rel).collect::<Vec<_>>()
            );
        }
        if gen[2] || gen[3] || gen[4] || gen[5] {
            evidence += 1;
            // Character by the generated harmonics' power at the loudest
            // frame: odd under a tenth as much even, even when even leads.
            let power =
                |ks: &[usize]| -> f64 { ks.iter().filter(|k| gen[**k]).map(|k| p(*k)).sum() };
            let (e, o) = (power(&[2, 4]), power(&[3, 5]));
            if e + o > 0.0 {
                thd.push(10.0 * (e + o).log10());
            }
            if e > 0.0 && o > 0.0 {
                eo.push(10.0 * (e / o).log10());
            }
            if o > 0.0 && e < 0.1 * o {
                odd += 1;
            } else if e >= o {
                even += 1;
            } else {
                odd += 1;
                even += 1;
            }
            if gen[3] && loud[3].is_finite() {
                h3.push(rel(3));
            }
        }
    }
    let mut issues = Vec::new();
    let med = |v: &[f64]| (!v.is_empty()).then(|| median(v));
    let slopes_out: Vec<(usize, f64)> = (2..=5)
        .filter(|k| !slopes[*k].is_empty())
        .map(|k| (k, median(&slopes[k])))
        .collect();
    if used == 0 {
        issues.push(Issue::new(
            "attitude.saturation",
            "no clean note sustains long enough to compare its harmonics with its fundamental",
        ));
        return Saturation {
            verdict: "unknown",
            character: None,
            thd_db: None,
            even_odd_db: None,
            drive: None,
            harmonics_db: None,
            slopes: slopes_out,
            notes_used: 0,
            notes_with_evidence: 0,
            confidence: 0.0,
            issues,
        };
    }
    if tested == 0 {
        issues.push(Issue::new(
            "attitude.saturation",
            "no clean note decays 8 dB or more while held, so the harmonics' growth with level cannot be tested",
        ));
    }
    // Half the notes that decay far enough to test the law must show it.
    // One note alone is weak evidence: a real instrument's upper partials
    // can fall about k times faster than its fundamental.
    let detected = evidence * 2 >= tested && evidence >= 2;
    let possible = !detected && evidence >= 1;
    let character = detected.then(|| match (odd * 2 > evidence, even * 2 > evidence) {
        (true, false) => "odd",
        (false, true) => "even",
        _ => "mixed",
    });
    // Each tested note is a chance for the law to show: the share that
    // shows it, and how many, give the confidence either way.
    let chances = |n: usize| 1.0 - 0.6f64.powi(n as i32);
    let confidence = if detected {
        (chances(evidence) * evidence as f64 / tested as f64).min(0.85)
    } else if possible {
        0.5 * evidence as f64 / tested.max(1) as f64
    } else if tested > 0 {
        chances(tested).min(0.8)
    } else {
        0.0
    };
    Saturation {
        verdict: if detected {
            "detected"
        } else if possible {
            "possible"
        } else if tested > 0 {
            "none"
        } else {
            "unknown"
        },
        character,
        thd_db: (detected || possible).then(|| med(&thd)).flatten(),
        even_odd_db: (detected || possible).then(|| med(&eo)).flatten(),
        harmonics_db: med(&content),
        drive: if detected {
            med(&h3).and_then(drive_for_h3)
        } else {
            None
        },
        slopes: slopes_out,
        notes_used: used,
        notes_with_evidence: evidence,
        confidence,
        issues,
    }
}
