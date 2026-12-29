//! Rendering a prepared bounce: pulls the way a device callback does, a
//! fixed pre-roll, Play, then the song and its ring-out into a sink.
use super::{Bounce, Rendered, Result, Span, CAP_FADE_SECONDS, SILENCE_DBFS, TAIL_HOLD_SECONDS};
use crate::render::BLOCK;
use note_core::looper::{self, Command};
use std::sync::atomic::Ordering;

/// Rendered (and discarded) between preparation and Play: mixer glides,
/// warmed chains and the sound fields' first values settle first.
const PREROLL_SECONDS: f64 = 0.5;
/// The bounce pulls this much audio between host pumps: well inside the
/// Looper's 100 ms look-ahead, so every note and clip is scheduled as
/// early as a live session schedules it.
const PULL_SECONDS: f64 = 512.0 / 48000.0;
/// The simulated host clock (like a real mach clock, never 0).
const EPOCH_NS: u64 = 5_000_000_000;

impl Bounce {
    /// Render `frames` (whole blocks) the way a device callback does, then
    /// pump the host at the rendered time. Returns the frames captured.
    pub(crate) fn pull(&mut self, frames: usize) -> Result<Vec<[f32; 2]>> {
        self.stopped()?;
        let frames = frames.div_ceil(BLOCK) * BLOCK;
        if self.output.len() < frames * 2 {
            self.output.resize(frames * 2, 0.0);
        }
        let callback = EPOCH_NS + (self.frame as f64 * 1e9 / f64::from(self.rate)).round() as u64;
        self.renderer.output_to_device_at(
            &mut self.output[..frames * 2],
            2,
            Some((callback, callback)),
        );
        self.frame += frames as u64;
        self.fault()?;
        self.host.pump(self.frame as f64 / f64::from(self.rate))?;
        self.fault()?;
        if let Some(film) = self.film.as_mut() {
            film.collect();
        }
        Ok(self.host.capture.take_samples())
    }
    /// Press Play (from beat 0, not looping) at the current frame; where
    /// the song then sits at the `pre_master` tap.
    pub(crate) fn play(&mut self) -> Result<Span> {
        let at = self.frame;
        self.host.loop_command(Command::Play)?;
        // What Play sends on the host's next pump (the song's beat grid for
        // tempo-synced chains) goes with it now, ahead of the next render
        // whatever the pull, rather than one pull later.
        self.host.pump(at as f64 / f64::from(self.rate))?;
        let state = self
            .host
            .snapshot()
            .looper
            .ok_or("No bounce arrangement.")?;
        if state.state.state != looper::Mode::Playing {
            return Err("The song did not start playing.".into());
        }
        let rate = f64::from(self.rate);
        // Beat 0 sounds the Looper's lead after Play, and reaches the tap
        // after the mixer's (aligned) latency.
        let beat0 = ((at as f64 / rate + note_core::transport::TIMING[2]) * rate).round() as u64;
        let latency = self
            .host
            .port
            .shared
            .monitor_latency
            .load(Ordering::Acquire);
        let skip = (self.from_beat.unwrap_or(0.0) * 60.0 / self.tempo * rate).round() as u64;
        let start = beat0 + latency + skip;
        if let Some(film) = self.film.as_mut() {
            film.play(beat0);
        }
        let song = (self.beats * 60.0 / self.tempo * rate).round() as u64;
        Ok(Span {
            start,
            end: beat0 + latency + song,
        })
    }
    /// The pre-roll, in pulls of `pull` frames (discarded).
    pub(crate) fn preroll(&mut self, pull: usize) -> Result<()> {
        // Whole blocks, the same frame whatever the pull: Play's frame (and
        // with it every running chain's state there) is the song's own.
        let end =
            ((PREROLL_SECONDS * f64::from(self.rate)) as u64).div_ceil(BLOCK as u64) * BLOCK as u64;
        while self.frame < end {
            self.pull(pull.min((end - self.frame) as usize))?;
        }
        Ok(())
    }
    /// Render the song and its tail into `sink`, faster than real time.
    /// `progress` hears the fraction done (of the song; the tail is short).
    pub fn render(
        self,
        sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Rendered> {
        self.render_traced(sink, progress, &mut Vec::new())
    }
    /// [`Self::render`], keeping the output limiter's deepest reduction in
    /// each pull (dB, one per [`pull_frames`] from the pull that reaches
    /// beat 0) in `trace`: how hard and how long it worked.
    pub(crate) fn render_traced(
        mut self,
        sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
        progress: &mut dyn FnMut(f64),
        trace: &mut Vec<f32>,
    ) -> Result<Rendered> {
        self.render_in_place(sink, progress, trace)
    }
    /// [`Self::render_traced`] on a bounce that stays (a film's keeps its
    /// visual events: `film.rs`).
    pub(crate) fn render_in_place(
        &mut self,
        sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
        progress: &mut dyn FnMut(f64),
        trace: &mut Vec<f32>,
    ) -> Result<Rendered> {
        trace.clear();
        let pull = pull_frames(self.rate);
        self.preroll(pull)?;
        let span = self.play()?;
        let rate = f64::from(self.rate);
        let threshold = 10f64.powf(SILENCE_DBFS / 20.0) as f32;
        let hold = (TAIL_HOLD_SECONDS * rate) as u64;
        let cap = span.end + (self.cap_seconds * rate) as u64;
        // The ring-out (frames from the music's end), kept until the bounce
        // knows where it ends: at its last frame above the threshold, or,
        // still sounding at the cap, all of it, faded.
        let mut tail: Vec<[f32; 2]> = Vec::new();
        let mut heard_until = 0usize;
        let mut out: Vec<[f32; 2]> = Vec::new();
        let mut written = 0u64;
        let mut quiet_from = span.end;
        let mut peak = 0f32;
        let mut seen = self.host.capture.observed_frames();
        // What the limiter did before Play is not the song's.
        self.host
            .port
            .shared
            .output_reduction
            .store(0, Ordering::Release);
        let mut reported = -1.0;
        loop {
            let frames = self.pull(pull)?;
            let first = seen;
            seen += frames.len() as u64;
            let reduction = self.take_reduction();
            if seen > span.start {
                trace.push(reduction);
            }
            out.clear();
            for (i, frame) in frames.iter().enumerate() {
                let at = first + i as u64;
                if at < span.start || at >= cap {
                    continue;
                }
                if at < span.end {
                    let mut sample = *frame;
                    if self.from_beat.is_some() {
                        // De-click both cut edges inside the requested length. Preserve
                        // the original attack at zero and all samples away from the cut.
                        let mut distance = span.end - 1 - at;
                        if self.from_beat != Some(0.0) {
                            distance = distance.min(at - span.start);
                        }
                        let fade = rate * 0.005;
                        if (distance as f64) < fade {
                            let phase = std::f64::consts::PI * distance as f64 / fade;
                            sample = sample.map(|v| v * (0.5 - 0.5 * phase.cos()) as f32);
                        }
                    }
                    out.push(sample);
                    continue;
                }
                tail.push(*frame);
                if frame[0].abs().max(frame[1].abs()) > threshold {
                    heard_until = tail.len();
                    quiet_from = at + 1;
                }
            }
            if !out.is_empty() {
                peak = out
                    .iter()
                    .fold(peak, |p, f| p.max(f[0].abs()).max(f[1].abs()));
                sink(&out)?;
                written += out.len() as u64;
            }
            let origin = if self.from_beat.is_some() { 0 } else { span.start };
            let done = (seen.saturating_sub(origin) as f64
                / (span.end - origin).max(1) as f64)
                .min(1.0);
            // Every 1 %, and the music's end itself (1 is always heard).
            if done - reported >= 0.01 || (done >= 1.0 && reported < 1.0) {
                reported = done;
                progress(done);
            }
            if seen >= cap || (seen >= span.end && seen - quiet_from >= hold) {
                break;
            }
        }
        if seen.saturating_sub(quiet_from) >= hold {
            // Rang out: the quiet remainder is not written.
            tail.truncate(heard_until);
        } else {
            // Still sounding at the cap: it fades to silence, never a step.
            fade_out(&mut tail, (CAP_FADE_SECONDS * rate) as usize);
        }
        if !tail.is_empty() {
            peak = tail
                .iter()
                .fold(peak, |p, f| p.max(f[0].abs()).max(f[1].abs()));
            sink(&tail)?;
            written += tail.len() as u64;
        }
        let _ = self.host.stop("bounce");
        Ok(Rendered {
            rate: self.rate,
            frames: written,
            song_frames: span.end - span.start,
            peak,
            reduction_db: trace.iter().copied().fold(0.0, f32::max),
            missing_takes: self.missing.len() as u32,
            float_for_headroom: false,
            loudness: None,
            true_peak: None,
        })
    }
    /// Render exactly `frames` frames from beat 0 into `sink`: the song and
    /// whatever follows it, never trimmed or faded (a stem as long as its
    /// mix, whatever its own ring-out). `progress` hears the fraction done.
    pub fn render_exact(
        mut self,
        frames: u64,
        sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Rendered> {
        let pull = pull_frames(self.rate);
        self.preroll(pull)?;
        let span = self.play()?;
        let end = span.start + frames;
        let mut out: Vec<[f32; 2]> = Vec::new();
        let mut written = 0u64;
        let mut peak = 0f32;
        let mut deepest = 0f32;
        let mut seen = self.host.capture.observed_frames();
        // What the limiter did before Play is not the song's.
        self.take_reduction();
        let mut reported = -1.0;
        while seen < end {
            let pulled = self.pull(pull)?;
            let first = seen;
            seen += pulled.len() as u64;
            deepest = deepest.max(self.take_reduction());
            out.clear();
            out.extend(
                (first..seen)
                    .zip(&pulled)
                    .filter(|(at, _)| (span.start..end).contains(at))
                    .map(|(_, frame)| *frame),
            );
            if !out.is_empty() {
                peak = out
                    .iter()
                    .fold(peak, |p, f| p.max(f[0].abs()).max(f[1].abs()));
                sink(&out)?;
                written += out.len() as u64;
            }
            let done = (written as f64 / frames.max(1) as f64).min(1.0);
            if done - reported >= 0.01 || (done >= 1.0 && reported < 1.0) {
                reported = done;
                progress(done);
            }
        }
        let _ = self.host.stop("bounce");
        Ok(Rendered {
            rate: self.rate,
            frames: written,
            song_frames: span.end - span.start,
            peak,
            reduction_db: deepest,
            missing_takes: self.missing.len() as u32,
            float_for_headroom: false,
            loudness: None,
            true_peak: None,
        })
    }
    /// The output limiter's deepest reduction since this was last asked (dB).
    fn take_reduction(&mut self) -> f32 {
        f32::from_bits(
            self.host
                .port
                .shared
                .output_reduction
                .swap(0, Ordering::AcqRel),
        )
    }
}
/// A raised-cosine fade over the last `frames` of `tail`, its last frame 0.
fn fade_out(tail: &mut [[f32; 2]], frames: usize) {
    let n = frames.min(tail.len());
    let from = tail.len() - n;
    for (k, frame) in tail[from..].iter_mut().enumerate() {
        let gain = 0.5 * (1.0 + (std::f64::consts::PI * (k + 1) as f64 / n as f64).cos());
        for x in frame.iter_mut() {
            *x = (f64::from(*x) * gain) as f32;
        }
    }
}
/// Frames per bounce pull at `rate` (whole blocks).
pub(super) fn pull_frames(rate: u32) -> usize {
    ((PULL_SECONDS * f64::from(rate)) as usize / BLOCK).max(1) * BLOCK
}
