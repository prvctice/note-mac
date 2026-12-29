//! The native bus workers and frame mixer run the same routed song. Compare
//! every sample while dependencies, sends and racks change between chunks.
#![cfg(not(target_arch = "wasm32"))]

use note_dsp::biquad::Kind as Filter;
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Detector, Field, KeySource, Kind};
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, Instrument, COUNT, INPUT_BUSES};
use note_dsp::mixer::{
    BeatGrid, Configuration, Lane, LaneScale, LaneTarget, Mix, Mixer, Monitor, Options, RackPlace, SharedChannel, SharedSettings,
    SharedStrip, VolumeProgram, DRUM_SEND,
};
use note_dsp::strip::{Band, Parameters};

const RATE: f64 = 48000.0;
const KIT: usize = COUNT;
const DRUMS: usize = 2;

fn chain(kind: Kind) -> Option<Box<Chain>> {
    let block = BlockSpec::new(kind, Field::Attitude);
    Some(Box::new(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![block],
                seed: 18,
            },
            RATE,
        )
        .unwrap(),
    ))
}
fn duck(key: KeySource) -> Option<Box<Chain>> {
    let block = BlockSpec::new(
        Kind::Compressor {
            key,
            detector: Detector::Peak,
        },
        Field::Attitude,
    )
    .with("threshold_db", None, -32.0)
    .unwrap()
    .with("ratio", None, 7.0)
    .unwrap()
    .with("key_decay", None, 0.03)
    .unwrap();
    Some(Box::new(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![block],
                seed: 37,
            },
            RATE,
        )
        .unwrap(),
    ))
}
fn mix(isolate: Option<usize>) -> Mixer {
    let filters = [
        (Filter::Lowshelf, 100.0),
        (Filter::Peaking, 900.0),
        (Filter::Highshelf, 5500.0),
    ];
    let conf = Configuration {
        rate: RATE,
        frame: 0,
        bands: filters.map(|(kind, frequency)| Band {
            kind,
            frequency,
            q: 0.72,
        }),
        tracks: &[Parameters::default(); DRUMS],
        master: Parameters::default(),
        reverb: 0.28,
        monitor: Monitor {
            volume: 0.91,
            muted: false,
        },
    };
    let profiles: [_; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let mut m = Mixer::with_mix(
        conf,
        room,
        &profiles,
        Options {
            aligned: true,
            limiter: true,
        },
        Mix {
            isolate,
            ..Mix::FULL
        },
    )
    .unwrap();
    // Track zero depends on track one's signal in this same sample. Activate
    // it first, so the execution order cannot simply be connection order.
    m.configure_bus(input_bus(0), profiles[2], duck(KeySource::Track(1)))
        .unwrap();
    // Use the highest input bit for the sidechain source through its rack.
    m.configure_bus(
        input_bus(INPUT_BUSES - 1),
        profiles[3],
        duck(KeySource::Beat),
    )
    .unwrap();
    m.configure_bus(KIT, profiles[1], duck(KeySource::Notes))
        .unwrap();
    m.activate(0, input_bus(0)).unwrap();
    m.activate(DRUMS, KIT).unwrap();
    m.activate(1, input_bus(INPUT_BUSES - 1)).unwrap();
    m.activate(0, KIT).unwrap(); // One bus serves backing and a track.
    m.set_bus_fader(Some(KIT), 0.66, -0.24, 0.002).unwrap();
    for strip in 0..=DRUMS {
        m.enable_meter(strip).unwrap();
    }
    m.enable_fader_meter();
    m.set_beat(Some(BeatGrid {
        origin: 13.5,
        period: 249.75,
    }))
    .unwrap();
    m.set_rack(RackPlace::Track(1), chain(Kind::Phaser { stages: 4 }))
        .unwrap();
    m.set_rack(RackPlace::Fader, chain(Kind::Gain)).unwrap();
    m.set_rack(RackPlace::Master, chain(Kind::Limiter)).unwrap();
    // A shared channel both tracks and the drums send to.
    let mut strip = SharedStrip::new(4);
    strip.sends[0] = 0.4;
    strip.sends[1] = 0.7;
    strip.sends[DRUM_SEND] = 0.2;
    let channel = Box::new(SharedChannel::new(RATE, strip).unwrap());
    assert!(m.add_shared(channel, Mixer::shared_room(1)).1.is_none());
    m.set_rack(RackPlace::Shared(4), chain(Kind::Limiter)).unwrap();
    m
}

/// Lanes on every kind of control. Track 1's rack is `layout`.
fn lanes(m: &Mixer, layout: u64) -> Option<Box<VolumeProgram>> {
    let all = LaneScale::Linear { from: 0.0, to: 1.0 };
    let side = LaneScale::Linear { from: -1.0, to: 1.0 };
    let targets = [
        (LaneTarget::Pan(0), side),
        (LaneTarget::Pan(1), side),
        (LaneTarget::LowCut(0), LaneScale::LowCut),
        (LaneTarget::Pan(DRUM_SEND), side),
        (LaneTarget::LowCut(DRUM_SEND), LaneScale::LowCut),
        (LaneTarget::LowCut(DRUM_SEND + 1), LaneScale::LowCut),
        (LaneTarget::Room(0), all),
        (LaneTarget::Send { slot: 1, key: 4 }, all),
        (LaneTarget::SharedPan(4), side),
        (LaneTarget::SharedLowCut(4), LaneScale::LowCut),
        (LaneTarget::Effect { place: RackPlace::Track(1), layout, index: 0 }, LaneScale::Log { from: 0.2, to: 8.0 }),
        (LaneTarget::Effect { place: RackPlace::Fader, layout: 0, index: 0 }, side),
        (LaneTarget::Effect { place: RackPlace::Shared(4), layout: 0, index: 0 }, side),
    ];
    Some(Box::new(VolumeProgram {
        origin: m.frame() as i64 - 71,
        beats_per_frame: 1.0 / 900.0,
        offset: 0.4,
        repeat: 3.1,
        glide_beats: 0.4,
        shared: vec![(4, vec![[0.0, 0.2], [2.0, 1.0]])],
        lanes: targets
            .into_iter()
            .enumerate()
            .map(|(i, (target, scale))| {
                let at = i as f64 * 0.13;
                Lane { target, scale, points: vec![[at, 0.0], [at + 1.0, 0.8], [at + 1.9, 0.3]], rest: 0.5 }
            })
            .collect(),
        ..Default::default()
    }))
}

fn command(m: &mut Mixer, chunk: usize) {
    match chunk {
        3 => {
            m.set_volume_program(lanes(m, 0));
        }
        6 => {
            m.set_rack(RackPlace::Track(1), chain(Kind::Gain)).unwrap();
            m.set_rack_layout(RackPlace::Track(1), 2);
        }
        9 => {
            m.set_volume_program(lanes(m, 2));
        }
        44 => {
            m.set_volume_program(None);
        }
        15 => {
            m.set_sound(
                input_bus(0),
                Instrument::Rhodes.bus_profile(),
                duck(KeySource::Track(1)),
            )
            .unwrap();
        }
        20 => {
            let mut strip = SharedStrip::new(4);
            strip.sends[0] = 0.9;
            strip.pan = -0.5;
            let settings = SharedSettings { strips: vec![strip], ..Default::default() };
            m.set_shared(&settings, 0.01).unwrap();
        }
        24 => {
            m.set_rack(RackPlace::Shared(4), chain(Kind::Gain)).unwrap();
            m.set_rack(RackPlace::Fader, None).unwrap();
        }
        31 => {
            m.deactivate(KIT).unwrap();
            m.set_beat(None).unwrap();
        }
        38 => {
            m.activate(DRUMS, KIT).unwrap();
            m.set_beat(Some(BeatGrid {
                origin: m.frame() as f64 + 5.5,
                period: 154.1,
            }))
            .unwrap();
        }
        _ => {}
    }
    if chunk < 50 && !(31..38).contains(&chunk) {
        m.note_on(KIT, m.frame() + 9, 0.7);
    }
}
fn feed(m: &mut Mixer, n: usize, chunk: usize) {
    // Include explicit zeros, transitions to silence, opposite contributions
    // and a track that begins feeding a shared bus partway through a chunk.
    if chunk > 49 {
        return;
    }
    let v = ((n * 37 % 997) as f32 - 498.0) / 1100.0;
    m.add(0, input_bus(0), [v, -0.3 * v]).unwrap();
    if n % 400 < 175 {
        m.add(1, input_bus(INPUT_BUSES - 1), [0.1 * v, -0.9 * v])
            .unwrap();
    }
    if !(31..38).contains(&chunk) {
        let hit = if n % 96 < 8 { [v, v * 0.58] } else { [0.0; 2] };
        m.add(DRUMS, KIT, hit).unwrap();
        if (n / 30).is_multiple_of(2) {
            m.add(0, KIT, [v, -v]).unwrap();
            m.add(0, KIT, [-v, v]).unwrap();
        }
    } else {
        m.add(DRUMS, KIT, [0.0; 2]).unwrap();
    }
}

#[test]
fn block_jobs_follow_route_dependencies_swaps_isolation_and_tails_sample_for_sample() {
    for isolate in [None, Some(0), Some(1), Some(DRUMS)] {
        let mut serial = mix(isolate);
        let mut parallel = mix(isolate);
        parallel.enable_block_mix();
        let mut n = 0;
        let mut jobs = 0;
        for chunk in 0..200 {
            let frames = [128, 191, 256, 33, 1, 72][chunk % 6];
            command(&mut serial, chunk);
            command(&mut parallel, chunk);
            let batch = parallel.begin_mix_block(frames);
            if batch {
                for i in n..n + frames {
                    feed(&mut parallel, i, chunk);
                    parallel.next_mix_input_frame();
                }
                parallel.prepare_mix_block(|work| {
                    jobs += work.len();
                    // Reverse dispatch. A job left unclaimed falls back to the mixer.
                    for job in work.iter_mut().rev().skip(1).flatten() {
                        job.render();
                    }
                });
            }
            for _ in 0..frames {
                feed(&mut serial, n, chunk);
                if !batch {
                    feed(&mut parallel, n, chunk);
                }
                let external = if chunk < 10 && n.is_multiple_of(44) {
                    [0.26, -0.17]
                } else {
                    [0.0; 2]
                };
                let click = if n.is_multiple_of(991) {
                    [0.10; 2]
                } else {
                    [0.0; 2]
                };
                let expected = serial
                    .process_with_monitor(external, click, [0.02, -0.02])
                    .unwrap();
                let actual = parallel
                    .process_with_monitor(external, click, [0.02, -0.02])
                    .unwrap();
                for (label, x, y) in [
                    ("pre-master", expected.pre_master, actual.pre_master),
                    ("master", expected.master_strip, actual.master_strip),
                    ("monitor", expected.monitor, actual.monitor),
                ] {
                    assert_eq!(
                        x.map(f32::to_bits),
                        y.map(f32::to_bits),
                        "{label}, isolate {isolate:?}, chunk {chunk}, sample {n}"
                    );
                }
                assert_eq!(
                    serial.pending_tail_frames(),
                    parallel.pending_tail_frames(),
                    "tail at sample {n}"
                );
                assert_eq!(serial.key_cycles(), parallel.key_cycles());
                for track in 0..DRUMS {
                    assert_eq!(
                        serial.track_sample(track),
                        parallel.track_sample(track),
                        "track {track} at sample {n}"
                    );
                }
                n += 1;
            }
            for strip in 0..=DRUMS {
                assert_eq!(serial.meter(strip), parallel.meter(strip));
            }
            assert_eq!(serial.fader_meter(), parallel.fader_meter());
            assert_eq!(
                serial.take_output_reduction(),
                parallel.take_output_reduction()
            );
            assert_eq!(serial.draining(), parallel.draining());
            while serial.take_drained().is_some() {
                assert!(parallel.take_drained().is_some());
            }
            assert!(parallel.take_drained().is_none());
        }
        assert!(jobs > 50, "ran prepared buses for isolate {isolate:?}");
    }
}

#[test]
fn simultaneous_keyed_branches_feed_a_later_chain_in_serial_order() {
    const SECOND: usize = COUNT + 1;
    const THIRD: usize = COUNT + 2;
    const DOWNSTREAM: usize = COUNT + 3;
    let graph = || {
        let mut m = mix(None);
        m.set_bus_fader(None, 1.0, 0.0, 0.01).unwrap();
        let profile = Instrument::Waves.bus_profile();
        for (bus, key, track) in [
            (KIT, Some(1), 0),
            (SECOND, None, 1),
            (THIRD, None, 1),
            (DOWNSTREAM, Some(0), DRUMS),
        ] {
            m.configure_bus(bus, profile, key.and_then(|k| duck(KeySource::Track(k))))
                .unwrap();
            m.activate(track, bus).unwrap();
        }
        m
    };
    let mut reference = graph();
    let mut mixer = graph();
    mixer.enable_block_mix();
    for block in 0..96 {
        // A new contributing route appears within block 9. A fader becomes
        // an upstream dependency in block 20. A cyclic key is added at 40.
        for m in [&mut reference, &mut mixer] {
            if block == 20 {
                m.set_bus_fader(Some(SECOND), 0.64, -0.31, 0.005).unwrap();
            }
            if block == 35 {
                m.set_bus_fader(None, 1.0, 0.0, 0.005).unwrap();
            }
            if block == 60 {
                m.set_bus_fader(Some(input_bus(INPUT_BUSES - 1)), 0.7, 0.2, 0.008)
                    .unwrap();
            }
            if block == 40 {
                m.configure_bus(
                    input_bus(INPUT_BUSES - 1),
                    Instrument::Glass.bus_profile(),
                    duck(KeySource::Track(0)),
                )
                .unwrap();
                m.activate(1, input_bus(INPUT_BUSES - 1)).unwrap();
            }
        }
        // Three buses in a deliberately different connection and numeric
        // order feed one key. The two consumers also feed the last key.
        let samples = |m: &mut Mixer, i: usize| {
            let v = ((block * 19 + i * 31) % 293) as f32 / 600.0;
            m.add(1, input_bus(INPUT_BUSES - 1), [v, -v]).unwrap();
            m.add(1, SECOND, [-0.7 * v, 0.9 * v]).unwrap();
            if block > 9 || (block == 9 && i > 11) {
                m.add(1, THIRD, [v * 0.2, v * 0.35]).unwrap();
            }
            m.add(0, KIT, [0.8 * v, v * -0.15]).unwrap();
            m.add(0, input_bus(0), [v, v * 0.25]).unwrap();
            m.add(DRUMS, DOWNSTREAM, [0.7 * v, v]).unwrap();
        };
        let frames = [128, 47, 191, 33][block % 4];
        let prepared = mixer.begin_mix_block(frames);
        let mut waves = Vec::new();
        if prepared {
            for i in 0..frames {
                samples(&mut mixer, i);
                mixer.next_mix_input_frame();
            }
            mixer.prepare_mix_block(|jobs| {
                let keys = jobs.iter().flatten().filter(|j| j.has_key_input()).count();
                waves.push(keys);
                for job in jobs.iter_mut().rev().flatten() {
                    job.render();
                    job.render(); // Exactly once, even with a repeated invocation.
                }
            });
        }
        for i in 0..frames {
            samples(&mut reference, i);
            if !prepared {
                samples(&mut mixer, i);
            }
            let a = reference.process([0.0; 2], [0.0; 2]).unwrap();
            let b = mixer.process([0.0; 2], [0.0; 2]).unwrap();
            assert_eq!(
                a.monitor.map(f32::to_bits),
                b.monitor.map(f32::to_bits),
                "block {block}, frame {i}, waves {waves:?}"
            );
            assert_eq!(reference.key_cycles(), mixer.key_cycles());
        }
        match block {
            // Both siblings prepared in the second wave; their outputs fed
            // the third without a change to accumulation order.
            2..=8 | 10..=19 | 36..=39 => assert_eq!(waves, [0, 2, 1]),
            9 | 21..=34 => assert_eq!(waves, [0]),
            41.. => assert_ne!(mixer.key_cycles(), 0),
            _ => {}
        }
    }
}

// Mix the same voices twice. A route changing on the final voice forces
// the whole block to fall back, after earlier destinations were checked.
// A partial write during that probe would double the earlier notes.
#[test]
fn cached_voices_match_frame_sums_through_late_route_edits_and_sidechains() {
    use note_dsp::{
        track_render::TrackBlockCache, Command, InstrumentEngine, VoiceId, VoiceParams,
    };

    let voices = || {
        let mut engine = InstrumentEngine::<16>::new(RATE).unwrap();
        engine.prepare_routing(3).unwrap();
        engine.prepare_waveforms().unwrap();
        for id in 1..=12 {
            engine
                .start_routed(
                    Command::StartInstrument {
                        id: VoiceId(id),
                        instrument: Instrument::Waves,
                        params: VoiceParams {
                            midi: (44 + id) as f64,
                            velocity: 0.62,
                            start_time: (id % 5) as f64 / 2000.0,
                            ..Default::default()
                        },
                    },
                    id as usize % 3,
                )
                .unwrap();
        }
        engine
    };
    let mut serial = voices();
    let mut engine = voices();
    let mut cache = TrackBlockCache::<16, 256>::new();
    let mut reference = mix(None);
    let mut mixer = mix(None);
    mixer.enable_block_mix();
    let mut staged = 0;
    let mut fallback = 0;
    for block in 0..50 {
        let frames = [128, 43, 256, 191][block % 4];
        let changing = block % 5 == 3;
        let bus = |track| [input_bus(0), input_bus(INPUT_BUSES - 1), KIT][track];
        let mut expected = Vec::new();
        // Keep the reference engine on the ordinary, uncached path.
        for _ in 0..frames {
            serial
                .render_routed_voices(|_, t, _, x| reference.add(t, bus(t), x).unwrap())
                .unwrap();
            let taps = reference.process([0.0; 2], [0.0; 2]).unwrap();
            expected.push((
                taps.monitor.map(f32::to_bits),
                reference.pending_tail_frames(),
            ));
        }
        let jobs = engine.prepare_track_block(&mut cache, frames, |_| {});
        assert!(jobs > 0);
        let prepared = mixer.begin_mix_block(frames);
        if prepared {
            let accepted = engine
                .stage_cached_voices(&mut cache, &mut mixer, |id, track, _| {
                    (!(changing && id == VoiceId(12))).then(|| bus(track))
                })
                .unwrap();
            assert_eq!(accepted, !changing);
            staged += usize::from(accepted);
            fallback += usize::from(!accepted);
        }
        let mut input = |mixer: &mut Mixer| {
            engine
                .render_cached_routed_voices(&cache, |_, t, _, x| mixer.add(t, bus(t), x).unwrap())
                .unwrap();
        };
        if prepared {
            for _ in 0..frames {
                input(&mut mixer);
                mixer.next_mix_input_frame();
            }
            mixer.prepare_mix_block(|_| {});
        }
        for (bits, tail) in expected {
            if !prepared {
                input(&mut mixer);
            }
            let taps = mixer.process([0.0; 2], [0.0; 2]).unwrap();
            assert_eq!(taps.monitor.map(f32::to_bits), bits);
            assert_eq!(mixer.pending_tail_frames(), tail);
        }
    }
    assert!(staged > 30 && fallback > 6);
}
