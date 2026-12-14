//! The attack (M3): the knock, fitted from what the recordings have over
//! and above the strings.
//!
//! **What is measured.** A take's residual (the partials taken out, as the
//! analysis takes them out, [`crate::piano_study::residual`]) holds the
//! hammer's knock, but also what the subtraction leaves of the partials
//! and the room's noise. So the same residual is taken of the voice's own
//! render of the take without a knock (the strings and their body ring, as
//! baked), and the knock is the excess: per third-octave band, the
//! recording's residual power less the render's, less the room's noise
//! (the recording's residual over 2-2.8 s less the render's), in two
//! windows, Hann 50 ms from 5 ms before the onset (the analysis' own knock
//! window) and Hann 100 ms from 45 ms. A band is read when the excess is at
//! least a fifth of the recording's residual there. The subtraction's loss
//! of noise near the partials is divided out, as the analysis does.
//!
//! **The model.** The hammer's force pulse, a raised cosine of unit area
//! lasting `T = T_ref (v / v_ref)^-alpha`, drives the body. The felt's
//! contact gives the prior: a harder strike compresses it further, where
//! it is stiffer, so the contact is shorter and its spectrum reaches
//! higher (Hertzian contact with a felt exponent p near 2.5 gives alpha
//! = (p - 1) / (p + 1), about 0.43). A band's level in the first window is
//! `A_b + s (v - v_ref) + 20 log10 |P(f_b, T)|`: the body's response `A_b`
//! (the same at every velocity), a broadband slope `s` and the pulse's
//! spectrum `P`. Its drop to the second window `D_b` is the body's decay.
//! Per key, `T_ref`, `alpha`, `s` and every `A_b` are fitted over the four
//! layers (a grid over `T_ref` and `alpha`, the rest by least squares, `s >=
//! 0`).
//!
//! **Laws.** Over the fitted keys: P-spline surfaces in key and band for
//! `A_b` and `D_b`, and key laws for `log2 T_ref`, `alpha` and `s`. Fitted
//! keys keep their own values (the laws fill the bands they could not
//! read); every other key takes the laws.
//!
//! **The bake.** One board: the body modes have the same frequencies on
//! every key, about one per 20 Hz (the soundboard's modal density) in the
//! bands up to 630 Hz; above, where the board's modes are too dense to
//! list, each band is shaped noise. Each key's levels and decays are then
//! calibrated by synthesis: its knock alone is played and read through the
//! same two windows until it reads its targets (the noise averaged over
//! eight strikes). Laws and recorded keys are calibrated alike.
use super::fit::{FitResult, Role, KEY_RANGE, REFERENCE_VELOCITY};
use super::law::{Obs, Surface};
use super::measure::TakeData;
use crate::piano_study::{band_powers, db, onset, residual, third_octave_centres, Signal, Stft};
use note_dsp::resonator_piano::{band_pulse_gain, Key, Knock, KnockMode, Tables, Voice};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The bands: third octaves 25 Hz - 16 kHz.
pub fn centres() -> Vec<f64> {
    third_octave_centres()
}
/// Band x for the surfaces: log2(centre / 25 Hz).
pub const X_RANGE: (f64, f64) = (0.0, 9.4);
/// The board's modes: one per this many Hz.
pub const MODE_SPACING_HZ: f64 = 20.0;
/// Bands up to this centre are modes; above, shaped noise.
pub const MODES_UP_TO_HZ: f64 = 700.0;
/// The felt's contact exponent prior.
pub const ALPHA_PRIOR: f64 = 0.43;
/// The windows: (start after the onset, length), seconds; the FFT is the
/// next power of two over 1.707 times the length (all three alike, so a
/// noise reads the same in each).
pub const W1: (f64, f64) = (-0.005, 0.05);
pub const W2: (f64, f64) = (0.045, 0.1);
pub const W3: (f64, f64) = (2.0, 0.8);
/// A band is read when its excess is this share of the recording's.
pub const READ_SHARE: f64 = 0.2;
/// Bands more than this under the key's strongest are not played.
pub const RANGE_DB: f64 = 50.0;
/// The knock's longest decay, s: what rings longer is the body ring's
/// (M1) or the room's, not the knock's.
pub const MAX_T60: f64 = 0.6;

fn x_of(hz: f64) -> f64 {
    (hz / 25.0).log2()
}

/// Band powers of `sig` through a window `(start, length)` seconds after
/// frame `on`.
fn bands(sig: &Signal, on: usize, w: (f64, f64)) -> Vec<f64> {
    let rate = sig.rate;
    let n = (w.1 * rate).round() as usize;
    let fft = ((n as f64 * 1.7067).round() as usize).next_power_of_two();
    let stft = Stft::new(n, fft);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let start = on as isize + (w.0 * rate).round() as isize;
    let p = stft.power(sig, start, &mut a, &mut b);
    band_powers(&p, stft.bin_hz(rate), &centres(), 1.0 / 3.0)
}

/// One take's knock: per band, the excess (dB, the subtraction's loss
/// divided out) in the two windows, when read.
#[derive(Clone, Debug)]
pub struct TakeKnock {
    pub name: String,
    pub midi: u8,
    pub layer: u8,
    pub velocity: f64,
    pub e1: Vec<Option<f64>>,
    pub e2: Vec<Option<f64>>,
    /// The first window's excess in every band, read or not: an unread
    /// band's (the knock at most a fifth of the recording's residual
    /// there) is floored at 15 dB under the recording's residual, so the
    /// laws learn that the knock is small there rather than nothing.
    pub f1: Vec<f64>,
    /// The recording's residual in the first window, dB (what the excess
    /// is read against).
    pub rec1: Vec<f64>,
}

