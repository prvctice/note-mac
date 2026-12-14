//! Pins the hand-written Rhodes and Ice renders bit for bit, so changes to how
//! their voices are constructed can prove they leave the audio unchanged.
//! The phrase covers velocities (including out-of-range ones), the key range
//! and fractional keys, sub-sample onsets, brightness and release settings,
//! short, held and pedal-held notes, overlapping voices, a pitch bend, a
//! volume change, a stolen (stopped) voice, and a silent gap after which new
//! voices meet the instrument's shared modulation clock (Rhodes's tremolo and
//! chorus LFOs, Ice's tape wow and flutter) where it paused.
//!
//! Shared by the hand-written golden test (`rust/dsp/tests/rhodes_ice_render_golden.rs`)
//! and the compiled-definition golden test (`rust/instrument/tests/golden_live.rs`).
#![allow(dead_code, unused_imports)]
pub use note_dsp::{
    blocks::NoiseBurst,
    ice::StringProfile,
    instrument::{Instrument, InstrumentProfile},
    rhodes::TineProfile,
    scope::Modulator,
    Command, Error, InstrumentEngine, Route, VoiceId, VoiceParams,
};

/// The route a built-in plays on: destination 0, its bus id.
pub fn on(instrument: Instrument) -> Route {
    Route {
        destination: 0,
        bus: instrument.into(),
    }
}

#[derive(Clone, Copy)]
pub struct Note {
    pub midi: f64,
    pub velocity: f64,
    pub at: f64,
    /// Seconds the key is held; `None` holds it until the pedal lifts.
    pub hold: Option<f64>,
    pub brightness: f64,
    pub release: f64,
    pub bend: Option<(f64, f64)>,
    pub volume: Option<(f64, f64)>,
    /// Stop (steal) the voice this many seconds after onset.
    pub stop: Option<f64>,
}
pub const fn note(midi: f64, velocity: f64, at: f64, hold: f64) -> Note {
    Note {
        midi,
        velocity,
        at,
        hold: Some(hold),
        brightness: 1.0,
        release: 0.7,
        bend: None,
        volume: None,
        stop: None,
    }
}
/// The sustain pedal lifts here; pedal-held notes release together.
pub const PEDAL_UP: f64 = 2.35;

pub fn phrase() -> Vec<Note> {
    vec![
        note(60.0, 0.7, 0.0, 0.5),
        note(36.0, 0.2, 0.011, 1.2),
        note(84.0, 1.0, 0.05, 0.08),
        note(72.0, 1.3, 0.1, 0.4),   // above range: clamps to 1
        note(48.0, -0.2, 0.15, 0.6), // below range: clamps to 0
        Note {
            brightness: 0.3,
            ..note(64.0, 0.55, 0.2, 0.9)
        },
        Note {
            brightness: 2.5,
            release: 0.05,
            ..note(67.0, 0.85, 0.25, 0.3)
        },
        Note {
            release: 3.0,
            ..note(55.0, 0.4, 0.3, 0.35)
        },
        note(108.0, 0.9, 0.4, 0.5),
        note(21.0, 0.1, 0.42, 0.7),
        note(61.37, 0.62, 0.5003, 0.45), // fractional key, sub-sample onset
        Note {
            bend: Some((0.2, 1.5)),
            ..note(62.0, 0.66, 0.6, 0.8)
        },
        Note {
            volume: Some((0.15, 0.4)),
            ..note(65.0, 0.5, 0.65, 0.7)
        },
        Note {
            stop: Some(0.25),
            ..note(69.0, 0.75, 0.7, 2.0)
        },
        // Pedal passage: held until the pedal lifts, one key struck twice.
        Note {
            hold: None,
            ..note(52.0, 0.45, 1.0, 0.0)
        },
        Note {
            hold: None,
            ..note(59.0, 0.5, 1.02, 0.0)
        },
        Note {
            hold: None,
            ..note(64.0, 0.6, 1.04, 0.0)
        },
        Note {
            hold: None,
            ..note(64.0, 0.8, 1.6, 0.0)
        },
        note(96.0, 0.35, 1.3, 0.2),
        note(40.0, 0.95, 1.5, 4.2), // a long note ringing to its end
        // After a silent gap: the shared clock resumes where it paused.
        note(57.0, 0.7, 7.2, 0.6),
        note(76.0, 0.3, 7.25, 0.3),
        note(31.0, 0.5, 7.3, 1.0),
    ]
}

/// Release seconds the hand-written instruments hear for a release setting.
pub fn heard_release(instrument: Instrument, release: f64) -> f64 {
    match instrument {
        Instrument::Rhodes => release.min(1.2) * 0.55 + 0.06,
        _ => release.min(1.6) * 0.5 + 0.1,
    }
}

/// Host uniforms for Rhodes's hammer noise (deterministic here).
pub fn uniforms(rate: f64) -> Vec<f64> {
    let mut seed = 0x2545f491u32;
    (0..(rate * 0.06).floor() as usize)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed >> 8) / 16777216.0
        })
        .collect()
}

/// The hand-written preparation: Rhodes's or Ice's bank from constants.
pub fn prepare_reference(instrument: Instrument, engine: &mut InstrumentEngine<16>, rate: f64) {
    match instrument {
        Instrument::Rhodes => engine.prepare_rhodes(&uniforms(rate)).unwrap(),
        _ => engine.prepare_ice().unwrap(),
    }
}

