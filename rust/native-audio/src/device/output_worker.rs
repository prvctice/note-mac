//! Ordinary output-device owner. Preparing a driver must not block the music
//! worker or replace its bus, looper, history, sample cache or render clock.
#[cfg(target_os = "macos")]
mod workgroup;
use super::{renderer_owner, timing, Condition, Notice, OutputInfo, Renderer, StreamNotices};
use cpal::traits::StreamTrait;
use rtrb::{Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::lifecycle::Lifecycle;

#[derive(Clone, Debug)]
pub struct State {
    pub info: OutputInfo,
    pub selected: Option<String>,
    pub available: bool,
    pub error: Option<String>,
    /// What last happened to the output by itself (its device was lost, or
    /// came back), for the page to say once. `error` is set while it is
    /// still lost.
    pub notice: Option<String>,
    pub route_changes: u64,
    pub realtime_warnings: u64,
    /// Output overloads (the device missed a deadline: a click at most),
    /// counted across every stream this output opened. Never a loss.
    pub overloads: u64,
    /// The longest callback in the last second, as a share of the
    /// buffer's period (1.0: it took the whole period; 0 before a second
    /// has passed or with no stream).
    pub callback_share: f64,
    pub error_kind: Option<String>,
    pub changing: bool,
    /// The Buffer step the output opens with (`device::BUFFER_STEPS`, its
    /// size at 48 kHz); `info.buffer_frames` is the size in use.
    pub buffer: u32,
}
pub type Reply = mpsc::SyncSender<Result<State, String>>;
enum Request {
    /// Open `selected` (`reopen`: even when it is the device open now, for
    /// a new buffer).
    Select {
        selected: Option<String>,
        reply: Reply,
        epoch: u64,
        reopen: bool,
    },
}

// Preparation returns an already-started silent stream. Exactly one renderer
// is in a callback at a time: the old callback hands it back (and stays open,
// silent) before the new one takes it, and the old stream closes only once
// the new one has it, so a failed switch can give it back.
pub(super) struct Prepared<S> {
    pub stream: Option<S>,
    #[cfg(target_os = "macos")]
    workgroup: workgroup::Binding,
    pub incoming: Option<Producer<renderer_owner::Lease>>,
    pub returned: Option<renderer_owner::Returned>,
    pub info: OutputInfo,
    pub notices: Arc<StreamNotices>,
    /// Asks this stream's callback to hand its renderer back (see
    /// [`Callback::output`]).
    pub release: Arc<AtomicBool>,
}
impl<S> Prepared<S> {
    pub fn attach(&mut self, renderer: Renderer) -> Result<(), Box<Renderer>> {
        #[cfg(target_os = "macos")]
        self.workgroup.attach(&renderer);
        self.release.store(false, Ordering::Release);
        let (lease, mut returned) = renderer_owner::lend(renderer);
        if let Some(sender) = self
            .incoming
            .as_mut()
            .filter(|sender| !sender.is_abandoned())
        {
            if let Err(rtrb::PushError::Full(lease)) = sender.push(lease) {
                drop(lease);
                return Err(Box::new(returned.reclaim().unwrap()));
            }
            self.returned = Some(returned);
            self.notices.active.store(true, Ordering::Release);
            return Ok(());
        }
        drop(lease);
        Err(Box::new(returned.reclaim().unwrap()))
    }
    /// The stream was destroyed (its callback could not hand the renderer
    /// back), so it cannot take it again.
    fn release_dead(&self) -> bool {
        self.stream.is_none()
    }
    /// Takes the renderer back while this stream stays open and silent, so
    /// it can be attached here again. A callback that no longer runs cannot
    /// hand it back: the stream is then destroyed, which returns it.
    fn detach(&mut self) -> Result<Option<Renderer>, String> {
        let Some(returned) = self.returned.as_mut() else {
            return Ok(None);
        };
        self.release.store(true, Ordering::Release);
        match returned.reclaim() {
            Ok(renderer) => {
                self.returned = None;
                #[cfg(target_os = "macos")]
                self.workgroup.detach();
                self.notices.active.store(false, Ordering::Release);
                Ok(Some(renderer))
            }
            Err(_) => self.close(),
        }
    }
    fn close(&mut self) -> Result<Option<Renderer>, String> {
        self.notices.active.store(false, Ordering::Release);
        // Also returns a lease that was queued but not yet read by a callback.
        // Both ring endpoints must be dropped before reclaiming that case.
        self.incoming.take();
        self.stream.take();
        let renderer = self.returned.take().map(|mut r| r.reclaim()).transpose()?;
        #[cfg(target_os = "macos")]
        if let Some(renderer) = &renderer {
            self.workgroup.detach();
            renderer.set_track_workgroup(None);
        }
        Ok(renderer)
    }
}
impl<S> Drop for Prepared<S> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
trait Backend: Send + 'static {
    type Stream;
    /// Open `selected` at `rate`, asking for the Buffer step `buffer`'s
    /// callback size (`device::buffer_frames_for`).
    fn prepare(
        &mut self,
        selected: Option<&str>,
        rate: u32,
        buffer: u32,
    ) -> Result<Prepared<Self::Stream>, String>;
    fn default_name(&self) -> Option<String> {
        None
    }
    /// Whether the device a stream was playing on (by selection, or by name
    /// when it followed the system default) is still connected.
    fn connected(&self, _selected: Option<&str>, _name: &str) -> bool {
        true
    }
    /// The latency of the device a stream is playing on now
    /// ([`timing::latency_ns`]).
    fn latency_ns(&self, _selected: Option<&str>) -> u64 {
        0
    }
    /// The rate a lost device runs at now; None while it is not there. One
    /// that followed the system default is there again only as the default
    /// (`name`).
    fn returned(&self, _selected: Option<&str>, _name: &str) -> Option<u32> {
        None
    }
}
/// The device whose loss turned the sound off. NOTE looks for it and takes it
/// up again by itself, with the sound as it was; until then, and on any other
/// device, the sound stays off.
struct Waiting {
    selected: Option<String>,
    name: String,
    /// Its rate changed under the stream (it may never have left).
    rate_changed: bool,
    /// Only at the session's rate: another app took it back once already.
    yields: bool,
    /// The page has been told.
    said: bool,
    since: Instant,
    look_at: Instant,
    /// Its rate at the last look, and how many looks in a row found it.
    rate: Option<u32>,
    looks: u32,
    failures: u32,
}
/// How often a lost device is looked for.
const LOOK: Duration = Duration::from_millis(250);
/// Looks in a row that find it at the session's rate before it is opened,
/// and at another one (an app may still be changing it; opening it sets it
/// back).
const LOOKS: u32 = 2;
const LOOKS_AT_ANOTHER_RATE: u32 = 8;
/// A rate change is said once it has kept the sound off this long: most
/// settle sooner, and then only the return is said.
const SETTLES: Duration = Duration::from_secs(3);
/// A rate taken back this soon after NOTE set it is another app's to keep.
const CONTESTED: Duration = Duration::from_secs(10);
impl Waiting {
    fn new(selected: Option<String>, name: String, rate_changed: bool, yields: bool) -> Self {
        let now = Instant::now();
        Self {
            selected,
            name,
            rate_changed,
            yields,
            said: !rate_changed || yields,
            since: now,
            look_at: now + LOOK,
            rate: None,
            looks: 0,
            failures: 0,
        }
    }
    fn lost(&self) -> String {
        let what = match (self.rate_changed, self.yields) {
            (false, _) => "disconnected",
            (true, false) => "changed its sample rate",
            (true, true) => "keeps changing its sample rate",
        };
        format!("{} {what}. Sound is off.", self.name)
    }
    fn back(&self, sound: bool) -> String {
        let what = if self.rate_changed && !self.said {
            "changed its sample rate and reconnected"
        } else {
            "reconnected"
        };
        format!("{} {what}. Sound is {}.", self.name, if sound { "on" } else { "off" })
    }
    /// Look for the device, now and then: true once it is back and steady.
    /// `rate`: what the stream needs it at (a stream that still runs, on the
    /// system default, needs none).
    fn ready<B: Backend>(&mut self, backend: &B, rate: Option<u32>) -> bool {
        if Instant::now() < self.look_at {
            return false;
        }
        self.look_at = Instant::now() + LOOK;
        let found = backend.returned(self.selected.as_deref(), &self.name);
        self.looks = if found == self.rate { self.looks + 1 } else { 1 };
        self.rate = found;
        if found.is_none() {
            self.failures = 0;
            return false;
        }
        let ours = rate.is_none() || found == rate;
        let looks = if ours { LOOKS } else { LOOKS_AT_ANOTHER_RATE };
        // One that will not open is tried less and less often.
        (ours || !self.yields) && self.looks >= looks << self.failures.min(4)
    }
    fn failed(&mut self) {
        self.failures += 1;
        self.looks = 0;
    }
}
struct Native {
    shared: Arc<crate::render::Shared>,
    interactive: bool,
    audible: bool,
    test_signal: Arc<super::test_sound::Signal>,
    output_control: Lifecycle,
}
impl Native {
    /// The device `selected` names, or the system default.
    fn device(selected: Option<&str>) -> Result<cpal::Device, String> {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        match selected {
            Some(id) => host
                .device_by_id(&id.parse().map_err(|_| "Invalid output device identity.")?)
                .ok_or("This output device is no longer connected.".into()),
            None => host
                .default_output_device()
                .ok_or("No system output device is connected.".into()),
        }
    }
}
impl Backend for Native {
    type Stream = cpal::Stream;
    fn prepare(
        &mut self,
        selected: Option<&str>,
        rate: u32,
        buffer: u32,
    ) -> Result<Prepared<Self::Stream>, String> {
        use cpal::traits::DeviceTrait;
        let device = Self::device(selected)?;
        let default = device
            .default_output_config()
            .map_err(|e| format!("Output configuration: {e}"))?;
        let supported = if default.sample_rate() == rate && supported_format(default.sample_format()) {
            Some(default)
        } else {
            device.supported_output_configs().map_err(|e| format!("Output configurations: {e}"))?
                .filter(|config| config.channels()>0 && config.channels()<=32 && supported_format(config.sample_format()))
                .find_map(|config| config.try_with_sample_rate(rate))
        }.ok_or("This output does not support the session sample rate. Your current output is unchanged.")?;
        let mut config = supported.config();
        if config.channels == 0 || config.channels > 32 {
            return Err("Unsupported output channel count.".into());
        }
        let format = supported.sample_format();
        // The Buffer step's callback when the device supports it, else its
        // default (`device::buffer_frames_for`).
        let preferred = super::buffer_size_for(supported.buffer_size(), buffer, rate);
        let ((stream, incoming, notices, release), buffer) = super::open_with_buffer(preferred, |size| {
            config.buffer_size = size;
            let notices = Arc::new(StreamNotices::default());
            let (incoming, receiver) = RingBuffer::new(1);
            let release = Arc::new(AtomicBool::new(false));
            let callback = Callback {
                renderer: None,
                incoming: receiver,
                release: release.clone(),
                notices: notices.clone(),
                rate,
                shared: self.shared.clone(),
                interactive: self.interactive,
                audible: self.audible,
                guard: super::output_guard::OutputGuard::new(self.output_control.clone()),
                diagnostic: Some(super::test_sound::Diagnostic::new(
                    self.test_signal.clone(),
                    self.shared.clone(),
                    self.output_control.clone(),
                )),
            };
            let signal = self.test_signal.clone();
            let stream = match format {
                cpal::SampleFormat::F32 => {
                    build::<f32>(&device, config, callback, notices.clone(), signal)
                }
                cpal::SampleFormat::I16 => {
                    build::<i16>(&device, config, callback, notices.clone(), signal)
                }
                cpal::SampleFormat::U16 => {
                    build::<u16>(&device, config, callback, notices.clone(), signal)
                }
                _ => unreachable!(),
            }?;
            stream.play().map_err(|e| format!("Start output: {e}"))?;
            Ok((stream, incoming, notices, release))
        })?;
        // Before the renderer is lent: its first buffer is stamped with it.
        notices.latency_ns.store(
            timing::latency_ns(&device, timing::Side::Output),
            Ordering::Relaxed,
        );
        let info = OutputInfo {
            name: device.to_string(),
            sample_rate: rate,
            channels: config.channels,
            sample_format: format!("{format:?}"),
            buffer_frames: match buffer {
                cpal::BufferSize::Fixed(frames) => Some(frames),
                cpal::BufferSize::Default => None,
            },
            buffer_requested: match buffer {
                cpal::BufferSize::Fixed(frames) => Some(frames),
                cpal::BufferSize::Default => None,
            },
        };
        Ok(Prepared {
            stream: Some(stream),
            #[cfg(target_os = "macos")]
            workgroup: workgroup::Binding::for_device(&device),
            incoming: Some(incoming),
            returned: None,
            info,
            notices,
            release,
        })
    }
    fn default_name(&self) -> Option<String> {
        use cpal::traits::HostTrait;
        cpal::default_host()
            .default_output_device()
            .map(|device| device.to_string())
    }
    fn connected(&self, selected: Option<&str>, name: &str) -> bool {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        match selected {
            Some(id) => id
                .parse()
                .ok()
                .and_then(|id| host.device_by_id(&id))
                .is_some(),
            // Enumeration failing proves nothing was lost.
            None => host.output_devices().map_or(true, |mut devices| {
                devices.any(|device| device.to_string() == name)
            }),
        }
    }
    fn latency_ns(&self, selected: Option<&str>) -> u64 {
        Self::device(selected).map_or(0, |d| timing::latency_ns(&d, timing::Side::Output))
    }
    fn returned(&self, selected: Option<&str>, name: &str) -> Option<u32> {
        let device = Self::device(selected).ok()?;
        (selected.is_some() || device.to_string() == name)
            .then(|| timing::device_rate(&device))
            .flatten()
    }
}
fn supported_format(format: cpal::SampleFormat) -> bool {
    matches!(
        format,
        cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16
    )
}
struct Callback {
    renderer: Option<renderer_owner::Lease>,
    incoming: rtrb::Consumer<renderer_owner::Lease>,
    /// Set by the worker to take the renderer back: dropping the lease
    /// returns it through its ring (no allocation, no lock).
    release: Arc<AtomicBool>,
    /// Where the callback says the buffer size it is handed.
    notices: Arc<StreamNotices>,
    /// The stream's rate: the callback's period is its frames at this rate.
    rate: u32,
    /// Where the callback says its size to the host's start lead
    /// (`Shared::callback_frames`).
    shared: Arc<crate::render::Shared>,
    interactive: bool,
    audible: bool,
    diagnostic: Option<super::test_sound::Diagnostic>,
    guard: super::output_guard::OutputGuard,
}
impl Callback {
    fn output<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        stamp: Option<(u64, u64)>,
    ) where
        f32: cpal::FromSample<T>,
    {
        // `Instant::now` reads the monotonic clock without a system call
        // (`mach_absolute_time` on macOS); the share is one `fetch_max`.
        let began = Instant::now();
        let frames = output
            .len()
            .checked_div(channels)
            .map_or(0, |frames| frames.min(u32::MAX as usize) as u32);
        if frames != 0 {
            self.notices.frames.fetch_max(frames, Ordering::Relaxed);
            self.shared.callback_frames.store(frames, Ordering::Relaxed);
        }
        if self.release.load(Ordering::Acquire) {
            drop(self.renderer.take());
        } else if self.renderer.is_none() {
            self.renderer = self.incoming.pop().ok();
        }
        // Only the callback holding the lease writes the device count.
        // The renderer counts before the final ramp and safety cut.
        let before = self.shared.device_nonzero.load(Ordering::Relaxed);
        match self.renderer.as_mut() {
            Some(renderer) => {
                if self.interactive {
                    renderer.output_to_device_at(output, channels, stamp)
                } else {
                    renderer.output(output, channels, self.audible)
                }
            }
            None => output.fill(T::EQUILIBRIUM),
        }
        if self.renderer.is_some() {
            if let Some(test) = self.diagnostic.as_mut() {
                test.mix(output, channels);
            }
        }
        if self.interactive {
            let sent = self.guard.finish(output, channels, self.rate, began.elapsed(), &self.shared);
            if self.renderer.is_some() {
                self.shared.device_nonzero.store(before.saturating_add(sent), Ordering::Relaxed);
            }
            if let Some(gate) = self.renderer.as_mut().and_then(|r| r.send_gate().as_mut()) {
                gate.finish(
                    frames,
                    self.rate,
                    began.elapsed(),
                    self.notices.route_changes.load(Ordering::Acquire),
                    self.notices.lost.load(Ordering::Acquire) != 0,
                );
            }
        }
        let elapsed = began.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
        self.notices.callback_took(elapsed, frames, self.rate);
    }
}
fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut callback: Callback,
    notices: Arc<StreamNotices>,
    test_signal: Arc<super::test_sound::Signal>,
) -> Result<cpal::Stream, String>
where
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let channels = config.channels as usize;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |output, info: &cpal::OutputCallbackInfo| {
                let latency = callback.notices.latency_ns.load(Ordering::Relaxed);
                let stamp = timing::output_stamp(info.timestamp(), latency);
                callback.output(output, channels, Some(stamp))
            },
            move |error| {
                // A route change (the system default moved, headphones
                // plugged in) keeps the stream: the worker mutes only when
                // the device it played on is gone (`Backend::connected`).
                // An overload is counted and changes nothing else.
                let notice = super::record_stream_notice(error.kind(), &notices);
                if notices.active.load(Ordering::Acquire)
                    && matches!(notice, Notice::RouteChange | Notice::Lost(_))
                {
                    test_signal.cancel();
                }
            },
            Some(Duration::from_secs(5)),
        )
        .map_err(|e| format!("Open output: {e}"))
}

