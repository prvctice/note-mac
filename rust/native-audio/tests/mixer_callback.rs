//! Restore, live edits and atomic reset use the real bounded callback queue.
//! Device output is an in-memory buffer; no audio device is opened.
use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    strip::{Field, Parameters},
    RenderCommand, VoiceParams,
};
use note_native_audio::render::{Ack, Applied, Control, Message, MixerControl, Renderer, BLOCK, TRACKS};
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
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, layout, size)
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
#[test]
fn restore_live_controls_and_reset_never_allocate_or_free_in_the_callback() {
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let mut output = [0.0; BLOCK * 2];
    let mut edits = 0;
    let mut heard = false;
    let mut meter_reads = 0;
    WATCH.with(|w| w.set(true));
    for block in 0..220 {
        if [0, 60].contains(&block) {
            port.shared.meters_requested.store(true, Ordering::Release);
        }
        if block == 40 {
            port.shared.meters_requested.store(false, Ordering::Release);
        }
        if block == 5 {
            port.commands
                .mixer(MixerControl::Strips {
                    values: {
                        let mut strips = [Parameters::default(); TRACKS as usize + 1];
                        strips[0] = Parameters {
                            gain: 0.5,
                            pan: -0.2,
                            eq: [3.0, -1.0, 2.0],
                            cut: 0.0,
                        };
                        strips[TRACKS as usize].gain = 0.8;
                        strips
                    },
                    initial: true,
                })
                .unwrap();
        }
        if block == 6 {
            port.commands
                .mixer(MixerControl::Warm(Instrument::Rhodes))
                .unwrap();
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    control: Control::StartInstrument {
                        instrument: Instrument::Rhodes,
                        destination: 0,
                        params: VoiceParams {
                            midi: 60.0,
                            start_time: block as f64 * BLOCK as f64 / 48000.0 + 0.012,
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
        }
        if block == 40 {
            port.commands
                .mixer(MixerControl::Strip {
                    strip: 0,
                    field: Field::Low,
                    value: -6.0,
                })
                .unwrap();
        }
        if block == 60 {
            port.commands
                .mixer(MixerControl::Strips {
                    values: [Parameters::default(); TRACKS as usize + 1],
                    initial: false,
                })
                .unwrap();
        }
        if block == 80 {
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    control: Control::Render(RenderCommand::Disconnect),
                })
                .unwrap();
        }
        renderer.output(&mut output, 2, false);
        assert!(output.iter().all(|v| *v == 0.0));
        while let Ok(pcm) = port.capture.pop() {
            if let Some(frame) = pcm.meters {
                assert!(frame.frame > 0);
                meter_reads += 1;
            }
            heard |= pcm.left[..pcm.len].iter().any(|v| v.abs() > 0.0001);
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Mixer { status, .. } => {
                    assert_eq!(status, Applied::Ok);
                    edits += 1;
                }
                Ack::Command { status, .. } => assert_eq!(status, Applied::Ok),
                _ => {}
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert_eq!(edits, 4);
    assert!(heard);
    assert!(meter_reads > 0);
    assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
