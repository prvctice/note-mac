//! The bass (BASS.md): what made the engine's low notes sound like a
//! synth next to the recordings, fitted as two whole-keyboard laws on the
//! fitted keys.
//!
//! **The board's low radiation.** A bass string's lowest partials hardly
//! reach the microphones: a board radiates poorly below its lowest modes,
//! and Salamander's A0-G1 fundamentals sit 17-36 dB under their second
//! partials. The analyser reads a low partial's level through a window
//! the knock's thump and the room's rumble share, so the fitted tables
//! played those fundamentals 12-20 dB too loud, a steady sine under the
//! note. The law: every partial (and ring mode) gains
//! `-slope log2(corner / f)` dB below `corner` (a high-pass, the shape of
//! a baffled plate's radiation below its first mode), fitted to the
//! knock-free steady levels (50 ms-1.3 s, a Blackman-Harris window that
//! keeps neighbours apart) of the recordings against the renders. Fitted
//! keys take their own readings where they have them. The same law fitted
//! to the ring (the energy off the partials under 200 Hz) is reported, and
//! applied only with `--ring on`: it moves the band distances the wrong
//! way.
//!
//! **The strings' longitudinal motion.** A loud bass note's recording
//! holds, between its transverse partials, peaks at sums of neighbouring
//! ones (2 f_12, f_10 + f_11 and f_10 + f_12 on Eb2, within 0.6 Hz),
//! clustered round one or two frequencies per key (the strings'
//! longitudinal resonances: about 1.6 kHz on Eb1, 1.87 kHz on Eb2),
//! growing twice as fast in dB as the strings. In the 1-3 kHz octave they
//! are most of the sound. The voice's [`Longitudinal`] squares a weighted
//! sum of the string modes near each resonance's half and rings fitted
//! resonances with it. Here each fitted key's resonances are read off its
//! recordings (where the off-partial peaks cluster), the resonance's width
//! and the drive's spread chosen by the cluster's shape, and the levels
//! fitted by rendering, at the loud layers. A key has a motion only where
//! its recordings' cluster grows with the strike. Law and held-out keys
//! between the fitted ends take kernel-smoothed laws in key (width chosen
//! by leaving each fitted key out), their level set by rendering them to
//! the law's phantom level.
use super::fit::Role;
use super::measure::TakeData;
use crate::piano_study::bass::{window, Window};
use crate::piano_study::study::{parallel, threads};
use crate::piano_study::{note_name, onset, Signal, Take};
use note_dsp::resonator_piano::{Key, Longitudinal, LongitudinalMode, Tables};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The windows the steady levels are read over, seconds from the onset.
pub const STEADY: [(f64, f64); 2] = [(0.05, 0.55), (0.3, 1.3)];
/// The window the longitudinal response is read over.
pub const PHANTOM: (f64, f64) = (0.05, 0.55);
/// Partials (and ring bands) under this are where the radiation law is
/// read.
const LOW_HZ: f64 = 200.0;
/// The keys that get a longitudinal motion: up to C5, the highest fitted
/// key where the recordings' phantoms stand out.
pub const LONG_TOP: u8 = 72;
/// The resonances' widths tried (T60, seconds).
const T60S: [f64; 6] = [0.004, 0.008, 0.016, 0.032, 0.064, 0.128];
/// The drive's spreads tried, in units of the key's f0: from the nearest
/// pairs (2 f_k, f_k + f_k+1) to a few partials either side.
const SPREADS: [f64; 4] = [0.75, 1.5, 3.0, 6.0];

/// A high-pass in dB: `-slope log2(corner / f)` below `corner`, 0 above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highpass {
    pub corner_hz: f64,
    pub slope_db: f64,
}

impl Highpass {
    pub const NONE: Highpass = Highpass {
        corner_hz: 1.0,
        slope_db: 0.0,
    };
    pub fn gain_db(&self, hz: f64) -> f64 {
        if hz >= self.corner_hz || hz <= 0.0 {
            0.0
        } else {
            -self.slope_db * (self.corner_hz / hz).log2()
        }
    }
}

/// Which parts are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub radiation: bool,
    pub longitudinal: bool,
    /// Apply the ring's law too (fitted and reported either way): off by
    /// default, as it moves the band distances the wrong way (BASS.md).
    pub ring: bool,
}

/// The bass fit: its laws, each key's longitudinal motion, the report.
pub struct BassFit {
    pub radiation: Highpass,
    pub ring: Highpass,
    pub report: String,
    pub json: Value,
}

/// Every partial a take was measured to have, Hz (the series' fit where
/// a partial was not found), up to 20 kHz.
fn series_hz(d: &TakeData) -> Vec<f64> {
    let found: BTreeMap<usize, f64> = d.peaks.iter().map(|p| (p.0, p.1)).collect();
    (1..400)
        .map(|n| {
            found.get(&n).copied().unwrap_or_else(|| {
                let x = n as f64;
                x * d.f0 * (1.0 + d.b * x * x).sqrt()
            })
        })
        .take_while(|&f| f < 20000.0)
        .collect()
}

