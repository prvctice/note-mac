//! Bells (`note-bells`): the definition conforms to the schema, compiles
//! as a modal voice, fits the voice and bus budgets, declares the stock
//! suite's five macros (the pad and three knobs) at the basement-tape
//! resting position, and its macros change the voice itself; note starts
//! at any macro setting do not allocate.
mod common;
use common::schema::validate;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::chain::bus_cost;
use note_instrument::{compile, cost, Family};
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout, System};

const BELLS: &str = include_str!("../suite/note-bells.json");

struct Counter;
// Watched and counted on the test's own thread only: the test binary runs
// its tests in parallel, and a process-wide flag counted the other tests'
// allocations as the Bells' (4477 once, in company; never alone).
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn counted() {
    if WATCH.try_with(|w| w.get()).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|a| a.set(a.get() + 1));
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        counted();
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        counted();
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        counted();
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[test]
fn bells_conforms_compiles_and_fits_the_budgets() {
    let doc: Value = serde_json::from_str(BELLS).unwrap();
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    let compiled = compile(BELLS).unwrap();
    assert_eq!(compiled.id(), "note-bells");
    assert_eq!(compiled.family(), Family::Modal);
    assert!(
        compiled.cost() <= cost::MAX_VOICE,
        "voice {}",
        compiled.cost()
    );
    let chain = compiled.chain().expect("an attitude and an environment");
    assert!(chain.cost() <= bus_cost::MAX_BUS, "bus {}", chain.cost());
    assert!(note_instrument::bundled("note-bells").is_none());
    let description = doc["description"].as_str().unwrap();
    assert!(description.len() > 60 && description.len() <= 280);
}

#[test]
fn bells_declares_the_pad_and_three_knobs_at_rest() {
    let compiled = compile(BELLS).unwrap();
    let names: Vec<&str> = compiled.macros().iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["pad_x", "pad_y", "k1", "k2", "k3"]);
    let labels: Vec<&str> = compiled.macros().iter().map(|m| m.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Struck to bloom",
            "Close to shimmer",
            "Mallet",
            "Decay",
            "Space"
        ]
    );
    let controls = compiled.default_controls();
    let rest: Vec<f64> = names
        .iter()
        .map(|n| compiled.macro_value(&controls, n).unwrap())
        .collect();
    // The 1977 position (docs/instruments/bells.md, "1977"): a struck
    // vibraphone with a touch of celesta, close with its motor slow, soft
    // yarn mallets, a middling ring, a wooden room.
    assert_eq!(rest, [0.12, 0.15, 0.25, 0.5, 0.35]);
    for m in compiled.macros() {
        assert_eq!((m.min, m.max), (0.0, 1.0), "{}", m.name);
    }
}

#[test]
fn every_macro_changes_the_voice_or_its_chain() {
    let compiled = compile(BELLS).unwrap();
    let params = VoiceParams {
        midi: 65.0,
        velocity: 0.8,
        ..VoiceParams::default()
    };
    let rest = compiled.default_controls();
    let at_rest = format!("{:?}", compiled.profile(48000.0, &params, &rest).unwrap());
    // pad_x, pad_y, the mallet and the decay reach the voice at note start.
    for name in ["pad_x", "pad_y", "k1", "k2"] {
        for value in [0.0, 1.0] {
            let mut controls = rest;
            compiled.set_macro(&mut controls, name, value).unwrap();
            let moved = format!(
                "{:?}",
                compiled.profile(48000.0, &params, &controls).unwrap()
            );
            assert_ne!(moved, at_rest, "{name} = {value} left the voice unchanged");
        }
    }
    // Space lives in the environment: its chain mappings follow it.
    let doc: Value = serde_json::from_str(BELLS).unwrap();
    let environment = doc["environment"]["chain"].to_string();
    assert!(environment.contains("k3"));
    // The motor sits in the attitude and follows the pad.
    let motor = doc["attitude"]["chain"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "motor")
        .expect("a motor block");
    assert!(motor["depth"].as_str().unwrap().contains("pad_x"));
    assert!(motor["rate"].as_str().unwrap().contains("pad_y"));
}

#[test]
fn bells_note_starts_at_any_macro_setting_do_not_allocate() {
    let def = compile(BELLS).unwrap();
    let mut settings = Vec::new();
    for i in 0..8 {
        let mut c = def.default_controls();
        let t = i as f64 / 7.0;
        for (name, value) in [
            ("pad_x", t),
            ("pad_y", 1.0 - t),
            ("k1", t),
            ("k2", 1.0 - t),
            ("k3", t),
        ] {
            def.set_macro(&mut c, name, value).unwrap();
        }
        settings.push(c);
    }
    let mut engine = InstrumentEngine::<32>::new(48000.0).unwrap();
    engine.prepare_waveforms().unwrap();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    WATCH.with(|w| w.set(true));
    for i in 0..24u32 {
        let controls = &settings[i as usize % settings.len()];
        let params = VoiceParams {
            midi: 53.0 + i as f64 * 2.0,
            velocity: 0.2 + i as f64 * 0.03,
            start_time: engine.current_time(),
            ..VoiceParams::default()
        };
        std::hint::black_box(def.profile(48000.0, &params, controls).unwrap());
        def.start(
            &mut engine,
            VoiceId(i + 1),
            params,
            controls,
            common::on(&def),
        )
        .unwrap();
        engine.process(&mut left, &mut right).unwrap();
        if i >= 8 {
            engine
                .command(Command::Release {
                    id: VoiceId(i - 7),
                    at: None,
                })
                .unwrap();
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCATIONS.with(|a| a.get()), 0);
}

/// The vibraphone end of the pad (pad_x 0) rings as a vibraphone does with
/// its pedal down (Iowa MIS vibraphone, sustain, mf, A3-F6:
/// docs/instruments/bells.md): the fundamental falls 2.4-5.8 dB/s (median
/// 3.6) and the tuned 4x overtone 4-35 dB/s. The voice's fell 10.6-21.6
/// dB/s and 30-45 dB/s: notes a third as long as the instrument's.
#[test]
fn the_vibraphone_rings_as_long_as_a_vibraphone() {
    let compiled = compile(BELLS).unwrap();
    let mut controls = compiled.default_controls();
    compiled.set_macro(&mut controls, "pad_x", 0.0).unwrap();
    for midi in [57.0, 65.0, 74.0, 81.0, 89.0] {
        let params = VoiceParams {
            midi,
            velocity: 0.7,
            ..VoiceParams::default()
        };
        let parts = compiled
            .profile(48000.0, &params, &controls)
            .unwrap()
            .parts();
        // dB/s from a mode's level to the engine's floor over its decay.
        let rate = |i: usize| {
            let m = parts.modes[i];
            20.0 * (m.level.abs() / f64::from(note_dsp::MODE_FLOOR)).log10() / m.decay
        };
        let (f1, four) = (rate(0), rate(1));
        assert!((2.4..=5.0).contains(&f1), "{midi}: fundamental {f1:.1} dB/s");
        assert!((4.0..=40.0).contains(&four), "{midi}: 4x {four:.1} dB/s");
        assert!((parts.modes[1].ratio - 4.0).abs() < 1e-9);
    }
}
