//! The resonator piano voice on the audio thread: strike, render (with
//! culling), release, restrike and stop never allocate or free.
#[path = "golden/resonator_piano.rs"]
mod golden;
use golden::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Counter;
thread_local! {
    /// Watch only the test's own thread: the harness allocates on others.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}
/// Set while the calling thread is watched.
struct Watch;
impl Watch {
    fn store(&self, on: bool, _: Ordering) {
        WATCHING.with(|w| w.set(on));
    }
    fn load(&self, _: Ordering) -> bool {
        WATCHING.try_with(|w| w.get()).unwrap_or(false)
    }
}
static WATCH: Watch = Watch;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCH.load(Ordering::Relaxed) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
/// The counters are process-wide: the tests take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn strike_render_cull_release_restrike_and_stop_never_allocate_or_free() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // With the attack: the pulse, the body modes and the noise bands.
    let tables = knock_tables();
    // Voices live in a preallocated pool, as a host would keep them.
    let mut voices: Vec<Voice> = (0..8).map(|_| Voice::new(48000.0).unwrap()).collect();
    let mut block = [0.0f32; 128];
    let mut energy = 0.0f64;
    let mut culled = false;
    WATCH.store(true, Ordering::SeqCst);
    for b in 0..1500 {
        if b % 100 == 0 {
            for (i, v) in voices.iter_mut().enumerate() {
                let key = [28u8, 60, 96, 61][i % 4];
                v.start(&tables, key, 0.2 + 0.1 * (i as f32));
            }
        }
        if b % 100 == 50 {
            voices[1].release(0.15);
            voices[5].stop();
        }
        block.fill(0.0);
        for v in &mut voices {
            let before = v.live_modes();
            v.render_add(&mut block);
            culled |= v.live_modes() < before;
        }
        energy += block
            .iter()
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
    }
    WATCH.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the audio path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the audio path");
    assert!(energy > 1.0, "the voices sounded");
    assert!(culled, "modes were culled under the floor");
}

#[test]
fn the_stereo_path_never_allocates_or_frees() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // With the image: panned modes in two states each, the knock per
    // channel, its own noise and its lag line.
    let tables = image_tables();
    let mut voices: Vec<Voice> = (0..8).map(|_| Voice::new(48000.0).unwrap()).collect();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut energy = (0.0f64, 0.0f64);
    let mut culled = false;
    ALLOCS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    for b in 0..1500 {
        if b % 100 == 0 {
            for (i, v) in voices.iter_mut().enumerate() {
                let key = [28u8, 60, 96, 61][i % 4];
                v.start(&tables, key, 0.2 + 0.1 * (i as f32));
            }
        }
        if b % 100 == 50 {
            voices[1].release(0.15);
            voices[5].stop();
        }
        left.fill(0.0);
        right.fill(0.0);
        for v in &mut voices {
            let before = v.live_modes();
            v.render_add_stereo(&mut left, &mut right);
            culled |= v.live_modes() < before;
        }
        energy.0 += left
            .iter()
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
        energy.1 += right
            .iter()
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
    }
    WATCH.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the stereo path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the stereo path");
    assert!(energy.0 > 1.0 && energy.1 > 1.0, "both channels sounded");
    assert!(culled, "modes were culled under the floor");
}

#[test]
fn the_longitudinal_paths_never_allocate_or_free() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Longitudinal motion: the slope, its square and the resonances, mono and stereo.
    let mono = with_longitudinal(&knock_tables());
    let stereo = with_longitudinal(&image_tables());
    let mut voices: Vec<Voice> = (0..8).map(|_| Voice::new(48000.0).unwrap()).collect();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = [0.0f32; 128];
    let mut energy = 0.0f64;
    ALLOCS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    for b in 0..1200 {
        if b % 100 == 0 {
            for (i, v) in voices.iter_mut().enumerate() {
                let key = [28u8, 60, 96, 28][i % 4];
                let t = if i % 2 == 0 { &mono } else { &stereo };
                v.start(t, key, 0.2 + 0.1 * (i as f32));
            }
        }
        if b % 100 == 50 {
            voices[1].release(0.15);
            voices[4].stop();
        }
        left.fill(0.0);
        right.fill(0.0);
        block.fill(0.0);
        for (i, v) in voices.iter_mut().enumerate() {
            if i % 3 == 0 {
                v.render_add(&mut block);
            } else {
                v.render_add_stereo(&mut left, &mut right);
            }
        }
        energy += left
            .iter()
            .chain(&right)
            .chain(&block)
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
    }
    WATCH.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the longitudinal path"
    );
    assert_eq!(
        FREES.load(Ordering::SeqCst),
        0,
        "frees on the longitudinal path"
    );
    assert!(energy > 1.0, "the voices sounded");
}

