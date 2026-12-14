//! The tonewheel family (Organ): hand-written construction versus the
//! compiled definition.
//!
//! Every profile field (modal parts and Organ voice data) is bit-identical
//! over a dense input grid for every registration with and without the
//! first-key percussion; the cabinet, click burst, bus and control mappings
//! match; the app's Organ settings map onto the definition's variations and
//! bus settings; and a phrase set renders on both paths at 48 kHz, the test
//! acting as the host (destination key ledger, scheduled releases, cleanup,
//! live rotary and chorus changes), and nulls (threshold -90 dB).
mod common;
use common::{definition, null_db, RATE, THRESHOLD_DB};
use note_dsp::blocks::{Fade, NoiseBurst};
use note_dsp::instrument::{Instrument, InstrumentProfile, ModeSpec, ProfileParts};
use note_dsp::live_timing::VoiceToken;
use note_dsp::organ::{Options, Registration, VoiceProfile};
use note_dsp::organ_cabinet::{Chorus, Profile as CabinetProfile, Speed};
use note_dsp::organ_keys::Keys;
use note_dsp::{Command, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::compile::{chorus_setting, rotary_speed, CHORUS_SETTINGS, ROTARY_SPEEDS};
use note_instrument::{bundled, compile_value, CompiledInstrument, ControlValues, KeyContext};
use serde_json::{json, Value};

/// `rust/src/music_settings.rs` ORGAN_REGISTRATIONS, ORGAN_CHORUSES and
/// ORGAN_SPEEDS (ids and labels), copied as the reference.
const APP_REGISTRATIONS: [(&str, &str); 4] = [
    ("original", "Original"),
    ("jazz", "Jazz"),
    ("gospel", "Gospel"),
    ("mellow", "Mellow"),
];
const APP_CHORUSES: [&str; 3] = ["off", "warm", "wide"];
const APP_SPEEDS: [&str; 3] = ["still", "slow", "fast"];
/// `rust/native-audio/src/control/organ_host.rs`: settings strings to engine
/// values (unknown strings fall back to the defaults there).
fn host_registration(name: &str) -> Registration {
    match name {
        "jazz" => Registration::Jazz,
        "gospel" => Registration::Gospel,
        "mellow" => Registration::Mellow,
        _ => Registration::Original,
    }
}
fn host_speed(name: &str) -> Speed {
    match name {
        "still" => Speed::Still,
        "fast" => Speed::Fast,
        _ => Speed::Slow,
    }
}
fn host_chorus(name: &str) -> Chorus {
    match name {
        "warm" => Chorus::Warm,
        "wide" => Chorus::Wide,
        _ => Chorus::Off,
    }
}

fn organ() -> CompiledInstrument {
    definition("organ")
}
fn registration(def: &CompiledInstrument, name: &str) -> ControlValues {
    let mut controls = def.default_controls();
    def.apply_variation(&mut controls, name).unwrap();
    controls
}

fn mode_bits(m: &ModeSpec) -> [u64; 5] {
    [m.ratio, m.level, m.attack, m.decay, m.detune].map(f64::to_bits)
}
fn same_parts(a: &ProfileParts, b: &ProfileParts) -> Result<(), String> {
    let f = |name: &str, x: f64, y: f64| {
        if x.to_bits() == y.to_bits() {
            Ok(())
        } else {
            Err(format!("{name}: {x:?} != {y:?}"))
        }
    };
    f("attack", a.attack, b.attack)?;
    f("level", a.level, b.level)?;
    f("release", a.release, b.release)?;
    if a.mode_mask != b.mode_mask {
        return Err(format!("mode_mask {:b} != {:b}", a.mode_mask, b.mode_mask));
    }
    // Every slot, enabled or not (the click slot is an empty ModeSpec).
    for (i, (x, y)) in a.modes.iter().zip(&b.modes).enumerate() {
        if mode_bits(x) != mode_bits(y) || x.waveform != y.waveform {
            return Err(format!("modes[{i}]: {x:?} != {y:?}"));
        }
    }
    f("cutoff", a.cutoff, b.cutoff)?;
    f("q", a.q, b.q)?;
    if a.pan.is_some() || b.pan.is_some() || a.tremolo.is_some() || b.tremolo.is_some() {
        return Err("pan/tremolo".into());
    }
    if a.notify_source_end || b.notify_source_end {
        return Err("notify_source_end".into());
    }
    if a.filter_sweep.is_some() || b.filter_sweep.is_some() {
        return Err("filter_sweep".into());
    }
    if a.initialize_at_admission != b.initialize_at_admission {
        return Err("initialize_at_admission".into());
    }
    Ok(())
}
fn same_voice(a: &VoiceProfile, b: &VoiceProfile) -> Result<(), String> {
    let percussion = |v: &VoiceProfile| v.percussion.map(|p| (p.index, p.stop.to_bits()));
    if percussion(a) != percussion(b) {
        return Err(format!(
            "percussion {:?} != {:?}",
            a.percussion, b.percussion
        ));
    }
    let click = |v: &VoiceProfile| {
        v.click.map(|c| {
            (
                c.index,
                c.burst.seed,
                c.burst.seconds.to_bits(),
                c.burst.rounding,
                match c.burst.fade {
                    Fade::Power(p) => (0, p.to_bits()),
                    Fade::Decay(d) => (1, d.to_bits()),
                },
                c.highpass.to_bits(),
                c.q.to_bits(),
                c.gain.to_bits(),
            )
        })
    };
    if click(a) != click(b) {
        return Err(format!("click {:?} != {:?}", a.click, b.click));
    }
    Ok(())
}

fn compare(
    def: &CompiledInstrument,
    name: &str,
    percussion: bool,
    rate: f64,
    p: VoiceParams,
) -> bool {
    let options = Options {
        registration: host_registration(name),
        percussion,
    };
    let hand = InstrumentProfile::organ(rate, p, options);
    let compiled = def.organ_profile(rate, &p, &registration(def, name), percussion);
    match (hand, compiled) {
        (Ok(a), Ok(b)) => {
            let check = same_parts(&a.parts(), &b.parts())
                .and_then(|_| same_voice(&a.organ_voice().unwrap(), &b.organ_voice().unwrap()));
            if let Err(e) = check {
                panic!("{name} percussion={percussion} rate {rate}, {p:?}: {e}");
            }
            true
        }
        (Err(a), Err(b)) => {
            assert_eq!(a, b, "{name} {p:?}");
            false
        }
        (a, b) => panic!(
            "{name} percussion={percussion} {p:?}: hand {:?} vs compiled {:?}",
            a.err(),
            b.err()
        ),
    }
}

#[test]
fn profiles_are_bit_identical_over_a_dense_grid() {
    let def = organ();
    assert_eq!(def.id(), Instrument::Organ.id());
    let mut cases = 0u64;
    let mut folded = 0u64;
    let mut clamped = 0u64;
    for (name, _) in APP_REGISTRATIONS {
        for percussion in [true, false] {
            for rate in [32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192000.0] {
                for half_key in 0..=254 {
                    let midi = half_key as f64 * 0.5;
                    for velocity in [0.0, 0.05, 0.7, 1.0, 1.2] {
                        for brightness in [0.0, 0.05, 0.4, 1.0, 1.6, 3.0] {
                            let p = VoiceParams {
                                midi,
                                velocity,
                                brightness,
                                ..VoiceParams::default()
                            };
                            assert!(compare(&def, name, percussion, rate, p));
                            cases += 1;
                        }
                    }
                    // Count the rules the grid reaches.
                    let hz = 440.0 * 2.0_f64.powf((midi - 69.0) / 12.0);
                    if hz * 8.0 > 5900.0_f64.min(rate * 0.42) {
                        folded += 1;
                    }
                    if percussion && hz * 3.0 > rate * 0.42 {
                        clamped += 1;
                    }
                }
                // Release and attack settings (the Organ ignores both).
                for midi in [24.0, 60.0, 115.0] {
                    for release in [0.0, 0.05, 0.7, 2.0, 10.0] {
                        for attack in [0.0, 0.016, 1.0, 4.0] {
                            let p = VoiceParams {
                                midi,
                                release,
                                attack,
                                start_time: 0.37,
                                volume: 0.5,
                                ..VoiceParams::default()
                            };
                            assert!(compare(&def, name, percussion, rate, p));
                            cases += 1;
                        }
                    }
                }
            }
            // Invalid inputs fail the same way on both paths.
            for (rate, p) in [
                (0.0, VoiceParams::default()),
                (-48000.0, VoiceParams::default()),
                (f64::NAN, VoiceParams::default()),
                (f64::INFINITY, VoiceParams::default()),
                (
                    RATE,
                    VoiceParams {
                        midi: f64::NAN,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        velocity: f64::INFINITY,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        release: f64::NAN,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        brightness: f64::NAN,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        attack: f64::INFINITY,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        start_time: f64::NAN,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        volume: 1e300,
                        ..Default::default()
                    },
                ),
                (
                    RATE,
                    VoiceParams {
                        midi: 1e6,
                        ..Default::default()
                    },
                ),
            ] {
                assert!(!compare(&def, name, percussion, rate, p), "{p:?} at {rate}");
            }
        }
    }
    eprintln!(
        "profile grid: {cases} cases bit-identical ({folded} key/rate points fold the 1' wheel, {clamped} clamp the percussion)"
    );
    assert!(folded > 1000 && clamped > 100);
}

#[test]
fn cabinet_click_bus_and_controls_match_the_hand_written_organ() {
    let def = organ();
    assert_eq!(def.family(), note_instrument::Family::Tonewheel);
    assert_eq!(def.cost(), 36);
    assert!(def.needs_waveforms());
    // Every cabinet number, bit for bit (f32 fields compare exactly too).
    let cabinet = def.cabinet_profile().unwrap();
    assert_eq!(
        format!("{cabinet:?}"),
        format!("{:?}", CabinetProfile::ORGAN)
    );
    assert_eq!(cabinet, CabinetProfile::ORGAN);
    assert_eq!(def.noise_burst(), Some(NoiseBurst::ORGAN));
    let (a, b) = (Instrument::Organ.bus_profile(), def.bus_profile());
    assert_eq!(a.input_gain.to_bits(), b.input_gain.to_bits());
    assert_eq!(a.lowpass, b.lowpass);
    assert_eq!(a.compressor, b.compressor);
    assert_eq!(a.output_gain.to_bits(), b.output_gain.to_bits());
    // rust/src/instrument_catalog.rs ReleaseRule::Organ: a fixed 35 ms heard
    // release whose display inverse is the identity; no standard controls
    // shown; GM program 16.
    for i in 0..=2000 {
        let r = i as f64 * 0.005;
        assert_eq!(def.heard_release(r), Some(0.035));
        assert_eq!(def.release_time(r * 1000.0), Some(0.035));
        let seconds = 0.01 + i as f64 * 0.003;
        assert_eq!(
            def.release_from_display(seconds).unwrap().to_bits(),
            (seconds * 1000.0).to_bits()
        );
    }
    assert_eq!(def.heard_attack(1.0), Some(0.004));
    assert_eq!(def.min_attack_ms(), 0.0);
    assert!(def.shown_controls().is_empty());
    assert_eq!(def.metadata().gm_program, 16);
    assert!(def.macros().is_empty());
}

#[test]
fn organ_settings_map_onto_variations_and_bus_settings() {
    let def = organ();
    // organRegistration: each name is a variation with the app's label, and
    // compiles to the hand-written Options for that registration (with and
    // without percussion) at every key of a coarse grid and every rate.
    let names: Vec<_> = def.variations().iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, APP_REGISTRATIONS.map(|r| r.0));
    for (variation, (name, label)) in def.variations().iter().zip(APP_REGISTRATIONS) {
        assert_eq!(variation.label, label);
        for percussion in [true, false] {
            for rate in [44100.0, 48000.0, 96000.0] {
                for midi in (0..=127).step_by(7) {
                    let p = VoiceParams {
                        midi: midi as f64,
                        ..VoiceParams::default()
                    };
                    assert!(compare(&def, name, percussion, rate, p));
                }
            }
        }
    }
    // The defaults are the Original registration (the app's default).
    let defaults = def.organ_profile(RATE, &VoiceParams::default(), &def.default_controls(), true);
    let original = InstrumentProfile::organ(RATE, VoiceParams::default(), Options::default());
    same_parts(&defaults.unwrap().parts(), &original.unwrap().parts()).unwrap();
    // organChorus and rotary: the bus settings carry the app's names; each
    // selects the engine value the native host sends today.
    assert_eq!(CHORUS_SETTINGS, APP_CHORUSES);
    let mut speeds = ROTARY_SPEEDS.to_vec();
    speeds.sort();
    let mut app = APP_SPEEDS.to_vec();
    app.sort();
    assert_eq!(speeds, app);
    for name in APP_CHORUSES {
        assert_eq!(chorus_setting(name), Some(host_chorus(name)));
    }
    for name in APP_SPEEDS {
        assert_eq!(rotary_speed(name), Some(host_speed(name)));
    }
    assert_eq!(chorus_setting("lush"), None);
    assert_eq!(rotary_speed("brake"), None);
    // Defaults: rotary "slow", organChorus "off".
    let cabinet = def.cabinet_profile().unwrap();
    assert_eq!(cabinet.default_speed, host_speed("slow"));
    assert_eq!(cabinet.default_chorus, host_chorus("off"));
}

