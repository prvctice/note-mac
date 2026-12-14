//! Isolated proof ABI. Handles are exclusive, freed once, and never used after
//! free. Upload values are copied at preparation; later changes to the retained
//! upload storage cannot alter the prepared read-only curve.
use crate::waveshaper::{Curve, Kernel2x, Shaper2x, Shaper4x};
use std::sync::atomic::{AtomicU32, Ordering};
static LIVE: AtomicU32 = AtomicU32::new(0);
const CAPACITY: usize = 2048;
pub struct Host {
    curve: Option<Curve>,
    upload: Vec<f32>,
    kernel: Kernel2x,
    state: Shaper2x,
    state4: Shaper4x,
    mode: u32,
    input: [f32; CAPACITY],
    output: [f32; CAPACITY],
}
fn host(curve: Option<Curve>, upload: Vec<f32>, mode: u32) -> *mut Host {
    let h = Box::into_raw(Box::new(Host {
        curve,
        upload,
        kernel: Kernel2x::new(),
        state: Shaper2x::new(),
        state4: Shaper4x::new(),
        mode,
        input: [0.0; CAPACITY],
        output: [0.0; CAPACITY],
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    h
}
#[no_mangle]
pub extern "C" fn note_shaper_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_shaper_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_shaper_new(length: u32, mode: u32) -> *mut Host {
    if !(2..=65536).contains(&length) || mode > 2 {
        return std::ptr::null_mut();
    }
    host(None, vec![0.0; length as usize], mode)
}
#[no_mangle]
pub extern "C" fn note_shaper_preset(profile: u32, mode: u32) -> *mut Host {
    if mode > 2 {
        return std::ptr::null_mut();
    }
    let curve = match profile {
        0 => Curve::tape(),
        1 => Curve::rhodes(),
        2 => Curve::output_guard(),
        _ => return std::ptr::null_mut(),
    };
    host(Some(curve), Vec::new(), mode)
}
/// # Safety
/// Live exclusive handle. Upload storage is independent of the prepared copy and expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_upload(host: *mut Host) -> *mut f32 {
    if (*host).curve.is_some() {
        std::ptr::null_mut()
    } else {
        (*host).upload.as_mut_ptr()
    }
}
/// # Safety
/// Live exclusive handle with completely initialized upload storage.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_prepare(host: *mut Host) -> u32 {
    if (*host).curve.is_some() {
        return 0;
    }
    let Ok(curve) = Curve::new((*host).upload.clone()) else {
        return 2;
    };
    (*host).curve = Some(curve);
    0
}
/// # Safety
/// Live exclusive handle. Returned values are read-only and expire on free.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_curve(host: *mut Host) -> *const f32 {
    (*host)
        .curve
        .as_ref()
        .map_or(std::ptr::null(), |c| c.values().as_ptr())
}
/// # Safety
/// Live exclusive handle following the module's pointer contract.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_curve_len(host: *mut Host) -> u32 {
    (*host)
        .curve
        .as_ref()
        .map_or(0, |c| c.values().len() as u32)
}
/// # Safety
/// Live exclusive handle. Writable storage expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_input(host: *mut Host) -> *mut f32 {
    (*host).input.as_mut_ptr()
}
/// # Safety
/// Live exclusive handle. Read-only storage expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_output(host: *mut Host) -> *const f32 {
    (*host).output.as_ptr()
}
/// # Safety
/// Prepared exclusive handle with finite initialized input for `frames`.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_process(host: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    let host = &mut *host;
    let Some(curve) = host.curve.as_ref() else {
        return 11;
    };
    if !host.input[..frames as usize].iter().all(|v| v.is_finite()) {
        return 2;
    }
    for i in 0..frames as usize {
        host.output[i] = if host.mode == 0 {
            curve.process(host.input[i])
        } else if host.mode == 1 {
            host.state.process(host.input[i], curve, &host.kernel)
        } else {
            host.state4.process(host.input[i], curve, &host.kernel)
        };
    }
    0
}
/// # Safety
/// Live exclusive handle following the module's pointer contract.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_reset(host: *mut Host) {
    (*host).state.reset();
    (*host).state4.reset();
}
/// # Safety
/// Live exclusive handle.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_latency(h: *mut Host) -> u32 {
    match (*h).mode {
        0 => 0,
        1 => Shaper2x::latency_frames() as u32,
        _ => Shaper4x::latency_frames() as u32,
    }
}
/// # Safety
/// Live exclusive handle. A biased curve can continue generating DC after this
/// finite input-history bound; the value is not a silence guarantee for it.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_tail(h: *mut Host) -> u32 {
    match (*h).mode {
        0 => 0,
        1 => Shaper2x::tail_frames() as u32,
        _ => Shaper4x::tail_frames() as u32,
    }
}
/// # Safety
/// Null or a live exclusive handle that has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn note_shaper_free(host: *mut Host) {
    if !host.is_null() {
        drop(Box::from_raw(host));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preparation_is_required_and_copies_its_input_before_rendering() {
        unsafe {
            assert!(note_shaper_new(1, 0).is_null());
            let baseline = note_shaper_live_handles();
            assert!(note_shaper_new(2, 3).is_null());
            assert!(note_shaper_preset(3, 0).is_null());
            let host = note_shaper_new(2, 0);
            let data = note_shaper_upload(host);
            assert_eq!(note_shaper_process(host, 1), 11);
            *data = -1.0;
            *data.add(1) = f32::NAN;
            assert_eq!(note_shaper_prepare(host), 2);
            *data.add(1) = 1.0;
            assert_eq!(note_shaper_prepare(host), 0);
            assert_eq!(note_shaper_prepare(host), 0);
            assert!(note_shaper_upload(host).is_null());
            *data = 100.0;
            let input = note_shaper_input(host);
            let output = note_shaper_output(host);
            *input = 0.5;
            assert_eq!(note_shaper_process(host, 2049), 8);
            assert_eq!(note_shaper_process(host, 1), 0);
            assert_eq!(*output, 0.5);
            assert_eq!(note_shaper_input(host), input);
            assert_eq!(note_shaper_output(host), output);
            assert_eq!(note_shaper_curve_len(host), 2);
            assert_eq!(*note_shaper_curve(host), -1.0);
            note_shaper_reset(host);
            note_shaper_free(host);
            assert_eq!(note_shaper_live_handles(), baseline);
        }
    }
}
