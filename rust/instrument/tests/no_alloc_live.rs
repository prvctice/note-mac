//! Many live swaps while notes sound: installing, binding, waiting, removing
//! and polling plans, starting notes from them, rendering and handing
//! retired plans and bursts back neither allocate nor free on the audio
//! thread. Every plan is built before the watch; every retired value is
//! dropped after it.
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::live::{Outcome, Plans, SLOTS};
use note_instrument::{bundled, Builtins, InstrumentSet};
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
struct Counter;
// Per thread: only the thread playing the audio thread's part counts.
// The harness's own threads allocate too (libtest's "running for over 60
// seconds" notice fires when a slow debug run passes a minute).
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn watching() -> bool {
    WATCH.with(|w| w.get())
}
fn watch(on: bool) {
    WATCH.with(|w| w.set(on));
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

#[test]
fn hundreds_of_swaps_under_sounding_notes_do_not_allocate_on_the_audio_thread() {
    let builtins = Builtins::compile().unwrap();
    let mut engine = InstrumentEngine::<32>::new(RATE).unwrap();
    let noise: Vec<f64> = (0..builtins.noise_frames(RATE))
        .map(|i| (i as f64 * 0.618_034).fract())
        .collect();
    builtins.prepare(&mut engine, &noise, 1).unwrap();
    // Three families; each version differs (bursts, scopes, modes).
    let mut set = InstrumentSet::new();
    let mut plans_in = Vec::new();
    for swap in 0..300usize {
        let slot_id = format!("lab-{}", swap % 4);
        let base = ["glass", "rhodes", "ice"][swap % 3];
        let mut value: Value = serde_json::from_str(bundled(base).unwrap()).unwrap();
        value["id"] = slot_id.clone().into();
        let k = (swap % 7) as f64;
        match base {
            "glass" => value["voice"]["sources"][0]["modes"][1]["ratio"] = (2.0 + k * 0.1).into(),
            "rhodes" => {
                value["voice"]["sources"][3]["burst"]["seconds"] = (0.03 + k * 0.005).into();
                value["instrument"]["modulators"][0]["lfos"][0]["rate"] = (3.0 + k).into();
            }
            _ => value["voice"]["sources"][5]["burst"]["random"]["seed"] = (swap as i64).into(),
        }
        set.put(&slot_id, &value.to_string()).unwrap();
        let compiled = set.custom(&slot_id).unwrap().compiled();
        let uniforms: Vec<f64> = (0..compiled.noise_frames(RATE))
            .map(|i| ((i + swap) as f64 * 0.414_213).fract())
            .collect();
        plans_in.push(set.plan(&slot_id, RATE, &uniforms).unwrap());
    }
    let mut plans = Plans::new(RATE);
    let mut outcomes: Vec<Outcome> = Vec::with_capacity(8192);
    let mut started = 0u64;
    let mut refused = 0u64;
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let mut incoming = plans_in.into_iter();
    let mut voices = [None::<(u32, f64)>; 32];
    let mut next_id = 1u32;
    watch(true);
    for block in 0..6000usize {
        // A swap every 10 blocks (27 ms: faster than the twelve custom
        // buses drain), a removal now and then.
        if block % 10 == 0 {
            if let Some(plan) = incoming.next() {
                plans.install(&mut engine, plan, &mut |o| outcomes.push(o));
            }
        }
        if block % 330 == 165 {
            plans.remove(block / 330 % SLOTS, &mut |o| outcomes.push(o));
        }
        plans.poll(&mut engine, &mut |o| outcomes.push(o));
        let now = engine.current_time();
        // Notes on every slot with a plan, released 0.15 s later.
        if block % 6 == 0 {
            for slot in 0..4 {
                let Some((plan, _)) = plans.current(slot) else {
                    continue;
                };
                let generation = plan.generation();
                // Each note carries its control values (Copy, no allocation).
                let controls = plan.compiled().default_controls();
                let Some(free) = voices.iter().position(Option::is_none) else {
                    break;
                };
                let id = next_id;
                next_id += 1;
                let params = VoiceParams {
                    midi: 48.0 + ((block / 6 + slot) % 24) as f64,
                    velocity: 0.7,
                    start_time: now + 0.004,
                    ..VoiceParams::default()
                };
                match plans.start(
                    &mut engine,
                    VoiceId(id),
                    slot,
                    generation,
                    params,
                    &controls,
                    false,
                    0,
                ) {
                    Ok(()) => {
                        voices[free] = Some((id, now + 0.15));
                        started += 1;
                    }
                    Err(_) => refused += 1,
                }
            }
        }
        for voice in &mut voices {
            if let Some((id, release)) = *voice {
                if now >= release + 0.4 {
                    if engine.state(VoiceId(id)).is_some_and(|s| !s.ended) {
                        engine.command(Command::Clean { id: VoiceId(id) }).unwrap();
                    }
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
        engine.process(&mut left, &mut right).unwrap();
    }
    watch(false);
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    let count = |f: fn(&Outcome) -> bool| outcomes.iter().filter(|o| f(o)).count();
    let bound = count(|o| matches!(o, Outcome::Bound { .. }));
    let pending = count(|o| matches!(o, Outcome::Pending { .. }));
    let retired = count(|o| matches!(o, Outcome::Retire(_)));
    let refused_plans = count(|o| matches!(o, Outcome::Refused { .. }));
    println!(
        "300 installs: {bound} bound, {pending} waited, {retired} retired values, \
         {refused_plans} refused; {started} notes started, {refused} refused"
    );
    assert!(outcomes.len() < outcomes.capacity());
    assert_eq!(refused_plans, 0);
    // Swaps outpace the buses draining, so both paths run: binding now and
    // waiting for a drained bus.
    assert!(bound >= 100 && pending >= 100 && started > 500);
}
