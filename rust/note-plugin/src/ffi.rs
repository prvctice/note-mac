//! C ABI for the native wrapper. A non-null pointer denotes a live Player
//! returned by note_create. The host guarantees exclusive access per call,
//! deallocates exactly once, and supplies disjoint writable output buffers.
use super::*;

#[no_mangle]
pub extern "C" fn note_initial_instrument() -> u32 {
    catalog::STUDIO as u32
}
#[no_mangle]
pub extern "C" fn note_count() -> u32 {
    PATCHES.len() as u32
}
#[no_mangle]
pub extern "C" fn note_name(index: u32) -> *const c_char {
    PATCHES.get(index as usize).map_or(c"", |p| p.name).as_ptr()
}
#[no_mangle]
pub extern "C" fn note_label(index: u32, parameter: u32) -> *const c_char {
    PATCHES
        .get(index as usize)
        .and_then(|p| p.labels.get(parameter as usize))
        .copied()
        .unwrap_or(c"")
        .as_ptr()
}
#[no_mangle]
pub extern "C" fn note_default(index: u32, parameter: u32) -> f32 {
    PATCHES
        .get(index as usize)
        .and_then(|p| p.defaults.get(parameter as usize))
        .copied()
        .unwrap_or(0.5)
}
#[no_mangle]
pub extern "C" fn note_create(rate: f64) -> *mut Player {
    std::panic::catch_unwind(|| Player::new(rate).map(Box::new))
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), Box::into_raw)
}
/// # Safety
/// Must be null or a live handle, never used again.
#[no_mangle]
pub unsafe extern "C" fn note_destroy(player: *mut Player) {
    if !player.is_null() {
        drop(unsafe { Box::from_raw(player) });
    }
}
/// # Safety
/// The host owns the live handle for this call.
#[no_mangle]
pub unsafe extern "C" fn note_latency(player: *const Player) -> u32 {
    unsafe { player.as_ref() }.map_or(0, |p| p.latency)
}
/// # Safety
/// The host owns the live handle exclusively for this call.
#[no_mangle]
pub unsafe extern "C" fn note_reset(player: *mut Player) {
    if let Some(p) = unsafe { player.as_mut() } {
        p.reset();
    }
}
/// # Safety
/// The host owns the live handle exclusively for this call.
#[no_mangle]
pub unsafe extern "C" fn note_instrument(player: *mut Player, index: u32) {
    if let Some(p) = unsafe { player.as_mut() } {
        p.select(index as usize);
    }
}
/// # Safety
/// The host owns the live handle exclusively for this call.
#[no_mangle]
pub unsafe extern "C" fn note_controls(
    player: *mut Player,
    x: f32,
    y: f32,
    k1: f32,
    k2: f32,
    k3: f32,
) {
    if let Some(p) = unsafe { player.as_mut() } {
        p.controls([x, y, k1, k2, k3]);
    }
}
/// # Safety
/// The host owns the live handle exclusively for this call.
#[no_mangle]
pub unsafe extern "C" fn note_event(player: *mut Player, status: u8, a: u8, b: u8) {
    if let Some(p) = unsafe { player.as_mut() } {
        p.event(status, a, b);
    }
}
/// # Safety
/// The host owns the live handle exclusively. Both output buffers are
/// disjoint and writable for the given number of frames.
#[no_mangle]
pub unsafe extern "C" fn note_render(
    player: *mut Player,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) {
    if frames == 0 || left.is_null() || right.is_null() || left == right {
        return;
    }
    let l = unsafe { std::slice::from_raw_parts_mut(left, frames as usize) };
    let r = unsafe { std::slice::from_raw_parts_mut(right, frames as usize) };
    if let Some(p) = unsafe { player.as_mut() } {
        p.render(l, r);
    } else {
        l.fill(0.);
        r.fill(0.);
    }
}
