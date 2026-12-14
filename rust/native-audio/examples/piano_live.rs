//! The stock Piano as the app plays it, against the recordings (docs/piano/LIVE.md).
//!
//! `piano_live app <out.wav> [definition.json]` renders the score through the
//! live-keys path: `Host::interactive`, the suite's `note-piano` (or the
//! given definition) at its rest controls, notes and the sustain pedal as
//! MIDI packets, then the host's capture (track strip and master included).
//! `piano_live reference <assets> <out.wav>` renders the same score from the
//! Salamander recordings (nearest recorded key, resampled at most a semitone;
//! the layer the velocity names; a key up or pedal up fades it at a damper
//! rate). The reference is for judging only: nothing here ships.
use note_native_audio::control::{Choice, Host, MidiPlayer};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};
use std::path::Path;

const RATE: u32 = 48000;

/// One score event: seconds, then a note (key, layer 1-16, seconds held)
/// or the pedal (down / up).
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Note { at: f64, key: u8, layer: u8, held: f64 },
    Pedal { at: f64, down: bool },
}

/// The restrike score (`SCORE=restrike`): pedalled repeated C4s, quick
/// repeated C5s with no pedal, a trill.
fn restrike_score() -> (Vec<Event>, Vec<(&'static str, f64, f64)>) {
    let mut e = vec![Event::Pedal { at: 0.0, down: true }];
    for i in 0..4 {
        e.push(Event::Note { at: 0.1 + 0.5 * f64::from(i), key: 60, layer: 11, held: 0.1 });
    }
    e.push(Event::Pedal { at: 2.6, down: false });
    for i in 0..5 {
        e.push(Event::Note { at: 3.5 + 0.25 * f64::from(i), key: 72, layer: 11, held: 0.2 });
    }
    for i in 0..18 {
        e.push(Event::Note { at: 6.5 + 0.08 * f64::from(i), key: if i % 2 == 0 { 72 } else { 74 }, layer: 7, held: 0.075 });
    }
    let p = vec![
        ("ped C4 #1", 0.15, 0.6), ("ped C4 #2", 0.65, 1.1), ("ped C4 #3", 1.15, 1.6), ("ped C4 #4", 1.65, 2.6),
        ("C5 #1", 3.55, 3.75), ("C5 #3", 4.05, 4.25), ("C5 #5", 4.55, 5.5), ("trill", 6.55, 8.0),
    ];
    (e, p)
}

/// The key-up score (`SCORE=release`, LIVE.md problem 11): fast laptop-key
/// taps with no pedal, the same with the pedal, staccato then legato chords,
/// a detached bass line, and synthetic four- and five-note held chords.
fn release_score() -> (Vec<Event>, Vec<(&'static str, f64, f64)>) {
    let mut e = Vec::new();
    let n = |e: &mut Vec<Event>, at: f64, key: u8, layer: u8, held: f64| {
        e.push(Event::Note { at, key, layer, held })
    };
    let tune = [72u8, 74, 76, 79, 77, 76, 74, 72, 71, 72, 74, 67, 69, 71, 72, 79];
    // A: taps, 0.15 s apart, each held 0.08 s.
    for (i, k) in tune.iter().enumerate() {
        n(&mut e, 0.2 + 0.15 * i as f64, *k, 7, 0.08);
    }
    // B: the same with the pedal down throughout.
    e.push(Event::Pedal { at: 3.45, down: true });
    for (i, k) in tune.iter().enumerate() {
        n(&mut e, 3.5 + 0.15 * i as f64, *k, 7, 0.08);
    }
    e.push(Event::Pedal { at: 6.2, down: false });
    // C: staccato chords, 0.12 s.
    for i in 0..3 {
        for k in [48u8, 55, 60, 64, 67] {
            n(&mut e, 8.0 + 0.8 * f64::from(i), k + 2 * i as u8, 11, 0.12);
        }
    }
    // D: legato chords, each held to the next.
    for (i, c) in [[48u8, 55, 60, 64], [45, 52, 57, 60], [41, 48, 53, 57], [43, 50, 55, 59]].iter().enumerate() {
        for k in c {
            n(&mut e, 11.0 + 0.9 * i as f64, *k, 11, 0.88);
        }
    }
    // E: a detached bass line, 0.25 s notes every 0.5 s.
    for (i, k) in [33u8, 40, 45, 36, 31, 38, 28, 33].iter().enumerate() {
        n(&mut e, 15.5 + 0.5 * i as f64, *k, 11, 0.25);
    }
    // F: two chords, held 5 s, let go 0.4 s before the next.
    for (i, c) in [[40u8, 45, 48, 52, 0], [41, 48, 53, 57, 60]].iter().enumerate() {
        for k in c.iter().filter(|k| **k > 0) {
            n(&mut e, 20.5 + 5.4 * i as f64, *k, 9, 5.0);
        }
    }
    let p = vec![
        ("taps", 0.2, 3.3),
        ("taps pedal", 3.5, 6.6),
        ("staccato", 8.0, 10.6),
        ("legato", 11.0, 15.0),
        ("bass", 15.5, 20.0),
        ("held chords", 20.5, 33.0),
    ];
    (e, p)
}

/// The piece: passages named by their start (seconds).
pub fn score() -> (Vec<Event>, Vec<(&'static str, f64, f64)>) {
    if std::env::var("SCORE").is_ok_and(|s| s == "restrike") {
        return restrike_score();
    }
    if std::env::var("SCORE").is_ok_and(|s| s == "release") {
        return release_score();
    }
    if std::env::var("SCORE").is_ok_and(|s| s == "taps") {
        // Isolated laptop-key taps (layer 11, about velocity 0.69, held
        // 0.1 s), C3 C4 C5, 3 s apart (LIVE.md problem 12).
        let mut e: Vec<Event> = [48u8, 60, 72]
            .iter()
            .enumerate()
            .map(|(i, k)| Event::Note { at: 0.5 + 3.0 * i as f64, key: *k, layer: 11, held: 0.1 })
            .collect();
        // and a loud bass note (C2, layer 15), its key up at the same 0.1 s.
        e.push(Event::Note { at: 9.5, key: 36, layer: 15, held: 0.1 });
        return (e, vec![("taps", 0.5, 12.5)]);
    }
    if std::env::var("SCORE").is_ok_and(|s| s == "run") {
        // A fast run: 16 taps at 8 per second up and down C4-C5 (layer 11,
        // held 0.1 s). RUNPART=early leaves out the last note, =last plays
        // only it, so the earlier notes can be measured under the newest.
        let keys = [60u8, 62, 64, 65, 67, 69, 71, 72, 71, 69, 67, 65, 64, 62, 60, 64];
        let part = std::env::var("RUNPART").unwrap_or_default();
        let mut e = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let last = i == keys.len() - 1;
            if (part == "early" && last) || (part == "last" && !last) {
                continue;
            }
            e.push(Event::Note { at: 0.5 + 0.125 * i as f64, key: *k, layer: 11, held: 0.1 });
        }
        return (e, vec![("run", 0.5, 3.0)]);
    }
    if let Ok(path) = std::env::var("SCORE_FILE") {
        // A score from a file: lines `<at s> <key> <layer> <held s>`.
        let text = std::fs::read_to_string(path).unwrap();
        let e = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
                Event::Note { at: v[0], key: v[1] as u8, layer: v[2] as u8, held: v[3] }
            })
            .collect();
        return (e, vec![("file", 0.0, 1.0)]);
    }
    if std::env::var("SCORE").is_ok_and(|s| s == "c2") {
        // Synthetic C2 pedal line from the low-register study.
        let beats = (0..4).flat_map(|bar| {
            [(0., 1.), (1.25, 0.56), (2.25, 1.44)]
                .map(|(b, d)| (bar as f64 * 4.0 + b, d))
        }).collect::<Vec<_>>();
        let mut e = Vec::new();
        for pass in 0..2 {
            for &(b, d) in &beats {
                let at = (16.0 * f64::from(pass) + b) / 1.5;
                e.push(Event::Note { at: 0.2 + at, key: 36, layer: 11, held: d / 1.5 });
            }
        }
        return (e, vec![("c2", 0.2, 22.0)]);
    }
    let mut e = Vec::new();
    let mut passages = Vec::new();
    let n = |e: &mut Vec<Event>, at: f64, key: u8, layer: u8, held: f64| {
        e.push(Event::Note { at, key, layer, held })
    };
    // A: pedalled ballad chords (mf), four chords, 2 s each, pedal changed.
    let t0 = 0.5;
    let chords: [&[u8]; 4] = [
        &[36, 48, 55, 60, 64, 67],
        &[33, 45, 52, 57, 60, 64],
        &[29, 41, 53, 57, 60, 65],
        &[31, 43, 50, 55, 59, 62, 67],
    ];
    for (i, c) in chords.iter().enumerate() {
        let at = t0 + 2.0 * i as f64;
        e.push(Event::Pedal { at: at + 0.05, down: true });
        for (j, k) in c.iter().enumerate() {
            n(&mut e, at + 0.012 * j as f64, *k, if j == 0 { 11 } else { 7 }, 0.4);
        }
        // a melody note over each chord
        n(&mut e, at + 1.0, c[c.len() - 1] + 5, 11, 0.6);
        e.push(Event::Pedal { at: at + 1.97, down: false });
    }
    passages.push(("pedal chords", t0, t0 + 8.6));
    // B: repeated notes, C5 then A3, the four layers, 0.25 s apart.
    let t0 = 9.5;
    for (i, layer) in [3u8, 7, 11, 15, 15, 11, 7, 3].iter().enumerate() {
        n(&mut e, t0 + 0.25 * i as f64, 72, *layer, 0.2);
        n(&mut e, t0 + 2.2 + 0.25 * i as f64, 57, *layer, 0.2);
    }
    passages.push(("repeated", t0, t0 + 4.6));
    // C: a bass line, legato, mf to f.
    let t0 = 15.0;
    for (i, k) in [33u8, 40, 45, 36, 31, 38, 28, 33].iter().enumerate() {
        n(&mut e, t0 + 0.5 * i as f64, *k, if i % 2 == 0 { 11 } else { 7 }, 0.52);
    }
    passages.push(("bass", t0, t0 + 4.8));
    // D: a fast run, C4 to C6 and back, 16ths at 0.09 s.
    let t0 = 20.5;
    let scale = [0u8, 2, 4, 5, 7, 9, 11];
    let mut keys: Vec<u8> = (0..15).map(|i| 60 + 12 * (i / 7) as u8 + scale[i % 7]).collect();
    let back: Vec<u8> = keys.iter().rev().skip(1).copied().collect();
    keys.extend(back);
    for (i, k) in keys.iter().enumerate() {
        n(&mut e, t0 + 0.09 * i as f64, *k, 7, 0.1);
    }
    passages.push(("run", t0, t0 + 0.09 * keys.len() as f64 + 0.6));
    // E: soft to loud, the same chord at each layer.
    let t0 = 24.5;
    for (i, layer) in [3u8, 7, 11, 15].iter().enumerate() {
        for k in [43u8, 59, 62, 67, 71] {
            n(&mut e, t0 + 1.4 * i as f64, k, *layer, 1.1);
        }
    }
    passages.push(("dynamics", t0, t0 + 5.8));
    // F: a soft treble line under the pedal.
    let t0 = 31.0;
    e.push(Event::Pedal { at: t0 - 0.05, down: true });
    for (i, k) in [84u8, 88, 91, 96, 91, 88, 86, 83].iter().enumerate() {
        n(&mut e, t0 + 0.35 * i as f64, *k, 3, 0.3);
    }
    e.push(Event::Pedal { at: t0 + 3.6, down: false });
    passages.push(("soft treble", t0, t0 + 4.4));
    // G: a loud held chord, let go, the tail.
    let t0 = 36.0;
    for k in [24u8, 36, 43, 52, 60, 64, 67, 72] {
        n(&mut e, t0, k, 15, 3.0);
    }
    passages.push(("loud chord", t0, t0 + 4.5));
    (e, passages)
}
pub const LENGTH: f64 = 41.0;