/// A key's partial frequencies and every string mode's, Hz.
fn table_hz(key: &Key) -> (Vec<f64>, Vec<f64>) {
    let partials = key.partials.iter().map(|p| f64::from(p.hz)).collect();
    let mut modes = Vec::new();
    for p in &key.partials {
        for m in &p.modes[..usize::from(p.mode_count)] {
            modes.push(f64::from(p.hz + m.detune_hz));
        }
    }
    (partials, modes)
}

/// A fitted take: its recording, read once.
struct Rec<'a> {
    data: &'a TakeData,
    take: &'a Take,
    sig: Signal,
}

fn render(tables: &Tables, t: &Take, seconds: f64) -> Signal {
    super::score::render(tables, t.midi, t.velocity(), seconds, 48000.0)
}

/// The recording's and the render's readings of one take over `win`.
fn pair(r: &Rec, tables: &Tables, win: (f64, f64)) -> (Window, Window, Vec<f64>, Vec<f64>) {
    let rec_hz = series_hz(r.data);
    let key = tables.key(r.take.midi).expect("key");
    let (part_hz, mode_hz) = table_hz(key);
    let ren = render(tables, r.take, win.1 + 0.1);
    let rw = window(
        &r.sig,
        onset(&r.sig),
        win.0,
        win.1,
        &rec_hz,
        &rec_hz,
        r.data.f0,
    );
    let nw = window(
        &ren,
        onset(&ren),
        win.0,
        win.1,
        &mode_hz,
        &part_hz,
        r.data.f0,
    );
    (rw, nw, rec_hz, part_hz)
}

/// Fit a high-pass to (Hz, dB, key) points by least squares on a grid;
/// returns it, its RMS and its leave-one-key-out RMS.
fn fit_highpass(points: &[(f64, f64, u8)]) -> (Highpass, f64, f64) {
    let solve = |pts: &[&(f64, f64, u8)]| -> Highpass {
        let mut best = (f64::INFINITY, Highpass::NONE);
        for c in 0..=80 {
            let corner = 20.0 * 2f64.powf(f64::from(c) / 24.0);
            for s in 0..=160 {
                let h = Highpass {
                    corner_hz: corner,
                    slope_db: f64::from(s) * 0.25,
                };
                let e: f64 = pts.iter().map(|p| (p.1 - h.gain_db(p.0)).powi(2)).sum();
                if e < best.0 {
                    best = (e, h);
                }
            }
        }
        best.1
    };
    let all: Vec<&(f64, f64, u8)> = points.iter().collect();
    let h = solve(&all);
    let rms = |h: &Highpass, pts: &[&(f64, f64, u8)]| {
        (pts.iter()
            .map(|p| (p.1 - h.gain_db(p.0)).powi(2))
            .sum::<f64>()
            / pts.len().max(1) as f64)
            .sqrt()
    };
    let keys: std::collections::BTreeSet<u8> = points.iter().map(|p| p.2).collect();
    let mut cv = Vec::new();
    for k in &keys {
        let train: Vec<&(f64, f64, u8)> = points.iter().filter(|p| p.2 != *k).collect();
        let test: Vec<&(f64, f64, u8)> = points.iter().filter(|p| p.2 == *k).collect();
        let hk = solve(&train);
        cv.extend(test.iter().map(|p| (p.1 - hk.gain_db(p.0)).powi(2)));
    }
    let cv_rms = (cv.iter().sum::<f64>() / cv.len().max(1) as f64).sqrt();
    (h, rms(&h, &all), cv_rms)
}

/// Apply the radiation laws to a key: every partial by its frequency, the
/// ring by its.
pub fn radiate(key: &mut Key, partials: &Highpass, ring: &Highpass) {
    for p in &mut key.partials {
        p.level_db += partials.gain_db(f64::from(p.hz)) as f32;
    }
    for p in &mut key.body {
        p.level_db += ring.gain_db(f64::from(p.hz)) as f32;
    }
}

