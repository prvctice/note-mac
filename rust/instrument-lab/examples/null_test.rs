//! Null tests for engine changes that may move bits (the piano budget pass,
//! docs/piano/BUDGET.md): render the same phrases from two builds and
//! subtract them. Nothing is played.
//!
//! `null_test render <dir>`: the stock Piano and the bundled piano on long
//! phrases (dense chords, a pedalled ballad, fast repeated chords, a low
//! note left ringing under the pedal, very soft notes), each written to
//! `<dir>/<name>.f32` (left then right, f32 little endian).
//! `null_test compare <a> <b>`: every `.f32` file in both directories (these
//! or `render_hashes`' `RENDER_DUMP` files): its peak and the peak of the
//! difference, dB full scale, and the difference against the render's
//! peak. Identical files print `identical`.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example null_test -- render /tmp/new
//! ```
use note_instrument_lab::{render_phrase, Definition, Options, Phrase};
use std::fmt::Write as _;

fn phrases() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    // Dense chords: six notes on every beat at 100 bpm, held 0.9 beat.
    let voicings: [[i32; 6]; 4] = [[0, 7, 12, 16, 19, 24], [-3, 4, 9, 12, 16, 21], [-7, 0, 5, 9, 12, 17], [-5, 2, 7, 11, 14, 19]];
    let mut notes = String::new();
    for bar in 0..4 {
        for beat in 0..4 {
            for (k, step) in voicings[bar].iter().enumerate() {
                let t = (bar * 4 + beat) as f64 * 0.6;
                let _ = write!(notes, r#"{{"key": {}, "velocity": {}, "start": {t}, "duration": 0.54}},"#, 48 + step, 0.55 + 0.05 * k as f64);
            }
        }
    }
    notes.pop();
    out.push(("dense", format!(r#"{{"notes": [{notes}], "tail": 4.0}}"#)));
    // A pedalled ballad at 80 bpm, the pedal changed each bar.
    let roots = [36, 33, 29, 31];
    let thirds = [4, 3, 4, 4];
    let melody = [[79, 77, 76, 74], [76, 74, 72, 71], [72, 74, 76, 77], [79, 81, 79, 74]];
    let mut notes = String::new();
    let mut pedal = String::new();
    for bar in 0..4 {
        let b = bar as f64 * 3.0;
        let (r, third) = (roots[bar], thirds[bar]);
        let m = melody[bar];
        let ns: [(i32, f64, f64); 12] = [
            (r, 0.7, 0.0), (r + 24, 0.45, 0.0), (r + 24 + third, 0.48, 0.0), (r + 31, 0.51, 0.0), (m[0], 0.68, 0.0),
            (r + 7, 0.5, 0.75), (m[1], 0.6, 1.125), (r + 12, 0.5, 1.5), (m[2], 0.64, 1.5),
            (r + 12 + third, 0.48, 2.25), (m[3], 0.6, 2.25), (m[3] - 2, 0.55, 2.625),
        ];
        for (k, v, at) in ns {
            let _ = write!(notes, r#"{{"key": {k}, "velocity": {v}, "start": {}, "duration": 0.3}},"#, b + at);
        }
        let _ = write!(pedal, r#"{{"down": {}, "up": {}}},"#, b + 0.1, b + 3.05);
    }
    notes.pop();
    pedal.pop();
    out.push(("ballad", format!(r#"{{"notes": [{notes}], "pedal": [{pedal}], "tail": 6.0}}"#)));
    // Fast repeated chords, no pedal: eighths at 140 bpm.
    let mut notes = String::new();
    for e in 0..24 {
        for (k, step) in [0, 12, 24, 28, 31, 36].iter().enumerate() {
            let _ = write!(notes, r#"{{"key": {}, "velocity": {}, "start": {}, "duration": 0.14}},"#, 36 + step, 0.6 + 0.02 * k as f64, e as f64 * 60.0 / 280.0);
        }
    }
    notes.pop();
    out.push(("repeated", format!(r#"{{"notes": [{notes}], "tail": 3.0}}"#)));
    // A low note and a high one left ringing under the pedal: the longest tails.
    out.push(("ringing", r#"{"notes": [{"key": 24, "velocity": 0.8, "start": 0.0, "duration": 0.5}, {"key": 84, "velocity": 0.6, "start": 0.0, "duration": 0.5}], "pedal": [{"down": 0.0, "up": 14.0}], "tail": 2.0}"#.to_owned()));
    // Very soft notes, alone, ringing out.
    out.push(("soft", r#"{"notes": [{"key": 40, "velocity": 0.08, "start": 0.0, "duration": 6.0}, {"key": 67, "velocity": 0.1, "start": 0.5, "duration": 6.0}, {"key": 96, "velocity": 0.12, "start": 1.0, "duration": 4.0}], "tail": 3.0}"#.to_owned()));
    out
}

fn render(dir: &str) {
    let definitions = [
        ("stock", note_instrument::suite("note-piano").unwrap().to_owned()),
        (
            "bundled",
            note_instrument::bundled("piano").unwrap().replacen("\"id\": \"piano\"", "\"id\": \"piano_null\"", 1),
        ),
    ];
    for (who, json) in &definitions {
        for (name, phrase) in phrases() {
            let phrase = Phrase::from_json(&phrase).unwrap();
            let r = render_phrase(&Definition::Json(json.clone()), &phrase, &Options::default()).unwrap();
            let bytes: Vec<u8> = r.audio.left.iter().chain(&r.audio.right).flat_map(|s| s.to_le_bytes()).collect();
            std::fs::write(format!("{dir}/{who}-{name}.f32"), bytes).unwrap();
            println!("{who}-{name}: {} frames", r.audio.left.len());
        }
    }
}

fn read(path: &std::path::Path) -> Vec<f32> {
    std::fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}

fn compare(a: &str, b: &str) {
    let mut names: Vec<_> = std::fs::read_dir(a)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".f32") && !n.starts_with("._"))
        .collect();
    names.sort();
    let mut worst = f64::NEG_INFINITY;
    for name in names {
        let pb = std::path::Path::new(b).join(&name);
        if !pb.exists() {
            println!("{name}: missing in {b}");
            continue;
        }
        let (x, y) = (read(&std::path::Path::new(a).join(&name)), read(&pb));
        if x.len() != y.len() {
            println!("{name}: lengths differ ({} against {})", x.len(), y.len());
            continue;
        }
        if x.iter().zip(&y).all(|(p, q)| p.to_bits() == q.to_bits()) {
            println!("{name}: identical");
            continue;
        }
        let peak = x.iter().fold(0.0f64, |m, v| m.max(f64::from(v.abs())));
        let (mut diff, mut at) = (0.0f64, 0usize);
        for (i, (p, q)) in x.iter().zip(&y).enumerate() {
            let d = f64::from((p - q).abs());
            if d > diff {
                (diff, at) = (d, i);
            }
        }
        let frames = x.len() / 2;
        worst = worst.max(db(diff));
        println!(
            "{name}: peak {:.1} dBFS, difference peak {:.1} dBFS ({:.1} dB under the render's peak) at {:.3} s",
            db(peak),
            db(diff),
            db(peak) - db(diff),
            (at % frames) as f64 / 48000.0
        );
    }
    if worst > f64::NEG_INFINITY {
        println!("worst difference: {worst:.1} dBFS");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first().map(String::as_str), args.get(1), args.get(2)) {
        (Some("render"), Some(dir), _) => render(dir),
        (Some("compare"), Some(a), Some(b)) => compare(a, b),
        _ => eprintln!("usage: null_test render <dir> | compare <a> <b>"),
    }
}
