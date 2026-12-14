//! The shared renderer's callback with character chains: definitions with
//! every block kind (attitude and environment, keyed every way) swapped in
//! live under sounding notes, chain parameter batches, beat grids, the song
//! environment published and replaced, plans removed. Only the callback is
//! watched: plans and chains are prepared before publication and the
//! control side drops what the callback hands back. It neither allocates
//! nor frees, and the chains sound.
use note_audio_render::{
    Ack, Applied, Control, Message, MixerControl, PlanStatus, Renderer, BLOCK, VOICES,
};
use note_dsp::chain::{Field, ParamSet};
use note_dsp::mixer::BeatGrid;
use note_dsp::{live_timing::VoiceToken, RenderCommand, VoiceParams};
use note_instrument::chain::{character, compile_character, NoFiles};
use note_instrument::{apply_character, bundled, ApplyMode, InstrumentSet};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Counts allocations and frees made by the thread that runs the callback,
/// only while it runs it. The flag is per thread: the test harness's own
/// threads also allocate (libtest's "has been running for over 60
/// seconds" notice, on its main thread, fires when a slow debug run passes
/// a minute) and must not count against the callback. Those are tallied
/// apart for the record. The first counted allocation's thread and
/// backtrace are kept for diagnosis.
struct Counter;
static ELSEWHERE: AtomicUsize = AtomicUsize::new(0);
static WINDOW: AtomicBool = AtomicBool::new(false);
static FIRST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TRACING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// Allocations and frees this thread made while watched.
fn allocations() -> usize {
    COUNT.with(|c| c.get())
}
fn watch(on: bool) {
    WATCHING.with(|w| w.set(on));
    WINDOW.store(on, Ordering::SeqCst);
}
fn counted() {
    if TRACING.with(|t| t.get()) {
        return;
    }
    if !WATCHING.with(|w| w.get()) {
        if WINDOW.load(Ordering::Relaxed) {
            ELSEWHERE.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    let n = COUNT.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    if n == 1 {
        TRACING.with(|t| t.set(true));
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        *FIRST.lock().unwrap() = Some(format!("thread {thread}:\n{trace}"));
        TRACING.with(|t| t.set(false));
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        counted();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        counted();
        unsafe { System.realloc(p, layout, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        counted();
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

const RATE: u32 = 48000;

/// An attitude with every attitude block, keyed by `key`.
fn everything(key: &str, k: usize) -> String {
    format!(
        r#"{{"format": "note.character/1", "field": "attitude", "id": "everything", "name": "Everything",
        "description": "every attitude block", "words": ["test"],
        "chain": [
          {{"type": "eq", "bands": [{{"shape": "highpass", "slope": 24, "frequency": 40}}, {{"shape": "peak", "gain_db": "2 * x"}}]}},
          {{"type": "dynamic_eq", "key": {key}, "bands": [{{"shape": "peak", "frequency": 2500, "threshold_db": -40}}]}},
          {{"type": "compressor", "key": {key}, "threshold_db": "-20 - 10 * y", "ratio": 4}},
          {{"type": "compressor", "key": "notes", "threshold_db": -30, "ratio": 4}},
          {{"type": "saturation", "curve": "tube", "oversampling": {}, "mix": 0.8}},
          {{"type": "tape", "age": "0.5 * x", "hiss_db": -72}},
          {{"type": "noise_floor", "crackle": 10, "hum_db": -80, "hiss_db": -80}},
          {{"type": "ensemble", "mix": 0.3}},
          {{"type": "chorus", "mix": 0.2}},
          {{"type": "width", "bass_mono": 120}},
          {{"type": "gain", "gain_db": -1}},
          {{"type": "limiter", "ceiling_db": "-1 - 3 * y"}}
        ]}}"#,
        [1, 2][k % 2]
    )
}
fn environment(k: usize) -> String {
    let ir: Vec<String> = (0..2400)
        .map(|i| {
            format!(
                "{:.5}",
                ((i as f64 * 0.31).sin()) * (-(i as f64) / 500.0).exp()
            )
        })
        .collect();
    let impulse = if k.is_multiple_of(2) {
        format!(
            r#",{{"type": "reverb", "algorithm": "impulse", "impulse": {{"rate": 44100, "left": [{}]}}, "mix": 0.2}}"#,
            ir.join(",")
        )
    } else {
        String::new()
    };
    format!(
        r#"{{"format": "note.character/1", "field": "environment", "id": "space", "name": "Space",
        "description": "every environment block", "words": ["test"],
        "chain": [
          {{"type": "delay", "time": "0.1 + 0.2 * x", "feedback": 0.4, "mix": 0.2}},
          {{"type": "reverb", "decay": "lerp(0.8, 3, y)", "modulation": 0.5, "mix": 0.3}}{impulse},
          {{"type": "width", "width": 1.2}},
          {{"type": "limiter", "release": 0.05}}
        ]}}"#
    )
}

#[test]
fn chains_swap_live_in_the_callback_without_allocating_or_freeing() {
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let mut set = InstrumentSet::new();
    let mut plans = Vec::new();
    let keys = ["\"self\"", "\"notes\"", "\"beat\"", "{\"track\": 1}"];
    for swap in 0..60usize {
        let id = format!("chain-{}", swap % 3);
        let base = ["glass", "rhodes", "ice"][swap % 3];
        let definition = bundled(base).unwrap().replacen(
            &format!("\"id\": \"{base}\""),
            &format!("\"id\": \"{id}\""),
            1,
        );
        let worn = apply_character(
            &definition,
            &everything(keys[swap % 4], swap),
            ApplyMode::Replace,
        )
        .unwrap();
        let placed = apply_character(&worn, &environment(swap), ApplyMode::Replace).unwrap();
        set.put(&id, &placed).unwrap();
        let compiled = set.custom(&id).unwrap().compiled();
        let noise: Vec<f64> = (0..compiled.noise_frames(f64::from(RATE)))
            .map(|i| ((i * 7 + swap) as f64 * 0.618_034).fract())
            .collect();
        plans.push(set.plan(&id, f64::from(RATE), &noise).unwrap());
    }
    let mut environments: Vec<_> = [
        "big-hall",
        "cathedral",
        "seventies-plate",
        "small-wood-room",
    ]
    .iter()
    .map(|id| {
        compile_character(character(id).unwrap())
            .unwrap()
            .prepare(f64::from(RATE), [0.5, 0.5], &NoFiles)
            .unwrap()
    })
    .collect();
    let controls = ["glass", "rhodes", "ice"].map(|base| {
        note_instrument::compile(bundled(base).unwrap())
            .unwrap()
            .default_controls()
    });
    let params = set
        .custom("chain-0")
        .unwrap()
        .compiled()
        .chain()
        .unwrap()
        .parameters()
        .len();
    let mut batches = (0..64).map(|i| {
        let mut s = ParamSet::default();
        for k in 0..6 {
            s.push((i * 5 + k * 11) % params, 0.1 * (k as f64));
        }
        s
    });
    // Full master racks (eight units), swapped in live, their values
    // moving and units switching on and off.
    let mut racks: Vec<_> = (0..6)
        .map(|k| {
            let mut units: Vec<note_instrument::rack::Unit> = Vec::new();
            for kind in ["phaser", "tape", "compressor", "plate", "chorus", "delay", "flanger", "spring"]
                .iter()
                .cycle()
                .skip(k)
                .take(8)
            {
                units.push(note_instrument::rack::new_unit(kind, units.iter().map(|u| u.id.as_str())).unwrap());
            }
            let rack = note_instrument::rack::compile_rack(&units).unwrap();
            rack.chain
                .as_ref()
                .unwrap()
                .prepare_values(f64::from(RATE), &rack.values(), &NoFiles)
                .unwrap()
        })
        .collect();
    let mut rack_layout = None::<u64>;
    let mut plans = plans.into_iter();
    let mut output = [0.0f32; BLOCK * 2];
    let mut current = [None::<u64>; 3];
    let mut held: Vec<(VoiceToken, u64)> = Vec::with_capacity(4096);
    let mut next_slot = 1u32;
    let mut voice_generation = 1u32;
    let (mut bound, mut started, mut loud, mut retired, mut params_applied, mut stale, mut waited) =
        (0, 0, 0, 0, 0, 0, 0);
    for block in 0..2400u64 {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(RATE);
        if block % 50 == 0 {
            if let Some(plan) = plans.next() {
                port.commands.install_plan(plan).unwrap();
            }
        }
        if block % 700 == 350 {
            port.commands
                .remove_plan((block / 700 % 3) as usize)
                .unwrap();
        }
        if block % 400 == 10 {
            port.commands
                .set_environment(0, environments.pop())
                .unwrap();
        }
        if block % 400 == 210 {
            if let Some(rack) = racks.pop() {
                port.commands
                    .set_rack(note_dsp::mixer::RackPlace::Master, block, Some(rack))
                    .unwrap();
                rack_layout = Some(block);
            }
        }
        if let (7, Some(layout)) = (block % 10, rack_layout) {
            let place = note_dsp::mixer::RackPlace::Master;
            let mut set = ParamSet::default();
            set.push((block % 20) as usize, 0.2 + 0.01 * (block % 7) as f64);
            port.commands
                .mixer(MixerControl::RackParams { place, layout, set })
                .unwrap();
            port.commands
                .mixer(MixerControl::RackEnabled {
                    place,
                    layout,
                    block: (block / 10 % 8) as u8,
                    on: block / 10 % 3 != 0,
                })
                .unwrap();
        }
        if block % 300 == 5 {
            let grid = BeatGrid::new(
                f64::from(RATE),
                80.0 + block as f64 / 30.0,
                (now * f64::from(RATE)).floor(),
            );
            port.commands.mixer(MixerControl::Beat(grid)).unwrap();
        }
        if block % 10 == 3 {
            for (slot, generation) in current.iter().enumerate() {
                if let (Some(generation), Some(set)) = (*generation, batches.next()) {
                    port.commands
                        .mixer(MixerControl::Chain {
                            slot,
                            generation,
                            set,
                        })
                        .unwrap();
                }
            }
        }
        if block % 4 == 0 {
            for (slot, generation) in current.iter().enumerate() {
                let Some(generation) = *generation else {
                    continue;
                };
                let token = VoiceToken {
                    slot: next_slot,
                    generation: voice_generation,
                };
                next_slot += 1;
                if next_slot > VOICES as u32 {
                    next_slot = 1;
                    voice_generation += 1;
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
                            destination: slot % 2,
                        },
                    })
                    .unwrap();
                held.push((token, block + 25));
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
            block <= *until + 300
        });
        watch(true);
        renderer.output(&mut output, 2, false);
        watch(false);
        retired += port.collect_retired_plans();
        while let Ok(pcm) = port.capture.pop() {
            loud += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 1e-3)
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
                    PlanStatus::Bound { .. } => {
                        bound += 1;
                        current[slot] = Some(generation);
                    }
                    PlanStatus::Removed => current[slot] = None,
                    PlanStatus::Pending => waited += 1,
                    PlanStatus::Refused(error) => panic!("refused plan: {error}"),
                },
                Ack::Mixer {
                    control: MixerControl::Chain { .. },
                    status,
                    ..
                } => match status {
                    Applied::Ok => params_applied += 1,
                    Applied::Stale => stale += 1,
                    Applied::Rejected => panic!("rejected chain parameters"),
                },
                Ack::Mixer {
                    control: MixerControl::Environment,
                    status,
                    ..
                } => assert_eq!(status, Applied::Ok),
                Ack::Command {
                    status: Applied::Ok,
                    message,
                    ..
                } if matches!(message.control, Control::StartCustom { .. }) => {
                    started += 1;
                }
                _ => {}
            }
        }
    }
    if let Some(first) = FIRST.lock().unwrap().take() {
        eprintln!("first allocation in the callback, {first}");
    }
    println!(
        "{} allocations by other threads while the callback ran (not the callback's)",
        ELSEWHERE.load(Ordering::SeqCst)
    );
    assert_eq!(allocations(), 0, "the callback allocated or freed");
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    println!("{bound} chained plans bound, {waited} waited, {started} notes, {params_applied} parameter batches ({stale} stale), {retired} retired values, {loud} loud samples");
    // Reverb and echo tails keep replaced buses draining, so swaps faster
    // than the tails make plans wait (and the waiting ones are replaced).
    assert!(
        bound >= 8
            && waited > 10
            && started > 200
            && params_applied > 20
            && retired >= 40
            && loud > 100_000
    );
    let _ = Field::Attitude;
}

