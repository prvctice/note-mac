//! Native adapters: platform entropy during preparation, CPAL sample conversion
//! at the device edge. Shared Rust owns rendering, queues and resource lifetime.
use crate::audio_input;
pub use note_audio_render::input_profile;
#[cfg(target_os = "macos")]
pub use note_audio_render::{AudioWorkgroup, TrackWorkgroupControl};
use note_audio_render::Output;
pub use note_audio_render::{
    Ack, Applied, ClickAck, ClickPort, CommandPort, Control, Message, MeterFrame, MixerControl,
    Fault, OrganControl, Pcm, PlanStatus, Port, SampleOperation, Shared, TrackSound, BLOCK, CLICK_VOICES,
    DRAIN_SECONDS, NO_SPECTRUM, ORGAN_DESTINATIONS, TRACKS, VOICES, SpectrumFrame,
    spectrum_band, spectrum_request, strip_control, strip_parameters,
};
/// A live spectrum band under this (dBFS) is silence (note_dsp::spectrum::FLOOR).
pub const SPECTRUM_FLOOR: f32 = note_dsp::spectrum::FLOOR;
/// The live spectrum's band centres (Hz).
pub const SPECTRUM_CENTRES: [f64; note_dsp::spectrum::BANDS] = note_dsp::spectrum::CENTRES;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};
/// The native output graph. A handle: the graph itself is boxed once at
/// preparation, so lending the renderer to a stream, adopting it in the
/// device callback and returning it move a few pointers, never the
/// tens-of-KiB graph through the audio thread's stack (see
/// `device::output_worker::stack`).
pub struct Renderer {
    inner: Box<note_audio_render::Renderer>,
    tracks: Box<TrackRender>,
    port: Option<Box<TrackPort>>,
    /// Listen…: heard by the device only (preview.rs).
    preview: Option<Box<crate::preview::PreviewPlayer>>,
    pub(crate) close_fade: Arc<WindowCloseFade>,
}
/// A fresh callback must confirm silence for this close, even if the
/// monitor was muted earlier and subsequently enabled again.
#[derive(Default)]
pub(crate) struct WindowCloseFade(AtomicU8);
impl WindowCloseFade {
    const REQUESTED: u8 = 1;
    const SILENT: u8 = 2;

