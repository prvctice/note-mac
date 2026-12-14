//! The spaced pair's image (M4): what each microphone hears of a key.
//!
//! **What the recordings say.** Salamander's two microphones are a spaced
//! pair over the board. Each string partial reaches them through the
//! board's and the room's response at its own frequency, from where its
//! string drives the bridge:
//!
//! - **Below about 150 Hz** the response is smooth: the low partials are
//!   nearly in phase between the mics and 4-8 dB louder on the left, key
//!   after key (partials of different keys within 1-10 % of each other's
//!   frequency agree to a correlation of 0.8-0.99 in phase and level).
//! - **Above about 200 Hz** it is a different draw at every partial and
//!   every key: neighbours' partials 0.2 % apart in frequency agree no
//!   better than chance, the level difference spreads 7 dB either side,
//!   and the phase difference is uniform. That is a room's response
//!   between two points, not a property of the key.
//! - **One key's image is stable.** Its four layers agree to 0.3 dB and
//!   0.03 in correlation: the image is the key's (where its string sits,
//!   how the room answers there), not the strike's.
//! - **The knock** (the board itself, a broad source) has a smooth image:
//!   its left-minus-right level is +3 dB in the bass and within 2 dB of
//!   centre above, and it reaches one mic up to 2 ms before the other.
//!
//! **The model.** Per partial (and body-ring mode), each channel's gain
//! and the right channel's phase against the left's ([`Pan`]); the voice
//! runs one resonator per mode and reads it twice. Per knock mode and
//! band, each channel's gain; the noise bands partly their own noise per
//! channel; the later channel's knock delayed. A short body filter and
//! delay per channel (DESIGN, item 4) was the alternative: it cannot hold
//! a response that is a fresh draw every few hertz without being as long
//! as the room's, which is the resonators' cost again, so the per-mode
//! gains and phases are the cheaper exact form of the same thing.
//!
//! **Measured.** Per take and partial, from the mode fits' per-channel
//! complex amplitudes (the modes of a partial weighted by their power
//! and length): the left channel's share of the power `s`, and the
//! normalised cross product `2 R L* / (|L|^2 + |R|^2)`, whose real part
//! `x` is the partial's own inter-channel correlation and whose imaginary
//! part `y` says which side leads. Per key, the mean over its layers.
//!
//! **Laws** (fitted keys only, P-spline surfaces in key and log2
//! frequency): `s`, `x` and `y`. They are the expected image at a key and
//! frequency: where the image is a draw, its mean. A law key's partial
//! takes the law's share, a phase whose cosine gives the law's correlation,
//! and the side the law's `y` says, or a seeded one where it says none.
//!
//! **Character.** A fitted key plays its own measured image. With
//! character on, a law key plays its donor's measured image partial by
//! partial (the donor [`super::fit::donor`] lends it its unisons): a real
//! key's image is a draw, and a borrowed draw is a real one. With it off,
//! the law's expected image: the best predictor of a key never heard.
//!
//! **The knock.** Per take, its octave bands per channel and its lag over
//! +-3 ms (the analysis' knock readings). Laws: the left-minus-right level
//! as a surface in key and band; the lag as two laws, one per bridge (the
//! bass bridge to B1, the treble bridge from C2), each the path
//! difference of a point moving along a line past two microphones,
//! `c + a u / sqrt(1 + u^2)` with `u = (k - k0) / w` (the bass bridge is
//! too short for four parameters and is a line); the correlation at the
//! lag as a law in key, which sets the share of each band's noise the
//! channels hold in common (by synthesis of the knock alone).
use super::fit::{dither, donor, representative, FitResult, Role, KEY_RANGE};
use super::law::{levenberg, Obs, Surface};
use super::modes::{PartialFit, TakeModes, C};
use note_dsp::resonator_piano::{
    BandPan, Image, Key, Pan, PartialPan, Tables, Voice, MODES_PER_PARTIAL,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The partial laws' second axis: log2(Hz / 25).
pub const X_RANGE: (f64, f64) = (0.0, 9.7);
/// The knock's octave bands, 31.5 Hz-16 kHz (the analysis' knock bands).
pub const KNOCK_BANDS: usize = 10;
pub const KNOCK_X_RANGE: (f64, f64) = (0.0, 9.0);
/// The last key on the bass bridge (B1); C2 starts the treble bridge.
pub const BASS_BRIDGE_TOP: u8 = 35;
/// Whether the calibration also turns the right channel's phase (M4 tried
/// it; see `docs/piano/M4.md`).
const PHASE_TO_FIRST_SECOND: bool = false;
/// The window a fitted partial's image is calibrated over (the balance's).
pub const IMAGE_SECONDS: f64 = 1.0;
/// A channel's share of a partial's power, at most this far from 0 or 1.
const SHARE_MIN: f64 = 1e-3;

fn x_of(hz: f64) -> f64 {
    (hz.max(1.0) / 25.0).log2()
}

/// A partial's image: the left channel's power share, and the normalised
/// cross product `2 R L* / (|L|^2 + |R|^2)` (real: correlation;
/// imaginary: positive when the right leads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartialImage {
    pub share: f64,
    pub cross: C,
}

impl PartialImage {
    /// The image of one take's partial fit (None when it has no power).
    pub fn of_fit(f: &PartialFit) -> Option<Self> {
        let (mut pl, mut pr, mut x) = (0.0, 0.0, C::new(0.0, 0.0));
        for m in f.modes.iter().filter(|m| !m.is_floor()) {
            let w = m.t60().min(10.0);
            pl += m.amp[0].norm_sqr() * w;
            pr += m.amp[1].norm_sqr() * w;
            x += m.amp[1] * m.amp[0].conj() * w;
        }
        let total = pl + pr;
        (total > 0.0 && total.is_finite()).then(|| Self {
            share: pl / total,
            cross: x * (2.0 / total),
        })
    }

    /// The pan that plays this image exactly (its own phase).
    pub fn pan(&self) -> Pan {
        let s = self.share.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
        Pan {
            left_db: (10.0 * (2.0 * s).log10()) as f32,
            left_phase: 0.0,
            right_db: (10.0 * (2.0 * (1.0 - s)).log10()) as f32,
            right_phase: self.cross.arg() as f32,
        }
    }

