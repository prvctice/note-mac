use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    piano::{Bindings, Key, PreparedSample, SampleToken},
    sample::Pcm,
    voice_control::{EndKind, Ending},
    RenderCommand, VoiceParams,
};
use note_native_audio::render::{
    Ack, Applied, Control, Message, OrganControl, Renderer, SampleOperation, BLOCK,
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
fn sample(token: SampleToken, layer: u8) -> PreparedSample {
    PreparedSample {
        token,
        key: Key { root: 60, layer },
        pcm: Pcm::new(
            48000.0,
            (0..4096)
                .map(|i| (i as f32 * 0.07).sin() * 0.2)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            Some(
                (0..4096)
                    .map(|i| (i as f32 * 0.03).cos() * 0.1)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            ),
        )
        .unwrap(),
    }
}
#[test]
fn sampled_native_handoffs_pending_controls_eviction_and_return_never_allocate_or_free_in_callback()
{
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let old = [
        port.commands.reserve_piano_sample().unwrap(),
        port.commands.reserve_piano_sample().unwrap(),
    ];
    let first = sample(old[0], 7);
    let pointer = first.pcm.channel(0).unwrap().as_ptr();
    let mut first = Some(first);
    let mut second = Some(sample(old[1], 11));
    let dummy = SampleToken {
        slot: 0,
        generation: 0,
    };
    let mut replacements = [Some(sample(dummy, 7)), Some(sample(dummy, 11))];
    let mut next = [dummy; 2];
    let mut rejected = None;
    let mut returned: [Option<PreparedSample>; 4] = std::array::from_fn(|_| None);
    let mut returns = 0;
    let mut output = [0.0; BLOCK * 2];
    let mut energy = 0.0;
    let mut stale = 0;
    let mut installed = 0;
    let mut source_ended = 0;
    WATCH.with(|w| w.set(true));
    let blocks =
        ((note_native_audio::render::DRAIN_SECONDS + 0.5) * 48000.0 / BLOCK as f64).ceil() as usize;
    for block in 0..blocks {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / 48000.0;
        if block == 0 {
            for _ in 0..port.commands.available() {
                port.commands
                    .organ(OrganControl {
                        speed: Some(note_dsp::organ_cabinet::Speed::Slow),
                        chorus: None,
                        requested_at: now,
                    })
                    .unwrap();
            }
            let r = port
                .commands
                .publish_piano_sample(first.take().unwrap())
                .unwrap_err();
            assert_eq!(r.error, note_dsp::Error::Capacity);
            assert_eq!(r.sample.pcm.channel(0).unwrap().as_ptr(), pointer);
            rejected = Some(r);
        }
        if block == 1 {
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    control: Control::StartPendingPiano {
                        destination: 0,
                        instrument: Instrument::Piano,
                        params: VoiceParams {
                            start_time: now + 0.012,
                            velocity: 0.4375,
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
        }
        if block == 6 {
            port.commands
                .publish_piano_sample(rejected.take().unwrap().sample)
                .unwrap();
            port.commands
                .publish_piano_sample(second.take().unwrap())
                .unwrap();
            assert!(!port.commands.release_piano_reservation(old[0]));
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    control: Control::AttachPiano {
                        bindings: Bindings(old.map(Some)),
                        semitones: 1.5,
                    },
                })
                .unwrap();
        }
        if block == 8 {
            port.commands.evict_piano_sample(old[0]).unwrap();
            for token in old {
                port.commands.retire_piano_sample(token).unwrap();
            }
        }
        if block == 35 {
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
        if block == 40 {
            for (i, p) in replacements.iter_mut().enumerate() {
                next[i] = port.commands.reserve_piano_sample().unwrap();
                p.as_mut().unwrap().token = next[i];
            }
            assert_eq!(next[0].slot, old[0].slot);
            assert!(next[0].generation > old[0].generation);
            assert_eq!(port.commands.retire_piano_sample(old[0]), Err(old[0]));
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 2,
                    },
                    control: Control::StartPendingPiano {
                        destination: 0,
                        instrument: Instrument::Felt,
                        params: VoiceParams {
                            start_time: now + 0.012,
                            velocity: 0.5,
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
        }
        if block == 44 {
            for p in &mut replacements {
                port.commands
                    .publish_piano_sample(p.take().unwrap())
                    .unwrap();
            }
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 2,
                    },
                    control: Control::AttachPiano {
                        bindings: Bindings(next.map(Some)),
                        semitones: -1.0,
                    },
                })
                .unwrap();
        }
        if block == 45 {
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
        if block == 46 {
            let token = VoiceToken {
                slot: 2,
                generation: 1,
            };
            let start = now + 0.012;
            port.commands
                .push(Message {
                    token,
                    control: Control::StartPendingPiano {
                        destination: 0,
                        instrument: Instrument::Piano,
                        params: VoiceParams {
                            start_time: start,
                            velocity: 0.5,
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
            port.commands
                .push(Message {
                    token,
                    control: Control::Envelope(Ending {
                        kind: EndKind::Release,
                        requested_at: now,
                        at: start,
                        held: 0.0,
                        duration: 0.3,
                    }),
                })
                .unwrap();
            port.commands
                .push(Message {
                    token,
                    control: Control::AttachPiano {
                        bindings: Bindings(next.map(Some)),
                        semitones: 0.0,
                    },
                })
                .unwrap();
        }
        if block == 50 {
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 2,
                    },
                    control: Control::Render(RenderCommand::Disconnect),
                })
                .unwrap();
            for token in next {
                port.commands.retire_piano_sample(token).unwrap();
            }
        }
        if block == 70 {
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 2,
                        generation: 1,
                    },
                    control: Control::Render(RenderCommand::Disconnect),
                })
                .unwrap();
        }
        renderer.output(&mut output, 2, false);
        assert!(output.iter().all(|v| *v == 0.0));
        while let Ok(pcm) = port.capture.pop() {
            for v in pcm.left[..pcm.len]
                .iter()
                .chain(pcm.right[..pcm.len].iter())
            {
                assert!(v.is_finite());
                energy += v * v;
                if (1..6).contains(&block) || block >= blocks - 2 {
                    assert_eq!(*v, 0.0);
                }
            }
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::PianoSample {
                    operation: SampleOperation::Install,
                    status,
                    ..
                } => {
                    assert_eq!(status, Applied::Ok);
                    installed += 1;
                }
                Ack::Command {
                    status: Applied::Stale,
                    ..
                } => stale += 1,
                Ack::Command { status, .. }
                | Ack::Organ { status, .. }
                | Ack::Mixer { status, .. }
                | Ack::PianoSample { status, .. } => assert_ne!(status, Applied::Rejected),
                Ack::SourceEnded { .. } => source_ended += 1,
                Ack::Retired(_) | Ack::Plan { .. } => {}
            }
        }
        // Keep returns queued until block 35, then retain returned ownership
        // locally. Credit reuse follows the actual handback, not a voice timer.
        if block >= 35 {
            while let Some(pcm) = port.take_returned_piano_sample() {
                assert!(returns < 4);
                returned[returns] = Some(pcm);
                returns += 1;
            }
        }
        if block == 34 {
            assert_eq!(port.commands.piano_sample_credits(), 2);
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert!(energy > 0.1);
    assert!(stale >= 1);
    assert!(source_ended >= 1);
    assert_eq!(installed, 4);
    assert_eq!(returns, 4);
    assert_eq!(port.commands.piano_sample_credits(), 0);
    assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.mixer_tail_frames.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    assert!(returned.iter().all(Option::is_some));
}