fn midi_velocity(layer: u8) -> u8 {
    ((f64::from(layer) / 16.0) * 127.0).round() as u8
}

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
        host.pump(now).unwrap();
    }
}

fn app(out: &Path, definition: Option<String>) {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let total: f64 = std::env::var("LENGTH").ok().and_then(|v| v.parse().ok()).unwrap_or(LENGTH);
    let mut host = Host::interactive(port, RATE, Some(total + 2.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    let json = definition.unwrap_or_else(|| note_instrument::suite("note-piano").unwrap().to_owned());
    let id = serde_json::from_str::<serde_json::Value>(&json).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    host.put_instrument(&id, &json).unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom(id)).unwrap();
    // No controls are sent: the definition's rest values, as a new user gets it.
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    let mut midi = MidiPlayer::default();
    // (time, bytes)
    let (events, _) = score();
    let mut timeline: Vec<(f64, [u8; 3])> = Vec::new();
    for ev in events {
        match ev {
            Event::Note { at, key, layer, held } => {
                timeline.push((at, [0x90, key, midi_velocity(layer)]));
                timeline.push((at + held, [0x80, key, 0]));
            }
            Event::Pedal { at, down } => timeline.push((at, [0xB0, 64, if down { 127 } else { 0 }])),
        }
    }
    timeline.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let (mut most_leases, mut most_releasing, mut ons) = (0u64, 0u64, 0usize);
    for (at, bytes) in timeline {
        until(&mut host, &mut renderer, start + at);
        midi.packet(&mut host, &bytes).unwrap();
        ons += usize::from(bytes[0] == 0x90);
        let c = host.cleanup();
        most_leases = most_leases.max(c["leases"].as_u64().unwrap_or(0));
        most_releasing = most_releasing.max(c["releasingVoices"].as_u64().unwrap_or(0));
    }
    let c = host.cleanup();
    eprintln!(
        "voices: {ons} note-ons, refused {}, release tails stopped early {}, most leases {most_leases}, most releasing {most_releasing}",
        c["refusedVoiceStarts"], c["stoppedReleaseTails"]
    );
    let length: f64 = std::env::var("LENGTH").ok().and_then(|v| v.parse().ok()).unwrap_or(LENGTH);
    until(&mut host, &mut renderer, start + length);
    let f = host.capture.frames();
    let a = (start * f64::from(RATE)) as usize;
    let end = (a + (length * f64::from(RATE)) as usize).min(f.len());
    write_wav(out, &f[a..end]);
    let _ = host.stop("piano_live");
}

/// Salamander's recorded keys: A, C, D#, F# from A0 (21) to C8 (108).
fn recorded(key: u8) -> u8 {
    let mut best = 21u8;
    for k in (21..=108u8).step_by(3) {
        if (i32::from(k) - i32::from(key)).abs() < (i32::from(best) - i32::from(key)).abs() {
            best = k;
        }
    }
    best
}
fn name(key: u8) -> String {
    let names = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
    format!("{}{}", names[(key % 12) as usize], i32::from(key) / 12 - 1)
}

fn reference(assets: &Path, out: &Path) {
    use note_audio_assets::decode_flac;
    let n = (LENGTH * f64::from(RATE)) as usize;
    let mut mix = vec![[0.0f32; 2]; n];
    let (events, _) = score();
    // pedal intervals
    let mut pedal: Vec<(f64, f64)> = Vec::new();
    let mut down = None;
    for ev in &events {
        if let Event::Pedal { at, down: d } = *ev {
            if d {
                down = Some(at);
            } else if let Some(s) = down.take() {
                pedal.push((s, at));
            }
        }
    }
    let mut cache = std::collections::HashMap::new();
    for ev in &events {
        let Event::Note { at, key, layer, held } = *ev else { continue };
        let rk = recorded(key);
        let file = format!("{}v{}.flac", name(rk), layer);
        let pcm = cache.entry(file.clone()).or_insert_with(|| {
            let bytes = std::fs::read(assets.join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
            decode_flac(&bytes, f64::from(RATE)).unwrap()
        });
        let l = pcm.channel(0).unwrap();
        let r = pcm.channel(1).unwrap_or(l);
        let onset = (pcm.onset() * f64::from(RATE)) as usize;
        // key up: when the key comes up, or the pedal after it, whichever later
        let mut up = at + held;
        for (s, e) in &pedal {
            if up >= *s && up < *e {
                up = *e;
            }
        }
        let ratio = 2f64.powf((f64::from(key) - f64::from(rk)) / 12.0);
        let damper_t60 = 0.05 + 0.35 * (1.0 - (f64::from(key) - 21.0) / 87.0).powi(2);
        let start = (at * f64::from(RATE)) as usize;
        // begin a few ms before the onset, as the engine's strike does
        let pre = onset.saturating_sub(48);
        for i in 0..(n - start) {
            let t = i as f64 / f64::from(RATE);
            let pos = pre as f64 + i as f64 * ratio;
            let j = pos as usize;
            if j + 1 >= l.len() {
                break;
            }
            let fr = (pos - j as f64) as f32;
            let mut g = 1.0f64;
            let since = at + t - up;
            if key <= 88 && since > 0.0 {
                g = 10f64.powf(-3.0 * since / damper_t60);
                if g < 1e-5 {
                    break;
                }
            }
            let g = g as f32;
            mix[start + i][0] += g * (l[j] + fr * (l[j + 1] - l[j]));
            mix[start + i][1] += g * (r[j] + fr * (r[j + 1] - r[j]));
        }
    }
    write_wav(out, &mix);
}

// ---------------------------------------------------------------- analysis

fn read_wav(path: &Path) -> Vec<[f32; 2]> {
    let b = std::fs::read(path).unwrap();
    let mut i = 12;
    while &b[i..i + 4] != b"data" {
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        i += 8 + len;
    }
    b[i + 8..]
        .chunks_exact(8)
        .map(|c| {
            [
                f32::from_le_bytes(c[0..4].try_into().unwrap()),
                f32::from_le_bytes(c[4..8].try_into().unwrap()),
            ]
        })
        .collect()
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
        let a = -2.0 * std::f64::consts::PI / len as f64;
        for s in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((a * k as f64).cos(), (a * k as f64).sin());
                let (ur, ui) = (re[s + k], im[s + k]);
                let (xr, xi) = (re[s + k + len / 2], im[s + k + len / 2]);
                let (vr, vi) = (xr * wr - xi * wi, xr * wi + xi * wr);
                re[s + k] = ur + vr;
                im[s + k] = ui + vi;
                re[s + k + len / 2] = ur - vr;
                im[s + k + len / 2] = ui - vi;
            }
        }
        len <<= 1;
    }
}

