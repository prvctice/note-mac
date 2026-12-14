//! Exercise the complete callback lane, not only the portable click DSP.
use note_dsp::{
    click::ClickParams,
    click_route::{Command, Operation, Report},
    live_timing::VoiceToken,
};
use note_native_audio::render::{ClickAck, Renderer, BLOCK, CLICK_VOICES};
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
#[test]
fn starts_cancel_completion_and_monitor_mix_do_not_allocate_or_enter_dry_capture() {
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    let mut applied = 0;
    let mut retired = 0;
    WATCH.with(|w| w.set(true));
    for slot in 1..=CLICK_VOICES as u32 {
        port.click
            .commands
            .push(Command {
                sequence: slot as u64,
                token: VoiceToken {
                    slot,
                    generation: 1,
                },
                call_frame: 0,
                operation: Operation::Start(ClickParams {
                    at: 0.02,
                    accent: slot % 4 == 1,
                }),
            })
            .unwrap();
    }
    for block in 0..80 {
        if block == 1 {
            for slot in 1..=CLICK_VOICES as u32 / 2 {
                port.click
                    .commands
                    .push(Command {
                        sequence: CLICK_VOICES as u64 + slot as u64,
                        token: VoiceToken {
                            slot,
                            generation: 1,
                        },
                        call_frame: BLOCK as u64,
                        operation: Operation::Cancel,
                    })
                    .unwrap();
            }
        }
        renderer.output(&mut output, 2, true);
        while let Ok(pcm) = port.capture.pop() {
            assert!(pcm.left[..pcm.len]
                .iter()
                .chain(&pcm.right[..pcm.len])
                .all(|s| *s == 0.0));
        }
        while let Ok(ack) = port.click.reports.pop() {
            match ack {
                ClickAck::Report(Report::Applied { .. }) => applied += 1,
                ClickAck::Report(Report::Retired { .. }) => retired += 1,
                ClickAck::Report(Report::Started { .. }) => {}
                other => panic!("Unexpected click acknowledgment: {other:?}"),
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert_eq!(applied, CLICK_VOICES + CLICK_VOICES / 2);
    assert_eq!(retired, CLICK_VOICES);
    assert!(port.shared.device_nonzero.load(Ordering::Acquire) > 100);
    assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.click_active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
