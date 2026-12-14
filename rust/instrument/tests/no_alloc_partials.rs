//! String (partials), analog (ladder) and bowed voices start, follow their
//! live controls, play and release without allocating on the audio thread,
//! and what sixteen of them cost (printed).
mod common;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{compile, suite};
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
fn string_and_analog_voices_never_allocate_and_report_their_cost() {
    // The strings twice: low (as the others) and high, where their short
    // strings run at two and four times the rate.
    for (id, low) in [
        ("note-bass", 33.0),
        ("note-synth", 33.0),
        ("note-strings", 33.0),
        ("note-strings", 66.0),
    ] {
        let def = compile(suite(id).unwrap()).unwrap();
        let controls = def.default_controls();
        // The pad moved while the notes are held (the live fields).
        let mut moved = def.default_controls();
        def.set_macro(&mut moved, "pad_x", 0.9).unwrap();
        def.set_macro(&mut moved, "pad_y", 0.9).unwrap();
        let mut held = [VoiceParams::default(); 16];
        let mut engine = InstrumentEngine::<16>::new(48000.0).unwrap();
        def.prepare(&mut engine, &[]).unwrap();
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        let started = std::time::Instant::now();
        WATCH.with(|w| w.set(true));
        for i in 0..16u32 {
            let params = VoiceParams {
                midi: low + f64::from(i) * 2.0,
                velocity: 0.7,
                start_time: engine.current_time(),
                ..VoiceParams::default()
            };
            held[i as usize] = params;
            def.start(
                &mut engine,
                VoiceId(i + 1),
                params,
                &controls,
                common::on(&def),
            )
            .unwrap();
            engine.process(&mut l, &mut r).unwrap();
        }
        let blocks = (2.0 * 48000.0 / 128.0) as usize;
        for b in 0..blocks {
            if b == blocks / 4 {
                for i in 0..16u32 {
                    if let Some(values) =
                        def.live_values(48000.0, &held[i as usize], &moved).unwrap()
                    {
                        engine
                            .command(Command::Live {
                                id: VoiceId(i + 1),
                                values,
                            })
                            .unwrap();
                    }
                }
            }
            if b == blocks / 2 {
                for i in 0..16u32 {
                    engine
                        .command(Command::Release {
                            id: VoiceId(i + 1),
                            at: None,
                        })
                        .unwrap();
                }
            }
            engine.process(&mut l, &mut r).unwrap();
        }
        WATCH.with(|w| w.set(false));
        let seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "{id} (MIDI {low} up): 16 voices, 2 s of audio in {seconds:.3} s ({:.1}% of one core)",
            100.0 * seconds / 2.0
        );
        assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0, "{id}");
    }
}
