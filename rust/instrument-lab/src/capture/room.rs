//! The room, from what rings after the sound stops.
//!
//! - Octave bands 125 Hz - 8 kHz (zero-phase FFT filters with raised-cosine
//!   crossovers), energy envelopes at 1 kHz, the noise per band from the
//!   quiet stretches.
//! - Each note's decay in each band is a run from its peak to the noise.
//!   Along the run, Schroeder backward integrals (noise subtracted, the tail
//!   past the truncation added back) start every 5 ms and give T20, T30 and
//!   EDT. A room bounds how fast sound can die away, so the fastest stretch
//!   of a run is the room's; where that stretch follows a slower one (the
//!   note was damped or stopped), the run is a *release* and measures the
//!   room. A run that decays at one rate from its attack is the note's own
//!   decay through the room: only an upper bound.
//! - Predelay and direct-to-reverb ratio come from fitting each release with
//!   an energy model: a direct part that decays slowly, then stops (with a
//!   short damper), plus a reverberant part, the same source delayed by the
//!   predelay and smeared by the band's exponential decay. The fit is
//!   weighted least squares for the two levels over a grid of release time,
//!   predelay and damper time.
//! - [`synthesize`] builds an impulse response from the result.
use super::dsp::{
    db, filter_bands, line_fit, median, octave_weight, quantile, smooth, Fft, Rng, OCTAVES,
};
use super::onsets::Event;
use super::{Issue, Signal};

const ENV_RATE: f64 = 1000.0;
/// ln(10^6): energy decays by e^(-t/tau) with T60 = tau * this.
const T60_OVER_TAU: f64 = 13.815510557964274;

#[derive(Clone, Debug)]
pub struct Band {
    pub hz: f64,
    pub rt60: Option<f64>,
    pub t20: Option<f64>,
    pub t30: Option<f64>,
    pub edt: Option<f64>,
    /// Mean correlation of the fitted decay lines, and ISO 3382's
    /// non-linearity (per mille).
    pub fit_r: f64,
    pub xi: f64,
    pub decays: usize,
    /// "release" (measured), "note_decay" (upper bound) or "none".
    pub kind: &'static str,
    pub drr_db: Option<f64>,
    pub confidence: f64,
}

#[derive(Clone, Debug)]
pub struct Room {
    pub bands: Vec<Band>,
    pub rt60: Option<f64>,
    pub rt60_upper_bound: bool,
    pub edt: Option<f64>,
    pub predelay: Option<f64>,
    pub predelay_spread: Option<f64>,
    pub drr_db: Option<f64>,
    pub releases: usize,
    /// Onsets and releases the predelay and DRR were fitted on.
    pub transitions: usize,
    pub tail_correlation: Option<f64>,
    /// Where notes were stopped: the start of each release's room decay
    /// (seconds), earliest per note.
    pub release_times: Vec<f64>,
    pub confidence: f64,
    pub issues: Vec<Issue>,
}

struct Run {
    band: usize,
    event: usize,
    t: f64,
    release: bool,
    knee: f64,
    end: f64,
    edt: Option<f64>,
    t20: Option<f64>,
    t30: Option<f64>,
    /// The decay from `knee`, normalized to unit energy and extended.
    ensemble: Vec<f64>,
    /// Usable dynamic range above the noise (dB).
    reach: f64,
}

