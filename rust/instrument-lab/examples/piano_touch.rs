//! How the stock Piano answers an ordinary press (the computer keys play 0.7):
//! single notes across the keyboard at velocities 0.3 to 0.9, held (4.5 s)
//! and tapped (key down 120 ms and 300 ms, as computer keys are pressed),
//! through the app's engine path at rest, with its room and without it,
//! and, with `NOTE_PIANO_ASSETS` set, for the separately supplied reference
//! recordings used to fit the Piano tables. Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example piano_touch -- [definition.json]
//! ```
use note_instrument_lab::render::{default_samples, render, Definition};
use note_instrument_lab::Phrase;

const KEYS: [(u8, &str); 6] = [(33, "A1"), (45, "A2"), (57, "A3"), (69, "A4"), (81, "A5"), (84, "C6")];
const VELOCITIES: [f64; 6] = [0.3, 0.5, 0.6, 0.7, 0.8, 0.9];

fn mono(l: &[f32], r: &[f32]) -> Vec<f64> {
    l.iter().zip(r).map(|(a, b)| 0.5 * f64::from(a + b)).collect()
}
/// dB of the mean square over `w` frames from `at`.
fn level(x: &[f64], at: usize, w: usize) -> f64 {
    let s = &x[at.min(x.len())..(at + w).min(x.len())];
    if s.is_empty() {
        return -200.0;
    }
    10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64 + 1e-20).log10()
}
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (xr, xi) = (re[i + k + len / 2], im[i + k + len / 2]);
                let (vr, vi) = (xr * c - xi * s, xr * s + xi * c);
                let (ur, ui) = (re[i + k], im[i + k]);
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
            }
        }
        len <<= 1;
    }
}
/// Power-weighted spectral centroid (Hz) of `n` frames from `at` (Hann).
fn centroid(x: &[f64], at: usize, n: usize, rate: f64) -> f64 {
    let size = n.next_power_of_two();
    let mut re = vec![0.0; size];
    let mut im = vec![0.0; size];
    for i in 0..n.min(x.len().saturating_sub(at)) {
        re[i] = x[at + i] * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos());
    }
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..size / 2 {
        let p = re[k] * re[k] + im[k] * im[k];
        num += p * k as f64 * rate / size as f64;
        den += p;
    }
    num / den.max(1e-30)
}

struct Note {
    x: Vec<f64>,
    onset: usize,
    rate: f64,
}
fn note(def: &Definition, key: u8, velocity: f64, hold: f64, tail: f64) -> Note {
    let mut phrase = Phrase::single(f64::from(key), velocity, hold);
    phrase.tail = tail;
    let r = render(def, &phrase, &default_samples()).unwrap();
    let x = mono(&r.left, &r.right);
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let onset = x.iter().position(|v| v.abs() > peak * 1e-3).unwrap_or(0);
    Note { x, onset, rate: f64::from(r.rate) }
}
impl Note {
    fn at(&self, t: f64) -> usize {
        (t * self.rate) as usize
    }
    /// Level (dB) of 20 ms around `t` seconds after the onset.
    fn db(&self, t: f64) -> f64 {
        level(&self.x, self.onset + self.at(t).saturating_sub(self.at(0.01)), self.at(0.02))
    }
    /// Seconds after the key up (at `up` s from the start of the render)
    /// until the level (10 ms windows) stays `fall` dB under its level at the key up.
    fn fall(&self, up: f64, fall: f64) -> f64 {
        let w = self.at(0.01);
        let start = self.at(up);
        let ref_db = level(&self.x, start.saturating_sub(w), w);
        let mut last_above = start;
        let mut i = start;
        while i + w <= self.x.len() {
            if level(&self.x, i, w) > ref_db - fall {
                last_above = i + w;
            }
            i += w;
        }
        (last_above - start) as f64 / self.rate
    }
}

