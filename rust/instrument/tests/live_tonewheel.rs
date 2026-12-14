//! A tonewheel definition plays live on a custom bus: the stock Organ
//! (`note-organ`, no bus cabinets: its cabinet is the attitude's `rotary`
//! block) is staged, planned, bound and played; its single-trigger
//! percussion is one envelope shared by the keys held on its bus; the built-in Organ's
//! cabinet blocks are still refused there, by name; its live drawbars
//! scale a held note's bars with a 10 ms glide; and swapping, binding,
//! starting, releasing, moving the drawbars and rendering tonewheel plans
//! neither allocate nor free on the audio thread.
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::live::{Outcome, Plans, TONEWHEEL_UNSUPPORTED};
use note_instrument::{bundled, suite, Builtins, InstrumentSet, SetError};
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counter;
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn watch(on: bool) {
    WATCH.with(|w| w.set(on));
}
fn watching() -> bool {
    WATCH.with(|w| w.get())
}
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

const RATE: f64 = 48000.0;

fn organ(id: &str) -> Value {
    let mut v: Value = serde_json::from_str(suite("note-organ").unwrap()).unwrap();
    v["id"] = id.into();
    v
}
fn engine() -> InstrumentEngine<16> {
    let builtins = Builtins::compile().unwrap();
    let mut engine = InstrumentEngine::<16>::new(RATE).unwrap();
    let noise: Vec<f64> = (0..builtins.noise_frames(RATE))
        .map(|i| (i as f64 * 0.618_034).fract())
        .collect();
    builtins.prepare(&mut engine, &noise, 1).unwrap();
    engine
}
/// Bind `json` as slot 0's plan on a fresh engine.
fn bound(
    json: &Value,
) -> (
    InstrumentEngine<16>,
    Plans,
    note_instrument::CompiledInstrument,
    u64,
) {
    let mut set = InstrumentSet::new();
    set.put("lab-organ", &json.to_string()).unwrap();
    let compiled = set.custom("lab-organ").unwrap().compiled().clone();
    let plan = set.plan("lab-organ", RATE, &[]).unwrap();
    let generation = plan.generation();
    let mut engine = engine();
    let mut plans = Plans::new(RATE);
    let mut outcomes = Vec::new();
    plans.install(&mut engine, plan, &mut |o| outcomes.push(o));
    plans.poll(&mut engine, &mut |o| outcomes.push(o));
    assert!(
        outcomes.iter().any(|o| matches!(o, Outcome::Bound { .. })),
        "the tonewheel plan binds a custom bus"
    );
    (engine, plans, compiled, generation)
}

