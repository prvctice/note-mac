//! Numeric service adapter around the shared cache/pending policy. File/network,
//! actual PCM and renderer reservation objects remain host-owned.
use crate::{
    piano_session::{Error, Piano},
    session_boundary::Owner,
};
use note_audio_assets::cache::{self, Limits};
use note_dsp::piano::{Key, SampleToken};
fn result(r: Result<(), Error>) -> u32 {
    u32::from(r.is_err())
}
fn token(slot: u32, generation: u32) -> Option<SampleToken> {
    (slot > 0 && slot <= note_dsp::piano::RESOURCE_SLOTS as u32 && generation > 0).then_some(
        SampleToken {
            slot: slot as u16,
            generation,
        },
    )
}
fn key(root: u32, layer: u32) -> Option<Key> {
    if root > 127 || layer > 127 {
        return None;
    }
    let k = Key {
        root: root as u8,
        layer: layer as u8,
    };
    k.valid().then_some(k)
}
#[no_mangle]
/// # Safety
/// Exclusive live session before its first voice. Zero limits select defaults.
pub unsafe extern "C" fn note_audio_session_piano_open(
    h: *mut Owner,
    entries: u32,
    cached: u32,
    owned: u32,
) -> u32 {
    let o = &mut *h;
    if o.piano.is_some() || o.session.counts().allocated != 0 {
        return 1;
    }
    let limits = if entries == 0 && cached == 0 && owned == 0 {
        Limits::default()
    } else {
        Limits {
            entries: entries as usize,
            cached_bytes: cached as usize,
            owned_bytes: owned as usize,
        }
    };
    match Piano::new(limits) {
        Ok(p) => {
            o.piano = Some(p);
            0
        }
        Err(_) => 1,
    }
}
#[no_mangle]
/// # Safety
/// Exclusive live session. Queues the original 52-recording warm range in Rust.
pub unsafe extern "C" fn note_audio_session_piano_warm(h: *mut Owner) -> u32 {
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.warm())
}
#[no_mangle]
/// # Safety
/// Exclusive live session; cancellation effect for this logical voice.
pub unsafe extern "C" fn note_audio_session_cancel_pending(h: *mut Owner, id: u32) -> u32 {
    match (*h).piano.as_mut() {
        Some(p) => result(p.cancel(id)),
        None => 0,
    }
}
#[no_mangle]
/// # Safety
/// Exclusive live session. Returns advisory queued key and filename in borrowed
/// views. Begin revalidates it after actual renderer reservation acknowledgment.
pub unsafe extern "C" fn note_audio_session_piano_next(h: *mut Owner) -> u32 {
    let o = &mut *h;
    o.piano_reply.fill(0.0);
    o.piano_file.clear();
    let Some(p) = o.piano.as_ref() else {
        return 0;
    };
    if let Some(k) = p.next_key() {
        o.piano_reply[..3].copy_from_slice(&[1.0, k.root as f64, k.layer as f64]);
        o.piano_file = cache::file_name(k).unwrap().into_bytes();
        1
    } else {
        0
    }
}
#[no_mangle]
/// # Safety
/// Exclusive live session and its actual unpublished renderer reservation.
pub unsafe extern "C" fn note_audio_session_piano_begin(
    h: *mut Owner,
    root: u32,
    layer: u32,
    slot: u32,
    generation: u32,
    wall: f64,
) -> u32 {
    let (Some(k), Some(t)) = (key(root, layer), token(slot, generation)) else {
        return 1;
    };
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.begin(k, t, wall))
}
#[no_mangle]
/// # Safety
/// Exclusive live session after this worker's real result has settled. PCM is
/// still owned by the host until a reserved publication is confirmed.
pub unsafe extern "C" fn note_audio_session_piano_complete(
    h: *mut Owner,
    slot: u32,
    generation: u32,
    frames: u32,
    channels: u32,
) -> u32 {
    let Some(t) = token(slot, generation) else {
        return 1;
    };
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.complete(t, frames as usize, channels as usize))
}
#[no_mangle]
/// # Safety
/// Exclusive live session; worker settled and publication known not delivered.
/// Failure membership is retained for failed_voice cleanup, not silently lost.
pub unsafe extern "C" fn note_audio_session_piano_fail(
    h: *mut Owner,
    slot: u32,
    generation: u32,
) -> u32 {
    let Some(t) = token(slot, generation) else {
        return 1;
    };
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.fail(t))
}
#[no_mangle]
/// # Safety
/// Exclusive live session. 0 waits, 1 grants this exact publication attempt,
/// 3 error; 4 completed-result timeout. Do not submit unless granted once.
pub unsafe extern "C" fn note_audio_session_piano_publication(
    h: *mut Owner,
    slot: u32,
    generation: u32,
    wall: f64,
) -> u32 {
    let Some(t) = token(slot, generation) else {
        return 3;
    };
    let o = &mut *h;
    let Some(p) = o.piano.as_mut() else {
        return 3;
    };
    match p.publication(t, wall, &mut o.outbox) {
        Ok(true) => 1,
        Ok(false) => 0,
        Err(Error::Timeout) => 4,
        Err(Error::Cache(cache::Error::Capacity)) => 5,
        Err(_) => 3,
    }
}
#[no_mangle]
/// # Safety
/// Exclusive live session. Kind 0 accepted, 1 known refusal/non-delivery,
/// 2 uncertain (keeps publishing ownership until renderer destruction).
pub unsafe extern "C" fn note_audio_session_piano_receipt(
    h: *mut Owner,
    slot: u32,
    generation: u32,
    kind: u32,
) -> u32 {
    let Some(t) = token(slot, generation) else {
        return 1;
    };
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.publication_receipt(t, kind))
}
#[no_mangle]
/// # Safety
/// Exclusive live session. Atomically queues ready attachments before releasing
/// their sample holds, then queues eligible resource retirements in the same outbox.
pub unsafe extern "C" fn note_audio_session_piano_ready(h: *mut Owner) -> u32 {
    let o = &mut *h;
    let Some(p) = o.piano.as_mut() else {
        return 1;
    };
    match p.attach_ready(&o.session, &mut o.outbox) {
        Ok(_) => result(p.retire_ready(&mut o.outbox)),
        Err(_) => 1,
    }
}
#[no_mangle]
/// # Safety
/// Exclusive live session after an actual renderer PCM return record.
pub unsafe extern "C" fn note_audio_session_piano_returned(
    h: *mut Owner,
    slot: u32,
    generation: u32,
) -> u32 {
    let Some(t) = token(slot, generation) else {
        return 1;
    };
    let Some(p) = (*h).piano.as_mut() else {
        return 1;
    };
    result(p.returned(t))
}
#[no_mangle]
/// # Safety
/// Exclusive live session; caller executes Clean for each returned logical ID.
pub unsafe extern "C" fn note_audio_session_piano_failed_voice(h: *mut Owner) -> u32 {
    (*h).piano
        .as_mut()
        .and_then(|p| p.failed_voice())
        .unwrap_or(0)
}
#[no_mangle]
/// # Safety
/// Exclusive live session. Outstanding workers/publications must still settle.
pub unsafe extern "C" fn note_audio_session_piano_close(h: *mut Owner) -> u32 {
    match (*h).piano.as_mut() {
        Some(p) => result(p.close()),
        None => 0,
    }
}
#[no_mangle]
/// # Safety
/// Live session. Filename view lasts until piano_next, owner free or memory growth.
pub unsafe extern "C" fn note_audio_session_piano_file(h: *const Owner) -> *const u8 {
    (*h).piano_file.as_ptr()
}
#[no_mangle]
/// # Safety
/// Live session, length of current filename view.
pub unsafe extern "C" fn note_audio_session_piano_file_len(h: *const Owner) -> u32 {
    (*h).piano_file.len() as u32
}