    pub(crate) fn request(&self) {
        self.0.store(Self::REQUESTED, Ordering::Release);
    }
    pub(crate) fn silent(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::SILENT
    }
}
/// Per-track monitor routing for live input (`AudioRoute`).
pub type MonitorRoutes = [AtomicU8; TRACKS as usize];
/// A track's live input route into its strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioRoute {
    Off = 0,
    Mono1 = 1,
    Mono2 = 2,
    Stereo = 3,
}
/// The control side of the audio-track render state: everything the host
/// needs to record and play audio tracks with this renderer.
pub struct TrackPort {
    pub clips: audio_input::ClipControl,
    pub anchor: Arc<audio_input::AnchorCell>,
    pub routes: Arc<MonitorRoutes>,
    pub processor: audio_input::InputProcessor,
    pub record: audio_input::RecordConsumer,
    pub input: Arc<audio_input::InputShared>,
    /// The renderer's shared state: `monitor_latency` (seam B) is where
    /// every bus and the click lane meet at the monitor, published every
    /// block, so takes are placed by what the performer actually hears.
    pub shared: Arc<Shared>,
    pub rate: u32,
}
/// Audio tracks on the output callback: loaded takes and monitored input
/// become each track's input bus. Fixed storage; nothing allocates here.
struct TrackRender {
    send_gate: Option<crate::audio_send::RenderGate>,
    clips: audio_input::ClipPlayer,
    monitor: audio_input::MonitorResampler,
    anchor: Arc<audio_input::AnchorCell>,
    routes: Arc<MonitorRoutes>,
    input: Arc<audio_input::InputShared>,
    shared: Arc<Shared>,
    buses: Box<[[[f32; 2]; audio_input::MAX_PULL]; TRACKS as usize]>,
    live: Box<[[f32; 2]; audio_input::MAX_PULL]>,
    /// Each track's monitored input gain as it glides to the track's
    /// (`InputShared::gain`; the take writer applies the same gain).
    gains: [audio_input::gain::Ramp; TRACKS as usize],
    rate: u32,
}
impl TrackRender {
    fn new(rate: u32, shared: Arc<Shared>) -> (Self, TrackPort) {
        let (clips, player) = audio_input::clip_channel(rate);
        let (processor, record, monitor, input) = audio_input::input_rings();
        let anchor = Arc::new(audio_input::AnchorCell::new());
        let routes: Arc<MonitorRoutes> = Arc::new(std::array::from_fn(|_| AtomicU8::new(0)));
        (
            Self {
                send_gate: None,
                clips: player,
                monitor: audio_input::MonitorResampler::new(rate, monitor, input.clone()),
                anchor: anchor.clone(),
                routes: routes.clone(),
                input: input.clone(),
                shared: shared.clone(),
                // Built on the heap a track at a time: the whole set (128
                // KiB with four tracks) never sits on the stack, even
                // unoptimized.
                buses: (0..TRACKS)
                    .map(|_| [[0.0; 2]; audio_input::MAX_PULL])
                    .collect::<Vec<_>>()
                    .into_boxed_slice()
                    .try_into()
                    .expect("one bus per track"),
                live: Box::new([[0.0; 2]; audio_input::MAX_PULL]),
                gains: [audio_input::gain::Ramp::at(1.0); TRACKS as usize],
                rate,
            },
            TrackPort {
                clips,
                anchor,
                routes,
                processor,
                record,
                input,
                shared,
                rate,
            },
        )
    }
    /// Apply the clip player's queued commands without rendering a frame.
    fn service(&mut self) {
        let frame = self.shared.frame.load(Ordering::Acquire);
        let mut used = [false; TRACKS as usize];
        self.clips.render(frame, 0, &mut self.buses, &mut used);
    }
    /// Fill the track buses for `frames` frames from the renderer's clock.
    /// Returns which tracks have sound.
    fn prepare(&mut self, frames: usize) -> [bool; TRACKS as usize] {
        let frame = self.shared.frame.load(Ordering::Acquire);
        let mut used = [false; TRACKS as usize];
        self.clips.render(frame, frames, &mut self.buses, &mut used);
        let live = &mut self.live[..frames];
        // Every pull, monitoring or not: while it is off the resampler drains
        // its ring and resets, so resuming never replays stale input.
        self.monitor.render(live);
        let monitoring = self.input.monitoring.load(Ordering::Acquire);
        for (track, route) in self.routes.iter().enumerate() {
            let target = self.input.gain.get(track);
            let route = route.load(Ordering::Acquire);
            let ramp = &mut self.gains[track];
            if !monitoring || route == AudioRoute::Off as u8 {
                // Nothing sounds through it: the next monitored sample
                // starts at the track's gain, not gliding from an old one.
                ramp.snap(target);
                continue;
            }
            used[track] = true;
            for (out, x) in self.buses[track][..frames].iter_mut().zip(live.iter()) {
                let g = ramp.next(target, self.rate);
                let x = match route {
                    1 => [x[0], x[0]],
                    2 => [x[1], x[1]],
                    _ => *x,
                };
                out[0] += x[0] * g;
                out[1] += x[1] * g;
            }
        }
        used
    }
}
/// Platform noise for the host-noise (`random: "host"`) bursts: the
/// built-ins' at renderer preparation and every custom plan's. Uniform in
/// [0, 1) with 53-bit resolution. Ordinary-thread preparation only.
pub(crate) fn host_entropy(count: usize) -> Result<Vec<f64>, String> {
    if let Some(mut state) = SEEDED.get() {
        let values = (0..count)
            .map(|_| (splitmix64(&mut state) >> 11) as f64 * (1.0 / 9007199254740992.0))
            .collect();
        SEEDED.set(Some(state));
        return Ok(values);
    }
    let mut bytes = vec![0u8; count * 8];
    getrandom::fill(&mut bytes)
        .map_err(|e| format!("Host noise (burst entropy) preparation failed: {e}"))?;
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| (u64::from_le_bytes(*b) >> 11) as f64 * (1.0 / 9007199254740992.0))
        .collect())
}
thread_local! {
    /// This thread's seeded host noise (`SeededEntropy`), if any.
    static SEEDED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
/// While it lives, host noise prepared on this thread (a renderer's
/// built-ins, every custom and library plan) comes from `seed` instead of
/// the platform: an offline render (`crate::bounce`) prepares the same
/// noise every time, so it renders the same bytes. Ends when dropped.
pub struct SeededEntropy {
    previous: Option<u64>,
}
impl SeededEntropy {
    pub fn enter(seed: u64) -> Self {
        Self {
            previous: SEEDED.replace(Some(seed)),
        }
    }
}
impl Drop for SeededEntropy {
    fn drop(&mut self) {
        SEEDED.set(self.previous);
    }
}
impl Renderer {
    pub fn new(rate: u32) -> Result<(Self, Port), String> {
        Self::with_mix(rate, note_dsp::mixer::Mix::FULL)
    }
    /// [`Self::new`] keeping `mix` of the mix (`note_dsp::mixer::Mix`):
    /// an offline stem render.
    pub fn with_mix(rate: u32, mix: note_dsp::mixer::Mix) -> Result<(Self, Port), String> {
        let (inner, port) = note_audio_render::Renderer::desktop_mix(rate, host_entropy, mix)?;
        let (tracks, track_port) = TrackRender::new(rate, port.shared.clone());
        Ok((
            Self {
                inner: Box::new(inner),
                tracks: Box::new(tracks),
                port: Some(Box::new(track_port)),
                preview: None,
                close_fade: Arc::default(),
            },
            port,
        ))
    }
    #[cfg(test)]
    fn wrap(inner: note_audio_render::Renderer, port: &Port) -> Self {
        let (tracks, track_port) = TrackRender::new(48000, port.shared.clone());
        Self {
            inner: Box::new(inner),
            tracks: Box::new(tracks),
            port: Some(Box::new(track_port)),
            preview: None,
            close_fade: Arc::default(),
        }
    }
    /// Prepare the live playback workers on the ordinary thread that opens the device.
    pub fn enable_track_workers(&mut self) {
        self.inner.enable_track_workers();
    }
    pub(crate) fn enable_offline_workers(&mut self) {
        self.inner.enable_offline_workers();
    }
    #[cfg(target_os = "macos")]
    pub fn track_workgroup_control(&self) -> Option<TrackWorkgroupControl> {
        self.inner.track_workgroup_control()
    }
    #[cfg(target_os = "macos")]
    pub fn set_track_workgroup(&self, group: Option<AudioWorkgroup>) -> usize {
        self.track_workgroup_control().map_or(0, |c| c.bind(group.as_ref()))
    }

    /// (Chunks using track jobs, jobs actually completed by auxiliary threads).
    pub fn track_render_stats(&self) -> (u64, u64) {
        let shared = &self.tracks.shared;
        (
            shared.parallel_track_blocks.load(Ordering::Relaxed),
            shared.helper_track_jobs.load(Ordering::Relaxed),
        )
    }
    /// (Chunks using mixer jobs, mixer jobs actually run by helpers).
    pub fn mix_render_stats(&self) -> (u64, u64) {
        let shared = &self.tracks.shared;
        (
            shared.parallel_mix_blocks.load(Ordering::Relaxed),
            shared.helper_mix_jobs.load(Ordering::Relaxed),
        )
    }

    /// Take queued commands (the graph's and the audio tracks' clip
    /// installs) without rendering: the clock does not move
    /// (`note_audio_render::Renderer::service`). Offline renders only.
    pub fn service(&mut self) {
        self.tracks.service();
        self.inner.service();
    }
    // The gate travels with the heap-allocated graph across stream handoffs.
    pub(crate) fn send_gate(&mut self) -> &mut Option<crate::audio_send::RenderGate> {
        &mut self.tracks.send_gate
    }
    /// The audio-track control port, once (before lending to a stream).
    /// Give this renderer Listen…'s output-only route, before it is lent to
    /// a stream. The host keeps the control side.
    pub fn attach_preview(&mut self) -> crate::preview::PreviewControl {
        let (control, player) = crate::preview::preview_channel(self.tracks.rate);
        self.preview = Some(Box::new(player));
        control
    }
    pub fn take_tracks(&mut self) -> Option<TrackPort> {
        self.port.take().map(|port| *port)
    }
    /// Test seam: `false` renders every voice one frame at a time (no
    /// render-ahead), the reference for the live-arrival null tests.
    #[doc(hidden)]
    pub fn set_render_ahead(&mut self, on: bool) {
        self.inner.set_render_ahead(on);
    }
    pub fn output_to_device<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
    ) {
        self.output_to_device_at(output, channels, None);
    }
    /// Device output with the callback's stamp (`device::timing`): when its
    /// first frame is heard and the device clock now, which is read again
    /// here on the process clock. They anchor recordings to the renderer
    /// clock.
    pub fn output_to_device_at<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        stamp: Option<(u64, u64)>,
    ) {
        if channels == 0 || !output.len().is_multiple_of(channels) {
            self.inner
                .output_to_device(&mut DeviceBuffer(output), channels);
            return;
        }
        let mono = audio_input::mono_ns();
        // Check before rendering so the callback containing the last part of
        // the fade has returned to the device before we acknowledge silence.
        let confirm_silence = self.close_fade.0.load(Ordering::Acquire)
            == WindowCloseFade::REQUESTED && self.inner.monitor_silent();
        let frame = self.tracks.shared.frame.load(Ordering::Acquire);
        let (playback, callback) = stamp.unwrap_or((mono, mono));
        self.tracks
            .anchor
            .write(frame, playback, callback, mono, self.tracks.rate);
        let level = self.inner.monitor_level();
        for chunk in output.chunks_mut(audio_input::MAX_PULL * channels) {
            let frames = chunk.len() / channels;
            let used = self.tracks.prepare(frames);
            let buses = &self.tracks.buses;
            let inputs = note_audio_render::InputBuses {
                tracks: std::array::from_fn(|t| {
                    if used[t] {
                        &buses[t][..frames]
                    } else {
                        &[][..]
                    }
                }),
                ..Default::default()
            };
            match self.preview.as_mut().and_then(|p| p.render(frames, level)) {
                None => self
                    .inner
                    .output_to_device_with(&mut DeviceBuffer(chunk), channels, inputs),
                Some(add) => self.inner.output_to_device_with(
                    &mut Listening { out: chunk, add, channels },
                    channels,
                    inputs,
                ),
            }
        }
        if confirm_silence && !output.is_empty() && self.inner.monitor_silent() {
            self.close_fade.0.store(WindowCloseFade::SILENT, Ordering::Release);
        }
    }
    pub fn output<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        audible: bool,
    ) {
        self.inner
            .output(&mut DeviceBuffer(output), channels, audible);
    }
}
struct DeviceBuffer<'a, T>(&'a mut [T]);
impl<T: cpal::Sample + cpal::FromSample<f32>> Output for DeviceBuffer<'_, T> {
    fn sample_count(&self) -> usize {
        self.0.len()
    }
    fn fill_silence(&mut self) {
        self.0.fill(T::EQUILIBRIUM);
    }
    fn write_sample(&mut self, index: usize, value: f32) -> bool {
        let value = T::from_sample(value);
        self.0[index] = value;
        value != T::EQUILIBRIUM
    }
}

