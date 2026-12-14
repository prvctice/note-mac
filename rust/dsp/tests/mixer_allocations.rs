//! A real routed source engine and complete mixer advance on one continuous
//! sample clock. Preparation/destruction stay outside the watched render path.
use note_dsp::{
    biquad::Kind,
    convolver::{Convolver, Impulse, Prepared},
    instrument::Instrument,
    mixer::{Configuration, Mixer, Monitor},
    organ::Options,
    piano::Key,
    sample::Pcm,
    strip::{Band, Field, Parameters},
    Command, InstrumentEngine, VoiceId, VoiceParams,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Count;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;
#[test]
fn nine_sources_activation_controls_and_complete_room_tail_never_allocate_or_free() {
    let mut engine = InstrumentEngine::<16>::new(48000.0).unwrap();
    engine.prepare_ice().unwrap();
    engine.prepare_rhodes(&vec![0.5; 2880]).unwrap();
    engine.prepare_organ_destinations(3).unwrap();
    engine.prepare_routing(3).unwrap();
    for layer in [3, 7, 11, 15] {
        let left = (0..6000)
            .map(|i| (i as f32 * 0.071).sin() * 0.2)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let right = (0..6000)
            .map(|i| (i as f32 * 0.043).cos() * 0.1)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        engine
            .prepare_piano_sample(
                Key { root: 60, layer },
                Pcm::new(48000.0, left, Some(right)).unwrap(),
            )
            .unwrap();
    }
    let bands = [
        Band {
            kind: Kind::Lowshelf,
            frequency: 120.0,
            q: 1.0,
        },
        Band {
            kind: Kind::Peaking,
            frequency: 1000.0,
            q: 0.8,
        },
        Band {
            kind: Kind::Highshelf,
            frequency: 6000.0,
            q: 1.0,
        },
    ];
    let room =
        Convolver::new(Prepared::new(Impulse::room(48000.0, true).unwrap()).unwrap()).unwrap();
    let mut mixer = Mixer::new(
        Configuration {
            rate: 48000.0,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.35,
            monitor: Monitor {
                volume: 0.8,
                muted: true,
            },
        },
        room,
    )
    .unwrap();
    let mut peak = 0.0_f32;
    let mut final_tail = true;
    WATCH.with(|w| w.set(true));
    for strip in 0..3 {
        mixer.enable_meter(strip).unwrap();
    }
    for code in 0..9 {
        let instrument = Instrument::from_code(code).unwrap();
        let destination = code as usize % 3;
        let id = VoiceId(code + 1);
        let params = VoiceParams {
            midi: 60.0,
            velocity: 0.6,
            start_time: 0.012,
            ..Default::default()
        };
        let command = if instrument == Instrument::Organ {
            Command::StartOrgan {
                id,
                params,
                options: Options::default(),
                destination: Some(destination),
            }
        } else {
            Command::StartInstrument {
                id,
                instrument,
                params,
            }
        };
        engine.start_routed(command, destination).unwrap();
        mixer.activate(destination, instrument).unwrap();
    }
    for frame in 0..240000 {
        if frame == 4096 {
            mixer.set_strip(0, Field::Low, 9.0, 0.007).unwrap();
            mixer.set_strip(1, Field::Pan, -0.6, 0.007).unwrap();
            mixer.set_strip(2, Field::Mid, -6.0, 0.007).unwrap();
            mixer.set_reverb(0.7).unwrap();
        }
        if frame == 8192 {
            mixer.set_volume(0.6).unwrap();
            mixer.set_muted(false);
        }
        if frame == 16384 {
            for id in 1..=9 {
                engine
                    .command(Command::PitchBend {
                        id: VoiceId(id),
                        semitones: 1.5,
                    })
                    .unwrap();
            }
        }
        if frame == 32768 {
            for id in 1..=9 {
                engine
                    .command(Command::Release {
                        id: VoiceId(id),
                        at: None,
                    })
                    .unwrap();
            }
        }
        if frame == 72000 {
            for id in 1..=9 {
                engine.command(Command::Clean { id: VoiceId(id) }).unwrap();
            }
        }
        engine
            .render_routed(|destination, instrument, sample| {
                mixer.add(destination, instrument, sample).unwrap()
            })
            .unwrap();
        let taps = mixer.process([0.0; 2], [0.0; 2]).unwrap();
        if frame % 2400 == 0 {
            for strip in 0..3 {
                let r = mixer.meter(strip).unwrap();
                assert!(!r.peak.is_nan() && !r.rms.is_nan());
            }
        }
        assert!(taps
            .pre_master
            .into_iter()
            .chain(taps.monitor)
            .all(f32::is_finite));
        peak = peak
            .max(taps.pre_master[0].abs())
            .max(taps.pre_master[1].abs());
        if frame >= 240000 - 128 {
            final_tail &= taps.pre_master == [0.0; 2];
        }
    }
    WATCH.with(|w| w.set(false));
    assert!(peak > 0.01);
    assert!(final_tail);
    assert_eq!(engine.frame(), mixer.frame());
    assert_eq!(engine.active_voices(), 0);
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(FREES.load(Ordering::SeqCst), 0);
}
