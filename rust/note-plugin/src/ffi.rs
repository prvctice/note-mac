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
    glide: f32,
) {
    if let Some(p) = unsafe { player.as_mut() } {
        p.controls([x, y, k1, k2, k3, glide]);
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

// Loaded instruments. None of these belong on the audio thread.

fn report(error: *mut c_char, capacity: u32, message: &str) {
    if error.is_null() || capacity == 0 {
        return;
    }
    let mut n = message.len().min(capacity as usize - 1);
    while !message.is_char_boundary(n) {
        n -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast::<u8>(), n);
        *error.add(n) = 0;
    }
}
/// The bytes of a `.noteinstrument`, or null with `error` filled.
///
/// # Safety
/// `bytes` is readable for `length`, `error` writable for `capacity`.
#[no_mangle]
pub unsafe extern "C" fn note_source_open(
    bytes: *const u8,
    length: u64,
    error: *mut c_char,
    capacity: u32,
) -> *mut Source {
    if bytes.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length as usize) };
    match std::panic::catch_unwind(|| Source::open(bytes)) {
        Ok(Ok(source)) => Box::into_raw(Box::new(source)),
        Ok(Err(message)) => {
            report(error, capacity, &message);
            std::ptr::null_mut()
        }
        Err(_) => {
            report(error, capacity, "The file could not be read.");
            std::ptr::null_mut()
        }
    }
}
/// # Safety
/// Must be null or a live source, never used again.
#[no_mangle]
pub unsafe extern "C" fn note_source_destroy(source: *mut Source) {
    if !source.is_null() {
        drop(unsafe { Box::from_raw(source) });
    }
}
macro_rules! source_text {
    ($name:ident, $field:ident) => {
        /// # Safety
        /// A live source; the text lasts as long as it does.
        #[no_mangle]
        pub unsafe extern "C" fn $name(source: *const Source) -> *const c_char {
            unsafe { source.as_ref() }.map_or(c"".as_ptr(), |s| s.$field.as_ptr())
        }
    };
}
source_text!(note_source_id, id);
source_text!(note_source_name, name);
source_text!(note_source_hash, hash);
/// # Safety
/// A live source; the text lasts as long as it does.
#[no_mangle]
pub unsafe extern "C" fn note_source_label(source: *const Source, control: u32) -> *const c_char {
    unsafe { source.as_ref() }
        .and_then(|s| s.labels.get(control as usize))
        .map_or(c"".as_ptr(), |l| l.as_ptr())
}
/// # Safety
/// Null or a live source.
#[no_mangle]
pub unsafe extern "C" fn note_source_default(source: *const Source, control: u32) -> f32 {
    unsafe { source.as_ref() }
        .and_then(|s| s.defaults.get(control as usize))
        .copied()
        .unwrap_or(0.5)
}
/// An engine with `source` in the loaded seat (none when null). Null when
/// the rate or the instrument cannot be prepared.
///
/// # Safety
/// Null or a live source.
#[no_mangle]
pub unsafe extern "C" fn note_create_loaded(rate: f64, source: *const Source) -> *mut Player {
    let source = unsafe { source.as_ref() };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Player::build(rate, source).map(Box::new)
    }))
    .ok()
    .flatten()
    .map_or(std::ptr::null_mut(), Box::into_raw)
}

pub struct Bytes(Vec<u8>);
/// The library's instruments, one `id\tname\n` line each.
#[no_mangle]
pub extern "C" fn note_library_list() -> *mut Bytes {
    let text: String = std::panic::catch_unwind(loaded::library)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, name)| format!("{id}\t{name}\n"))
        .collect();
    Box::into_raw(Box::new(Bytes(text.into_bytes())))
}
/// The library instrument `id` as a `.noteinstrument`, or null with `error`.
///
/// # Safety
/// `id` is a C string, `error` writable for `capacity`.
#[no_mangle]
pub unsafe extern "C" fn note_library_pack(
    id: *const c_char,
    error: *mut c_char,
    capacity: u32,
) -> *mut Bytes {
    if id.is_null() {
        return std::ptr::null_mut();
    }
    let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy();
    match std::panic::catch_unwind(|| loaded::pack(&id)) {
        Ok(Ok(bytes)) => Box::into_raw(Box::new(Bytes(bytes))),
        Ok(Err(message)) => {
            report(error, capacity, &message);
            std::ptr::null_mut()
        }
        Err(_) => std::ptr::null_mut(),
    }
}
/// # Safety
/// Null or live bytes.
#[no_mangle]
pub unsafe extern "C" fn note_bytes_data(bytes: *const Bytes) -> *const u8 {
    unsafe { bytes.as_ref() }.map_or(std::ptr::null(), |b| b.0.as_ptr())
}
/// # Safety
/// Null or live bytes.
#[no_mangle]
pub unsafe extern "C" fn note_bytes_size(bytes: *const Bytes) -> u64 {
    unsafe { bytes.as_ref() }.map_or(0, |b| b.0.len() as u64)
}
/// # Safety
/// Null or live bytes, never used again.
#[no_mangle]
pub unsafe extern "C" fn note_bytes_destroy(bytes: *mut Bytes) {
    if !bytes.is_null() {
        drop(unsafe { Box::from_raw(bytes) });
    }
}
