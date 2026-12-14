use note_dsp::{
    instrument::Instrument,
    piano::{Bank, Bindings, Key, PreparedSample, SampleToken, RESOURCE_SLOTS},
    sample::Pcm,
    Command, Error, InstrumentEngine, RenderCommand, VoiceId, VoiceParams,
};
fn sample(slot: u16, generation: u32, layer: u8, value: f32) -> PreparedSample {
    PreparedSample {
        token: SampleToken { slot, generation },
        key: Key { root: 60, layer },
        pcm: Pcm::new(
            48000.0,
            vec![value; 4096].into_boxed_slice(),
            Some(vec![-value; 4096].into_boxed_slice()),
        )
        .unwrap(),
    }
}
fn install<const V: usize>(e: &mut InstrumentEngine<V>) -> Bindings {
    e.prepare_piano_resources().unwrap();
    e.install_piano_sample(sample(1, 1, 7, 0.2)).unwrap();
    e.install_piano_sample(sample(2, 1, 11, 0.4)).unwrap();
    Bindings([
        Some(SampleToken {
            slot: 1,
            generation: 1,
        }),
        Some(SampleToken {
            slot: 2,
            generation: 1,
        }),
    ])
}
fn params() -> VoiceParams {
    VoiceParams {
        start_time: 0.012,
        velocity: 0.5,
        ..Default::default()
    }
}
#[test]
fn eviction_and_replacement_keep_old_pcm_until_logical_cleanup() {
    let mut actual = InstrumentEngine::<2>::new(48000.0).unwrap();
    install(&mut actual);
    let mut reference = InstrumentEngine::<2>::new(48000.0).unwrap();
    install(&mut reference);
    let start = Command::StartInstrument {
        id: VoiceId(1),
        instrument: Instrument::Piano,
        params: params(),
    };
    actual.command(start).unwrap();
    reference.command(start).unwrap();
    let old = SampleToken {
        slot: 1,
        generation: 1,
    };
    actual.evict_piano_sample(old).unwrap();
    actual.retire_piano_sample(old).unwrap();
    actual.install_piano_sample(sample(3, 1, 7, -0.7)).unwrap();
    assert!(actual.take_retired_piano_sample().is_none());
    let mut al = [0.0; 128];
    let mut ar = al;
    let mut bl = al;
    let mut br = al;
    for _ in 0..48 {
        actual.process(&mut al, &mut ar).unwrap();
        reference.process(&mut bl, &mut br).unwrap();
        assert_eq!(al, bl);
        assert_eq!(ar, br);
    }
    assert!(actual.state(VoiceId(1)).unwrap().source_ended);
    assert!(actual.take_retired_piano_sample().is_none());
    actual.command(Command::Clean { id: VoiceId(1) }).unwrap();
    let returned = actual.take_retired_piano_sample().unwrap();
    assert_eq!(returned.token, old);
    assert_eq!(returned.pcm.channel(0).unwrap()[200], 0.2);
    let next = sample(1, 2, 3, 0.1);
    actual.install_piano_sample(next).unwrap();
    assert_eq!(actual.retire_piano_sample(old), Err(Error::NotPrepared));
    assert_eq!(actual.piano_resource_residency().owned, 3);
    assert_eq!(actual.piano_residency().0, 3);
}
#[test]
fn incomplete_pair_is_atomic_and_evicted_owner_can_still_satisfy_pending_note() {
    let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
    let bindings = install(&mut e);
    e.command(Command::StartPendingPiano {
        id: VoiceId(1),
        instrument: Instrument::Felt,
        params: params(),
    })
    .unwrap();
    let bad = Bindings([
        bindings.0[0],
        Some(SampleToken {
            slot: 2,
            generation: 99,
        }),
    ]);
    assert_eq!(
        e.attach_piano_sources(VoiceId(1), bad),
        Err(Error::NotPrepared)
    );
    assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 0);
    e.evict_piano_sample(bindings.0[0].unwrap()).unwrap();
    assert!(e.attach_piano_sources(VoiceId(1), bindings).unwrap());
    e.retire_piano_sample(bindings.0[0].unwrap()).unwrap();
    assert!(e.take_retired_piano_sample().is_none());
    e.command(Command::Clean { id: VoiceId(1) }).unwrap();
    assert_eq!(
        e.take_retired_piano_sample().unwrap().token,
        bindings.0[0].unwrap()
    );
}
#[test]
fn pending_envelope_keeps_its_original_clock_and_released_or_cleaned_keys_never_attach() {
    for ending in 0..5 {
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        let bindings = install(&mut e);
        e.command(Command::StartPendingPiano {
            id: VoiceId(1),
            instrument: Instrument::Piano,
            params: params(),
        })
        .unwrap();
        let mut l = [0.0; 128];
        let mut r = l;
        for _ in 0..12 {
            e.process(&mut l, &mut r).unwrap();
            assert_eq!(l, [0.0; 128]);
        }
        assert!(!e.state(VoiceId(1)).unwrap().source_ended);
        match ending {
            0 => {}
            1 => e
                .command(Command::Release {
                    id: VoiceId(1),
                    at: None,
                })
                .unwrap(),
            2 => e.command(Command::Stop { id: VoiceId(1) }).unwrap(),
            3 => e.command(Command::Clean { id: VoiceId(1) }).unwrap(),
            _ => e
                .render_command(
                    VoiceId(1),
                    RenderCommand::Envelope {
                        at: e.current_time(),
                        held: 0.5,
                        duration: 0.3,
                    },
                )
                .unwrap(),
        }
        assert_eq!(
            e.attach_piano_sources(VoiceId(1), bindings).unwrap(),
            ending == 0
        );
        e.process(&mut l, &mut r).unwrap();
        if ending == 0 {
            assert!(l[0].abs() > 0.001);
            assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 2);
        } else {
            assert_eq!(l, [0.0; 128]);
            assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 0);
        }
    }
}
#[test]
fn full_resource_pool_returns_rejections_and_old_generations_cannot_touch_reuse() {
    let mut b = Bank::new();
    for slot in 1..=RESOURCE_SLOTS as u16 {
        let s = sample(slot, 1, 7, slot as f32);
        let token = s.token;
        b.install(s).unwrap();
        b.retire(token).unwrap();
    }
    assert_eq!(b.residency().owned, RESOURCE_SLOTS);
    assert!(b.is_empty());
    let rejected = b.install(sample(1, 2, 7, 777.0)).unwrap_err();
    assert_eq!(rejected.error, Error::InvalidParameter);
    assert_eq!(rejected.sample.pcm.channel(0).unwrap()[0], 777.0);
    let first = b.take_retired().unwrap();
    assert_eq!(first.token.slot, 1);
    b.install(rejected.sample).unwrap();
    assert_eq!(b.retire(first.token), Err(Error::NotPrepared));
    assert_eq!(
        b.get(Key { root: 60, layer: 7 })
            .unwrap()
            .channel(0)
            .unwrap()[0],
        777.0
    );
    for _ in 1..RESOURCE_SLOTS {
        assert!(b.take_retired().is_some());
    }
    assert!(b.take_retired().is_none());
    assert_eq!(b.residency().owned, 1);
}

