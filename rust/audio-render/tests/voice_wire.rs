use note_audio_render::{
    voice_wire::{decode, encode, opcode},
    Control, Message,
};
use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    organ::Options,
    piano::{Bindings, SampleToken},
    voice_control::{EndKind, Ending},
    RenderCommand, VoiceParams,
};
fn message(control: Control) -> Message {
    Message {
        token: VoiceToken {
            slot: 1,
            generation: 7,
        },
        control,
    }
}
#[test]
fn canonical_all_nine_constructions_preserve_identity_options_and_original_clock() {
    for code in 0..9 {
        let instrument = Instrument::from_code(code).unwrap();
        let params = VoiceParams {
            start_time: 1.012,
            ..Default::default()
        };
        let destination = code as usize % 3;
        let control = match instrument {
            Instrument::Glass => Control::Start {
                params,
                destination,
            },
            Instrument::Organ => Control::StartOrgan {
                params,
                destination,
                options: Options {
                    registration: note_dsp::organ::Registration::Gospel,
                    percussion: true,
                },
            },
            Instrument::Piano | Instrument::Felt => Control::StartPendingPiano {
                params,
                destination,
                instrument,
            },
            _ => Control::StartInstrument {
                params,
                destination,
                instrument,
            },
        };
        let original = message(control);
        let packet = encode(original, 1.0).unwrap();
        let (actual, clock) = decode(&packet).unwrap();
        assert_eq!(format!("{actual:?}"), format!("{original:?}"));
        assert_eq!(clock, Some(1.0));
        assert_eq!(opcode(control), packet[0] as u32);
        assert!(encode(original, 2.0).is_none());
    }
}
#[test]
fn every_voice_effect_round_trips_without_construction_metadata() {
    let mut controls = vec![
        Control::Render(RenderCommand::Envelope {
            at: 1.0,
            held: 0.7,
            duration: 0.2,
        }),
        Control::Render(RenderCommand::ExponentialEnvelope {
            at: 1.0,
            held: 0.7,
            duration: 0.2,
        }),
        Control::Render(RenderCommand::Detune {
            mode: 10,
            cents: 150.0,
            requested_at: 1.0,
            tau: 0.025,
        }),
        Control::Render(RenderCommand::Volume {
            value: 0.37,
            requested_at: 1.0,
            tau: 0.03,
        }),
        Control::Render(RenderCommand::StopMode { mode: 1, at: 1.5 }),
        Control::Render(RenderCommand::CleanMode { mode: 1 }),
        Control::Render(RenderCommand::Disconnect),
        Control::AttachPiano {
            bindings: Bindings([
                Some(SampleToken {
                    slot: 256,
                    generation: 42,
                }),
                None,
            ]),
            semitones: 1.5,
        },
    ];
    for kind in [EndKind::Release, EndKind::Stop] {
        controls.push(Control::Envelope(Ending {
            kind,
            requested_at: 0.9,
            at: 1.0,
            held: 0.6,
            duration: 0.2,
        }));
    }
    for control in controls {
        let expected = message(control);
        let packet = encode(expected, 0.0).unwrap();
        let (actual, clock) = decode(&packet).unwrap();
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
        assert_eq!(clock, None);
        assert_eq!(opcode(control), packet[0] as u32);
    }
}
#[test]
fn invalid_packets_and_noncanonical_typed_resources_are_refused_before_submission() {
    let good = encode(message(Control::Render(RenderCommand::Disconnect)), 0.0).unwrap();
    for (field, value) in [
        (0, 10.0),
        (1, 0.0),
        // One slot past the pool (64 voices, 96 with native-headroom).
        (1, (note_audio_render::VOICES + 1) as f64),
        (2, 0.0),
        (2, 4294967296.0),
        (31, f64::NAN),
    ] {
        let mut packet = good;
        packet[field] = value;
        assert!(decode(&packet).is_none());
    }
    assert!(encode(
        message(Control::AttachPiano {
            bindings: Bindings([
                Some(SampleToken {
                    slot: 0,
                    generation: 0
                }),
                None
            ]),
            semitones: 0.0
        }),
        0.0
    )
    .is_none());
    assert!(encode(
        message(Control::StartInstrument {
            instrument: Instrument::Piano,
            params: VoiceParams::default(),
            destination: 0
        }),
        0.0
    )
    .is_none());
}
