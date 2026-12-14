//! The stock suite's Organ and Waves: demos and measurements.
//!
//! ```sh
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml \
//!   --example organ_waves -- <out dir>
//! ```
//!
//! Renders every demo (the default, each pad corner, the Leslie's wind-up
//! and wind-down, the drawbar journey, a sweep of each knob, and the old
//! built-in on the same phrase for an A/B), each matched to -16 LUFS
//! (quieter only where a peak would pass -1 dBTP), as 24-bit WAVs, and
//! writes `index.md` and `measurements.json`: what a musician would compare
//! against the reference instruments. Nothing is played.
use note_instrument_lab::analysis::{fft, integrated_loudness, true_peak_db};
use note_instrument_lab::signature::{normalize, stereo};
use note_instrument_lab::{render_phrase, wav, Audio, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::TAU;
use std::path::Path;

const ORGAN: &str = include_str!("../../instrument/suite/note-organ.json");
const WAVES: &str = include_str!("../../instrument/suite/note-waves.json");

fn organ() -> Definition {
    Definition::Json(ORGAN.to_owned())
}
fn waves() -> Definition {
    Definition::Json(WAVES.to_owned())
}
fn builtin(id: &str) -> Definition {
    Definition::from_arg(id).unwrap()
}
fn note(key: i32, velocity: f64, start: f64, duration: f64) -> Value {
    json!({"key": key, "velocity": velocity, "start": start, "duration": duration})
}
fn phrase(notes: Vec<Value>, macros: Value, automation: Value, tail: f64) -> Phrase {
    let mut p = json!({"notes": notes, "tail": tail, "automation": automation});
    if macros.as_object().is_some_and(|m| !m.is_empty()) {
        p["controls"] = json!({ "macros": macros });
    }
    Phrase::from_value(&p).unwrap()
}
fn render(d: &Definition, p: &Phrase) -> Audio {
    render_phrase(d, p, &Options::default())
        .unwrap_or_else(|e| panic!("render: {e}"))
        .audio
}

// ---------------------------------------------------------------------------
// Phrases

/// A slow gospel-blues comp in F: left-hand roots, right-hand chords with
/// a few grace slides and a held turnaround (about 13 s at 72 bpm).
fn organ_comp() -> Vec<Value> {
    let b = 60.0 / 72.0;
    let mut n = Vec::new();
    // (beat, chord, beats)
    let chords: [(f64, &[i32], f64); 9] = [
        (0.0, &[65, 69, 72, 75], 1.5),
        (1.5, &[65, 69, 72, 75], 0.5),
        (2.0, &[65, 70, 74, 77], 2.0),
        (4.0, &[65, 69, 72, 75], 1.5),
        (5.5, &[67, 70, 74, 77], 0.5),
        (6.0, &[68, 72, 75, 79], 2.0),
        (8.0, &[70, 74, 77, 80], 2.0),
        (10.0, &[69, 72, 76, 79], 2.0),
        (12.0, &[65, 69, 72, 75], 3.5),
    ];
    for (beat, keys, beats) in chords {
        for (i, k) in keys.iter().enumerate() {
            n.push(note(*k, 0.8, beat * b + 0.006 * i as f64, beats * b - 0.04));
        }
    }
    let bass: [(f64, i32, f64); 8] = [
        (0.0, 41, 2.0),
        (2.0, 46, 2.0),
        (4.0, 41, 2.0),
        (6.0, 44, 2.0),
        (8.0, 46, 2.0),
        (10.0, 48, 2.0),
        (12.0, 41, 3.5),
        (15.5, 41, 0.0),
    ];
    for (beat, k, beats) in bass {
        if beats > 0.0 {
            n.push(note(k, 0.8, beat * b, beats * b - 0.05));
        }
    }
    // A blues lick on top (8th notes) over the IV.
    for (i, k) in [84, 87, 89, 90, 89, 87, 84, 82].iter().enumerate() {
        n.push(note(*k, 0.8, (2.0 + 0.25 * i as f64) * b, 0.22 * b));
    }
    n
}
/// One chord held (the Leslie demo), struck at 0.
fn held_chord(keys: &[i32], seconds: f64) -> Vec<Value> {
    keys.iter().map(|k| note(*k, 0.8, 0.0, seconds)).collect()
}
/// Chords re-struck every `every` seconds, `count` times.
fn struck(keys: &[i32], every: f64, length: f64, count: usize) -> Vec<Value> {
    (0..count)
        .flat_map(|i| {
            keys.iter()
                .map(move |k| note(*k, 0.8, i as f64 * every, length))
        })
        .collect()
}
/// Slow pad chords: Fmaj9, Dm9, Bbmaj7#11, C6/9, each 4 s, overlapping.
fn pad_chords(velocity: f64) -> Vec<Value> {
    let chords: [&[i32]; 4] = [
        &[41, 53, 57, 60, 64, 67],
        &[38, 50, 57, 60, 64, 65],
        &[46, 50, 57, 62, 64, 69],
        &[48, 52, 57, 62, 64, 67],
    ];
    let mut n = Vec::new();
    for (i, c) in chords.iter().enumerate() {
        for (j, k) in c.iter().enumerate() {
            n.push(note(*k, velocity, i as f64 * 4.0 + 0.03 * j as f64, 4.3));
        }
    }
    n
}

// ---------------------------------------------------------------------------
// Measurement helpers

fn mono(a: &Audio) -> Vec<f64> {
    a.left
        .iter()
        .zip(&a.right)
        .map(|(l, r)| 0.5 * f64::from(l + r))
        .collect()
}
fn channel(a: &Audio, c: usize) -> Vec<f64> {
    let x = if c == 0 { &a.left } else { &a.right };
    x.iter().map(|v| f64::from(*v)).collect()
}
fn slice(x: &[f64], rate: f64, from: f64, to: f64) -> Vec<f64> {
    let a = ((from * rate) as usize).min(x.len());
    let b = ((to * rate) as usize).min(x.len());
    x[a..b].to_vec()
}
fn db(x: f64) -> f64 {
    10.0 * x.max(1e-30).log10()
}
/// A 4th-order band (two RBJ biquads each side) applied to `x`.
fn band(x: &[f64], rate: f64, low: f64, high: f64) -> Vec<f64> {
    use note_dsp::biquad::{Biquad, Coefficients, Kind};
    let f = |kind, hz| {
        Biquad::new(
            Coefficients::rbj(kind, rate, hz, std::f64::consts::FRAC_1_SQRT_2, 0.0).unwrap(),
        )
    };
    let mut stages = Vec::new();
    if low > 0.0 {
        stages.push(f(Kind::Highpass, low));
        stages.push(f(Kind::Highpass, low));
    }
    if high > 0.0 {
        stages.push(f(Kind::Lowpass, high));
        stages.push(f(Kind::Lowpass, high));
    }
    x.iter()
        .map(|v| {
            let mut y = *v as f32;
            for s in &mut stages {
                y = s.process(y);
            }
            f64::from(y)
        })
        .collect()
}
/// RMS in windows of `window` seconds.
fn envelope(x: &[f64], rate: f64, window: f64) -> Vec<f64> {
    let n = (window * rate) as usize;
    x.chunks_exact(n)
        .map(|w| (w.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt())
        .collect()
}
/// The amplitude modulation's rate (Hz) in each second-long window of an
/// envelope sampled at `env_rate`, hopping 0.1 s: the strongest peak of
/// the envelope's spectrum between `lo` and `hi` Hz.
fn modulation_rate(env: &[f64], env_rate: f64, lo: f64, hi: f64) -> Vec<(f64, f64)> {
    let n = 1024usize; // zero-padded
    let w = env_rate as usize; // one second
    let hop = (0.1 * env_rate) as usize;
    let mut out = Vec::new();
    let mut start = 0;
    while start + w <= env.len() {
        let seg = &env[start..start + w];
        let mean = seg.iter().sum::<f64>() / w as f64;
        let mut re = vec![0.0; n];
        let mut im = vec![0.0; n];
        for (i, v) in seg.iter().enumerate() {
            let hann = 0.5 - 0.5 * (TAU * i as f64 / w as f64).cos();
            re[i] = (v - mean) * hann;
        }
        fft(&mut re, &mut im);
        let bin = env_rate / n as f64;
        let (mut best, mut at) = (0.0, 0.0);
        for k in ((lo / bin) as usize)..=((hi / bin) as usize).min(n / 2 - 1) {
            let p = re[k] * re[k] + im[k] * im[k];
            if p > best {
                best = p;
                // Parabolic interpolation of the peak.
                let (a, b, c) = (
                    (re[k - 1].powi(2) + im[k - 1].powi(2)).sqrt(),
                    p.sqrt(),
                    (re[k + 1].powi(2) + im[k + 1].powi(2)).sqrt(),
                );
                let d = 0.5 * (a - c) / (a - 2.0 * b + c);
                at = (k as f64 + d) * bin;
            }
        }
        out.push(((start + w / 2) as f64 / env_rate, at));
        start += hop;
    }
    out
}
/// The first time (s) after `after` the modulation rate passes `level`
/// (rising when `up`), held for three windows.
fn crossing(rates: &[(f64, f64)], after: f64, level: f64, up: bool) -> Option<f64> {
    let ok = |r: f64| if up { r >= level } else { r <= level };
    rates
        .windows(3)
        .find(|w| w[0].0 >= after && w.iter().all(|(_, r)| ok(*r)))
        .map(|w| w[0].0)
}
fn peak_to_trough_db(env: &[f64]) -> f64 {
    let mut sorted: Vec<f64> = env.iter().copied().filter(|v| *v > 0.0).collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let lo = sorted[sorted.len() / 50];
    let hi = sorted[sorted.len() - 1 - sorted.len() / 50];
    20.0 * (hi / lo).log10()
}
fn std(x: &[f64]) -> f64 {
    let m = x.iter().sum::<f64>() / x.len() as f64;
    (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}
fn centroid(x: &[f64], rate: f64) -> f64 {
    let n = x.len().next_power_of_two().min(1 << 16);
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, v) in x.iter().take(n).enumerate() {
        re[i] = v * (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos());
    }
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..n / 2 {
        let p = re[k] * re[k] + im[k] * im[k];
        num += p * k as f64 * rate / n as f64;
        den += p;
    }
    num / den.max(1e-30)
}
/// The share (dB) of a steady note's power that is not at the expected
/// partials (`ratios` times `hz`, each +-3 bins): distortion and
/// intermodulation.
fn off_partial_db(x: &[f64], rate: f64, partials: &[f64]) -> f64 {
    let n = 1 << 15;
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, v) in x.iter().take(n).enumerate() {
        re[i] = v * (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos());
    }
    fft(&mut re, &mut im);
    let bin = rate / n as f64;
    let (mut on, mut off) = (0.0, 0.0);
    for k in (40.0 / bin) as usize..n / 2 {
        let p = re[k] * re[k] + im[k] * im[k];
        let f = k as f64 * bin;
        if partials.iter().any(|h| (f - h).abs() <= 3.0 * bin) {
            on += p;
        } else {
            off += p;
        }
    }
    db(off / on.max(1e-30))
}
fn lufs(a: &Audio) -> f64 {
    integrated_loudness(&a.left, &a.right, f64::from(a.rate)).unwrap_or(f64::NAN)
}
fn hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}
fn round(x: f64, places: i32) -> f64 {
    let s = 10f64.powi(places);
    (x * s).round() / s
}

