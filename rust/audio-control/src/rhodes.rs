use super::*;
use note_core::rhodes_control as core;
use note_dsp::RenderCommand;
#[derive(Clone, Copy)]
enum Waiting {
    Done,
    Clock,
    Gain,
    Timer,
}
pub(super) struct Operation {
    inner: core::Operation,
    argument: Option<f64>,
    anchor: Option<(f64, f64)>,
    bend_source: Option<u32>,
    waiting: Option<Waiting>,
}
impl Operation {
    pub fn new(command: Command) -> Option<Self> {
        let (kind, argument) = match command {
            Command::Initialize => return None,
            Command::Release { at } => (core::Command::Release, at),
            Command::Stop => (core::Command::Stop, None),
            Command::PitchBend(value) => (core::Command::Bend, Some(value)),
            Command::Volume(value) => (core::Command::Volume, Some(value)),
            Command::Clean => (core::Command::Clean, None),
        };
        Some(Self {
            inner: core::Operation::new(kind),
            argument,
            anchor: None,
            bend_source: None,
            waiting: None,
        })
    }
    fn emit(&mut self, waiting: Waiting, effect: Effect) -> Advance {
        self.waiting = Some(waiting);
        Advance::Effect(effect)
    }
}
pub(super) fn abort(control: &mut core::Control, op: &mut Operation) {
    op.waiting = None;
    control.abort(&mut op.inner);
}
pub(super) fn advance(
    control: &mut core::Control,
    operation: &mut Operation,
    reply: Reply,
    token: VoiceToken,
    release: f64,
    ring: Option<f64>,
) -> Advance {
    let mut reply = match (operation.waiting, reply) {
        (_, Reply::Error) => core::Reply::Error,
        (None | Some(Waiting::Done), Reply::Done) | (Some(Waiting::Timer), Reply::Timer(_)) => {
            core::Reply::Done
        }
        (Some(Waiting::Clock), Reply::Number(v)) => core::Reply::Number(v),
        (Some(Waiting::Gain), Reply::RhodesGain(v)) => {
            core::Reply::Number(f64::from(v.unwrap_or(1.0)))
        }
        _ => return Advance::InvalidReply,
    };
    operation.waiting = None;
    loop {
        let effect = match control.advance(&mut operation.inner, reply) {
            core::Advance::Complete => return Advance::Complete,
            core::Advance::Failed => return Advance::Failed,
            core::Advance::InvalidReply => return Advance::InvalidReply,
            core::Advance::Effect(effect) => effect,
        };
        reply = core::Reply::Done;
        let render = match effect {
            core::Effect::Clock => return operation.emit(Waiting::Clock, Effect::ReadClock),
            core::Effect::CompareAt(now) => {
                reply = core::Reply::Bool(operation.argument.is_some_and(|at| at > now));
                continue;
            }
            core::Effect::ReadAt | core::Effect::BendValue => {
                let Some(v) = operation.argument else {
                    return Advance::Failed;
                };
                reply = core::Reply::Number(v);
                continue;
            }
            core::Effect::ReleaseSetting => {
                reply = core::Reply::Seconds(release);
                continue;
            }
            core::Effect::CancelEnvelope(_)
            | core::Effect::ResolveEnvelopeSet
            | core::Effect::ResolveVolume => continue,
            core::Effect::ReadEnvelope => {
                return operation.emit(Waiting::Gain, Effect::ReadRhodesGain(token))
            }
            core::Effect::SetEnvelope { value, at } => {
                operation.anchor = Some((at, value));
                continue;
            }
            core::Effect::ExponentialEnvelope { value, at: end } => {
                let Some((at, held)) = operation.anchor.take() else {
                    return Advance::Failed;
                };
                if value != 0.0001 {
                    return Advance::Failed;
                }
                Control::Render(RenderCommand::ExponentialEnvelope {
                    at,
                    held,
                    duration: end - at,
                })
            }
            core::Effect::NodeCount => {
                reply = core::Reply::Count(6);
                continue;
            }
            core::Effect::NodeAt(i) => {
                reply = core::Reply::Resource(if i < 6 { i + 1 } else { 0 });
                continue;
            }
            core::Effect::CanBend(i) => {
                reply = core::Reply::Bool((1..=4).contains(&i));
                continue;
            }
            core::Effect::ResolveBend(i) => {
                operation.bend_source = Some(i);
                continue;
            }
            core::Effect::Bend { cents, at, tau } => {
                let Some(source) = operation.bend_source else {
                    return Advance::Failed;
                };
                Control::Render(RenderCommand::Detune {
                    mode: (source - 1) as usize,
                    cents,
                    requested_at: at,
                    tau,
                })
            }
            core::Effect::Volume { at, tau } => {
                let Some(value) = operation.argument else {
                    return Advance::Failed;
                };
                Control::Render(RenderCommand::Volume {
                    value,
                    requested_at: at,
                    tau,
                })
            }
            core::Effect::StopNode { source, at } => {
                if source > 5 {
                    reply = core::Reply::Error;
                    continue;
                }
                Control::Render(RenderCommand::StopMode {
                    mode: (source - 1) as usize,
                    at,
                })
            }
            core::Effect::DisconnectNode(source) => {
                if source > 5 {
                    continue;
                }
                Control::Render(RenderCommand::CleanMode {
                    mode: (source - 1) as usize,
                })
            }
            core::Effect::Detach => Control::Render(RenderCommand::Disconnect),
            core::Effect::Notify => return operation.emit(Waiting::Done, Effect::NotifyEnded),
            core::Effect::Timer(delay_ms) => {
                // A released tine ringing on under its raised felt is cleaned
                // when it reports its own end; the timer only backs that up,
                // after the longest it can ring (counted from its onset, which
                // is never after its key up). A stop's timer is never
                // lengthened.
                let delay_ms = match ring {
                    Some(ring) if operation.inner.command() == core::Command::Release => {
                        delay_ms + ring * 1000.0
                    }
                    _ => delay_ms,
                };
                return operation.emit(
                    Waiting::Timer,
                    Effect::StartTimer {
                        delay_ms,
                        audio_deadline: None,
                        serial: None,
                    },
                );
            }
        };
        return operation.emit(
            Waiting::Done,
            Effect::Message(Message {
                token,
                control: render,
            }),
        );
    }
}