const N: usize = 4096;
/// Power spectrum (mono) of the window starting at frame `a`, `len` frames
/// (zero padded / truncated to N), Hann.
fn power(x: &[f64], a: usize, len: usize) -> Vec<f64> {
    let len = len.min(N);
    let mut re = vec![0.0; N];
    let mut im = vec![0.0; N];
    for i in 0..len {
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (i as f64 + 0.5) / len as f64).cos();
        re[i] = x.get(a + i).copied().unwrap_or(0.0) * w;
    }
    fft(&mut re, &mut im);
    (0..N / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}
fn hz(k: usize) -> f64 {
    k as f64 * f64::from(RATE) / N as f64
}
/// Energy in [lo, hi) Hz.
fn band(p: &[f64], lo: f64, hi: f64) -> f64 {
    p.iter()
        .enumerate()
        .filter(|(k, _)| hz(*k) >= lo && hz(*k) < hi)
        .map(|(_, v)| v)
        .sum::<f64>()
        + 1e-20
}
fn db(x: f64) -> f64 {
    10.0 * x.max(1e-30).log10()
}
fn centroid(p: &[f64]) -> f64 {
    let (mut a, mut b) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        if hz(k) > 20.0 {
            a += hz(k) * v;
            b += v;
        }
    }
    a / b.max(1e-30)
}
const OCTAVES: [f64; 10] = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// Average power spectrum over [a, b) seconds, hops of 4096.
fn ltas(x: &[f64], a: f64, b: f64) -> Vec<f64> {
    let (a, b) = ((a * f64::from(RATE)) as usize, (b * f64::from(RATE)) as usize);
    let mut acc = vec![0.0; N / 2];
    let mut n = 0;
    let mut i = a;
    while i + N <= b.min(x.len()) {
        for (s, v) in acc.iter_mut().zip(power(x, i, N)) {
            *s += v;
        }
        n += 1;
        i += N / 2;
    }
    acc.iter().map(|v| v / n.max(1) as f64).collect()
}

