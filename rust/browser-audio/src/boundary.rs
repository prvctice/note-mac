//! Opaque control handles and borrowed buffers. Host code may allocate here
//! during construction, sample transfer and MessagePort handling, never pull.
use crate::*;
use std::sync::atomic::AtomicU32;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Preparation {
    rate: u32,
    uniforms: Vec<f64>,
}

#[no_mangle]
pub extern "C" fn note_browser_audio_version() -> u32 {
    2
}
#[no_mangle]
pub extern "C" fn note_browser_audio_live() -> u32 {
    LIVE.load(Ordering::Acquire)
}
#[no_mangle]
pub extern "C" fn note_browser_audio_block() -> u32 {
    BLOCK as u32
}
#[no_mangle]
pub extern "C" fn note_browser_audio_fields(kind: u32) -> u32 {
    match kind {
        0 => COMMAND_FIELDS as u32,
        1 => EVENT_FIELDS as u32,
        2 => STATE_FIELDS as u32,
        3 => wire::STRIPS as u32,
        4 => STATE_METERS as u32,
        _ => 0,
    }
}
#[no_mangle]
pub extern "C" fn note_browser_audio_prepare_new(rate: u32) -> *mut Preparation {
    if !(8000..=384000).contains(&rate) {
        return std::ptr::null_mut();
    }
    // Compiling the built-in definitions happens here, in preparation,
    // before the processor renders; they say how much host noise they need.
    let Ok(instruments) = note_audio_render::instruments() else {
        return std::ptr::null_mut();
    };
    let count = instruments.noise_frames(f64::from(rate));
    let mut uniforms = Vec::new();
    if uniforms.try_reserve_exact(count).is_err() {
        return std::ptr::null_mut();
    }
    uniforms.resize(count, 0.0);
    Box::into_raw(Box::new(Preparation { rate, uniforms }))
}
/// # Safety
/// Live exclusively owned preparation. View ends at new/free.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_prepare_data(p: *mut Preparation) -> *mut f64 {
    (*p).uniforms.as_mut_ptr()
}
/// # Safety
/// Live preparation, not consumed by new or free.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_prepare_len(p: *const Preparation) -> u32 {
    (*p).uniforms.len() as u32
}
/// # Safety
/// Exclusively owned preparation, freed once. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_prepare_free(p: *mut Preparation) {
    if !p.is_null() {
        drop(Box::from_raw(p));
    }
}
/// # Safety
/// Consumes preparation exactly once, on success or failure. No retained views.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_new(
    p: *mut Preparation,
    first_frame: f64,
) -> *mut BrowserAudio {
    if p.is_null() {
        return std::ptr::null_mut();
    }
    let p = Box::from_raw(p);
    let Some(frame) = wire::frame(first_frame) else {
        return std::ptr::null_mut();
    };
    match BrowserAudio::new(p.rate, frame, p.uniforms) {
        Ok(host) => {
            LIVE.fetch_add(1, Ordering::Release);
            Box::into_raw(Box::new(host))
        }
        Err(_) => std::ptr::null_mut(),
    }
}
/// # Safety
/// Exclusive live owner. No pull or sample publication overlaps this call.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_submit(h: *mut BrowserAudio) -> u32 {
    (*h).submit()
}
/// # Safety
/// Exclusive live owner. Values describe an actual host suspension, observed
/// before resume. This cannot authorize a general seek or a rendering underrun.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_observe_suspension(
    h: *mut BrowserAudio,
    epoch: f64,
    frame: f64,
    budget: f64,
) -> u32 {
    let (Some(epoch), Some(frame), Some(maximum_gap_frames)) =
        (wire::frame(epoch), wire::frame(frame), wire::frame(budget))
    else {
        return 1;
    };
    match (*h).observe_suspension(note_dsp::click_route::ObservedSuspension {
        epoch,
        frame,
        maximum_gap_frames,
    }) {
        Ok(()) => 0,
        Err(e) => 32 + e as u32,
    }
}
/// # Safety
/// Exclusive live owner; all input views are filled with exactly `frames` stereo
/// frames. No overlapping writes. This call neither allocates nor frees resources.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_pull(
    h: *mut BrowserAudio,
    frame: f64,
    frames: u32,
) -> u32 {
    let Some(frame) = wire::frame(frame) else {
        (*h).output.fill(0.0);
        (*h).capture.fill([0.0; 2]);
        return wire::INVALID;
    };
    (*h).pull(frame, frames as usize)
}
/// # Safety
/// Live owner. Views are borrowed until free; refresh JS views after any memory
/// growth during ordinary control/resource calls. Kind 0..3: external input,
/// monitoring input, monitor output, music capture. Each is BLOCK stereo frames.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_samples(h: *mut BrowserAudio, kind: u32) -> *mut f32 {
    match kind {
        0 => (*h).external.as_mut_ptr().cast(),
        1 => (*h).monitor.as_mut_ptr().cast(),
        2 => (*h).output.as_mut_ptr(),
        3 => (*h).capture.as_mut_ptr().cast(),
        _ => std::ptr::null_mut(),
    }
}
/// # Safety
/// Live owner. Exactly COMMAND_FIELDS writable f64s, borrowed until free.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_command(h: *mut BrowserAudio) -> *mut f64 {
    (*h).command.as_mut_ptr()
}
/// # Safety
/// Exclusive live owner; ordinary control poll, never an application callback.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_next_event(h: *mut BrowserAudio) -> u32 {
    u32::from((*h).next_event())
}
/// # Safety
/// Live owner. EVENT_FIELDS read-only f64s, overwritten by the next event or
/// sample-publication/return call. No retained view after free.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_event(h: *const BrowserAudio) -> *const f64 {
    (*h).event.as_ptr()
}
/// # Safety
/// Exclusive live owner. STATE_FIELDS read-only f64s, refreshed on each call.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_state(h: *mut BrowserAudio) -> *const f64 {
    (*h).refresh_state();
    (*h).state.as_ptr()
}
/// # Safety
/// Exclusive live owner; ordinary control query. Writes event family 10 with
/// slot/generation/present/value/actual-frame. Reads the renderer's published
/// gain; it never estimates an envelope or advances the audio clock.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_rhodes_gain(
    h: *mut BrowserAudio,
    slot: f64,
    generation: f64,
) -> u32 {
    let (Some(slot), Some(generation)) = (wire::frame(slot), wire::frame(generation)) else {
        return 1;
    };
    if slot == 0
        || slot > note_audio_render::VOICES as u64
        || generation == 0
        || generation > u32::MAX as u64
    {
        return 1;
    }
    let host = &mut *h;
    let value = host
        .port
        .shared
        .rhodes_output_value(note_dsp::live_timing::VoiceToken {
            slot: slot as u32,
            generation: generation as u32,
        });
    host.event.fill(0.0);
    host.event[..6].copy_from_slice(&[
        10.0,
        slot as f64,
        generation as f64,
        f64::from(value.is_some()),
        f64::from(value.unwrap_or(0.0)),
        host.port.shared.frame.load(Ordering::Acquire) as f64,
    ]);
    0
}
#[no_mangle]
pub extern "C" fn note_browser_audio_sample_new(
    root: u32,
    layer: u32,
    rate: f64,
    frames: u32,
    channels: u32,
) -> *mut SampleStage {
    if root > u8::MAX as u32 || layer > u8::MAX as u32 {
        return std::ptr::null_mut();
    }
    SampleStage::new(
        Key {
            root: root as u8,
            layer: layer as u8,
        },
        rate,
        frames as usize,
        channels as usize,
    )
    .map_or(std::ptr::null_mut(), |s| Box::into_raw(Box::new(s)))
}
/// # Safety
/// Exclusive live stage. Writable view ends at the first publication attempt
/// or free; never retain it while calling publish, even if publication refuses.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_channel(
    s: *mut SampleStage,
    channel: u32,
) -> *mut f32 {
    (*s).channel_mut(channel as usize)
        .map_or(std::ptr::null_mut(), |v| v.as_mut_ptr())
}
/// # Safety
/// Exclusive live host/stage; ordinary control only. Refusal retains PCM for
/// retry. Success consumes PCM, writes event [9,slot,generation,root,layer,bytes]
/// and leaves an empty stage that still must be freed exactly once.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_publish(
    h: *mut BrowserAudio,
    s: *mut SampleStage,
) -> u32 {
    publish_sample(h, s, None)
}
unsafe fn publish_sample(
    h: *mut BrowserAudio,
    s: *mut SampleStage,
    token: Option<SampleToken>,
) -> u32 {
    let s = &mut *s;
    let bytes = s.prepared.as_ref().map_or(
        s.left.len() * (1 + usize::from(s.right.is_some())) * 4,
        |p| p.info().frames * p.info().channels * 4,
    );
    let result = match token {
        Some(token) => s.publish_reserved(&mut *h, token),
        None => s.publish(&mut *h),
    };
    match result {
        Ok(token) => {
            (*h).event = [
                9.0,
                token.slot as f64,
                token.generation as f64,
                s.key.root as f64,
                s.key.layer as f64,
                bytes as f64,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            ];
            wire::OK
        }
        Err(code) => code,
    }
}
/// # Safety
/// Exclusive live host/stage and its still-unpublished reservation. Refusal
/// retains the reservation and stage, success consumes PCM with the same token.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_publish_reserved(
    h: *mut BrowserAudio,
    s: *mut SampleStage,
    slot: u32,
    generation: u32,
) -> u32 {
    if slot == 0 || slot > note_dsp::piano::RESOURCE_SLOTS as u32 || generation == 0 {
        return wire::INVALID;
    }
    publish_sample(
        h,
        s,
        Some(SampleToken {
            slot: slot as u16,
            generation,
        }),
    )
}
/// # Safety
/// Exclusive live host. Reserve before dispatching a decoding worker; writes
/// event [11,slot,generation]. No PCM or queue entry is created by reservation.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_reserve(h: *mut BrowserAudio) -> u32 {
    let host = &mut *h;
    let Some(token) = host.port.commands.reserve_piano_sample() else {
        return wire::FULL;
    };
    host.event.fill(0.0);
    host.event[..3].copy_from_slice(&[11.0, token.slot as f64, token.generation as f64]);
    wire::OK
}
/// # Safety
/// Exclusive live host. Only an unpublished matching generation can release.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_release(
    h: *mut BrowserAudio,
    slot: u32,
    generation: u32,
) -> u32 {
    if slot == 0 || slot > note_dsp::piano::RESOURCE_SLOTS as u32 || generation == 0 {
        return wire::INVALID;
    }
    if !(*h).port.commands.release_piano_reservation(SampleToken {
        slot: slot as u16,
        generation,
    }) {
        return wire::INVALID;
    }
    wire::OK
}
/// # Safety
/// Exclusive live stage, freed once outside pull. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_sample_free(s: *mut SampleStage) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}
/// # Safety
/// Exclusive live host; only during ordinary MessagePort/control work. This
/// actually drops returned PCM buffers, so it must never run inside pull.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_collect_sample(h: *mut BrowserAudio) -> u32 {
    u32::from((*h).collect_sample())
}
/// # Safety
/// Exclusive live host, freed once after processing stops. No outstanding views
/// or further control messages may refer to it. Null is allowed.
#[no_mangle]
pub unsafe extern "C" fn note_browser_audio_free(h: *mut BrowserAudio) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Release);
    }
}
