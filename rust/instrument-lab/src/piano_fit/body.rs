//! The body ring: what the recording has in third-octave bands that hold
//! no string partial (under the fundamental, and between partials in the
//! treble). It is the soundboard and case answering the strike, decaying
//! over a few hundred milliseconds; a note of strings alone is 20-40 dB
//! short there between 50 and 500 ms (milestone M3 models the knock
//! itself; this is its ring).
//!
//! Per take and band: the level over 50-500 ms and over 0.5-3 s after the
//! onset, kept when 3 dB (6 dB for the late one) over the recording's
//! own floor in that band. Per key and band: the onset level at the reference velocity, its
//! velocity slope, and the T60 that joins the two windows. Laws: P-spline
//! surfaces in key and log2(band centre / 25 Hz), on the fitted keys.
//!
//! The voice plays it as three modes per band at a third of a band apart,
//! struck with the strings, none within a quarter octave of a strong
//! partial (there a mode is heard, and read, as a second pitch).
use super::fit::{Role, REFERENCE_VELOCITY};
use super::law::{Obs, Surface};
use super::measure::{line, TakeData};
use crate::piano_study::compare::{band_floor, band_levels};
use crate::piano_study::{onset, third_octave_centres, usable_end, Signal, Take};
use note_dsp::resonator_piano::{Mode, Partial, MAX_BODY};
use std::collections::BTreeMap;

/// Bands the body is measured and played in: 25 Hz to 5 kHz.
pub const BANDS: usize = 24;
pub const MODES_PER_BAND: usize = 3;
/// The ring's build (M3): the share of it missing at the strike, and how
/// fast that share goes (T60, s).
pub const BUILD_GAIN: f64 = 0.9;
pub const BUILD_T60: f64 = 0.06;
pub const X_RANGE: (f64, f64) = (0.0, 7.7);

pub fn band_x(b: usize) -> f64 {
    (third_octave_centres()[b] / 25.0).log2()
}

/// Whether band `b` holds none of `partials` (Hz, dB) within 60 dB of the
/// strongest (with 8 % of margin for the analysis window's spread).
pub fn partial_free(b: usize, partials: &[(f64, f64)]) -> bool {
    let fc = third_octave_centres()[b];
    let lo = fc * 2f64.powf(-1.0 / 6.0) / 1.08;
    let hi = fc * 2f64.powf(1.0 / 6.0) * 1.08;
    let top = partials
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    !partials
        .iter()
        .any(|&(hz, db)| db >= top - 60.0 && hz >= lo && hz <= hi)
}

/// One take's body readings: per band, (50-500 ms, 0.5-3 s) levels, dB.
#[derive(Clone, Debug)]
pub struct TakeBody {
    pub midi: u8,
    pub velocity: f64,
    pub bands: Vec<(Option<f64>, Option<f64>)>,
}

fn take_partials(t: &TakeData) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = t.lives.iter().map(|l| (l.hz, l.initial_db)).collect();
    v.extend(
        t.peaks
            .iter()
            .filter(|p| p.0 > t.lives.len())
            .map(|p| (p.1, p.2)),
    );
    v
}

pub fn measure_take(take: &Take, data: &TakeData) -> Result<TakeBody, String> {
    let sig = Signal::read(&take.path)?;
    let ox = onset(&sig);
    let x = sig.slice(ox, usable_end(&sig));
    let rate = x.rate;
    let w1 = band_levels(&x, (0.05 * rate) as usize, (0.5 * rate) as usize);
    let w2 = band_levels(&x, (0.5 * rate) as usize, (3.0 * rate) as usize);
    let floor = band_floor(&x, 0, x.len());
    let partials = take_partials(data);
    let bands = (0..BANDS)
        .map(|b| {
            if !partial_free(b, &partials) {
                return (None, None);
            }
            // The late window near the floor reads the floor, not the ring:
            // it needs 6 dB over it to give a decay.
            let keep = |v: f64, over: f64| (v >= floor[b] + over).then_some(v);
            (keep(w1[b], 3.0), keep(w2[b], 6.0))
        })
        .collect();
    Ok(TakeBody {
        midi: data.midi,
        velocity: data.velocity,
        bands,
    })
}