#[test]
fn failed_voice_admission_never_pins_and_zero_weight_neighbor_has_no_render_reader() {
    let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
    let bindings = install(&mut e);
    let start = |id| Command::StartInstrument {
        id: VoiceId(id),
        instrument: Instrument::Piano,
        params: VoiceParams {
            velocity: 0.4375,
            ..params()
        },
    };
    e.command(start(1)).unwrap();
    assert_eq!(e.command(start(2)), Err(Error::Capacity));
    e.retire_piano_sample(bindings.0[1].unwrap()).unwrap();
    assert_eq!(
        e.take_retired_piano_sample().unwrap().token,
        bindings.0[1].unwrap()
    );
    e.retire_piano_sample(bindings.0[0].unwrap()).unwrap();
    assert!(e.take_retired_piano_sample().is_none());
    e.command(Command::Clean { id: VoiceId(1) }).unwrap();
    assert_eq!(
        e.take_retired_piano_sample().unwrap().token,
        bindings.0[0].unwrap()
    );
    assert_eq!(e.piano_resource_residency().owned, 0);
}

#[test]
fn zone_keys_index_their_own_slots_beside_the_bank_recordings() {
    use note_dsp::piano::{PreparedSample, SampleToken, MAX_ZONES, ZONE_ROOT};
    // Zone keys never alias a bank recording, and every bank key keeps its
    // place: a zone and the bank key that shares its layer byte coexist.
    assert_eq!(
        Key::zone(7),
        Key {
            root: ZONE_ROOT,
            layer: 7
        }
    );
    assert_eq!(Key::zone(7).zone_index(), Some(7));
    assert_eq!(Key { root: 60, layer: 7 }.zone_index(), None);
    assert!(Key::zone(0).valid() && Key::zone(255).valid());
    assert!(!Key { root: 1, layer: 7 }.valid());
    assert_eq!(MAX_ZONES, 256);
    let mut bank = Bank::new();
    let pcm = |v: f32, frames: usize| {
        Pcm::new(48000.0, vec![v; frames].into_boxed_slice(), None).unwrap()
    };
    let token = |slot: u16| SampleToken {
        slot,
        generation: 1,
    };
    bank.insert(Key { root: 60, layer: 7 }, pcm(0.25, 256))
        .unwrap();
    // Zones are owned by token, never cached: two definitions (or the old
    // and new version of one during a swap) each hold their own zone 7.
    for (slot, frames) in [(10, 128), (11, 64), (12, 32)] {
        let key = if slot == 12 {
            Key::zone(255)
        } else {
            Key::zone(7)
        };
        bank.install(PreparedSample {
            token: token(slot),
            key,
            pcm: pcm(0.5, frames),
        })
        .unwrap();
    }
    assert_eq!(
        bank.get_token(token(10)).map(|p| p.info().frames),
        Some(128)
    );
    assert_eq!(bank.get_token(token(11)).map(|p| p.info().frames), Some(64));
    assert_eq!(bank.get_token(token(12)).map(|p| p.info().frames), Some(32));
    assert_eq!(bank.cached_token(Key::zone(7)), None);
    assert_eq!(
        bank.get(Key { root: 60, layer: 7 })
            .map(|p| p.info().frames),
        Some(256)
    );
    // Only the bank recording counts against the cache's limits.
    let residency = bank.residency();
    assert_eq!((residency.cached, residency.owned), (1, 4));
    assert_eq!(residency.cached_bytes, 256 * 4);
    assert_eq!(residency.owned_bytes, (256 + 128 + 64 + 32) * 4);
    // A retired zone with no readers comes back; the others stay.
    bank.retire(token(11)).unwrap();
    let back = bank.take_retired().unwrap();
    assert_eq!((back.token, back.key), (token(11), Key::zone(7)));
    assert!(bank.take_retired().is_none());
    assert!(bank.get_token(token(10)).is_some());
    assert!(bank.cached_token(Key { root: 60, layer: 7 }).is_some());
}