pub fn analyze(sig: &Signal, events: &[Event], quiet: &[(f64, f64)]) -> Room {
    let rate = sig.rate;
    let hop = (rate / ENV_RATE) as usize;
    let mut envs: Vec<Vec<f64>> = vec![Vec::new(); OCTAVES.len()];
    let weights: Vec<Box<dyn Fn(f64) -> f64>> = (0..OCTAVES.len())
        .map(|b| {
            Box::new(move |f: f64| octave_weight(f, b, false).sqrt()) as Box<dyn Fn(f64) -> f64>
        })
        .collect();
    let refs: Vec<&dyn Fn(f64) -> f64> = weights.iter().map(|w| w.as_ref()).collect();
    filter_bands(&sig.left, &sig.right, rate, &refs, |b, l, r| {
        envs[b] = l
            .chunks(hop)
            .zip(r.chunks(hop))
            .map(|(a, c)| {
                a.iter()
                    .zip(c)
                    .map(|(x, y)| 0.5 * (x * x + y * y))
                    .sum::<f64>()
                    / a.len() as f64
            })
            .collect();
    });
    let n = envs[0].len();
    let in_quiet = |i: usize| {
        let t = i as f64 / ENV_RATE;
        quiet.iter().any(|(a, b)| t >= *a && t < *b)
    };
    // Each band's noise: within the quiet stretches (quiet over the whole
    // band, where a low band can still carry a tail), the 50 ms levels
    // within 3 dB of their 10th percentile.
    let noise: Vec<f64> = envs
        .iter()
        .map(|e| {
            let sm = smooth(e, 50);
            let mut q: Vec<f64> = (0..n).filter(|&i| in_quiet(i)).map(|i| sm[i]).collect();
            if q.len() < 50 {
                q = sm.clone();
            }
            let low = quantile(&q, 0.1);
            let near: Vec<f64> = q.iter().copied().filter(|v| *v <= 2.0 * low).collect();
            (near.iter().sum::<f64>() / near.len().max(1) as f64).max(1e-20)
        })
        .collect();
    let seconds = n as f64 / ENV_RATE;
    // Releases, once per note, on the bands together with each band
    // weighted to its own peak (the damper stops every band at once, while
    // the tail's fluctuations are independent across bands): the first
    // 30 ms drop after the attack of at least 2 dB and four times the
    // run's typical fall over 30 ms that does not climb back within 1 dB.
    let smoothed: Vec<Vec<f64>> = envs.iter().map(|e| smooth(e, 10)).collect();
    let releases_at: Vec<Option<usize>> = events
        .iter()
        .enumerate()
        .map(|(i, ev)| {
            let seg_end = events.get(i + 1).map_or(seconds, |x| x.rise) - 0.005;
            let a = (ev.rise * ENV_RATE) as usize;
            let z = ((seg_end * ENV_RATE) as usize).min(n);
            if z < a + 200 {
                return None;
            }
            let peaks: Vec<f64> = smoothed
                .iter()
                .map(|e| e[a..z].iter().copied().fold(0.0, f64::max))
                .collect();
            let used: Vec<usize> = (0..envs.len())
                .filter(|&b| peaks[b] > 1000.0 * noise[b])
                .collect();
            if used.is_empty() {
                return None;
            }
            let level: Vec<f64> = (a..z)
                .map(|k| {
                    db(used
                        .iter()
                        .map(|&b| (smoothed[b][k] - noise[b]).max(0.0) / peaks[b])
                        .sum::<f64>()
                        / used.len() as f64)
                })
                .collect();
            let p = (0..level.len().min(500)).max_by(|&x, &y| level[x].total_cmp(&level[y]))?;
            let e20 = (p..level.len())
                .find(|&k| level[k] <= -30.0)
                .unwrap_or(level.len());
            if e20 < p + 160 {
                return None;
            }
            // Up to 100 ms before the level is 30 dB down; then, if nothing
            // was found, a drop of 10 dB or more just past it (a dry stop
            // falls through it at once).
            let last = (e20 + 30).min(level.len().saturating_sub(101));
            let early = e20.saturating_sub(100).max(p + 50);
            let drops: Vec<(usize, f64)> = (p + 50..last.max(p + 50))
                .map(|k| (k, level[k - 10] - level[k + 20]))
                .collect();
            if drops.is_empty() {
                return None;
            }
            let typical = median(&drops.iter().map(|d| d.1).collect::<Vec<_>>()).max(0.1);
            let threshold = (4.0 * typical).max(2.0);
            // It stays down (no climb back within 1 dB) and keeps falling
            // (4 dB lower 150-300 ms on): a stop, not a dip of vibrato.
            let stays = |k: usize| {
                let back = level[k + 30..k + 100].iter().copied().fold(f64::MIN, f64::max);
                let (la, lb) = ((k + 150).min(level.len() - 1), (k + 300).min(level.len()));
                let later = level[la..lb.max(la + 1)].iter().sum::<f64>() / (lb.max(la + 1) - la) as f64;
                back < level[k - 10] - 1.0 && later <= level[k - 10] - 4.0
            };
            let ok = |j: &usize| drops[*j].1 >= threshold && stays(drops[*j].0);
            let first = (0..drops.len())
                .take_while(|&j| drops[j].0 < early)
                .find(ok)
                .or_else(|| {
                    (0..drops.len())
                        .skip_while(|&j| drops[j].0 < early)
                        .find(|j| ok(j) && drops[*j].1 >= 10.0)
                });
            if std::env::var_os("NOTE_CAPTURE_DUMP").is_some() {
                let best = drops.iter().copied().fold((0, f64::MIN), |a, b| if b.1 > a.1 { b } else { a });
                eprintln!("event {i} at {:.3}: typical {typical:.2} threshold {threshold:.2} best drop {:.2} at {:.3} stays {} first {:?}", ev.onset, best.1, (a + best.0) as f64 / ENV_RATE, stays(best.0), first.map(|j| (a + drops[j].0) as f64 / ENV_RATE));
            }
            let first = first?;
            let mut j = first;
            while j + 1 < drops.len() && drops[j + 1].1 >= drops[j].1 {
                j += 1;
            }
            Some(a + drops[j].0 - 10)
        })
        .collect();
    if std::env::var_os("NOTE_CAPTURE_DUMP").is_some() {
        eprintln!(
            "releases at {:?}",
            releases_at
                .iter()
                .map(|r| r.map(|k| k as f64 / ENV_RATE))
                .collect::<Vec<_>>()
        );
    }
    let mut runs: Vec<Run> = Vec::new();
    for (b, e) in envs.iter().enumerate() {
        let level: Vec<f64> = smooth(e, 10).iter().map(|v| db(*v)).collect();
        let noise_db = db(noise[b]);
        for (i, ev) in events.iter().enumerate() {
            let seg_end = events.get(i + 1).map_or(seconds, |x| x.rise) - 0.005;
            let a = (ev.rise * ENV_RATE) as usize;
            let z = ((seg_end * ENV_RATE) as usize).min(n);
            if z < a + 100 {
                continue;
            }
            let search = (a + 500).min(z);
            let p = (a..search)
                .max_by(|&i, &j| level[i].total_cmp(&level[j]))
                .unwrap();
            if level[p] - noise_db < 25.0 {
                continue;
            }
            let end = (p..z).find(|&k| level[k] <= noise_db + 3.0).unwrap_or(z);
            if end < p + 60 {
                continue;
            }
            let release = releases_at[i].filter(|&r| r > p + 30 && r + 60 < end);
            if let Some(mut run) = decay_run(e, &level, noise[b], noise_db, p, end, b, release) {
                run.event = i;
                runs.push(run);
            }
        }
    }
    let mut issues = Vec::new();
    let mut bands = Vec::new();
    for (b, &hz) in OCTAVES.iter().enumerate() {
        let mine: Vec<&Run> = runs.iter().filter(|r| r.band == b).collect();
        let releases: Vec<&&Run> = mine.iter().filter(|r| r.release).collect();
        let (pool, kind): (Vec<&Run>, &'static str) = if !releases.is_empty() {
            (releases.iter().map(|r| **r).collect(), "release")
        } else if !mine.is_empty() {
            (mine.clone(), "note_decay")
        } else {
            (Vec::new(), "none")
        };
        if pool.is_empty() {
            bands.push(Band {
                hz,
                rt60: None,
                t20: None,
                t30: None,
                edt: None,
                fit_r: f64::NAN,
                xi: f64::NAN,
                decays: 0,
                kind,
                drr_db: None,
                confidence: 0.0,
            });
            continue;
        }
        let min = pool.iter().map(|r| r.t).fold(f64::MAX, f64::min);
        let used: Vec<&Run> = if kind == "release" {
            pool.clone()
        } else {
            pool.iter()
                .copied()
                .filter(|r| r.t <= 1.0001 * min)
                .collect()
        };
        // The ensemble: every release's normalized decay summed, so the
        // fluctuations of single partials average out; its range is the
        // widest single run's.
        let reach = used.iter().map(|r| r.reach).fold(0.0, f64::max);
        let mut sum = vec![0.0; ENSEMBLE];
        for r in &used {
            for (a, b) in sum.iter_mut().zip(&r.ensemble) {
                *a += b;
            }
        }
        let cut = sum
            .iter()
            .position(|v| db(v / sum[0].max(1e-300)) < -(reach + 5.0))
            .unwrap_or(ENSEMBLE);
        let (t20, t30, edt, fit_r) = schroeder(&sum[..cut], 0.0);
        // T30 when the range allows it and the curve is straight (T30 and
        // T20 within 25 %), else T20.
        let straight = matches!((t20, t30), (Some(a), Some(b)) if b / a <= 1.25 && b / a >= 0.8);
        let chosen = if straight && reach >= 45.0 {
            t30
        } else {
            t20.or(t30)
        };
        let Some(rt60) =
            chosen.or_else(|| Some(median(&used.iter().map(|r| r.t).collect::<Vec<_>>())))
        else {
            continue;
        };
        let spread = if used.len() >= 2 {
            let v: Vec<f64> = used.iter().map(|r| r.t).collect();
            (quantile(&v, 0.75) - quantile(&v, 0.25)) / rt60
        } else {
            0.3
        };
        let confidence = if kind == "release" {
            (0.95 - spread).clamp(0.3, 0.95) * (used.len() as f64 / 3.0).clamp(0.6, 1.0)
        } else {
            0.2
        };
        let pick = |f: fn(&Run) -> Option<f64>| -> Option<f64> {
            let v: Vec<f64> = used.iter().filter_map(|r| f(r)).collect();
            (!v.is_empty()).then(|| median(&v))
        };
        let (t20, t30, edt) = if kind == "release" {
            (t20, t30, edt)
        } else {
            (pick(|r| r.t20), pick(|r| r.t30), pick(|r| r.edt))
        };
        bands.push(Band {
            hz,
            rt60: Some(rt60),
            t20,
            t30,
            edt,
            fit_r,
            xi: 1000.0 * (1.0 - fit_r * fit_r),
            decays: used.len(),
            kind,
            drr_db: None,
            confidence,
        });
    }
    // Predelay and DRR from the sharp attacks and the releases, on the
    // energy of 1.4 - 11.3 kHz summed (the most partials, so their
    // interference averages out, and band filters short enough not to smear
    // a 10 ms gap), with one predelay shared by all of them. A predelay
    // that the fits cannot tell apart (soft stops, slow attacks) is not
    // reported. The model needs the room's own decay, measured from a
    // stopped note: the 2-8 kHz bands', else any band's (a dark take's top
    // may hold too little to show a release). A band read only as a note's
    // own decay (an upper bound) gives none, and a room with no measured
    // band gives no ratio and no predelay at all.
    let released = |range: std::ops::RangeInclusive<usize>| -> Vec<f64> {
        range
            .filter(|&b| bands[b].kind == "release")
            .filter_map(|b| bands[b].rt60)
            .collect()
    };
    let mid_rt = match released(4..=6) {
        top if !top.is_empty() => top,
        _ => released(0..=6),
    };
    let mut predelay = None;
    let mut predelay_spread = None;
    let mut drr = None;
    let mut transitions = 0;
    if !mid_rt.is_empty() {
        let broad: Vec<f64> = (0..n).map(|i| (4..=6).map(|b| envs[b][i]).sum()).collect();
        let broad_noise: f64 = (4..=6).map(|b| noise[b]).sum();
        let tau = median(&mid_rt) / T60_OVER_TAU;
        let end_of = |ev: usize| events.get(ev + 1).map_or(seconds, |x| x.rise) - 0.005;
        let mut data: Vec<Transition> = Vec::new();
        for (i, ev) in events.iter().enumerate() {
            if let Some(r) = releases_at[i] {
                data.extend(Transition::release(
                    &broad,
                    broad_noise,
                    r as f64 / ENV_RATE,
                    end_of(i),
                    tau,
                ));
            }
            data.extend(Transition::onset(&broad, broad_noise, ev, end_of(i), tau));
        }
        transitions = data.len();
        if !data.is_empty() {
            let total =
                |pd: f64| -> f64 { data.iter().map(|d| d.best(pd).0 / d.obs.len() as f64).sum() };
            let grid: Vec<(f64, f64)> = (0..=40)
                .map(|i| {
                    let pd = i as f64 * 0.0015;
                    (pd, total(pd))
                })
                .collect();
            let (mut best_pd, mut best_cost) = grid
                .iter()
                .copied()
                .fold((0.0, f64::MAX), |a, b| if b.1 < a.1 { b } else { a });
            for j in -3..=3 {
                let pd = (best_pd + j as f64 * 0.0005).max(0.0);
                let c = total(pd);
                if c < best_cost {
                    (best_pd, best_cost) = (pd, c);
                }
            }
            // Identifiable: 10 ms either side costs at least 1 % more, and
            // the best is not the grid's end.
            let side = |pd: f64| total(pd.clamp(0.0, 0.06));
            let rise = (side(best_pd - 0.01).min(side(best_pd + 0.01)) - best_cost) / best_cost;
            let interior = best_pd < 0.058;
            let near: Vec<f64> = grid
                .iter()
                .filter(|g| g.1 <= best_cost * 1.01)
                .map(|g| g.0)
                .collect();
            if std::env::var_os("NOTE_CAPTURE_DEBUG").is_some() {
                eprintln!(
                    "predelay {} transitions, best {:.1} ms, rise {:.4}, grid {:?}",
                    data.len(),
                    best_pd * 1000.0,
                    rise,
                    grid.iter()
                        .map(|g| format!("{:.0}:{:.4}", g.0 * 1000.0, g.1))
                        .collect::<Vec<_>>()
                );
            }
            let identified = rise >= 0.01 && interior;
            let pd_used = if identified { best_pd } else { 0.01 };
            if identified {
                predelay = Some(best_pd);
                predelay_spread = Some(0.5 * (quantile(&near, 1.0) - quantile(&near, 0.0)));
            }
            // One reverberant-to-direct ratio for every transition: the
            // transitions' energies combine linearly, so single partials'
            // interference averages out instead of skewing a median.
            let shared = |set: &[Transition]| -> Option<f64> {
                if set.is_empty() {
                    return None;
                }
                let fits: Vec<(f64, f64)> = set
                    .iter()
                    .map(|d| {
                        let b = d.best_with_damper(pd_used);
                        (b.1, b.2)
                    })
                    .collect();
                let cost = |db_ratio: f64| -> f64 {
                    let rho = 10f64.powf(-db_ratio / 10.0);
                    set.iter()
                        .zip(&fits)
                        .map(|(d, &(t0, td))| d.cost_at_ratio(t0, pd_used, td, rho))
                        .sum()
                };
                let mut best = (f64::MAX, 0.0);
                let mut g = -15.0;
                while g <= 20.0 {
                    let c = cost(g);
                    if c < best.0 {
                        best = (c, g);
                    }
                    g += 0.25;
                }
                Some(best.1)
            };
            drr = shared(&data);
            if std::env::var_os("NOTE_CAPTURE_DEBUG").is_some() {
                eprintln!("shared drr {drr:?}");
            }
            // Per band from 1 kHz up (lower bands' filters smear the
            // transitions), with the shared predelay.
            for (b, band) in bands.iter_mut().enumerate().skip(3) {
                let Some(t) = band.rt60.filter(|_| band.kind == "release") else {
                    continue;
                };
                let tau = t / T60_OVER_TAU;
                let mut ds: Vec<Transition> = Vec::new();
                for (i, ev) in events.iter().enumerate() {
                    if let Some(r) = releases_at[i] {
                        ds.extend(Transition::release(
                            &envs[b],
                            noise[b],
                            r as f64 / ENV_RATE,
                            end_of(i),
                            tau,
                        ));
                    }
                    ds.extend(Transition::onset(&envs[b], noise[b], ev, end_of(i), tau));
                }
                band.drr_db = shared(&ds);
            }
        }
    }
    let releases = runs.iter().filter(|r| r.release).count();
    let measured = |b: usize| bands[b].rt60.filter(|_| bands[b].kind == "release");
    let mid: Vec<f64> = [2usize, 3].iter().filter_map(|&b| measured(b)).collect();
    let any: Vec<f64> = bands
        .iter()
        .filter(|b| b.kind == "release")
        .filter_map(|b| b.rt60)
        .collect();
    let bounds: Vec<f64> = bands.iter().filter_map(|b| b.rt60).collect();
    let (rt60, upper) = if !mid.is_empty() {
        (Some(mid.iter().sum::<f64>() / mid.len() as f64), false)
    } else if !any.is_empty() {
        (Some(median(&any)), false)
    } else if !bounds.is_empty() {
        (Some(median(&bounds)), true)
    } else {
        (None, true)
    };
    let edt: Vec<f64> = [2usize, 3].iter().filter_map(|&b| bands[b].edt).collect();
    let tail_correlation = sig
        .stereo
        .then(|| {
            let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
            for run in runs.iter().filter(|r| r.release) {
                let a = ((run.knee + 0.05) * rate) as usize;
                let z = ((run.end * rate) as usize).min(sig.left.len());
                for i in a..z {
                    xy += sig.left[i] * sig.right[i];
                    xx += sig.left[i] * sig.left[i];
                    yy += sig.right[i] * sig.right[i];
                }
            }
            if xx > 0.0 && yy > 0.0 {
                xy / (xx * yy).sqrt()
            } else {
                f64::NAN
            }
        })
        .filter(|c| c.is_finite());
    if releases == 0 {
        issues.push(Issue::new(
            "environment.room",
            if runs.is_empty() {
                "no note rings down into the noise floor, so the room is not measured"
            } else {
                "no note stops sharply (every decay is the instrument's own), so the room's decay is only an upper bound"
            },
        ));
    }
    if drr.is_none() && mid_rt.is_empty() {
        issues.push(Issue::new(
            "environment.drr",
            "the room's decay is not measured (no note stops sharply), so neither the direct-to-reverb ratio nor the distance is",
        ));
    }
    if predelay.is_none() {
        issues.push(Issue::new(
            "environment.predelay",
            if mid_rt.is_empty() {
                "the room's decay is not measured, so the first reflections cannot be timed against it"
            } else if transitions == 0 {
                "no sharp attack or clean stop to time the first reflections against"
            } else {
                "the attacks and stops are too soft (or the level swings too much) to time the first reflections; 10 ms is assumed"
            },
        ));
    }
    for b in &bands {
        if b.kind == "none" {
            issues.push(Issue::new(
                "environment.room",
                format!("no decay reaches the {} Hz band clearly", b.hz),
            ));
        }
    }
    let confidence = if releases == 0 {
        if rt60.is_some() {
            0.2
        } else {
            0.0
        }
    } else {
        let mid_conf: Vec<f64> = bands[2..=4].iter().map(|b| b.confidence).collect();
        (mid_conf.iter().sum::<f64>() / 3.0 * 0.7 + if predelay.is_some() { 0.25 } else { 0.0 })
            .min(0.95)
    };
    let mut release_times: Vec<f64> = Vec::new();
    for ev in events {
        let mine = runs
            .iter()
            .filter(|r| {
                r.release
                    && r.knee > ev.rise
                    && events.iter().all(|o| o.rise <= ev.rise || o.rise > r.knee)
            })
            .map(|r| r.knee)
            .fold(f64::MAX, f64::min);
        if mine < f64::MAX {
            release_times.push(mine);
        }
    }
    Room {
        bands,
        rt60,
        release_times,
        rt60_upper_bound: upper,
        edt: (!edt.is_empty()).then(|| edt.iter().sum::<f64>() / edt.len() as f64),
        predelay,
        predelay_spread,
        drr_db: drr,
        releases,
        transitions,
        tail_correlation,
        confidence,
        issues,
    }
}

