//! Piano (`note-piano`): demos and measurements.
//!
//! Claude cannot listen, so the Piano is checked by numbers measured on
//! renders through the app's own engine path ([`render_phrase`]) against
//! what the best sampled and modelled pianos do (see
//! `docs/rust/STOCK-PIANO.md`), and against the built-ins it replaces
//! (`lofi` = Felt, `piano` = Grand piano, the signature `bedroom-felt`):
//!
//! - **velocity**: loudness and early brightness at 39 velocities on one
//!   key; the largest step between neighbouring velocities (a layer seam)
//!   and whether both rise steadily;
//! - **repetition**: the same key struck five times alike; how similar each
//!   strike's first 150 ms is to the first strike (1.0 is a machine gun);
//! - **damper**: how far a held note falls 30-80 ms and 250-350 ms after the
//!   key up, by key (the top octave and a half has no dampers on a piano);
//! - **key-up and hammer noise**: energy under 1.5 kHz in the 40 ms after
//!   the key up against a note-off without the mechanics;
//! - **pedal halo**: a staccato note with the pedal down, the energy that is
//!   not at the note's own partials 0.5-2 s later (the open strings);
//! - **stereo across the keyboard**: each note's left/right balance;
//! - the range sweep the signature instruments use.
//!
//! `run` writes the demos (each matched to -16 LUFS), `index.md`,
//! `index.json` and `measurements.json` into a folder. Nothing is played.
use crate::analysis::fft;
use crate::render::Definition;
use crate::signature::{dry, measure_notes, normalize, range_phrase, stereo, summarize};
use crate::{render_phrase, wav, Audio, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;

/// The Piano definition (`rust/instrument/suite/note-piano.json`).
pub const DEFINITION: &str = include_str!("../../instrument/suite/note-piano.json");
/// The Piano as it was first delivered (November 5, version 1), for A/B.
pub const DEFINITION_V1: &str = include_str!("../data/note-piano-v1.json");
/// The sampled Piano (version 2) the resonator Piano (version 3) replaced,
/// for A/B.
pub const DEFINITION_V2: &str = include_str!("../data/note-piano-v2.json");
/// The player controls, in order.
pub const MACROS: [&str; 5] = ["pad_x", "pad_y", "k1", "k2", "k3"];

/// The resting value of macro `name`.
pub fn default(name: &str) -> f64 {
    let doc: Value = serde_json::from_str(DEFINITION).expect("note-piano.json");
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
fn power(x: &[f64], from: usize, to: usize) -> f64 {
    let to = to.min(x.len());
    if to <= from {
        return 1e-30;
    }
    x[from..to].iter().map(|v| v * v).sum::<f64>() / (to - from) as f64 + 1e-30
}
fn db(p: f64) -> f64 {
    10.0 * p.log10()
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
fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
fn hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}
fn note(key: f64, velocity: f64, start: f64, duration: f64) -> Value {
    json!({"key": key, "velocity": velocity, "start": (start * 1e4).round() / 1e4, "duration": duration})
}

/// `phrase` with the macros set as its controls.
pub fn with_macros(mut phrase: Value, macros: &[(&str, f64)]) -> Value {
    let mut map = serde_json::Map::new();
    for (k, v) in macros {
        map.insert((*k).to_owned(), json!(v));
    }
    phrase["controls"]["macros"] = Value::Object(map);
    phrase
}
fn render(definition: &Definition, phrase: &Value, options: &Options) -> Result<Audio, String> {
    let phrase = Phrase::from_value(phrase)?;
    Ok(render_phrase(definition, &phrase, options)?.audio)
}
/// The Piano dry (its own attitude and environment removed), with macros.
pub fn piano_dry() -> Definition {
    Definition::Json(dry(DEFINITION))
}
/// `json` without its per-strike variation (to see the layer seams alone).
pub fn steady(json: &str) -> String {
    let mut value: Value = serde_json::from_str(json).expect("a definition");
    if let Some(src) = value["voice"]["sources"][0].as_object_mut() {
        src.remove("variation");
    }
    value.to_string()
}
/// `json` without its environment (the attitude stays: the open strings
/// live there).
pub fn without_environment(json: &str) -> String {
    let mut value: Value = serde_json::from_str(json).expect("a definition");
    value.as_object_mut().unwrap().remove("environment");
    value.to_string()
}
/// A JSON definition or a built-in id.
pub fn builtin(id: &str) -> Definition {
    if let Some(signature) = note_instrument::signature(id) {
        return Definition::Json(dry(signature));
    }
    Definition::from_arg(id).unwrap_or_else(|_| panic!("no instrument '{id}'"))
}

// ---------------------------------------------------------------------------
// Measurements

const SPACING: f64 = 1.6;

/// Loudness (dB, 0-300 ms) and early brightness (Hz, 0-60 ms) at 39
/// velocities 0.05..1 on `key`, and the seams: the largest loudness step
/// between neighbouring velocities, the largest brightness ratio step, and
/// how many steps go the wrong way (quieter or darker when harder).
pub fn velocity(
    definition: &Definition,
    key: f64,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let velocities: Vec<f64> = (0..39).map(|i| 0.05 + 0.025 * i as f64).collect();
    let notes: Vec<Value> = velocities
        .iter()
        .enumerate()
        .map(|(i, v)| note(key, *v, i as f64 * SPACING, 0.9))
        .collect();
    let phrase = with_macros(json!({"notes": notes, "tail": 1.0}), macros);
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let mut level = Vec::new();
    let mut bright = Vec::new();
    for i in 0..velocities.len() {
        let at = (i as f64 * SPACING * rate) as usize;
        level.push(db(power(&x, at, at + (0.3 * rate) as usize)));
        bright.push(centroid(&x, at, at + (0.06 * rate) as usize, rate));
    }
    let mut level_step: f64 = 0.0;
    let mut dip: f64 = 0.0;
    let mut bright_step: f64 = 1.0;
    let mut wrong = 0;
    for i in 1..level.len() {
        let d = level[i] - level[i - 1];
        level_step = level_step.max(d.abs());
        // How far the level falls below the loudest softer velocity.
        let best = level[..i].iter().cloned().fold(f64::MIN, f64::max);
        dip = dip.max(best - level[i]);
        let r = bright[i] / bright[i - 1];
        bright_step = bright_step.max(r.max(1.0 / r));
        if d < -0.05 || r < 0.995 {
            wrong += 1;
        }
    }
    Ok(json!({
        "key": key,
        "range_db": round1(level[level.len() - 1] - level[0]),
        "brightness_ratio": round3(bright[bright.len() - 1] / bright[0]),
        "largest_level_step_db": round3(level_step),
        "largest_dip_db": round3(dip),
        "largest_brightness_step": round3(bright_step),
        "wrong_way_steps": wrong,
        "level_db": level.iter().map(|v| round1(*v)).collect::<Vec<_>>(),
        "brightness_hz": bright.iter().map(|v| v.round()).collect::<Vec<_>>(),
    }))
}

/// The same key struck five times alike, 0.7 s apart: the normalized
/// correlation of each later strike's first 150 ms with the first strike
/// (best over +-2 ms), and the spread of their levels.
pub fn repetition(
    definition: &Definition,
    key: f64,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let gap = 0.7;
    let notes: Vec<Value> = (0..5)
        .map(|i| note(key, 0.62, i as f64 * gap, 0.35))
        .collect();
    let phrase = with_macros(json!({"notes": notes, "tail": 1.0}), macros);
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let len = (0.15 * rate) as usize;
    let lag = (0.002 * rate) as isize;
    let first: Vec<f64> = x[..len].to_vec();
    let e0: f64 = first.iter().map(|v| v * v).sum();
    let mut similarity = Vec::new();
    let mut levels = vec![db(power(&x, 0, len))];
    for i in 1..5 {
        let at = (i as f64 * gap * rate) as isize;
        let mut best: f64 = -1.0;
        for l in -lag..=lag {
            let s = (at + l) as usize;
            let seg = &x[s..s + len];
            let e1: f64 = seg.iter().map(|v| v * v).sum();
            let c: f64 = seg.iter().zip(&first).map(|(a, b)| a * b).sum();
            best = best.max(c / (e0 * e1).sqrt().max(1e-30));
        }
        similarity.push(round3(best));
        levels.push(db(power(&x, at as usize, at as usize + len)));
    }
    let lo = levels.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = levels.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    Ok(json!({
        "key": key,
        "similarity_to_first": similarity,
        "level_spread_db": round1(hi - lo),
    }))
}

/// Held notes released at 1.2 s, one per key: the fall 30-80 ms and
/// 250-350 ms after the key up (against the 50 ms before it), and the
/// low-band (under 1.5 kHz) energy in the 40 ms after the key up against
/// the 40 ms before (a damper's thump lifts it).
pub fn damper(
    definition: &Definition,
    keys: &[f64],
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let gap = 3.0;
    let hold = 1.2;
    let notes: Vec<Value> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| note(*k, 0.6, i as f64 * gap, hold))
        .collect();
    let phrase = with_macros(json!({"notes": notes, "tail": 2.0}), macros);
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let ms = |t: f64| (t * rate / 1000.0) as usize;
    let mut rows = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let up = ((i as f64 * gap + hold) * rate) as usize;
        let before = power(&x, up - ms(50.0), up);
        rows.push(json!({
            "key": k,
            "fall_30_80ms_db": round1(db(power(&x, up + ms(30.0), up + ms(80.0)) / before)),
            "fall_250_350ms_db": round1(db(power(&x, up + ms(250.0), up + ms(350.0)) / before)),
            "fall_1s_db": round1(db(power(&x, up + ms(950.0), up + ms(1050.0)) / before)),
        }));
    }
    Ok(Value::Array(rows))
}

