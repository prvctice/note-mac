//! Exclusive proof host. Raw impulse writes end at build; process scratch and
//! read-only prepared impulse pointers stay owned by the host until free. Calls
//! cannot overlap and callers must reacquire WASM views after preparation.
use crate::convolver::{Convolver, Impulse, Prepared, MAX_IMPULSE_FRAMES};
use std::sync::atomic::{AtomicU32, Ordering};
const CAPACITY: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Host {
    rate: f64,
    normalize: bool,
    channels: u32,
    raw: Option<Box<[[f32; 2]]>>,
    convolver: Option<Convolver>,
    input: [f32; CAPACITY * 2],
    output: [f32; CAPACITY * 2],
}
fn host(
    rate: f64,
    normalize: bool,
    channels: u32,
    raw: Option<Box<[[f32; 2]]>>,
    convolver: Option<Convolver>,
) -> *mut Host {
    let h = Box::into_raw(Box::new(Host {
        rate,
        normalize,
        channels,
        raw,
        convolver,
        input: [0.0; CAPACITY * 2],
        output: [0.0; CAPACITY * 2],
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    h
}
#[no_mangle]
pub extern "C" fn note_convolver_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_convolver_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_room_new(rate: f64, normalize: u32) -> *mut Host {
    if normalize > 1 {
        return std::ptr::null_mut();
    }
    let result = Impulse::room(rate, normalize != 0)
        .and_then(Prepared::new)
        .and_then(Convolver::new);
    match result {
        Ok(c) => host(rate, normalize != 0, 2, None, Some(c)),
        Err(_) => std::ptr::null_mut(),
    }
}
#[no_mangle]
pub extern "C" fn note_convolver_new(
    rate: f64,
    normalize: u32,
    channels: u32,
    frames: u32,
) -> *mut Host {
    if !rate.is_finite()
        || !(8000.0..=384000.0).contains(&rate)
        || normalize > 1
        || !(1..=2).contains(&channels)
        || frames == 0
        || frames as usize > MAX_IMPULSE_FRAMES
    {
        return std::ptr::null_mut();
    }
    let mut raw = Vec::new();
    if raw.try_reserve_exact(frames as usize).is_err() {
        return std::ptr::null_mut();
    }
    raw.resize(frames as usize, [0.0; 2]);
    host(
        rate,
        normalize != 0,
        channels,
        Some(raw.into_boxed_slice()),
        None,
    )
}
/// # Safety
/// Live exclusive host. The returned interleaved raw impulse scratch is writable
/// only before build; its pointer expires on successful build or free.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_raw_input(h: *mut Host) -> *mut f32 {
    (*h).raw
        .as_mut()
        .map_or(std::ptr::null_mut(), |raw| raw.as_mut_ptr().cast::<f32>())
}
/// # Safety
/// Live exclusive host with initialized finite raw impulse samples. Failure
/// retains preparation scratch for retry; successful preparation is immutable.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_build(h: *mut Host) -> u32 {
    if (*h).convolver.is_some() {
        return 4;
    }
    let Some(raw) = (*h).raw.as_ref() else {
        return 4;
    };
    if !raw
        .iter()
        .all(|p| p[0].is_finite() && ((*h).channels == 1 || p[1].is_finite()))
    {
        return 2;
    }
    let left = raw.iter().map(|p| p[0]).collect();
    let right = ((*h).channels == 2).then(|| raw.iter().map(|p| p[1]).collect());
    let result = Impulse::new((*h).rate, left, right, (*h).normalize)
        .and_then(Prepared::new)
        .and_then(Convolver::new);
    match result {
        Ok(c) => {
            (*h).convolver = Some(c);
            (*h).raw = None;
            0
        }
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host. Read-only interleaved raw impulse data, valid
/// until free. No normalization is baked into these diagnostic samples.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_impulse(h: *mut Host) -> *const f32 {
    (*h).convolver.as_ref().map_or(std::ptr::null(), |c| {
        c.prepared().impulse().samples().as_ptr().cast::<f32>()
    })
}
/// # Safety
/// Live exclusive host. Returns zero until preparation has succeeded.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_impulse_frames(h: *mut Host) -> u32 {
    (*h).convolver
        .as_ref()
        .map_or(0, |c| c.prepared().impulse().len() as u32)
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_scale(h: *mut Host) -> f64 {
    (*h).convolver
        .as_ref()
        .map_or(0.0, |c| f64::from(c.prepared().impulse().scale()))
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_tail(h: *mut Host) -> u32 {
    (*h).convolver
        .as_ref()
        .map_or(0, |c| c.prepared().tail_frames() as u32)
}
/// # Safety
/// Live exclusive host. Fixed interleaved stereo input scratch expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_input(h: *mut Host) -> *mut f32 {
    (*h).input.as_mut_ptr()
}
/// # Safety
/// Live exclusive host. Read-only output scratch expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_output(h: *mut Host) -> *const f32 {
    (*h).output.as_ptr()
}
/// # Safety
/// Live exclusive prepared host with initialized finite input frames.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_process(h: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    if !(&(*h).input)[..frames as usize * 2]
        .iter()
        .all(|s| s.is_finite())
    {
        return 2;
    }
    let Some(c) = (*h).convolver.as_mut() else {
        return 4;
    };
    for i in 0..frames as usize {
        let out = c.process([(*h).input[i * 2], (*h).input[i * 2 + 1]]);
        (*h).output[i * 2] = out[0];
        (*h).output[i * 2 + 1] = out[1];
    }
    0
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_frame(h: *mut Host) -> f64 {
    (*h).convolver.as_ref().map_or(0.0, |c| c.frame() as f64)
}
/// # Safety
/// Live exclusive prepared host; reset retains all preparation and scratch.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_reset(h: *mut Host) {
    if let Some(c) = (*h).convolver.as_mut() {
        c.reset();
    }
}
/// # Safety
/// Null or an exclusive live handle that has not already been freed. Call only
/// on the preparation/control owner, never on an audio callback.
#[no_mangle]
pub unsafe extern "C" fn note_convolver_free(h: *mut Host) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_phase_preparation_retries_bad_input_and_free_reclaims_both_lifetimes() {
        unsafe {
            let baseline = note_convolver_live_handles();
            assert!(note_convolver_new(0.0, 1, 2, 4).is_null());
            let h = note_convolver_new(48000.0, 0, 2, 129);
            assert!(!h.is_null());
            assert_eq!(note_convolver_process(h, 1), 4);
            let raw = note_convolver_raw_input(h);
            *raw = f32::NAN;
            assert_eq!(note_convolver_build(h), 2);
            assert_eq!(note_convolver_raw_input(h), raw);
            *raw = 0.5;
            *raw.add(1) = -0.5;
            assert_eq!(note_convolver_build(h), 0);
            assert_eq!(note_convolver_build(h), 4);
            assert!(note_convolver_raw_input(h).is_null());
            assert_eq!(note_convolver_impulse_frames(h), 129);
            assert_eq!(*note_convolver_impulse(h), 0.5);
            assert_eq!(note_convolver_process(h, 2049), 8);
            let input = note_convolver_input(h);
            *input = f32::NAN;
            assert_eq!(note_convolver_process(h, 1), 2);
            assert_eq!(note_convolver_frame(h), 0.0);
            *input = 1.0;
            assert_eq!(note_convolver_process(h, 1), 0);
            assert_eq!(*note_convolver_output(h), 0.5);
            assert_eq!(note_convolver_frame(h), 1.0);
            note_convolver_reset(h);
            assert_eq!(note_convolver_frame(h), 0.0);
            note_convolver_free(h);
            let pending = note_convolver_new(48000.0, 0, 1, 10);
            note_convolver_free(pending);
            note_convolver_free(std::ptr::null_mut());
            assert_eq!(note_convolver_live_handles(), baseline);
        }
    }
}
