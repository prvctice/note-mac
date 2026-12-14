//! The native callback under hundreds of live swaps of custom definitions:
//! plan packets bound to custom buses and mixer buses, waiting plans,
//! removals, notes started from the current generation, releases, bus
//! draining and the retired-plan return queue. Only the callback is watched:
//! every plan is compiled and boxed before it is published, and the control
//! side drops what the callback hands back. The callback neither allocates
//! nor frees.
use note_dsp::{live_timing::VoiceToken, RenderCommand, VoiceParams};
use note_instrument::{bundled, InstrumentSet};
use note_native_audio::render::{Ack, Applied, Control, Message, PlanStatus, Renderer, BLOCK};
use serde_json::Value;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Counter;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, layout, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

const RATE: u32 = 48000;

#[test]
fn native_callback_swaps_custom_definitions_without_allocating_or_freeing() {
    let (mut renderer, mut port) = Renderer::new(RATE).unwrap();
    let mut set = InstrumentSet::new();
    let mut plans = Vec::new();
    for swap in 0..240usize {
        let id = format!("lab-{}", swap % 3);
        let base = ["rhodes", "glass", "ice"][swap % 3];
        let mut value: Value = serde_json::from_str(bundled(base).unwrap()).unwrap();
        value["id"] = id.clone().into();
        let k = (swap / 3 % 5) as f64;
        match base {
            "rhodes" => value["voice"]["sources"][3]["burst"]["seconds"] = (0.03 + k * 0.01).into(),
            "glass" => value["voice"]["sources"][0]["modes"][2]["ratio"] = (3.5 + k * 0.2).into(),
            _ => value["voice"]["sources"][5]["burst"]["random"]["seed"] = (swap as i64).into(),
        }
        set.put(&id, &value.to_string()).unwrap();
        let compiled = set.custom(&id).unwrap().compiled();
        let noise: Vec<f64> = (0..compiled.noise_frames(f64::from(RATE)))
            .map(|i| ((i * 7 + swap) as f64 * 0.618_034).fract())
            .collect();
        plans.push(set.plan(&id, f64::from(RATE), &noise).unwrap());
    }
    // Each note carries its slot's control values (the defaults here).
    let controls = ["rhodes", "glass", "ice"].map(|base| {
        note_instrument::compile(bundled(base).unwrap())
            .unwrap()
            .default_controls()
    });
    let mut plans = plans.into_iter();
    let mut output = [0.0f32; BLOCK * 2];
    let mut current = [None::<u64>; 3];
    let mut held: Vec<(VoiceToken, u64)> = Vec::with_capacity(4096);
    let mut next_slot = 1u32;
    let mut generation_of_voice = 1u32;
    let (mut bound, mut waited, mut started, mut captured, mut retired) = (0, 0, 0, 0, 0);
    let mut buses = std::collections::BTreeSet::new();
    for block in 0..4000u64 {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(RATE);
        // A publication every 5 blocks: faster than the twelve custom buses
        // drain, so plans both bind at once and wait.
        if block % 5 == 0 {
            if let Some(plan) = plans.next() {
                port.commands.install_plan(plan).unwrap();
            }
        }
        if block % 500 == 250 {
            port.commands
                .remove_plan((block / 500 % 3) as usize)
                .unwrap();
        }
        if block % 4 == 0 {
            for (slot, generation) in current.iter().enumerate() {
                let Some(generation) = *generation else {
                    continue;
                };
                let token = VoiceToken {
                    slot: next_slot,
                    generation: generation_of_voice,
                };
                next_slot += 1;
                if next_slot > note_native_audio::render::VOICES as u32 {
                    next_slot = 1;
                    generation_of_voice += 1;
                }
                if held.iter().any(|(t, _)| t.slot == token.slot) {
                    continue;
                }
                port.commands
                    .push(Message {
                        token,
                        control: Control::StartCustom {
                            slot,
                            generation,
                            params: VoiceParams {
                                midi: 48.0 + ((block / 4) % 24) as f64,
                                velocity: 0.8,
                                start_time: now + 0.02,
                                ..VoiceParams::default()
                            },
                            controls: controls[slot],
                            adjust: note_instrument::PadAdjust::NONE,
                            pending: false,
                            destination: 0,
                        },
                    })
                    .unwrap();
                held.push((token, block + 30));
            }
        }
        held.retain(|(token, until)| {
            if block == *until {
                port.commands
                    .push(Message {
                        token: *token,
                        control: Control::Render(RenderCommand::Disconnect),
                    })
                    .unwrap();
            }
            block <= *until + 400
        });
        WATCH.with(|w| w.set(true));
        renderer.output(&mut output, 2, false);
        WATCH.with(|w| w.set(false));
        retired += port.collect_retired_plans();
        while let Ok(pcm) = port.capture.pop() {
            captured += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 1e-4)
                .count();
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    slot,
                    generation,
                    status,
                    ..
                } => match status {
                    PlanStatus::Bound { bus } => {
                        bound += 1;
                        buses.insert(bus);
                        current[slot] = Some(generation);
                    }
                    PlanStatus::Pending => waited += 1,
                    PlanStatus::Removed => current[slot] = None,
                    PlanStatus::Refused(error) => panic!("refused plan: {error}"),
                },
                Ack::Command {
                    status, message, ..
                } => {
                    if matches!(message.control, Control::StartCustom { .. }) {
                        // A note queued for a generation replaced before it
                        // arrived is refused, never played on the wrong plan.
                        if status == Applied::Ok {
                            started += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    println!(
        "{bound} plans bound on {} custom buses, {waited} waited, {retired} retired values \
         collected, {started} custom notes, {captured} audible samples",
        buses.len()
    );
    // Swaps outpace the buses draining: plans both bind at once and wait.
    // (With twelve buses publications come every 5 blocks, so more notes
    // meet a replaced generation and are refused: 400 rather than 500.)
    assert!(bound >= 100 && waited > 0 && retired >= 150 && started > 400 && captured > 10_000);
    assert_eq!(buses.len(), note_dsp::instrument::CUSTOM_BUSES);
}
