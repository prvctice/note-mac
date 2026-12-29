//! Chains on the audio thread never allocate or free: swapping chains in
//! live under sound, every block running, parameter batches, the song
//! environment, beats and note keys. Preparation and the final drop of
//! retired chains stay outside the watched region.
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{Instrument, COUNT};
use note_dsp::mixer::{BeatGrid, Configuration, Lane, LaneScale, LaneTarget, Mixer, Monitor, VolumeProgram};
use note_dsp::strip::{Band, Parameters};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Count;
// Per thread: only the thread playing the audio thread's part counts.
// The harness's own threads allocate too (libtest's "running for over 60
// seconds" notice fires when a slow debug run passes a minute).
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn watching() -> bool {
    WATCH.with(|w| w.get())
}
fn watch(on: bool) {
    WATCH.with(|w| w.set(on));
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if watching() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if watching() {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if watching() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;

const RATE: f64 = 48000.0;

/// One of every block, keyed every way.
fn everything(seed: u64, key: KeySource) -> ChainSpec {
    let mut ir = vec![0.0f32; 4800];
    for (i, s) in ir.iter_mut().enumerate() {
        *s = ((i as f32 * 0.37).sin()) * (-(i as f32) / 900.0).exp();
    }
    let impulse = Arc::new(ImpulseData {
        rate: 44100.0,
        left: ir.clone(),
        right: Some(ir),
    });
    let a = Field::Attitude;
    let e = Field::Environment;
    ChainSpec {
        blocks: vec![
            BlockSpec::new(
                Kind::Eq {
                    bands: vec![
                        EqBand {
                            shape: EqShape::Highpass,
                            slope: 24,
                        },
                        EqBand {
                            shape: EqShape::Peak,
                            slope: 12,
                        },
                        EqBand {
                            shape: EqShape::HighShelf,
                            slope: 12,
                        },
                    ],
                },
                a,
            ),
            BlockSpec::new(
                Kind::DynamicEq {
                    key,
                    bands: vec![DynamicBand {
                        shape: DynamicShape::Peak,
                        mode: DynamicMode::Compress,
                    }],
                },
                a,
            ),
            BlockSpec::new(
                Kind::Compressor {
                    key,
                    detector: Detector::Rms,
                },
                a,
            ),
            BlockSpec::new(
                Kind::Compressor {
                    key: KeySource::Notes,
                    detector: Detector::Peak,
                },
                a,
            ),
            BlockSpec::new(
                Kind::Saturation {
                    curve: SaturationCurve::Tube,
                    oversampling: 4,
                },
                a,
            )
            .with("mix", None, 0.7)
            .unwrap(),
            BlockSpec::new(Kind::Tape, a)
                .with("age", None, 0.8)
                .unwrap()
                .with("hiss_db", None, -70.0)
                .unwrap(),
            BlockSpec::new(Kind::NoiseFloor, a)
                .with("crackle", None, 20.0)
                .unwrap()
                .with("hum_db", None, -70.0)
                .unwrap(),
            BlockSpec::new(
                Kind::Chorus {
                    mode: ChorusMode::Ensemble,
                },
                a,
            ),
            BlockSpec::new(
                Kind::EnvelopeFilter {
                    shape: EnvelopeShape::Bandpass,
                },
                a,
            )
            .with("q", None, 8.0)
            .unwrap(),
            BlockSpec::new(Kind::Motion, a)
                .with("drift", None, 0.7)
                .unwrap(),
            BlockSpec::new(Kind::Rotary, a)
                .with("speed", None, 1.0)
                .unwrap(),
            BlockSpec::new(Kind::Motor, a)
                .with("depth", None, 0.8)
                .unwrap(),
            BlockSpec::new(Kind::Soundboard, a)
                .with("body", None, -3.0)
                .unwrap(),
            BlockSpec::new(Kind::Tremolo, a)
                .with("shape", None, 0.6)
                .unwrap()
                .with("depth", None, 0.9)
                .unwrap(),
            BlockSpec::new(Kind::Scanner, a)
                .with("depth", None, 1.2)
                .unwrap(),
            BlockSpec::new(Kind::Delay, e),
            BlockSpec::new(
                Kind::StringResonance {
                    lowest: 28,
                    highest: 75,
                    step: 1,
                },
                e,
            )
            .with("amount", None, -6.0)
            .unwrap(),
            BlockSpec::new(Kind::Plate, e)
                .with("decay", None, 4.0)
                .unwrap(),
            BlockSpec::new(Kind::Reverb, e)
                .with("modulation", None, 1.0)
                .unwrap(),
            BlockSpec::new(Kind::Impulse { impulse }, e),
            BlockSpec::new(Kind::Width, e)
                .with("bass_mono", None, 120.0)
                .unwrap(),
            BlockSpec::new(Kind::Gain, e),
            BlockSpec::new(Kind::Limiter, e)
                .with("ceiling_db", None, -6.0)
                .unwrap(),
        ],
        seed,
    }
}

#[test]
fn live_chain_swaps_parameters_and_keys_never_allocate_or_free() {
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let bands = [
        Band {
            kind: FilterKind::Lowshelf,
            frequency: 120.0,
            q: 1.0,
        },
        Band {
            kind: FilterKind::Peaking,
            frequency: 1000.0,
            q: 0.8,
        },
        Band {
            kind: FilterKind::Highshelf,
            frequency: 6000.0,
            q: 1.0,
        },
    ];
    let mut m = Mixer::new(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.3,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
    )
    .unwrap();
    let keys = [
        KeySource::Own,
        KeySource::Track(1),
        KeySource::Beat,
        KeySource::Notes,
    ];
    let mut fresh: Vec<Box<Chain>> = (0..24)
        .map(|i| Box::new(Chain::prepare(&everything(i, keys[i as usize % 4]), RATE).unwrap()))
        .collect();
    let mut environments: Vec<Box<Chain>> = (0..4)
        .map(|i| {
            let spec = ChainSpec {
                blocks: vec![
                    BlockSpec::new(Kind::Reverb, Field::Environment),
                    BlockSpec::new(Kind::Delay, Field::Environment),
                ],
                seed: 100 + i,
            };
            Box::new(Chain::prepare(&spec, RATE).unwrap())
        })
        .collect();
    let params = fresh[0].params();
    let mut retired: Vec<Box<Chain>> = Vec::with_capacity(64);
    let mut sets = Vec::with_capacity(64);
    for i in 0..64 {
        let mut set = ParamSet::default();
        for k in 0..PARAM_BATCH {
            set.push((i * 7 + k * 13) % params, ((i + k) % 5) as f64 * 0.2 - 0.3);
        }
        sets.push(set);
    }
    let profile = Instrument::Rhodes.bus_profile();
    m.activate(0, Instrument::Glass).unwrap();
    let mut frames = 0u64;
    watch(true);
    for round in 0..24usize {
        let bus = COUNT + round % 4;
        let chain = fresh.pop().unwrap();
        if let Some(old) = m.configure_bus(bus, profile, Some(chain)).unwrap() {
            retired.push(old);
        }
        m.activate(round % 2, bus).unwrap();
        if round % 6 == 0 {
            if let Some(old) = m.set_environment(environments.pop()).unwrap() {
                retired.push(old);
            }
        }
        m.set_beat(BeatGrid::new(RATE, 90.0 + round as f64, frames as f64))
            .unwrap();
        for n in 0..2400usize {
            if n % 600 == 0 {
                m.note_on(bus, frames + 10, 0.8);
                m.set_chain_params(bus, &sets[(round + n / 600) % sets.len()])
                    .ok();
            }
            let v = (
                0.3 * (n as f32 * 0.05).sin(),
                0.2 * (n as f32 * 0.031).cos(),
            );
            m.add(round % 2, bus, [v.0, v.1]).unwrap();
            m.add(0, Instrument::Glass, [v.1, v.0]).unwrap();
            let taps = m.process([0.0; 2], [0.0; 2]).unwrap();
            assert!(taps.pre_master.iter().all(|s| s.is_finite()));
            frames += 1;
        }
        if round % 5 == 4 {
            if let Some(old) = m.take_chain(bus) {
                retired.push(old);
            }
        }
    }
    let _ = m.check_keys();
    let _ = m.key_cycles();
    watch(false);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the audio path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the audio path");
    assert!(retired.len() >= 20);
    drop(retired);
}

/// The 1970s rack's blocks (phaser, flanger, spring, amp, crush) in every
/// option, run under sound with every parameter moving: no allocation or
/// free on the audio path.
fn rack(seed: u64) -> Vec<ChainSpec> {
    let a = Field::Attitude;
    let mut specs = Vec::new();
    for (i, stages) in PHASER_STAGES.into_iter().enumerate() {
        specs.push(ChainSpec {
            blocks: vec![BlockSpec::new(Kind::Phaser { stages }, a)
                .with("feedback", None, 0.8 - 0.8 * i as f64)
                .unwrap()],
            seed,
        });
    }
    for through_zero in [false, true] {
        specs.push(ChainSpec {
            blocks: vec![BlockSpec::new(Kind::Flanger { through_zero }, a)
                .with("feedback", None, -0.9)
                .unwrap()
                .with("tone", None, 3000.0)
                .unwrap()],
            seed,
        });
    }
    for springs in SPRINGS {
        for field in [Field::Attitude, Field::Environment] {
            specs.push(ChainSpec {
                blocks: vec![BlockSpec::new(Kind::Spring { springs }, field)
                    .with("decay", None, 6.0)
                    .unwrap()
                    .with("drive_db", None, 18.0)
                    .unwrap()],
                seed,
            });
        }
    }
    for cabinet in [
        Cabinet::Combo,
        Cabinet::Suitcase,
        Cabinet::Bass,
        Cabinet::None,
    ] {
        specs.push(ChainSpec {
            blocks: vec![BlockSpec::new(Kind::Amp { cabinet }, a)
                .with("drive_db", None, 30.0)
                .unwrap()
                .with("sag", None, 1.0)
                .unwrap()],
            seed,
        });
    }
    for filter in [false, true] {
        specs.push(ChainSpec {
            blocks: vec![BlockSpec::new(Kind::Crush { filter }, a)
                .with("jitter", None, 0.8)
                .unwrap()
                .with("rate", None, 9000.0)
                .unwrap()],
            seed,
        });
    }
    specs
}

#[test]
fn rack_blocks_never_allocate_or_free() {
    let mut chains: Vec<Chain> = rack(3)
        .iter()
        .map(|spec| Chain::prepare(spec, RATE).unwrap())
        .collect();
    let mut sets = Vec::new();
    for chain in &chains {
        let params = chain.params();
        let mut set = ParamSet::default();
        for k in 0..params.min(PARAM_BATCH) {
            set.push(k, if k % 2 == 0 { 1e9 } else { -1e9 });
        }
        sets.push(set);
    }
    watch(true);
    for (chain, set) in chains.iter_mut().zip(&sets) {
        for n in 0..48000usize {
            if n == 12000 {
                chain.apply(set);
            }
            if n == 24000 {
                for k in 0..chain.params() {
                    chain.set(k, 0.5).ok();
                }
            }
            let v = if n < 36000 {
                [
                    0.4 * (n as f32 * 0.05).sin(),
                    0.3 * (n as f32 * 0.031).cos(),
                ]
            } else {
                [0.0; 2]
            };
            let y = chain.process(v, &Keys::NONE);
            assert!(y.iter().all(|s| s.is_finite()));
        }
        chain.reset();
        let _ = chain.tail_frames();
    }
    watch(false);
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "allocations on the audio path"
    );
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the audio path");
}

/// Full racks on every strip (four tracks, the drums' fader, the master):
/// eight units each, swapped in and out under sound, parameters moving and
/// units switched on and off. No allocation or free on the audio path.
#[test]
fn full_racks_on_every_strip_never_allocate_or_free() {
    use note_dsp::instrument::input_bus;
    use note_dsp::mixer::{Options, RackPlace, SharedChannel, SharedSettings, SharedStrip};
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let bands = [
        Band { kind: FilterKind::Lowshelf, frequency: 120.0, q: 1.0 },
        Band { kind: FilterKind::Peaking, frequency: 1000.0, q: 0.8 },
        Band { kind: FilterKind::Highshelf, frequency: 6000.0, q: 1.0 },
    ];
    let profiles: [note_dsp::instrument::BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let mut m = Mixer::with_options(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 4],
            master: Parameters::default(),
            reverb: 0.2,
            monitor: Monitor { volume: 1.0, muted: false },
        },
        room,
        &profiles,
        Options { aligned: true, limiter: true },
    )
    .unwrap();
    let full = |seed: u64| {
        let kinds = [
            Kind::Phaser { stages: 6 },
            Kind::Tape,
            Kind::Compressor { key: KeySource::Own, detector: Detector::Rms },
            Kind::Plate,
            Kind::Chorus { mode: ChorusMode::Chorus },
            Kind::Delay,
            Kind::Limiter,
            Kind::Width,
        ];
        let blocks = kinds
            .into_iter()
            .map(|k| {
                let field = k.fields()[0];
                BlockSpec::new(k, field)
            })
            .collect();
        Box::new(Chain::prepare_rack(&ChainSpec { blocks, seed }, RATE).unwrap())
    };
    let places = [
        RackPlace::Track(0),
        RackPlace::Track(1),
        RackPlace::Track(2),
        RackPlace::Track(3),
        RackPlace::Fader,
        RackPlace::Master,
        RackPlace::Shared(1),
        RackPlace::Shared(2),
    ];
    let mut fresh: Vec<Box<Chain>> = (0..48).map(full).collect();
    let mut retired: Vec<Box<Chain>> = Vec::with_capacity(128);
    let drums = COUNT + 1;
    for t in 0..4 {
        m.activate(t, input_bus(t)).unwrap();
    }
    m.activate(0, drums).unwrap();
    m.set_bus_fader(Some(drums), 0.8, 0.1, 0.01).unwrap();
    let mut set = ParamSet::default();
    set.push(0, 0.3);
    set.push(1, 4.0);
    // Lanes on everything they can move, two programs taking turns.
    let program = |low: f64| {
        let side = LaneScale::Linear { from: -1.0, to: 1.0 };
        let points = vec![[0.0, low], [0.1, 1.0], [0.2, 0.4]];
        let mut targets = vec![(LaneTarget::LowCut(RackPlace::Master.index().unwrap()), LaneScale::LowCut)];
        for slot in 0..5 {
            targets.push((LaneTarget::Pan(slot), side));
            targets.push((LaneTarget::LowCut(slot), LaneScale::LowCut));
            targets.push((LaneTarget::Room(slot), LaneScale::Linear { from: 0.0, to: 1.0 }));
            targets.push((LaneTarget::Send { slot, key: 1 }, LaneScale::Linear { from: 0.0, to: 1.0 }));
        }
        targets.push((LaneTarget::SharedPan(1), side));
        for place in places {
            for index in 0..4 {
                targets.push((LaneTarget::Effect { place, layout: 0, index }, LaneScale::Linear { from: 0.0, to: 2.0 }));
            }
        }
        Some(Box::new(VolumeProgram {
            beats_per_frame: 1.0 / 24000.0,
            repeat: 0.25,
            shared: vec![(2, points.clone())],
            lanes: targets
                .into_iter()
                .map(|(target, scale)| Lane { target, scale, points: points.clone(), rest: 0.3 })
                .collect(),
            ..Default::default()
        }))
    };
    let mut programs = vec![None, program(0.7), program(0.0)];
    let mut played = Vec::with_capacity(16);
    let mut frames = 0u64;
    // Shared channels come and go too: prepared here, moved there.
    let prepared = |key: u32| Box::new(SharedChannel::new(RATE, SharedStrip::new(key)).unwrap());
    let mut coming: Vec<_> = [1, 2, 3, 3, 3, 3, 3].map(prepared).into_iter().rev().collect();
    let mut rooms: Vec<_> = (0..7).map(|_| Mixer::shared_room(8)).collect();
    let mut gone = Vec::with_capacity(16);
    let mut storage = Vec::with_capacity(16);
    let mut settings = SharedSettings::default();
    settings.strips = vec![SharedStrip::new(1), SharedStrip::new(2), SharedStrip::new(3)];
    watch(true);
    for _ in 0..2 {
        let (old, refused) = m.add_shared(coming.pop().unwrap(), rooms.pop().unwrap());
        assert!(refused.is_none());
        storage.push(old);
    }
    for round in 0..6usize {
        for (k, strip) in settings.strips.iter_mut().enumerate() {
            strip.sends = [0.1 * (round + k) as f64; note_dsp::mixer::SHARED_SENDS];
            strip.open = round != 3 || k != 0;
        }
        m.set_shared(&settings, 0.01).unwrap();
        if round < 5 {
            let (old, refused) = m.add_shared(coming.pop().unwrap(), rooms.pop().unwrap());
            assert!(refused.is_none());
            storage.push(old);
        }
        for place in places {
            if let Some(old) = m.set_rack(place, fresh.pop()).unwrap() {
                retired.push(old);
            }
        }
        for n in 0..4800usize {
            if n == 700 {
                if let Some(next) = programs.pop() {
                    played.push(m.set_volume_program(next));
                }
            }
            if n == 1500 {
                m.remove_shared(3);
            }
            if n % 480 == 0 {
                m.read_shared_meters();
            }
            if n % 1200 == 0 {
                for place in places {
                    m.set_rack_params(place, &set).unwrap();
                    m.set_rack_enabled(place, (n / 1200 + round) % 8, n % 2400 == 0).unwrap();
                }
            }
            let v = 0.2 * (n as f32 * 0.03).sin();
            for t in 0..4 {
                m.add(t, input_bus(t), [v, -v]).unwrap();
            }
            m.add(0, drums, [v, v]).unwrap();
            let taps = m.process([0.0; 2], [0.0; 2]).unwrap();
            assert!(taps.pre_master.iter().all(|s| s.is_finite()));
            frames += 1;
            if let Some(c) = m.take_shared() {
                gone.push(c);
            }
            while let Some(c) = m.take_drained() {
                retired.push(c);
            }
        }
    }
    watch(false);
    let _ = frames;
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0, "allocations on the audio path");
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "frees on the audio path");
    assert!(retired.len() >= 20, "{}", retired.len());
    assert_eq!(gone.len(), 5);
    drop((retired, gone, storage));
}
