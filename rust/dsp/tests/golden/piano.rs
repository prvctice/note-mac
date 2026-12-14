//! Pins the hand-written Piano and Felt renders bit for bit, so changes to how
//! sampled voices are constructed can prove they leave the audio unchanged.
//! Synthetic, deterministic recordings (mono and stereo, different lengths)
//! stand in for the Salamander set; the phrase covers velocity-layer
//! crossfades, the zero-weight neighbor, zone edges and fractional keys,
//! brightness, release settings, pitch bend, a pending start attached later,
//! held notes that outlive their recordings and an overlapping chord.
//!
//! Shared by the hand-written golden test (`rust/dsp/tests/piano_render_golden.rs`)
//! and the compiled-definition golden test (`rust/instrument/tests/golden_live.rs`).
#![allow(dead_code, unused_imports)]
pub use note_dsp::{
    instrument::Instrument,
    piano::{Key, SampledProfile, LAYERS},
    sample::Pcm,
    Command, Error, InstrumentEngine, Route, VoiceId, VoiceParams,
};

/// The route a built-in plays on: destination 0, its bus id.
pub fn on(instrument: Instrument) -> Route {
    Route {
        destination: 0,
        bus: instrument.into(),
    }
}

pub fn recording(rate: f64, root: u8, layer: u8) -> Pcm {
    let seconds = 0.35 + f64::from(root % 7) * 0.09 + f64::from(layer) * 0.01;
    let frames = (rate * seconds) as usize;
    let hz = 440.0 * 2.0_f64.powf((f64::from(root) - 69.0) / 12.0);
    let mut seed = u32::from(root) * 131 + u32::from(layer);
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for i in 0..frames {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let t = i as f64 / rate;
        let decay = (-t * (3.0 + f64::from(layer) * 0.1)).exp();
        let noise = (f64::from(seed >> 8) / 16777216.0 - 0.5) * 0.01;
        let tone = (std::f64::consts::TAU * hz * t).sin() * (0.05 + f64::from(layer) * 0.02);
        let over = (std::f64::consts::TAU * hz * 2.01 * t).sin() * 0.03;
        left.push(((tone + over + noise) * decay) as f32);
        right.push(((tone - over * 0.5 - noise) * decay) as f32);
    }
    // Odd roots are mono so the stereo/mono filter-channel rule is covered.
    let right = root.is_multiple_of(2).then(|| right.into_boxed_slice());
    Pcm::new(rate, left.into_boxed_slice(), right).unwrap()
}

#[derive(Clone, Copy)]
pub struct Note {
    midi: f64,
    velocity: f64,
    at: f64,
    hold: f64,
    brightness: f64,
    release: f64,
    bend: Option<(f64, f64)>,
    pending: Option<f64>,
}
pub const fn note(midi: f64, velocity: f64, at: f64, hold: f64) -> Note {
    Note {
        midi,
        velocity,
        at,
        hold,
        brightness: 1.0,
        release: 0.7,
        bend: None,
        pending: None,
    }
}

pub fn phrase() -> Vec<Note> {
    vec![
        note(60.0, 0.3125, 0.0, 0.4),  // 3/7 crossfade at one half
        note(61.4, 0.9, 0.05, 0.2),    // 11/15, fractional key, root 60
        note(108.0, 1.0, 0.1, 3.0),    // top zone, one layer, outlives its recording
        note(21.0, 0.01, 0.12, 0.3),   // bottom zone, softest layer
        note(127.0, 0.6, 0.2, 0.25),   // above the bank: clamps to 108
        note(0.0, 0.8, 0.22, 0.25),    // below the bank: clamps to 21
        note(22.5, 0.6875, 0.3, 0.3),  // midpoint rounds up to 24
        note(62.0, 0.4375, 0.35, 0.5), // zero-weight neighbor (7/11)
        Note {
            brightness: 0.3,
            ..note(63.0, 0.75, 0.4, 0.4)
        },
        Note {
            brightness: 1.6,
            release: 0.05,
            ..note(64.0, 0.55, 0.45, 0.3)
        },
        Note {
            release: 4.0,
            ..note(57.0, 0.2, 0.5, 0.2)
        },
        Note {
            bend: Some((0.62, 1.5)),
            ..note(60.0, 0.66, 0.55, 0.6)
        },
        Note {
            pending: Some(0.7),
            ..note(66.0, 0.5, 0.6, 0.5)
        },
        note(48.0, 0.45, 0.9, 1.4),
        note(55.0, 0.5, 0.9, 1.4),
        note(64.0, 0.6, 0.91, 1.4),
    ]
}

