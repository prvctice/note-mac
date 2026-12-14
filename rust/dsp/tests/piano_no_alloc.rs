use note_dsp::{
    instrument::{Instrument, InstrumentProfile},
    piano::Key,
    sample::Pcm,
    Command, InstrumentEngine, RenderCommand, VoiceId, VoiceParams,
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
fn prepared_piano_felt_and_glass_start_targets_envelopes_cleanup_and_slot_reuse_never_allocate_or_free(
) {
    let mut e = InstrumentEngine::<16>::new(48000.0).unwrap();
    for layer in [3, 7, 11, 15] {
        e.prepare_piano_sample(
            Key { root: 60, layer },
            Pcm::new(
                48000.0,
                (0..8192)
                    .map(|i| (i as f32 * 0.07).sin() * 0.1)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
                Some(
                    (0..8192)
                        .map(|i| (i as f32 * 0.04).cos() * 0.08)
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                ),
            )
            .unwrap(),
        )
        .unwrap();
    }
    let mut l = [0.0; 128];
    let mut r = l;
    let mut counts = [0; 16];
    let mut energy = 0.0;
    WATCH.with(|w| w.set(true));
    for block in 0..220 {
        if block == 0 || block == 100 {
            for id in 1..=16 {
                let instrument = if id % 3 == 0 {
                    Instrument::Glass
                } else if id % 2 == 0 {
                    Instrument::Felt
                } else {
                    Instrument::Piano
                };
                let params = VoiceParams {
                    start_time: e.current_time() + 0.012,
                    velocity: if id % 4 == 0 { 0.4375 } else { 0.5 },
                    ..Default::default()
                };
                counts[id as usize - 1] = InstrumentProfile::new(instrument, 48000.0, params)
                    .unwrap()
                    .mode_mask
                    .count_ones();
                e.command(Command::StartInstrument {
                    id: VoiceId(id),
                    instrument,
                    params,
                })
                .unwrap();
            }
        }
        if block == 8 || block == 108 {
            for id in 1..=16 {
                e.command(Command::PitchBend {
                    id: VoiceId(id),
                    semitones: 1.5,
                })
                .unwrap();
                e.command(Command::Volume {
                    id: VoiceId(id),
                    value: 0.4,
                })
                .unwrap();
            }
        }
        if block == 20 || block == 120 {
            for id in 1..=16 {
                e.command(Command::Release {
                    id: VoiceId(id),
                    at: None,
                })
                .unwrap();
            }
        }
        if block == 30 || block == 130 {
            for id in 1..=16 {
                e.command(Command::Stop { id: VoiceId(id) }).unwrap();
            }
        }
        if block == 60 || block == 160 {
            for id in 1..=16 {
                for mode in 0..counts[id as usize - 1] {
                    e.render_command(
                        VoiceId(id),
                        RenderCommand::CleanMode {
                            mode: mode as usize,
                        },
                    )
                    .unwrap();
                }
                e.render_command(VoiceId(id), RenderCommand::Disconnect)
                    .unwrap();
            }
        }
        e.process(&mut l, &mut r).unwrap();
        for v in l.iter().chain(r.iter()) {
            assert!(v.is_finite());
            energy += v * v;
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert!(energy > 1.0);
    assert_eq!(e.active_voices(), 0);
    assert_eq!(e.piano_residency(), (4, 8192 * 2 * 4 * 4));
}
