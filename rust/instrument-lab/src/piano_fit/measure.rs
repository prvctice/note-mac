//! What the fit reads from `piano-study analyze` (`analysis.json`), per take
//! and then per key, with the velocity layers combined.
//!
//! Per take: the pitch (partial 1 as measured when it is within 30 dB of
//! the strongest partial, else the fitted series' partial 1), B and whether
//! it is measured, the rise time, every series peak (n, Hz, long-window
//! level) and each of the first 40 partials' life: initial level, early
//! and late decay, two-stage prompt/aftersound/knee, beat.
//!
//! Per key and partial ([`PartialObs`]): the median over layers of each
//! decay reading, the share of layers that read two-stage and beating, and
//! the level as a line in velocity (a level at the reference velocity and
//! dB per unit of velocity) under the key's shared curvature.
use serde_json::Value;

/// Partials tracked with a life by the analysis.
pub const LIVES: usize = 40;

/// How the excitation's extra gain with velocity grows with frequency: in
/// proportion (an exponential roll-off whose corner rises with velocity).
/// Fitted on the four layers of every sampled key, a power of 1 predicts a
/// held-out layer as well as any other (0.5 to 1.5 differ by 0.01 dB).
pub const BRIGHT_POWER: f64 = 1.0;
/// The softest velocity the brightness term is read at (the voice's).
pub const MIN_VELOCITY: f64 = 1.0 / 128.0;

/// The excitation law's gain (dB) at `hz` and velocity `v` against `v_ref`:
/// `slope (v - v_ref) + bright (hz / 1 kHz)^BRIGHT_POWER log2(v / v_ref)`.
///
/// The brightness is the hammer's contact: a harder strike compresses the
/// felt further, where it is stiffer, so the contact is shorter, its
/// spectrum's corner rises as a power of the velocity, and a partial above
/// the corner gains in proportion to log v, the more the higher it is. The
/// broadband term is linear in v: the recorded layers are not
/// proportional to hammer speed, and held-out layers say so (in log v
/// the softest and loudest layers are predicted 1.5-2 dB worse).
pub fn excitation_db(slope: f64, bright: f64, hz: f64, v: f64, v_ref: f64) -> f64 {
    slope * (v - v_ref)
        + bright * (hz / 1000.0).powf(BRIGHT_POWER) * (v.max(MIN_VELOCITY) / v_ref).log2()
}