pub fn prepare<const N: usize>(engine: &mut InstrumentEngine<N>, rate: f64) {
    for root in [21, 24, 48, 54, 57, 60, 63, 66, 108] {
        for layer in LAYERS {
            engine
                .prepare_piano_sample(Key { root, layer }, recording(rate, root, layer))
                .unwrap();
        }
    }
}

/// `via_profile` starts every voice through `start_sampled` with the
/// hand-written `SampledProfile` instead of the instrument commands.
pub fn render(instrument: Instrument, rate: f64, via_profile: bool) -> Vec<f32> {
    render_with(rate, |engine, id, params, pending| {
        if via_profile {
            let profile =
                SampledProfile::new(rate, params, instrument == Instrument::Felt).unwrap();
            engine
                .start_sampled(id, params, profile, pending, on(instrument))
                .unwrap();
        } else if pending {
            engine
                .command(Command::StartPendingPiano {
                    id,
                    instrument,
                    params,
                })
                .unwrap();
        } else {
            engine
                .command(Command::StartInstrument {
                    id,
                    instrument,
                    params,
                })
                .unwrap();
        }
    })
}

/// The phrase on one engine. `admit` starts a voice (`pending`: before its
/// recordings attach); everything else is the shared host behavior
/// (attaching, bends, releases, cleaning when the samples end).
pub fn render_with(
    rate: f64,
    mut admit: impl FnMut(&mut InstrumentEngine<16>, VoiceId, VoiceParams, bool),
) -> Vec<f32> {
    let mut engine = InstrumentEngine::<16>::new(rate).unwrap();
    prepare(&mut engine, rate);
    let notes = phrase();
    let start = 0.0103;
    let id = |i: usize| VoiceId(i as u32 + 1);
    let mut started = vec![false; notes.len()];
    let mut attached = vec![false; notes.len()];
    let mut bent = vec![false; notes.len()];
    let mut released = vec![false; notes.len()];
    let mut cleaned = vec![false; notes.len()];
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let end = 4.5;
    while engine.current_time() < end {
        let block_end = engine.current_time() + 128.0 / rate;
        for (i, n) in notes.iter().enumerate() {
            let onset = start + n.at;
            if !started[i] && onset < block_end + 0.02 {
                let params = VoiceParams {
                    midi: n.midi,
                    velocity: n.velocity,
                    start_time: onset.max(engine.current_time()),
                    release: n.release,
                    brightness: n.brightness,
                    ..VoiceParams::default()
                };
                admit(&mut engine, id(i), params, n.pending.is_some());
                started[i] = true;
            }
            if let Some(at) = n.pending {
                if started[i] && !attached[i] && start + at < block_end {
                    engine.attach_cached_piano_sources(id(i)).unwrap();
                    attached[i] = true;
                }
            }
            if let Some((at, semitones)) = n.bend {
                if started[i] && !bent[i] && start + at < block_end {
                    engine
                        .command(Command::PitchBend {
                            id: id(i),
                            semitones,
                        })
                        .unwrap();
                    bent[i] = true;
                }
            }
            if started[i] && !released[i] && !cleaned[i] && onset + n.hold < block_end {
                engine
                    .command(Command::Release {
                        id: id(i),
                        at: Some((onset + n.hold).max(engine.current_time())),
                    })
                    .unwrap();
                released[i] = true;
            }
        }
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
        for (i, clean) in cleaned.iter_mut().enumerate() {
            if !*clean
                && started[i]
                && engine
                    .state(id(i))
                    .is_some_and(|s| s.source_ended && !s.ended)
            {
                engine.command(Command::Clean { id: id(i) }).unwrap();
                *clean = true;
            }
        }
    }
    assert!(
        cleaned.iter().all(|c| *c),
        "every note ends with its samples"
    );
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

/// Grand piano and Felt at 48 kHz, then at 44.1 kHz.
pub const PINNED: [u64; 4] = [
    0xc634c56d849b3d29,
    0x83c92474f79a0549,
    0x3e8f28ad82950657,
    0x14e3abd82e71bf51,
];