/// Schroeder backward integration of `x` (energy at 1 kHz, noise already
/// subtracted) plus `tail` beyond its end: (T20, T30, EDT, |r| of the fit
/// used). Each fit needs its end reached before the data ends.
fn schroeder(x: &[f64], tail: f64) -> (Option<f64>, Option<f64>, Option<f64>, f64) {
    let mut c = vec![0.0; x.len() + 1];
    c[x.len()] = tail;
    for i in (0..x.len()).rev() {
        c[i] = c[i + 1] + x[i].max(0.0);
    }
    if c[0] <= 0.0 {
        return (None, None, None, 0.0);
    }
    let fit = |top: f64, bottom: f64| -> Option<(f64, f64)> {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        let mut reached = false;
        for (i, v) in c.iter().enumerate().take(x.len()) {
            let d = db(v / c[0]);
            if d <= bottom {
                reached = true;
                break;
            }
            if d <= top {
                xs.push(i as f64 / ENV_RATE);
                ys.push(d);
            }
        }
        if !reached || xs.len() < 8 {
            return None;
        }
        let (m, _, r) = line_fit(&xs, &ys);
        (m < 0.0).then(|| (-60.0 / m, r.abs()))
    };
    let t20 = fit(-5.0, -25.0);
    let t30 = fit(-5.0, -35.0);
    let edt = fit(0.0, -10.0);
    let r = t30.or(t20).map_or(0.0, |f| f.1);
    (t20.map(|f| f.0), t30.map(|f| f.0), edt.map(|f| f.0), r)
}

