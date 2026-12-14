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
//!
//! Shared by the hand-written golden test (`rust/dsp/tests/organ_render_golden.rs`)
//! and the compiled-definition golden test (`rust/instrument/tests/golden_live.rs`).
#![allow(dead_code, unused_imports)]
pub use note_dsp::{
    blocks::NoiseBurst,
    instrument::InstrumentProfile,
    live_timing::VoiceToken,
    organ::{Click, Options, Percussion, Registration, VoiceProfile},
    organ_cabinet::{Chorus, Profile, Speed},
    organ_keys::Keys,
    Command, Error, InstrumentEngine, Route, VoiceId, VoiceParams,
};

/// The Organ's bus id (its code) and a voice's route on it.
pub const ORGAN_BUS: usize = 6;
pub fn organ_route(destination: Option<usize>) -> Route {
    Route {
        destination: destination.unwrap_or(0),
        bus: ORGAN_BUS,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Note {
    midi: f64,
    velocity: f64,
    at: f64,
    hold: f64,
    registration: Registration,
    /// `None` renders the dry voice; `percussion` then decides the tone.
    destination: Option<usize>,
    percussion: bool,
    brightness: f64,
    bend: Option<(f64, f64)>,
    volume: Option<(f64, f64)>,
    /// Stop (8 ms) instead of release.
    stop: bool,
}
pub const fn note(midi: f64, at: f64, hold: f64, registration: Registration) -> Note {
    Note {
        midi,
        velocity: 0.7,
        at,
        hold,
        registration,
        destination: Some(0),
        percussion: true,
        brightness: 1.0,
        bend: None,
        volume: None,
        stop: false,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Control {
    Speed(f64, Speed),
    Chorus(f64, Chorus),
}

pub struct Scenario {
    notes: Vec<Note>,
    controls: Vec<Control>,
    /// Settings sent before anything renders (`None` keeps the defaults).
    initial: (Option<Speed>, Option<Chorus>),
    end: f64,
}

pub fn scenarios() -> Vec<Scenario> {
    use Registration::{Gospel, Jazz, Mellow, Original};
    let cabinet = Scenario {
        notes: vec![
            Note {
                velocity: 0.1,
                ..note(48.0, 0.0, 0.6, Original)
            },
            // Legato over the first key: no percussion; Jazz clicks. Bent.
            Note {
                bend: Some((0.5, 1.0)),
                velocity: 1.0,
                ..note(55.0, 0.3, 0.6, Jazz)
            },
            note(60.0, 0.7, 0.25, Gospel),
            // Every key released: percussion again.
            Note {
                brightness: 0.3,
                ..note(64.0, 1.2, 0.3, Mellow)
            },
            // A chord: only its first key triggers percussion.
            note(60.0, 1.6, 1.4, Gospel),
            note(64.0, 1.6, 1.4, Gospel),
            note(67.0, 1.6, 1.4, Gospel),
            Note {
                volume: Some((2.0, 0.4)),
                ..note(72.0, 1.6, 1.4, Gospel)
            },
            // A second organ destination keeps its own first-key ledger.
            Note {
                destination: Some(1),
                ..note(36.0, 1.0, 2.0, Jazz)
            },
            Note {
                destination: Some(1),
                brightness: 2.0,
                ..note(100.0, 1.3, 0.5, Original)
            },
            Note {
                destination: Some(1),
                ..note(24.0, 3.2, 0.5, Mellow)
            },
            Note {
                stop: true,
                ..note(61.37, 2.2, 0.5, Jazz)
            },
            // Fold-back keys; the percussion ratio clamps at 44.1 kHz for 115
            // and at both rates for 127.
            note(115.0, 3.1, 0.25, Gospel),
            Note {
                destination: Some(1),
                ..note(108.0, 3.25, 0.4, Gospel)
            },
            Note {
                brightness: 0.01,
                ..note(127.0, 3.45, 0.3, Jazz)
            },
            note(91.0, 3.5, 0.6, Original),
        ],
        controls: vec![
            Control::Chorus(0.9, Chorus::Warm),
            Control::Speed(1.1, Speed::Fast),
            Control::Chorus(2.0, Chorus::Wide),
            Control::Speed(2.4, Speed::Still),
            Control::Speed(2.9, Speed::Slow),
            Control::Chorus(3.3, Chorus::Off),
            Control::Speed(3.6, Speed::Fast),
        ],
        initial: (None, None),
        end: 4.4,
    };
    let mut dry = Vec::new();
    let mut at = 0.0;
    for registration in [Original, Jazz, Gospel, Mellow] {
        for percussion in [true, false] {
            for midi in [30.0, 60.0, 96.0, 120.0] {
                dry.push(Note {
                    destination: None,
                    percussion,
                    ..note(midi, at, 0.11, registration)
                });
                at += 0.07;
            }
        }
    }
    let dry = Scenario {
        notes: dry,
        controls: vec![],
        initial: (None, None),
        end: at + 0.3,
    };
    let activated = Scenario {
        notes: vec![
            note(53.0, 0.05, 1.5, Mellow),
            note(57.0, 0.05, 1.5, Mellow),
            note(60.0, 0.06, 1.5, Mellow),
            Note {
                destination: Some(1),
                ..note(41.0, 0.4, 1.0, Original)
            },
        ],
        controls: vec![Control::Speed(1.0, Speed::Slow)],
        initial: (Some(Speed::Fast), Some(Chorus::Wide)),
        end: 2.0,
    };
    vec![cabinet, dry, activated]
}

/// How a voice starts: the hand-written command, or an alternative path that
/// must render the same bits.
pub type Start<'a> =
    dyn FnMut(&mut InstrumentEngine<32>, VoiceId, VoiceParams, Options, Option<usize>) + 'a;

pub fn command_start(
    engine: &mut InstrumentEngine<32>,
    id: VoiceId,
    params: VoiceParams,
    options: Options,
    destination: Option<usize>,
) {
    engine
        .command(Command::StartOrgan {
            id,
            params,
            options,
            destination,
        })
        .unwrap();
}

/// The hand-written Organ through `start_organ_profile`, with the bank and
/// cabinets prepared from the explicit hand-written data.
pub fn profile_start(
    engine: &mut InstrumentEngine<32>,
    id: VoiceId,
    params: VoiceParams,
    options: Options,
    destination: Option<usize>,
) {
    let profile = InstrumentProfile::organ(engine.sample_rate(), params, options).unwrap();
    assert_eq!(
        profile.organ_voice(),
        Some(options.voice_profile(engine.sample_rate()))
    );
    engine
        .start_organ_profile(id, params, profile, destination, organ_route(destination))
        .unwrap();
}

/// How the engine is prepared: the bank and two cabinets.
pub type Prepare<'a> = dyn Fn(&mut InstrumentEngine<32>) + 'a;
/// The hand-written preparation (`explicit`: from the explicit hand-written
/// burst and cabinet data rather than the constant helpers).
pub fn prepare_reference(engine: &mut InstrumentEngine<32>, explicit: bool) {
    if explicit {
        engine.prepare_organ_with(Some(NoiseBurst::ORGAN)).unwrap();
        engine
            .prepare_organ_destinations_with(2, Profile::ORGAN, ORGAN_BUS)
            .unwrap();
    } else {
        engine.prepare_organ_destinations(2).unwrap();
    }
}

pub fn render_prepared(
    rate: f64,
    scenario: &Scenario,
    start: &mut Start,
    prepare: &Prepare,
) -> Vec<f32> {
    let mut engine = InstrumentEngine::<32>::new(rate).unwrap();
    prepare(&mut engine);
    if let Some(speed) = scenario.initial.0 {
        engine.command(Command::OrganSpeed { speed }).unwrap();
    }
    if let Some(chorus) = scenario.initial.1 {
        engine.command(Command::OrganChorus { chorus }).unwrap();
    }
    let mut keys = Keys::<32>::default();
    let notes = &scenario.notes;
    let offset = 0.0103;
    let token = |i: usize| VoiceToken {
        slot: i as u32 + 1,
        generation: 1,
    };
    let id = |i: usize| VoiceId(i as u32 + 1);
    let n = notes.len();
    let (mut started, mut ended, mut cleaned) = (vec![false; n], vec![false; n], vec![false; n]);
    let (mut bent, mut turned) = (vec![false; n], vec![false; n]);
    let mut clean_at = vec![f64::INFINITY; n];
    let mut controls = vec![false; scenario.controls.len()];
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let lookahead = 0.02;
    while engine.current_time() < scenario.end {
        let now = engine.current_time();
        let block_end = now + 128.0 / rate;
        for (i, control) in scenario.controls.iter().enumerate() {
            let (at, command) = match *control {
                Control::Speed(at, speed) => (at, Command::OrganSpeed { speed }),
                Control::Chorus(at, chorus) => (at, Command::OrganChorus { chorus }),
            };
            if !controls[i] && offset + at < block_end {
                engine.command(command).unwrap();
                controls[i] = true;
            }
        }
        // Releases first, so the ledger knows every scheduled key-up before
        // a later onset asks whether it is the first key.
        for (i, n) in notes.iter().enumerate() {
            let off = offset + n.at + n.hold;
            if started[i] && !ended[i] && off < block_end + lookahead {
                let at = off.max(now);
                if n.stop {
                    if off < block_end {
                        engine.command(Command::Stop { id: id(i) }).unwrap();
                        if n.destination.is_some() {
                            keys.stop(token(i), now).unwrap();
                        }
                        clean_at[i] = now + 0.008 + 0.1;
                        ended[i] = true;
                    }
                } else {
                    engine
                        .command(Command::Release {
                            id: id(i),
                            at: Some(at),
                        })
                        .unwrap();
                    if n.destination.is_some() {
                        keys.release(token(i), at).unwrap();
                    }
                    clean_at[i] = at + 0.035 + 0.1;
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
                    ..VoiceParams::default()
                };
                let percussion = match n.destination {
                    Some(d) => keys
                        .insert(token(i), d as u32, params.start_time, now)
                        .unwrap(),
                    None => n.percussion,
                };
                let options = Options {
                    registration: n.registration,
                    percussion,
                };
                start(&mut engine, id(i), params, options, n.destination);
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
    assert_eq!(keys.retained(), 0);
    out
}

pub fn fnv(samples: &[f32]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for s in samples {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

pub fn hashes(start: &mut Start, prepare: &Prepare) -> Vec<(f64, usize, u64)> {
    let mut hashes = Vec::new();
    for rate in [48000.0, 44100.0] {
        for (index, scenario) in scenarios().iter().enumerate() {
            let samples = render_prepared(rate, scenario, start, prepare);
            assert!(samples.iter().any(|s| s.abs() > 0.01));
            assert!(samples.iter().all(|s| s.is_finite()));
            hashes.push((rate, index, fnv(&samples)));
        }
    }
    hashes
}

pub const PINNED: [u64; 6] = [
    0xd3ed3da2881db9b7,
    0xfb000b5759f4a41d,
    0x6d571f0de2a54308,
    0xfbe65a25de4e90e6,
    0x735b3cc3578455f1,
    0xda8acf7bb170ee1b,
];
