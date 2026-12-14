//! The shipped rack chains against what they were made from: each chain the
//! Mixer's saved-chain picker loads (`note_instrument::rack::shipped_chains`)
//! measured against its source (the character at its own axes as plain
//! numbers, `units_from_character`, which is what the first rack shipped; the
//! master chains' first versions written out below). Nothing is played.
//!
//! Two signals: pink noise at -18 dBFS RMS (8 s, stereo, uncorrelated) through
//! each chain alone, and the built-in Rhodes holding a chord with the chain as
//! its attitude (no room), rendered through the app's engine path. For each:
//! the integrated loudness (LUFS) old and new, and on the noise the long-term
//! third-octave band levels from 63 Hz to 16 kHz, old minus new (the largest
//! difference, and where).
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example rack_chains
//! ```
use note_instrument::chain::{compile_character, NoFiles};
use note_instrument::rack::{shipped_chains, units_from_character, Unit};
use note_instrument_lab::analysis::{fft, integrated_loudness};
use note_instrument_lab::{render_phrase, Definition, Options, Phrase};
use serde_json::{json, Value};

const RATE: f64 = 48000.0;
const SECONDS: f64 = 8.0;
const CHORD: &str = r#"{"notes": [
  {"key": 48, "velocity": 0.62, "start": 0.0, "duration": 5.0},
  {"key": 55, "velocity": 0.55, "start": 0.0, "duration": 5.0},
  {"key": 59, "velocity": 0.55, "start": 0.0, "duration": 5.0},
  {"key": 64, "velocity": 0.58, "start": 0.5, "duration": 4.5},
  {"key": 67, "velocity": 0.6, "start": 1.0, "duration": 4.0}
], "tail": 1.5}"#;

/// Space blocks live in the environment field; everything else in the attitude.
fn field(chain: &Value) -> &'static str {
    let space = chain.as_array().unwrap().iter().any(|b| matches!(b["type"].as_str(), Some("reverb" | "plate" | "spring" | "delay")));
    if space { "environment" } else { "attitude" }
}

fn blocks(units: &[Unit]) -> Value {
    Value::Array(units.iter().map(Unit::block).collect())
}

/// Pink noise (Paul Kellet's filter), each channel its own, at -18 dBFS RMS.
fn pink(n: usize, seed: u64) -> Vec<f64> {
    let mut s = seed;
    let mut b = [0.0f64; 7];
    let mut out: Vec<f64> = (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            b[0] = 0.99886 * b[0] + w * 0.0555179;
            b[1] = 0.99332 * b[1] + w * 0.0750759;
            b[2] = 0.96900 * b[2] + w * 0.1538520;
            b[3] = 0.86650 * b[3] + w * 0.3104856;
            b[4] = 0.55000 * b[4] + w * 0.5329522;
            b[5] = -0.7616 * b[5] - w * 0.0168980;
            let v = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
            b[6] = w * 0.115926;
            v
        })
        .collect();
    let rms = (out.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    let k = 10f64.powf(-18.0 / 20.0) / rms;
    for v in &mut out {
        *v *= k;
    }
    out
}

/// The chain alone on the noise: (left, right).
fn through(chain: &Value) -> (Vec<f32>, Vec<f32>) {
    let doc = json!({"format": "note.character/1", "field": field(chain), "id": "probe",
                     "name": "Probe", "description": "probe", "words": ["probe"], "chain": chain});
    let character = compile_character(&doc.to_string()).unwrap();
    let mut c = character.prepare(RATE, [0.5, 0.5], &NoFiles).unwrap();
    let n = (RATE * SECONDS) as usize;
    let (l, r) = (pink(n, 0x9e3779b97f4a7c15), pink(n, 0xd1b54a32d192ed03));
    let mut out = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let y = c.process([l[i] as f32, r[i] as f32], &note_dsp::chain::Keys::NONE);
        out.0.push(y[0]);
        out.1.push(y[1]);
    }
    out
}

/// Long-term third-octave band levels (dB) from 63 Hz to 16 kHz, skipping
/// the first second (every chain settled).
fn bands(l: &[f32], r: &[f32]) -> Vec<(f64, f64)> {
    let n = 8192;
    let mut power = vec![0.0f64; n / 2];
    let mut frames = 0;
    let mut at = RATE as usize;
    while at + n <= l.len() {
        for ch in [l, r] {
            let mut re: Vec<f64> = (0..n)
                .map(|k| {
                    let w = 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / n as f64).cos();
                    f64::from(ch[at + k]) * w
                })
                .collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im);
            for k in 0..n / 2 {
                power[k] += re[k] * re[k] + im[k] * im[k];
            }
        }
        frames += 1;
        at += n / 2;
    }
    let centres: Vec<f64> = (-14..=12).map(|i| 1000.0 * 2f64.powf(i as f64 / 3.0)).collect();
    centres
        .iter()
        .map(|&fc| {
            let (lo, hi) = (fc / 2f64.powf(1.0 / 6.0), fc * 2f64.powf(1.0 / 6.0));
            let sum: f64 = (0..n / 2)
                .filter(|&k| {
                    let f = k as f64 * RATE / n as f64;
                    f >= lo && f < hi
                })
                .map(|k| power[k])
                .sum();
            (fc, 10.0 * (sum / frames.max(1) as f64).max(1e-30).log10())
        })
        .collect()
}

