//! Any suite instrument as the app plays it, rendered headlessly to WAV
//! (docs/instruments/). The piano's own harness is `piano_live.rs`; this is
//! its equivalent for every stock id.
//!
//! `suite_live batch <spec.txt>` renders one file per line of the spec:
//!
//! ```text
//! <out.wav> <id> <key> <velocity 0..1> <held s> <length s> [variant] [name=value ...]
//! ```
//!
//! - each line on a fresh host (modulators start in the same phase), the
//!   instrument installed and selected through the live path, the player
//!   controls sent through the app's own command (`SoundAction::Controls`)
//!   and given 0.6 s to glide, then one note through `MidiPlayer` (velocity
//!   as the MIDI byte `round(v * 127)`), the host's capture (track strip and
//!   master included) from the note-on;
//! - `variant`: `app` (the definition as it ships), `norev` (no
//!   environment), `dry` (no attitude, no environment), `bare` (dry, and
//!   the bus compressor kept out of action: bus input 20 dB down, so
//!   levels read 20 dB low);
//!   variants keep the instrument's id so seeds match (piano LIVE.md's trap);
//! - `key` may be a chord `60+64+67` or a staggered stack `60,64,67`
//!   (80 ms apart, all held: voice stealing); a `def=<path>` value replaces the
//!   definition with a file (same id rules).
//!
//! `suite_live phrase <out.wav> <id> [variant] [name=value ...]`: chords,
//! fast repeated notes and staccato at one velocity (0.7).
//!
//! `suite_live sweep <out.wav> <id> <name> <key(s)> <seconds> [variant]`:
//! hold the key(s) and move one control from 0 to 1 and back through the
//! app's command path in 10 ms steps (as a dragged knob sends), to hear
//! zipper, jumps and dead zones.
//!
//! Nothing here plays aloud; the renderer writes into a buffer.
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host, MidiPlayer};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};
use std::path::Path;

const RATE: u32 = 48000;