    /// The pan that plays this expected image: the share, a phase whose
    /// cosine gives the correlation `Re cross`, on the side `Im cross`
    /// says (or `coin`'s side where it says almost nothing).
    pub fn expected_pan(&self, coin: f64) -> Pan {
        let s = self.share.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
        let full = 2.0 * (s * (1.0 - s)).sqrt();
        let c = (self.cross.re / full).clamp(-1.0, 1.0);
        let side = if self.cross.im.abs() >= 0.1 * full {
            self.cross.im.signum()
        } else if coin < 0.5 {
            1.0
        } else {
            -1.0
        };
        Pan {
            left_db: (10.0 * (2.0 * s).log10()) as f32,
            left_phase: 0.0,
            right_db: (10.0 * (2.0 * (1.0 - s)).log10()) as f32,
            right_phase: (side * c.acos()) as f32,
        }
    }
}

/// Each mode's pan, exactly as fitted: the modes the voice plays for a
/// fitted partial ([`super::fit::Structure::from_fit`]: the representative
/// layer's fit, floor modes out, in order) start at their mono amplitude
/// `m`; channel `c` of mode `k` is `C_k`, so its gain is `|C_k| / |m_k|`
/// and its phase `arg C_k - arg m_k`. None when the fit has no mode or
/// more than the voice holds.
pub fn mode_pans(fit: &PartialFit) -> Option<Vec<Pan>> {
    let mut f = fit.clone();
    f.modes.retain(|m| !m.is_floor());
    if f.modes.is_empty() || f.modes.len() > note_dsp::resonator_piano::MODES_PER_PARTIAL {
        return None;
    }
    let mono = f.mono();
    f.modes
        .iter()
        .zip(&mono)
        .map(|(m, a)| {
            let n = a.norm();
            if !(n > 0.0 && n.is_finite()) {
                return None;
            }
            let side = |c: C| {
                let g = (c.norm() / n).max(1e-3);
                let mut ph = c.arg() - a.arg();
                while ph > std::f64::consts::PI {
                    ph -= std::f64::consts::TAU;
                }
                while ph < -std::f64::consts::PI {
                    ph += std::f64::consts::TAU;
                }
                ((20.0 * g.log10()).clamp(-60.0, 12.0) as f32, ph as f32)
            };
            let (left_db, left_phase) = side(m.amp[0]);
            let (right_db, right_phase) = side(m.amp[1]);
            Some(Pan {
                left_db,
                left_phase,
                right_db,
                right_phase,
            })
        })
        .collect()
}

/// The first second's image of a sum of damped modes `(pole s, left
/// amplitude, right amplitude)` (analytic signals): each channel's energy
/// and the cross `int L R*`, in closed form (the pairs' interference in).
pub fn first_second(modes: &[(C, C, C)]) -> (f64, f64, C) {
    let t = IMAGE_SECONDS;
    let (mut el, mut er, mut x) = (0.0, 0.0, C::new(0.0, 0.0));
    for &(sm, lm, rm) in modes {
        for &(sn, ln, rn) in modes {
            let q = sm + sn.conj();
            let w = if q.norm() < 1e-12 {
                C::new(t, 0.0)
            } else {
                ((q * t).exp() - 1.0) / q
            };
            el += (lm * ln.conj() * w).re;
            er += (rm * rn.conj() * w).re;
            x += lm * rn.conj() * w;
        }
    }
    (el, er, x)
}

/// A partial's measured first-second image, the mean of its layers:
/// the left share of the energy and the cross's phase (`arg int L R*`).
fn measured_first_second(modes: &[TakeModes], key: u8, n: usize) -> Option<(f64, f64)> {
    let (mut share, mut unit, mut count) = (0.0, C::new(0.0, 0.0), 0.0);
    for t in modes.iter().filter(|t| t.midi == key) {
        let Some((_, f)) = t.partials.iter().find(|p| p.0 == n) else {
            continue;
        };
        let ms: Vec<(C, C, C)> = f
            .modes
            .iter()
            .filter(|m| !m.is_floor())
            .map(|m| (m.s, m.amp[0], m.amp[1]))
            .collect();
        let (el, er, x) = first_second(&ms);
        if el + er > 0.0 && x.norm() > 0.0 {
            share += el / (el + er);
            unit += x / x.norm();
            count += 1.0;
        }
    }
    (count > 0.0 && unit.norm() > 0.0).then(|| (share / count, unit.arg()))
}

/// Move a partial's pans (each channel by one gain, the right by one
/// phase) so the voice's own modes give the measured first-second share
/// and cross phase.
fn calibrate_first_second(
    pp: &mut PartialPan,
    partial: &note_dsp::resonator_piano::Partial,
    target: (f64, f64),
) {
    let count = usize::from(partial.mode_count);
    let modes = |pp: &PartialPan| -> Vec<(C, C, C)> {
        partial.modes[..count]
            .iter()
            .enumerate()
            .map(|(q, m)| {
                let hz = f64::from(partial.hz) + f64::from(m.detune_hz);
                let s = C::new(
                    -3.0 * std::f64::consts::LN_10 / f64::from(m.t60).max(1e-3),
                    std::f64::consts::TAU * hz,
                );
                let a = C::from_polar(f64::from(m.gain), f64::from(m.phase));
                let p = pp.of(q);
                let c = |db: f32, ph: f32| {
                    C::from_polar(10f64.powf(f64::from(db) / 20.0), f64::from(ph))
                };
                (
                    s,
                    a * c(p.left_db, p.left_phase),
                    a * c(p.right_db, p.right_phase),
                )
            })
            .collect()
    };
    let (el, er, x) = first_second(&modes(pp));
    if !(el > 0.0 && er > 0.0 && x.norm() > 0.0) {
        return;
    }
    let s0 = (el / (el + er)).clamp(SHARE_MIN, 1.0 - SHARE_MIN);
    let s1 = target.0.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
    let dl = (10.0 * (s1 / s0).log10()) as f32;
    let dr = (10.0 * ((1.0 - s1) / (1.0 - s0)).log10()) as f32;
    // x = int L R*: a right phase d turns it by -d. (Turning it to the
    // measured cross read worse on the fitted keys' correlation, 0.164
    // against 0.152: the per-mode phases already hold it; only the
    // share is moved.)
    let mut d = if PHASE_TO_FIRST_SECOND {
        x.arg() - target.1
    } else {
        0.0
    };
    while d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    while d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    let slots = if pp.count <= 1 {
        MODES_PER_PARTIAL
    } else {
        usize::from(pp.count)
    };
    for p in &mut pp.pans[..slots] {
        p.left_db = (p.left_db + dl).clamp(-60.0, 12.0);
        p.right_db = (p.right_db + dr).clamp(-60.0, 12.0);
        let mut ph = f64::from(p.right_phase) + d;
        while ph > std::f64::consts::PI {
            ph -= std::f64::consts::TAU;
        }
        while ph < -std::f64::consts::PI {
            ph += std::f64::consts::TAU;
        }
        p.right_phase = ph as f32;
    }
}

