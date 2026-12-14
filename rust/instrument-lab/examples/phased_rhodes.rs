//! The 1977 phased electric piano, measured: the built-in Rhodes holding
//! a chord through the `phaser` block (slow, four stages, moderate depth,
//! low feedback), and through the workaround used before the block existed
//! (a short feedback `chorus`, really a flanger). Both are rendered through
//! the app's engine path (`render_phrase`) to WAV files, with the dry
//! Rhodes for reference; then each attitude chain's own response is
//! measured on white noise, frame by frame: how many notches it cuts
//! between 100 Hz and 10 kHz and where they sit, and how that moves.
//! Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example phased_rhodes -- <out dir>
//! ```
use note_instrument::chain::{compile_character, NoFiles};
use note_instrument_lab::{render_phrase, wav, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::path::PathBuf;

const RATE: f64 = 48000.0;
const CHORD: &str = r#"{"notes": [
  {"key": 48, "velocity": 0.62, "start": 0.0, "duration": 6.0},
  {"key": 55, "velocity": 0.55, "start": 0.0, "duration": 6.0},
  {"key": 59, "velocity": 0.55, "start": 0.0, "duration": 6.0},
  {"key": 64, "velocity": 0.58, "start": 0.0, "duration": 6.0},
  {"key": 67, "velocity": 0.6, "start": 0.0, "duration": 6.0}
], "tail": 1.5}"#;

fn phaser() -> Value {
    json!([{"type": "phaser", "id": "phaser", "stages": 4, "rate": 0.4, "depth": 3.0,
            "centre": 600, "feedback": 0.2, "spread": 0.25, "mix": 1.0}])
}
fn workaround() -> Value {
    json!([{"type": "chorus", "id": "flanger", "delay": 1.5, "depth": 1.0, "feedback": 0.5,
            "rate": 0.4, "spread": 1.0, "mix": 0.5}])
}

fn rhodes(attitude: Option<Value>) -> String {
    let mut d: Value = serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    d["id"] = json!("rhodes_rack");
    if let Some(chain) = attitude {
        d["attitude"] = json!({"name": "probe", "chain": chain});
    }
    // No room: the attitude alone is heard and measured.
    d["environment"] = json!({"chain": []});
    d.to_string()
}

/// Per 50 ms frame: the chain's notches (Hz) between 100 Hz and 10 kHz.
/// The chain is struck by an impulse every 50 ms and each 40 ms response
/// is a snapshot of its transfer at that moment (both chains' memories
/// are far shorter); its gain is read on a 1/48-octave grid, and a notch
/// is a local minimum at least 10 dB under the highest gain within a
/// third of an octave on either side.
fn notch_frames(chain: Value) -> Vec<Vec<f64>> {
    let doc = json!({"format": "note.character/1", "field": "attitude", "id": "probe",
                     "name": "Probe", "description": "probe", "words": ["probe"], "chain": chain});
    let character = compile_character(&doc.to_string()).unwrap();
    let mut c = character.prepare(RATE, [0.5, 0.5], &NoFiles).unwrap();
    let hop = 2400;
    let n = 2048;
    let total = (RATE * 6.0) as usize;
    let y: Vec<f64> = (0..total)
        .map(|i| {
            let v = if i % hop == 0 { 0.5 } else { 0.0 };
            f64::from(c.process([v, v], &note_dsp::chain::Keys::NONE)[0]) / 0.5
        })
        .collect();
    let grid: Vec<f64> = (0..=((10000f64 / 100.0).log2() * 48.0) as usize)
        .map(|i| 100.0 * (i as f64 / 48.0).exp2())
        .collect();
    let mut frames = Vec::new();
    let mut at = hop * 10;
    while at + hop <= total {
        let ir = &y[at..at + n.min(hop)];
        let gain: Vec<f64> = grid
            .iter()
            .map(|f| {
                let w = std::f64::consts::TAU * f / RATE;
                let (re, im) = ir.iter().enumerate().fold((0.0, 0.0), |a, (k, v)| {
                    let (s, c) = (w * k as f64).sin_cos();
                    (a.0 + v * c, a.1 - v * s)
                });
                20.0 * re.hypot(im).max(1e-9).log10()
            })
            .collect();
        let found: Vec<f64> = (1..gain.len() - 1)
            .filter(|&i| {
                let lo = i.saturating_sub(16);
                let hi = (i + 16).min(gain.len() - 1);
                let around = gain[lo..=hi].iter().copied().fold(f64::MIN, f64::max);
                gain[i] < gain[i - 1] && gain[i] <= gain[i + 1] && gain[i] < around - 10.0
            })
            .map(|i| grid[i])
            .collect();
        frames.push(found);
        at += hop;
    }
    frames
}

