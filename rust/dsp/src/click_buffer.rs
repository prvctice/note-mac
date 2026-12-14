//! Control-thread compilation of one finite click into an anchored mono clip.
//!
//! This is an unwired website-host candidate. It uses the existing renderer for
//! every sample; the browser only copies PCM and owns BufferSource/Gain nodes.
//! Allocations happen here, never in an audio callback. A distant onset does not
//! allocate its leading silence. Full-buffer suspension equivalence is a
//! separate browser acceptance gate, not a property asserted by this module.
use crate::click::{ClickEngine, ClickId, ClickParams, Error, SOURCE_END};

pub const MAX_CLIP_FRAMES: usize = 65_536;

#[derive(Clone, Debug)]
pub struct ClickClip {
    pub sample_rate: f64,
    pub call_frame: u64,
    pub anchor_frame: u64,
    /// Preserve the original requested source-stop time, including a past stop.
    pub source_stop: f64,
    pub completion_frame: u64,
    pub samples: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompileError {
    Renderer(Error),
    FrameRange,
    ClipCapacity,
    Incomplete,
}
impl From<Error> for CompileError {
    fn from(value: Error) -> Self {
        Self::Renderer(value)
    }
}

/// Compile a source using its original call clock, without allocating silence
/// between that clock and a future onset. The anchor may contain one leading
/// silent sample; source eligibility and the sound itself still come
/// exclusively from ClickEngine. Hosts must independently prove their buffer
/// source's absolute-frame alignment and must not recapture a later call clock.
pub fn compile(
    sample_rate: f64,
    call_frame: u64,
    params: ClickParams,
) -> Result<ClickClip, CompileError> {
    // Validate rate before multiplying it, through the shared engine boundary.
    let _ = ClickEngine::<1>::at_frame(sample_rate, call_frame)?;
    if !params.at.is_finite() || params.at < 0.0 || !(params.at + SOURCE_END).is_finite() {
        return Err(Error::InvalidTime.into());
    }
    let requested_frame = params.at * sample_rate;
    if !requested_frame.is_finite() || requested_frame >= u64::MAX as f64 {
        return Err(CompileError::FrameRange);
    }
    let count = (SOURCE_END * sample_rate).ceil() + 4.0;
    if count > MAX_CLIP_FRAMES as f64 {
        return Err(CompileError::ClipCapacity);
    }
    let anchor_frame = call_frame.max(requested_frame.floor() as u64);
    let count = count as usize;
    if anchor_frame.checked_add(count as u64).is_none() {
        return Err(CompileError::FrameRange);
    }
    let mut engine = ClickEngine::<1>::at_frame(sample_rate, anchor_frame)?;
    engine.start_prepared(ClickId(1), params, call_frame)?;
    let mut samples = vec![0.0; count];
    let mut right = vec![0.0; count];
    engine.process(&mut samples, &mut right)?;
    let ended = engine.pop_ended().ok_or(CompileError::Incomplete)?;
    debug_assert_eq!(samples, right);
    debug_assert_eq!(engine.retained(), 0);
    Ok(ClickClip {
        sample_rate,
        call_frame,
        anchor_frame,
        source_stop: params.at + SOURCE_END,
        completion_frame: ended.frame,
        samples,
    })
}

// No imports or browser values in the native model. The scalar WASM boundary
// validates JavaScript's safe integer clock before allocating an owned clip.
#[cfg(any(target_arch = "wasm32", test))]
mod boundary {
    use super::*;
    #[no_mangle]
    pub extern "C" fn note_click_clip_version() -> u32 {
        1
    }
    #[no_mangle]
    pub extern "C" fn note_click_clip_new(
        rate: f64,
        call_frame: f64,
        at: f64,
        accent: u32,
    ) -> *mut ClickClip {
        if !call_frame.is_finite()
            || !(0.0..=9_007_199_254_740_991.0).contains(&call_frame)
            || call_frame.fract() != 0.0
            || accent > 1
        {
            return std::ptr::null_mut();
        }
        match compile(
            rate,
            call_frame as u64,
            ClickParams {
                at,
                accent: accent != 0,
            },
        ) {
            Ok(clip) if clip.anchor_frame <= 9_007_199_254_740_991 => Box::into_raw(Box::new(clip)),
            _ => std::ptr::null_mut(),
        }
    }
    /// # Safety
    /// Live exclusively owned clip; do not retain sample views after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_clip_field(clip: *const ClickClip, field: u32) -> f64 {
        let clip = &*clip;
        match field {
            0 => clip.anchor_frame as f64,
            1 => clip.samples.len() as f64,
            2 => clip.source_stop,
            3 => clip.completion_frame as f64,
            4 => clip.call_frame as f64,
            5 => clip.sample_rate,
            _ => f64::NAN,
        }
    }
    /// # Safety
    /// Live clip; returned view is read-only and invalid after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_clip_samples(clip: *const ClickClip) -> *const f32 {
        (*clip).samples.as_ptr()
    }
    /// # Safety
    /// An exclusively owned clip returned by new, freed once.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_clip_free(clip: *mut ClickClip) {
        if !clip.is_null() {
            drop(Box::from_raw(clip));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_exact_slices_of_shared_renderer() {
        for rate in [44_100.0, 48_000.0] {
            for call in [0, 512, 896, 1664, 4096] {
                for at in [
                    0.0,
                    0.002,
                    0.010013,
                    0.05,
                    0.12,
                    (call as f64 + 0.25) / rate,
                ] {
                    for accent in [false, true] {
                        let params = ClickParams { at, accent };
                        let clip = compile(rate, call, params).unwrap();
                        let mut engine = ClickEngine::<1>::at_frame(rate, call).unwrap();
                        engine.start(ClickId(1), params).unwrap();
                        let leading = (clip.anchor_frame - call) as usize;
                        let count = leading + clip.samples.len();
                        let mut left = vec![0.0; count];
                        let mut right = vec![0.0; count];
                        engine.process(&mut left, &mut right).unwrap();
                        assert!(left[..leading].iter().all(|sample| *sample == 0.0));
                        assert_eq!(clip.samples, left[leading..]);
                        assert_eq!(clip.completion_frame, engine.pop_ended().unwrap().frame);
                        assert_eq!(engine.retained(), 0);
                    }
                }
            }
        }
    }

    #[test]
    fn future_distance_does_not_allocate_leading_silence() {
        let clip = compile(
            48_000.0,
            512,
            ClickParams {
                at: 1_000_000.25,
                accent: true,
            },
        )
        .unwrap();
        assert_eq!(clip.anchor_frame, 48_000_012_000);
        assert_eq!(clip.samples.len(), 2884);
        assert!(clip.samples.iter().any(|value| *value != 0.0));
        let expired = compile(
            48_000.0,
            48_000,
            ClickParams {
                at: 0.0,
                accent: false,
            },
        )
        .unwrap();
        assert!(expired.samples.iter().all(|value| *value == 0.0));
        assert_eq!(expired.source_stop, 0.06);
        assert_eq!(expired.completion_frame, 48_000);
    }

    #[test]
    fn invalid_or_unbounded_compilation_fails_before_buffers() {
        let params = ClickParams {
            at: 0.1,
            accent: true,
        };
        assert_eq!(
            compile(0.0, 0, params).unwrap_err(),
            CompileError::Renderer(Error::InvalidRate)
        );
        assert_eq!(
            compile(48_000.0, 0, ClickParams { at: -1.0, ..params }).unwrap_err(),
            CompileError::Renderer(Error::InvalidTime)
        );
        assert_eq!(
            compile(
                48_000.0,
                0,
                ClickParams {
                    at: f64::MAX,
                    ..params
                }
            )
            .unwrap_err(),
            CompileError::FrameRange
        );
        assert_eq!(
            compile(2_000_000.0, 0, params).unwrap_err(),
            CompileError::ClipCapacity
        );
        assert_eq!(
            compile(48_000.0, u64::MAX, params).unwrap_err(),
            CompileError::FrameRange
        );
        assert!(boundary::note_click_clip_new(48_000.0, 0.5, 0.1, 0).is_null());
    }
}