/// Fit a key's excitation law on (n, Hz, velocity, dB) points: each
/// partial its own level at the reference velocity, and one broadband slope
/// and one brightness for the key (least squares, partial by partial
/// demeaned). The hammer prior: a harder strike is never darker
/// (brightness >= 0) nor quieter (slope >= 0).
pub fn fit_excitation(pts: &[(usize, f64, f64, f64)], v_ref: f64) -> Option<(f64, f64)> {
    let mut by: std::collections::BTreeMap<usize, Vec<(f64, f64, f64)>> = Default::default();
    for &(n, hz, v, d) in pts {
        let u = (v.max(MIN_VELOCITY) / v_ref).log2();
        by.entry(n)
            .or_default()
            .push((v - v_ref, u * (hz / 1000.0).powf(BRIGHT_POWER), d));
    }
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for v in by.values().filter(|v| v.len() >= 2) {
        let m = v.len() as f64;
        let (mu, mf, md) = (
            v.iter().map(|p| p.0).sum::<f64>() / m,
            v.iter().map(|p| p.1).sum::<f64>() / m,
            v.iter().map(|p| p.2).sum::<f64>() / m,
        );
        for p in v {
            let (x1, x2, y) = (p.0 - mu, p.1 - mf, p.2 - md);
            a11 += x1 * x1;
            a12 += x1 * x2;
            a22 += x2 * x2;
            b1 += x1 * y;
            b2 += x2 * y;
        }
    }
    if a11 <= 0.0 {
        return None;
    }
    let det = a11 * a22 - a12 * a12;
    let (mut g, mut a) = if det > 1e-9 * a11 * a22.max(1e-12) {
        ((a22 * b1 - a12 * b2) / det, (a11 * b2 - a12 * b1) / det)
    } else {
        (b1 / a11, 0.0)
    };
    if a < 0.0 {
        a = 0.0;
        g = b1 / a11;
    }
    if g < 0.0 {
        g = 0.0;
        a = if a22 > 0.0 { (b2 / a22).max(0.0) } else { 0.0 };
    }
    Some((g, a))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Life {
    pub n: usize,
    pub hz: f64,
    pub initial_db: f64,
    pub early: Option<f64>,
    pub late: Option<f64>,
    /// The late decay read above the take's own floor (absent in
    /// earlier analyses).
    pub late_floor: Option<f64>,
    pub slope: Option<f64>,
    /// (prompt dB/s, after dB/s, knee s, knee drop dB)
    pub two_stage: Option<(f64, f64, f64, f64)>,
    /// (Hz, depth dB)
    pub beat: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TakeData {
    pub name: String,
    pub midi: u8,
    pub layer: u8,
    pub velocity: f64,
    pub f0: f64,
    pub b: f64,
    pub b_measured: bool,
    pub pitch_hz: f64,
    pub rise_ms: f64,
    /// (n, Hz, dB) from the long spectrum.
    pub peaks: Vec<(usize, f64, f64)>,
    pub lives: Vec<Life>,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

impl TakeData {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let name = v["name"].as_str().ok_or("take without a name")?.to_owned();
        let midi = num(&v["midi"]).ok_or("take without midi")? as u8;
        let layer = v["layer"].as_u64().ok_or("take without layer")? as u8;
        let s = &v["series"];
        let f0 = num(&s["f0_hz"]).ok_or("no f0")?;
        let b = num(&s["b"]).unwrap_or(0.0);
        let peaks: Vec<(usize, f64, f64)> = s["peaks"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| Some((p[0].as_u64()? as usize, num(&p[1])?, num(&p[2])?)))
                    .collect()
            })
            .unwrap_or_default();
        let top = peaks.iter().map(|p| p.2).fold(f64::NEG_INFINITY, f64::max);
        let pitch_hz = peaks
            .iter()
            .find(|p| p.0 == 1 && p.2 >= top - 30.0)
            .map_or(f0 * (1.0 + b).sqrt(), |p| p.1);
        let lives = v["partials"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        Some(Life {
                            n: p["n"].as_u64()? as usize,
                            hz: num(&p["hz"])?,
                            initial_db: num(&p["initial_db"]).unwrap_or(-200.0),
                            early: num(&p["early_db_s"]),
                            late: num(&p["late_db_s"]),
                            late_floor: num(&p["late_above_floor_db_s"]),
                            slope: num(&p["slope_db_s"]),
                            two_stage: p["two_stage"].as_object().and_then(|t| {
                                Some((
                                    num(t.get("prompt_db_s")?)?,
                                    num(t.get("after_db_s")?)?,
                                    num(t.get("knee_s")?)?,
                                    num(t.get("knee_drop_db")?)?,
                                ))
                            }),
                            beat: p["beat"]
                                .as_object()
                                .and_then(|b| Some((num(b.get("hz")?)?, num(b.get("depth_db")?)?))),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            name,
            midi,
            layer,
            velocity: f64::from(layer) / 16.0,
            f0,
            b,
            b_measured: s["b_measured"].as_bool().unwrap_or(false),
            pitch_hz,
            rise_ms: num(&v["level"]["rise_ms"]).unwrap_or(f64::NAN),
            peaks,
            lives,
        })
    }
}

/// Read `analysis.json`.
pub fn read_analysis(path: &std::path::Path) -> Result<Vec<TakeData>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    v.as_array()
        .ok_or("analysis.json is not a list of takes")?
        .iter()
        .map(TakeData::from_json)
        .collect()
}

