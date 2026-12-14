//! The stock suite's velocity-to-attack table (`note_instrument_lab::attack`:
//! onset over sustain, 10-90 % rise, first-30 ms brightness, level) through
//! the app's engine path, and the owner's first Analog synth note of
//! `runaway05` at his saved controls. Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example velocity_attack -- \
//!   table [id ...] [all-keys] [name=value ...]
//! ... -- his <out-dir>            his first synth notes (WAV) and their front
//! ... -- wav <file> <from s> <hz> the front of a note in a recording
//! ... -- dump <dir>               raw renders of all nine for byte comparison
//! ```
use note_instrument_lab::attack::{self, keys, measure, Attack, TABLE};
use note_instrument_lab::render::{default_samples, render, Definition};
use note_instrument_lab::{audio_file, wav, Phrase};
use serde_json::json;

const SUITE: [&str; 9] = [
    "note-piano",
    "note-electric-piano",
    "note-organ",
    "note-clav",
    "note-bells",
    "note-waves",
    "note-bass",
    "note-synth",
    "note-strings",
];
/// The owner's Analog synth track in `runaway05` (track 0's saved values).
pub const HIS_SYNTH: [(&str, f64); 5] = [
    ("pad_x", 0.226_678_318_733_153_64),
    ("pad_y", 0.097_201_643_318_965_52),
    ("k1", 0.665),
    ("k2", 0.295),
    ("k3", 0.84),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("table") => table(&args[1..]),
        Some("his") => his(args.get(1).map_or("his-synth", String::as_str)),
        Some("wav") => from_wav(&args[1..]),
        Some("dump") => dump(args.get(1).map_or("dump", String::as_str)),
        Some("xcorr") => xcorr(&args[1..]),
        Some("sweep") => sweep(&args[1..]),
        _ => Err("usage: velocity_attack (table [id ...] | his <dir> | wav <f> <s> <hz> | dump <dir>)".into()),
    };
    if let Err(e) = r {
        eprintln!("velocity_attack: {e}");
        std::process::exit(1);
    }
}

fn def(id: &str) -> Result<Definition, String> {
    if id.ends_with(".json") {
        return Definition::from_arg(id);
    }
    Ok(Definition::Json(
        note_instrument::suite(id).ok_or(format!("no suite {id}"))?.to_owned(),
    ))
}

fn row(id: &str, key: f64, tag: &str, a: &Attack) {
    println!(
        "{id:22} {key:>3} {tag:>5}  onset {:>6.1} dB  rise {:>6.1} ms  bright {:>6.0} Hz ({:>+5.2} oct)  level {:>6.1} dB",
        a.onset_db, a.rise_ms, a.bright_hz, a.bright_oct, a.level_db
    );
}

fn table(args: &[String]) -> Result<(), String> {
    let all_keys = args.iter().any(|a| a == "all-keys");
    let mut macros = Vec::new();
    let mut only_key = None;
    for a in args.iter().filter(|a| a.contains('=')) {
        let (k, v) = a.split_once('=').unwrap();
        if k == "key" {
            only_key = Some(v.parse::<f64>().map_err(|e| e.to_string())?);
            continue;
        }
        macros.push((k.to_owned(), v.parse::<f64>().map_err(|e| e.to_string())?));
    }
    let m: Vec<(&str, f64)> = macros.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let ids: Vec<&str> = args
        .iter()
        .filter(|a| !a.contains('=') && *a != "all-keys")
        .map(String::as_str)
        .collect();
    let ids = if ids.is_empty() { SUITE.to_vec() } else { ids };
    for id in ids {
        let d = def(id)?;
        let ks = only_key.map_or(keys(id), |k| [k; 3]);
        for key in if all_keys { &ks[..] } else { &ks[..1] } {
            for (tag, v) in TABLE {
                row(id, *key, tag, &attack::note(&d, *key, v, &m)?);
            }
        }
    }
    Ok(())
}

/// `sweep <id|file> [key=k] [name=value ...]`: the front at velocities
/// 1.0, 0.9, ... 0.1, flagging a step that gets brighter or quicker.
fn sweep(args: &[String]) -> Result<(), String> {
    let id = args.first().ok_or("sweep <id|file>")?;
    let d = def(id)?;
    let mut key = keys(id)[0];
    let mut macros = Vec::new();
    for a in args[1..].iter().filter(|a| a.contains('=')) {
        let (k, v) = a.split_once('=').unwrap();
        let v: f64 = v.parse().map_err(|_| a.clone())?;
        if k == "key" {
            key = v;
        } else {
            macros.push((k.to_owned(), v));
        }
    }
    let m: Vec<(&str, f64)> = macros.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let mut last: Option<Attack> = None;
    for i in 0..10 {
        let v = 1.0 - 0.1 * f64::from(i);
        let a = attack::note(&d, key, v, &m)?;
        let flag = match last {
            Some(p) if a.bright_hz > p.bright_hz * 1.02 => " BRIGHTER",
            Some(p) if a.rise_ms < p.rise_ms - 0.3 => " QUICKER",
            _ => "",
        };
        row(id.rsplit('/').next().unwrap_or(id), key, &format!("{v:.1}"), &a);
        if !flag.is_empty() {
            println!("   ^{flag}");
        }
        last = Some(a);
    }
    Ok(())
}

