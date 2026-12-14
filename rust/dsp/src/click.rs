//! The metronome's click: a short wooden knock, rendered sample by sample.
//!
//! Beat/accent selection belongs to note_core::metronome. This renderer receives
//! already scheduled clicks and produces a separate mono monitor signal, upmixed
//! 1:1 to stereo. It never writes an instrument, recording, room or master bus.
//!
//! The sound (the owner, 2026-12-11: the old 840 Hz sine blip was lost under
//! his piano at any setting) is a woodblock or rim knock built to sit where a
//! piano is thin: a sub-millisecond broadband tick, a pitched wooden body with
//! its energy at 1.5 to 4 kHz, a little low knock for weight, all gone within
//! about 40 ms and faded to exact silence by [`SOURCE_END`]. The accent is a
//! fourth higher and 3 dB louder. [`voice`] is the whole sound as a function of
//! frames since the onset; the website's Web Audio click (src/audio/metronome.ts)
//! plays the same numbers.
//!
//! Levels: [`BEAT_PEAK`] and [`ACCENT_PEAK`] are the click bus's input. The host
//! applies the click bus gain (0.5, `metroGain`), the volume (0.85 by default)
//! and mute, so at the defaults a beat peaks at -6 dBFS and an accent at -3 dBFS
//! at the output, over a limited mix at -1 dBTP (note_dsp::mixer's monitor
//! guard keeps their sum under full scale without touching the click).
use std::f64::consts::TAU;

/// The source runs this long after its onset; [`voice`] is silent from here.
pub const SOURCE_END: f64 = 0.06;
/// The final fade to exact silence, ending at [`SOURCE_END`].
const FADE: f64 = 0.03;
/// The click bus input's peak for a beat and an accent (see the module notes).
pub const BEAT_PEAK: f32 = 1.18;
pub const ACCENT_PEAK: f32 = 1.67;
/// One resonance of the knock: frequency (Hz), decay time constant (s), level.
#[derive(Clone, Copy, Debug)]
struct Mode {
    hz: f64,
    tau: f64,
    level: f64,
}
#[derive(Clone, Copy, Debug)]
struct Knock {
    modes: [Mode; 4],
    /// The tick: a white-noise burst's level and decay time constant (s).
    tick: f64,
    tick_tau: f64,
    /// Scales the sum so its peak is the click's peak (measured at 48 kHz).
    scale: f64,
}
const BEAT: Knock = Knock {
    modes: [
        Mode {
            hz: 1760.0,
            tau: 0.009,
            level: 1.0,
        },
        Mode {
            hz: 3040.0,
            tau: 0.004,
            level: 0.3,
        },
        Mode {
            hz: 5600.0,
            tau: 0.0012,
            level: 0.06,
        },
        Mode {
            hz: 660.0,
            tau: 0.006,
            level: 0.3,
        },
    ],
    tick: 0.15,
    tick_tau: 0.0004,
    scale: BEAT_SCALE,
};
const ACCENT: Knock = Knock {
    modes: [
        Mode {
            hz: 2350.0,
            tau: 0.010,
            level: 1.0,
        },
        Mode {
            hz: 4060.0,
            tau: 0.0045,
            level: 0.3,
        },
        Mode {
            hz: 6800.0,
            tau: 0.0012,
            level: 0.06,
        },
        Mode {
            hz: 880.0,
            tau: 0.006,
            level: 0.3,
        },
    ],
    tick: 0.15,
    tick_tau: 0.0004,
    scale: ACCENT_SCALE,
};
// BEAT_PEAK and ACCENT_PEAK over the unscaled sums' 48 kHz peaks (1.3292 and
// 1.3665); other rates sample the knock's sharp start a little differently
// (44.1 kHz peaks 1 % lower, 96 kHz up to 4 % higher).
const BEAT_SCALE: f64 = 1.18 / 1.3292;
const ACCENT_SCALE: f64 = 1.67 / 1.3665;
/// The tick's noise: a fixed 32-bit integer hash of the 48 kHz frame since
/// the onset (held or skipped at other rates, so the knock is the same at
/// any rate), uniform in [-1, 1): the same knock every time, at any block
/// size. The website computes it with Math.imul.
fn noise(t: f64) -> f64 {
    let mut x = (t * 48_000.0 + 1e-6) as u32;
    x = (x ^ 61) ^ (x >> 16);
    x = x.wrapping_mul(9);
    x ^= x >> 4;
    x = x.wrapping_mul(0x27d4_eb2d);
    x ^= x >> 15;
    f64::from(x) / 2_147_483_648.0 - 1.0
}
/// The click `n` frames after its onset at `rate`, at the click bus input.
pub fn voice(accent: bool, n: u64, rate: f64) -> f32 {
    let t = n as f64 / rate;
    if t >= SOURCE_END {
        return 0.0;
    }
    let knock = if accent { &ACCENT } else { &BEAT };
    let mut y = knock.tick * (-t / knock.tick_tau).exp() * noise(t);
    for m in &knock.modes {
        y += m.level * (-t / m.tau).exp() * (TAU * m.hz * t).sin();
    }
    let fade = ((SOURCE_END - t) / FADE).min(1.0);
    (y * fade * knock.scale) as f32
}
// Web Audio's rendering quantum: the source's first pull is decided per
// quantum, as the browser graph this renderer replaced pulled it, so a
// platform that starts pulling late still starts clicks on the same frames.
// This grid is independent of process()'s caller buffer size.
const BROWSER_QUANTUM_FRAMES: u64 = 128;

