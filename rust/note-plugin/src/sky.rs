//! The editor owns one sky per open UI. All calls, including note edges,
//! run on the UI thread. The shared held-note registry may grow on a press.
//! Nothing in this module touches the audio processor or the audio thread.
use crate::constellation_voices::{Pose, VoiceBank, FRAME_LEN, VOICE_COUNT, VOICE_STRIDE};

const SKY_STRIDE: usize = 13;
const SKY_LEN: usize = SKY_STRIDE * VOICE_COUNT;
const _: () = assert!(SKY_LEN == 208);

pub struct Sky(VoiceBank);

#[no_mangle]
pub extern "C" fn note_sky_create() -> *mut Sky {
    Box::into_raw(Box::new(Sky(VoiceBank::new())))
}

/// # Safety
/// The handle must be null or a live sky, never used again.
#[no_mangle]
pub unsafe extern "C" fn note_sky_destroy(sky: *mut Sky) {
    if !sky.is_null() {
        drop(unsafe { Box::from_raw(sky) });
    }
}

/// # Safety
/// The editor owns this live sky exclusively during the call.
#[no_mangle]
pub unsafe extern "C" fn note_sky_on(sky: *mut Sky, note: i32, velocity: f32, time: f64, yaw: f64) {
    let Some(sky) = (unsafe { sky.as_mut() }) else {
        return;
    };
    if !(0..=127).contains(&note)
        || !velocity.is_finite()
        || !(time as f32).is_finite()
        || !yaw.is_finite()
    {
        return;
    }
    if velocity <= 0.0 {
        sky.0.note_off(note.into(), time);
        return;
    }
    sky.0.note_on(
        note.into(),
        velocity.into(),
        Pose {
            time,
            yaw,
            shell_spin: [0.; 3],
        },
    );
}

/// # Safety
/// The editor owns this live sky exclusively during the call.
#[no_mangle]
pub unsafe extern "C" fn note_sky_off(sky: *mut Sky, note: i32, time: f64) {
    if let Some(sky) = unsafe { sky.as_mut() } {
        if (0..=127).contains(&note) && (time as f32).is_finite() {
            sky.0.note_off(note.into(), time);
        }
    }
}

/// Read the same packed fields as NOTE, excluding shell spin, band and
/// the registry trailer. No global scene handle or shared output buffer.
///
/// # Safety
/// The editor owns the live sky for this call. A non-null destination
/// must point to 208 writable floats, disjoint from the sky.
#[no_mangle]
pub unsafe extern "C" fn note_sky_frame(sky: *const Sky, dst: *mut f32) {
    if dst.is_null() {
        return;
    }
    let out = unsafe { std::slice::from_raw_parts_mut(dst, SKY_LEN) };
    let Some(sky) = (unsafe { sky.as_ref() }) else {
        out.fill(0.);
        return;
    };
    let mut frame = [0.; FRAME_LEN];
    sky.0.write_frame(&mut frame);
    let (voices, _trailer) = frame.as_chunks::<VOICE_STRIDE>();
    let (rows, _) = out.as_chunks_mut::<SKY_STRIDE>();
    for (voice, row) in voices.iter().zip(rows) {
        for (sample, value) in row.iter_mut().zip(voice) {
            *sample = *value as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_voices_follow_note_edges_independently() {
        let a = note_sky_create();
        let b = note_sky_create();
        let mut frame = [f32::NAN; SKY_LEN + 1];
        unsafe {
            note_sky_on(a, 60, 0.75, 1.25, 0.5);
            note_sky_frame(a, frame.as_mut_ptr());
            assert!(frame[..SKY_LEN].iter().all(|x| x.is_finite()));
            assert!(frame[SKY_LEN].is_nan(), "keep the host buffer boundary");
            let dir_len = frame[..3].iter().map(|x| x * x).sum::<f32>();
            assert!((dir_len - 1.).abs() < 1e-6);
            assert_eq!(frame[3], 1.25);
            assert!(frame[4] > 1e6);
            assert!(frame[5] > 0. && frame[12] > 0.);
            assert_eq!(frame[SKY_STRIDE + 5], 0.);
            note_sky_frame(b, frame.as_mut_ptr());
            assert_eq!(frame[5], 0.);
            note_sky_off(a, 60, 2.5);
            note_sky_frame(a, frame.as_mut_ptr());
            assert_eq!(frame[4], 2.5);
            note_sky_destroy(a);
            note_sky_on(b, 72, 1., 3., 0.);
            note_sky_on(b, 72, 0., 4., 0.);
            note_sky_frame(b, frame.as_mut_ptr());
            assert_eq!(&frame[3..=4], &[3., 4.]);
            note_sky_destroy(b);
        }
    }

    #[test]
    fn packed_frame_uses_bank_order_with_no_shell_fields() {
        let sky = note_sky_create();
        let mut frame = [0.; SKY_LEN];
        unsafe {
            for note in 36..=52 {
                note_sky_on(sky, note, 1., note as f64, 0.);
            }
            note_sky_off(sky, 36, 55.);
            note_sky_frame(sky, frame.as_mut_ptr());
            assert_eq!(frame[3], 52.);
            assert!(frame[4] > 1e6, "reused slot belongs to the latest key");
            for slot in 1..VOICE_COUNT {
                assert_eq!(frame[slot * SKY_STRIDE + 3], (36 + slot) as f32);
            }
            note_sky_destroy(sky);
        }
    }
}