/// Third-octave band envelope (dB) at 10 ms hops over [a, b) s, band centre fc.
fn envelope(x: &[f64], a: f64, b: f64, fc: f64) -> Vec<f64> {
    let hop = (RATE / 100) as usize;
    let (lo, hi) = (fc / 2f64.powf(1.0 / 6.0), fc * 2f64.powf(1.0 / 6.0));
    let mut out = Vec::new();
    let mut i = (a * f64::from(RATE)) as usize;
    while i < (b * f64::from(RATE)) as usize {
        out.push(db(band(&power(x, i, 2048), lo, hi)));
        i += hop;
    }
    out
}
/// Residual (dB RMS) of `y` about its straight-line fit, and the slope (dB/s at 10 ms hops).
fn detrend(y: &[f64]) -> (f64, f64) {
    let n = y.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = y.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, v) in y.iter().enumerate() {
        sxy += (i as f64 - mx) * (v - my);
        sxx += (i as f64 - mx).powi(2);
    }
    let s = sxy / sxx;
    let r = (y
        .iter()
        .enumerate()
        .map(|(i, v)| (v - (my + s * (i as f64 - mx))).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    (r, s * 100.0)
}
fn correlation(f: &[[f32; 2]], a: f64, b: f64) -> f64 {
    let (a, b) = ((a * f64::from(RATE)) as usize, ((b * f64::from(RATE)) as usize).min(f.len()));
    let (mut lr, mut ll, mut rr) = (0.0, 0.0, 0.0);
    for s in &f[a..b] {
        let (l, r) = (f64::from(s[0]), f64::from(s[1]));
        lr += l * r;
        ll += l * l;
        rr += r * r;
    }
    lr / (ll * rr).sqrt().max(1e-30)
}

struct Take {
    frames: Vec<[f32; 2]>,
    mono: Vec<f64>,
    left: Vec<f64>,
    right: Vec<f64>,
}
fn take(path: &Path) -> Take {
    let frames = read_wav(path);
    let mono = frames.iter().map(|s| 0.5 * f64::from(s[0] + s[1])).collect();
    let left = frames.iter().map(|s| f64::from(s[0])).collect();
    let right = frames.iter().map(|s| f64::from(s[1])).collect();
    Take { frames, mono, left, right }
}
/// The two channels' average power spectrum of one window.
fn power2(t: &Take, a: usize, len: usize) -> Vec<f64> {
    let l = power(&t.left, a, len);
    let r = power(&t.right, a, len);
    l.iter().zip(&r).map(|(x, y)| 0.5 * (x + y)).collect()
}
/// The two channels' average power spectrum (no mono-sum cancellation
/// between spaced microphones).
fn ltas2(t: &Take, a: f64, b: f64) -> Vec<f64> {
    let l = ltas(&t.left, a, b);
    let r = ltas(&t.right, a, b);
    l.iter().zip(&r).map(|(x, y)| 0.5 * (x + y)).collect()
}

fn compare(paths: &[String]) {
    let takes: Vec<Take> = paths.iter().map(|p| take(Path::new(p))).collect();
    let (events, passages) = score();
    let names: Vec<String> = paths
        .iter()
        .map(|p| Path::new(p).file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    println!("columns: {}", names.join(" | "));
    println!("\n## Passage level (dB RMS), centroid (Hz), L/R correlation");
    for (name, a, b) in &passages {
        let mut row = format!("{name:14}");
        for t in &takes {
            let p = ltas2(t, *a, *b);
            let total: f64 = p.iter().sum();
            row += &format!(
                " | {:6.1} dB {:5.0} Hz c{:.2}",
                db(total / (N as f64 * N as f64 / 4.0)),
                centroid(&p),
                correlation(&t.frames, *a, *b)
            );
        }
        println!("{row}");
    }
    println!("\n## Octave balance per passage (dB re the passage total), 63 Hz .. 8 kHz");
    for (name, a, b) in &passages {
        for (t, n) in takes.iter().zip(&names) {
            let p = ltas2(t, *a, *b);
            let total: f64 = p.iter().sum();
            let row: Vec<String> = OCTAVES[1..9]
                .iter()
                .map(|fc| format!("{:6.1}", db(band(&p, fc / 2f64.sqrt(), fc * 2f64.sqrt()) / total)))
                .collect();
            println!("{name:14} {n:12} {}", row.join(""));
        }
    }
    // Strikes: per note in the repeated and dynamics passages.
    println!("\n## Strikes: first 60 ms: level dB, centroid Hz, >2k share dB, rise ms (10-90%), early>2k vs 20-120ms dB");
    let strikes: Vec<(f64, u8, u8)> = events
        .iter()
        .filter_map(|e| match *e {
            Event::Note { at, key, layer, .. } if (9.4..14.5).contains(&at) => Some((at, key, layer)),
            _ => None,
        })
        .collect();
    for (at, key, layer) in &strikes {
        let mut row = format!("{} v{:2} {:5.2}s", name(*key), layer, at);
        for t in &takes {
            // find onset: first 1 ms frame within 20 dB of the strike's peak
            let a = (at * f64::from(RATE)) as usize;
            let w: Vec<f64> = (0..120)
                .map(|i| {
                    let s = a + i * 48;
                    (s..s + 48).map(|j| t.mono[j] * t.mono[j]).sum::<f64>()
                })
                .collect();
            // the onset: the 1 ms frame of the largest rise over the 4 before it
            // (the previous note's tail does not count), in the first 80 ms
            let pre = |i: usize| {
                let b = if i >= 4 { (i - 4..i).map(|j| w[j]).sum::<f64>() / 4.0 } else {
                    let s = a.saturating_sub(4 * 48);
                    (s..a).map(|j| t.mono[j] * t.mono[j]).sum::<f64>() / 4.0
                };
                b + 1e-12
            };
            let on = (0..80)
                .max_by(|x, y| (w[*x] / pre(*x)).partial_cmp(&(w[*y] / pre(*y))).unwrap())
                .unwrap();
            let on = (on.saturating_sub(3)..=on).find(|i| w[*i] > 2.0 * pre(*i)).unwrap_or(on);
            let pk = w[on..(on + 60).min(120)].iter().cloned().fold(0.0, f64::max);
            let floor = pre(on);
            let i10 = on + w[on..].iter().position(|v| *v - floor > (pk - floor) * 0.1).unwrap_or(0);
            let i90 = on + w[on..].iter().position(|v| *v - floor > (pk - floor) * 0.81).unwrap_or(0);
            row += &format!(" lag{on:3}");
            let s = a + on * 48;
            let p = power2(t, s, (0.06 * f64::from(RATE)) as usize);
            let e = power2(t, s, 960);
            let l = power2(t, s + 960, 4800);
            let tot: f64 = p.iter().sum();
            row += &format!(
                " | {:6.1} {:5.0} {:6.1} {:3}ms {:6.1}",
                db(tot / (N as f64 * 700.0)),
                centroid(&p),
                db(band(&p, 2000.0, 20000.0) / tot),
                i90 - i10,
                db(band(&e, 2000.0, 20000.0) / 960.0) - db(band(&l, 2000.0, 20000.0) / 4800.0)
            );
        }
        println!("{row}");
    }
    // Sustain liveliness: third-octave envelope residuals in held sounds.
    println!("\n## Sustain fluctuation (dB RMS about the trend) and decay (dB/s) per third-octave band");
    let holds = [("pedal chord 1", 1.0, 2.3), ("pedal chord 4", 7.0, 8.3), ("dynamics f", 28.9, 29.9), ("loud chord", 36.4, 38.9)];
    let bands = [130.0, 200.0, 315.0, 500.0, 800.0, 1250.0, 2000.0, 3150.0, 5000.0];
    for (hn, a, b) in holds {
        for (t, n) in takes.iter().zip(&names) {
            let row: Vec<String> = bands
                .iter()
                .map(|fc| {
                    let (r, s) = detrend(&envelope(&t.mono, a, b, *fc));
                    format!("{r:4.1}/{s:5.0}")
                })
                .collect();
            println!("{hn:14} {n:12} {}", row.join(" "));
        }
    }
    println!("  bands: {:?}", bands);
    // The tail after the loud chord's key up.
    println!("\n## After the loud chord's key up (39.0 s): level re the held chord, dB, by octave");
    for (t, n) in takes.iter().zip(&names) {
        let held = ltas(&t.mono, 38.0, 39.0);
        let after = ltas(&t.mono, 39.3, 40.3);
        let row: Vec<String> = OCTAVES[1..9]
            .iter()
            .map(|fc| {
                let (lo, hi) = (fc / 2f64.sqrt(), fc * 2f64.sqrt());
                format!("{:6.1}", db(band(&after, lo, hi)) - db(band(&held, lo, hi)))
            })
            .collect();
        println!("{n:12} {}", row.join(""));
    }
}

/// One note through the app path: `key` at `layer`, held `held` s, 3 s rendered.
fn note(out: &Path, definition: Option<String>, key: u8, layer: u8, held: f64) {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(12.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    let json = definition.unwrap_or_else(|| note_instrument::suite("note-piano").unwrap().to_owned());
    let id = serde_json::from_str::<serde_json::Value>(&json).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    host.put_instrument(&id, &json).unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom(id)).unwrap();
    let settle: f64 = std::env::var("SETTLE").ok().and_then(|s| s.parse().ok()).unwrap_or(0.6);
    until(&mut host, &mut renderer, settle);
    let start = host.now();
    let mut midi = MidiPlayer::default();
    midi.packet(&mut host, &[0x90, key, midi_velocity(layer)]).unwrap();
    until(&mut host, &mut renderer, start + held);
    midi.packet(&mut host, &[0x80, key, 0]).unwrap();
    let dur: f64 = std::env::var("DUR").ok().and_then(|s| s.parse().ok()).unwrap_or(3.0);
    until(&mut host, &mut renderer, start + dur);
    let f = host.capture.frames();
    let a = (start * f64::from(RATE)) as usize;
    write_wav(out, &f[a..(a + (dur * f64::from(RATE)) as usize).min(f.len())]);
    let _ = host.stop("piano_live");
}

/// Per partial onset of a single note (mono): from the broadband onset (first
/// sample within 40 dB of the peak), each partial's magnitude (complex
/// demodulation, 2.5 ms Hann) reaching 50 % and 90 % of its first-80 ms
/// maximum, and its level at 5 ms, 20 ms re that maximum.
fn partials(path: &Path, f0: f64) {
    let t = take(path);
    let x = &t.mono;
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let on = x.iter().position(|v| v.abs() > peak * 0.01).unwrap();
    // locate partials on 50-300 ms
    let p = power(x, on + 2400, N);
    let rate = f64::from(RATE);
    println!("{}: onset {:.1} ms", path.display(), on as f64 / rate * 1e3);
    let win = (0.0025 * rate) as usize;
    for n in 1..=14 {
        let guess = n as f64 * f0 * (1.0 + 0.0004 * (n * n) as f64).sqrt();
        if guess > 9000.0 {
            break;
        }
        let (lo, hi) = (((guess * 0.97) / rate * N as f64) as usize, ((guess * 1.03) / rate * N as f64) as usize);
        let k = (lo..=hi).max_by(|a, b| p[*a].partial_cmp(&p[*b]).unwrap()).unwrap();
        let f = hz(k);
        let mag: Vec<f64> = (0..80)
            .map(|ms| {
                let c = on + ms * 48;
                let (mut re, mut im) = (0.0, 0.0);
                for j in 0..win {
                    let s = (c + j).saturating_sub(win / 2);
                    let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (j as f64 + 0.5) / win as f64).cos();
                    let ph = 2.0 * std::f64::consts::PI * f * s as f64 / rate;
                    re += x[s] * w * ph.cos();
                    im -= x[s] * w * ph.sin();
                }
                (re * re + im * im).sqrt()
            })
            .collect();
        let mx = mag.iter().cloned().fold(0.0, f64::max);
        let t50 = mag.iter().position(|v| *v >= 0.5 * mx).unwrap();
        let t90 = mag.iter().position(|v| *v >= 0.9 * mx).unwrap();
        let tmax = mag.iter().position(|v| *v >= mx).unwrap();
        println!(
            "  n{n:02} {f:7.0} Hz  50% {t50:2} ms  90% {t90:2} ms  max {tmax:2} ms  @5ms {:6.1} dB  @20ms {:6.1} dB  level {:6.1}",
            db((mag[5] / mx).powi(2)),
            db((mag[20] / mx).powi(2)),
            db(mx * mx)
        );
    }
}

/// Per partial decay of a single note (mono): magnitude by complex
/// demodulation (40 ms Hann) every 10 ms; the straight-line slope (dB/s) over
/// 0.05-0.4 s (prompt) and 0.6-2.0 s (after), and the level at 50 ms.
fn decays(path: &Path, f0: f64, partials: usize) -> Vec<(f64, f64, f64)> {
    let t = take(path);
    let x = &t.mono;
    let rate = f64::from(RATE);
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let on = x.iter().position(|v| v.abs() > peak * 0.01).unwrap();
    let p = power(x, on + 4800, N);
    let win = (0.04 * rate) as usize;
    let mut out = Vec::new();
    for n in 1..=partials {
        let guess = n as f64 * f0 * (1.0 + 0.0004 * (n * n) as f64).sqrt();
        let (lo, hi) = (((guess * 0.97) / rate * N as f64) as usize, ((guess * 1.03) / rate * N as f64) as usize);
        let k = (lo..=hi.min(N / 2 - 1)).max_by(|a, b| p[*a].partial_cmp(&p[*b]).unwrap()).unwrap();
        // refine: parabolic on log power
        let (a, b, c) = (db(p[k - 1]), db(p[k]), db(p[k + 1]));
        let f = hz(k) + 0.5 * (a - c) / (a - 2.0 * b + c) * rate / N as f64;
        let mag = |s: f64| {
            let c = on + (s * rate) as usize;
            let (mut re, mut im) = (0.0, 0.0);
            for j in 0..win {
                let i = (c + j).saturating_sub(win / 2);
                if i >= x.len() {
                    break;
                }
                let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (j as f64 + 0.5) / win as f64).cos();
                let ph = 2.0 * std::f64::consts::PI * f * i as f64 / rate;
                re += x[i] * w * ph.cos();
                im -= x[i] * w * ph.sin();
            }
            db(re * re + im * im)
        };
        let slope = |a: f64, b: f64| {
            let y: Vec<f64> = (0..((b - a) * 100.0) as usize).map(|i| mag(a + i as f64 * 0.01)).collect();
            detrend(&y).1
        };
        out.push((slope(0.05, 0.4), slope(0.6, 2.0), mag(0.05)));
    }
    out
}

