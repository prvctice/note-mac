//! Exclusive engineering handle; the application supplies shared mixer policy.
//! Calls cannot overlap. Scratch pointers are stable until the handle is freed.
use crate::{
    biquad::Kind,
    strip::{Band, Field, Parameters, Specification, Strip},
};
use std::sync::atomic::{AtomicU32, Ordering};
const CAPACITY: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Host {
    strip: Strip,
    input: [f32; CAPACITY * 2],
    output: [f32; CAPACITY * 2],
}
#[no_mangle]
pub extern "C" fn note_strip_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_strip_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_strip_new(
    rate: f64,
    pan: u32,
    low_hz: f64,
    mid_hz: f64,
    mid_q: f64,
    high_hz: f64,
) -> *mut Host {
    if pan > 1 {
        return std::ptr::null_mut();
    }
    let specification = Specification {
        bands: [
            Band {
                kind: Kind::Lowshelf,
                frequency: low_hz,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                frequency: mid_hz,
                q: mid_q,
            },
            Band {
                kind: Kind::Highshelf,
                frequency: high_hz,
                q: 1.0,
            },
        ],
        pan: pan != 0,
    };
    let Ok(strip) = Strip::new(rate, specification, Parameters::default()) else {
        return std::ptr::null_mut();
    };
    let h = Box::into_raw(Box::new(Host {
        strip,
        input: [0.0; CAPACITY * 2],
        output: [0.0; CAPACITY * 2],
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    h
}
/// # Safety
/// Live exclusive host, before any samples have been processed.
#[no_mangle]
pub unsafe extern "C" fn note_strip_initial(
    h: *mut Host,
    gain: f64,
    pan: f64,
    low: f64,
    mid: f64,
    high: f64,
) -> u32 {
    match (*h).strip.initialize(Parameters {
        gain,
        pan,
        eq: [low, mid, high],
        cut: 0.0,
    }) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive host. Rejected updates leave all current state unchanged.
#[no_mangle]
pub unsafe extern "C" fn note_strip_target(h: *mut Host, field: u32, value: f64, tau: f64) -> u32 {
    let Some(field) = Field::from_code(field) else {
        return 2;
    };
    match (*h).strip.set_target(field, value, tau) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive host; returned writable interleaved stereo scratch expires at free.
#[no_mangle]
pub unsafe extern "C" fn note_strip_input(h: *mut Host) -> *mut f32 {
    (*h).input.as_mut_ptr()
}
/// # Safety
/// Live exclusive host; returned read-only interleaved stereo scratch expires at free.
#[no_mangle]
pub unsafe extern "C" fn note_strip_output(h: *mut Host) -> *const f32 {
    (*h).output.as_ptr()
}
/// # Safety
/// Live exclusive host with initialized input. The entire batch is validated
/// before rendering, so rejected input cannot partially advance live histories.
#[no_mangle]
pub unsafe extern "C" fn note_strip_process(h: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    if !(&(*h).input)[..frames as usize * 2]
        .iter()
        .all(|s| s.is_finite())
    {
        return 2;
    }
    for i in 0..frames as usize {
        let pair = (*h)
            .strip
            .process([(*h).input[i * 2], (*h).input[i * 2 + 1]]);
        (*h).output[i * 2] = pair[0];
        (*h).output[i * 2 + 1] = pair[1];
    }
    0
}
/// # Safety
/// Live exclusive host.
#[no_mangle]
pub unsafe extern "C" fn note_strip_frame(h: *mut Host) -> f64 {
    (*h).strip.frame() as f64
}
/// # Safety
/// Null or a live exclusive handle which has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn note_strip_free(h: *mut Host) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_batches_and_controls_are_atomic_and_scratch_does_not_move() {
        unsafe {
            let baseline = note_strip_live_handles();
            assert!(note_strip_new(0.0, 1, 120.0, 1000.0, 0.8, 6000.0).is_null());
            assert!(note_strip_new(48000.0, 2, 120.0, 1000.0, 0.8, 6000.0).is_null());
            let h = note_strip_new(48000.0, 1, 120.0, 1000.0, 0.8, 6000.0);
            assert!(!h.is_null());
            let input = note_strip_input(h);
            let output = note_strip_output(h);
            assert_eq!(note_strip_initial(h, 0.7, 0.4, 6.0, -3.0, 1.0), 0);
            let before = (*h).strip.requested();
            assert_eq!(note_strip_target(h, 5, 1.0, 0.007), 2);
            assert_eq!(note_strip_target(h, 0, -1.0, 0.007), 2);
            assert_eq!(note_strip_target(h, 2, f64::NAN, 0.007), 2);
            assert_eq!(note_strip_process(h, 2049), 8);
            *input = 0.2;
            *input.add(2) = f32::NAN;
            assert_eq!(note_strip_process(h, 2), 2);
            assert_eq!(note_strip_frame(h), 0.0);
            assert_eq!((*h).strip.requested(), before);
            *input.add(2) = 0.4;
            assert_eq!(note_strip_process(h, 2), 0);
            assert_eq!(note_strip_frame(h), 2.0);
            assert_eq!(note_strip_initial(h, 1.0, 0.0, 0.0, 0.0, 0.0), 2);
            assert_eq!(note_strip_input(h), input);
            assert_eq!(note_strip_output(h), output);
            note_strip_free(h);
            note_strip_free(std::ptr::null_mut());
            assert_eq!(note_strip_live_handles(), baseline);
        }
    }
}