#[test]
fn the_arrival_paths_never_allocate_or_free() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Arrival: held modes arriving and rising one by one, the board's
    // late pulse, mono and stereo, restruck, damped and stopped while
    // modes are still to arrive, in blocks short and long.
    let mono = with_arrival(&with_longitudinal(&knock_tables()));
    let stereo = with_arrival(&with_longitudinal(&image_tables()));
    let mut voices: Vec<Voice> = (0..8).map(|_| Voice::new(48000.0).unwrap()).collect();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = [0.0f32; 128];
    let mut energy = 0.0f64;
    let mut culled = false;
    ALLOCS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    for b in 0..1500 {
        if b % 100 == 0 || b % 100 == 3 {
            for (i, v) in voices.iter_mut().enumerate() {
                let key = [28u8, 60, 96, 28][i % 4];
                let t = if i % 2 == 0 { &mono } else { &stereo };
                v.start(t, key, 0.2 + 0.1 * (i as f32));
            }
        }
        if b % 100 == 1 {
            voices[1].release(0.15);
            voices[4].stop();
        }
        let n = if b % 3 == 0 { 17 } else { 128 };
        left.fill(0.0);
        right.fill(0.0);
        block.fill(0.0);
        for (i, v) in voices.iter_mut().enumerate() {
            let before = v.live_modes();
            if i % 3 == 0 {
                v.render_add(&mut block[..n]);
            } else {
                v.render_add_stereo(&mut left[..n], &mut right[..n]);
            }
            culled |= v.live_modes() < before;
        }
        energy += left
            .iter()
            .chain(&right)
            .chain(&block)
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
    }
    WATCH.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the arrival path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the arrival path");
    assert!(energy > 1.0, "the voices sounded");
    assert!(culled, "modes were culled once they had all arrived");
}

#[test]
fn the_damper_paths_never_allocate_or_free() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Dampers: key ups landing the felt (stepping every pole, the bass buzzing),
    // the armed thump firing after its delay, mono and stereo; restruck,
    // released twice, damped and stopped mid-landing and while modes are
    // still to arrive, in blocks short and long.
    let mono = with_damper(&with_arrival(&with_longitudinal(&knock_tables())));
    let stereo = with_damper(&with_arrival(&with_longitudinal(&image_tables())));
    let mut voices: Vec<Voice> = (0..8).map(|_| Voice::new(48000.0).unwrap()).collect();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = [0.0f32; 128];
    let mut energy = 0.0f64;
    let mut culled = false;
    ALLOCS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    for b in 0..1500 {
        if b % 100 == 0 {
            for (i, v) in voices.iter_mut().enumerate() {
                let key = [28u8, 60, 96, 28][i % 4];
                let t = if i % 2 == 0 { &mono } else { &stereo };
                v.start(t, key, 0.2 + 0.1 * (i as f32));
            }
        }
        match b % 100 {
            // Before every mode has arrived, and mid-landing.
            1 => {
                voices[0].release(0.15);
                voices[1].release(0.15);
            }
            2 => {
                voices[1].release(0.15);
                voices[2].stop();
            }
            40 => {
                for v in voices.iter_mut().skip(3) {
                    v.release(0.15);
                }
            }
            41 => {
                let t = if b % 200 < 100 { &mono } else { &stereo };
                voices[3].start(t, 60, 0.7);
                voices[4].stop();
            }
            70 => voices[3].release(0.15),
            _ => {}
        }
        let n = if b % 3 == 0 { 17 } else { 128 };
        left.fill(0.0);
        right.fill(0.0);
        block.fill(0.0);
        for (i, v) in voices.iter_mut().enumerate() {
            let before = v.live_modes();
            if i % 3 == 0 {
                v.render_add(&mut block[..n]);
            } else {
                v.render_add_stereo(&mut left[..n], &mut right[..n]);
            }
            culled |= v.live_modes() < before;
        }
        energy += left
            .iter()
            .chain(&right)
            .chain(&block)
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>();
    }
    WATCH.store(false, Ordering::SeqCst);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the damper path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the damper path");
    assert!(energy > 1.0, "the voices sounded");
    assert!(culled, "damped modes were culled");
}