/// Timing: 20 staccato C6s sent 0.3 s apart through the MIDI path; prints
/// each onset's lag after its send (ms).
fn timing() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(9.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    let mut midi = MidiPlayer::default();
    let mut sent = Vec::new();
    for i in 0..20 {
        let at = start + 0.3 * f64::from(i) + 0.0037 * f64::from(i % 7);
        until(&mut host, &mut renderer, at);
        sent.push(host.now());
        midi.packet(&mut host, &[0x90, 84, 100]).unwrap();
        until(&mut host, &mut renderer, at + 0.04);
        midi.packet(&mut host, &[0x80, 84, 0]).unwrap();
    }
    until(&mut host, &mut renderer, start + 6.5);
    let f = host.capture.frames();
    let lags: Vec<String> = sent
        .iter()
        .map(|s| {
            let a = (s * f64::from(RATE)) as usize;
            let quiet = (a.saturating_sub(480)..a).map(|j| f[j][0].abs().max(f[j][1].abs())).fold(0.0f32, f32::max);
            let on = (a..a + 9600).find(|j| f[*j][0].abs().max(f[*j][1].abs()) > (quiet * 4.0).max(1e-3)).unwrap_or(a);
            format!("{:.1}", (on - a) as f64 / 48.0)
        })
        .collect();
    println!("BLOCK {BLOCK}; lag ms: {}", lags.join(" "));
    let _ = host.stop("piano_live");
}

