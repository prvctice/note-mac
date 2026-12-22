//! Bells (`note-bells`): demos and measurements.
//!
//! Claude cannot listen, so Bells is checked by numbers measured on renders
//! through the app's own engine path ([`render_phrase`]), against what the
//! real instruments and the best libraries do (see
//! `docs/instruments/bells.md`), and against the four built-ins it replaces
//! (`glass`, `vibraphone`, `ice`, and the signature `dream-glass`) on the
//! same phrase:
//!
//! - the partials of one note at the struck end and at the glass point
//!   (ratios to the fundamental: a vibraphone bar is tuned 1 : 4 : ~10, a
//!   free bar rings 1 : 2.756 : 5.404 : 8.933);
//! - T60 of the fundamental by key, with Decay at short, rest and long;
//! - the mallet: early spectral centroid and level from soft to hard
//!   mallet and from soft to hard playing;
//! - the motor: the tremolo's swing (dB) on the fundamental and on the
//!   fourth partial, its rate, and whether two notes started at different
//!   times share one rotation (they do on a vibraphone: one shaft);
//! - the damper: how far a struck note falls 30-80 ms after the key up;
//! - the range sweep the signature instruments use (pitch, loudness spread,
//!   velocity response, release click) and aliasing (48 vs 96 kHz).
//!
//! `run` writes the demos (each matched to -16 LUFS) and `index.md`,
//! `index.json` and `measurements.json` into a folder. Nothing is played.
use crate::analysis::{fft, integrated_loudness, true_peak_db};
use crate::render::Definition;
use crate::signature::{
    aliasing, dry, measure_notes, normalize, range_phrase, stereo, summarize, CEILING_DBTP,
    TARGET_LUFS,
};
use crate::{render_phrase, wav, Audio, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;

/// The Bells definition (`rust/instrument/suite/note-bells.json`).
pub const DEFINITION: &str = include_str!("../../instrument/suite/note-bells.json");
/// The macros and their resting (basement-tape) values, in order.
pub const MACROS: [&str; 5] = ["pad_x", "pad_y", "k1", "k2", "k3"];

/// The resting value of macro `name`.
pub fn default(name: &str) -> f64 {
    let doc: Value = serde_json::from_str(DEFINITION).expect("bells.json");
    doc["macros"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .and_then(|m| m["default"].as_f64())
        .unwrap_or(0.0)
}

fn mono(audio: &Audio) -> Vec<f64> {
    audio
        .left
        .iter()
        .zip(&audio.right)
        .map(|(l, r)| 0.5 * (f64::from(*l) + f64::from(*r)))
        .collect()
}
fn rms_db(x: &[f64], from: usize, to: usize) -> f64 {
    let to = to.min(x.len());
    if to <= from {
        return -200.0;
    }
    let p = x[from..to].iter().map(|v| v * v).sum::<f64>() / (to - from) as f64;
    10.0 * (p + 1e-20).log10()
}
fn spectrum(x: &[f64], from: usize, n: usize) -> Vec<f64> {
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, v) in re.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
        *v = x.get(from + i).copied().unwrap_or(0.0) * w;
    }
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}
fn centroid(x: &[f64], from: usize, to: usize, rate: f64) -> f64 {
    let n = (to - from).next_power_of_two();
    let p = spectrum(x, from, n);
    let bin = rate / n as f64;
    let (mut num, mut den) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate().skip(1) {
        num += k as f64 * bin * v;
        den += v;
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}
/// Least-squares amplitude of a sinusoid at `hz` over `x[from..to]`.
fn amplitude(x: &[f64], from: usize, to: usize, hz: f64, rate: f64) -> f64 {
    let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let to = to.min(x.len());
    for (n, y) in x.iter().enumerate().take(to).skip(from) {
        let (s, c) = (2.0 * PI * hz * n as f64 / rate).sin_cos();
        ss += s * s;
        sc += s * c;
        cc += c * c;
        ys += y * s;
        yc += y * c;
    }
    let det = ss * cc - sc * sc;
    if det.abs() < 1e-12 {
        return 0.0;
    }
    let a = (ys * cc - yc * sc) / det;
    let b = (yc * ss - ys * sc) / det;
    a.hypot(b)
}
fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}