pub(super) struct Worker {
    requests: mpsc::SyncSender<Request>,
    closing: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    thread: Option<JoinHandle<Result<(), String>>>,
    busy: Arc<AtomicBool>,
    output_control: Lifecycle,
    test_signal: Arc<super::test_sound::Signal>,
    shared: Arc<crate::render::Shared>,
    /// The Buffer step the next stream opens with (the worker thread reads
    /// it at each prepare).
    buffer: Arc<AtomicU32>,
    /// The sound was on when its device was lost: it comes back on with it.
    /// Written, like the monitor itself, holding `state`.
    resume: Arc<AtomicBool>,
}
impl Worker {
    pub fn open(
        renderer: Renderer,
        rate: u32,
        shared: Arc<crate::render::Shared>,
        interactive: bool,
        audible: bool,
        output_control: Lifecycle,
        hard_muted: bool,
    ) -> Result<Self, String> {
        let signal = Arc::new(super::test_sound::Signal::new(rate, hard_muted));
        Self::with_backend_control(
            Native {
                shared: shared.clone(),
                interactive,
                audible,
                test_signal: signal.clone(),
                output_control: output_control.clone(),
            },
            renderer,
            rate,
            shared,
            output_control,
            signal,
        )
    }
    #[cfg(test)]
    fn with_backend<B: Backend>(
        backend: B,
        renderer: Renderer,
        rate: u32,
        shared: Arc<crate::render::Shared>,
    ) -> Result<Self, String> {
        Self::with_backend_control(
            backend,
            renderer,
            rate,
            shared,
            Lifecycle::default(),
            Arc::new(super::test_sound::Signal::new(rate, true)),
        )
    }
    fn with_backend_control<B: Backend>(
        backend: B,
        renderer: Renderer,
        rate: u32,
        shared: Arc<crate::render::Shared>,
        output_control: Lifecycle,
        test_signal: Arc<super::test_sound::Signal>,
    ) -> Result<Self, String> {
        let (requests, receiver) = mpsc::sync_channel(1);
        let busy = Arc::new(AtomicBool::new(false));
        let closing = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(AtomicU32::new(super::DEFAULT_BUFFER));
        let resume = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State {
            info: OutputInfo {
                name: String::new(),
                sample_rate: rate,
                channels: 2,
                sample_format: String::new(),
                buffer_frames: None,
                buffer_requested: None,
            },
            selected: None,
            available: false,
            error: None,
            notice: None,
            route_changes: 0,
            realtime_warnings: 0,
            overloads: 0,
            callback_share: 0.0,
            error_kind: None,
            changing: false,
            buffer: super::DEFAULT_BUFFER,
        }));
        let (ready, initialized) = mpsc::sync_channel(1);
        let end = closing.clone();
        let view = state.clone();
        let pending = busy.clone();
        let gate = output_control.clone();
        let output_shared = shared.clone();
        let step = buffer.clone();
        let sounding = resume.clone();
        let thread = thread::Builder::new()
            .name("note-output".into())
            .spawn(move || {
                let result = run(
                    backend,
                    renderer,
                    Control {
                        rate,
                        shared,
                        receiver,
                        closing: end,
                        state: view.clone(),
                        ready,
                        busy: pending,
                        output_control: gate,
                        buffer: step,
                        resume: sounding,
                    },
                );
                if let Err(error) = &result {
                    let mut state = view.lock().unwrap_or_else(|e| e.into_inner());
                    state.available = false;
                    state.error = Some(error.clone());
                }
                result
            })
            .map_err(|e| format!("Start output worker: {e}"))?;
        match initialized.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => Ok(Self {
                requests,
                closing,
                state,
                thread: Some(thread),
                busy,
                output_control,
                test_signal,
                shared: output_shared,
                buffer,
                resume,
            }),
            result => {
                closing.store(true, Ordering::Release);
                let _ = thread.join();
                Err(match result {
                    Ok(Err(e)) => e,
                    _ => "Output initialization timed out.".into(),
                })
            }
        }
    }
    pub(super) fn clear_monitor_trip(&self) {
        self.output_control.clear_monitor_trip();
    }
    /// The person turns the sound on or off: from then on it is theirs, not
    /// a lost device's to bring back.
    pub(super) fn set_monitor(&self, enabled: bool) {
        let _state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.resume.store(false, Ordering::Release);
        self.shared.monitor_enabled.store(enabled, Ordering::Release);
    }
    pub fn state(&self) -> State {
        let mut value = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        value.changing = self.busy.load(Ordering::Acquire);
        if value.error.is_none() {
            value.error = self.output_control.monitor_notice().map(str::to_owned);
        }
        value
    }
    pub fn stopped_unexpectedly(&self) -> bool {
        !self.closing.load(Ordering::Acquire)
            && self
                .thread
                .as_ref()
                .is_some_and(|thread| thread.is_finished())
    }
    pub(super) fn cancel_test_sound(&self) {
        self.test_signal.cancel();
    }
    pub fn test_sound(&self) -> Result<(), String> {
        if self.closing.load(Ordering::Acquire)
            || self.busy.load(Ordering::Acquire)
            || !self.state().available
        {
            return Err("Wait for an available audio output before testing sound.".into());
        }
        self.test_signal.request(&self.shared, &self.output_control)
    }
    pub fn select(&self, id: Option<String>, reply: Reply) -> Result<(), String> {
        self.request(id, reply, false)
    }
    /// The Buffer step the output opens with.
    pub fn buffer(&self) -> u32 {
        self.buffer.load(Ordering::Acquire)
    }
    /// Reopen the output on the device it plays (or follows) with the
    /// Buffer step `step`, as a device change does: the old stream keeps
    /// the renderer until the new one has it, and a stream that cannot
    /// open leaves the old one playing (with its old step).
    pub fn set_buffer(&self, step: u32, reply: Reply) -> Result<(), String> {
        if !super::valid_buffer(step) {
            return Err("Choose a buffer of 128, 256, 512 or 1024.".into());
        }
        let selected = self.state().selected;
        // The step travels beside the request: the worker reads it when it
        // prepares, and puts the old one back if the reopen fails.
        let previous = self.buffer.swap(step, Ordering::AcqRel);
        let result = self.request(selected, reply, true);
        if result.is_err() {
            self.buffer.store(previous, Ordering::Release);
        }
        result
    }
    fn request(&self, id: Option<String>, reply: Reply, reopen: bool) -> Result<(), String> {
        let epoch = self.output_control.admit()?;
        if id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 1024)
        {
            return Err("Invalid output device identity.".into());
        }
        if self.closing.load(Ordering::Acquire) {
            return Err("The output owner is closing.".into());
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(
                "An output change is already preparing. Wait before choosing again.".into(),
            );
        }
        let result = self
            .requests
            .try_send(Request::Select {
                selected: id,
                reply,
                epoch,
                reopen,
            })
            .map_err(|_| "The output owner is busy. Try again.".into());
        if result.is_err() {
            self.busy.store(false, Ordering::Release);
        } else {
            self.test_signal.cancel();
        }
        result
    }
    pub fn close(&mut self) -> Result<(), String> {
        self.closing.store(true, Ordering::Release);
        self.thread.take().map_or(Ok(()), |thread| {
            thread
                .join()
                .map_err(|_| "Output worker failed.".to_owned())?
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

struct Control {
    rate: u32,
    shared: Arc<crate::render::Shared>,
    receiver: mpsc::Receiver<Request>,
    closing: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    ready: mpsc::SyncSender<Result<(), String>>,
    busy: Arc<AtomicBool>,
    output_control: Lifecycle,
    buffer: Arc<AtomicU32>,
    resume: Arc<AtomicBool>,
}
/// Where the renderer is. `available` and the "sound stays off" notice are
/// read from this, never kept beside it.
enum Route<S> {
    /// A stream plays the renderer.
    Live(Prepared<S>),
    /// No output works: the same graph drains to memory at wall rate so the
    /// clock keeps going (the music worker pauses on this edge).
    Offline(Renderer),
}
fn run<B: Backend>(mut backend: B, renderer: Renderer, control: Control) -> Result<(), String> {
    let Control {
        rate,
        shared,
        receiver,
        closing,
        state,
        ready,
        busy,
        output_control,
        buffer,
        resume,
    } = control;
    // The step the live stream was opened with (a failed reopen puts it back).
    let mut opened_step = buffer.load(Ordering::Acquire);
    let mut route = match backend.prepare(None, rate, opened_step) {
        Ok(mut prepared) => {
            prepared
                .attach(renderer)
                .map_err(|_| "The initial output closed before it accepted its renderer.")?;
            Route::Live(prepared)
        }
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    if let Route::Live(current) = &route {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = State {
            info: current.info.clone(),
            selected: None,
            available: true,
            error: None,
            notice: None,
            route_changes: 0,
            realtime_warnings: 0,
            overloads: 0,
            callback_share: 0.0,
            error_kind: None,
            changing: false,
            buffer: opened_step,
        };
    }
    let _ = ready.send(Ok(()));
    let mut scratch = [0.0f32; crate::render::BLOCK * 2];
    let mut next_frame = Instant::now();
    let block_time = Duration::from_secs_f64(crate::render::BLOCK as f64 / f64::from(rate));
    let mut last_routes = 0;
    let mut last_warnings = 0;
    let mut last_overloads = 0;
    // The longest callback over the current second (thousandths of a
    // period), published once a second.
    let mut worst_share = 0u32;
    let mut share_since = Instant::now();
    let mut waiting: Option<Waiting> = None;
    // When NOTE last set a device back to the session's rate by itself.
    let mut reclaimed: Option<Instant> = None;
    loop {
        if closing.load(Ordering::Acquire) {
            break;
        }
        let live = matches!(route, Route::Live(_));
        if let Some(lost) = &mut waiting {
            if live && !resume.load(Ordering::Acquire) {
                // The sound was turned on (or off) by hand meanwhile.
                let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                (view.error, view.notice) = (None, None);
                waiting = None;
            } else if !lost.said && (lost.failures != 0 || lost.since.elapsed() >= SETTLES) {
                lost.said = true;
                state.lock().unwrap_or_else(|e| e.into_inner()).notice = Some(lost.lost());
            }
        }
        // Back as the system default, where the stream has followed it.
        if live && waiting.as_mut().is_some_and(|lost| lost.ready(&backend, None)) {
            let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(lost) = waiting.take().filter(|_| resume.swap(false, Ordering::AcqRel)) {
                shared.monitor_enabled.store(true, Ordering::Release);
                view.error = None;
                view.notice = Some(lost.back(true));
            }
        }
        if let Route::Live(current) = &mut route {
            let condition = current.notices.condition();
            let overloads = current.notices.overloads.load(Ordering::Acquire);
            // The device's latency moves with its route, rate and buffer. A
            // system default that changes its rate says nothing, so it is
            // also read once a second.
            let mut relatency = false;
            worst_share = worst_share.max(current.notices.worst_share.swap(0, Ordering::Relaxed));
            if share_since.elapsed() >= Duration::from_secs(1) {
                state.lock().unwrap_or_else(|e| e.into_inner()).callback_share =
                    f64::from(worst_share) / 1000.0;
                worst_share = 0;
                share_since = Instant::now();
                relatency = true;
            }
            if overloads != last_overloads {
                state.lock().unwrap_or_else(|e| e.into_inner()).overloads +=
                    overloads - last_overloads;
                last_overloads = overloads;
            }
            let routes = current.notices.route_changes.load(Ordering::Acquire);
            let warnings = current.notices.realtime_warnings.load(Ordering::Acquire);
            // The size the callback is handed is the size in use, whatever
            // was asked for (a device that runs at its own default says it
            // only by its callbacks).
            let frames = current.notices.frames.load(Ordering::Relaxed);
            if frames != 0 && current.info.buffer_frames != Some(frames) {
                current.info.buffer_frames = Some(frames);
                state.lock().unwrap_or_else(|e| e.into_inner()).info.buffer_frames = Some(frames);
                relatency = true;
            }
            if routes != last_routes || warnings != last_warnings {
                let selected = state.lock().unwrap_or_else(|e| e.into_inner()).selected.clone();
                let (name, lost) = if routes != last_routes {
                    #[cfg(target_os = "macos")]
                    current.workgroup.changed(selected.as_deref());
                    (
                        backend.default_name(),
                        !backend.connected(selected.as_deref(), &current.info.name),
                    )
                } else {
                    (None, false)
                };
                // Only a real loss mutes: headphones unplugged (the old
                // device is gone and the default moved to the speakers).
                // Plugging headphones in, or any default change while the
                // played device is still there, keeps the sound on.
                let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                if lost
                    && current.notices.active.load(Ordering::Acquire)
                    && shared.monitor_enabled.swap(false, Ordering::AcqRel)
                {
                    let gone = Waiting::new(selected, current.info.name.clone(), false, false);
                    view.error = Some(gone.lost());
                    view.notice = view.error.clone();
                    resume.store(true, Ordering::Release);
                    waiting = Some(gone);
                }
                view.route_changes += routes - last_routes;
                view.realtime_warnings += warnings - last_warnings;
                if view.selected.is_none() {
                    if let Some(name) = name {
                        view.info.name = name.clone();
                        current.info.name = name;
                    }
                }
                relatency |= routes != last_routes;
                last_routes = routes;
                last_warnings = warnings;
            }
            if relatency && condition == Condition::Playing {
                let selected = state.lock().unwrap_or_else(|e| e.into_inner()).selected.clone();
                current
                    .notices
                    .latency_ns
                    .store(backend.latency_ns(selected.as_deref()), Ordering::Relaxed);
            }
            if let Condition::Lost(kind) = condition {
                {
                    let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                    let sounding = shared.monitor_enabled.swap(false, Ordering::AcqRel);
                    // Lost while still waiting for another: that one's sound.
                    let gone = waiting.get_or_insert_with(|| {
                        resume.store(sounding, Ordering::Release);
                        let (selected, name) = (view.selected.clone(), current.info.name.clone());
                        let rate_changed = kind == cpal::ErrorKind::StreamInvalidated
                            && backend.returned(selected.as_deref(), &name).is_some();
                        let contested = reclaimed.is_some_and(|at| at.elapsed() < CONTESTED);
                        Waiting::new(selected, name, rate_changed, rate_changed && contested)
                    });
                    view.error = Some(gone.lost());
                    if gone.said {
                        view.notice = view.error.clone();
                    }
                }
                let renderer = current
                    .close()?
                    .ok_or("The failed output did not return its renderer.")?;
                route = Route::Offline(renderer);
                next_frame = Instant::now();
                let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                view.available = false;
                view.error_kind = Some(format!("{kind:?}"));
                view.callback_share = 0.0;
            }
        }
        if let Route::Offline(renderer) = &mut route {
            if Instant::now() >= next_frame {
                // The same graph drains to memory while disconnected. The
                // music worker pauses transport and input on this status edge.
                renderer.output(&mut scratch, 2, false);
                next_frame += block_time;
            }
        }
        let (request, returning) = match receiver.recv_timeout(Duration::from_millis(1)) {
            Ok(request) => (request, false),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // The lost device is back: open it as a choice of it does.
                let offline = matches!(route, Route::Offline(_));
                let Some(lost) = waiting.as_mut().filter(|_| offline) else {
                    continue;
                };
                if !lost.ready(&backend, Some(rate)) {
                    continue;
                }
                let Ok(epoch) = output_control.admit() else {
                    continue;
                };
                if busy
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    continue; // Another choice is on its way.
                }
                let request = Request::Select {
                    selected: lost.selected.clone(),
                    reply: mpsc::sync_channel(1).0,
                    epoch,
                    reopen: true,
                };
                // Until it opens; a success clears `waiting`.
                lost.failed();
                (request, true)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let Request::Select {
            selected,
            reply,
            epoch,
            reopen,
        } = request;
        let step = buffer.load(Ordering::Acquire);
        struct ClearBusy(Arc<AtomicBool>);
        impl Drop for ClearBusy {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _pending = ClearBusy(busy.clone());
        if closing.load(Ordering::Acquire) {
            let _ = reply.try_send(Err("The output owner is closing.".into()));
            continue;
        }
        let previous = state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if previous.available && selected == previous.selected && !reopen {
            let mut applied = previous;
            applied.error = None;
            *state.lock().unwrap_or_else(|e| e.into_inner()) = applied.clone();
            let _ = reply.try_send(Ok(applied));
            continue;
        }
        // A refused change keeps the step the live stream opened with.
        let refuse = |error: String| {
            buffer.store(opened_step, Ordering::Release);
            let _ = reply.try_send(Err(error));
        };
        let mut prepared = match backend.prepare(selected.as_deref(), rate, step) {
            Ok(value) => value,
            Err(error) => {
                if !returning {
                    state.lock().unwrap_or_else(|e| e.into_inner()).error = Some(error.clone());
                }
                refuse(error);
                continue;
            }
        };
        if closing.load(Ordering::Acquire) {
            refuse("The output owner is closing.".into());
            continue;
        }
        if prepared.notices.condition() != Condition::Playing {
            refuse(
                "The selected output became unavailable. Your current output is unchanged.".into(),
            );
            continue;
        }
        let commit = match output_control.commit(epoch) {
            Ok(guard) => guard,
            Err(error) => {
                refuse(error);
                continue;
            }
        };
        // The old stream hands the renderer back and stays open, silent,
        // until the new one has it.
        let (renderer, old) = match route {
            Route::Offline(renderer) => (renderer, None),
            Route::Live(mut current) => match current.detach()? {
                Some(renderer) => (renderer, Some(current)),
                None => return Err("The old output did not return its renderer.".into()),
            },
        };
        match prepared.attach(renderer) {
            Ok(()) => {
                drop(old);
                drop(commit);
                let info = prepared.info.clone();
                route = Route::Live(prepared);
                last_routes = 0;
                last_warnings = 0;
                last_overloads = 0;
                opened_step = step;
                let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                // Its own device back: the sound as it was. A device chosen
                // by hand after a loss starts with the sound off.
                let sound = resume.swap(false, Ordering::AcqRel);
                let lost = waiting.take().filter(|_| returning);
                if sound && lost.is_some() {
                    shared.monitor_enabled.store(true, Ordering::Release);
                }
                if lost.as_ref().is_some_and(|l| l.rate != Some(rate)) {
                    reclaimed = Some(Instant::now());
                }
                let applied = State {
                    info,
                    selected,
                    available: true,
                    error: None,
                    notice: lost.map(|l| l.back(sound)),
                    error_kind: None,
                    buffer: step,
                    ..previous
                };
                *view = applied.clone();
                drop(view);
                let _ = reply.try_send(Ok(applied));
            }
            Err(renderer) => {
                drop(prepared);
                drop(commit);
                buffer.store(opened_step, Ordering::Release);
                // The new stream died before it took the renderer: give it
                // back to the old one, which never stopped.
                let renderer = *renderer;
                #[cfg(target_os = "macos")]
                renderer.set_track_workgroup(None);
                let fallback = old.filter(|old| !old.release_dead());
                route = match fallback {
                    Some(mut old) => match old.attach(renderer) {
                        Ok(()) => Route::Live(old),
                        Err(renderer) => Route::Offline(*renderer),
                    },
                    None => Route::Offline(renderer),
                };
                let mut view = state.lock().unwrap_or_else(|e| e.into_inner());
                match &route {
                    Route::Live(_) => {
                        view.error = Some(
                            "The selected output disconnected. Your current output is unchanged."
                                .into(),
                        );
                    }
                    Route::Offline(_) => {
                        shared.monitor_enabled.store(false, Ordering::Release);
                        view.available = false;
                        if !returning {
                            view.error = Some(
                                "The selected output disconnected. Choose an output to reconnect."
                                    .into(),
                            );
                        }
                        next_frame = Instant::now();
                    }
                }
                let _ = reply.try_send(Err(view.error.clone().unwrap()));
            }
        }
    }
    if let Route::Live(mut current) = route {
        drop(current.close()?);
    }
    while let Ok(Request::Select { reply, .. }) = receiver.try_recv() {
        let _ = reply.try_send(Err("The output owner is closing.".into()));
    }
    busy.store(false, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod stack;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Host, SoundSettings};
    #[test]
    fn audio_send_real_callback_forwards_master_while_local_output_is_silent() {
        // No streams, network, microphone or physical device. Drive the same
        // callback used by CPAL and inspect its output in memory.
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let shared = port.shared.clone();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        assert!(host.enable_audio_tap().is_err()); // No interactive device attached.
        let gate = Lifecycle::default();
        let anchor = renderer.take_tracks().unwrap().anchor;
        crate::audio_send::attach(&mut host, &mut renderer, anchor.clone(), gate.clone());
        let (lease, mut returned) = renderer_owner::lend(renderer);
        let (_, incoming) = RingBuffer::new(1);
        let mut callback = Callback {
            renderer: Some(lease),
            incoming,
            release: Arc::new(AtomicBool::new(false)),
            notices: Arc::new(StreamNotices::default()),
            rate: 48000,
            shared: shared.clone(),
            interactive: true,
            audible: false,
            diagnostic: None,
            guard: crate::device::output_guard::OutputGuard::new(gate.clone()),
        };
        let mut device = [0.0f32; 2048];
        // Do not forward pre-opt-in audio already on the capture queue.
        callback.output(&mut device, 2, None);
        let mut tap = host.enable_audio_tap().unwrap();
        assert!(host.enable_audio_tap().is_err());
        host.collect().unwrap();
        assert!(tap.pop().is_none());
        host.player_on(60, 0.7).unwrap();
        let mut heard = false;
        for _ in 0..12 {
            callback.output(&mut device, 2, Some((10_000_000, 4_000_000)));
            assert!(device.iter().all(|&x| x == 0.0));
            let pcm = host.port.capture.peek().unwrap();
            let first = (pcm.left, pcm.right);
            let clock = anchor.read().unwrap();
            host.pump(host.now()).unwrap();
            for i in 0..4 {
                let b = tap.pop().expect("one stereo packet per render chunk");
                assert_eq!((b.frames, b.rate), (256, 48000));
                assert_eq!(b.at_ns, clock.mono_ns + 6_000_000 + i * 256_000_000_000 / 48000);
                if i == 0 {
                    for j in 0..256 {
                        assert_eq!(b.samples[2 * j], (first.0[j] * 32767.).round() as i16);
                        assert_eq!(b.samples[2 * j + 1], (first.1[j] * 32767.).round() as i16);
                    }
                }
                heard |= b.samples.iter().any(|&x| x != 0);
            }
            assert!(tap.pop().is_none());
        }
        assert!(heard);
        assert_eq!(tap.dropped(), 0);
        assert_eq!(shared.device_nonzero.load(Ordering::Relaxed), 0);

        callback.output(&mut device, 2, None);
        host.collect().unwrap();
        gate.cut_output();
        gate.resume_output_after(u64::MAX);
        assert!(tap.pop().is_none(), "fast Stop/Play cannot revive an older buffer");
        callback.output(&mut device, 2, None);
        host.collect().unwrap();
        assert!(tap.pop().is_some());
        assert_eq!(tap.dropped(), 1024);
        host.disable_audio_tap();
        assert!(tap.pop().is_none());
        let mut next = host.enable_audio_tap().unwrap();
        callback.output(&mut device, 2, None);
        host.collect().unwrap();
        assert!(next.pop().is_some());
        assert!(tap.pop().is_none());
        drop(callback);
        assert!(next.pop().is_none(), "a returned lease cannot send queued frames");
        drop(returned.reclaim().unwrap());
    }

    #[test]
    fn stop_silences_the_device_without_waiting_for_voice_releases() {
        // Run the same callback as the device with an in-memory output slice.
        let (renderer, port) = Renderer::new(48000).unwrap();
        let shared = port.shared.clone();
        shared.monitor_enabled.store(true, Ordering::Release);
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let gate = Lifecycle::default();
        let (lease, mut returned) = renderer_owner::lend(renderer);
        let (_, incoming) = RingBuffer::new(1);
        let mut callback = Callback {
            renderer: Some(lease),
            incoming,
            release: Arc::new(AtomicBool::new(false)),
            notices: Arc::new(StreamNotices::default()),
            rate: 48000,
            shared: shared.clone(),
            interactive: true,
            audible: true,
            diagnostic: None,
            guard: crate::device::output_guard::OutputGuard::new(gate.clone()),
        };
        host.player_on(60, 0.7).unwrap();
        let mut block = [0.0f32; 2048];
        let mut heard = false;
        for _ in 0..8 {
            callback.output(&mut block, 2, None);
            heard |= block.iter().any(|&x| x != 0.);
            host.pump(host.now()).unwrap();
        }
        assert!(heard && shared.monitor_enabled.load(Ordering::Acquire));
        let heard_count = shared.device_nonzero.load(Ordering::Acquire);
        assert!(heard_count > 0);
        gate.cut_output();
        // Intentionally leave the key held and the session thread stalled.
        for _ in 0..10 {
            block.fill(0.75);
            callback.output(&mut block, 2, None);
            assert!(block.iter().all(|&x| x == 0.0));
        }
        assert!(shared.monitor_enabled.load(Ordering::Acquire));
        assert_eq!(shared.device_nonzero.load(Ordering::Acquire), heard_count);
        drop(callback);
        drop(returned.reclaim().unwrap());
    }

    struct FakeStream {
        closing: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }
    impl Drop for FakeStream {
        fn drop(&mut self) {
            self.closing.store(true, Ordering::Release);
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }
    }
    #[derive(Default)]
    struct Observed {
        notices: Vec<Arc<StreamNotices>>,
        /// Devices (by name) no longer connected.
        gone: Vec<String>,
        /// The next prepare fails (a device that will not reopen).
        refuse_next: bool,
        /// What the device playing now says its latency is.
        latency_ns: u64,
        /// The rate every device runs at; 0: the session's.
        rate: u32,
    }
    struct Fake {
        observed: Arc<Mutex<Observed>>,
        preparing: mpsc::SyncSender<()>,
        resume: mpsc::Receiver<()>,
    }
    impl Backend for Fake {
        type Stream = FakeStream;
        fn prepare(
            &mut self,
            selected: Option<&str>,
            rate: u32,
            buffer: u32,
        ) -> Result<Prepared<FakeStream>, String> {
            if selected == Some("missing") {
                return Err("Device disappeared during enumeration.".into());
            }
            if std::mem::take(&mut self.observed.lock().unwrap().refuse_next) {
                return Err("The device refused to reopen.".into());
            }
            if selected == Some("slow") {
                self.preparing.send(()).unwrap();
                self.resume.recv_timeout(Duration::from_secs(2)).unwrap();
            }
            let notices = Arc::new(StreamNotices::default());
            self.observed.lock().unwrap().notices.push(notices.clone());
            let (sender, incoming) = RingBuffer::new(1);
            let closing = Arc::new(AtomicBool::new(false));
            let done = closing.clone();
            let release = Arc::new(AtomicBool::new(false));
            let flag = release.clone();
            // "dies": the stream starts, then its callback ends before it
            // takes a renderer (a device lost right after preparing).
            let dies = selected == Some("dies");
            // "stubborn": refuses every fixed size and runs at its own
            // 512-frame default, which it reports only by its callbacks.
            let requested = (selected != Some("stubborn"))
                .then(|| super::super::buffer_frames_for(buffer, rate));
            let frames = requested.unwrap_or(512) as usize;
            let callback_notices = notices.clone();
            let thread = thread::spawn(move || {
                if dies {
                    drop(incoming);
                    return;
                }
                let mut callback = Callback {
                    renderer: None,
                    incoming,
                    release: flag,
                    notices: callback_notices,
                    rate,
                    shared: Arc::new(crate::render::Shared::default()),
                    interactive: true,
                    audible: false,
                    guard: crate::device::output_guard::OutputGuard::new(Lifecycle::default()),
                    diagnostic: None,
                };
                let mut samples = vec![0.0f32; frames * 2];
                let mut next = Instant::now();
                while !done.load(Ordering::Acquire) {
                    callback.output(&mut samples, 2, None);
                    assert!(samples.iter().all(|n| *n == 0.0));
                    next += Duration::from_secs_f64(frames as f64 / f64::from(rate));
                    thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            });
            Ok(Prepared {
                #[cfg(target_os = "macos")]
                workgroup: Default::default(),
                stream: Some(FakeStream {
                    closing,
                    thread: Some(thread),
                }),
                incoming: Some(sender),
                returned: None,
                info: OutputInfo {
                    name: selected.unwrap_or("default").into(),
                    sample_rate: rate,
                    channels: 2,
                    sample_format: "F32".into(),
                    buffer_frames: requested,
                    buffer_requested: requested,
                },
                notices,
                release,
            })
        }
        fn connected(&self, _selected: Option<&str>, name: &str) -> bool {
            !self.observed.lock().unwrap().gone.iter().any(|gone| gone == name)
        }
        fn latency_ns(&self, _selected: Option<&str>) -> u64 {
            self.observed.lock().unwrap().latency_ns
        }
        fn returned(&self, selected: Option<&str>, name: &str) -> Option<u32> {
            let seen = self.observed.lock().unwrap();
            (!seen.gone.iter().any(|gone| gone == selected.unwrap_or(name)))
                .then_some(if seen.rate == 0 { 48000 } else { seen.rate })
        }
    }
    fn fixture() -> (
        super::super::DeviceSession,
        Arc<Mutex<Observed>>,
        mpsc::Receiver<()>,
        mpsc::SyncSender<()>,
    ) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let close_fade = renderer.close_fade.clone();
        let shared = port.shared.clone();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_sound(SoundSettings {
            release: 0.05,
            reverb: 0.0,
            ..host.snapshot().sound
        })
        .unwrap();
        let observed = Arc::new(Mutex::new(Observed::default()));
        let (preparing, waiting) = mpsc::sync_channel(1);
        let (resume, ready) = mpsc::sync_channel(1);
        let output = Worker::with_backend(
            Fake {
                observed: observed.clone(),
                preparing,
                resume: ready,
            },
            renderer,
            48000,
            shared,
        )
        .unwrap();
        (
            super::super::DeviceSession {
                host,
                close_fade,
                #[cfg(target_os = "macos")]
                track_workgroup: None,
                output,
                output_available: true,
                started: Instant::now(),
                rate: 48000,
                channels: 2,
                device_name: "default".into(),
                sample_format: "F32".into(),
                audible: false,
                hard_muted: true,
            },
            observed,
            waiting,
            resume,
        )
    }
    fn until(
        session: &mut super::super::DeviceSession,
        test: impl Fn(&super::super::DeviceSession) -> bool,
    ) {
        let start = Instant::now();
        while !test(session) {
            session.pump().unwrap();
            assert!(start.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn finish(mut session: super::super::DeviceSession) {
        session.host.stop("fake-device-test").unwrap();
        let start = Instant::now();
        while !session.host.drained() {
            session.pump().unwrap();
            assert!(
                start.elapsed() < Duration::from_secs_f64(crate::render::DRAIN_SECONDS + 2.0),
                "{}",
                session.host.cleanup()
            );
            thread::sleep(Duration::from_millis(1));
        }
        let capture = session.finish(None).unwrap();
        assert_eq!(capture.report["success"], true);
        assert_eq!(capture.report["device"]["outputWorkerJoined"], true);
        assert_eq!(capture.report["cleanup"]["forcedLeaseTeardown"], 0);
    }
    #[test]
    fn preparing_a_new_output_does_not_block_music_commands_or_retire_live_ownership() {
        let (mut session, _, preparing, resume) = fixture();
        session
            .host
            .loop_command(note_core::looper::Command::Record)
            .unwrap();
        session.host.player_on(60, 0.7).unwrap();
        until(&mut session, |s| s.host.now() > 0.04);
        session.host.player_off(60).unwrap();
        session
            .host
            .loop_command(note_core::looper::Command::Stop(String::new()))
            .unwrap();
        session.host.player_on(67, 0.7).unwrap();
        let before = session.host.snapshot();
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("slow".into()), reply).unwrap();
        preparing.recv_timeout(Duration::from_secs(1)).unwrap();
        let frame = session.host.now();
        session.host.set_count_in(2).unwrap();
        session.host.set_click_volume(17).unwrap();
        until(&mut session, |s| s.host.now() > frame + 0.04);
        assert!(receipt.try_recv().is_err());
        assert_eq!(session.host.snapshot().held, 1);
        resume.send(()).unwrap();
        let applied = receipt
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        assert_eq!(applied.selected.as_deref(), Some("slow"));
        session.pump().unwrap();
        let after = session.host.snapshot();
        assert_eq!(
            after.looper.as_ref().unwrap().revision,
            before.looper.as_ref().unwrap().revision
        );
        assert!(after.looper.as_ref().unwrap().can_undo);
        assert_eq!(after.held, 1);
        assert_eq!(after.click.count_in, 2);
        assert_eq!(after.click.volume, 17);
        let resumed = session.host.now();
        until(&mut session, |s| s.host.now() > resumed + 0.02);
        finish(session);
    }
    #[test]
    fn refused_output_keeps_the_current_stream_preferences_and_live_note() {
        let (mut session, _, _, _) = fixture();
        session.host.player_on(60, 0.7).unwrap();
        let before = session.host.music_settings();
        let frame = session.host.now();
        let (reply, receipt) = mpsc::sync_channel(1);
        session
            .select_output(Some("missing".into()), reply)
            .unwrap();
        assert!(receipt
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .is_err());
        until(&mut session, |s| s.host.now() > frame + 0.02);
        assert!(session.output_status().available);
        assert!(session.output_status().selected.is_none());
        assert_eq!(session.host.snapshot().held, 1);
        assert_eq!(session.host.music_settings(), before);
        finish(session);
    }
    #[test]
    fn unplug_pauses_recording_without_losing_notes_and_reconnect_keeps_sound_off() {
        let (mut session, observed, _, _) = fixture();
        session
            .host
            .loop_command(note_core::looper::Command::Record)
            .unwrap();
        session.host.player_on(60, 0.7).unwrap();
        until(&mut session, |s| s.host.now() > 0.04);
        let notices = observed.lock().unwrap().notices[0].clone();
        super::super::record_stream_notice(cpal::ErrorKind::DeviceNotAvailable, &notices);
        until(&mut session, |s| !s.output_available());
        let captured = session.host.snapshot();
        assert!(!captured.stopped);
        assert_eq!(captured.held, 0);
        let arrangement = captured.looper.unwrap();
        assert_eq!(arrangement.notes.len(), 1);
        assert!(arrangement.can_undo);
        assert_eq!(arrangement.state.state, note_core::looper::Mode::Paused);
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.02);
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(None, reply).unwrap();
        assert!(receipt
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .is_ok());
        session.pump().unwrap();
        assert!(session.output_available());
        assert!(!session.monitor_enabled());
        assert_eq!(
            session.host.snapshot().looper.unwrap().revision,
            arrangement.revision
        );
        finish(session);
    }
    /// The new stream dies after preparing, before it takes the renderer:
    /// the old output (which only handed the renderer back, and stayed open)
    /// takes it again. Closing it first would leave no sound at all.
    #[test]
    fn a_late_switch_failure_keeps_the_old_output_playing() {
        let (mut session, observed, _, _) = fixture();
        session.host.player_on(60, 0.7).unwrap();
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("dies".into()), reply).unwrap();
        let error = receipt
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("unchanged"), "{error}");
        session.pump().unwrap();
        assert!(session.output_available(), "the old output still plays");
        assert!(session.output_status().selected.is_none());
        assert_eq!(session.host.snapshot().held, 1);
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.02);
        assert_eq!(
            observed.lock().unwrap().notices[0].active.load(Ordering::Acquire),
            true,
            "the first stream has the renderer again"
        );
        // And a later switch to a working output still succeeds.
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("speakers".into()), reply).unwrap();
        assert!(receipt.recv_timeout(Duration::from_secs(2)).unwrap().is_ok());
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.02);
        finish(session);
    }
    /// An output overload (CoreAudio's processor overload, cpal's `Xrun`)
    /// is a click, not a lost device: it is counted and the stream, the
    /// take and the sound go on. Closing the stream as "Audio output
    /// disconnected" would stop the loop and the take.
    #[test]
    fn an_output_overload_is_counted_and_the_stream_keeps_playing() {
        let (mut session, observed, _, _) = fixture();
        session
            .host
            .loop_command(note_core::looper::Command::Record)
            .unwrap();
        session.host.player_on(60, 0.7).unwrap();
        until(&mut session, |s| s.host.now() > 0.02);
        let notices = observed.lock().unwrap().notices[0].clone();
        for _ in 0..3 {
            super::super::record_stream_notice(cpal::ErrorKind::Xrun, &notices);
        }
        until(&mut session, |s| s.output_status().overloads == 3);
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.02);
        let status = session.output_status();
        assert!(status.available, "an overload keeps the output");
        assert!(status.error.is_none() && status.error_kind.is_none());
        assert!(session.output_available());
        assert_eq!(session.audio_pressure().overruns, 3);
        let looper = session.host.snapshot().looper.unwrap();
        assert_ne!(looper.state.state, note_core::looper::Mode::Paused, "the take goes on");
        assert_eq!(session.host.snapshot().held, 1);
        // A real loss still closes it.
        super::super::record_stream_notice(cpal::ErrorKind::StreamInvalidated, &notices);
        until(&mut session, |s| !s.output_available());
        assert_eq!(session.output_status().error_kind.as_deref(), Some("StreamInvalidated"));
        assert_eq!(session.output_status().overloads, 3, "counts are kept across a loss");
        finish(session);
    }
    /// A route change mutes only when the device being played is gone.
    #[test]
    fn a_route_change_mutes_only_when_the_played_device_is_gone() {
        let (mut session, observed, _, _) = fixture();
        session.hard_muted = false; // The fake device makes no sound.
        let monitor = &session.host.port.shared.monitor_enabled;
        monitor.store(true, Ordering::Release);
        let notices = observed.lock().unwrap().notices[0].clone();
        // Headphones plugged in: the default moves, "default" is still there.
        // Their latency stamps the buffers from then on.
        let latency = |_: &super::super::DeviceSession| notices.latency_ns.load(Ordering::Relaxed);
        observed.lock().unwrap().latency_ns = 160_000_000;
        super::super::record_stream_notice(cpal::ErrorKind::DeviceChanged, &notices);
        until(&mut session, |s| s.output_status().route_changes == 1);
        assert!(session.monitor_enabled(), "a benign route change keeps sound");
        until(&mut session, |s| latency(s) == 160_000_000);
        // A default that changes its rate says nothing: read again anyway.
        observed.lock().unwrap().latency_ns = 180_000_000;
        until(&mut session, |s| latency(s) == 180_000_000);
        assert!(session.output_available());
        // Headphones unplugged: the device that was playing is gone.
        observed.lock().unwrap().gone.push("default".into());
        super::super::record_stream_notice(cpal::ErrorKind::DeviceChanged, &notices);
        until(&mut session, |s| s.output_status().route_changes == 2);
        assert!(!session.monitor_enabled(), "a lost device mutes");
        assert!(session.output_available(), "the stream itself keeps going");
        // It says so, and stays off while another device is the default.
        let lost = Some("default disconnected. Sound is off.".to_string());
        assert_eq!(session.output_status().notice, lost);
        assert_eq!(session.output_status().error, lost);
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.7);
        assert!(!session.monitor_enabled());
        // The same headphones are the default again: the sound as it was.
        observed.lock().unwrap().gone.clear();
        until(&mut session, |s| s.monitor_enabled());
        let status = session.output_status();
        assert_eq!(status.notice.unwrap(), "default reconnected. Sound is on.");
        assert!(status.error.is_none());
        // Lost again, and the sound turned on by hand on the new device: it
        // is the person's from then on, and nothing is left to say.
        observed.lock().unwrap().gone.push("default".into());
        super::super::record_stream_notice(cpal::ErrorKind::DeviceChanged, &notices);
        until(&mut session, |s| !s.monitor_enabled());
        assert_eq!(session.output_status().notice, lost);
        session.set_monitor(true);
        until(&mut session, |s| s.output_status().error.is_none());
        assert!(session.output_status().notice.is_none() && session.monitor_enabled());
        finish(session);
    }
    /// An output chosen by name comes back by itself when its device does,
    /// or when its rate has settled: the sound as it was, and only there.
    #[test]
    fn a_named_output_comes_back_by_itself_with_the_sound_as_it_was() {
        let (mut session, observed, _, _) = fixture();
        session.hard_muted = false; // The fake devices make no sound.
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("studio".into()), reply).unwrap();
        receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        session.pump().unwrap();
        session.set_monitor(true);
        let lose = |kind| {
            let notices = observed.lock().unwrap().notices.last().unwrap().clone();
            super::super::record_stream_notice(kind, &notices);
        };
        let streams = || observed.lock().unwrap().notices.len();
        // Unplugged: said, silent, still the chosen output, and not opened.
        observed.lock().unwrap().gone.push("studio".into());
        let opened = streams();
        lose(cpal::ErrorKind::DeviceNotAvailable);
        until(&mut session, |s| !s.output_available());
        let status = session.output_status();
        assert_eq!(status.notice.unwrap(), "studio disconnected. Sound is off.");
        assert_eq!(status.selected.as_deref(), Some("studio"));
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.7);
        assert!(!session.monitor_enabled() && !session.output_available());
        assert_eq!(streams(), opened);
        // Plugged in again.
        observed.lock().unwrap().gone.clear();
        until(&mut session, |s| s.output_available());
        assert!(session.monitor_enabled());
        let status = session.output_status();
        assert_eq!(status.notice.unwrap(), "studio reconnected. Sound is on.");
        assert!(status.error.is_none());
        assert_eq!(streams(), opened + 1);
        // Another app changes its rate for a moment: only the return is said.
        observed.lock().unwrap().rate = 44100;
        lose(cpal::ErrorKind::StreamInvalidated);
        until(&mut session, |s| !s.output_available());
        assert_eq!(
            session.output_status().notice.unwrap(),
            "studio reconnected. Sound is on."
        );
        observed.lock().unwrap().rate = 0;
        until(&mut session, |s| s.output_available());
        assert_eq!(
            session.output_status().notice.unwrap(),
            "studio changed its sample rate and reconnected. Sound is on."
        );
        // The sound turned off while it is away stays off.
        observed.lock().unwrap().gone.push("studio".into());
        lose(cpal::ErrorKind::DeviceNotAvailable);
        until(&mut session, |s| !s.output_available());
        session.set_monitor(false);
        observed.lock().unwrap().gone.clear();
        until(&mut session, |s| s.output_available());
        assert!(!session.monitor_enabled());
        assert_eq!(
            session.output_status().notice.unwrap(),
            "studio reconnected. Sound is off."
        );
        // It keeps another rate: NOTE sets it back once, then leaves it.
        session.set_monitor(true);
        observed.lock().unwrap().rate = 44100;
        lose(cpal::ErrorKind::StreamInvalidated);
        until(&mut session, |s| !s.output_available());
        until(&mut session, |s| s.output_available());
        lose(cpal::ErrorKind::StreamInvalidated);
        until(&mut session, |s| !s.output_available());
        let opened = streams();
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 3.0);
        assert_eq!(streams(), opened);
        assert_eq!(
            session.output_status().notice.unwrap(),
            "studio keeps changing its sample rate. Sound is off."
        );
        // Another output chosen meanwhile ends the wait: its sound is off.
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("speakers".into()), reply).unwrap();
        receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        observed.lock().unwrap().rate = 0;
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.7);
        assert!(!session.monitor_enabled());
        assert_eq!(session.output_status().selected.as_deref(), Some("speakers"));
        assert!(session.output_status().notice.is_none());
        finish(session);
    }
    /// Buffer: the same device reopens with the new step, as a device
    /// change does; a device that refuses fixed sizes reports the size its
    /// callbacks are handed; a refused step keeps the old one.
    #[test]
    fn a_buffer_step_reopens_the_output_and_reports_the_size_in_use() {
        let (mut session, observed, _, _) = fixture();
        session.host.player_on(60, 0.7).unwrap();
        assert_eq!(session.buffer(), super::super::DEFAULT_BUFFER);
        until(&mut session, |s| s.output_info().buffer_frames == Some(256));
        for (step, frames) in [(128, 128), (1024, 1024), (512, 512)] {
            let streams = observed.lock().unwrap().notices.len();
            let (reply, receipt) = mpsc::sync_channel(1);
            session.set_buffer(step, reply).unwrap();
            let applied = receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
            assert_eq!(applied.buffer, step);
            assert_eq!(applied.info.buffer_requested, Some(frames));
            assert_eq!(observed.lock().unwrap().notices.len(), streams + 1, "a new stream");
            until(&mut session, |s| s.output_info().buffer_frames == Some(frames));
            assert_eq!(session.output_status().buffer, step);
            assert!(session.output_status().selected.is_none(), "still the same device");
            let frame = session.host.now();
            until(&mut session, |s| s.host.now() > frame + 0.03);
            assert_eq!(session.host.snapshot().held, 1, "the held note carries on");
        }
        // Not a step: refused, nothing reopens.
        let (reply, _) = mpsc::sync_channel(1);
        assert!(session.set_buffer(300, reply).is_err());
        assert_eq!(session.buffer(), 512);
        // A device that refuses fixed sizes: the size in use is its own.
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("stubborn".into()), reply).unwrap();
        let applied = receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        assert_eq!(applied.info.buffer_requested, None, "the asked size was refused");
        until(&mut session, |s| s.output_info().buffer_frames == Some(512));
        let (reply, receipt) = mpsc::sync_channel(1);
        session.set_buffer(128, reply).unwrap();
        receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        until(&mut session, |s| s.output_status().buffer == 128 && !s.output_status().changing);
        let frame = session.host.now();
        until(&mut session, |s| s.host.now() > frame + 0.03);
        assert_eq!(session.output_info().buffer_frames, Some(512), "the real size, not 128");
        // A reopen that fails keeps the old stream and the old step.
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("speakers".into()), reply).unwrap();
        receipt.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
        observed.lock().unwrap().refuse_next = true;
        let (reply, receipt) = mpsc::sync_channel(1);
        session.set_buffer(1024, reply).unwrap();
        assert!(receipt.recv_timeout(Duration::from_secs(2)).unwrap().is_err());
        until(&mut session, |s| !s.output_status().changing);
        assert_eq!(session.buffer(), 128, "the step the live stream has");
        assert!(session.output_available());
        finish(session);
    }
    #[test]
    fn closing_during_preparation_cannot_adopt_the_new_device_or_lose_the_renderer() {
        let (mut session, _, preparing, resume) = fixture();
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("slow".into()), reply).unwrap();
        preparing.recv_timeout(Duration::from_secs(1)).unwrap();
        session.output.closing.store(true, Ordering::Release);
        resume.send(()).unwrap();
        session.output.close().unwrap();
        assert!(receipt
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .is_err());
        assert!(session.output_status().selected.is_none());
        assert!(!session.host.port.shared.alive.load(Ordering::Acquire));
    }
    #[test]
    fn keep_open_cannot_revive_an_output_change_cancelled_by_close() {
        let (mut session, _, preparing, resume) = fixture();
        let (reply, receipt) = mpsc::sync_channel(1);
        session.select_output(Some("slow".into()), reply).unwrap();
        preparing.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(session.output_status().changing);
        let (second, _) = mpsc::sync_channel(1);
        assert!(session
            .select_output(Some("missing".into()), second)
            .is_err());
        session.output.output_control.keep_open_cycle();
        resume.send(()).unwrap();
        assert!(receipt
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap_err()
            .contains("canceled"));
        until(&mut session, |s| !s.output_status().changing);
        assert!(session.output_status().available);
        assert!(session.output_status().selected.is_none());
        let before = session.host.now();
        until(&mut session, |s| s.host.now() > before + 0.02);
        finish(session);
    }
}