/// How long (samples at 1 kHz) the ensemble decays run.
const ENSEMBLE: usize = 5000;

/// One decay run in one band, from the note's peak `p` to `end` (the noise
/// or the next note). A release is a breakpoint where the decay steepens by
/// half again or more; the room is measured from there. Without one, the
/// whole decay is measured, as an upper bound.
#[allow(clippy::too_many_arguments)]
fn decay_run(
    e: &[f64],
    level: &[f64],
    noise: f64,
    noise_db: f64,
    p: usize,
    end: usize,
    band: usize,
    release: Option<usize>,
) -> Option<Run> {
    // The note's release counts in this band when the band's own decay
    // steepens there by a third or more.
    let slope = |a: usize, b: usize| -> f64 {
        let b = b.min(end);
        if b < a + 20 {
            return f64::NAN;
        }
        let xs: Vec<f64> = (a..b).map(|i| i as f64 / ENV_RATE).collect();
        line_fit(&xs, &level[a..b]).0
    };
    let release = release.filter(|&r| {
        let pre = slope(r.saturating_sub(300).max(p + 30), r.saturating_sub(20));
        let e10 = (r..end)
            .find(|&i| level[i] <= noise_db + 10.0)
            .unwrap_or(end);
        let post = slope(r + 30, (r + 330).min(e10));
        pre.is_finite() && post.is_finite() && post <= 1.3 * pre.min(-1.0)
    });
    let start = release.unwrap_or(p);
    if end < start + 60 || level[start] - noise_db < 30.0 {
        return None;
    }
    // The late slope continues the decay past `end`.
    let late_from = end.saturating_sub(150).max(start);
    let xs: Vec<f64> = (late_from..end).map(|i| i as f64 / ENV_RATE).collect();
    let (slope, _, _) = line_fit(&xs, &level[late_from..end]);
    let tau = if slope < -1.0 {
        -10.0 / (slope * std::f64::consts::LN_10)
    } else {
        0.05
    };
    let x: Vec<f64> = (start..end).map(|i| (e[i] - noise).max(0.0)).collect();
    let last = x[x.len().saturating_sub(20)..].iter().sum::<f64>() / 20.0;
    let tail = last * tau * ENV_RATE;
    let (t20, t30, edt, _) = schroeder(&x, tail);
    let t = t30.or(t20)?;
    // The extension decays no slower than the run itself.
    let tau = tau.min(t / T60_OVER_TAU);
    // The decay normalized to unit energy (each release counts once),
    // extended along the late slope.
    let head = x.iter().sum::<f64>() + tail;
    let mut ensemble: Vec<f64> = x.iter().map(|v| v / head.max(1e-300)).collect();
    let mut v = last / head.max(1e-300);
    while ensemble.len() < ENSEMBLE {
        v *= (-1.0 / (tau * ENV_RATE)).exp();
        ensemble.push(v);
    }
    ensemble.truncate(ENSEMBLE);
    if std::env::var_os("NOTE_CAPTURE_DUMP").is_some() {
        if band == 1 {
            let line: Vec<String> = (p..(end + 600).min(level.len()))
                .step_by(20)
                .map(|i| format!("{:.0}", level[i]))
                .collect();
            eprintln!("  level/20ms (noise {noise_db:.1}): {}", line.join(" "));
        }
        eprintln!(
            "run band {band} p {:.3} release {:?} end {:.3} t {:.3} t20 {:?} t30 {:?}",
            p as f64 / ENV_RATE,
            release.map(|r| r as f64 / ENV_RATE),
            end as f64 / ENV_RATE,
            t,
            t20,
            t30
        );
    }
    Some(Run {
        band,
        event: 0,
        t,
        release: release.is_some(),
        knee: start as f64 / ENV_RATE,
        end: end as f64 / ENV_RATE,
        edt,
        t20,
        t30,
        ensemble,
        reach: (level[start] - noise_db - 5.0).max(0.0),
    })
}

