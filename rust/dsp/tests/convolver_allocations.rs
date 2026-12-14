//! Streaming convolution must retain fixed storage under sustained input,
//! deferred tail jobs, silence and reset. No device or browser is opened.
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Count;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(pointer, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;
#[test]
fn dense_streaming_tail_jobs_and_reset_allocate_and_free_nothing() {
    let prepared = Prepared::new(Impulse::room(48000.0, true).unwrap()).unwrap();
    let mut c = Convolver::new(prepared).unwrap();
    let mut peak = 0.0_f32;
    WATCH.with(|w| w.set(true));
    for frame in 0..270000 {
        if frame == 190000 {
            c.reset();
        }
        let input = if frame < 150000 {
            [
                (frame as f32 * 0.037).sin() * 0.2,
                (frame as f32 * 0.071).sin() * 0.15,
            ]
        } else {
            [0.0; 2]
        };
        let output = c.process(input);
        peak = peak.max(output[0].abs()).max(output[1].abs());
    }
    WATCH.with(|w| w.set(false));
    assert!(peak > 0.0001 && peak.is_finite());
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
}