/// Complex demodulation of `x` at `f` Hz: magnitude (dB) of a `win`-sample
/// Hann window centred at sample `c`.
fn demod(x: &[f64], f: f64, c: usize, win: usize) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    let mut wsum = 0.0;
    for j in 0..win {
        let i = (c + j).saturating_sub(win / 2);
        if i >= x.len() {
            break;
        }
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (j as f64 + 0.5) / win as f64).cos();
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / 48000.0;
        re += x[i] * w * ph.cos();
        im -= x[i] * w * ph.sin();
        wsum += w;
    }
    db((re * re + im * im) / (wsum * wsum).max(1e-30) * 4.0)
}
/// A partial's frequency: the strongest demodulated magnitude within 3 %
/// of `guess` over 0.05-0.75 s after `on`, in 0.25 Hz steps (refined).
fn locate(x: &[f64], on: usize, guess: f64) -> f64 {
    let seg = &x[on + 2400..(on + 36000).min(x.len())];
    let score = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in seg.iter().enumerate().step_by(2) {
            let ph = 2.0 * std::f64::consts::PI * f * i as f64 / 48000.0;
            re += v * ph.cos();
            im -= v * ph.sin();
        }
        re * re + im * im
    };
    let (mut best, mut bs) = (guess, 0.0);
    let mut f = guess * 0.97;
    while f <= guess * 1.03 {
        let s = score(f);
        if s > bs {
            bs = s;
            best = f;
        }
        f += (guess * 0.002).max(0.25);
    }
    let mut step = (guess * 0.001).max(0.12);
    while step > 0.02 {
        for c in [best - step, best + step] {
            let s = score(c);
            if s > bs {
                bs = s;
                best = c;
            }
        }
        step *= 0.5;
    }
    best
}
/// Two-stage decay of each partial (stereo power, both channels): from the
/// onset, 40 ms demodulation every 10 ms; the prompt slope (dB/s) over
/// 0.03-0.25 s, the aftersound slope over 0.8-`end` s, and the knee: the
/// aftersound line extrapolated to 0.03 s, re the level there (dB, 0 = one
/// stage). `inharm` is B (f_n = n f0 sqrt(1 + B n^2)).
fn twostage(path: &Path, f0: f64, inharm: f64, end: f64, partials: usize) -> Vec<(f64, f64, f64, f64, f64)> {
    let t = take(Path::new(path));
    let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap();
    let mut out = Vec::new();
    for n in 1..=partials {
        let g = n as f64 * f0 * (1.0 + inharm * (n * n) as f64).sqrt();
        if g > 7000.0 {
            break;
        }
        let f = locate(&t.mono, on, g);
        let env = |s: f64| {
            let c = on + (s * 48000.0) as usize;
            let l = demod(&t.left, f, c, 1920);
            let r = demod(&t.right, f, c, 1920);
            10.0 * (0.5 * (10f64.powf(l / 10.0) + 10f64.powf(r / 10.0))).log10()
        };
        // The noise floor: the partial's band at the file's end, if the
        // file is long (a recording); the aftersound window stops 10 dB
        // over it.
        let len = t.mono.len() as f64 / 48000.0 - on as f64 / 48000.0;
        let floor = if len > 10.0 { env(len - 0.6) } else { -300.0 };
        let mut stop = end;
        let mut s = 0.8;
        let l00 = env(0.03);
        while s < end {
            // over the noise floor, and within 55 dB of the start (a
            // render's modes are dropped at the voice's floor, -110 dB
            // inside the voice)
            if env(s) < (floor + 10.0).max(l00 - 55.0) {
                stop = s;
                break;
            }
            s += 0.1;
        }
        let line = |a: f64, b: f64| {
            let y: Vec<f64> = (0..((b - a) * 100.0) as usize).map(|i| env(a + i as f64 * 0.01)).collect();
            let (_, s) = detrend(&y);
            let mean = y.iter().sum::<f64>() / y.len() as f64;
            (s, mean, (a + b) / 2.0)
        };
        let (sp, _, _) = line(0.03, 0.25);
        let l0 = env(0.03);
        let (sa, knee) = if stop - 0.8 >= 0.5 {
            let (sa, ma, ta) = line(0.8, stop);
            (sa, ma + sa * (0.03 - ta) - l0)
        } else {
            (f64::NAN, f64::NAN)
        };
        out.push((f, sp, sa, knee.min(0.0), l0));
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("penv") {
        // penv <f> <wav>: one frequency's envelope (stereo power, 40 ms) every 0.1 s from the onset
        let f: f64 = args[2].parse().unwrap();
        let t = take(Path::new(&args[3]));
        let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap();
        let row: Vec<String> = (0..50).map(|i| {
            let c = on + 1440 + i * 4800;
            let l = demod(&t.left, f, c, 1920);
            let r = demod(&t.right, f, c, 1920);
            format!("{:.0}", 10.0 * (0.5 * (10f64.powf(l / 10.0) + 10f64.powf(r / 10.0))).log10())
        }).collect();
        println!("{}", row.join(" "));
        return;
    }
    if args.get(1).map(String::as_str) == Some("attack2") {
        // attack2 <f0> <B> <wav>...: `attack` aligned on the strike, not on
        // the first sound. A soft note's recording opens with the action's
        // low thump up to 17 ms before the strings (C6 layer 3: -48 dB under
        // 500 Hz, nothing above 2 kHz, then the strings 26 dB louder), so
        // "the first 20 ms after the onset" there measured the thump. The
        // strike: the first 1 ms frame within 20 dB of the loudest 1 ms
        // frame of the first 0.4 s (both channels' power). Prints the strike
        // re the first sound (ms), then as `attack`, and the low band's
        // level (dB re full scale, per sample).
        let f0: f64 = args[2].parse().unwrap();
        let bb: f64 = args[3].parse().unwrap();
        for p in &args[4..] {
            let t = take(Path::new(p));
            let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let first = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap();
            let frames: Vec<f64> = (0..400)
                .map(|i| {
                    let a = first.saturating_sub(960) + i * 48;
                    (a..a + 48)
                        .map(|j| {
                            let l = t.left.get(j).copied().unwrap_or(0.0);
                            let r = t.right.get(j).copied().unwrap_or(0.0);
                            l * l + r * r
                        })
                        .sum::<f64>()
                })
                .collect();
            let top = frames.iter().cloned().fold(0.0, f64::max);
            let i = frames.iter().position(|&e| e > top * 0.01).unwrap();
            let on = first.saturating_sub(960) + i * 48;
            let part = |k: usize| {
                let f = hz(k);
                (1..400).any(|n| {
                    let g = n as f64 * f0 * (1.0 + bb * (n * n) as f64).sqrt();
                    (f - g).abs() < 60.0
                })
            };
            let split = |s: &[f64]| {
                let (mut h, mut o, mut low) = (1e-30, 1e-30, 1e-30);
                for (k, v) in s.iter().enumerate() {
                    if hz(k) < 2000.0 { low += v; } else if part(k) { h += v; } else { o += v; }
                }
                (h, o, low)
            };
            let (h1, o1, l1) = split(&power2(&t, on, 960));
            let (h2, o2, l2) = split(&power2(&t, on + 960, 4800));
            let n1 = 960.0f64; let n2 = 4800.0f64;
            let ref_low = db((l1 / n1 + l2 / n2) / 2.0);
            println!("{:24} strike {:5.1} ms | first 20 ms: harmonic {:6.1} other {:6.1} | 20-120 ms: harmonic {:6.1} other {:6.1} | low {:6.1}",
                Path::new(p).file_name().unwrap().to_string_lossy(),
                (on as f64 - first as f64) / 48.0,
                db(h1 / n1) - ref_low, db(o1 / n1) - ref_low, db(h2 / n2) - ref_low, db(o2 / n2) - ref_low,
                ref_low - db((N as f64) * (N as f64) / 4.0) );
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("attack") {
        // attack <f0> <B> <wav>...: above 2 kHz, the harmonic (within 60 Hz
        // of a partial) and the rest, in the first 20 ms after the onset and
        // in 20-120 ms (stereo power, dB re the whole 0-120 ms below 2 kHz)
        let f0: f64 = args[2].parse().unwrap();
        let bb: f64 = args[3].parse().unwrap();
        for p in &args[4..] {
            let t = take(Path::new(p));
            let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap();
            let part = |k: usize| {
                let f = hz(k);
                (1..400).any(|n| {
                    let g = n as f64 * f0 * (1.0 + bb * (n * n) as f64).sqrt();
                    (f - g).abs() < 60.0
                })
            };
            let split = |s: &[f64]| {
                let (mut h, mut o, mut low) = (1e-30, 1e-30, 1e-30);
                for (k, v) in s.iter().enumerate() {
                    if hz(k) < 2000.0 { low += v; } else if part(k) { h += v; } else { o += v; }
                }
                (h, o, low)
            };
            let (h1, o1, l1) = split(&power2(&t, on, 960));
            let (h2, o2, l2) = split(&power2(&t, on + 960, 4800));
            // per sample energy
            let n1 = 960.0f64; let n2 = 4800.0f64;
            let ref_low = db((l1 / n1 + l2 / n2) / 2.0);
            println!("{:24} first 20 ms: harmonic {:6.1} other {:6.1} | 20-120 ms: harmonic {:6.1} other {:6.1}   (dB re low band)",
                Path::new(p).file_name().unwrap().to_string_lossy(),
                db(h1 / n1) - ref_low, db(o1 / n1) - ref_low, db(h2 / n2) - ref_low, db(o2 / n2) - ref_low);
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("envfit") {
        // envfit <f_1,f_2,...> <end s> <wav>: each listed partial's power
        // envelope (both channels, 40 ms, every 10 ms, 0.03 s to `end` or
        // 55 dB down / 10 dB over the floor) fitted as A e^(-a t) + B e^(-b t)
        // (a > b, rates in dB/s on a grid, A and B by least squares in power
        // with both non-negative); prints per partial: f, a, b, the
        // aftersound's share B / (A + B) in dB, the fit's rms error in dB.
        let fs: Vec<f64> = args[2].split(',').map(|x| x.parse().unwrap()).collect();
        let end: f64 = args[3].parse().unwrap();
        let t = take(Path::new(&args[4]));
        let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap();
        let len = t.mono.len() as f64 / 48000.0 - on as f64 / 48000.0;
        let mut out = Vec::new();
        for g in fs {
            let f = locate(&t.mono, on, g);
            let env = |s: f64| {
                let c = on + (s * 48000.0) as usize;
                let l = demod(&t.left, f, c, 1920);
                let r = demod(&t.right, f, c, 1920);
                10.0 * (0.5 * (10f64.powf(l / 10.0) + 10f64.powf(r / 10.0))).log10()
            };
            let floor = if len > 10.0 { env(len - 0.6) } else { -300.0 };
            let l0 = env(0.03);
            let mut ts = Vec::new();
            let mut ys = Vec::new();
            let mut s = 0.03;
            while s < end.min(len - 0.1) {
                let y = env(s);
                if y < (floor + 10.0).max(l0 - 55.0) {
                    break;
                }
                ts.push(s);
                ys.push(y);
                s += 0.01;
            }
            if ts.len() < 30 {
                out.push(format!("{f:.1}:-:-:-:-"));
                continue;
            }
            // power, relative to the start
            let pw: Vec<f64> = ys.iter().map(|y| 10f64.powf((y - l0) / 10.0)).collect();
            let mut best = (f64::MAX, 0.0, 0.0, 0.0, 0.0);
            let rates: Vec<f64> = (0..60).map(|i| 0.5 * 1.1f64.powi(i)).collect(); // 0.5 .. ~150 dB/s
            for (ia, &a) in rates.iter().enumerate() {
                for &b in &rates[..ia] {
                    let ea: Vec<f64> = ts.iter().map(|t| 10f64.powf(-a * t / 10.0)).collect();
                    let eb: Vec<f64> = ts.iter().map(|t| 10f64.powf(-b * t / 10.0)).collect();
                    // least squares in log error via weights 1/p^2 (relative error)
                    let (mut s11, mut s12, mut s22, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
                    for i in 0..ts.len() {
                        let w = 1.0 / (pw[i] * pw[i]).max(1e-30);
                        s11 += w * ea[i] * ea[i];
                        s12 += w * ea[i] * eb[i];
                        s22 += w * eb[i] * eb[i];
                        r1 += w * ea[i] * pw[i];
                        r2 += w * eb[i] * pw[i];
                    }
                    let det = s11 * s22 - s12 * s12;
                    if det.abs() < 1e-30 {
                        continue;
                    }
                    let mut aa = (r1 * s22 - r2 * s12) / det;
                    let mut bb = (s11 * r2 - s12 * r1) / det;
                    if aa < 0.0 { aa = 0.0; bb = (r2 / s22).max(0.0); }
                    if bb < 0.0 { bb = 0.0; aa = (r1 / s11).max(0.0); }
                    let err: f64 = (0..ts.len())
                        .map(|i| {
                            let m = (aa * ea[i] + bb * eb[i]).max(1e-30);
                            (10.0 * (m / pw[i]).log10()).powi(2)
                        })
                        .sum::<f64>()
                        / ts.len() as f64;
                    if err < best.0 {
                        best = (err, a, b, aa, bb);
                    }
                }
            }
            let (err, a, b, aa, bb) = best;
            let share = 10.0 * (bb / (aa + bb).max(1e-30)).max(1e-12).log10();
            out.push(format!("{f:.1}:{a:.1}:{b:.2}:{share:.1}:{:.1}", err.sqrt()));
        }
        println!("{}", out.join(" "));
        return;
    }
    if args.get(1).map(String::as_str) == Some("twostage") {
        // twostage <f0> <B> <end s> <wav>...: per partial prompt/after dB/s, knee dB
        let f0: f64 = args[2].parse().unwrap();
        let b: f64 = args[3].parse().unwrap();
        let end: f64 = args[4].parse().unwrap();
        for p in &args[5..] {
            let d = twostage(Path::new(p), f0, b, end, 8);
            let row: Vec<String> = d.iter().map(|(_, p, a, k, l)| format!("{p:.0}/{a:.0}/{k:.0}/{l:.0}")).collect();
            println!("{:24} {}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(" "));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("timing") {
        timing();
        return;
    }
    if args.get(1).map(String::as_str) == Some("band") {
        // band <f> <a> <b> <wav>...: stereo power (dB) within a semitone of f and 2f, a..b s from the onset
        let f: f64 = args[2].parse().unwrap();
        let (a0, b0): (f64, f64) = (args[3].parse().unwrap(), args[4].parse().unwrap());
        let k = 2f64.powf(1.0 / 12.0);
        for p in &args[5..] {
            let t = take(Path::new(p));
            let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap() as f64 / 48000.0;
            let s = ltas2(&t, on + a0, on + b0);
            let norm = N as f64 * N as f64 / 4.0;
            println!("{:24} f0 {:6.1} dB  2f0 {:6.1} dB  all {:6.1} dB", Path::new(p).file_name().unwrap().to_string_lossy(),
                db(band(&s, f / k, f * k) / norm), db(band(&s, 2.0 * f / k, 2.0 * f * k) / norm), db(s.iter().sum::<f64>() / norm));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("octaves") {
        // octaves <a> <b> <wav>...: level (dB) and octave balance 63 Hz-8 kHz over a..b s, centroid
        let (a0, b0): (f64, f64) = (args[2].parse().unwrap(), args[3].parse().unwrap());
        for p in &args[4..] {
            let t = take(Path::new(p));
            let s = ltas2(&t, a0, b0);
            let total: f64 = s.iter().sum();
            let row: Vec<String> = OCTAVES[1..9]
                .iter()
                .map(|fc| format!("{:6.1}", db(band(&s, fc / 2f64.sqrt(), fc * 2f64.sqrt()) / total)))
                .collect();
            println!("{:22} {:6.1} dB {:5.0} Hz |{}", Path::new(p).file_name().unwrap().to_string_lossy(), db(total / (N as f64 * N as f64 / 4.0)), centroid(&s), row.join(""));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("peaks") {
        // peaks <wav> <a> <b>: the 12 strongest spectral peaks over a..b s
        let t = take(Path::new(&args[2]));
        let p = ltas2(&t, args[3].parse().unwrap(), args[4].parse().unwrap());
        let mut pk: Vec<(f64, f64)> = (2..N / 2 - 2)
            .filter(|k| p[*k] > p[k - 1] && p[*k] >= p[k + 1] && p[*k] > p[k - 2] && p[*k] >= p[k + 2])
            .map(|k| (db(p[k] / (N as f64 * N as f64 / 4.0)), hz(k)))
            .collect();
        pk.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        let row: Vec<String> = pk.iter().take(12).map(|(l, f)| format!("{f:.0}Hz {l:.0}")).collect();
        println!("{}", row.join("  "));
        return;
    }
    if args.get(1).map(String::as_str) == Some("diffwav") {
        let (a, b) = (read_wav(Path::new(&args[3])), read_wav(Path::new(&args[4])));
        let d: Vec<[f32; 2]> = a.iter().zip(&b).map(|(x, y)| [x[0] - y[0], x[1] - y[1]]).collect();
        write_wav(Path::new(&args[2]), &d);
        return;
    }
    if args.get(1).map(String::as_str) == Some("diff") {
        // diff <with.wav> <without.wav>: what `with` adds, per passage and
        // per 0.5 s: the difference's level re `without` (dB, both channels).
        let (a, b) = (take(Path::new(&args[2])), take(Path::new(&args[3])));
        let lvl = |t: &Take, d: Option<&Take>, x: f64, y: f64| {
            let (x, y) = ((x * 48000.0) as usize, ((y * 48000.0) as usize).min(t.frames.len()));
            let mut e = 0.0;
            for i in x..y {
                for c in 0..2 {
                    let v = f64::from(t.frames[i][c]) - d.map_or(0.0, |d| f64::from(d.frames[i][c]));
                    e += v * v;
                }
            }
            db(e / (y - x).max(1) as f64)
        };
        for (name, x, y) in score().1 {
            println!("{name:14} added {:6.1} dB re without", lvl(&a, Some(&b), x, y) - lvl(&b, None, x, y));
        }
        let row: Vec<String> = (0..82)
            .map(|i| format!("{:.0}", lvl(&a, Some(&b), i as f64 * 0.5, i as f64 * 0.5 + 0.5) - lvl(&b, None, i as f64 * 0.5, i as f64 * 0.5 + 0.5)))
            .collect();
        println!("per 0.5 s: {}", row.join(" "));
        return;
    }
    if args.get(1).map(String::as_str) == Some("env") {
        // env <hop ms> <wav>...: RMS dB per hop, from the start
        let hop = (args[2].parse::<f64>().unwrap() * 48.0) as usize;
        for p in &args[3..] {
            let t = take(Path::new(p));
            let row: Vec<String> = t
                .mono
                .chunks(hop)
                .take(60)
                .map(|c| format!("{:.0}", db(c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64)))
                .collect();
            println!("{:20} {}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(" "));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("pitch") {
        // pitch <f0> <wav>...: the fundamental's frequency over 0.1-2.5 s
        // (phase advance of a 40 ms demodulation every 10 ms): mean offset
        // and RMS deviation, cents, and the deviation's peak-to-peak.
        let f0: f64 = args[2].parse().unwrap();
        for p in &args[3..] {
            let t = take(Path::new(p));
            let x = &t.mono;
            let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let on = x.iter().position(|v| v.abs() > peak * 0.01).unwrap();
            let win = 1920usize;
            let ph = |c: usize| {
                let (mut re, mut im) = (0.0, 0.0);
                for j in 0..win {
                    let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (j as f64 + 0.5) / win as f64).cos();
                    let a = 2.0 * std::f64::consts::PI * f0 * (c + j) as f64 / 48000.0;
                    re += x[c + j] * w * a.cos();
                    im -= x[c + j] * w * a.sin();
                }
                im.atan2(re)
            };
            let mut cents = Vec::new();
            let mut c = on + 4800;
            while c + 480 + win < (on + 120000).min(x.len()) {
                let mut d = ph(c + 480) - ph(c);
                while d > std::f64::consts::PI {
                    d -= 2.0 * std::f64::consts::PI;
                }
                while d < -std::f64::consts::PI {
                    d += 2.0 * std::f64::consts::PI;
                }
                let f = f0 + d / (2.0 * std::f64::consts::PI * 0.01);
                cents.push(1200.0 * (f / f0).log2());
                c += 480;
            }
            let m = cents.iter().sum::<f64>() / cents.len() as f64;
            let sd = (cents.iter().map(|v| (v - m).powi(2)).sum::<f64>() / cents.len() as f64).sqrt();
            let (lo, hi) = cents.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            println!("{:26} mean {m:6.2} c  rms {sd:5.2} c  p-p {:5.2} c", Path::new(p).file_name().unwrap().to_string_lossy(), hi - lo);
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("gaps") {
        // gaps <f0> <a> <b> <wav>...: between the partials, over a..b s after
        // the onset: per octave band, the median bin level between partials
        // (more than 3 bins from any partial) re the band's strongest partial.
        let f0: f64 = args[2].parse().unwrap();
        let (a, b): (f64, f64) = (args[3].parse().unwrap(), args[4].parse().unwrap());
        for p in &args[5..] {
            let t = take(Path::new(p));
            let peak = t.mono.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let on = t.mono.iter().position(|v| v.abs() > peak * 0.01).unwrap() as f64 / 48000.0;
            let s = ltas(&t.mono, on + a, on + b);
            // partial bins: local maxima within 3% of n f0 sqrt(1+B n^2)
            let mut near = vec![false; N / 2];
            for n in 1..200 {
                let g = n as f64 * f0 * (1.0 + 0.0004 * (n * n) as f64).sqrt();
                if g > 20000.0 {
                    break;
                }
                let (lo, hi) = (((g * 0.97) / 48000.0 * N as f64) as usize, (((g * 1.03) / 48000.0 * N as f64) as usize).min(N / 2 - 1));
                let k = (lo..=hi).max_by(|x, y| s[*x].partial_cmp(&s[*y]).unwrap()).unwrap();
                for j in k.saturating_sub(4)..=(k + 4).min(N / 2 - 1) {
                    near[j] = true;
                }
            }
            let row: Vec<String> = OCTAVES[2..9]
                .iter()
                .map(|fc| {
                    let (lo, hi) = (fc / 2f64.sqrt(), fc * 2f64.sqrt());
                    let bins: Vec<usize> = (0..N / 2).filter(|k| hz(*k) >= lo && hz(*k) < hi).collect();
                    let top = bins.iter().map(|k| s[*k]).fold(0.0, f64::max);
                    let mut gap: Vec<f64> = bins.iter().filter(|k| !near[**k]).map(|k| s[*k]).collect();
                    gap.sort_by(|x, y| x.partial_cmp(y).unwrap());
                    if gap.is_empty() {
                        return "    -  ".into();
                    }
                    format!(" {:5.1}/{:5.1}", db(gap[gap.len() / 2]) - db(top), db(gap[gap.len() / 2] / (N as f64 * N as f64 / 4.0)))
                })
                .collect();
            println!("{:26} {}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(""));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("curve") {
        // curve <a.wav> ...: broadband level (dB re 30-80 ms) at 0.2/0.5/1/2/2.7 s
        for p in &args[2..] {
            let t = take(Path::new(p));
            let x = &t.mono;
            let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let on = x.iter().position(|v| v.abs() > peak * 0.01).unwrap();
            let lvl = |a: f64, b: f64| {
                let (a, b) = (on + (a * 48000.0) as usize, (on + (b * 48000.0) as usize).min(x.len()));
                db(x[a..b].iter().map(|v| v * v).sum::<f64>() / (b - a) as f64)
            };
            let r = lvl(0.03, 0.08);
            let row: Vec<String> = [(0.18, 0.22), (0.45, 0.55), (0.95, 1.05), (1.9, 2.1), (2.6, 2.75)]
                .iter()
                .map(|(a, b)| format!("{:6.1}", lvl(*a, *b) - r))
                .collect();
            println!("{:24} {}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(""));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("decays") {
        // decays <f0> <a.wav> <b.wav> ...: per partial prompt/after slope, level
        let f0: f64 = args[2].parse().unwrap();
        for p in &args[3..] {
            let d = decays(Path::new(p), f0, 10);
            let row: Vec<String> = d.iter().map(|(a, b, l)| format!("{a:.0}/{b:.0}/{l:.0}")).collect();
            println!("{:28} {}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(" "));
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("note") {
        note(
            Path::new(&args[2]),
            args.get(6).map(|p| std::fs::read_to_string(p).unwrap()),
            args[3].parse().unwrap(),
            args[4].parse().unwrap(),
            args[5].parse().unwrap(),
        );
        return;
    }
    if args.get(1).map(String::as_str) == Some("partials") {
        partials(Path::new(&args[2]), args[3].parse().unwrap());
        return;
    }
    if args.get(1).map(String::as_str) == Some("compare") {
        compare(&args[2..]);
        return;
    }
    match args.get(1).map(String::as_str) {
        Some("app") => app(
            Path::new(&args[2]),
            args.get(3).map(|p| std::fs::read_to_string(p).unwrap()),
        ),
        Some("reference") => reference(Path::new(&args[2]), Path::new(&args[3])),
        Some("passages") => {
            for (name, a, b) in score().1 {
                println!("{name}\t{a}\t{b}");
            }
        }
        _ => eprintln!("piano_live app <out.wav> [definition.json] | reference <assets> <out.wav> | passages"),
    }
}