/// The envelope smoothing (ms) for the transition fits: longer than a low
/// note's period, so harmonics' beating within a period averages out; the
/// model is smoothed the same way.
const SMOOTH: usize = 12;

/// A transition's observation: (time, smoothed energy) and the indices kept.
type Window = (Vec<(f64, f64)>, Vec<usize>);

#[derive(Clone, Copy)]
enum Kind {
    /// A sharp attack near `at`, rising over `ramp` seconds, then decaying
    /// at `alpha` (energy, per second).
    Onset { ramp: f64 },
    /// A stop near `at`, after decaying at `alpha`.
    Release,
}

/// One onset or release, ready for the energy model fit: a direct part S
/// and a reverberant part R, the source delayed by the predelay and
/// smeared by the room's exponential (R[n] = a R[n-1] + (1 - a) S[n - pd]),
/// both smoothed as the observation is, with their levels found by
/// weighted least squares.
struct Transition {
    kind: Kind,
    /// (time, smoothed energy) at the kept indices of the window.
    obs: Vec<(f64, f64)>,
    keep: Vec<usize>,
    start: f64,
    len: usize,
    alpha: f64,
    tau: f64,
    at: f64,
}
impl Transition {
    fn window(e: &[f64], noise: f64, a: usize, z: usize) -> Option<Window> {
        let raw: Vec<f64> = (a..z).map(|i| (e[i] - noise).max(0.0)).collect();
        let smoothed = smooth(&raw, SMOOTH);
        let keep: Vec<usize> = (0..raw.len())
            .step_by(2)
            .filter(|&i| smoothed[i] > 10.0 * noise)
            .collect();
        let obs: Vec<(f64, f64)> = keep
            .iter()
            .map(|&i| ((a + i) as f64 / ENV_RATE, smoothed[i]))
            .collect();
        (obs.len() >= 40).then_some((obs, keep))
    }
    fn slope_rate(level: &[f64], a: usize, b: usize) -> f64 {
        if b <= a + 30 || b > level.len() {
            return 0.0;
        }
        let xs: Vec<f64> = (a..b).map(|i| i as f64 / ENV_RATE).collect();
        -line_fit(&xs, &level[a..b]).0 * std::f64::consts::LN_10 / 10.0
    }
    /// A release near `at`: 200 ms before it to 30 dB down (or `end`).
    fn release(e: &[f64], noise: f64, at: f64, end: f64, tau: f64) -> Option<Self> {
        let level: Vec<f64> = smooth(e, SMOOTH).iter().map(|v| db(*v)).collect();
        let k = ((at * ENV_RATE) as usize).min(e.len().saturating_sub(1));
        let a = k.saturating_sub(200);
        let reference = level[k.saturating_sub(20)];
        let z = ((end * ENV_RATE) as usize).min(e.len());
        let z = (k..z).find(|&i| level[i] < reference - 30.0).unwrap_or(z);
        if z < k + 30 {
            return None;
        }
        let alpha = Self::slope_rate(&level, a, k.saturating_sub(20)).clamp(0.0, 0.8 / tau);
        let (obs, keep) = Self::window(e, noise, a, z)?;
        Some(Self {
            kind: Kind::Release,
            obs,
            keep,
            start: a as f64 / ENV_RATE,
            len: z - a,
            alpha,
            tau,
            at,
        })
    }
    /// An attack (10-90 % under 50 ms, at least 15 dB above what came
    /// before): 40 ms before it to 300 ms after (or `end`).
    fn onset(e: &[f64], noise: f64, ev: &Event, end: f64, tau: f64) -> Option<Self> {
        if ev.attack > 0.05 || end - ev.onset < 0.35 {
            return None;
        }
        let level: Vec<f64> = smooth(e, SMOOTH).iter().map(|v| db(*v)).collect();
        let k = (ev.onset * ENV_RATE) as usize;
        let a = k.saturating_sub(40);
        let z = ((k + 300) as f64).min(end * ENV_RATE) as usize;
        if z > e.len() || z < k + 150 {
            return None;
        }
        let before = median(&level[a..k.saturating_sub(10).max(a + 1)]);
        let peak = level[k..z].iter().copied().fold(f64::MIN, f64::max);
        if peak - before < 15.0 {
            return None;
        }
        let alpha = Self::slope_rate(&level, k + 150, z).clamp(0.0, 0.8 / tau);
        let ramp = (ev.attack / 0.59).clamp(0.001, 0.085);
        let (obs, keep) = Self::window(e, noise, a, z)?;
        Some(Self {
            kind: Kind::Onset { ramp },
            obs,
            keep,
            start: a as f64 / ENV_RATE,
            len: z - a,
            alpha,
            tau,
            at: ev.onset,
        })
    }
    /// S and R on the window's 1 kHz grid for transition time `t0`,
    /// predelay `pd` and (releases) damper time constant `td`.
    fn model(&self, t0: f64, pd: f64, td: f64) -> (Vec<f64>, Vec<f64>) {
        let lead = 400usize; // history before the window, for R
        let total = self.len + lead;
        let s: Vec<f64> = (0..total)
            .map(|i| {
                let t = self.start + (i as f64 - lead as f64) / ENV_RATE;
                match self.kind {
                    Kind::Release => {
                        if t < t0 {
                            (-self.alpha * (t - t0)).exp()
                        } else {
                            (-(t - t0) / td).exp()
                        }
                    }
                    Kind::Onset { ramp } => {
                        if t < t0 {
                            0.0
                        } else {
                            let up = if t - t0 < ramp {
                                0.5 - 0.5 * (std::f64::consts::PI * (t - t0) / ramp).cos()
                            } else {
                                1.0
                            };
                            up * (-self.alpha * (t - t0)).exp()
                        }
                    }
                }
            })
            .collect();
        let shift = (pd * ENV_RATE).round() as usize;
        let a = (-1.0 / (self.tau * ENV_RATE)).exp();
        let mut r = vec![0.0; total];
        // A release starts from the steady state of the decaying source.
        let mut acc = match self.kind {
            Kind::Release => s[0] / (1.0 - self.alpha * self.tau).max(0.2),
            Kind::Onset { .. } => 0.0,
        };
        for i in 0..total {
            let input = if i >= shift { s[i - shift] } else { s[0] };
            acc = a * acc + (1.0 - a) * input;
            r[i] = acc;
        }
        (smooth(&s[lead..], SMOOTH), smooth(&r[lead..], SMOOTH))
    }
    /// Weighted least squares (relative error) for the two levels, both
    /// non-negative: (cost, direct, reverberant).
    fn solve(&self, t0: f64, pd: f64, td: f64) -> (f64, f64, f64) {
        let (sm, rm) = self.model(t0, pd, td);
        // Weights 1/o: between plain energy (the loud parts rule) and
        // relative error (log-like, biased low on a fluctuating tail).
        let comps: Vec<(f64, f64, f64)> = self
            .keep
            .iter()
            .zip(&self.obs)
            .map(|(&i, &(_, o))| {
                let w = o.sqrt();
                (sm[i] / w, rm[i] / w, w)
            })
            .collect();
        let (mut ss, mut sr, mut rr, mut so, mut ro, mut oo) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (s, r, o) in &comps {
            ss += s * s;
            sr += s * r;
            rr += r * r;
            so += s * o;
            ro += r * o;
            oo += o * o;
        }
        let det = ss * rr - sr * sr;
        let (mut x, mut y) = if det.abs() > 1e-300 {
            ((so * rr - ro * sr) / det, (ro * ss - so * sr) / det)
        } else {
            (0.0, 0.0)
        };
        if y < 0.0 {
            y = 0.0;
            x = so / ss.max(1e-300);
        }
        if x < 0.0 {
            x = 0.0;
            y = ro / rr.max(1e-300);
        }
        let cost: f64 = comps
            .iter()
            .map(|(s, r, o)| (x * s + y * r - o).powi(2))
            .sum::<f64>()
            / oo.max(1e-300);
        (cost, x, y)
    }
    /// The best fit at predelay `pd` over the transition time (and damper):
    /// (cost, time, direct, reverberant).
    fn best(&self, pd: f64) -> (f64, f64, f64, f64) {
        let b = self.best_with_damper(pd);
        (b.0, b.1, b.3, b.4)
    }
    /// The cost with the reverberant level fixed at `rho` times the direct
    /// (one free overall level), for a given transition time and damper.
    fn cost_at_ratio(&self, t0: f64, pd: f64, td: f64, rho: f64) -> f64 {
        let (sm, rm) = self.model(t0, pd, td);
        let (mut mm, mut mo, mut oo) = (0.0, 0.0, 0.0);
        let terms: Vec<(f64, f64)> = self
            .keep
            .iter()
            .zip(&self.obs)
            .map(|(&i, &(_, o))| {
                let w = o.sqrt();
                ((sm[i] + rho * rm[i]) / w, w)
            })
            .collect();
        for (m, o) in &terms {
            mm += m * m;
            mo += m * o;
            oo += o * o;
        }
        let g = (mo / mm.max(1e-300)).max(0.0);
        terms.iter().map(|(m, o)| (g * m - o).powi(2)).sum::<f64>() / oo.max(1e-300)
    }
    fn best_with_damper(&self, pd: f64) -> (f64, f64, f64, f64, f64) {
        let mut best = (f64::MAX, 0.0, 0.0, 0.0, 0.0);
        let (lo, hi, step, dampers): (f64, f64, f64, &[f64]) = match self.kind {
            Kind::Release => (-0.1, 0.12, 0.002, &[0.003, 0.012]),
            Kind::Onset { .. } => (-0.012, 0.006, 0.001, &[1.0]),
        };
        for &td in dampers {
            let mut t0 = self.at + lo;
            while t0 <= self.at + hi {
                let (c, x, y) = self.solve(t0, pd, td);
                if c < best.0 {
                    best = (c, t0, td, x, y);
                }
                t0 += step;
            }
        }
        best
    }
}

