//! NOTE's MP3 add-on: LAME behind a small, stable C ABI.
//!
//! NOTE never links this library. It loads `libnote_mp3.dylib` at run time
//! from `NOTE.app/Contents/Frameworks/` (rust/native-audio/src/bounce/mp3.rs)
//! and calls only the functions below. Anyone may replace the dylib with
//! their own build of LAME behind the same ABI (LGPL: NOTICES.txt).
//!
//! ABI 1 (every function is `extern "C"`, no unwinding):
//!
//! - `uint32_t note_mp3_abi(void)`: 1.
//! - `const char *note_mp3_version(void)`: LAME's version, e.g. "4.0".
//! - `void *note_mp3_open(uint32_t rate, uint32_t channels, uint32_t kbps)`:
//!   a constant-bit-rate encoder for `rate` Hz float input (1 or 2
//!   channels), joint stereo, quality 2, with a Xing/LAME tag frame
//!   reserved at the start of the stream. NULL if the settings are refused.
//! - `int32_t note_mp3_encode_float(void *h, const float *left,
//!   const float *right, uint32_t frames, uint8_t *out, uint32_t cap)`:
//!   encodes `frames` samples per channel (-1.0..1.0; `right` is ignored
//!   for mono and may be NULL). Returns the bytes written to `out`, or a
//!   negative LAME error (-1: `out` too small; `cap` of
//!   `frames * 5 / 4 + 7200` always suffices).
//! - `int32_t note_mp3_flush(void *h, uint8_t *out, uint32_t cap)`: the
//!   stream's last frames (`cap` >= 7200), or a negative error.
//! - `uintptr_t note_mp3_lametag(void *h, uint8_t *out, uintptr_t cap)`:
//!   after the flush, the finished Xing/LAME tag frame, which replaces the
//!   stream's first frame (its exact length and gapless delay/padding).
//!   Returns its size; writes it only when `cap` is at least that.
//! - `void note_mp3_close(void *h)`.
use mp3lame_sys as lame;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;

/// The ABI this library speaks.
pub const ABI: u32 = 1;
/// LAME's speed/quality trade-off: 2 is its "high quality" setting.
const QUALITY: c_int = 2;

/// The output rate for an input rate: MPEG-1 Layer III's own rates pass
/// through; any other is resampled by LAME to 48 kHz.
fn output_rate(rate: u32) -> u32 {
    match rate {
        32_000 | 44_100 | 48_000 => rate,
        _ => 48_000,
    }
}
/// MPEG-1 Layer III's bit rates (kbps).
fn valid_kbps(kbps: u32) -> bool {
    matches!(
        kbps,
        32 | 40 | 48 | 56 | 64 | 80 | 96 | 112 | 128 | 160 | 192 | 224 | 256 | 320
    )
}

#[no_mangle]
pub extern "C" fn note_mp3_abi() -> u32 {
    ABI
}

#[no_mangle]
pub extern "C" fn note_mp3_version() -> *const c_char {
    // LAME's own static string ("4.0").
    unsafe { lame::get_lame_version() }
}

#[no_mangle]
pub extern "C" fn note_mp3_open(rate: u32, channels: u32, kbps: u32) -> *mut c_void {
    if !(8_000..=192_000).contains(&rate) || !matches!(channels, 1 | 2) || !valid_kbps(kbps) {
        return null_mut();
    }
    unsafe {
        let gf = lame::lame_init();
        if gf.is_null() {
            return null_mut();
        }
        let mode = if channels == 2 {
            lame::MPEG_mode::JOINT_STEREO
        } else {
            lame::MPEG_mode::MONO
        };
        let settings = [
            lame::lame_set_in_samplerate(gf, rate as c_int),
            lame::lame_set_out_samplerate(gf, output_rate(rate) as c_int),
            lame::lame_set_num_channels(gf, channels as c_int),
            lame::lame_set_mode(gf, mode),
            lame::lame_set_VBR(gf, lame::vbr_mode::vbr_off),
            lame::lame_set_brate(gf, kbps as c_int),
            lame::lame_set_quality(gf, QUALITY),
            // Reserve the first frame for the Xing/LAME tag (note_mp3_lametag).
            lame::lame_set_bWriteVbrTag(gf, 1),
        ];
        // No ID3 tags: the stream starts with the tag frame.
        lame::lame_set_write_id3tag_automatic(gf, 0);
        if settings.iter().any(|&status| status < 0) || lame::lame_init_params(gf) < 0 {
            lame::lame_close(gf);
            return null_mut();
        }
        gf.cast()
    }
}

