//! Device-thread boundary. All queues and voice storage are allocated before play.
//! The callback has no locks, allocation, I/O, formatting, or domain callbacks.
mod click;
mod mixer;
pub use mixer::MixerControl;
mod sample_resources;
pub use click::{ClickAck, ClickPort, CLICK_VOICES};
use note_dsp::{
    instrument::Instrument, live_timing::VoiceToken, voice_control::Ending, Command, GlassParams,
    InstrumentEngine, RenderCommand, VoiceId,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};

pub const VOICES: usize = 64;
pub const BLOCK: usize = 256;
/// Includes the prepared room/filter history after the final source retires.
pub const DRAIN_SECONDS: f64 = 6.0;
pub const TRACKS: u32 = 2;
pub const ORGAN_DESTINATIONS: usize = TRACKS as usize + 1;
const COMMANDS: usize = 4096;
const CAPTURE_BLOCKS: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub enum Control {
    Start {
        params: GlassParams,
        destination: usize,
    },
    StartInstrument {
        destination: usize,
        instrument: Instrument,
        params: GlassParams,
    },
    StartPendingPiano {
        destination: usize,
        instrument: Instrument,
        params: GlassParams,
    },
    AttachPiano {
        bindings: note_dsp::piano::Bindings,
        semitones: f64,
    },
    StartOrgan {
        params: GlassParams,
        options: note_dsp::organ::Options,
        destination: usize,
    },
    Envelope(Ending),
    Render(RenderCommand),
}
#[derive(Clone, Copy, Debug)]
pub struct Message {
    pub token: VoiceToken,
    pub control: Control,
}
#[derive(Clone, Copy, Debug)]
pub struct OrganControl {
    pub speed: Option<note_dsp::organ_cabinet::Speed>,
    pub chorus: Option<note_dsp::organ_cabinet::Chorus>,
    pub requested_at: f64,
}
#[derive(Debug)]
enum Packet {
    Voice(Message),
    Organ(OrganControl),
    Mixer(MixerControl),
    PianoSample(note_dsp::piano::PreparedSample),
    PianoEvict(note_dsp::piano::SampleToken),
    PianoRetire(note_dsp::piano::SampleToken),
}
/// Both command kinds share one ordered bounded queue. Configuration has no
/// fabricated voice token and cannot retire a source lease.
pub struct CommandPort {
    queue: Producer<Packet>,
    samples: sample_resources::Credits,
}
impl CommandPort {
    pub fn mixer(&mut self, control: MixerControl) -> Result<(), MixerControl> {
        self.queue.push(Packet::Mixer(control)).map_err(|_| control)
    }
    pub fn push(&mut self, message: Message) -> Result<(), Message> {
        self.queue.push(Packet::Voice(message)).map_err(|_| message)
    }
    pub fn organ(&mut self, control: OrganControl) -> Result<(), OrganControl> {
        self.queue.push(Packet::Organ(control)).map_err(|_| control)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Ok,
    Stale,
    Rejected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleOperation {
    Install,
    Evict,
    Retire,
}
#[derive(Clone, Copy, Debug)]
pub enum Ack {
    Mixer {
        control: MixerControl,
        frame: u64,
        status: Applied,
    },
    PianoSample {
        token: note_dsp::piano::SampleToken,
        operation: SampleOperation,
        frame: u64,
        status: Applied,
    },
    Organ {
        control: OrganControl,
        frame: u64,
        status: Applied,
    },
    SourceEnded {
        token: VoiceToken,
        frame: u64,
    },
    Command {
        message: Message,
        frame: u64,
        status: Applied,
    },
    Retired(VoiceToken),
}
#[derive(Clone, Copy)]
pub struct Pcm {
    pub frame: u64,
    pub len: usize,
    pub left: [f32; BLOCK],
    pub right: [f32; BLOCK],
    pub meters: Option<MeterFrame>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterFrame {
    pub frame: u64,
    pub strips: [note_dsp::meter::Reading; TRACKS as usize + 1],
}
pub struct Shared {
    pub monitor_enabled: AtomicBool,
    pub frame: AtomicU64,
    pub callbacks: AtomicU64,
    pub active: AtomicU32,
    pub mixer_tail_frames: AtomicU64,
    pub meters_requested: AtomicBool,
    pub click_active: AtomicU32,
    pub device_nonzero: AtomicU64,
    pub late_starts: AtomicU64,
    pub fault: AtomicU32,
    pub alive: AtomicBool,
    rhodes_values: [AtomicU64; VOICES],
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            monitor_enabled: AtomicBool::new(false),
            frame: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            active: AtomicU32::new(0),
            mixer_tail_frames: AtomicU64::new(0),
            meters_requested: AtomicBool::new(false),
            click_active: AtomicU32::new(0),
            device_nonzero: AtomicU64::new(0),
            late_starts: AtomicU64::new(0),
            fault: AtomicU32::new(0),
            alive: AtomicBool::new(false),
            rhodes_values: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}
impl Shared {
    /// A generation-stamped value published by the actual sample renderer.
    pub fn rhodes_output_value(&self, token: VoiceToken) -> Option<f32> {
        let index = token.slot.checked_sub(1)? as usize;
        let value = self.rhodes_values.get(index)?.load(Ordering::Acquire);
        (value >> 32 == u64::from(token.generation) && token.generation != 0)
            .then(|| f32::from_bits(value as u32))
    }
    pub fn fail(&self, code: u32) {
        let _ = self
            .fault
            .compare_exchange(0, code, Ordering::SeqCst, Ordering::SeqCst);
    }
}
pub struct Port {
    pub click: ClickPort,
    pub commands: CommandPort,
    pub acknowledgments: Consumer<Ack>,
    pub capture: Consumer<Pcm>,
    pub shared: Arc<Shared>,
    sample_returns: Consumer<note_dsp::piano::PreparedSample>,
}
#[derive(Clone, Copy)]
enum Gate {
    Fixed(bool),
    Device(bool),
}
pub struct Renderer {
    click: click::ClickRenderer,
    mixer: note_dsp::mixer::Mixer,
    meter_interval: u64,
    meter_due: u64,
    meters_requested: bool,
    engine: InstrumentEngine<VOICES>,
    slots: [Option<VoiceToken>; VOICES],
    source_ended: [bool; VOICES],
    commands: Consumer<Packet>,
    acknowledgments: Producer<Ack>,
    capture: Producer<Pcm>,
    shared: Arc<Shared>,
    sample_returns: Producer<note_dsp::piano::PreparedSample>,
    pending_sample_return: Option<note_dsp::piano::PreparedSample>,
}
impl Renderer {
    pub fn new(rate: u32) -> Result<(Self, Port), String> {
        let (click, click_port) = click::ClickRenderer::new(rate)?;
        let (commands, incoming) = RingBuffer::new(COMMANDS);
        let (acknowledgments, outgoing) = RingBuffer::new(COMMANDS * 2);
        let (capture, pcm) = RingBuffer::new(CAPTURE_BLOCKS);
        let (sample_returns, returned_samples) = RingBuffer::new(note_dsp::piano::RESOURCE_SLOTS);
        let shared = Arc::new(Shared::default());
        shared.alive.store(true, Ordering::Release);
        let mut engine = InstrumentEngine::new(rate as f64).map_err(|e| e.to_string())?;
        engine.prepare_ice().map_err(|e| e.to_string())?;
        engine
            .prepare_piano_resources()
            .map_err(|e| e.to_string())?;
        engine
            .prepare_organ_destinations(ORGAN_DESTINATIONS)
            .map_err(|e| e.to_string())?;
        engine
            .prepare_routing(ORGAN_DESTINATIONS)
            .map_err(|e| e.to_string())?;
        let mixer = mixer::prepare(rate)?;
        // Platform entropy and all noise/delay/table preparation stay before
        // the device callback starts. The shared Rust graph shapes the noise.
        let mut entropy = vec![0u8; (rate as f64 * 0.06).floor() as usize * 8];
        super::fill_entropy(&mut entropy)
            .map_err(|e| format!("Rhodes entropy preparation failed: {e}"))?;
        let uniforms = entropy
            .as_chunks::<8>()
            .0
            .iter()
            .map(|bytes| (u64::from_le_bytes(*bytes) >> 11) as f64 * (1.0 / 9007199254740992.0))
            .collect::<Vec<_>>();
        engine
            .prepare_rhodes(&uniforms)
            .map_err(|e| e.to_string())?;
        Ok((
            Self {
                click,
                engine,
                mixer,
                meter_interval: (u64::from(rate) / u64::from(note_core::mixer_controls::METER_HZ))
                    .max(1),
                meter_due: 0,
                meters_requested: false,
                slots: [None; VOICES],
                source_ended: [false; VOICES],
                commands: incoming,
                acknowledgments,
                capture,
                shared: shared.clone(),
                sample_returns,
                pending_sample_return: None,
            },
            Port {
                click: click_port,
                commands: CommandPort {
                    queue: commands,
                    samples: sample_resources::Credits::default(),
                },
                acknowledgments: outgoing,
                capture: pcm,
                shared,
                sample_returns: returned_samples,
            },
        ))
    }
    fn acknowledge(&mut self, ack: Ack) {
        if self.acknowledgments.push(ack).is_err() {
            self.shared.fail(3);
        }
    }
    fn commands(&mut self) {
        if !self.flush_sample_return() {
            return;
        }
        // Bound work even if the producer continues publishing during this callback.
        for _ in 0..COMMANDS {
            let Ok(packet) = self.commands.pop() else {
                break;
            };
            let message = match packet {
                Packet::Voice(message) => message,
                Packet::Mixer(control) => {
                    let result = self.mixer_control(control);
                    self.acknowledge(Ack::Mixer {
                        control,
                        frame: self.engine.frame(),
                        status: if result.is_ok() {
                            Applied::Ok
                        } else {
                            Applied::Rejected
                        },
                    });
                    if result.is_err() {
                        self.shared.fail(2);
                    }
                    continue;
                }
                Packet::PianoSample(sample) => {
                    if !self.install_sample(sample) {
                        return;
                    }
                    continue;
                }
                Packet::PianoEvict(token) => {
                    self.sample_control(token, SampleOperation::Evict);
                    continue;
                }
                Packet::PianoRetire(token) => {
                    self.sample_control(token, SampleOperation::Retire);
                    continue;
                }
                Packet::Organ(control) => {
                    let valid = control.requested_at.is_finite()
                        && control.requested_at >= 0.0
                        && control.requested_at <= self.engine.current_time()
                        && (control.speed.is_some() || control.chorus.is_some());
                    let result = if valid {
                        control
                            .speed
                            .map_or(Ok(()), |speed| {
                                self.engine.command(Command::OrganSpeed { speed })
                            })
                            .and_then(|()| {
                                control.chorus.map_or(Ok(()), |chorus| {
                                    self.engine.command(Command::OrganChorus { chorus })
                                })
                            })
                    } else {
                        Err(note_dsp::Error::InvalidParameter)
                    };
                    let status = if result.is_ok() {
                        Applied::Ok
                    } else {
                        Applied::Rejected
                    };
                    self.acknowledge(Ack::Organ {
                        control,
                        frame: self.engine.frame(),
                        status,
                    });
                    if result.is_err() {
                        self.shared.fail(2);
                    }
                    continue;
                }
            };
            let index = message.token.slot.checked_sub(1).map(|i| i as usize);
            let valid = index.is_some_and(|i| i < VOICES);
            let id = VoiceId(message.token.slot);
            let start = matches!(
                message.control,
                Control::Start { .. }
                    | Control::StartInstrument { .. }
                    | Control::StartOrgan { .. }
                    | Control::StartPendingPiano { .. }
            );
            let matches = valid && self.slots[index.unwrap()] == Some(message.token);
            let result = if !valid || (start && self.slots[index.unwrap()].is_some()) {
                Applied::Rejected
            } else if !start && !matches {
                // A logically live tail can clean after its renderer lease retired.
                // Generation matching prevents it from cleaning a replacement.
                Applied::Stale
            } else {
                let result = match message.control {
                    Control::Start {
                        params,
                        destination,
                    } => {
                        // Requested onset is authoritative for the renderer and logical
                        // envelope. Never conceal a missed device deadline by retiming it.
                        if params.start_time < self.engine.current_time() {
                            self.shared.late_starts.fetch_add(1, Ordering::Relaxed);
                            self.shared.fail(6);
                        }
                        self.start_routed(
                            Command::Start { id, params },
                            destination,
                            Instrument::Glass,
                        )
                    }
                    Control::StartInstrument {
                        instrument,
                        params,
                        destination,
                    } => {
                        if params.start_time < self.engine.current_time() {
                            self.shared.late_starts.fetch_add(1, Ordering::Relaxed);
                            self.shared.fail(6);
                        }
                        self.start_routed(
                            Command::StartInstrument {
                                id,
                                instrument,
                                params,
                            },
                            destination,
                            instrument,
                        )
                    }
                    Control::StartPendingPiano {
                        instrument,
                        params,
                        destination,
                    } => {
                        if params.start_time < self.engine.current_time() {
                            self.shared.late_starts.fetch_add(1, Ordering::Relaxed);
                            self.shared.fail(6);
                        }
                        self.start_routed(
                            Command::StartPendingPiano {
                                id,
                                instrument,
                                params,
                            },
                            destination,
                            instrument,
                        )
                    }
                    Control::AttachPiano {
                        bindings,
                        semitones,
                    } => self
                        .engine
                        .command(Command::PitchBend { id, semitones })
                        .and_then(|()| self.engine.attach_piano_sources(id, bindings).map(|_| ())),
                    Control::StartOrgan {
                        params,
                        options,
                        destination,
                    } => {
                        if params.start_time < self.engine.current_time() {
                            self.shared.late_starts.fetch_add(1, Ordering::Relaxed);
                            self.shared.fail(6);
                        }
                        self.start_routed(
                            Command::StartOrgan {
                                id,
                                params,
                                options,
                                destination: Some(destination),
                            },
                            destination,
                            Instrument::Organ,
                        )
                    }
                    Control::Envelope(ending) => self.engine.render_command(
                        id,
                        RenderCommand::Envelope {
                            at: ending.at,
                            held: ending.held,
                            duration: ending.duration,
                        },
                    ),
                    Control::Render(effect) => self.engine.render_command(id, effect),
                };
                if result.is_ok() {
                    if start {
                        self.slots[index.unwrap()] = Some(message.token);
                        self.source_ended[index.unwrap()] = false;
                    }
                    Applied::Ok
                } else {
                    Applied::Rejected
                }
            };
            self.acknowledge(Ack::Command {
                message,
                frame: self.engine.frame(),
                status: result,
            });
            if result == Applied::Rejected {
                if start {
                    self.acknowledge(Ack::Retired(message.token));
                }
                self.shared.fail(2);
            }
        }
    }
    fn retired(&mut self) {
        self.return_retired_samples();
        for index in 0..VOICES {
            if let Some(token) = self.slots[index] {
                if let Some(value) = self.engine.rhodes_output_value(VoiceId(token.slot)) {
                    let packed = u64::from(token.generation) << 32 | u64::from(value.to_bits());
                    self.shared.rhodes_values[index].store(packed, Ordering::Release);
                }
                let state = self.engine.state(VoiceId(token.slot));
                if state.is_some_and(|s| s.source_ended) && !self.source_ended[index] {
                    self.source_ended[index] = true;
                    self.acknowledge(Ack::SourceEnded {
                        token,
                        frame: self.engine.frame(),
                    });
                }
                if state.is_none_or(|state| state.ended) {
                    self.slots[index] = None;
                    self.acknowledge(Ack::Retired(token));
                }
            }
        }
        self.shared
            .active
            .store(self.engine.active_voices() as u32, Ordering::Release);
    }
    /// Device callback reads the user monitor gate once. Capture is pre-monitor music.
    pub fn output_to_device<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
    ) {
        let audible = self.shared.monitor_enabled.load(Ordering::Acquire);
        self.output_inner(output, channels, Gate::Device(audible));
    }
    pub fn output<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        audible: bool,
    ) {
        self.output_inner(output, channels, Gate::Fixed(audible));
    }
    fn output_inner<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        output: &mut [T],
        channels: usize,
        gate: Gate,
    ) {
        output.fill(T::EQUILIBRIUM);
        self.shared.callbacks.fetch_add(1, Ordering::Relaxed);
        if channels == 0 || !output.len().is_multiple_of(channels) {
            self.shared.fail(5);
            return;
        }
        for device in output.chunks_mut(channels * BLOCK) {
            if self.shared.fault.load(Ordering::Acquire) != 0 {
                return;
            }
            self.commands();
            if self.shared.fault.load(Ordering::Acquire) != 0 {
                return;
            }
            let meters_requested = self.shared.meters_requested.load(Ordering::Acquire);
            if meters_requested && !self.meters_requested {
                for strip in 0..=TRACKS as usize {
                    if self.mixer.enable_meter(strip).is_err() {
                        self.shared.fail(2);
                        return;
                    }
                }
                self.meter_due = self.engine.frame();
            }
            self.meters_requested = meters_requested;
            let mut pcm = Pcm {
                frame: self.engine.frame(),
                len: device.len() / channels,
                left: [0.0; BLOCK],
                right: [0.0; BLOCK],
                meters: None,
            };
            let mut click_left = [0.0; BLOCK];
            let mut click_right = [0.0; BLOCK];
            self.click.process(
                &self.shared,
                pcm.frame,
                &mut click_left[..pcm.len],
                &mut click_right[..pcm.len],
            );
            if self.shared.fault.load(Ordering::Acquire) != 0 {
                return;
            }
            let audible = match gate {
                Gate::Fixed(on) | Gate::Device(on) => on,
            };
            if self.mixer.monitor().muted == audible {
                self.mixer.set_muted(!audible);
            }
            for (frame, samples) in device.chunks_exact_mut(channels).enumerate() {
                let mut routed = Ok(());
                let result = self
                    .engine
                    .render_routed(|destination, instrument, sample| {
                        if routed.is_ok() {
                            routed = self.mixer.add(destination, instrument, sample);
                        }
                    });
                if result.is_err() || routed.is_err() {
                    self.shared.fail(2);
                    return;
                }
                let Ok(taps) = self
                    .mixer
                    .process([0.0; 2], [click_left[frame], click_right[frame]])
                else {
                    self.shared.fail(2);
                    return;
                };
                pcm.left[frame] = taps.pre_master[0];
                pcm.right[frame] = taps.pre_master[1];
                if !matches!(gate, Gate::Fixed(false)) {
                    let [left, right] = taps.monitor.map(|v| v.clamp(-1.0, 1.0));
                    samples[0] = T::from_sample(if channels == 1 {
                        (left + right) * 0.5
                    } else {
                        left
                    });
                    if channels > 1 {
                        samples[1] = T::from_sample(right);
                    }
                }
            }
            if meters_requested && self.engine.frame() >= self.meter_due {
                pcm.meters = Some(MeterFrame {
                    frame: self.engine.frame(),
                    strips: std::array::from_fn(|strip| self.mixer.meter(strip).unwrap()),
                });
                let elapsed = (self.engine.frame() - self.meter_due) / self.meter_interval + 1;
                self.meter_due = self
                    .meter_due
                    .saturating_add(elapsed.saturating_mul(self.meter_interval));
            }
            self.shared
                .mixer_tail_frames
                .store(self.mixer.pending_tail_frames(), Ordering::Release);
            if self.capture.push(pcm).is_err() {
                self.shared.fail(4);
                return;
            }
            let nonzero = device
                .iter()
                .filter(|sample| **sample != T::EQUILIBRIUM)
                .count();
            self.shared
                .device_nonzero
                .fetch_add(nonzero as u64, Ordering::Relaxed);
            self.retired();
            self.shared
                .frame
                .store(self.engine.frame(), Ordering::Release);
        }
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        self.shared.active.store(0, Ordering::Release);
        self.shared.meters_requested.store(false, Ordering::Release);
        self.shared.mixer_tail_frames.store(0, Ordering::Release);
        self.shared.click_active.store(0, Ordering::Release);
        self.shared.alive.store(false, Ordering::Release);
    }
}