/// One key's longitudinal resonances as read off its recordings: (Hz, the
/// loose peaks' power share there) for at most two clusters.
fn clusters(windows: &[Window]) -> Vec<(f64, f64)> {
    // The loud layers' loose peaks, each layer's power re its own total,
    // into twelfth-octave bins from 300 Hz.
    let bins = 12 * 5;
    let bin_of = |f: f64| ((f / 300.0).log2() * 12.0).floor() as isize;
    let mut power = vec![0.0f64; bins];
    let mut moment = vec![0.0f64; bins];
    for w in windows {
        for &(f, d) in &w.loose {
            let b = bin_of(f);
            if (0..bins as isize).contains(&b) {
                let p = 10f64.powf(d / 10.0);
                power[b as usize] += p;
                moment[b as usize] += p * f.log2();
            }
        }
    }
    // Smoothed over a sixth of an octave either side.
    let smooth: Vec<f64> = (0..bins)
        .map(|i| {
            (i.saturating_sub(2)..=(i + 2).min(bins - 1))
                .map(|j| power[j])
                .sum()
        })
        .collect();
    let total: f64 = power.iter().sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut taken = vec![false; bins];
    for _ in 0..2 {
        let Some(i) = (0..bins)
            .filter(|&i| !taken[i])
            .max_by(|&a, &b| smooth[a].total_cmp(&smooth[b]))
        else {
            break;
        };
        if smooth[i] <= 0.0 || (!out.is_empty() && smooth[i] < 0.25 * out[0].1 * total) {
            break;
        }
        let range = i.saturating_sub(2)..=(i + 2).min(bins - 1);
        let (p, m): (f64, f64) = range
            .clone()
            .map(|j| (power[j], moment[j]))
            .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        out.push((2f64.powf(m / p), smooth[i] / total));
        // A second cluster at least half an octave away.
        for t in taken
            .iter_mut()
            .take((i + 6).min(bins - 1) + 1)
            .skip(i.saturating_sub(6))
        {
            *t = true;
        }
    }
    out
}

/// The loose peaks' power within a third of an octave of each of `hz`,
/// dB re the total, per window.
fn near(w: &Window, hz: f64) -> f64 {
    w.loose_db(hz * 2f64.powf(-1.0 / 3.0), hz * 2f64.powf(1.0 / 3.0))
}

/// Gaussian-kernel smoothing in key of `(key, value)` points at `at`.
fn kernel(points: &[(f64, f64)], at: f64, width: f64) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for &(k, v) in points {
        let g = (-0.5 * ((k - at) / width).powi(2)).exp();
        s += g * v;
        w += g;
    }
    if w > 0.0 {
        s / w
    } else {
        f64::NAN
    }
}

/// The kernel width with the smallest leave-one-key-out error, and that
/// error (RMS).
fn kernel_width(points: &[(f64, f64)]) -> (f64, f64) {
    let mut best = (6.0, f64::INFINITY);
    for w in [2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 18.0, 27.0] {
        let e: Vec<f64> = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let rest: Vec<(f64, f64)> = points
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, q)| *q)
                    .collect();
                (kernel(&rest, p.0, w) - p.1).powi(2)
            })
            .collect();
        let rms = (e.iter().sum::<f64>() / e.len().max(1) as f64).sqrt();
        if rms < best.1 {
            best = (w, rms);
        }
    }
    best
}

/// How much more, against the note, a key's phantoms must stand at v15
/// than at v7 to count as the longitudinal motion (it grows as the square
/// of the strings).
pub const GROWTH_DB: f64 = 4.0;
/// The layers the level is fitted on.
const LOUD: [u8; 2] = [11, 15];

/// One fitted key's longitudinal motion as read and fitted.
struct KeyFit {
    midi: u8,
    clusters: Vec<(f64, f64)>,
    growth: f64,
    on: bool,
    t60: f64,
    /// The drive's spread, Hz, and in units of the key's f0.
    spread: f64,
    spread_f0: f64,
    shape_err: f64,
    levels: Vec<f64>,
    /// The loud layers' phantom level near the main resonance, dB re the
    /// note (the recording's).
    target_db: f64,
    per_layer: Vec<(u8, f64, f64)>,
}

impl KeyFit {
    fn motion(&self) -> Longitudinal {
        Longitudinal {
            modes: self
                .clusters
                .iter()
                .zip(&self.levels)
                .map(|(c, l)| LongitudinalMode {
                    hz: c.0 as f32,
                    level_db: l.clamp(-60.0, 80.0) as f32,
                    t60: self.t60 as f32,
                })
                .collect(),
            left_db: 0.0,
            right_db: 0.0,
            spread_hz: self.spread as f32,
        }
    }
}

/// `base` with `midi`'s motion replaced.
fn with_motion(base: &Tables, vref: f32, midi: u8, motion: Longitudinal) -> Tables {
    let mut ks: Vec<Key> = base.keys().to_vec();
    for k in &mut ks {
        if k.midi == midi {
            k.longitudinal = motion.clone();
        }
    }
    match Tables::new(vref, ks) {
        Ok(t) => t,
        Err(e) => panic!("tables refused ({e}): key {midi}, motion {motion:?}"),
    }
}

/// The render's phantoms (its off-partial peaks from max(600 Hz, 3 f0))
/// at velocity `v`, dB re the note (-200 when it has none).
fn render_phantoms(t: &Tables, midi: u8, v: f64) -> f64 {
    let sig = super::score::render(t, midi, v, PHANTOM.1 + 0.1, 48000.0);
    let key = t.key(midi).expect("key");
    let (part, modes) = table_hz(key);
    let f0 = part.first().copied().unwrap_or(30.0);
    window(&sig, onset(&sig), PHANTOM.0, PHANTOM.1, &modes, &part, f0)
        .loose_db((3.0 * f0).max(600.0), 12000.0)
}

