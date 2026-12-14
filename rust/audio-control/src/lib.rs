//! Ordinary-thread execution of the existing Suite and Rhodes controllers.
//! A host executes one effect and replies; no Rust borrow crosses a host call.
//! Logical completion never releases a renderer lease without its retirement ack.
pub mod boundary;
pub mod outbox;
pub mod piano_boundary;
pub mod piano_session;
mod rhodes;
pub mod session;
pub mod session_boundary;
mod suite;
pub mod timers;
use note_audio_render::{Control, Message, TRACKS, VOICES};
use note_core::rhodes_control;
use note_dsp::{
    instrument::{Instrument, MAX_SOURCES},
    live_timing::VoiceToken,
    organ::Options,
    voice_control::{self, TimerId},
    Error, VoiceParams,
};
use note_instrument::Family;
use std::sync::atomic::{AtomicU64, Ordering};
pub use voice_control::Command;
static NEXT_OWNER: AtomicU64 = AtomicU64::new(0);
fn next_owner() -> Option<u64> {
    let mut previous = NEXT_OWNER.load(Ordering::Relaxed);
    loop {
        let next = previous.checked_add(1)?;
        match NEXT_OWNER.compare_exchange_weak(previous, next, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => return Some(next),
            Err(actual) => previous = actual,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub ended: bool,
    pub released: bool,
    pub pitch_bend: Option<f64>,
}
// A renderer message carries a custom note's control values (160 bytes).
// Effects are short-lived Copy values on the control thread; boxing them
// would allocate per effect.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    CancelPendingSamples,
    ReadClock,
    ReleaseOrganKey {
        token: VoiceToken,
        at: f64,
    },
    StopOrganKey {
        token: VoiceToken,
        at: f64,
    },
    ReadRhodesGain(VoiceToken),
    Message(Message),
    ClearTimer(Option<TimerId>),
    StartTimer {
        delay_ms: f64,
        audio_deadline: Option<f64>,
        serial: Option<u32>,
    },
    Detach(VoiceToken),
    NotifyEnded,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Done,
    Number(f64),
    Timer(TimerId),
    RhodesGain(Option<f32>),
    Error,
}
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug)]
pub enum Advance {
    Effect(Effect),
    Complete,
    Failed,
    InvalidReply,
    StaleOperation,
}
enum Model {
    Suite(voice_control::VoiceControl),
    Rhodes {
        control: rhodes_control::Control,
        /// Heard release seconds: the compiled definition's release mapping
        /// of the note's release setting (`profile.release`).
        release: f64,
        /// Seconds after its onset the note may still sound once released
        /// with its felt raised (`TineProfile::ring_seconds`, the Pedal):
        /// the release's cleanup timer waits at least this long, so it only
        /// backs up the voice's own end (its `source_ended`). `None`: the
        /// release's fade ends it.
        ring: Option<f64>,
    },
}
enum Body {
    Suite(suite::Operation),
    Rhodes(rhodes::Operation),
    Empty,
}
#[derive(Clone, Copy)]
enum Stage {
    Begin,
    Organ,
    OrganClock,
    AfterOrgan,
    Body,
    Done,
}
pub struct Operation {
    owner: u64,
    token: VoiceToken,
    command: Command,
    stage: Stage,
    body: Body,
}
pub struct Voice {
    owner: u64,
    token: VoiceToken,
    /// The built-in id; `None` for a custom definition's note.
    instrument: Option<Instrument>,
    family: Family,
    organ_destination: Option<usize>,
    prepared_mask: u32,
    mode_mask: u32,
    detunes: [f64; MAX_SOURCES],
    model: Model,
}
impl Voice {
    /// Prepare the logical controller and its canonical renderer construction.
    /// The caller owns admission, queue ordering, leases and the original clock.
    pub fn prepare(
        rate: u32,
        token: VoiceToken,
        instrument: Instrument,
        params: VoiceParams,
        destination: usize,
        organ: Options,
    ) -> Result<(Self, Message), Error> {
        if token.slot == 0
            || token.slot as usize > VOICES
            || token.generation == 0
            || destination > TRACKS as usize
        {
            return Err(Error::InvalidParameter);
        }
        // A new graph may restart its lease generations. Logical operations
        // still belong to one exact controller owner, never a later graph.
        let owner = next_owner().ok_or(Error::Capacity)?;
        // The compiled built-in decides the envelope, the source identities
        // and the controller; the instrument is only its id.
        let builtins = note_audio_render::instruments().map_err(|_| Error::NotPrepared)?;
        let family = builtins.get(instrument).family();
        let (profile, has_detach) = builtins.envelope(instrument, rate as f64, params, organ)?;
        let control = match family {
            Family::Tonewheel => Control::StartOrgan {
                params,
                destination,
                options: organ,
            },
            Family::Sampled => Control::StartPendingPiano {
                params,
                destination,
                instrument,
            },
            _ if instrument == Instrument::Glass => Control::Start {
                params,
                destination,
            },
            _ => Control::StartInstrument {
                params,
                destination,
                instrument,
            },
        };
        Self::build(
            owner,
            token,
            Some(instrument),
            family,
            &profile,
            has_detach,
            params,
            destination,
            control,
            None,
        )
    }
    /// Prepare the logical controller of a custom definition's note
    /// (desktop): `compiled` playing with `controls`, the definition of plan
    /// `slot` at `generation` (the renderer refuses the note unless that is
    /// the slot's current plan). The construction carries `controls`, so
    /// the logical envelope and the renderer's voice read the same values.
    /// Tonewheel definitions play on custom buses without bus cabinets.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_custom(
        rate: u32,
        token: VoiceToken,
        compiled: &note_instrument::CompiledInstrument,
        controls: &note_instrument::ControlValues,
        slot: usize,
        generation: u64,
        params: VoiceParams,
        destination: usize,
    ) -> Result<(Self, Message), Error> {
        Self::prepare_pad(
            rate,
            token,
            compiled,
            controls,
            &note_instrument::PadAdjust::NONE,
            slot,
            generation,
            params,
            destination,
        )
    }
    /// [`Self::prepare_custom`] with a drum hit's offsets to its pad (the
    /// percussion family; other families ignore them).
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_pad(
        rate: u32,
        token: VoiceToken,
        compiled: &note_instrument::CompiledInstrument,
        controls: &note_instrument::ControlValues,
        adjust: &note_instrument::PadAdjust,
        slot: usize,
        generation: u64,
        params: VoiceParams,
        destination: usize,
    ) -> Result<(Self, Message), Error> {
        if token.slot == 0
            || token.slot as usize > VOICES
            || token.generation == 0
            || destination > TRACKS as usize
            || slot >= note_instrument::live::SLOTS
        {
            return Err(Error::InvalidParameter);
        }
        let family = compiled.family();
        // A tonewheel definition with the built-in Organ's bus cabinets
        // cannot play on a custom bus (its plan is refused); without them
        // it plays dry into its bus, whose chain holds its cabinet.
        if family == Family::Tonewheel && compiled.cabinet_profile().is_some() {
            return Err(Error::InvalidParameter);
        }
        let owner = next_owner().ok_or(Error::Capacity)?;
        let (profile, has_detach) =
            compiled.voice_envelope(rate as f64, &params, controls, false)?;
        // A tine whose felt the Pedal raises rings on past its release.
        let ring = if family == Family::Tine {
            compiled
                .tine_profile(rate as f64, &params, controls)?
                .ring_seconds()
        } else {
            None
        };
        let control = Control::StartCustom {
            slot,
            generation,
            params,
            controls: *controls,
            adjust: *adjust,
            pending: family == Family::Sampled,
            destination,
        };
        Self::build(
            owner,
            token,
            None,
            family,
            &profile,
            has_detach,
            params,
            destination,
            control,
            ring,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn build(
        owner: u64,
        token: VoiceToken,
        instrument: Option<Instrument>,
        family: Family,
        profile: &note_dsp::instrument::InstrumentProfile,
        has_detach: bool,
        params: VoiceParams,
        destination: usize,
        control: Control,
        ring: Option<f64>,
    ) -> Result<(Self, Message), Error> {
        let model = if family == Family::Tine {
            // The tine controller releases over the definition's heard
            // release, as every other family's controller does
            // (`profile.release`); for the bundled Rhodes that is exactly
            // the website controller's own mapping of `params.release`.
            Model::Rhodes {
                control: rhodes_control::Control::new(params.start_time),
                release: profile.release,
                ring,
            }
        } else {
            Model::Suite(voice_control::VoiceControl::new(voice_control::Config {
                start: params.start_time,
                attack: profile.attack,
                level: profile.level,
                release: profile.release,
                has_detach,
                has_on_ended: true,
            }))
        };
        Ok((
            Self {
                owner,
                token,
                instrument,
                family,
                // The built-in Organ's keys are in its host's ledger; a
                // custom tonewheel definition's are decided by the engine on
                // its own bus.
                organ_destination: (family == Family::Tonewheel && instrument.is_some())
                    .then_some(destination),
                prepared_mask: profile.mode_mask,
                mode_mask: if family == Family::Sampled {
                    0
                } else {
                    profile.mode_mask
                },
                detunes: std::array::from_fn(|i| profile.source_detune(i).unwrap_or(0.0)),
                model,
            },
            Message { token, control },
        ))
    }
    /// A voice that plays nothing: what a session's spare cells hold until
    /// a voice is committed into them (it is never run).
    pub(crate) fn unused() -> Self {
        Self {
            owner: 0,
            token: VoiceToken {
                slot: 0,
                generation: 0,
            },
            instrument: None,
            family: Family::Modal,
            organ_destination: None,
            prepared_mask: 0,
            mode_mask: 0,
            detunes: [0.0; MAX_SOURCES],
            model: Model::Suite(voice_control::VoiceControl::new(voice_control::Config {
                start: 0.0,
                attack: 0.0,
                level: 0.0,
                release: 0.0,
                has_detach: false,
                has_on_ended: false,
            })),
        }
    }
    pub fn token(&self) -> VoiceToken {
        self.token
    }
    /// The built-in id; `None` for a custom definition's note.
    pub fn instrument(&self) -> Option<Instrument> {
        self.instrument
    }
    pub fn organ_destination(&self) -> Option<usize> {
        self.organ_destination
    }
    pub fn mode_mask(&self) -> u32 {
        self.mode_mask
    }
    pub fn prepared_mask(&self) -> u32 {
        self.prepared_mask
    }
    pub fn state(&self) -> State {
        match &self.model {
            Model::Suite(c) => {
                let s = c.state();
                State {
                    ended: s.ended,
                    released: s.released,
                    pitch_bend: Some(s.pitch_bend),
                }
            }
            Model::Rhodes { control, .. } => {
                let s = control.state();
                State {
                    ended: s.ended,
                    released: s.released,
                    pitch_bend: None,
                }
            }
        }
    }
    /// Only after the host has accepted a complete sampled-voice attachment.
    pub fn attach_prepared_sources(&mut self, mask: u32) -> Result<(), Error> {
        if self.family != Family::Sampled || self.state().released || mask != self.prepared_mask {
            return Err(Error::InvalidParameter);
        }
        self.mode_mask = mask;
        Ok(())
    }
    pub fn begin(&self, command: Command) -> Operation {
        let body = match self.model {
            Model::Suite(_) => Body::Suite(suite::Operation::new(command)),
            Model::Rhodes { .. } => {
                rhodes::Operation::new(command).map_or(Body::Empty, Body::Rhodes)
            }
        };
        Operation {
            owner: self.owner,
            token: self.token,
            command,
            stage: Stage::Begin,
            body,
        }
    }
    /// The host could not carry out `operation`'s last effect and abandons
    /// it. Phases it started in flight (a release, a stop) go back, so the
    /// voice is never left marked released with no envelope applied.
    pub fn abort(&mut self, operation: &mut Operation) {
        if operation.owner != self.owner || operation.token != self.token {
            return;
        }
        operation.stage = Stage::Done;
        match (&mut self.model, &mut operation.body) {
            (Model::Suite(control), Body::Suite(op)) => suite::abort(control, op),
            (Model::Rhodes { control, .. }, Body::Rhodes(op)) => rhodes::abort(control, op),
            _ => {}
        }
    }
    pub fn advance(&mut self, operation: &mut Operation, reply: Reply) -> Advance {
        if operation.owner != self.owner || operation.token != self.token {
            return Advance::StaleOperation;
        }
        if !matches!(operation.stage, Stage::Body) && reply == Reply::Error {
            operation.stage = Stage::Done;
            return Advance::Failed;
        }
        loop {
            match operation.stage {
                Stage::Begin => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    operation.stage = Stage::Organ;
                    if matches!(
                        operation.command,
                        Command::Release { .. } | Command::Stop | Command::Clean
                    ) {
                        return Advance::Effect(Effect::CancelPendingSamples);
                    }
                }
                Stage::Organ => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    operation.stage = Stage::Body;
                    if self.organ_destination.is_some() {
                        match operation.command {
                            Command::Release { at: Some(at) } => {
                                operation.stage = Stage::AfterOrgan;
                                return Advance::Effect(Effect::ReleaseOrganKey {
                                    token: self.token,
                                    at: at.max(0.0),
                                });
                            }
                            Command::Release { at: None } | Command::Stop => {
                                operation.stage = Stage::OrganClock;
                                return Advance::Effect(Effect::ReadClock);
                            }
                            _ => {}
                        }
                    }
                }
                Stage::OrganClock => {
                    let Reply::Number(at) = reply else {
                        return Advance::InvalidReply;
                    };
                    operation.stage = Stage::AfterOrgan;
                    return Advance::Effect(match operation.command {
                        Command::Stop => Effect::StopOrganKey {
                            token: self.token,
                            at,
                        },
                        _ => Effect::ReleaseOrganKey {
                            token: self.token,
                            at: at.max(0.0),
                        },
                    });
                }
                Stage::AfterOrgan => {
                    if reply != Reply::Done {
                        return Advance::InvalidReply;
                    }
                    operation.stage = Stage::Body;
                }
                Stage::Body => {
                    return match (&mut self.model, &mut operation.body) {
                        (Model::Suite(control), Body::Suite(op)) => suite::advance(
                            control,
                            op,
                            reply,
                            self.token,
                            self.mode_mask,
                            self.detunes,
                        ),
                        (
                            Model::Rhodes {
                                control,
                                release,
                                ring,
                            },
                            Body::Rhodes(op),
                        ) => rhodes::advance(control, op, reply, self.token, *release, *ring),
                        (_, Body::Empty) => Advance::Complete,
                        _ => Advance::InvalidReply,
                    }
                }
                Stage::Done => return Advance::Complete,
            }
        }
    }
}