// ---------------------------------------------------------------------------
// Demos

struct Demo {
    file: String,
    what: String,
    definition: Definition,
    phrase: Phrase,
}
fn demos() -> Vec<Demo> {
    let mut v = Vec::new();
    let mut add = |file: &str, what: &str, d: Definition, p: Phrase| {
        v.push(Demo {
            file: file.into(),
            what: what.into(),
            definition: d,
            phrase: p,
        })
    };
    let none = json!({});
    let empty = json!([]);
    let comp = organ_comp;
    add("organ-01-default.wav", "Organ at rest (the basement-tape position): a slow gospel-blues comp in F with a lick on top", organ(), phrase(comp(), none.clone(), empty.clone(), 2.5));
    for (x, y, name) in [
        (0.0, 0.0, "soft-slow"),
        (1.0, 0.0, "full-slow"),
        (0.0, 1.0, "soft-fast"),
        (1.0, 1.0, "full-fast"),
    ] {
        add(
            &format!("organ-02-pad-{name}.wav"),
            &format!(
                "Pad corner: drawbars {x} (soft flute to full gospel), rotor {y} (slow to fast)"
            ),
            organ(),
            phrase(comp(), json!({"pad_x": x, "pad_y": y}), empty.clone(), 2.5),
        );
    }
    add(
        "organ-03-leslie-ramp.wav",
        "A held F7 chord: rotor slow, pushed fast at 2 s (the horn gets there in under a second, the drum in about five), back to slow at 9 s",
        organ(),
        phrase(
            held_chord(&[41, 53, 57, 60, 63, 65], 16.0),
            json!({"pad_y": 0.0}),
            json!([{"at": 2.0, "macros": {"pad_y": 1.0}}, {"at": 9.0, "macros": {"pad_y": 0.0}}]),
            2.0,
        ),
    );
    add(
        "organ-04-drawbar-journey.wav",
        "The pad across, a chord every 1.2 s: flute ballad, soft trio, the jazz three, blues, full gospel",
        organ(),
        phrase(
            struck(&[53, 57, 60, 65], 1.2, 1.1, 11),
            json!({"pad_x": 0.0}),
            json!((1..11).map(|i| json!({"at": i as f64 * 1.2 - 0.05, "macros": {"pad_x": i as f64 / 10.0}})).collect::<Vec<_>>()),
            2.0,
        ),
    );
    for (knob, label) in [("k1", "Percussion"), ("k2", "Drive"), ("k3", "Room")] {
        add(
            &format!("organ-05-knob-{}.wav", label.to_lowercase()),
            &format!("{label} swept 0, 0.25, 0.5, 0.75, 1 (two chord stabs and a lick at each)"),
            organ(),
            knob_phrase(knob),
        );
    }
    add(
        "organ-06-built-in-organ.wav",
        "The same comp on the old built-in Organ (Original registration, slow cabinet), for A/B",
        builtin("organ"),
        phrase(comp(), none.clone(), empty.clone(), 2.5),
    );
    add(
        "organ-06-built-in-organ-gospel.wav",
        "The same comp on the old built-in Organ, Gospel registration",
        builtin("organ"),
        {
            let mut p = phrase(comp(), none.clone(), empty.clone(), 2.5);
            p.controls.variation = Some("gospel".into());
            p
        },
    );

    add(
        "waves-01-default.wav",
        "Waves at rest (the basement-tape position): four slow chords, Fmaj9, Dm9, Bbmaj7#11, C6/9",
        waves(),
        phrase(pad_chords(0.6), none.clone(), empty.clone(), 6.0),
    );
    for (x, y, name) in [
        (0.0, 0.0, "warm-still"),
        (1.0, 0.0, "glowing-still"),
        (0.0, 1.0, "warm-evolving"),
        (1.0, 1.0, "glowing-evolving"),
    ] {
        add(
            &format!("waves-02-pad-{name}.wav"),
            &format!("Pad corner: glow {x} (warm to glowing), motion {y} (still to evolving)"),
            waves(),
            phrase(
                pad_chords(0.6),
                json!({"pad_x": x, "pad_y": y}),
                empty.clone(),
                6.0,
            ),
        );
    }
    add(
        "waves-03-one-chord-evolving.wav",
        "One Fmaj9 held 14 s at motion 1: how it moves without being touched",
        waves(),
        phrase(
            held_chord(&[41, 53, 57, 60, 64, 67], 14.0),
            json!({"pad_y": 1.0}),
            empty.clone(),
            6.0,
        ),
    );
    for (knob, label) in [("k1", "Swell"), ("k2", "Drift"), ("k3", "Space")] {
        add(
            &format!("waves-04-knob-{}.wav", label.to_lowercase()),
            &format!("{label} swept 0, 0.5, 1 (the chord progression's first two chords at each)"),
            waves(),
            waves_knob_phrase(knob),
        );
    }
    add(
        "waves-05-velocity.wav",
        "The same chord soft (0.25), medium (0.6) and hard (1.0): brighter and fuller as you dig in",
        waves(),
        Phrase::from_value(&json!({
            "notes": velocity_notes(),
            "tail": 4.0
        })).unwrap(),
    );
    add(
        "waves-06-built-in-waves.wav",
        "The same four chords on the old built-in Waves, for A/B",
        builtin("waves"),
        phrase(pad_chords(0.6), none, empty, 6.0),
    );
    v
}
fn velocity_notes() -> Vec<Value> {
    [0.25, 0.6, 1.0]
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            [53, 57, 60, 64]
                .iter()
                .map(move |k| note(*k, *v, i as f64 * 4.0, 3.5))
        })
        .collect()
}
/// Two stabs and a short lick at each of five knob values.
fn knob_phrase(knob: &str) -> Phrase {
    let mut notes = Vec::new();
    let mut automation = Vec::new();
    for i in 0..5 {
        let t = i as f64 * 2.6;
        automation.push(json!({"at": (t - 0.05).max(0.0), "macros": {knob: i as f64 / 4.0}}));
        for (j, k) in [53, 57, 60, 63].iter().enumerate() {
            notes.push(note(*k, 0.8, t + 0.005 * j as f64, 0.35));
            notes.push(note(*k, 0.8, t + 0.6 + 0.005 * j as f64, 0.8));
        }
        for (j, k) in [72, 75, 77, 79].iter().enumerate() {
            notes.push(note(*k, 0.8, t + 1.5 + 0.18 * j as f64, 0.15));
        }
    }
    phrase(notes, json!({knob: 0.0}), json!(automation), 2.5)
}
fn waves_knob_phrase(knob: &str) -> Phrase {
    let mut notes = Vec::new();
    let mut automation = Vec::new();
    for i in 0..3 {
        let t = i as f64 * 9.0;
        automation.push(json!({"at": (t - 0.5).max(0.0), "macros": {knob: i as f64 / 2.0}}));
        for (c, keys) in [[41, 53, 57, 60, 64, 67], [38, 50, 57, 60, 64, 65]]
            .iter()
            .enumerate()
        {
            for (j, k) in keys.iter().enumerate() {
                notes.push(note(*k, 0.6, t + 4.0 * c as f64 + 0.03 * j as f64, 3.6));
            }
        }
    }
    phrase(notes, json!({knob: 0.0}), json!(automation), 6.0)
}

