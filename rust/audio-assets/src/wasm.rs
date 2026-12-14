//! Isolated preparation ABI. A handle belongs to one non-audio host thread;
//! calls never overlap. Output views are read-only and live until free.
use crate::{decode_flac, Error, MAX_ENCODED_BYTES};
use note_dsp::sample::Pcm;
use std::sync::atomic::{AtomicUsize, Ordering};
static LIVE: AtomicUsize = AtomicUsize::new(0);
pub struct Host {
    encoded: Box<[u8]>,
    pcm: Option<Pcm>,
}
#[no_mangle]
pub extern "C" fn note_asset_abi_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_asset_preparations() -> u32 {
    crate::cache::PREPARATIONS as u32
}
#[no_mangle]
pub extern "C" fn note_asset_max_encoded_bytes() -> u32 {
    MAX_ENCODED_BYTES as u32
}
#[no_mangle]
pub extern "C" fn note_asset_live() -> usize {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_asset_new(bytes: usize) -> *mut Host {
    if bytes == 0 || bytes > MAX_ENCODED_BYTES {
        return std::ptr::null_mut();
    }
    let host = Box::new(Host {
        encoded: vec![0; bytes].into_boxed_slice(),
        pcm: None,
    });
    LIVE.fetch_add(1, Ordering::Relaxed);
    Box::into_raw(host)
}
/// # Safety
/// Live exclusive handle, not retained after free. Input scratch is writable.
#[no_mangle]
pub unsafe extern "C" fn note_asset_input(host: *mut Host) -> *mut u8 {
    (*host).encoded.as_mut_ptr()
}
/// # Safety
/// Live exclusive handle on a preparation thread, before a successful decode.
#[no_mangle]
pub unsafe extern "C" fn note_asset_decode(host: *mut Host, rate: f64) -> u32 {
    let h = &mut *host;
    if h.pcm.is_some() {
        return 8;
    }
    match decode_flac(&h.encoded, rate) {
        Ok(pcm) => {
            h.pcm = Some(pcm);
            0
        }
        Err(e) => match e {
            Error::EncodedSize => 1,
            Error::Metadata => 2,
            Error::UnsupportedFormat => 3,
            Error::Capacity => 4,
            Error::SampleRate => 5,
            Error::Decode(_) => 6,
            Error::Pcm(_) => 7,
        },
    }
}
/// # Safety
/// Live exclusive handle. Returns zero until successfully decoded.
#[no_mangle]
pub unsafe extern "C" fn note_asset_frames(host: *const Host) -> usize {
    (*host).pcm.as_ref().map_or(0, |p| p.info().frames)
}
/// # Safety
/// Live exclusive handle. Returns zero until successfully decoded.
#[no_mangle]
pub unsafe extern "C" fn note_asset_channels(host: *const Host) -> usize {
    (*host).pcm.as_ref().map_or(0, |p| p.info().channels)
}
/// # Safety
/// Live exclusive handle. The returned channel is read-only, valid until free.
#[no_mangle]
pub unsafe extern "C" fn note_asset_channel(host: *const Host, channel: usize) -> *const f32 {
    (*host)
        .pcm
        .as_ref()
        .and_then(|p| p.channel(channel))
        .map_or(std::ptr::null(), |c| c.as_ptr())
}
/// # Safety
/// Live exclusive handle; free exactly once outside the audio callback. All
/// previously returned views become invalid.
#[no_mangle]
pub unsafe extern "C" fn note_asset_free(host: *mut Host) {
    drop(Box::from_raw(host));
    LIVE.fetch_sub(1, Ordering::Relaxed);
}
