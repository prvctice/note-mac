//! Shared real-time rendering host. Platform services stay outside this crate.
//! The callback has no locks, allocation, I/O, formatting, or domain callbacks.
mod click;
mod custom;
pub use custom::{PlanStatus, TrackSound};
mod output;
pub use output::Output;
mod input;
pub use input::InputBuses;
mod mixer;
mod rack;
pub use mixer::{
    input_profile, monitor_latency_frames, spectrum_band, spectrum_request, strip_control,
    strip_parameters, strip_values, MixerControl,
};
mod sample_resources;
#[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
mod track_workers;
#[cfg(all(feature = "native-headroom", target_os = "macos"))]
pub use track_workers::{AudioWorkgroup, TrackWorkgroupControl};
pub mod voice_wire;
pub use click::{ClickAck, ClickPort, CLICK_VOICES};
use note_dsp::{
    instrument::Instrument, live_timing::VoiceToken, voice_control::Ending, Command, GlassParams,
    InstrumentEngine, RenderCommand, VoiceId,
};
use note_instrument::builtins::{self, Builtins, Start};
use std::sync::OnceLock;

static BUILTINS: OnceLock<Result<Builtins, String>> = OnceLock::new();
/// The nine built-in instruments compiled from their bundled definitions,
/// once per process (on the first call, an ordinary thread: preparing a
/// renderer or a voice controller). The renderer starts every voice from
/// these; the control side reads their envelopes and sample plans.
pub fn instruments() -> Result<&'static Builtins, String> {
    BUILTINS
        .get_or_init(|| Builtins::compile().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};

// 32 held notes, 32 release tails and one 32-note retiring chord. A short
// stop fade still owns its slot until the callback acknowledges retirement.
#[cfg(feature = "native-headroom")]
pub const VOICES: usize = 96;
// Preserve the established browser packet capacity until its host is adopted.
#[cfg(not(feature = "native-headroom"))]
pub const VOICES: usize = 64;
pub const BLOCK: usize = 256;
/// Includes the prepared room/filter history after the final source retires.
pub const DRAIN_SECONDS: f64 = 6.0;
pub const TRACKS: u32 = note_core::config::TRACK_COUNT as u32;
// Each track's sound slot is its input bus: one bus per track.
const _: () = assert!(note_dsp::instrument::INPUT_BUSES == TRACKS as usize);
/// How long a sounding voice glides between its instrument's bus and its
/// track's sound slot when the track gains or loses its sound.
pub const ROUTE_GLIDE_SECONDS: f64 = 0.02;
pub const ORGAN_DESTINATIONS: usize = TRACKS as usize + 1;
const COMMANDS: usize = 4096;
const CAPTURE_BLOCKS: usize = 1024;

