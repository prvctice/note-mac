//! The bass law keys' partial levels (PARTIALS.md).
//!
//! BASS2 found that what still gives the bass away is the strings of the
//! keys without a recording, and inside them their partial levels. The
//! whole-keyboard level law is a smooth surface in key and log2 partial
//! number. In the bass the lowest partials' levels are not a function of
//! partial number: the board radiates poorly below its lowest modes, so
//! partial `n` of a key is quiet when `n f0` is low, whatever `n` is. On
//! the recordings the first three partials of every bass and tenor key,
//! against its partials 4-6, fall on one high-pass in frequency (R^2 0.75,
//! corner near 120 Hz) far better than on any law in partial number (0.04)
//! and as well as a line in key per partial number (0.70, twice the
//! parameters). In key and partial number that is a ridge running across
//! the surface (the knee at partial 4 on A0, 2 on A1, 1 on A2), which the
//! surface's smoothing flattens; leaving one key out moves its low
//! partials by 2-7 dB.
//!
//! **The law.** For the bass keys without a recording (A0-B2), a level
//! surface in key and log2 partial number fitted on the fitted keys'
//! levels with the strike notch and a shared radiation high-pass in
//! frequency, `-slope log2(corner / f)` dB below `corner`, taken out; the
//! high-pass put back at each partial's own frequency. The corner and
//! slope are chosen by leave-one-key-out cross-validation over the fitted
//! bass keys only (every fitted key's levels still fit the surface, at the
//! whole-keyboard law's smoothing). The neighbours' residuals against it
//! are weighted as the whole-keyboard law's are, the weight learnt on the
//! fitted bass keys.
//!
//! **Above the tracked partials** (n > 40), which no decay reading
//! reaches, two more laws in frequency (Tim heard the BASS2 law keys as
//! "twangy", "hollow", "a synth grittiness": their 4-8 kHz band stood up
//! to 15 dB over the recordings' in the sustain):
//! - [`HighDecay`]: each such partial is one mode decaying at
//!   `b1 + b3 (f / 1 kHz)^2` dB/s, fitted to the fitted bass keys' early
//!   decays (the decay surfaces extrapolated there rang 6 s at 5 kHz with a
//!   45 s aftersound);
//! - [`FoundShare`]: such a partial carries only the share of power a
//!   recording shows: above partial 40 a fitted bass key's recordings show
//!   fewer and fewer of its partials (0.4 at 4 kHz, 0.1 at 8 kHz), the
//!   rest under the room's floor, while a law key played every one at the
//!   level of the few that stood out.
//!
//! Every key from C3 up, and every fitted key, keeps the whole-keyboard
//! laws: `--bass-levels off` bakes BASS2's tables bit for bit, and
//! `--bass-share off` leaves the found share out.
use super::bass::Highpass;
use super::fit::{Role, KEY_RANGE, Q, X_RANGE};
use super::law::{Fit, Obs, Surface};
use super::measure::KeyObs;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The last key the bass level law is baked on (B2).
pub const TOP: u8 = 47;
/// Whether the bass law keys' partials above the tracked ones carry only
/// the share of power a recording shows ([`FoundShare`]; on by default).
pub static SHARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// The radiation corners tried, Hz.
const CORNERS: [f64; 10] = [
    40.0, 60.0, 80.0, 100.0, 120.0, 150.0, 200.0, 250.0, 300.0, 400.0,
];
/// The radiation slopes tried, dB per octave below the corner.
const SLOPES: [f64; 9] = [3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 24.0, 30.0, 36.0];

/// The bass law keys' level law.
#[derive(Clone, Debug)]
pub struct BassLevels {
    pub surface: Surface,
    pub radiation: Highpass,
    /// The neighbours' residual weight (fitted bass keys).
    pub neighbour: f64,
    /// The decay of the partials above the tracked ones.
    pub high_decay: Option<HighDecay>,
    /// The share of them a recording shows ([`FoundShare`]), when on.
    pub found_share: Option<FoundShare>,
    pub fit: Fit,
    pub report: String,
    pub json: Value,
}

/// A partial's frequency as the law reads it: measured where it was, else
/// `n` times the nominal pitch.
fn hz_of(k: &KeyObs, n: usize) -> f64 {
    k.partials
        .get(n - 1)
        .and_then(|p| p.hz)
        .unwrap_or_else(|| n as f64 * crate::piano_study::nominal_hz(f64::from(k.midi)))
}

