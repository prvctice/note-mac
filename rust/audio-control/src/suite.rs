use super::*;
use note_dsp::{voice_control as core, RenderCommand};
#[derive(Clone, Copy)]
enum Waiting {
    Done,
    Clock,
    Timer,
}
pub(super) struct Operation {
    inner: core::Operation,
    waiting: Option<Waiting>,
}
impl Operation {
    pub fn new(command: Command) -> Self {
        Self {
            inner: core::Operation::new(command),
            waiting: None,
        }
    }
    fn emit(&mut self, waiting: Waiting, effect: Effect) -> Advance {
        self.waiting = Some(waiting);
        Advance::Effect(effect)
    }
}
pub(super) fn abort(control: &mut core::VoiceControl, op: &mut Operation) {
    op.waiting = None;
    control.abort(&mut op.inner);
}
pub(super) fn advance(
    control: &mut core::VoiceControl,
    operation: &mut Operation,
    reply: Reply,
    token: VoiceToken,
    mask: u32,
    detunes: [f64; MAX_SOURCES],
) -> Advance {
    let mut reply = match (operation.waiting, reply) {
        (_, Reply::Error) => core::Reply::Error,
        (None | Some(Waiting::Done), Reply::Done) => core::Reply::Done,
        (Some(Waiting::Clock), Reply::Number(value)) => core::Reply::Number(value),
        (Some(Waiting::Timer), Reply::Timer(id)) => core::Reply::Timer(id),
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
            core::Effect::ReadClock => return operation.emit(Waiting::Clock, Effect::ReadClock),
            core::Effect::ReadDetune(source) => {
                reply = core::Reply::Number(detunes[(source.0 - 1) as usize]);
                continue;
            }
            core::Effect::TargetDetune {
                source,
                cents,
                at,
                tau,
                ..
            } => Control::Render(RenderCommand::Detune {
                mode: (source.0 - 1) as usize,
                cents,
                requested_at: at,
                tau,
            }),
            core::Effect::InitializeEnvelope { .. } => continue, // Construction initializes the renderer once.
            core::Effect::ApplyEnvelope(ending) => Control::Envelope(ending),
            core::Effect::VolumeTarget => {
                reply = core::Reply::Resource(Some(core::ResourceId(1)));
                continue;
            }
            core::Effect::TargetVolume { value, at, tau, .. } => {
                Control::Render(RenderCommand::Volume {
                    value,
                    requested_at: at,
                    tau,
                })
            }
            core::Effect::SourceCount => {
                reply = core::Reply::Count(mask.count_ones() as usize);
                continue;
            }
            core::Effect::SourceAt { index, .. } => {
                let source = (0..MAX_SOURCES as u32)
                    .filter(|i| mask & (1 << i) != 0)
                    .nth(index);
                reply = core::Reply::Source(source.map(|i| core::Source {
                    id: core::ResourceId(i + 1),
                    has_detune: true,
                }));
                continue;
            }
            core::Effect::StopSource { source, at } => Control::Render(RenderCommand::StopMode {
                mode: (source.0 - 1) as usize,
                at,
            }),
            core::Effect::CleanSource(source) => Control::Render(RenderCommand::CleanMode {
                mode: (source.0 - 1) as usize,
            }),
            core::Effect::ClearTimer(timer) => {
                return operation.emit(Waiting::Done, Effect::ClearTimer(timer))
            }
            core::Effect::StartTimer {
                delay_ms,
                audio_deadline,
                serial,
            } => {
                return operation.emit(
                    Waiting::Timer,
                    Effect::StartTimer {
                        delay_ms,
                        audio_deadline: Some(audio_deadline),
                        serial: Some(serial),
                    },
                )
            }
            core::Effect::NodeCount => {
                reply = core::Reply::Count(1);
                continue;
            }
            core::Effect::NodeAt(index) => {
                reply = core::Reply::Resource((index == 0).then_some(core::ResourceId(1)));
                continue;
            }
            core::Effect::DisconnectNode(_) => Control::Render(RenderCommand::Disconnect),
            core::Effect::Detach => return operation.emit(Waiting::Done, Effect::Detach(token)),
            core::Effect::NotifyEnded => return operation.emit(Waiting::Done, Effect::NotifyEnded),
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