/// `StartCustom` is the large variant: it carries the note's own
/// `ControlValues` (eight macros and sixteen hidden values, 192 bytes), so
/// a knob or variation reaches the next note without republishing a plan.
/// It stays inline on purpose. Boxing it would allocate per note on the
/// control thread and free on the audio thread, and would end `Copy`,
/// which the full-queue return paths and `note-audio-control`'s stored
/// constructions rely on. A side queue for the values would add a
/// paired-queue invariant to every voice packet only to shrink a command
/// ring that is preallocated once (`COMMANDS` packets, about 1.2 MB).
#[allow(clippy::large_enum_variant)]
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
    /// A note of a custom definition (desktop): plan slot `slot`, whose
    /// current plan must be `generation` (`CommandPort::install_plan`),
    /// playing with the note's own `controls` (macros and variation
    /// values), so a knob or variation change applies from the next note
    /// without republishing the plan. `pending` admits a sampled voice
    /// before its recordings attach. Never crosses the browser voice wire.
    StartCustom {
        slot: usize,
        generation: u64,
        params: GlassParams,
        controls: note_instrument::ControlValues,
        /// A drum hit's offsets to its pad (`PadAdjust::NONE` otherwise).
        adjust: note_instrument::PadAdjust,
        pending: bool,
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
    InitializedVoice(Message, f64),
    Organ(OrganControl),
    /// The sustain pedal (the resonator pianos' open strings).
    Sustain(bool),
    Mixer(MixerControl),
    PianoSample(note_dsp::piano::PreparedSample),
    PianoEvict(note_dsp::piano::SampleToken),
    PianoRetire(note_dsp::piano::SampleToken),
    Plan(Box<note_instrument::Plan>),
    RemovePlan(usize),
    /// The song environment and its layout.
    Environment(u64, Option<Box<note_dsp::chain::Chain>>),
    /// A track's player controls moved: the held notes of plan slot
    /// `slot` on destination `destination` follow them (the fields their
    /// definition marks live).
    Live {
        slot: usize,
        destination: usize,
        controls: note_instrument::ControlValues,
    },
    /// Legato: the held custom voice `token` takes over key `midi` at
    /// `controls` (a mono instrument's next note on its track).
    Legato {
        token: VoiceToken,
        midi: f64,
        controls: note_instrument::ControlValues,
    },
    /// A track's sound slot: its input bus's processing and chain, and
    /// whether the track's instrument voices play through it.
    TrackSound(usize, custom::TrackSound),
    Volume(Option<Box<note_dsp::mixer::VolumeProgram>>),
    /// A strip's rack and its layout (`CommandPort::set_rack`).
    Rack(note_dsp::mixer::RackPlace, u64, Option<Box<note_dsp::chain::Chain>>),
    /// A shared channel comes in, with storage for it and those there are
    /// (`CommandPort::add_shared`).
    AddShared(Box<note_dsp::mixer::SharedChannel>, note_dsp::mixer::SharedRoom),
    RemoveShared(u32),
    Shared(Box<note_dsp::mixer::SharedSettings>),
}
/// Both command kinds share one ordered bounded queue. Configuration has no
/// fabricated voice token and cannot retire a source lease.
pub struct CommandPort {
    queue: Producer<Packet>,
    samples: sample_resources::Credits,
}
impl CommandPort {
    /// Publish one immutable set of lanes, returning pressure to the host.
    pub fn volume_program(&mut self, program: Option<Box<note_dsp::mixer::VolumeProgram>>) -> bool {
        self.queue.push(Packet::Volume(program)).is_ok()
    }
    /// Packets the queue can take now. The host is its only producer, so
    /// room seen here is room for the packets it sends next.
    pub fn room(&self) -> usize {
        self.queue.slots()
    }
    // A full queue hands the (Copy) control back: `Strips` carries every
    // track's and the master's parameters (TRACK_COUNT + 1 strips), and
    // boxing it would allocate per mixer change.
    #[allow(clippy::result_large_err)]
    pub fn mixer(&mut self, control: MixerControl) -> Result<(), MixerControl> {
        self.queue.push(Packet::Mixer(control)).map_err(|_| control)
    }
    // A full queue hands the (Copy) message back; it carries a custom
    // note's control values, so it is large, and boxing would allocate.
    #[allow(clippy::result_large_err)]
    pub fn push(&mut self, message: Message) -> Result<(), Message> {
        self.queue.push(Packet::Voice(message)).map_err(|_| message)
    }
    /// One atomic construction packet preserves the caller's original source
    /// parameter clock despite asynchronous delivery to an AudioWorklet.
    #[allow(clippy::result_large_err)]
    pub fn push_initialized(&mut self, message: Message, at: f64) -> Result<(), Message> {
        if !at.is_finite()
            || at < 0.0
            || !matches!(
                message.control,
                Control::Start { .. }
                    | Control::StartInstrument { .. }
                    | Control::StartOrgan { .. }
                    | Control::StartPendingPiano { .. }
                    | Control::StartCustom { .. }
            )
        {
            return Err(message);
        }
        self.queue
            .push(Packet::InitializedVoice(message, at))
            .map_err(|_| message)
    }
    pub fn organ(&mut self, control: OrganControl) -> Result<(), OrganControl> {
        self.queue.push(Packet::Organ(control)).map_err(|_| control)
    }
    /// The sustain pedal went down (`true`) or up: the resonator pianos'
    /// open strings ring with it. A full queue hands
    /// it back.
    pub fn sustain(&mut self, down: bool) -> Result<(), bool> {
        self.queue.push(Packet::Sustain(down)).map_err(|_| down)
    }
    /// The held notes of plan slot `slot` on `destination` (a track) follow
    /// new player `controls` (`Packet::Live`). A full queue hands them
    /// back.
    // The controls come back by value: boxing them would allocate.
    #[allow(clippy::result_large_err)]
    pub fn live(
        &mut self,
        slot: usize,
        destination: usize,
        controls: note_instrument::ControlValues,
    ) -> Result<(), note_instrument::ControlValues> {
        self.queue
            .push(Packet::Live {
                slot,
                destination,
                controls,
            })
            .map_err(|_| controls)
    }
    /// Legato (`Packet::Legato`): the held custom voice `token` takes over
    /// key `midi`. A full queue hands the controls back.
    // The controls come back by value: boxing them would allocate.
    #[allow(clippy::result_large_err)]
    pub fn legato(
        &mut self,
        token: VoiceToken,
        midi: f64,
        controls: note_instrument::ControlValues,
    ) -> Result<(), note_instrument::ControlValues> {
        self.queue
            .push(Packet::Legato {
                token,
                midi,
                controls,
            })
            .map_err(|_| controls)
    }
    /// Packets the renderer has not taken yet.
    pub fn pending(&self) -> usize {
        self.queue.buffer().capacity() - self.queue.slots()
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
    /// A custom plan publication or removal (`CommandPort::install_plan`,
    /// `remove_plan`), or a waiting plan binding later.
    Plan {
        slot: usize,
        generation: u64,
        status: PlanStatus,
        frame: u64,
    },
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
    /// The drums' strip (the bus fader, `MixerControl::BusFader`).
    pub drums: note_dsp::meter::Reading,
    /// The Mixer display's live spectrum (`Shared::spectrum_strip`): the strip analysed and its third-octave bands
    /// (dBFS RMS, note_dsp::spectrum) over this frame's interval; none while no strip is asked for.
    pub spectrum: Option<SpectrumFrame>,
    /// Deepest attenuation by the final music limiter in this meter interval, in dB.
    /// Does not include an insert limiter, the click or the monitor guard.
    pub output_reduction_db: f32,
    /// Tracks, drums, master in RackPlace order. Sampled at meter cadence, never on a UI thread.
    pub rack_reductions_db: [[f32; note_instrument::rack::MAX_UNITS]; note_dsp::mixer::RACKS],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumFrame {
    pub strip: u8,
    pub bands: [f32; note_dsp::spectrum::BANDS],
}
/// `Shared::spectrum_strip` when no strip is analysed.
pub const NO_SPECTRUM: u32 = u32::MAX;
pub struct Shared {
    pub monitor_enabled: AtomicBool,
    pub frame: AtomicU64,
    pub callbacks: AtomicU64,
    /// Frames the last device callback asked for, written by the device
    /// owner's callback (0 for an offline render). A callback renders its
    /// chunks back to back and takes commands only at each chunk's start,
    /// while [`Self::frame`] moves after every chunk: a command timed from
    /// `frame` on another thread can wait up to this less one [`BLOCK`]
    /// before it is taken (a host's start lead covers it). An offline
    /// render's host reads `frame` only between pulls, so it never waits.
    pub callback_frames: AtomicU32,
    /// Chunks using track jobs, and the jobs completed on auxiliary threads.
    pub parallel_track_blocks: AtomicU64,
    pub helper_track_jobs: AtomicU64,
    pub parallel_mix_blocks: AtomicU64,
    pub helper_mix_jobs: AtomicU64,
    pub active: AtomicU32,
    pub mixer_tail_frames: AtomicU64,
    pub meters_requested: AtomicBool,
    /// The strip the Mixer display analyses (a track, or the master at `TRACKS`; `NO_SPECTRUM`: none). Read by the
    /// renderer each block while meters are requested; the analyser runs only then.
    pub spectrum_strip: AtomicU32,
    pub click_active: AtomicU32,
    pub device_nonzero: AtomicU64,
    /// Voice starts that reached the renderer after their frame: each was
    /// played from the chunk it arrived in (cumulative; never a fault).
    pub late_starts: AtomicU64,
    /// Frames of captured PCM dropped because the capture ring was full
    /// (its reader stalled): meters and the recent window miss them; the
    /// music does not (cumulative; never a fault).
    pub capture_dropped: AtomicU64,
    /// The renderer's [`Fault`] code (0: healthy). Written only by
    /// [`Shared::fail`]; read with [`Shared::fault`].
    pub fault: AtomicU32,
    pub alive: AtomicBool,
    /// Buses whose sidechain track key the mixer cut because it closed a
    /// cycle with the current routing (a bit per bus,
    /// `note_dsp::mixer::Mixer::key_cycles`); hosts surface it.
    pub key_cut: AtomicU32,
    /// Outgoing chains still ringing out after live sound swaps.
    pub sound_drains: AtomicU32,
    /// Frames from a scheduled music frame to the monitor and capture taps
    /// (`note_dsp::mixer::Mixer::monitor_latency`), published every block.
    /// On the aligned (desktop) renderer the click lane and every bus meet
    /// there; it is [`monitor_latency_frames`] unless a chain's latency
    /// exceeds the instrument look-ahead.
    pub monitor_latency: AtomicU64,
    /// The deepest gain reduction the desktop's output limiter applied
    /// since a host last took it, in dB (an `f32`'s bits; 0 when idle or on
    /// the website's renderer). The renderer raises it every block; a host
    /// reads it with `swap(0)`.
    pub output_reduction: AtomicU32,
    rhodes_values: [AtomicU64; VOICES],
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            monitor_enabled: AtomicBool::new(false),
            frame: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            callback_frames: AtomicU32::new(0),
            parallel_track_blocks: AtomicU64::new(0),
            helper_track_jobs: AtomicU64::new(0),
            parallel_mix_blocks: AtomicU64::new(0),
            helper_mix_jobs: AtomicU64::new(0),
            active: AtomicU32::new(0),
            mixer_tail_frames: AtomicU64::new(0),
            meters_requested: AtomicBool::new(false),
            spectrum_strip: AtomicU32::new(NO_SPECTRUM),
            click_active: AtomicU32::new(0),
            device_nonzero: AtomicU64::new(0),
            late_starts: AtomicU64::new(0),
            capture_dropped: AtomicU64::new(0),
            fault: AtomicU32::new(0),
            alive: AtomicBool::new(false),
            key_cut: AtomicU32::new(0),
            sound_drains: AtomicU32::new(0),
            monitor_latency: AtomicU64::new(0),
            output_reduction: AtomicU32::new(0),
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
    /// The renderer cannot go on: from now on every chunk is silence and
    /// the host ends the session (the first fault is kept).
    pub fn fail(&self, fault: Fault) {
        let _ = self.fault.compare_exchange(
            0,
            fault as u32,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
    /// The renderer's fault, if it has one.
    pub fn fault(&self) -> Option<Fault> {
        Fault::from_code(self.fault.load(Ordering::Acquire))
    }
}
/// Why the renderer stopped for good: the only faults left are those it
/// cannot recover from. Each silences every later chunk, so a host ends
/// the session and says so. What is only late or lost along the way (a
/// late start, a dropped capture block, a device overload) is counted
/// instead ([`Shared::late_starts`], [`Shared::capture_dropped`]).
///
/// The codes are stable: hosts and the web probe report them as numbers.
/// 4 (capture ring full) and 6 (late start) were faults once and are now
/// counted; they are not reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Fault {
    /// A device stream error (a host's test of its own fault path).
    Device = 1,
    /// The renderer refused a packet the host's protocol guarantees valid
    /// (a slot that does not exist, a mixer route that cannot be added): host
    /// and renderer no longer agree on what is sounding, so no later
    /// command can be trusted.
    Rejected = 2,
    /// The acknowledgement or return queue was full: the host can no longer
    /// learn which voices and plans the renderer retired, and freeing them
    /// on the audio thread is not allowed.
    Returns = 3,
    /// The device handed a buffer whose length is not whole frames.
    MalformedOutput = 5,
    /// The click route refused or lost a command it had accepted: its
    /// report is authoritative and the click cannot be resynchronised.
    Click = 7,
    /// A host's input buses do not cover the callback.
    InputBuses = 8,
}
impl Fault {
    pub fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            1 => Self::Device,
            2 => Self::Rejected,
            3 => Self::Returns,
            5 => Self::MalformedOutput,
            7 => Self::Click,
            8 => Self::InputBuses,
            _ => return None,
        })
    }
    /// What a host says when it ends the session.
    pub fn message(self) -> &'static str {
        match self {
            Self::Device => "CPAL reported a device stream error.",
            Self::Rejected => "The renderer rejected a command or sample block.",
            Self::Returns => "The renderer acknowledgment queue filled.",
            Self::MalformedOutput => "The device supplied an invalid interleaved buffer.",
            Self::Click => "The click route refused a command it had accepted.",
            Self::InputBuses => "The audio input buses did not cover the device buffer.",
        }
    }
}
pub struct Port {
    pub click: ClickPort,
    pub commands: CommandPort,
    pub acknowledgments: Consumer<Ack>,
    pub capture: Consumer<Pcm>,
    pub shared: Arc<Shared>,
    sample_returns: Consumer<note_dsp::piano::PreparedSample>,
    plan_returns: Consumer<note_instrument::live::Retired>,
}
#[derive(Clone, Copy)]
enum Gate {
    Fixed(bool),
    Device(bool),
}
/// A custom note's start, kept while it sounds.
#[derive(Clone, Copy, Debug)]
struct CustomNote {
    slot: usize,
    generation: u64,
    params: GlassParams,
    destination: usize,
}
#[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
struct NativeBlocks {
    workers: Option<track_workers::TrackWorkers>,
    cache: note_dsp::track_render::TrackBlockCache<VOICES, BLOCK>,
}