/// Every level observation of the fitted keys, the notch out, with its
/// partial's frequency.
fn observations(
    keys: &BTreeMap<u8, KeyObs>,
    roles: &BTreeMap<u8, Role>,
    notch: &dyn Fn(u8, usize) -> f64,
) -> Vec<(Obs, f64)> {
    keys.values()
        .filter(|k| roles.get(&k.midi) == Some(&Role::Fitted))
        .flat_map(|k| {
            k.partials.iter().filter_map(move |p| {
                Q::Level.read(p).map(|(y, w)| {
                    (
                        Obs {
                            key: f64::from(k.midi),
                            x: (p.n as f64).log2(),
                            y: y - notch(k.midi, p.n),
                            w,
                        },
                        hz_of(k, p.n),
                    )
                })
            })
        })
        .filter(|(o, _)| o.y.is_finite() && o.w > 0.0)
        .collect()
}

/// A partial's frequency on a stiff string (the key's measured B, else
/// none), for the partials a recording did not show.
fn stiff_hz(k: &KeyObs, n: usize) -> f64 {
    if let Some(hz) = k.partials.get(n - 1).and_then(|p| p.hz) {
        return hz;
    }
    let b = k.b.unwrap_or(0.0);
    let x = n as f64;
    x * crate::piano_study::nominal_hz(f64::from(k.midi)) * ((1.0 + b * x * x) / (1.0 + b)).sqrt()
}

/// Above the partials a recording tracks (n > 40), how many of a fitted
/// bass key's partials its recordings showed at all, against frequency:
/// `(log2 Hz, found, possible)` per partial up to the highest found.
fn found_points(keys: &BTreeMap<u8, KeyObs>, roles: &BTreeMap<u8, Role>) -> Vec<(f64, bool)> {
    keys.values()
        .filter(|k| roles.get(&k.midi) == Some(&Role::Fitted) && k.midi <= TOP)
        .flat_map(|k| {
            k.partials
                .iter()
                .filter(|p| p.n > super::measure::LIVES)
                .map(move |p| (stiff_hz(k, p.n).log2(), Q::Level.read(p).is_some()))
        })
        .collect()
}

/// The share of partials above the tracked ones a recording shows, at
/// `hz`: the fitted bass keys' found share in a Gaussian kernel half an
/// octave wide in log frequency, at least 0.03.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundShare {
    points: Vec<(f64, bool)>,
}

impl FoundShare {
    pub fn at(&self, hz: f64) -> f64 {
        let x = hz.max(1.0).log2();
        let (mut num, mut den) = (0.0, 0.0);
        for &(px, found) in &self.points {
            let w = (-0.5 * ((px - x) / 0.5).powi(2)).exp();
            den += w;
            if found {
                num += w;
            }
        }
        if den < 1.0 {
            1.0
        } else {
            (num / den).clamp(0.03, 1.0)
        }
    }
}

/// A string partial's decay rate against frequency, `b1 + b3 (f / 1 kHz)^2`
/// dB/s (the air's and the string's internal losses, growing with the
/// square of frequency; Chaigne and Askenfelt), fitted to the fitted bass
/// keys' early decays. The bass law keys' partials above the ones a
/// recording tracks (n > 40) take it; the decay surfaces, read only up to
/// partial 40, kept them ringing 6 s at 5 kHz and 45 s in their
/// aftersound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighDecay {
    pub b1: f64,
    pub b3: f64,
}

impl HighDecay {
    /// T60, seconds, at `hz`.
    pub fn t60(&self, hz: f64) -> f64 {
        let k = hz / 1000.0;
        (60.0 / (self.b1 + self.b3 * k * k).max(0.5)).clamp(0.2, 60.0)
    }
}