/// One phrase on one engine. `prepare` readies the engine and `start` admits
/// a voice; everything else is the shared host behavior (releases, pedal,
/// bend, volume, steal, cleanup).
pub fn render_with(
    instrument: Instrument,
    rate: f64,
    prepare: impl FnOnce(&mut InstrumentEngine<16>),
    mut start: impl FnMut(&mut InstrumentEngine<16>, VoiceId, VoiceParams),
) -> Vec<f32> {
    let mut engine = InstrumentEngine::<16>::new(rate).unwrap();
    prepare(&mut engine);
    let notes = phrase();
    let offset = 0.0103;
    let id = |i: usize| VoiceId(i as u32 + 1);
    let n = notes.len();
    let (mut started, mut bent, mut turned, mut stopped) = (
        vec![false; n],
        vec![false; n],
        vec![false; n],
        vec![false; n],
    );
    let mut released: Vec<Option<f64>> = vec![None; n];
    let mut cleaned = vec![false; n];
    let mut out = Vec::new();
    // Host buffers of varying size; commands land between them.
    let chunks = [128usize, 77, 128, 256, 31, 128];
    let mut chunk = 0;
    let end = 9.0;
    while engine.current_time() < end {
        let frames = chunks[chunk % chunks.len()];
        chunk += 1;
        let block_end = engine.current_time() + frames as f64 / rate;
        let now = engine.current_time();
        for (i, note) in notes.iter().enumerate() {
            let onset = offset + note.at;
            if !started[i] && onset < block_end + 0.02 {
                let params = VoiceParams {
                    midi: note.midi,
                    velocity: note.velocity,
                    start_time: onset.max(now),
                    release: note.release,
                    brightness: note.brightness,
                    ..VoiceParams::default()
                };
                start(&mut engine, id(i), params);
                started[i] = true;
            }
            if !started[i] || cleaned[i] {
                continue;
            }
            if let Some((at, semitones)) = note.bend {
                if !bent[i] && onset + at < block_end {
                    engine
                        .command(Command::PitchBend {
                            id: id(i),
                            semitones,
                        })
                        .unwrap();
                    bent[i] = true;
                }
            }
            if let Some((at, value)) = note.volume {
                if !turned[i] && onset + at < block_end {
                    engine
                        .command(Command::Volume { id: id(i), value })
                        .unwrap();
                    turned[i] = true;
                }
            }
            if let Some(at) = note.stop {
                if !stopped[i] && onset + at < block_end {
                    engine.command(Command::Stop { id: id(i) }).unwrap();
                    stopped[i] = true;
                    released[i] = Some(now - heard_release(instrument, note.release) + 0.02);
                }
            }
            let key_up = match note.hold {
                Some(hold) => onset + hold,
                None => offset + PEDAL_UP,
            };
            if released[i].is_none() && key_up < block_end {
                let at = key_up.max(now);
                engine
                    .command(Command::Release {
                        id: id(i),
                        at: Some(at),
                    })
                    .unwrap();
                released[i] = Some(at);
            }
            // The host cleans a voice once its release has rung out.
            if let Some(at) = released[i] {
                if now >= at + heard_release(instrument, note.release) + 0.15 {
                    // Ice voices end by themselves; their slot may be reused.
                    if engine.state(id(i)).is_some_and(|s| !s.ended) {
                        engine.command(Command::Clean { id: id(i) }).unwrap();
                    }
                    cleaned[i] = true;
                }
            }
        }
        let (mut left, mut right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
    }
    assert!(cleaned.iter().all(|c| *c), "every note is cleaned");
    assert_eq!(engine.active_voices(), 0);
    out
}

pub fn render(instrument: Instrument, rate: f64) -> Vec<f32> {
    let prepare = |engine: &mut InstrumentEngine<16>| prepare_reference(instrument, engine, rate);
    render_with(instrument, rate, prepare, |engine, id, params| {
        engine
            .command(Command::StartInstrument {
                id,
                instrument,
                params,
            })
            .unwrap()
    })
}

/// The same phrase started through the profile API with the hand-written
/// profiles (`start_tine`, `start_strings`).
pub fn render_via_profiles(instrument: Instrument, rate: f64) -> Vec<f32> {
    let prepare = |engine: &mut InstrumentEngine<16>| prepare_reference(instrument, engine, rate);
    render_with(
        instrument,
        rate,
        prepare,
        |engine, id, params| match instrument {
            Instrument::Rhodes => engine
                .start_tine(id, params, TineProfile::new(params), on(instrument))
                .unwrap(),
            _ => engine
                .start_strings(
                    id,
                    params,
                    InstrumentProfile::new(instrument, rate, params).unwrap(),
                    StringProfile::new(params),
                    on(instrument),
                )
                .unwrap(),
        },
    )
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

/// Rhodes and Ice at 48 kHz, then at 44.1 kHz.
pub const PINNED: [u64; 4] = [
    0x3739bfb9a8aeb98c,
    0x91cc065772fb8a69,
    0xc2fe25cd07afce10,
    0xa3378f1f3a320ce5,
];
