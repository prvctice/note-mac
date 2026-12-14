//! Browser service boundary around the same session/timers used by the native
//! host. Views end at the next call; effects always execute outside a Rust borrow.
use crate::{boundary as codec, outbox, session, timers::Timers, Advance};
use note_audio_render::{voice_wire::COMMAND_FIELDS, VOICES};
use note_dsp::live_timing::VoiceToken;
use std::sync::atomic::{AtomicU32, Ordering};
type Packet = [f64; COMMAND_FIELDS];
static LIVE: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
pub struct Owner {
    pub(super) rate: u32,
    pub(super) session: session::Session<VOICES>,
    timers: Timers<u32>,
    pub(super) outbox: outbox::Outbox<Packet>,
    organ_keys: note_dsp::organ_keys::Keys<VOICES>,
    organ_state: [f64; 1],
    pub(super) piano: Option<crate::piano_session::Piano>,
    pub(super) piano_state: [f64; 16],
    pub(super) piano_reply: [f64; 8],
    pub(super) piano_file: Vec<u8>,
    effect: [f64; 12],
    command: Packet,
    voice: [f64; 10],
    state: [f64; 15],
    pub(super) error: u32,
}
pub struct Batch {
    ticket: outbox::Ticket,
    rows: Vec<f64>,
}
#[no_mangle]
pub extern "C" fn note_audio_session_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_audio_session_live(kind: u32) -> u32 {
    LIVE.get(kind as usize)
        .map_or(0, |v| v.load(Ordering::Acquire))
}
#[no_mangle]
pub extern "C" fn note_audio_session_fields(kind: u32) -> u32 {
    match kind {
        0 => 12,
        1 => COMMAND_FIELDS as u32,
        2 => 10,
        3 => 15,
        4 => 1,
        5 => 16,
        6 => 8,
        _ => 0,
    }
}
#[no_mangle]
pub extern "C" fn note_audio_session_new(rate: u32, capacity: u32) -> *mut Owner {
    if !(8000..=384000).contains(&rate) || !(1..=16384).contains(&capacity) {
        return std::ptr::null_mut();
    }
    let (Ok(session), Ok(outbox)) = (
        session::Session::new(),
        outbox::Outbox::new(capacity as usize),
    ) else {
        return std::ptr::null_mut();
    };
    LIVE[0].fetch_add(1, Ordering::Release);
    Box::into_raw(Box::new(Owner {
        rate,
        session,
        outbox,
        organ_keys: Default::default(),
        organ_state: [0.0],
        piano: None,
        piano_state: [0.0; 16],
        piano_reply: [0.0; 8],
        piano_file: Vec::new(),
        timers: Timers::default(),
        effect: [0.0; 12],
        command: [0.0; COMMAND_FIELDS],
        voice: [0.0; 10],
        state: [0.0; 15],
        error: 0,
    }))
}
/// # Safety
/// Exclusive live session; consumes configuration on success or refusal. The
/// session assigns the token. Queue ownership precedes renderer publication.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_prepare(
    h: *mut Owner,
    config: *mut codec::Configuration,
) -> u32 {
    let packet = codec::take_config(config);
    let owner = &mut *h;
    owner.error = 0;
    let Some(mut packet) = packet else {
        owner.error = 1;
        return 0;
    };
    if owner.outbox.available() == 0 {
        owner.error = 2;
        return 0;
    }
    let reservation = match owner.session.reserve() {
        Ok(r) => r,
        Err(_) => {
            owner.error = 3;
            return 0;
        }
    };
    packet[1] = reservation.token().slot as f64;
    packet[2] = reservation.token().generation as f64;
    let Some(mut specification) = codec::Specification::decode(packet) else {
        owner.session.abort_unsubmitted(reservation);
        owner.error = 1;
        return 0;
    };
    let Ok(builtins) = note_audio_render::instruments() else {
        owner.session.abort_unsubmitted(reservation);
        owner.error = 3;
        return 0;
    };
    let family = builtins.get(specification.instrument).family();
    // First-key percussion is decided from the destination key ledger.
    if family == note_instrument::Family::Tonewheel {
        match owner.organ_keys.insert(
            reservation.token(),
            specification.destination as u32,
            specification.params.start_time,
            specification.created,
        ) {
            Ok(percussion) => specification.options.percussion = percussion,
            Err(_) => {
                owner.session.abort_unsubmitted(reservation);
                owner.error = 1;
                return 0;
            }
        }
    }
    let loads = owner.piano.as_ref().map(|piano| piano.closing);
    let request = if let (Some(closing), note_instrument::Family::Sampled) = (loads, family) {
        if closing {
            owner.session.abort_unsubmitted(reservation);
            owner.error = 3;
            return 0;
        }
        match builtins.sample_plan(
            specification.instrument,
            owner.rate as f64,
            specification.params,
        ) {
            Ok(plan) => Some(plan),
            Err(_) => {
                owner.session.abort_unsubmitted(reservation);
                owner.error = 1;
                return 0;
            }
        }
    } else {
        None
    };
    let Some((voice, construction)) = specification.prepare(owner.rate) else {
        owner.organ_keys.remove(reservation.token());
        owner.session.abort_unsubmitted(reservation);
        owner.error = 1;
        return 0;
    };
    if owner.outbox.push(construction).is_err() {
        owner.organ_keys.remove(reservation.token());
        owner.session.abort_unsubmitted(reservation);
        owner.error = 2;
        return 0;
    }
    let mask = voice.prepared_mask();
    if owner.session.commit(reservation, voice).is_err() {
        owner.error = 3;
        return 0;
    }
    if let Some(plan) = request {
        if owner
            .piano
            .as_mut()
            .unwrap()
            .request(reservation.id(), plan, mask)
            .is_err()
        {
            owner.error = 3;
            return 0;
        }
    }
    reservation.id()
}
/// # Safety
/// Exclusive live session, consumes packet configuration. This also carries
/// graph packets from other shared Rust systems, in the same ordered queue.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_enqueue(
    h: *mut Owner,
    config: *mut codec::Configuration,
) -> u32 {
    let packet = codec::take_config(config);
    let owner = &mut *h;
    owner.error = match packet {
        Some(p) if p.iter().all(|v| v.is_finite()) => match owner.outbox.push(p) {
            Ok(()) => 0,
            Err(_) => 2,
        },
        _ => 1,
    };
    owner.error
}
/// # Safety
/// Live session. New operation is separately owned, freed once by the caller.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_begin(
    h: *mut Owner,
    id: u32,
    kind: u32,
    value: f64,
    has_at: u32,
) -> *mut session::ManagedOperation {
    let owner = &mut *h;
    owner.error = 0;
    let Some(command) = codec::command(kind, value, has_at) else {
        owner.error = 1;
        return std::ptr::null_mut();
    };
    let Some(op) = owner.session.begin(id, command) else {
        return std::ptr::null_mut();
    };
    LIVE[1].fetch_add(1, Ordering::Release);
    Box::into_raw(Box::new(op))
}
/// # Safety
/// Exclusive live session and operation. Same statuses as single-voice advance;
/// outgoing commands must enter enqueue before replying Done. Full retains the
/// outstanding effect; it must never be converted into a controller exception.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_advance(
    h: *mut Owner,
    op: *mut session::ManagedOperation,
    kind: u32,
    value: f64,
) -> u32 {
    let Some(reply) = codec::reply(kind, value) else {
        return 4;
    };
    let owner = &mut *h;
    match owner.session.advance(&mut *op, reply) {
        Advance::Complete => 2,
        Advance::Failed => 3,
        Advance::InvalidReply => 4,
        Advance::StaleOperation => 5,
        Advance::Effect(effect) => {
            if codec::encode_effect(effect, &mut owner.effect, &mut owner.command) {
                1
            } else {
                3
            }
        }
    }
}
/// # Safety
/// Live session. Read-only borrowed view, refreshed after memory growth. Missing
/// voice returns null. State fields: logical/leases, allocated/ended/retired/forced,
/// timers, queued, in-flight, uncertain, delivered/discarded, deadline flag/time, error.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_output(
    h: *mut Owner,
    kind: u32,
    id: u32,
) -> *const f64 {
    let owner = &mut *h;
    match kind {
        0 => owner.effect.as_ptr(),
        1 => owner.command.as_ptr(),
        2 => {
            let Some(voice) = owner.session.get(id) else {
                return std::ptr::null();
            };
            owner.voice = codec::state(&voice);
            owner.voice.as_ptr()
        }
        3 => {
            let c = owner.session.counts();
            let deadline = owner.timers.next_deadline();
            owner.state = [
                owner.session.len() as f64,
                owner.session.active_leases() as f64,
                c.allocated as f64,
                c.logical_ended as f64,
                c.render_retired as f64,
                c.forced as f64,
                owner.timers.len() as f64,
                owner.outbox.len() as f64,
                owner.outbox.in_flight() as f64,
                f64::from(owner.outbox.uncertain()),
                owner.outbox.delivered() as f64,
                owner.outbox.discarded() as f64,
                f64::from(deadline.is_some()),
                deadline.unwrap_or(0.0),
                owner.error as f64,
            ];
            owner.state.as_ptr()
        }
        4 => {
            owner.organ_state = [owner.organ_keys.retained() as f64];
            owner.organ_state.as_ptr()
        }
        5 => {
            owner.piano_state = owner.piano.as_ref().map_or([0.0; 16], |p| p.state());
            owner.piano_state.as_ptr()
        }
        6 => owner.piano_reply.as_ptr(),
        _ => std::ptr::null(),
    }
}
/// # Safety
/// Exclusive live session. Renderer retirement and source-end are distinct.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_retire(
    h: *mut Owner,
    slot: u32,
    generation: u32,
) -> u32 {
    u32::from((*h).session.retire(VoiceToken { slot, generation }))
}
/// # Safety
/// Live session, source-end notification belongs to this renderer instance.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_source_end(
    h: *const Owner,
    slot: u32,
    generation: u32,
) -> u32 {
    (*h).session
        .id_for(VoiceToken { slot, generation })
        .unwrap_or(0)
}
/// # Safety
/// Exclusive live session, complete attachment already owned by ordered transport.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_samples_ready(h: *mut Owner, id: u32) -> u32 {
    let owner = &mut *h;
    let mask = owner.session.get(id).map(|v| v.prepared_mask());
    u32::from(mask.is_none_or(|m| owner.session.attach_prepared_sources(id, m).is_err()))
}
/// # Safety
/// Exclusive live session. Wall seconds and delay milliseconds from host effect.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_timer(
    h: *mut Owner,
    id: u32,
    wall: f64,
    delay_ms: f64,
) -> u32 {
    let owner = &mut *h;
    owner.error = 0;
    if owner.session.get(id).is_none() {
        owner.error = 1;
        return 0;
    }
    match owner.timers.schedule(wall, delay_ms / 1000.0, id) {
        Ok(timer) => timer,
        Err(_) => {
            owner.error = 1;
            0
        }
    }
}
/// # Safety
/// Exclusive live session. Timer ID zero is the absent timer sentinel.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_cancel_timer(h: *mut Owner, id: u32) {
    (*h).timers.cancel(id);
}
/// # Safety
/// Exclusive live session. Returns due logical voice ID, zero if none; invalid
/// wall samples set error. Queue ordering and one-shot removal belong to Rust.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_due(h: *mut Owner, wall: f64) -> u32 {
    let owner = &mut *h;
    owner.error = 0;
    match owner.timers.pop_due(wall) {
        Ok(Some((_, voice))) => voice,
        Ok(None) => 0,
        Err(_) => {
            owner.error = 1;
            0
        }
    }
}
/// # Safety
/// Exclusive live session. New batch owns an opaque ticket, freed separately.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_batch(h: *mut Owner, limit: u32) -> *mut Batch {
    let owner = &mut *h;
    owner.error = 0;
    if limit == 0 || limit > 256 {
        owner.error = 1;
        return std::ptr::null_mut();
    }
    match owner.outbox.batch(limit as usize) {
        Ok(Some(b)) => {
            LIVE[2].fetch_add(1, Ordering::Release);
            Box::into_raw(Box::new(Batch {
                ticket: b.ticket,
                rows: b.items.into_iter().flatten().collect(),
            }))
        }
        Ok(None) => std::ptr::null_mut(),
        Err(_) => {
            owner.error = 3;
            std::ptr::null_mut()
        }
    }
}
/// # Safety
/// Live batch, view ends at batch_free. Does not transfer queue ownership.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_batch_data(b: *const Batch) -> *const f64 {
    (*b).rows.as_ptr()
}
/// # Safety
/// Live batch. Returns rows, each COMMAND_FIELDS wide.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_batch_len(b: *const Batch) -> u32 {
    (*b).ticket.count() as u32
}
/// # Safety
/// Exclusive live session and live batch from it. Kind 0 confirmed prefix,
/// 1 proven non-delivery, 2 uncertain delivery (faults and retains ownership).
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_receipt(
    h: *mut Owner,
    b: *const Batch,
    kind: u32,
    accepted: f64,
) -> u32 {
    let owner = &mut *h;
    if !accepted.is_finite() || accepted < 0.0 || accepted.fract() != 0.0 || accepted > 256.0 {
        return 1;
    }
    let result = match kind {
        0 => owner.outbox.receipt((*b).ticket, accepted as usize),
        1 => owner.outbox.not_delivered((*b).ticket),
        2 => owner.outbox.delivery_uncertain((*b).ticket),
        _ => return 1,
    };
    u32::from(result.is_err())
}
/// # Safety
/// Exclusive live batch, freed once. Freeing the ticket never frees queue items.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_batch_free(b: *mut Batch) {
    if !b.is_null() {
        drop(Box::from_raw(b));
        LIVE[2].fetch_sub(1, Ordering::Release);
    }
}
/// # Safety
/// Exclusive live operation, freed once. No outstanding effect may later resume.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_operation_free(op: *mut session::ManagedOperation) {
    if !op.is_null() {
        drop(Box::from_raw(op));
        LIVE[1].fetch_sub(1, Ordering::Release);
    }
}
/// # Safety
/// Exclusive live session; actual renderer destruction must already be confirmed.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_after_renderer_drop(h: *mut Owner) {
    let o = &mut *h;
    o.session.after_renderer_drop();
    o.timers.clear();
    o.outbox.after_renderer_drop();
    o.organ_keys = Default::default();
    if let Some(p) = o.piano.as_mut() {
        if p.after_renderer_drop().is_err() {
            o.error = 3;
        }
    }
}
/// # Safety
/// Exclusive live session. Execute the yielded Organ-key/detach effect outside
/// advance, just as the native adapter executes the same shared Keys model.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_organ_effect(
    h: *mut Owner,
    kind: u32,
    slot: u32,
    generation: u32,
    at: f64,
) -> u32 {
    let owner = &mut *h;
    let token = VoiceToken { slot, generation };
    match kind {
        7 => {
            owner.organ_keys.remove(token);
            0
        }
        9 => u32::from(owner.organ_keys.release(token, at).is_err()),
        10 => u32::from(owner.organ_keys.stop(token, at).is_err()),
        _ => 1,
    }
}
/// # Safety
/// Exclusive live session after operations and batches are freed and renderer
/// ownership has settled. This free alone does not assert successful retirement.
#[no_mangle]
pub unsafe extern "C" fn note_audio_session_free(h: *mut Owner) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE[0].fetch_sub(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe fn config() -> *mut codec::Configuration {
        let p = codec::note_audio_control_config_new();
        let values = std::slice::from_raw_parts_mut(
            codec::note_audio_control_config_data(p),
            COMMAND_FIELDS,
        );
        values[5] = 60.0;
        values[6] = 0.7;
        values[7] = 0.012;
        values[8] = 0.7;
        values[9] = 1.0;
        values[10] = 1.0;
        values[11] = 0.016;
        p
    }
    #[test]
    fn organ_preparation_uses_destination_keys_and_rolls_back_failed_profiles() {
        let _lock = codec::TEST_LOCK.lock().unwrap();
        unsafe {
            let owner = note_audio_session_new(48000, 32);
            let prepare = |destination: f64, on: f64, volume: f64| {
                let c = config();
                let v = std::slice::from_raw_parts_mut(
                    codec::note_audio_control_config_data(c),
                    COMMAND_FIELDS,
                );
                v[3] = 6.0;
                v[4] = destination;
                v[7] = on;
                v[10] = volume;
                v[13] = 1.0;
                v[14] = 0.1;
                note_audio_session_prepare(owner, c)
            };
            assert_eq!(prepare(0.0, 0.2, 1.0), 1);
            assert_eq!(prepare(0.0, 0.2, 1.0), 2);
            assert_eq!(prepare(1.0, 0.2, 1.0), 3);
            assert_eq!(note_audio_session_organ_effect(owner, 9, 1, 1, 0.3), 0);
            assert_eq!(note_audio_session_organ_effect(owner, 9, 2, 1, 0.5), 0);
            assert_eq!(prepare(0.0, 0.499, 1.0), 4);
            assert_eq!(note_audio_session_organ_effect(owner, 9, 4, 1, 0.5), 0);
            assert_eq!(prepare(0.0, 0.5, 1.0), 5);
            assert_eq!(prepare(2.0, 0.6, 1e100), 0);
            assert_eq!((*owner).organ_keys.retained(), 5);
            let batch = note_audio_session_batch(owner, 256);
            let rows = std::slice::from_raw_parts(
                note_audio_session_batch_data(batch),
                5 * COMMAND_FIELDS,
            );
            assert_eq!(
                rows.as_chunks::<COMMAND_FIELDS>()
                    .0
                    .iter()
                    .map(|p| p[13])
                    .collect::<Vec<_>>(),
                [1.0, 0.0, 1.0, 0.0, 1.0]
            );
            note_audio_session_after_renderer_drop(owner);
            assert_eq!((*owner).organ_keys.retained(), 0);
            note_audio_session_batch_free(batch);
            note_audio_session_free(owner);
        }
    }
    #[test]
    fn boundary_consumption_scoped_receipts_timers_and_teardown_are_explicit() {
        let _lock = codec::TEST_LOCK.lock().unwrap();
        unsafe {
            let a = note_audio_session_new(48000, 1);
            let b = note_audio_session_new(48000, 1);
            assert!(!a.is_null() && !b.is_null());
            let id = note_audio_session_prepare(a, config());
            assert_eq!(id, 1);
            // Queue refusal consumes temporary config, never creates another owner.
            assert_eq!(note_audio_session_prepare(a, config()), 0);
            assert_eq!(codec::note_audio_control_live(0), 0);
            assert_eq!((*a).session.len(), 1);
            assert_eq!((*a).session.active_leases(), 1);
            note_audio_session_prepare(b, config());
            let flight = note_audio_session_batch(a, 256);
            let foreign = note_audio_session_batch(b, 256);
            assert_eq!(note_audio_session_receipt(b, flight, 0, 1.0), 1);
            assert_eq!(note_audio_session_receipt(a, flight, 0, 0.5), 1);
            assert_eq!((*a).outbox.in_flight(), 1);
            assert_eq!(note_audio_session_receipt(a, flight, 1, 0.0), 0);
            let retry = note_audio_session_batch(a, 256);
            assert_eq!(note_audio_session_receipt(a, flight, 0, 1.0), 1);
            assert_eq!(note_audio_session_receipt(a, retry, 0, 1.0), 0);
            let op = note_audio_session_begin(a, id, 5, 0.0, 0);
            assert_eq!(note_audio_session_advance(b, op, 0, 0.0), 5);
            let timer = note_audio_session_timer(a, id, 10.0, 20.0);
            assert_ne!(timer, 0);
            assert_eq!(note_audio_session_due(a, 10.01), 0);
            assert_eq!(note_audio_session_due(a, 10.02), id);
            assert_eq!(note_audio_session_due(a, 10.03), 0);
            note_audio_session_after_renderer_drop(a);
            assert_eq!(note_audio_session_advance(a, op, 0, 0.0), 5);
            assert_eq!((*a).session.counts().forced, 1);
            note_audio_session_after_renderer_drop(b);
            assert_eq!((*b).outbox.discarded(), 1);
            for ptr in [flight, foreign, retry] {
                note_audio_session_batch_free(ptr);
            }
            note_audio_session_operation_free(op);
            note_audio_session_free(a);
            note_audio_session_free(b);
            for kind in 0..3 {
                assert_eq!(note_audio_session_live(kind), 0);
            }
        }
    }
}