/// One take's knock per channel, from the analysis.
#[derive(Clone, Debug)]
pub struct TakeKnock {
    pub midi: u8,
    pub layer: u8,
    pub left_db: Vec<f64>,
    pub right_db: Vec<f64>,
    pub lag_ms: f64,
    pub lag_correlation: f64,
    /// The ring's image: per octave band free of partials (none within 50
    /// dB of the strongest) over 50 ms-3 s, (band, correlation, left minus
    /// right dB), one per window.
    pub ring: Vec<(usize, f64, f64)>,
}

/// Read every take's knock per channel from `analysis.json`.
pub fn read_knocks(path: &std::path::Path) -> Result<Vec<TakeKnock>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let list = |x: &Value| -> Option<Vec<f64>> {
        x.as_array()?
            .iter()
            .map(|d| Some(d.as_f64().unwrap_or(-200.0)))
            .collect()
    };
    let mut out = Vec::new();
    for t in v.as_array().ok_or("analysis.json is not a list")? {
        let k = &t["knock"];
        let (Some(l), Some(r)) = (list(&k["bands_left_db"]), list(&k["bands_right_db"])) else {
            return Err(
                "analysis.json has no knock per channel (re-run `piano-study analyze`)".into(),
            );
        };
        // The partials the analysis found, to keep the ring's bands clear.
        let peaks: Vec<(f64, f64)> = t["series"]["peaks"]
            .as_array()
            .map(|ps| {
                ps.iter()
                    .filter_map(|p| Some((p[1].as_f64()?, p[2].as_f64()?)))
                    .collect()
            })
            .unwrap_or_default();
        let top = peaks.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        let mut ring = Vec::new();
        if let Some(windows) = t["stereo"]["image"].as_array() {
            for w in windows.iter().skip(1) {
                for b in 0..KNOCK_BANDS {
                    let fc = 31.5 * 2f64.powi(b as i32);
                    let (lo, hi) = (fc / 2f64.sqrt(), fc * 2f64.sqrt());
                    if peaks
                        .iter()
                        .any(|&(hz, db)| db >= top - 50.0 && hz >= lo && hz < hi)
                    {
                        continue;
                    }
                    if let (Some(c), Some(d)) =
                        (w["correlation"][b].as_f64(), w["balance_db"][b].as_f64())
                    {
                        ring.push((b, c, d));
                    }
                }
            }
        }
        out.push(TakeKnock {
            ring,
            midi: t["midi"].as_f64().unwrap_or(0.0) as u8,
            layer: t["layer"].as_u64().unwrap_or(0) as u8,
            left_db: l,
            right_db: r,
            lag_ms: k["lag_wide_ms"].as_f64().unwrap_or(f64::NAN),
            lag_correlation: k["lag_wide_correlation"].as_f64().unwrap_or(f64::NAN),
        });
    }
    Ok(out)
}

/// A key's knock image as measured: per band the left-minus-right level
/// (None where unread), the lag (ms, positive: right later) and the
/// correlation there.
#[derive(Clone, Debug)]
pub struct KeyKnock {
    pub balance: Vec<Option<f64>>,
    pub lag_ms: f64,
    pub correlation: f64,
}

/// The lag law of one bridge: `c + a u / sqrt(1 + u^2)`, `u = (k - k0) / w`
/// (a line `c + a (k - k0)` when `w` is zero).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LagLaw {
    pub c: f64,
    pub a: f64,
    pub k0: f64,
    pub w: f64,
}

impl LagLaw {
    pub fn eval(&self, k: f64) -> f64 {
        if self.w == 0.0 {
            return self.c + self.a * (k - self.k0);
        }
        let u = (k - self.k0) / self.w;
        self.c + self.a * u / (1.0 + u * u).sqrt()
    }
    /// Fit on (key, lag ms, weight), Huber-reweighted.
    fn fit(points: &[(f64, f64, f64)], line: bool) -> Option<Self> {
        if points.len() < 2 {
            return None;
        }
        if line || points.len() < 5 {
            let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for &(k, l, w) in points {
                sw += w;
                sx += w * k;
                sy += w * l;
                sxx += w * k * k;
                sxy += w * k * l;
            }
            let d = sw * sxx - sx * sx;
            let a = if d.abs() > 1e-12 {
                (sw * sxy - sx * sy) / d
            } else {
                0.0
            };
            let k0 = sx / sw;
            return Some(Self {
                c: sy / sw,
                a,
                k0,
                w: 0.0,
            });
        }
        let mut weights: Vec<f64> = points.iter().map(|p| p.2).collect();
        let mut p = vec![0.0, 1.0, 72.0, 8.0];
        // Start from the data's own ends.
        let lo = points.iter().take(3).map(|p| p.1).sum::<f64>() / 3.0;
        let hi = points.iter().rev().take(3).map(|p| p.1).sum::<f64>() / 3.0;
        p[0] = 0.5 * (lo + hi);
        p[1] = 0.5 * (hi - lo);
        for _ in 0..4 {
            let w = weights.clone();
            p = levenberg(p, |q| {
                let law = Self {
                    c: q[0],
                    a: q[1],
                    k0: q[2],
                    w: q[3].abs().max(1.0),
                };
                points
                    .iter()
                    .zip(&w)
                    .map(|(&(k, l, _), w)| w.sqrt() * (law.eval(k) - l))
                    // A weak prior keeps the turn within the keyboard.
                    .chain(std::iter::once(0.05 * (q[2] - 72.0) / 12.0))
                    .collect()
            });
            // Huber: residuals over 0.5 ms count at that size.
            let law = Self {
                c: p[0],
                a: p[1],
                k0: p[2],
                w: p[3].abs().max(1.0),
            };
            for (wt, &(k, l, w0)) in weights.iter_mut().zip(points) {
                let r = (law.eval(k) - l).abs();
                *wt = w0 * if r > 0.5 { 0.5 / r } else { 1.0 };
            }
        }
        Some(Self {
            c: p[0],
            a: p[1],
            k0: p[2],
            w: p[3].abs().max(1.0),
        })
    }
}

