//! Exclusive scalar proof handle for the shared compressor; no app activation.
//! A live handle and its fixed scratch have one owner. Calls cannot overlap;
//! pointers expire at free, and input/output ranges must not alias host state.
use crate::compressor::{Compressor, Parameters};
use std::sync::atomic::{AtomicU32, Ordering};
const CAPACITY: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Host {
    compressor: Compressor,
    input: [f32; CAPACITY * 2],
    output: [f32; CAPACITY * 2],
}
fn parameters(threshold: f64, knee: f64, ratio: f64, attack: f64, release: f64) -> Parameters {
    Parameters {
        threshold: threshold as f32,
        knee: knee as f32,
        ratio: ratio as f32,
        attack: attack as f32,
        release: release as f32,
    }
}
#[no_mangle]
pub extern "C" fn note_compressor_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_compressor_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_compressor_new(
    rate: f64,
    threshold: f64,
    knee: f64,
    ratio: f64,
    attack: f64,
    release: f64,
) -> *mut Host {
    let Ok(compressor) = Compressor::new(rate, parameters(threshold, knee, ratio, attack, release))
    else {
        return std::ptr::null_mut();
    };
    let host = Box::into_raw(Box::new(Host {
        compressor,
        input: [0.0; CAPACITY * 2],
        output: [0.0; CAPACITY * 2],
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    host
}
/// # Safety
/// Exclusively owned live host under the module's pointer contract.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_set(
    host: *mut Host,
    threshold: f64,
    knee: f64,
    ratio: f64,
    attack: f64,
    release: f64,
) -> u32 {
    match (*host)
        .compressor
        .set_parameters(parameters(threshold, knee, ratio, attack, release))
    {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Exclusively owned live host; returned interleaved stereo scratch expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_input(host: *mut Host) -> *mut f32 {
    (*host).input.as_mut_ptr()
}
/// # Safety
/// Exclusively owned live host; returned read-only interleaved stereo scratch expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_output(host: *mut Host) -> *const f32 {
    (*host).output.as_ptr()
}
/// # Safety
/// Exclusively owned live host with initialized finite input frames.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_process(host: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    if !(&(*host).input)[..frames as usize * 2]
        .iter()
        .all(|s| s.is_finite())
    {
        return 2;
    }
    for i in 0..frames as usize {
        let output = (*host)
            .compressor
            .process([(*host).input[i * 2], (*host).input[i * 2 + 1]]);
        (*host).output[i * 2] = output[0];
        (*host).output[i * 2 + 1] = output[1];
    }
    0
}
/// # Safety
/// Exclusively owned live host.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_reduction(host: *mut Host) -> f64 {
    f64::from((*host).compressor.reduction())
}
/// # Safety
/// Exclusively owned live host.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_frame(host: *mut Host) -> f64 {
    (*host).compressor.frame() as f64
}
/// # Safety
/// Exclusively owned live host.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_latency(host: *mut Host) -> u32 {
    (*host).compressor.latency_frames() as u32
}
/// # Safety
/// Exclusively owned live host.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_reset(host: *mut Host) {
    (*host).compressor.reset();
}
/// # Safety
/// Null or an exclusively owned live handle which has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn note_compressor_free(host: *mut Host) {
    if !host.is_null() {
        drop(Box::from_raw(host));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejected_input_and_parameters_are_atomic_and_handle_scratch_stays_fixed() {
        unsafe {
            let baseline = note_compressor_live_handles();
            assert!(note_compressor_new(0.0, -14.0, 12.0, 2.0, 0.025, 0.2).is_null());
            let h = note_compressor_new(48000.0, -14.0, 12.0, 2.0, 0.025, 0.2);
            assert!(!h.is_null());
            let input = note_compressor_input(h);
            let output = note_compressor_output(h);
            assert_eq!(note_compressor_set(h, f64::NAN, 12.0, 2.0, 0.025, 0.2), 2);
            assert_eq!(note_compressor_process(h, 2049), 8);
            *input = f32::NAN;
            assert_eq!(note_compressor_process(h, 1), 2);
            assert_eq!(note_compressor_frame(h), 0.0);
            *input = 1.0;
            assert_eq!(note_compressor_process(h, 1), 0);
            assert_eq!(note_compressor_frame(h), 1.0);
            assert_eq!(note_compressor_latency(h), 288);
            assert_eq!(note_compressor_input(h), input);
            assert_eq!(note_compressor_output(h), output);
            note_compressor_reset(h);
            assert_eq!(note_compressor_frame(h), 0.0);
            note_compressor_free(h);
            note_compressor_free(std::ptr::null_mut());
            assert_eq!(note_compressor_live_handles(), baseline);
        }
    }
}