/// The level that makes a law key's single resonance at `hz` give
/// phantoms `target` dB re the note at v11 and v15 (their mean), by
/// rendering.
fn calibrate(
    base: &Tables,
    vref: f32,
    midi: u8,
    hz: f64,
    t60: f64,
    spread: f64,
    target: f64,
) -> f64 {
    let mut level: f64 = 30.0;
    for _ in 0..6 {
        let t = with_motion(
            base,
            vref,
            midi,
            Longitudinal {
                modes: vec![LongitudinalMode {
                    hz: hz as f32,
                    level_db: level as f32,
                    t60: t60 as f32,
                }],
                left_db: 0.0,
                right_db: 0.0,
                spread_hz: spread as f32,
            },
        );
        let got: Vec<f64> = LOUD
            .iter()
            .map(|&l| render_phantoms(&t, midi, f64::from(l) / 16.0))
            .collect();
        if got.iter().any(|g| *g < -150.0) {
            if level >= 80.0 {
                break;
            }
            level = (level + 20.0).min(80.0);
            continue;
        }
        let mean = got.iter().sum::<f64>() / got.len() as f64;
        level = (level + target - mean).clamp(-60.0, 80.0);
    }
    level
}

/// Read and fit one fitted key's motion from its takes.
fn fit_key(base: &Tables, vref: f32, midi: u8, rs: &[&Rec]) -> Option<KeyFit> {
    let f0 = rs.first()?.data.f0;
    let floor = (3.0 * f0).max(600.0);
    let rec_w: Vec<(u8, Window)> = rs
        .iter()
        .map(|r| {
            let (rw, _, _, _) = pair(r, base, PHANTOM);
            (r.take.layer, rw)
        })
        .collect();
    let above = |w: &Window| Window {
        loose: w
            .loose
            .iter()
            .copied()
            .filter(|(f, _)| *f >= floor)
            .collect(),
        ..w.clone()
    };
    let loud: Vec<Window> = rec_w
        .iter()
        .filter(|(l, _)| LOUD.contains(l))
        .map(|(_, w)| above(w))
        .collect();
    let cl = clusters(&loud);
    let main = cl.first()?.0;
    let at = |layer: u8| {
        rec_w
            .iter()
            .find(|(l, _)| *l == layer)
            .map_or(-200.0, |(_, w)| near(w, main))
    };
    let growth = at(15) - at(7);
    let mut fit = KeyFit {
        midi,
        clusters: cl.clone(),
        growth,
        on: growth >= GROWTH_DB,
        t60: f64::NAN,
        spread: f64::NAN,
        spread_f0: f64::NAN,
        shape_err: f64::NAN,
        levels: Vec::new(),
        target_db: LOUD
            .iter()
            .map(|&l| {
                rec_w
                    .iter()
                    .find(|(x, _)| *x == l)
                    .map_or(-200.0, |(_, w)| w.loose_db(floor, 12000.0))
            })
            .sum::<f64>()
            / LOUD.len() as f64,
        per_layer: rec_w
            .iter()
            .map(|(l, w)| (*l, w.loose_db(floor, 12000.0), f64::NAN))
            .collect(),
    };
    if !fit.on {
        return Some(fit);
    }
    let motion = |t60: f64, spread: f64, levels: &[f64]| Longitudinal {
        modes: cl
            .iter()
            .zip(levels)
            .map(|(c, l)| LongitudinalMode {
                hz: c.0 as f32,
                level_db: l.clamp(-60.0, 80.0) as f32,
                t60: t60 as f32,
            })
            .collect(),
        left_db: 0.0,
        right_db: 0.0,
        spread_hz: spread as f32,
    };
    let read = |t: &Tables| -> Vec<(u8, Window)> {
        rs.iter()
            .map(|r| {
                let (_, nw, _, _) = pair(r, t, PHANTOM);
                (r.take.layer, above(&nw))
            })
            .collect()
    };
    // Shape bands: sixth-octave, an octave either side of the clusters.
    let lo = cl.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) / 2.0;
    let hi = cl.iter().map(|c| c.0).fold(0.0, f64::max) * 2.0;
    let edges: Vec<f64> = (0..)
        .map(|i| lo * 2f64.powf(f64::from(i) / 6.0))
        .take_while(|&f| f <= hi)
        .collect();
    let shape = |ws: &[(u8, Window)]| -> Vec<f64> {
        edges
            .windows(2)
            .map(|e| {
                let p: f64 = ws
                    .iter()
                    .filter(|(l, _)| LOUD.contains(l))
                    .map(|(_, w)| 10f64.powf(w.loose_db(e[0], e[1]) / 10.0))
                    .sum();
                10.0 * p.max(1e-12).log10()
            })
            .collect()
    };
    let rec_loud: Vec<(u8, Window)> = rec_w.iter().map(|(l, w)| (*l, above(w))).collect();
    let target = shape(&rec_loud);
    let start = vec![30.0; cl.len()];
    let mut best: Option<(f64, f64, f64)> = None;
    for &t60 in &T60S {
        for &ratio in &SPREADS {
            let got = shape(&read(&with_motion(
                base,
                vref,
                midi,
                motion(t60, ratio * f0, &start),
            )));
            let pairs: Vec<(f64, f64)> = target
                .iter()
                .zip(&got)
                .filter(|(a, b)| **a > -100.0 && **b > -100.0)
                .map(|(a, b)| (*a, *b))
                .collect();
            if pairs.len() < 3 {
                continue;
            }
            let off = pairs.iter().map(|(a, b)| a - b).sum::<f64>() / pairs.len() as f64;
            let e = (pairs
                .iter()
                .map(|(a, b)| (a - b - off).powi(2))
                .sum::<f64>()
                / pairs.len() as f64)
                .sqrt();
            if best.is_none_or(|b| e < b.2) {
                best = Some((t60, ratio, e));
            }
        }
    }
    let (t60, ratio, shape_err) = best.unwrap_or((0.016, 2.0, f64::NAN));
    let spread = ratio * f0;
    // Each resonance's level, by rendering: the recording minus the render
    // within a third of an octave, at v11 and v15; four rounds, as the
    // resonances' skirts overlap.
    let mut levels = start;
    for _ in 0..4 {
        let ren_w = read(&with_motion(base, vref, midi, motion(t60, spread, &levels)));
        for (c, (hz, _)) in cl.iter().enumerate() {
            let mut d = Vec::new();
            for ((l, rw), (_, nw)) in rec_loud.iter().zip(&ren_w) {
                if !LOUD.contains(l) {
                    continue;
                }
                let (a, b) = (near(rw, *hz), near(nw, *hz));
                if b < -150.0 {
                    d.push(20.0);
                } else if a > -150.0 {
                    d.push(a - b);
                }
            }
            if !d.is_empty() {
                levels[c] = (levels[c] + d.iter().sum::<f64>() / d.len() as f64).clamp(-60.0, 80.0);
            }
        }
    }
    // Then all of them together, so the phantoms' total at v11 and v15
    // (every off-partial peak from the floor up) is the recording's.
    for _ in 0..2 {
        let ren_w = read(&with_motion(base, vref, midi, motion(t60, spread, &levels)));
        let d: Vec<f64> = rec_loud
            .iter()
            .zip(&ren_w)
            .filter(|((l, _), _)| LOUD.contains(l))
            .map(|((_, rw), (_, nw))| (rw.loose_db(floor, 12000.0), nw.loose_db(floor, 12000.0)))
            .filter(|(a, b)| *a > -150.0 && *b > -150.0)
            .map(|(a, b)| a - b)
            .collect();
        if !d.is_empty() {
            let shift = d.iter().sum::<f64>() / d.len() as f64;
            for l in &mut levels {
                *l = (*l + shift).clamp(-60.0, 80.0);
            }
        }
    }
    let ren_w = read(&with_motion(base, vref, midi, motion(t60, spread, &levels)));
    fit.per_layer = rec_loud
        .iter()
        .zip(&ren_w)
        .map(|((l, rw), (_, nw))| (*l, rw.loose_db(floor, 12000.0), nw.loose_db(floor, 12000.0)))
        .collect();
    fit.t60 = t60;
    fit.spread = spread;
    fit.spread_f0 = ratio;
    fit.shape_err = shape_err;
    fit.levels = levels;
    Some(fit)
}

