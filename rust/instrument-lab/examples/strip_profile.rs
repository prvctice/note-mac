//! The felt strip and the Hammer's voicing, measured through the app's engine
//! path (docs/piano/LIVE.md, pass 10, B): nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example strip_profile -- \
//!   [definition.json] [profile|sweep]
//! ```
//! `profile`: every C from C1 to C7 alone at velocity 0.7, the other controls
//! at rest, with the pad's felt side bare (pad_x 0.5) and with the full strip
//! (pad_x 0): the level over the first 1.5 s (dB) and the share of energy
//! above 2 kHz (dB). `sweep`: a C4 triad at 0.7, pad_x and then the Hammer
//! (k1) from exactly 0 to exactly 1 in steps of 0.02: integrated loudness
//! (LUFS) and the share above 2 kHz, so a dead zone or a jump shows. Set
//! NOTE_GRAND_LAB_TABLES to measure a patched copy of the tables.
use note_instrument_lab::analysis::{fft, integrated_loudness};
use note_instrument_lab::piano_app::{app, Music};
use note_instrument_lab::Options;
use serde_json::Value;

const RATE: f64 = 48000.0;

/// Level (dB re full scale, mean power) and the share above 2 kHz (dB) of
/// the first `secs` seconds, both channels.
fn bands(l: &[f64], r: &[f64], secs: f64) -> (f64, f64) {
    let (lv, top, _) = bands_a(l, r, secs);
    (lv, top)
}

/// IEC 61672 A-weighting, power gain at `f` Hz (about the ear at 40 phon).
fn a_weight(f: f64) -> f64 {
    let f2 = f * f;
    let ra = 12194.0f64.powi(2) * f2 * f2
        / ((f2 + 20.6f64.powi(2)) * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt() * (f2 + 12194.0f64.powi(2)));
    (ra * 10f64.powf(2.0 / 20.0)).powi(2)
}

/// As [`bands`], plus the A-weighted level of the same windows (dB).
fn bands_a(l: &[f64], r: &[f64], secs: f64) -> (f64, f64, f64) {
    let n = 4096;
    let end = ((secs * RATE) as usize).min(l.len());
    let (mut all, mut top, mut pow, mut aw, mut frames) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for x in l[..end].iter().chain(&r[..end]) {
        pow += x * x;
    }
    let mut at = std::env::var("FROM_S").ok().and_then(|x| x.parse::<f64>().ok()).map_or(0, |x| (x * RATE) as usize);
    while at + n <= end {
        for ch in [l, r] {
            let mut re: Vec<f64> = (0..n)
                .map(|i| ch[at + i] * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()))
                .collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im);
            for k in 1..n / 2 {
                let e = re[k] * re[k] + im[k] * im[k];
                all += e;
                aw += e * a_weight(k as f64 * RATE / n as f64);
                if k as f64 * RATE / n as f64 >= 2000.0 {
                    top += e;
                }
            }
            frames += 1.0;
        }
        at += n / 2;
    }
    (
        10.0 * (pow / (2.0 * end as f64) + 1e-30).log10(),
        10.0 * ((top + 1e-30) / (all + 1e-30)).log10(),
        10.0 * (aw / (frames * (n as f64).powi(2)) + 1e-30).log10(),
    )
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.iter().find(|a| *a == "profile" || *a == "sweep").cloned().unwrap_or("profile".into());
    let definition = match args.iter().find(|a| a.ends_with(".json")) {
        Some(p) => std::fs::read_to_string(p).map_err(|e| e.to_string())?,
        None => note_instrument::suite("note-piano").ok_or("no suite piano")?.to_owned(),
    };
    let def: Value = serde_json::from_str(&definition).map_err(|e| e.to_string())?;
    let rest = |name: &str| -> f64 {
        def["macros"]
            .as_array()
            .and_then(|m| m.iter().find(|x| x["name"].as_str() == Some(name)))
            .and_then(|x| x["default"].as_f64())
            .unwrap_or(0.5)
    };
    let with = |name: &str, x: f64| -> Vec<(&'static str, f64)> {
        ["pad_x", "pad_y", "k1", "k2", "k3"]
            .iter()
            .map(|n| (*n, if *n == name { x } else { rest(n) }))
            .collect()
    };
    if mode == "profile" {
        println!("key  bare_level felt_level felt-bare | bare_top felt_top | LUFS bare felt felt-bare");
        for midi in (24..=96).step_by(12) {
            let music = Music {
                id: "profile",
                label: "one key",
                dynamic: "0.7",
                notes: vec![(f64::from(midi), 0.7, 0.05, 1.5)],
                pedal: Vec::new(),
                tail: 0.3,
            };
            let mut row = Vec::new();
            for x in [0.5, 0.0] {
                let s = app(&definition, &music, &with("pad_x", x), &Options::default())?;
                let l: Vec<f32> = s.left.iter().map(|v| *v as f32).collect();
                let r: Vec<f32> = s.right.iter().map(|v| *v as f32).collect();
                let lufs = integrated_loudness(&l, &r, RATE).unwrap_or(f64::NAN);
                let (lv, top, a) = bands_a(&s.left, &s.right, 1.5);
                row.push((lv, top, lufs, a));
            }
            println!(
                "C{} {:7.2} {:7.2} {:7.2} | {:7.2} {:7.2} | LUFS {:7.2} {:7.2} {:7.2} | dBA {:7.2} {:7.2} {:7.2}",
                midi / 12 - 1,
                row[0].0,
                row[1].0,
                row[1].0 - row[0].0,
                row[0].1,
                row[1].1,
                row[0].2,
                row[1].2,
                row[1].2 - row[0].2,
                row[0].3,
                row[1].3,
                row[1].3 - row[0].3
            );
        }
    } else {
        let music = Music {
            id: "sweep",
            label: "C4 triad",
            dynamic: "0.7",
            notes: if std::env::var("ONE").is_ok() {
                vec![(60.0, 0.7, 0.05, 1.5)]
            } else {
                vec![(60.0, 0.7, 0.05, 1.5), (64.0, 0.68, 0.056, 1.5), (67.0, 0.66, 0.062, 1.5)]
            },
            pedal: Vec::new(),
            tail: 0.3,
        };
        for name in ["pad_x", "k1"] {
            let mut prev: Option<(f64, f64)> = None;
            let (mut max_step_l, mut max_step_t, mut min_step_t) = (0.0f64, 0.0f64, f64::MAX);
            for i in 0..=50 {
                let x = f64::from(i) / 50.0;
                let s = app(&definition, &music, &with(name, x), &Options::default())?;
                let l: Vec<f32> = s.left.iter().map(|v| *v as f32).collect();
                let r: Vec<f32> = s.right.iter().map(|v| *v as f32).collect();
                let lufs = integrated_loudness(&l, &r, RATE).unwrap_or(f64::NAN);
                let (_, top) = bands(&s.left, &s.right, 1.5);
                println!("{name} {x:.2} {lufs:7.2} LUFS, above 2 kHz {top:7.2} dB");
                if let Some((pl, pt)) = prev {
                    max_step_l = max_step_l.max((lufs - pl).abs());
                    max_step_t = max_step_t.max((top - pt).abs());
                    min_step_t = min_step_t.min((top - pt).abs());
                }
                prev = Some((lufs, top));
            }
            println!("{name}: largest step {max_step_l:.2} LU, top band largest step {max_step_t:.2} dB, smallest {min_step_t:.3} dB");
        }
    }
    Ok(())
}