/// `json` with the macros set as the phrase's controls (a definition's
/// own defaults stay for the rest).
pub fn with_macros(mut phrase: Value, macros: &[(&str, f64)]) -> Value {
    let mut map = serde_json::Map::new();
    for (k, v) in macros {
        map.insert((*k).to_owned(), json!(v));
    }
    phrase["controls"]["macros"] = Value::Object(map);
    phrase
}
/// The definition without its environment (the attitude stays: the motor
/// lives there).
fn without_environment(json: &str) -> String {
    let mut value: Value = serde_json::from_str(json).expect("bells.json");
    value.as_object_mut().unwrap().remove("environment");
    value.to_string()
}
fn render(definition: &Definition, phrase: &Value, options: &Options) -> Result<Audio, String> {
    Ok(render_phrase(definition, &Phrase::from_value(phrase)?, options)?.audio)
}

// ---------------------------------------------------------------------------
// The demo phrases (times in seconds)

fn note(key: i32, velocity: f64, start: f64, duration: f64) -> Value {
    json!({"key": key, "velocity": velocity, "start": (start * 1e4).round() / 1e4, "duration": duration})
}

/// A slow ballad at 72 bpm: rolled two-hand voicings (Fmaj9, Em7, Dm9,
/// G13sus) under a melody that climbs to the top of a vibraphone's range,
/// pedalled through each chord, then a held chord to let the motor turn
/// and the bloom open.
pub fn ballad() -> Value {
    let beat = 60.0 / 72.0;
    let chords: [&[i32]; 4] = [
        &[53, 60, 64, 67, 69],
        &[52, 59, 62, 67],
        &[50, 57, 60, 64, 65],
        &[55, 60, 62, 65, 69],
    ];
    let melody: [&[(i32, f64, f64)]; 4] = [
        &[(76, 1.0, 1.0), (77, 2.0, 0.5), (79, 2.5, 1.5)],
        &[(81, 0.5, 1.0), (79, 1.5, 0.5), (76, 2.0, 2.0)],
        &[
            (74, 0.0, 1.0),
            (77, 1.0, 0.5),
            (81, 1.5, 0.5),
            (84, 2.0, 2.0),
        ],
        &[
            (86, 0.5, 0.5),
            (84, 1.0, 0.5),
            (81, 1.5, 1.0),
            (79, 2.5, 1.5),
        ],
    ];
    let mut notes = Vec::new();
    let mut pedal = Vec::new();
    for (bar, chord) in chords.iter().enumerate() {
        let at = bar as f64 * 4.0 * beat;
        for (i, k) in chord.iter().enumerate() {
            notes.push(note(
                *k,
                0.42 + 0.04 * i as f64,
                at + 0.03 * i as f64,
                3.6 * beat,
            ));
        }
        for (i, &(k, b, d)) in melody[bar].iter().enumerate() {
            let v = 0.6 + 0.08 * ((i + bar) % 3) as f64;
            notes.push(note(k, v, at + b * beat, d * beat * 0.95));
        }
        pedal.push(json!({"down": at + 0.01, "up": at + 4.0 * beat - 0.04}));
    }
    let end = 16.0 * beat;
    for (i, k) in [41, 57, 64, 69, 72, 76].iter().enumerate() {
        notes.push(note(*k, 0.5 + 0.03 * i as f64, end + 0.04 * i as f64, 5.0));
    }
    json!({"notes": notes, "pedal": pedal, "tail": 5.0})
}

/// A short motif repeated five times with one knob stepping 0, 0.25, 0.5,
/// 0.75, 1 at each repetition (the other macros at rest).
pub fn sweep(knob: &str) -> Value {
    let beat = 60.0 / 88.0;
    let motif: [(i32, f64, f64, f64); 6] = [
        (60, 0.0, 0.55, 1.0),
        (64, 0.0, 0.5, 1.0),
        (67, 1.0, 0.65, 0.5),
        (72, 1.5, 0.75, 0.5),
        (76, 2.0, 0.85, 1.5),
        (71, 3.5, 0.6, 0.5),
    ];
    let span = 5.0 * beat;
    let mut notes = Vec::new();
    let mut automation = Vec::new();
    for step in 0..5 {
        let at = step as f64 * span;
        automation.push(json!({"at": (at - 0.05).max(0.0), "macros": {knob: step as f64 * 0.25}}));
        for (k, b, v, d) in motif {
            notes.push(note(k, v, at + b * beat, d * beat));
        }
    }
    let mut phrase = json!({"notes": notes, "tail": 4.0, "automation": automation});
    phrase = with_macros(phrase, &[(knob, 0.0)]);
    phrase
}

