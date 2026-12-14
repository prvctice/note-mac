//! Isolated scalar proof boundary for the shared mono filter. Pointer ownership
//! follows the existing DSP ABI: live exclusive handles, one free, no use after
//! free and no overlapping calls. Each channel needs its own filter state.
use crate::biquad::{Biquad, Coefficients, Kind};
const CAPACITY: usize = 2048;
pub struct Host {
    filter: Biquad,
    rate: f64,
    input: [f32; CAPACITY],
    output: [f32; CAPACITY],
}
#[no_mangle]
pub extern "C" fn note_biquad_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_biquad_new(
    kind: u32,
    rate: f64,
    frequency: f64,
    q: f64,
    gain: f64,
) -> *mut Host {
    let Some(kind) = Kind::from_code(kind) else {
        return std::ptr::null_mut();
    };
    let Ok(coefficients) = Coefficients::new(kind, rate, frequency, q, gain) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Host {
        filter: Biquad::new(coefficients),
        rate,
        input: [0.0; CAPACITY],
        output: [0.0; CAPACITY],
    }))
}
/// # Safety
/// Live exclusively owned host following the module's pointer contract.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_set(
    host: *mut Host,
    kind: u32,
    frequency: f64,
    q: f64,
    gain: f64,
) -> u32 {
    let Some(kind) = Kind::from_code(kind) else {
        return 3;
    };
    let Ok(coefficients) = Coefficients::new(kind, (*host).rate, frequency, q, gain) else {
        return 2;
    };
    (*host).filter.retune(coefficients);
    0
}
/// # Safety
/// Live exclusively owned host; returned storage expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_input(host: *mut Host) -> *mut f32 {
    (*host).input.as_mut_ptr()
}
/// # Safety
/// Live exclusively owned host; returned storage expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_output(host: *mut Host) -> *const f32 {
    (*host).output.as_ptr()
}
/// # Safety
/// Live exclusively owned host with initialized finite input samples.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_process(host: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    for i in 0..frames as usize {
        (*host).output[i] = (*host).filter.process((*host).input[i]);
    }
    0
}
/// # Safety
/// Live exclusively owned host following the module's pointer contract.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_reset(host: *mut Host) {
    (*host).filter.reset();
}
/// # Safety
/// Null or an exclusively owned live handle that has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn note_biquad_free(host: *mut Host) {
    if !host.is_null() {
        drop(Box::from_raw(host));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scalar_filter_retains_storage_and_rejects_commands_without_mutation() {
        unsafe {
            assert!(note_biquad_new(6, 48000.0, 800.0, 1.0, 0.0).is_null());
            assert!(note_biquad_new(0, 0.0, 800.0, 1.0, 0.0).is_null());
            let host = note_biquad_new(0, 48000.0, 800.0, 0.6, 0.0);
            assert!(!host.is_null());
            let input = note_biquad_input(host);
            let output = note_biquad_output(host);
            *input = 1.0;
            assert_eq!(note_biquad_process(host, 1), 0);
            let mut expected = (*host).filter;
            assert_eq!(note_biquad_set(host, 0, f64::NAN, 1.0, 0.0), 2);
            assert_eq!(note_biquad_set(host, 6, 800.0, 1.0, 0.0), 3);
            assert_eq!(note_biquad_process(host, 2049), 8);
            *input = 0.0;
            assert_eq!(note_biquad_process(host, 1), 0);
            assert_eq!(*output, expected.process(0.0));
            assert_eq!(note_biquad_input(host), input);
            assert_eq!(note_biquad_output(host), output);
            note_biquad_reset(host);
            assert_eq!(note_biquad_process(host, 1), 0);
            assert_eq!(*output, 0.0);
            note_biquad_free(host);
        }
    }
}