/// Mean of 10^(-6 t / t60) over `a..b` seconds.
fn window_mean(t60: f64, a: f64, b: f64) -> f64 {
    let l = std::f64::consts::LN_10 * 6.0 / t60;
    ((-l * a).exp() - (-l * b).exp()) / (l * (b - a))
}

/// The T60 that makes the two windows' levels differ by `drop` dB.
pub fn t60_from_windows(drop: f64) -> f64 {
    let f = |t: f64| 10.0 * (window_mean(t, 0.05, 0.5) / window_mean(t, 0.5, 3.0)).log10() - drop;
    let (mut lo, mut hi) = (0.02f64, 60.0f64);
    if f(hi) > 0.0 {
        return hi;
    }
    if f(lo) < 0.0 {
        return lo;
    }
    for _ in 0..60 {
        let m = (lo * hi).sqrt();
        if f(m) > 0.0 {
            lo = m;
        } else {
            hi = m;
        }
    }
    (lo * hi).sqrt()
}

/// One band of a key's body: the 50-500 ms level at the reference velocity
/// and its dB per unit velocity, and log2 T60.
pub type BandBody = (Option<(f64, f64)>, Option<f64>);

/// One key's body, layers combined: per band (the 50-500 ms level at the
/// reference velocity and its dB per unit velocity, log2 T60).
#[derive(Clone, Debug, Default)]
pub struct KeyBody {
    pub bands: Vec<BandBody>,
}

pub fn key_body(takes: &[&TakeBody]) -> KeyBody {
    let mut bands = Vec::new();
    for b in 0..BANDS {
        let drops: Vec<f64> = takes
            .iter()
            .filter_map(|t| match t.bands[b] {
                (Some(a), Some(c)) => Some(a - c),
                _ => None,
            })
            .collect();
        let t60 = (!drops.is_empty()).then(|| t60_from_windows(crate::piano_study::median(&drops)));
        let pts: Vec<(f64, f64)> = takes
            .iter()
            .filter_map(|t| t.bands[b].0.map(|l| (t.velocity - REFERENCE_VELOCITY, l)))
            .collect();
        let level = match pts.len() {
            0 => None,
            1 => Some((pts[0].1, f64::NAN)),
            _ => Some(line(&pts)),
        };
        bands.push((level, t60.map(f64::log2)));
    }
    KeyBody { bands }
}

/// The body laws (fitted keys only).
#[derive(Clone, Debug)]
pub struct BodyLaws {
    pub level: Surface,
    pub velocity: Surface,
    pub t60: Surface,
    pub fits: [super::law::Fit; 3],
}

pub fn fit_laws(keys: &BTreeMap<u8, KeyBody>, roles: &BTreeMap<u8, Role>) -> Option<BodyLaws> {
    let fitted = |k: u8| roles.get(&k) == Some(&Role::Fitted);
    let obs = |get: &dyn Fn(&BandBody) -> Option<f64>| -> Vec<Obs> {
        keys.iter()
            .filter(|(k, _)| fitted(**k))
            .flat_map(|(k, kb)| {
                kb.bands.iter().enumerate().filter_map(move |(b, band)| {
                    get(band).filter(|v| v.is_finite()).map(|y| Obs {
                        key: f64::from(*k),
                        x: band_x(b),
                        y,
                        w: 1.0,
                    })
                })
            })
            .collect()
    };
    // Laws: the 50-500 ms level, its velocity slope, log2 T60.
    let (level, f1) = Surface::fit(
        &obs(&|b| b.0.map(|l| l.0)),
        super::fit::KEY_RANGE,
        X_RANGE,
        7,
        6,
    )?;
    let (velocity, f2) = Surface::fit(
        &obs(&|b| b.0.map(|l| l.1)),
        super::fit::KEY_RANGE,
        X_RANGE,
        7,
        6,
    )?;
    let (t60, f3) = Surface::fit(&obs(&|b| b.1), super::fit::KEY_RANGE, X_RANGE, 7, 6)?;
    Some(BodyLaws {
        level,
        velocity,
        t60,
        fits: [f1, f2, f3],
    })
}

