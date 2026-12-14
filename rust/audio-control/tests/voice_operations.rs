use note_audio_control::{Advance, Command, Effect, Reply, Voice};
use note_audio_render::{Control, Renderer};
use note_dsp::{
    instrument::Instrument,
    live_timing::{LeasePool, VoiceToken},
    voice_control::TimerId,
    RenderCommand, VoiceParams,
};

fn voice(kind: Instrument, generation: u32) -> Voice {
    Voice::prepare(
        48000,
        VoiceToken {
            slot: 1,
            generation,
        },
        kind,
        VoiceParams {
            start_time: 0.012,
            ..Default::default()
        },
        0,
        Default::default(),
    )
    .unwrap()
    .0
}
fn run(voice: &mut Voice, command: Command, gain: Option<f32>) -> Vec<Effect> {
    let mut operation = voice.begin(command);
    let mut reply = Reply::Done;
    let mut clock = 0.2;
    let mut effects = Vec::new();
    loop {
        let effect = match voice.advance(&mut operation, reply) {
            Advance::Complete => break,
            Advance::Effect(effect) => effect,
            other => panic!("Unexpected advance {other:?}"),
        };
        effects.push(effect);
        reply = match effect {
            Effect::ReadClock => {
                clock += 0.001;
                Reply::Number(clock)
            }
            Effect::ReadRhodesGain(_) => Reply::RhodesGain(gain),
            Effect::StartTimer { .. } => Reply::Timer(TimerId(7)),
            _ => Reply::Done,
        };
    }
    effects
}
#[test]
fn all_nine_use_their_real_controller_for_per_note_volume_and_pitch() {
    for code in 0..9 {
        let kind = Instrument::from_code(code).unwrap();
        let mut v = voice(kind, 1);
        run(&mut v, Command::Initialize, None);
        if code >= 7 {
            v.attach_prepared_sources(v.prepared_mask()).unwrap();
        }
        let volume = run(&mut v, Command::Volume(0.37), None);
        let messages = volume
            .iter()
            .filter_map(|e| {
                if let Effect::Message(m) = e {
                    Some(m)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(messages.len(), 1, "{kind:?}");
        assert!(matches!(
            messages[0].control,
            Control::Render(RenderCommand::Volume {
                value: 0.37,
                tau: 0.03,
                ..
            })
        ));
        let bend = run(&mut v, Command::PitchBend(1.5), None);
        let times = bend
            .iter()
            .filter_map(|e| match e {
                Effect::Message(m) => match m.control {
                    Control::Render(RenderCommand::Detune { requested_at, .. }) => {
                        Some(requested_at)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            times.len(),
            if kind == Instrument::Rhodes {
                4
            } else {
                v.mode_mask().count_ones() as usize
            }
        );
        assert!(
            times.windows(2).all(|w| w[1] > w[0]),
            "Each source must read its own host clock"
        );
    }
}
#[test]
fn pending_recordings_do_not_expose_sources_and_release_blocks_late_adoption() {
    for kind in [Instrument::Piano, Instrument::Felt] {
        let mut v = voice(kind, 1);
        let bend = run(&mut v, Command::PitchBend(1.5), None);
        assert!(!bend.iter().any(|e| matches!(e, Effect::Message(_))));
        assert_eq!(v.state().pitch_bend, Some(1.5));
        let release = run(&mut v, Command::Release { at: None }, None);
        assert!(matches!(
            release.first(),
            Some(Effect::CancelPendingSamples)
        ));
        assert_eq!(
            v.attach_prepared_sources(v.prepared_mask()),
            Err(note_dsp::Error::InvalidParameter)
        );
        assert!(!release.iter().any(|e| matches!(
            e,
            Effect::Message(note_audio_render::Message {
                control: Control::Render(RenderCommand::StopMode { .. }),
                ..
            })
        )));
    }
}
#[test]
fn stale_operation_and_bad_reply_cannot_mutate_a_reused_generation() {
    let mut old = voice(Instrument::Glass, 1);
    let mut op = old.begin(Command::Release { at: None });
    assert!(matches!(
        old.advance(&mut op, Reply::Done),
        Advance::Effect(Effect::CancelPendingSamples)
    ));
    let mut fresh = voice(Instrument::Glass, 2);
    let mut restarted_graph = voice(Instrument::Glass, 1);
    assert!(matches!(
        restarted_graph.advance(&mut op, Reply::Done),
        Advance::StaleOperation
    ));
    assert!(!restarted_graph.state().released);
    assert!(matches!(
        fresh.advance(&mut op, Reply::Done),
        Advance::StaleOperation
    ));
    assert!(!fresh.state().released);
    assert!(matches!(
        old.advance(&mut op, Reply::Done),
        Advance::Effect(Effect::ReadClock)
    ));
    assert!(matches!(
        old.advance(&mut op, Reply::Timer(TimerId(1))),
        Advance::InvalidReply
    ));
    assert!(matches!(
        old.advance(&mut op, Reply::Number(0.2)),
        Advance::Effect(Effect::Message(_))
    ));
}
#[test]
fn rhodes_anchors_to_actual_published_gain_and_initial_value_is_explicit() {
    for gain in [None, Some(0.2345f32)] {
        let mut v = voice(Instrument::Rhodes, 1);
        let effects = run(&mut v, Command::Release { at: None }, gain);
        assert!(effects
            .iter()
            .any(|e| matches!(e, Effect::ReadRhodesGain(_))));
        let held = effects
            .iter()
            .find_map(|e| match e {
                Effect::Message(m) => match m.control {
                    Control::Render(RenderCommand::ExponentialEnvelope { held, .. }) => Some(held),
                    _ => None,
                },
                _ => None,
            })
            .unwrap();
        assert_eq!(held, f64::from(gain.unwrap_or(1.0)));
    }
}
#[test]
fn logical_cleanup_keeps_lease_until_the_real_renderer_acknowledges_retirement() {
    let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
    let mut leases = LeasePool::<1>::default();
    let token = leases.reserve().unwrap();
    let (mut v, construction) = Voice::prepare(
        48000,
        token,
        Instrument::Glass,
        VoiceParams {
            start_time: 0.012,
            ..Default::default()
        },
        0,
        Default::default(),
    )
    .unwrap();
    port.commands.push(construction).unwrap();
    for effect in run(&mut v, Command::Clean, None) {
        if let Effect::Message(message) = effect {
            port.commands.push(message).unwrap();
        }
    }
    assert!(v.state().ended);
    assert_eq!(leases.active(), 1);
    assert!(leases.reserve().is_none());
    renderer.output(&mut [0.0; 256], 2, false);
    while let Ok(ack) = port.acknowledgments.pop() {
        if let note_audio_render::Ack::Retired(token) = ack {
            assert!(leases.retire(token));
        }
    }
    let reused = leases.reserve().unwrap();
    assert_eq!(reused.slot, token.slot);
    assert_ne!(reused.generation, token.generation);
}

/// The website Rhodes controller's release, answered either with the
/// release setting (its bundled mapping) or with heard seconds: the
/// effects it emits.
fn website_release(
    reply: note_core::rhodes_control::Reply,
) -> Vec<note_core::rhodes_control::Effect> {
    use note_core::rhodes_control::{
        Advance as A, Command as C, Control, Effect as E, Operation, Reply as R,
    };
    let mut control = Control::new(0.012);
    let mut op = Operation::new(C::Release);
    let mut next = R::Done;
    let mut effects = Vec::new();
    loop {
        let effect = match control.advance(&mut op, next) {
            A::Effect(effect) => effect,
            A::Complete => return effects,
            other => panic!("{other:?}"),
        };
        effects.push(effect);
        next = match effect {
            E::Clock => R::Number(0.2),
            E::CompareAt(_) => R::Bool(false),
            E::ReleaseSetting => reply,
            E::ReadEnvelope => R::Number(0.75),
            E::NodeCount => R::Count(0),
            _ => R::Done,
        };
    }
}
#[test]
fn the_built_in_rhodes_releases_over_its_compiled_release_bit_for_bit() {
    // The tine controller now answers the release with the compiled
    // definition's heard seconds. For the bundled Rhodes that is the
    // website controller's own mapping of the setting, to the bit.
    let builtins = note_audio_render::instruments().unwrap();
    let mut checked = 0;
    for rate in [22050.0, 44100.0, 48000.0, 96000.0] {
        for release in [
            0.0, 1e-9, 0.001, 0.05, 0.1, 0.25, 0.3, 0.5, 0.6, 0.7, 0.72, 1.0, 1.1999999, 1.2,
            1.2000001, 1.5, 2.0, 5.0, 10.0,
        ] {
            let params = VoiceParams {
                release,
                ..Default::default()
            };
            let Ok((profile, _)) =
                builtins.envelope(Instrument::Rhodes, rate, params, Default::default())
            else {
                continue;
            };
            let setting = website_release(note_core::rhodes_control::Reply::Number(release));
            let seconds =
                website_release(note_core::rhodes_control::Reply::Seconds(profile.release));
            assert_eq!(
                format!("{setting:?}"),
                format!("{seconds:?}"),
                "release {release}"
            );
            let website = release.min(1.2) * 0.55 + 0.06;
            assert_eq!(
                profile.release.to_bits(),
                website.to_bits(),
                "release {release}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 70, "{checked}");
    // And through the shared logical controller: the envelope it sends
    // ends where the website's mapping ends it.
    for release in [0.1, 0.7, 1.0, 3.0] {
        let mut v = Voice::prepare(
            48000,
            VoiceToken {
                slot: 1,
                generation: 1,
            },
            Instrument::Rhodes,
            VoiceParams {
                start_time: 0.012,
                release,
                ..Default::default()
            },
            0,
            Default::default(),
        )
        .unwrap()
        .0;
        let duration = run(&mut v, Command::Release { at: None }, None)
            .iter()
            .find_map(|e| match e {
                Effect::Message(m) => match m.control {
                    Control::Render(RenderCommand::ExponentialEnvelope {
                        at, duration, ..
                    }) => Some((at, duration)),
                    _ => None,
                },
                _ => None,
            })
            .unwrap();
        let expected = (duration.0 + (release.min(1.2) * 0.55 + 0.06)) - duration.0;
        assert_eq!(
            duration.1.to_bits(),
            expected.to_bits(),
            "release {release}"
        );
    }
}
#[test]
fn a_custom_tine_definition_releases_over_its_own_release_mapping() {
    let mut value: serde_json::Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    value["id"] = "long-ep".into();
    value["controls"]["release"] =
        serde_json::json!({ "seconds": "release * 2", "inverse": "heard / 2" });
    let compiled = note_instrument::compile(&value.to_string()).unwrap();
    let params = VoiceParams {
        start_time: 0.012,
        release: 1.0,
        ..Default::default()
    };
    let (mut v, _) = Voice::prepare_custom(
        48000,
        VoiceToken {
            slot: 1,
            generation: 1,
        },
        &compiled,
        &compiled.default_controls(),
        0,
        1,
        params,
        0,
    )
    .unwrap();
    let duration = run(&mut v, Command::Release { at: None }, None)
        .iter()
        .find_map(|e| match e {
            Effect::Message(m) => match m.control {
                Control::Render(RenderCommand::ExponentialEnvelope { duration, .. }) => {
                    Some(duration)
                }
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    // The bundled mapping caps the heard release at 0.72 s.
    assert!(duration > 0.72, "{duration}");
    assert!((duration - 2.0).abs() < 1e-9, "{duration}");
    assert_eq!(compiled.heard_release(1.0), Some(2.0));
}
/// The stock Piano (the resonator piano) through the Suite controller: its
/// start is ready (no recordings to wait for), its key up is the damper (the
/// release envelope carries the logical release, which the renderer reads
/// as the key up and applies no fade), and a stop fades in 8 ms.
#[test]
fn the_stock_piano_comes_up_on_its_damper_and_stops_with_a_fade() {
    let compiled = note_instrument::compile(note_instrument::suite("note-piano").unwrap()).unwrap();
    assert_eq!(compiled.family(), note_instrument::Family::Resonator);
    let params = VoiceParams {
        start_time: 0.012,
        ..Default::default()
    };
    let prepare = || {
        Voice::prepare_custom(
            48000,
            VoiceToken {
                slot: 1,
                generation: 1,
            },
            &compiled,
            &compiled.default_controls(),
            0,
            1,
            params,
            0,
        )
        .unwrap()
    };
    let (mut v, start) = prepare();
    assert!(matches!(
        start.control,
        Control::StartCustom { pending: false, .. }
    ));
    assert_eq!(v.mode_mask(), 1);
    let envelope = |effects: &[Effect]| {
        effects
            .iter()
            .find_map(|e| match e {
                Effect::Message(m) => match m.control {
                    Control::Envelope(ending) => Some(ending.duration),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    };
    let released = run(&mut v, Command::Release { at: None }, None);
    assert_eq!(
        envelope(&released),
        note_instrument::compile::RESONATOR_TAIL_SECONDS
    );
    assert!(v.state().released);
    let (mut s, _) = prepare();
    let stopped = run(&mut s, Command::Stop, None);
    assert_eq!(envelope(&stopped), 0.008);
}
