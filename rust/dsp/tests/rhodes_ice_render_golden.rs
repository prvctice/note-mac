//! Pins the hand-written Rhodes and Ice renders bit for bit, so changes to how
//! their voices are constructed can prove they leave the audio unchanged.
//! The phrase covers velocities (including out-of-range ones), the key range
//! and fractional keys, sub-sample onsets, brightness and release settings,
//! short, held and pedal-held notes, overlapping voices, a pitch bend, a
//! volume change, a stolen (stopped) voice, and a silent gap after which new
//! voices meet the instrument's shared modulation clock (Rhodes's tremolo and
//! chorus LFOs, Ice's tape wow and flutter) where it paused.
#[path = "golden/rhodes_ice.rs"]
mod golden;
use golden::*;

#[test]
fn hand_written_rhodes_and_ice_renders_are_pinned() {
    let mut hashes = Vec::new();
    for rate in [48000.0, 44100.0] {
        for instrument in [Instrument::Rhodes, Instrument::Ice] {
            let samples = render(instrument, rate);
            assert!(samples.iter().any(|s| s.abs() > 0.01));
            // The silent gap really is silent, and the phrase after it sounds.
            let frame = |t: f64| (t * rate) as usize * 2;
            assert!(samples[frame(6.8)..frame(7.2)].iter().all(|s| *s == 0.0));
            assert!(samples[frame(7.3)..frame(7.8)]
                .iter()
                .any(|s| s.abs() > 0.01));
            let hash = fnv(&samples);
            // The profile API with the hand-written profiles is the same voice.
            assert_eq!(fnv(&render_via_profiles(instrument, rate)), hash);
            hashes.push((instrument, rate, hash));
        }
    }
    eprintln!("{hashes:x?}");
    for ((instrument, rate, hash), expected) in hashes.iter().zip(PINNED) {
        assert_eq!(*hash, expected, "{instrument:?} at {rate} Hz");
    }
}

#[test]
fn profile_starts_refuse_outside_routes_bursts_scopes_and_invalid_profiles() {
    let rate = 48000.0;
    let params = VoiceParams {
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let tine = TineProfile::new(params);
    let strings = StringProfile::new(params);
    let modes = InstrumentProfile::new(Instrument::Ice, rate, params).unwrap();
    assert!(tine.valid() && strings.valid());

    let mut engine = InstrumentEngine::<4>::new(rate).unwrap();
    assert_eq!(
        engine.start_tine(VoiceId(1), params, tine, on(Instrument::Rhodes)),
        Err(Error::NotPrepared)
    );
    assert_eq!(
        engine.start_strings(VoiceId(1), params, modes, strings, on(Instrument::Ice)),
        Err(Error::NotPrepared)
    );
    engine.prepare_rhodes(&uniforms(rate)).unwrap();
    engine.prepare_ice().unwrap();
    // Preparing again with the same burst is a no-op; another is refused.
    engine
        .prepare_tine(&uniforms(rate), NoiseBurst::RHODES)
        .unwrap();
    let longer = NoiseBurst {
        seconds: 0.07,
        ..NoiseBurst::RHODES
    };
    assert_eq!(
        engine.prepare_tine(&uniforms(rate), longer),
        Err(Error::InvalidParameter)
    );
    assert_eq!(
        engine.prepare_strings(NoiseBurst::RHODES),
        Err(Error::InvalidParameter)
    );
    // Routes outside the engine's destinations or instrument buses.
    let outside = Route {
        destination: 0,
        bus: note_dsp::instrument::BUSES,
    };
    assert_eq!(
        engine.start_tine(VoiceId(1), params, tine, outside),
        Err(Error::InvalidParameter)
    );
    assert_eq!(
        engine.start_strings(
            VoiceId(1),
            params,
            modes,
            strings,
            Route {
                destination: 1,
                ..on(Instrument::Ice)
            }
        ),
        Err(Error::InvalidParameter)
    );
    // Invalid profiles.
    let mut bad_stage = tine;
    bad_stage.tone.ends[1] = bad_stage.tone.ends[0];
    let mut wide_delay = tine;
    wide_delay.delay = 0.0495;
    for broken in [
        TineProfile {
            index: [f32::NAN, 1.0],
            ..tine
        },
        TineProfile {
            delay_mod: Some(2),
            ..tine
        },
        TineProfile {
            noise: NoiseBurst::ICE,
            ..tine
        },
        bad_stage,
        wide_delay,
    ] {
        assert!(!broken.valid());
        assert_eq!(
            engine.start_tine(VoiceId(1), params, broken, on(Instrument::Rhodes)),
            Err(Error::InvalidParameter)
        );
    }
    for broken in [
        StringProfile {
            tape: Some(1),
            ..strings
        },
        StringProfile {
            drive: f32::INFINITY,
            ..strings
        },
        StringProfile {
            noise: NoiseBurst::RHODES,
            ..strings
        },
    ] {
        assert!(!broken.valid());
        assert_eq!(
            engine.start_strings(VoiceId(1), params, modes, broken, on(Instrument::Ice)),
            Err(Error::InvalidParameter)
        );
    }
    let mut parts = modes.parts();
    parts.modes[0].waveform = None;
    assert_eq!(
        engine.start_strings(
            VoiceId(1),
            params,
            InstrumentProfile::from_parts(parts),
            strings,
            on(Instrument::Ice)
        ),
        Err(Error::InvalidParameter)
    );
    // A valid profile naming a burst the bank was not prepared with.
    let other_burst = TineProfile {
        noise: longer,
        ..tine
    };
    assert!(other_burst.valid());
    assert_eq!(
        engine.start_tine(VoiceId(1), params, other_burst, on(Instrument::Rhodes)),
        Err(Error::NotPrepared)
    );
    assert_eq!(engine.active_voices(), 0);
    // The first voice of each family starts its instrument scope; later
    // voices must share it.
    engine
        .start_tine(VoiceId(1), params, tine, on(Instrument::Rhodes))
        .unwrap();
    engine
        .start_strings(VoiceId(2), params, modes, strings, on(Instrument::Ice))
        .unwrap();
    let mut faster = tine;
    faster.scope.modulators[0] = Modulator::single(4.0, 0.62);
    assert_eq!(
        engine.start_tine(VoiceId(3), params, faster, on(Instrument::Rhodes)),
        Err(Error::InvalidParameter)
    );
    let mut flutter = strings;
    flutter.scope.modulators[0].lfos[1].depth = 1.7;
    assert_eq!(
        engine.start_strings(VoiceId(3), params, modes, flutter, on(Instrument::Ice)),
        Err(Error::InvalidParameter)
    );
    assert_eq!(engine.active_voices(), 2);
}
