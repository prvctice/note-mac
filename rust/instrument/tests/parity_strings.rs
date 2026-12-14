//! The string family (Ice): hand-written construction versus the compiled
//! definition.
//!
//! Two levels of evidence: the modal profile and every `StringProfile` field
//! are bit-identical over a dense input grid, and a phrase set renders
//! through the Ice voice on both paths at 48 kHz and nulls (worst case
//! reported; threshold -90 dB), including overlapping voices that share the
//! instrument's tape wow and flutter.
mod common;
use common::host::{render, Played};
use common::{definition, null_db, RATE, THRESHOLD_DB};
use note_dsp::ice::StringProfile;
use note_dsp::instrument::{Instrument, InstrumentProfile};
use note_dsp::{Error, VoiceParams};
use note_instrument::{bundled, compile_value, CompiledInstrument, Family};

/// Float `Debug` output round-trips, so equal strings are equal bits (and
/// distinguish -0.0 from 0.0).
fn bits<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}")
}

/// The hand-written path: Ice's modal profile, then the graph constants.
fn hand(rate: f64, p: VoiceParams) -> Result<(InstrumentProfile, StringProfile), Error> {
    Ok((
        InstrumentProfile::new(Instrument::Ice, rate, p)?,
        StringProfile::new(p),
    ))
}

fn compare(def: &CompiledInstrument, rate: f64, p: VoiceParams) {
    let compiled = def.string_profiles(rate, &p, &def.default_controls());
    match (hand(rate, p), compiled) {
        (Ok((modes, strings)), Ok((compiled_modes, compiled_strings))) => {
            // Every modal field, including the disabled slots' filler.
            assert_eq!(
                bits(&modes.parts()),
                bits(&compiled_modes.parts()),
                "modal parts at rate {rate}, {p:?}"
            );
            assert_eq!(
                bits(&strings),
                bits(&compiled_strings),
                "at rate {rate}, {p:?}"
            );
            assert!(compiled_strings.valid(), "{p:?}");
        }
        (Err(a), Err(b)) => assert_eq!(a, b, "{p:?}"),
        (a, b) => panic!("{p:?}: hand {:?} vs compiled {:?}", a.err(), b.err()),
    }
}

#[test]
fn profiles_are_bit_identical_over_a_dense_grid() {
    let def = definition("ice");
    assert_eq!(def.family(), Family::Strings);
    assert_eq!(def.id(), Instrument::Ice.id());
    let mut cases = 0u64;
    for rate in [32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192000.0] {
        for half_key in 0..=254 {
            for velocity in [-0.2, 0.0, 0.005, 0.05, 0.4, 0.7, 0.8, 1.0, 1.2] {
                for brightness in [0.05, 0.4, 1.0, 1.6, 3.0] {
                    compare(
                        &def,
                        rate,
                        VoiceParams {
                            midi: half_key as f64 * 0.5,
                            velocity,
                            brightness,
                            ..VoiceParams::default()
                        },
                    );
                    cases += 1;
                }
            }
        }
        for midi in [21.0, 60.0, 108.0] {
            for release in [0.0, 0.05, 0.3, 0.7, 1.2, 1.3, 2.0, 10.0] {
                for attack in [0.0, 0.016, 0.3, 4.0] {
                    compare(
                        &def,
                        rate,
                        VoiceParams {
                            midi,
                            release,
                            attack,
                            ..VoiceParams::default()
                        },
                    );
                    cases += 1;
                }
            }
        }
    }
    // Invalid inputs fail the same way on both paths.
    for (rate, p) in invalid_inputs() {
        compare(&def, rate, p);
        cases += 1;
    }
    eprintln!("ice profile grid: {cases} cases bit-identical");
}

pub fn invalid_inputs() -> Vec<(f64, VoiceParams)> {
    let d = VoiceParams::default;
    vec![
        (0.0, d()),
        (-48000.0, d()),
        (f64::NAN, d()),
        (f64::INFINITY, d()),
        (
            RATE,
            VoiceParams {
                midi: f64::NAN,
                ..d()
            },
        ),
        (RATE, VoiceParams { midi: 1e6, ..d() }),
        (
            RATE,
            VoiceParams {
                velocity: f64::INFINITY,
                ..d()
            },
        ),
        (
            RATE,
            VoiceParams {
                release: f64::NAN,
                ..d()
            },
        ),
        (
            RATE,
            VoiceParams {
                brightness: f64::NAN,
                ..d()
            },
        ),
        (
            RATE,
            VoiceParams {
                volume: 1e300,
                ..d()
            },
        ),
        (
            RATE,
            VoiceParams {
                attack: f64::NAN,
                ..d()
            },
        ),
        (
            RATE,
            VoiceParams {
                start_time: f64::INFINITY,
                ..d()
            },
        ),
    ]
}

