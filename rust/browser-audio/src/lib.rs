//! Browser-owned buffers around the production renderer, not a second engine.
//! Commands arrive outside pull. PCM publication/returns and disposal likewise
//! run outside pull; no resource deallocation or host callbacks enter rendering.
use note_audio_render::{InputBuses, Port, Renderer, BLOCK};
use note_dsp::piano::{Key, PreparedSample, SampleToken};
use std::sync::atomic::Ordering;
mod boundary;
#[cfg(feature = "desktop")]
pub mod suite;
#[cfg(feature = "desktop")]
mod suite_boundary;
pub mod wire;

// Keep the controller's compact voice format. A full mixer update must also
// fit all channel strips, the master and the trailing initialization flag.
const VOICE_FIELDS: usize = note_audio_render::voice_wire::COMMAND_FIELDS;
pub const COMMAND_FIELDS: usize = if wire::STRIPS_INITIAL < VOICE_FIELDS {
    VOICE_FIELDS
} else {
    wire::STRIPS_INITIAL + 1
};

/// The website records no audio tracks; their input buses stay empty.
const NO_TRACKS: [&[[f32; 2]]; note_audio_render::TRACKS as usize] =
    [&[]; note_audio_render::TRACKS as usize];
pub const EVENT_FIELDS: usize = 12;
/// The state poll's first meter field. Fields before it are fixed: 0 frame,
/// 1 callbacks, 2 active voices, 3 mixer tail frames, 4 fault, 5 late starts,
/// 6 piano sample credits, 7 meter frame, 8 monitoring, 9 meters requested,
/// 10 click active, 11 device nonzero, 12 alive, 13 reserved (0). From here
/// each strip (`wire::STRIPS`, the master last) holds its peak then its rms,
/// so a capacity change only lengthens the poll.
pub const STATE_METERS: usize = 14;
pub const STATE_FIELDS: usize = STATE_METERS + 2 * wire::STRIPS;

pub struct BrowserAudio {
    renderer: Option<Renderer>,
    pub port: Port,
    pub command: [f64; COMMAND_FIELDS],
    pub event: [f64; EVENT_FIELDS],
    pub state: [f64; STATE_FIELDS],
    pub external: Box<[[f32; 2]]>,
    pub monitor: Box<[[f32; 2]]>,
    pub output: Box<[f32]>,
    pub capture: Box<[[f32; 2]]>,
    meter_frame: u64,
    meters: [note_dsp::meter::Reading; wire::STRIPS],
}
impl BrowserAudio {
    pub fn new(rate: u32, first_frame: u64, uniforms: Vec<f64>) -> Result<Self, String> {
        let (renderer, port) = Renderer::at_frame(rate, first_frame, |count| {
            if uniforms.len() != count {
                return Err("Incorrect entropy buffer length".into());
            }
            Ok(uniforms)
        })?;
        Ok(Self {
            renderer: Some(renderer),
            port,
            command: [0.0; COMMAND_FIELDS],
            event: [0.0; EVENT_FIELDS],
            state: [0.0; STATE_FIELDS],
            external: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
            monitor: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
            output: vec![0.0; BLOCK * 2].into_boxed_slice(),
            capture: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
            meter_frame: first_frame,
            meters: [note_dsp::meter::Reading {
                peak: f64::NEG_INFINITY,
                rms: f64::NEG_INFINITY,
            }; wire::STRIPS],
        })
    }
    /// Actual host frame, with 1..=BLOCK stereo frames in each input/output view.
    /// Unexpected clock gaps are errors, never implicit seeks or retimed notes.
    pub fn pull(&mut self, frame: u64, frames: usize) -> u32 {
        self.output.fill(0.0);
        self.capture.fill([0.0; 2]);
        if frames == 0 || frames > BLOCK {
            return 1;
        }
        let inputs = InputBuses {
            external: &self.external[..frames],
            monitor: &self.monitor[..frames],
            tracks: NO_TRACKS,
        };
        if !inputs.valid(frames) {
            return 1;
        }
        if self
            .renderer
            .as_mut()
            .unwrap()
            .resume_observed_frame(frame)
            .is_err()
        {
            return 4;
        }
        self.renderer.as_mut().unwrap().output_to_bus(
            &mut self.output[..frames * 2],
            2,
            InputBuses {
                external: &self.external[..frames],
                monitor: &self.monitor[..frames],
                tracks: NO_TRACKS,
            },
        );
        let fault = self.port.shared.fault.load(Ordering::Acquire);
        if fault != 0 {
            return 16 + fault;
        }
        let Ok(pcm) = self.port.capture.pop() else {
            return 5;
        };
        if pcm.frame != frame || pcm.len != frames {
            return 5;
        }
        for i in 0..frames {
            self.capture[i] = [pcm.left[i], pcm.right[i]];
        }
        if let Some(m) = pcm.meters {
            self.meter_frame = m.frame;
            self.meters = m.strips;
        }
        0
    }
    pub fn observe_suspension(
        &mut self,
        marker: note_dsp::click_route::ObservedSuspension,
    ) -> Result<(), note_dsp::click_route::SuspensionError> {
        self.renderer.as_mut().unwrap().observe_suspension(marker)
    }
    /// Ordinary control poll. Reading diagnostics does not advance audio time.
    pub fn refresh_state(&mut self) {
        let s = &self.port.shared;
        self.state[..STATE_METERS].copy_from_slice(&[
            s.frame.load(Ordering::Acquire) as f64,
            s.callbacks.load(Ordering::Acquire) as f64,
            s.active.load(Ordering::Acquire) as f64,
            s.mixer_tail_frames.load(Ordering::Acquire) as f64,
            s.fault.load(Ordering::Acquire) as f64,
            s.late_starts.load(Ordering::Acquire) as f64,
            self.port.commands.piano_sample_credits() as f64,
            self.meter_frame as f64,
            f64::from(s.monitor_enabled.load(Ordering::Acquire)),
            f64::from(s.meters_requested.load(Ordering::Acquire)),
            s.click_active.load(Ordering::Acquire) as f64,
            s.device_nonzero.load(Ordering::Acquire) as f64,
            f64::from(s.alive.load(Ordering::Acquire)),
            0.0,
        ]);
        for (strip, meter) in self.meters.iter().enumerate() {
            self.state[STATE_METERS + strip * 2] = meter.peak;
            self.state[STATE_METERS + strip * 2 + 1] = meter.rms;
        }
    }
    /// Actual PCM ownership returns are collected outside the render callback.
    /// The event is copied before the ordinary-owner sample buffers are freed.
    pub fn collect_sample(&mut self) -> bool {
        let Some(sample) = self.port.take_returned_piano_sample() else {
            return false;
        };
        let info = sample.pcm.info();
        self.event = [
            8.0,
            sample.token.slot as f64,
            sample.token.generation as f64,
            sample.key.root as f64,
            sample.key.layer as f64,
            (info.frames * info.channels * 4) as f64,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ];
        true
    }
}
impl Drop for BrowserAudio {
    fn drop(&mut self) {
        // Called by ordinary control teardown only. The renderer's destructor
        // closes its ownership before queued publications can be reclaimed.
        self.renderer.take();
        let _ = self.port.discard_piano_after_device_drop();
    }
}

