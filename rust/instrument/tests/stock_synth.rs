//! The stock Analog synth (`note-synth`): oscillators through a resonant
//! transistor ladder with its own envelope (docs/instruments/analog-synth.md).
mod common;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{compile, CompiledInstrument};
use std::f64::consts::TAU;

const SYNTH: &str = include_str!("../suite/note-synth.json");
const RATE: f64 = 48000.0;

fn synth() -> CompiledInstrument {
    compile(SYNTH).unwrap()
}
/// Mono render of notes `(midi, start s, release s)` at the controls.
fn play(
    def: &CompiledInstrument,
    set: &[(&str, f64)],
    notes: &[(f64, f64, f64)],
    len: f64,
) -> Vec<f64> {
    let mut controls = def.default_controls();
    for (n, v) in set {
        def.set_macro(&mut controls, n, *v).unwrap();
    }
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    let (mut started, mut released) = (vec![false; notes.len()], vec![false; notes.len()]);
    while (x.len() as f64) < len * RATE {
        let now = x.len() as f64 / RATE;
        for (i, &(midi, on, off)) in notes.iter().enumerate() {
            if !started[i] && now >= on {
                let p = VoiceParams {
                    midi,
                    velocity: 0.7,
                    start_time: engine.current_time(),
                    ..VoiceParams::default()
                };
                def.start(
                    &mut engine,
                    VoiceId(i as u32 + 1),
                    p,
                    &controls,
                    common::on(def),
                )
                .unwrap();
                started[i] = true;
            }
            if !released[i] && now >= off {
                engine
                    .command(Command::Release {
                        id: VoiceId(i as u32 + 1),
                        at: None,
                    })
                    .unwrap();
                released[i] = true;
            }
        }
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    x
}
fn note(def: &CompiledInstrument, set: &[(&str, f64)], midi: f64, hold: f64, len: f64) -> Vec<f64> {
    play(def, set, &[(midi, 0.0, hold)], len)
}
/// Level (dB) of the component at `f` in a 40 ms window centred on `t`.
fn partial(x: &[f64], f: f64, t: f64) -> f64 {
    let n = (0.04 * RATE) as usize;
    let a = (t * RATE) as usize - n / 2;
    let (mut re, mut im) = (0.0, 0.0);
    for i in 0..n {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let ph = TAU * f * (a + i) as f64 / RATE;
        re += x[a + i] * w * ph.cos();
        im += x[a + i] * w * ph.sin();
    }
    20.0 * (re.hypot(im) + 1e-12).log10()
}
fn rms(x: &[f64], a: f64, b: f64) -> f64 {
    let s = &x[(a * RATE) as usize..(b * RATE) as usize];
    10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64 + 1e-20).log10()
}
const C3: f64 = 130.8128;

/// It speaks at once: by 10-15 ms after the key the note is within 6 dB
/// of its loudest (default controls, the laptop keyboard's velocity).
/// Was "the first 5 ms": since the front of the note follows velocity
/// (2026-11-13, docs/instruments/analog-synth.md, "Velocity and the front
/// of the note") the amplifier's attack at the laptop's 0.7 is 8.5 ms at
/// rest (was 5.2), the softer front the owner asked for: the first 5 ms
/// now read -13.1 dB against a peak of -5.7 (5 ms windows on C3's 7.6 ms
/// period swing a few dB either way), 10-15 ms -5.8. A note still arrives
/// inside the 20 ms a player hears as at once.
#[test]
fn it_speaks_at_once() {
    let x = note(&synth(), &[], 48.0, 1.0, 1.0);
    let peak = (0..90)
        .map(|i| rms(&x, i as f64 * 0.005, i as f64 * 0.005 + 0.005))
        .fold(f64::MIN, f64::max);
    assert!(
        rms(&x, 0.01, 0.015) > peak - 6.0,
        "10-15 ms {:.1} dB, peak {peak:.1}",
        rms(&x, 0.01, 0.015)
    );
}

