//! Routing retains source identity and one shared modulation/cabinet clock.
use note_dsp::{
    instrument::Instrument, organ::Options, piano::Key, sample::Pcm, Command, Error,
    InstrumentEngine, VoiceId, VoiceParams,
};
fn fixture() -> InstrumentEngine<16> {
    let mut e = InstrumentEngine::new(48000.0).unwrap();
    e.prepare_ice().unwrap();
    e.prepare_rhodes(&vec![0.5; 2880]).unwrap();
    e.prepare_organ_destinations(3).unwrap();
    e.prepare_routing(3).unwrap();
    for layer in [3, 7, 11, 15] {
        let left = (0..4096)
            .map(|i| (i as f32 * 0.071).sin() * 0.2)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let right = (0..4096)
            .map(|i| (i as f32 * 0.037).cos() * 0.1)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        e.prepare_piano_sample(
            Key { root: 60, layer },
            Pcm::new(48000.0, left, Some(right)).unwrap(),
        )
        .unwrap();
    }
    for code in 0..9 {
        let instrument = Instrument::from_code(code).unwrap();
        let id = VoiceId(code + 1);
        let destination = code as usize % 3;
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
        e.start_routed(command, destination).unwrap();
    }
    e.start_routed(
        Command::StartOrgan {
            id: VoiceId(10),
            params: VoiceParams {
                midi: 67.0,
                velocity: 0.5,
                start_time: 0.019,
                ..Default::default()
            },
            options: Options::default(),
            destination: Some(2),
        },
        2,
    )
    .unwrap();
    e
}
#[test]
fn nine_instruments_and_two_cabinets_keep_legacy_pcm_and_source_destinations() {
    let mut legacy = fixture();
    let mut routed = fixture();
    let mut seen = 0_u32;
    let mut cabinets = 0_u32;
    for frame in 0..8192 {
        for engine in [&mut legacy, &mut routed] {
            if frame == 1024 {
                for id in 1..=10 {
                    engine
                        .command(Command::PitchBend {
                            id: VoiceId(id),
                            semitones: -2.0,
                        })
                        .unwrap();
                }
            }
            if frame == 2048 {
                for id in 1..=10 {
                    engine
                        .command(Command::Volume {
                            id: VoiceId(id),
                            value: 0.4,
                        })
                        .unwrap();
                }
            }
            if frame == 3072 {
                for id in 1..=10 {
                    engine
                        .command(Command::Release {
                            id: VoiceId(id),
                            at: None,
                        })
                        .unwrap();
                }
            }
        }
        let mut l = [0.0];
        let mut r = [0.0];
        legacy.process(&mut l, &mut r).unwrap();
        let mut direct = [0.0_f32; 2];
        let mut cabinet = [0.0_f32; 2];
        routed
            .render_routed(|destination, bus, sample| {
                if sample.iter().any(|s| s.abs() > 1e-7) {
                    seen |= 1 << bus;
                }
                let sum = if bus == usize::from(Instrument::Organ) {
                    assert!(destination == 0 || destination == 2);
                    cabinets |= 1 << destination;
                    &mut cabinet
                } else {
                    assert_eq!(destination, bus % 3);
                    &mut direct
                };
                sum[0] += sample[0];
                sum[1] += sample[1];
            })
            .unwrap();
        assert_eq!(
            (direct[0] + cabinet[0]).to_bits(),
            l[0].to_bits(),
            "left frame {frame}"
        );
        assert_eq!(
            (direct[1] + cabinet[1]).to_bits(),
            r[0].to_bits(),
            "right frame {frame}"
        );
        assert_eq!(routed.frame(), legacy.frame());
    }
    assert_eq!(seen, (1 << 9) - 1);
    assert_eq!(cabinets, 0b101);
}
#[test]
fn failed_admission_cannot_move_or_replace_a_live_route() {
    let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
    e.prepare_routing(2).unwrap();
    let command = Command::Start {
        id: VoiceId(1),
        params: VoiceParams::default(),
    };
    assert_eq!(e.start_routed(command, 2), Err(Error::InvalidParameter));
    assert_eq!(e.active_voices(), 0);
    assert_eq!(
        e.start_routed(
            Command::StartInstrument {
                id: VoiceId(1),
                instrument: Instrument::Ice,
                params: VoiceParams::default()
            },
            1
        ),
        Err(Error::NotPrepared)
    );
    assert_eq!(e.active_voices(), 0);
    e.start_routed(command, 1).unwrap();
    assert_eq!(e.start_routed(command, 0), Err(Error::DuplicateVoice));
    assert_eq!(
        e.start_routed(
            Command::PitchBend {
                id: VoiceId(1),
                semitones: 12.0
            },
            0
        ),
        Err(Error::InvalidParameter)
    );
    assert_eq!(e.prepare_routing(1), Err(Error::PreparationAfterStart));
    let mut calls = 0;
    e.render_routed(|destination, bus, _| {
        assert_eq!(destination, 1);
        assert_eq!(bus, usize::from(Instrument::Glass));
        calls += 1;
    })
    .unwrap();
    assert_eq!(calls, 1);
}
#[test]
fn cabinets_outside_the_configured_route_domain_fail_before_any_sample_advances() {
    let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
    e.prepare_organ_destinations(3).unwrap();
    assert_eq!(e.prepare_routing(2), Err(Error::InvalidParameter));
    assert_eq!(e.routing_destinations(), 1);
    assert_eq!(
        e.render_routed(|_, _, _| panic!("Invalid geometry emitted audio")),
        Err(Error::InvalidParameter)
    );
    assert_eq!(e.frame(), 0);
    e.prepare_routing(3).unwrap();
    let command = Command::StartOrgan {
        id: VoiceId(1),
        params: VoiceParams::default(),
        options: Options::default(),
        destination: Some(2),
    };
    assert_eq!(e.start_routed(command, 1), Err(Error::InvalidParameter));
    assert_eq!(e.active_voices(), 0);
    e.start_routed(command, 2).unwrap();
    let mut calls = 0;
    e.render_routed(|destination, bus, _| {
        assert_eq!(destination, 2);
        assert_eq!(bus, usize::from(Instrument::Organ));
        calls += 1;
    })
    .unwrap();
    assert_eq!(calls, 1);
}
#[test]
fn storage_slot_reuse_keeps_the_new_voice_after_existing_bus_connections() {
    let mut e = InstrumentEngine::<3>::new(48000.0).unwrap();
    e.prepare_routing(3).unwrap();
    for id in 1..=3 {
        e.start_routed(
            Command::Start {
                id: VoiceId(id),
                params: VoiceParams::default(),
            },
            id as usize - 1,
        )
        .unwrap();
    }
    e.render_routed(|_, _, _| {}).unwrap();
    e.command(Command::Clean { id: VoiceId(1) }).unwrap();
    e.start_routed(
        Command::Start {
            id: VoiceId(4),
            params: VoiceParams {
                start_time: e.current_time(),
                ..Default::default()
            },
        },
        0,
    )
    .unwrap();
    let mut order = Vec::new();
    e.render_routed(|destination, _, _| order.push(destination))
        .unwrap();
    assert_eq!(order, [1, 2, 0]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn track_blocks_keep_mixed_voices_in_connection_order_across_commands_and_reuse() {
    use note_dsp::track_render::TrackBlockCache;
    let mut serial = fixture();
    let mut cached = fixture();
    for engine in [&mut serial, &mut cached] {
        for id in 11..=16 {
            engine
                .start_routed(
                    Command::StartInstrument {
                        id: VoiceId(id),
                        instrument: Instrument::Waves,
                        params: VoiceParams {
                            midi: (40 + id) as f64,
                            ..Default::default()
                        },
                    },
                    id as usize % 3,
                )
                .unwrap();
        }
    }
    let mut cache = TrackBlockCache::<16, 256>::new();
    let mut dispatched = 0;
    for pass in 0..48 {
        let frames = [73, 256, 31, 128][pass % 4];
        for engine in [&mut serial, &mut cached] {
            if pass == 7 {
                engine
                    .command(Command::PitchBend {
                        id: VoiceId(12),
                        semitones: -1.5,
                    })
                    .unwrap();
                engine
                    .command(Command::Volume {
                        id: VoiceId(13),
                        value: 0.4,
                    })
                    .unwrap();
                engine
                    .command(Command::Release {
                        id: VoiceId(3),
                        at: None,
                    })
                    .unwrap();
                engine.command(Command::Stop { id: VoiceId(14) }).unwrap();
            }
            if pass == 13 {
                engine.command(Command::Clean { id: VoiceId(12) }).unwrap();
                engine
                    .start_routed(
                        Command::StartInstrument {
                            id: VoiceId(17),
                            instrument: Instrument::Waves,
                            params: VoiceParams {
                                midi: 34.0,
                                start_time: engine.current_time(),
                                ..Default::default()
                            },
                        },
                        0,
                    )
                    .unwrap();
            }
        }
        let tracks = cached.prepare_track_block(&mut cache, frames, |jobs| {
            // Exercise a different track order as well as caller completion
            // of an unclaimed job. Both must keep connection order in the mix.
            for job in jobs.iter_mut().skip(1).rev() {
                job.render();
            }
        });
        dispatched += usize::from(tracks > 0);
        for _ in 0..frames {
            let mut expected = Vec::new();
            serial
                .render_routed_voices(|id, track, bus, s| {
                    expected.push((id, track, bus, s.map(f32::to_bits)))
                })
                .unwrap();
            let mut actual = Vec::new();
            let emit =
                |id, track, bus, s: [f32; 2]| actual.push((id, track, bus, s.map(f32::to_bits)));
            if tracks == 0 {
                cached.render_routed_voices(emit).unwrap();
            } else {
                cached.render_cached_routed_voices(&cache, emit).unwrap();
            }
            assert_eq!(
                actual,
                expected,
                "voice order and stereo bits at frame {}",
                serial.frame()
            );
        }
        assert_eq!(serial.frame(), cached.frame());
        for id in 1..=17 {
            let state = |e: &InstrumentEngine<16>| {
                e.state(VoiceId(id)).map(|v| {
                    (
                        v.released,
                        v.ended,
                        v.source_ended,
                        v.pitch_bend.to_bits(),
                        v.mode_count,
                    )
                })
            };
            assert_eq!(state(&serial), state(&cached));
        }
    }
    assert!(dispatched > 20, "the active mixture used the track workers");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sparse_dense_and_idle_passes_keep_future_onsets_and_shared_clocks_exact() {
    use note_dsp::{instrument::InstrumentProfile, track_render::TrackBlockCache, Route};
    let new = || {
        let mut e = InstrumentEngine::<24>::new(48_000.).unwrap();
        e.prepare_ice().unwrap();
        e.prepare_rhodes(&vec![0.37; 2880]).unwrap();
        e.prepare_organ().unwrap();
        e.prepare_routing(4).unwrap();
        e
    };
    let mut serial = new();
    let mut actual = new();
    let mut cache = TrackBlockCache::<24, 257>::new();
    let mut parallel = 0;
    let mut inline = 0;
    for pass in 0..50 {
        for e in [&mut serial, &mut actual] {
            let now = e.frame() as f64 / 48000.;
            if pass == 0 || pass == 17 || pass == 31 {
                let id = if pass == 0 { 1 } else { 20 };
                let params = VoiceParams {
                    start_time: now + 0.004723,
                    ..Default::default()
                };
                let profile =
                    InstrumentProfile::organ(48_000., params, Options::default()).unwrap();
                let mut generated = profile.organ_voice().unwrap();
                generated.wheels = Some(0.21);
                e.start_organ_profile(
                    VoiceId(id),
                    params,
                    InstrumentProfile::with_organ(profile.parts(), generated),
                    None,
                    Route {
                        destination: 0,
                        bus: Instrument::Organ as usize,
                    },
                )
                .unwrap();
            }
            if pass == 3 || pass == 31 {
                for id in 2..=15 {
                    let instrument = [Instrument::Rhodes, Instrument::Ice, Instrument::Vibraphone]
                        [id as usize % 3];
                    let params = VoiceParams {
                        midi: 46. + f64::from(id),
                        start_time: now + f64::from(id) * 0.000915 + 0.000008,
                        ..Default::default()
                    };
                    e.start_routed(
                        Command::StartInstrument {
                            id: VoiceId(id),
                            instrument,
                            params,
                        },
                        id as usize % 4,
                    )
                    .unwrap();
                }
            }
            if [5, 21, 33].contains(&pass) {
                e.set_bus_drawbars(Instrument::Organ as usize, [0.03 * pass as f32; 9])
                    .unwrap();
                e.set_bus_motor(
                    Instrument::Vibraphone as usize,
                    Some((0.019 * pass as f64, 5.3, 0.83)),
                )
                .unwrap();
            }
            if pass == 15 || pass == 29 {
                for id in 1..=20 {
                    let _ = e.command(Command::Clean { id: VoiceId(id) });
                }
                // Switching away from the played electric piano can free its
                // bus clock while disconnected voice records await slot reuse.
                e.rebind_bus(Instrument::Rhodes as usize, None).unwrap();
            }
        }
        let frames = [127, 32, 257, 63, 14][pass % 5];
        let groups = actual.prepare_track_block(&mut cache, frames, |jobs| {
            for j in jobs.iter_mut().rev() {
                j.render();
            }
        });
        parallel += usize::from(groups != 0);
        inline += usize::from(groups == 0);
        for _ in 0..frames {
            let mut baseline = Vec::new();
            let mut got = Vec::new();
            serial
                .render_routed_voices(|i, t, b, s| baseline.push((i, t, b, s.map(f32::to_bits))))
                .unwrap();
            let emit = |i, t, b, s: [f32; 2]| got.push((i, t, b, s.map(f32::to_bits)));
            if groups != 0 {
                actual.render_cached_routed_voices(&cache, emit).unwrap();
            } else {
                actual.render_routed_voices(emit).unwrap();
            }
            assert_eq!(got, baseline, "frame {}", serial.frame());
        }
    }
    assert!(parallel > 15 && inline > 15);
}
