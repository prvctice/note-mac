//! A drum kit on the audio thread: evaluating a hit's profile (every pad,
//! with the host's offsets), starting it on a prepared engine (striking a
//! pool voice, choking earlier hits) and rendering never allocate or free.
use note_dsp::{Command, InstrumentEngine, Route, VoiceId, VoiceParams};
use note_instrument::{compile, PadAdjust, KITS};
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
fn hits_profiles_starts_chokes_and_renders_do_not_allocate() {
    let kits: Vec<_> = KITS.iter().map(|(_, j)| compile(j).unwrap()).collect();
    let mut engine = Box::new(InstrumentEngine::<32>::new(48000.0).unwrap());
    kits[0].prepare(&mut engine, &[]).unwrap();
    let controls: Vec<_> = kits.iter().map(|k| k.default_controls()).collect();
    let notes = [36.0, 42.0, 46.0, 38.0, 39.0, 41.0, 49.0, 56.0, 60.0];
    let adjust = PadAdjust {
        tune: 2.0,
        decay: -0.2,
        tone: 0.1,
        level_db: -3.0,
        // A sampled pad whose recording is not resident: the profile
        // carries the sample and the engine plays the kit's pad.
        sample: Some(note_dsp::piano::SampleToken {
            slot: 7,
            generation: 1,
        }),
        ..PadAdjust::NONE
    };
    let mut live = [0u32; 32];
    let mut count = 0usize;
    let mut sum = 0.0f32;
    WATCH.with(|w| w.set(true));
    for (next, step) in (1u32..).zip(0..400usize) {
        let kit = &kits[step % kits.len()];
        let c = &controls[step % kits.len()];
        let at = engine.current_time() + 0.001;
        let params = VoiceParams {
            midi: notes[step % notes.len()],
            velocity: 0.2 + 0.002 * step as f64,
            start_time: at,
            ..Default::default()
        };
        let _ = kit.percussion_profile_adjusted(48000.0, &params, c, &adjust);
        let _ = kit.voice_envelope(48000.0, &params, c, false);
        if count < live.len()
            && kit
                .start_pad(
                    &mut engine,
                    VoiceId(next),
                    params,
                    c,
                    &adjust,
                    Route::default(),
                )
                .is_ok()
        {
            live[count] = next;
            count += 1;
        }
        for _ in 0..256 {
            engine.render_routed(|_, _, s| sum += s[0]).unwrap();
        }
        // Clean ended voices in place, as a host does.
        let mut i = 0;
        while i < count {
            let id = VoiceId(live[i]);
            if engine.state(id).is_none_or(|s| s.source_ended || s.ended) {
                let _ = engine.command(Command::Clean { id });
                live[i] = live[count - 1];
                count -= 1;
            } else {
                i += 1;
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert!(sum.is_finite());
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
}