/// The device buffer with Listen…'s excerpt added to its first two channels.
struct Listening<'a, T> {
    out: &'a mut [T],
    add: &'a [[f32; 2]],
    channels: usize,
}
impl<T: cpal::Sample + cpal::FromSample<f32>> Output for Listening<'_, T> {
    fn sample_count(&self) -> usize {
        self.out.len()
    }
    fn fill_silence(&mut self) {
        self.out.fill(T::EQUILIBRIUM);
    }
    fn write_sample(&mut self, index: usize, value: f32) -> bool {
        let (frame, channel) = (index / self.channels, index % self.channels);
        let add = self.add.get(frame).map_or(0.0, |f| match (self.channels, channel) {
            (1, _) => (f[0] + f[1]) * 0.5,
            (_, 0 | 1) => f[channel],
            _ => 0.0,
        });
        DeviceBuffer(&mut *self.out).write_sample(index, (value + add).clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
#[allow(dead_code, unused_imports)]
#[path = "../../../tests/reference/native-render-original/mod.rs"]
mod original;
#[cfg(test)]
fn fill_entropy(bytes: &mut [u8]) -> Result<(), &'static str> {
    let mut state = 0x14722ab_u64;
    for value in bytes {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *value = state as u8;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use note_audio_render as shared;
    use note_dsp::{
        instrument::Instrument,
        live_timing::VoiceToken,
        piano::{Bindings, Key, PreparedSample, SampleToken},
        sample::Pcm as Sample,
        strip::Field,
        RenderCommand, VoiceParams,
    };
    use std::{fmt::Debug, sync::atomic::Ordering};
    fn sample(token: SampleToken, layer: u8) -> PreparedSample {
        PreparedSample {
            token,
            key: Key { root: 60, layer },
            pcm: Sample::new(
                48000.0,
                (0..4096)
                    .map(|i| ((i * 17 % 193) as f32 - 96.0) / 512.0)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
                Some(
                    (0..4096)
                        .map(|i| ((i * 11 % 137) as f32 - 68.0) / 512.0)
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                ),
            )
            .unwrap(),
        }
    }
    macro_rules! setup {
        ($port:ident,$m:ident) => {{
            let tokens = [
                $port.commands.reserve_piano_sample().unwrap(),
                $port.commands.reserve_piano_sample().unwrap(),
            ];
            for (token, layer) in tokens.into_iter().zip([7, 11]) {
                $port
                    .commands
                    .publish_piano_sample(sample(token, layer))
                    .unwrap();
            }
            $port.shared.meters_requested.store(true, Ordering::Release);
            $port.shared.monitor_enabled.store(true, Ordering::Release);
            for code in 0..9 {
                let params = VoiceParams {
                    midi: 60.0,
                    velocity: 0.6,
                    start_time: 0.012,
                    ..Default::default()
                };
                // Track 0, track 1 or the backing (after every track).
                let destination = [0, 1, $m::TRACKS as usize][code as usize % 3];
                let control = match code {
                    0 => $m::Control::Start {
                        params,
                        destination,
                    },
                    6 => $m::Control::StartOrgan {
                        params,
                        destination,
                        options: Default::default(),
                    },
                    7 | 8 => $m::Control::StartPendingPiano {
                        params,
                        destination,
                        instrument: Instrument::from_code(code).unwrap(),
                    },
                    _ => $m::Control::StartInstrument {
                        params,
                        destination,
                        instrument: Instrument::from_code(code).unwrap(),
                    },
                };
                let token = VoiceToken {
                    slot: code + 1,
                    generation: 1,
                };
                $port.commands.push($m::Message { token, control }).unwrap();
                if code >= 7 {
                    $port
                        .commands
                        .push($m::Message {
                            token,
                            control: $m::Control::AttachPiano {
                                bindings: Bindings(tokens.map(Some)),
                                semitones: 0.0,
                            },
                        })
                        .unwrap();
                }
            }
            tokens
        }};
    }
    macro_rules! edit {
        ($port:ident,$m:ident,$block:ident,$tokens:ident) => {{
            if $block == 8 {
                $port
                    .commands
                    .mixer($m::MixerControl::Strip {
                        strip: 0,
                        field: Field::Low,
                        value: 6.0,
                    })
                    .unwrap();
                $port
                    .commands
                    .mixer($m::MixerControl::Sound {
                        volume: 0.4,
                        reverb: 0.7,
                    })
                    .unwrap();
            }
            if $block == 10 {
                $port.shared.monitor_enabled.store(false, Ordering::Release);
            }
            if $block == 14 {
                $port.shared.monitor_enabled.store(true, Ordering::Release);
            }
            if $block == 18 {
                for slot in 1..=9 {
                    $port
                        .commands
                        .push($m::Message {
                            token: VoiceToken {
                                slot,
                                generation: 1,
                            },
                            control: $m::Control::Render(RenderCommand::Disconnect),
                        })
                        .unwrap();
                }
            }
            if $block == 19 {
                for token in $tokens {
                    $port.commands.retire_piano_sample(token).unwrap();
                }
            }
        }};
    }
    fn compare<T: cpal::Sample + cpal::FromSample<f32> + Debug>(channels: usize) {
        let (inner, mut port) = shared::Renderer::new(48000, |n| {
            let mut b = vec![0; n * 8];
            fill_entropy(&mut b).unwrap();
            Ok(b.as_chunks::<8>()
                .0
                .iter()
                .map(|b| (u64::from_le_bytes(*b) >> 11) as f64 * (1.0 / 9007199254740992.0))
                .collect())
        })
        .unwrap();
        let mut current = Renderer::wrap(inner, &port);
        let (mut previous, mut old) = original::Renderer::new(48000).unwrap();
        let tokens = setup!(port, shared);
        let old_tokens = setup!(old, original);
        assert_eq!(tokens, old_tokens);
        for block in 0..90 {
            edit!(port, shared, block, tokens);
            edit!(old, original, block, old_tokens);
            let frames = [1, 127, 128, 256, 257, 511][block % 6];
            let mut a = vec![T::EQUILIBRIUM; frames * channels];
            let mut b = a.clone();
            current.output_to_device(&mut a, channels);
            previous.output_to_device(&mut b, channels);
            assert_eq!(a, b, "block {block}, channels {channels}");
            loop {
                let a = port.capture.pop();
                let b = old.capture.pop();
                assert_eq!(a.is_ok(), b.is_ok());
                let (Ok(a), Ok(b)) = (a, b) else {
                    break;
                };
                assert_eq!(a.frame, b.frame);
                assert_eq!(a.len, b.len);
                assert_eq!(a.left, b.left);
                assert_eq!(a.right, b.right);
                // (The drums' meter is new: the original has none. The
                // original has two tracks: the later ones, silent, sit
                // between them and the master.)
                let a_meters = a.meters.map(|m| {
                    let s = &m.strips;
                    assert!(s[2..TRACKS as usize]
                        .iter()
                        .all(|r| r.peak == f64::NEG_INFINITY && r.rms == f64::NEG_INFINITY));
                    (m.frame, [s[0], s[1], s[TRACKS as usize]])
                });
                assert_eq!(
                    format!("{:?}", a_meters),
                    format!("{:?}", b.meters.map(|m| (m.frame, m.strips)))
                );
            }
            loop {
                let a = port.acknowledgments.pop();
                let b = old.acknowledgments.pop();
                assert_eq!(a.is_ok(), b.is_ok());
                let (Ok(a), Ok(b)) = (a, b) else {
                    break;
                };
                // The backing's destination number follows the track count.
                let backing = |n: u32| format!("destination: {n},");
                assert_eq!(
                    format!("{a:?}").replace(&backing(TRACKS), &backing(original::TRACKS)),
                    format!("{b:?}")
                );
            }
            loop {
                let a = port.take_returned_piano_sample();
                let b = old.take_returned_piano_sample();
                assert_eq!(a.is_some(), b.is_some());
                let (Some(a), Some(b)) = (a, b) else {
                    break;
                };
                assert_eq!(a.token, b.token);
                assert_eq!(a.pcm.channel(0), b.pcm.channel(0));
            }
            for (a, b) in [
                (&port.shared.frame, &old.shared.frame),
                (&port.shared.callbacks, &old.shared.callbacks),
                (&port.shared.device_nonzero, &old.shared.device_nonzero),
                (
                    &port.shared.mixer_tail_frames,
                    &old.shared.mixer_tail_frames,
                ),
            ] {
                assert_eq!(a.load(Ordering::Acquire), b.load(Ordering::Acquire));
            }
            assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        }
        assert_eq!(port.commands.piano_sample_credits(), 0);
        assert_eq!(old.commands.piano_sample_credits(), 0);
    }
    /// One note a saved setting or loop document plays.
    #[derive(Clone, Copy)]
    struct Play {
        instrument: Instrument,
        params: VoiceParams,
        registration: note_dsp::organ::Registration,
        destination: usize,
    }
    fn fixture(path: &str) -> serde_json::Value {
        let path = format!("{}/../../tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    /// Deterministic recordings for any (root, layer).
    fn recording(token: SampleToken, key: Key) -> PreparedSample {
        let seed = u32::from(key.root) * 31 + u32::from(key.layer);
        let wave = |k: u32| {
            (0..9600)
                .map(|i| ((i * (17 + k) + seed) % 211) as f32 / 211.0 - 0.5)
                .collect::<Vec<_>>()
                .into_boxed_slice()
        };
        PreparedSample {
            token,
            key,
            pcm: Sample::new(48000.0, wave(0), Some(wave(3))).unwrap(),
        }
    }
    /// Play the notes on the live renderer (compiled definitions) and on the
    /// frozen original renderer (hand-written instruments) with identical
    /// messages; every device and capture sample must match.
    fn plays_match(
        plays: &[Play],
        organ: Option<(
            note_dsp::organ_cabinet::Speed,
            note_dsp::organ_cabinet::Chorus,
        )>,
    ) {
        let (inner, mut port) = shared::Renderer::new(48000, |n| {
            let mut b = vec![0; n * 8];
            fill_entropy(&mut b).unwrap();
            Ok(b.as_chunks::<8>()
                .0
                .iter()
                .map(|b| (u64::from_le_bytes(*b) >> 11) as f64 * (1.0 / 9007199254740992.0))
                .collect())
        })
        .unwrap();
        let mut current = Renderer::wrap(inner, &port);
        let (mut previous, mut old) = original::Renderer::new(48000).unwrap();
        port.shared.monitor_enabled.store(true, Ordering::Release);
        old.shared.monitor_enabled.store(true, Ordering::Release);
        if let Some((speed, chorus)) = organ {
            port.commands
                .organ(shared::OrganControl {
                    speed: Some(speed),
                    chorus: Some(chorus),
                    requested_at: 0.0,
                })
                .unwrap();
            old.commands
                .organ(original::OrganControl {
                    speed: Some(speed),
                    chorus: Some(chorus),
                    requested_at: 0.0,
                })
                .unwrap();
        }
        let instruments = shared::instruments().unwrap();
        let mut published = [Vec::new(), Vec::new()];
        macro_rules! play {
            ($port:ident, $m:ident, $slot:expr, $p:expr, $published:expr) => {{
                let published: &mut Vec<(Key, SampleToken)> = $published;
                let p: &Play = $p;
                let token = VoiceToken {
                    slot: $slot,
                    generation: 1,
                };
                let (params, destination) = (p.params, p.destination);
                let control = match p.instrument {
                    Instrument::Glass => $m::Control::Start {
                        params,
                        destination,
                    },
                    Instrument::Organ => $m::Control::StartOrgan {
                        params,
                        destination,
                        options: note_dsp::organ::Options {
                            registration: p.registration,
                            percussion: true,
                        },
                    },
                    Instrument::Piano | Instrument::Felt => $m::Control::StartPendingPiano {
                        params,
                        destination,
                        instrument: p.instrument,
                    },
                    instrument => $m::Control::StartInstrument {
                        params,
                        destination,
                        instrument,
                    },
                };
                $port.commands.push($m::Message { token, control }).unwrap();
                if matches!(p.instrument, Instrument::Piano | Instrument::Felt) {
                    let plan = instruments
                        .sample_plan(p.instrument, 48000.0, params)
                        .unwrap();
                    let mut bindings = Bindings([None; 2]);
                    for (i, layer) in plan.layers[..plan.required].iter().enumerate() {
                        let key = Key {
                            root: plan.root,
                            layer: layer.velocity,
                        };
                        // One resident recording per key, shared by its notes.
                        let sample = match published.iter().find(|(k, _)| *k == key) {
                            Some((_, token)) => *token,
                            None => {
                                let token = $port.commands.reserve_piano_sample().unwrap();
                                $port
                                    .commands
                                    .publish_piano_sample(recording(token, key))
                                    .unwrap();
                                published.push((key, token));
                                token
                            }
                        };
                        bindings.0[i] = Some(sample);
                    }
                    $port
                        .commands
                        .push($m::Message {
                            token,
                            control: $m::Control::AttachPiano {
                                bindings,
                                semitones: 0.0,
                            },
                        })
                        .unwrap();
                }
            }};
        }
        for (i, p) in plays.iter().enumerate() {
            let [live, frozen] = &mut published;
            play!(port, shared, i as u32 + 1, p, live);
            play!(old, original, i as u32 + 1, p, frozen);
        }
        let mut heard = false;
        // Until 0.6 s after the last onset.
        let end = plays
            .iter()
            .map(|p| p.params.start_time)
            .fold(0.0, f64::max)
            + 0.6;
        let mut rendered = 0;
        for block in 0.. {
            if rendered as f64 >= end * 48000.0 {
                break;
            }
            let frames = [256, 128, 511][block % 3];
            rendered += frames;
            let mut a = vec![0.0f32; frames * 2];
            let mut b = a.clone();
            current.output_to_device(&mut a, 2);
            previous.output_to_device(&mut b, 2);
            assert_eq!(a, b, "block {block}");
            heard |= a.iter().any(|s| s.abs() > 1e-4);
            while let (Ok(a), Ok(b)) = (port.capture.pop(), old.capture.pop()) {
                assert_eq!((a.frame, a.len), (b.frame, b.len));
                assert_eq!((a.left, a.right), (b.left, b.right));
            }
            while let (Ok(a), Ok(b)) = (port.acknowledgments.pop(), old.acknowledgments.pop()) {
                assert_eq!(format!("{a:?}"), format!("{b:?}"));
                assert!(!format!("{a:?}").contains("Rejected"), "{a:?}");
            }
            assert_eq!(
                (
                    port.shared.fault.load(Ordering::Acquire),
                    old.shared.fault.load(Ordering::Acquire)
                ),
                (0, 0)
            );
        }
        assert!(heard, "the saved notes sound");
    }
    /// The hand-written mapping of the app's Organ settings (before the
    /// definitions), kept here as the reference.
    fn reference_organ(
        registration: &str,
        chorus: &str,
        rotary: &str,
    ) -> (
        note_dsp::organ::Registration,
        note_dsp::organ_cabinet::Chorus,
        note_dsp::organ_cabinet::Speed,
    ) {
        use note_dsp::{
            organ::Registration as R,
            organ_cabinet::{Chorus as C, Speed as S},
        };
        (
            match registration {
                "jazz" => R::Jazz,
                "gospel" => R::Gospel,
                "mellow" => R::Mellow,
                _ => R::Original,
            },
            match chorus {
                "warm" => C::Warm,
                "wide" => C::Wide,
                _ => C::Off,
            },
            match rotary {
                "still" => S::Still,
                "fast" => S::Fast,
                _ => S::Slow,
            },
        )
    }
    /// Saved settings (tests/fixtures/settings-golden.json, what loadSettings
    /// makes of each stored document) select the same engine values and
    /// sound the same: the selected instrument and every per-instrument
    /// `instrumentSounds` stash with their attack, release and brightness,
    /// and the Organ's registration, chorus and rotary settings.
    #[test]
    fn saved_settings_select_the_same_engine_values_and_sound() {
        let instruments = shared::instruments().unwrap();
        let golden = fixture("settings-golden.json");
        let mut settings: Vec<serde_json::Value> = golden["fixtures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["loaded"].clone())
            .collect();
        settings.dedup();
        let mut checked = 0;
        for loaded in &settings {
            let text = |key: &str| loaded[key].as_str().unwrap_or("").to_owned();
            let (registration, chorus, rotary) = (
                text("organRegistration"),
                text("organChorus"),
                text("rotary"),
            );
            let reference = reference_organ(&registration, &chorus, &rotary);
            assert_eq!(instruments.organ_registration(&registration), reference.0);
            assert_eq!(instruments.organ_chorus(&chorus), reference.1);
            assert_eq!(instruments.organ_speed(&rotary), reference.2);
            let sound = |value: &serde_json::Value, key: &str, fallback: f64| {
                value[key].as_f64().unwrap_or(fallback)
            };
            let top = (
                sound(loaded, "attackMs", 16.0),
                sound(loaded, "releaseMs", 700.0),
                sound(loaded, "brightness", 8500.0),
            );
            let mut sounds = vec![(text("instrument"), top)];
            if let Some(stash) = loaded["instrumentSounds"].as_object() {
                for (id, entry) in stash {
                    let entry = (
                        sound(entry, "attackMs", top.0),
                        sound(entry, "releaseMs", top.1),
                        sound(entry, "brightness", top.2),
                    );
                    sounds.push((id.clone(), entry));
                }
            }
            let mut plays = Vec::new();
            for (id, (attack, release, brightness)) in sounds {
                let instrument = Instrument::from_id(&id).unwrap();
                assert_eq!(instruments.get(instrument).id(), id);
                for (n, (midi, velocity)) in [(48.0, 0.5), (60.0, 0.8), (67.5, 0.3)]
                    .into_iter()
                    .enumerate()
                {
                    plays.push(Play {
                        instrument,
                        params: VoiceParams {
                            midi,
                            velocity,
                            start_time: 0.012 + 0.07 * (plays.len() + n) as f64,
                            release: release / 1000.0,
                            brightness: brightness / 8500.0,
                            attack: attack / 1000.0,
                            ..Default::default()
                        },
                        registration: reference.0,
                        destination: plays.len() % 3,
                    });
                }
            }
            plays_match(&plays, Some((reference.2, reference.1)));
            checked += 1;
        }
        assert!(checked >= 8);
        // Unknown names fall back as before (the "invalid values" fixture).
        assert_eq!(
            instruments.organ_registration("x"),
            reference_organ("x", "", "").0
        );
        assert_eq!(
            instruments.organ_chorus("y"),
            reference_organ("", "y", "").1
        );
        assert_eq!(instruments.organ_speed("z"), reference_organ("", "", "z").2);
    }
    /// Saved loop documents (tests/fixtures/native-loops) play their notes on
    /// their tracks' instruments exactly as before.
    #[test]
    fn saved_loop_documents_sound_the_same() {
        for name in ["cycle-recorded", "midi-recorded", "timeline-edited"] {
            let document = fixture(&format!("native-loops/{name}.json"));
            let bpm = document["bpm"].as_f64().unwrap();
            let tracks: Vec<Instrument> = document["instruments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| Instrument::from_id(id.as_str().unwrap()).unwrap())
                .collect();
            let mut plays = Vec::new();
            for layer in document["layers"].as_array().unwrap() {
                let track = layer["track"].as_f64().unwrap() as usize;
                for note in layer["notes"].as_array().unwrap() {
                    let beat = note["beat"].as_f64().unwrap();
                    plays.push(Play {
                        instrument: tracks[track],
                        params: VoiceParams {
                            midi: note["midi"].as_f64().unwrap(),
                            velocity: note["velocity"].as_f64().unwrap(),
                            start_time: 0.012 + beat * 60.0 / bpm,
                            ..Default::default()
                        },
                        registration: Default::default(),
                        destination: track,
                    });
                }
            }
            assert!(!plays.is_empty(), "{name}");
            plays_match(&plays, None);
        }
    }
    #[test]
    fn extraction_preserves_all_nine_sources_capture_meters_ownership_and_device_conversion() {
        for channels in [1, 2, 6] {
            compare::<f32>(channels);
            compare::<f64>(channels);
            compare::<i16>(channels);
            compare::<u16>(channels);
        }
    }
}

#[cfg(test)]
mod monitor_resume_tests {
    use super::*;
    /// Input heard before monitoring stopped never plays when it resumes.
    #[test]
    fn resumed_monitoring_plays_no_stale_input() {
        let (_inner, port) = note_audio_render::Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let (mut tracks, track_port) = TrackRender::new(48000, port.shared.clone());
        let TrackPort {
            mut processor,
            input,
            routes,
            ..
        } = track_port;
        processor.attach(48000, 2);
        routes[0].store(AudioRoute::Stereo as u8, Ordering::Release);
        let feed = |processor: &mut audio_input::InputProcessor, value: f32, buffers: usize| {
            for _ in 0..buffers {
                processor.process_at(&[value; 2 * 512], 2, 0, audio_input::mono_ns());
            }
        };
        let bus = |tracks: &mut TrackRender| {
            let used = tracks.prepare(128);
            let peak = tracks.buses[0][..128]
                .iter()
                .fold(0.0f32, |m, x| m.max(x[0].abs()));
            tracks.buses[0] = [[0.0; 2]; audio_input::MAX_PULL];
            (used[0], peak)
        };
        // Monitoring a loud input: it plays.
        input.monitoring.store(true, Ordering::Release);
        bus(&mut tracks); // the resampler meets the new stream
        feed(&mut processor, 0.5, 4);
        let mut heard = 0.0f32;
        for _ in 0..2 {
            heard = heard.max(bus(&mut tracks).1);
        }
        assert!(heard > 0.4, "monitored input plays ({heard})");
        // Off: the ring still holds the loud frames it had not played.
        input.monitoring.store(false, Ordering::Release);
        for _ in 0..4 {
            bus(&mut tracks);
        }
        // Resumed with a silent input: nothing loud may come back.
        input.monitoring.store(true, Ordering::Release);
        feed(&mut processor, 0.0, 1);
        for pull in 0..6 {
            let (_, peak) = bus(&mut tracks);
            assert!(peak < 1e-6, "pull {pull} replayed stale input ({peak})");
        }
    }
    /// The monitor hears each track's input gain, gliding to a new one
    /// with no step; a track's gain is its own.
    #[test]
    fn monitored_input_carries_the_track_gain_and_glides_to_a_change() {
        let (_inner, port) = note_audio_render::Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let (mut tracks, track_port) = TrackRender::new(48000, port.shared.clone());
        let TrackPort {
            mut processor,
            input,
            routes,
            ..
        } = track_port;
        processor.attach(48000, 2);
        routes[0].store(AudioRoute::Stereo as u8, Ordering::Release);
        routes[1].store(AudioRoute::Mono1 as u8, Ordering::Release);
        input.gain.set_db(0, 12.0);
        input.monitoring.store(true, Ordering::Release);
        let pull = |tracks: &mut TrackRender, processor: &mut audio_input::InputProcessor| {
            processor.process_at(&[0.1f32; 2 * 128], 2, 0, audio_input::mono_ns());
            tracks.prepare(128);
            let out: Vec<[[f32; 2]; 128]> = (0..2)
                .map(|t| std::array::from_fn(|i| tracks.buses[t][i]))
                .collect();
            tracks.buses = Box::new([[[0.0; 2]; audio_input::MAX_PULL]; TRACKS as usize]);
            out
        };
        // Prime the resampler, then read steady frames.
        let mut last = Vec::new();
        for _ in 0..40 {
            last = pull(&mut tracks, &mut processor);
        }
        let g12 = audio_input::gain::linear(12.0);
        assert!((last[0][127][0] - 0.1 * g12).abs() < 1e-4, "{:?}", last[0][127]);
        assert!((last[1][127][0] - 0.1).abs() < 1e-5, "track 2 keeps its own 0 dB");
        // A change glides: no sample-to-sample step bigger than the ramp's.
        input.gain.set_db(0, -12.0);
        let mut previous = last[0][127][0];
        let mut biggest = 0.0f32;
        for _ in 0..12 {
            for frame in pull(&mut tracks, &mut processor)[0] {
                biggest = biggest.max((frame[0] - previous).abs());
                previous = frame[0];
            }
        }
        let g = audio_input::gain::linear(-12.0);
        assert!((previous - 0.1 * g).abs() < 1e-4, "reached {previous}");
        let ramp = 0.1 * (g12 - g) / (audio_input::gain::RAMP_SECONDS * 48000.0) as f32;
        assert!(biggest <= ramp * 1.01, "a step of {biggest} (ramp {ramp})");
    }
}
