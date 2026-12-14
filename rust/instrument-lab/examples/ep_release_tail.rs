//! The stock Electric piano's key-off tail at the Pedal's settings, through
//! the app's engine path (`render::render`: the shared renderer, the shared
//! voice controllers and their cleanup timers, the bus, attitude and room).
//! One note per render, held 1 s then released; prints the level after the
//! key up in 10 ms RMS windows (dB, both channels' mean) and the largest
//! drop between consecutive windows while the tail is above -110 dBFS.
//! `dump <dir>` writes the stock suite's other instruments' renders (raw
//! f32) for a before/after byte comparison (`DUMP_WITH_EP=1`: the Electric
//! piano too). Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example ep_release_tail -- \
//!   [--full] [keys=40,60,84] [pedals=0,0.3,0.5,0.8,1]
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example ep_release_tail -- \
//!   dump <dir>
//! ```
use note_instrument_lab::render::{default_samples, render, Definition};
use note_instrument_lab::Phrase;
use serde_json::json;

const EP: &str = include_str!("../../instrument/suite/note-electric-piano.json");
const OTHERS: [&str; 8] = [
    "note-piano",
    "note-organ",
    "note-clav",
    "note-bells",
    "note-waves",
    "note-bass",
    "note-synth",
    "note-strings",
];

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("dump") {
        return dump(args.get(1).ok_or("dump <dir>")?);
    }
    let full = args.iter().any(|a| a == "--full");
    let list = |name: &str, default: &[f64]| -> Vec<f64> {
        args.iter()
            .find_map(|a| a.strip_prefix(&format!("{name}=")))
            .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
            .unwrap_or_else(|| default.to_vec())
    };
    let keys = list("keys", &[40.0, 60.0, 84.0]);
    let pedals = list("pedals", &[0.0, 0.3, 0.5, 0.8, 1.0]);
    let def = Definition::Json(EP.to_owned());
    for &key in &keys {
        for &k2 in &pedals {
            let velocity = list("velocity", &[0.7])[0];
            let mut phrase = Phrase::single(key, velocity, 1.0);
            phrase.tail = 40.0;
            phrase.controls.macros = vec![("k2".into(), k2)];
            // Chain parameters set directly (`set=tape.age:0,room.mix:0`).
            if let Some(set) = args.iter().find_map(|a| a.strip_prefix("set=")) {
                for pair in set.split(',') {
                    let (id, v) = pair.split_once(':').ok_or("set=id:value,...")?;
                    let v: f64 = v.parse().map_err(|_| "set=id:value,...")?;
                    phrase.controls.parameters.push((id.to_owned(), v));
                }
            }
            let r = render(&def, &phrase, &default_samples())?;
            let rate = f64::from(r.rate);
            // `zoom=a,b`: 1 ms levels from a to b seconds after the key up.
            if let Some(z) = args.iter().find_map(|a| a.strip_prefix("zoom=")) {
                let (a, b) = z.split_once(',').ok_or("zoom=a,b")?;
                let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
                let ms = (0.001 * rate) as usize;
                let line: Vec<String> = (((1.0 + a) * rate) as usize..((1.0 + b) * rate) as usize)
                    .step_by(ms)
                    .map(|i| {
                        let (mut l, mut rr) = (0.0, 0.0);
                        for j in i..i + ms {
                            l += f64::from(r.left[j]).powi(2);
                            rr += f64::from(r.right[j]).powi(2);
                        }
                        format!(
                            "{:.0}/{:.0}",
                            10.0 * (l / ms as f64 + 1e-30).log10(),
                            10.0 * (rr / ms as f64 + 1e-30).log10()
                        )
                    })
                    .collect();
                println!("zoom {}", line.join(" "));
            }
            let win = (0.01 * rate) as usize;
            let up = (1.0 * rate) as usize;
            let db: Vec<f64> = (0..r.left.len())
                .step_by(win)
                .take_while(|i| i + win <= r.left.len())
                .map(|i| {
                    let s: f64 = (i..i + win)
                        .map(|j| {
                            let m = 0.5 * f64::from(r.left[j] + r.right[j]);
                            m * m
                        })
                        .sum();
                    10.0 * (s / win as f64 + 1e-30).log10()
                })
                .collect();
            // The strike's loudest window, then the tail from the key up.
            let peak = db.iter().cloned().fold(f64::MIN, f64::max);
            let db = db[up / win..].to_vec();
            let (mut drop, mut at) = (0.0, 0);
            for i in 1..db.len() {
                if db[i - 1] > -110.0 && db[i - 1] - db[i] > drop {
                    drop = db[i - 1] - db[i];
                    at = i;
                }
            }
            let below = |level: f64| {
                db.iter()
                    .position(|d| *d <= level)
                    .map_or("never".to_owned(), |i| format!("{:.2} s", i as f64 * 0.01))
            };
            println!(
                "key {key} pedal {k2}: peak {peak:.1} dB, {:.1} dB at the key up; below -60 dB {}, -80 dB {}, -100 dB {}; largest window-to-window drop above -110 dB: {drop:.1} dB at {:.2} s ({:.1} -> {:.1} dB)",
                db[0],
                below(-60.0),
                below(-80.0),
                below(-100.0),
                at as f64 * 0.01,
                db[at.saturating_sub(1)],
                db[at],
            );
            if full {
                let end = db.iter().position(|d| *d <= -110.0).unwrap_or(db.len());
                let line: Vec<String> = db[..end].iter().map(|d| format!("{d:.0}")).collect();
                println!("  {}", line.join(" "));
            }
        }
    }
    Ok(())
}

