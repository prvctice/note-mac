use note_dsp::{
    instrument::Instrument,
    piano::{Burst, Key, Layer, Mechanics, Plan, SampledProfile},
    sample::Pcm,
    InstrumentEngine, RenderCommand, Route, VoiceId, VoiceParams,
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
/// A sampled voice with the piano action (hammer, dampers, damper felt,
/// placement): its starts, key-ups, damping to silence, the end it then
/// reports and its cleanup never allocate or free on the audio thread.
#[test]
fn sampled_voices_with_mechanics_strike_damp_and_end_without_allocating() {
    let mut e = InstrumentEngine::<16>::new(48000.0).unwrap();
    for layer in [3, 7] {
        e.prepare_piano_sample(
            Key { root: 60, layer },
            Pcm::new(
                48000.0,
                (0..96000)
                    .map(|i| (i as f32 * 0.07).sin() * 0.1)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
                Some(
                    (0..96000)
                        .map(|i| (i as f32 * 0.04).cos() * 0.08)
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                ),
            )
            .unwrap(),
        )
        .unwrap();
    }
    let profile = |seed: u32| SampledProfile {
        plan: Plan {
            root: 60,
            layers: [
                Layer {
                    velocity: 3,
                    gain: 0.8,
                },
                Layer {
                    velocity: 7,
                    gain: 0.6,
                },
            ],
            required: 2,
            playback_rate: 1.0,
            attack: 0.004,
            level: 0.7,
            release: 1.0,
            lowpass: 3000.0,
            body_gain: 1.5,
        },
        lowpass_q: 0.707,
        shelf_frequency: 220.0,
        shelf_q: 0.707,
        offset: 0.004,
        mechanics: Mechanics {
            hammer: Burst {
                level: 0.05,
                hz: 600.0,
                q: 0.9,
                decay: 0.012,
            },
            damper: 0.04,
            damper_noise: Burst {
                level: 0.02,
                hz: 300.0,
                q: 0.9,
                decay: 0.02,
            },
            width: 0.4,
            pan: 0.3,
            seed,
            align: 0.0015,
        },
    };
    let route = Route {
        destination: 0,
        bus: Instrument::Piano.into(),
    };
    let mut l = [0.0; 128];
    let mut r = l;
    let mut energy = 0.0;
    WATCH.with(|w| w.set(true));
    for block in 0..400 {
        if block == 0 || block == 200 {
            for id in 1..=12 {
                let params = VoiceParams {
                    start_time: e.current_time() + 0.003 * f64::from(id),
                    velocity: 0.5,
                    ..Default::default()
                };
                e.start_sampled(VoiceId(id), params, profile(id), false, route)
                    .unwrap();
            }
        }
        if block == 10 || block == 210 {
            let now = e.current_time();
            for id in 1..=12 {
                e.render_command(
                    VoiceId(id),
                    RenderCommand::Envelope {
                        at: now,
                        held: 0.7,
                        duration: 1.0,
                    },
                )
                .unwrap();
            }
        }
        e.process(&mut l, &mut r).unwrap();
        for v in l.iter().chain(r.iter()) {
            assert!(v.is_finite());
            energy += v * v;
        }
        if block == 199 || block == 399 {
            // The dampers took the strings to silence: the voices report
            // their sources ended, and the host cleans them.
            for id in 1..=12 {
                // 4 s of recording remain, yet the strings are damped.
                assert!(e.state(VoiceId(id)).unwrap().source_ended, "voice {id}");
                e.render_command(VoiceId(id), RenderCommand::Disconnect)
                    .unwrap();
            }
        }
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert!(energy > 0.1);
}
