//! Glide on the stock synths: one note at a time while the knob is up, a
//! held note sliding to the next key and arriving as a note played there;
//! at 0 every note is its own, as before the knob.
mod common;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{compile, CompiledInstrument};
use std::f64::consts::TAU;

const RATE: f64 = 48000.0;
/// Each stock synth and the control its Glide is.
const SYNTHS: [(&str, &str, &str); 4] = [
    ("note-synth", "k2", include_str!("../suite/note-synth.json")),
    (
        "note-star-saw",
        "glide",
        include_str!("../suite/note-star-saw.json"),
    ),
    (
        "note-parlor-poly",
        "glide",
        include_str!("../suite/note-parlor-poly.json"),
    ),
    (
        "note-waves",
        "glide",
        include_str!("../suite/note-waves.json"),
    ),
];

fn at(midi: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity: 0.7,
        ..VoiceParams::default()
    }
}
fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
/// Mono render (`len` seconds) of `from` held, taken over by `to` at 0.6 s.
fn slide(
    def: &CompiledInstrument,
    (name, glide): (&str, f64),
    (from, to): (f64, f64),
    len: f64,
) -> Vec<f64> {
    let mut controls = def.default_controls();
    def.set_macro(&mut controls, name, glide).unwrap();
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    let id = VoiceId(1);
    def.start(&mut engine, id, at(from), &controls, common::on(def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    while (x.len() as f64) < len * RATE {
        if x.len() == (0.6 * RATE) as usize / 128 * 128 {
            // As the host sends it: the key, then the fields that follow it.
            let tone = def.legato_tone(RATE, &at(to), &controls).unwrap();
            engine
                .command(Command::Legato { id, midi: to, tone })
                .unwrap();
            if let Some(values) = def.live_values(RATE, &at(to), &controls).unwrap() {
                engine.command(Command::Live { id, values }).unwrap();
            }
        }
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    x
}
/// Level (dB) of `f` in the window `a..b` seconds.
fn partial(x: &[f64], f: f64, a: f64, b: f64) -> f64 {
    let s = &x[(a * RATE) as usize..(b * RATE) as usize];
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in s.iter().enumerate() {
        let w = 0.5 - 0.5 * (TAU * i as f64 / s.len() as f64).cos();
        let ph = TAU * f * i as f64 / RATE;
        re += v * w * ph.cos();
        im += v * w * ph.sin();
    }
    20.0 * (re.hypot(im) / s.len() as f64 + 1e-12).log10()
}
fn rms(x: &[f64], a: f64, b: f64) -> f64 {
    let s = &x[(a * RATE) as usize..(b * RATE) as usize];
    10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64 + 1e-20).log10()
}

#[test]
fn every_synth_glides_one_note_at_a_time() {
    for (id, name, json) in SYNTHS {
        let def = compile(json).unwrap();
        let spec = def.macros().iter().find(|m| m.name == name).unwrap();
        assert_eq!(spec.label, "Glide (one note at a time)", "{id}");
        assert_eq!(spec.default, 0.0, "{id}");
        let mono = |v: f64| {
            let mut c = def.default_controls();
            def.set_macro(&mut c, name, v).unwrap();
            def.mono(RATE, &at(48.0), &c).unwrap()
        };
        assert!(!mono(0.0), "{id}: chords at 0");
        assert!(mono(0.01) && mono(1.0), "{id}: one note above 0");
        let x = slide(&def, (name, 1.0), (48.0, 60.0), 2.5);
        let (new, between) = (hz(60.0), hz(56.0));
        // 0.4 s of glide: on its way at 50 ms, there well before a second.
        let early = partial(&x, new, 0.62, 0.68);
        let late = partial(&x, new, 2.0, 2.4);
        assert!(late > early + 6.0, "{id}: {early:.1} dB then {late:.1}");
        let clear = late - partial(&x, between, 2.0, 2.4);
        assert!(
            clear > 20.0,
            "{id}: settled {clear:.1} dB over the way there"
        );
    }
}

/// Waves has no ladder: its lowpass and level slide with the key, so the
/// note it arrives at is the one a fresh key plays, up and down, across the
/// range where its lowpass stops following the key.
#[test]
fn waves_arrives_as_a_note_played_there() {
    let def = compile(SYNTHS[3].2).unwrap();
    // Its detuned oscillators beat (every 2.7 s at 36): powers averaged over
    // several beats, each in a window of six periods, wide enough for the pair.
    let (a, b) = (2.0, 14.0);
    let mean = |x: &[f64], key: f64, h: f64| {
        let span = 6.0 / hz(key);
        let power = |i: usize| {
            let t = a + i as f64 * (b - a - span) / 400.0;
            10f64.powf(partial(x, h * hz(key), t, t + span) / 10.0)
        };
        10.0 * ((0..400).map(power).sum::<f64>() / 400.0).log10()
    };
    for (from, to) in [(48.0, 72.0), (72.0, 48.0), (28.0, 52.0), (84.0, 36.0)] {
        let slid = slide(&def, ("glide", 0.5), (from, to), b);
        let fresh = slide(&def, ("glide", 0.5), (to, to), b);
        let level = rms(&slid, a, b) - rms(&fresh, a, b);
        assert!(level.abs() < 1.0, "{from} to {to}: {level:.2} dB apart");
        for h in [2.0, 4.0, 6.0, 8.0] {
            // The harmonic against the note's own level: the lowpass.
            let tone = |x: &[f64]| mean(x, to, h) - rms(x, a, b);
            let moved = tone(&slid) - tone(&fresh);
            assert!(moved.abs() < 1.5, "{from} to {to} h{h}: {moved:.2} dB");
        }
        // No step: the loudest sample-to-sample move through the slide is
        // not past the settled notes' own.
        let step = |x: &[f64], a: f64, b: f64| {
            x[(a * RATE) as usize..(b * RATE) as usize]
                .windows(2)
                .fold(0.0f64, |m, w| m.max((w[1] - w[0]).abs()))
        };
        let settled = step(&slid, 0.3, 0.59).max(step(&slid, 2.0, 4.0));
        let through = step(&slid, 0.59, 1.2);
        assert!(
            through < 1.6 * settled,
            "{from} to {to}: {through} vs {settled}"
        );
    }
}

/// A person's own definition may already use the name over another range: it
/// compiles, and is their macro rather than the knob.
#[test]
fn a_glide_macro_of_another_range_is_not_the_knob() {
    let mut doc: serde_json::Value = serde_json::from_str(SYNTHS[3].2).unwrap();
    doc["id"] = "my-waves".into();
    let macros = doc["macros"].as_array_mut().unwrap();
    macros.last_mut().unwrap()["max"] = 2.0.into();
    let def = compile(&doc.to_string()).unwrap();
    let mine = def.macros().iter().find(|m| m.name == "glide").unwrap();
    assert!(!mine.is_player_control());
}