/// Each other stock instrument: three keys held 1 s and released, then a
/// tapped chord, at the Pedal (k2) 0, rest and 1, written raw (f32 LE,
/// left then right) to `<dir>/<id>-<k2>.f32`.
fn dump(dir: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // DUMP_WITH_EP=1 adds the Electric piano itself (LIVE.md section 27: the
    // Piano's own change checked against the other eight).
    let with_ep = std::env::var("DUMP_WITH_EP").is_ok();
    for id in OTHERS
        .iter()
        .copied()
        .chain(with_ep.then_some("note-electric-piano"))
    {
        let source = note_instrument::suite(id).ok_or(format!("no suite {id}"))?;
        let def = Definition::Json(source.to_owned());
        let compiled = def.compile().map_err(|e| e.to_string())?;
        let has_k2 = compiled
            .set_macro(&mut compiled.default_controls(), "k2", 0.5)
            .is_ok();
        let pedals: &[Option<f64>] = if has_k2 {
            &[None, Some(0.0), Some(1.0)]
        } else {
            &[None]
        };
        for k2 in pedals {
            let macros = match k2 {
                Some(v) => json!({ "k2": v }),
                None => json!({}),
            };
            let phrase = Phrase::from_value(&json!({
                "notes": [
                    {"key": 40, "velocity": 0.7, "start": 0.0, "duration": 1.0},
                    {"key": 60, "velocity": 0.7, "start": 1.5, "duration": 1.0},
                    {"key": 84, "velocity": 0.7, "start": 3.0, "duration": 1.0},
                    {"key": 60, "velocity": 0.5, "start": 4.5, "duration": 0.1},
                    {"key": 64, "velocity": 0.6, "start": 4.5, "duration": 0.1},
                    {"key": 67, "velocity": 0.8, "start": 4.5, "duration": 0.1}
                ],
                "controls": {"macros": macros},
                "tail": 6.0
            }))?;
            let r = render(&def, &phrase, &default_samples())?;
            let mut bytes = Vec::with_capacity(8 * r.left.len());
            for v in r.left.iter().chain(&r.right) {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let name = format!(
                "{dir}/{id}-{}.f32",
                k2.map_or("rest".to_owned(), |v| v.to_string())
            );
            std::fs::write(&name, bytes).map_err(|e| e.to_string())?;
            println!("{name}: {} frames, refused {}", r.left.len(), r.refused);
        }
    }
    Ok(())
}