fn cases() -> Vec<(String, Vec<Played>)> {
    let start = 0.0103; // between samples
    let mut cases = Vec::new();
    let one = |midi: f64, velocity: f64, hold: f64| vec![Played::new(midi, velocity, start, hold)];
    let keys = [21.0, 36.0, 48.0, 60.0, 72.0, 84.0, 96.0, 108.0];
    for velocity in [0.05, 0.4, 0.8, 1.0] {
        for midi in keys {
            for (label, hold) in [("short", 0.15), ("held", 1.5)] {
                cases.push((
                    format!("v={velocity} key={midi} {label}"),
                    one(midi, velocity, hold),
                ));
            }
        }
    }
    for midi in [0.0, 12.0, 61.37, 115.0, 127.0] {
        cases.push((format!("key={midi}"), one(midi, 0.7, 0.4)));
    }
    for velocity in [0.0, 1.3, -0.2] {
        cases.push((format!("v={velocity} (clamped)"), one(60.0, velocity, 0.4)));
    }
    for brightness in [0.05, 0.4, 1.6, 3.0] {
        for midi in [48.0, 84.0] {
            let mut n = one(midi, 0.8, 0.6);
            n[0].params.brightness = brightness;
            cases.push((format!("b={brightness} key={midi}"), n));
        }
    }
    for release in [0.05, 0.7, 2.0, 5.0] {
        for (label, hold) in [("short", 0.15), ("held", 1.5)] {
            let mut n = one(64.0, 0.8, hold);
            n[0].params.release = release;
            cases.push((format!("release={release} {label}"), n));
        }
    }
    // Long notes held through every amp stage (9 s at the low end).
    for (midi, velocity) in [(36.0, 0.9), (60.0, 0.5), (96.0, 0.7)] {
        cases.push((format!("key={midi} held 10 s"), one(midi, velocity, 10.0)));
    }
    // Bend, volume, a stolen voice.
    let mut n = one(62.0, 0.66, 1.0);
    n[0].bend = Some((0.2, 1.5));
    cases.push(("bend".into(), n));
    let mut n = one(65.0, 0.5, 1.0);
    n[0].volume = Some((0.15, 0.4));
    cases.push(("volume".into(), n));
    let mut n = one(69.0, 0.75, 2.0);
    n[0].stop = Some(0.25);
    cases.push(("stolen".into(), n));
    // Overlapping phrases: voices share the tape wow and flutter, which
    // starts with the first voice and pauses while nothing sounds.
    let phrase = |notes: &[(f64, f64, f64, f64)]| -> Vec<Played> {
        notes
            .iter()
            .map(|&(midi, velocity, at, hold)| Played::new(midi, velocity, start + at, hold))
            .collect()
    };
    cases.push((
        "polyphonic phrase".into(),
        phrase(&[
            (48.0, 0.6, 0.0, 1.6),
            (55.0, 0.5, 0.0, 1.6),
            (64.0, 0.7, 0.02, 1.2),
            (67.0, 0.9, 0.4, 0.5),
            (72.0, 1.0, 0.8, 0.12),
            (108.0, 0.8, 1.0, 0.3),
        ]),
    ));
    let mut pedal = phrase(&[
        (52.0, 0.45, 0.0, 1.35),
        (59.0, 0.5, 0.02, 1.33),
        (64.0, 0.6, 0.04, 1.31),
        (64.0, 0.8, 0.6, 0.75),
        (40.0, 0.95, 0.5, 3.0),
        // After a silent gap: the shared tape resumes where it paused.
        (57.0, 0.7, 6.5, 0.6),
        (76.0, 0.3, 6.55, 0.3),
    ]);
    pedal[3].params.brightness = 1.4;
    cases.push(("pedal passage, gap, restart".into(), pedal));
    cases
}

