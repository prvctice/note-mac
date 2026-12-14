//! Note start through a compiled definition does not allocate.
mod common;
use note_dsp::piano::{Key, LAYERS};
use note_dsp::sample::Pcm;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, compile};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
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
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[test]
fn profile_evaluation_and_voice_start_do_not_allocate() {
    let defs = ["glass", "waves", "wurlitzer", "vibraphone"]
        .map(|id| compile(bundled(id).unwrap()).unwrap());
    let mut engine = InstrumentEngine::<32>::new(48000.0).unwrap();
    engine.prepare_waveforms().unwrap();
    let controls = defs.each_ref().map(|def| def.default_controls());
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    WATCH.with(|w| w.set(true));
    for i in 0..24u32 {
        let def = &defs[i as usize % 4];
        let params = VoiceParams {
            midi: 36.0 + i as f64 * 3.0,
            velocity: 0.3 + i as f64 * 0.02,
            start_time: engine.current_time(),
            ..VoiceParams::default()
        };
        let profile = def
            .profile(48000.0, &params, &controls[i as usize % 4])
            .unwrap();
        std::hint::black_box(profile);
        def.start(
            &mut engine,
            VoiceId(i + 1),
            params,
            &controls[i as usize % 4],
            common::on(def),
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
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);

    // Sampled: profile evaluation, cached and pending starts, attach. One
    // test function, because the counter is global to this test binary.
    let sampled = ["piano", "lofi"].map(|id| compile(bundled(id).unwrap()).unwrap());
    let mut engine = InstrumentEngine::<32>::new(48000.0).unwrap();
    for layer in LAYERS {
        let pcm = Pcm::new(48000.0, vec![0.1; 4096].into_boxed_slice(), None).unwrap();
        engine
            .prepare_piano_sample(Key { root: 60, layer }, pcm)
            .unwrap();
    }
    let controls = sampled.each_ref().map(|def| def.default_controls());
    WATCH.with(|w| w.set(true));
    for i in 0..16u32 {
        let k = i as usize % 2;
        let params = VoiceParams {
            midi: 59.0 + (i % 3) as f64,
            velocity: 0.1 + i as f64 * 0.05,
            start_time: engine.current_time(),
            ..VoiceParams::default()
        };
        let profile = sampled[k]
            .sampled_profile(48000.0, &params, &controls[k])
            .unwrap();
        std::hint::black_box(profile);
        if i % 4 == 3 {
            sampled[k]
                .start_pending(
                    &mut engine,
                    VoiceId(i + 1),
                    params,
                    &controls[k],
                    common::on(&sampled[k]),
                )
                .unwrap();
            engine.process(&mut left, &mut right).unwrap();
            assert!(engine.attach_cached_piano_sources(VoiceId(i + 1)).unwrap());
        } else {
            sampled[k]
                .start(
                    &mut engine,
                    VoiceId(i + 1),
                    params,
                    &controls[k],
                    common::on(&sampled[k]),
                )
                .unwrap();
        }
        engine.process(&mut left, &mut right).unwrap();
        if i >= 4 {
            engine
                .command(Command::Release {
                    id: VoiceId(i - 3),
                    at: None,
                })
                .unwrap();
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
}
