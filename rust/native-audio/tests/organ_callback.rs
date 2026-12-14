//! Exercise native queue application and prepared cabinets under the callback
//! allocator guard, including silence, target changes and lease reuse.
use note_dsp::{
    live_timing::VoiceToken,
    organ::{Options, Registration},
    organ_cabinet::{Chorus, Speed},
    RenderCommand, VoiceParams,
};
use note_native_audio::render::{
    Ack, Applied, Control, Message, OrganControl, Renderer, BLOCK, VOICES,
};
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
fn native_organ_start_targets_detach_idle_restart_and_lease_reuse_have_no_callback_allocations_or_frees(
) {
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let mut output = [0.0; BLOCK * 2];
    let mut captured = 0;
    let mut organ_acks = 0;
    WATCH.with(|w| w.set(true));
    for block in 0..100 {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / 48000.0;
        if [0, 8, 40, 48].contains(&block) {
            port.commands
                .organ(OrganControl {
                    speed: Some(if block == 0 { Speed::Slow } else { Speed::Fast }),
                    chorus: Some(if block == 40 {
                        Chorus::Wide
                    } else {
                        Chorus::Warm
                    }),
                    requested_at: now,
                })
                .unwrap();
        }
        if block == 0 || block == 48 {
            for slot in 1..=VOICES as u32 {
                port.commands
                    .push(Message {
                        token: VoiceToken {
                            slot,
                            generation: if block == 0 { 1 } else { 2 },
                        },
                        control: Control::StartOrgan {
                            params: VoiceParams {
                                midi: 48.0 + f64::from(slot % 24),
                                start_time: now + 0.012,
                                ..Default::default()
                            },
                            options: Options {
                                registration: Registration::from_code(slot % 4).unwrap(),
                                percussion: slot % 2 == 0,
                            },
                            destination: (slot % 3) as usize,
                        },
                    })
                    .unwrap();
            }
        }
        if block == 20 || block == 70 {
            for slot in 1..=VOICES as u32 {
                port.commands
                    .push(Message {
                        token: VoiceToken {
                            slot,
                            generation: if block == 20 { 1 } else { 2 },
                        },
                        control: Control::Render(RenderCommand::Disconnect),
                    })
                    .unwrap();
            }
        }
        if block == 49 {
            // A delayed old generation cannot disconnect a replacement voice.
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
            captured += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 0.0001)
                .count();
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Organ { status, .. } => {
                    assert_eq!(status, Applied::Ok);
                    organ_acks += 1;
                }
                Ack::Command {
                    message, status, ..
                } => {
                    assert_eq!(
                        status,
                        if message.token
                            == (VoiceToken {
                                slot: 1,
                                generation: 1
                            })
                            && block == 49
                        {
                            Applied::Stale
                        } else {
                            Applied::Ok
                        }
                    );
                }
                _ => {}
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert_eq!(organ_acks, 4);
    assert!(captured > 100);
    assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