/// Energy outside the note's own partials (+-3 % around n f0, n up to the
/// band's top) 0.5-2 s after a staccato note played with the pedal down,
/// against all the energy then (dB): the open strings' halo. Also the tail
/// level then against the note's first 300 ms.
pub fn pedal_halo(
    definition: &Definition,
    key: f64,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let phrase = with_macros(
        json!({
            "notes": [note(key, 0.7, 0.05, 0.25)],
            "pedal": [{"down": 0.0, "up": 3.0}],
            "tail": 1.0
        }),
        macros,
    );
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let from = (0.55 * rate) as usize;
    let n = 65536;
    let p = spectrum(&x, from, n);
    let bin = rate / n as f64;
    let f0 = hz(key);
    let (mut on, mut off) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * bin;
        if !(40.0..8000.0).contains(&f) {
            continue;
        }
        let h = (f / f0).round().max(1.0);
        if (f / (h * f0) - 1.0).abs() < 0.03 {
            on += v;
        } else {
            off += v;
        }
    }
    let head = power(&x, (0.05 * rate) as usize, (0.35 * rate) as usize);
    let tail = power(&x, from, from + (1.4 * rate) as usize);
    Ok(json!({
        "key": key,
        "off_partial_share_db": round1(db(off / (on + off))),
        "tail_vs_head_db": round1(db(tail / head)),
    }))
}