fn summary(name: &str, frames: &[Vec<f64>]) {
    let counts: Vec<usize> = frames.iter().map(|f| f.len()).collect();
    let mean = counts.iter().sum::<usize>() as f64 / counts.len() as f64;
    let lowest: Vec<f64> = frames.iter().filter_map(|f| f.first().copied()).collect();
    let (lo, hi) = lowest
        .iter()
        .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
    // Spacing: in a comb the notches are evenly spaced in Hz (harmonic);
    // in the phaser they sit far apart in octaves.
    let gaps: Vec<f64> = frames
        .iter()
        .flat_map(|f| f.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>())
        .collect();
    let gap = if gaps.is_empty() {
        0.0
    } else {
        gaps.iter().sum::<f64>() / gaps.len() as f64
    };
    let octaves: Vec<f64> = frames
        .iter()
        .flat_map(|f| {
            f.windows(2)
                .map(|w| (w[1] / w[0]).log2())
                .collect::<Vec<_>>()
        })
        .collect();
    let octave = if octaves.is_empty() {
        0.0
    } else {
        octaves.iter().sum::<f64>() / octaves.len() as f64
    };
    println!(
        "{name}: {} frames; notches per frame {}..{} (mean {mean:.1}); lowest notch moves {lo:.0}..{hi:.0} Hz ({:.2} octaves); mean gap {gap:.0} Hz, {octave:.2} octaves",
        frames.len(),
        counts.iter().min().unwrap(),
        counts.iter().max().unwrap(),
        (hi / lo).log2(),
    );
    for (i, f) in frames.iter().enumerate().step_by(10) {
        let list: Vec<String> = f.iter().map(|v| format!("{v:.0}")).collect();
        println!("  t {:.2} s: {}", 0.5 + i as f64 * 0.05, list.join(" "));
    }
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let phrase = Phrase::from_json(CHORD).unwrap();
    for (file, attitude) in [
        ("rhodes-dry.wav", None),
        ("rhodes-phaser.wav", Some(phaser())),
        ("rhodes-old-chorus-workaround.wav", Some(workaround())),
    ] {
        let r = render_phrase(
            &Definition::Json(rhodes(attitude)),
            &phrase,
            &Options::default(),
        )
        .unwrap();
        wav::write_f32(&out.join(file), r.audio.rate, &r.audio.left, &r.audio.right).unwrap();
        println!(
            "{file}: {:.1} LUFS, true peak {:.1} dBTP",
            r.report.analysis.integrated_lufs.unwrap_or(f64::NAN),
            r.report.analysis.true_peak_db
        );
    }
    // The two shipped characters on the same chord, at their default axes.
    let rhodes_plain = note_instrument::bundled("rhodes").unwrap().replacen(
        "\"id\": \"rhodes\"",
        "\"id\": \"rhodes_rack\"",
        1,
    );
    for (file, id) in [
        ("rhodes-phased-seventies-character.wav", "phased-seventies"),
        ("rhodes-spring-tank-character.wav", "spring-tank"),
    ] {
        let dressed = note_instrument::chain::apply_character(
            &rhodes_plain,
            note_instrument::chain::character(id).unwrap(),
            note_instrument::chain::ApplyMode::Replace,
        )
        .unwrap();
        let r = render_phrase(&Definition::Json(dressed), &phrase, &Options::default()).unwrap();
        wav::write_f32(&out.join(file), r.audio.rate, &r.audio.left, &r.audio.right).unwrap();
        println!(
            "{file}: {:.1} LUFS, true peak {:.1} dBTP",
            r.report.analysis.integrated_lufs.unwrap_or(f64::NAN),
            r.report.analysis.true_peak_db
        );
    }
    summary("phaser", &notch_frames(phaser()));
    summary("chorus workaround", &notch_frames(workaround()));
}
