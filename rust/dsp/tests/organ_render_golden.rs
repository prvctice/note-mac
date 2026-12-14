//! Pins the hand-written Organ renders bit for bit, so changes to how Organ
//! voices, the key click and the destination cabinets are constructed can
//! prove they leave the audio unchanged.
//!
//! The test acts as the host: it decides single-trigger percussion with the
//! destination key ledger (`organ_keys::Keys`), schedules releases and stops,
//! sends the logical `Clean` after each release, and drives the shared
//! rotary speed and scanner chorus mid-phrase. Scenarios cover all four
//! registrations (the key click sounds on every one but Original), legato
//! and chords on two destinations (percussion only on the first key), the
//! whole key range including fold-back keys and the percussion ratio clamp
//! (key 115 clamps at 44.1 kHz only), brightness, pitch bend, volume, dry
//! voices with percussion forced on and off, and cabinets activated with
//! non-default settings.
#[path = "golden/organ.rs"]
mod golden;
use golden::*;

#[test]
fn hand_written_organ_renders_are_pinned() {
    let hashes = hashes(&mut command_start, &|engine| {
        prepare_reference(engine, false)
    });
    eprintln!("{hashes:x?}");
    for ((rate, scenario, hash), expected) in hashes.iter().zip(PINNED) {
        assert_eq!(*hash, expected, "scenario {scenario} at {rate} Hz");
    }
}

/// The profile API with the hand-written profile, bank and cabinets is the
/// same Organ.
#[test]
fn organ_profile_path_renders_the_pinned_bits() {
    let hashes = hashes(&mut profile_start, &|engine| {
        prepare_reference(engine, true)
    });
    for ((rate, scenario, hash), expected) in hashes.iter().zip(PINNED) {
        assert_eq!(*hash, expected, "scenario {scenario} at {rate} Hz");
    }
}

#[test]
fn organ_profile_and_preparation_refusals() {
    let rate = 48000.0;
    let params = VoiceParams {
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let options = Options {
        registration: Registration::Jazz,
        percussion: true,
    };
    let profile = InstrumentProfile::organ(rate, params, options).unwrap();
    let voice = profile.organ_voice().unwrap();
    assert_eq!(
        voice,
        VoiceProfile {
            percussion: Some(Percussion {
                index: 9,
                stop: 0.2
            }),
            click: Some(Click {
                index: 10,
                burst: NoiseBurst::ORGAN,
                highpass: 900.0,
                q: 0.707,
                gain: 0.025,
            }),
            trigger: None,
            wheels: None,
        }
    );
    assert!(voice.valid(profile.mode_mask));
    let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
    // Not prepared.
    assert_eq!(
        engine.start_organ_profile(VoiceId(1), params, profile, None, organ_route(None)),
        Err(Error::NotPrepared)
    );
    engine.prepare_organ().unwrap();
    // A modal profile without Organ data, and invalid Organ data.
    let modal = InstrumentProfile::from_parts(profile.parts());
    let broken = [
        VoiceProfile {
            percussion: Some(Percussion {
                index: 11,
                stop: 0.2,
            }),
            ..voice
        },
        VoiceProfile {
            percussion: Some(Percussion {
                index: 9,
                stop: f64::NAN,
            }),
            ..voice
        },
        VoiceProfile {
            click: voice.click.map(|c| Click { index: 9, ..c }),
            ..voice
        },
        VoiceProfile {
            click: voice.click.map(|c| Click {
                burst: NoiseBurst {
                    seconds: 0.0,
                    ..c.burst
                },
                ..c
            }),
            ..voice
        },
    ];
    assert_eq!(
        engine.start_organ_profile(VoiceId(1), params, modal, None, organ_route(None)),
        Err(Error::InvalidParameter)
    );
    for organ in broken {
        assert!(!organ.valid(profile.mode_mask));
        let p = InstrumentProfile::with_organ(profile.parts(), organ);
        assert_eq!(
            engine.start_organ_profile(VoiceId(1), params, p, None, organ_route(None)),
            Err(Error::InvalidParameter)
        );
    }
    // A click that names another burst than the prepared bank's.
    let other = VoiceProfile {
        click: voice.click.map(|c| Click {
            burst: NoiseBurst {
                seed: Some(88),
                ..c.burst
            },
            ..c
        }),
        ..voice
    };
    assert_eq!(
        engine.start_organ_profile(
            VoiceId(1),
            params,
            InstrumentProfile::with_organ(profile.parts(), other),
            None,
            organ_route(None)
        ),
        Err(Error::InvalidParameter)
    );
    assert_eq!(engine.active_voices(), 0);
    assert_eq!(
        engine.prepare_organ_with(Some(NoiseBurst {
            seed: Some(88),
            ..NoiseBurst::ORGAN
        })),
        Err(Error::InvalidParameter)
    );
    engine.prepare_organ_with(Some(NoiseBurst::ORGAN)).unwrap();
    // Cabinet profiles: invalid data, then a different profile after preparation.
    let mut bad = Profile::ORGAN;
    bad.rotors[1].doppler = 0.5;
    assert_eq!(
        engine.prepare_organ_destinations_with(2, bad, ORGAN_BUS),
        Err(Error::InvalidParameter)
    );
    engine.prepare_organ_destinations(2).unwrap();
    engine
        .prepare_organ_destinations_with(2, Profile::ORGAN, ORGAN_BUS)
        .unwrap();
    let mut other = Profile::ORGAN;
    other.speeds[1] = [5.0, 6.0];
    assert_eq!(
        engine.prepare_organ_destinations_with(2, other, ORGAN_BUS),
        Err(Error::PreparationAfterStart)
    );
    engine
        .start_organ_profile(VoiceId(1), params, profile, Some(1), organ_route(Some(1)))
        .unwrap();
    assert_eq!(engine.active_voices(), 1);
}
