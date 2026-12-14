//! Ordinary-thread PCM retention. Full recording is explicit and bounded;
//! normal monitoring keeps a fixed recent window, with whole-stream counters.
use crate::render::{Pcm, BLOCK};
use std::collections::VecDeque;

pub const RECENT_FRAMES: usize = 2048;
pub struct CaptureBuffer {
    full: Vec<[f32; 2]>,
    recent: VecDeque<[f32; 2]>,
    limit: Option<usize>,
    observed: u64,
    /// Frames the recent window skipped over (blocks the renderer dropped).
    skipped: u64,
    peak: f64,
    sum: f64,
    fingerprint: u64,
}
impl CaptureBuffer {
    pub fn new(limit: Option<usize>) -> Result<Self, String> {
        let mut full = Vec::new();
        let mut recent = VecDeque::new();
        if let Some(limit) = limit {
            full.try_reserve_exact(limit)
                .map_err(|e| format!("Capture allocation: {e}"))?;
        } else {
            recent
                .try_reserve_exact(RECENT_FRAMES)
                .map_err(|e| format!("Monitor allocation: {e}"))?;
        }
        Ok(Self {
            full,
            recent,
            limit,
            observed: 0,
            skipped: 0,
            peak: 0.0,
            sum: 0.0,
            fingerprint: 0xcbf29ce484222325,
        })
    }
    pub fn push(&mut self, pcm: &Pcm) -> Result<(), String> {
        // The renderer drops blocks its ring cannot take (its reader
        // stalled; `Shared::capture_dropped`). The recent window only
        // follows the music, so it skips the gap and counts it; a full
        // recording must not be silently short, so it refuses it.
        if pcm.frame > self.observed && self.limit.is_none() {
            self.skipped += pcm.frame - self.observed;
            self.observed = pcm.frame;
        }
        if pcm.frame != self.observed {
            return Err("PCM capture has a gap or overlap.".into());
        }
        if pcm.len == 0 || pcm.len > BLOCK {
            return Err("Invalid PCM block length.".into());
        }
        let next = self
            .observed
            .checked_add(pcm.len as u64)
            .ok_or("PCM frame counter exhausted.")?;
        if self
            .limit
            .is_some_and(|limit| self.full.len() + pcm.len > limit)
        {
            return Err("PCM capture reached --max-seconds.".into());
        }
        if pcm.left[..pcm.len]
            .iter()
            .chain(&pcm.right[..pcm.len])
            .any(|s| !s.is_finite())
        {
            return Err("PCM capture contains nonfinite samples.".into());
        }
        for i in 0..pcm.len {
            let frame = [pcm.left[i], pcm.right[i]];
            for sample in frame {
                self.peak = self.peak.max(f64::from(sample.abs()));
                self.sum += f64::from(sample).powi(2);
                for byte in sample.to_le_bytes() {
                    self.fingerprint ^= u64::from(byte);
                    self.fingerprint = self.fingerprint.wrapping_mul(0x100000001b3);
                }
            }
            if self.limit.is_some() {
                self.full.push(frame);
            } else {
                if self.recent.len() == RECENT_FRAMES {
                    self.recent.pop_front();
                }
                self.recent.push_back(frame);
            }
        }
        self.observed = next;
        Ok(())
    }
    /// Every frame of a full recording (empty for the recent window).
    pub fn frames(&self) -> &[[f32; 2]] {
        &self.full
    }
    pub fn records_full_stream(&self) -> bool {
        self.limit.is_some()
    }
    pub fn skipped_frames(&self) -> u64 {
        self.skipped
    }
    pub fn observed_frames(&self) -> u64 {
        self.observed
    }
    pub fn retained_frames(&self) -> usize {
        if self.records_full_stream() {
            self.full.len()
        } else {
            self.recent.len()
        }
    }
    pub fn recent_peak(&self) -> f32 {
        let peak = |peak: f32, f: &[f32; 2]| peak.max(f[0].abs()).max(f[1].abs());
        if self.records_full_stream() {
            self.full.iter().rev().take(512).fold(0.0, peak)
        } else {
            self.recent.iter().rev().take(512).fold(0.0, peak)
        }
    }
    /// The website uses a 512-frame mono analyser tap: downmix, then RMS.
    /// This is an ordinary-thread view, never work in the audio callback.
    pub fn recent_mono_rms(&self) -> f32 {
        let energy = |sum: f64, frame: &[f32; 2]| {
            sum + ((f64::from(frame[0]) + f64::from(frame[1])) * 0.5).powi(2)
        };
        let sum = if self.records_full_stream() {
            self.full.iter().rev().take(512).fold(0.0, energy)
        } else {
            self.recent.iter().rev().take(512).fold(0.0, energy)
        };
        (sum / 512.0).sqrt() as f32
    }
    pub fn stats(&self) -> serde_json::Value {
        serde_json::json!({"retention":if self.records_full_stream(){"full"}else{"recent-window"},"observedFrames":self.observed,"skippedFrames":self.skipped,
            "retainedFrames":self.retained_frames(),"retainedStartFrame":self.observed-self.retained_frames() as u64,
            "peak":self.peak,"rms":(self.sum/(self.observed as f64*2.0).max(1.0)).sqrt(),"fnv1a64":format!("{:016x}",self.fingerprint)})
    }
    /// Only after callback ownership has ended; this is not a recording switch.
    pub(crate) fn take_samples(&mut self) -> Vec<[f32; 2]> {
        if self.records_full_stream() {
            std::mem::take(&mut self.full)
        } else {
            self.recent.drain(..).collect()
        }
    }
    #[cfg(test)]
    pub(crate) fn full_samples(&self) -> &[[f32; 2]] {
        &self.full
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pcm(frame: u64) -> Pcm {
        let mut p = Pcm {
            meters: None,
            frame,
            len: BLOCK,
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
        };
        for i in 0..BLOCK {
            p.left[i] = (frame + i as u64) as f32 * 0.00001;
            p.right[i] = -p.left[i];
        }
        p
    }
    #[test]
    fn rolling_monitor_is_bounded_and_preserves_exact_chronological_tail() {
        let mut recent = CaptureBuffer::new(None).unwrap();
        let capacity = recent.recent.capacity();
        let mut full = CaptureBuffer::new(Some(BLOCK * 100)).unwrap();
        for i in 0..100 {
            let p = pcm((i * BLOCK) as u64);
            recent.push(&p).unwrap();
            full.push(&p).unwrap();
        }
        assert_eq!(recent.observed_frames(), 25600);
        assert_eq!(recent.retained_frames(), RECENT_FRAMES);
        assert_eq!(recent.recent.capacity(), capacity);
        assert_eq!(recent.stats()["fnv1a64"], full.stats()["fnv1a64"]);
        assert_eq!(recent.stats()["rms"], full.stats()["rms"]);
        assert_eq!(recent.recent_peak(), full.recent_peak());
        assert_eq!(recent.recent_mono_rms(), 0.0); // Opposite stereo channels cancel.
        assert_eq!(recent.recent_mono_rms(), full.recent_mono_rms());
        let tail = recent.take_samples();
        assert_eq!(tail, &full.full[full.full.len() - RECENT_FRAMES..]);
    }
    /// The renderer dropped blocks its full ring could not take (the
    /// control thread stalled): the recent window follows the gap and
    /// counts it; a full recording (an audition, a bounce) still refuses
    /// it, so it is never silently short.
    #[test]
    fn a_gap_from_dropped_blocks_is_counted_in_the_window_and_refused_in_a_recording() {
        let mut recent = CaptureBuffer::new(None).unwrap();
        recent.push(&pcm(0)).unwrap();
        recent.push(&pcm(4 * BLOCK as u64)).unwrap();
        assert_eq!(recent.observed_frames(), 5 * BLOCK as u64);
        assert_eq!(recent.skipped_frames(), 3 * BLOCK as u64);
        assert!(recent.push(&pcm(0)).is_err(), "never backwards");
        let mut full = CaptureBuffer::new(Some(BLOCK * 10)).unwrap();
        full.push(&pcm(0)).unwrap();
        assert!(full.push(&pcm(4 * BLOCK as u64)).is_err());
        assert_eq!(full.skipped_frames(), 0);
    }
    #[test]
    fn recent_level_matches_a_512_frame_mono_analyser_window() {
        let mut capture = CaptureBuffer::new(None).unwrap();
        let mut block = pcm(0);
        block.left.fill(0.25);
        block.right.fill(0.25);
        capture.push(&block).unwrap();
        assert!((capture.recent_mono_rms() - 0.25 / (2.0f32).sqrt()).abs() < 1e-7);
        block.frame = BLOCK as u64;
        capture.push(&block).unwrap();
        assert_eq!(capture.recent_mono_rms(), 0.25);
    }
    #[test]
    fn invalid_or_oversized_blocks_do_not_commit_partial_capture() {
        let mut c = CaptureBuffer::new(Some(BLOCK)).unwrap();
        let mut p = pcm(0);
        p.left[3] = f32::NAN;
        assert!(c.push(&p).is_err());
        assert_eq!(c.observed_frames(), 0);
        assert_eq!(c.retained_frames(), 0);
        c.push(&pcm(0)).unwrap();
        assert!(c
            .push(&pcm(BLOCK as u64))
            .unwrap_err()
            .contains("max-seconds"));
        assert_eq!(c.observed_frames(), BLOCK as u64);
        assert!(c.push(&pcm(0)).unwrap_err().contains("gap or overlap"));
    }
}
