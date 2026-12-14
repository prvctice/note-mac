//! Pins the hand-written Piano and Felt renders bit for bit, so changes to how
//! sampled voices are constructed can prove they leave the audio unchanged.
//! Synthetic, deterministic recordings (mono and stereo, different lengths)
//! stand in for the Salamander set; the phrase covers velocity-layer
//! crossfades, the zero-weight neighbor, zone edges and fractional keys,
//! brightness, release settings, pitch bend, a pending start attached later,
//! held notes that outlive their recordings and an overlapping chord.
#[path = "golden/piano.rs"]
mod golden;
use golden::*;

#[test]
fn hand_written_piano_and_felt_renders_are_pinned() {
    let mut hashes = Vec::new();
    for rate in [48000.0, 44100.0] {
        for instrument in [Instrument::Piano, Instrument::Felt] {
            let samples = render(instrument, rate, false);
            assert!(samples.iter().any(|s| s.abs() > 0.01));
            let hash = fnv(&samples);
            // The profile API with the hand-written profile is the same voice.
            assert_eq!(fnv(&render(instrument, rate, true)), hash);
            hashes.push((instrument, rate, hash));
        }
    }
    eprintln!("{hashes:x?}");
    for ((instrument, rate, hash), expected) in hashes.iter().zip(PINNED) {
        assert_eq!(*hash, expected, "{instrument:?} at {rate} Hz");
    }
}

#[test]
fn start_sampled_refuses_outside_routes_and_invalid_profiles() {
    let rate = 48000.0;
    let mut engine = InstrumentEngine::<2>::new(rate).unwrap();
    let params = VoiceParams {
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let profile = SampledProfile::new(rate, params, false).unwrap();
    assert!(profile.valid());
    // No bank yet.
    assert_eq!(
        engine.start_sampled(VoiceId(1), params, profile, true, on(Instrument::Piano)),
        Err(Error::NotPrepared)
    );
    prepare(&mut engine, rate);
    assert_eq!(
        engine.start_sampled(
            VoiceId(1),
            params,
            profile,
            false,
            Route {
                destination: 0,
                bus: note_dsp::instrument::BUSES,
            }
        ),
        Err(Error::InvalidParameter)
    );
    for broken in [
        SampledProfile {
            offset: f64::NAN,
            ..profile
        },
        SampledProfile {
            plan: note_dsp::piano::Plan {
                root: 22,
                ..profile.plan
            },
            ..profile
        },
        SampledProfile {
            plan: note_dsp::piano::Plan {
                attack: 0.0,
                ..profile.plan
            },
            ..profile
        },
        SampledProfile {
            plan: note_dsp::piano::Plan {
                required: 3,
                ..profile.plan
            },
            ..profile
        },
    ] {
        assert!(!broken.valid());
        assert_eq!(
            engine.start_sampled(VoiceId(1), params, broken, false, on(Instrument::Piano)),
            Err(Error::InvalidParameter)
        );
    }
    assert_eq!(engine.active_voices(), 0);
    engine
        .start_sampled(VoiceId(1), params, profile, false, on(Instrument::Felt))
        .unwrap();
    assert_eq!(engine.active_voices(), 1);
}
