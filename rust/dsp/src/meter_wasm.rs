//! Exclusive prepared bridge for the shared analyser window. Process/read and
//! enable do not allocate or move input/output views. Never alias a live host.
use crate::meter::Meter;
use std::sync::atomic::{AtomicU32, Ordering};
const CAPACITY: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Host {
    meter: Meter,
    input: Box<[f32]>,
    output: [f64; 2],
}
#[no_mangle]
pub extern "C" fn note_meter_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_meter_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_meter_new() -> *mut Host {
    let h = Box::into_raw(Box::new(Host {
        meter: Meter::default(),
        input: vec![0.0; CAPACITY * 2].into_boxed_slice(),
        output: [f64::NEG_INFINITY; 2],
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    h
}
/// # Safety
/// Exclusively owned live host.
#[no_mangle]
pub unsafe extern "C" fn note_meter_enable(h: *mut Host) {
    (*h).meter.enable();
}
/// # Safety
/// Live host; borrowed storage must not overlap any processing call.
#[no_mangle]
pub unsafe extern "C" fn note_meter_input(h: *mut Host) -> *mut f32 {
    (*h).input.as_mut_ptr()
}
/// # Safety
/// Live host. Exactly `frames * 2` initialized finite input values; no aliases.
#[no_mangle]
pub unsafe extern "C" fn note_meter_process(h: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 2;
    }
    let h = &mut *h;
    let samples = &h.input[..frames as usize * 2];
    if !samples.iter().all(|v| v.is_finite()) {
        return 2;
    }
    for s in samples.as_chunks::<2>().0 {
        h.meter.process(*s);
    }
    0
}
/// # Safety
/// Exclusively owned live host. Returns peak/rms dBFS in two borrowed f64s.
#[no_mangle]
pub unsafe extern "C" fn note_meter_read(h: *mut Host) -> *const f64 {
    let h = &mut *h;
    let r = h.meter.read();
    h.output = [r.peak, r.rms];
    h.output.as_ptr()
}
/// # Safety
/// Live host from new, freed once with no borrowed views remaining.
#[no_mangle]
pub unsafe extern "C" fn note_meter_free(h: *mut Host) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejected_frames_do_not_partially_update_history_or_move_views() {
        unsafe {
            let h = note_meter_new();
            let input = note_meter_input(h);
            note_meter_enable(h);
            *input = 0.5;
            *input.add(1) = 0.25;
            assert_eq!(note_meter_process(h, 1), 0);
            let output = note_meter_read(h);
            let before = [*output, *output.add(1)];
            assert_eq!(note_meter_process(h, 2049), 2);
            *input.add(99) = f32::NAN;
            assert_eq!(note_meter_process(h, 128), 2);
            assert_eq!(note_meter_read(h), output);
            assert_eq!(note_meter_input(h), input);
            assert_eq!([*output, *output.add(1)], before);
            note_meter_free(h);
            assert_eq!(note_meter_live_handles(), 0);
        }
    }
}