// Chromium AudioUtilities first rounds to 1/1024 of a frame, then rounds up
// for AudioScheduledSourceNode boundaries. Keep these comparisons in frame
// space: dividing the frame by rate can round onto the other side of a boundary.
fn source_stop_frame(time: f64, rate: f64) -> u64 {
    ((time * rate * 1024.0).round() / 1024.0).ceil() as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickParams {
    pub at: f64,
    pub accent: bool,
}
/// Source scheduling boundary (rounded to 1/1024 frame, then up).
pub fn source_schedule_frame(time: f64, rate: f64) -> u64 {
    source_stop_frame(time, rate)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidRate,
    InvalidTime,
    DuplicateId,
    Capacity,
    UnknownId,
    UnequalChannels,
    MissedRenderDeadline,
    FutureCallFrame,
    OwnedClockChange,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidRate => "click sample rate must be finite and positive",
            Self::InvalidTime => "click time must be finite and nonnegative",
            Self::DuplicateId => "click id is retained until its completion is acknowledged",
            Self::Capacity => "click capacity exhausted; no click was silently dropped",
            Self::UnknownId => "unknown click id",
            Self::UnequalChannels => "click output channels must have equal length",
            Self::MissedRenderDeadline => "prepared click arrived after its first eligible sample",
            Self::FutureCallFrame => "prepared click original call frame is in the future",
            Self::OwnedClockChange => {
                "click clock may only move forward while no resources are retained"
            }
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub id: ClickId,
    pub frame: u64,
    pub cancelled: bool,
}
#[derive(Clone, Copy, Debug)]
struct Click {
    id: ClickId,
    accent: bool,
    /// The onset: the frame [`voice`] counts from.
    start_frame: u64,
    end_frame: u64,
    scheduled_frame: u64,
    /// The first frame it may sound, decided at its first pull.
    render_start_frame: u64,
    /// The scheduling boundary rounded below the requested onset: the
    /// source sounds from the frame after it.
    rounded_down: bool,
    pulled: bool,
    started: bool,
    completion: Option<Completion>,
}
impl Click {
    fn new(id: ClickId, params: ClickParams, rate: f64, frame: u64) -> Result<Self, Error> {
        if !params.at.is_finite() || params.at < 0.0 || !(params.at + SOURCE_END).is_finite() {
            return Err(Error::InvalidTime);
        }
        let now = frame as f64 / rate;
        // A past time starts at the call's clock; the stop keeps its requested
        // endpoint, so an already expired click is silent. This is not
        // permission for a queued host command to miss its deadline; a bridge
        // must preserve the original call time separately from delivery.
        let start = params.at.max(now);
        let start_frame = (start * rate).ceil() as u64;
        let end_frame = source_stop_frame(params.at + SOURCE_END, rate);
        let scheduled_frame = source_schedule_frame(start, rate);
        Ok(Self {
            id,
            accent: params.accent,
            start_frame,
            end_frame,
            scheduled_frame,
            render_start_frame: start_frame,
            rounded_down: start * rate > scheduled_frame as f64,
            pulled: false,
            started: false,
            completion: (end_frame <= frame).then_some(Completion {
                id,
                frame,
                cancelled: false,
            }),
        })
    }
    fn finish(&mut self, frame: u64, cancelled: bool) {
        if self.completion.is_none() {
            self.completion = Some(Completion {
                id: self.id,
                frame,
                cancelled,
            });
        }
    }
    // Strict prepared delivery represents a continuously pulled original
    // graph: before its first audible sample the source may already have had
    // an empty pull, which decides where it starts. Reconstruct only that.
    fn prepare_silent_prefix(&mut self, call_frame: u64, delivery: u64) {
        if self.completion.is_some() || call_frame >= delivery {
            return;
        }
        let quantum = self.scheduled_frame - self.scheduled_frame % BROWSER_QUANTUM_FRAMES;
        let pull = quantum.max(call_frame);
        if pull < delivery {
            self.pull(pull);
        }
    }
    fn pull(&mut self, frame: u64) {
        if self.pulled {
            return;
        }
        let quantum = frame - frame % BROWSER_QUANTUM_FRAMES;
        if self.scheduled_frame >= quantum.saturating_add(BROWSER_QUANTUM_FRAMES) {
            return;
        }
        // A source first pulled after its onset starts at that pull (the
        // click's later part, on its own clock); a rounded-down boundary
        // sounds from the next frame.
        self.render_start_frame = self
            .scheduled_frame
            .max(quantum)
            .saturating_add(u64::from(self.rounded_down));
        self.pulled = true;
    }
    fn sample(&mut self, frame: u64, rate: f64) -> f32 {
        if self.completion.is_some() {
            return 0.0;
        }
        if frame >= self.end_frame {
            self.finish(frame, false);
            return 0.0;
        }
        self.pull(frame);
        if !self.pulled || frame < self.render_start_frame {
            return 0.0;
        }
        self.started = true;
        voice(self.accent, frame.saturating_sub(self.start_frame), rate)
    }
}

/// Fixed-capacity render storage. Completed entries stay owned until pop_ended;
/// hosts can acknowledge their generation token before reusing a slot or id.
pub struct ClickEngine<const N: usize> {
    rate: f64,
    frame: u64,
    clicks: [Option<Click>; N],
}
impl<const N: usize> ClickEngine<N> {
    pub fn new(rate: f64) -> Result<Self, Error> {
        Self::at_frame(rate, 0)
    }
    pub fn at_frame(rate: f64, frame: u64) -> Result<Self, Error> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err(Error::InvalidRate);
        }
        Ok(Self {
            rate,
            frame,
            clicks: [None; N],
        })
    }
    /// Anchor an empty preallocated renderer to its first platform pull. No
    /// allocation, active-source skipping, or backward clock changes are allowed.
    pub fn advance_empty_to(&mut self, frame: u64) -> Result<(), Error> {
        if frame < self.frame || self.retained() != 0 {
            return Err(Error::OwnedClockChange);
        }
        self.frame = frame;
        Ok(())
    }
    // Route validates a fresh observed suspension and bounded absolute frame.
    // No samples are generated for the absent graph pulls: a click keeps its
    // own clock, so one sounding across the gap resumes at its later part
    // (or has ended), and first-pull state stays intact.
    pub(crate) fn resume_observed_frame(&mut self, frame: u64) {
        self.frame = frame;
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn sample_rate(&self) -> f64 {
        self.rate
    }
    pub fn current_time(&self) -> f64 {
        self.frame as f64 / self.rate
    }
    pub fn retained(&self) -> usize {
        self.clicks.iter().flatten().count()
    }
    pub fn active(&self) -> usize {
        self.clicks
            .iter()
            .flatten()
            .filter(|click| click.completion.is_none())
            .count()
    }
    pub fn start(&mut self, id: ClickId, params: ClickParams) -> Result<(), Error> {
        if self.clicks.iter().flatten().any(|click| click.id == id) {
            return Err(Error::DuplicateId);
        }
        let click = Click::new(id, params, self.rate, self.frame)?;
        let slot = self
            .clicks
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(Error::Capacity)?;
        *slot = Some(click);
        Ok(())
    }
    /// Apply a command delivered after its original host call without changing
    /// that call's source clamp, automation endpoints or creation quantum.
    /// The renderer cannot reconstruct already rendered samples. A source not
    /// already completed at creation must arrive by its first eligible frame.
    /// Calls already silent at creation may arrive later; their completion keeps
    /// the original frame. This does not advance or rewind the engine clock.
    pub fn start_prepared(
        &mut self,
        id: ClickId,
        params: ClickParams,
        call_frame: u64,
    ) -> Result<(), Error> {
        if self.clicks.iter().flatten().any(|click| click.id == id) {
            return Err(Error::DuplicateId);
        }
        if call_frame > self.frame {
            return Err(Error::FutureCallFrame);
        }
        let mut click = Click::new(id, params, self.rate, call_frame)?;
        if click.completion.is_none() && self.frame > click.start_frame {
            return Err(Error::MissedRenderDeadline);
        }
        click.prepare_silent_prefix(call_frame, self.frame);
        let slot = self
            .clicks
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(Error::Capacity)?;
        *slot = Some(click);
        Ok(())
    }
    /// Materialize an already accepted platform source at its first graph pull.
    /// Original call metadata is retained even when that graph was not pulled
    /// at its onset. This is distinct from the strict prepared-command deadline;
    /// callers must not use it to hide a missed scheduled delivery.
    pub(crate) fn start_from_original_call(
        &mut self,
        id: ClickId,
        params: ClickParams,
        call_frame: u64,
    ) -> Result<(), Error> {
        if self.clicks.iter().flatten().any(|click| click.id == id) {
            return Err(Error::DuplicateId);
        }
        if call_frame > self.frame {
            return Err(Error::FutureCallFrame);
        }
        let click = Click::new(id, params, self.rate, call_frame)?;
        let slot = self
            .clicks
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(Error::Capacity)?;
        *slot = Some(click);
        Ok(())
    }
    /// Host gain.disconnect()+source.stop(): immediate silence, no release ramp.
    /// Repeating cancel before completion is consumed is idempotent.
    pub fn cancel(&mut self, id: ClickId) -> Result<(), Error> {
        let click = self
            .clicks
            .iter_mut()
            .flatten()
            .find(|click| click.id == id)
            .ok_or(Error::UnknownId)?;
        click.finish(self.frame, true);
        Ok(())
    }
    pub fn cancel_all(&mut self) {
        for click in self.clicks.iter_mut().flatten() {
            click.finish(self.frame, true);
        }
    }
    pub fn pop_ended(&mut self) -> Option<Completion> {
        let slot = self
            .clicks
            .iter_mut()
            .find(|slot| slot.is_some_and(|click| click.completion.is_some()))?;
        slot.take().and_then(|click| click.completion)
    }
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), Error> {
        if left.len() != right.len() {
            return Err(Error::UnequalChannels);
        }
        for (left, right) in left.iter_mut().zip(right.iter_mut()) {
            let mut sum = 0.0f32;
            for click in self.clicks.iter_mut().flatten() {
                sum += click.sample(self.frame, self.rate);
            }
            *left = sum;
            *right = sum;
            self.frame += 1;
        }
        // A block ending exactly at the scheduled stop has completed its source.
        for click in self.clicks.iter_mut().flatten() {
            if self.frame >= click.end_frame {
                click.finish(self.frame, false);
            }
        }
        Ok(())
    }
}

