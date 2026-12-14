//! The render/control paths must retain their fixed storage under signal,
//! parameter changes, silence and reset. No device or browser is opened.
use note_dsp::compressor::{Compressor, Parameters};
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
fn live_compression_parameter_changes_and_reset_allocate_and_free_nothing() {
    let mut c = Box::new(Compressor::new(48000.0, Parameters::SUITE).unwrap());
    let mut peak = 0.0_f32;
    WATCH.with(|w| w.set(true));
    for frame in 0..96000 {
        if frame == 123 {
            c.set_parameters(Parameters::RHODES).unwrap();
        }
        if frame == 48129 {
            c.set_parameters(Parameters::SUITE).unwrap();
        }
        if frame == 72000 {
            c.reset();
        }
        let x = if frame < 48000 {
            (frame as f32 * 0.031).sin() * 1.2
        } else {
            0.0
        };
        let output = c.process([x, -x * 0.1]);
        peak = peak.max(output[0].abs()).max(output[1].abs());
    }
    WATCH.with(|w| w.set(false));
    assert!(peak > 0.1 && peak.is_finite());
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
}
