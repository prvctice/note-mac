//! Construction, initialization, rendering and live controls retain fixed state.
use note_dsp::{
    biquad::Kind,
    strip::{Band, Field, Parameters, Specification, Strip},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Count;
// Only the test's own thread is watched: the test harness's threads may
// allocate while the strip runs (under a loaded machine its timer and
// output threads did, and a process-wide flag counted them).
thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}
struct Watch;
impl Watch {
    fn load(&self, _: Ordering) -> bool {
        WATCHING.try_with(Cell::get).unwrap_or(false)
    }
    fn store(&self, on: bool, _: Ordering) {
        WATCHING.with(|w| w.set(on));
    }
}
static WATCH: Watch = Watch;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCH.load(Ordering::Relaxed) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;
#[test]
fn activation_live_eq_pan_and_gain_never_allocate_or_free() {
    let specification = Specification {
        bands: [
            Band {
                kind: Kind::Lowshelf,
                frequency: 120.0,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                frequency: 1000.0,
                q: 0.8,
            },
            Band {
                kind: Kind::Highshelf,
                frequency: 6000.0,
                q: 1.0,
            },
        ],
        pan: true,
    };
    WATCH.store(true, Ordering::SeqCst);
    let mut s = Strip::new_at(48000.0, specification, Parameters::default(), 8192).unwrap();
    s.initialize(Parameters {
        gain: 0.7,
        pan: -0.3,
        eq: [6.0, -3.0, 9.0],
        cut: 60.0,
    })
    .unwrap();
    let mut peak = 0.0_f32;
    for frame in 0..96000 {
        if frame % 1201 == 0 {
            let v = if frame % 2 == 0 { 1.0 } else { -1.0 };
            for (field, value) in [
                (Field::Gain, (1.0 + v) * 0.7),
                (Field::Pan, v),
                (Field::Low, v * 12.0),
                (Field::Mid, -v * 12.0),
                (Field::High, v * 6.0),
                (Field::LowCut, (1.0 + v) * 100.0),
            ] {
                s.set_target(field, value, 0.007).unwrap();
            }
        }
        let x = if frame < 48000 {
            (frame as f32 * 0.031).sin() * 0.3
        } else {
            0.0
        };
        let y = s.process([x, -x * 0.3]);
        peak = peak.max(y[0].abs()).max(y[1].abs());
    }
    WATCH.store(false, Ordering::SeqCst);
    assert!(peak > 0.01 && peak.is_finite());
    assert_eq!(s.frame(), 104192);
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
}
