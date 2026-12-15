//! Count heap traffic during first events, effect automation, voice stealing,
//! switching instruments, clearing tails and regular block processing.
use note_plugin::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counter;
thread_local! {
    static WATCH:Cell<bool> = const {Cell::new(false)};
}
static COUNT: AtomicUsize = AtomicUsize::new(0);
fn count() {
    if WATCH.with(Cell::get) {
        COUNT.fetch_add(1, Ordering::Relaxed);
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count();
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static ALLOC: Counter = Counter;

#[test]
fn rendering_never_allocates_or_frees() {
    let p = note_create(48_000.0);
    assert!(!p.is_null());
    let (mut l, mut r) = ([0.; 127], [0.; 127]);
    for i in 0..note_count() {
        WATCH.with(|w| w.set(true));
        unsafe {
            note_instrument(p, i);
            for j in 0..48 {
                note_event(p, 0x90, 36 + (j % 26), 64 + j);
                let x = j as f32 / 48.;
                note_controls(p, x, 1. - x, x, 1. - x, x);
                note_event(p, 0xe0, 0, j);
                note_event(p, 0xb0, 64, 127);
                note_render(p, l.as_mut_ptr(), r.as_mut_ptr(), 127);
                note_event(p, 0x80, 36 + (j % 26), 0);
            }
            note_event(p, 0xb0, 64, 0);
            note_event(p, 0xb0, 123, 0);
            note_event(p, 0xb0, 120, 0);
            note_reset(p);
        }
        WATCH.with(|w| w.set(false));
        assert_eq!(COUNT.load(Ordering::SeqCst), 0, "instrument {i}");
    }
    unsafe {
        note_destroy(p);
    }
}