/// Fit both laws on the fitted keys of `keys` and bake them into every
/// key. `keys` are the baked tables (image and all); `takes` the analysis'
/// readings; `recordings` the takes on disk.
pub fn fit_and_bake(
    keys: &mut [(Key, Role)],
    vref: f32,
    takes: &[TakeData],
    recordings: &[Take],
    options: Options,
) -> Result<BassFit, String> {
    let mut report = String::from("\n## The bass (BASS.md)\n\n");
    let mut laws = json!({});
    let fitted: Vec<u8> = keys
        .iter()
        .filter(|(_, r)| *r == Role::Fitted)
        .map(|(k, _)| k.midi)
        .collect();
    // The fitted takes' recordings, read once.
    let pairs: Vec<(&TakeData, &Take)> = recordings
        .iter()
        .filter(|t| fitted.contains(&t.midi))
        .filter_map(|t| takes.iter().find(|d| d.name == t.name).map(|d| (d, t)))
        .collect();
    let recs: Vec<Rec> = parallel(&pairs, threads(), |(d, t)| -> Result<Rec, String> {
        Ok(Rec {
            data: d,
            take: t,
            sig: Signal::read(&t.path)?,
        })
    })
    .into_iter()
    .collect::<Result<_, _>>()?;
    let tables = |keys: &[(Key, Role)]| {
        Tables::new(vref, keys.iter().map(|(k, _)| k.clone()).collect())
            .map_err(|e| format!("tables refused: {e}"))
    };

    // 1. The radiation laws.
    let (mut radiation, mut ring) = (Highpass::NONE, Highpass::NONE);
    if options.radiation {
        let t = tables(keys)?;
        let rows = parallel(&recs, threads(), |r| {
            let mut parts = Vec::new();
            let mut bands = Vec::new();
            for &win in &STEADY {
                let (rw, nw, rec_hz, part_hz) = pair(r, &t, win);
                for (n, &f) in rec_hz.iter().enumerate() {
                    if f >= LOW_HZ || !r.data.peaks.iter().any(|p| p.0 == n + 1) {
                        continue;
                    }
                    // The render's partial nearest the recording's.
                    let Some(j) = (0..part_hz.len())
                        .min_by(|&a, &b| (part_hz[a] - f).abs().total_cmp(&(part_hz[b] - f).abs()))
                        .filter(|&j| (part_hz[j] - f).abs() < 0.3 * r.data.f0)
                    else {
                        continue;
                    };
                    let ren_db = nw.partial_db[j];
                    parts.push((n + 1, f, rw.partial_db[n] - ren_db));
                }
                for (b, (c, _, _)) in crate::piano_study::bass::octave_edges().iter().enumerate() {
                    if *c < LOW_HZ {
                        bands.push((*c, rw.between_db[b] - nw.between_db[b]));
                    }
                }
            }
            (r.take.midi, parts, bands)
        });
        // Per key and partial (band), the median over its layers and windows.
        let mut by_partial: BTreeMap<(u8, usize), (f64, Vec<f64>)> = BTreeMap::new();
        let mut by_band: BTreeMap<(u8, u64), Vec<f64>> = BTreeMap::new();
        for (midi, parts, bands) in &rows {
            for &(n, f, d) in parts {
                let e = by_partial.entry((*midi, n)).or_insert((f, Vec::new()));
                e.1.push(d);
            }
            for &(c, d) in bands {
                by_band.entry((*midi, c.to_bits())).or_default().push(d);
            }
        }
        let points: Vec<(f64, f64, u8)> = by_partial
            .iter()
            .map(|((k, _), (f, d))| (*f, crate::piano_study::median(d), *k))
            .collect();
        let (h, rms, cv) = fit_highpass(&points);
        radiation = h;
        let band_points: Vec<(f64, f64, u8)> = by_band
            .iter()
            .map(|((k, c), d)| (f64::from_bits(*c), crate::piano_study::median(d), *k))
            .collect();
        let (hr, rms_r, cv_r) = fit_highpass(&band_points);
        if options.ring {
            ring = hr;
        }
        let before =
            (points.iter().map(|p| p.1 * p.1).sum::<f64>() / points.len().max(1) as f64).sqrt();
        let before_r = (band_points.iter().map(|p| p.1 * p.1).sum::<f64>()
            / band_points.len().max(1) as f64)
            .sqrt();
        let _ = writeln!(
            report,
            "### The board's low radiation\n\n\
             Steady levels ({:?} s from the onset, Blackman-Harris) of the recordings minus the renders, per fitted key, the median of its layers and windows.\n\n\
             | law | points | before, RMS dB | fitted RMS dB | leave-one-key-out RMS dB | corner Hz | slope dB/oct |\n|---|---:|---:|---:|---:|---:|---:|\n\
             | partials under {LOW_HZ} Hz | {} | {before:.2} | {rms:.2} | {cv:.2} | {:.1} | {:.2} |\n\
             | ring, octave bands off the partials, under {LOW_HZ} Hz | {} | {before_r:.2} | {rms_r:.2} | {cv_r:.2} | {:.1} | {:.2} |\n",
            STEADY,
            points.len(),
            h.corner_hz,
            h.slope_db,
            band_points.len(),
            hr.corner_hz,
            hr.slope_db,
        );
        let _ = writeln!(
            report,
            "| key | partial | Hz | recording minus render, dB | law |\n|---|---:|---:|---:|---:|"
        );
        for p in &points {
            let n = by_partial
                .iter()
                .find(|((k, _), (f, _))| *k == p.2 && *f == p.0)
                .map_or(0, |((_, n), _)| *n);
            if p.0 < 120.0 {
                let _ = writeln!(
                    report,
                    "| {} | {n} | {:.1} | {:+.1} | {:+.1} |",
                    note_name(p.2),
                    p.0,
                    p.1,
                    h.gain_db(p.0)
                );
            }
        }
        laws["radiation"] = json!({
            "partials": {"corner_hz": h.corner_hz, "slope_db_per_octave": h.slope_db, "rms_db": rms, "cv_rms_db": cv, "before_rms_db": before, "points": points.len()},
            "ring": {"corner_hz": hr.corner_hz, "slope_db_per_octave": hr.slope_db, "rms_db": rms_r, "cv_rms_db": cv_r, "before_rms_db": before_r, "points": band_points.len()},
        });
        // The ring's points by band, for the report.
        let _ = writeln!(report, "\n| ring band, Hz | keys | recording minus render, median dB | law |\n|---:|---:|---:|---:|");
        for (c, _, _) in crate::piano_study::bass::octave_edges() {
            let v: Vec<f64> = band_points
                .iter()
                .filter(|p| p.0 == c)
                .map(|p| p.1)
                .collect();
            if !v.is_empty() {
                let _ = writeln!(
                    report,
                    "| {c:.1} | {} | {:+.1} | {:+.1} |",
                    v.len(),
                    crate::piano_study::median(&v),
                    hr.gain_db(c)
                );
            }
        }
        // Fitted keys take their own readings where they have them (they
        // play what they were measured to have); every other partial, and
        // every other key, the law.
        for (k, role) in keys.iter_mut() {
            let own: Vec<(f64, f64)> = if *role == Role::Fitted {
                by_partial
                    .iter()
                    .filter(|((m, _), _)| *m == k.midi)
                    .map(|(_, (f, d))| (*f, crate::piano_study::median(d)))
                    .collect()
            } else {
                Vec::new()
            };
            radiate(k, &radiation, &ring);
            for p in &mut k.partials {
                let f = f64::from(p.hz);
                if let Some((_, d)) = own.iter().find(|(g, _)| (g - f).abs() < 0.02 * f) {
                    p.level_db += (d - radiation.gain_db(f)) as f32;
                }
            }
        }
    }

    // 2. The longitudinal motion.
    if options.longitudinal {
        let base = tables(keys)?;
        let mut per_key: BTreeMap<u8, Vec<&Rec>> = BTreeMap::new();
        for r in &recs {
            if r.take.midi <= LONG_TOP {
                per_key.entry(r.take.midi).or_default().push(r);
            }
        }
        let midis: Vec<u8> = per_key.keys().copied().collect();
        let fits = parallel(&midis, threads(), |&midi| {
            fit_key(&base, vref, midi, &per_key[&midi])
        });
        let fits: Vec<KeyFit> = fits.into_iter().flatten().collect();
        let _ = writeln!(
            report,
            "### The longitudinal motion\n\n\
             Per fitted key (A0-C5): the off-partial peaks above max(600 Hz, 3 f0) of the loud layers (v11, v15; {PHANTOM:?} s) cluster round one or two frequencies. A key has a motion when they grow with the strike: at least {GROWTH_DB} dB more, against the note, at v15 than at v7. The resonance's width (T60) is chosen by the shape of the rendered cluster against the recorded one; the level by rendering, the recording minus the render within a third of an octave of each resonance at v11 and v15, then all the resonances together so the phantoms' total there is the recording's.\n\n\
             | key | resonances, Hz (share) | growth v7 to v15, dB | T60 ms | spread, f0 | shape error dB | levels dB | phantoms per layer (every off-partial peak from the floor up): recording / render, dB re the note |\n|---|---|---:|---:|---:|---:|---|---|"
        );
        for f in &fits {
            let _ = writeln!(
                report,
                "| {} | {} | {:.1} | {} | {} | {} | {} | {} |",
                note_name(f.midi),
                f.clusters
                    .iter()
                    .map(|c| format!("{:.0} ({:.2})", c.0, c.1))
                    .collect::<Vec<_>>()
                    .join(", "),
                f.growth,
                if f.on {
                    format!("{:.0}", f.t60 * 1000.0)
                } else {
                    "-".into()
                },
                if f.on {
                    format!("{:.2}", f.spread_f0)
                } else {
                    "-".into()
                },
                if f.on {
                    format!("{:.1}", f.shape_err)
                } else {
                    "-".into()
                },
                if f.on {
                    f.levels
                        .iter()
                        .map(|l| format!("{l:.1}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                } else {
                    "none".into()
                },
                f.per_layer
                    .iter()
                    .map(|(l, a, b)| format!("v{l} {a:.1} / {b:.1}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
        // The laws over the keys with a motion: the main resonance's log2
        // frequency, its log2 T60 and the loud layers' phantom level
        // against the note, kernel-smoothed in key. A law key's level is
        // then set by rendering it to the law's phantom level.
        let on: Vec<&KeyFit> = fits.iter().filter(|f| f.on).collect();
        let pts = |g: &dyn Fn(&KeyFit) -> f64| -> Vec<(f64, f64)> {
            on.iter().map(|f| (f64::from(f.midi), g(f))).collect()
        };
        let p_hz = pts(&|f| f.clusters[0].0.log2());
        let p_t60 = pts(&|f| f.t60.log2());
        let p_sp = pts(&|f| f.spread_f0.log2());
        let p_db = pts(&|f| f.target_db);
        if p_hz.len() >= 3 {
            let (w_hz, cv_hz) = kernel_width(&p_hz);
            let (w_t60, cv_t60) = kernel_width(&p_t60);
            let (w_sp, cv_sp) = kernel_width(&p_sp);
            let (w_db, cv_db) = kernel_width(&p_db);
            let fitted_rms = |p: &[(f64, f64)], w: f64| {
                (p.iter()
                    .map(|q| (kernel(p, q.0, w) - q.1).powi(2))
                    .sum::<f64>()
                    / p.len().max(1) as f64)
                    .sqrt()
            };
            let (lo, hi) = (
                on.iter().map(|f| f.midi).min().unwrap_or(0),
                on.iter().map(|f| f.midi).max().unwrap_or(0),
            );
            let _ = writeln!(
                report,
                "\nLaws over the {} keys with a motion ({} to {}; law keys between them take one resonance):\n\n\
                 | law (kernel in key) | width, keys | fitted RMS | leave-one-key-out RMS |\n|---|---:|---:|---:|\n\
                 | main resonance, octaves | {w_hz} | {:.3} | {cv_hz:.3} |\n\
                 | T60, octaves | {w_t60} | {:.3} | {cv_t60:.3} |\n\
                 | spread in f0, octaves | {w_sp} | {:.3} | {cv_sp:.3} |\n\
                 | phantoms' total at v11 and v15, dB re the note | {w_db} | {:.2} | {cv_db:.2} |\n",
                on.len(),
                note_name(lo),
                note_name(hi),
                fitted_rms(&p_hz, w_hz),
                fitted_rms(&p_t60, w_t60),
                fitted_rms(&p_sp, w_sp),
                fitted_rms(&p_db, w_db),
            );
            laws["longitudinal"] = json!({
                "keys": fits.iter().map(|f| json!({
                    "midi": f.midi, "on": f.on, "hz": f.clusters.iter().map(|c| c.0).collect::<Vec<_>>(),
                    "growth_db": f.growth, "t60_s": f.t60, "spread_f0": f.spread_f0, "shape_err_db": f.shape_err,
                    "level_db": f.levels, "target_db": f.target_db,
                })).collect::<Vec<_>>(),
                "law": {"keys": [lo, hi], "width_keys": [w_hz, w_t60, w_sp, w_db], "cv_rms": [cv_hz, cv_t60, cv_sp, cv_db]},
            });
            // Fitted keys: their own; law and held-out keys between the
            // ends: the laws, calibrated by rendering.
            let law_keys: Vec<u8> = keys
                .iter()
                .filter(|(k, r)| *r != Role::Fitted && k.midi >= lo && k.midi <= hi)
                .map(|(k, _)| k.midi)
                .collect();
            let calibrated = parallel(&law_keys, threads(), |&midi| {
                let at = f64::from(midi);
                let hz = 2f64.powf(kernel(&p_hz, at, w_hz));
                let t60 = 2f64.powf(kernel(&p_t60, at, w_t60)).clamp(0.002, 10.0);
                let f0 = base
                    .key(midi)
                    .and_then(|k| k.partials.first())
                    .map_or(30.0, |p| f64::from(p.hz));
                let spread = (2f64.powf(kernel(&p_sp, at, w_sp)) * f0).clamp(1.0, 4000.0);
                let target = kernel(&p_db, at, w_db);
                let level = calibrate(&base, vref, midi, hz, t60, spread, target);
                (midi, hz, t60, level, target, spread)
            });
            let _ = writeln!(report, "| law key | resonance Hz | T60 ms | target dB re the note | level dB |\n|---|---:|---:|---:|---:|");
            for (midi, hz, t60, level, target, _) in &calibrated {
                let _ = writeln!(
                    report,
                    "| {}{} | {hz:.0} | {:.1} | {target:.1} | {level:.1} |",
                    note_name(*midi),
                    if keys
                        .iter()
                        .any(|(k, r)| k.midi == *midi && *r == Role::HeldOut)
                    {
                        " (held out)"
                    } else {
                        ""
                    },
                    t60 * 1000.0
                );
            }
            for (k, role) in keys.iter_mut() {
                if *role == Role::Fitted {
                    if let Some(f) = fits.iter().find(|f| f.midi == k.midi && f.on) {
                        k.longitudinal = f.motion();
                    }
                } else if let Some((_, hz, t60, level, _, spread)) =
                    calibrated.iter().find(|c| c.0 == k.midi)
                {
                    k.longitudinal = Longitudinal {
                        modes: vec![LongitudinalMode {
                            hz: *hz as f32,
                            level_db: level.clamp(-60.0, 80.0) as f32,
                            t60: *t60 as f32,
                        }],
                        left_db: 0.0,
                        right_db: 0.0,
                        spread_hz: *spread as f32,
                    };
                }
            }
        }
    }
    Ok(BassFit {
        radiation,
        ring,
        report,
        json: laws,
    })
}