/// His first synth notes (beats 0-4 of track 0 at 84 bpm) at his controls,
/// and his first note alone, held.
fn his(out: &str) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let d = def("note-synth")?;
    let spb = 60.0 / 84.0;
    let run: [(f64, f64, f64); 6] = [
        (50.0, 0.0, 0.02),
        (52.0, 0.0, 0.255_298_6),
        (54.0, 0.158_400_6, 0.288_411_6),
        (55.0, 0.402_680_9, 0.388_595_9),
        (57.0, 0.699_328_5, 0.311_259_4),
        (59.0, 0.891_565_4, 1.733_414_4),
    ];
    let notes: Vec<_> = run
        .iter()
        .map(|(k, b, l)| json!({"key": k, "velocity": 0.7, "start": b * spb, "duration": l * spb}))
        .collect();
    let m: serde_json::Map<_, _> = HIS_SYNTH.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
    let p = Phrase::from_value(&json!({"notes": notes, "controls": {"macros": m}, "tail": 1.0}))?;
    let r = render(&d, &p, &default_samples())?;
    std::fs::write(format!("{out}/his-run.wav"), wav::encode_f32(r.rate, &r.left, &r.right))
        .map_err(|e| e.to_string())?;
    envelope(&r.left, &r.right, f64::from(r.rate), 0.0);
    for (tag, v) in TABLE {
        row("his synth E3 (52)", 52.0, tag, &attack::note(&d, 52.0, v, &HIS_SYNTH)?);
    }
    Ok(())
}

/// 1 ms peak and RMS steps of the first 60 ms after `from` (dBFS, mono).
fn envelope(l: &[f32], r: &[f32], rate: f64, from: f64) {
    let a = (from * rate) as usize;
    let x: Vec<f64> = (a..(a + (0.12 * rate) as usize).min(l.len()))
        .map(|i| 0.5 * (f64::from(l[i]) + f64::from(r[i])))
        .collect();
    let t0 = x.iter().position(|s| s.abs() > 1e-4).unwrap_or(0);
    println!("onset at {:.4} s; first sample {:.5}", (a + t0) as f64 / rate, x[t0]);
    let n = (0.001 * rate) as usize;
    let mut line = String::new();
    for (j, c) in x[t0..].chunks(n).take(60).enumerate() {
        let pk = c.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        line += &format!("{j}:{:.1} ", 20.0 * pk.max(1e-9).log10());
        if j % 10 == 9 {
            println!("  {line}");
            line.clear();
        }
    }
    // the largest sample-to-sample step in the first 5 ms (a click)
    let step = x[t0..(t0 + 5 * n).min(x.len())]
        .windows(2)
        .fold(0.0f64, |m, w| m.max((w[1] - w[0]).abs()));
    println!("  largest step in the first 5 ms: {step:.5}");
}

fn from_wav(args: &[String]) -> Result<(), String> {
    let a = audio_file::read(std::path::Path::new(&args[0])).map_err(|e| format!("{e:?}"))?;
    let from: f64 = args[1].parse().map_err(|_| "from")?;
    let hz: f64 = args[2].parse().map_err(|_| "hz")?;
    let rate = f64::from(a.rate);
    let i = (from * rate) as usize;
    envelope(&a.left, &a.right, rate, from);
    let m = measure(&a.left[i..], &a.right[i..], rate, hz);
    row("wav", 0.0, "-", &m);
    Ok(())
}