/// Each note's left/right balance (dB, left over right) across the
/// keyboard, and the spread from the lowest to the highest key.
pub fn image(
    definition: &Definition,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let keys: Vec<f64> = (0..11).map(|i| 24.0 + 8.0 * i as f64).collect();
    let gap = 1.4;
    let notes: Vec<Value> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| note(*k, 0.6, i as f64 * gap, 0.8))
        .collect();
    let phrase = with_macros(json!({"notes": notes, "tail": 1.0}), macros);
    let audio = render(definition, &phrase, options)?;
    let rate = f64::from(audio.rate);
    let mut balance = Vec::new();
    let mut correlation = Vec::new();
    for i in 0..keys.len() {
        let a = (i as f64 * gap * rate) as usize;
        let b = a + (0.6 * rate) as usize;
        let seg = Audio {
            rate: audio.rate,
            left: audio.left[a..b].to_vec(),
            right: audio.right[a..b].to_vec(),
        };
        let l: f64 = seg.left.iter().map(|v| f64::from(*v).powi(2)).sum();
        let r: f64 = seg.right.iter().map(|v| f64::from(*v).powi(2)).sum();
        balance.push(round1(db(l / r.max(1e-30))));
        correlation.push(round3(stereo(&seg).0));
    }
    Ok(json!({
        "keys": keys,
        "balance_db": balance,
        "correlation": correlation,
    }))
}