fn rhodes_lufs(chain: &Value) -> f64 {
    let mut d: Value = serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    d["id"] = json!("rhodes_rack");
    if field(chain) == "attitude" {
        d["attitude"] = json!({"name": "probe", "chain": chain});
        d["environment"] = json!({"chain": []});
    } else {
        d["attitude"] = json!({"name": "probe", "chain": []});
        d["environment"] = json!({"name": "probe", "chain": chain});
    }
    let phrase = Phrase::from_json(CHORD).unwrap();
    let r = render_phrase(&Definition::Json(d.to_string()), &phrase, &Options::default()).unwrap();
    r.report.analysis.integrated_lufs.unwrap_or(f64::NAN)
}

fn first_masters() -> Vec<(&'static str, Value)> {
    let flat_eq = |air: f64| json!({"type": "eq", "id": "eq", "bands": [
        {"shape": "low_shelf", "frequency": 100, "q": 0.7, "gain_db": 0},
        {"shape": "peak", "frequency": 1000, "q": 0.8, "gain_db": 0},
        {"shape": "high_shelf", "frequency": 5000, "q": 0.7, "gain_db": 0},
        {"shape": "high_shelf", "frequency": 12000, "q": 0.7, "gain_db": air}]});
    vec![
        // Gentle has no predecessor. Compare it with a unity gain stage.
        ("master-gentle", json!([{"type":"gain", "id":"flat", "gain_db":0}])),
        ("master-tape-glue", json!([flat_eq(0.0),
            {"type": "compressor", "id": "compressor", "detector": "rms", "threshold_db": -16, "ratio": 2,
             "knee_db": 9, "attack": 0.03, "release": 0.25, "makeup_db": 1},
            {"type": "tape", "id": "tape", "wow": 0.04, "wow_rate": 0.5, "flutter": 0.015, "flutter_rate": 7,
             "drift": 0.2, "bump_db": 1, "bump_hz": 70, "hf_loss": 17000, "hiss_db": -120, "age": 0, "saturation_db": 9},
            {"type": "limiter", "id": "limiter", "ceiling_db": -1, "release": 0.06, "push_db": 1}])),
        ("master-clean-and-loud", json!([flat_eq(1.0),
            {"type": "compressor", "id": "compressor", "detector": "rms", "threshold_db": -14, "ratio": 1.8,
             "knee_db": 10, "attack": 0.03, "release": 0.3, "makeup_db": 0.5},
            {"type": "limiter", "id": "limiter", "ceiling_db": -1, "release": 0.08, "push_db": 3}])),
    ]
}

fn main() {
    println!("chain | units old -> new | noise LUFS old new (diff) | Rhodes LUFS old new (diff) | largest band diff (old - new) | all bands (63 Hz .. 16 kHz, old - new)");
    for c in shipped_chains() {
        let old: Value = match units_from_character(&c.id) {
            Ok(units) => blocks(&units),
            Err(_) => match first_masters().into_iter().find(|(id, _)| *id == c.id) {
                Some((_, v)) => v,
                None => continue,
            },
        };
        let new = blocks(&c.units);
        let names = |v: &Value| v.as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap().to_owned()).collect::<Vec<_>>().join(" > ");
        let (ol, or) = through(&old);
        let (nl, nr) = through(&new);
        let (lo, ln) = (integrated_loudness(&ol, &or, RATE).unwrap_or(f64::NAN), integrated_loudness(&nl, &nr, RATE).unwrap_or(f64::NAN));
        let (bo, bn) = (bands(&ol, &or), bands(&nl, &nr));
        // Band shape: the difference with the loudness difference taken out.
        let shift = lo - ln;
        let diffs: Vec<(f64, f64)> = bo.iter().zip(&bn).map(|(o, n)| (o.0, o.1 - n.1 - shift)).collect();
        let worst = diffs.iter().copied().fold((0.0f64, 0.0f64), |a, d| if d.1.abs() > a.1.abs() { d } else { a });
        let (ro, rn) = (rhodes_lufs(&old), rhodes_lufs(&new));
        let all: Vec<String> = diffs.iter().map(|d| format!("{:+.1}", d.1)).collect();
        println!(
            "{} | {} -> {} | {lo:.2} {ln:.2} ({:+.2}) | {ro:.2} {rn:.2} ({:+.2}) | {:+.2} dB at {:.0} Hz | {}",
            c.id, names(&old), names(&new), ln - lo, rn - ro, worst.1, worst.0, all.join(" ")
        );
    }
}
