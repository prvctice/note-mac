//! Canonical voice transport shared by the main controller and AudioWorklet.
//! Numeric encoding contains no synthesis or lifecycle decisions.
use crate::{Control, Message};
use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    organ::{Options, Registration},
    piano::{Bindings, SampleToken},
    voice_control::{EndKind, Ending},
    RenderCommand, VoiceParams,
};
pub const COMMAND_FIELDS: usize = 32;
/// Encode a canonical construction or a controller effect. `created_at` is the
/// original parameter clock for construction; other commands ignore it.
pub fn encode(message: Message, created_at: f64) -> Option<[f64; COMMAND_FIELDS]> {
    let mut p = [0.0; COMMAND_FIELDS];
    p[1] = f64::from(message.token.slot);
    p[2] = f64::from(message.token.generation);
    let start = match message.control {
        Control::Start {
            params,
            destination,
        } => Some((Instrument::Glass, params, destination, Options::default())),
        Control::StartOrgan {
            params,
            destination,
            options,
        } => Some((Instrument::Organ, params, destination, options)),
        Control::StartPendingPiano {
            instrument,
            params,
            destination,
        } => {
            if !matches!(instrument, Instrument::Piano | Instrument::Felt) {
                return None;
            }
            Some((instrument, params, destination, Options::default()))
        }
        Control::StartInstrument {
            instrument,
            params,
            destination,
        } => {
            if matches!(
                instrument,
                Instrument::Glass | Instrument::Organ | Instrument::Piano | Instrument::Felt
            ) {
                return None;
            }
            Some((instrument, params, destination, Options::default()))
        }
        // Custom definitions are desktop-only: no browser wire encoding.
        Control::StartCustom { .. } => return None,
        Control::Envelope(ending) => {
            p[0] = 1.0;
            p[3..8].copy_from_slice(&[
                if ending.kind == EndKind::Release {
                    0.0
                } else {
                    1.0
                },
                ending.requested_at,
                ending.at,
                ending.held,
                ending.duration,
            ]);
            None
        }
        Control::Render(render) => {
            match render {
                RenderCommand::ExponentialEnvelope { at, held, duration } => {
                    p[0] = 2.0;
                    p[3..6].copy_from_slice(&[at, held, duration]);
                }
                RenderCommand::Envelope { at, held, duration } => {
                    p[0] = 3.0;
                    p[3..6].copy_from_slice(&[at, held, duration]);
                }
                RenderCommand::Detune {
                    mode,
                    cents,
                    requested_at,
                    tau,
                } => {
                    p[0] = 4.0;
                    p[3..7].copy_from_slice(&[mode as f64, cents, requested_at, tau]);
                }
                RenderCommand::Volume {
                    value,
                    requested_at,
                    tau,
                } => {
                    p[0] = 5.0;
                    p[3..6].copy_from_slice(&[value, requested_at, tau]);
                }
                RenderCommand::StopMode { mode, at } => {
                    p[0] = 6.0;
                    p[3..5].copy_from_slice(&[mode as f64, at]);
                }
                RenderCommand::CleanMode { mode } => {
                    p[0] = 7.0;
                    p[3] = mode as f64;
                }
                RenderCommand::Disconnect => p[0] = 8.0,
            }
            None
        }
        Control::AttachPiano {
            bindings,
            semitones,
        } => {
            p[0] = 9.0;
            for (i, token) in bindings.0.into_iter().enumerate() {
                if let Some(token) = token {
                    if token.slot == 0 || token.generation == 0 {
                        return None;
                    }
                    p[3 + i * 2] = f64::from(token.slot);
                    p[4 + i * 2] = f64::from(token.generation);
                }
            }
            p[7] = semitones;
            None
        }
    };
    if let Some((instrument, params, destination, options)) = start {
        p[3..15].copy_from_slice(&[
            f64::from(instrument.code()),
            destination as f64,
            params.midi,
            params.velocity,
            params.start_time,
            params.release,
            params.brightness,
            params.volume,
            params.attack,
            options.registration as u32 as f64,
            f64::from(options.percussion),
            created_at,
        ]);
    }
    decode(&p).map(|_| p)
}
fn uint(value: f64, max: u64) -> Option<u64> {
    (value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= max as f64)
        .then_some(value as u64)
}
pub fn frame(value: f64) -> Option<u64> {
    uint(value, 9_007_199_254_740_991)
}
fn boolean(value: f64) -> Option<bool> {
    match value {
        0.0 => Some(false),
        1.0 => Some(true),
        _ => None,
    }
}
fn voice(slot: f64, generation: f64) -> Option<VoiceToken> {
    let token = VoiceToken {
        slot: uint(slot, crate::VOICES as u64)? as u32,
        generation: uint(generation, u32::MAX as u64)? as u32,
    };
    (token.slot != 0 && token.generation != 0).then_some(token)
}
fn sample(slot: f64, generation: f64) -> Option<SampleToken> {
    let token = SampleToken {
        slot: uint(slot, note_dsp::piano::RESOURCE_SLOTS as u64)? as u16,
        generation: uint(generation, u32::MAX as u64)? as u32,
    };
    (token.slot != 0 && token.generation != 0).then_some(token)
}
fn instrument(value: f64) -> Option<Instrument> {
    Instrument::from_code(uint(value, 8)? as u32)
}
/// Parse the whole packet before its caller enqueues anything.
pub fn decode(p: &[f64; COMMAND_FIELDS]) -> Option<(Message, Option<f64>)> {
    if !p.iter().all(|v| v.is_finite()) {
        return None;
    }
    let op = uint(p[0], 9)? as u32;
    let mut initialized = None;
    let control = match op {
        0 => {
            let instrument = instrument(p[3])?;
            let destination = uint(p[4], crate::TRACKS as u64)? as usize;
            let params = VoiceParams {
                midi: p[5],
                velocity: p[6],
                start_time: p[7],
                release: p[8],
                brightness: p[9],
                volume: p[10],
                attack: p[11],
            };
            if params.start_time < 0.0 || p[14] < 0.0 || p[14] > params.start_time {
                return None;
            }
            initialized = Some(p[14]);
            match instrument {
                Instrument::Glass => Control::Start {
                    params,
                    destination,
                },
                Instrument::Piano | Instrument::Felt => Control::StartPendingPiano {
                    params,
                    destination,
                    instrument,
                },
                Instrument::Organ => Control::StartOrgan {
                    params,
                    destination,
                    options: Options {
                        registration: Registration::from_code(uint(p[12], 3)? as u32)?,
                        percussion: boolean(p[13])?,
                    },
                },
                _ => Control::StartInstrument {
                    params,
                    destination,
                    instrument,
                },
            }
        }
        1 => Control::Envelope(Ending {
            kind: match p[3] {
                0.0 => EndKind::Release,
                1.0 => EndKind::Stop,
                _ => return None,
            },
            requested_at: p[4],
            at: p[5],
            held: p[6],
            duration: p[7],
        }),
        2 => Control::Render(RenderCommand::ExponentialEnvelope {
            at: p[3],
            held: p[4],
            duration: p[5],
        }),
        3 => Control::Render(RenderCommand::Envelope {
            at: p[3],
            held: p[4],
            duration: p[5],
        }),
        4 => Control::Render(RenderCommand::Detune {
            mode: uint(p[3], (note_dsp::instrument::MAX_SOURCES - 1) as u64)? as usize,
            cents: p[4],
            requested_at: p[5],
            tau: p[6],
        }),
        5 => Control::Render(RenderCommand::Volume {
            value: p[3],
            requested_at: p[4],
            tau: p[5],
        }),
        6 => Control::Render(RenderCommand::StopMode {
            mode: uint(p[3], (note_dsp::instrument::MAX_SOURCES - 1) as u64)? as usize,
            at: p[4],
        }),
        7 => Control::Render(RenderCommand::CleanMode {
            mode: uint(p[3], (note_dsp::instrument::MAX_SOURCES - 1) as u64)? as usize,
        }),
        8 => Control::Render(RenderCommand::Disconnect),
        9 => {
            let binding = |slot, generation| {
                if slot == 0.0 && generation == 0.0 {
                    Some(None)
                } else {
                    sample(slot, generation).map(Some)
                }
            };
            Control::AttachPiano {
                bindings: Bindings([binding(p[3], p[4])?, binding(p[5], p[6])?]),
                semitones: p[7],
            }
        }
        _ => return None,
    };
    Some((
        Message {
            token: voice(p[1], p[2])?,
            control,
        },
        initialized,
    ))
}

pub fn opcode(control: Control) -> u32 {
    match control {
        Control::Start { .. }
        | Control::StartInstrument { .. }
        | Control::StartOrgan { .. }
        | Control::StartPendingPiano { .. }
        | Control::StartCustom { .. } => 0,
        Control::Envelope(_) => 1,
        Control::Render(RenderCommand::ExponentialEnvelope { .. }) => 2,
        Control::Render(RenderCommand::Envelope { .. }) => 3,
        Control::Render(RenderCommand::Detune { .. }) => 4,
        Control::Render(RenderCommand::Volume { .. }) => 5,
        Control::Render(RenderCommand::StopMode { .. }) => 6,
        Control::Render(RenderCommand::CleanMode { .. }) => 7,
        Control::Render(RenderCommand::Disconnect) => 8,
        Control::AttachPiano { .. } => 9,
    }
}