/// The image's laws.
pub struct ImageLaws {
    pub share: Surface,
    pub correlation: Surface,
    pub side: Surface,
    pub knock_balance: Surface,
    pub bass_lag: LagLaw,
    pub treble_lag: LagLaw,
    pub knock_correlation: Surface,
    /// The ring's image, a source of its own (the board and case at low
    /// frequency): correlation and left-minus-right level by key and
    /// octave band, read in the bands free of partials.
    pub ring_correlation: Surface,
    pub ring_balance: Surface,
    /// Per third of an octave of `x`, the keys the partial laws were fitted
    /// on there: a law is read within them, never extrapolated in key (a
    /// treble key's ring at 40 Hz reads the bass keys' 40 Hz, where the
    /// wavelength, not the key, sets the image).
    pub support: Vec<(f64, f64)>,
}

impl ImageLaws {
    pub fn partial(&self, key: f64, hz: f64) -> PartialImage {
        let x = x_of(hz).clamp(X_RANGE.0, X_RANGE.1);
        let bin = ((x * 3.0).round() as usize).min(self.support.len().saturating_sub(1));
        let key = match self.support.get(bin) {
            Some(&(lo, hi)) => key.clamp(lo, hi),
            None => key,
        };
        PartialImage {
            share: self.share.eval(key, x).clamp(SHARE_MIN, 1.0 - SHARE_MIN),
            cross: C::new(
                self.correlation.eval(key, x).clamp(-1.0, 1.0),
                self.side.eval(key, x).clamp(-1.0, 1.0),
            ),
        }
    }
    pub fn lag_ms(&self, key: f64) -> f64 {
        if key <= f64::from(BASS_BRIDGE_TOP) + 0.5 {
            self.bass_lag.eval(key)
        } else {
            self.treble_lag.eval(key)
        }
    }
}

/// Everything the image fit produced.
pub struct ImageFit {
    pub laws: ImageLaws,
    /// Fitted keys' measured partial images, by (key, n).
    pub partials: BTreeMap<(u8, usize), (f64, PartialImage)>,
    /// Fitted keys' per-mode pans, by (key, n): the modes the voice plays.
    pub mode_pans: BTreeMap<(u8, usize), Vec<Pan>>,
    /// Fitted keys' measured first-second image per partial: left share
    /// and cross phase.
    pub first_second: BTreeMap<(u8, usize), (f64, f64)>,
    /// Every recorded key's (held-out too, for the report only) partial
    /// images: never read by a law or the bake.
    pub all_partials: BTreeMap<(u8, usize), (f64, PartialImage)>,
    pub knocks: BTreeMap<u8, KeyKnock>,
    /// Fitted keys' own ring image per octave band (correlation, balance),
    /// the median of their layers and windows.
    pub rings: BTreeMap<u8, Vec<Option<(f64, f64)>>>,
    pub report: String,
    pub json: Value,
}

/// Per (key, n): the mean of a key's layers' partial images.
fn key_images(modes: &[TakeModes]) -> BTreeMap<(u8, usize), (f64, PartialImage)> {
    let mut acc: BTreeMap<(u8, usize), Vec<(f64, PartialImage)>> = BTreeMap::new();
    for t in modes {
        for (n, f) in &t.partials {
            if let Some(im) = PartialImage::of_fit(f) {
                acc.entry((t.midi, *n)).or_default().push((f.hz, im));
            }
        }
    }
    acc.into_iter()
        .map(|(k, v)| {
            let m = v.len() as f64;
            let hz = v.iter().map(|x| x.0).sum::<f64>() / m;
            let share = v.iter().map(|x| x.1.share).sum::<f64>() / m;
            let cross = v.iter().map(|x| x.1.cross).sum::<C>() / m;
            (k, (hz, PartialImage { share, cross }))
        })
        .collect()
}