/// The filter has its own envelope: on the pluck end it snaps open and
/// shuts (the 16th harmonic falls far against the fundamental within
/// 300 ms); on the brass end it swells (the 16th rises over the first
/// 100 ms instead). The 16th, above where the cutoff's resonant peak
/// passes in the first tens of milliseconds (near the 8th at 25 ms on the
/// brass end), so it reads the opening and not the peak going by.
#[test]
fn the_filter_snaps_or_swells() {
    let def = synth();
    let tilt = |x: &[f64], t: f64| partial(x, 16.0 * C3, t) - partial(x, C3, t);
    let pluck = note(&def, &[("pad_y", 0.0)], 48.0, 1.0, 1.0);
    assert!(
        tilt(&pluck, 0.3) < tilt(&pluck, 0.03) - 15.0,
        "pluck {:.1} -> {:.1}",
        tilt(&pluck, 0.03),
        tilt(&pluck, 0.3)
    );
    let brass = note(&def, &[("pad_y", 1.0)], 48.0, 1.0, 1.0);
    assert!(
        tilt(&brass, 0.12) > tilt(&brass, 0.025) + 3.0,
        "brass {:.1} -> {:.1}",
        tilt(&brass, 0.025),
        tilt(&brass, 0.12)
    );
}

/// Dark to bright opens the ladder: held (after the envelope has
/// settled), the 8th harmonic against the fundamental from dark to the
/// middle, the 16th from the middle to bright.
#[test]
fn dark_to_bright_opens_the_filter() {
    let def = synth();
    let tilt = |v: f64, h: f64| {
        let x = note(&def, &[("pad_x", v)], 48.0, 1.5, 1.5);
        partial(&x, h * C3, 1.0) - partial(&x, C3, 1.0)
    };
    let (dark, mid) = (tilt(0.0, 8.0), tilt(0.5, 8.0));
    assert!(mid > dark + 20.0, "h8: {dark:.1} -> {mid:.1}");
    let (mid, bright) = (tilt(0.5, 16.0), tilt(1.0, 16.0));
    assert!(bright > mid + 15.0, "h16: {mid:.1} -> {bright:.1}");
}

/// Resonance rings at the cutoff: held with the cutoff near the 6th
/// harmonic of C3 (about 780 Hz at x 0.3, y 0.5), that harmonic rises against the fundamental as the
/// resonance comes up (the ladder's thinning of the lows is made up in its
/// output, so the level stays within 3 dB).
#[test]
fn resonance_rings_without_dropping_the_level() {
    let def = synth();
    let at = |k: f64| {
        let x = note(
            &def,
            &[("k1", k), ("pad_x", 0.3), ("pad_y", 0.5)],
            48.0,
            1.5,
            1.5,
        );
        (
            partial(&x, 6.0 * C3, 1.0) - partial(&x, C3, 1.0),
            rms(&x, 0.5, 1.4),
        )
    };
    let ((off, l0), (full, l1)) = (at(0.0), at(1.0));
    assert!(full > off + 12.0, "h6 re h1: off {off:.1}, full {full:.1}");
    assert!((l1 - l0).abs() < 3.0, "level {l0:.1} vs {l1:.1}");
}