fn row(name: &str, def: &Definition) {
    println!("\n== {name}");
    println!("held 4.5 s: dB under the first 20 ms at 0.25 0.5 1 2 4 s | decay dB/s 0.1-0.6 s, 1.5-4 s | level 0-1 s dBFS | centroid Hz 0-100 ms, 0.3-0.8 s");
    for (key, label) in KEYS {
        for v in VELOCITIES {
            let n = note(def, key, v, 4.5, 1.0);
            let head = n.db(0.01);
            let d: Vec<String> = [0.25, 0.5, 1.0, 2.0, 4.0].iter().map(|t| format!("{:6.1}", n.db(*t) - head)).collect();
            let s1 = (n.db(0.1) - n.db(0.6)) / 0.5;
            let s2 = (n.db(1.5) - n.db(4.0)) / 2.5;
            let loud = level(&n.x, n.onset, n.at(1.0));
            let c1 = centroid(&n.x, n.onset, n.at(0.1), n.rate);
            let c2 = centroid(&n.x, n.onset + n.at(0.3), n.at(0.5), n.rate);
            println!("{label} v{v:.1}: {} | {s1:5.1} {s2:5.1} | {loud:6.1} | {c1:5.0} {c2:5.0}", d.join(""));
        }
    }
    println!("taps: after the key up, s until 20 and 40 dB down (key down 120 ms | 300 ms | held 1 s)");
    for (key, label) in KEYS {
        for v in [0.5, 0.7, 0.9] {
            let mut cols = Vec::new();
            for hold in [0.12, 0.3, 1.0] {
                let n = note(def, key, v, hold, 3.0);
                let up = n.onset as f64 / n.rate + hold;
                cols.push(format!("{:5.2} {:5.2}", n.fall(up, 20.0), n.fall(up, 40.0)));
            }
            println!("{label} v{v:.1}: {}", cols.join(" | "));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json = match args.first() {
        Some(path) => std::fs::read_to_string(path).unwrap(),
        None => note_instrument::suite("note-piano").unwrap().to_owned(),
    };
    let mut dry: serde_json::Value = serde_json::from_str(&json).unwrap();
    dry["environment"]["chain"] = serde_json::json!([]);
    let only = std::env::var("ONLY").unwrap_or_default();
    if only == "shape" {
        shape(&Definition::Json(json.clone()), &Definition::Json(dry.to_string()));
        return;
    }
    if only.is_empty() || only == "piano" {
        row("note-piano at rest, its room", &Definition::Json(json.clone()));
    }
    if only.is_empty() || only == "dry" {
        row("note-piano at rest, no room", &Definition::Json(dry.to_string()));
    }
    if only == "salamander" || (only.is_empty() && !default_samples().as_os_str().is_empty()) {
        row("Salamander (the recorded grand)", &Definition::from_arg("piano").unwrap());
    }
}

/// The fine shape: the strike (dB under the loudest 10 ms at 10, 30, 60,
/// 100, 200, 400 ms) and, for a 120 ms tap, the level after the key up (dB
/// under the level at the key up at 25, 50, 100, 150, 200, 300, 500 ms),
/// with the room and without.
fn shape(room: &Definition, dry: &Definition) {
    let reference = Definition::from_arg("piano").unwrap();
    let mut variants = vec![("room", room), ("dry", dry)];
    if !default_samples().as_os_str().is_empty() {
        variants.push(("salamander", &reference));
    }
    for (name, def) in variants {
        println!("\n== {name}: strike dB at 10 30 60 100 200 400 ms | 120 ms tap, after key up 25 50 100 150 200 300 500 ms");
        for (key, label) in KEYS {
            for v in [0.5, 0.7, 0.9] {
                let n = note(def, key, v, 0.12, 2.0);
                let w = n.at(0.01);
                let peak = (0..n.at(0.1)).step_by(w / 2).map(|i| level(&n.x, n.onset + i, w)).fold(-200.0, f64::max);
                let s: Vec<String> = [0.01, 0.03, 0.06, 0.1].iter().map(|t| format!("{:6.1}", level(&n.x, n.onset + n.at(*t) - w / 2, w) - peak)).collect();
                let h = note(def, key, v, 4.5, 0.5);
                let s2: Vec<String> = [0.2, 0.4].iter().map(|t| format!("{:6.1}", level(&h.x, h.onset + h.at(*t) - w / 2, w) - peak)).collect();
                let up = n.onset + n.at(0.12);
                let at_up = level(&n.x, up - w, w);
                let t: Vec<String> = [0.025, 0.05, 0.1, 0.15, 0.2, 0.3, 0.5].iter().map(|t| format!("{:6.1}", level(&n.x, up + n.at(*t) - w / 2, w) - at_up)).collect();
                println!("{label} v{v:.1}: {}{} | {}", s.join(""), s2.join(""), t.join(""));
            }
        }
    }
}