/// `xcorr <a.wav> <b.wav> [seconds]`: the lag of `b` against `a` (by the
/// sample correlation of their mono mixes over the first seconds), their
/// gain ratio and residue at that lag, and 1 ms peaks of both over the
/// first 60 ms, side by side.
fn xcorr(args: &[String]) -> Result<(), String> {
    let read = |p: &str| audio_file::read(std::path::Path::new(p)).map_err(|e| format!("{p}: {e:?}"));
    let (a, b) = (read(&args[0])?, read(&args[1])?);
    let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let rate = f64::from(a.rate);
    let mono = |x: &note_instrument_lab::Audio| -> Vec<f64> {
        x.left.iter().zip(&x.right).map(|(l, r)| 0.5 * (f64::from(*l) + f64::from(*r))).collect()
    };
    let (x, y) = (mono(&a), mono(&b));
    let n = ((secs * rate) as usize).min(x.len()).min(y.len());
    let max_lag = (0.2 * rate) as i64;
    let (mut best, mut best_lag) = (f64::MIN, 0i64);
    for lag in -max_lag..=max_lag {
        let mut s = 0.0;
        for i in (0..n).step_by(4) {
            let j = i as i64 + lag;
            if j >= 0 && (j as usize) < y.len() {
                s += x[i] * y[j as usize];
            }
        }
        if s > best {
            best = s;
            best_lag = lag;
        }
    }
    let (mut xy, mut yy, mut xx) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let j = i as i64 + best_lag;
        if j >= 0 && (j as usize) < y.len() {
            xy += x[i] * y[j as usize];
            yy += y[j as usize] * y[j as usize];
            xx += x[i] * x[i];
        }
    }
    let g = xy / yy;
    let mut res = 0.0;
    for i in 0..n {
        let j = i as i64 + best_lag;
        if j >= 0 && (j as usize) < y.len() {
            res += (x[i] - g * y[j as usize]).powi(2);
        }
    }
    println!(
        "lag of b: {best_lag} frames ({:.2} ms); a = {:.3} dB * b; residue {:.1} dB under a; correlation {:.4}",
        best_lag as f64 / rate * 1000.0,
        20.0 * g.log10(),
        10.0 * (res / xx).log10(),
        xy / (xx * yy).sqrt()
    );
    let m = (0.001 * rate) as usize;
    let off = best_lag.max(0) as usize;
    for j in 0..60 {
        let pk = |v: &[f64], s: usize| v[s..(s + m).min(v.len())].iter().fold(0.0f64, |q, t| q.max(t.abs()));
        let (p, q) = (pk(&x, j * m), pk(&y, off + j * m));
        print!("{j}:{:.1}/{:.1} ", 20.0 * p.max(1e-9).log10(), 20.0 * q.max(1e-9).log10());
        if j % 6 == 5 {
            println!();
        }
    }
    Ok(())
}

/// All nine: three keys at five velocities held 0.6 s, a chord, a fast
/// legato run; and the Analog synth at his controls. Raw f32 LE, left then
/// right, `<dir>/<id>-<case>.f32`.
///
/// `DUMP_LOUD=1`: only velocities from the computer keys' 0.7 up. `DUMP_IDS`
/// (comma-separated ids or definition paths) in place of the suite.
fn dump(dir: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let loud = std::env::var("DUMP_LOUD").is_ok();
    let ids: Vec<String> = match std::env::var("DUMP_IDS") {
        Ok(list) => list.split(',').map(str::to_owned).collect(),
        Err(_) => SUITE.iter().map(|s| (*s).to_owned()).collect(),
    };
    let velocities: &[f64] = if loud {
        &[0.7, 0.75, 0.85, 1.0]
    } else {
        &[0.1, 0.3, 0.5, 0.7, 0.85, 1.0]
    };
    for id in ids.iter().map(String::as_str) {
        let d = def(id)?;
        let mut cases: Vec<(String, Vec<(&str, f64)>)> = vec![("rest".into(), vec![])];
        if id.contains("note-synth") {
            cases.push(("his".into(), HIS_SYNTH.to_vec()));
        }
        for (case, m) in cases {
            let mut notes = Vec::new();
            let mut t = 0.0;
            for key in keys(id) {
                for &v in velocities {
                    notes.push(json!({"key": key, "velocity": v, "start": t, "duration": 0.6}));
                    t += 0.9;
                }
            }
            for (i, k) in [0.0, 4.0, 7.0, 12.0].iter().enumerate() {
                let v = if loud { 0.7 + 0.1 * i as f64 } else { 0.5 + 0.1 * i as f64 };
                notes.push(json!({"key": keys(id)[0] + k, "velocity": v, "start": t, "duration": 0.4}));
            }
            t += 1.0;
            for i in 0..6 {
                notes.push(json!({"key": keys(id)[0] + [0.0, 2.0, 4.0, 5.0, 7.0, 9.0][i], "velocity": 0.7, "start": t + 0.12 * i as f64, "duration": 0.2}));
            }
            let mm: serde_json::Map<_, _> = m.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
            let p = Phrase::from_value(&json!({"notes": notes, "controls": {"macros": mm}, "tail": 2.0}))?;
            let r = render(&d, &p, &default_samples())?;
            let mut bytes = Vec::with_capacity(8 * r.left.len());
            for v in r.left.iter().chain(&r.right) {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let stem = id.rsplit('/').next().unwrap_or(id).trim_end_matches(".json");
            let name = format!("{dir}/{stem}-{case}.f32");
            std::fs::write(&name, bytes).map_err(|e| e.to_string())?;
            println!("{name}: {} frames, refused {}", r.left.len(), r.refused);
        }
    }
    Ok(())
}