/// Whether `hz` is within a quarter octave of a partial within 40 dB of
/// the strongest.
fn near_partial(hz: f64, partials: &[(f64, f64)]) -> bool {
    let top = partials
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    partials
        .iter()
        .any(|&(f, db)| db >= top - 40.0 && (hz / f).log2().abs() < 0.25)
}

/// A deterministic small offset (fraction of a third-octave) for a body mode.
fn jitter(key: u8, b: usize, j: usize) -> f64 {
    let mut h = (u32::from(key) << 16) ^ ((b as u32) << 4) ^ (j as u32) ^ 0x5bd1_e995;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (f64::from(h) / 4_294_967_296.0 - 0.5) * 0.25
}

/// The body modes of a key: in each band under its fundamental or free of
/// its partials, three modes carrying the band's power (a sinusoid of
/// amplitude A reads 1.5 A^2 in a band through the Hann analysis window).
pub fn bake_key(
    midi: u8,
    partials: &[(f64, f64)],
    measured: Option<&KeyBody>,
    laws: &BodyLaws,
    build: bool,
) -> Vec<Partial> {
    let kf = f64::from(midi);
    let mut out = Vec::new();
    let f0 = partials.first().map_or(0.0, |p| p.0);
    for b in 0..BANDS {
        let fc = third_octave_centres()[b];
        if !(fc * 2f64.powf(1.0 / 6.0) < f0 || partial_free(b, partials)) {
            continue;
        }
        let x = band_x(b);
        let own = measured.and_then(|m| m.bands.get(b));
        let (level, velocity) = match own.and_then(|o| o.0) {
            Some((l, v)) => (
                l,
                if v.is_finite() {
                    v
                } else {
                    laws.velocity.eval(kf, x)
                },
            ),
            None => (laws.level.eval(kf, x), laws.velocity.eval(kf, x)),
        };
        let t60 = own
            .and_then(|o| o.1)
            .unwrap_or_else(|| laws.t60.eval(kf, x))
            .exp2()
            .clamp(0.03, 2.0);
        // From the 50-500 ms mean back to the onset, at the T60 played.
        let onset = level - 10.0 * window_mean(t60, 0.05, 0.5).log10();
        let per_mode = onset - 10.0 * (1.5 * MODES_PER_BAND as f64).log10();
        if per_mode < -120.0 {
            continue;
        }
        for j in 0..MODES_PER_BAND {
            if out.len() == MAX_BODY {
                break;
            }
            let offset = (j as f64 - 1.0) / 9.0 + jitter(midi, b, j) / 3.0;
            let hz = fc * 2f64.powf(offset);
            // Not within a quarter octave of a strong partial: there it
            // would be heard (and read) as a second pitch.
            if near_partial(hz, partials) {
                continue;
            }
            // The ring builds as the strings feed the board (M3): a second
            // mode of opposite sign that dies within tens of milliseconds
            // leaves the ring a tenth of its level at the strike and whole
            // by 50 ms, where it was measured.
            out.push(Partial {
                hz: hz as f32,
                level_db: per_mode as f32,
                velocity_db: velocity.clamp(0.0, 120.0) as f32,
                modes: [
                    Mode {
                        detune_hz: 0.0,
                        t60: t60 as f32,
                        gain: 1.0,
                        phase: 0.0,
                    },
                    Mode {
                        detune_hz: 0.0,
                        t60: BUILD_T60.min(0.5 * t60) as f32,
                        gain: BUILD_GAIN as f32,
                        phase: std::f32::consts::PI,
                    },
                    Mode::default(),
                ],
                mode_count: if build { 2 } else { 1 },
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_drop_gives_back_its_t60() {
        for t in [0.1, 0.4, 1.5, 5.0] {
            let drop = 10.0 * (window_mean(t, 0.05, 0.5) / window_mean(t, 0.5, 3.0)).log10();
            assert!((t60_from_windows(drop) / t - 1.0).abs() < 1e-6);
        }
    }
}