/// Per-band T30 and EDT of an impulse response (Schroeder integration of
/// each octave band, no noise): (centre Hz, T30 s, EDT s).
pub fn impulse_decays(left: &[f64], right: &[f64], rate: f64) -> Vec<(f64, f64, f64)> {
    // Silence first, so the zero-phase filters keep the direct sound whole.
    let pad = (0.1 * rate) as usize;
    let padded = |x: &[f64]| -> Vec<f64> {
        let mut v = vec![0.0; pad];
        v.extend_from_slice(x);
        v
    };
    let (left, right) = (&padded(left)[..], &padded(right)[..]);
    let weights: Vec<Box<dyn Fn(f64) -> f64>> = (0..OCTAVES.len())
        .map(|b| {
            Box::new(move |f: f64| octave_weight(f, b, false).sqrt()) as Box<dyn Fn(f64) -> f64>
        })
        .collect();
    let refs: Vec<&dyn Fn(f64) -> f64> = weights.iter().map(|w| w.as_ref()).collect();
    let mut out = vec![(0.0, f64::NAN, f64::NAN); OCTAVES.len()];
    filter_bands(left, right, rate, &refs, |b, l, r| {
        let e: Vec<f64> = l
            .iter()
            .zip(r)
            .map(|(x, y)| 0.5 * (x * x + y * y))
            .collect();
        let mut c = vec![0.0; e.len() + 1];
        for i in (0..e.len()).rev() {
            c[i] = c[i + 1] + e[i];
        }
        let fit = |top: f64, bottom: f64| {
            let (mut xs, mut ys) = (Vec::new(), Vec::new());
            for (i, v) in c.iter().enumerate().take(e.len()) {
                let d = db(v / c[0]);
                if d <= bottom {
                    break;
                }
                if d <= top && i % 16 == 0 {
                    xs.push(i as f64 / rate);
                    ys.push(d);
                }
            }
            -60.0 / line_fit(&xs, &ys).0
        };
        out[b] = (OCTAVES[b], fit(-5.0, -35.0), fit(0.0, -10.0));
    });
    out
}