/// # Safety
/// `h` from `note_mp3_open`; `left` (and `right` for stereo) hold `frames`
/// floats; `out` holds `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn note_mp3_encode_float(
    h: *mut c_void,
    left: *const f32,
    right: *const f32,
    frames: u32,
    out: *mut u8,
    cap: u32,
) -> i32 {
    if h.is_null()
        || left.is_null()
        || out.is_null()
        || frames > i32::MAX as u32
        || cap > i32::MAX as u32
    {
        return -3;
    }
    let gf: lame::lame_t = h.cast();
    // Mono reads `left` only; LAME wants a pointer either way.
    let right = if right.is_null() || lame::lame_get_num_channels(gf) == 1 {
        left
    } else {
        right
    };
    lame::lame_encode_buffer_ieee_float(gf, left, right, frames as c_int, out, cap as c_int)
}

/// # Safety
/// `h` from `note_mp3_open`; `out` holds `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn note_mp3_flush(h: *mut c_void, out: *mut u8, cap: u32) -> i32 {
    if h.is_null() || out.is_null() || cap > i32::MAX as u32 {
        return -3;
    }
    lame::lame_encode_flush(h.cast(), out, cap as c_int)
}

/// # Safety
/// `h` from `note_mp3_open`; `out` holds `cap` bytes (or is NULL with `cap` 0).
#[no_mangle]
pub unsafe extern "C" fn note_mp3_lametag(h: *mut c_void, out: *mut u8, cap: usize) -> usize {
    if h.is_null() {
        return 0;
    }
    let gf: lame::lame_t = h.cast();
    let size = lame::lame_get_lametag_frame(gf, null_mut(), 0);
    if out.is_null() || cap < size {
        return size;
    }
    lame::lame_get_lametag_frame(gf, out, cap)
}

/// # Safety
/// `h` from `note_mp3_open`, not used again.
#[no_mangle]
pub unsafe extern "C" fn note_mp3_close(h: *mut c_void) {
    if !h.is_null() {
        lame::lame_close(h.cast());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn speaks_abi_1_over_lame_4() {
        assert_eq!(note_mp3_abi(), 1);
        let version = unsafe { CStr::from_ptr(note_mp3_version()) }
            .to_str()
            .unwrap();
        assert!(version.starts_with("4.0"), "{version}");
    }

    #[test]
    fn refuses_settings_mpeg_cannot_carry() {
        assert!(note_mp3_open(48_000, 3, 320).is_null());
        assert!(note_mp3_open(48_000, 2, 330).is_null());
        assert!(note_mp3_open(4_000, 2, 320).is_null());
    }

    #[test]
    fn a_second_of_tone_is_320k_cbr_with_its_tag_frame() {
        let rate = 48_000u32;
        let h = note_mp3_open(rate, 2, 320);
        assert!(!h.is_null());
        let left: Vec<f32> = (0..rate)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5)
            .collect();
        let right = left.clone();
        let mut stream = Vec::new();
        let mut out = vec![0u8; rate as usize * 5 / 4 + 7200];
        unsafe {
            let n = note_mp3_encode_float(
                h,
                left.as_ptr(),
                right.as_ptr(),
                rate,
                out.as_mut_ptr(),
                out.len() as u32,
            );
            assert!(n >= 0, "{n}");
            stream.extend_from_slice(&out[..n as usize]);
            let n = note_mp3_flush(h, out.as_mut_ptr(), out.len() as u32);
            assert!(n >= 0, "{n}");
            stream.extend_from_slice(&out[..n as usize]);
            let size = note_mp3_lametag(h, std::ptr::null_mut(), 0);
            // 320 kbps at 48 kHz: 144 * 320000 / 48000 = 960 bytes a frame.
            assert_eq!(size, 960);
            let mut tag = vec![0u8; size];
            assert_eq!(note_mp3_lametag(h, tag.as_mut_ptr(), tag.len()), size);
            // The tag frame replaces the reserved first frame, the same size.
            assert_eq!(&stream[..2], &tag[..2]);
            stream[..size].copy_from_slice(&tag);
            note_mp3_close(h);
        }
        // MPEG-1 Layer III, no CRC, 320 kbps, 48 kHz.
        assert_eq!(stream[0], 0xFF);
        assert_eq!(stream[1], 0xFB);
        assert_eq!(stream[2] >> 4, 0b1110);
        assert_eq!((stream[2] >> 2) & 3, 0b01);
        // A CBR stream's tag is "Info" (32 bytes of side info after the header), then "LAME".
        assert_eq!(&stream[36..40], b"Info");
        assert!(stream[..960].windows(4).any(|w| w == b"LAME"));
        // One second: 41.67 frames of 1152 samples (+ the tag frame, delay and padding).
        let frames = stream.len() / 960;
        assert!((42..=45).contains(&frames), "{frames}");
    }
}
