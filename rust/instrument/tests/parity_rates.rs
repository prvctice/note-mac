//! Every built-in at every sample rate a host can run: the compiled profile
//! of each of the nine definitions is bit-identical to the hand-written one
//! from 8 kHz to 384 kHz, including the low rates the family parity grids
//! leave out (they start at 32 kHz) and that the browser and JS parity
//! renders use (8 and 22.05 kHz). The app plays only compiled definitions,
//! so this is what keeps it sounding as before at those rates.
mod common;
use common::definition;
use note_dsp::ice::StringProfile;
use note_dsp::instrument::{Instrument, InstrumentProfile, ProfileParts};
use note_dsp::organ::{Options, Registration};
use note_dsp::piano::SampledProfile;
use note_dsp::rhodes::TineProfile;
use note_dsp::VoiceParams;
use note_instrument::{CompiledInstrument, Family};

const RATES: [f64; 12] = [
    8000.0, 11025.0, 16000.0, 22050.0, 24000.0, 32000.0, 44100.0, 48000.0, 88200.0, 96000.0,
    192000.0, 384000.0,
];

/// Float `Debug` output round-trips, so equal strings are equal bits.
fn bits<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}")
}
/// Modal parts without the slots neither side enables (Vibraphone's
/// hand-written placeholder slot 3 is pinned in `parity_modal.rs`).
fn enabled(parts: &ProfileParts) -> String {
    let mut p = *parts;
    for (i, mode) in p.modes.iter_mut().enumerate() {
        if parts.mode_mask & (1 << i) == 0 {
            *mode = Default::default();
        }
    }
    bits(&p)
}

fn params(rate: f64, key: f64, velocity: f64, brightness: f64, release: f64) -> VoiceParams {
    let _ = rate;
    VoiceParams {
        midi: key,
        velocity,
        brightness,
        release,
        attack: 0.016,
        start_time: 0.01,
        volume: 0.8,
    }
}

fn check(kind: Instrument, def: &CompiledInstrument, rate: f64, p: VoiceParams) -> u64 {
    let controls = def.default_controls();
    let fail = |what: &str| -> ! { panic!("{kind:?} {what} at {rate} Hz, {p:?}") };
    match def.family() {
        Family::Modal => match (
            InstrumentProfile::new(kind, rate, p),
            def.profile(rate, &p, &controls),
        ) {
            (Ok(a), Ok(b)) if enabled(&a.parts()) == enabled(&b.parts()) => {}
            (Err(a), Err(b)) if a == b => {}
            (a, b) => {
                eprintln!(
                    "hand {:?}\ncompiled {:?}",
                    a.map(|a| a.parts()),
                    b.map(|b| b.parts())
                );
                fail("modal profile")
            }
        },
        Family::Sampled => match (
            SampledProfile::new(rate, p, kind == Instrument::Felt),
            def.sampled_profile(rate, &p, &controls),
        ) {
            (Ok(a), Ok(b)) if bits(&a) == bits(&b) => {}
            (Err(a), Err(b)) if a == b => {}
            (a, b) => {
                eprintln!("hand {a:?}\ncompiled {b:?}");
                fail("sampled profile")
            }
        },
        Family::Tine => match (
            InstrumentProfile::new(kind, rate, p),
            def.tine_profile(rate, &p, &controls),
        ) {
            (Ok(_), Ok(b)) if bits(&TineProfile::new(p)) == bits(&b) => {}
            (Err(a), Err(b)) if a == b => {}
            (a, b) => {
                eprintln!("hand {a:?}\ncompiled {b:?}");
                fail("tine profile")
            }
        },
        Family::Strings => match (
            InstrumentProfile::new(kind, rate, p),
            def.string_profiles(rate, &p, &controls),
        ) {
            (Ok(a), Ok((b, s)))
                if bits(&a.parts()) == bits(&b.parts())
                    && bits(&StringProfile::new(p)) == bits(&s) => {}
            (Err(a), Err(b)) if a == b => {}
            (a, b) => {
                eprintln!(
                    "hand {:?}\ncompiled {:?}",
                    a.map(|a| a.parts()),
                    b.map(|b| b.0.parts())
                );
                fail("string profiles")
            }
        },
        // No hand-written resonator piano or drum kit to compare against.
        Family::Resonator | Family::Percussion => {}
        Family::Tonewheel => {
            for (registration, name) in [
                (Registration::Original, "original"),
                (Registration::Jazz, "jazz"),
                (Registration::Gospel, "gospel"),
                (Registration::Mellow, "mellow"),
            ] {
                let mut controls = def.default_controls();
                def.apply_variation(&mut controls, name).unwrap();
                for percussion in [false, true] {
                    let options = Options {
                        registration,
                        percussion,
                    };
                    match (
                        InstrumentProfile::organ(rate, p, options),
                        def.organ_profile(rate, &p, &controls, percussion),
                    ) {
                        (Ok(a), Ok(b))
                            if enabled(&a.parts()) == enabled(&b.parts())
                                && a.organ_voice() == b.organ_voice() => {}
                        (Err(a), Err(b)) if a == b => {}
                        (a, b) => {
                            eprintln!(
                                "hand {:?}\ncompiled {:?}",
                                a.map(|a| a.parts()),
                                b.map(|b| b.parts())
                            );
                            fail("organ profile")
                        }
                    }
                }
            }
            return 8;
        }
    }
    1
}

#[test]
fn compiled_profiles_match_the_hand_written_ones_at_every_host_rate() {
    let mut cases = 0u64;
    for code in 0..9 {
        let kind = Instrument::from_code(code).unwrap();
        let def = definition(kind.id());
        for rate in RATES {
            for half_key in 0..=254 {
                let key = f64::from(half_key) * 0.5;
                for velocity in [0.0, 0.05, 0.4, 0.8, 1.0] {
                    for brightness in [0.05, 0.4, 1.0, 1.6, 3.0] {
                        for release in [0.05, 0.7, 5.0] {
                            let p = params(rate, key, velocity, brightness, release);
                            cases += check(kind, &def, rate, p);
                        }
                    }
                }
            }
        }
    }
    println!("{cases} profiles compared at {} rates", RATES.len());
}
