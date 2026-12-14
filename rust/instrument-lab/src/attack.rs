//! The front of a note: one measure of how hard a note starts, used for the
//! stock suite's velocity-to-attack response and its rest sound (the
//! owner, on his export `runaway05`: "there's no way to fix the attack on
//! some of these ... if I want to edit that note later in post").
//!
//! One note through the app's engine path ([`crate::render::render`]: the
//! shared renderer and voice controllers, the bus, attitude and room; the
//! recording tap, before the master strip and the output limiter), held
//! [`HOLD`] seconds, read on the mono mix `(L + R) / 2` from its onset
//! `t0`, the first sample above -40 dB of the note's peak sample (where
//! the note is heard: from -80 dB a slow pad's first 30 ms were mostly the
//! tape's hiss):
//!
//! - **envelope**: the RMS over one period of the note (at least 1 ms),
//!   centred on each sample;
//! - **(a) onset**: the envelope's peak in the first 150 ms against the
//!   sustain, the RMS from 300 to 500 ms (dB). How far the front of the
//!   note stands out of the note;
//! - **(b) rise**: from the envelope's first crossing of 10 % of that peak
//!   to its first crossing of 90 % (ms);
//! - **(c) brightness**: the spectral centroid (Hz) of the first 30 ms
//!   (Hann, from `t0`), and that against the centroid of 30 ms at 300 ms
//!   (octaves): how much brighter the strike is than the note;
//! - **(d) level**: the RMS of the first second (dBFS).
//!
//! Velocities are the app's 0..1 (MIDI velocity / 127); the computer keys
//! send [`COMPUTER_KEYS`] (`pitch::note_velocity`, source 1).
use crate::analysis::{db_power, fft};
use crate::render::{default_samples, render, Definition};
use crate::Phrase;
use serde_json::{json, Map, Value};

/// The velocity the Mac's computer keys play (`note_velocity(1, _)`).
pub const COMPUTER_KEYS: f64 = 0.7;
/// The velocities a table reads: MIDI 127, 96, 64, 32 and the computer keys.
pub const TABLE: [(&str, f64); 5] = [
    ("127", 1.0),
    ("96", 96.0 / 127.0),
    ("64", 64.0 / 127.0),
    ("32", 32.0 / 127.0),
    ("keys", COMPUTER_KEYS),
];
/// How long the measured note is held (seconds).
pub const HOLD: f64 = 1.2;

/// The front of one note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    /// (a) The envelope's peak in the first 150 ms over the sustain (dB).
    pub onset_db: f64,
    /// (b) 10-90 % rise of the envelope (ms).
    pub rise_ms: f64,
    /// (c) Spectral centroid of the first 30 ms (Hz).
    pub bright_hz: f64,
    /// (c) The first 30 ms's centroid over the sustain's (octaves).
    pub bright_oct: f64,
    /// (d) RMS of the first second (dBFS).
    pub level_db: f64,
}

/// Measure the note in `left`/`right` (one note of fundamental `hz`).
pub fn measure(left: &[f32], right: &[f32], rate: f64, hz: f64) -> Attack {
    let x: Vec<f64> = left
        .iter()
        .zip(right)
        .map(|(l, r)| 0.5 * (f64::from(*l) + f64::from(*r)))
        .collect();
    let top = x.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let t0 = x.iter().position(|s| s.abs() > top * 1e-2).unwrap_or(0);
    let at = |s: f64| t0 + (s * rate) as usize;
    // the envelope: RMS over one period (>= 1 ms), centred
    let w = ((rate / hz).max(0.001 * rate)).round() as usize;
    let mut cum = vec![0.0f64; x.len() + 1];
    for (i, s) in x.iter().enumerate() {
        cum[i + 1] = cum[i] + s * s;
    }
    let env = |i: usize| -> f64 {
        let a = i.saturating_sub(w / 2);
        let b = (a + w).min(x.len());
        ((cum[b] - cum[a]) / (b - a).max(1) as f64).sqrt()
    };
    let end = at(0.15).min(x.len());
    let (mut peak, mut peak_at) = (0.0f64, t0);
    for i in t0..end {
        let e = env(i);
        if e > peak {
            peak = e;
            peak_at = i;
        }
    }
    let ms = |a: usize, b: usize| -> f64 {
        let (a, b) = (a.min(x.len()), b.min(x.len()));
        (cum[b] - cum[a]) / (b - a).max(1) as f64
    };
    let sustain = ms(at(0.3), at(0.5));
    let onset_db = db_power(peak * peak) - db_power(sustain);
    let first = |f: f64| (t0..=peak_at).find(|&i| env(i) >= f * peak).unwrap_or(peak_at);
    let rise_ms = (first(0.9) as f64 - first(0.1) as f64) / rate * 1000.0;
    let c0 = centroid(&x, at(0.0), (0.03 * rate) as usize, rate);
    let c1 = centroid(&x, at(0.3), (0.03 * rate) as usize, rate);
    Attack {
        onset_db,
        rise_ms,
        bright_hz: c0,
        bright_oct: (c0 / c1.max(1.0)).log2(),
        level_db: db_power(ms(at(0.0), at(1.0))),
    }
}

/// Spectral centroid (Hz, magnitude-weighted, 20 Hz-20 kHz) of `n` samples
/// from `start` under a Hann window, zero-padded to 8192.
fn centroid(x: &[f64], start: usize, n: usize, rate: f64) -> f64 {
    let size = 8192usize.max(n.next_power_of_two());
    let mut re = vec![0.0; size];
    let mut im = vec![0.0; size];
    for i in 0..n {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        re[i] = x.get(start + i).copied().unwrap_or(0.0) * w;
    }
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..size / 2 {
        let f = k as f64 * rate / size as f64;
        if !(20.0..=20000.0).contains(&f) {
            continue;
        }
        let m = re[k].hypot(im[k]);
        num += f * m;
        den += m;
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

/// The phrase one measured note plays: `key` at `velocity`, held [`HOLD`]
/// seconds, at `macros` (the definition's rest controls where omitted).
pub fn phrase(key: f64, velocity: f64, macros: &[(&str, f64)]) -> Result<Phrase, String> {
    let m: Map<String, Value> = macros.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
    Phrase::from_value(&json!({
        "notes": [{"key": key, "velocity": velocity, "start": 0.0, "duration": HOLD}],
        "controls": {"macros": m},
        "tail": 0.6
    }))
}

/// Render `definition` playing `key` at `velocity` (and `macros`) through
/// the app's engine path and measure its front.
pub fn note(
    definition: &Definition,
    key: f64,
    velocity: f64,
    macros: &[(&str, f64)],
) -> Result<Attack, String> {
    let r = render(definition, &phrase(key, velocity, macros)?, &default_samples())?;
    let hz = 440.0 * 2f64.powf((key - 69.0) / 12.0);
    Ok(measure(&r.left, &r.right, f64::from(r.rate), hz))
}

/// A stock instrument's measured keys: its middle, low and high.
/// `id` may be a definition's path (its file named for the instrument).
pub fn keys(id: &str) -> [f64; 3] {
    if id.contains("note-bass") {
        [40.0, 28.0, 52.0]
    } else {
        [60.0, 36.0, 84.0]
    }
}