fn key_knocks(knocks: &[TakeKnock]) -> BTreeMap<u8, KeyKnock> {
    let mut by: BTreeMap<u8, Vec<&TakeKnock>> = BTreeMap::new();
    for k in knocks {
        by.entry(k.midi).or_default().push(k);
    }
    by.into_iter()
        .map(|(midi, ts)| {
            let balance = (0..KNOCK_BANDS)
                .map(|b| {
                    let v: Vec<f64> = ts
                        .iter()
                        .filter(|t| {
                            let mean =
                                |t: &TakeKnock, b: usize| 0.5 * (t.left_db[b] + t.right_db[b]);
                            let top = (0..KNOCK_BANDS)
                                .map(|j| mean(t, j))
                                .fold(f64::NEG_INFINITY, f64::max);
                            mean(t, b) >= top - 30.0
                        })
                        .map(|t| t.left_db[b] - t.right_db[b])
                        .collect();
                    (v.len() >= 2).then(|| crate::piano_study::median(&v))
                })
                .collect();
            let lags: Vec<f64> = ts
                .iter()
                .map(|t| t.lag_ms)
                .filter(|v| v.is_finite())
                .collect();
            let corr: Vec<f64> = ts
                .iter()
                .map(|t| t.lag_correlation)
                .filter(|v| v.is_finite())
                .collect();
            (
                midi,
                KeyKnock {
                    balance,
                    lag_ms: if lags.is_empty() {
                        f64::NAN
                    } else {
                        crate::piano_study::median(&lags)
                    },
                    correlation: if corr.is_empty() {
                        f64::NAN
                    } else {
                        corr.iter().sum::<f64>() / corr.len() as f64
                    },
                },
            )
        })
        .collect()
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() {
        f64::NAN
    } else {
        (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
    }
}

/// Fit the image's laws on the fitted keys.
pub fn fit(
    result: &FitResult,
    modes: &[TakeModes],
    knocks: &[TakeKnock],
) -> Result<ImageFit, String> {
    let fitted = |k: u8| result.roles.get(&k) == Some(&Role::Fitted);
    let all_partials = key_images(modes);
    let partials: BTreeMap<(u8, usize), (f64, PartialImage)> = all_partials
        .iter()
        .filter(|((k, _), _)| fitted(*k))
        .map(|(k, v)| (*k, *v))
        .collect();
    // The modes' pans from the layer the voice's modes come from, each
    // channel moved so the partial's left share is its layers' mean (one
    // layer's share wanders in the treble, where the fits are weakest).
    let mode_pans: BTreeMap<(u8, usize), Vec<Pan>> = partials
        .iter()
        .filter_map(|(&(k, n), (_, mean))| {
            let (f, _) = representative(modes, k, n)?;
            let mut pans = mode_pans(f)?;
            let one = PartialImage::of_fit(f)?;
            let s0 = one.share.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
            let s1 = mean.share.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
            let (dl, dr) = (
                (10.0 * (s1 / s0).log10()) as f32,
                (10.0 * ((1.0 - s1) / (1.0 - s0)).log10()) as f32,
            );
            for p in &mut pans {
                p.left_db = (p.left_db + dl).clamp(-60.0, 12.0);
                p.right_db = (p.right_db + dr).clamp(-60.0, 12.0);
            }
            Some(((k, n), pans))
        })
        .collect();
    let obs = |get: &dyn Fn(&PartialImage) -> f64| -> Vec<Obs> {
        partials
            .iter()
            .map(|((k, _), (hz, im))| Obs {
                key: f64::from(*k),
                x: x_of(*hz),
                y: get(im),
                w: 1.0,
            })
            .collect()
    };
    let (share, f_share) =
        Surface::fit(&obs(&|i| i.share), KEY_RANGE, X_RANGE, 7, 7).ok_or("image: no share law")?;
    let (correlation, f_corr) = Surface::fit(&obs(&|i| i.cross.re), KEY_RANGE, X_RANGE, 7, 7)
        .ok_or("image: no correlation law")?;
    let (side, f_side) = Surface::fit(&obs(&|i| i.cross.im), KEY_RANGE, X_RANGE, 7, 7)
        .ok_or("image: no side law")?;

    let all_knocks = key_knocks(knocks);
    let knocks_fitted: BTreeMap<u8, KeyKnock> = all_knocks
        .iter()
        .filter(|(k, _)| fitted(**k))
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    let kb_obs: Vec<Obs> = knocks_fitted
        .iter()
        .flat_map(|(k, kk)| {
            kk.balance.iter().enumerate().filter_map(move |(b, v)| {
                v.map(|y| Obs {
                    key: f64::from(*k),
                    x: b as f64,
                    y,
                    w: 1.0,
                })
            })
        })
        .collect();
    let (knock_balance, f_kb) = Surface::fit(&kb_obs, KEY_RANGE, KNOCK_X_RANGE, 7, 5)
        .ok_or("image: no knock balance law")?;
    let lag_points = |bass: bool| -> Vec<(f64, f64, f64)> {
        knocks_fitted
            .iter()
            .filter(|(k, _)| (**k <= BASS_BRIDGE_TOP) == bass)
            .filter(|(_, kk)| kk.lag_ms.is_finite() && kk.correlation.is_finite())
            .map(|(k, kk)| (f64::from(*k), kk.lag_ms, kk.correlation.max(0.05)))
            .collect()
    };
    let (bp, tp) = (lag_points(true), lag_points(false));
    let bass_lag = LagLaw::fit(&bp, true).ok_or("image: no bass lag law")?;
    let treble_lag = LagLaw::fit(&tp, false).ok_or("image: no treble lag law")?;
    let kc_obs: Vec<Obs> = knocks_fitted
        .iter()
        .filter(|(_, kk)| kk.correlation.is_finite())
        .map(|(k, kk)| Obs {
            key: f64::from(*k),
            x: 0.0,
            y: kk.correlation,
            w: 1.0,
        })
        .collect();
    let (knock_correlation, f_kc) = Surface::fit(&kc_obs, KEY_RANGE, (0.0, 1.0), 7, 1)
        .ok_or("image: no knock correlation law")?;
    // The ring's image, in the bands free of partials.
    let ring_obs = |get: &dyn Fn(&(usize, f64, f64)) -> f64| -> Vec<Obs> {
        knocks
            .iter()
            .filter(|t| fitted(t.midi))
            .flat_map(|t| {
                t.ring.iter().map(move |r| Obs {
                    key: f64::from(t.midi),
                    x: r.0 as f64,
                    y: get(r),
                    w: 1.0,
                })
            })
            .collect()
    };
    let (ring_correlation, f_rc) =
        Surface::fit(&ring_obs(&|r| r.1), KEY_RANGE, KNOCK_X_RANGE, 7, 5)
            .ok_or("image: no ring correlation law")?;
    let (ring_balance, f_rb) = Surface::fit(&ring_obs(&|r| r.2), KEY_RANGE, KNOCK_X_RANGE, 7, 5)
        .ok_or("image: no ring balance law")?;
    let mut rings: BTreeMap<u8, Vec<Option<(f64, f64)>>> = BTreeMap::new();
    for k in knocks_fitted.keys() {
        let v: Vec<Option<(f64, f64)>> = (0..KNOCK_BANDS)
            .map(|b| {
                let (c, d): (Vec<f64>, Vec<f64>) = knocks
                    .iter()
                    .filter(|t| t.midi == *k)
                    .flat_map(|t| t.ring.iter().filter(|r| r.0 == b).map(|r| (r.1, r.2)))
                    .unzip();
                (c.len() >= 2).then(|| {
                    (
                        crate::piano_study::median(&c),
                        crate::piano_study::median(&d),
                    )
                })
            })
            .collect();
        rings.insert(*k, v);
    }
    // The keys with partials within a third of an octave of each bin; a
    // bin with none takes its nearest bin's.
    let bins = (X_RANGE.1 * 3.0).ceil() as usize + 1;
    let mut support: Vec<Option<(f64, f64)>> = (0..bins)
        .map(|i| {
            let xi = i as f64 / 3.0;
            let keys: Vec<f64> = partials
                .iter()
                .filter(|(_, (hz, _))| (x_of(*hz) - xi).abs() <= 1.0 / 3.0 + 1e-9)
                .map(|((k, _), _)| f64::from(*k))
                .collect();
            (!keys.is_empty()).then(|| {
                (
                    keys.iter().cloned().fold(f64::INFINITY, f64::min),
                    keys.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                )
            })
        })
        .collect();
    for i in 0..bins {
        if support[i].is_none() {
            let near = (0..bins)
                .filter(|&j| support[j].is_some())
                .min_by_key(|&j| (j as isize - i as isize).unsigned_abs());
            support[i] = near.and_then(|j| support[j]);
        }
    }
    let laws = ImageLaws {
        share,
        correlation,
        side,
        knock_balance,
        bass_lag,
        treble_lag,
        knock_correlation,
        ring_correlation,
        ring_balance,
        support: support
            .into_iter()
            .map(|s| s.unwrap_or(KEY_RANGE))
            .collect(),
    };

    // Leave-one-key-out for the lag laws (each bridge's own keys).
    let lag_cv = |pts: &[(f64, f64, f64)], line: bool| -> f64 {
        let mut r = Vec::new();
        for i in 0..pts.len() {
            let train: Vec<(f64, f64, f64)> = pts
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, p)| *p)
                .collect();
            if let Some(l) = LagLaw::fit(&train, line) {
                r.push(l.eval(pts[i].0) - pts[i].1);
            }
        }
        rms(&r)
    };
    let lag_fit = |pts: &[(f64, f64, f64)], law: &LagLaw| {
        rms(&pts.iter().map(|p| law.eval(p.0) - p.1).collect::<Vec<_>>())
    };

    // What the laws alone predict for the held-out keys (no render): their
    // partials' images and knocks, read only here.
    let held = |k: u8| result.roles.get(&k) == Some(&Role::HeldOut);
    let (mut e_share, mut e_corr) = (Vec::new(), Vec::new());
    for ((k, _), (hz, im)) in all_partials.iter().filter(|((k, _), _)| held(*k)) {
        let p = laws.partial(f64::from(*k), *hz);
        e_share.push(
            10.0 * (p.share / (1.0 - p.share)).log10()
                - 10.0 * (im.share / (1.0 - im.share)).log10(),
        );
        e_corr.push(p.cross.re - im.cross.re);
    }
    let mut e_lag = Vec::new();
    for (k, kk) in all_knocks.iter().filter(|(k, _)| held(**k)) {
        if kk.lag_ms.is_finite() {
            e_lag.push(laws.lag_ms(f64::from(*k)) - kk.lag_ms);
        }
    }

    let mut report = String::from("\n## The image (M4)\n\n");
    let _ = writeln!(
        report,
        "Measured: {} partial images on the fitted keys (each key the mean of its layers), from the mode fits' per-channel amplitudes; {} fitted keys' knocks per channel.\n",
        partials.len(),
        knocks_fitted.len()
    );
    report.push_str("| law | fitted RMS | CV RMS (leave one key out) |\n|---|---:|---:|\n");
    for (name, f) in [
        ("left power share s (key, log2 f)", &f_share),
        ("partial correlation x = Re 2RL*/(L^2+R^2)", &f_corr),
        ("side y = Im 2RL*/(L^2+R^2)", &f_side),
        ("knock left-minus-right level by octave band, dB", &f_kb),
        ("knock correlation at its lag", &f_kc),
        (
            "ring correlation by octave band (bands free of partials)",
            &f_rc,
        ),
        ("ring left-minus-right level by octave band, dB", &f_rb),
    ] {
        let _ = writeln!(report, "| {name} | {:.3} | {:.3} |", f.rms, f.cv_rms);
    }
    let _ = writeln!(
        report,
        "| knock lag, bass bridge (A0-B1, a line), ms | {:.2} | {:.2} |",
        lag_fit(&bp, &bass_lag),
        lag_cv(&bp, true)
    );
    let _ = writeln!(
        report,
        "| knock lag, treble bridge (C2-C8, c + a u / sqrt(1 + u^2)), ms | {:.2} | {:.2} |",
        lag_fit(&tp, &treble_lag),
        lag_cv(&tp, false)
    );
    let _ = writeln!(
        report,
        "\nLag laws: bass {:.2} {:+.3} (k - {:.1}) ms; treble {:.2} {:+.2} u / sqrt(1 + u^2), u = (k - {:.1}) / {:.1} ms.\n",
        bass_lag.c, bass_lag.a, bass_lag.k0, treble_lag.c, treble_lag.a, treble_lag.k0, treble_lag.w
    );
    let _ = writeln!(
        report,
        "The laws alone on the held-out keys (no render): partial balance {:.1} dB RMS, partial correlation {:.2} RMS ({} partials); knock lag {:.2} ms RMS ({} keys).",
        rms(&e_share),
        rms(&e_corr),
        e_share.len(),
        rms(&e_lag),
        e_lag.len()
    );
    let json = json!({
        "partials_measured": partials.len(),
        "fits": {
            "share": [f_share.rms, f_share.cv_rms],
            "correlation": [f_corr.rms, f_corr.cv_rms],
            "side": [f_side.rms, f_side.cv_rms],
            "knock_balance_db": [f_kb.rms, f_kb.cv_rms],
            "knock_correlation": [f_kc.rms, f_kc.cv_rms],
            "bass_lag_ms": [lag_fit(&bp, &bass_lag), lag_cv(&bp, true)],
            "treble_lag_ms": [lag_fit(&tp, &treble_lag), lag_cv(&tp, false)],
        },
        "bass_lag": [bass_lag.c, bass_lag.a, bass_lag.k0],
        "treble_lag": [treble_lag.c, treble_lag.a, treble_lag.k0, treble_lag.w],
        "held_out_law_alone": {
            "partial_balance_db_rms": rms(&e_share),
            "partial_correlation_rms": rms(&e_corr),
            "knock_lag_ms_rms": rms(&e_lag),
        },
    });
    let first_second = partials
        .keys()
        .filter_map(|&(k, n)| Some(((k, n), measured_first_second(modes, k, n)?)))
        .collect();
    Ok(ImageFit {
        laws,
        partials,
        mode_pans,
        first_second,
        all_partials,
        knocks: knocks_fitted,
        rings,
        report,
        json,
    })
}

