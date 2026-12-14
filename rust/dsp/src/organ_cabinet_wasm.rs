//! Isolated proof ABI. No shipped website backend is selected by these exports.
use crate::organ_cabinet::{Cabinet, Chorus, Speed};
const CAPACITY: usize = 2048;
pub struct Host {
    cabinet: Cabinet,
    input: [f32; CAPACITY],
    left: [f32; CAPACITY],
    right: [f32; CAPACITY],
}
#[no_mangle]
pub extern "C" fn note_organ_cabinet_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_organ_cabinet_new(
    rate: f64,
    frame: u32,
    speed: u32,
    chorus: u32,
) -> *mut Host {
    let (Some(speed), Some(chorus)) = (Speed::from_code(speed), Chorus::from_code(chorus)) else {
        return std::ptr::null_mut();
    };
    let Ok(cabinet) = Cabinet::new(rate, frame as u64, speed, chorus) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Host {
        cabinet,
        input: [0.0; CAPACITY],
        left: [0.0; CAPACITY],
        right: [0.0; CAPACITY],
    }))
}
/// # Safety
/// Live exclusive handle, used once per free; no overlapping control/process.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_free(h: *mut Host) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}
/// # Safety
/// Live exclusive handle; returned buffer expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_input(h: *mut Host) -> *mut f32 {
    (*h).input.as_mut_ptr()
}
/// # Safety
/// Live exclusive handle; returned buffer expires on free.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_output(h: *mut Host, channel: u32) -> *const f32 {
    match channel {
        0 => (*h).left.as_ptr(),
        1 => (*h).right.as_ptr(),
        _ => std::ptr::null(),
    }
}
/// # Safety
/// Live exclusive handle; no overlapping render/control calls.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_speed(h: *mut Host, speed: u32) -> u32 {
    let Some(speed) = Speed::from_code(speed) else {
        return 2;
    };
    if (*h).cabinet.set_speed(speed).is_ok() {
        0
    } else {
        2
    }
}
/// # Safety
/// Live exclusive handle; no overlapping render/control calls.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_chorus(h: *mut Host, chorus: u32) -> u32 {
    let Some(chorus) = Chorus::from_code(chorus) else {
        return 2;
    };
    if (*h).cabinet.set_chorus(chorus).is_ok() {
        0
    } else {
        2
    }
}
/// # Safety
/// Live exclusive handle with initialized finite input; length <= 2048.
#[no_mangle]
pub unsafe extern "C" fn note_organ_cabinet_process(h: *mut Host, length: u32) -> u32 {
    let h = &mut *h;
    let n = length as usize;
    if n > CAPACITY {
        return 2;
    }
    if h.cabinet
        .process(&h.input[..n], &mut h.left[..n], &mut h.right[..n])
        .is_ok()
    {
        0
    } else {
        2
    }
}
