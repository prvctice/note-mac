//! Ordinary-thread borrowed views around the typed controller. Calls finish
//! before host effects run; neither this owner nor its operations enter pull.
use super::*;
use note_audio_render::voice_wire;
use std::sync::atomic::{AtomicU32, Ordering};
static LIVE: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
#[cfg(test)]
pub(super) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub struct Configuration([f64; voice_wire::COMMAND_FIELDS]);
pub struct Owner {
    voice: Voice,
    construction: [f64; voice_wire::COMMAND_FIELDS],
    command: [f64; voice_wire::COMMAND_FIELDS],
    effect: [f64; 12],
    state: [f64; 10],
}
#[no_mangle]
pub extern "C" fn note_audio_control_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_audio_control_live(kind: u32) -> u32 {
    LIVE.get(kind as usize)
        .map_or(0, |v| v.load(Ordering::Acquire))
}
#[no_mangle]
pub extern "C" fn note_audio_control_fields(kind: u32) -> u32 {
    match kind {
        0 | 2 => voice_wire::COMMAND_FIELDS as u32,
        1 => 12,
        3 => 10,
        _ => 0,
    }
}
#[no_mangle]
pub extern "C" fn note_audio_control_config_new() -> *mut Configuration {
    LIVE[0].fetch_add(1, Ordering::Release);
    Box::into_raw(Box::new(Configuration([0.0; voice_wire::COMMAND_FIELDS])))
}
/// # Safety
/// Exclusive live configuration. View ends at config_free or new, which consumes it.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_config_data(p: *mut Configuration) -> *mut f64 {
    (*p).0.as_mut_ptr()
}
/// # Safety
/// Exclusive configuration, freed once. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_config_free(p: *mut Configuration) {
    if !p.is_null() {
        drop(Box::from_raw(p));
        LIVE[0].fetch_sub(1, Ordering::Release);
    }
}
/// # Safety
/// Consumes configuration on success or failure. Contains a canonical opcode-0
/// voice construction, including its original parameter clock. No retained views.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_new(p: *mut Configuration, rate: u32) -> *mut Owner {
    let Some(packet) = take_config(p) else {
        return std::ptr::null_mut();
    };
    let Some((voice, construction)) = prepare_packet(packet, rate) else {
        return std::ptr::null_mut();
    };
    LIVE[1].fetch_add(1, Ordering::Release);
    Box::into_raw(Box::new(Owner {
        voice,
        construction,
        command: [0.0; voice_wire::COMMAND_FIELDS],
        effect: [0.0; 12],
        state: [0.0; 10],
    }))
}
pub(super) unsafe fn take_config(
    p: *mut Configuration,
) -> Option<[f64; voice_wire::COMMAND_FIELDS]> {
    if p.is_null() {
        return None;
    }
    let configuration = Box::from_raw(p);
    LIVE[0].fetch_sub(1, Ordering::Release);
    Some(configuration.0)
}
pub(super) struct Specification {
    pub token: VoiceToken,
    pub instrument: Instrument,
    pub params: VoiceParams,
    pub destination: usize,
    pub options: Options,
    pub created: f64,
}
impl Specification {
    pub fn decode(packet: [f64; voice_wire::COMMAND_FIELDS]) -> Option<Self> {
        let Some((message, Some(created))) = voice_wire::decode(&packet) else {
            return None;
        };
        let (instrument, params, destination, options) = match message.control {
            Control::Start {
                params,
                destination,
            } => (Instrument::Glass, params, destination, Options::default()),
            Control::StartOrgan {
                params,
                destination,
                options,
            } => (Instrument::Organ, params, destination, options),
            Control::StartPendingPiano {
                instrument,
                params,
                destination,
            }
            | Control::StartInstrument {
                instrument,
                params,
                destination,
            } => (instrument, params, destination, Options::default()),
            _ => return None,
        };
        Some(Self {
            token: message.token,
            instrument,
            params,
            destination,
            options,
            created,
        })
    }
    pub fn prepare(self, rate: u32) -> Option<(Voice, [f64; voice_wire::COMMAND_FIELDS])> {
        let (voice, message) = Voice::prepare(
            rate,
            self.token,
            self.instrument,
            self.params,
            self.destination,
            self.options,
        )
        .ok()?;
        Some((voice, voice_wire::encode(message, self.created)?))
    }
}
pub(super) fn prepare_packet(
    packet: [f64; voice_wire::COMMAND_FIELDS],
    rate: u32,
) -> Option<(Voice, [f64; voice_wire::COMMAND_FIELDS])> {
    Specification::decode(packet)?.prepare(rate)
}
/// # Safety
/// Live owner. New operation is separately owned and must be freed once. A host
/// may run nested operations but must preserve each operation's matching replies.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_begin(
    h: *const Owner,
    kind: u32,
    value: f64,
    has_at: u32,
) -> *mut Operation {
    let Some(command) = command(kind, value, has_at) else {
        return std::ptr::null_mut();
    };
    LIVE[2].fetch_add(1, Ordering::Release);
    Box::into_raw(Box::new((*h).voice.begin(command)))
}
pub(super) fn command(kind: u32, value: f64, has_at: u32) -> Option<Command> {
    if !value.is_finite() || has_at > 1 {
        return None;
    }
    let command = match kind {
        0 => Command::Initialize,
        1 => Command::Release {
            at: (has_at == 1).then_some(value),
        },
        2 => Command::Stop,
        3 => Command::PitchBend(value),
        4 => Command::Volume(value),
        5 => Command::Clean,
        _ => return None,
    };
    Some(command)
}
pub(super) fn reply(kind: u32, value: f64) -> Option<Reply> {
    Some(match kind {
        0 => Reply::Done,
        1 if value.is_finite() && value >= 0.0 => Reply::Number(value),
        2 if value >= 1.0 && value <= u32::MAX as f64 && value.fract() == 0.0 => {
            Reply::Timer(TimerId(value as u32))
        }
        3 if value.is_finite() && (value as f32).is_finite() => {
            Reply::RhodesGain(Some(value as f32))
        }
        4 => Reply::RhodesGain(None),
        5 => Reply::Error,
        _ => return None,
    })
}
/// # Safety
/// Exclusive live owner and operation; no borrow survives this call. Execute the
/// returned effect outside Rust. 1 effect, 2 complete, 3 failed, 4 invalid reply,
/// 5 stale owner/generation. Invalid replies leave the request retryable.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_advance(
    h: *mut Owner,
    op: *mut Operation,
    kind: u32,
    value: f64,
) -> u32 {
    let Some(reply) = reply(kind, value) else {
        return 4;
    };
    let owner = &mut *h;
    owner.effect.fill(0.0);
    let effect = match owner.voice.advance(&mut *op, reply) {
        Advance::Complete => return 2,
        Advance::Failed => return 3,
        Advance::InvalidReply => return 4,
        Advance::StaleOperation => return 5,
        Advance::Effect(effect) => effect,
    };
    if encode_effect(effect, &mut owner.effect, &mut owner.command) {
        1
    } else {
        3
    }
}
pub(super) fn encode_effect(
    effect: Effect,
    e: &mut [f64; 12],
    packet: &mut [f64; voice_wire::COMMAND_FIELDS],
) -> bool {
    e.fill(0.0);
    match effect {
        Effect::CancelPendingSamples => e[0] = 1.0,
        Effect::ReadClock => e[0] = 2.0,
        Effect::ReadRhodesGain(token) => {
            e[0] = 3.0;
            e[1] = token.slot as f64;
            e[2] = token.generation as f64;
        }
        Effect::Message(message) => {
            let Some(command) = voice_wire::encode(message, 0.0) else {
                return false;
            };
            *packet = command;
            e[0] = 4.0;
        }
        Effect::ClearTimer(timer) => {
            e[0] = 5.0;
            e[1] = timer.map_or(0.0, |v| v.0 as f64);
        }
        Effect::StartTimer {
            delay_ms,
            audio_deadline,
            serial,
        } => {
            e[0] = 6.0;
            e[1] = delay_ms;
            e[2] = f64::from(audio_deadline.is_some());
            e[3] = audio_deadline.unwrap_or(0.0);
            e[4] = f64::from(serial.is_some());
            e[5] = serial.unwrap_or(0) as f64;
        }
        Effect::Detach(token) => {
            e[0] = 7.0;
            e[1] = token.slot as f64;
            e[2] = token.generation as f64;
        }
        Effect::NotifyEnded => e[0] = 8.0,
        Effect::ReleaseOrganKey { token, at } => {
            e[0] = 9.0;
            e[1] = token.slot as f64;
            e[2] = token.generation as f64;
            e[3] = at;
        }
        Effect::StopOrganKey { token, at } => {
            e[0] = 10.0;
            e[1] = token.slot as f64;
            e[2] = token.generation as f64;
            e[3] = at;
        }
    }
    true
}
/// # Safety
/// Live owner. Views are read-only and overwritten by advance/state refresh.
/// Refresh JS views after memory growth; no view remains valid after free.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_output(h: *mut Owner, kind: u32) -> *const f64 {
    let owner = &mut *h;
    match kind {
        0 => owner.construction.as_ptr(),
        1 => owner.effect.as_ptr(),
        2 => owner.command.as_ptr(),
        3 => {
            owner.state = state(&owner.voice);
            owner.state.as_ptr()
        }
        _ => std::ptr::null(),
    }
}
pub(super) fn state(voice: &Voice) -> [f64; 10] {
    let s = voice.state();
    let token = voice.token();
    let destination = voice.organ_destination();
    [
        f64::from(s.ended),
        f64::from(s.released),
        f64::from(s.pitch_bend.is_some()),
        s.pitch_bend.unwrap_or(0.0),
        voice.mode_mask() as f64,
        voice.prepared_mask() as f64,
        token.slot as f64,
        token.generation as f64,
        f64::from(destination.is_some()),
        destination.unwrap_or(0) as f64,
    ]
}
/// # Safety
/// Exclusive live sampled-voice owner, after the full attachment command was
/// accepted by its ordered transport. Released voices refuse late adoption.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_samples_ready(h: *mut Owner) -> u32 {
    let owner = &mut *h;
    let mask = owner.voice.prepared_mask();
    u32::from(owner.voice.attach_prepared_sources(mask).is_err())
}
/// # Safety
/// Exclusive live operation, freed exactly once. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_operation_free(p: *mut Operation) {
    if !p.is_null() {
        drop(Box::from_raw(p));
        LIVE[2].fetch_sub(1, Ordering::Release);
    }
}
/// # Safety
/// Exclusive live owner, freed exactly once after operations and host effects
/// settle. This does not retire renderer leases or cancel host timers for you.
#[no_mangle]
pub unsafe extern "C" fn note_audio_control_free(p: *mut Owner) {
    if !p.is_null() {
        drop(Box::from_raw(p));
        LIVE[1].fetch_sub(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe fn owner(generation: u32) -> *mut Owner {
        let config = note_audio_control_config_new();
        let values = &mut (*config).0;
        values[1] = 1.0;
        values[2] = generation as f64;
        values[5] = 60.0;
        values[6] = 0.7;
        values[7] = 0.012;
        values[8] = 0.7;
        values[9] = 1.0;
        values[10] = 1.0;
        values[11] = 0.016;
        note_audio_control_new(config, 48000)
    }
    #[test]
    fn consumed_failure_handles_and_retryable_replies_preserve_owner_generations() {
        let _lock = TEST_LOCK.lock().unwrap();
        unsafe {
            assert!(owner(0).is_null());
            assert_eq!(note_audio_control_live(0), 0);
            let old = owner(1);
            let fresh = owner(1); // A restarted graph can reuse the numeric lease.
            assert!(!old.is_null() && !fresh.is_null());
            let operation = note_audio_control_begin(old, 4, 0.37, 0);
            assert!(!operation.is_null());
            assert_eq!(note_audio_control_advance(old, operation, 0, 0.0), 1);
            assert_eq!((*old).effect[0], 2.0);
            let before = (*old).voice.state();
            assert_eq!(note_audio_control_advance(old, operation, 2, 1.0), 4);
            assert_eq!((*old).voice.state(), before);
            let fresh_before = (*fresh).voice.state();
            assert_eq!(note_audio_control_advance(fresh, operation, 0, 0.0), 5);
            assert_eq!((*fresh).voice.state(), fresh_before);
            assert_eq!(note_audio_control_advance(old, operation, 1, 0.2), 1);
            assert_eq!((*old).command[0], 5.0);
            assert_eq!((*old).command[3], 0.37);
            assert_eq!(note_audio_control_advance(old, operation, 0, 0.0), 2);
            note_audio_control_operation_free(operation);
            note_audio_control_free(old);
            note_audio_control_free(fresh);
            for kind in 0..3 {
                assert_eq!(note_audio_control_live(kind), 0);
            }
        }
    }
}