/// Writable staging belongs to control messages. Once prepared, its views must
/// no longer be used; a refused publication retains PCM here for retry.
pub struct SampleStage {
    key: Key,
    rate: f64,
    left: Box<[f32]>,
    right: Option<Box<[f32]>>,
    prepared: Option<note_dsp::sample::Pcm>,
    consumed: bool,
}
impl SampleStage {
    pub fn new(key: Key, rate: f64, frames: usize, channels: usize) -> Option<Self> {
        if !(8000.0..=384000.0).contains(&rate)
            || !rate.is_finite()
            || frames == 0
            || frames > note_dsp::sample::MAX_FRAMES
            || !(1..=2).contains(&channels)
            || !(21..=108).contains(&key.root)
            || !(key.root - 21).is_multiple_of(3)
            || ![3, 7, 11, 15].contains(&key.layer)
        {
            return None;
        }
        fn zeros(n: usize) -> Option<Box<[f32]>> {
            let mut v = Vec::new();
            v.try_reserve_exact(n).ok()?;
            v.resize(n, 0.0);
            Some(v.into_boxed_slice())
        }
        Some(Self {
            key,
            rate,
            left: zeros(frames)?,
            right: if channels == 2 {
                Some(zeros(frames)?)
            } else {
                None
            },
            prepared: None,
            consumed: false,
        })
    }
    pub fn channel_mut(&mut self, channel: usize) -> Option<&mut [f32]> {
        if self.prepared.is_some() || self.consumed {
            return None;
        }
        match channel {
            0 => Some(&mut self.left),
            1 => self.right.as_deref_mut(),
            _ => None,
        }
    }
    fn prepare(&mut self) -> Result<(), u32> {
        if self.prepared.is_none() {
            if !self
                .left
                .iter()
                .chain(self.right.iter().flatten())
                .all(|v| v.is_finite())
            {
                return Err(1);
            }
            self.prepared = Some(
                note_dsp::sample::Pcm::new(
                    self.rate,
                    std::mem::take(&mut self.left),
                    self.right.take(),
                )
                .map_err(|_| 1u32)?,
            );
        }
        Ok(())
    }
    pub fn publish(&mut self, host: &mut BrowserAudio) -> Result<SampleToken, u32> {
        if self.consumed {
            return Err(wire::INVALID);
        }
        if host.port.commands.available() == 0 {
            return Err(wire::FULL);
        }
        self.prepare()?;
        let token = host
            .port
            .commands
            .reserve_piano_sample()
            .ok_or(wire::FULL)?;
        let result = self.publish_reserved(host, token);
        if result.is_err() {
            host.port.commands.release_piano_reservation(token);
        }
        result
    }
    /// The caller reserved this token before dispatching bounded preparation.
    /// Refusal retains both its unpublished reservation and this stage's PCM.
    pub fn publish_reserved(
        &mut self,
        host: &mut BrowserAudio,
        token: SampleToken,
    ) -> Result<SampleToken, u32> {
        if self.consumed {
            return Err(wire::INVALID);
        }
        if host.port.commands.available() == 0 {
            return Err(wire::FULL);
        }
        self.prepare()?;
        let sample = PreparedSample {
            token,
            key: self.key,
            pcm: self.prepared.take().unwrap(),
        };
        match host.port.commands.publish_piano_sample(sample) {
            Ok(()) => {
                self.consumed = true;
                Ok(token)
            }
            Err(rejected) => {
                let code = if rejected.error == note_dsp::Error::Capacity {
                    wire::FULL
                } else {
                    wire::INVALID
                };
                self.prepared = Some(rejected.sample.pcm);
                Err(code)
            }
        }
    }
}