/// One partial of one key, layers combined.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartialObs {
    pub n: usize,
    /// Median measured frequency over the layers that found it.
    pub hz: Option<f64>,
    /// Level at the reference velocity (dB) and dB per unit velocity (a
    /// line through the layers: the plain reading, kept for reports).
    pub level: Option<(f64, f64)>,
    /// Level at the reference velocity under the key's excitation law.
    pub lref: Option<f64>,
    /// Layers with a valid level.
    pub level_layers: usize,
    /// Below the key's strongest partial at the loudest layer, dB.
    pub below_top_db: f64,
    /// log2 T60, early (first second) and late (from 2 s).
    pub early: Option<f64>,
    pub late: Option<f64>,
    /// Share of layers with a decay reading that are two-stage / beat.
    pub two_stage: Option<f64>,
    pub beat: Option<f64>,
    /// Two-stage medians: log2 prompt T60, log2 after T60, knee s.
    pub prompt: Option<f64>,
    pub after: Option<f64>,
    pub knee: Option<f64>,
    /// Beat medians: log2 Hz, depth dB.
    pub beat_hz: Option<f64>,
    pub beat_depth: Option<f64>,
    /// log2 T60 of the fitted unison's strongest mode, at the reference
    /// velocity (set by the fit from the mode fits).
    pub dominant: Option<f64>,
}

/// One key, layers combined.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyObs {
    pub midi: u8,
    /// Pitch, cents against equal temperament.
    pub cents: f64,
    pub b: Option<f64>,
    pub rise_ms: f64,
    /// Highest partial found at the loudest layer.
    pub partials_found: usize,
    pub curvature_db: f64,
    /// The excitation law: dB per octave of velocity, broadband and per kHz.
    pub excitation: Option<(f64, f64)>,
    /// log2 T60 per unit velocity, pooled over partials 1-12 (early and
    /// late lines, each against its partial's median over the layers).
    pub decay_velocity: Option<f64>,
    pub partials: Vec<PartialObs>,
    pub layers: Vec<u8>,
    /// Every valid partial level: (n, Hz, layer, dB at the onset).
    pub points: Vec<(usize, f64, u8, f64)>,
}

fn med(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| crate::piano_study::median(v))
}

fn log2_t60(slope: f64) -> Option<f64> {
    // A line that falls slower than 500 s is a partial sitting on the
    // noise, not a decay: no reading.
    (slope < -0.12).then(|| (-60.0 / slope).max(0.01).log2())
}

/// A partial level is real when it stands within 70 dB of the take's
/// strongest and over -105 dBFS (under that it is the noise or the knock).
fn valid_level(db: f64, top: f64) -> bool {
    db > -105.0 && db >= top - 70.0
}

/// The initial level a partial seen only in the long spectrum (30 ms on,
/// 2^16 samples Hann) had at the onset, given its decay (dB/s).
pub fn long_window_to_initial(peak_db: f64, slope_db_s: f64, rate: f64) -> f64 {
    let n = 65536usize;
    let (mut num, mut den) = (0.0, 0.0);
    for i in (0..n).step_by(64) {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 0.5) / n as f64).cos();
        let t = 0.03 + i as f64 / rate;
        num += w * 10f64.powf(slope_db_s * t / 20.0);
        den += w;
    }
    peak_db - 20.0 * (num / den).log10()
}