#[test]
fn phrase_set_renders_null_against_the_hand_written_voice() {
    let def = definition("ice");
    let mut worst = (f64::NEG_INFINITY, String::new());
    let (mut exact, mut seconds) = (0, 0.0);
    let cases = cases();
    for (label, notes) in &cases {
        let a = render(Instrument::Ice, &def, notes, RATE, false);
        let b = render(Instrument::Ice, &def, notes, RATE, true);
        assert!(a.iter().any(|s| s.abs() > 1e-4), "{label}: silent");
        seconds += a.len() as f64 / 2.0 / RATE;
        let db = null_db(&a, &b);
        if db == f64::NEG_INFINITY {
            exact += 1;
        }
        if db > worst.0 || worst.1.is_empty() {
            worst = (db, label.clone());
        }
        assert!(db < THRESHOLD_DB, "{label}: null {db:.1} dB");
    }
    // The overlapping phrases at other sample rates.
    for rate in [44100.0, 96000.0] {
        for (label, notes) in cases.iter().rev().take(2) {
            let a = render(Instrument::Ice, &def, notes, rate, false);
            let b = render(Instrument::Ice, &def, notes, rate, true);
            let db = null_db(&a, &b);
            assert!(
                db == f64::NEG_INFINITY,
                "{label} at {rate} Hz: null {db:.1} dB"
            );
        }
    }
    eprintln!(
        "ice: {} cases, {seconds:.1} s rendered per path, {exact} bit-exact, worst null {} dB ({}); both phrases bit-exact at 44.1 and 96 kHz",
        cases.len(),
        worst.0,
        worst.1
    );
}

/// A changed definition must not pass as a null (the measurement can see
/// small differences), in the voice and in the instrument scope.
#[test]
fn null_measurement_detects_small_changes() {
    let original = definition("ice");
    let notes = vec![
        Played::new(60.0, 0.8, 0.0103, 1.0),
        Played::new(67.0, 0.6, 0.2, 0.8),
    ];
    let reference = render(Instrument::Ice, &original, &notes, RATE, false);
    for (label, path, value) in [
        (
            "amp body level 0.42 -> 0.4201",
            "/voice/chain/1/stages/1/to",
            serde_json::json!("(0.2 + v * 0.26) * 0.4201"),
        ),
        (
            "tape wow depth 5.5 -> 5.51 cents",
            "/instrument/modulators/0/lfos/0/depth",
            serde_json::json!(5.51),
        ),
        (
            "middle string detune 0.2 -> 0.201 cents",
            "/voice/sources/1/detune/base",
            serde_json::json!(0.201),
        ),
    ] {
        let mut doc: serde_json::Value = serde_json::from_str(bundled("ice").unwrap()).unwrap();
        *doc.pointer_mut(path).unwrap() = value;
        let changed = compile_value(&doc).unwrap();
        let db = null_db(
            &reference,
            &render(Instrument::Ice, &changed, &notes, RATE, true),
        );
        eprintln!("ice negative control ({label}): {db:.1} dB");
        assert!(db > THRESHOLD_DB && db < -30.0, "{label}: {db}");
    }
}

#[test]
fn bus_and_controls_match_the_hand_written_instrument() {
    let def = definition("ice");
    let a = Instrument::Ice.bus_profile();
    let b = def.bus_profile();
    assert_eq!(a.input_gain.to_bits(), b.input_gain.to_bits());
    assert_eq!(a.lowpass.map(f64::to_bits), b.lowpass.map(f64::to_bits));
    assert_eq!(a.compressor, b.compressor);
    assert_eq!(a.output_gain.to_bits(), b.output_gain.to_bits());
    assert_eq!(def.metadata().gm_program, 49);
    assert!(def.needs_waveforms());
    // Seeded noise: no host uniforms.
    assert_eq!(def.noise_frames(RATE), 0);
    let soft = def.sound_defaults().unwrap();
    assert_eq!(
        (
            soft.attack_ms,
            soft.release_ms,
            soft.brightness,
            soft.reverb
        ),
        (8.0, 900.0, 6200.0, 0.52)
    );
}

/// The catalog's release rule (`rust/src/instrument_catalog.rs`):
/// `min(r, 1.6) * 0.5 + 0.1`, its display inverse
/// `(min(s, 0.9) - 0.1) / 0.5`, and `release_time` reading `max(0.05, ms / 1000)`.
#[test]
fn release_mapping_matches_the_catalog() {
    use note_instrument::StandardControl;
    let def = definition("ice");
    for i in 0..=4000 {
        let r = i as f64 * 0.0025;
        let heard = def.heard_release(r).unwrap();
        assert_eq!(heard.to_bits(), (r.min(1.6) * 0.5 + 0.1).to_bits(), "r={r}");
        let ms = r * 1000.0;
        assert_eq!(
            def.release_time(ms).unwrap().to_bits(),
            (f64::max(0.05, ms / 1000.0).min(1.6) * 0.5 + 0.1).to_bits(),
            "ms={ms}"
        );
        let seconds = i as f64 * 0.00025;
        assert_eq!(
            def.release_from_display(seconds).unwrap().to_bits(),
            ((seconds.min(0.9) - 0.1) / 0.5 * 1000.0).to_bits(),
            "seconds={seconds}"
        );
    }
    assert_eq!(def.heard_attack(1.0), Some(0.002));
    assert_eq!(def.min_attack_ms(), 0.0);
    assert_eq!(def.shown_controls(), [StandardControl::Release]);
}