/// Every measurement of one definition at one macro setting.
pub fn measure_one(
    definition: &Definition,
    macros: &[(&str, f64)],
    options: &Options,
    seams: &Definition,
    halo: &Definition,
) -> Result<Value, String> {
    let range = range_phrase(&[33, 45, 57, 69, 81, 93], &[0.3, 0.65, 1.0], 1.2);
    let r = render_phrase(definition, &range, options)?;
    let notes = measure_notes(&r.audio, &range);
    let untaped: Vec<(&str, f64)> = macros
        .iter()
        .map(|(k, v)| (*k, if *k == "k3" { 0.0 } else { *v }))
        .collect();
    Ok(json!({
        "velocity_c4": velocity(seams, 60.0, macros, options)?,
        "velocity_c2": velocity(seams, 36.0, macros, options)?,
        "velocity_c4_with_variation": velocity(definition, 60.0, macros, options)?,
        "repetition_e4": repetition(definition, 64.0, macros, options)?,
        "repetition_c4": repetition(definition, 60.0, macros, options)?,
        "damper": damper(definition, &[36.0, 60.0, 84.0, 96.0], macros, options)?,
        "pedal_halo_c4": pedal_halo(halo, 60.0, &untaped, options)?,
        "image": image(definition, macros, options)?,
        "range": summarize(&notes),
        "release_clicks": notes
            .iter()
            .filter(|n| n.release_click_db > 1.0)
            .map(|n| json!([n.key, n.velocity, round1(n.release_click_db)]))
            .collect::<Vec<_>>(),
    }))
}

/// The Piano at rest and at its felt and grand ends, against the built-ins
/// it replaces (voices dry).
pub fn measure(options: &Options) -> Result<Value, String> {
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let mut felt = rest.clone();
    felt[0].1 = 0.0;
    let mut grand = rest.clone();
    grand[0].1 = 1.0;
    let piano = piano_dry();
    let seams = Definition::Json(steady(&dry(DEFINITION)));
    let halo = Definition::Json(without_environment(DEFINITION));
    let one = |m: &[(&str, f64)]| measure_one(&piano, m, options, &seams, &halo);
    let mut pedal_up = rest.clone();
    pedal_up[3].1 = 0.0;
    let mut pedal_down = rest.clone();
    pedal_down[3].1 = 1.0;
    let mut measured = json!({
        "piano_rest": one(&rest)?,
        "piano_felt": one(&felt)?,
        "piano_grand": one(&grand)?,
        "piano_pedal_0": one(&pedal_up)?,
        "piano_pedal_1": one(&pedal_down)?,
    });
    if !options.samples.as_os_str().is_empty() {
        measured["built_in_felt"] = legacy_measure("lofi", options)?;
        measured["built_in_grand"] = legacy_measure("piano", options)?;
    }
    Ok(measured)
}

/// One definition at one setting, as the player hears it: the ballad
/// through the whole definition (loudness, true peak, the mid channel's
/// centroid), and dry, the damper's falls and the velocity range and
/// brightness on C4.
fn hear(json: &str, macros: &[(&str, f64)], options: &Options) -> Result<Value, String> {
    let full = Definition::Json(json.to_owned());
    let audio = render(&full, &with_macros(ballad(), macros), options)?;
    let rate = f64::from(audio.rate);
    let x = mono(&audio);
    let lufs = crate::analysis::integrated_loudness(&audio.left, &audio.right, rate)
        .ok_or("a silent ballad")?;
    let dry_def = Definition::Json(dry(json));
    let v = velocity(&dry_def, 60.0, macros, options)?;
    Ok(json!({
        "ballad_lufs": round1(lufs),
        "ballad_true_peak_db": round1(crate::analysis::true_peak_db(&audio.left, &audio.right)),
        "ballad_centroid_hz": centroid(&x, 0, x.len().min(1 << 20), rate).round(),
        "damper": damper(&dry_def, &[36.0, 60.0, 84.0, 96.0], macros, options)?,
        "velocity_c4_range_db": v["range_db"],
        "velocity_c4_brightness_ratio": v["brightness_ratio"],
        "velocity_c4_wrong_way_steps": v["wrong_way_steps"],
        // Early brightness (0-60 ms) of C4 at velocity 0.6 (the sweep's 23rd).
        "early_centroid_c4_v06_hz": v["brightness_hz"][22],
    }))
}

/// Measure the resonator Piano at rest and at each control's ends. When
/// supplied with an external bank, include the sampled version 2 for comparison.
pub fn compare(options: &Options) -> Result<Value, String> {
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let mut settings: Vec<(String, Vec<(&str, f64)>)> = vec![("rest".into(), rest.clone())];
    for (i, name) in MACROS.iter().enumerate() {
        for end in [0.0, 1.0] {
            let mut m = rest.clone();
            m[i].1 = end;
            settings.push((format!("{name}={end}"), m));
        }
    }
    let mut out = serde_json::Map::new();
    for (name, macros) in &settings {
        let mut row = json!({
            "v3": hear(DEFINITION, macros, options).map_err(|e| format!("{name}, version 3: {e}"))?,
        });
        if !options.samples.as_os_str().is_empty() {
            row["v2"] = hear(DEFINITION_V2, macros, options)
                .map_err(|e| format!("{name}, version 2: {e}"))?;
        }
        out.insert(name.clone(), row);
    }
    Ok(Value::Object(out))
}