// ---------------------------------------------------------------------------
// Measurements

/// The strongest spectral peaks of a held note 20-220 ms after its onset,
/// as ratios to its fundamental with levels relative to the strongest.
pub fn partials(
    definition: &Definition,
    macros: &[(&str, f64)],
    key: f64,
    options: &Options,
) -> Result<Value, String> {
    let phrase = with_macros(
        json!({"notes": [{"key": key, "velocity": 1.0, "start": 0.0, "duration": 1.0}], "tail": 0.2}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    // 170 ms at 48 kHz: the short upper modes are still sounding.
    let n = (0.17 * rate) as usize;
    let n = n.next_power_of_two();
    let p = spectrum(&x, (0.01 * rate) as usize, n);
    let db: Vec<f64> = p.iter().map(|v| 10.0 * (v + 1e-30).log10()).collect();
    let top = db.iter().cloned().fold(f64::MIN, f64::max);
    let bin = rate / n as f64;
    let f0 = hz(key);
    let reach = 6;
    let mut peaks: Vec<(f64, f64)> = (reach..db.len() - reach)
        .filter(|&k| db[k] > top - 50.0 && (k - reach..=k + reach).all(|j| db[j] <= db[k]))
        .map(|k| (k as f64 * bin / f0, db[k] - top))
        .collect();
    peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    peaks.truncate(6);
    peaks.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    Ok(Value::Array(
        peaks
            .iter()
            .map(|(r, d)| json!({"ratio": (r * 1000.0).round() / 1000.0, "db": round1(*d)}))
            .collect(),
    ))
}

/// T60 of the fundamental of `key` (struck at 0.7 and held 12 s): the
/// slope of its amplitude between 5 and 35 dB under its peak, extended to
/// 60 dB.
pub fn t60(
    definition: &Definition,
    macros: &[(&str, f64)],
    key: f64,
    options: &Options,
) -> Result<f64, String> {
    let phrase = with_macros(
        json!({"notes": [{"key": key, "velocity": 0.7, "start": 0.0, "duration": 12.0}], "tail": 0.1}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let f0 = hz(key);
    let hop = (0.05 * rate) as usize;
    let win = ((rate / f0) * 8.0).max(0.02 * rate) as usize;
    let env: Vec<f64> = (0..(x.len().saturating_sub(win)) / hop)
        .map(|i| 20.0 * (amplitude(&x, i * hop, i * hop + win, f0, rate) + 1e-12).log10())
        .collect();
    let peak = env.iter().cloned().fold(f64::MIN, f64::max);
    let start = env.iter().position(|v| *v > peak - 0.5).unwrap_or(0);
    let a = env
        .iter()
        .skip(start)
        .position(|v| *v < peak - 5.0)
        .map(|i| i + start);
    let b = env
        .iter()
        .skip(start)
        .position(|v| *v < peak - 35.0)
        .map(|i| i + start);
    Ok(match (a, b) {
        (Some(a), Some(b)) if b > a => 60.0 * (b - a) as f64 * 0.05 / 30.0,
        (Some(a), None) => {
            // Did not fall 35 dB in 12 s: extend the measured slope.
            let last = env.len() - 1;
            let fall = env[a] - env[last];
            if fall > 1.0 {
                60.0 * (last - a) as f64 * 0.05 / fall
            } else {
                f64::INFINITY
            }
        }
        _ => f64::NAN,
    })
}

/// The motor on a held note: the tremolo's swing (dB, detrended) on the
/// fundamental and on the fourth partial over 0.5-2.5 s, and its rate.
pub fn motor(
    definition: &Definition,
    macros: &[(&str, f64)],
    key: f64,
    options: &Options,
) -> Result<Value, String> {
    let phrase = with_macros(
        json!({"notes": [{"key": key, "velocity": 0.8, "start": 0.0, "duration": 3.0}], "tail": 0.1}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let f0 = hz(key);
    // The fundamental over 0.5-2.5 s; the fourth partial, which dies
    // sooner, over 0.1-0.7 s.
    let swing = |partial: f64, from: f64, seconds: f64| -> (f64, f64) {
        let hop = (0.01 * rate) as usize;
        let win = (0.02 * rate) as usize;
        let from = (from * rate) as usize;
        let count = (seconds * rate) as usize / hop;
        let env: Vec<f64> = (0..count)
            .map(|i| {
                let at = from + i * hop;
                20.0 * (amplitude(&x, at, at + win, f0 * partial, rate) + 1e-12).log10()
            })
            .collect();
        // Remove the decay: a least-squares line.
        let n = env.len() as f64;
        let mx = (n - 1.0) / 2.0;
        let my = env.iter().sum::<f64>() / n;
        let sxy: f64 = env
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 - mx) * (y - my))
            .sum();
        let sxx: f64 = (0..env.len()).map(|i| (i as f64 - mx).powi(2)).sum();
        let slope = sxy / sxx;
        let flat: Vec<f64> = env
            .iter()
            .enumerate()
            .map(|(i, y)| y - my - slope * (i as f64 - mx))
            .collect();
        let hi = flat.iter().cloned().fold(f64::MIN, f64::max);
        let lo = flat.iter().cloned().fold(f64::MAX, f64::min);
        // The rate: upward zero crossings of the detrended envelope, as
        // whole cycles between the first and the last (interpolated), so
        // the reading is not quantized to the window (half a hertz over
        // two seconds) and does not depend on where the swing's phase
        // falls at the window's edges.
        let crossings: Vec<f64> = flat
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
            .map(|(i, w)| i as f64 + w[0] / (w[0] - w[1]))
            .collect();
        let rate_hz = match (crossings.first(), crossings.last()) {
            (Some(first), Some(last)) if crossings.len() > 1 => {
                (crossings.len() - 1) as f64 / ((last - first) * hop as f64 / rate)
            }
            _ => 0.0,
        };
        (hi - lo, rate_hz)
    };
    let (fundamental, rate_hz) = swing(1.0, 0.5, 2.0);
    let (fourth, _) = swing(4.0, 0.1, 0.6);
    Ok(
        json!({"key": key, "fundamental_swing_db": round1(fundamental), "fourth_partial_swing_db": round1(fourth), "rate_hz": round1(rate_hz)}),
    )
}

/// Do two notes started 0.29 s apart share the tremolo's phase (one shaft)?
/// F4 starts at 0 and C5 at 0.29 s in one render (the bus is running for
/// both); each one's detrended amplitude envelope over 1.0-2.6 s is fitted
/// with a sinusoid at the tremolo's rate. Returns their phase difference
/// in cycles, folded to 0..0.5 (0: one rotation; a voice LFO that restarts
/// at each onset gives frac(0.29 * rate)).
pub fn shared_phase(
    definition: &Definition,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<f64, String> {
    let phrase = with_macros(
        json!({"notes": [{"key": 65, "velocity": 0.8, "start": 0.0, "duration": 3.0},
                         {"key": 72, "velocity": 0.8, "start": 0.29, "duration": 2.71}], "tail": 0.1}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let hop = (0.005 * rate) as usize;
    let win = (0.02 * rate) as usize;
    let (from, to) = ((1.0 * rate) as usize, (2.6 * rate) as usize);
    let envelope = |key: f64| -> Vec<f64> {
        let raw: Vec<f64> = (from..to)
            .step_by(hop)
            .map(|at| 20.0 * (amplitude(&x, at, at + win, hz(key), rate) + 1e-12).log10())
            .collect();
        let n = raw.len() as f64;
        let mx = (n - 1.0) / 2.0;
        let my = raw.iter().sum::<f64>() / n;
        let sxy: f64 = raw
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 - mx) * (y - my))
            .sum();
        let sxx: f64 = (0..raw.len()).map(|i| (i as f64 - mx).powi(2)).sum();
        raw.iter()
            .enumerate()
            .map(|(i, y)| y - my - sxy / sxx * (i as f64 - mx))
            .collect()
    };
    let a = envelope(65.0);
    let b = envelope(72.0);
    let seconds = (to - from) as f64 / rate;
    let lfo = a.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / seconds;
    if lfo <= 0.0 {
        return Ok(f64::NAN);
    }
    let phase = |e: &[f64]| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in e.iter().enumerate() {
            let t = i as f64 * hop as f64 / rate;
            s += v * (2.0 * PI * lfo * t).sin();
            c += v * (2.0 * PI * lfo * t).cos();
        }
        s.atan2(c)
    };
    let d = ((phase(&b) - phase(&a)) / (2.0 * PI)).rem_euclid(1.0);
    Ok(round2(d.min(1.0 - d)))
}

/// The early (0-60 ms) centroid and peak level of key 72 at velocity `v`.
pub fn strike(
    definition: &Definition,
    macros: &[(&str, f64)],
    v: f64,
    options: &Options,
) -> Result<(f64, f64), String> {
    let phrase = with_macros(
        json!({"notes": [{"key": 72, "velocity": v, "start": 0.0, "duration": 0.8}], "tail": 0.2}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let onset = x.iter().position(|s| s.abs() > 1e-5).unwrap_or(0);
    let c = centroid(&x, onset, onset + (0.06 * rate) as usize, rate);
    let peak = (0..60)
        .map(|i| {
            rms_db(
                &x,
                onset + i * (rate * 0.001) as usize,
                onset + (i + 2) * (rate * 0.001) as usize,
            )
        })
        .fold(f64::MIN, f64::max);
    Ok((c, peak))
}

/// The partials' level 30-80 ms after the key up against the 50 ms before,
/// for a struck note released after 0.6 s (the damper).
pub fn damper(
    definition: &Definition,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<f64, String> {
    let phrase = with_macros(
        json!({"notes": [{"key": 65, "velocity": 0.8, "start": 0.0, "duration": 0.6}], "tail": 1.0}),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let onset = x.iter().position(|s| s.abs() > 1e-5).unwrap_or(0);
    let up = onset + (0.6 * rate) as usize;
    let ms = |s: f64| (s * rate) as usize;
    Ok(round1(
        rms_db(&x, up + ms(0.03), up + ms(0.08)) - rms_db(&x, up - ms(0.05), up),
    ))
}

/// Everything measured, as JSON.
pub fn measure(options: &Options) -> Result<Value, String> {
    let full = Definition::Json(DEFINITION.to_owned());
    let voice = Definition::Json(dry(DEFINITION));
    let attitude = Definition::Json(without_environment(DEFINITION));
    let compiled = full.compile().map_err(|e| e.to_string())?;
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let at = |changes: &[(&str, f64)]| -> Vec<(&'static str, f64)> {
        MACROS
            .iter()
            .map(|m| {
                (
                    *m,
                    changes
                        .iter()
                        .find(|(n, _)| n == m)
                        .map_or(default(m), |c| c.1),
                )
            })
            .collect()
    };
    let keys = [53u8, 60, 67, 74, 81, 89, 96];
    let range = |macros: &[(&str, f64)]| -> Result<Value, String> {
        let phrase = range_phrase(&keys, &[0.3, 0.65, 1.0], 1.0);
        let mut value = json!({"notes": phrase.notes.iter().map(|n| json!({"key": n.key, "velocity": n.velocity, "start": n.start, "duration": n.duration})).collect::<Vec<_>>(), "tail": 1.0});
        value = with_macros(value, macros);
        let phrase = Phrase::from_value(&value)?;
        let notes = measure_notes(&render_phrase(&voice, &phrase, options)?.audio, &phrase);
        let cents: Vec<f64> = notes
            .iter()
            .filter(|n| n.velocity == 0.65)
            .map(|n| round1(1200.0 * n.harmonic_stretch[0].log2()))
            .collect();
        let mut s = summarize(&notes);
        s["pitch_cents_by_key"] = json!(cents);
        Ok(s)
    };
    let mut points = serde_json::Map::new();
    for (name, macros) in [
        ("rest", rest.clone()),
        ("struck", at(&[("pad_x", 0.0)])),
        ("glass", at(&[("pad_x", 0.36)])),
        ("bloom", at(&[("pad_x", 1.0)])),
    ] {
        points.insert(name.into(), range(&macros)?);
    }
    let t60s = |macros: &[(&str, f64)]| -> Result<Value, String> {
        let mut v = Vec::new();
        for key in [53.0, 65.0, 77.0, 89.0] {
            v.push(json!({"key": key, "t60_s": round1(t60(&voice, macros, key, options)?)}));
        }
        Ok(Value::Array(v))
    };
    let mut strikes = Vec::new();
    for k1 in [0.0, 0.5, 1.0] {
        let m = at(&[("k1", k1)]);
        let (soft_c, soft_l) = strike(&voice, &m, 0.3, options)?;
        let (hard_c, hard_l) = strike(&voice, &m, 1.0, options)?;
        strikes.push(json!({"mallet": k1, "centroid_soft_hz": soft_c.round(), "centroid_hard_hz": hard_c.round(),
            "velocity_brightness_ratio": round2(hard_c / soft_c), "velocity_level_db": round1(hard_l - soft_l)}));
    }
    let vib = Definition::from_arg("vibraphone")?;
    let mut out = json!({
        "id": "note-bells",
        "voice_cost_units": compiled.cost(),
        "voice_budget_units": note_instrument::cost::MAX_VOICE,
        "bus_cost_units": compiled.chain().map(|c| c.cost()),
        "bus_budget_units": note_instrument::chain::bus_cost::MAX_BUS,
        "macros": rest.iter().map(|(k, v)| json!({"name": k, "default": v})).collect::<Vec<_>>(),
        "range": Value::Object(points),
        "partials": {
            "struck": partials(&voice, &at(&[("pad_x", 0.0)]), 60.0, options)?,
            "glass": partials(&voice, &at(&[("pad_x", 0.36)]), 60.0, options)?,
            "bloom": partials(&voice, &at(&[("pad_x", 1.0)]), 60.0, options)?,
            "built_in_vibraphone": partials(&vib, &[], 60.0, options)?,
        },
        "t60": {
            "rest": t60s(&rest)?,
            "decay_short": t60s(&at(&[("k2", 0.0)]))?,
            "decay_long": t60s(&at(&[("k2", 1.0)]))?,
            "bloom": t60s(&at(&[("pad_x", 1.0)]))?,
        },
        "mallet": strikes,
        "motor": {
            "struck": motor(&attitude, &at(&[("pad_x", 0.0)]), 65.0, options)?,
            "struck_low": motor(&attitude, &at(&[("pad_x", 0.0)]), 53.0, options)?,
            "rest": motor(&attitude, &rest, 65.0, options)?,
            "struck_shimmer": motor(&attitude, &at(&[("pad_x", 0.0), ("pad_y", 1.0)]), 65.0, options)?,
            "built_in_vibraphone": motor(&vib, &[], 65.0, options)?,
            "shared_phase_offset_cycles": shared_phase(&attitude, &at(&[("pad_x", 0.0)]), options)?,
            "built_in_vibraphone_phase_offset_cycles": shared_phase(&vib, &[], options)?,
        },
        "damper_db": {
            "struck": damper(&voice, &at(&[("pad_x", 0.0)]), options)?,
            "rest": damper(&voice, &rest, options)?,
            "bloom": damper(&voice, &at(&[("pad_x", 1.0)]), options)?,
            "built_in_vibraphone": damper(&vib, &[], options)?,
        },
        "aliasing_db": round1(aliasing(&voice, 96, options)?),
    });
    let mut peers = serde_json::Map::new();
    for peer in PEERS {
        let definition = peer_definition(peer)?;
        let voice = match &definition {
            Definition::Json(j) => Definition::Json(dry(j)),
            other => other.clone(),
        };
        let phrase = range_phrase(&keys, &[0.3, 0.65, 1.0], 1.0);
        let notes = measure_notes(&render_phrase(&voice, &phrase, options)?.audio, &phrase);
        peers.insert(
            (*peer).into(),
            json!({"summary": summarize(&notes), "damper_db": damper(&voice, &[], options)?}),
        );
    }
    out["peers"] = Value::Object(peers);
    Ok(out)
}

/// The four sounds Bells replaces.
pub const PEERS: [&str; 4] = ["vibraphone", "glass", "ice", "dream-glass"];
fn peer_definition(id: &str) -> Result<Definition, String> {
    match note_instrument::signature(id) {
        Some(json) => Ok(Definition::Json(json.to_owned())),
        None => Definition::from_arg(id),
    }
}

// ---------------------------------------------------------------------------
// Demos

struct Demo {
    file: String,
    title: String,
    gain_db: f64,
    true_peak_db: f64,
    correlation: f64,
    side_to_mid_db: f64,
}
fn render_demo(
    out: &Path,
    name: &str,
    title: &str,
    definition: &Definition,
    phrase: &Value,
    options: &Options,
) -> Result<Demo, String> {
    let audio = render(definition, phrase, options)?;
    integrated_loudness(&audio.left, &audio.right, f64::from(audio.rate)).ok_or("silent render")?;
    let (audio, gain_db) = normalize(&audio)?;
    let file = format!("{name}.wav");
    std::fs::write(
        out.join(&file),
        wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
    )
    .map_err(|e| format!("{file}: {e}"))?;
    let (correlation, side_to_mid_db) = stereo(&audio);
    Ok(Demo {
        file,
        title: title.to_owned(),
        gain_db,
        true_peak_db: true_peak_db(&audio.left, &audio.right),
        correlation,
        side_to_mid_db,
    })
}

/// Render every demo and the measurements into `out`.
pub fn run(out: &Path, options: &Options, progress: impl Fn(&str)) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let full = Definition::Json(DEFINITION.to_owned());
    let mut demos = Vec::new();
    let mut push = |demo: Demo| {
        progress(&demo.file);
        demos.push(demo);
    };
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    push(render_demo(
        out,
        "01-bells-default",
        "The ballad at rest (the basement-tape position)",
        &full,
        &with_macros(ballad(), &rest),
        options,
    )?);
    for (i, (x, y, label)) in [
        (
            0.0,
            0.0,
            "struck, close: a dry vibraphone, motor turning, a little worn",
        ),
        (1.0, 0.0, "bloom, close: the glass pad, intimate"),
        (
            0.0,
            1.0,
            "struck, shimmer: vibraphone with a faster motor and chorus",
        ),
        (1.0, 1.0, "bloom, shimmer: the full dream-glass bloom"),
    ]
    .iter()
    .enumerate()
    {
        let mut m = rest.clone();
        m[0].1 = *x;
        m[1].1 = *y;
        push(render_demo(
            out,
            &format!("02-corner-{}-x{x}-y{y}", i + 1),
            &format!("The ballad, pad {label}"),
            &full,
            &with_macros(ballad(), &m),
            options,
        )?);
    }
    push(render_demo(
        out,
        "03-glass-point",
        "The ballad at pad x 0.36: celesta and glass bars, no motor",
        &full,
        &with_macros(ballad(), &[("pad_x", 0.36)]),
        options,
    )?);
    for (i, (knob, label)) in [
        ("pad_x", "struck to bloom"),
        ("pad_y", "close to shimmer"),
        ("k1", "Mallet, soft to hard"),
        ("k2", "Decay, short to long"),
        ("k3", "Space, room to hall"),
    ]
    .iter()
    .enumerate()
    {
        push(render_demo(
            out,
            &format!("04-sweep-{}-{knob}", i + 1),
            &format!("One motif five times, {label} (0, 0.25, 0.5, 0.75, 1)"),
            &full,
            &sweep(knob),
            options,
        )?);
    }
    for (i, peer) in PEERS.iter().enumerate() {
        let definition = peer_definition(peer)?;
        push(render_demo(
            out,
            &format!("05-replaces-{}-{peer}", i + 1),
            &format!("The same ballad on the old {peer}, for A/B"),
            &definition,
            &ballad(),
            options,
        )?);
    }
    let measured = measure(options)?;
    progress("measured");
    let index = json!({
        "target_lufs": TARGET_LUFS, "ceiling_dbtp": CEILING_DBTP,
        "format": "24-bit PCM stereo WAV, 48 kHz",
        "demos": demos.iter().map(|d| json!({"file": d.file, "title": d.title, "gain_db": round1(d.gain_db),
            "true_peak_dbtp": round1(d.true_peak_db), "stereo_correlation": round2(d.correlation),
            "side_to_mid_db": round1(d.side_to_mid_db)})).collect::<Vec<_>>(),
    });
    let write = |name: &str, text: String| {
        std::fs::write(out.join(name), text).map_err(|e| format!("{name}: {e}"))
    };
    write("index.json", serde_json::to_string_pretty(&index).unwrap())?;
    write(
        "measurements.json",
        serde_json::to_string_pretty(&measured).unwrap(),
    )?;
    let mut md = String::from(
        "# Bells: demos\n\nEach file is matched to -16 LUFS (quieter only where a peak would pass -1 dBTP), \
         rendered offline and silently through the app's own renderer at 48 kHz. `05-replaces-*` play the \
         same ballad on the sounds Bells replaces.\n\n| file | what plays | true peak | L/R correlation | side/mid |\n| --- | --- | ---: | ---: | ---: |\n",
    );
    for d in &demos {
        md += &format!(
            "| `{}` | {} | {:.1} dBTP | {:.2} | {:.1} dB |\n",
            d.file, d.title, d.true_peak_db, d.correlation, d.side_to_mid_db
        );
    }
    md += "\n## Measured\n\n```json\n";
    md += &serde_json::to_string_pretty(&measured).unwrap();
    md += "\n```\n";
    write("index.md", md)
}