/// The knock's left-minus-right level at `hz` for `key`: the key's own
/// (fitted, read in that band) or the law's.
fn knock_balance(fit: &ImageFit, key: u8, own: Option<&KeyKnock>, hz: f64) -> f64 {
    let x = (hz.max(1.0) / 31.5)
        .log2()
        .clamp(KNOCK_X_RANGE.0, KNOCK_X_RANGE.1);
    let b = x.round() as usize;
    own.and_then(|k| k.balance.get(b).copied().flatten())
        .unwrap_or_else(|| fit.laws.knock_balance.eval(f64::from(key), x))
}

/// Power-preserving channel levels for a left-minus-right difference.
fn split_db(balance_db: f64) -> (f32, f32) {
    let s = 1.0 / (1.0 + 10f64.powf(-balance_db / 10.0));
    let s = s.clamp(SHARE_MIN, 1.0 - SHARE_MIN);
    (
        (10.0 * (2.0 * s).log10()) as f32,
        (10.0 * (2.0 * (1.0 - s)).log10()) as f32,
    )
}

/// The highest correlation over +-3 ms of a stereo signal (as the
/// analysis' knock lag reads its residual).
fn lag_correlation(l: &[f32], r: &[f32], rate: f64) -> f64 {
    let max = (0.003 * rate) as isize;
    let el: f64 = l.iter().map(|v| f64::from(*v) * f64::from(*v)).sum();
    let er: f64 = r.iter().map(|v| f64::from(*v) * f64::from(*v)).sum();
    let norm = (el * er).sqrt().max(1e-30);
    let mut best = 0.0f64;
    for d in -max..=max {
        let mut acc = 0.0;
        for (i, lv) in l.iter().enumerate() {
            let j = i as isize + d;
            if j >= 0 && (j as usize) < r.len() {
                acc += f64::from(r[j as usize]) * f64::from(*lv);
            }
        }
        best = best.max(acc / norm);
    }
    best
}

