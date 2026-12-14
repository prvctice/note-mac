use note_dsp::{
    instrument::{Instrument, InstrumentProfile},
    piano::{Bank, Key, MAX_RESIDENT_SAMPLES},
    sample::Pcm,
    Command, Error, InstrumentEngine, RenderCommand, VoiceId, VoiceParams,
};
fn pcm(channels: usize) -> Pcm {
    let left = (0..4096)
        .map(|i| (i as f32 * 0.071).sin() * 0.2)
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let right = (channels == 2).then(|| {
        (0..4096)
            .map(|i| (i as f32 * 0.037).cos() * 0.1)
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });
    Pcm::new(48000.0, left, right).unwrap()
}
fn prepare<const N: usize>(e: &mut InstrumentEngine<N>) {
    for layer in [3, 7, 11, 15] {
        e.prepare_piano_sample(Key { root: 60, layer }, pcm(2))
            .unwrap();
    }
}
#[test]
fn felt_filter_tail_survives_an_observed_clock_gap_after_recordings_end() {
    fn fixture() -> InstrumentEngine<1> {
        let mut engine = InstrumentEngine::new(48000.0).unwrap();
        for layer in [3, 7, 11, 15] {
            engine
                .prepare_piano_sample(Key { root: 60, layer }, pcm(1))
                .unwrap();
        }
        engine
            .command(Command::StartInstrument {
                id: VoiceId(1),
                instrument: Instrument::Felt,
                params: VoiceParams {
                    start_time: 0.012,
                    ..Default::default()
                },
            })
            .unwrap();
        for _ in 0..36 {
            engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        }
        assert!(engine.state(VoiceId(1)).unwrap().source_ended);
        engine
    }
    let mut reference = fixture();
    let mut suspended = fixture();
    suspended
        .resume_suspended_frame(suspended.frame() + 128, 128)
        .unwrap();
    let (mut expected_left, mut expected_right) = ([0.0; 512], [0.0; 512]);
    let (mut actual_left, mut actual_right) = ([0.0; 512], [0.0; 512]);
    reference
        .process(&mut expected_left, &mut expected_right)
        .unwrap();
    suspended
        .process(&mut actual_left, &mut actual_right)
        .unwrap();
    assert!(expected_left.iter().any(|value| *value != 0.0));
    assert_eq!(actual_left, expected_left);
    assert_eq!(actual_right, expected_right);
}
#[test]
fn zero_weight_neighbor_is_required_before_voice_admission_and_preparation_is_immutable() {
    let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
    let command = Command::StartInstrument {
        id: VoiceId(1),
        instrument: Instrument::Piano,
        params: VoiceParams {
            velocity: 0.4375,
            start_time: 0.012,
            ..Default::default()
        },
    };
    assert_eq!(e.command(command), Err(Error::NotPrepared));
    e.prepare_piano_sample(Key { root: 60, layer: 7 }, pcm(2))
        .unwrap();
    assert_eq!(e.command(command), Err(Error::NotPrepared));
    assert_eq!(e.active_voices(), 0);
    assert_eq!(e.frame(), 0);
    e.prepare_piano_sample(
        Key {
            root: 60,
            layer: 11,
        },
        pcm(2),
    )
    .unwrap();
    let residency = e.piano_residency();
    assert_eq!(residency, (2, 4096 * 2 * 4 * 2));
    assert_eq!(
        e.prepare_piano_sample(Key { root: 60, layer: 7 }, pcm(2)),
        Err(Error::InvalidParameter)
    );
    assert_eq!(e.piano_residency(), residency);
    e.command(command).unwrap();
    assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 1);
    assert_eq!(
        e.prepare_piano_sample(
            Key {
                root: 60,
                layer: 15
            },
            pcm(2)
        ),
        Err(Error::PreparationAfterStart)
    );
    assert_eq!(e.piano_residency(), residency);
    assert_eq!(
        e.render_command(
            VoiceId(1),
            RenderCommand::Detune {
                mode: 1,
                cents: 100.0,
                requested_at: 0.0,
                tau: 0.025
            }
        ),
        Err(Error::InvalidParameter)
    );
}
#[test]
fn natural_completion_is_observed_without_retiring_a_logical_voice_and_stale_ids_do_not_disconnect_reuse(
) {
    let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
    prepare(&mut e);
    e.command(Command::StartInstrument {
        id: VoiceId(1),
        instrument: Instrument::Felt,
        params: VoiceParams {
            start_time: 0.012,
            ..Default::default()
        },
    })
    .unwrap();
    let mut l = [0.0; 256];
    let mut r = l;
    let mut energy = 0.0;
    for _ in 0..24 {
        e.process(&mut l, &mut r).unwrap();
        energy += l.iter().map(|v| v * v).sum::<f32>();
    }
    assert!(energy > 1.0);
    let state = e.state(VoiceId(1)).unwrap();
    assert!(state.source_ended);
    assert!(!state.ended);
    assert_eq!(e.active_voices(), 1);
    let frame = e.frame();
    assert_eq!(
        e.resume_suspended_frame(frame + 256, 128),
        Err(Error::InvalidParameter)
    );
    assert_eq!(e.frame(), frame);
    e.resume_suspended_frame(frame + 128, 128).unwrap();
    assert_eq!(e.frame(), frame + 128);
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
    assert!(!e.state(VoiceId(1)).unwrap().ended);
    e.render_command(VoiceId(1), RenderCommand::Disconnect)
        .unwrap();
    assert_eq!(e.active_voices(), 0);
    e.command(Command::StartInstrument {
        id: VoiceId(2),
        instrument: Instrument::Piano,
        params: VoiceParams {
            start_time: e.current_time() + 0.012,
            ..Default::default()
        },
    })
    .unwrap();
    assert_eq!(
        e.render_command(VoiceId(1), RenderCommand::Disconnect),
        Err(Error::UnknownVoice)
    );
    assert_eq!(e.active_voices(), 1);
    assert_eq!(e.piano_residency(), (4, 4096 * 2 * 4 * 4));
    e.command(Command::Release {
        id: VoiceId(2),
        at: None,
    })
    .unwrap();
    for _ in 0..100 {
        e.process(&mut l, &mut r).unwrap();
    }
    assert!(e.state(VoiceId(2)).unwrap().source_ended);
    assert!(!e.state(VoiceId(2)).unwrap().ended);
    e.command(Command::Clean { id: VoiceId(2) }).unwrap();
    assert_eq!(e.active_voices(), 0);
}
#[test]
fn bank_rejects_invalid_and_excess_keys_without_replacing_prepared_pcm() {
    let mut bank = Bank::new();
    for index in 0..MAX_RESIDENT_SAMPLES {
        let root = 21 + (index / 4) as u8 * 3;
        let layer = [3, 7, 11, 15][index % 4];
        bank.insert(
            Key { root, layer },
            Pcm::new(48000.0, vec![index as f32; 2].into_boxed_slice(), None).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(bank.len(), 64);
    let bytes = bank.bytes();
    assert_eq!(
        bank.insert(Key { root: 69, layer: 3 }, pcm(1)),
        Err(Error::Capacity)
    );
    assert_eq!(
        bank.insert(Key { root: 60, layer: 8 }, pcm(1)),
        Err(Error::InvalidParameter)
    );
    assert_eq!(bank.bytes(), bytes);
    assert_eq!(
        bank.get(Key { root: 21, layer: 3 })
            .unwrap()
            .channel(0)
            .unwrap(),
        [0.0; 2]
    );
}
#[test]
fn every_admitted_layer_count_matches_its_render_source_identities() {
    let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
    prepare(&mut e);
    for velocity in [
        0.01, 0.3125, 0.43725, 0.4372501, 0.4375, 0.5, 0.6875, 0.9375, 1.0,
    ] {
        for instrument in [Instrument::Piano, Instrument::Felt] {
            let params = VoiceParams {
                velocity,
                ..Default::default()
            };
            let p = InstrumentProfile::new(instrument, 48000.0, params).unwrap();
            e.command(Command::StartInstrument {
                id: VoiceId(1),
                instrument,
                params,
            })
            .unwrap();
            assert_eq!(
                e.state(VoiceId(1)).unwrap().mode_count,
                p.mode_mask.count_ones() as usize
            );
            for mode in 0..p.mode_mask.count_ones() as usize {
                e.render_command(
                    VoiceId(1),
                    RenderCommand::Detune {
                        mode,
                        cents: 100.0,
                        requested_at: 0.0,
                        tau: 0.025,
                    },
                )
                .unwrap();
            }
            e.command(Command::Clean { id: VoiceId(1) }).unwrap();
        }
    }
}

#[test]
fn original_stereo_to_mono_filter_reset_retains_the_last_partial_quantum_then_silences_history() {
    let rate = 44100.0;
    let mut e = InstrumentEngine::<1>::new(rate).unwrap();
    for layer in [3, 7, 11, 15] {
        let frames = (rate * 1.2) as usize;
        let mut seed = 127i32 + layer as i32;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for i in 0..frames {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let t = i as f64 / rate;
            let decay = (-t * (2.0 + f64::from(layer) * 0.03)).exp();
            let noise = f64::from(seed) / 2147483648.0 * 0.008;
            left.push(
                (((std::f64::consts::TAU * (150.0 + f64::from(layer) * 9.0) * t).sin()
                    * (0.1 + f64::from(layer) * 0.015)
                    + noise)
                    * decay) as f32,
            );
            right.push(
                (((std::f64::consts::TAU * (153.0 + f64::from(layer) * 8.0) * t).sin()
                    * (0.08 + f64::from(layer) * 0.011)
                    - noise)
                    * decay) as f32,
            );
        }
        e.prepare_piano_sample(
            Key { root: 60, layer },
            Pcm::new(
                rate,
                left.into_boxed_slice(),
                Some(right.into_boxed_slice()),
            )
            .unwrap(),
        )
        .unwrap();
    }
    e.command(Command::StartInstrument {
        id: VoiceId(1),
        instrument: Instrument::Felt,
        params: VoiceParams {
            velocity: 0.5,
            start_time: 0.010013,
            ..Default::default()
        },
    })
    .unwrap();
    let mut left = [0.0; 128];
    let mut right = left;
    while e.frame() < 53120 {
        e.process(&mut left, &mut right).unwrap();
    }
    e.process(&mut left, &mut right).unwrap();
    assert!((left[127] - (-0.00016182249)).abs() < 0.0000001);
    assert_eq!(e.frame(), 53248);
    e.process(&mut left, &mut right).unwrap();
    assert_eq!(left, [0.0; 128]);
    assert_eq!(right, [0.0; 128]);
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
    assert_eq!(e.active_voices(), 1);
}
