//! The desktop's absolute output level (gain staging, 2026-11-12): the
//! stock instruments, the kits, the worst cases and a four-track arrangement
//! with Drums, bounced through the desktop renderer (mixer, room, master at
//! 0 dB, make-up, output limiter), measured as BS.1770 gated integrated
//! loudness, true peak and the limiter's gain reduction.
use super::tests::{lufs, true_peak};
use super::*;
use crate::control::{Choice, Host, Instrument, Instruments};
use crate::library;
use crate::render::Renderer;
use note_core::music_settings::MusicSettings;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const RATE: u32 = 48000;

/// Where the desktop puts the synthetic study on the stock Piano at rest
/// (LUFS, gated): the make-up is the most that leaves the output limiter
/// idle on it.
pub(super) const TARGET_LUFS: f64 = -12.6;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-level-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn settings() -> MusicSettings {
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    Host::interactive(port, RATE, None).unwrap().music_settings()
}
/// Every stock instrument installed, as the library installs them.
fn suite() -> Instruments {
    let set = Instruments::new();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
    for (id, definition) in note_instrument::SUITE {
        // The catalog can exceed the number of simultaneously live buses.
        let mut prepared = library::load_bundled(id, definition, RATE).unwrap();
        prepared.parked = true;
        host.put_library(prepared).unwrap();
    }
    set
}
fn setup(dir: &Path, instruments: &Instruments) -> Setup {
    Setup {
        rate: RATE,
        instruments: instruments.clone(),
        library: None,
        takes: Some(dir.to_path_buf()),
        clip_budget: None,
    }
}

