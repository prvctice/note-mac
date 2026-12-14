//! A host for families whose voices share instrument-scope state (tine and
//! string): voices are admitted as their onsets approach (so the shared
//! modulators start where the app starts them), then released, bent, turned
//! down, stolen and cleaned on both paths alike.
use note_dsp::{instrument::Instrument, Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::CompiledInstrument;

/// One played note and what the host does to it.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    pub params: VoiceParams,
    pub release_at: f64,
    /// (seconds after onset, semitones)
    pub bend: Option<(f64, f64)>,
    /// (seconds after onset, volume)
    pub volume: Option<(f64, f64)>,
    /// Stop (steal) the voice this many seconds after onset.
    pub stop: Option<f64>,
}
impl Played {
    pub fn new(midi: f64, velocity: f64, at: f64, hold: f64) -> Self {
        Self {
            params: VoiceParams {
                midi,
                velocity,
                start_time: at,
                ..VoiceParams::default()
            },
            release_at: at + hold,
            bend: None,
            volume: None,
            stop: None,
        }
    }
}

/// Deterministic host uniforms for a host noise burst.
pub fn uniforms(count: usize) -> Vec<f64> {
    let mut seed = 0x2545f491u32;
    (0..count)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed >> 8) / 16777216.0
        })
        .collect()
}

/// Render `notes` at `rate`: through the hand-written `kind` (`compiled`
/// false) or through the definition. Returns interleaved stereo.
pub fn render(
    kind: Instrument,
    def: &CompiledInstrument,
    notes: &[Played],
    rate: f64,
    compiled: bool,
) -> Vec<f32> {
    let mut engine = InstrumentEngine::<16>::new(rate).unwrap();
    let noise = uniforms(def.noise_frames(rate));
    if compiled {
        def.prepare(&mut engine, &noise).unwrap();
    } else if kind == Instrument::Rhodes {
        engine.prepare_rhodes(&noise).unwrap();
    } else {
        engine.prepare_ice().unwrap();
    }
    let controls = def.default_controls();
    let n = notes.len();
    let id = |i: usize| VoiceId(i as u32 + 1);
    let heard = |i: usize| def.heard_release(notes[i].params.release).unwrap();
    let (mut started, mut bent, mut turned) = (vec![false; n], vec![false; n], vec![false; n]);
    let mut ended: Vec<Option<f64>> = vec![None; n];
    let mut cleaned = vec![false; n];
    let end = (0..n)
        .map(|i| notes[i].release_at + heard(i) + 0.2)
        .fold(0.0, f64::max);
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    while engine.current_time() < end {
        let now = engine.current_time();
        let block_end = now + 128.0 / rate;
        for (i, note) in notes.iter().enumerate() {
            let onset = note.params.start_time;
            if !started[i] && onset < block_end + 0.02 {
                let params = VoiceParams {
                    start_time: onset.max(now),
                    ..note.params
                };
                if compiled {
                    def.start(&mut engine, id(i), params, &controls, super::on(def))
                        .unwrap();
                } else {
                    engine
                        .command(Command::StartInstrument {
                            id: id(i),
                            instrument: kind,
                            params,
                        })
                        .unwrap();
                }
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
            if ended[i].is_none() {
                if note.stop.is_some_and(|at| onset + at < block_end) {
                    engine.command(Command::Stop { id: id(i) }).unwrap();
                    ended[i] = Some(now + 0.05);
                } else if note.release_at < block_end {
                    let at = note.release_at.max(now);
                    engine
                        .command(Command::Release {
                            id: id(i),
                            at: Some(at),
                        })
                        .unwrap();
                    ended[i] = Some(at + heard(i) + 0.15);
                }
            }
            // The host cleans a voice once its release has rung out (string
            // voices also end by themselves; their slot may be reused).
            if ended[i].is_some_and(|at| now >= at) {
                if engine.state(id(i)).is_some_and(|s| !s.ended) {
                    engine.command(Command::Clean { id: id(i) }).unwrap();
                }
                cleaned[i] = true;
            }
        }
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
    }
    assert!(cleaned.iter().all(|c| *c), "every note is cleaned");
    out
}