/// A room response with the unit direct sound it is scaled against put
/// back at its start: the full impulse response a room measurement reads.
pub fn with_direct(left: &[f64], right: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let add = |x: &[f64]| {
        let mut y = x.to_vec();
        if let Some(v) = y.first_mut() {
            *v += 1.0;
        }
        y
    };
    (add(left), add(right))
}

/// What [`synthesize`] needs: per-band RT60 (seconds) and reverb level
/// relative to the direct sound (DRR dB), predelay, stereo correlation.
#[derive(Clone, Debug)]
pub struct IrSpec {
    pub rt60: [f64; 7],
    pub drr_db: [f64; 7],
    pub predelay: f64,
    /// None for a mono IR; Some(c) for stereo tails with correlation c.
    pub stereo_correlation: Option<f64>,
    pub seed: u64,
}
impl IrSpec {
    /// The direct-to-reverb ratio over 1.4-11.3 kHz (the mean of the 2, 4
    /// and 8 kHz bands), as the analysis measures it.
    pub fn drr(&self) -> f64 {
        self.drr_db[4..=6].iter().sum::<f64>() / 3.0
    }
}

/// Fill gaps in per-band values by log-frequency interpolation from the
/// nearest measured bands (constant beyond the ends). `None` when no band
/// has a value.
pub fn fill_bands(values: &[Option<f64>; 7]) -> Option<[f64; 7]> {
    let known: Vec<(usize, f64)> = values
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i, v)))
        .collect();
    if known.is_empty() {
        return None;
    }
    let mut out = [0.0; 7];
    for (i, o) in out.iter_mut().enumerate() {
        let below = known.iter().rev().find(|(j, _)| *j <= i);
        let above = known.iter().find(|(j, _)| *j >= i);
        *o = match (below, above) {
            (Some(&(j, a)), Some(&(k, b))) if k != j => {
                a + (b - a) * (i - j) as f64 / (k - j) as f64
            }
            (Some(&(_, a)), _) => a,
            (_, Some(&(_, b))) => b,
            _ => unreachable!(),
        };
    }
    Some(out)
}

