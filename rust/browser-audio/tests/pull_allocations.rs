use note_browser_audio::{BrowserAudio, SampleStage};
use note_dsp::piano::Key;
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
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
fn command(h: &mut BrowserAudio, op: u32, fields: &[(usize, f64)]) {
    h.command.fill(0.0);
    h.command[0] = op as f64;
    for &(index, value) in fields {
        h.command[index] = value;
    }
    assert_eq!(h.submit(), 0);
}
#[test]
fn real_browser_pulls_and_input_buses_allocate_and_free_nothing() {
    let mut h = BrowserAudio::new(48000, 24064, vec![0.5; 2880]).unwrap();
    h.command[0] = 15.0;
    h.command[3] = 1.0;
    assert_eq!(h.submit(), 0);
    h.command[0] = 16.0;
    assert_eq!(h.submit(), 0);
    let mut samples = Vec::new();
    for layer in [7, 11] {
        let mut stage = SampleStage::new(Key { root: 60, layer }, 48000.0, 24000, 2).unwrap();
        stage.channel_mut(0).unwrap().fill(0.2);
        stage.channel_mut(1).unwrap().fill(-0.1);
        samples.push(stage.publish(&mut h).unwrap());
    }
    let now = 24064.0 / 48000.0;
    for kind in 0..9 {
        command(
            &mut h,
            0,
            &[
                (1, (kind + 1) as f64),
                (2, 1.0),
                (3, kind as f64),
                // Tracks 0 and 1, then the backing bus (destination `TRACKS`).
                (
                    4,
                    [0, 1, note_browser_audio::wire::MASTER_STRIP][kind % 3] as f64,
                ),
                (5, 60.0),
                (6, 0.6),
                (7, now + 0.012),
                (8, 0.8),
                (9, 1.0),
                (10, 0.5),
                (11, 0.016),
                (13, 1.0),
                (14, now),
            ],
        );
        if kind >= 7 {
            command(
                &mut h,
                9,
                &[
                    (1, (kind + 1) as f64),
                    (2, 1.0),
                    (3, samples[0].slot as f64),
                    (4, samples[0].generation as f64),
                    (5, samples[1].slot as f64),
                    (6, samples[1].generation as f64),
                ],
            );
        }
    }
    h.external.fill([0.1, -0.15]);
    h.monitor.fill([0.02, 0.03]);
    WATCH.with(|w| w.set(true));
    let mut frame = 24064;
    for block in 0..80 {
        if block == 20 {
            frame += 128;
            h.observe_suspension(note_dsp::click_route::ObservedSuspension {
                epoch: 1,
                frame,
                maximum_gap_frames: 128,
            })
            .unwrap();
        }
        if block == 40 {
            for slot in 1..=9 {
                command(&mut h, 8, &[(1, slot as f64), (2, 1.0)]);
            }
            for token in &samples {
                command(
                    &mut h,
                    18,
                    &[(1, token.slot as f64), (2, token.generation as f64)],
                );
            }
        }
        assert_eq!(h.pull(frame, 128), 0);
        frame += 128;
        while h.next_event() {}
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    let mut returned = 0;
    while h.collect_sample() {
        returned += 1;
    }
    assert_eq!(returned, 2);
}