// ---------------------------------------------------------------------------
// Measurements

fn measure_organ() -> Value {
    let rate = 48000.0;
    let mut m = serde_json::Map::new();
    // The Leslie's wind-up and wind-down: modulation rate of the horn band
    // (1.5-4 kHz) and the drum band (100-500 Hz) of a held chord.
    let ramp = render(
        &organ(),
        &phrase(
            held_chord(&[53, 57, 60, 65, 69, 72], 22.0),
            json!({"pad_y": 0.0, "k2": 0.0, "k3": 0.0, "pad_x": 0.75}),
            json!([{"at": 3.0, "macros": {"pad_y": 1.0}}, {"at": 13.0, "macros": {"pad_y": 0.0}}]),
            1.0,
        ),
    );
    let x = channel(&ramp, 0);
    let env_rate = 200.0;
    let horn = modulation_rate(
        &envelope(&band(&x, rate, 1500.0, 4000.0), rate, 1.0 / env_rate),
        env_rate,
        0.4,
        9.0,
    );
    let drum = modulation_rate(
        &envelope(&band(&x, rate, 100.0, 450.0), rate, 1.0 / env_rate),
        env_rate,
        0.4,
        9.0,
    );
    let at = |r: &[(f64, f64)], t: f64| {
        r.iter()
            .min_by(|a, b| (a.0 - t).abs().partial_cmp(&(b.0 - t).abs()).unwrap())
            .unwrap()
            .1
    };
    let (horn_fast, drum_fast) = (at(&horn, 12.0), at(&drum, 12.0));
    let (horn_slow, drum_slow) = (at(&horn, 21.0), at(&drum, 21.0));
    let up = |r: &[(f64, f64)], fast: f64, slow: f64| {
        crossing(r, 3.0, slow + 0.9 * (fast - slow), true).map(|t| round(t - 3.0, 2))
    };
    let down = |r: &[(f64, f64)], fast: f64, slow: f64| {
        crossing(r, 13.0, slow + 0.1 * (fast - slow), false).map(|t| round(t - 13.0, 2))
    };
    m.insert(
        "leslie".into(),
        json!({
            "horn_hz": {"slow": round(horn_slow, 2), "fast": round(horn_fast, 2)},
            "drum_hz": {"slow": round(drum_slow, 2), "fast": round(drum_fast, 2)},
            "seconds_to_90_percent_up": {"horn": up(&horn, horn_fast, horn_slow), "drum": up(&drum, drum_fast, drum_slow)},
            "seconds_to_90_percent_down": {"horn": down(&horn, horn_fast, horn_slow), "drum": down(&drum, drum_fast, drum_slow)},
            "note": "rates read from the amplitude modulation of the horn (1.5-4 kHz) and drum (100-450 Hz) bands, one-second windows: the times include about half a window of smearing",
        }),
    );
    // Beating depth and stereo at slow and fast, against the old cabinet.
    let chord = |d: Definition, macros: Value| {
        render(
            &d,
            &phrase(
                held_chord(&[53, 57, 60, 65, 69, 72], 8.0),
                macros,
                json!([]),
                0.5,
            ),
        )
    };
    let mut cab = serde_json::Map::new();
    for (name, audio) in [
        (
            "new_slow",
            chord(
                organ(),
                json!({"pad_y": 0.0, "k2": 0.0, "k3": 0.0, "pad_x": 0.75}),
            ),
        ),
        (
            "new_fast",
            chord(
                organ(),
                json!({"pad_y": 1.0, "k2": 0.0, "k3": 0.0, "pad_x": 0.75}),
            ),
        ),
        ("old_slow", chord(builtin("organ"), json!({}))),
    ] {
        let x = channel(&audio, 0);
        let horn = envelope(
            &slice(&band(&x, rate, 1500.0, 4000.0), rate, 2.0, 8.0),
            rate,
            0.01,
        );
        let drum = envelope(
            &slice(&band(&x, rate, 100.0, 450.0), rate, 2.0, 8.0),
            rate,
            0.01,
        );
        let held = Audio {
            rate: audio.rate,
            left: audio.left[(2.0 * rate) as usize..(8.0 * rate) as usize].to_vec(),
            right: audio.right[(2.0 * rate) as usize..(8.0 * rate) as usize].to_vec(),
        };
        let (correlation, side) = stereo(&held);
        cab.insert(
            name.into(),
            json!({
                "horn_band_beating_db": round(peak_to_trough_db(&horn), 1),
                "drum_band_beating_db": round(peak_to_trough_db(&drum), 1),
                "lr_correlation": round(correlation, 2),
                "side_to_mid_db": round(side, 1),
            }),
        );
    }
    m.insert("cabinet".into(), Value::Object(cab));
    // Key click: the loudest millisecond above 2.5 kHz in the first 6 ms
    // of a note against the note's steady level (the jazz three, no
    // percussion, dry room), over six presses.
    let click = |d: Definition, macros: Value, variation: Option<&str>| {
        let mut levels = Vec::new();
        for press in 0..6 {
            let mut p = phrase(
                vec![note(60, 0.8, 0.1 + 0.013 * press as f64, 0.6)],
                macros.clone(),
                json!([]),
                0.3,
            );
            p.controls.variation = variation.map(str::to_owned);
            let a = render(&d, &p);
            let hp = band(&mono(&a), rate, 2500.0, 0.0);
            let e = envelope(&hp, rate, 0.001);
            let full = envelope(&mono(&a), rate, 0.001);
            // Onset: the first millisecond 40 dB over the start.
            let onset = full.iter().position(|v| *v > 1e-5).unwrap_or(0);
            let attack = e[onset..onset + 6].iter().cloned().fold(0.0, f64::max);
            let steady = full[onset + 200..onset + 400].iter().sum::<f64>() / 200.0;
            levels.push(20.0 * (attack / steady.max(1e-12)).log10());
        }
        let mean = levels.iter().sum::<f64>() / levels.len() as f64;
        json!({"click_above_2_5_khz_db_re_note": round(mean, 1), "press_to_press_spread_db": round(std(&levels), 2)})
    };
    m.insert(
        "key_click".into(),
        json!({
            "new": click(organ(), json!({"pad_x": 0.5, "k1": 0.0, "k2": 0.0, "k3": 0.0, "pad_y": 0.0}), None),
            "old_jazz": click(builtin("organ"), json!({}), Some("jazz")),
            "old_original": click(builtin("organ"), json!({}), None),
        }),
    );
    // Drive: the power off the drawbars' partials (distortion and
    // intermodulation) for one note and a four-note chord, at each drive.
    let mut drive = serde_json::Map::new();
    for k2 in [0.0, 0.4, 1.0] {
        let one = render(
            &organ(),
            &phrase(
                vec![note(57, 0.8, 0.0, 2.0)],
                json!({"pad_x": 0.0, "k1": 0.0, "k2": k2, "k3": 0.0, "pad_y": 0.0, }),
                json!([]),
                0.2,
            ),
        );
        let f = hz(57.0);
        let x = slice(&mono(&one), rate, 0.8, 1.6);
        let single = off_partial_db(&x, rate, &[f, 2.0 * f]);
        let keys = [57.0, 60.0, 64.0, 67.0];
        let chord = render(
            &organ(),
            &phrase(
                keys.iter()
                    .map(|k| note(*k as i32, 0.8, 0.0, 2.0))
                    .collect(),
                json!({"pad_x": 0.0, "k1": 0.0, "k2": k2, "k3": 0.0, "pad_y": 0.0}),
                json!([]),
                0.2,
            ),
        );
        let partials: Vec<f64> = keys.iter().flat_map(|k| [hz(*k), 2.0 * hz(*k)]).collect();
        let x = slice(&mono(&chord), rate, 0.8, 1.6);
        let four = off_partial_db(&x, rate, &partials);
        drive.insert(format!("k2={k2}"), json!({"one_note_off_partial_db": round(single, 1), "four_notes_off_partial_db": round(four, 1)}));
    }
    m.insert("drive".into(), Value::Object(drive));
    // The journey: loudness and brightness of the same chord across the pad.
    let mut journey = Vec::new();
    for x in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let a = render(
            &organ(),
            &phrase(
                held_chord(&[53, 57, 60, 65], 2.0),
                json!({"pad_x": x, "k3": 0.0}),
                json!([]),
                0.3,
            ),
        );
        journey.push(json!({"pad_x": x, "lufs": round(lufs(&a), 1), "centroid_hz": round(centroid(&slice(&mono(&a), rate, 0.5, 1.8), rate), 0)}));
    }
    m.insert("drawbar_journey".into(), json!(journey));
    // Percussion: how long the third harmonic rings, from 30 ms after the
    // onset (past the key click) to 20 and 40 dB down: the band's power
    // with the percussion minus without it, the cabinet bypassed (its
    // beating would cross the thresholds early).
    let mut perc = serde_json::Map::new();
    let third = |d: Definition, macros: Value| {
        let mut p = phrase(vec![note(60, 0.8, 0.0, 2.5)], macros, json!([]), 0.2);
        if matches!(d, Definition::Json(_)) {
            p.controls.parameters = vec![("body.cabinet.mix".into(), 0.0)];
        }
        let a = render(&d, &p);
        let f = 3.0 * hz(60.0);
        envelope(&band(&mono(&a), rate, f * 0.9, f * 1.1), rate, 0.005)
    };
    let rings = |with: &[f64], without: &[f64]| {
        let onset = with.iter().position(|v| *v > 1e-5).unwrap_or(0);
        let p: Vec<f64> = with
            .iter()
            .zip(without)
            .map(|(a, b)| (a * a - b * b).max(0.0))
            .collect();
        let start = onset + 6;
        let level = p[start];
        let fall = |by: f64| {
            p[start..]
                .iter()
                .position(|v| *v < level * by)
                .map(|i| round(i as f64 * 0.005 + 0.03, 2))
        };
        json!({"third_harmonic_to_minus_20_db_s": fall(1e-2), "to_minus_40_db_s": fall(1e-4)})
    };
    let dry = |k1: f64| json!({"pad_x": 0.0, "k1": k1, "k2": 0.0, "k3": 0.0});
    let without = third(organ(), dry(0.0));
    for k1 in [0.2, 0.5, 1.0] {
        perc.insert(
            format!("new_k1={k1}"),
            rings(&third(organ(), dry(k1)), &without),
        );
    }
    // The old Organ: percussion on its first key, Original registration;
    // without it, the same note played legato under a held key.
    let old_with = third(builtin("organ"), json!({}));
    let old_without = {
        let p = phrase(
            vec![note(64, 0.8, 0.0, 3.0), note(60, 0.8, 0.5, 2.5)],
            json!({}),
            json!([]),
            0.2,
        );
        let a = render(&builtin("organ"), &p);
        let f = 3.0 * hz(60.0);
        let e = envelope(&band(&mono(&a), rate, f * 0.9, f * 1.1), rate, 0.005);
        e[100..].to_vec()
    };
    perc.insert("old".into(), rings(&old_with, &old_without));
    m.insert("percussion".into(), Value::Object(perc));
    Value::Object(m)
}

