use note_dsp::{
    instrument::Instrument,
    piano::{Bindings, Key, PreparedSample, SampleToken},
    sample::Pcm,
    Command, Error, InstrumentEngine, VoiceId, VoiceParams,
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
fn prepared(slot: u16, generation: u32, layer: u8) -> PreparedSample {
    PreparedSample {
        token: SampleToken { slot, generation },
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
fn runtime_transfer_attach_eviction_rejection_and_delayed_resource_return_allocate_and_free_nothing(
) {
    let mut e = InstrumentEngine::<4>::new(48000.0).unwrap();
    e.prepare_piano_resources().unwrap();
    let mut prepared = [
        Some(prepared(1, 1, 7)),
        Some(prepared(2, 1, 11)),
        Some(prepared(3, 1, 7)),
        Some(prepared(4, 1, 11)),
        Some(prepared(1, 2, 3)),
        Some(prepared(1, 1, 15)),
    ];
    let old = Bindings([
        Some(SampleToken {
            slot: 1,
            generation: 1,
        }),
        Some(SampleToken {
            slot: 2,
            generation: 1,
        }),
    ]);
    let new = Bindings([
        Some(SampleToken {
            slot: 3,
            generation: 1,
        }),
        Some(SampleToken {
            slot: 4,
            generation: 1,
        }),
    ]);
    let mut returned: [Option<PreparedSample>; 5] = std::array::from_fn(|_| None);
    let mut rejected = None;
    let mut left = [0.0; 128];
    let mut right = left;
    let mut energy = 0.0;
    WATCH.with(|w| w.set(true));
    for block in 0..100 {
        if block == 0 {
            // The clock is already running when these owned buffers arrive.
            e.process(&mut left, &mut right).unwrap();
            for p in &mut prepared[..2] {
                e.install_piano_sample(p.take().unwrap()).unwrap();
            }
            e.command(Command::StartPendingPiano {
                id: VoiceId(1),
                instrument: Instrument::Piano,
                params: VoiceParams {
                    start_time: e.current_time() + 0.012,
                    velocity: 0.5,
                    ..Default::default()
                },
            })
            .unwrap();
        }
        if block == 4 {
            e.command(Command::PitchBend {
                id: VoiceId(1),
                semitones: 1.5,
            })
            .unwrap();
            e.command(Command::Volume {
                id: VoiceId(1),
                value: 0.4,
            })
            .unwrap();
        }
        if block == 8 {
            assert!(e.attach_piano_sources(VoiceId(1), old).unwrap());
        }
        if block == 10 {
            for token in old.0.into_iter().flatten() {
                e.evict_piano_sample(token).unwrap();
                e.retire_piano_sample(token).unwrap();
            }
            for p in &mut prepared[2..4] {
                e.install_piano_sample(p.take().unwrap()).unwrap();
            }
            assert!(e.take_retired_piano_sample().is_none());
        }
        if block == 12 {
            e.command(Command::StartPendingPiano {
                id: VoiceId(2),
                instrument: Instrument::Felt,
                params: VoiceParams {
                    start_time: e.current_time() + 0.012,
                    velocity: 0.5,
                    ..Default::default()
                },
            })
            .unwrap();
            assert!(e.attach_piano_sources(VoiceId(2), new).unwrap());
        }
        if block == 14 {
            e.command(Command::StartPendingPiano {
                id: VoiceId(3),
                instrument: Instrument::Piano,
                params: VoiceParams {
                    start_time: e.current_time() + 0.012,
                    velocity: 0.5,
                    ..Default::default()
                },
            })
            .unwrap();
            e.command(Command::Release {
                id: VoiceId(3),
                at: None,
            })
            .unwrap();
            assert!(!e.attach_piano_sources(VoiceId(3), new).unwrap());
        }
        if block == 20 {
            e.command(Command::Stop { id: VoiceId(1) }).unwrap();
        }
        if block == 30 {
            e.command(Command::Clean { id: VoiceId(1) }).unwrap();
            e.command(Command::Clean { id: VoiceId(3) }).unwrap();
        }
        if block == 39 {
            assert_eq!(e.piano_resource_residency().owned, 4);
        }
        if block == 40 {
            // Simulate a full return queue until now. Retired PCM stays in the
            // bank; once space exists, move it without destruction on callback.
            for slot in &mut returned[..2] {
                *slot = Some(e.take_retired_piano_sample().unwrap());
            }
            e.install_piano_sample(prepared[4].take().unwrap()).unwrap();
            assert_eq!(
                e.evict_piano_sample(old.0[0].unwrap()),
                Err(Error::NotPrepared)
            );
            rejected = Some(
                e.install_piano_sample(prepared[5].take().unwrap())
                    .unwrap_err(),
            );
        }
        if block == 50 {
            e.command(Command::Clean { id: VoiceId(2) }).unwrap();
            for token in new.0.into_iter().flatten() {
                e.retire_piano_sample(token).unwrap();
            }
            e.retire_piano_sample(SampleToken {
                slot: 1,
                generation: 2,
            })
            .unwrap();
        }
        if block == 60 {
            for slot in &mut returned[2..] {
                *slot = Some(e.take_retired_piano_sample().unwrap());
            }
        }
        e.process(&mut left, &mut right).unwrap();
        for sample in left.iter().chain(right.iter()) {
            assert!(sample.is_finite());
            energy += sample * sample;
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert_eq!(e.piano_resource_residency().owned, 0);
    assert_eq!(e.active_voices(), 0);
    assert!(energy > 0.1);
    assert!(returned.iter().all(Option::is_some));
    assert!(rejected.is_some());
}