/// Glide is a legato slide: with Glide up the voice is mono, and a note
/// played while one is held takes it over (`Command::Legato`, as the host
/// sends it): 50 ms in it is still far below its new key, and it arrives;
/// a note after a full release starts on its own pitch (no slide). With
/// Glide at 0 the note is polyphonic (`mono` false).
#[test]
fn glide_slides_legato_notes_only() {
    let def = synth();
    let c4 = 2.0 * C3;
    let mut up = def.default_controls();
    def.set_macro(&mut up, "k2", 1.0).unwrap();
    let mut zero = def.default_controls();
    def.set_macro(&mut zero, "k2", 0.0).unwrap();
    let p = VoiceParams {
        midi: 48.0,
        velocity: 0.7,
        start_time: 0.0,
        ..VoiceParams::default()
    };
    assert!(def.mono(RATE, &p, &up).unwrap());
    assert!(!def.mono(RATE, &p, &zero).unwrap());
    // C3 held, C4 played legato at 0.6 s.
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    def.start(&mut engine, VoiceId(1), p, &up, common::on(&def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    while (x.len() as f64) < 1.5 * RATE {
        if x.len() == (0.6 * RATE) as usize / 128 * 128 {
            engine
                .command(Command::Legato {
                    id: VoiceId(1),
                    midi: 60.0,
                })
                .unwrap();
        }
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    let below = partial(&x, 0.8 * c4, 0.65) - partial(&x, c4, 0.65);
    assert!(
        below > 0.0,
        "50 ms into the slide: {below:.1} dB below its key"
    );
    let arrived = partial(&x, c4, 1.3) - partial(&x, 0.8 * c4, 1.3);
    assert!(arrived > 20.0, "arrived: {arrived:.1}");
    // After a full release a new note starts on its own pitch.
    let fresh = play(
        &def,
        &[("k2", 1.0)],
        &[(48.0, 0.0, 0.3), (60.0, 0.6, 1.5)],
        1.5,
    );
    let on = partial(&fresh, c4, 0.65) - partial(&fresh, 0.8 * c4, 0.65);
    assert!(on > 20.0, "a fresh note: {on:.1} dB on its key at once");
}

/// Drive pushes the ladder's transistors: in the voice it squashes the
/// held wave's peaks (crest factor down at least 2 dB) at about the same
/// loudness (within 3 dB); the grit it adds after the filter is the
/// attitude's tube, measured through the app path in the doc.
#[test]
fn drive_squashes_without_changing_the_level() {
    let def = synth();
    let at = |k: f64| {
        let x = note(&def, &[("k3", k)], 48.0, 1.5, 1.5);
        let s = &x[(0.5 * RATE) as usize..(1.4 * RATE) as usize];
        let peak = s.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let r = (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).sqrt();
        (20.0 * (peak / r).log10(), 20.0 * r.log10())
    };
    let ((c0, l0), (c1, l1)) = (at(0.0), at(1.0));
    assert!(c1 < c0 - 2.0, "crest {c0:.1} -> {c1:.1} dB");
    assert!((l1 - l0).abs() < 3.0, "level {l0:.1} vs {l1:.1}");
}

/// Live: a held note follows Dark to bright. Moved from 0.1 to 0.9 at
/// 0.5 s, the held note's 16th harmonic rises (it did not before live
/// fields), and the move is not heard as a click or a zipper: the energy
/// above 12 kHz in 2 ms frames through the move stays within 6 dB of a
/// note played at the new position from the start.
#[test]
fn a_held_note_follows_the_pad_without_a_click() {
    let def = synth();
    let render = |moves: bool| {
        let mut controls = def.default_controls();
        def.set_macro(&mut controls, "pad_x", if moves { 0.1 } else { 0.9 })
            .unwrap();
        def.set_macro(&mut controls, "pad_y", 1.0).unwrap();
        let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
        def.prepare(&mut engine, &[]).unwrap();
        let p = VoiceParams {
            midi: 48.0,
            velocity: 0.7,
            start_time: 0.0,
            ..VoiceParams::default()
        };
        def.start(&mut engine, VoiceId(1), p, &controls, common::on(&def))
            .unwrap();
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        let mut x = Vec::new();
        while (x.len() as f64) < 1.5 * RATE {
            if moves && x.len() == (0.5 * RATE) as usize / 128 * 128 {
                def.set_macro(&mut controls, "pad_x", 0.9).unwrap();
                let values = def.live_values(RATE, &p, &controls).unwrap().unwrap();
                engine
                    .command(Command::Live {
                        id: VoiceId(1),
                        values,
                    })
                    .unwrap();
            }
            engine.process(&mut l, &mut r).unwrap();
            x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
        }
        x
    };
    let (moved, there) = (render(true), render(false));
    let tilt = |x: &[f64], t: f64| partial(x, 16.0 * C3, t) - partial(x, C3, t);
    assert!(
        tilt(&moved, 1.0) > tilt(&moved, 0.45) + 10.0,
        "h16 re h1: {:.1} before, {:.1} after",
        tilt(&moved, 0.45),
        tilt(&moved, 1.0)
    );
    assert!(
        (tilt(&moved, 1.0) - tilt(&there, 1.0)).abs() < 3.0,
        "after the move {:.1}, played there {:.1}",
        tilt(&moved, 1.0),
        tilt(&there, 1.0)
    );
    // No click or zipper: the top octave's worst 2 ms frame through the
    // move against the same note played there.
    let high = |x: &[f64]| {
        let mut y = vec![0.0; x.len()];
        // A crude 12 kHz highpass: the third difference.
        for i in 3..x.len() {
            y[i] = x[i] - 3.0 * x[i - 1] + 3.0 * x[i - 2] - x[i - 3];
        }
        let n = (0.002 * RATE) as usize;
        (((0.48 * RATE) as usize / n)..((0.7 * RATE) as usize / n))
            .map(|f| {
                10.0 * (y[f * n..(f + 1) * n].iter().map(|v| v * v).sum::<f64>() / n as f64 + 1e-30)
                    .log10()
            })
            .fold(f64::MIN, f64::max)
    };
    let (worst, reference) = (high(&moved), high(&there));
    assert!(
        worst < reference + 6.0,
        "top octave through the move {worst:.1} dB, played there {reference:.1}"
    );
}