/// A chained Glass, Rhodes or Ice definition `id` (variant `k`).
fn chained(id: &str, k: usize) -> String {
    let base = ["glass", "rhodes", "ice"][k % 3];
    let definition = bundled(base).unwrap().replacen(
        &format!("\"id\": \"{base}\""),
        &format!("\"id\": \"{id}\""),
        1,
    );
    let worn = apply_character(
        &definition,
        character("worn-cassette").unwrap(),
        ApplyMode::Replace,
    )
    .unwrap();
    apply_character(
        &worn,
        character(["big-hall", "seventies-plate", "small-wood-room"][k % 3]).unwrap(),
        ApplyMode::Replace,
    )
    .unwrap()
}

#[test]
fn another_thread_allocating_while_the_callback_runs_is_not_counted_against_it() {
    // What failed under load: the harness's own thread allocates while the
    // callback is watched. Only the callback's thread counts.
    let (mut renderer, _port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let noisy = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut made = 0usize;
            while !stop.load(Ordering::Relaxed) {
                made += std::hint::black_box(vec![0u8; 64]).len();
            }
            made
        })
    };
    let before = ELSEWHERE.load(Ordering::SeqCst);
    watch(true);
    for _ in 0..400 {
        renderer.output(&mut output, 2, false);
    }
    watch(false);
    stop.store(true, Ordering::Relaxed);
    assert!(noisy.join().unwrap() > 0);
    assert_eq!(allocations(), 0);
    assert!(
        ELSEWHERE.load(Ordering::SeqCst) > before,
        "the other thread did allocate meanwhile"
    );
}