/// The residual of `sig` from 20 ms (or what there is) before its onset
/// (`at`, else the analysis' threshold onset) to 3 s after, with
/// `partials` (Hz) taken out; and the onset within it.
fn residual_of(sig: &Signal, at: Option<usize>, f0: f64, partials: &[f64]) -> (Signal, usize) {
    let on = at.unwrap_or_else(|| onset(sig));
    let from = on.saturating_sub((0.02 * sig.rate) as usize);
    let to = (on + (3.0 * sig.rate) as usize).min(sig.len());
    (
        residual::residual(sig, on, from, to, f0, partials),
        on - from,
    )
}

/// The subtraction's loss of noise per band in a window, dB (at most 10).
fn loss(len: usize, rate: f64, on: usize, f0: f64, partials: &[f64], w: (f64, f64)) -> Vec<f64> {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let noise: Vec<f64> = (0..len)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.1
        })
        .collect();
    let sig = Signal {
        rate,
        left: noise.clone(),
        right: noise,
    };
    let res = residual::residual(&sig, on, 0, len, f0, partials);
    // Average over a few positions: the loss is stationary after the hold.
    let mut acc = vec![0.0; centres().len()];
    let mut count = 0.0;
    for shift in [0.0, 0.3, 0.6, 0.9] {
        let at = (shift * rate) as usize;
        if on + at + ((w.0 + w.1) * rate) as usize + 1 >= len {
            continue;
        }
        let (a, b) = (bands(&res, on + at, w), bands(&sig, on + at, w));
        for k in 0..acc.len() {
            acc[k] += db(a[k]) - db(b[k]);
        }
        count += 1.0;
    }
    acc.iter()
        .map(|l| {
            if count > 0.0 {
                (l / count).clamp(-10.0, 0.0)
            } else {
                0.0
            }
        })
        .collect()
}

/// Measure one take's knock against `pre`, the tables without a knock.
pub fn measure_take(
    take: &crate::piano_study::Take,
    data: &TakeData,
    pre: &Tables,
) -> Result<TakeKnock, String> {
    let rec = Signal::read(&take.path)?;
    let ren = super::score::render(pre, take.midi, take.velocity(), 3.2, rec.rate);
    let partials: Vec<f64> = data.peaks.iter().map(|p| p.1).collect();
    let (xr, xo) = residual_of(&rec, None, data.f0, &partials);
    // The render's windows sit at the strike, where its knock will start
    // and the analysis will find its onset: without a knock, the threshold
    // would find the strings' arrival, a delay later.
    let strike = (super::score::LEAD_IN * rec.rate) as usize;
    let (rr, ro) = residual_of(&ren, Some(strike), data.f0, &partials);
    let lost = [
        loss(xr.len(), rec.rate, xo, data.f0, &partials, W1),
        loss(xr.len(), rec.rate, xo, data.f0, &partials, W2),
    ];
    let floor_x = bands(&xr, xo, W3);
    let floor_r = bands(&rr, ro, W3);
    let mut e = [Vec::new(), Vec::new()];
    let mut rec1 = Vec::new();
    let mut f1 = Vec::new();
    for (i, w) in [W1, W2].into_iter().enumerate() {
        let (px, pr) = (bands(&xr, xo, w), bands(&rr, ro, w));
        for b in 0..px.len() {
            let room = (floor_x[b] - floor_r[b]).max(0.0);
            let excess = px[b] - pr[b] - room;
            let read = excess > READ_SHARE * px[b] && excess > 0.0;
            e[i].push(read.then(|| db(excess) - lost[i][b]));
            if i == 0 {
                rec1.push(db(px[b]) - lost[0][b]);
                f1.push(db(excess.max(0.03 * px[b])) - lost[0][b]);
            }
        }
    }
    let [e1, e2] = e;
    Ok(TakeKnock {
        name: take.name.clone(),
        midi: take.midi,
        layer: take.layer,
        velocity: take.velocity(),
        e1,
        e2,
        f1,
        rec1,
    })
}

/// One key's knock: the pulse, the slope, and per band the body's level
/// in the first window (for a pulse of no width, at the reference
/// velocity) and its drop to the second, dB.
#[derive(Clone, Debug)]
pub struct KeyKnock {
    pub pulse: f64,
    pub alpha: f64,
    pub slope: f64,
    pub level: Vec<Option<f64>>,
    pub drop: Vec<Option<f64>>,
    /// Whether any layer read the band (else its level is the floored
    /// excess's: an upper bound).
    pub read: Vec<bool>,
    /// RMS of the per-take model residual, dB.
    pub rms: f64,
}

/// The pulse's spectrum as the third-octave band at `hz` hears it, for a
/// contact of `seconds`, dB (at least -60).
pub fn pulse_db(hz: f64, seconds: f64) -> f64 {
    20.0 * band_pulse_gain(hz, seconds).max(1e-3).log10()
}