fn measure_waves() -> Value {
    let rate = 48000.0;
    let mut m = serde_json::Map::new();
    // Movement: the held chord's brightness and loudness over 3-11 s.
    let held = |d: Definition, macros: Value| {
        render(
            &d,
            &phrase(
                held_chord(&[41, 53, 57, 60, 64, 67], 12.0),
                macros,
                json!([]),
                1.0,
            ),
        )
    };
    let mut movement = serde_json::Map::new();
    for (name, audio) in [
        ("old", held(builtin("waves"), json!({}))),
        ("new_default", held(waves(), json!({}))),
        ("new_still", held(waves(), json!({"pad_y": 0.0, "k2": 0.0}))),
        ("new_evolving", held(waves(), json!({"pad_y": 1.0}))),
    ] {
        let x = mono(&audio);
        let upper = band(&x, rate, 1000.0, 6000.0);
        let mut cents = Vec::new();
        let mut loud = Vec::new();
        let mut top = Vec::new();
        let w = (0.25 * rate) as usize;
        let mut t = 3.0;
        while t + 0.25 <= 11.0 {
            let seg = slice(&x, rate, t, t + 0.25);
            let up = slice(&upper, rate, t, t + 0.25);
            cents.push(centroid(&seg, rate).log2());
            loud.push(db(seg.iter().map(|v| v * v).sum::<f64>() / w as f64));
            top.push(db(up.iter().map(|v| v * v).sum::<f64>()
                / seg.iter().map(|v| v * v).sum::<f64>().max(1e-30)));
            t += 0.25;
        }
        let part = Audio {
            rate: audio.rate,
            left: audio.left[(3.0 * rate) as usize..(11.0 * rate) as usize].to_vec(),
            right: audio.right[(3.0 * rate) as usize..(11.0 * rate) as usize].to_vec(),
        };
        let (correlation, side) = stereo(&part);
        let l = channel(&part, 0);
        let r = channel(&part, 1);
        let balance: Vec<f64> = envelope(&l, rate, 0.25)
            .iter()
            .zip(envelope(&r, rate, 0.25))
            .map(|(a, b)| 20.0 * (a / b).log10())
            .collect();
        movement.insert(
            name.into(),
            json!({
                "brightness_motion_octaves": round(std(&cents), 3),
                "upper_band_motion_db": round(std(&top), 2),
                "loudness_motion_db": round(std(&loud), 2),
                "image_motion_db": round(std(&balance), 2),
                "lr_correlation": round(correlation, 2),
                "side_to_mid_db": round(side, 1),
            }),
        );
    }
    m.insert("held_chord_3_to_11_s".into(), Value::Object(movement));
    // Response: brightness of the first half second, hard against soft.
    let one = |d: Definition, v: f64, macros: Value| {
        render(
            &d,
            &phrase(vec![note(60, v, 0.0, 3.0)], macros, json!([]), 3.0),
        )
    };
    let response = |d: &dyn Fn() -> Definition, macros: Value| {
        let soft = one(d(), 0.25, macros.clone());
        let hard = one(d(), 1.0, macros);
        let c = |a: &Audio| centroid(&slice(&mono(a), rate, 0.3, 1.0), rate);
        json!({"brightness_hard_over_soft": round(c(&hard) / c(&soft), 2), "level_hard_over_soft_db": round(lufs(&hard) - lufs(&soft), 1)})
    };
    m.insert("velocity".into(), json!({"old": response(&|| builtin("waves"), json!({})), "new": response(&waves, json!({}))}));
    // Swell: 10-90 % rise of a single note; bloom: brightness at 0.5 s and 3 s.
    let rise = |a: &Audio| {
        let e = envelope(&mono(a), rate, 0.01);
        let peak = e[..300].iter().cloned().fold(0.0, f64::max);
        let a10 = e.iter().position(|v| *v >= 0.1 * peak).unwrap() as f64 * 0.01;
        let a90 = e.iter().position(|v| *v >= 0.9 * peak).unwrap() as f64 * 0.01;
        round(a90 - a10, 2)
    };
    let bloom = |a: &Audio| {
        let early = centroid(&slice(&mono(a), rate, 0.3, 0.7), rate);
        let late = centroid(&slice(&mono(a), rate, 2.6, 3.0), rate);
        round((late / early).log2(), 2)
    };
    let mut swell = serde_json::Map::new();
    let old = one(builtin("waves"), 0.6, json!({}));
    swell.insert(
        "old".into(),
        json!({"rise_10_90_s": rise(&old), "bloom_octaves_0_5_to_3_s": bloom(&old)}),
    );
    for (name, macros) in [
        ("new_k1=0", json!({"k1": 0.0})),
        ("new_default", json!({})),
        ("new_k1=1", json!({"k1": 1.0})),
        ("new_glow=1", json!({"pad_x": 1.0})),
    ] {
        let a = one(waves(), 0.6, macros);
        swell.insert(
            name.into(),
            json!({"rise_10_90_s": rise(&a), "bloom_octaves_0_5_to_3_s": bloom(&a)}),
        );
    }
    m.insert("swell_and_bloom".into(), Value::Object(swell));
    // Depth: how long the tail takes to fall 40 dB after the key up.
    let tail = |a: &Audio, up: f64| {
        let e = envelope(&mono(a), rate, 0.02);
        let at = (up / 0.02) as usize;
        let start = e[at];
        e[at..]
            .iter()
            .position(|v| *v < start * 0.01)
            .map(|i| round(i as f64 * 0.02, 2))
    };
    let mut depth = serde_json::Map::new();
    depth.insert(
        "old".into(),
        json!(tail(&one(builtin("waves"), 0.6, json!({})), 3.0)),
    );
    for k3 in [0.0, 0.45, 1.0] {
        depth.insert(
            format!("new_k3={k3}"),
            json!(tail(
                &render(
                    &waves(),
                    &phrase(
                        vec![note(60, 0.6, 0.0, 3.0)],
                        json!({"k3": k3}),
                        json!([]),
                        9.0
                    )
                ),
                3.0
            )),
        );
    }
    m.insert("tail_seconds_to_minus_40_db".into(), Value::Object(depth));
    Value::Object(m)
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: organ_waves <out dir>");
    let out = Path::new(&out);
    std::fs::create_dir_all(out).unwrap();
    let mut rows = Vec::new();
    let mut index = Vec::new();
    for demo in demos() {
        let audio = render(&demo.definition, &demo.phrase);
        let before = lufs(&audio);
        let (normalized, gain) = normalize(&audio).unwrap();
        let (correlation, side) = stereo(&normalized);
        let peak = true_peak_db(&normalized.left, &normalized.right);
        std::fs::write(
            out.join(&demo.file),
            wav::encode_pcm24(normalized.rate, &normalized.left, &normalized.right),
        )
        .unwrap();
        eprintln!("{}: {before:.1} LUFS, gain {gain:.1} dB", demo.file);
        rows.push(format!(
            "| `{}` | {} | {:.1} LUFS | {:.1} dBTP | {:.2} | {:.1} dB |",
            demo.file, demo.what, before, peak, correlation, side
        ));
        index.push(json!({"file": demo.file, "what": demo.what, "lufs_before": round(before, 1), "true_peak_dbtp": round(peak, 1), "lr_correlation": round(correlation, 2), "side_to_mid_db": round(side, 1)}));
    }
    eprintln!("measuring the Organ");
    let organ = measure_organ();
    eprintln!("measuring Waves");
    let waves = measure_waves();
    let measurements = json!({"organ": organ, "waves": waves});
    std::fs::write(
        out.join("measurements.json"),
        serde_json::to_string_pretty(&measurements).unwrap(),
    )
    .unwrap();
    std::fs::write(
        out.join("index.json"),
        serde_json::to_string_pretty(&json!(index)).unwrap(),
    )
    .unwrap();
    let md = format!(
        "# Organ and Waves demos\n\nEach file is matched to -16 LUFS (quieter only where a peak would pass -1 dBTP). \"Before\" is the render's own loudness.\n\n| file | what plays | before | true peak | L/R correlation | side/mid |\n| --- | --- | ---: | ---: | ---: | ---: |\n{}\n\n## Measurements\n\n```json\n{}\n```\n",
        rows.join("\n"),
        serde_json::to_string_pretty(&measurements).unwrap()
    );
    std::fs::write(out.join("index.md"), md).unwrap();
}
