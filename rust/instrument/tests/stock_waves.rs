//! The stock Waves (`note-waves`): even across the keyboard by its own
//! voice, and each oscillator drifting on its own (docs/instruments/waves.md).
use note_dsp::VoiceParams;
use note_instrument::compile;

const WAVES: &str = include_str!("../suite/note-waves.json");

/// The voice's level falls 0.3 x 6.02 = 1.8 dB an octave up the keyboard:
/// the saws keep one shape at every pitch, so the ear (and BS.1770's K
/// weighting) hears the same level louder as it rises; at one level the
/// pad read 6.4 dB louder at C7 than C2 (K-weighted, the voice alone),
/// 9.5 through the app. Now within 1.6 dB from C2 to C8 (voice alone).
#[test]
fn the_pad_is_level_by_its_own_voice() {
    let def = compile(WAVES).unwrap();
    let c = def.default_controls();
    let level = |midi: f64| {
        let p = VoiceParams {
            midi,
            velocity: 0.7,
            ..VoiceParams::default()
        };
        def.profile(48000.0, &p, &c).unwrap().parts().level
    };
    let octaves_db = 20.0 * (level(36.0) / level(96.0)).log10() / 5.0;
    assert!((1.6..=2.0).contains(&octaves_db), "{octaves_db:.2} dB an octave");
}

/// Every note's oscillators wander, more as Drift is turned up (cents rms
/// 0.5 at 0, 4 at 1; each mode its own seeded walk in the engine).
#[test]
fn drift_belongs_to_each_voice_and_follows_its_knob() {
    let def = compile(WAVES).unwrap();
    let p = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        ..VoiceParams::default()
    };
    let cents = |k2: f64| {
        let mut c = def.default_controls();
        def.set_macro(&mut c, "k2", k2).unwrap();
        def.profile(48000.0, &p, &c).unwrap().parts().drift.unwrap().0
    };
    assert!((cents(0.0) - 0.5).abs() < 1e-9 && (cents(1.0) - 4.0).abs() < 1e-9);
}