// ---- Renders -------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Note {
    midi: f64,
    velocity: f64,
    at: f64,
    hold: f64,
    registration: &'static str,
    /// `None` renders the dry voice; `first_key` then stands in for the ledger.
    destination: Option<usize>,
    first_key: bool,
    brightness: f64,
    release: f64,
    attack: f64,
    bend: Option<(f64, f64)>,
    volume: Option<(f64, f64)>,
    stop: bool,
}
const fn note(midi: f64, at: f64, hold: f64, registration: &'static str) -> Note {
    Note {
        midi,
        velocity: 0.7,
        at,
        hold,
        registration,
        destination: Some(0),
        first_key: true,
        brightness: 1.0,
        release: 0.7,
        attack: 0.016,
        bend: None,
        volume: None,
        stop: false,
    }
}
/// Rotary and chorus changes by the app's setting names.
#[derive(Clone, Copy, Debug)]
enum Setting {
    Rotary(f64, &'static str),
    Chorus(f64, &'static str),
}
#[derive(Clone, Debug)]
struct Phrase {
    notes: Vec<Note>,
    settings: Vec<Setting>,
    initial: Vec<Setting>,
}
fn phrase(notes: Vec<Note>) -> Phrase {
    Phrase {
        notes,
        settings: vec![],
        initial: vec![],
    }
}

/// Render a phrase; `compiled` plays it through the definition. Returns the
/// samples and each note's percussion decision.
fn render(def: &CompiledInstrument, phrase: &Phrase, compiled: bool) -> (Vec<f32>, Vec<bool>) {
    let mut engine = InstrumentEngine::<32>::new(RATE).unwrap();
    if compiled {
        def.prepare_organ(&mut engine, 2, common::ORGAN_BUS)
            .unwrap();
    } else {
        engine.prepare_organ_destinations(2).unwrap();
    }
    let send = |engine: &mut InstrumentEngine<32>, setting: Setting| {
        let command = match (setting, compiled) {
            (Setting::Rotary(_, name), true) => Command::OrganSpeed {
                speed: rotary_speed(name).unwrap(),
            },
            (Setting::Rotary(_, name), false) => Command::OrganSpeed {
                speed: host_speed(name),
            },
            (Setting::Chorus(_, name), true) => Command::OrganChorus {
                chorus: chorus_setting(name).unwrap(),
            },
            (Setting::Chorus(_, name), false) => Command::OrganChorus {
                chorus: host_chorus(name),
            },
        };
        engine.command(command).unwrap();
    };
    for &setting in &phrase.initial {
        send(&mut engine, setting);
    }
    let mut keys = Keys::<256>::default();
    let notes = &phrase.notes;
    let offset = 0.0103;
    let token = |i: usize| VoiceToken {
        slot: i as u32 + 1,
        generation: 1,
    };
    let id = |i: usize| VoiceId(i as u32 + 1);
    let n = notes.len();
    let (mut started, mut ended, mut cleaned) = (vec![false; n], vec![false; n], vec![false; n]);
    let (mut bent, mut turned) = (vec![false; n], vec![false; n]);
    let mut decisions = vec![false; n];
    let mut clean_at = vec![f64::INFINITY; n];
    let mut sent = vec![false; phrase.settings.len()];
    let end = notes.iter().map(|n| n.at + n.hold).fold(0.0, f64::max) + offset + 0.25;
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let lookahead = 0.02;
    while engine.current_time() < end {
        let now = engine.current_time();
        let block_end = now + 128.0 / RATE;
        for (i, &setting) in phrase.settings.iter().enumerate() {
            let (Setting::Rotary(at, _) | Setting::Chorus(at, _)) = setting;
            if !sent[i] && offset + at < block_end {
                send(&mut engine, setting);
                sent[i] = true;
            }
        }
        for (i, n) in notes.iter().enumerate() {
            let off = offset + n.at + n.hold;
            if started[i] && !ended[i] && off < block_end + lookahead {
                if n.stop {
                    if off < block_end {
                        engine.command(Command::Stop { id: id(i) }).unwrap();
                        if n.destination.is_some() {
                            keys.stop(token(i), now).unwrap();
                        }
                        clean_at[i] = now + 0.108;
                        ended[i] = true;
                    }
                } else {
                    let at = off.max(now);
                    engine
                        .command(Command::Release {
                            id: id(i),
                            at: Some(at),
                        })
                        .unwrap();
                    if n.destination.is_some() {
                        keys.release(token(i), at).unwrap();
                    }
                    clean_at[i] = at + 0.135;
                    ended[i] = true;
                }
            }
        }
        for (i, n) in notes.iter().enumerate() {
            let onset = offset + n.at;
            if !started[i] && onset < block_end + lookahead {
                let params = VoiceParams {
                    midi: n.midi,
                    velocity: n.velocity,
                    start_time: onset.max(now),
                    brightness: n.brightness,
                    release: n.release,
                    attack: n.attack,
                    ..VoiceParams::default()
                };
                let first_key = match n.destination {
                    Some(d) => keys
                        .insert(token(i), d as u32, params.start_time, now)
                        .unwrap(),
                    None => n.first_key,
                };
                decisions[i] = first_key;
                if compiled {
                    let controls = registration(def, n.registration);
                    let key = KeyContext {
                        first_key,
                        destination: n.destination,
                        trigger: None,
                    };
                    def.start_keyed(
                        &mut engine,
                        id(i),
                        params,
                        &controls,
                        key,
                        common::keyed(def, key),
                    )
                    .unwrap();
                } else {
                    engine
                        .command(Command::StartOrgan {
                            id: id(i),
                            params,
                            options: Options {
                                registration: host_registration(n.registration),
                                percussion: first_key,
                            },
                            destination: n.destination,
                        })
                        .unwrap();
                }
                started[i] = true;
            }
            if let Some((at, semitones)) = n.bend {
                if started[i] && !bent[i] && offset + at < block_end {
                    engine
                        .command(Command::PitchBend {
                            id: id(i),
                            semitones,
                        })
                        .unwrap();
                    bent[i] = true;
                }
            }
            if let Some((at, value)) = n.volume {
                if started[i] && !turned[i] && offset + at < block_end {
                    engine
                        .command(Command::Volume { id: id(i), value })
                        .unwrap();
                    turned[i] = true;
                }
            }
        }
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
        let now = engine.current_time();
        for i in 0..n {
            if !cleaned[i] && clean_at[i] <= now {
                engine.command(Command::Clean { id: id(i) }).unwrap();
                keys.remove(token(i));
                cleaned[i] = true;
            }
        }
    }
    assert!(cleaned.iter().all(|c| *c), "every note is cleaned");
    assert_eq!(engine.active_voices(), 0);
    (out, decisions)
}

const NAMES: [&str; 4] = ["original", "jazz", "gospel", "mellow"];

fn phrase_cases() -> Vec<(String, Phrase)> {
    let mut cases = Vec::new();
    // Every registration across the key range (fold-back from key 72 on the
    // 1' wheel at 48 kHz; percussion clamps from key 117), short and held,
    // into a cabinet as a first key.
    for name in NAMES {
        for midi in [
            0.0, 12.0, 24.0, 36.0, 48.0, 60.0, 61.5, 72.0, 84.0, 96.0, 100.0, 108.0, 112.0, 115.0,
            117.0, 120.0, 127.0,
        ] {
            for (label, hold) in [("short", 0.1), ("held", 0.8)] {
                cases.push((
                    format!("{name} key={midi} {label}"),
                    phrase(vec![note(midi, 0.0, hold, name)]),
                ));
            }
        }
        // Dry voices with percussion off and on.
        for first_key in [false, true] {
            for midi in [30.0, 60.0, 96.0, 120.0] {
                cases.push((
                    format!("{name} dry key={midi} percussion={first_key}"),
                    phrase(vec![Note {
                        destination: None,
                        first_key,
                        ..note(midi, 0.0, 0.4, name)
                    }]),
                ));
            }
        }
        // Velocity, release and attack settings are ignored; brightness is not.
        for (label, n) in [
            (
                "v=0",
                Note {
                    velocity: 0.0,
                    ..note(60.0, 0.0, 0.4, name)
                },
            ),
            (
                "v=1.2",
                Note {
                    velocity: 1.2,
                    ..note(60.0, 0.0, 0.4, name)
                },
            ),
            (
                "release=5 attack=1",
                Note {
                    release: 5.0,
                    attack: 1.0,
                    ..note(60.0, 0.0, 0.4, name)
                },
            ),
            (
                "release=0.05 attack=0",
                Note {
                    release: 0.05,
                    attack: 0.0,
                    ..note(60.0, 0.0, 0.4, name)
                },
            ),
            (
                "b=0.01",
                Note {
                    brightness: 0.01,
                    ..note(60.0, 0.0, 0.4, name)
                },
            ),
            (
                "b=0.3",
                Note {
                    brightness: 0.3,
                    ..note(72.0, 0.0, 0.4, name)
                },
            ),
            (
                "b=2",
                Note {
                    brightness: 2.0,
                    ..note(84.0, 0.0, 0.4, name)
                },
            ),
            (
                "b=3",
                Note {
                    brightness: 3.0,
                    ..note(96.0, 0.0, 0.4, name)
                },
            ),
        ] {
            cases.push((format!("{name} {label}"), phrase(vec![n])));
        }
        // A held chord under every rotary and chorus change.
        cases.push((
            format!("{name} chord through rotary and chorus changes"),
            Phrase {
                notes: [48.0, 55.0, 60.0, 64.0, 67.0]
                    .iter()
                    .map(|&m| note(m, 0.0, 4.0, name))
                    .collect(),
                settings: vec![
                    Setting::Rotary(0.5, "fast"),
                    Setting::Chorus(1.0, "warm"),
                    Setting::Rotary(1.5, "slow"),
                    Setting::Chorus(2.0, "wide"),
                    Setting::Rotary(2.5, "still"),
                    Setting::Rotary(3.0, "fast"),
                    Setting::Chorus(3.5, "off"),
                ],
                initial: vec![],
            },
        ));
        // Legato (percussion only on the first key) and detached runs over the
        // whole key range.
        cases.push((
            format!("{name} legato run 0..127"),
            phrase(
                (0..128)
                    .map(|k| note(k as f64, k as f64 * 0.03, 0.05, name))
                    .collect(),
            ),
        ));
        cases.push((
            format!("{name} detached run 0..127"),
            phrase(
                (0..128)
                    .map(|k| note(k as f64, k as f64 * 0.03, 0.02, name))
                    .collect(),
            ),
        ));
    }
    // The golden test's two-destination phrase: mixed registrations, legato,
    // a chord, bend, volume, stop, fold-back keys, live settings.
    cases.push((
        "two destinations, mixed registrations, live settings".into(),
        Phrase {
            notes: vec![
                Note {
                    velocity: 0.1,
                    ..note(48.0, 0.0, 0.6, "original")
                },
                Note {
                    bend: Some((0.5, 1.0)),
                    velocity: 1.0,
                    ..note(55.0, 0.3, 0.6, "jazz")
                },
                note(60.0, 0.7, 0.25, "gospel"),
                Note {
                    brightness: 0.3,
                    ..note(64.0, 1.2, 0.3, "mellow")
                },
                note(60.0, 1.6, 1.4, "gospel"),
                note(64.0, 1.6, 1.4, "gospel"),
                note(67.0, 1.6, 1.4, "gospel"),
                Note {
                    volume: Some((2.0, 0.4)),
                    ..note(72.0, 1.6, 1.4, "gospel")
                },
                Note {
                    destination: Some(1),
                    ..note(36.0, 1.0, 2.0, "jazz")
                },
                Note {
                    destination: Some(1),
                    brightness: 2.0,
                    ..note(100.0, 1.3, 0.5, "original")
                },
                Note {
                    destination: Some(1),
                    ..note(24.0, 3.2, 0.5, "mellow")
                },
                Note {
                    stop: true,
                    ..note(61.37, 2.2, 0.5, "jazz")
                },
                note(115.0, 3.1, 0.25, "gospel"),
                Note {
                    destination: Some(1),
                    ..note(108.0, 3.25, 0.4, "gospel")
                },
                Note {
                    brightness: 0.01,
                    ..note(127.0, 3.45, 0.3, "jazz")
                },
                note(91.0, 3.5, 0.6, "original"),
            ],
            settings: vec![
                Setting::Chorus(0.9, "warm"),
                Setting::Rotary(1.1, "fast"),
                Setting::Chorus(2.0, "wide"),
                Setting::Rotary(2.4, "still"),
                Setting::Rotary(2.9, "slow"),
                Setting::Chorus(3.3, "off"),
                Setting::Rotary(3.6, "fast"),
            ],
            initial: vec![],
        },
    ));
    // Cabinets activated with non-default settings.
    cases.push((
        "cabinets activated fast and wide".into(),
        Phrase {
            notes: vec![
                note(53.0, 0.05, 1.5, "mellow"),
                note(57.0, 0.05, 1.5, "mellow"),
                note(60.0, 0.06, 1.5, "mellow"),
                Note {
                    destination: Some(1),
                    ..note(41.0, 0.4, 1.0, "original")
                },
            ],
            settings: vec![Setting::Rotary(1.0, "slow")],
            initial: vec![Setting::Rotary(0.0, "fast"), Setting::Chorus(0.0, "wide")],
        },
    ));
    cases
}

#[test]
fn phrase_set_renders_null_against_the_hand_written_organ() {
    let def = organ();
    let cases = phrase_cases();
    let mut worst = (f64::NEG_INFINITY, String::new());
    let mut exact = 0;
    let mut seconds = 0.0;
    let (mut triggered, mut legato) = (0, 0);
    for (label, phrase) in &cases {
        let (hand, hand_keys) = render(&def, phrase, false);
        let (compiled, compiled_keys) = render(&def, phrase, true);
        assert_eq!(hand_keys, compiled_keys, "{label}: percussion decisions");
        triggered += hand_keys.iter().filter(|k| **k).count();
        legato += hand_keys.iter().filter(|k| !**k).count();
        seconds += hand.len() as f64 / 2.0 / RATE;
        let db = null_db(&hand, &compiled);
        if db == f64::NEG_INFINITY {
            exact += 1;
        }
        if db > worst.0 || worst.1.is_empty() {
            worst = (db, label.clone());
        }
        assert!(db < THRESHOLD_DB, "{label}: null {db:.1} dB");
    }
    eprintln!(
        "organ: {} cases, {seconds:.1} s rendered per path, {exact} bit-exact, worst null {} dB ({}); {triggered} notes with percussion, {legato} without",
        cases.len(),
        worst.0,
        worst.1
    );
    assert!(legato > 200 && triggered > 200);
}

fn changed(edit: impl Fn(&mut Value)) -> CompiledInstrument {
    let mut doc: Value = serde_json::from_str(bundled("organ").unwrap()).unwrap();
    edit(&mut doc);
    compile_value(&doc).unwrap()
}

#[test]
fn null_measurement_detects_small_organ_changes() {
    let original = organ();
    let held = phrase(vec![note(60.0, 0.0, 0.8, "jazz")]);
    let chord = Phrase {
        notes: [48.0, 60.0, 67.0]
            .iter()
            .map(|&m| note(m, 0.0, 1.5, "gospel"))
            .collect(),
        settings: vec![Setting::Rotary(0.3, "fast")],
        initial: vec![],
    };
    let measure = |phrase: &Phrase, def: &CompiledInstrument| {
        null_db(
            &render(&original, phrase, false).0,
            &render(def, phrase, true).0,
        )
    };
    // A 0.07% change of one drawbar's scale.
    let bar = changed(|d| {
        let level = d["voice"]["sources"][0]["bars"][0]["level"]
            .as_str()
            .unwrap()
            .replacen("0.15", "0.1501", 1);
        d["voice"]["sources"][0]["bars"][0]["level"] = json!(level);
    });
    // A 0.2% change of the horn's pan width.
    let horn = changed(|d| d["bus"][1]["horn"]["width"] = json!(0.551));
    // A 0.015% change of the fast horn speed.
    let speed = changed(|d| d["bus"][1]["speeds"]["fast"]["horn"] = json!(6.701));
    // Another click burst (seed 87 -> 88). The click is quiet beside the
    // tonewheels (a 0.04% level change nulls at about -130 dB), so its
    // control is a different burst.
    let click = changed(|d| d["voice"]["sources"][2]["burst"]["random"]["seed"] = json!(88));
    for (label, phrase, def) in [
        ("drawbar scale 0.15 -> 0.1501", &held, &bar),
        ("horn width 0.55 -> 0.551", &chord, &horn),
        ("fast horn 6.7 -> 6.701 Hz", &chord, &speed),
        ("click seed 87 -> 88", &held, &click),
    ] {
        let db = measure(phrase, def);
        eprintln!("organ negative control ({label}): {db:.1} dB");
        assert!(db > THRESHOLD_DB && db < -40.0, "{label}: {db}");
    }
    // The first-key rule is a construction decision: with "always" a legato
    // second key also gets percussion, so the profiles and renders differ.
    let always = changed(|d| d["voice"]["sources"][1]["when"] = json!("always"));
    let p = VoiceParams::default();
    let controls = registration(&always, "jazz");
    let legato = always.organ_profile(RATE, &p, &controls, false).unwrap();
    let first = original
        .organ_profile(RATE, &p, &registration(&original, "jazz"), false)
        .unwrap();
    assert_eq!(legato.mode_mask.count_ones(), 11);
    assert_eq!(first.mode_mask.count_ones(), 10);
    let run = phrase(vec![
        note(60.0, 0.0, 0.5, "jazz"),
        note(64.0, 0.2, 0.5, "jazz"),
    ]);
    let db = measure(&run, &always);
    eprintln!("organ negative control (percussion always): {db:.1} dB");
    assert!(db > THRESHOLD_DB, "{db}");
}

#[test]
fn compiled_organ_needs_its_preparation() {
    let def = organ();
    let controls = def.default_controls();
    let params = VoiceParams::default();
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    assert_eq!(
        def.start(&mut engine, VoiceId(1), params, &controls, common::on(&def)),
        Err(Error::NotPrepared)
    );
    assert_eq!(engine.active_voices(), 0);
    // A bank prepared with another click burst refuses the voices.
    let mut other = InstrumentEngine::<4>::new(RATE).unwrap();
    other
        .prepare_organ_with(Some(NoiseBurst {
            seed: Some(88),
            ..NoiseBurst::ORGAN
        }))
        .unwrap();
    let jazz = registration(&def, "jazz");
    assert_eq!(
        def.start(&mut other, VoiceId(1), params, &jazz, common::on(&def)),
        Err(Error::InvalidParameter)
    );
    assert_eq!(
        def.prepare_organ(&mut other, 2, common::ORGAN_BUS),
        Err(Error::InvalidParameter)
    );
    // Prepared: dry (start) and into a cabinet (start_keyed).
    def.prepare_organ(&mut engine, 2, common::ORGAN_BUS)
        .unwrap();
    def.start(&mut engine, VoiceId(1), params, &jazz, common::on(&def))
        .unwrap();
    let key = KeyContext {
        first_key: false,
        trigger: None,
        destination: Some(1),
    };
    def.start_keyed(
        &mut engine,
        VoiceId(2),
        params,
        &jazz,
        key,
        common::keyed(&def, key),
    )
    .unwrap();
    // A destination that was not prepared.
    let key = KeyContext {
        first_key: true,
        trigger: None,
        destination: Some(2),
    };
    assert_eq!(
        def.start_keyed(
            &mut engine,
            VoiceId(3),
            params,
            &jazz,
            key,
            common::keyed(&def, key)
        ),
        Err(Error::InvalidParameter)
    );
    assert_eq!(engine.active_voices(), 2);
    // Other families refuse the tonewheel entry points, and vice versa.
    let glass = definition("glass");
    assert_eq!(
        glass
            .organ_profile(RATE, &params, &glass.default_controls(), true)
            .err(),
        Some(Error::InvalidParameter)
    );
    assert_eq!(
        glass.start_keyed(
            &mut engine,
            VoiceId(4),
            params,
            &glass.default_controls(),
            KeyContext::default(),
            common::keyed(&glass, KeyContext::default())
        ),
        Err(Error::InvalidParameter)
    );
    assert_eq!(
        glass.prepare_organ(&mut engine, 2, common::ORGAN_BUS),
        Err(Error::InvalidParameter)
    );
    assert!(glass.cabinet_profile().is_none() && glass.noise_burst().is_none());
    assert_eq!(
        def.profile(RATE, &params, &controls).err(),
        Some(Error::InvalidParameter)
    );
    assert_eq!(
        def.sampled_profile(RATE, &params, &controls).err(),
        Some(Error::InvalidParameter)
    );
}
