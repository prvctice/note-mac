use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::click::{ClickEngine, ClickId, ClickParams};
use note_dsp::instrument::Instrument;
use note_dsp::live_timing::LeasePool;
use note_dsp::organ_cabinet::{Cabinet, Chorus, Speed};
use note_dsp::organ_keys::Keys;
use note_dsp::waveform::{Oscillator, WaveTable, Waveform};
use note_dsp::waveshaper::{Curve, Kernel2x, Shaper2x, Shaper4x};
use note_dsp::{Command, GlassEngine, GlassParams, VoiceId};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
struct Counter;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
fn routed_block(engine: &mut GlassEngine<16>, left: &mut [f32], right: &mut [f32]) {
    for (left, right) in left.iter_mut().zip(right.iter_mut()) {
        let mut sum = [0.0_f32; 2];
        engine
            .render_routed(|destination, _, sample| {
                assert!(destination < 2);
                sum[0] += sample[0];
                sum[1] += sample[1];
            })
            .unwrap();
        *left = sum[0];
        *right = sum[1];
    }
}
#[test]
fn command_and_render_path_never_allocates() {
    let mut engine = GlassEngine::<16>::new(48000.0).unwrap();
    engine.prepare_ice().unwrap();
    engine.prepare_rhodes(&vec![0.5; 2880]).unwrap();
    engine.prepare_organ().unwrap();
    engine.prepare_organ_destinations(2).unwrap();
    engine.prepare_routing(2).unwrap();
    #[cfg(not(target_arch = "wasm32"))]
    let mut cache = note_dsp::track_render::TrackBlockCache::<16, 128>::new();
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    let mut leases = LeasePool::<16>::default();
    let mut tokens = [None; 16];
    let mut clicks = ClickEngine::<8>::new(48000.0).unwrap();
    let saw = WaveTable::new(Waveform::Sawtooth, 48000.0).unwrap();
    let triangle = WaveTable::new(Waveform::Triangle, 48000.0).unwrap();
    let mut oscillators = [Oscillator::new(0.0); 2];
    let kinds = [
        Kind::Lowpass,
        Kind::Highpass,
        Kind::Bandpass,
        Kind::Lowshelf,
        Kind::Highshelf,
        Kind::Peaking,
    ];
    let mut filters =
        kinds.map(|kind| Biquad::new(Coefficients::new(kind, 48000.0, 800.0, 0.6, -10.0).unwrap()));
    let mut cabinet = Cabinet::prepare(48000.0).unwrap();
    let mut keys = Keys::<16>::default();
    let cabinet_input = [0.01; 128];
    let mut cabinet_left = [0.0; 128];
    let mut cabinet_right = [0.0; 128];
    let curves = [Curve::tape(), Curve::rhodes()];
    let kernel = Kernel2x::new();
    let mut shapers = [Shaper2x::new(); 2];
    let guard = Curve::output_guard();
    let mut guards = [Shaper4x::new(); 2];
    WATCH.with(|w| w.set(true));
    cabinet.activate(0, Speed::Slow, Chorus::Off).unwrap();
    for id in 0..16 {
        tokens[id as usize] = leases.reserve();
        assert!(tokens[id as usize].is_some());
        keys.insert(tokens[id as usize].unwrap(), id % 2, 0.0, 0.0)
            .unwrap();
        engine
            .start_routed(
                Command::StartInstrument {
                    id: VoiceId(id),
                    instrument: match id % 6 {
                        0 => Instrument::Glass,
                        1 => Instrument::Wurlitzer,
                        2 => Instrument::Vibraphone,
                        3 => Instrument::Waves,
                        4 => Instrument::Ice,
                        _ => Instrument::Rhodes,
                    },
                    params: GlassParams {
                        midi: 48.0 + id as f64,
                        ..GlassParams::default()
                    },
                },
                id as usize % 2,
            )
            .unwrap();
    }
    for block in 0..600 {
        if block == 30 {
            cabinet.set_speed(Speed::Fast).unwrap();
            cabinet.set_chorus(Chorus::Wide).unwrap();
        }
        if block == 60 {
            cabinet.set_speed(Speed::Still).unwrap();
            cabinet.set_chorus(Chorus::Warm).unwrap();
        }
        cabinet
            .process(&cabinet_input, &mut cabinet_left, &mut cabinet_right)
            .unwrap();
        for frame in block * 128..(block + 1) * 128 {
            if frame % 16 == 0 {
                for (curve, shaper) in curves.iter().zip(&mut shapers) {
                    assert!(shaper
                        .process((frame % 127) as f32 / 127.0 - 0.5, curve, &kernel)
                        .is_finite());
                }
                for (ch, state) in guards.iter_mut().enumerate() {
                    assert!(state
                        .process(
                            (frame % 127) as f32 / 127.0 * (if ch == 0 { 2.0 } else { -3.0 }),
                            &guard,
                            &kernel
                        )
                        .is_finite());
                    if frame % 4096 == 0 {
                        state.reset();
                    }
                }
            }
            for (kind, filter) in kinds.into_iter().zip(&mut filters) {
                filter.retune(
                    Coefficients::new(kind, 48000.0, 400.0 + (frame % 1000) as f64, 0.6, -10.0)
                        .unwrap(),
                );
                assert!(filter
                    .process(if frame % 4096 == 0 { 0.7 } else { 0.0 })
                    .is_finite());
            }
            assert!(oscillators[0]
                .next(&saw, frame as u64, 261.6, block % 3 == 0)
                .is_finite());
            assert!(oscillators[1]
                .next(
                    &triangle,
                    frame as u64,
                    if block % 2 == 0 { 1.0 } else { -5.0 },
                    true
                )
                .is_finite());
        }
        if block == 100 || block == 200 {
            engine
                .resume_suspended_frame(engine.frame() + 256, 256)
                .unwrap();
        }
        if block == 40 {
            for id in 0..16 {
                engine
                    .command(Command::PitchBend {
                        id: VoiceId(id),
                        semitones: 1.5,
                    })
                    .unwrap();
            }
        }
        if block == 80 {
            for id in 0..16 {
                engine
                    .command(Command::Volume {
                        id: VoiceId(id),
                        value: 0.4,
                    })
                    .unwrap();
            }
        }
        if block == 120 {
            for id in 0..16 {
                engine
                    .command(Command::Release {
                        id: VoiceId(id),
                        at: None,
                    })
                    .unwrap();
            }
        }
        if block == 130 {
            for id in 0..16 {
                if id % 6 == 5 {
                    engine.command(Command::Stop { id: VoiceId(id) }).unwrap();
                } else {
                    engine
                        .stop_at(VoiceId(id), engine.current_time() - 0.001)
                        .unwrap();
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if block == 1 {
            assert_eq!(
                engine.prepare_track_block(&mut cache, 128, |jobs| {
                    for job in jobs {
                        job.render();
                    }
                }),
                2
            );
            for _ in 0..128 {
                engine
                    .render_cached_routed_voices(&cache, |_, _, _, _| {})
                    .unwrap();
            }
            continue;
        }
        if block % 2 == 0 {
            engine.process(&mut left, &mut right).unwrap();
        } else {
            routed_block(&mut engine, &mut left, &mut right);
        }
    }
    assert!(leases.reserve().is_none());
    for token in tokens.into_iter().flatten() {
        assert!(leases.retire(token));
        assert!(!leases.retire(token));
        let replacement = leases.reserve().unwrap();
        assert_ne!(replacement, token);
        assert!(!leases.retire(token));
        assert!(leases.retire(replacement));
    }
    for cycle in 0..32 {
        for id in 0..8 {
            clicks
                .start(
                    ClickId(id),
                    ClickParams {
                        at: clicks.current_time() + 0.012,
                        accent: id % 2 == 0,
                    },
                )
                .unwrap();
        }
        for block in 0..40 {
            if cycle % 2 == 0 && block == 2 {
                clicks.cancel(ClickId(0)).unwrap();
            }
            if cycle % 3 == 0 && block == 3 {
                clicks.cancel_all();
            }
            clicks.process(&mut left, &mut right).unwrap();
        }
        let mut ended = 0;
        while clicks.pop_ended().is_some() {
            ended += 1;
        }
        assert_eq!(ended, 8);
    }
    // Logical cleanup is explicit for Rhodes: its original output approaches
    // a nonzero floor and the host wall timer owns graph disconnection.
    assert_eq!(
        engine.active_voices(),
        2,
        "Only the two Rhodes graphs await their logical host cleanup."
    );
    for id in [5, 11] {
        engine.command(Command::Clean { id: VoiceId(id) }).unwrap();
    }
    for token in tokens.into_iter().flatten() {
        keys.release(token, 2.0).unwrap();
        keys.stop(token, 1.7).unwrap();
        assert!(keys.remove(token));
    }
    assert_eq!(keys.retained(), 0);
    for code in 0..4 {
        engine
            .command(Command::StartOrgan {
                id: VoiceId(20 + code),
                params: GlassParams {
                    start_time: engine.current_time(),
                    ..GlassParams::default()
                },
                options: note_dsp::organ::Options {
                    registration: note_dsp::organ::Registration::from_code(code).unwrap(),
                    percussion: code % 2 == 0,
                },
                destination: Some(code as usize % 2),
            })
            .unwrap();
    }
    for block in 0..100 {
        for code in 0..4 {
            let id = VoiceId(20 + code);
            if block == 1 {
                engine
                    .command(Command::PitchBend { id, semitones: 1.5 })
                    .unwrap();
            }
            if block == 2 {
                engine.command(Command::Volume { id, value: 0.4 }).unwrap();
            }
            if block == 30 {
                engine.command(Command::Release { id, at: None }).unwrap();
            }
            if block == 31 {
                engine.command(Command::Stop { id }).unwrap();
            }
        }
        routed_block(&mut engine, &mut left, &mut right);
    }
    for code in 0..4 {
        engine
            .command(Command::Clean {
                id: VoiceId(20 + code),
            })
            .unwrap();
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
    assert_eq!(engine.active_voices(), 0);
}