/// Combine a key's takes. `reference_velocity` anchors the level line;
/// `decay_for_level(n)` is the decay (dB/s) used to bring a long-window
/// peak back to the onset for partials beyond [`LIVES`].
pub fn key_obs(
    takes: &[&TakeData],
    reference_velocity: f64,
    decay_for_level: &dyn Fn(usize) -> f64,
) -> KeyObs {
    let midi = takes[0].midi;
    let nominal = crate::piano_study::nominal_hz(f64::from(midi));
    let cents: Vec<f64> = takes
        .iter()
        .map(|t| 1200.0 * (t.pitch_hz / nominal).log2())
        .collect();
    let bs: Vec<f64> = takes
        .iter()
        .filter(|t| t.b_measured && t.b > 0.0)
        .map(|t| t.b)
        .collect();
    let rises: Vec<f64> = takes
        .iter()
        .map(|t| t.rise_ms)
        .filter(|r| r.is_finite())
        .collect();
    let loudest = takes.iter().max_by_key(|t| t.layer).unwrap();
    let max_n = takes
        .iter()
        .flat_map(|t| t.peaks.iter().map(|p| p.0))
        .max()
        .unwrap_or(1)
        .max(
            loudest
                .lives
                .iter()
                .filter(|l| l.initial_db > -105.0)
                .map(|l| l.n)
                .max()
                .unwrap_or(1)
                .min(LIVES),
        );
    // Per take, per n: level (dB at onset), if valid.
    let level_of = |t: &TakeData, n: usize| -> Option<f64> {
        let top_life = t
            .lives
            .iter()
            .map(|l| l.initial_db)
            .fold(f64::NEG_INFINITY, f64::max);
        if n <= LIVES {
            let l = t.lives.iter().find(|l| l.n == n)?;
            // A life whose partial the series did not find, and that the
            // series searched, is the noise between partials.
            let found = t.peaks.iter().any(|p| p.0 == n);
            (valid_level(l.initial_db, top_life) && (found || n <= 3)).then_some(l.initial_db)
        } else {
            let p = t.peaks.iter().find(|p| p.0 == n)?;
            let init = long_window_to_initial(p.2, decay_for_level(n), 48000.0);
            valid_level(init, top_life).then_some(init)
        }
    };
    // The key's velocity curvature: median over partials measured at every
    // layer of the quadratic coefficient in (v - v_ref).
    let mut curvatures = Vec::new();
    for n in 1..=max_n.min(LIVES) {
        let pts: Vec<(f64, f64)> = takes
            .iter()
            .filter_map(|t| level_of(t, n).map(|d| (t.velocity - reference_velocity, d)))
            .collect();
        if pts.len() >= 4 {
            if let Some(c) = quad_fit(&pts) {
                curvatures.push(c[2]);
            }
        }
    }
    let curvature_db = med(&curvatures).unwrap_or(0.0);
    // The excitation law over every partial and layer.
    let hz_of = |n: usize| -> Option<f64> {
        let hzs: Vec<f64> = takes
            .iter()
            .filter_map(|t| t.peaks.iter().find(|p| p.0 == n).map(|p| p.1))
            .collect();
        med(&hzs).or_else(|| loudest.lives.iter().find(|l| l.n == n).map(|l| l.hz))
    };
    let mut ex_pts = Vec::new();
    let mut points = Vec::new();
    for n in 1..=max_n {
        let Some(hz) = hz_of(n) else { continue };
        for t in takes {
            if let Some(d) = level_of(t, n) {
                ex_pts.push((n, hz, t.velocity, d));
                points.push((n, hz, t.layer, d));
            }
        }
    }
    let excitation = fit_excitation(&ex_pts, reference_velocity);
    let top_loud = loudest
        .lives
        .iter()
        .map(|l| l.initial_db)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut partials = Vec::new();
    for n in 1..=max_n {
        let mut o = PartialObs {
            n,
            ..Default::default()
        };
        let hzs: Vec<f64> = takes
            .iter()
            .filter_map(|t| t.peaks.iter().find(|p| p.0 == n).map(|p| p.1))
            .collect();
        o.hz = med(&hzs);
        let pts: Vec<(f64, f64)> = takes
            .iter()
            .filter_map(|t| {
                level_of(t, n).map(|d| {
                    let dv = t.velocity - reference_velocity;
                    (dv, d - curvature_db * dv * dv)
                })
            })
            .collect();
        o.level_layers = pts.len();
        if pts.len() >= 2 {
            let (a, s) = line(&pts);
            o.level = Some((a, s));
        } else if pts.len() == 1 {
            o.level = Some((pts[0].1, f64::NAN));
        }
        if let (Some((g, a)), Some(hz)) = (excitation, hz_of(n)) {
            let v: Vec<f64> = ex_pts
                .iter()
                .filter(|p| p.0 == n)
                .map(|p| p.3 - excitation_db(g, a, hz, p.2, reference_velocity))
                .collect();
            if !v.is_empty() {
                o.lref = Some(v.iter().sum::<f64>() / v.len() as f64);
            }
        }
        o.below_top_db = loudest
            .lives
            .iter()
            .find(|l| l.n == n)
            .map_or(f64::NAN, |l| top_loud - l.initial_db);
        if n <= LIVES {
            let lives: Vec<&Life> = takes
                .iter()
                .filter(|t| level_of(t, n).is_some())
                .filter_map(|t| t.lives.iter().find(|l| l.n == n))
                .filter(|l| l.slope.is_some())
                .collect();
            if !lives.is_empty() {
                let early: Vec<f64> = lives
                    .iter()
                    .filter_map(|l| l.early.and_then(log2_t60))
                    .collect();
                let late: Vec<f64> = lives
                    .iter()
                    .filter_map(|l| l.late.and_then(log2_t60))
                    .collect();
                o.early = med(&early);
                o.late = med(&late);
                let k = lives.len() as f64;
                let two: Vec<&(f64, f64, f64, f64)> =
                    lives.iter().filter_map(|l| l.two_stage.as_ref()).collect();
                let beats: Vec<&(f64, f64)> =
                    lives.iter().filter_map(|l| l.beat.as_ref()).collect();
                o.two_stage = Some(two.len() as f64 / k);
                o.beat = Some(beats.len() as f64 / k);
                o.prompt = med(&two.iter().filter_map(|t| log2_t60(t.0)).collect::<Vec<_>>());
                o.after = med(&two.iter().filter_map(|t| log2_t60(t.1)).collect::<Vec<_>>());
                o.knee = med(&two.iter().map(|t| t.2).collect::<Vec<_>>());
                o.beat_hz = med(&beats.iter().map(|b| b.0.log2()).collect::<Vec<_>>());
                o.beat_depth = med(&beats.iter().map(|b| b.1).collect::<Vec<_>>());
            }
        }
        partials.push(o);
    }
    let mut dv_pts = Vec::new();
    for n in 1..=12usize.min(max_n) {
        for which in 0..2 {
            let vals: Vec<(f64, f64)> = takes
                .iter()
                .filter(|t| level_of(t, n).is_some())
                .filter_map(|t| {
                    let l = t.lives.iter().find(|l| l.n == n)?;
                    let below = top_loud - l.initial_db;
                    if below > 50.0 {
                        return None;
                    }
                    let s = if which == 0 { l.early } else { l.late }?;
                    log2_t60(s).map(|y| (t.velocity - reference_velocity, y))
                })
                .collect();
            if vals.len() >= 3 {
                let m = crate::piano_study::median(&vals.iter().map(|v| v.1).collect::<Vec<_>>());
                dv_pts.extend(vals.iter().map(|&(x, y)| (x, y - m)));
            }
        }
    }
    let decay_velocity = (dv_pts.len() >= 6).then(|| line(&dv_pts).1);
    let mut layers: Vec<u8> = takes.iter().map(|t| t.layer).collect();
    layers.sort_unstable();
    KeyObs {
        midi,
        cents: med(&cents).unwrap_or(0.0),
        b: med(&bs),
        rise_ms: med(&rises).unwrap_or(f64::NAN),
        partials_found: loudest.peaks.iter().map(|p| p.0).max().unwrap_or(1),
        curvature_db,
        excitation,
        decay_velocity,
        partials,
        layers,
        points,
    }
}

