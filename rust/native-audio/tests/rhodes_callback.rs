//! Includes queue application, prepared entropy-backed Rhodes, actual gain
//! publication and retirement. All preparation happens before the watch starts.
use note_dsp::{instrument::Instrument, live_timing::VoiceToken, RenderCommand, VoiceParams};
use note_native_audio::render::{Ack, Control, Message, Renderer, BLOCK, VOICES};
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
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, layout, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
#[test]
fn native_rhodes_callback_does_not_allocate_for_starts_effects_or_gain_publication() {
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let mut output = [0.0; BLOCK * 2];
    let mut captured = 0;
    WATCH.with(|w| w.set(true));
    for slot in 1..=VOICES as u32 {
        port.commands
            .push(Message {
                token: VoiceToken {
                    slot,
                    generation: 1,
                },
                control: Control::StartInstrument {
                    destination: 0,
                    instrument: if slot % 2 == 0 {
                        Instrument::Rhodes
                    } else {
                        Instrument::Glass
                    },
                    params: VoiceParams {
                        midi: 48.0 + f64::from(slot % 24),
                        start_time: 0.012,
                        ..VoiceParams::default()
                    },
                },
            })
            .unwrap();
    }
    for block in 0..180 {
        if block == 40 {
            for slot in (2..=VOICES as u32).step_by(2) {
                let token = VoiceToken {
                    slot,
                    generation: 1,
                };
                let now = port.shared.frame.load(Ordering::Acquire) as f64 / 48000.0;
                let held = f64::from(port.shared.rhodes_output_value(token).unwrap());
                port.commands
                    .push(Message {
                        token,
                        control: Control::Render(RenderCommand::ExponentialEnvelope {
                            at: now,
                            held,
                            duration: 0.006,
                        }),
                    })
                    .unwrap();
            }
        }
        if block == 48 {
            for slot in 1..=VOICES as u32 {
                port.commands
                    .push(Message {
                        token: VoiceToken {
                            slot,
                            generation: 1,
                        },
                        control: Control::Render(RenderCommand::Disconnect),
                    })
                    .unwrap();
            }
        }
        renderer.output(&mut output, 2, false);
        assert!(output.iter().all(|v| *v == 0.0));
        while let Ok(pcm) = port.capture.pop() {
            captured += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 0.0001)
                .count();
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            if let Ack::Command { status, .. } = ack {
                assert_eq!(status, note_native_audio::render::Applied::Ok);
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert!(captured > 100);
    assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
