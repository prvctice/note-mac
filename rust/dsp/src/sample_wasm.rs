//! Isolated sample-source proof ABI. Upload and immutable snapshot preparation
//! happen before processing; this does not select a website synthesis backend.
use crate::sample::{Config, Info, Pcm, Source, MAX_FRAMES};
use std::sync::atomic::{AtomicU32, Ordering};
const BLOCK: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
pub struct Host {
    upload: Box<[f32]>,
    pcm: Option<Pcm>,
    source: Source,
    info: Info,
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}
#[no_mangle]
pub extern "C" fn note_sample_source_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_sample_source_live() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_sample_source_new(
    render_rate: f64,
    buffer_rate: f64,
    frames: u32,
    channels: u32,
    current_frame: f64,
    start: f64,
    offset: f64,
    playback_rate: f64,
) -> *mut Host {
    if frames == 0
        || frames as usize > MAX_FRAMES
        || !(1..=2).contains(&channels)
        || !current_frame.is_finite()
        || !(0.0..=9_007_199_254_740_991.0).contains(&current_frame)
        || current_frame.fract() != 0.0
    {
        return std::ptr::null_mut();
    }
    let info = Info {
        rate: buffer_rate,
        frames: frames as usize,
        channels: channels as usize,
    };
    let Ok(source) = Source::new(
        info,
        render_rate,
        current_frame as u64,
        Config {
            start,
            offset,
            playback_rate,
        },
    ) else {
        return std::ptr::null_mut();
    };
    let host = Box::new(Host {
        upload: vec![0.0; frames as usize * channels as usize].into_boxed_slice(),
        pcm: None,
        source,
        info,
        left: [0.0; BLOCK],
        right: [0.0; BLOCK],
    });
    LIVE.fetch_add(1, Ordering::Relaxed);
    Box::into_raw(host)
}
/// # Safety
/// `host` must be a live exclusively owned handle. Upload is writable before
/// prepare; later mutations cannot change the retained immutable PCM snapshot.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_upload(host: *mut Host) -> *mut f32 {
    (*host).upload.as_mut_ptr()
}
/// # Safety
/// Live exclusively owned handle; preparation can succeed only once.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_prepare(host: *mut Host) -> i32 {
    let h = &mut *host;
    if h.pcm.is_some() {
        return -1;
    }
    let left = h.upload[..h.info.frames].to_vec().into_boxed_slice();
    let right =
        (h.info.channels == 2).then(|| h.upload[h.info.frames..].to_vec().into_boxed_slice());
    match Pcm::new(h.info.rate, left, right) {
        Ok(pcm) => {
            h.pcm = Some(pcm);
            0
        }
        Err(_) => -1,
    }
}
/// # Safety
/// Live exclusively owned handle. Processing does not allocate or grow memory.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_process(host: *mut Host, frames: u32) -> i32 {
    let h = &mut *host;
    if frames as usize > BLOCK {
        return -1;
    }
    let Some(pcm) = &h.pcm else {
        return -1;
    };
    if h.source
        .process(
            pcm,
            &mut h.left[..frames as usize],
            &mut h.right[..frames as usize],
        )
        .is_ok()
    {
        0
    } else {
        -1
    }
}
/// # Safety
/// Live handle; returned output view remains owned by it and is invalid on free.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_output(host: *const Host, channel: u32) -> *const f32 {
    match channel {
        0 => (*host).left.as_ptr(),
        1 => (*host).right.as_ptr(),
        _ => std::ptr::null(),
    }
}
/// # Safety
/// Live exclusively owned handle.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_detune(host: *mut Host, cents: f64, tau: f64) -> i32 {
    if (*host).source.detune(cents, tau).is_ok() {
        0
    } else {
        -1
    }
}
/// # Safety
/// Live exclusively owned handle.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_stop(host: *mut Host, at: f64) -> i32 {
    if (*host).source.stop(at).is_ok() {
        0
    } else {
        -1
    }
}
/// # Safety
/// Live handle.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_field(host: *const Host, field: u32) -> f64 {
    let h = &*host;
    match field {
        0 => h.source.frame() as f64,
        1 => h.source.ended_frame().map_or(f64::NAN, |f| f as f64),
        2 => h.info.frames as f64,
        3 => h.info.channels as f64,
        4 => h.info.rate,
        _ => f64::NAN,
    }
}
/// # Safety
/// Exclusively owned live handle; free exactly once and retain no output view.
#[no_mangle]
pub unsafe extern "C" fn note_sample_source_free(host: *mut Host) {
    if !host.is_null() {
        drop(Box::from_raw(host));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abi_preparation_is_immutable_and_failed_calls_preserve_cursor_and_ownership() {
        unsafe {
            assert!(note_sample_source_new(48000.0, 48000.0, 0, 1, 0.0, 0.0, 0.0, 1.0).is_null());
            assert!(note_sample_source_new(48000.0, 48000.0, 4, 3, 0.0, 0.0, 0.0, 1.0).is_null());
            assert!(note_sample_source_new(48000.0, 48000.0, 4, 1, 0.5, 0.0, 0.0, 1.0).is_null());
            let h = note_sample_source_new(48000.0, 48000.0, 4, 2, 0.0, 0.0, 0.0, 1.0);
            assert!(!h.is_null());
            assert_eq!(note_sample_source_live(), 1);
            assert_eq!(note_sample_source_process(h, 1), -1);
            assert_eq!(note_sample_source_field(h, 0), 0.0);
            let upload = std::slice::from_raw_parts_mut(note_sample_source_upload(h), 8);
            upload.copy_from_slice(&[0.25, 0.5, 0.75, 0.0, -0.5, -0.25, 0.0, 0.25]);
            upload[0] = f32::NAN;
            assert_eq!(note_sample_source_prepare(h), -1);
            upload[0] = 0.25;
            assert_eq!(note_sample_source_prepare(h), 0);
            upload.fill(999.0);
            assert_eq!(note_sample_source_prepare(h), -1);
            assert_eq!(note_sample_source_process(h, 2049), -1);
            assert_eq!(note_sample_source_field(h, 0), 0.0);
            assert_eq!(note_sample_source_stop(h, f64::NAN), -1);
            assert_eq!(note_sample_source_detune(h, 0.0, 0.0), -1);
            assert_eq!(note_sample_source_process(h, 1), 0);
            assert_eq!(*note_sample_source_output(h, 0), 0.25);
            assert_eq!(*note_sample_source_output(h, 1), -0.5);
            assert!(note_sample_source_output(h, 2).is_null());
            note_sample_source_free(h);
            assert_eq!(note_sample_source_live(), 0);
        }
    }
}
