//! Reusable ordinary-thread CPAL owner. The renderer boundary is unchanged.
use crate::{
    control::{Host, Instruments},
    render::Renderer,
};
use cpal::traits::{DeviceTrait, HostTrait};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::PathBuf,
    sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering}, Arc},
    time::Instant,
};
type Result<T> = std::result::Result<T, String>;
#[cfg(target_os = "macos")]
mod hal;
mod output_guard;
mod output_worker;
#[cfg(test)]
mod playback_soak;
mod renderer_owner;
mod test_sound;
pub(crate) mod timing;
pub use crate::lifecycle::{Lifecycle, Phase as LifecyclePhase};
pub use output_worker::Reply as OutputReply;
pub use output_worker::State as OutputStatus;
pub struct Capture {
    pub samples: Vec<[f32; 2]>,
    pub report: Value,
    pub rate: u32,
}
#[derive(Clone, Debug)]
pub struct OutputInfo {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: String,
    /// The callback size in use, in frames: the largest buffer the stream's
    /// callback has been handed, or before its first callback the size it
    /// asked for (`None`: it runs at the device default, not yet seen).
    pub buffer_frames: Option<u32>,
    /// The callback size the stream asked for ([`buffer_frames_for`]), or
    /// `None` when the device refused it and runs at its own default.
    pub buffer_requested: Option<u32>,
}
/// The Buffer choices in Settings → Audio, each named by its size at 44.1
/// and 48 kHz (the player's setting, not chosen automatically).
pub const BUFFER_STEPS: [u32; 4] = [128, 256, 512, 1024];
/// The choice a user who never touched Buffer has: 256 frames at 48 kHz,
/// the size NOTE asked for before the buffer was a setting.
pub const DEFAULT_BUFFER: u32 = 256;
/// `step` is one of [`BUFFER_STEPS`].
pub fn valid_buffer(step: u32) -> bool {
    BUFFER_STEPS.contains(&step)
}
/// The I/O buffer NOTE asks a device for at the default choice, in frames
/// ([`buffer_frames_for`] of [`DEFAULT_BUFFER`]).
pub fn buffer_frames(rate: u32) -> u32 {
    buffer_frames_for(DEFAULT_BUFFER, rate)
}
/// The I/O buffer NOTE asks a device for, in frames, for the Buffer choice
/// `step` (its size at 48 kHz).
///
/// The same milliseconds whatever the rate: the next power of two at or
/// above `step · rate / 48000`, so 256 is 256 frames at 44.1 and 48 kHz,
/// 512 at 88.2 and 96 kHz, 1024 at 176.4 and 192 kHz (about 5.3 ms).
/// Keeping the deadline in milliseconds, not in frames, keeps the risk of
/// an underrun the same at every rate.
///
/// 128 (2.7 ms at 48 kHz) is safe for the engine, checked in the code:
/// - The renderer renders whatever the device hands it in chunks of at most
///   `render::BLOCK` frames (`note_audio_render::Renderer::output_inner`
///   steps by `BLOCK` and renders the remainder, each frame sample by
///   sample), so a 128-frame callback is a short chunk, not half a block
///   held back: no extra latency, no reordering. Its fixed overhead
///   (commands, plans, meters) simply runs twice as often.
/// - The room convolver is sample-clocked (`note_dsp::convolver`: "arbitrary
///   host chunk sizes preserve the same sample/partition clocks"); its tail
///   partitions are spread over 128-frame quanta, and the one spike, the
///   2048-frame block's forward and inverse FFTs, lands in whichever
///   callback holds that sample: tens of microseconds, inside 2.7 ms.
/// - Stack use does not depend on the callback size (fixed `BLOCK` arrays;
///   `output_worker::stack` drives 128, 256 and 1024-frame callbacks).
/// - The input monitor's resampler already sizes its target from the
///   input's callback (`MonitorResampler::target`).
/// - The live-note lead follows the callback: a callback takes commands
///   only at each 256-frame chunk's start while the clock moves after every
///   chunk, so a start can wait the callback less one chunk (768 frames,
///   16 ms, at 1024). The lead is 12 ms plus that wait
///   (`control::start_lead`), so its margin is the same 12 ms at every step;
///   a start that is late anyway plays at once and is counted, never a
///   fault.
/// What 128 costs is headroom: the per-callback work has half the time, so
/// a heavy song may crackle; larger steps stop crackles.
///
/// Devices whose range excludes the choice, or that refuse it when the
/// stream opens, keep their default; the size in use is reported either
/// way ([`OutputInfo::buffer_frames`]).
pub fn buffer_frames_for(step: u32, rate: u32) -> u32 {
    let step = if valid_buffer(step) { step } else { DEFAULT_BUFFER };
    let want = (u64::from(step) * u64::from(rate.max(1))).div_ceil(48_000);
    (want.next_power_of_two() as u32).clamp(64, 4096)
}
/// [`buffer_frames`] when the device's supported range includes it, else
/// the device default.
pub fn buffer_size(supported: &cpal::SupportedBufferSize, rate: u32) -> cpal::BufferSize {
    buffer_size_for(supported, DEFAULT_BUFFER, rate)
}
/// [`buffer_frames_for`] `step` when the device's supported range includes
/// it, else the device default.
pub fn buffer_size_for(
    supported: &cpal::SupportedBufferSize,
    step: u32,
    rate: u32,
) -> cpal::BufferSize {
    let want = buffer_frames_for(step, rate);
    match *supported {
        cpal::SupportedBufferSize::Range { min, max } if (min..=max).contains(&want) => {
            cpal::BufferSize::Fixed(want)
        }
        _ => cpal::BufferSize::Default,
    }
}
/// Opens a stream with `preferred`, and with the device default if that is
/// refused. Returns the stream and the size it was opened with.
pub fn open_with_buffer<S>(
    preferred: cpal::BufferSize,
    mut open: impl FnMut(cpal::BufferSize) -> Result<S>,
) -> Result<(S, cpal::BufferSize)> {
    match open(preferred) {
        Ok(stream) => Ok((stream, preferred)),
        Err(_) if preferred != cpal::BufferSize::Default => {
            open(cpal::BufferSize::Default).map(|s| (s, cpal::BufferSize::Default))
        }
        Err(error) => Err(error),
    }
}
#[derive(Clone, Debug)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub system_default: bool,
}
/// Device enumeration is an ordinary background operation, never a music-worker
/// or callback task. Stable CPAL identities distinguish identically named ports.
pub fn output_devices() -> Result<Vec<OutputDevice>> {
    let host = cpal::default_host();
    let default = host
        .default_output_device()
        .and_then(|device| device.id().ok());
    let devices = host
        .output_devices()
        .map_err(|error| format!("List audio outputs: {error}"))?;
    Ok(devices
        .take(128)
        .filter_map(|device| {
            let id = device.id().ok()?;
            let text = id.to_string();
            if text.is_empty() || text.len() > 1024 {
                return None;
            }
            Some(OutputDevice {
                system_default: default.as_ref() == Some(&id),
                id: text,
                name: device.to_string(),
            })
        })
        .collect())
}
pub struct DeviceSession {
    pub host: Host,
    close_fade: Arc<crate::render::WindowCloseFade>,
    #[cfg(target_os = "macos")]
    track_workgroup: Option<crate::render::TrackWorkgroupControl>,
    output: output_worker::Worker,
    output_available: bool,
    pub started: Instant,
    rate: u32,
    channels: u16,
    device_name: String,
    sample_format: String,
    audible: bool,
    hard_muted: bool,
}
/// What one stream notice from cpal means for the stream. [`notice`] is the
/// one place that decides; [`StreamNotices::record`] is the one transition.
/// The input stream follows the same rule (`control/audio_tracks.rs`: an
/// input overload is counted, only a loss closes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    /// The device missed a deadline (CoreAudio's
    /// `kAudioDeviceProcessorOverload`, cpal's `Xrun`): a click at most.
    /// Counted; the stream keeps playing.
    Overload,
    /// The system default moved and a default-device stream followed it.
    /// Counted; the worker mutes only if the device it played is gone.
    RouteChange,
    /// Real-time scheduling was refused: audio still plays. Counted.
    RealtimeDenied,
    /// The stream cannot play any more: the worker closes it and says so.
    Lost(cpal::ErrorKind),
}
/// The decision, kind by kind, with its reason.
fn notice(kind: cpal::ErrorKind) -> Notice {
    use cpal::ErrorKind::*;
    match kind {
        // CPAL 0.18 reports these three while the stream stays usable:
        // https://docs.rs/cpal/0.18.2/cpal/enum.ErrorKind.html
        Xrun => Notice::Overload,
        DeviceChanged => Notice::RouteChange,
        RealtimeDenied => Notice::RealtimeDenied,
        // The device is gone (unplugged, no default output left): cpal has
        // already paused the stream.
        DeviceNotAvailable => Notice::Lost(kind),
        // The stream's configuration no longer holds (another app changed
        // the rate, cpal's listener thread died): cpal says it must be
        // rebuilt, and pauses it.
        StreamInvalidated => Notice::Lost(kind),
        // cpal's macOS backend reports none of these through a running
        // stream's error callback (only when a stream opens). If one ever
        // arrives the stream's state is unknown; cpal documents `Other` as
        // permanent. Treated as a loss, so the person is told and can
        // choose the output again (the reconnect path), rather than a
        // silent stream that claims to play.
        DeviceBusy | HostUnavailable | InvalidInput | PermissionDenied | ResourceExhausted
        | UnsupportedConfig | UnsupportedOperation | BackendError | Other => Notice::Lost(kind),
        _ => Notice::Lost(Other),
    }
}
/// The stream's condition, as its callback side reports it and the output
/// worker reads it. Written from cpal's threads (the error callback, the
/// render callback): every field is an atomic; nothing locks, allocates or
/// calls the system.
#[derive(Default)]
struct StreamNotices {
    active: AtomicBool,
    route_changes: AtomicU64,
    realtime_warnings: AtomicU64,
    /// Output overloads (cumulative for this stream).
    overloads: AtomicU64,
    /// The first loss's code ([`loss_code`]); 0 while the stream plays.
    lost: AtomicU32,
    /// The largest buffer (frames) the stream's callback has been handed:
    /// the size in use, whatever was asked for (one relaxed `fetch_max` per
    /// callback; no allocation, no lock).
    frames: AtomicU32,
    /// The longest callback since the worker last looked, as a share of the
    /// buffer's period in thousandths (`fetch_max` per callback; the worker
    /// takes it with `swap(0)`).
    worst_share: AtomicU32,
    /// What the device and its stream add after the hardware has a frame
    /// ([`timing::latency_ns`]): the worker reads it when the stream opens and
    /// again whenever it may have moved; the callback stamps its buffers with
    /// it.
    latency_ns: AtomicU64,
}
/// What the worker reads: playing, or lost (and why).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Condition {
    Playing,
    Lost(cpal::ErrorKind),
}
impl StreamNotices {
    /// The one transition: count it, or mark the stream lost (the first
    /// loss is kept).
    fn record(&self, kind: cpal::ErrorKind) -> Notice {
        let notice = notice(kind);
        match notice {
            Notice::Overload => {
                self.overloads.fetch_add(1, Ordering::Relaxed);
            }
            Notice::RouteChange => {
                self.route_changes.fetch_add(1, Ordering::Relaxed);
            }
            Notice::RealtimeDenied => {
                self.realtime_warnings.fetch_add(1, Ordering::Relaxed);
            }
            Notice::Lost(kind) => {
                let _ = self.lost.compare_exchange(
                    0,
                    loss_code(kind),
                    Ordering::Release,
                    Ordering::Relaxed,
                );
            }
        }
        notice
    }
    fn condition(&self) -> Condition {
        match stream_kind(self.lost.load(Ordering::Acquire)) {
            None => Condition::Playing,
            Some(kind) => Condition::Lost(kind),
        }
    }
    /// One callback took `elapsed_ns` to fill `frames` frames at `rate`.
    fn callback_took(&self, elapsed_ns: u64, frames: u32, rate: u32) {
        let period_ns = u64::from(frames) * 1_000_000_000 / u64::from(rate.max(1));
        if period_ns == 0 {
            return;
        }
        // Past two periods the output guard sends silence in its place
        // (`device/output_guard.rs`): a dropout whether or not the device
        // also reports an overload.
        if elapsed_ns > 2 * period_ns {
            self.overloads.fetch_add(1, Ordering::Relaxed);
        }
        let share = (elapsed_ns.saturating_mul(1000) / period_ns).min(u64::from(u32::MAX)) as u32;
        self.worst_share.fetch_max(share, Ordering::Relaxed);
    }
}
fn loss_code(kind: cpal::ErrorKind) -> u32 {
    use cpal::ErrorKind::*;
    match kind {
        DeviceBusy => 1,
        DeviceNotAvailable => 2,
        HostUnavailable => 3,
        InvalidInput => 4,
        PermissionDenied => 5,
        ResourceExhausted => 6,
        StreamInvalidated => 7,
        UnsupportedConfig => 8,
        UnsupportedOperation => 9,
        BackendError => 11,
        _ => 12,
    }
}
fn stream_kind(code: u32) -> Option<cpal::ErrorKind> {
    use cpal::ErrorKind::*;
    Some(match code {
        1 => DeviceBusy,
        2 => DeviceNotAvailable,
        3 => HostUnavailable,
        4 => InvalidInput,
        5 => PermissionDenied,
        6 => ResourceExhausted,
        7 => StreamInvalidated,
        8 => UnsupportedConfig,
        9 => UnsupportedOperation,
        11 => BackendError,
        12 => Other,
        _ => return None,
    })
}
fn record_stream_notice(kind: cpal::ErrorKind, notices: &StreamNotices) -> Notice {
    notices.record(kind)
}
/// The audio's pressure: what went late or was dropped since the session
/// began. Cumulative counts (a reader keeps its own baseline: a count that
/// rises is fresh pressure); every one is a click or a late note at most,
/// never the end of the music. Published with the session's health
/// (`Health.audioPressure`, read by `src/core/picture-pressure.ts`) and in
/// the end-of-session report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioPressure {
    /// Output overloads: the output device missed a deadline, or a callback
    /// ran so late that it was silenced.
    pub overruns: u64,
    /// Notes the renderer started after their due frame (played at once).
    pub late_notes: u64,
    /// Input overloads: the input device missed a deadline.
    pub input_overruns: u64,
    /// The longest output callback in the last second, as a share of the
    /// buffer's period (1.0 or more: it took the whole period).
    pub callback_share: f64,
}
impl AudioPressure {
    fn of(output: &OutputStatus, host: &Host) -> Self {
        Self {
            overruns: output.overloads,
            late_notes: host.port.shared.late_starts.load(Ordering::Acquire),
            input_overruns: host.audio_input_overruns(),
            callback_share: output.callback_share,
        }
    }
}
impl DeviceSession {
    /// The audio's pressure now (atomic reads; no lock on the audio side).
    pub fn audio_pressure(&self) -> AudioPressure {
        AudioPressure::of(&self.output.state(), &self.host)
    }
    pub fn output_info(&self) -> OutputInfo {
        self.output.state().info
    }
    pub fn output_status(&self) -> OutputStatus {
        self.output.state()
    }
    pub fn output_available(&self) -> bool {
        self.output_available
    }
    pub fn select_output(&self, id: Option<String>, reply: OutputReply) -> Result<()> {
        self.output.select(id, reply)
    }
    /// Choose the Buffer step ([`BUFFER_STEPS`], its size at 48 kHz): the
    /// output reopens on the same device with it, as a device change does
    /// (`reply` answers with the output it opened), and the audio input
    /// reopens with it if it is open. Refused while a take records.
    pub fn set_buffer(&mut self, step: u32, reply: OutputReply) -> Result<()> {
        if !valid_buffer(step) {
            return Err("Choose a buffer of 128, 256, 512 or 1024.".into());
        }
        if self.host.audio_takes_writing() {
            return Err("Finish recording before changing the buffer.".into());
        }
        self.output.set_buffer(step, reply)?;
        self.host.set_audio_buffer(step)
    }
    /// The Buffer step in use (its size at 48 kHz).
    pub fn buffer(&self) -> u32 {
        self.output.buffer()
    }
    pub fn test_output_sound(&mut self) -> Result<()> {
        self.output.test_sound()?;
        self.audible = true;
        Ok(())
    }
    pub fn open(
        audible: bool,
        max_seconds: f64,
        score: Option<note_core::demo::Score>,
    ) -> Result<Self> {
        Self::open_mode(
            audible,
            !audible,
            Some(max_seconds),
            score,
            false,
            Lifecycle::default(),
            Instruments::new(),
        )
    }
    pub fn open_interactive(
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
    ) -> Result<Self> {
        Self::open_interactive_control(
            audible,
            hard_muted,
            record_seconds,
            Lifecycle::default(),
        )
    }
    pub fn open_interactive_control(
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
        control: Lifecycle,
    ) -> Result<Self> {
        Self::open_interactive_with_instruments(
            audible,
            hard_muted,
            record_seconds,
            control,
            Instruments::new(),
        )
    }
    /// An interactive session playing `instruments`, the custom instrument
    /// set its owner keeps across sessions: the session's host republishes
    /// every definition at the device's rate.
    pub fn open_interactive_with_instruments(
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
        control: Lifecycle,
        instruments: Instruments,
    ) -> Result<Self> {
        Self::open_mode(
            audible,
            hard_muted,
            record_seconds,
            None,
            true,
            control,
            instruments,
        )
    }
    fn open_mode(
        audible: bool,
        hard_muted: bool,
        record_seconds: Option<f64>,
        score: Option<note_core::demo::Score>,
        interactive: bool,
        output_control: Lifecycle,
        instruments: Instruments,
    ) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No default output device.")?;
        let device_name = device.to_string();
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Device configuration: {e}"))?;
        let rate = supported.sample_rate();
        let config = supported.config();
        if config.channels == 0 || config.channels > 32 || !(8000..=192000).contains(&rate) {
            return Err(
                "Device configuration is outside this audition host's supported bounds.".into(),
            );
        }
        let (mut renderer, port) = Renderer::new(rate)?;
        renderer.enable_track_workers();
        let close_fade = renderer.close_fade.clone();
        #[cfg(target_os = "macos")]
        let track_workgroup = renderer.track_workgroup_control();
        let tracks = renderer.take_tracks();
        let shared = port.shared.clone();
        shared
            .monitor_enabled
            .store(audible && !hard_muted, Ordering::Release);
        let mut host = if interactive {
            Host::interactive_with_instruments(port, rate, record_seconds, instruments)?
        } else {
            Host::new(
                port,
                rate,
                record_seconds.ok_or("Missing finite capture duration.")?,
            )?
        };
        if interactive {
            if let Some(tracks) = tracks {
                host.attach_output_clock(tracks.anchor.clone());
                if !hard_muted {
                    crate::audio_send::attach(
                        &mut host,
                        &mut renderer,
                        tracks.anchor.clone(),
                        output_control.clone(),
                    );
                }
                host.attach_audio_tracks(tracks)?;
            }
            host.attach_preview(renderer.attach_preview());
            // The drum pads play from the first touch.
            host.ready_drum_pads()?;
        }
        if let Some(score) = score {
            host.start(score)?;
        }
        let output = output_worker::Worker::open(
            renderer,
            rate,
            shared,
            interactive,
            audible,
            output_control,
            hard_muted,
        )?;
        let sample_format = format!("{:?}", supported.sample_format());
        let session = Self {
            host,
            close_fade,
            #[cfg(target_os = "macos")]
            track_workgroup,
            output,
            output_available: true,
            started: Instant::now(),
            rate,
            channels: config.channels,
            device_name,
            sample_format,
            audible: audible && !hard_muted,
            hard_muted,
        };
        Ok(session)
    }
    pub fn monitor_enabled(&self) -> bool {
        self.host
            .port
            .shared
            .monitor_enabled
            .load(Ordering::Acquire)
    }
    pub fn hard_muted(&self) -> bool {
        self.hard_muted
    }
    pub fn set_monitor(&mut self, enabled: bool) {
        if enabled && !self.output_available {
            return; // Off until its device is back, and then as it was.
        }
        let enabled = enabled && !self.hard_muted;
        if enabled {
            if !self.monitor_enabled() {
                self.output.cancel_test_sound();
            }
            self.output.clear_monitor_trip();
        }
        self.audible |= enabled;
        self.output.set_monitor(enabled);
    }
    /// Called only on confirmed interactive window close. The monitor uses
    /// its normal fade. The song, recorded audio and mixer tails keep rendering.
    pub fn fade_for_window_close(&mut self) {
        self.set_monitor(false);
        self.close_fade.request();
    }
    pub fn window_close_drained(&self) -> bool {
        // A disconnected device has no physical output left to silence.
        (self.close_fade.silent() || !self.output_available) && self.host.drained_but_tails()
    }
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
    pub fn pump(&mut self) -> Result<()> {
        if self.output.stopped_unexpectedly() {
            return Err("The audio output worker stopped unexpectedly.".into());
        }
        let output = self.output.state();
        if self.output_available && !output.available {
            self.host.output_lost()?;
        }
        self.output_available = output.available;
        self.device_name = output.info.name;
        self.channels = output.info.channels;
        self.sample_format = output.info.sample_format;
        self.host.pump(self.elapsed())?;
        // Only a fault the renderer cannot recover from ends the session;
        // a late start or a dropped capture block is counted instead.
        if let Some(fault) = self.host.port.shared.fault() {
            return Err(fault.message().to_owned());
        }
        Ok(())
    }
    pub fn finish(mut self, mut error: Option<String>) -> Result<Capture> {
        let host = &mut self.host;
        let shared = host.port.shared.clone();
        let drained_before_drop = host.drained();
        #[cfg(target_os = "macos")]
        let joined_helpers = self.track_workgroup.as_ref().map_or(0, |g| g.joined_count());
        // A sound chain's tail may still ring (it is cut here); anything
        // else left undrained is a failure.
        if !host.drained_but_tails() && error.is_none() {
            error = Some("Device closed before resource drain completed.".into());
        }
        // Pause failure does not retain the stream. Drop is unconditional on every path.
        if let Err(e) = self.output.close() {
            error.get_or_insert(e);
        }
        if let Err(e) = host.collect() {
            error.get_or_insert(e);
        }
        if let Err(e) = host.after_device_drop() {
            error.get_or_insert(e);
        }
        let callbacks = shared.callbacks.load(Ordering::Acquire);
        let device_nonzero = shared.device_nonzero.load(Ordering::Acquire);
        if callbacks == 0 {
            error.get_or_insert("Device never called its output callback.".into());
        }
        if !self.audible && device_nonzero != 0 {
            error.get_or_insert("Silent device proof emitted a nonzero sample.".into());
        }
        let retention = host.capture.stats();
        let trace = host.trace_stats();
        let samples = host.capture.take_samples();
        let mut peak = 0.0f64;
        let mut sum = 0.0f64;
        let mut nonfinite = 0;
        let mut hash = 0xcbf29ce484222325u64;
        for frame in &samples {
            for &sample in frame {
                if !sample.is_finite() {
                    nonfinite += 1;
                }
                peak = peak.max(sample.abs() as f64);
                sum += (sample as f64).powi(2);
                for byte in sample.to_le_bytes() {
                    hash ^= byte as u64;
                    hash = hash.wrapping_mul(0x100000001b3);
                }
            }
        }
        if nonfinite != 0 {
            error.get_or_insert("PCM capture contains nonfinite samples.".into());
        }
        let rms = (sum / (samples.len() * 2).max(1) as f64).sqrt();
        let mut report = json!({"version":1,"kind":"note-native-device-audition","success":error.is_none(),"error":error,
        "scope":"finite score; shared Rust voices and track/instrument/room/master graph; pre-monitor music capture",
        "device":{"name":self.device_name,"sampleRate":self.rate,"channels":self.channels,"sampleFormat":self.sample_format,
            "audibleOptIn":self.audible,"gain":if shared.monitor_enabled.load(Ordering::Acquire) {host.music_settings().sound.volume} else {0.0},"monitorEnabled":shared.monitor_enabled.load(Ordering::Acquire),"hardMuted":self.hard_muted,"callbacks":callbacks,"nonzeroOutputSamples":device_nonzero,"pauseError":null,"outputWorkerJoined":true},
        "graph":{"kind":"shared-rust-mixer","recordingTap":"pre-master","clickGain":0.5,"volume":host.music_settings().sound.volume,"reverb":host.music_settings().sound.reverb,"mixer":host.music_settings().mixer.merge_json(json!({}))},
        "capture":{"frames":samples.len(),"channels":2,"format":"IEEE-float32-WAV","fnv1a64":format!("{hash:016x}"),"peak":peak,"rms":rms,"nonfinite":nonfinite},
        "clock":{"renderedFrames":shared.frame.load(Ordering::Acquire),"wallSeconds":self.started.elapsed().as_secs_f64(),"tickMs":note_core::transport::TIMING[1],
            "lateStarts":shared.late_starts.load(Ordering::Acquire),"captureDropped":shared.capture_dropped.load(Ordering::Acquire),"callbackFault":shared.fault.load(Ordering::Acquire)},
        "completion":{"reason":host.stop_reason(),"tailsDrainedBeforeDeviceDrop":drained_before_drop,
            "windowCloseMonitorSilent":self.close_fade.silent()},
        "cleanup":host.cleanup(),"events":host.events,"commands":host.commands});
        report["device"]["outputState"] =
            json!({"available":self.output_available,"error":self.output.state().error});
        let output = self.output.state();
        report["device"]["routeChanges"] = json!(output.route_changes);
        report["device"]["realtimeWarnings"] = json!(output.realtime_warnings);
        #[cfg(target_os = "macos")]
        {
            report["device"]["workgroupHelpers"] = json!(joined_helpers);
        }
        report["device"]["parallelTrackBlocks"] =
            json!(shared.parallel_track_blocks.load(Ordering::Relaxed));
        report["device"]["helperTrackJobs"] =
            json!(shared.helper_track_jobs.load(Ordering::Relaxed));
        report["device"]["parallelMixBlocks"] =
            json!(shared.parallel_mix_blocks.load(Ordering::Relaxed));
        report["device"]["helperMixJobs"] = json!(shared.helper_mix_jobs.load(Ordering::Relaxed));
        let pressure = AudioPressure::of(&output, host);
        report["audioPressure"] = json!({"overruns":pressure.overruns,"lateNotes":pressure.late_notes,
            "inputOverruns":pressure.input_overruns,"callbackShare":pressure.callback_share});
        report["device"]["errorKind"] = json!(output.error_kind);
        report["device"]["bufferFrames"] = json!(output.info.buffer_frames);
        if host.interactive_mode() {
            report["kind"] = json!("note-native-interactive-device");
            report["scope"]=json!("continuous shared Rust instruments and mixer; bounded monitor/trace retention; explicit full recording only");
            report["capture"]["stream"] = retention;
            report["traceRetention"] = trace;
            report["looper"] = host.loop_report();
            report["instruments"] = host.instrument_report();
        }
        Ok(Capture {
            samples,
            report,
            rate: self.rate,
        })
    }
}
impl Drop for DeviceSession {
    fn drop(&mut self) {
        // Unwinding and early returns also destroy the callback owner before leases.
        let _ = self.output.close();
        let _ = self.host.after_device_drop();
    }
}
pub fn output_path(path: &std::path::Path) -> Result<PathBuf> {
    if path.exists() {
        return Err(format!("Output already exists: {}", path.display()));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let name = path.file_name().ok_or("Output needs a filename.")?;
    Ok(parent
        .canonicalize()
        .map_err(|e| format!("Output directory: {e}"))?
        .join(name))
}
pub fn wav<W: Write>(file: &mut W, samples: &[[f32; 2]], rate: u32) -> Result<()> {
    let data_bytes = u32::try_from(samples.len().checked_mul(8).ok_or("WAV too large.")?)
        .map_err(|_| "WAV too large.")?;
    // Float WAVE uses a fact chunk. Data remains the renderer's exact f32 bits.
    let write = |file: &mut W, bytes: &[u8]| file.write_all(bytes).map_err(|e| e.to_string());
    write(file, b"RIFF")?;
    write(file, &(48 + data_bytes).to_le_bytes())?;
    write(file, b"WAVEfmt ")?;
    write(file, &16u32.to_le_bytes())?;
    write(file, &3u16.to_le_bytes())?;
    write(file, &2u16.to_le_bytes())?;
    write(file, &rate.to_le_bytes())?;
    write(file, &(rate * 8).to_le_bytes())?;
    write(file, &8u16.to_le_bytes())?;
    write(file, &32u16.to_le_bytes())?;
    write(file, b"fact")?;
    write(file, &4u32.to_le_bytes())?;
    write(file, &(samples.len() as u32).to_le_bytes())?;
    write(file, b"data")?;
    write(file, &data_bytes.to_le_bytes())?;
    for frame in samples {
        for sample in frame {
            write(file, &sample.to_le_bytes())?;
        }
    }
    file.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_notifications_are_bounded_and_reported_without_poisoning_the_music_graph() {
        let (_renderer, port) = Renderer::new(48000).unwrap();
        let notices = StreamNotices::default();
        record_stream_notice(cpal::ErrorKind::DeviceChanged, &notices);
        record_stream_notice(cpal::ErrorKind::RealtimeDenied, &notices);
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        assert_eq!(notices.route_changes.load(Ordering::Acquire), 1);
        assert_eq!(notices.realtime_warnings.load(Ordering::Acquire), 1);
        record_stream_notice(cpal::ErrorKind::DeviceNotAvailable, &notices);
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        assert_eq!(
            notices.condition(),
            Condition::Lost(cpal::ErrorKind::DeviceNotAvailable)
        );
        record_stream_notice(cpal::ErrorKind::StreamInvalidated, &notices);
        assert_eq!(
            notices.condition(),
            Condition::Lost(cpal::ErrorKind::DeviceNotAvailable),
            "the first loss is kept"
        );
    }
    /// An output overload (cpal's `Xrun`, CoreAudio's processor overload)
    /// is counted; it is never the stream's loss.
    #[test]
    fn an_output_overload_is_counted_and_never_a_loss() {
        let notices = StreamNotices::default();
        assert_eq!(record_stream_notice(cpal::ErrorKind::Xrun, &notices), Notice::Overload);
        record_stream_notice(cpal::ErrorKind::Xrun, &notices);
        assert_eq!(notices.condition(), Condition::Playing, "an overload is not a loss");
        assert_eq!(notices.overloads.load(Ordering::Acquire), 2);
        // Every other kind: counted, or a loss whose kind is kept.
        use cpal::ErrorKind::*;
        for kind in [DeviceBusy, DeviceNotAvailable, HostUnavailable, InvalidInput, PermissionDenied,
            ResourceExhausted, StreamInvalidated, UnsupportedConfig, UnsupportedOperation, BackendError, Other] {
            assert_eq!(notice(kind), Notice::Lost(kind));
            assert_eq!(stream_kind(loss_code(kind)), Some(kind));
        }
        // A callback that took half its period is 500 thousandths.
        notices.callback_took(2_666_666, 256, 48000);
        assert!((499..=500).contains(&notices.worst_share.load(Ordering::Acquire)));
        notices.callback_took(1_000, 256, 48000);
        assert!((499..=500).contains(&notices.worst_share.load(Ordering::Acquire)), "the worst is kept");
        assert_eq!(notices.overloads.load(Ordering::Acquire), 2);
        // Late enough to be replaced by silence: a dropout is counted.
        notices.callback_took(12_000_000, 256, 48000);
        assert_eq!(notices.overloads.load(Ordering::Acquire), 3);
    }
    #[test]
    fn device_buffer_is_about_five_milliseconds_at_every_rate() {
        let table: Vec<(u32, u32)> = [22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000]
            .map(|rate| (rate, buffer_frames(rate)))
            .into();
        assert_eq!(
            table,
            [
                (22050, 128),
                (32000, 256),
                (44100, 256),
                (48000, 256),
                (88200, 512),
                (96000, 512),
                (176400, 1024),
                (192000, 1024)
            ]
        );
        for (rate, frames) in table {
            let ms = f64::from(frames) / f64::from(rate) * 1e3;
            assert!((5.0..=8.0).contains(&ms), "{rate}: {ms} ms");
            assert!(frames as usize <= crate::audio_input::MAX_PULL);
        }
        assert_eq!(buffer_frames(0), 64);
        assert_eq!(buffer_frames(8000), 64);
    }
    #[test]
    fn every_buffer_step_keeps_its_milliseconds_at_every_rate() {
        // 44.1 and 48 kHz: the steps themselves.
        for rate in [44100, 48000] {
            assert_eq!(BUFFER_STEPS.map(|s| buffer_frames_for(s, rate)), [128, 256, 512, 1024]);
        }
        // Higher rates scale as the default always has.
        assert_eq!(BUFFER_STEPS.map(|s| buffer_frames_for(s, 96000)), [256, 512, 1024, 2048]);
        assert_eq!(BUFFER_STEPS.map(|s| buffer_frames_for(s, 88200)), [256, 512, 1024, 2048]);
        assert_eq!(BUFFER_STEPS.map(|s| buffer_frames_for(s, 192000)), [512, 1024, 2048, 4096]);
        for rate in [44100, 48000, 88200, 96000, 176400, 192000] {
            assert_eq!(buffer_frames_for(DEFAULT_BUFFER, rate), buffer_frames(rate));
            for step in BUFFER_STEPS {
                let frames = buffer_frames_for(step, rate);
                let ms = f64::from(frames) / f64::from(rate) * 1e3;
                let nominal = f64::from(step) / 48.0;
                assert!(ms >= nominal * 0.999 && ms < nominal * 1.6, "{step} at {rate}: {ms} ms");
                assert!(frames as usize <= crate::audio_input::MAX_PULL);
            }
        }
        // Anything else is the default.
        assert!(!valid_buffer(64) && !valid_buffer(0) && !valid_buffer(300) && !valid_buffer(2048));
        assert_eq!(buffer_frames_for(300, 48000), 256);
        use cpal::{BufferSize, SupportedBufferSize::Range};
        assert_eq!(buffer_size_for(&Range { min: 15, max: 4096 }, 128, 48000), BufferSize::Fixed(128));
        assert_eq!(buffer_size_for(&Range { min: 15, max: 4096 }, 1024, 96000), BufferSize::Fixed(2048));
        assert_eq!(buffer_size_for(&Range { min: 256, max: 4096 }, 128, 48000), BufferSize::Default);
    }
    #[test]
    fn device_buffer_falls_back_to_the_default_outside_the_supported_range() {
        use cpal::{BufferSize, SupportedBufferSize::*};
        let range = |min, max| Range { min, max };
        assert_eq!(buffer_size(&range(15, 4096), 48000), BufferSize::Fixed(256));
        assert_eq!(buffer_size(&range(256, 256), 48000), BufferSize::Fixed(256));
        assert_eq!(buffer_size(&range(15, 4096), 96000), BufferSize::Fixed(512));
        // A Bluetooth-style device that cannot go that low keeps its default.
        assert_eq!(buffer_size(&range(512, 4096), 48000), BufferSize::Default);
        assert_eq!(buffer_size(&range(15, 128), 48000), BufferSize::Default);
        assert_eq!(buffer_size(&Unknown, 48000), BufferSize::Default);
    }
    #[test]
    fn device_buffer_refused_at_open_retries_once_with_the_default() {
        use cpal::BufferSize;
        let mut tried = Vec::new();
        let opened = open_with_buffer(BufferSize::Fixed(256), |size| {
            tried.push(size);
            Ok::<_, String>(7)
        });
        assert_eq!(opened, Ok((7, BufferSize::Fixed(256))));
        assert_eq!(tried, [BufferSize::Fixed(256)]);
        tried.clear();
        let opened = open_with_buffer(BufferSize::Fixed(256), |size| {
            tried.push(size);
            match size {
                BufferSize::Fixed(_) => Err("Buffer size 256 is not in the supported range".into()),
                BufferSize::Default => Ok(9),
            }
        });
        assert_eq!(opened, Ok((9, BufferSize::Default)));
        assert_eq!(tried, [BufferSize::Fixed(256), BufferSize::Default]);
        tried.clear();
        let opened: Result<(u8, BufferSize)> = open_with_buffer(BufferSize::Default, |size| {
            tried.push(size);
            Err("Open output: busy".into())
        });
        assert_eq!(opened, Err("Open output: busy".into()));
        assert_eq!(tried, [BufferSize::Default], "the default is tried once");
    }
}