pub struct Renderer {
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    blocks: Box<NativeBlocks>,
    click: click::ClickRenderer,
    /// The graph and the engine (7 and 33 KiB) on the heap, boxed once as
    /// the renderer is prepared: a renderer moves by value through its
    /// preparation and into its host's box or lease, and every move would
    /// otherwise cost their size in stack again.
    mixer: Box<note_dsp::mixer::Mixer>,
    meter_interval: u64,
    meter_due: u64,
    meter_reduction_db: f32,
    meters_requested: bool,
    engine: Box<InstrumentEngine<VOICES>>,
    builtins: &'static Builtins,
    slots: [Option<VoiceToken>; VOICES],
    source_ended: [bool; VOICES],
    /// Per voice slot, the custom note it plays (its plan slot and
    /// generation, its parameters and destination), so a held note can
    /// follow its track's controls (`Packet::Live`).
    custom_notes: [Option<CustomNote>; VOICES],
    commands: Consumer<Packet>,
    acknowledgments: Producer<Ack>,
    capture: Producer<Pcm>,
    shared: Arc<Shared>,
    sample_returns: Producer<note_dsp::piano::PreparedSample>,
    pending_sample_return: Option<note_dsp::piano::PreparedSample>,
    /// Whether the engine's resonator voices may render ahead to each
    /// chunk's end ([`Self::set_render_ahead`]; on by default).
    render_ahead: bool,
    plans: note_instrument::Plans,
    plan_returns: Producer<note_instrument::live::Retired>,
    suspension_epoch: u64,
    suspension: Option<note_dsp::click_route::ObservedSuspension>,
    /// Tracks whose audio input is routed (`MixerControl::Input`).
    inputs: [bool; TRACKS as usize],
    /// Tracks whose new instrument voices play through the track's sound
    /// slot (its input bus) instead of the instrument's shared bus.
    voice_routes: [bool; TRACKS as usize],
    /// Tracks whose sound slot waits for its first voice to start running
    /// (`TrackSound::wake_on_voice`): the slot's bus and the track's strip
    /// there come up as a voice first plays through it.
    cold_slots: [bool; TRACKS as usize],
    /// Per voice slot, the share of the voice that plays through its
    /// track's sound slot (the rest on its instrument's bus). A new note
    /// starts on its track's route; a sounding one glides there over
    /// [`ROUTE_GLIDE_SECONDS`] when the track gains or loses its sound, so
    /// a held note takes the new sound without a jump, a gap or a cut.
    slot_shares: [f32; VOICES],
    /// The same for each track's Organ cabinet (it sums the track's Organ
    /// voices).
    organ_shares: [f32; TRACKS as usize],
    /// The layout of each track's sound slot chain and of the song
    /// environment (`TrackSound::layout`).
    track_layouts: [u64; TRACKS as usize],
    environment_layout: u64,
}
impl Renderer {
    pub fn new(
        rate: u32,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
    ) -> Result<(Self, Port), String> {
        Self::at_frame(rate, 0, entropy)
    }
    /// The desktop renderer: [`Self::new`] with an aligned mixer
    /// (`note_dsp::mixer::Options::aligned`), so the click and every music
    /// path reach the monitor at the same frame, and the desktop's output
    /// stage, make-up gain and true-peak limiter
    /// (`note_dsp::mixer::Options::limiter`). The website keeps
    /// [`Self::new`], the graph its parity gates hold to Web Audio.
    pub fn desktop(
        rate: u32,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
    ) -> Result<(Self, Port), String> {
        Self::desktop_mix(rate, entropy, note_dsp::mixer::Mix::FULL)
    }
    /// [`Self::desktop`] keeping `mix` of the mix
    /// (`note_dsp::mixer::Mix`): one strip alone, with or without the
    /// master stage and the space, for an offline stem render.
    pub fn desktop_mix(
        rate: u32,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
        mix: note_dsp::mixer::Mix,
    ) -> Result<(Self, Port), String> {
        Self::prepare(rate, 0, entropy, mixer::DESKTOP, mix)
    }
    /// [`Self::desktop`] joining an existing host clock at `frame` without
    /// replaying silence (the browser's AudioWorklet, whose context clock
    /// has already run), as [`Self::at_frame`] does for the website's
    /// graph. At frame 0 it is [`Self::desktop`].
    pub fn desktop_at_frame(
        rate: u32,
        frame: u64,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
    ) -> Result<(Self, Port), String> {
        Self::prepare(
            rate,
            frame,
            entropy,
            mixer::DESKTOP,
            note_dsp::mixer::Mix::FULL,
        )
    }
    /// A prepared graph joins an existing host clock without replaying silence.
    /// This constructor is distinct from resuming or seeking a running graph.
    pub fn at_frame(
        rate: u32,
        frame: u64,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
    ) -> Result<(Self, Port), String> {
        Self::prepare(
            rate,
            frame,
            entropy,
            note_dsp::mixer::Options::default(),
            note_dsp::mixer::Mix::FULL,
        )
    }
    fn prepare(
        rate: u32,
        frame: u64,
        entropy: impl FnOnce(usize) -> Result<Vec<f64>, String>,
        options: note_dsp::mixer::Options,
        mix: note_dsp::mixer::Mix,
    ) -> Result<(Self, Port), String> {
        if frame > 9_007_199_254_740_991 {
            return Err("Initial frame exceeds the exact host clock".into());
        }
        let (click, click_port) = click::ClickRenderer::new(rate, frame)?;
        let (commands, incoming) = RingBuffer::new(COMMANDS);
        let (acknowledgments, outgoing) = RingBuffer::new(COMMANDS * 2);
        let (capture, pcm) = RingBuffer::new(CAPTURE_BLOCKS);
        let (sample_returns, returned_samples) = RingBuffer::new(note_dsp::piano::RESOURCE_SLOTS);
        let (plan_returns, returned_plans) = RingBuffer::new(custom::PLAN_RETURNS);
        let shared = Arc::new(Shared::default());
        shared.frame.store(frame, Ordering::Release);
        shared.alive.store(true, Ordering::Release);
        let mut engine = InstrumentEngine::boxed(rate as f64).map_err(|e| e.to_string())?;
        let builtins = instruments()?;
        engine
            .prepare_piano_resources()
            .map_err(|e| e.to_string())?;
        let mixer = Box::new(mixer::prepare(rate, frame, builtins, options, mix)?);
        // A stream without helpers can still batch its dense mixes locally.
        // Allocate both scratch buffers here, never on a callback or handoff.
        #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
        let mixer = {
            let mut mixer = mixer;
            mixer.enable_block_mix();
            mixer
        };
        shared
            .monitor_latency
            .store(mixer.monitor_latency(), Ordering::Release);
        // The platform supplies entropy only during ordinary preparation:
        // the host-noise bursts of the built-ins (Rhodes's hammer).
        let uniforms = entropy(builtins.noise_frames(rate as f64))?;
        builtins
            .prepare(&mut engine, &uniforms, ORGAN_DESTINATIONS)
            .map_err(|e| e.to_string())?;
        engine
            .prepare_routing(ORGAN_DESTINATIONS)
            .map_err(|e| e.to_string())?;
        // The resonator piano (the stock Piano): one voice per slot, built
        // here on the heap, never on the audio thread. Native hosts only.
        #[cfg(feature = "bundled-piano")]
        engine
            .prepare_resonator_voices()
            .map_err(|e| e.to_string())?;
        // The drum kits (the percussion family): one voice per slot, also
        // built here (a real-time play and a bounce alike).
        engine
            .prepare_percussion_voices()
            .map_err(|e| e.to_string())?;
        // The string instruments (partial banks): one per slot, built here.
        engine.prepare_partial_voices().map_err(|e| e.to_string())?;
        // The bowed strings (stick-slip sections): one per slot.
        engine.prepare_bowed_voices().map_err(|e| e.to_string())?;
        engine
            .anchor_initial_frame(frame)
            .map_err(|e| e.to_string())?;
        Ok((
            Self {
                #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
                blocks: Box::new(NativeBlocks {
                    workers: None,
                    cache: note_dsp::track_render::TrackBlockCache::new(),
                }),
                click,
                engine,
                builtins,
                mixer,
                meter_interval: (u64::from(rate) / u64::from(note_core::mixer_controls::METER_HZ))
                    .max(1),
                meter_due: frame,
                meter_reduction_db: 0.0,
                meters_requested: false,
                slots: [None; VOICES],
                source_ended: [false; VOICES],
                custom_notes: [None; VOICES],
                commands: incoming,
                acknowledgments,
                capture,
                shared: shared.clone(),
                sample_returns,
                pending_sample_return: None,
                render_ahead: true,
                plans: note_instrument::Plans::new(f64::from(rate)),
                plan_returns,
                suspension_epoch: 0,
                suspension: None,
                inputs: [false; TRACKS as usize],
                voice_routes: [false; TRACKS as usize],
                cold_slots: [false; TRACKS as usize],
                slot_shares: [0.0; VOICES],
                organ_shares: [0.0; TRACKS as usize],
                track_layouts: [0; TRACKS as usize],
                environment_layout: 0,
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
                plan_returns: returned_plans,
            },
        ))
    }
    /// An ordinary control observation of an actually paused host. A later pull
    /// may consume only this exact frame and bounded whole-quantum gap.
    pub fn observe_suspension(
        &mut self,
        marker: note_dsp::click_route::ObservedSuspension,
    ) -> Result<(), note_dsp::click_route::SuspensionError> {
        use note_dsp::click_route::SuspensionError as E;
        if !self.shared.alive.load(Ordering::Acquire) {
            return Err(E::Disposed);
        }
        if self.shared.fault.load(Ordering::Acquire) != 0 {
            return Err(E::Faulted);
        }
        if marker.epoch == 0 || marker.epoch <= self.suspension_epoch {
            return Err(E::Epoch);
        }
        if marker.maximum_gap_frames == 0
            || marker.maximum_gap_frames > 16_384
            || !marker.maximum_gap_frames.is_multiple_of(128)
        {
            return Err(E::Budget);
        }
        if !marker.frame.is_multiple_of(128)
            || marker.frame < self.engine.frame()
            || marker.frame > 9_007_199_254_740_991
            || !(marker.frame - self.engine.frame()).is_multiple_of(128)
            || marker.frame - self.engine.frame() > marker.maximum_gap_frames
            || self.suspension.is_some_and(|m| marker.frame < m.frame)
        {
            return Err(E::Frame);
        }
        // Equal-clock pauses need no click report credit. A genuine observed
        // gap is handed to its existing independently verified route model.
        if marker.frame > self.engine.frame() {
            self.click.observe_suspension(marker)?;
        }
        self.suspension_epoch = marker.epoch;
        self.suspension = Some(marker);
        Ok(())
    }
    pub fn resume_observed_frame(&mut self, frame: u64) -> Result<(), note_dsp::Error> {
        if frame == self.engine.frame() && self.suspension.is_none_or(|m| m.frame == frame) {
            self.suspension = None;
            return Ok(());
        }
        let marker = self
            .suspension
            .filter(|m| m.frame == frame)
            .ok_or(note_dsp::Error::InvalidParameter)?;
        if !self
            .mixer
            .can_resume_suspended(frame, marker.maximum_gap_frames)
        {
            return Err(note_dsp::Error::InvalidParameter);
        }
        self.engine
            .resume_suspended_frame(frame, marker.maximum_gap_frames)?;
        self.mixer
            .resume_suspended_frame(frame, marker.maximum_gap_frames)?;
        self.shared.frame.store(frame, Ordering::Release);
        self.suspension = None;
        Ok(())
    }
    /// A start whose frame has passed (it reached the renderer late: the
    /// host's control thread was held up) plays from this chunk's first
    /// frame, and is counted. Retiming it is what a late start sounds like anyway, and failing it would silence
    /// the engine for the session.
    /// On-time starts are untouched (no rendered bit changes).
    fn on_time(&self, mut params: GlassParams) -> GlassParams {
        let now = self.engine.current_time();
        if params.start_time < now {
            self.shared.late_starts.fetch_add(1, Ordering::Relaxed);
            params.start_time = now;
        }
        params
    }
    fn acknowledge(&mut self, ack: Ack) {
        if self.acknowledgments.push(ack).is_err() {
            self.shared.fail(Fault::Returns);
        }
    }
    fn commands(&mut self) {
        if !self.flush_sample_return() {
            return;
        }
        // Bound work even if the producer continues publishing during this callback.
        for _ in 0..COMMANDS {
            // A plan packet waits (in order) until its returns have room.
            if matches!(
                self.commands.peek(),
                Ok(Packet::Plan(_)
                    | Packet::RemovePlan(_)
                    | Packet::Environment(..)
                    | Packet::TrackSound(..)
                    | Packet::Volume(..)
                    | Packet::Rack(..)
                    | Packet::AddShared(..)
                    | Packet::Shared(..))
            ) && !self.plan_packet_room()
            {
                break;
            }
            let Ok(packet) = self.commands.pop() else {
                break;
            };
            let (message, initialization) = match packet {
                Packet::Voice(message) => (message, None),
                Packet::InitializedVoice(message, at) => (message, Some(at)),
                Packet::Mixer(control) => {
                    let result = self.mixer_control(control);
                    self.acknowledge(Ack::Mixer {
                        control,
                        frame: self.engine.frame(),
                        status: result.unwrap_or(Applied::Rejected),
                    });
                    // A whole mixer configuration is checked before any of it
                    // applies (`Mixer::set_strips`): refused, the mixer is as
                    // it was and the host puts its own record back. Not a
                    // fault.
                    if result.is_err() && !matches!(control, MixerControl::Strips { .. }) {
                        self.shared.fail(Fault::Rejected);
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
                Packet::Plan(plan) => {
                    self.install_plan(plan);
                    continue;
                }
                Packet::RemovePlan(slot) => {
                    self.remove_plan(slot);
                    continue;
                }
                Packet::TrackSound(track, sound) => {
                    let applied = self.install_track_sound(track, sound);
                    self.acknowledge(Ack::Mixer {
                        control: MixerControl::InputChain { track },
                        frame: self.engine.frame(),
                        status: if applied {
                            Applied::Ok
                        } else {
                            Applied::Rejected
                        },
                    });
                    continue;
                }
                Packet::Volume(next) => {
                    if let Some(old) = self.mixer.set_volume_program(next) {
                        self.hand_back(note_instrument::live::Retired::Volume(old));
                    }
                    continue;
                }
                Packet::Rack(place, layout, chain) => {
                    let applied = self.install_rack(place, layout, chain);
                    self.acknowledge(Ack::Mixer {
                        control: MixerControl::Rack { place },
                        frame: self.engine.frame(),
                        status: if applied {
                            Applied::Ok
                        } else {
                            Applied::Rejected
                        },
                    });
                    continue;
                }
                Packet::AddShared(channel, room) => {
                    self.add_shared(channel, room);
                    continue;
                }
                Packet::RemoveShared(key) => {
                    self.mixer.remove_shared(key);
                    continue;
                }
                Packet::Shared(settings) => {
                    self.set_shared(settings);
                    continue;
                }
                Packet::Environment(layout, chain) => {
                    let applied = self.install_environment(layout, chain);
                    self.acknowledge(Ack::Mixer {
                        control: MixerControl::Environment,
                        frame: self.engine.frame(),
                        status: if applied {
                            Applied::Ok
                        } else {
                            Applied::Rejected
                        },
                    });
                    continue;
                }
                Packet::Sustain(down) => {
                    self.engine.set_sustain(down);
                    continue;
                }
                Packet::Live {
                    slot,
                    destination,
                    controls,
                } => {
                    self.live(slot, destination, &controls);
                    continue;
                }
                Packet::Legato {
                    token,
                    midi,
                    controls,
                } => {
                    self.legato(token, midi, &controls);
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
                        self.shared.fail(Fault::Rejected);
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
                    | Control::StartCustom { .. }
            );
            let matches = valid && self.slots[index.unwrap()] == Some(message.token);
            let onset = match message.control {
                Control::Start { params, .. }
                | Control::StartInstrument { params, .. }
                | Control::StartOrgan { params, .. }
                | Control::StartPendingPiano { params, .. }
                | Control::StartCustom { params, .. } => params.start_time,
                _ => f64::INFINITY,
            };
            let invalid_initialization = initialization
                .is_some_and(|at| !start || at > self.engine.current_time() || at > onset);
            let result = if !valid
                || invalid_initialization
                || (start && self.slots[index.unwrap()].is_some())
            {
                Applied::Rejected
            } else if !start && !matches {
                // A logically live tail can clean after its renderer lease retired.
                // Generation matching prevents it from cleaning a replacement.
                Applied::Stale
            } else {
                // A custom note whose plan is no longer (or not yet) its
                // slot's current one.
                let overtaken = match message.control {
                    Control::StartCustom {
                        slot, generation, ..
                    } => self.plans.current(slot).map(|(p, _)| p.generation()) != Some(generation),
                    _ => false,
                };
                let result = match message.control {
                    Control::Start {
                        params,
                        destination,
                    } => {
                        let params = self.on_time(params);
                        self.start_routed(id, Instrument::Glass, params, Start::Ready, destination)
                    }
                    Control::StartInstrument {
                        instrument,
                        params,
                        destination,
                    } => {
                        let params = self.on_time(params);
                        self.start_routed(id, instrument, params, Start::Ready, destination)
                    }
                    Control::StartPendingPiano {
                        instrument,
                        params,
                        destination,
                    } => {
                        let params = self.on_time(params);
                        self.start_routed(id, instrument, params, Start::Pending, destination)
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
                        let params = self.on_time(params);
                        self.start_routed(
                            id,
                            Instrument::Organ,
                            params,
                            Start::Organ(options),
                            destination,
                        )
                    }
                    Control::StartCustom {
                        slot,
                        generation,
                        params,
                        controls,
                        adjust,
                        pending,
                        destination,
                    } => {
                        let params = self.on_time(params);
                        self.start_custom(
                            id,
                            slot,
                            generation,
                            params,
                            &controls,
                            &adjust,
                            pending,
                            destination,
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
                let result = result.and_then(|()| {
                    if let Some(at) = initialization {
                        if self.engine.initialize_source(id, at).is_err() {
                            // A future DSP admission change must not orphan a
                            // newly admitted source after rejecting its packet.
                            let _ = self.engine.render_command(id, RenderCommand::Disconnect);
                            return Err(note_dsp::Error::InvalidParameter);
                        }
                    }
                    Ok(())
                });
                if result.is_ok() {
                    if start {
                        let i = index.unwrap();
                        self.slots[i] = Some(message.token);
                        self.source_ended[i] = false;
                        self.started_route(i, message.control);
                    }
                    Applied::Ok
                } else if overtaken {
                    // A custom note for a plan that is no longer (or not yet)
                    // its slot's current one: a live swap overtook it. It
                    // is not played and its lease retires; not a fault.
                    Applied::Stale
                } else {
                    Applied::Rejected
                }
            };
            self.acknowledge(Ack::Command {
                message,
                frame: self.engine.frame(),
                status: result,
            });
            if result == Applied::Stale && start {
                self.acknowledge(Ack::Retired(message.token));
            }
            if result == Applied::Rejected {
                if start {
                    self.acknowledge(Ack::Retired(message.token));
                }
                self.shared.fail(Fault::Rejected);
            }
        }
    }
    /// The held custom notes of plan slot `slot` on `destination` follow
    /// new `controls`. A note whose plan was replaced, or whose definition
    /// marks nothing live, keeps its sound.
    fn live(&mut self, slot: usize, destination: usize, controls: &note_instrument::ControlValues) {
        for index in 0..VOICES {
            let (Some(token), Some(note)) = (self.slots[index], self.custom_notes[index]) else {
                continue;
            };
            if note.slot != slot || note.destination != destination {
                continue;
            }
            if self
                .plans
                .live(
                    &mut self.engine,
                    VoiceId(token.slot),
                    slot,
                    note.generation,
                    &note.params,
                    controls,
                )
                .is_err()
            {
                self.shared.fail(Fault::Rejected);
            }
        }
    }
    /// The held custom voice `token` takes over key `midi` (legato). A
    /// voice that has gone, or is not a custom note, is left alone.
    fn legato(&mut self, token: VoiceToken, midi: f64, controls: &note_instrument::ControlValues) {
        let Some(index) = token.slot.checked_sub(1).map(|i| i as usize) else {
            return;
        };
        if index >= VOICES || self.slots[index] != Some(token) {
            return;
        }
        let Some(note) = self.custom_notes[index].as_mut() else {
            return;
        };
        note.params.midi = midi;
        let note = *note;
        if self
            .plans
            .legato(
                &mut self.engine,
                VoiceId(token.slot),
                note.slot,
                note.generation,
                &note.params,
                controls,
            )
            .is_err()
        {
            self.shared.fail(Fault::Rejected);
        }
    }
    /// A started voice plays on its track's route from its first sample.
    fn started_route(&mut self, index: usize, control: Control) {
        self.custom_notes[index] = match control {
            Control::StartCustom {
                slot,
                generation,
                params,
                destination,
                ..
            } => Some(CustomNote {
                slot,
                generation,
                params,
                destination,
            }),
            _ => None,
        };
        let destination = match control {
            Control::Start { destination, .. }
            | Control::StartCustom { destination, .. }
            | Control::StartInstrument { destination, .. }
            | Control::StartPendingPiano { destination, .. }
            | Control::StartOrgan { destination, .. } => destination,
            _ => return,
        };
        let routed = self.voice_routes.get(destination).copied().unwrap_or(false);
        self.slot_shares[index] = if routed { 1.0 } else { 0.0 };
    }
    fn retired(&mut self) {
        self.return_retired_samples();
        // VoiceId is one-based in the renderer. DSP storage slots can be
        // reused in a different order. Index once per block, preserving both
        // the first matching slot and the original acknowledgement order.
        self.engine.finish_routed_block();
        let mut activity = [None; VOICES];
        let mut active = 0;
        for (id, state) in self.engine.voice_activity() {
            active += u32::from(!state.ended);
            if let Some(slot) = id.0.checked_sub(1).and_then(|i| activity.get_mut(i as usize)) {
                slot.get_or_insert(state);
            }
        }
        for (index, entry) in activity.into_iter().enumerate() {
            if let Some(token) = self.slots[index] {
                if let Some(value) = entry.and_then(|s| s.rhodes_output) {
                    let packed = u64::from(token.generation) << 32 | u64::from(value.to_bits());
                    self.shared.rhodes_values[index].store(packed, Ordering::Release);
                }
                if entry.is_some_and(|s| s.source_ended) && !self.source_ended[index] {
                    self.source_ended[index] = true;
                    self.acknowledge(Ack::SourceEnded {
                        token,
                        frame: self.engine.frame(),
                    });
                }
                if entry.is_none_or(|s| s.ended) {
                    self.slots[index] = None;
                    self.acknowledge(Ack::Retired(token));
                }
            }
        }
        self.shared.active.store(active, Ordering::Release);
    }
    /// Test seam: with `false` the engine renders every voice one frame at a
    /// time (the render before the piano budget pass), the reference the
    /// live-arrival tests null the shipped render against.
    #[doc(hidden)]
    pub fn set_render_ahead(&mut self, on: bool) {
        self.render_ahead = on;
    }
    /// Prepare a native playback session's track workers before opening its stream.
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    pub fn enable_track_workers(&mut self) {
        if self.blocks.workers.is_none() {
            let workers = track_workers::TrackWorkers::new(
                VOICES.saturating_sub(1),
                self.engine.sample_rate() as u32,
            );
            self.install_workers(workers);
        }
    }

    /// The same graph for native exports, with ordinary-priority workers.
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    pub fn enable_offline_workers(&mut self) {
        if self.blocks.workers.is_none() {
            self.install_workers(track_workers::TrackWorkers::offline(
                VOICES.saturating_sub(1),
            ));
        }
    }

    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    fn install_workers(&mut self, workers: track_workers::TrackWorkers) {
        if workers.helper_count() != 0 {
            self.blocks.workers = Some(workers);
        }
    }

    #[cfg(all(feature = "native-headroom", target_os = "macos"))]
    pub fn track_workgroup_control(&self) -> Option<TrackWorkgroupControl> {
        self.blocks.workers.as_ref().map(|w| w.workgroup_control())
    }

    /// The last rendered monitor gain, including its mute transition, is zero.
    pub fn monitor_silent(&self) -> bool {
        self.mixer.monitor_silent()
    }
    /// What the device hears of the monitor: its volume, 0 while muted or
    /// while the device gate is shut.
    pub fn monitor_level(&self) -> f32 {
        let monitor = self.mixer.monitor();
        if monitor.muted || !self.shared.monitor_enabled.load(Ordering::Acquire) {
            0.0
        } else {
            monitor.volume as f32
        }
    }
    /// Device callback reads the user monitor gate once. Capture is pre-monitor music.
    pub fn output_to_device<O: Output + ?Sized>(&mut self, output: &mut O, channels: usize) {
        let audible = self.shared.monitor_enabled.load(Ordering::Acquire);
        self.output_inner(
            output,
            channels,
            Gate::Device(audible),
            InputBuses::default(),
            true,
        );
    }
    /// Take the queued commands (plans, recordings, mixer and sound
    /// packets) without rendering: the clock does not move. An offline
    /// render (`note_native_audio::bounce`) waits on preparation this way,
    /// so the frame its music starts at does not depend on how long files
    /// took to load. A device callback never calls it.
    pub fn service(&mut self) {
        if self.shared.fault.load(Ordering::Acquire) != 0 {
            return;
        }
        self.commands();
        self.poll_plans();
        self.collect_drained();
        self.sync_drawbars();
    }
    pub fn output<O: Output + ?Sized>(&mut self, output: &mut O, channels: usize, audible: bool) {
        self.output_inner(
            output,
            channels,
            Gate::Fixed(audible),
            InputBuses::default(),
            true,
        );
    }
    /// Device output with host buses (audio tracks, live input). The device
    /// gate and conversion are those of [`Self::output_to_device`].
    pub fn output_to_device_with<O: Output + ?Sized>(
        &mut self,
        output: &mut O,
        channels: usize,
        inputs: InputBuses<'_>,
    ) {
        let audible = self.shared.monitor_enabled.load(Ordering::Acquire);
        self.output_inner(output, channels, Gate::Device(audible), inputs, true);
    }
    /// Float audio buses retain over-unity monitor samples for downstream graph
    /// connections. Device output keeps its established conversion/clamping.
    pub fn output_to_bus<O: Output + ?Sized>(
        &mut self,
        output: &mut O,
        channels: usize,
        inputs: InputBuses<'_>,
    ) {
        let audible = self.shared.monitor_enabled.load(Ordering::Acquire);
        self.output_inner(output, channels, Gate::Device(audible), inputs, false);
    }
    fn output_inner<O: Output + ?Sized>(
        &mut self,
        output: &mut O,
        channels: usize,
        gate: Gate,
        inputs: InputBuses<'_>,
        clamp_device: bool,
    ) {
        output.fill_silence();
        self.shared.callbacks.fetch_add(1, Ordering::Relaxed);
        let count = output.sample_count();
        let Some(chunk) = channels.checked_mul(BLOCK).filter(|_| channels != 0) else {
            self.shared.fail(Fault::MalformedOutput);
            return;
        };
        if !count.is_multiple_of(channels) {
            self.shared.fail(Fault::MalformedOutput);
            return;
        }
        if !inputs.valid(count / channels) {
            self.shared.fail(Fault::InputBuses);
            return;
        }
        for first in (0..count).step_by(chunk) {
            let frames = (count - first).min(chunk) / channels;
            let mut nonzero = 0;
            if self.shared.fault.load(Ordering::Acquire) != 0 {
                return;
            }
            self.commands();
            self.poll_plans();
            self.collect_drained();
            self.sync_drawbars();
            if self.shared.fault.load(Ordering::Acquire) != 0 {
                return;
            }
            let meters_requested = self.shared.meters_requested.load(Ordering::Acquire);
            if meters_requested && !self.meters_requested {
                for strip in 0..=TRACKS as usize {
                    if self.mixer.enable_meter(strip).is_err() {
                        self.shared.fail(Fault::Rejected);
                        return;
                    }
                }
                self.mixer.enable_fader_meter();
                self.meter_due = self.engine.frame();
                self.meter_reduction_db = 0.0;
            }
            self.meters_requested = meters_requested;
            // The live spectrum: one strip, only while meters are asked for (the Mixer shows).
            let spectrum = self.shared.spectrum_strip.load(Ordering::Acquire);
            self.mixer
                .set_spectrum((meters_requested && spectrum <= TRACKS).then_some(spectrum as usize));
            let mut pcm = Pcm {
                frame: self.engine.frame(),
                len: frames,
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
            let glide = 1.0 / (ROUTE_GLIDE_SECONDS * self.engine.sample_rate()) as f32;
            let voice_routes = self.voice_routes;
            // No command reaches the engine before this chunk's frames are
            // rendered: its resonator voices may render ahead to its end.
            self.engine.couple_piano();
            self.engine.set_render_end(if self.render_ahead {
                pcm.frame + frames as u64
            } else {
                0
            });
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            let helpers = self.blocks.workers.as_ref().map_or(0, |w| w.helper_count());
            // At low voice counts the inline frame path is cheaper. The last
            // block's occupancy is just a scheduling hint, never an admission
            // limit. Keep the frame-at-a-time reference independently testable.
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            let batch = self.render_ahead
                && (helpers > 0 || self.shared.active.load(Ordering::Relaxed) >= 8);
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            let staged_mix = batch
                && !self
                    .cold_slots
                    .iter()
                    .enumerate()
                    .any(|(t, &cold)| cold && self.engine.has_routed_voice(t))
                && self.mixer.begin_mix_block(frames);
            #[cfg(not(all(feature = "native-headroom", not(target_arch = "wasm32"))))]
            let staged_mix = false;
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            let mut track_cache = if batch {
                let NativeBlocks { workers, cache } = &mut *self.blocks;
                let mut assisted = 0;
                // Without helpers, split into two local lanes. Preparation
                // itself runs any undispatched jobs synchronously, preserving
                // the exact source and summation order of the worker path.
                let groups = self.engine.prepare_track_block_with_limit(
                    cache,
                    frames,
                    (helpers + 1).max(2),
                    |jobs| {
                        if let Some(pool) = workers.as_mut().filter(|_| helpers > 0) {
                            assisted = pool.run(jobs, |job| job.render());
                        }
                    },
                );
                if groups != 0 && helpers > 0 {
                    self.shared.parallel_track_blocks.fetch_add(1, Ordering::Relaxed);
                    self.shared.helper_track_jobs.fetch_add(assisted as u64, Ordering::Relaxed);
                }
                (groups != 0).then_some(cache)
            } else {
                None
            };
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            if let Some(cache) = track_cache.as_deref_mut().filter(|_| staged_mix) {
                let staged = self.engine.stage_cached_voices(
                    cache,
                    &mut self.mixer,
                    |id, dest, instrument| {
                        let Some(&own) = voice_routes.get(dest) else {
                            return Some(instrument); // Backing.
                        };
                        let share = self.slot_shares.get(id.0.checked_sub(1)? as usize)?;
                        if own && *share == 1.0 && !self.cold_slots[dest] {
                            Some(note_dsp::instrument::input_bus(dest))
                        } else if !own && *share == 0.0 {
                            Some(instrument)
                        } else {
                            None // The route still needs its sample-by-sample glide.
                        }
                    },
                );
                if staged.is_err() {
                    self.shared.fail(Fault::Rejected);
                    return;
                }
            }
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            let track_cache = track_cache.as_deref();
            let mut write_frame =
                |mixer: &mut note_dsp::mixer::Mixer, frame: usize| -> Result<(), note_dsp::Error> {
                    let taps = mixer.process_with_monitor(
                        inputs.external(first / channels + frame),
                        [click_left[frame], click_right[frame]],
                        inputs.monitor(first / channels + frame),
                    )?;
                    pcm.left[frame] = taps.pre_master[0];
                    pcm.right[frame] = taps.pre_master[1];
                    if !matches!(gate, Gate::Fixed(false)) {
                        let [left, right] = if clamp_device {
                            taps.monitor.map(|v| v.clamp(-1.0, 1.0))
                        } else {
                            taps.monitor
                        };
                        nonzero += u64::from(output.write_sample(
                            first + frame * channels,
                            if channels == 1 {
                                (left + right) * 0.5
                            } else {
                                left
                            },
                        ));
                        if channels > 1 {
                            nonzero +=
                                u64::from(output.write_sample(first + frame * channels + 1, right));
                        }
                    }
                    Ok(())
                };
            for frame in 0..frames {
                let mut routed = Ok(());
                let emit = |voice: Option<VoiceId>, destination: usize, instrument: usize, sample: [f32; 2]| {
                    if routed.is_ok() {
                        // A track with a sound plays its voices through its
                        // sound slot (its chain then stands for a custom
                        // definition's own attitude and environment), each
                        // on the route it started with.
                        let Some(&target) = voice_routes.get(destination) else {
                            // Backing has no sound slot.
                            routed = self.mixer.add(destination, instrument, sample);
                            return;
                        };
                        let share = match voice {
                            Some(id) => {
                                id.0.checked_sub(1)
                                    .and_then(|i| self.slot_shares.get_mut(i as usize))
                            }
                            None => self.organ_shares.get_mut(destination),
                        };
                        let Some(share) = share else {
                            routed = Err(note_dsp::Error::InvalidParameter);
                            return;
                        };
                        *share = if target {
                            (*share + glide).min(1.0)
                        } else {
                            (*share - glide).max(0.0)
                        };
                        let slot = note_dsp::instrument::input_bus(destination);
                        if *share > 0.0 && self.cold_slots[destination] {
                            // The track's own chain wakes with its
                            // first voice (fixed storage).
                            self.cold_slots[destination] = false;
                            if let Err(e) = self.mixer.activate(destination, slot) {
                                routed = Err(e);
                                return;
                            }
                        }
                        routed = if *share <= 0.0 {
                            self.mixer.add(destination, instrument, sample)
                        } else if *share >= 1.0 {
                            self.mixer.add(destination, slot, sample)
                        } else {
                            let (a, b) = (1.0 - *share, *share);
                            self.mixer
                                .add(destination, instrument, sample.map(|x| x * a))
                                .and_then(|()| {
                                    self.mixer.add(destination, slot, sample.map(|x| x * b))
                                })
                        };
                    }
                };
                #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
                let result = match track_cache {
                    Some(cache) => self.engine.render_cached_routed_voices(cache, emit),
                    None => self.engine.render_routed_voices(emit),
                };
                #[cfg(not(all(feature = "native-headroom", not(target_arch = "wasm32"))))]
                let result = self.engine.render_routed_voices(emit);
                if result.is_err() || routed.is_err() {
                    self.shared.fail(Fault::Rejected);
                    return;
                }
                for track in 0..TRACKS as usize {
                    if !self.inputs[track] {
                        continue;
                    }
                    if let Some(sample) = inputs.track(track, first / channels + frame) {
                        if self
                            .mixer
                            .add(track, note_dsp::instrument::input_bus(track), sample)
                            .is_err()
                        {
                            self.shared.fail(Fault::Rejected);
                            return;
                        }
                    }
                }
                if staged_mix {
                    self.mixer.next_mix_input_frame();
                } else if write_frame(&mut self.mixer, frame).is_err() {
                    self.shared.fail(Fault::Rejected);
                    return;
                }
            }
            #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
            if staged_mix {
                if let Some(pool) = self.blocks.workers.as_mut().filter(|_| helpers > 0) {
                    self.mixer.prepare_mix_block(|jobs| {
                        let helped = pool.run(jobs, |job| job.as_mut().unwrap().render());
                        self.shared
                            .helper_mix_jobs
                            .fetch_add(helped as u64, Ordering::Relaxed);
                    });
                    self.shared.parallel_mix_blocks.fetch_add(1, Ordering::Relaxed);
                } else {
                    self.mixer.prepare_mix_block(|_| {});
                }
                for frame in 0..frames {
                    if write_frame(&mut self.mixer, frame).is_err() {
                        self.shared.fail(Fault::Rejected);
                        return;
                    }
                }
            }
            // Read once per block. The display takes a short maximum independently
            // of the export's full-song maximum in Shared::output_reduction.
            let reduction = self.mixer.take_output_reduction();
            if meters_requested {
                self.meter_reduction_db = self.meter_reduction_db.max(reduction);
            }
            if meters_requested && self.engine.frame() >= self.meter_due {
                self.mixer.read_shared_meters();
                pcm.meters = Some(MeterFrame {
                    frame: self.engine.frame(),
                    strips: std::array::from_fn(|strip| self.mixer.meter(strip).unwrap()),
                    drums: self.mixer.fader_meter(),
                    output_reduction_db: std::mem::take(&mut self.meter_reduction_db),
                    rack_reductions_db: self.mixer.rack_reductions_db(),
                    spectrum: self
                        .mixer
                        .take_spectrum()
                        .map(|(strip, bands)| SpectrumFrame { strip: strip as u8, bands }),
                });
                let elapsed = (self.engine.frame() - self.meter_due) / self.meter_interval + 1;
                self.meter_due = self
                    .meter_due
                    .saturating_add(elapsed.saturating_mul(self.meter_interval));
            }
            self.shared
                .mixer_tail_frames
                .store(self.mixer.pending_tail_frames(), Ordering::Release);
            self.shared
                .monitor_latency
                .store(self.mixer.monitor_latency(), Ordering::Release);
            // Non-negative floats order as their bits.
            if reduction > 0.0 {
                self.shared
                    .output_reduction
                    .fetch_max(reduction.to_bits(), Ordering::AcqRel);
            }
            // A full ring means its reader (the host's control thread)
            // stalled: drop this block and count it. Only meters and the
            // recent window miss it; the music and the clock go on.
            if self.capture.push(pcm).is_err() {
                self.shared
                    .capture_dropped
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
            self.shared
                .device_nonzero
                .fetch_add(nonzero, Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_output_is_silenced_and_cannot_advance_the_audio_clock() {
        for channels in [0, 2, usize::MAX] {
            let (mut renderer, port) = Renderer::new(8000, |n| Ok(vec![0.5; n])).unwrap();
            let mut output = [1.0_f32; 3];
            renderer.output(&mut output, channels, true);
            assert_eq!(output, [0.0; 3]);
            assert_eq!(port.shared.fault.load(Ordering::Acquire), 5);
            assert_eq!(port.shared.frame.load(Ordering::Acquire), 0);
        }
    }
    #[test]
    fn invalid_rates_cannot_request_platform_entropy() {
        for rate in [0, u32::MAX] {
            assert!(Renderer::new(rate, |_| panic!(
                "entropy service called before rate admission"
            ))
            .is_err());
        }
    }
    #[test]
    fn silent_device_still_captures_nonzero_pcm_and_reports_retirement() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let token = VoiceToken {
            slot: 1,
            generation: 1,
        };
        port.commands
            .push(Message {
                token,
                control: Control::Start {
                    params: GlassParams::default(),
                    destination: 0,
                },
            })
            .unwrap();
        let mut device = [1.0f32; BLOCK * 2];
        let mut captured = false;
        for _ in 0..4 {
            renderer.output(&mut device, 2, false);
            assert!(device.iter().all(|s| *s == 0.0));
            let pcm = port.capture.pop().unwrap();
            captured |= pcm.left[..pcm.len].iter().any(|s| *s != 0.0);
        }
        assert!(
            captured,
            "music must reach capture after bus/guard lookahead"
        );
        port.commands
            .push(Message {
                token,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        renderer.output(&mut device, 2, false);
        assert_eq!(port.shared.active.load(Ordering::Acquire), 0);
        let mut retired = 0;
        while let Ok(ack) = port.acknowledgments.pop() {
            if matches!(ack, Ack::Retired(t) if t == token) {
                retired += 1;
            }
        }
        assert_eq!(retired, 1);
        drop(renderer);
        assert!(!port.shared.alive.load(Ordering::Acquire));
    }
    #[test]
    fn old_cleanup_cannot_silence_a_reused_slot() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let old = VoiceToken {
            slot: 1,
            generation: 1,
        };
        let new = VoiceToken {
            slot: 1,
            generation: 2,
        };
        let mut output = [0.0f32; BLOCK * 2];
        port.commands
            .push(Message {
                token: old,
                control: Control::Start {
                    params: GlassParams::default(),
                    destination: 0,
                },
            })
            .unwrap();
        port.commands
            .push(Message {
                token: old,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        renderer.output(&mut output, 2, false);
        port.commands
            .push(Message {
                token: new,
                control: Control::Start {
                    params: GlassParams {
                        start_time: BLOCK as f64 / 48000.0,
                        ..GlassParams::default()
                    },
                    destination: 0,
                },
            })
            .unwrap();
        port.commands
            .push(Message {
                token: old,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        renderer.output(&mut output, 2, false);
        assert_eq!(port.shared.active.load(Ordering::Acquire), 1);
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    }
    /// The control thread did not drain the capture ring for longer than
    /// it holds (a stall of 5.5 s at 48 kHz): the blocks that did not fit
    /// are dropped and counted (they fed only meters and the recent
    /// window), and the music goes on. A fault here would silence the engine for good.
    #[test]
    fn a_full_capture_ring_drops_and_counts_blocks_and_the_music_goes_on() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut output = [1.0f32; BLOCK * 2];
        for _ in 0..CAPTURE_BLOCKS + 3 {
            renderer.output(&mut output, 2, false);
        }
        assert_eq!(port.shared.fault(), None);
        assert_eq!(port.shared.capture_dropped.load(Ordering::Acquire), 3 * BLOCK as u64);
        assert_eq!(
            port.shared.frame.load(Ordering::Acquire),
            (CAPTURE_BLOCKS as u64 + 3) * BLOCK as u64,
            "the clock keeps going"
        );
        // Drained, the ring takes the next block, which follows the gap.
        while port.capture.pop().is_ok() {}
        renderer.output(&mut output, 2, false);
        let pcm = port.capture.pop().unwrap();
        assert_eq!(pcm.frame, (CAPTURE_BLOCKS as u64 + 3) * BLOCK as u64);
    }
    /// A start that reaches the renderer after its frame (the control
    /// thread was preempted) plays at once, from the chunk it arrived in,
    /// and is counted. A fault here would silence every later chunk.
    #[test]
    fn a_late_start_plays_at_once_and_is_counted() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        while port.capture.pop().is_ok() {}
        let token = VoiceToken {
            slot: 1,
            generation: 1,
        };
        port.commands
            .push(Message {
                token,
                control: Control::Start {
                    params: GlassParams::default(),
                    destination: 0,
                },
            })
            .unwrap();
        renderer.output(&mut output, 2, false);
        assert_eq!(port.shared.late_starts.load(Ordering::Acquire), 1);
        assert_eq!(port.shared.fault(), None);
        assert_eq!(port.shared.active.load(Ordering::Acquire), 1);
        assert!(matches!(port.acknowledgments.pop().unwrap(), Ack::Command {
            message: Message { control: Control::Start { params: GlassParams { start_time: 0.0, .. }, destination: 0 }, .. },
            frame, status: Applied::Ok,
        } if frame == BLOCK as u64));
        // It sounds (after the bus look-ahead), and later chunks render.
        let mut heard = false;
        for _ in 0..8 {
            renderer.output(&mut output, 2, false);
            while let Ok(pcm) = port.capture.pop() {
                heard |= pcm.left[..pcm.len].iter().any(|s| *s != 0.0);
            }
        }
        assert!(heard, "the late note is played");
        assert_eq!(port.shared.fault(), None);
    }
    #[test]
    fn monitor_toggle_smooths_device_gain_without_changing_dry_pcm() {
        let (mut actual, mut a) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let (mut reference, mut b) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let message = Message {
            token: VoiceToken {
                slot: 1,
                generation: 1,
            },
            control: Control::Start {
                params: GlassParams::default(),
                destination: 0,
            },
        };
        a.commands.push(message).unwrap();
        b.commands.push(message).unwrap();
        let mut x = [0.0f32; BLOCK * 2];
        let mut y = x;
        let mut previous = 0.0;
        let mut heard = false;
        for block in 0..80 {
            if block == 4 {
                a.shared.monitor_enabled.store(true, Ordering::Release);
            }
            if block == 20 {
                a.shared.monitor_enabled.store(false, Ordering::Release);
            }
            actual.output_to_device(&mut x, 2);
            reference.output(&mut y, 2, false);
            let ap = a.capture.pop().unwrap();
            let bp = b.capture.pop().unwrap();
            assert_eq!(ap.frame, bp.frame);
            assert_eq!(ap.left, bp.left);
            assert_eq!(ap.right, bp.right);
            if block < 4 {
                assert!(x.iter().all(|v| *v == 0.0));
            }
            let gain = (0..ap.len)
                .rev()
                .find(|i| ap.left[*i].abs() > 1e-6)
                .map_or(previous, |i| x[i * 2] / ap.left[i]);
            if (4..20).contains(&block) {
                assert!(gain >= previous - 1e-6 && gain < 0.85);
                heard |= x.iter().any(|v| *v != 0.0);
            }
            if block >= 20 {
                assert!(gain <= previous + 1e-6);
            }
            previous = gain;
        }
        assert!(heard);
        assert_eq!(previous, 0.0);
        assert!(x.iter().all(|v| *v == 0.0));
    }
}

/// Isolated cross-target pull fixture; never part of either application's build.
#[cfg(feature = "probe")]
pub mod probe;