fn legacy_measure(id: &str, options: &Options) -> Result<Value, String> {
    let d = builtin(id);
    measure_one(&d, &[], options, &d, &d)
}

/// Measure only the built-ins (the baseline before engine work).
pub fn baseline(options: &Options) -> Result<Value, String> {
    Ok(json!({
        "built_in_felt": legacy_measure("lofi", options)?,
        "built_in_grand": legacy_measure("piano", options)?,
    }))
}

#[allow(dead_code)]
fn write(path: &Path, audio: &Audio) -> Result<(), String> {
    std::fs::write(
        path,
        wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}
#[allow(dead_code)]
fn normalized(audio: &Audio) -> Result<Audio, String> {
    Ok(normalize(audio)?.0)
}

// ---------------------------------------------------------------------------
// The whole instrument (its body, strings, tape and room): how full it is

/// Off-partial share (dB): energy away from `f0`'s partials (+-3 %) over
/// 40 Hz - 8 kHz in `x[from..from + n]`, against all of it.
fn off_partial_db(x: &[f64], from: usize, n: usize, rate: f64, f0: f64) -> f64 {
    let p = spectrum(x, from, n);
    let bin = rate / n as f64;
    let (mut on, mut off) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * bin;
        if !(40.0..8000.0).contains(&f) {
            continue;
        }
        let h = (f / f0).round().max(1.0);
        if (f / (h * f0) - 1.0).abs() < 0.03 {
            on += v;
        } else {
            off += v;
        }
    }
    db(off / (on + off))
}

