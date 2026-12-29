//! Fixed numeric packets: transport encoding only. Music and DSP policy live in
//! the existing shared controllers. Invalid packets cannot partially enqueue.
use crate::*;
use note_audio_render::{Ack, ClickAck, MixerControl, OrganControl};
use note_dsp::{
    click::ClickParams,
    click_route::{self, Operation},
    instrument::Instrument,
    live_timing::VoiceToken,
    organ_cabinet::{Chorus, Speed},
    strip::{Field, Parameters},
};
pub const OK: u32 = 0;
pub const INVALID: u32 = 1;
pub const FULL: u32 = 2;
/// Mixer strips on the wire: every engine track (`note_audio_render::TRACKS`,
/// strips `0..TRACKS`), then the master at [`MASTER_STRIP`]. The website uses
/// tracks 0 and 1 and the master; its other track strips keep their values.
pub const STRIPS: usize = note_audio_render::TRACKS as usize + 1;
/// The master strip's index (`TRACKS`). Voice destination `TRACKS` is the
/// backing bus, which plays straight into the master.
pub const MASTER_STRIP: usize = note_audio_render::TRACKS as usize;
/// Fields per strip in a `Strips` packet (12): gain, pan, low, mid, high.
pub const STRIP_FIELDS: usize = 5;
/// The `Strips` packet's first strip field; strip `i` is
/// `STRIPS_FIRST + i * STRIP_FIELDS ..+ STRIP_FIELDS`.
pub const STRIPS_FIRST: usize = 3;
/// The `Strips` packet's `initial` flag, after every strip.
pub const STRIPS_INITIAL: usize = STRIPS_FIRST + STRIP_FIELDS * STRIPS;
// A capacity change that no longer fits the fixed command width fails here.
const _: () = assert!(STRIPS_INITIAL < COMMAND_FIELDS);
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
        slot: uint(slot, 64)? as u32,
        generation: uint(generation, u32::MAX as u64)? as u32,
    };
    (token.slot != 0 && token.generation != 0).then_some(token)
}
fn sample(slot: f64, generation: f64) -> Option<SampleToken> {
    let token = SampleToken {
        slot: uint(slot, 256)? as u16,
        generation: uint(generation, u32::MAX as u64)? as u32,
    };
    (token.slot != 0 && token.generation != 0).then_some(token)
}
fn field(value: f64) -> Option<Field> {
    Some(match value {
        0.0 => Field::Gain,
        1.0 => Field::Pan,
        2.0 => Field::Low,
        3.0 => Field::Mid,
        4.0 => Field::High,
        _ => return None,
    })
}
fn instrument(value: f64) -> Option<Instrument> {
    Instrument::from_code(uint(value, 8)? as u32)
}
fn parameters(values: &[f64]) -> Parameters {
    Parameters {
        gain: values[0],
        pan: values[1],
        eq: [values[2], values[3], values[4]],
        cut: 0.0,
    }
}
impl BrowserAudio {
    pub fn submit(&mut self) -> u32 {
        let packet = self.command;
        if !packet.iter().all(|v| v.is_finite()) {
            return INVALID;
        }
        self.submit_checked(packet).unwrap_or(INVALID)
    }
    fn submit_checked(&mut self, p: [f64; COMMAND_FIELDS]) -> Option<u32> {
        let op = uint(p[0], 19)? as u32;
        if op <= 9 {
            let (message, initialized) = note_audio_render::voice_wire::decode(p.first_chunk()?)?;
            return Some(
                if let Some(at) = initialized {
                    self.port.commands.push_initialized(message, at)
                } else {
                    self.port.commands.push(message)
                }
                .map_or(FULL, |_| OK),
            );
        }
        match op {
            10 => Some(
                self.port
                    .commands
                    .mixer(MixerControl::Sound {
                        volume: p[3],
                        reverb: p[4],
                    })
                    .map_or(FULL, |_| OK),
            ),
            11 => Some(
                self.port
                    .commands
                    .mixer(MixerControl::Strip {
                        strip: uint(p[3], MASTER_STRIP as u64)? as usize,
                        field: field(p[4])?,
                        value: p[5],
                    })
                    .map_or(FULL, |_| OK),
            ),
            12 => {
                let control = MixerControl::Strips {
                    values: std::array::from_fn(|strip| {
                        parameters(&p[STRIPS_FIRST + strip * STRIP_FIELDS..][..STRIP_FIELDS])
                    }),
                    initial: boolean(p[STRIPS_INITIAL])?,
                };
                Some(self.port.commands.mixer(control).map_or(FULL, |_| OK))
            }
            13 => Some(
                self.port
                    .commands
                    .mixer(MixerControl::Warm(instrument(p[3])?))
                    .map_or(FULL, |_| OK),
            ),
            14 => {
                let control = OrganControl {
                    speed: if p[3] == 0.0 {
                        None
                    } else {
                        Some(Speed::from_code(uint(p[3] - 1.0, 2)? as u32)?)
                    },
                    chorus: if p[4] == 0.0 {
                        None
                    } else {
                        Some(Chorus::from_code(uint(p[4] - 1.0, 2)? as u32)?)
                    },
                    requested_at: p[5],
                };
                Some(self.port.commands.organ(control).map_or(FULL, |_| OK))
            }
            15 => {
                let value = boolean(p[3])?;
                self.port
                    .shared
                    .monitor_enabled
                    .store(value, Ordering::Release);
                Some(OK)
            }
            16 => {
                let value = boolean(p[3])?;
                self.port
                    .shared
                    .meters_requested
                    .store(value, Ordering::Release);
                Some(OK)
            }
            17 => Some(
                self.port
                    .commands
                    .evict_piano_sample(sample(p[1], p[2])?)
                    .map_or(FULL, |_| OK),
            ),
            18 => Some(
                self.port
                    .commands
                    .retire_piano_sample(sample(p[1], p[2])?)
                    .map_or(FULL, |_| OK),
            ),
            19 => {
                let operation = match p[5] {
                    0.0 => Operation::Start(ClickParams {
                        at: p[6],
                        accent: boolean(p[7])?,
                    }),
                    1.0 => Operation::StartAtFirstPull(ClickParams {
                        at: p[6],
                        accent: boolean(p[7])?,
                    }),
                    2.0 => Operation::Cancel,
                    _ => return None,
                };
                let command = click_route::Command {
                    sequence: frame(p[3])?,
                    token: voice(p[1], p[2])?,
                    call_frame: frame(p[4])?,
                    operation,
                };
                Some(self.port.click.commands.push(command).map_or(FULL, |_| OK))
            }
            _ => None,
        }
    }
    /// Ordinary MessagePort poll. A single fixed record is reused; the caller
    /// copies it before requesting another. No callback invokes this method.
    pub fn next_event(&mut self) -> bool {
        self.event.fill(0.0);
        if let Ok(ack) = self.port.acknowledgments.pop() {
            match ack {
                Ack::Command {
                    message,
                    frame,
                    status,
                } => {
                    self.event[..6].copy_from_slice(&[
                        1.0,
                        message.token.slot as f64,
                        message.token.generation as f64,
                        frame as f64,
                        status as u32 as f64,
                        note_audio_render::voice_wire::opcode(message.control) as f64,
                    ]);
                }
                // The browser host never publishes custom plans (custom
                // instruments are desktop-only), so no plan is acknowledged.
                Ack::Plan { .. } => {}
                Ack::Retired(token) => {
                    self.event[..3].copy_from_slice(&[
                        2.0,
                        token.slot as f64,
                        token.generation as f64,
                    ]);
                }
                Ack::SourceEnded { token, frame } => {
                    self.event[..4].copy_from_slice(&[
                        3.0,
                        token.slot as f64,
                        token.generation as f64,
                        frame as f64,
                    ]);
                }
                Ack::Mixer { frame, status, .. } => {
                    self.event[..5].copy_from_slice(&[
                        4.0,
                        0.0,
                        0.0,
                        frame as f64,
                        status as u32 as f64,
                    ]);
                }
                Ack::PianoSample {
                    token,
                    operation,
                    frame,
                    status,
                } => {
                    self.event[..6].copy_from_slice(&[
                        5.0,
                        token.slot as f64,
                        token.generation as f64,
                        frame as f64,
                        status as u32 as f64,
                        operation as u32 as f64,
                    ]);
                }
                Ack::Organ { frame, status, .. } => {
                    self.event[..5].copy_from_slice(&[
                        6.0,
                        0.0,
                        0.0,
                        frame as f64,
                        status as u32 as f64,
                    ]);
                }
            }
            return true;
        }
        let Ok(ack) = self.port.click.reports.pop() else {
            return false;
        };
        self.event[0] = 7.0;
        let (kind, token, frame, sequence, status) = match ack {
            ClickAck::Report(click_route::Report::Started { frame }) => (0, None, frame, 0, 0),
            ClickAck::Report(click_route::Report::Applied { command, frame }) => {
                (1, Some(command.token), frame, command.sequence, 0)
            }
            ClickAck::Report(click_route::Report::Rejected {
                command,
                frame,
                error,
            }) => (
                2,
                Some(command.token),
                frame,
                command.sequence,
                match error {
                    click_route::Rejection::StaleToken => 1,
                    click_route::Rejection::Dsp(_) => 2,
                },
            ),
            ClickAck::Report(click_route::Report::Retired {
                token,
                frame,
                reason,
            }) => (3, Some(token), frame, 0, reason as u32),
            ClickAck::Report(click_route::Report::Resumed {
                epoch,
                expected_frame,
                applied_frame,
            }) => (4, None, applied_frame, epoch, {
                self.event[7] = expected_frame as f64;
                0
            }),
            ClickAck::Refused { command, error } => (
                5,
                Some(command.token),
                command.call_frame,
                command.sequence,
                error as u32,
            ),
        };
        if let Some(t) = token {
            self.event[1] = t.slot as f64;
            self.event[2] = t.generation as f64;
        }
        self.event[3] = frame as f64;
        self.event[4] = status as f64;
        self.event[5] = kind as f64;
        self.event[6] = sequence as f64;
        true
    }
}