/// Isolated scalar proof ABI. Allocation is at new/free; buffers never move or
/// grow during command/render. The production metronome does not use this yet.
#[cfg(any(target_arch = "wasm32", test))]
mod boundary {
    use super::*;
    const FRAMES: usize = 2048;
    pub struct Host {
        engine: ClickEngine<64>,
        left: [f32; FRAMES],
        right: [f32; FRAMES],
        ended: Option<Completion>,
    }
    fn status(result: Result<(), Error>) -> u32 {
        match result {
            Ok(()) => 0,
            Err(Error::InvalidRate) => 1,
            Err(Error::InvalidTime) => 2,
            Err(Error::DuplicateId) => 3,
            Err(Error::Capacity) => 4,
            Err(Error::UnknownId) => 5,
            Err(Error::UnequalChannels) => 6,
            Err(Error::MissedRenderDeadline) => 8,
            Err(Error::FutureCallFrame) => 9,
            Err(Error::OwnedClockChange) => 10,
        }
    }
    #[no_mangle]
    pub extern "C" fn note_click_abi_version() -> u32 {
        1
    }
    #[no_mangle]
    pub extern "C" fn note_click_new(rate: f64, frame: f64) -> *mut Host {
        if !frame.is_finite()
            || !(0.0..=9_007_199_254_740_991.0).contains(&frame)
            || frame.fract() != 0.0
        {
            return std::ptr::null_mut();
        }
        let Ok(engine) = ClickEngine::at_frame(rate, frame as u64) else {
            return std::ptr::null_mut();
        };
        Box::into_raw(Box::new(Host {
            engine,
            left: [0.0; FRAMES],
            right: [0.0; FRAMES],
            ended: None,
        }))
    }
    /// # Safety
    /// A live exclusively owned handle. Only an empty renderer may advance.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_advance_empty(host: *mut Host, frame: f64) -> u32 {
        if !frame.is_finite()
            || !(0.0..=9_007_199_254_740_991.0).contains(&frame)
            || frame.fract() != 0.0
        {
            return 2;
        }
        status((*host).engine.advance_empty_to(frame as u64))
    }
    /// # Safety
    /// Live handle from new, freed once; never overlap calls or retain buffer views after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_free(host: *mut Host) {
        if !host.is_null() {
            drop(Box::from_raw(host));
        }
    }
    /// # Safety
    /// A live exclusively owned handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_start(
        host: *mut Host,
        id: u32,
        at: f64,
        accent: u32,
    ) -> u32 {
        status((*host).engine.start(
            ClickId(id),
            ClickParams {
                at,
                accent: accent != 0,
            },
        ))
    }
    /// # Safety
    /// A live exclusively owned handle. Original call frame is a safe integer;
    /// return 8 reports late delivery, 9 a call clock ahead of the renderer.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_start_prepared(
        host: *mut Host,
        id: u32,
        at: f64,
        accent: u32,
        call_frame: f64,
    ) -> u32 {
        if !call_frame.is_finite()
            || !(0.0..=9_007_199_254_740_991.0).contains(&call_frame)
            || call_frame.fract() != 0.0
        {
            return 2;
        }
        status((*host).engine.start_prepared(
            ClickId(id),
            ClickParams {
                at,
                accent: accent != 0,
            },
            call_frame as u64,
        ))
    }
    /// # Safety
    /// A live exclusively owned handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_cancel(host: *mut Host, id: u32) -> u32 {
        status((*host).engine.cancel(ClickId(id)))
    }
    /// # Safety
    /// A live exclusively owned handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_cancel_all(host: *mut Host) {
        (*host).engine.cancel_all();
    }
    /// # Safety
    /// A live exclusively owned handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_process(host: *mut Host, count: u32) -> u32 {
        if count as usize > FRAMES {
            return 7;
        }
        let host = &mut *host;
        status(host.engine.process(
            &mut host.left[..count as usize],
            &mut host.right[..count as usize],
        ))
    }
    /// # Safety
    /// A live handle; view is invalid after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_left(host: *const Host) -> *const f32 {
        (*host).left.as_ptr()
    }
    /// # Safety
    /// A live handle; view is invalid after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_right(host: *const Host) -> *const f32 {
        (*host).right.as_ptr()
    }
    /// # Safety
    /// A live handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_frame(host: *const Host) -> f64 {
        (*host).engine.frame() as f64
    }
    /// # Safety
    /// A live handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_active(host: *const Host) -> u32 {
        (*host).engine.active() as u32
    }
    /// # Safety
    /// A live handle.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_retained(host: *const Host) -> u32 {
        (*host).engine.retained() as u32
    }
    /// # Safety
    /// A live exclusively owned handle. Returns 1 iff completion is available.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_pop_ended(host: *mut Host) -> u32 {
        (*host).ended = (*host).engine.pop_ended();
        u32::from((*host).ended.is_some())
    }
    /// # Safety
    /// A live handle. Read fields immediately after successful pop_ended: id, frame, cancelled.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_ended(host: *const Host, field: u32) -> f64 {
        let Some(ended) = (*host).ended else {
            return f64::NAN;
        };
        match field {
            0 => ended.id.0 as f64,
            1 => ended.frame as f64,
            2 => u32::from(ended.cancelled) as f64,
            _ => f64::NAN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepared_delivery_keeps_original_call_phase_and_clamps() {
        for rate in [44100.0, 48000.0] {
            // Same creation quantum, next quantum, exact onset, past-clamped
            // and original fully expired calls; include the rounded clock.
            for (call, delivery, at) in [
                (0, 128, 0.010013),
                (0, 512, 511.75 / rate),
                (512, 544, 600.25 / rate),
                (512, 512, 0.0),
                (1664, 1664, 0.0),
                (4096, 4224, 0.0),
            ] {
                for accent in [false, true] {
                    let params = ClickParams { at, accent };
                    let mut original = ClickEngine::<1>::at_frame(rate, call).unwrap();
                    let mut prepared = ClickEngine::<1>::at_frame(rate, call).unwrap();
                    original.start(ClickId(1), params).unwrap();
                    let before = (delivery - call) as usize;
                    let mut a = vec![0.0; before];
                    let mut b = a.clone();
                    original.process(&mut a, &mut b).unwrap();
                    assert!(a.iter().all(|sample| *sample == 0.0));
                    prepared.process(&mut a, &mut b).unwrap();
                    prepared.start_prepared(ClickId(1), params, call).unwrap();
                    let mut a = [0.0; 8192];
                    let mut b = a;
                    let mut c = a;
                    let mut d = a;
                    original.process(&mut a, &mut b).unwrap();
                    prepared.process(&mut c, &mut d).unwrap();
                    assert_eq!(a, c, "rate={rate}, call={call}, delivery={delivery}");
                    assert_eq!(b, d);
                    assert_eq!(original.pop_ended(), prepared.pop_ended());
                }
            }
        }
    }
    #[test]
    fn strict_delivery_preserves_empty_source_pulls() {
        for rate in [44_100.0, 48_000.0] {
            let mut above: f64 = 511.0 / rate;
            while above * rate <= 511.0 {
                above = f64::from_bits(above.to_bits() + 1);
            }
            for call in [0, 384] {
                for at in [above, 511.75 / rate] {
                    let params = ClickParams { at, accent: true };
                    let mut original = ClickEngine::<1>::at_frame(rate, call).unwrap();
                    let mut prepared = ClickEngine::<1>::at_frame(rate, 512).unwrap();
                    original.start(ClickId(1), params).unwrap();
                    let mut left = [0.0; 512];
                    let mut right = left;
                    original
                        .process(
                            &mut left[..(512 - call) as usize],
                            &mut right[..(512 - call) as usize],
                        )
                        .unwrap();
                    assert!(left.iter().all(|sample| *sample == 0.0));
                    prepared.start_prepared(ClickId(1), params, call).unwrap();
                    let a = original.clicks[0].as_ref().unwrap();
                    let b = prepared.clicks[0].as_ref().unwrap();
                    assert_eq!(
                        (a.pulled, a.render_start_frame),
                        (b.pulled, b.render_start_frame)
                    );
                    original.process(&mut left, &mut right).unwrap();
                    let mut actual = [0.0; 512];
                    prepared.process(&mut actual, &mut right).unwrap();
                    assert_eq!(left, actual);
                }
            }
        }
    }
    #[test]
    fn prepared_deadline_rejection_is_atomic_and_distinct_from_past_time() {
        let mut engine = ClickEngine::<1>::at_frame(48000.0, 512).unwrap();
        let params = ClickParams {
            at: 0.0,
            accent: true,
        };
        assert_eq!(
            engine.start_prepared(ClickId(1), params, 0),
            Err(Error::MissedRenderDeadline)
        );
        assert_eq!(
            engine.start_prepared(ClickId(1), params, 513),
            Err(Error::FutureCallFrame)
        );
        assert_eq!((engine.frame(), engine.retained()), (512, 0));
        engine.start_prepared(ClickId(1), params, 512).unwrap();
        assert_eq!(
            engine.active(),
            1,
            "past requested time at the actual call is valid"
        );
    }
    #[test]
    fn empty_preallocated_clock_anchor_never_skips_owned_samples() {
        let mut engine = ClickEngine::<1>::new(48000.0).unwrap();
        engine.advance_empty_to(512).unwrap();
        assert_eq!(engine.advance_empty_to(0), Err(Error::OwnedClockChange));
        engine
            .start(
                ClickId(1),
                ClickParams {
                    at: 0.02,
                    accent: false,
                },
            )
            .unwrap();
        assert_eq!(engine.advance_empty_to(1024), Err(Error::OwnedClockChange));
        engine.cancel_all();
        assert_eq!(engine.advance_empty_to(1024), Err(Error::OwnedClockChange));
        engine.pop_ended().unwrap();
        engine.advance_empty_to(1024).unwrap();
    }
    #[test]
    fn prepared_boundary_validates_call_frame_and_preserves_late_code() {
        unsafe {
            let host = boundary::note_click_new(48000.0, 512.0);
            assert!(!host.is_null());
            assert_eq!(boundary::note_click_start_prepared(host, 1, 0.0, 1, 0.0), 8);
            assert_eq!(
                boundary::note_click_start_prepared(host, 1, 0.0, 1, 513.0),
                9
            );
            assert_eq!(
                boundary::note_click_start_prepared(host, 1, 0.0, 1, 511.5),
                2
            );
            assert_eq!(boundary::note_click_retained(host), 0);
            assert_eq!(
                boundary::note_click_start_prepared(host, 1, 0.0, 1, 512.0),
                0
            );
            boundary::note_click_free(host);
        }
    }
    #[test]
    fn onset_uses_frame_comparison_when_seconds_round_across_the_boundary() {
        let rate = 44100.0;
        let mut after = Click::new(
            ClickId(1),
            ClickParams {
                at: 0.04 + 0.5 * (128.0 / rate),
                accent: true,
            },
            rate,
            0,
        )
        .unwrap();
        assert_eq!(after.start_frame, 1829);
        after.sample(1828, rate);
        assert!(!after.started);
        after.sample(1829, rate);
        assert!(after.started);
        let mut exact = Click::new(
            ClickId(2),
            ClickParams {
                at: 0.04 + 2.5 * (128.0 / rate),
                accent: false,
            },
            rate,
            0,
        )
        .unwrap();
        assert_eq!(exact.start_frame, 2084);
        exact.sample(2084, rate);
        assert!(exact.started);
    }
    #[test]
    fn source_stop_rounds_subframe_ulps_without_extending_the_floor_tail() {
        // 0.084 + 0.060, multiplied by 48 kHz, is just above frame 6912.
        // The source scheduler rounds to 1/1024 frame before the exclusive end.
        let mut engine = ClickEngine::<1>::new(48000.0).unwrap();
        engine
            .start(
                ClickId(1),
                ClickParams {
                    at: 0.084,
                    accent: true,
                },
            )
            .unwrap();
        engine.process(&mut [0.0; 6912], &mut [0.0; 6912]).unwrap();
        assert_eq!(
            engine.pop_ended(),
            Some(Completion {
                id: ClickId(1),
                frame: 6912,
                cancelled: false
            })
        );
        assert_eq!(
            source_stop_frame((6912.0 + 1.0 / 4096.0) / 48000.0, 48000.0),
            6912
        );
        assert_eq!(
            source_stop_frame((6912.0 + 3.0 / 4096.0) / 48000.0, 48000.0),
            6913
        );
    }
    #[test]
    fn clamped_past_start_retains_the_original_clock_rounding() {
        for (rate, frame) in [(44100.0, 1664), (48000.0, 896)] {
            let mut click = Click::new(
                ClickId(1),
                ClickParams {
                    at: 0.0,
                    accent: true,
                },
                rate,
                frame,
            )
            .unwrap();
            assert_eq!(click.start_frame, frame + 1);
            assert_eq!(click.sample(frame, rate), 0.0);
            assert!(!click.started);
            assert_eq!(click.sample(frame + 1, rate), voice(true, 0, rate));
            assert!(click.started);
        }
    }
    #[test]
    fn a_fractional_onset_sounds_the_knock_from_its_first_whole_frame() {
        let mut engine = ClickEngine::<1>::new(44100.0).unwrap();
        engine
            .start(
                ClickId(1),
                ClickParams {
                    at: 0.002,
                    accent: true,
                },
            )
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = left;
        engine.process(&mut left, &mut right).unwrap();
        // 0.002 s is frame 88.2: the knock starts at frame 89, tick first.
        assert_eq!(left[..89], [0.0; 89]);
        assert_ne!(left[89], 0.0);
        for (n, sample) in left[89..].iter().enumerate() {
            assert_eq!(*sample, voice(true, n as u64, 44100.0));
        }
        engine.cancel(ClickId(1)).unwrap();
        engine.process(&mut left, &mut right).unwrap();
        assert_eq!(left, [0.0; 128]);
    }
    #[test]
    fn the_knock_is_short_tight_and_at_its_level() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let frames = (SOURCE_END * rate).ceil() as u64;
            let peak = |accent| {
                (0..frames)
                    .map(|n| voice(accent, n, rate).abs())
                    .fold(0.0, f32::max)
            };
            let (beat, accent) = (peak(false), peak(true));
            // The click bus input; at the defaults (bus 0.5, volume 0.85) a
            // beat peaks at -6 dBFS and an accent at -3 dBFS.
            let within = if rate > 48_000.0 { 0.06 } else { 0.015 };
            assert!(
                (beat / BEAT_PEAK - 1.0).abs() < within,
                "{rate}: beat {beat}"
            );
            assert!(
                (accent / ACCENT_PEAK - 1.0).abs() < within,
                "{rate}: accent {accent}"
            );
            let output = |x: f32| 20.0 * (x * 0.5 * 0.85).log10();
            assert!((output(BEAT_PEAK) + 6.0).abs() < 0.1);
            assert!((output(ACCENT_PEAK) + 3.0).abs() < 0.1);
            // Gone within 40 ms (under -40 dB), silent from the stop.
            for accent in [false, true] {
                let p = peak(accent);
                let tail = ((0.04 * rate) as u64..frames)
                    .map(|n| voice(accent, n, rate).abs())
                    .fold(0.0, f32::max);
                assert!(tail < p * 0.01, "{rate} {accent}: tail {tail}");
                assert_eq!(voice(accent, frames, rate), 0.0);
                assert_eq!(voice(accent, frames + 1000, rate), 0.0);
            }
        }
    }
    #[test]
    fn ownership_is_retained_until_completion_is_consumed() {
        let mut engine = ClickEngine::<1>::new(48000.0).unwrap();
        engine
            .start(
                ClickId(7),
                ClickParams {
                    at: 0.0,
                    accent: true,
                },
            )
            .unwrap();
        engine.process(&mut [0.0; 2880], &mut [0.0; 2880]).unwrap();
        assert_eq!(engine.active(), 0);
        assert_eq!(engine.retained(), 1);
        assert_eq!(
            engine.start(
                ClickId(8),
                ClickParams {
                    at: 0.1,
                    accent: false
                }
            ),
            Err(Error::Capacity)
        );
        assert_eq!(
            engine.pop_ended(),
            Some(Completion {
                id: ClickId(7),
                frame: 2880,
                cancelled: false
            })
        );
        assert_eq!(engine.pop_ended(), None);
        assert_eq!(engine.retained(), 0);
    }
    #[test]
    fn cancellation_is_immediate_and_exactly_once_before_or_after_onset() {
        for at in [0.0, 0.1] {
            let mut engine = ClickEngine::<1>::new(48000.0).unwrap();
            engine
                .start(ClickId(1), ClickParams { at, accent: false })
                .unwrap();
            engine.process(&mut [0.0; 256], &mut [0.0; 256]).unwrap();
            engine.cancel(ClickId(1)).unwrap();
            engine.cancel(ClickId(1)).unwrap();
            let mut left = [1.0; 128];
            let mut right = left;
            engine.process(&mut left, &mut right).unwrap();
            assert_eq!(left, [0.0; 128]);
            assert_eq!(right, left);
            assert_eq!(
                engine.pop_ended(),
                Some(Completion {
                    id: ClickId(1),
                    frame: 256,
                    cancelled: true
                })
            );
            assert_eq!(engine.pop_ended(), None);
        }
    }
    #[test]
    fn block_size_does_not_change_pcm_and_stereo_is_one_to_one() {
        let render = |block: usize| {
            let mut engine = ClickEngine::<1>::new(44100.0).unwrap();
            engine
                .start(
                    ClickId(1),
                    ClickParams {
                        at: 0.010013,
                        accent: true,
                    },
                )
                .unwrap();
            let mut left = [0.0; 4410];
            let mut right = left;
            for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
                engine.process(l, r).unwrap();
            }
            assert_eq!(left, right);
            assert!(left.iter().any(|v| *v != 0.0));
            left
        };
        assert_eq!(render(128), render(17));
    }
    #[test]
    fn expired_late_click_completes_without_sounding() {
        let mut engine = ClickEngine::<1>::at_frame(48000.0, 4800).unwrap();
        engine
            .start(
                ClickId(1),
                ClickParams {
                    at: 0.0,
                    accent: true,
                },
            )
            .unwrap();
        assert_eq!(engine.active(), 0);
        assert_eq!(
            engine.pop_ended(),
            Some(Completion {
                id: ClickId(1),
                frame: 4800,
                cancelled: false
            })
        );
    }
    #[test]
    fn a_late_first_pull_sounds_the_later_part_on_the_clicks_own_clock() {
        for rate in [44_100.0, 48_000.0] {
            for accent in [false, true] {
                let params = ClickParams {
                    at: 4497.25 / rate,
                    accent,
                };
                let mut timely = Click::new(ClickId(1), params, rate, 4480).unwrap();
                assert_eq!(timely.sample(4480, rate), 0.0);
                assert!(timely.pulled && !timely.started);
                assert_eq!(timely.sample(4498, rate), voice(accent, 0, rate));
                let mut late = Click::new(ClickId(2), params, rate, 4480).unwrap();
                assert_eq!(late.sample(4864, rate), voice(accent, 4864 - 4498, rate));
                assert_eq!(late.render_start_frame, 4864);
            }
        }
    }
    #[test]
    fn an_empty_first_pull_decides_the_start_before_a_later_unpulled_interval() {
        for rate in [44_100.0, 48_000.0] {
            let mut at: f64 = 4607.0 / rate;
            while at * rate <= 4607.0 {
                at = f64::from_bits(at.to_bits() + 1);
            }
            let params = ClickParams { at, accent: true };
            let mut empty = Click::new(ClickId(1), params, rate, 4480).unwrap();
            assert_eq!(empty.sample(4480, rate), 0.0);
            assert!(empty.pulled);
            assert!(!empty.started);
            assert_eq!(empty.sample(4864, rate), voice(true, 4864 - 4608, rate));
            let mut missed = Click::new(ClickId(2), params, rate, 4480).unwrap();
            assert_eq!(missed.sample(4864, rate), 0.0);
            let first = missed.sample(4865, rate);
            assert_eq!(first, voice(true, 4865 - 4608, rate));
            assert_ne!(first, 0.0);
        }
    }
    #[test]
    fn a_sounding_click_keeps_its_own_clock_across_a_gap() {
        let rate = 48_000.0;
        let mut source = Click::new(
            ClickId(1),
            ClickParams {
                at: 0.0,
                accent: true,
            },
            rate,
            0,
        )
        .unwrap();
        for frame in 0..128 {
            source.sample(frame, rate);
        }
        assert_eq!(source.sample(384, rate), voice(true, 384, rate));
    }
    #[test]
    fn observed_resume_keeps_each_clicks_own_clock() {
        for rate in [44_100.0, 48_000.0] {
            let mut engine = ClickEngine::<2>::new(rate).unwrap();
            engine
                .start(
                    ClickId(1),
                    ClickParams {
                        at: 0.0,
                        accent: true,
                    },
                )
                .unwrap();
            engine
                .start(
                    ClickId(2),
                    ClickParams {
                        at: 0.2,
                        accent: false,
                    },
                )
                .unwrap();
            engine.process(&mut [0.0; 1000], &mut [0.0; 1000]).unwrap();
            engine.resume_observed_frame(1500);
            let mut left = [0.0; 1];
            let mut right = left;
            engine.process(&mut left, &mut right).unwrap();
            assert_eq!(left[0], voice(true, 1500, rate));
            assert_eq!(left, right);
            // A click after the gap sounds whole, from its onset.
            let onset = (0.2 * rate).ceil() as usize;
            let mut rest = vec![0.0; onset + 8 - 1501];
            let mut right = rest.clone();
            engine.process(&mut rest, &mut right).unwrap();
            assert_eq!(rest[onset - 1501], voice(false, 0, rate));
        }
    }
    #[test]
    fn invalid_and_duplicate_starts_do_not_replace_live_clicks() {
        let mut engine = ClickEngine::<2>::new(48000.0).unwrap();
        for at in [-1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                engine.start(ClickId(1), ClickParams { at, accent: false }),
                Err(Error::InvalidTime)
            );
        }
        engine
            .start(
                ClickId(1),
                ClickParams {
                    at: 0.1,
                    accent: false,
                },
            )
            .unwrap();
        assert_eq!(
            engine.start(
                ClickId(1),
                ClickParams {
                    at: 0.2,
                    accent: true
                }
            ),
            Err(Error::DuplicateId)
        );
        engine.cancel_all();
        assert_eq!(engine.active(), 0);
        assert_eq!(engine.retained(), 1);
        assert_eq!(engine.pop_ended().unwrap().id, ClickId(1));
    }
}
