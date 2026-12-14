//! Prepared mono/stereo PCM and an allocation-free, one-shot sample source.
//! Decoding, resource admission and storage ownership stay off the render path.
//! The caller must retain the same immutable PCM resource for this cursor's life.
mod target;
use crate::{source_frame, Error};
use target::Target;

pub const MAX_FRAMES: usize = 8_000_000;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub rate: f64,
    pub frames: usize,
    pub channels: usize,
}

#[cfg(test)]
mod suspended_cursor_tests {
    use super::*;
    #[test]
    fn a_suspended_batch_keeps_pcm_position_but_not_an_old_absolute_stop_clock() {
        let pcm = Pcm::new(
            8000.0,
            (0..1024)
                .map(|i| i as f32 / 2048.0)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            None,
        )
        .unwrap();
        let mut a = Source::new(pcm.info(), 8000.0, 0, Config::default()).unwrap();
        let mut b = a;
        let mut left = [0.0; 128];
        let mut right = left;
        a.process(&pcm, &mut left, &mut right).unwrap();
        b.process(&pcm, &mut left, &mut right).unwrap();
        let position = a.position;
        a.resume_suspended_frame(256);
        assert_eq!(a.position, position);
        let mut expected = [0.0; 128];
        let mut expected_right = expected;
        a.process(&pcm, &mut left, &mut right).unwrap();
        b.process(&pcm, &mut expected, &mut expected_right).unwrap();
        assert_eq!(left, expected);
        assert_eq!(right, expected_right);
        assert_eq!(a.position, b.position);
        a.stop(0.05).unwrap();
        a.process(&pcm, &mut left, &mut right).unwrap();
        assert_eq!(a.ended_frame(), Some(400));
        assert!(left[16..].iter().all(|x| *x == 0.0));
    }
}
pub struct Pcm {
    info: Info,
    left: Box<[f32]>,
    right: Option<Box<[f32]>>,
    onset: f64,
}
/// [`Pcm::onset`]: the first frame within 5 % of the opening peak.
fn onset(rate: f64, left: &[f32], right: Option<&[f32]>) -> f64 {
    let n = left.len().min((rate * 0.5) as usize).max(1);
    let level = |i: usize| left[i].abs().max(right.map_or(0.0, |r| r[i].abs()));
    let peak = (0..n).map(level).fold(0.0f32, f32::max);
    if peak <= 0.0 {
        return 0.0;
    }
    (0..n).find(|&i| level(i) >= 0.05 * peak).unwrap_or(0) as f64 / rate
}
impl Pcm {
    /// Preparation only. The owned buffers cannot be mutated during playback.
    pub fn new(rate: f64, left: Box<[f32]>, right: Option<Box<[f32]>>) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        if left.is_empty()
            || left.len() > MAX_FRAMES
            || right.as_ref().is_some_and(|r| r.len() != left.len())
            || !left
                .iter()
                .chain(right.iter().flat_map(|r| r.iter()))
                .all(|v| v.is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        let onset = onset(rate, &left, right.as_deref());
        Ok(Self {
            info: Info {
                rate,
                frames: left.len(),
                channels: if right.is_some() { 2 } else { 1 },
            },
            left,
            right,
            onset,
        })
    }
    pub fn info(&self) -> Info {
        self.info
    }
    /// Seconds from the recording's start to its attack: the first frame
    /// whose level reaches 5 % of the peak of the first half second (both
    /// channels). Measured once, at preparation. A sampled voice that
    /// aligns its layers starts each recording just before this.
    pub fn onset(&self) -> f64 {
        self.onset
    }
    pub fn channel(&self, index: usize) -> Option<&[f32]> {
        match index {
            0 => Some(&self.left),
            1 => self.right.as_deref(),
            _ => None,
        }
    }
    fn sample(&self, index: usize, fraction: f64) -> [f32; 2] {
        let at = |data: &[f32]| {
            let a = data[index] as f64;
            if index + 1 == data.len() && index > 0 {
                (a + (a - data[index - 1] as f64) * fraction) as f32
            } else {
                ((1.0 - fraction) * a + fraction * data[(index + 1).min(data.len() - 1)] as f64)
                    as f32
            }
        };
        let left = at(&self.left);
        [left, self.right.as_ref().map_or(left, |data| at(data))]
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub start: f64,
    pub offset: f64,
    pub playback_rate: f64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            start: 0.0,
            offset: 0.0,
            playback_rate: 1.0,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Source {
    info: Info,
    render_rate: f64,
    frame: u64,
    start_frame: u64,
    start_offset: f64,
    position: f64,
    base_rate: f32,
    detune: Target,
    rate: f64,
    started: bool,
    stop_frame: u64,
    ended: Option<u64>,
}
impl Source {
    pub fn new(info: Info, render_rate: f64, frame: u64, config: Config) -> Result<Self, Error> {
        if ![info.rate, render_rate]
            .into_iter()
            .all(|v| v.is_finite() && (8000.0..=384000.0).contains(&v))
        {
            return Err(Error::InvalidSampleRate);
        }
        if info.frames == 0
            || info.frames > MAX_FRAMES
            || !(1..=2).contains(&info.channels)
            || ![config.start, config.offset, config.playback_rate]
                .into_iter()
                .all(f64::is_finite)
            || config.offset < 0.0
            || config.playback_rate < 0.0
            || !(config.playback_rate as f32).is_finite()
            || config.start * render_rate >= u64::MAX as f64
        {
            return Err(Error::InvalidParameter);
        }
        if config.start < frame as f64 / render_rate {
            return Err(Error::StartInPast);
        }
        let start_frame = source_frame(config.start, render_rate);
        let base_rate = config.playback_rate as f32;
        let offset = config.offset.min(info.frames as f64 / info.rate) * info.rate;
        // A unity-rate, zero-detune source snaps its grain offset to a sample.
        let position = if base_rate == 1.0 {
            ((offset * 1024.0).round() / 1024.0).round()
        } else {
            offset
        };
        Ok(Self {
            info,
            render_rate,
            frame,
            start_frame,
            start_offset: config.start * render_rate - start_frame as f64,
            position,
            base_rate,
            detune: Target::new(),
            rate: 0.0,
            started: false,
            stop_frame: u64::MAX,
            ended: None,
        })
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub(crate) fn resume_suspended_frame(&mut self, frame: u64) {
        // Absolute stop/detune times remain authoritative; the unpulled gap
        // consumes neither recorded PCM nor an extra detune recurrence.
        self.frame = frame;
    }
    pub fn ended_frame(&self) -> Option<u64> {
        self.ended
    }
    /// The original source's detune parameter is k-rate. No note-release policy
    /// lives here; shared voice control decides which source effects to issue.
    pub fn detune(&mut self, cents: f64, tau: f64) -> Result<(), Error> {
        if ![cents, tau].into_iter().all(f64::is_finite)
            || !(cents as f32).is_finite()
            || tau <= 0.0
            || !(tau as f32).is_finite()
            || tau as f32 == 0.0
        {
            return Err(Error::InvalidParameter);
        }
        if self.ended.is_none() {
            self.detune.set(cents, self.frame, tau, self.render_rate)?;
        }
        Ok(())
    }
    pub fn stop(&mut self, at: f64) -> Result<(), Error> {
        if !at.is_finite() || at < 0.0 || at * self.render_rate >= u64::MAX as f64 {
            return Err(Error::InvalidParameter);
        }
        if self.ended.is_none() {
            self.stop_frame = source_frame(at, self.render_rate);
        }
        Ok(())
    }
    pub fn process(&mut self, pcm: &Pcm, left: &mut [f32], right: &mut [f32]) -> Result<(), Error> {
        if left.len() != right.len() {
            return Err(Error::UnequalChannels);
        }
        if pcm.info != self.info || self.frame.checked_add(left.len() as u64).is_none() {
            return Err(Error::InvalidParameter);
        }
        for (left, right) in left.iter_mut().zip(right.iter_mut()) {
            let sample = self.next(pcm);
            *left = sample[0];
            *right = sample[1];
            self.frame += 1;
        }
        Ok(())
    }
    fn next(&mut self, pcm: &Pcm) -> [f32; 2] {
        if self.ended.is_some() {
            return [0.0; 2];
        }
        if self.frame >= self.stop_frame {
            self.ended = Some(self.frame);
            return [0.0; 2];
        }
        if self.frame < self.start_frame {
            return [0.0; 2];
        }
        if !self.started || self.frame.is_multiple_of(128) {
            self.rate = ((self.info.rate / self.render_rate)
                * self.base_rate as f64
                * 2.0_f64.powf(
                    self.detune.value(self.frame / 128 * 128, self.render_rate) as f64 / 1200.0,
                ))
            .min(1024.0);
        }
        if self.frame == self.start_frame && self.start_offset > 0.0 {
            return [0.0; 2];
        }
        if !self.started {
            self.position += if self.start_offset > 0.0 {
                (1.0 - self.start_offset) * self.rate
            } else {
                -self.start_offset * self.rate
            };
            self.started = true;
        }
        if self.position >= self.info.frames as f64 {
            self.ended = Some(self.frame);
            return [0.0; 2];
        }
        let index = self.position as usize;
        let result = pcm.sample(index, self.position - index as f64);
        self.position += self.rate;
        if self.position >= self.info.frames as f64 {
            self.ended = Some(self.frame + 1);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pcm() -> Pcm {
        Pcm::new(
            48000.0,
            vec![0.0, 0.25, 0.5, 0.75].into_boxed_slice(),
            Some(vec![-0.5, -0.25, 0.0, 0.25].into_boxed_slice()),
        )
        .unwrap()
    }
    #[test]
    fn pre_onset_retargets_preserve_the_frozen_96khz_quantum_boundary_samples() {
        let mut seed = 421i32;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for i in 0..4097 {
            for channel in 0..2 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let value = (f64::from(seed) / 2147483648.0) * 0.08
                    + (i as f64 * if channel == 0 { 0.071 } else { 0.037 }).sin() * 0.3;
                if channel == 0 {
                    left.push(value as f32);
                } else {
                    right.push(value as f32);
                }
            }
        }
        let pcm = Pcm::new(
            96000.0,
            left.into_boxed_slice(),
            Some(right.into_boxed_slice()),
        )
        .unwrap();
        let mut source = Source::new(
            pcm.info(),
            96000.0,
            0,
            Config {
                start: 0.010013,
                offset: 0.004,
                playback_rate: 2.0_f64.powf(1.0 / 12.0),
            },
        )
        .unwrap();
        let frozen = [
            (962, [0.23252091, 0.35074827]),
            (963, [0.16398288, 0.26588055]),
            (1024, [0.18194352, -0.290162]),
            (2048, [0.25484112, 0.039096422]),
            (4471, [0.2813783, 0.22923236]),
        ];
        for frame in 0..5000 {
            match frame {
                128 => source.detune(150.0, 0.025).unwrap(),
                384 => source.detune(-100.0, 0.025).unwrap(),
                768 => source.detune(0.0, 0.025).unwrap(),
                _ => {}
            }
            let mut l = [0.0];
            let mut r = [0.0];
            source.process(&pcm, &mut l, &mut r).unwrap();
            if let Some((_, expected)) = frozen.iter().find(|(at, _)| *at == frame) {
                assert!((l[0] - expected[0]).abs() < 0.000002);
                assert!((r[0] - expected[1]).abs() < 0.000002);
            }
        }
        assert_eq!(source.ended_frame(), Some(4472));
    }
    #[test]
    fn stereo_cursor_keeps_channels_offset_natural_end_and_stop_final() {
        let pcm = pcm();
        let mut source = Source::new(
            pcm.info(),
            48000.0,
            0,
            Config {
                offset: 1.0 / 48000.0,
                ..Default::default()
            },
        )
        .unwrap();
        let mut l = [0.0; 5];
        let mut r = l;
        source.process(&pcm, &mut l, &mut r).unwrap();
        assert_eq!(l, [0.25, 0.5, 0.75, 0.0, 0.0]);
        assert_eq!(r, [-0.25, 0.0, 0.25, 0.0, 0.0]);
        assert_eq!(source.ended_frame(), Some(3));
        source.stop(10.0).unwrap();
        source.detune(100.0, 0.025).unwrap();
        source.process(&pcm, &mut l, &mut r).unwrap();
        assert_eq!(l, [0.0; 5]);
        assert_eq!(source.ended_frame(), Some(3));
    }
    #[test]
    fn last_fractional_sample_extrapolates_and_mono_upmixes() {
        let pcm = Pcm::new(48000.0, vec![0.0, 0.5].into_boxed_slice(), None).unwrap();
        let mut source = Source::new(
            pcm.info(),
            48000.0,
            0,
            Config {
                playback_rate: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
        let mut l = [0.0; 5];
        let mut r = l;
        source.process(&pcm, &mut l, &mut r).unwrap();
        assert_eq!(l, [0.0, 0.25, 0.5, 0.75, 0.0]);
        assert_eq!(l, r);
        assert_eq!(source.ended_frame(), Some(4));
    }
    #[test]
    fn invalid_resources_and_commands_do_not_advance_or_mutate_output() {
        assert!(Pcm::new(0.0, vec![0.0].into_boxed_slice(), None).is_err());
        assert!(Pcm::new(48000.0, vec![f32::NAN].into_boxed_slice(), None).is_err());
        assert!(Pcm::new(
            48000.0,
            vec![0.0].into_boxed_slice(),
            Some(vec![0.0; 2].into_boxed_slice())
        )
        .is_err());
        let pcm = pcm();
        let mut source = Source::new(pcm.info(), 48000.0, 0, Config::default()).unwrap();
        let mut l = [123.0; 2];
        let mut r = [456.0; 1];
        assert!(source.process(&pcm, &mut l, &mut r).is_err());
        assert_eq!(source.frame(), 0);
        assert_eq!(l, [123.0; 2]);
        assert!(source.stop(f64::NAN).is_err());
        assert!(source.detune(0.0, 0.0).is_err());
        let mut r = [456.0; 2];
        source.process(&pcm, &mut l, &mut r).unwrap();
        assert_eq!(l, [0.0, 0.25]);
    }
    #[test]
    fn scheduled_stop_can_be_extended_before_completion_but_never_revives_an_ended_source() {
        let pcm = pcm();
        let mut source = Source::new(
            pcm.info(),
            48000.0,
            0,
            Config {
                start: 8.0 / 48000.0,
                ..Default::default()
            },
        )
        .unwrap();
        source.stop(1.0 / 48000.0).unwrap();
        source.stop(10.0 / 48000.0).unwrap();
        let mut l = [0.0; 16];
        let mut r = l;
        source.process(&pcm, &mut l, &mut r).unwrap();
        assert_eq!(&l[8..12], &[0.0, 0.25, 0.0, 0.0]);
        assert_eq!(source.ended_frame(), Some(10));
    }
}
