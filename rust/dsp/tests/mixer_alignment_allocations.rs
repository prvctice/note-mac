//! The aligned mixer (desktop) on the audio thread: frames, live sound
//! swaps that re-pad, a song environment swap, a bus starting and stopping
//! (the target moving) and a bus reconfigured, none of which allocates or
//! frees. Chains are prepared before and retired after the watched span.
use note_dsp::{
    biquad::Kind as FilterKind,
    chain::{BlockSpec, Chain, ChainSpec, Field, Kind, SaturationCurve},
    compressor::Parameters as Compression,
    convolver::{Convolver, Impulse, Prepared},
    instrument::{input_bus, BusProfile, Instrument, COUNT},
    mixer::{Configuration, Mixer, Monitor, Options},
    strip::{Band, Parameters},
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

const RATE: f64 = 48000.0;

fn unity() -> BusProfile {
    BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: Compression {
            threshold: 0.0,
            knee: 0.0,
            ratio: 1.0,
            attack: 0.003,
            release: 0.25,
        },
        output_gain: 1.0,
    }
}
fn chain(environment: bool) -> Option<Box<Chain>> {
    let mut blocks = vec![
        BlockSpec::new(
            Kind::Saturation {
                curve: SaturationCurve::Tape,
                oversampling: 2,
            },
            Field::Attitude,
        ),
        BlockSpec::new(Kind::Limiter, Field::Attitude),
    ];
    if environment {
        blocks.push(BlockSpec::new(Kind::Reverb, Field::Environment));
    }
    Some(Box::new(
        Chain::prepare(&ChainSpec { blocks, seed: 3 }, RATE).unwrap(),
    ))
}

#[test]
fn aligned_frames_swaps_and_re_pads_never_allocate_or_free() {
    let band = |kind, frequency| Band {
        kind,
        frequency,
        q: 1.0,
    };
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let mut m = Mixer::new_with(
        Configuration {
            rate: RATE,
            frame: 0,
            bands: [
                band(FilterKind::Lowshelf, 120.0),
                band(FilterKind::Peaking, 1000.0),
                band(FilterKind::Highshelf, 6000.0),
            ],
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.3,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
        Options { aligned: true, limiter: true },
    )
    .unwrap();
    for track in 0..2 {
        m.configure_bus(input_bus(track), unity(), None).unwrap();
    }
    let glass = usize::from(Instrument::Glass);
    m.activate(0, glass).unwrap();
    m.activate(0, input_bus(0)).unwrap();
    m.activate(1, input_bus(1)).unwrap();
    // Everything the watched span hands in, and room for what it hands back.
    let mut chains: Vec<Option<Box<Chain>>> = (0..6).map(|i| chain(i % 3 == 2)).collect();
    let mut environment = Some(Box::new(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![BlockSpec::new(Kind::Reverb, Field::Environment)],
                seed: 4,
            },
            RATE,
        )
        .unwrap(),
    ));
    let mut retired: Vec<Option<Box<Chain>>> = Vec::with_capacity(64);
    let mut seed = 1u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
    };
    WATCH.with(|w| w.set(true));
    for f in 0..96_000usize {
        match f {
            4_000 => retired.push(
                m.set_sound(input_bus(0), unity(), chains[0].take())
                    .unwrap(),
            ),
            8_000 => retired.push(
                m.set_sound(
                    input_bus(0),
                    Instrument::Rhodes.bus_profile(),
                    chains[1].take(),
                )
                .unwrap(),
            ),
            12_000 => retired.push(
                m.set_sound(input_bus(1), unity(), chains[2].take())
                    .unwrap(),
            ),
            16_000 => retired.push(
                m.configure_bus(COUNT, Instrument::Glass.bus_profile(), chains[3].take())
                    .unwrap(),
            ),
            16_001 => m.warm(COUNT),
            24_000 => retired.push(m.set_environment(environment.take()).unwrap()),
            30_000 => m.deactivate(COUNT).unwrap(),
            34_000 => retired.push(
                m.set_sound(input_bus(0), unity(), chains[4].take())
                    .unwrap(),
            ),
            40_000 => retired.push(m.set_environment(None).unwrap()),
            44_000 => retired.push(m.take_chain(input_bus(1))),
            _ => {}
        }
        while let Some(c) = m.take_drained() {
            retired.push(Some(c));
        }
        if (f / 2000) % 2 == 0 {
            m.add(0, glass, [noise() * 0.3; 2]).unwrap();
            m.add(0, input_bus(0), [noise() * 0.3, noise() * 0.3])
                .unwrap();
            m.add(1, input_bus(1), [noise() * 0.3; 2]).unwrap();
        }
        let click = if f % 12_000 < 32 { 0.5 } else { 0.0 };
        let taps = m
            .process_with_monitor([noise() * 0.01; 2], [click; 2], [noise() * 0.01; 2])
            .unwrap();
        assert!(taps.monitor.iter().all(|x| x.is_finite()));
    }
    WATCH.with(|w| w.set(false));
    assert_eq!(
        (ALLOCS.load(Ordering::SeqCst), FREES.load(Ordering::SeqCst)),
        (0, 0)
    );
    assert!(retired.len() <= 64);
    drop(chains);
}