fn write_wav(path: &Path, frames: &[[f32; 2]]) {
    let mut b = Vec::with_capacity(44 + frames.len() * 8);
    let data = (frames.len() * 8) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for f in frames {
        b.extend_from_slice(&f[0].to_le_bytes());
        b.extend_from_slice(&f[1].to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

fn until(host: &mut Host, renderer: &mut Renderer, t: f64) {
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < t {
        renderer.output(&mut out, 2, false);
        let now = host.now();
        if let Err(e) = host.pump(now) {
            panic!("{e} at {now:.3} s: {}", host.cleanup());
        }
    }
}

/// The definition for a variant (see the module docs).
fn definition(id: &str, variant: &str, file: Option<&str>) -> String {
    let json = match file {
        Some(p) => std::fs::read_to_string(p).unwrap(),
        None => note_instrument::suite(id)
            .or_else(|| note_instrument::kit(id))
            .unwrap_or_else(|| panic!("no suite instrument or kit {id}"))
            .to_owned(),
    };
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let o = v.as_object_mut().unwrap();
    match variant {
        "app" => {}
        "norev" => {
            o.remove("environment");
        }
        "dry" | "bare" => {
            o.remove("environment");
            o.remove("attitude");
            if variant == "bare" {
                // The bus compressor kept out of action: the bus input 20 dB
                // down (its knee starts 18 dB under full scale), the trim
                // as it was (levels read 20 dB low).
                let bus = o.get_mut("bus").unwrap().as_array_mut().unwrap();
                for b in bus.iter_mut() {
                    if b["type"].as_str() == Some("gain") {
                        let g = b["value"].as_f64().unwrap_or(1.0);
                        b["value"] = serde_json::json!(g * 0.1);
                    }
                }
            }
        }
        other => panic!("unknown variant {other}"),
    }
    serde_json::to_string(&v).unwrap()
}

struct Session {
    host: Host,
    renderer: Renderer,
    midi: MidiPlayer,
}

impl Session {
    fn new(id: &str, variant: &str, file: Option<&str>, seconds: f64, controls: &[(String, f64)]) -> Self {
        let (mut renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(seconds + 3.0)).unwrap();
        host.set_library_characters(note_instrument::signature_characters())
            .unwrap();
        let json = definition(id, variant, file);
        host.put_instrument(id, &json).unwrap();
        until(&mut host, &mut renderer, 0.05);
        host.select_instrument(Choice::Custom(id.to_owned())).unwrap();
        until(&mut host, &mut renderer, 0.1);
        if !controls.is_empty() {
            host.sound(SoundAction::Controls {
                target: SoundTarget::Track(0),
                values: controls.to_vec(),
            })
            .unwrap();
        }
        until(&mut host, &mut renderer, 0.7);
        Self {
            host,
            renderer,
            midi: MidiPlayer::default(),
        }
    }
    fn until(&mut self, t: f64) {
        until(&mut self.host, &mut self.renderer, t);
    }
    fn on(&mut self, key: u8, v: f64) {
        let vel = ((v * 127.0).round() as u8).clamp(1, 127);
        self.midi.packet(&mut self.host, &[0x90, key, vel]).unwrap();
    }
    fn off(&mut self, key: u8) {
        self.midi.packet(&mut self.host, &[0x80, key, 0]).unwrap();
    }
    fn controls(&mut self, values: &[(String, f64)]) {
        self.host
            .sound(SoundAction::Controls {
                target: SoundTarget::Track(0),
                values: values.to_vec(),
            })
            .unwrap();
    }
    fn write(&mut self, out: &Path, start: f64, seconds: f64) {
        let f = self.host.capture.frames();
        let a = (start * f64::from(RATE)) as usize;
        let b = (a + (seconds * f64::from(RATE)) as usize).min(f.len());
        write_wav(out, &f[a..b]);
        let _ = self.host.stop("suite_live");
    }
}

fn parse_controls(args: &[String]) -> (Vec<(String, f64)>, Option<String>) {
    let mut c = Vec::new();
    let mut file = None;
    for a in args {
        let (n, v) = a.split_once('=').unwrap_or_else(|| panic!("bad control {a}"));
        if n == "def" {
            file = Some(v.to_owned());
        } else {
            c.push((n.to_owned(), v.parse().unwrap()));
        }
    }
    (c, file)
}

fn keys(s: &str) -> Vec<u8> {
    s.split('+').map(|k| k.parse().unwrap()).collect()
}

fn batch(spec: &Path) {
    let text = std::fs::read_to_string(spec).unwrap();
    for line in text.lines() {
        let w: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        if w.is_empty() || w[0].starts_with('#') {
            continue;
        }
        let out = Path::new(&w[0]);
        let id = &w[1];
        // `a+b+c` strikes together; `a,b,c` one after another 80 ms apart
        // (all held), to make the engine steal voices.
        let (ks, stagger) = if w[2].contains(',') {
            (w[2].split(',').map(|k| k.parse().unwrap()).collect::<Vec<u8>>(), 0.08)
        } else {
            (keys(&w[2]), 0.0)
        };
        let v: f64 = w[3].parse().unwrap();
        let held: f64 = w[4].parse().unwrap();
        let len: f64 = w[5].parse().unwrap();
        let (variant, rest) = match w.get(6) {
            Some(x) if !x.contains('=') => (x.as_str(), &w[7..]),
            _ => ("app", &w[6.min(w.len())..]),
        };
        let (controls, file) = parse_controls(rest);
        let mut s = Session::new(id, variant, file.as_deref(), len, &controls);
        let start = s.host.now();
        for (i, &k) in ks.iter().enumerate() {
            if stagger > 0.0 {
                s.until(start + i as f64 * stagger);
            }
            s.on(k, v);
        }
        s.until(start + held);
        for &k in &ks {
            s.off(k);
        }
        s.until(start + len);
        s.write(out, start, len);
    }
}

/// Chords, fast repeated notes and staccato at velocity 0.7 (the laptop
/// keyboard's one velocity), 16 s.
fn phrase(out: &Path, id: &str, variant: &str, controls: &[(String, f64)], file: Option<&str>) {
    let mut ev: Vec<(f64, bool, u8, f64)> = Vec::new();
    let note = |at: f64, k: u8, held: f64, v: f64, ev: &mut Vec<(f64, bool, u8, f64)>| {
        ev.push((at, true, k, v));
        ev.push((at + held, false, k, 0.0));
    };
    // Held chords: Cmaj7, Am9, Dm7, G7sus (voiced round middle C).
    let chords: [&[u8]; 4] = [&[48, 55, 64, 71], &[45, 55, 60, 64, 71], &[50, 57, 60, 65], &[43, 53, 60, 65, 69]];
    for (i, c) in chords.iter().enumerate() {
        for &k in *c {
            note(i as f64 * 1.0, k, 0.95, 0.7, &mut ev);
        }
    }
    // Fast repeated notes: C5 sixteenths at 120 bpm, then A3.
    for i in 0..16 {
        note(4.2 + i as f64 * 0.125, 72, 0.1, 0.7, &mut ev);
    }
    for i in 0..8 {
        note(6.3 + i as f64 * 0.125, 57, 0.1, 0.7, &mut ev);
    }
    // Staccato chords and a staccato line.
    for i in 0..6 {
        for &k in &[52u8, 59, 64, 67] {
            note(7.6 + i as f64 * 0.25, k, 0.06, 0.7, &mut ev);
        }
    }
    let line = [60u8, 62, 64, 67, 69, 72, 74, 76, 79, 81, 84, 86];
    for (i, &k) in line.iter().enumerate() {
        note(9.3 + i as f64 * 0.11, k, 0.05, 0.7, &mut ev);
    }
    // A soft and a loud chord, held.
    for &k in &[41u8, 57, 60, 64, 69] {
        note(11.0, k, 1.4, 0.35, &mut ev);
    }
    for &k in &[41u8, 57, 60, 64, 69] {
        note(13.0, k, 1.4, 1.0, &mut ev);
    }
    ev.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
    // PHRASE_FROM / PHRASE_TO (seconds): play only the events in that span.
    let span = |name: &str, d: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (from, to) = (span("PHRASE_FROM", 0.0), span("PHRASE_TO", 1e9));
    ev.retain(|e| e.0 >= from && e.0 < to);
    let len = 16.0;
    let mut s = Session::new(id, variant, file, len, controls);
    let start = s.host.now();
    for (at, on, k, v) in ev {
        s.until(start + at);
        if on {
            s.on(k, v)
        } else {
            s.off(k)
        }
    }
    s.until(start + len);
    s.write(out, start, len);
}

/// Hold `keys` and move control `name` 0 → 1 → 0 over `seconds` in 10 ms
/// steps (0.5 s held at each end).
fn sweep(out: &Path, id: &str, name: &str, ks: &[u8], seconds: f64, variant: &str, v: f64) {
    let len = seconds + 2.0;
    let mut s = Session::new(id, variant, None, len, &[(name.to_owned(), 0.0)]);
    let start = s.host.now();
    for &k in ks {
        s.on(k, v);
    }
    s.until(start + 0.5);
    let steps = (seconds / 0.01).round() as usize;
    for i in 0..=steps {
        let x = i as f64 / steps as f64;
        let val = if x < 0.5 { 2.0 * x } else { 2.0 - 2.0 * x };
        s.controls(&[(name.to_owned(), val)]);
        s.until(start + 0.5 + x * seconds);
    }
    s.until(start + seconds + 1.0);
    for &k in ks {
        s.off(k);
    }
    s.until(start + len);
    s.write(out, start, len);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("batch") => batch(Path::new(&a[2])),
        Some("phrase") => {
            let (variant, rest) = match a.get(4) {
                Some(x) if !x.contains('=') => (x.as_str(), &a[5..]),
                _ => ("app", &a[4.min(a.len())..]),
            };
            let (c, file) = parse_controls(rest);
            phrase(Path::new(&a[2]), &a[3], variant, &c, file.as_deref());
        }
        Some("sweep") => {
            let variant = a.get(7).map(String::as_str).unwrap_or("app");
            let v: f64 = a.get(8).and_then(|s| s.parse().ok()).unwrap_or(0.7);
            sweep(
                Path::new(&a[2]),
                &a[3],
                &a[4],
                &keys(&a[5]),
                a[6].parse().unwrap(),
                variant,
                v,
            );
        }
        _ => eprintln!("usage: suite_live batch <spec> | phrase <out> <id> [variant] [k=v..] | sweep <out> <id> <control> <keys> <seconds> [variant] [velocity]"),
    }
}
