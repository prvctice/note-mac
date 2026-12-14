//! Note start through a compiled tine or string definition (profile
//! evaluation, admission, the shared instrument scope) does not allocate.
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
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
fn tine_and_string_starts_do_not_allocate() {
    let rate = 48000.0;
    // The suite's Electric piano: the pickup, tonebar, damper and release
    // scale on the same path.
    for id in ["rhodes", "ice", "note-electric-piano"] {
        let def = compile(bundled(id).or(note_instrument::suite(id)).unwrap()).unwrap();
        let mut engine = InstrumentEngine::<16>::new(rate).unwrap();
        let uniforms: Vec<f64> = (0..def.noise_frames(rate))
            .map(|i| (i as f64 * 0.618_034).fract())
            .collect();
        def.prepare(&mut engine, &uniforms).unwrap();
        let controls = def.default_controls();
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        WATCH.with(|w| w.set(true));
        for i in 0..12u32 {
            let params = VoiceParams {
                midi: 36.0 + f64::from(i) * 5.0,
                velocity: 0.2 + f64::from(i) * 0.06,
                start_time: engine.current_time(),
                ..VoiceParams::default()
            };
            if id != "ice" {
                std::hint::black_box(def.tine_profile(rate, &params, &controls).unwrap());
            } else {
                std::hint::black_box(def.string_profiles(rate, &params, &controls).unwrap());
            }
            def.start(
                &mut engine,
                VoiceId(i + 1),
                params,
                &controls,
                common::on(&def),
            )
            .unwrap();
            engine.process(&mut left, &mut right).unwrap();
        }
        WATCH.with(|w| w.set(false));
        assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0, "{id}");
        assert!(left.iter().any(|s| s.abs() > 0.0), "{id}");
    }
}