/// How full and alive the whole instrument is at one setting (its own
/// attitude and environment, no shared room):
/// - `air_db`: a held C4 (0.6), 0.3-1.6 s: the energy between its partials
///   (the body, the open strings, the room) against all of it;
/// - `pedal_tail_db`: a staccato C4 with the pedal down, the 0.55-1.95 s
///   tail against its first 300 ms (the ring);
/// - `correlation`: a held C3-E4-G4 chord's L/R correlation (1 is mono);
/// - `velocity_brightness`: C4's early centroid at velocity 1 over 0.2;
///   `velocity_harmonics_db`: harmonics 3-8 against the fundamental, hard
///   minus soft; `velocity_level_db`: hard minus soft loudness.
pub fn fullness(
    definition: &Definition,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Value, String> {
    let held = render(
        definition,
        &with_macros(
            json!({"notes": [note(60.0, 0.6, 0.0, 2.0)], "tail": 0.5}),
            macros,
        ),
        options,
    )?;
    let rate = f64::from(held.rate);
    let x = mono(&held);
    let air = off_partial_db(
        &x,
        (0.3 * rate) as usize,
        65536
            .min(x.len() - (0.3 * rate) as usize)
            .next_power_of_two()
            / 2,
        rate,
        hz(60.0),
    );
    let ring = pedal_halo(definition, 60.0, macros, options)?;
    let chord = render(
        definition,
        &with_macros(
            json!({"notes": [note(48.0, 0.55, 0.0, 1.5), note(64.0, 0.55, 0.0, 1.5), note(67.0, 0.55, 0.0, 1.5)], "tail": 0.5}),
            macros,
        ),
        options,
    )?;
    let (correlation, side) = stereo(&chord);
    let soft_hard = render(
        definition,
        &with_macros(
            json!({"notes": [note(60.0, 0.2, 0.0, 1.0), note(60.0, 1.0, 2.0, 1.0)], "tail": 1.0}),
            macros,
        ),
        options,
    )?;
    let y = mono(&soft_hard);
    let at = |t: f64| (t * rate) as usize;
    let bright = centroid(&y, at(2.0), at(2.06), rate) / centroid(&y, 0, at(0.06), rate);
    let level = db(power(&y, at(2.0), at(2.3)) / power(&y, 0, at(0.3)));
    let phrase = Phrase::from_value(&with_macros(
        json!({"notes": [note(60.0, 0.2, 0.0, 1.0), note(60.0, 1.0, 2.0, 1.0)], "tail": 1.0}),
        macros,
    ))?;
    let notes = measure_notes(&soft_hard, &phrase);
    let upper = |n: &crate::signature::NoteMeasure| {
        let h = &n.harmonics_db;
        10.0 * (h[2..8].iter().map(|d| 10f64.powf(d / 10.0)).sum::<f64>()).log10() - h[0]
    };
    let harmonics = upper(&notes[1]) - upper(&notes[0]);
    Ok(json!({
        "air_db": round1(air),
        "pedal_tail_db": ring["tail_vs_head_db"],
        "correlation": round3(correlation),
        "side_to_mid_db": round1(side),
        "velocity_brightness": round3(bright),
        "velocity_harmonics_db": round1(harmonics),
        "velocity_level_db": round1(level),
    }))
}

/// [`fullness`] for the first Piano at its rest and the Piano now at its
/// rest, its four corners and its knobs' ends.
pub fn moody(options: &Options) -> Result<Value, String> {
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let v1 = Definition::Json(DEFINITION_V1.to_owned());
    let v1_rest = [
        ("pad_x", 0.22),
        ("pad_y", 0.38),
        ("k1", 0.42),
        ("k2", 0.4),
        ("k3", 0.32),
    ];
    let piano = Definition::Json(DEFINITION.to_owned());
    let at = |changes: &[(&str, f64)]| {
        let mut m = rest.clone();
        for (k, v) in changes {
            m.iter_mut().find(|(n, _)| n == k).unwrap().1 = *v;
        }
        fullness(&piano, &m, options)
    };
    let mut measured = json!({
        "rest": at(&[])?,
        "muffled_small": at(&[("pad_x", 0.0), ("pad_y", 0.0)])?,
        "open_small": at(&[("pad_x", 1.0), ("pad_y", 0.0)])?,
        "muffled_big": at(&[("pad_x", 0.0), ("pad_y", 1.0)])?,
        "open_big": at(&[("pad_x", 1.0), ("pad_y", 1.0)])?,
        "cleanest": at(&[("pad_x", 1.0), ("pad_y", 0.0), ("k2", 0.0), ("k3", 0.0)])?,
    });
    if !options.samples.as_os_str().is_empty() {
        measured["v1_rest"] = fullness(&v1, &v1_rest, options)?;
        measured["v1_felt_close"] = fullness(&v1, &[("pad_x", 0.0), ("pad_y", 0.0), ("k1", 0.42), ("k2", 0.4), ("k3", 0.32)], options)?;
        measured["v1_grand_close_clean"] = fullness(&v1, &[("pad_x", 1.0), ("pad_y", 0.0), ("k1", 0.42), ("k2", 0.0), ("k3", 0.0)], options)?;
        measured["built_in_grand"] = fullness(&builtin("piano"), &[], options)?;
    }
    Ok(measured)
}

// ---------------------------------------------------------------------------
// Demo phrases (times in seconds)

/// A slow, pedalled song sketch in G at 72 bpm: left-hand broken chords,
/// a right-hand melody with a repeated-note figure (repetition), a few
/// detached notes without pedal (the dampers and key-up), a soft-to-loud
/// swell (the layers) and a held last chord.
pub fn ballad() -> Value {
    let beat = 60.0 / 72.0;
    // (left-hand chord, right-hand notes as key, beat, beats, velocity)
    type Bar<'a> = (&'a [i32], &'a [(i32, f64, f64, f64)]);
    let bars: [Bar; 4] = [
        (
            &[43, 50, 55, 59],
            &[
                (71, 0.0, 1.0, 0.55),
                (74, 1.0, 0.5, 0.6),
                (74, 1.5, 0.5, 0.58),
                (74, 2.0, 0.5, 0.62),
                (72, 2.5, 1.5, 0.55),
            ],
        ),
        (
            &[40, 47, 52, 55],
            &[
                (71, 0.0, 1.5, 0.5),
                (67, 1.5, 0.5, 0.45),
                (69, 2.0, 2.0, 0.52),
            ],
        ),
        (
            &[36, 43, 48, 52],
            &[
                (64, 0.0, 0.5, 0.3),
                (67, 0.5, 0.5, 0.4),
                (72, 1.0, 0.5, 0.5),
                (76, 1.5, 0.5, 0.62),
                (79, 2.0, 1.0, 0.75),
                (76, 3.0, 1.0, 0.6),
            ],
        ),
        (
            &[38, 45, 50, 54],
            &[
                (74, 0.0, 1.0, 0.6),
                (72, 1.0, 0.5, 0.5),
                (71, 1.5, 0.5, 0.45),
                (69, 2.0, 2.0, 0.5),
            ],
        ),
    ];
    let mut notes = Vec::new();
    let mut pedal = Vec::new();
    for (bar, (chord, melody)) in bars.iter().enumerate() {
        let at = bar as f64 * 4.0 * beat;
        for (i, k) in chord.iter().enumerate() {
            let t = at + i as f64 * 0.5 * beat;
            notes.push(note(
                f64::from(*k),
                0.34 + 0.05 * i as f64,
                t,
                (3.6 - 0.5 * i as f64) * beat,
            ));
        }
        for &(k, b, d, v) in melody.iter() {
            notes.push(note(f64::from(k), v, at + b * beat, d * beat * 0.92));
        }
        pedal.push(json!({"down": at + 0.02, "up": at + 4.0 * beat - 0.05}));
    }
    // Detached, unpedalled: the dampers and the key-up.
    let at = 16.0 * beat;
    for (i, k) in [67, 71, 74, 79, 74, 71].iter().enumerate() {
        notes.push(note(
            f64::from(*k),
            0.5,
            at + i as f64 * 0.5 * beat,
            0.3 * beat,
        ));
    }
    // A swell on one note: soft to loud (the layers), then the last chord
    // held. (The lab host keeps every recording it loads, at most 64, so
    // a demo stays within that many.)
    let at = 20.0 * beat;
    for (i, v) in [0.15, 0.27, 0.39, 0.51, 0.63, 0.75, 0.87]
        .iter()
        .enumerate()
    {
        notes.push(note(67.0, *v, at + i as f64 * 0.5 * beat, 0.45 * beat));
    }
    let at = 24.0 * beat;
    for (i, k) in [43, 50, 55, 59, 62, 67].iter().enumerate() {
        notes.push(note(
            f64::from(*k),
            0.42 + 0.03 * i as f64,
            at + 0.04 * i as f64,
            6.0,
        ));
    }
    pedal.push(json!({"down": at + 0.01, "up": at + 6.5}));
    json!({"notes": notes, "pedal": pedal, "tail": 4.0})
}

/// A short pedalled motif repeated five times with one control stepping
/// 0, 0.25, 0.5, 0.75, 1 (the others at rest).
pub fn sweep(control: &str) -> Value {
    let beat = 60.0 / 80.0;
    let motif: [(i32, f64, f64, f64); 7] = [
        (48, 0.0, 0.45, 3.8),
        (55, 0.5, 0.4, 3.2),
        (64, 1.0, 0.55, 1.0),
        (67, 2.0, 0.6, 0.5),
        (72, 2.5, 0.7, 0.5),
        (71, 3.0, 0.65, 0.9),
        (60, 3.0, 0.4, 0.9),
    ];
    let span = 4.5 * beat;
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let mut notes = Vec::new();
    let mut automation = Vec::new();
    let mut pedal = Vec::new();
    for step in 0..5 {
        let at = step as f64 * span;
        automation
            .push(json!({"at": (at - 0.05).max(0.0), "macros": {control: step as f64 * 0.25}}));
        for (k, b, v, d) in motif {
            notes.push(note(f64::from(k), v, at + b * beat, d * beat));
        }
        pedal.push(json!({"down": at + 0.02, "up": at + 4.2 * beat}));
    }
    let mut start: Vec<(&str, f64)> = rest;
    for m in &mut start {
        if m.0 == control {
            m.1 = 0.0;
        }
    }
    with_macros(
        json!({"notes": notes, "pedal": pedal, "tail": 4.0, "automation": automation}),
        &start,
    )
}

fn demo(
    out: &Path,
    file: &str,
    definition: &Definition,
    phrase: &Value,
    options: &Options,
    reverb: f64,
) -> Result<Value, String> {
    let mut phrase = phrase.clone();
    phrase["controls"]["reverb"] = json!(reverb);
    let audio = render(definition, &phrase, options)?;
    let (normalized, gain) = normalize(&audio)?;
    write(&out.join(file), &normalized)?;
    let (correlation, side) = stereo(&normalized);
    Ok(json!({
        "file": file,
        "gain_db": round1(gain),
        "true_peak_dbtp": round1(crate::analysis::true_peak_db(&normalized.left, &normalized.right)),
        "correlation": round3(correlation),
        "side_to_mid_db": round1(side),
    }))
}

/// The song with `control` dragged slowly from 0 to 1 over it (a step
/// every quarter second; every chain parameter glides, and each note
/// starts with the voice of the moment), the others at rest.
pub fn drag(control: &str) -> Value {
    let mut song = ballad();
    let end = song["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["start"].as_f64().unwrap())
        .fold(0.0, f64::max);
    let steps = (end / 0.25).ceil() as usize;
    let automation: Vec<Value> = (1..=steps)
        .map(|i| json!({"at": i as f64 * 0.25, "macros": {control: (i as f64 / steps as f64).min(1.0)}}))
        .collect();
    song["automation"] = Value::Array(automation);
    let mut start: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    for m in &mut start {
        if m.0 == control {
            m.1 = 0.0;
        }
    }
    with_macros(song, &start)
}

/// Write the demos and measurements into `out`.
pub fn run(out: &Path, options: &Options, progress: impl Fn(&str)) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let piano = Definition::Json(DEFINITION.to_owned());
    let rest: Vec<(&str, f64)> = MACROS.iter().map(|m| (*m, default(m))).collect();
    let song = ballad();
    let mut files = Vec::new();
    let mut add = |file: &str,
                   what: &str,
                   d: &Definition,
                   phrase: &Value,
                   reverb: f64|
     -> Result<(), String> {
        progress(file);
        let mut row = demo(out, file, d, phrase, options, reverb)?;
        row["what"] = json!(what);
        files.push(row);
        Ok(())
    };
    add(
        "01-piano-rest.wav",
        "The resting position (the middle of the pad): the basement-tape demo",
        &piano,
        &with_macros(song.clone(), &rest),
        0.08,
    )?;
    for (i, (x, y, what)) in [
        (0.0, 0.0, "muffled, small room"),
        (1.0, 0.0, "open, small room"),
        (0.0, 1.0, "muffled, big room"),
        (1.0, 1.0, "open, big room"),
    ]
    .iter()
    .enumerate()
    {
        let mut m = rest.clone();
        m[0].1 = *x;
        m[1].1 = *y;
        add(
            &format!(
                "02-corner-{}-{}.wav",
                i + 1,
                what.replace(", ", "-").replace(' ', "-")
            ),
            &format!("Pad corner: {what}"),
            &piano,
            &with_macros(song.clone(), &m),
            0.08,
        )?;
    }
    add(
        "03-drag-across.wav",
        "The song with the pad dragged slowly from Muffled to Open (up at rest)",
        &piano,
        &drag("pad_x"),
        0.08,
    )?;
    add(
        "04-drag-up.wav",
        "The song with the pad dragged slowly from Small room to Big room (across at rest)",
        &piano,
        &drag("pad_y"),
        0.08,
    )?;
    if !options.samples.as_os_str().is_empty() {
        let v1 = Definition::Json(DEFINITION_V1.to_owned());
        let v1_rest = [
            ("pad_x", 0.22),
            ("pad_y", 0.38),
            ("k1", 0.42),
            ("k2", 0.4),
            ("k3", 0.32),
        ];
        add(
            "05-first-piano-rest.wav",
            "The same song on the first Piano at its resting position, for A/B",
            &v1,
            &with_macros(song.clone(), &v1_rest),
            0.18,
        )?;
    }
    for (i, (c, what)) in [("k1", "Hammer"), ("k2", "Pedal"), ("k3", "Tape")]
        .iter()
        .enumerate()
    {
        add(
            &format!("06-sweep-{}-{c}.wav", i + 1),
            &format!("{what} stepping 0, 0.25, 0.5, 0.75, 1"),
            &piano,
            &sweep(c),
            0.08,
        )?;
    }
    progress("measuring");
    let m = json!({"fullness": moody(options)?, "voice": measure(options)?});
    std::fs::write(
        out.join("measurements.json"),
        serde_json::to_string_pretty(&m).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        out.join("index.json"),
        serde_json::to_string_pretty(&json!({"demos": files})).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    let mut md = String::from("# Piano demos\n\nEach matched to -16 LUFS (quieter only where a peak would pass -1 dBTP).\n\n| file | what plays | true peak | L/R correlation |\n| --- | --- | ---: | ---: |\n");
    for f in &files {
        md.push_str(&format!(
            "| `{}` | {} | {} dBTP | {} |\n",
            f["file"].as_str().unwrap(),
            f["what"].as_str().unwrap(),
            f["true_peak_dbtp"],
            f["correlation"]
        ));
    }
    std::fs::write(out.join("index.md"), md).map_err(|e| e.to_string())
}