/// One instrument track: its instrument, notes (`[midi, velocity, beat,
/// beats]`) and the player controls it sits at (none: at rest).
pub(super) struct Part {
    pub id: &'static str,
    pub notes: Vec<[f64; 4]>,
    pub controls: Vec<(&'static str, f64)>,
}
/// A song of `parts` (a track each), `beats` long at `tempo`, with `drums`.
pub(super) fn song(
    parts: &[Part],
    beats: f64,
    tempo: f64,
    drums: Option<note_core::drum_machine::DrumMachine>,
) -> Song {
    let mut id = 0;
    let layers: Vec<Value> = parts
        .iter()
        .enumerate()
        .map(|(track, p)| {
            let notes: Vec<Value> = p
                .notes
                .iter()
                .map(|n| {
                    id += 1;
                    json!({"id": id, "midi": n[0], "velocity": n[1], "beat": n[2], "duration": n[3]})
                })
                .collect();
            json!({"track": track, "notes": notes})
        })
        .collect();
    let sound: Vec<Value> = parts
        .iter()
        .map(|p| {
            if p.controls.is_empty() {
                json!({})
            } else {
                let values: serde_json::Map<String, Value> =
                    p.controls.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
                json!({"controls": {"instrument": p.id, "values": values}})
            }
        })
        .collect();
    let mut value = json!({
        "version": 4, "length": beats,
        "instruments": parts.iter().map(|p| p.id).collect::<Vec<_>>(),
        "kinds": parts.iter().map(|_| "midi").collect::<Vec<_>>(),
        "layers": layers,
        "sound": {"tracks": sound},
    });
    if let Some(drums) = drums {
        value["drums"] = serde_json::to_value(drums).unwrap();
    }
    let document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    Song {
        document,
        tempo,
        settings: settings(),
        range: None,
        fallback: Choice::Builtin(Instrument::Glass),
    }
}

/// The synthetic study (stock Piano part, 16 beats at 90
/// bpm, every note at the computer keyboard's 0.7), `passes` times: the
/// ordinary playing every instrument is levelled on.
pub(super) fn low_register_study(passes: usize) -> Vec<[f64; 4]> {
    let v: Value = serde_json::from_str(include_str!(
        "../../../instrument-lab/data/m10/low-register-study.json"
    ))
    .unwrap();
    let width = v["region"][1].as_f64().unwrap() - v["region"][0].as_f64().unwrap();
    let mut notes = Vec::new();
    for pass in 0..passes {
        for n in v["notes"].as_array().unwrap() {
            let n: Vec<f64> = n.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            notes.push([n[0], n[1], n[2] + pass as f64 * width, n[3]]);
        }
    }
    notes
}
/// Six-note forte chords (velocity 1), a bar each, alternating C3 G3 C4
/// E4 G4 C5 and C2 G2 C3 E3 G3 C4, held 3.5 beats: the densest hard
/// playing in the gain-staging notes.
pub(super) fn forte_chords(bars: usize) -> Vec<[f64; 4]> {
    let mut notes = Vec::new();
    for bar in 0..bars {
        let base = if bar % 2 == 0 { 48.0 } else { 36.0 };
        for k in [0.0, 7.0, 12.0, 16.0, 19.0, 24.0] {
            notes.push([base + k, 1.0, bar as f64 * 4.0, 3.5]);
        }
    }
    notes
}
/// The gain-staging reference Piano phrase (`stock_piano_phrase` in the
/// bounce tests): four bars of five-note chords (velocity 0.5 to 0.7) and
/// an eighth-note line at 0.6, 120 bpm.
pub(super) fn reference_piano() -> Vec<[f64; 4]> {
    let mut notes = Vec::new();
    for bar in 0..4 {
        for (k, midi) in [48, 55, 60, 64, 67].iter().enumerate() {
            notes.push([f64::from(*midi), 0.5 + 0.05 * k as f64, f64::from(bar * 4), 3.5]);
        }
        for step in 0..8 {
            notes.push([f64::from(72 + (bar * 2 + step * 3) % 12), 0.6, f64::from(bar) * 4.0 + f64::from(step) * 0.5, 0.45]);
        }
    }
    notes
}
/// Each instrument's own kind of playing, 8 bars at 120 bpm at the
/// computer keyboard's 0.7: a root-fifth bass line, sustained four-note
/// pads, an eighth-note melody, a synth line in sixteenths and eighths.
pub(super) fn idiomatic(kind: &str) -> Vec<[f64; 4]> {
    let mut notes = Vec::new();
    for bar in 0..8 {
        let at = f64::from(bar) * 4.0;
        let root = [36.0, 36.0, 41.0, 43.0][bar as usize % 4];
        match kind {
            "bass" => {
                for (b, step) in [0.0, 7.0, 12.0, 7.0].iter().enumerate() {
                    notes.push([root + step, 0.7, at + b as f64, 0.9]);
                }
            }
            "pads" => {
                for k in [24.0, 28.0, 31.0, 36.0] {
                    notes.push([root + k, 0.7, at, 3.9]);
                }
            }
            "melody" => {
                for step in 0..8 {
                    notes.push([root + 36.0 + [0.0, 4.0, 7.0, 12.0, 7.0, 4.0, 2.0, 0.0][step], 0.7, at + step as f64 * 0.5, 0.45]);
                }
            }
            _ => {
                for step in 0..8 {
                    notes.push([root + 24.0 + [0.0, 12.0, 7.0, 12.0, 3.0, 12.0, 7.0, 10.0][step], 0.7, at + step as f64 * 0.5, 0.3]);
                }
            }
        }
    }
    notes
}
/// A kit's plain groove (kick, backbeat snare, eighth hats, an open hat)
/// chained over `bars`.
pub(super) fn groove(kit: &str, bars: usize) -> note_core::drum_machine::DrumMachine {
    use note_core::drum_machine::{DrumEdit, DrumMachine};
    let mut edits = vec![json!({"kind": "setKit", "kit": kit})];
    for (voice, steps) in [(0, json!([0, 8, 10])), (2, json!([4, 12])), (4, json!([0, 2, 4, 6, 8, 10, 12])), (5, json!([14]))] {
        edits.push(json!({"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true}));
    }
    edits.push(json!({"kind": "setMode", "mode": "song"}));
    edits.push(json!({"kind": "setChain", "bar": 0, "bars": bars, "pattern": 0}));
    let mut m = DrumMachine::default();
    for e in edits {
        let edit: DrumEdit = serde_json::from_value(e).unwrap();
        let _ = m.apply(&edit);
    }
    m
}
/// Four tracks and Drums, every instrument at rest: the low-register study,
/// a bass line, string pads and Electric piano off-beat chords over the
/// Basement groove, 8 bars at 120 bpm.
pub(super) fn arrangement() -> Song {
    let bars = 8;
    let mut bass = Vec::new();
    let mut strings = Vec::new();
    let mut keys = Vec::new();
    for bar in 0..bars {
        let at = bar as f64 * 4.0;
        let root = [36.0, 36.0, 41.0, 43.0][bar % 4];
        for (b, step) in [0.0, 7.0, 12.0, 7.0].iter().enumerate() {
            bass.push([root + step, 0.8, at + b as f64, 0.9]);
        }
        for k in [12.0, 16.0, 19.0, 24.0] {
            strings.push([root + 24.0 + k - 12.0, 0.65, at, 3.9]);
        }
        for b in [0.5, 1.5, 2.5, 3.5] {
            for k in [4.0, 7.0, 12.0] {
                keys.push([root + 36.0 + k, 0.6, at + b, 0.4]);
            }
        }
    }
    song(
        &[
            Part { id: "note-piano", notes: low_register_study(2), controls: vec![] },
            Part { id: "note-bass", notes: bass, controls: vec![] },
            Part { id: "note-strings", notes: strings, controls: vec![] },
            Part { id: "note-electric-piano", notes: keys, controls: vec![] },
        ],
        bars as f64 * 4.0,
        120.0,
        Some(groove("note-kit-basement", bars)),
    )
}

/// BS.1770-4 gated integrated loudness (LUFS) at 48 kHz: 400 ms blocks,
/// 75 % overlap, the -70 LUFS absolute and -10 LU relative gates.
pub(super) fn integrated(frames: &[[f32; 2]]) -> f64 {
    let shelf = ([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]);
    let high = ([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]);
    let mut power = vec![0.0f64; frames.len()];
    for c in 0..2 {
        let mut state = [[0.0f64; 4]; 2];
        for (f, p) in frames.iter().zip(power.iter_mut()) {
            let mut x = f64::from(f[c]);
            for (s, (b, a)) in state.iter_mut().zip([shelf, high]) {
                let y = b[0] * x + b[1] * s[0] + b[2] * s[1] - a[0] * s[2] - a[1] * s[3];
                *s = [x, s[0], y, s[2]];
                x = y;
            }
            *p += x * x;
        }
    }
    let block = (0.4 * f64::from(RATE)) as usize;
    let hop = block / 4;
    let mut blocks = Vec::new();
    let mut at = 0;
    while at + block <= power.len() {
        blocks.push(power[at..at + block].iter().sum::<f64>() / block as f64);
        at += hop;
    }
    let loud = |z: f64| -0.691 + 10.0 * z.log10();
    let gated: Vec<f64> = blocks.iter().copied().filter(|&z| loud(z) > -70.0).collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let relative = loud(mean(&gated)) - 10.0;
    let kept: Vec<f64> = gated.into_iter().filter(|&z| loud(z) > relative).collect();
    loud(mean(&kept))
}

/// What a bounce measures.
#[derive(Debug)]
pub(super) struct Level {
    /// Gated integrated loudness over the song (LUFS).
    pub lufs: f64,
    /// Ungated (the earlier gain-staging tests' reading).
    pub ungated: f64,
    /// True peak over the song and its tail (dBTP).
    pub true_peak: f64,
    /// The limiter's deepest reduction (dB).
    pub reduction: f32,
    /// The share of the song the limiter held more than 0.5 dB.
    pub working: f64,
    /// The longest it took from a reduction of 1 dB or more back under
    /// 0.1 dB (seconds; 0 when it never reached 1 dB).
    pub recovery: f64,
}
pub(super) fn level(song: &Song, setup: &Setup) -> Level {
    let mut frames = Vec::new();
    let mut trace = Vec::new();
    let rendered = Bounce::prepare(song.clone(), setup)
        .unwrap()
        .render_traced(
            &mut |f| {
                frames.extend_from_slice(f);
                Ok(())
            },
            &mut |_| {},
            &mut trace,
        )
        .unwrap();
    assert!(frames.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    let body = &frames[..rendered.song_frames as usize];
    let pull = super::render::pull_frames(RATE) as f64 / f64::from(RATE);
    let mut recovery = 0.0f64;
    let mut from = None;
    for (i, &r) in trace.iter().enumerate() {
        if r >= 1.0 {
            from = Some(i);
        } else if r < 0.1 {
            if let Some(f) = from.take() {
                recovery = recovery.max((i - f) as f64 * pull);
            }
        }
    }
    let song_pulls = (rendered.song_frames as f64 / f64::from(RATE) / pull).ceil() as usize;
    Level {
        lufs: integrated(body),
        ungated: lufs(body),
        true_peak: 20.0 * true_peak(&frames).log10(),
        reduction: rendered.reduction_db,
        working: trace.iter().take(song_pulls).filter(|&&r| r > 0.5).count() as f64
            / song_pulls.max(1) as f64,
        recovery,
    }
}

/// The cases the gain-staging survey measures: every stock instrument at
/// rest on the synthetic study, the reference Piano phrase, every kit's
/// groove, the worst cases and the arrangement.
pub(super) fn cases() -> Vec<(String, Song)> {
    let mut cases = Vec::new();
    for (id, _) in note_instrument::SUITE {
        cases.push((
            format!("{id} at rest"),
            song(&[Part { id, notes: low_register_study(2), controls: vec![] }], 32.0, 90.0, None),
        ));
    }
    for (id, kind) in [
        ("note-bass", "bass"),
        ("note-strings", "pads"),
        ("note-waves", "pads"),
        ("note-organ", "pads"),
        ("note-bells", "melody"),
        ("note-clav", "line"),
        ("note-synth", "line"),
    ] {
        cases.push((
            format!("{id} {kind}"),
            song(&[Part { id, notes: idiomatic(kind), controls: vec![] }], 32.0, 120.0, None),
        ));
    }
    cases.push((
        "note-piano reference phrase".to_owned(),
        song(&[Part { id: "note-piano", notes: reference_piano(), controls: vec![] }], 16.0, 120.0, None),
    ));
    for (kit, _) in note_instrument::KITS {
        cases.push((format!("{kit} groove"), song(&[], 16.0, 120.0, Some(groove(kit, 4)))));
    }
    let piano = |label: &str, notes: Vec<[f64; 4]>, controls: Vec<(&'static str, f64)>, beats: f64, tempo: f64| {
        (
            label.to_owned(),
            song(&[Part { id: "note-piano", notes, controls }], beats, tempo, None),
        )
    };
    cases.push(piano("Piano open (pad_x 1)", low_register_study(2), vec![("pad_x", 1.0)], 32.0, 90.0));
    cases.push(piano("Piano hardest Hammer (k1 1)", low_register_study(2), vec![("k1", 1.0)], 32.0, 90.0));
    cases.push(piano("Piano Pedal full (k2 1)", low_register_study(2), vec![("k2", 1.0)], 32.0, 90.0));
    cases.push(piano(
        "Piano open, hardest, Pedal full",
        low_register_study(2),
        vec![("pad_x", 1.0), ("k1", 1.0), ("k2", 1.0)],
        32.0,
        90.0,
    ));
    cases.push(piano("Piano forte chords at rest", forte_chords(8), vec![], 32.0, 120.0));
    cases.push(piano(
        "Piano forte chords, open, hardest, Pedal full",
        forte_chords(8),
        vec![("pad_x", 1.0), ("k1", 1.0), ("k2", 1.0)],
        32.0,
        120.0,
    ));
    cases.push((
        "Electric piano Pedal full (k2 1)".to_owned(),
        song(
            &[Part { id: "note-electric-piano", notes: low_register_study(2), controls: vec![("k2", 1.0)] }],
            32.0,
            90.0,
            None,
        ),
    ));
    cases.push(("Four tracks + Drums (Basement)".to_owned(), arrangement()));
    cases
}

/// The survey: every case's level, printed as a table. Silent: it only
/// prints (offline bounces, nothing is played).
///
/// ```sh
/// cargo test --release --lib -- --ignored --nocapture the_gain_staging_survey
/// ```
#[test]
#[ignore]
fn the_gain_staging_survey() {
    let dir = scratch("survey");
    let set = suite();
    let setup = setup(&dir, &set);
    println!("| Case | LUFS (gated) | LUFS (ungated) | True peak dBTP | Max reduction dB | Time held > 0.5 dB | Longest recovery 1 dB → 0.1 dB |");
    println!("|---|---|---|---|---|---|---|");
    for (label, song) in cases() {
        let l = level(&song, &setup);
        println!(
            "| {label} | {:.1} | {:.1} | {:.1} | {:.1} | {:.0} % | {:.2} s |",
            l.lufs,
            l.ungated,
            l.true_peak,
            l.reduction,
            100.0 * l.working,
            l.recovery
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The desktop's absolute level, pinned for the first time (gain staging,
/// 2026-11-12; before it: -18.1 LUFS, true peak -6.7 dBTP, the soft-clip
/// guard idle). The synthetic study on the stock Piano at rest,
/// master 0 dB, through the desktop renderer: [`TARGET_LUFS`] within 1 LU,
/// its true peak at or under -1 dBTP, the output limiter idle (ordinary
/// playing is never limited). Then the hardest single-instrument case
/// (Piano open, hardest Hammer, full Pedal): held at -1 dBTP with at most
/// 2.5 dB of reduction, and the limiter back under 0.1 dB
/// within half a second of each push.
#[test]
fn the_stock_piano_plays_at_the_desktop_level() {
    let dir = scratch("pinned");
    let set = suite();
    let setup = setup(&dir, &set);
    let at_rest = song(&[Part { id: "note-piano", notes: low_register_study(2), controls: vec![] }], 32.0, 90.0, None);
    let l = level(&at_rest, &setup);
    println!("desktop level: the stock Piano at rest {l:?}");
    assert!((l.lufs - TARGET_LUFS).abs() <= 1.0, "{} LUFS", l.lufs);
    assert!(l.true_peak <= -1.0, "{} dBTP", l.true_peak);
    assert_eq!(l.reduction, 0.0, "the limiter touched ordinary playing");
    let hardest = song(
        &[Part {
            id: "note-piano",
            notes: low_register_study(2),
            controls: vec![("pad_x", 1.0), ("k1", 1.0), ("k2", 1.0)],
        }],
        32.0,
        90.0,
        None,
    );
    let w = level(&hardest, &setup);
    println!("desktop level: Piano open, hardest, Pedal full {w:?}");
    assert!(w.true_peak <= -1.0, "{} dBTP", w.true_peak);
    assert!(w.reduction > 0.0 && w.reduction <= 2.5, "{} dB", w.reduction);
    assert!(w.recovery <= 0.6, "{} s", w.recovery);
    fs::remove_dir_all(dir).unwrap();
}

/// Phase 77 made stock (`note-phase-77`) plays exactly as a user
/// library version (`phase-77`, the same file but its id,
/// origin and license) through the session's own render path (a song's
/// track, its own attitude and environment, the mixer, the room, the
/// master), bounced with the same seed: the A/B. Then its loudness against
/// the other stock instruments on the same playing, and the instrument
/// alone against the instrument with the "Phased seventies" rack on its
/// track.
#[test]
fn phase_77_as_stock_plays_as_a_library_version() {
    let dir = scratch("phase-77");
    let set = suite();
    {
        // The library version, read as the library reads a folder with no
        // files (load_bundled: the same check and plan).
        let custom = note_instrument::suite("note-phase-77")
            .unwrap()
            .replacen("\"id\": \"note-phase-77\"", "\"id\": \"phase-77\"", 1)
            .replacen("\"license\": \"NOTE stock instrument\"", "\"license\": \"Test library definition\"", 1);
        let (_renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
        host.put_library(library::load_bundled("phase-77", &custom, RATE).unwrap()).unwrap();
    }
    let setup = setup(&dir, &set);
    let part = |id: &'static str| song(&[Part { id, notes: low_register_study(2), controls: vec![] }], 32.0, 90.0, None);
    // Each alone in a set of its own, so each is the one definition loaded
    // (the same plan slot and generation, hence the same seeded noise for
    // its key-click burst): only the definition differs.
    let alone = |id: &str, json: &str| {
        let set = Instruments::new();
        let (_renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
        host.put_library(library::load_bundled(id, json, RATE).unwrap()).unwrap();
        set
    };
    let custom_json = note_instrument::suite("note-phase-77")
        .unwrap()
        .replacen("\"id\": \"note-phase-77\"", "\"id\": \"phase-77\"", 1)
        .replacen("\"license\": \"NOTE stock instrument\"", "\"license\": \"Test library definition\"", 1);
    let (custom, _) = super::tests::bounce(&part("phase-77"), &self::setup(&dir, &alone("phase-77", &custom_json)));
    let (stock, _) = super::tests::bounce(
        &part("note-phase-77"),
        &self::setup(&dir, &alone("note-phase-77", note_instrument::suite("note-phase-77").unwrap())),
    );
    println!("phase 77 A/B lengths: library {} frames, stock {} frames", custom.len(), stock.len());
    let n = custom.len().min(stock.len());
    let (custom, stock) = (&custom[..n], &stock[..n]);
    let differ = custom.iter().zip(stock).filter(|(a, b)| a != b).count();
    let worst = custom
        .iter()
        .zip(stock)
        .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
        .fold(0.0f32, f32::max);
    println!("phase 77 A/B: {} frames, {differ} differ, largest difference {worst:e}", custom.len());
    assert!(custom.iter().any(|f| f[0].abs() > 1e-3), "it sounds");
    // Not bit for bit: a chain's random modulation (the tape's wow and
    // flutter drift, the plate's modulation) is seeded from the
    // instrument's id (`note_instrument::chain`, `fnv(seed_text)`), so the
    // two ids start those slow wanderings at other phases. Everything else
    // is one definition: the same level to within a hundredth of a dB.
    let rms = |f: &[[f32; 2]]| (f.iter().map(|x| f64::from(x[0]).powi(2) + f64::from(x[1]).powi(2)).sum::<f64>() / f.len() as f64).sqrt();
    let level_db = 20.0 * (rms(stock) / rms(custom)).log10();
    println!("phase 77 A/B: level difference {level_db:+.4} dB");
    assert!(level_db.abs() < 0.05, "{level_db} dB");
    let (custom_level, stock_lufs) = (
        level(&part("phase-77"), &self::setup(&dir, &alone("phase-77", &custom_json))).lufs,
        level(&part("note-phase-77"), &self::setup(&dir, &alone("note-phase-77", note_instrument::suite("note-phase-77").unwrap()))).lufs,
    );
    println!("phase 77 A/B: library {custom_level:.2} LUFS, stock {stock_lufs:.2} LUFS");
    assert!((custom_level - stock_lufs).abs() < 0.05);
    // The definitions: one and the same but for the id, origin and license.
    let mut a: Value = serde_json::from_str(&custom_json).unwrap();
    let mut b: Value = serde_json::from_str(note_instrument::suite("note-phase-77").unwrap()).unwrap();
    for v in [&mut a, &mut b] {
        let o = v.as_object_mut().unwrap();
        o.remove("id");
        o.remove("license");
        o.remove("origin");
    }
    assert_eq!(a, b, "the same definition");
    // Its level against the suite on the same playing (the low-register study
    // at rest).
    let stock_level = level(&part("note-phase-77"), &setup);
    println!("phase 77 level: {:.1} LUFS, true peak {:.1} dBTP", stock_level.lufs, stock_level.true_peak);
    for (id, _) in note_instrument::SUITE.iter().filter(|(id, _)| *id != "note-phase-77") {
        let l = level(&song(&[Part { id, notes: low_register_study(2), controls: vec![] }], 32.0, 90.0, None), &setup);
        println!("  {id}: {:.1} LUFS ({:+.1} LU from Phase 77)", l.lufs, l.lufs - stock_level.lufs);
    }
    // Alone, and with the "Phased seventies" rack on its track.
    let chain = note_instrument::rack::shipped_chains()
        .iter()
        .find(|c| c.id == "phased-seventies")
        .expect("the shipped chain");
    let units: Vec<Value> = chain
        .units
        .iter()
        .map(|u| json!({"type": u.kind, "id": u.id, "on": u.on, "options": u.options, "values": u.values}))
        .collect();
    let mut racked = part("note-phase-77");
    let mut value = serde_json::to_value(&racked.document).unwrap();
    value["racks"] = json!({"tracks": [{"chain": chain.id, "name": chain.name, "units": units}, null, null, null]});
    value["version"] = json!(7);
    racked.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT).expect("a song with a rack").into();
    let with_rack = level(&racked, &setup);
    let (alone, _) = super::tests::bounce(&part("note-phase-77"), &setup);
    let (rack_frames, _) = super::tests::bounce(&racked, &setup);
    // How deep the phasing goes: the swing of the level in the 500 Hz to
    // 2 kHz band over 50 ms windows (a phaser's notches sweeping it), as the
    // spread between the quietest and loudest tenth of windows, in dB.
    let swing = |frames: &[[f32; 2]]| {
        let window = (0.05 * f64::from(RATE)) as usize;
        let mut levels: Vec<f64> = frames
            .chunks(window)
            .filter(|c| c.len() == window)
            .map(|c| {
                // A crude band: the difference of two one-pole lowpasses.
                let (mut lo, mut hi, mut e) = (0.0f64, 0.0f64, 0.0f64);
                let (a_lo, a_hi) = (
                    1.0 - (-2.0 * std::f64::consts::PI * 2000.0 / f64::from(RATE)).exp(),
                    1.0 - (-2.0 * std::f64::consts::PI * 500.0 / f64::from(RATE)).exp(),
                );
                for f in c {
                    let x = f64::from(f[0] + f[1]) * 0.5;
                    lo += a_lo * (x - lo);
                    hi += a_hi * (x - hi);
                    e += (lo - hi) * (lo - hi);
                }
                10.0 * (e / window as f64 + 1e-20).log10()
            })
            .filter(|db| *db > -80.0)
            .collect();
        levels.sort_by(f64::total_cmp);
        let n = levels.len();
        levels[n * 9 / 10] - levels[n / 10]
    };
    println!(
        "phase 77 alone: {:.1} LUFS, band swing {:.1} dB; with Phased seventies: {:.1} LUFS ({:+.1} LU), band swing {:.1} dB",
        stock_level.lufs,
        swing(&alone),
        with_rack.lufs,
        with_rack.lufs - stock_level.lufs,
        swing(&rack_frames)
    );
    println!("phased seventies units: {:?}", chain.units.iter().map(|u| u.kind.as_str()).collect::<Vec<_>>());
    fs::remove_dir_all(dir).unwrap();
}

/// 50 ms RMS windows (dB) of the first `seconds` from `from`.
fn windows_db(frames: &[[f32; 2]], from: usize, seconds: f64) -> Vec<f64> {
    let w = (0.05 * f64::from(RATE)) as usize;
    (0..(seconds / 0.05).round() as usize)
        .map(|i| {
            let s = &frames[from + i * w..from + (i + 1) * w];
            let e: f64 = s.iter().map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)).sum();
            10.0 * (e / (2 * w) as f64 + 1e-30).log10()
        })
        .collect()
}

/// An export starts at full level (2026-11-18: reported as its first
/// ~0.4 s 2-4 dB quieter than the same passage later). A four-note chord at
/// 0.7 at bar 1 against the same chord at bar 5, each alone in its own
/// render (so no earlier note's room or release is in either), through the
/// mix export (`render`, which the film's sound shares) and the stems'
/// (`render_exact`): over the first 0.4 s, 50 ms windows, the bar-1 chord
/// is as loud as the bar-5 one. Measured: Bass and Clav within 0.35 dB in
/// every window, the Piano -0.7 to +0.2 (mean -0.2), the Electric piano
/// -0.3 to +1.2 (its own movement): no start-up ramp, mix and stem alike. (Instruments with free-running movement, Organ's
/// rotor, Bells, Strings' bow, differ by their phase, louder or quieter,
/// wherever the chord falls, so they are not compared here.)
#[test]
fn an_export_starts_at_full_level() {
    let dir = scratch("start-level");
    let set = suite();
    let setup = setup(&dir, &set);
    let chord = |beat: f64| -> Vec<[f64; 4]> { [48.0, 55.0, 60.0, 64.0].iter().map(|k| [*k, 0.7, beat, 3.5]).collect() };
    let bar = 2 * RATE as usize;
    for id in ["note-piano", "note-electric-piano", "note-bass", "note-clav"] {
        for exact in [false, true] {
            let render = |beat: f64| {
                let s = song(&[Part { id, notes: chord(beat), controls: vec![] }], 32.0, 120.0, None);
                let mut frames = Vec::new();
                let bounce = Bounce::prepare(s, &setup).unwrap();
                let mut sink = |f: &[[f32; 2]]| {
                    frames.extend_from_slice(f);
                    Ok(())
                };
                if exact {
                    bounce.render_exact(16 * RATE as u64, &mut sink, &mut |_| {}).unwrap();
                } else {
                    bounce.render(&mut sink, &mut |_| {}).unwrap();
                }
                frames
            };
            let (a, b) = (render(0.0), render(16.0));
            let early = windows_db(&a, 0, 0.4);
            let late = windows_db(&b, 4 * bar, 0.4);
            let d: Vec<f64> = early.iter().zip(&late).map(|(x, y)| x - y).collect();
            let mean = d.iter().sum::<f64>() / d.len() as f64;
            let report = format!("{id} ({}): bar 1 against bar 5, per 50 ms: {d:+.2?}", if exact { "stem" } else { "mix" });
            println!("{report}");
            assert!(mean.abs() < 0.5 && d.iter().all(|x| *x > -1.0), "{report}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The metronome over a loud two-hand stock Piano (the owner, 2026-12-11:
/// "there is just no setting where I can hear it"): 8 bars at 100 bpm,
/// left-hand octaves and fifths, right-hand chords on every beat and an
/// eighth-note melody, every note near velocity 100, bounced through the
/// desktop renderer (its `pre_master`, what the monitor hears), then the
/// click on every beat (accent on each bar) summed as the monitor sums it
/// at the default volume. Prints the click's output peaks, its level over
/// the piano in the 1.5 to 4 kHz band while the chords sound, and the summed
/// output's peak. Silent: offline only. With `NOTE_CLICK_OUT` set, writes
/// `piano.wav`, `click.wav` and `monitor.wav` (32-bit float) there.
///
/// ```sh
/// NOTE_CLICK_OUT=/tmp/click cargo test --release --lib -- --ignored --nocapture the_click_over_a_loud_piano
/// ```
#[test]
#[ignore]
fn the_click_over_a_loud_piano() {
    use note_dsp::click::{ClickEngine, ClickId, ClickParams};
    const VOLUME: f32 = 0.85; // note_core's default volume
    let dir = scratch("click");
    let set = suite();
    let setup = setup(&dir, &set);
    let (tempo, bars, v) = (100.0, 8usize, 100.0 / 127.0);
    let mut notes = Vec::new();
    for bar in 0..bars {
        let at = bar as f64 * 4.0;
        let r = [36.0, 41.0, 43.0, 36.0][bar % 4];
        for half in [0.0, 2.0] {
            for k in [0.0, 7.0, 12.0] {
                notes.push([r + k, v, at + half, 1.9]);
            }
        }
        for beat in 0..4 {
            for k in [28.0, 31.0, 36.0] {
                notes.push([r + k, v, at + beat as f64, 0.9]);
            }
        }
        for (step, k) in [0.0, 4.0, 7.0, 12.0, 7.0, 4.0, 2.0, 0.0].iter().enumerate() {
            notes.push([r + 36.0 + k, 0.85, at + step as f64 * 0.5, 0.45]);
        }
    }
    let beats = bars as f64 * 4.0;
    let s = song(
        &[Part {
            id: "note-piano",
            notes,
            controls: vec![],
        }],
        beats,
        tempo,
        None,
    );
    let mut piano = Vec::new();
    let rendered = Bounce::prepare(s, &setup)
        .unwrap()
        .render(
            &mut |f| {
                piano.extend_from_slice(f);
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
    piano.truncate(rendered.song_frames as usize);
    let n = piano.len();
    // The click on every beat, from the shared renderer.
    let period = 60.0 / tempo;
    let mut engine = ClickEngine::<4>::new(f64::from(RATE)).unwrap();
    let mut click = vec![[0.0f32; 2]; n];
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut done = 0usize;
    for beat in 0..beats as usize {
        engine
            .start(
                ClickId(beat as u32),
                ClickParams {
                    at: beat as f64 * period,
                    accent: beat % 4 == 0,
                },
            )
            .unwrap();
        let until = (((beat + 1) as f64 * period) * f64::from(RATE)).round() as usize;
        let until = until.min(n);
        engine
            .process(&mut l[done..until], &mut r[done..until])
            .unwrap();
        done = until;
        while engine.pop_ended().is_some() {}
    }
    for (i, c) in click.iter_mut().enumerate() {
        *c = [l[i], r[i]];
    }
    // The monitor's sum, as the mixer makes it: the music and the click
    // bus at the volume, through its monitor guard.
    let mut guard = note_dsp::mixer::MonitorGuard::new(f64::from(RATE));
    let (mut deepest, mut ducked) = (1.0f32, 0usize);
    let mut monitor = |music: [f32; 2], click: [f32; 2]| -> [f32; 2] {
        let y = guard.process(music, [0.0; 2], click, VOLUME);
        deepest = deepest.min(guard.gain());
        ducked += usize::from(guard.gain() < 0.99);
        y
    };
    let piano_out: Vec<[f32; 2]> = piano
        .iter()
        .map(|p| [p[0] * VOLUME, p[1] * VOLUME])
        .collect();
    let click_out: Vec<[f32; 2]> = click.iter().map(|c| monitor([0.0; 2], *c)).collect();
    let mixed: Vec<[f32; 2]> = piano
        .iter()
        .zip(&click)
        .map(|(p, c)| monitor(*p, *c))
        .collect();
    let (deepest, ducked) = (deepest, ducked);
    let db = |x: f64| 20.0 * x.max(1e-12).log10();
    let peak = |f: &[[f32; 2]]| {
        f.iter()
            .map(|s| s[0].abs().max(s[1].abs()))
            .fold(0.0f32, f32::max) as f64
    };
    // 1.5 to 4 kHz: two high-passes and two low-passes (RBJ, Q 0.707).
    let band = |f: &[[f32; 2]]| -> Vec<f64> {
        let biquad = |hp: bool, f0: f64| {
            let w = std::f64::consts::TAU * f0 / f64::from(RATE);
            let (c, a) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
            let b = if hp {
                [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0]
            } else {
                [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0]
            };
            let a0 = 1.0 + a;
            (
                [b[0] / a0, b[1] / a0, b[2] / a0],
                [-2.0 * c / a0, (1.0 - a) / a0],
            )
        };
        let stages = [
            biquad(true, 1500.0),
            biquad(true, 1500.0),
            biquad(false, 4000.0),
            biquad(false, 4000.0),
        ];
        let mut out = Vec::with_capacity(f.len());
        let mut state = [[0.0f64; 4]; 8];
        for s in f {
            let mut mono = 0.0;
            for ch in 0..2 {
                let mut x = f64::from(s[ch]);
                for (k, (b, a)) in stages.iter().enumerate() {
                    let z = &mut state[ch * 4 + k];
                    let y = b[0] * x + b[1] * z[0] + b[2] * z[1] - a[0] * z[2] - a[1] * z[3];
                    *z = [x, z[0], y, z[2]];
                    x = y;
                }
                mono += x * 0.5;
            }
            out.push(mono);
        }
        out
    };
    let (pb, cb) = (band(&piano_out), band(&click_out));
    let rms = |x: &[f64]| (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt();
    let window = (0.03 * f64::from(RATE)) as usize;
    let mut ratios = Vec::new();
    let (mut beat_peak, mut accent_peak) = (0.0f64, 0.0f64);
    for beat in 0..beats as usize {
        let at = (beat as f64 * period * f64::from(RATE)).round() as usize;
        let end = (at + window).min(n);
        let p = peak(&click_out[at..(at + (0.07 * f64::from(RATE)) as usize).min(n)]);
        if beat % 4 == 0 {
            accent_peak = accent_peak.max(p);
        } else {
            beat_peak = beat_peak.max(p);
        }
        ratios.push(db(rms(&cb[at..end]) / rms(&pb[at..end])));
    }
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let clipped = mixed
        .iter()
        .filter(|s| s[0].abs() > 1.0 || s[1].abs() > 1.0)
        .count();
    println!("click over a loud Piano, 100 bpm, volume {VOLUME}:");
    println!(
        "  click peak: beat {:.1} dBFS, accent {:.1} dBFS",
        db(beat_peak),
        db(accent_peak)
    );
    println!(
        "  click over piano, 1.5-4 kHz, first 30 ms of each beat: median {:+.1} dB, worst {:+.1} dB, best {:+.1} dB",
        ratios[ratios.len() / 2],
        ratios[0],
        ratios[ratios.len() - 1]
    );
    println!(
        "  piano alone peak {:.1} dBFS; summed output peak {:.1} dBFS, {clipped} samples over full scale",
        db(peak(&piano_out)),
        db(peak(&mixed))
    );
    println!(
        "  monitor guard: the piano lowered at most {:.1} dB, {:.1} % of the time by more than 0.1 dB",
        db(1.0 / f64::from(deepest)),
        100.0 * ducked as f64 / n as f64
    );
    if let Ok(out) = std::env::var("NOTE_CLICK_OUT") {
        let out = Path::new(&out);
        fs::create_dir_all(out).unwrap();
        for (name, frames) in [
            ("piano.wav", &piano_out),
            ("click.wav", &click_out),
            ("monitor.wav", &mixed),
        ] {
            let mut bytes = Vec::with_capacity(44 + frames.len() * 8);
            let data = (frames.len() * 8) as u32;
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&3u16.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&RATE.to_le_bytes());
            bytes.extend_from_slice(&(RATE * 8).to_le_bytes());
            bytes.extend_from_slice(&8u16.to_le_bytes());
            bytes.extend_from_slice(&32u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data.to_le_bytes());
            for s in frames.iter() {
                bytes.extend_from_slice(&s[0].to_le_bytes());
                bytes.extend_from_slice(&s[1].to_le_bytes());
            }
            fs::write(out.join(name), bytes).unwrap();
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
