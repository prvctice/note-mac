//! Listen…: the export finishes, heard. An output-only route: what plays
//! here is added to the device's output after the renderer's own mix, so no
//! tap, take, send or export ever hears it. It follows the monitor (volume,
//! mute, blackout).
//!
//! Three excerpts of the same stretch of the song ([`Excerpts`]) play on
//! one clock: changing the feel while one plays carries on at the same
//! moment, crossfaded.
use crate::audio_input::{
    clip_channel, ClipControl, ClipHandle, ClipPlayer, PlayRequest, MAX_PULL, TRACKS,
};
use crate::bounce::Excerpts;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub type Result<T> = std::result::Result<T, String>;

/// Ordinary thread: makes the connected halves for a device at `rate`.
pub fn preview_channel(rate: u32) -> (PreviewControl, PreviewPlayer) {
    let (clips, player) = clip_channel(rate);
    let frame = Arc::new(AtomicU64::new(0));
    (
        PreviewControl {
            clips,
            frame: frame.clone(),
            rate,
            loaded: Vec::new(),
            frames: 0,
            playing: None,
            key: 0,
        },
        PreviewPlayer {
            clips: player,
            frame,
            buses: vec![[[0.0; 2]; MAX_PULL]; TRACKS].into_boxed_slice(),
            gain: 0.0,
        },
    )
}

/// The control side: loads the excerpts and says what plays.
pub struct PreviewControl {
    clips: ClipControl,
    frame: Arc<AtomicU64>,
    rate: u32,
    loaded: Vec<ClipHandle>,
    frames: u64,
    /// The excerpt sounding, the frame its start sits on, and its voice.
    playing: Option<(usize, u64, u64)>,
    key: u64,
}
impl PreviewControl {
    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Take these excerpts in place of any held.
    pub fn load(&mut self, excerpts: Excerpts) -> Result<()> {
        if excerpts.rate != self.rate {
            return Err("The audio output changed. Choose Listen… again.".into());
        }
        self.unload();
        self.frames = (excerpts.clips[0].len() / 2) as u64;
        for clip in excerpts.clips {
            self.loaded.push(self.clips.install(clip, 2)?);
        }
        Ok(())
    }
    /// Stop and give the excerpts' memory back.
    pub fn unload(&mut self) {
        self.stop();
        for handle in self.loaded.drain(..) {
            let _ = self.clips.unload(handle);
        }
        self.clips.collect();
    }
    pub fn loaded(&self) -> bool {
        !self.loaded.is_empty()
    }
    /// Sound excerpt `index`: from the top, or, while another sounds, from
    /// where that one is.
    pub fn play(&mut self, index: usize) -> Result<()> {
        let handle = *self.loaded.get(index).ok_or("Choose Listen… again.")?;
        let now = self.frame.load(Ordering::Acquire);
        let origin = match self.current() {
            Some((at, _, _)) if at == index => return Ok(()),
            Some((_, origin, key)) => {
                self.clips.stop(key, now)?;
                origin
            }
            None => now,
        };
        self.key += 1;
        self.clips.play(PlayRequest {
            key: self.key,
            handle,
            track: 0,
            origin_frame: origin as i64,
            start_frame: now,
            end_frame: origin + self.frames,
            fade_in: 0,
            shape: Default::default(),
        })?;
        self.playing = Some((index, origin, self.key));
        Ok(())
    }
    pub fn stop(&mut self) {
        if self.playing.take().is_some() {
            let _ = self.clips.stop_all(self.frame.load(Ordering::Acquire));
        }
    }
    fn current(&self) -> Option<(usize, u64, u64)> {
        let now = self.frame.load(Ordering::Acquire);
        self.playing
            .filter(|&(_, origin, _)| now < origin + self.frames)
    }
    /// The excerpt sounding now (none once it has played out).
    pub fn playing(&self) -> Option<usize> {
        self.current().map(|(index, _, _)| index)
    }
    /// Free what the player has handed back.
    pub fn collect(&mut self) {
        self.clips.collect();
    }
}

/// The callback side. [`Self::render`] never allocates, frees or locks.
pub struct PreviewPlayer {
    clips: ClipPlayer,
    frame: Arc<AtomicU64>,
    buses: Box<[[[f32; 2]; MAX_PULL]]>,
    /// The monitor level applied to the last block.
    gain: f32,
}
impl PreviewPlayer {
    /// The next `frames` (at most [`MAX_PULL`]) at the monitor `level`, or
    /// `None` when nothing sounds (the output is then left as it is).
    pub fn render(&mut self, frames: usize, level: f32) -> Option<&[[f32; 2]]> {
        let frames = frames.min(MAX_PULL);
        let start = self.frame.load(Ordering::Relaxed);
        let mut used = [false; TRACKS];
        let Ok(buses) = <&mut [[[f32; 2]; MAX_PULL]; TRACKS]>::try_from(&mut *self.buses) else {
            return None;
        };
        self.clips.render(start, frames, buses, &mut used);
        self.frame.store(start + frames as u64, Ordering::Release);
        let from = std::mem::replace(&mut self.gain, level);
        if !used[0] {
            return None;
        }
        let bus = &mut buses[0][..frames];
        for (i, frame) in bus.iter_mut().enumerate() {
            let gain = from + (level - from) * (i + 1) as f32 / frames as f32;
            *frame = frame.map(|v| v * gain);
        }
        Some(bus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excerpts(rate: u32) -> Excerpts {
        let clip = |value: f32| vec![value; 48_000 * 2].into_boxed_slice();
        Excerpts {
            rate,
            clips: [clip(0.1), clip(0.2), clip(0.4)],
        }
    }

    #[test]
    fn a_change_of_feel_keeps_the_place_and_stop_is_silence() {
        let (mut control, mut player) = preview_channel(48_000);
        assert!(player.render(256, 1.0).is_none());
        control.load(excerpts(48_000)).unwrap();
        assert!(control.play(3).is_err());
        control.play(0).unwrap();
        player.render(4096, 0.5);
        let block = player.render(4096, 0.5).unwrap();
        assert!((block[4000][0] - 0.05).abs() < 1e-6, "at the monitor level");
        control.play(2).unwrap();
        assert_eq!(control.playing(), Some(2));
        let block = player.render(4096, 1.0).unwrap();
        assert!(
            (block[4000][1] - 0.4 * (0.5 + 0.5 * 4001.0 / 4096.0)).abs() < 1e-3,
            "{}",
            block[4000][1]
        );
        // 48000 frames from the first Play, whichever excerpt is sounding.
        for _ in 0..9 {
            player.render(4096, 1.0);
        }
        assert_eq!(control.playing(), None);
        assert!(player.render(4096, 1.0).is_none());
        control.play(1).unwrap();
        player.render(512, 1.0);
        control.stop();
        player.render(512, 1.0);
        assert!(player.render(512, 1.0).is_none());
        assert_eq!(control.playing(), None);
        control.unload();
        player.render(512, 1.0);
        control.collect();
        assert!(!control.loaded());
    }

    #[test]
    fn excerpts_for_another_device_rate_are_refused() {
        let (mut control, _player) = preview_channel(44_100);
        assert!(control.load(excerpts(48_000)).is_err());
    }
}