/// Synthesize the room's impulse response: a band-shaped exponentially
/// decaying noise tail from the predelay (each band at its RT60, its energy
/// set by its DRR against a unit direct impulse that is *not* included),
/// and a few early reflections from the predelay on (density growing with
/// t^2). The direct sound is the dry signal's: a chain mixes this response
/// under its dry path (at the DRR's equal-power mix), so nothing doubles
/// the direct sound when the mix moves. Stereo tails are decorrelated to
/// the requested correlation. Returns (left, right), the same for mono.
pub fn synthesize(spec: &IrSpec, rate: f64) -> (Vec<f64>, Vec<f64>) {
    let longest = spec.rt60.iter().copied().fold(0.0, f64::max);
    let len = ((longest * 1.3 + spec.predelay).clamp(0.3, 8.0) * rate) as usize;
    let size = len.next_power_of_two();
    let fft = Fft::new(size);
    let mut rng = Rng::new(spec.seed);
    let noise = |rng: &mut Rng| -> Vec<f64> { (0..size).map(|_| rng.gaussian()).collect() };
    let shape = |x: Vec<f64>| -> Vec<f64> {
        // Per band: filter, decay, and set the band's energy.
        let mut re = x;
        let mut im = vec![0.0; size];
        fft.forward(&mut re, &mut im);
        let mut out = vec![0.0; len];
        for b in 0..OCTAVES.len() {
            let (mut r2, mut i2) = (re.clone(), im.clone());
            for k in 0..size {
                let kk = if k <= size / 2 { k } else { size - k };
                let g = octave_weight(kk as f64 * rate / size as f64, b, true).sqrt();
                r2[k] *= g;
                i2[k] *= g;
            }
            fft.inverse(&mut r2, &mut i2);
            let rate_b = 6.907755278982137 / spec.rt60[b].max(0.05);
            let mut band: Vec<f64> = (0..len)
                .map(|i| {
                    let t = i as f64 / rate - spec.predelay;
                    if t < 0.0 {
                        0.0
                    } else {
                        let ramp = (t / 0.002).min(1.0);
                        r2[i] * (-rate_b * t).exp() * ramp
                    }
                })
                .collect();
            // Direct energy in this band (unit impulse, flat spectrum).
            let direct: f64 = (0..=size / 2)
                .map(|k| octave_weight(k as f64 * rate / size as f64, b, true))
                .sum::<f64>()
                * 2.0
                / size as f64;
            let target = direct * 10f64.powf(-spec.drr_db[b] / 10.0);
            let energy: f64 = band.iter().map(|v| v * v).sum();
            let g = (target / energy.max(1e-300)).sqrt();
            for (o, v) in out.iter_mut().zip(band.iter_mut()) {
                *o += *v * g;
            }
        }
        out
    };
    let left_tail = shape(noise(&mut rng));
    let right_tail = match spec.stereo_correlation {
        Some(c) => {
            let other = shape(noise(&mut rng));
            let c = c.clamp(-1.0, 1.0);
            left_tail
                .iter()
                .zip(&other)
                .map(|(a, b)| c * a + (1.0 - c * c).sqrt() * b)
                .collect()
        }
        None => left_tail.clone(),
    };
    let mid = spec.rt60[3].max(0.05);
    let tail_rms = |x: &[f64], t: f64| {
        let i = (t * rate) as usize;
        let w = (0.005 * rate) as usize;
        let s = &x[i.min(len - 1)..(i + w).min(len)];
        (s.iter().map(|v| v * v).sum::<f64>() / s.len().max(1) as f64).sqrt()
    };
    let early = |x: &mut Vec<f64>, rng: &mut Rng| {
        let count = 12;
        let mut times: Vec<f64> = (0..count).map(|_| rng.uniform().cbrt()).collect();
        times.sort_by(f64::total_cmp);
        for u in times {
            let t = spec.predelay + 0.06 * u;
            let i = (t * rate) as usize;
            if i >= len {
                continue;
            }
            let level =
                tail_rms(x, spec.predelay + 0.01) * 4.0 * (-6.9 * (t - spec.predelay) / mid).exp();
            let sign = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
            x[i] += sign * level;
        }
    };
    let mut l = left_tail;
    let mut r = right_tail;
    early(&mut l, &mut rng);
    if spec.stereo_correlation.is_some() {
        early(&mut r, &mut rng);
    } else {
        r = l.clone();
    }
    (l, r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_transition_fit_recovers_its_own_model() {
        // A steady source from 0.2 s, stopped at 1.2 s, in a room with
        // tau 60 ms, predelay 25 ms and DRR -2 dB (direct 0.613, reverb 1).
        let tau = 0.06;
        let n = 2000;
        let pd = 25;
        let a = (-1.0 / (tau * ENV_RATE)).exp();
        let s: Vec<f64> = (0..n)
            .map(|i| if (200..1200).contains(&i) { 1.0 } else { 0.0 })
            .collect();
        let mut r = vec![0.0; n];
        let mut acc = 0.0;
        for i in 0..n {
            acc = a * acc + (1.0 - a) * if i >= pd { s[i - pd] } else { 0.0 };
            r[i] = acc;
        }
        let d = 10f64.powf(-0.2);
        let e: Vec<f64> = (0..n).map(|i| d * s[i] + r[i] + 1e-9).collect();
        let rel = Transition::release(&e, 1e-9, 1.2, 2.0, tau).unwrap();
        let (_, t0, x, y) = rel.best(0.025);
        assert!((t0 - 1.2).abs() < 0.006, "{t0}");
        assert!((10.0 * (x / y).log10() + 2.0).abs() < 0.3, "{x} {y}");
        let costs: Vec<f64> = [0.0, 0.015, 0.025, 0.035, 0.05]
            .iter()
            .map(|p| rel.best(*p).0)
            .collect();
        assert!(costs[2] < costs[1] && costs[2] < costs[3], "{costs:?}");
        let ev = Event {
            onset: 0.2,
            rise: 0.2,
            peak: 0.2,
            peak_db: 0.0,
            attack: 0.001,
            attacks: vec![0.2],
            strength: 1.0,
        };
        let on = Transition::onset(&e, 1e-9, &ev, 1.2, tau).unwrap();
        let (_, _, x, y) = on.best(0.025);
        assert!((10.0 * (x / y).log10() + 2.0).abs() < 0.3, "onset {x} {y}");
    }
}