fn fit_high_decay(keys: &BTreeMap<u8, KeyObs>, roles: &BTreeMap<u8, Role>) -> Option<HighDecay> {
    let pts: Vec<(f64, f64, f64)> = keys
        .values()
        .filter(|k| roles.get(&k.midi) == Some(&Role::Fitted) && k.midi <= TOP)
        .flat_map(|k| {
            k.partials.iter().filter_map(move |p| {
                let (e, w) = Q::Early.read(p)?;
                (w > 0.0).then(|| {
                    let x = hz_of(k, p.n) / 1000.0;
                    (x * x, 60.0 / e.exp2(), w)
                })
            })
        })
        .collect();
    if pts.len() < 10 {
        return None;
    }
    // Huber-weighted least squares on the rate.
    let mut w: Vec<f64> = pts.iter().map(|p| p.2).collect();
    let mut b = (0.0, 0.0);
    for _ in 0..8 {
        let (mut s0, mut s1, mut s2, mut t0, mut t1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (p, &wi) in pts.iter().zip(&w) {
            s0 += wi;
            s1 += wi * p.0;
            s2 += wi * p.0 * p.0;
            t0 += wi * p.1;
            t1 += wi * p.0 * p.1;
        }
        let det = s0 * s2 - s1 * s1;
        if det.abs() < 1e-12 {
            return None;
        }
        b = ((t0 * s2 - t1 * s1) / det, (s0 * t1 - s1 * t0) / det);
        let res: Vec<f64> = pts.iter().map(|p| (p.1 - b.0 - b.1 * p.0).abs()).collect();
        let scale = (1.4826 * crate::piano_study::median(&res)).max(1e-9);
        for ((wi, p), r) in w.iter_mut().zip(&pts).zip(&res) {
            let c = 1.345 * scale;
            *wi = if *r <= c { p.2 } else { p.2 * c / r };
        }
    }
    Some(HighDecay {
        b1: b.0.max(0.0),
        b3: b.1.max(0.0),
    })
}

fn shifted(obs: &[(Obs, f64)], hp: &Highpass) -> Vec<Obs> {
    obs.iter()
        .map(|(o, hz)| Obs {
            y: o.y - hp.gain_db(*hz),
            ..*o
        })
        .collect()
}

impl BassLevels {
    /// The law at (key, n) for a partial at `hz`, the notch not in.
    pub fn law(&self, key: f64, n: usize, hz: f64) -> f64 {
        self.surface.eval(key, (n as f64).log2()) + self.radiation.gain_db(hz)
    }

    /// A key's measured level residual against this law at `n`.
    pub fn residual(&self, k: &KeyObs, n: usize, notch: &dyn Fn(u8, usize) -> f64) -> Option<f64> {
        let p = k.partials.get(n - 1)?;
        let (y, _) = Q::Level.read(p)?;
        Some(y - notch(k.midi, n) - self.law(f64::from(k.midi), n, hz_of(k, n)))
    }

    /// The fitted neighbours' residual at (key, n), interpolated (the
    /// nearest fitted keys within 6 semitones, as the whole-keyboard
    /// law's).
    pub fn neighbour_residual(
        &self,
        keys: &BTreeMap<u8, KeyObs>,
        roles: &BTreeMap<u8, Role>,
        key: u8,
        n: usize,
        notch: &dyn Fn(u8, usize) -> f64,
    ) -> Option<f64> {
        let fitted = |k: u8| roles.get(&k) == Some(&Role::Fitted);
        let lo = (key.saturating_sub(6)..key).rev().find(|&k| fitted(k));
        let hi = (key + 1..=key.saturating_add(6)).find(|&k| fitted(k));
        let r = |k: Option<u8>| k.and_then(|k| self.residual(&keys[&k], n, notch));
        match (lo, hi, r(lo), r(hi)) {
            (Some(a), Some(b), Some(ra), Some(rb)) => {
                let t = f64::from(key - a) / f64::from(b - a);
                Some(ra + t * (rb - ra))
            }
            (_, _, Some(ra), None) => Some(ra),
            (_, _, None, Some(rb)) => Some(rb),
            _ => None,
        }
    }
}

/// Fit the bass level law on the fitted keys (`notch` the strike law's
/// notch, `global` the whole-keyboard level surface and its smoothing, for
/// the report).
pub fn fit(
    keys: &BTreeMap<u8, KeyObs>,
    roles: &BTreeMap<u8, Role>,
    notch: &dyn Fn(u8, usize) -> f64,
    global: &Surface,
) -> Option<BassLevels> {
    let found = observations(keys, roles, notch);
    let obs = found.clone();
    let bass: Vec<f64> = roles
        .iter()
        .filter(|(&k, &r)| r == Role::Fitted && k <= TOP)
        .map(|(&k, _)| f64::from(k))
        .collect();
    if bass.len() < 3 {
        return None;
    }
    let (nk, nx, lambda) = (global.nk, global.nx, global.lambda);
    // Leave-one-key-out over the fitted bass keys, at the whole-keyboard
    // law's smoothing (choosing the smoothing on seven keys swung it from
    // 0.001 to 1 between leave-one-key-out refits), scored on the levels
    // the recordings showed.
    let cv = |hp: &Highpass| -> Vec<(f64, f64)> {
        let sh = shifted(&obs, hp);
        let mut res = Vec::new();
        for &k in &bass {
            let train: Vec<Obs> = sh.iter().copied().filter(|o| o.key != k).collect();
            let Some(s) = Surface::solve_pub(&train, KEY_RANGE, X_RANGE, nk, nx, lambda) else {
                continue;
            };
            for (o, hz) in found.iter().filter(|(o, _)| o.key == k) {
                res.push((o.y - hp.gain_db(*hz) - s.eval(o.key, o.x), o.w));
            }
        }
        res
    };
    let mut grid = vec![(Highpass::NONE, Surface::robust_rms(&cv(&Highpass::NONE)))];
    for &c in &CORNERS {
        for &sl in &SLOPES {
            let hp = Highpass {
                corner_hz: c,
                slope_db: sl,
            };
            grid.push((hp, Surface::robust_rms(&cv(&hp))));
        }
    }
    let (radiation, cv_rms) = grid
        .iter()
        .copied()
        .filter(|g| g.1.is_finite())
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let surface = Surface::solve_pub(
        &shifted(&obs, &radiation),
        KEY_RANGE,
        X_RANGE,
        nk,
        nx,
        lambda,
    )?;
    let fit = Fit {
        rms: f64::NAN,
        cv_rms,
        points: found.len(),
    };
    let mut law = BassLevels {
        surface,
        radiation,
        neighbour: 0.0,
        high_decay: fit_high_decay(keys, roles),
        found_share: SHARE
            .load(std::sync::atomic::Ordering::Relaxed)
            .then(|| FoundShare {
                points: found_points(keys, roles),
            }),
        fit,
        report: String::new(),
        json: Value::Null,
    };

    // The neighbours' weight on the fitted bass keys, each out of its own
    // neighbourhood.
    let (mut num, mut den) = (0.0, 0.0);
    for &kf in &bass {
        let k = kf as u8;
        let mut others = roles.clone();
        others.insert(k, Role::HeldOut);
        for n in 1..=keys[&k].partials.len() {
            if let (Some(r), Some(rh)) = (
                law.residual(&keys[&k], n, notch),
                law.neighbour_residual(keys, &others, k, n, notch),
            ) {
                num += r * rh;
                den += rh * rh;
            }
        }
    }
    law.neighbour = if den > 0.0 {
        (num / den).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // The report: the grid, and both laws on the fitted bass keys (CV)
    // and the held-out bass keys.
    let global_obs: Vec<Obs> = found.iter().map(|(o, _)| *o).collect();
    let global_cv = Surface::robust_rms(&Surface::cv_residuals(
        &global_obs,
        KEY_RANGE,
        X_RANGE,
        nk,
        nx,
        global.lambda,
        &bass,
    ));
    let held: Vec<&KeyObs> = keys
        .values()
        .filter(|k| roles.get(&k.midi) == Some(&Role::HeldOut) && k.midi <= TOP)
        .collect();
    let held_rms = |f: &dyn Fn(&KeyObs, usize) -> Option<f64>| -> f64 {
        let v: Vec<f64> = held
            .iter()
            .flat_map(|k| (1..=k.partials.len()).filter_map(move |n| f(k, n)))
            .collect();
        if v.is_empty() {
            f64::NAN
        } else {
            (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
        }
    };
    let measured = |k: &KeyObs, n: usize| -> Option<f64> {
        k.partials
            .get(n - 1)
            .and_then(|p| Q::Level.read(p))
            .map(|(y, _)| y - notch(k.midi, n))
    };
    let held_global = held_rms(&|k, n| {
        measured(k, n).map(|y| y - global.eval(f64::from(k.midi), (n as f64).log2()))
    });
    let held_new =
        held_rms(&|k, n| measured(k, n).map(|y| y - law.law(f64::from(k.midi), n, hz_of(k, n))));
    let held_new_nb = held_rms(&|k, n| {
        measured(k, n).map(|y| {
            y - law.law(f64::from(k.midi), n, hz_of(k, n))
                - law.neighbour
                    * law
                        .neighbour_residual(keys, roles, k.midi, n, notch)
                        .unwrap_or(0.0)
        })
    });
    let mut md = String::new();
    let _ = writeln!(
        md,
        "\n## The bass law keys' levels (PARTIALS.md)\n\nA0-B2 keys without a recording: a level surface in key and log2 n with the strike notch and a shared radiation high-pass in frequency (`-slope log2(corner / f)` dB below `corner`) taken out, the high-pass put back at each partial's frequency. Corner and slope chosen by leave-one-key-out CV over the fitted bass keys ({}), at the whole-keyboard law's smoothing, scored on the levels the recordings showed.\n",
        bass.iter()
            .map(|k| crate::piano_study::note_name(*k as u8))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let _ = writeln!(
        md,
        "| radiation | CV RMS dB, fitted bass keys |\n|---|---:|"
    );
    for (hp, s) in &grid {
        if hp.slope_db == 0.0 || (hp.corner_hz - radiation.corner_hz).abs() < 1e-9 {
            let _ = writeln!(
                md,
                "| {} | {:.3} |",
                if hp.slope_db == 0.0 {
                    "none".to_owned()
                } else {
                    format!("{:.0} Hz, {:.0} dB/oct", hp.corner_hz, hp.slope_db)
                },
                s
            );
        }
    }
    let _ = writeln!(
        md,
        "\nChosen: {}; smoothing (key, n) {:.3}, {:.3}; neighbour weight {:.2}.\n\n| level law on the bass | CV RMS dB, fitted bass keys | held-out bass RMS dB, law | law + w neighbours |\n|---|---:|---:|---:|\n| whole keyboard (key, log2 n) | {:.3} | {:.3} | - |\n| bass: + radiation high-pass in frequency | {:.3} | {:.3} | {:.3} |\n",
        if radiation.slope_db == 0.0 {
            "no high-pass".to_owned()
        } else {
            format!(
                "corner {:.0} Hz, {:.0} dB/oct",
                radiation.corner_hz, radiation.slope_db
            )
        },
        law.surface.lambda.0,
        law.surface.lambda.1,
        law.neighbour,
        global_cv,
        held_global,
        law.fit.cv_rms,
        held_new,
        held_new_nb
    );
    if let Some(f) = &law.found_share {
        let _ = writeln!(
            md,
            "Above partial 40 a fitted bass key's recordings show only some of its partials (the rest under the room's floor); a bass law key's partials there carry that share of power ({} partials): {:.2} at 1 kHz, {:.2} at 2, {:.2} at 4, {:.2} at 8 (`--bass-share off` plays them all at the law).\n",
            f.points.len(),
            f.at(1000.0),
            f.at(2000.0),
            f.at(4000.0),
            f.at(8000.0)
        );
    }
    if let Some(h) = law.high_decay {
        let _ = writeln!(
            md,
            "Partials above the tracked ones (n > 40) on these keys decay at {:.2} + {:.3} (f / 1 kHz)^2 dB/s (Huber fit to the fitted bass keys' early decays): T60 {:.1} s at 1 kHz, {:.1} at 2, {:.1} at 4, {:.1} at 8.\n",
            h.b1,
            h.b3,
            h.t60(1000.0),
            h.t60(2000.0),
            h.t60(4000.0),
            h.t60(8000.0)
        );
    }
    law.report = md;
    law.json = json!({
        "top": TOP,
        "radiation": {"corner_hz": radiation.corner_hz, "slope_db": radiation.slope_db},
        "surface": {"key_range": law.surface.key_range, "x": "log2 n", "x_range": law.surface.x_range,
            "basis": [law.surface.nk, law.surface.nx], "lambda": [law.surface.lambda.0, law.surface.lambda.1],
            "coef": law.surface.coef.iter().map(|c| crate::piano_study::r(*c, 6)).collect::<Vec<_>>()},
        "neighbour_weight": crate::piano_study::r(law.neighbour, 3),
        "found_share": law.found_share.as_ref().map(|f| [1000.0, 2000.0, 4000.0, 8000.0].map(|hz| crate::piano_study::r(f.at(hz), 3))),
        "high_decay_db_s": law.high_decay.map(|h| json!({"b1": crate::piano_study::r(h.b1, 4), "b3_per_khz2": crate::piano_study::r(h.b3, 4)})),
        "cv_rms_db": crate::piano_study::r(law.fit.cv_rms, 3),
    });
    Some(law)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_decay_rises_with_frequency_and_stays_in_range() {
        let h = HighDecay { b1: 7.0, b3: 0.35 };
        assert!(h.t60(1000.0) > h.t60(4000.0));
        assert!(h.t60(4000.0) > h.t60(8000.0));
        assert!((h.t60(0.0) - 60.0 / 7.0).abs() < 1e-9);
        let none = HighDecay { b1: 0.0, b3: 0.0 };
        assert!(none.t60(5000.0) <= 60.0);
        let fast = HighDecay { b1: 1e6, b3: 0.0 };
        assert!(fast.t60(5000.0) >= 0.2);
    }

    #[test]
    fn found_share_follows_the_points_and_has_a_floor() {
        let mut points = Vec::new();
        for i in 0..40 {
            // Every partial found near 1 kHz, none near 8 kHz.
            points.push((10.0 + f64::from(i) * 0.001, true));
            points.push((13.0 + f64::from(i) * 0.001, false));
        }
        let f = FoundShare { points };
        assert!(f.at(1024.0) > 0.95);
        assert!((f.at(8192.0) - 0.03).abs() < 1e-9);
        // Far from every point: no evidence, full power.
        assert_eq!(FoundShare { points: Vec::new() }.at(3000.0), 1.0);
    }
}