/// Least squares line through (x, y): (intercept at 0, slope).
pub fn line(pts: &[(f64, f64)]) -> (f64, f64) {
    let m = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / m;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / m;
    let (mut sxx, mut sxy) = (0.0, 0.0);
    for p in pts {
        sxx += (p.0 - mx) * (p.0 - mx);
        sxy += (p.0 - mx) * (p.1 - my);
    }
    let s = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    (my - s * mx, s)
}

fn quad_fit(pts: &[(f64, f64)]) -> Option<[f64; 3]> {
    let mut a = vec![0.0; 9];
    let mut b = vec![0.0; 3];
    for &(x, y) in pts {
        let v = [1.0, x, x * x];
        for i in 0..3 {
            b[i] += v[i] * y;
            for j in 0..3 {
                a[i * 3 + j] += v[i] * v[j];
            }
        }
    }
    let x = super::law::cholesky_solve(&a, &b, 3)?;
    Some([x[0], x[1], x[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_excitation_law_comes_back() {
        // Levels per partial plus 14 dB per unit velocity and 3 dB per
        // octave of velocity per kHz.
        let mut pts = Vec::new();
        for n in 1..=12usize {
            let hz = 200.0 * n as f64;
            for v in [3.0, 7.0, 11.0, 15.0] {
                let v = v / 16.0;
                pts.push((
                    n,
                    hz,
                    v,
                    -10.0 - 2.0 * n as f64 + excitation_db(14.0, 3.0, hz, v, 0.5625),
                ));
            }
        }
        let (g, a) = fit_excitation(&pts, 0.5625).unwrap();
        assert!((g - 14.0).abs() < 1e-9 && (a - 3.0).abs() < 1e-9, "{g} {a}");
    }
}
