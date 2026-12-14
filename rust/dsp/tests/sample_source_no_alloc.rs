use note_dsp::sample::{Config, Pcm, Source};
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
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static FREE: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOC.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOC.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREE.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
#[test]
fn stereo_source_processing_target_changes_stop_and_natural_end_allocate_and_free_nothing() {
    let pcm = Pcm::new(
        48000.0,
        (0..4097)
            .map(|i| (i as f32 * 0.13).sin() * 0.3)
            .collect::<Vec<_>>()
            .into_boxed_slice(),
        Some(
            (0..4097)
                .map(|i| (i as f32 * 0.17).cos() * 0.2)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        ),
    )
    .unwrap();
    let mut source = Source::new(
        pcm.info(),
        44100.0,
        0,
        Config {
            start: 0.010013,
            offset: 0.004,
            playback_rate: 0.9438743126816935,
        },
    )
    .unwrap();
    let mut left = [0.0; 73];
    let mut right = left;
    let mut energy = 0.0;
    WATCH.with(|w| w.set(true));
    for block in 0..200 {
        if block == 8 {
            source.detune(150.0, 0.025).unwrap();
        }
        if block == 16 {
            source.detune(-100.0, 0.025).unwrap();
        }
        if block == 20 {
            source.stop(0.1).unwrap();
        }
        if block == 25 {
            source.stop(0.2).unwrap();
        }
        source.process(&pcm, &mut left, &mut right).unwrap();
        energy += left.iter().map(|v| v * v).sum::<f32>();
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOC.load(Ordering::SeqCst), 0);
    assert_eq!(FREE.load(Ordering::SeqCst), 0);
    assert!(energy > 1.0);
    assert!(source.ended_frame().is_some());
}
