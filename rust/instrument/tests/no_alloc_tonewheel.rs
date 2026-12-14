//! Tonewheel (Organ) note start through a compiled definition does not
//! allocate: profile evaluation, keyed starts into prepared cabinets and
//! rendering. One test function: the counter is global to this binary.
mod common;
use note_dsp::live_timing::VoiceToken;
use note_dsp::organ_keys::Keys;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, compile, KeyContext};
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
fn organ_profile_evaluation_and_keyed_starts_do_not_allocate() {
    let def = compile(bundled("organ").unwrap()).unwrap();
    let mut engine = InstrumentEngine::<32>::new(48000.0).unwrap();
    def.prepare_organ(&mut engine, 2, common::ORGAN_BUS)
        .unwrap();
    let registrations = ["original", "jazz", "gospel", "mellow"].map(|name| {
        let mut controls = def.default_controls();
        def.apply_variation(&mut controls, name).unwrap();
        controls
    });
    let mut keys = Keys::<32>::default();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    WATCH.with(|w| w.set(true));
    for i in 0..24u32 {
        let controls = &registrations[i as usize % 4];
        let token = VoiceToken {
            slot: i + 1,
            generation: 1,
        };
        let destination = i as usize % 2;
        let params = VoiceParams {
            midi: 36.0 + i as f64 * 3.0,
            start_time: engine.current_time(),
            ..VoiceParams::default()
        };
        let first_key = keys
            .insert(
                token,
                destination as u32,
                params.start_time,
                params.start_time,
            )
            .unwrap();
        let profile = def
            .organ_profile(48000.0, &params, controls, first_key)
            .unwrap();
        std::hint::black_box(profile);
        let key = KeyContext {
            first_key,
            destination: Some(destination),
            trigger: None,
        };
        def.start_keyed(
            &mut engine,
            VoiceId(i + 1),
            params,
            controls,
            key,
            common::keyed(&def, key),
        )
        .unwrap();
        engine.process(&mut left, &mut right).unwrap();
        if i >= 8 {
            let at = engine.current_time();
            engine
                .command(Command::Release {
                    id: VoiceId(i - 7),
                    at: Some(at),
                })
                .unwrap();
            let old = VoiceToken {
                slot: i - 7,
                generation: 1,
            };
            keys.release(old, at).unwrap();
        }
        if i >= 12 {
            engine
                .command(Command::Clean {
                    id: VoiceId(i - 11),
                })
                .unwrap();
            keys.remove(VoiceToken {
                slot: i - 11,
                generation: 1,
            });
        }
    }
    engine
        .command(Command::OrganSpeed {
            speed: note_instrument::compile::rotary_speed("fast").unwrap(),
        })
        .unwrap();
    engine.process(&mut left, &mut right).unwrap();
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
}