#[test]
fn a_slow_consumer_never_makes_the_callback_allocate_or_free() {
    // 1. Blocks 0-799: the control side stops collecting retired plans and
    //    chains while a chained plan is published every block and song
    //    environments every 20. The return queue fills; plan and
    //    environment packets then wait, in order, instead of anything being
    //    dropped (freed) on the audio thread. No fault.
    // 2. Blocks 800-1199: it collects again; the waiting packets go through.
    // 3. From block 1200: it stops draining acknowledgments while mixer
    //    controls keep arriving, until the renderer faults on the full
    //    queue (it never drops work silently).
    // The callback neither allocates nor frees in any phase.
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let mut set = InstrumentSet::new();
    let mut plans = Vec::new();
    for k in 0..400usize {
        let id = format!("slow-{}", k % 3);
        set.put(&id, &chained(&id, k)).unwrap();
        let compiled = set.custom(&id).unwrap().compiled();
        let noise: Vec<f64> = (0..compiled.noise_frames(f64::from(RATE)))
            .map(|i| (i as f64 * 0.618_034).fract())
            .collect();
        plans.push(set.plan(&id, f64::from(RATE), &noise).unwrap());
    }
    let mut environments = (0..60)
        .map(|k| {
            compile_character(character(["cathedral", "big-hall"][k % 2]).unwrap())
                .unwrap()
                .prepare(f64::from(RATE), [0.5, 0.5], &NoFiles)
                .unwrap()
        })
        .collect::<Vec<_>>()
        .into_iter();
    let mut plans = plans.into_iter();
    let mut output = [0.0f32; BLOCK * 2];
    let (mut bound_starving, mut bound_after, mut collected) = (0, 0, 0);
    let mut held_back = 0;
    for block in 0..1700u64 {
        if block < 1200 {
            if let Some(plan) = plans.next() {
                if let Err(plan) = port.commands.install_plan(plan) {
                    held_back += 1;
                    drop(plan);
                }
            }
            if block % 20 == 0 {
                if let Some(environment) = environments.next() {
                    let _ = port.commands.set_environment(0, Some(environment));
                }
            }
        } else {
            for _ in 0..30 {
                let _ = port.commands.mixer(MixerControl::Beat(BeatGrid::new(
                    f64::from(RATE),
                    100.0,
                    0.0,
                )));
            }
        }
        watch(true);
        renderer.output(&mut output, 2, false);
        watch(false);
        while port.capture.pop().is_ok() {}
        if block >= 800 {
            collected += port.collect_retired_plans();
        }
        if block < 1200 {
            while let Ok(ack) = port.acknowledgments.pop() {
                if let Ack::Plan {
                    status: PlanStatus::Bound { .. },
                    ..
                } = ack
                {
                    if block < 800 {
                        bound_starving += 1;
                    } else {
                        bound_after += 1;
                    }
                }
            }
        }
        if block == 799 {
            assert_eq!(
                port.shared.fault.load(Ordering::Acquire),
                0,
                "no fault while returns back up"
            );
            assert_eq!(
                allocations(),
                0,
                "starved returns: the callback allocated or freed"
            );
        }
        if block == 1199 {
            assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    assert_eq!(allocations(), 0, "the callback allocated or freed");
    // The ack queue filled and the renderer faulted rather than drop one.
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 3);
    collected += port.collect_retired_plans();
    println!(
        "{bound_starving} plans bound while returns were starved, {bound_after} after; \
         {collected} values collected; {held_back} plans refused by a full command queue"
    );
    // Plans bound until the custom buses were taken (their halls keep them
    // draining for seconds, so later plans wait); everything the callback
    // could not hand back while starved stayed with it and came back once
    // the control side collected again, none of it freed in the callback.
    assert!(bound_starving > 0);
    let _ = bound_after;
    assert!(collected >= 200, "{collected}");
}

/// Two tracks on one chained definition at different pads: track 0 plays
/// through the plan's bus (its chain at track 0's controls), track 1
/// through its own copy of the definition's head and chain on its sound
/// slot, which wakes with track 1's first voice. Notes on both tracks,
/// parameter batches to both chains, the copy replaced live and taken
/// away under sounding notes: the callback neither allocates nor frees,
/// and both tracks sound.
#[test]
fn two_tracks_on_one_definition_play_their_own_chains_without_allocating() {
    use note_audio_render::TrackSound;
    use note_instrument::ChainControls;
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let rate = f64::from(RATE);
    let mut set = InstrumentSet::new();
    set.put("pad", &chained("pad", 0)).unwrap();
    let compiled = set.custom("pad").unwrap().compiled().clone();
    let chain = compiled.chain().unwrap().clone();
    let noise: Vec<f64> = (0..compiled.noise_frames(rate))
        .map(|i| (i as f64 * 0.618_034).fract())
        .collect();
    port.commands
        .install_plan(set.plan("pad", rate, &noise).unwrap())
        .unwrap();
    // Track 1's own copies, prepared here (the host's control thread) at
    // its controls: its first, and the one that replaces it.
    let copies: Vec<_> = (0..2)
        .map(|k| {
            let mut controls = ChainControls::new(&chain, rate);
            controls.set_macros(&chain, [0.2 + 0.5 * k as f64; note_instrument::MAX_MACROS]);
            let mut sets = 0;
            controls.take_updates(|_| sets += 1);
            chain
                .prepare_values(rate, controls.values(), &NoFiles)
                .unwrap()
        })
        .collect();
    let mut copies = copies.into_iter();
    let copy = |chain: Option<Box<note_dsp::chain::Chain>>, layout| TrackSound {
        profile: compiled.bus_profile(),
        voices: chain.is_some(),
        wake_on_voice: true,
        layout,
        chain,
    };
    let params = chain.parameters().len();
    let batch = |i: usize| {
        let mut s = ParamSet::default();
        for k in 0..4 {
            s.push((i * 7 + k * 5) % params, 0.15 * k as f64);
        }
        s
    };
    let controls = note_instrument::compile(bundled("glass").unwrap())
        .unwrap()
        .default_controls();
    let mut output = [0.0f32; BLOCK * 2];
    let mut generation = None;
    let mut next_slot = 1u32;
    let mut held: Vec<(VoiceToken, u64)> = Vec::with_capacity(4096);
    let (mut track_params, mut slots_applied, mut loud) = (0, 0, 0);
    let mut track_loud = [0usize; 2];
    for block in 0..1600u64 {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / rate;
        match block {
            5 => port
                .commands
                .set_track_sound(1, copy(copies.next(), 1))
                .unwrap(),
            700 => port
                .commands
                .set_track_sound(1, copy(copies.next(), 2))
                .unwrap(),
            1300 => port.commands.set_track_sound(1, copy(None, 0)).unwrap(),
            _ => {}
        }
        if let Some(generation) = generation {
            if block % 10 == 3 {
                port.commands
                    .mixer(MixerControl::Chain {
                        slot: 0,
                        generation,
                        set: batch(block as usize),
                    })
                    .unwrap();
                let layout = if block < 700 { 1 } else { 2 };
                port.commands
                    .mixer(MixerControl::TrackParams {
                        track: 1,
                        layout,
                        set: batch(block as usize + 3),
                    })
                    .unwrap();
            }
            // Track 1 first plays at block 40: until then its copy is cold.
            if block % 6 == 0 && (block >= 40 || block % 12 == 0) {
                for destination in [0usize, 1] {
                    if destination == 1 && block < 40 {
                        continue;
                    }
                    let token = VoiceToken {
                        slot: next_slot,
                        generation: 1 + (block / 1000) as u32,
                    };
                    next_slot = next_slot % VOICES as u32 + 1;
                    if held.iter().any(|(t, _)| t.slot == token.slot) {
                        continue;
                    }
                    port.commands
                        .push(Message {
                            token,
                            control: Control::StartCustom {
                                slot: 0,
                                generation,
                                params: VoiceParams {
                                    midi: 50.0 + (block % 19) as f64 + 12.0 * destination as f64,
                                    velocity: 0.7,
                                    start_time: now + 0.02,
                                    ..VoiceParams::default()
                                },
                                controls,
                                adjust: note_instrument::PadAdjust::NONE,
                                pending: false,
                                destination,
                            },
                        })
                        .unwrap();
                    held.push((token, block + 20));
                }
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
            block <= *until + 300
        });
        watch(true);
        renderer.output(&mut output, 2, false);
        watch(false);
        port.collect_retired_plans();
        while let Ok(pcm) = port.capture.pop() {
            loud += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 1e-3)
                .count();
            if let Some(meters) = pcm.meters {
                for (t, n) in track_loud.iter_mut().enumerate() {
                    *n += usize::from(meters.strips[t].peak > -60.0);
                }
            }
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    generation: g,
                    status: PlanStatus::Bound { .. },
                    ..
                } => generation = Some(g),
                Ack::Mixer {
                    control: MixerControl::TrackParams { .. },
                    status: Applied::Ok,
                    ..
                } => track_params += 1,
                Ack::Mixer {
                    control: MixerControl::InputChain { .. },
                    status,
                    ..
                } => {
                    assert_eq!(status, Applied::Ok);
                    slots_applied += 1;
                }
                _ => {}
            }
        }
        if block == 2 {
            port.shared.meters_requested.store(true, Ordering::Release);
        }
    }
    if let Some(first) = FIRST.lock().unwrap().take() {
        eprintln!("first allocation in the callback, {first}");
    }
    assert_eq!(allocations(), 0, "the callback allocated or freed");
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    println!(
        "{slots_applied} slot packets, {track_params} batches on track 1's own chain, \
         {loud} loud samples, per-track loud meter frames {track_loud:?}"
    );
    assert_eq!(slots_applied, 3);
    assert!(track_params > 50, "{track_params}");
    assert!(loud > 50_000, "{loud}");
    assert!(track_loud.iter().all(|n| *n > 20), "{track_loud:?}");
}