/// The knock alone of `key` with `image`, at the reference velocity: its
/// correlation at the lag over the analysis' window (5 ms before to 100 ms
/// after the strike), the mean of three strikes.
fn knock_correlation(key: &Key, image: &Image, v_ref: f32) -> f64 {
    let rate = 48000.0;
    let mut k = key.clone();
    k.partials.clear();
    k.body.clear();
    k.image = image.clone();
    k.image.partials.clear();
    k.image.body.clear();
    let Ok(tables) = Tables::new(v_ref, vec![k]) else {
        return f64::NAN;
    };
    let len = (0.1 * rate) as usize;
    let lead = (0.005 * rate) as usize;
    let mut acc = 0.0;
    let mut voice = Voice::new(rate as f32).expect("rate");
    for _ in 0..3 {
        let mut l = vec![0.0f32; lead + len];
        let mut r = vec![0.0f32; lead + len];
        if !voice.start(&tables, key.midi, v_ref) {
            return f64::NAN;
        }
        for (a, b) in l[lead..].chunks_mut(128).zip(r[lead..].chunks_mut(128)) {
            voice.render_add_stereo(a, b);
        }
        acc += lag_correlation(&l, &r, rate);
    }
    acc / 3.0
}

/// Give every key its image: partials, ring, knock (in place).
pub fn bake(
    keys: &mut [(Key, Role)],
    fit: &ImageFit,
    result: &FitResult,
    character: bool,
    v_ref: f32,
) {
    let baked =
        crate::piano_study::study::parallel(&*keys, crate::piano_study::study::threads(), |kr| {
            let (key, role) = (&kr.0, &kr.1);
            let midi = key.midi;
            let kf = f64::from(midi);
            // A partial's measured pans: per mode where the modes are the
            // fitted ones (as many), else the partial's mean image on all.
            let measured = |k: u8,
                            n: usize,
                            partial: &note_dsp::resonator_piano::Partial|
             -> Option<PartialPan> {
                let modes = partial.mode_count;
                let mut pp = if let Some(p) = fit
                    .mode_pans
                    .get(&(k, n))
                    .filter(|p| p.len() == usize::from(modes))
                {
                    if modes == 1 {
                        PartialPan::all(p[0])
                    } else {
                        let mut pp = PartialPan {
                            count: modes,
                            ..Default::default()
                        };
                        pp.pans[..p.len()].copy_from_slice(p);
                        pp
                    }
                } else {
                    fit.partials
                        .get(&(k, n))
                        .map(|(_, im)| PartialPan::all(im.pan()))?
                };
                // The voice's modes are calibrated (decays, gains); move the
                // pans so they give the measured first second.
                if let Some(&target) = fit.first_second.get(&(k, n)) {
                    calibrate_first_second(&mut pp, partial, target);
                }
                Some(pp)
            };
            let partials: Vec<PartialPan> = key
                .partials
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let n = i + 1;
                    let hz = f64::from(p.hz);
                    let law = || {
                        PartialPan::all(fit.laws.partial(kf, hz).expected_pan(dither(midi, n, 41)))
                    };
                    match role {
                        Role::Fitted => measured(midi, n, p).unwrap_or_else(law),
                        _ if character => donor(result, midi, n)
                            .and_then(|d| measured(d, n, p))
                            .unwrap_or_else(law),
                        _ => law(),
                    }
                })
                .collect();
            // The ring: its own image, the key's own where it was read
            // (fitted keys), else the ring's laws.
            let own_ring = (*role == Role::Fitted)
                .then(|| fit.rings.get(&midi))
                .flatten();
            let body: Vec<PartialPan> = key
                .body
                .iter()
                .enumerate()
                .map(|(j, p)| {
                    let x = (f64::from(p.hz).max(1.0) / 31.5)
                        .log2()
                        .clamp(KNOCK_X_RANGE.0, KNOCK_X_RANGE.1);
                    let (c, d) = own_ring
                        .and_then(|r| r.get(x.round() as usize).copied().flatten())
                        .unwrap_or_else(|| {
                            (
                                fit.laws.ring_correlation.eval(kf, x),
                                fit.laws.ring_balance.eval(kf, x),
                            )
                        });
                    let share = 1.0 / (1.0 + 10f64.powf(-d / 10.0));
                    let full = 2.0 * (share * (1.0 - share)).sqrt();
                    PartialPan::all(
                        PartialImage {
                            share,
                            cross: C::new(c.clamp(-1.0, 1.0) * full, 0.0),
                        }
                        .expected_pan(dither(midi, 200 + j, 43)),
                    )
                })
                .collect();
            let own_knock = (*role == Role::Fitted)
                .then(|| fit.knocks.get(&midi))
                .flatten();
            let knock_modes: Vec<Pan> = key
                .knock
                .modes
                .iter()
                .map(|m| {
                    let (l, r) = split_db(knock_balance(fit, midi, own_knock, f64::from(m.hz)));
                    Pan {
                        left_db: l,
                        left_phase: 0.0,
                        right_db: r,
                        right_phase: 0.0,
                    }
                })
                .collect();
            let lag_ms = own_knock
                .map(|k| k.lag_ms)
                .filter(|v| v.is_finite())
                .unwrap_or_else(|| fit.laws.lag_ms(kf));
            let target = own_knock
                .map(|k| k.correlation)
                .filter(|v| v.is_finite())
                .unwrap_or_else(|| fit.laws.knock_correlation.eval(kf, 0.0))
                .clamp(0.0, 1.0);
            let mut image = Image {
                partials,
                body,
                knock_modes,
                knock_noise: Vec::new(),
                knock_lag_seconds: (lag_ms / 1000.0).clamp(-0.005, 0.005) as f32,
            };
            let bands = |coherence: f64| -> Vec<BandPan> {
                key.knock
                    .noise
                    .iter()
                    .map(|b| {
                        let (l, r) = split_db(knock_balance(fit, midi, own_knock, f64::from(b.hz)));
                        BandPan {
                            left_db: l,
                            right_db: r,
                            coherence: coherence as f32,
                        }
                    })
                    .collect()
            };
            if !key.knock.is_empty() {
                // The noise's shared share: the knock alone read as the analysis
                // reads its residual, matched to the target by bisection.
                let (mut lo, mut hi) = (0.0, 1.0);
                image.knock_noise = bands(1.0);
                if knock_correlation(key, &image, v_ref) > target {
                    for _ in 0..7 {
                        let mid = 0.5 * (lo + hi);
                        image.knock_noise = bands(mid);
                        if knock_correlation(key, &image, v_ref) > target {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    image.knock_noise = bands(0.5 * (lo + hi));
                }
            }
            image
        });
    for ((key, _), image) in keys.iter_mut().zip(baked) {
        key.image = image;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piano_fit::modes::FitMode;

    fn fit(modes: &[(f64, f64, C, C)]) -> PartialFit {
        PartialFit {
            hz: 440.0,
            modes: modes
                .iter()
                .map(|&(t60, hz, l, r)| FitMode {
                    s: C::new(
                        -3.0 * std::f64::consts::LN_10 / t60,
                        std::f64::consts::TAU * hz,
                    ),
                    amp: [l, r],
                })
                .collect(),
            error: 0.0,
            span: (0.05, 3.0),
        }
    }

    #[test]
    fn the_first_second_reads_as_a_sum_of_samples_does() {
        let modes = [
            (
                C::new(-2.0, std::f64::consts::TAU * 0.3),
                C::new(0.5, 0.1),
                C::new(-0.2, 0.3),
            ),
            (C::new(-0.4, 0.0), C::new(0.1, -0.2), C::new(0.4, 0.05)),
        ];
        let (el, er, x) = first_second(&modes);
        let n = 20000;
        let dt = IMAGE_SECONDS / n as f64;
        let (mut nl, mut nr, mut nx) = (0.0, 0.0, C::new(0.0, 0.0));
        for i in 0..n {
            let t = (i as f64 + 0.5) * dt;
            let l: C = modes.iter().map(|m| m.1 * (m.0 * t).exp()).sum();
            let r: C = modes.iter().map(|m| m.2 * (m.0 * t).exp()).sum();
            nl += l.norm_sqr() * dt;
            nr += r.norm_sqr() * dt;
            nx += l * r.conj() * dt;
        }
        assert!((el - nl).abs() < 1e-6 * nl, "{el} {nl}");
        assert!((er - nr).abs() < 1e-6 * nr, "{er} {nr}");
        assert!((x - nx).norm() < 1e-6 * nx.norm(), "{x} {nx}");
    }

    #[test]
    fn mode_pans_give_back_each_channel_of_each_mode() {
        let f = fit(&[
            (
                3.0,
                0.0,
                C::from_polar(0.02, 0.4),
                C::from_polar(0.01, -2.0),
            ),
            (
                9.0,
                0.6,
                C::from_polar(0.004, 1.9),
                C::from_polar(0.006, 0.3),
            ),
        ]);
        let pans = mode_pans(&f).unwrap();
        let mono = f.mono();
        for ((m, a), p) in f.modes.iter().zip(&mono).zip(&pans) {
            let back = |db: f32, ph: f32| {
                *a * C::from_polar(10f64.powf(f64::from(db) / 20.0), f64::from(ph))
            };
            assert!((back(p.left_db, p.left_phase) - m.amp[0]).norm() < 1e-4 * m.amp[0].norm());
            assert!((back(p.right_db, p.right_phase) - m.amp[1]).norm() < 1e-4 * m.amp[1].norm());
            // The channels' mean power is the mono mode's.
            let g = |db: f32| 10f64.powf(f64::from(db) / 10.0);
            assert!((0.5 * (g(p.left_db) + g(p.right_db)) - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn a_lag_law_finds_the_path_difference_past_two_microphones() {
        let truth = LagLaw {
            c: 0.2,
            a: -1.4,
            k0: 74.0,
            w: 9.0,
        };
        let pts: Vec<(f64, f64, f64)> = (36..=105)
            .step_by(3)
            .map(|k| (f64::from(k), truth.eval(f64::from(k)), 1.0))
            .collect();
        let law = LagLaw::fit(&pts, false).unwrap();
        for k in [40.0, 60.0, 74.0, 90.0, 104.0] {
            assert!((law.eval(k) - truth.eval(k)).abs() < 0.02, "{k}: {law:?}");
        }
        let line = LagLaw::fit(&[(21.0, 0.0, 1.0), (33.0, -1.2, 1.0)], true).unwrap();
        assert!((line.eval(27.0) + 0.6).abs() < 1e-9);
    }

    #[test]
    fn an_expected_pan_plays_the_expected_correlation_and_share() {
        let im = PartialImage {
            share: 0.7,
            cross: C::new(0.3, 0.2),
        };
        let p = im.expected_pan(0.9);
        let (l, r) = (
            10f64.powf(f64::from(p.left_db) / 10.0),
            10f64.powf(f64::from(p.right_db) / 10.0),
        );
        assert!((l / (l + r) - 0.7).abs() < 1e-6);
        // Its own correlation, 2 |L| |R| cos(phase) / (|L|^2 + |R|^2), is the law's.
        let corr = 2.0 * (l * r).sqrt() * f64::from(p.right_phase - p.left_phase).cos() / (l + r);
        assert!((corr - 0.3).abs() < 1e-5, "{corr}");
        assert!(p.right_phase > 0.0, "the side the law says");
    }
}