/// Render notes `(key, k1, start)` held to 0.5 s; mono sum.
fn play(json: &Value, notes: &[(f64, f64, f64)]) -> Vec<f32> {
    let (mut engine, plans, compiled, generation) = bound(json);
    for (i, &(key, k1, start)) in notes.iter().enumerate() {
        let mut controls = compiled.default_controls();
        compiled.set_macro(&mut controls, "k1", k1).unwrap();
        compiled.set_macro(&mut controls, "pad_x", 0.0).unwrap();
        let params = VoiceParams {
            midi: key,
            velocity: 0.8,
            start_time: start,
            ..VoiceParams::default()
        };
        plans
            .start(
                &mut engine,
                VoiceId(i as u32 + 1),
                0,
                generation,
                params,
                &controls,
                false,
                0,
            )
            .unwrap();
    }
    let mut out = Vec::new();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    for _ in 0..(0.5 * RATE / 128.0) as usize {
        engine.process(&mut l, &mut r).unwrap();
        out.extend(l.iter().zip(&r).map(|(a, b)| a + b));
    }
    out
}
fn difference(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

#[test]
fn the_stock_organ_plays_live_and_its_percussion_is_single_trigger() {
    let json = organ("lab-organ");
    // A lone key: the percussion knob changes the sound.
    let lone_on = play(&json, &[(60.0, 1.0, 0.01)]);
    let lone_off = play(&json, &[(60.0, 0.0, 0.01)]);
    assert!(lone_on.iter().any(|v| v.abs() > 1e-3), "it sounds");
    assert!(
        difference(&lone_on, &lone_off) > 1e-2,
        "first key: percussion"
    );
    // The percussion is one envelope on one busbar: a key pressed while
    // another is held joins the envelope the first key struck, at its
    // decayed level (k1 1: 3 s from the strike to the floor, 33 dB/s, so
    // 90 ms later it is 3 dB down), and does not strike a new one.
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let from = (0.15 * RATE) as usize;
    let lone = play(&json, &[(60.0, 1.0, 0.1)]);
    let lone_off = play(&json, &[(60.0, 0.0, 0.1)]);
    let lone_perc: Vec<f32> = lone.iter().zip(&lone_off).map(|(a, b)| a - b).collect();
    let held = play(&json, &[(64.0, 0.0, 0.01)]);
    let legato_on = play(&json, &[(64.0, 0.0, 0.01), (60.0, 1.0, 0.1)]);
    let legato_off = play(&json, &[(64.0, 0.0, 0.01), (60.0, 0.0, 0.1)]);
    let on: Vec<f32> = legato_on.iter().zip(&held).map(|(a, b)| a - b).collect();
    let off: Vec<f32> = legato_off.iter().zip(&held).map(|(a, b)| a - b).collect();
    assert!(on.iter().any(|v| v.abs() > 1e-3));
    let joined: Vec<f32> = on.iter().zip(&off).map(|(a, b)| a - b).collect();
    let db = 20.0 * (rms(&joined[from..]) / rms(&lone_perc[from..])).log10();
    assert!((-4.5..=-1.5).contains(&db), "legato joins the envelope decayed: {db:.2} dB");
    // A chord struck together: every note sounds the percussion at full
    // level (it used to sound on one note only).
    let chord_on = play(&json, &[(64.0, 1.0, 0.1), (60.0, 1.0, 0.1)]);
    let chord_off = play(&json, &[(64.0, 1.0, 0.1), (60.0, 0.0, 0.1)]);
    let sixty: Vec<f32> = chord_on.iter().zip(&chord_off).map(|(a, b)| a - b).collect();
    let db = 20.0 * (rms(&sixty[from..]) / rms(&lone_perc[from..])).log10();
    assert!(db.abs() < 0.5, "a chord's second note sounds it in full: {db:.2} dB");
}

#[test]
fn live_drawbars_scale_a_held_note_with_a_ten_millisecond_glide() {
    let json = organ("lab-organ");
    let (mut engine, plans, compiled, generation) = bound(&json);
    let bus = plans.current(0).unwrap().1;
    // Set while nothing sounds: taken at once.
    engine.set_bus_drawbars(bus, [0.5; 9]).unwrap();
    assert_eq!(engine.bus_drawbars(bus), Some([0.5; 9]));
    let controls = compiled.default_controls();
    let params = VoiceParams {
        midi: 60.0,
        velocity: 0.8,
        start_time: 0.01,
        ..VoiceParams::default()
    };
    plans
        .start(
            &mut engine,
            VoiceId(1),
            0,
            generation,
            params,
            &controls,
            false,
            0,
        )
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    for _ in 0..40 {
        engine.process(&mut l, &mut r).unwrap();
    }
    // While it sounds, a move glides: one time constant is 63 % of the way.
    engine.set_bus_drawbars(bus, [1.0; 9]).unwrap();
    let frames = (note_dsp::DRAWBAR_GLIDE_SECONDS * RATE) as usize;
    let (mut one, mut two) = ([0.0f32; 1], [0.0f32; 1]);
    for _ in 0..frames {
        engine.process(&mut one, &mut two).unwrap();
    }
    let level = engine.bus_drawbars(bus).unwrap()[0];
    let expected = 1.0 - 0.5 * (-1.0f32).exp();
    assert!((level - expected).abs() < 0.01, "{level} vs {expected}");
    assert!(engine.set_bus_drawbars(bus, [f32::NAN; 9]).is_err());
    assert!(engine.set_bus_drawbars(99, [1.0; 9]).is_err());
}

#[test]
fn bus_cabinets_are_still_refused_on_a_custom_bus_by_name() {
    let mut value: Value = serde_json::from_str(bundled("organ").unwrap()).unwrap();
    value["id"] = "old-organ".into();
    let mut set = InstrumentSet::new();
    match set.put("old-organ", &value.to_string()) {
        Err(SetError::Unsupported { reason, .. }) => {
            assert_eq!(reason, TONEWHEEL_UNSUPPORTED);
            assert!(reason.contains("rotary block"));
        }
        other => panic!("{other:?}"),
    }
    // Without the cabinet blocks the same organ is accepted.
    let bus = value["bus"].as_array_mut().unwrap();
    bus.retain(|b| {
        !matches!(
            b["type"].as_str(),
            Some("scanner_chorus" | "rotary_cabinet")
        )
    });
    set.put("old-organ", &value.to_string()).unwrap();
    set.plan("old-organ", RATE, &[]).unwrap();
}

#[test]
fn live_tonewheel_plans_never_allocate_on_the_audio_thread() {
    let mut set = InstrumentSet::new();
    let mut incoming = Vec::new();
    for swap in 0..60usize {
        let id = format!("lab-{}", swap % 3);
        let mut value = organ(&id);
        // Each version differs: its contacts and its click burst.
        value["voice"]["sources"][0]["contacts"]["spread"] =
            (0.001 + 0.0005 * (swap % 5) as f64).into();
        if swap % 2 == 0 {
            value["voice"]["sources"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "type": "noise",
                    "burst": { "seconds": 0.01, "fade": { "decay": 0.002 }, "random": { "seed": swap } },
                    "filter": { "type": "highpass", "cutoff": 900, "q": 0.707 },
                    "level": 0.02
                }));
        }
        set.put(&id, &value.to_string()).unwrap();
        incoming.push(set.plan(&id, RATE, &[]).unwrap());
    }
    let mut engine = engine();
    let mut plans = Plans::new(RATE);
    let mut outcomes: Vec<Outcome> = Vec::with_capacity(4096);
    let mut incoming = incoming.into_iter();
    let mut voices = [None::<(u32, f64)>; 16];
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let (mut next, mut started) = (1u32, 0u32);
    watch(true);
    for block in 0..4000usize {
        if block % 60 == 0 {
            if let Some(plan) = incoming.next() {
                plans.install(&mut engine, plan, &mut |o| outcomes.push(o));
            }
        }
        plans.poll(&mut engine, &mut |o| outcomes.push(o));
        let now = engine.current_time();
        if block % 5 == 0 {
            for slot in 0..3 {
                let Some((plan, _)) = plans.current(slot) else {
                    continue;
                };
                let (generation, controls) =
                    (plan.generation(), plan.compiled().default_controls());
                let Some(free) = voices.iter().position(Option::is_none) else {
                    break;
                };
                let params = VoiceParams {
                    midi: 48.0 + ((block / 5 + slot * 4) % 24) as f64,
                    velocity: 0.7,
                    start_time: now + 0.004,
                    ..VoiceParams::default()
                };
                if plans
                    .start(
                        &mut engine,
                        VoiceId(next),
                        slot,
                        generation,
                        params,
                        &controls,
                        false,
                        0,
                    )
                    .is_ok()
                {
                    voices[free] = Some((next, now + 0.1));
                    started += 1;
                }
                next += 1;
            }
        }
        for voice in &mut voices {
            if let Some((id, release)) = *voice {
                if now >= release + 0.1 {
                    engine.command(Command::Clean { id: VoiceId(id) }).unwrap();
                    *voice = None;
                } else if now >= release && now < release + 128.0 / RATE {
                    engine
                        .command(Command::Release {
                            id: VoiceId(id),
                            at: Some(now),
                        })
                        .unwrap();
                }
            }
        }
        // The pad dragging the drawbars of every bound bus.
        for slot in 0..3 {
            if let Some((_, bus)) = plans.current(slot) {
                let x = (block % 200) as f32 / 200.0;
                engine
                    .set_bus_drawbars(bus, std::array::from_fn(|i| x * (i as f32 + 1.0) / 9.0))
                    .unwrap();
            }
        }
        engine.process(&mut l, &mut r).unwrap();
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    }
    watch(false);
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert!(outcomes.len() < outcomes.capacity());
    assert!(!outcomes
        .iter()
        .any(|o| matches!(o, Outcome::Refused { .. })));
    assert!(started > 600, "{started}");
}