/// Fit a key's knock over its layers.
pub fn fit_key(takes: &[&TakeKnock]) -> Option<KeyKnock> {
    let c = centres();
    let nb = c.len();
    // Per take, the bands read within 40 dB of its strongest.
    let pts: Vec<(f64, usize, f64)> = takes
        .iter()
        .flat_map(|t| {
            let top =
                t.e1.iter()
                    .flatten()
                    .cloned()
                    .fold(f64::NEG_INFINITY, f64::max);
            t.e1.iter().enumerate().filter_map(move |(b, v)| {
                v.filter(|v| *v >= top - 40.0).map(|v| (t.velocity, b, v))
            })
        })
        .collect();
    if pts.len() < 8 {
        return None;
    }
    let solve = |tau: f64, alpha: f64| -> (Vec<Option<f64>>, f64, f64) {
        let y: Vec<(usize, f64, f64)> = pts
            .iter()
            .map(|&(v, b, e)| {
                let t = tau * (v / REFERENCE_VELOCITY).powf(-alpha);
                (b, v - REFERENCE_VELOCITY, e - pulse_db(c[b], t))
            })
            .collect();
        // s from the within-band variation, then each band's mean.
        let mut by: Vec<Vec<(f64, f64)>> = vec![Vec::new(); nb];
        for &(b, dv, yy) in &y {
            by[b].push((dv, yy));
        }
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for v in by.iter().filter(|v| v.len() >= 2) {
            let m = v.len() as f64;
            let (mx, my) = (
                v.iter().map(|p| p.0).sum::<f64>() / m,
                v.iter().map(|p| p.1).sum::<f64>() / m,
            );
            for p in v {
                sxy += (p.0 - mx) * (p.1 - my);
                sxx += (p.0 - mx) * (p.0 - mx);
            }
        }
        let s = if sxx > 0.0 { (sxy / sxx).max(0.0) } else { 0.0 };
        let level: Vec<Option<f64>> = by
            .iter()
            .map(|v| {
                (!v.is_empty())
                    .then(|| v.iter().map(|p| p.1 - s * p.0).sum::<f64>() / v.len() as f64)
            })
            .collect();
        let rss: f64 = y
            .iter()
            .map(|&(b, dv, yy)| (yy - s * dv - level[b].unwrap()).powi(2))
            .sum();
        (level, s, rss)
    };
    let mut best: Option<(f64, f64, f64)> = None;
    for ai in 0..=10 {
        let alpha = f64::from(ai) * 0.1;
        let mut tau = 0.0002;
        while tau <= 0.008 {
            let (_, _, rss) = solve(tau, alpha);
            // A weak prior towards the felt's exponent breaks ties.
            let cost = rss + 0.5 * pts.len() as f64 * (alpha - ALPHA_PRIOR).powi(2);
            if best.is_none_or(|b| cost < b.2) {
                best = Some((tau, alpha, cost));
            }
            tau *= 1.08;
        }
    }
    let (pulse, alpha, _) = best?;
    let (_, slope, rss) = solve(pulse, alpha);
    // Every band's level, over every layer (read or floored), under the
    // pulse and slope the read bands gave.
    let level: Vec<Option<f64>> = (0..nb)
        .map(|b| {
            let v: Vec<f64> = takes
                .iter()
                .map(|t| {
                    let tau = pulse * (t.velocity / REFERENCE_VELOCITY).powf(-alpha);
                    t.f1[b] - slope * (t.velocity - REFERENCE_VELOCITY) - pulse_db(c[b], tau)
                })
                .filter(|v| v.is_finite())
                .collect();
            (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
        })
        .collect();
    let read: Vec<bool> = (0..nb)
        .map(|b| takes.iter().any(|t| t.e1[b].is_some()))
        .collect();
    let drop = (0..nb)
        .map(|b| {
            let d: Vec<f64> = takes
                .iter()
                .filter_map(|t| match (t.e1[b], t.e2[b]) {
                    (Some(a), Some(c)) => Some(a - c),
                    _ => None,
                })
                .collect();
            (!d.is_empty()).then(|| crate::piano_study::median(&d))
        })
        .collect();
    Some(KeyKnock {
        pulse,
        alpha,
        slope,
        level,
        drop,
        read,
        rms: (rss / pts.len() as f64).sqrt(),
    })
}

/// The knock laws (fitted keys only).
#[derive(Clone, Debug)]
pub struct KnockLaws {
    pub level: Surface,
    pub drop: Surface,
    pub pulse: Surface,
    pub alpha: Surface,
    pub slope: Surface,
    pub fits: Vec<(String, super::law::Fit)>,
}

impl KnockLaws {
    pub fn key(&self, midi: u8) -> KeyKnock {
        let k = f64::from(midi);
        KeyKnock {
            pulse: self.pulse.eval(k, 0.0).exp2().clamp(0.0001, 0.02),
            alpha: self.alpha.eval(k, 0.0).clamp(0.0, 1.5),
            slope: self.slope.eval(k, 0.0).max(0.0),
            level: centres()
                .iter()
                .map(|&c| Some(self.level.eval(k, x_of(c))))
                .collect(),
            drop: centres()
                .iter()
                .map(|&c| Some(self.drop.eval(k, x_of(c))))
                .collect(),
            read: vec![false; centres().len()],
            rms: f64::NAN,
        }
    }
}

pub fn fit_laws(keys: &BTreeMap<u8, KeyKnock>) -> Option<KnockLaws> {
    let c = &centres();
    // A band no layer read counts less: its level is an upper bound.
    let band_obs = |get: &dyn Fn(&KeyKnock, usize) -> Option<f64>| -> Vec<Obs> {
        keys.iter()
            .flat_map(|(&k, kk)| {
                (0..c.len()).filter_map(move |b| {
                    get(kk, b).filter(|v| v.is_finite()).map(|y| Obs {
                        key: f64::from(k),
                        x: x_of(c[b]),
                        y,
                        w: if kk.read[b] { 1.0 } else { 0.4 },
                    })
                })
            })
            .collect()
    };
    let key_obs = |get: &dyn Fn(&KeyKnock) -> f64| -> Vec<Obs> {
        keys.iter()
            .map(|(&k, kk)| Obs {
                key: f64::from(k),
                x: 0.0,
                y: get(kk),
                w: 1.0,
            })
            .filter(|o| o.y.is_finite())
            .collect()
    };
    let mut fits = Vec::new();
    let (level, f) = Surface::fit(&band_obs(&|k, b| k.level[b]), KEY_RANGE, X_RANGE, 9, 8)?;
    fits.push((
        "band level, dB (first window, v_ref, no pulse)".to_owned(),
        f,
    ));
    let (drop, f) = Surface::fit(&band_obs(&|k, b| k.drop[b]), KEY_RANGE, X_RANGE, 7, 6)?;
    fits.push(("band drop to the second window, dB".to_owned(), f));
    let (pulse, f) = Surface::fit(&key_obs(&|k| k.pulse.log2()), KEY_RANGE, (0.0, 6.6), 7, 1)?;
    fits.push(("log2 contact at v_ref, s".to_owned(), f));
    let (alpha, f) = Surface::fit(&key_obs(&|k| k.alpha), KEY_RANGE, (0.0, 6.6), 7, 1)?;
    fits.push(("contact exponent alpha".to_owned(), f));
    let (slope, f) = Surface::fit(&key_obs(&|k| k.slope), KEY_RANGE, (0.0, 6.6), 7, 1)?;
    fits.push(("broadband slope, dB per unit velocity".to_owned(), f));
    Some(KnockLaws {
        level,
        drop,
        pulse,
        alpha,
        slope,
        fits,
    })
}

/// A deterministic offset in (-0.5, 0.5) for board mode `j` of band `b`:
/// the same on every key (one board).
fn board_jitter(b: usize, j: usize) -> f64 {
    let mut h = ((b as u32) << 8) ^ (j as u32) ^ 0x68e3_1da4;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    f64::from(h) / 4_294_967_296.0 - 0.5
}

/// The board's modes in band `b` (none above [`MODES_UP_TO_HZ`]): about
/// one per [`MODE_SPACING_HZ`], at least one, spread over the band.
pub fn board_modes(b: usize) -> Vec<f64> {
    let fc = centres()[b];
    if fc > MODES_UP_TO_HZ {
        return Vec::new();
    }
    let width = fc * (2f64.powf(1.0 / 6.0) - 2f64.powf(-1.0 / 6.0));
    let m = ((width / MODE_SPACING_HZ).round() as usize).max(1);
    (0..m)
        .map(|j| {
            let u = (j as f64 + 0.5 + 0.6 * board_jitter(b, j)) / m as f64 - 0.5;
            fc * 2f64.powf(u / 3.0)
        })
        .collect()
}

/// Play `knock` alone at the reference velocity (the mean power of
/// `strikes` strikes, for the noise) and read its two windows: band
/// powers.
fn play(knock: &Knock, strikes: usize) -> (Vec<f64>, Vec<f64>) {
    let rate = 48000.0;
    let key = Key {
        midi: 60,
        rise_seconds: 0.0,
        string_delay_seconds: 0.0,
        velocity_curve_db: 0.0,
        decay_velocity_oct: 0.0,
        hammer: Default::default(),
        voicing: Vec::new(),
        strip: Vec::new(),
        strip_contact: Vec::new(),
        voicing_contact: Vec::new(),
        excitation: Default::default(),
        partials: Vec::new(),
        body: Vec::new(),
        knock: knock.clone(),
        image: Default::default(),
        longitudinal: Default::default(),
        arrival: Default::default(),
        damper: Default::default(),
    };
    let tables = Tables::new(REFERENCE_VELOCITY as f32, vec![key]).expect("knock tables");
    let len = (0.25 * rate) as usize;
    let lead = (super::score::LEAD_IN * rate) as usize;
    let mut voice = Voice::new(rate as f32).expect("rate");
    let (mut p1, mut p2) = (vec![0.0; centres().len()], vec![0.0; centres().len()]);
    for _ in 0..strikes {
        let mut out = vec![0.0f32; len];
        voice.start(&tables, 60, REFERENCE_VELOCITY as f32);
        for chunk in out[lead..].chunks_mut(128) {
            voice.render_add(chunk);
        }
        let ch: Vec<f64> = out.iter().map(|&v| f64::from(v)).collect();
        let sig = Signal {
            rate,
            left: ch.clone(),
            right: ch,
        };
        for (acc, w) in [(&mut p1, W1), (&mut p2, W2)] {
            for (a, p) in acc.iter_mut().zip(bands(&sig, lead, w)) {
                *a += p / strikes as f64;
            }
        }
    }
    (p1, p2)
}

/// A mode's polarity on key `midi` (+1 or -1): the board's mode shape at
/// the key's bridge point (the pickup's is common to every key), a
/// seeded draw.
fn polarity(midi: u8, b: usize, j: usize) -> f32 {
    let mut h = (u32::from(midi) << 16) ^ ((b as u32) << 8) ^ (j as u32) ^ 0x1b87_3593;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    if h & 1 == 0 {
        1.0
    } else {
        -1.0
    }
}

/// Band `b`'s sources (its board modes, or its noise) at 0 dB in all,
/// decaying in `t60` seconds, under `k`'s pulse, on key `midi`.
fn sources(midi: u8, b: usize, level_db: f64, t60: f64, k: &KeyKnock) -> Knock {
    let c = centres();
    let fs = board_modes(b);
    let mut out = Knock {
        pulse_seconds: k.pulse as f32,
        pulse_exponent: k.alpha as f32,
        law_modes: Vec::new(),
        law_noise: Vec::new(),
        slope_db: k.slope as f32,
        modes: Vec::new(),
        noise: Vec::new(),
    };
    if fs.is_empty() {
        out.noise.push(KnockMode {
            hz: c[b] as f32,
            level_db: level_db as f32,
            t60: t60 as f32,
            polarity: 1.0,
        });
    } else {
        let each = level_db - 10.0 * (fs.len() as f64).log10();
        for (j, f) in fs.into_iter().enumerate() {
            out.modes.push(KnockMode {
                hz: f as f32,
                level_db: each as f32,
                t60: t60 as f32,
                polarity: polarity(midi, b, j),
            });
        }
    }
    out
}

/// Build a key's knock from its parameters, calibrated by synthesis so it
/// reads, at the reference velocity, its first-window levels (the body's
/// level through the pulse) and their drops to the second window.
///
/// The windows are short (50 and 100 ms), so a low band's sources are
/// read in its neighbours too. Each band's sources are played alone at
/// 0 dB to measure how every band reads them (a leakage matrix per
/// window), the band powers are solved against the targets jointly by
/// multiplicative updates (never negative, never past what the targets
/// ask), and each band's decay is moved by its predicted drop against the
/// target drop; three rounds.
pub fn bake_key(midi: u8, k: &KeyKnock) -> Knock {
    let c = centres();
    let nb = c.len();
    let t1: Vec<Option<f64>> = (0..nb)
        .map(|b| k.level[b].map(|l| l + pulse_db(c[b], k.pulse)))
        .collect();
    let top = t1
        .iter()
        .flatten()
        .cloned()
        .fold(f64::NEG_INFINITY, f64::max);
    let target: Vec<Option<f64>> = t1
        .iter()
        .map(|t| t.filter(|t| *t >= top - RANGE_DB))
        .collect();
    let played: Vec<usize> = (0..nb).filter(|&b| target[b].is_some()).collect();
    if played.is_empty() {
        return Knock::default();
    }
    let mut t60: Vec<f64> = (0..nb)
        .map(|b| {
            let d = k.drop[b].unwrap_or(10.0).max(0.5);
            // About 60 dB over the windows' 75 ms between centres.
            (60.0 * 0.075 / d).clamp(0.02, MAX_T60)
        })
        .collect();
    let tp: Vec<f64> = (0..nb)
        .map(|b| target[b].map_or(0.0, |t| 10f64.powf(t / 10.0)))
        .collect();
    let mut power = vec![0.0f64; nb];
    for round in 0..3 {
        // Columns: how each band reads band j's sources at 0 dB.
        let cols: Vec<(Vec<f64>, Vec<f64>)> = played
            .iter()
            .map(|&j| {
                let strikes = if board_modes(j).is_empty() { 8 } else { 1 };
                play(&sources(midi, j, 0.0, t60[j], k), strikes)
            })
            .collect();
        if round == 0 {
            for (i, &j) in played.iter().enumerate() {
                power[j] = tp[j] / cols[i].0[j].max(1e-30);
            }
        }
        let predict = |power: &[f64], w: usize| -> Vec<f64> {
            let mut m = vec![0.0; nb];
            for (i, &j) in played.iter().enumerate() {
                let col = if w == 0 { &cols[i].0 } else { &cols[i].1 };
                for b in 0..nb {
                    m[b] += col[b] * power[j];
                }
            }
            m
        };
        for _ in 0..1000 {
            let m = predict(&power, 0);
            for (i, &j) in played.iter().enumerate() {
                let (mut num, mut den) = (0.0, 0.0);
                for &b in &played {
                    let w = cols[i].0[b];
                    num += w * tp[b] / m[b].max(1e-30);
                    den += w;
                }
                if den > 0.0 {
                    power[j] *= num / den;
                }
            }
        }
        if round < 2 {
            let (m1, m2) = (predict(&power, 0), predict(&power, 1));
            for &j in &played {
                if let Some(d) = k.drop[j] {
                    let got = (10.0 * (m1[j] / m2[j].max(1e-30)).log10()).max(0.1);
                    t60[j] = (t60[j] * (got / d.max(0.5)).clamp(0.6, 1.6)).clamp(0.01, MAX_T60);
                }
            }
        }
    }
    // The leakage matrix adds powers; a low band's few modes, read
    // through a 50 ms window with their neighbours', add as waves. So the
    // whole knock is played and each band moved by the square root of its
    // miss, four times.
    let build = |power: &[f64]| -> Knock {
        let mut out = Knock {
            pulse_seconds: k.pulse as f32,
            pulse_exponent: k.alpha as f32,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: k.slope as f32,
            modes: Vec::new(),
            noise: Vec::new(),
        };
        for &j in &played {
            if power[j] <= 0.0 {
                continue;
            }
            let s = sources(midi, j, 10.0 * power[j].log10(), t60[j], k);
            out.modes.extend(s.modes);
            out.noise.extend(s.noise);
        }
        out
    };
    for _ in 0..4 {
        let (m1, _) = play(&build(&power), 4);
        for &j in &played {
            let ratio = (tp[j] / m1[j].max(1e-30)).clamp(0.1, 10.0);
            power[j] *= ratio.sqrt();
        }
    }
    let ptop = played.iter().map(|&j| power[j]).fold(0.0, f64::max);
    let mut out = Knock {
        pulse_seconds: k.pulse as f32,
        pulse_exponent: k.alpha as f32,
        law_modes: Vec::new(),
        law_noise: Vec::new(),
        slope_db: k.slope as f32,
        modes: Vec::new(),
        noise: Vec::new(),
    };
    for &j in &played {
        if power[j] < ptop * 1e-6 {
            continue;
        }
        let s = sources(midi, j, 10.0 * power[j].log10(), t60[j], k);
        out.modes.extend(s.modes);
        out.noise.extend(s.noise);
    }
    out.modes
        .truncate(note_dsp::resonator_piano::MAX_KNOCK_MODES);
    out.noise
        .truncate(note_dsp::resonator_piano::MAX_NOISE_BANDS);
    out
}

/// The knock fit: every fitted take's measurement, every fitted key's
/// knock, the laws, and the report.
pub struct KnockFit {
    pub takes: Vec<TakeKnock>,
    pub keys: BTreeMap<u8, KeyKnock>,
    pub laws: KnockLaws,
    pub report: String,
}

/// Measure every fitted and held-out take (held-out only for the report)
/// against `pre` and fit.
pub fn fit(
    result: &FitResult,
    takes: &[TakeData],
    recordings: &[crate::piano_study::Take],
    pre: &Tables,
) -> Result<KnockFit, String> {
    let role = |k: u8| result.roles.get(&k).copied().unwrap_or(Role::Unrecorded);
    let pairs: Vec<(&crate::piano_study::Take, &TakeData)> = recordings
        .iter()
        .filter(|r| matches!(role(r.midi), Role::Fitted | Role::HeldOut))
        .filter_map(|r| takes.iter().find(|t| t.name == r.name).map(|t| (r, t)))
        .collect();
    let measured = crate::piano_study::study::parallel(
        &pairs,
        crate::piano_study::study::threads(),
        |(r, t)| measure_take(r, t, pre),
    );
    let measured: Vec<TakeKnock> = measured.into_iter().collect::<Result<_, _>>()?;
    let mut by: BTreeMap<u8, Vec<&TakeKnock>> = BTreeMap::new();
    for t in &measured {
        by.entry(t.midi).or_default().push(t);
    }
    let all: BTreeMap<u8, KeyKnock> = by
        .iter()
        .filter_map(|(k, ts)| fit_key(ts).map(|f| (*k, f)))
        .collect();
    let fitted: BTreeMap<u8, KeyKnock> = all
        .iter()
        .filter(|(k, _)| role(**k) == Role::Fitted)
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    let laws = fit_laws(&fitted).ok_or("no knock laws")?;
    let report = report(&measured, &all, &laws, &role);
    Ok(KnockFit {
        takes: measured,
        keys: fitted,
        laws,
        report,
    })
}

impl KnockFit {
    /// A key's knock parameters: its own (bands it could not read from
    /// the laws) when fitted, else the laws.
    pub fn key(&self, midi: u8) -> KeyKnock {
        let law = self.laws.key(midi);
        match self.keys.get(&midi) {
            Some(own) => KeyKnock {
                level: own
                    .level
                    .iter()
                    .zip(&law.level)
                    .map(|(o, l)| o.or(*l))
                    .collect(),
                drop: own
                    .drop
                    .iter()
                    .zip(&law.drop)
                    .map(|(o, l)| o.or(*l))
                    .collect(),
                ..own.clone()
            },
            None => law,
        }
    }
}

fn report(
    takes: &[TakeKnock],
    keys: &BTreeMap<u8, KeyKnock>,
    laws: &KnockLaws,
    role: &dyn Fn(u8) -> Role,
) -> String {
    let mut md = String::from("## The knock (M3)\n\nThe excess of each take's residual over the voice's own render without a knock, per third-octave band, fitted per key as a force pulse into the body (see `piano_fit/knock.rs`).\n\n| law | points | fitted RMS | CV RMS |\n|---|---:|---:|---:|\n");
    for (name, f) in &laws.fits {
        let _ = writeln!(
            md,
            "| {name} | {} | {:.3} | {:.3} |",
            f.points, f.rms, f.cv_rms
        );
    }
    md.push_str("\n| key | role | contact at v_ref, ms | alpha | slope dB/unit v | model RMS dB | bands read (of 29), layers |\n|---|---|---:|---:|---:|---:|---|\n");
    for (k, kk) in keys {
        let read: Vec<String> = takes
            .iter()
            .filter(|t| t.midi == *k)
            .map(|t| t.e1.iter().flatten().count().to_string())
            .collect();
        let _ = writeln!(
            md,
            "| {} | {} | {:.2} | {:.2} | {:.1} | {:.1} | {} |",
            crate::piano_study::note_name(*k),
            role(*k).name(),
            kk.pulse * 1000.0,
            kk.alpha,
            kk.slope,
            kk.rms,
            read.join(" ")
        );
    }
    // How far the laws see: held-out takes' measured first-window levels
    // against the laws' prediction (bands read, within 30 dB of the take's
    // strongest), RMS and with the mean taken out (shape).
    let c = centres();
    let (mut lv, mut sh) = (Vec::new(), Vec::new());
    for t in takes.iter().filter(|t| role(t.midi) == Role::HeldOut) {
        let k = laws.key(t.midi);
        let tau = k.pulse * (t.velocity / REFERENCE_VELOCITY).powf(-k.alpha);
        let top =
            t.e1.iter()
                .flatten()
                .cloned()
                .fold(f64::NEG_INFINITY, f64::max);
        let d: Vec<f64> = (0..c.len())
            .filter_map(|b| {
                let e = t.e1[b].filter(|e| *e >= top - 30.0)?;
                let p =
                    k.level[b]? + k.slope * (t.velocity - REFERENCE_VELOCITY) + pulse_db(c[b], tau);
                Some(p - e)
            })
            .collect();
        if d.is_empty() {
            continue;
        }
        let m = d.iter().sum::<f64>() / d.len() as f64;
        lv.push((d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt());
        sh.push((d.iter().map(|v| (v - m).powi(2)).sum::<f64>() / d.len() as f64).sqrt());
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let _ = writeln!(
        md,
        "\nHeld-out takes' knock bands from the laws alone (no render): {:.1} dB RMS, {:.1} dB with each take's mean taken out ({} takes).",
        mean(&lv),
        mean(&sh),
        lv.len()
    );
    md
}

/// What runs on the keys after each re-bake of their knock.
pub type AfterBake<'a> = dyn Fn(&mut [(Key, Role)]) + 'a;

/// Refine the knock on the measure it is scored by: every fitted take is
/// rendered whole (strings, ring and knock), the analysis reads its knock
/// (octave bands of the residual, -5 to 45 ms), and each fitted key's band
/// levels move by the mean difference from its recordings' over its
/// layers (damped, at most 6 dB a round). The laws are then refitted on
/// the refined keys, so held-out and unrecorded keys inherit what the
/// fitted ones learnt, never their own recordings. `rounds` rounds;
/// returns a line for the report.
pub fn refine(
    kf: &mut KnockFit,
    keys: &mut [(Key, Role)],
    reference_velocity: f32,
    recordings: &[crate::piano_study::Take],
    rounds: usize,
    after_bake: &AfterBake<'_>,
) -> Result<String, String> {
    use crate::piano_study::analyze::analyze;
    let fitted: Vec<&crate::piano_study::Take> = recordings
        .iter()
        .filter(|t| kf.keys.contains_key(&t.midi))
        .collect();
    let refs = crate::piano_study::study::parallel(
        &fitted,
        crate::piano_study::study::threads(),
        |t| -> Result<Vec<f64>, String> {
            let sig = Signal::read(&t.path)?;
            Ok(analyze(&sig, f64::from(t.midi)).knock.bands_db)
        },
    );
    let refs: Vec<Vec<f64>> = refs.into_iter().collect::<Result<_, _>>()?;
    let octaves = crate::piano_study::octave_centres();
    let c = centres();
    let mut line = String::new();
    for round in 0..rounds {
        let tables = Tables::new(
            reference_velocity,
            keys.iter().map(|(k, _)| k.clone()).collect(),
        )
        .map_err(|e| format!("tables refused: {e}"))?;
        let diffs = crate::piano_study::study::parallel(
            &fitted,
            crate::piano_study::study::threads(),
            |t| -> Result<Vec<f64>, String> {
                let rec = Signal::read(&t.path)?;
                let ren = super::score::render(
                    &tables,
                    t.midi,
                    t.velocity(),
                    rec.seconds().min(4.0),
                    rec.rate,
                );
                Ok(analyze(&ren, f64::from(t.midi)).knock.bands_db)
            },
        );
        let mut by: BTreeMap<u8, Vec<Vec<f64>>> = BTreeMap::new();
        let mut total = Vec::new();
        for ((t, ren), rec) in fitted.iter().zip(diffs).zip(&refs) {
            let ren = ren?;
            let top = rec.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let d: Vec<f64> = ren
                .iter()
                .zip(rec)
                .map(|(a, b)| if *b >= top - 40.0 { b - a } else { f64::NAN })
                .collect();
            total.extend(d.iter().filter(|v| v.is_finite()).map(|v| v * v));
            by.entry(t.midi).or_default().push(d);
        }
        let _ = write!(
            line,
            "round {}: {:.2} dB RMS; ",
            round + 1,
            (total.iter().sum::<f64>() / total.len().max(1) as f64).sqrt()
        );
        for (k, ds) in &by {
            let Some(kk) = kf.keys.get_mut(k) else {
                continue;
            };
            for (o, &oc) in octaves.iter().enumerate() {
                let v: Vec<f64> = ds.iter().map(|d| d[o]).filter(|v| v.is_finite()).collect();
                if v.is_empty() {
                    continue;
                }
                let step = (0.7 * v.iter().sum::<f64>() / v.len() as f64).clamp(-6.0, 6.0);
                for (b, &cb) in c.iter().enumerate() {
                    if (cb / oc).log2().abs() <= 0.5 + 1e-6 {
                        if let Some(l) = kk.level[b].as_mut() {
                            *l += step;
                        }
                    }
                }
            }
        }
        kf.laws = fit_laws(&kf.keys).ok_or("no knock laws")?;
        let baked = crate::piano_study::study::parallel(
            keys,
            crate::piano_study::study::threads(),
            |(k, _)| bake_key(k.midi, &kf.key(k.midi)),
        );
        for ((k, _), knock) in keys.iter_mut().zip(baked) {
            k.knock = knock;
        }
        // The image (M4) follows the knock's new modes and bands.
        after_bake(keys);
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes whose first-window excess follows the model exactly.
    fn synthetic(level: &dyn Fn(f64) -> f64, pulse: f64, alpha: f64, slope: f64) -> Vec<TakeKnock> {
        let c = centres();
        [3u8, 7, 11, 15]
            .iter()
            .map(|&layer| {
                let v = f64::from(layer) / 16.0;
                let tau = pulse * (v / REFERENCE_VELOCITY).powf(-alpha);
                let e1: Vec<f64> = c
                    .iter()
                    .map(|&f| level(f) + slope * (v - REFERENCE_VELOCITY) + pulse_db(f, tau))
                    .collect();
                TakeKnock {
                    name: format!("X{layer}"),
                    midi: 60,
                    layer,
                    velocity: v,
                    e1: e1.iter().map(|&x| Some(x)).collect(),
                    e2: e1.iter().map(|&x| Some(x - 12.0)).collect(),
                    f1: e1.clone(),
                    rec1: e1,
                }
            })
            .collect()
    }

    #[test]
    fn a_key_fit_finds_the_pulse_the_slope_and_the_body() {
        let body = |f: f64| -30.0 - 6.0 * (f / 300.0).log2().powi(2) / 4.0;
        let takes = synthetic(&body, 0.0012, 0.4, 14.0);
        let refs: Vec<&TakeKnock> = takes.iter().collect();
        let k = fit_key(&refs).unwrap();
        assert!((k.pulse / 0.0012 - 1.0).abs() < 0.1, "pulse {}", k.pulse);
        assert!((k.alpha - 0.4).abs() < 0.11, "alpha {}", k.alpha);
        assert!((k.slope - 14.0).abs() < 1.0, "slope {}", k.slope);
        assert!(k.rms < 0.5, "rms {}", k.rms);
        let c = centres();
        for (b, l) in k.level.iter().enumerate() {
            if c[b] < 4000.0 {
                assert!((l.unwrap() - body(c[b])).abs() < 1.5, "{} {:?}", c[b], l);
            }
        }
        assert!(k
            .drop
            .iter()
            .all(|d| d.is_some_and(|d| (d - 12.0).abs() < 1e-9)));
    }

    #[test]
    fn a_baked_knock_reads_its_targets() {
        let c = centres();
        let k = KeyKnock {
            pulse: 0.001,
            alpha: 0.4,
            slope: 12.0,
            level: c
                .iter()
                .map(|&f| Some(-35.0 - 8.0 * ((f / 400.0).log2() / 2.0).powi(2)))
                .collect(),
            drop: vec![Some(10.0); c.len()],
            read: vec![true; c.len()],
            rms: 0.0,
        };
        let knock = bake_key(60, &k);
        assert!(!knock.modes.is_empty() && !knock.noise.is_empty());
        // One board: every key's modes are the board's (the same
        // frequencies on every key), each key with its own polarities.
        let other = bake_key(61, &k);
        let board: Vec<f32> = (0..c.len())
            .flat_map(board_modes)
            .map(|f| f as f32)
            .collect();
        for m in knock.modes.iter().chain(&other.modes) {
            assert!(board.contains(&m.hz), "{}", m.hz);
        }
        let flips = knock
            .modes
            .iter()
            .filter(|m| {
                other
                    .modes
                    .iter()
                    .any(|o| o.hz == m.hz && o.polarity != m.polarity)
            })
            .count();
        assert!(flips > 0);
        let (m1, m2) = play(&knock, 8);
        // Within 30 dB of the strongest band (further down, the skirts of
        // the stronger bands set the floor), from 100 Hz (under it a
        // third-octave is narrower than a 50 ms window can tell apart).
        let top = (0..c.len())
            .map(|b| k.level[b].unwrap() + pulse_db(c[b], k.pulse))
            .fold(f64::NEG_INFINITY, f64::max);
        for b in 0..c.len() {
            let want = k.level[b].unwrap() + pulse_db(c[b], k.pulse);
            if c[b] < 99.0 || want < top - 30.0 {
                continue;
            }
            let got = db(m1[b]);
            assert!(
                (got - want).abs() < 2.0,
                "{} Hz: {got} against {want}",
                c[b]
            );
            let drop = got - db(m2[b]);
            assert!((drop - 10.0).abs() < 3.0, "{} Hz: drop {drop}", c[b]);
        }
    }

    #[test]
    fn the_board_has_about_one_mode_per_twenty_hertz_up_to_its_noise() {
        let c = centres();
        let mut total = 0;
        for (b, &cb) in c.iter().enumerate() {
            let m = board_modes(b);
            if cb > MODES_UP_TO_HZ {
                assert!(m.is_empty());
                continue;
            }
            assert!(!m.is_empty());
            for f in &m {
                assert!((f / cb).log2().abs() <= 1.0 / 6.0 + 1e-9);
            }
            total += m.len();
        }
        assert!(
            total <= note_dsp::resonator_piano::MAX_KNOCK_MODES,
            "{total}"
        );
    }
}
