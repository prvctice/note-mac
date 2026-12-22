//! NOTE's portable sample engine. The render path has fixed voice storage and no
//! allocation, I/O, locks, callbacks or browser imports. Host scheduling stays
//! outside the renderer; native output and a future AudioWorklet share this API.
//!
//! Glass follows `audio-suite.ts`: four independently decaying sine modes, the
//! lowpass's Web Audio dB-Q convention, fixed mono equal-power pan, the 4 ms
//! output attack, release/steal envelopes and pitch/volume target smoothing.
//! This is the dry voice signal before the app's existing bus/room/master graph.

use std::f64::consts::{FRAC_PI_4, TAU};

pub mod biquad;
#[cfg(any(target_arch = "wasm32", test))]
mod biquad_wasm;
pub mod blocks;
pub mod bowed;
pub mod chain;
pub mod click;
pub mod click_buffer;
pub mod click_route;
pub mod compressor;
#[cfg(any(target_arch = "wasm32", test))]
mod compressor_wasm;
mod contact;
pub mod convolver;
#[cfg(any(target_arch = "wasm32", test))]
mod convolver_wasm;
// Removed with their tests: glass_prepared, glass_pending and
// glass_prepared_wasm (the staged website Glass worklet, reference feature
// only), never selected by a shipped host. These comment lines keep the
// lines below where they were, so the shipped engine's bytes are unchanged.
pub mod ice;
mod free_oscillators;
pub mod instrument;
pub mod live_timing;
pub mod loudness;
pub mod meter;
pub mod spectrum;
mod meter_wasm;
pub mod mixer;
#[cfg(all(any(target_arch = "wasm32", test), feature = "reference"))]
mod mixer_wasm;
pub mod open_strings;
pub mod organ;
pub mod organ_cabinet;
#[cfg(all(any(target_arch = "wasm32", test), feature = "reference"))]
mod organ_cabinet_wasm;
pub mod organ_keys;
pub mod partials;
pub mod percussion;
pub mod percussion_sample;
pub mod percussion_voice;
pub mod piano;
// prepared_events: removed (only glass_prepared used it).
pub mod resonator_piano;
pub mod resonator_voice;
pub mod rhodes;
pub mod sample;
#[cfg(any(target_arch = "wasm32", test))]
mod sample_wasm;
pub mod scope;
pub mod strip;
#[cfg(not(target_arch = "wasm32"))]
pub mod track_render;
pub mod strip_wasm;
pub mod synth;
pub mod voice_control;
pub mod voice_life;
pub mod waveform;
pub mod waveshaper;
#[cfg(any(target_arch = "wasm32", test))]
mod waveshaper_wasm;

#[cfg(all(any(target_arch = "wasm32", test), feature = "reference"))]
mod wasm;

pub const GLASS_MODES: [(f64, f64, f64); 4] = [
    (1.0, 0.42, 5.0),
    (2.002, 0.17, 2.2),
    (3.997, 0.07, 0.9),
    (6.02, 0.025, 0.4),
];
#[cfg(feature = "reference")]
const ATTACK_SECONDS: f64 = 0.004;
const STOP_SECONDS: f64 = 0.008;
/// The string-loss sections' Q, Web Audio dB: 20 log10(0.5), two equal
/// real poles.
const LOSS_Q_DB: f64 = -6.020_599_913_279_624;
/// The level a decaying mode reaches at the end of its `decay` seconds.
pub const MODE_FLOOR: f32 = 0.00001;
// The existing browser instrument evaluates automation in 128-frame quanta.
// This is anchored to the engine clock, independent of the host's buffer size.
const AUTOMATION_QUANTUM: u64 = 128;
const TARGET_THRESHOLD: f32 = 0.00004539993;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceId(pub u32);
#[derive(Clone, Copy, Debug)]
pub struct VoiceParams {
    pub midi: f64,
    pub velocity: f64,
    /// Exact scheduled onset in the engine's seconds clock (may be between samples).
    pub start_time: f64,
    /// The same release-in-seconds setting passed to audio-suite's Glass voice.
    pub release: f64,
    /// The existing brightness multiplier (the app passes brightness / 8500).
    pub brightness: f64,
    pub volume: f64,
    /// Attack setting in seconds; fixed-attack instruments ignore it.
    pub attack: f64,
}
impl Default for VoiceParams {
    fn default() -> Self {
        Self {
            midi: 60.0,
            velocity: 0.7,
            start_time: 0.0,
            release: 0.7,
            brightness: 1.0,
            volume: 1.0,
            attack: 0.016,
        }
    }
}
/// Compatibility name for the established Glass-only API and proof ABI.
pub type GlassParams = VoiceParams;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidSampleRate,
    InvalidParameter,
    StartInPast,
    DuplicateVoice,
    Capacity,
    UnknownVoice,
    UnequalChannels,
    NotPrepared,
    PreparationAfterStart,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::InvalidSampleRate => "sample rate must be finite and positive",
                Self::InvalidParameter => "voice parameters must be finite",
                Self::StartInPast => "voice onset precedes the engine clock",
                Self::DuplicateVoice => "voice id already exists",
                Self::Capacity => "preallocated voice capacity exhausted",
                Self::UnknownVoice => "unknown voice id",
                Self::UnequalChannels => "output channels must have equal length",
                Self::NotPrepared =>
                    "instrument waveform tables must be prepared before starting a voice",
                Self::PreparationAfterStart =>
                    "waveform preparation must occur before rendering starts",
            }
        )
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug)]
pub enum Command {
    /// Hand-written Glass start. Parity reference only, as are the other
    /// start commands: the app starts voices from compiled instrument
    /// definitions (`start_profile`, `start_sampled`, `start_tine`,
    /// `start_strings`, `start_organ_profile`).
    #[cfg(feature = "reference")]
    Start {
        id: VoiceId,
        params: GlassParams,
    },
    #[cfg(feature = "reference")]
    StartInstrument {
        id: VoiceId,
        instrument: instrument::Instrument,
        params: VoiceParams,
    },
    /// Admit the logical Piano/Felt envelope before its resources are ready.
    #[cfg(feature = "reference")]
    StartPendingPiano {
        id: VoiceId,
        instrument: instrument::Instrument,
        params: VoiceParams,
    },
    #[cfg(feature = "reference")]
    StartOrgan {
        id: VoiceId,
        params: VoiceParams,
        options: organ::Options,
        /// None selects the dry voice output for isolated graph verification.
        destination: Option<usize>,
    },
    OrganSpeed {
        speed: organ_cabinet::Speed,
    },
    OrganChorus {
        chorus: organ_cabinet::Chorus,
    },
    Release {
        id: VoiceId,
        at: Option<f64>,
    },
    Stop {
        id: VoiceId,
    },
    PitchBend {
        id: VoiceId,
        semitones: f64,
    },
    Volume {
        id: VoiceId,
        value: f64,
    },
    Clean {
        id: VoiceId,
    },
    /// Legato: a held analog voice takes over a new key (MIDI `midi`)
    /// without starting again: its oscillators slide there over its
    /// profile's glide (an exponential, a third of it to 1/e), its
    /// envelopes run on. `tone`: the lowpass and level of a note on that
    /// key, which a voice without a ladder slides to as well (a ladder's
    /// follow by [`Command::Live`]).
    Legato {
        id: VoiceId,
        midi: f64,
        tone: Option<LegatoTone>,
    },
    /// A held note's live fields moved (the player moved a control the
    /// definition marks live): the voice glides to them.
    Live {
        id: VoiceId,
        values: LiveValues,
    },
}
/// Where a gliding voice's lowpass (Hz) and level go with its key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegatoTone {
    pub cutoff: f32,
    pub level: f32,
}
/// A held voice's live values: its ladder's and its bowed section's
/// (each with its own mask of the fields that are live).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LiveValues {
    pub synth: synth::Live,
    pub bowed: bowed::Live,
}
/// Render effects from the shared logical voice controller. These do not make
/// release/cleanup decisions: each source and envelope effect is authoritative.
#[derive(Clone, Copy, Debug)]
pub enum RenderCommand {
    ExponentialEnvelope {
        at: f64,
        held: f64,
        duration: f64,
    },
    Envelope {
        at: f64,
        held: f64,
        duration: f64,
    },
    Detune {
        mode: usize,
        cents: f64,
        requested_at: f64,
        tau: f64,
    },
    Volume {
        value: f64,
        requested_at: f64,
        tau: f64,
    },
    StopMode {
        mode: usize,
        at: f64,
    },
    CleanMode {
        mode: usize,
    },
    Disconnect,
}

/// Original AudioParam initialization is independent of physical construction.
/// It may be supplied exactly once, before any source parameter quantum is pulled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitializationError {
    InvalidTime,
    TooLate,
    AlreadyInitialized,
    UnknownVoice,
}

/// The hand-written Glass construction data. Parity reference only.
#[cfg(feature = "reference")]
#[derive(Clone, Copy, Debug)]
pub struct GlassProfile {
    pub attack: f64,
    pub level: f64,
    pub release: f64,
    /// Bit i identifies the original Glass mode, even when upper modes are absent.
    pub mode_mask: u32,
}
#[cfg(feature = "reference")]
impl GlassProfile {
    pub fn new(sample_rate: f64, midi: f64, velocity: f64, release: f64) -> Result<Self, Error> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(Error::InvalidSampleRate);
        }
        if ![midi, velocity, release].into_iter().all(f64::is_finite) {
            return Err(Error::InvalidParameter);
        }
        let hz = 440.0 * 2.0_f64.powf((midi - 69.0) / 12.0);
        if !hz.is_finite() {
            return Err(Error::InvalidParameter);
        }
        let mut mode_mask = 0;
        for (index, (ratio, _, _)) in GLASS_MODES.into_iter().enumerate() {
            if hz * ratio <= sample_rate * 0.42 {
                mode_mask |= 1 << index;
            }
        }
        Ok(Self {
            attack: ATTACK_SECONDS,
            level: 0.28 + velocity.clamp(0.01, 1.0) * 0.32,
            release: (release * 0.65).max(0.2),
            mode_mask,
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub struct VoiceState {
    pub released: bool,
    pub ended: bool,
    pub pitch_bend: f64,
    pub mode_count: usize,
    pub source_ended: bool,
}

// AudioParam values/time constants use WebIDL float; event times use double.
#[inline]
fn param(value: f64) -> f64 {
    value as f32 as f64
}
fn source_frame(time: f64, sample_rate: f64) -> u64 {
    // AudioScheduledSourceHandler uses TimeToSampleFrame(kRoundUp): round
    // at 1024x resolution first so frame/rate round-off does not add a frame.
    ((time * sample_rate * 1024.0).round() / 1024.0).ceil() as u64
}
#[derive(Clone, Copy, Debug)]
struct Target {
    value: f32,
    target: f32,
    start: f64,
    tau: f64,
    discrete: f32,
    active: bool,
    pending: bool,
    last_frame: Option<u64>,
    target_event: bool,
}
impl Target {
    const fn constant(value: f64) -> Self {
        let value = value as f32;
        Self {
            value,
            target: value,
            start: 0.0,
            tau: 1.0,
            discrete: 0.0,
            active: false,
            pending: false,
            last_frame: None,
            target_event: false,
        }
    }
    fn set(&mut self, target: f64, frame: u64, tau: f64, sample_rate: f64) {
        if self.last_frame.is_some() {
            // IsEventCurrent compares the next event's *multiplied* time with
            // the frame. An equal boundary executes the prior target once even
            // with an empty output span; a value a ULP below skips that event.
            let prior_frame = if (frame as f64 / sample_rate) * sample_rate >= frame as f64 {
                frame
            } else {
                frame.saturating_sub(1)
            };
            self.value(prior_frame, sample_rate);
            self.last_frame = frame.checked_sub(1);
        }
        self.target = target as f32;
        self.start = frame as f64 / sample_rate;
        self.tau = param(tau);
        self.discrete = (1.0 - (-1.0 / (self.tau * sample_rate)).exp()) as f32;
        self.active = true;
        self.pending = true;
        self.target_event = true;
    }
    // Current-clock graph controls differ from a queued voice effect when the
    // preceding setTarget is revisited with an empty span at a quantum boundary.
    fn set_current(&mut self, value: f64, frame: u64, tau: f64, sample_rate: f64) {
        let mut current = self.value;
        if frame.is_multiple_of(crate::AUTOMATION_QUANTUM)
            && self.last_frame.is_some()
            && self.active
            && (frame as f64 / sample_rate) * sample_rate >= frame as f64
        {
            // A currentTime insertion can revisit the preceding event with an
            // empty span. Advance that event once, but a convergence test that
            // fills zero output samples must not replace its carried value.
            let time = frame as f64 / sample_rate;
            if time >= self.start {
                if (frame as f64) < self.start * sample_rate + 1.0 {
                    current = (f64::from(self.target)
                        + f64::from(current - self.target)
                            * (-(time - self.start) / self.tau).exp())
                        as f32;
                } else {
                    current += (self.target - current) * self.discrete;
                }
            }
        }
        *self = Target::constant(f64::from(current));
        self.set(value, frame, tau, sample_rate);
    }
    fn set_k(&mut self, target: f64, frame: u64, tau: f64, sample_rate: f64) {
        if self.last_frame.is_some() {
            self.value_k(frame / 128 * 128, sample_rate);
            self.last_frame = None;
        }
        self.set(target, frame, tau, sample_rate);
    }
    fn value_k(&mut self, frame: u64, sample_rate: f64) -> f32 {
        if !self.pending && self.last_frame == Some(frame) {
            return self.value;
        }
        if self.pending {
            self.start = self.start.max(frame as f64 / sample_rate);
            self.pending = false;
        }
        let time = frame as f64 / sample_rate;
        if self.active && time >= self.start {
            if (frame as f64) < self.start * sample_rate + 1.0 {
                self.value = (self.target as f64
                    + (self.value - self.target) as f64 * (-(time - self.start) / self.tau).exp())
                    as f32;
            } else {
                let step = (1.0 - (-128.0 / (self.tau * sample_rate)).exp()) as f32;
                self.value += (self.target - self.value) * step;
            }
            if time > self.start + 10.0 * self.tau
                || (self.target == 0.0 && self.value.abs() < TARGET_THRESHOLD)
                || (self.target != 0.0
                    && (self.target - self.value).abs() < TARGET_THRESHOLD * self.value.abs())
            {
                self.value = self.target;
                if time > self.start + 1.5 * AUTOMATION_QUANTUM as f64 / sample_rate {
                    self.active = false;
                }
            }
        }
        self.last_frame = Some(frame);
        self.value
    }
    // The reference retains its final SetTarget event even when its value
    // has converged. Timeline presence and recurrence activity are distinct.
    fn audio_rate(&self, frame: u64, sample_rate: f64) -> bool {
        self.target_event
            && self.start
                <= ((frame / AUTOMATION_QUANTUM + 1) * AUTOMATION_QUANTUM) as f64 / sample_rate
    }
    fn resume_suspended(&mut self, previous_frame: u64, frame: u64, sample_rate: f64) {
        if self.last_frame.is_none() {
            // A future oscillator has not pulled its parameter timeline yet.
            return;
        }
        if previous_frame > 0 && !self.pending {
            // Initial partial oscillator quanta consume only the beginning of
            // the parameter array, but Web Audio evaluated the entire rendered
            // quantum. Finish that prior array, never the discarded host frames.
            self.value(previous_frame - 1, sample_rate);
        }
        // A setTarget timeline resumes from its last computed value, advancing
        // one recurrence step on the next pulled sample, not once per skipped
        // absolute frame. Event and convergence times remain absolute.
        self.last_frame = frame.checked_sub(1);
    }
    #[inline]
    /// The value last evaluated (this frame's, once the voice has played it).
    fn current(&self) -> f32 {
        self.value
    }
    /// The value at `frame` (each frame evaluated once, in order). A
    /// target at rest (not pending, not active: the loop below would change
    /// nothing but the last frame) is answered inline.
    #[inline]
    fn value(&mut self, frame: u64, sample_rate: f64) -> f32 {
        if !self.pending && !self.active {
            self.last_frame = Some(frame);
            return self.value;
        }
        self.value_moving(frame, sample_rate)
    }
    #[inline(never)]
    fn value_moving(&mut self, frame: u64, sample_rate: f64) -> f32 {
        let pending = self.pending;
        if pending {
            // Oscillators do not pull detune automation before their first
            // audible quantum. Pending event times clamp when first evaluated.
            self.start = self
                .start
                .max((frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM) as f64 / sample_rate);
            self.pending = false;
        }
        let first = self.last_frame.map_or(frame, |last| last + 1);
        for current in first..=frame {
            let time = current as f64 / sample_rate;
            if self.active && time >= self.start {
                if (current as f64) < self.start * sample_rate + 1.0 {
                    self.value = (self.target as f64
                        + (self.value - self.target) as f64
                            * (-(time - self.start) / self.tau).exp())
                        as f32;
                } else {
                    self.value += (self.target - self.value) * self.discrete;
                }
                if (current % AUTOMATION_QUANTUM == 0 || (pending && current == first))
                    && (time > self.start + 10.0 * self.tau
                        || (self.target == 0.0 && self.value.abs() < TARGET_THRESHOLD)
                        || (self.target != 0.0
                            && (self.target - self.value).abs()
                                < TARGET_THRESHOLD * self.value.abs()))
                {
                    self.value = self.target;
                    if time > self.start + 1.5 * AUTOMATION_QUANTUM as f64 / sample_rate {
                        self.active = false;
                    }
                }
            }
        }
        self.last_frame = Some(frame);
        self.value
    }
}
#[derive(Clone, Copy, Debug)]
struct Fade {
    start: f64,
    end: f64,
    level: f64,
}
#[derive(Clone, Copy, Debug)]
struct Mode {
    frequency: f32,
    phase: f64,
    phase_initialized: bool,
    level: f32,
    decay: f64,
    attack: f64,
    retained_amplitude: Option<f32>,
    active: bool,
    bend: Target,
    base_detune: f64,
    bend_a_rate: bool,
    onset_bend_a_rate: bool,
    frequency_a_rate: bool,
    stop: f64,
    stop_frame: u64,
    connected: bool,
    ended: bool,
    waveform: Option<waveform::Waveform>,
    oscillator: Option<waveform::Oscillator>,
    /// Start phase added at initialization, in cycles.
    phase_offset: f64,
    /// Silent until release, then the attack and decay run from there.
    on_release: bool,
    /// Seconds after the onset the release began (infinite before).
    release_offset: f64,
    /// The resonator tube's share of this mode (`ModeSpec::tube`).
    tube: f32,
    /// The generator wheel this mode plays (-1: its own oscillator).
    wheel: i16,
    /// The detune scale (`exp2f`) for the last (detune bits, audio-rate)
    /// asked: a source not bent in motion pays it once.
    scale_for: (u32, bool),
    scale: f32,
}
impl Mode {
    const EMPTY: Self = Self {
        frequency: 0.0,
        phase: 0.0,
        phase_initialized: false,
        level: 0.0,
        decay: 1.0,
        attack: 0.0,
        retained_amplitude: None,
        active: false,
        bend: Target::constant(0.0),
        base_detune: 0.0,
        bend_a_rate: false,
        onset_bend_a_rate: false,
        frequency_a_rate: false,
        stop: f64::INFINITY,
        stop_frame: u64::MAX,
        connected: true,
        ended: false,
        waveform: None,
        oscillator: None,
        phase_offset: 0.0,
        on_release: false,
        release_offset: f64::INFINITY,
        tube: 0.0,
        wheel: -1,
        scale_for: (u32::MAX, false),
        scale: 0.0,
    };
    #[inline]
    fn initialize_phase(
        &mut self,
        start_offset: f64,
        frequency: f32,
        sample_rate: f64,
        sample_accurate: bool,
        table: Option<&waveform::WaveTable>,
    ) {
        if self.phase_initialized {
            return;
        }
        self.phase = if sample_accurate {
            0.0
        } else {
            let fraction = if start_offset > 0.0 {
                1.0 - start_offset
            } else {
                -start_offset
            };
            fraction * frequency as f64 / sample_rate
        };
        self.phase_initialized = true;
        if self.phase_offset != 0.0 {
            self.phase = (self.phase + self.phase_offset).rem_euclid(1.0);
        }
        if let Some(table) = table {
            let fraction = if start_offset > 0.0 {
                1.0 - start_offset
            } else {
                -start_offset
            };
            let mut phase = if sample_accurate {
                0.0
            } else {
                fraction * frequency as f64 * table.rate_scale() as f64
            };
            if self.phase_offset != 0.0 {
                let size = table.size() as f64;
                phase = (phase + self.phase_offset * size).rem_euclid(size);
            }
            self.oscillator = Some(waveform::Oscillator::new(phase));
        }
    }
    #[inline]
    fn amplitude(&self, elapsed: f64) -> f32 {
        let elapsed = if self.on_release {
            // Silent until the release (`release_offset` is infinite before).
            let local = elapsed - self.release_offset;
            if local.is_nan() || local < 0.0 {
                return 0.0;
            }
            local
        } else {
            elapsed
        };
        if self.decay == f64::INFINITY {
            return self.level;
        }
        if let Some(value) = self.retained_amplitude {
            return value;
        }
        if self.level == 0.0 {
            // A silent decaying mode (its decay law divides by the level).
            return 0.0;
        }
        if self.attack > 0.0 && elapsed < self.attack {
            (self.level as f64 * (elapsed / self.attack).clamp(0.0, 1.0)) as f32
        } else if elapsed >= self.decay {
            // A negative level (an inverted mode) holds its floor inverted.
            MODE_FLOOR.copysign(self.level)
        } else {
            // The decay runs on the magnitude; a negative level keeps its sign.
            (self.level as f64
                * (MODE_FLOOR as f64 / (self.level as f64).abs())
                    .powf((elapsed - self.attack) / (self.decay - self.attack))) as f32
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Lowpass(biquad::Biquad, LowpassQ);
/// The last Q a [`Lowpass`] was tuned with (its bits) and its Q term: a
/// swept filter retunes every frame with the same Q.
#[derive(Clone, Copy, Debug)]
struct LowpassQ(u64, f64);
impl LowpassQ {
    fn term(&mut self, q: f64) -> f64 {
        if self.0 != q.to_bits() {
            *self = LowpassQ(q.to_bits(), biquad::Coefficients::lowpass_q(q));
        }
        self.1
    }
}
impl Lowpass {
    fn new(frequency: f64, sample_rate: f64, q: f64) -> Self {
        let mut remembered = LowpassQ(q.to_bits(), biquad::Coefficients::lowpass_q(q));
        Self(
            biquad::Biquad::new(biquad::Coefficients::lowpass_with(
                frequency,
                sample_rate,
                remembered.term(q),
            )),
            remembered,
        )
    }
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        self.0.process(input)
    }
    fn retune(&mut self, frequency: f64, sample_rate: f64, q: f64) {
        let q_term = self.1.term(q);
        self.0
            .retune(biquad::Coefficients::lowpass_with(frequency, sample_rate, q_term));
    }
}
/// Each oscillator's slow pitch wander, an analog voice card's: per mode,
/// uniform white noise through two one-pole lowpasses at `hz`, scaled to
/// `cents` rms, stepped every [`DRIFT_FRAMES`] frames and glided between
/// steps. Seeded from the note's onset and key (a render repeats exactly;
/// every note and every oscillator wanders its own way).
#[derive(Clone, Copy, Debug)]
struct Drift {
    clock: Option<free_oscillators::Clock>,
    seed: u32,
    a: f32,
    scale: f32,
    state: [[f32; 2]; instrument::MAX_SOURCES],
    /// This frame's offset per mode (cents) and its step per frame.
    cents: [f32; instrument::MAX_SOURCES],
    step: [f32; instrument::MAX_SOURCES],
    countdown: u32,
}
const DRIFT_FRAMES: u32 = 64;
/// One walk's eleven xorshift32 steps as a linear map over GF(2), by byte:
/// `x` after eleven steps is the XOR of `DRIFT_JUMP[b][byte b of x]`.
static DRIFT_JUMP: [[u32; 256]; 4] = drift_jump();
const fn drift_jump() -> [[u32; 256]; 4] {
    let mut table = [[0u32; 256]; 4];
    let mut b = 0;
    while b < 4 {
        let mut v = 0;
        while v < 256 {
            let mut x = (v as u32) << (8 * b);
            let mut k = 0;
            while k < instrument::MAX_SOURCES {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                k += 1;
            }
            table[b][v] = x;
            v += 1;
        }
        b += 1;
    }
    table
}
impl Drift {
    fn new(cents: f64, hz: f64, sample_rate: f64, start: f64, midi: f64) -> Self {
        // One-pole coefficient at the control rate.
        let control = sample_rate / f64::from(DRIFT_FRAMES);
        let a = (1.0 - (-std::f64::consts::TAU * hz / control).exp()).clamp(1e-6, 1.0);
        // Two cascaded poles on white noise of variance 1/3:
        // var = (1/3) a^4 (1 + r^2) / (1 - r^2)^3, r = 1 - a.
        let r = 1.0 - a;
        let var = a.powi(4) * (1.0 + r * r) / (1.0 - r * r).powi(3) / 3.0;
        let mut seed = ((start * sample_rate) as u64 as u32).wrapping_mul(0x9E37_79B9)
            ^ ((midi * 64.0) as u32).wrapping_mul(0x85EB_CA6B)
            ^ 0x2545_F491;
        if seed == 0 {
            seed = 1;
        }
        let mut drift = Self {
            clock: None,
            seed,
            a: a as f32,
            scale: (cents / var.sqrt()) as f32,
            state: [[0.0; 2]; instrument::MAX_SOURCES],
            cents: [0.0; instrument::MAX_SOURCES],
            step: [0.0; instrument::MAX_SOURCES],
            countdown: 0,
        };
        // Start each walk in its stationary spread, not at zero (the card
        // was already warm before the key).
        let settle = (4.0 / a).min(20_000.0) as usize;
        drift.settle(settle);
        for i in 0..instrument::MAX_SOURCES {
            drift.cents[i] = drift.state[i][1] * drift.scale;
        }
        drift
    }
    #[inline]
    fn noise(&mut self) -> f32 {
        // xorshift32
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    fn walk(&mut self) {
        for i in 0..instrument::MAX_SOURCES {
            let w = self.noise();
            let s = &mut self.state[i];
            s[0] += self.a * (w - s[0]);
            s[1] += self.a * (s[0] - s[1]);
        }
    }
    /// `walks` × [`Self::walk`], bit for bit, faster (it runs on the audio
    /// thread at every note-on: up to 20 000 walks). The same xorshift
    /// sequence and the same float operations in the same order per source;
    /// only the dependency chains are shortened: each walk's seed is jumped
    /// eleven steps ahead by table ([`DRIFT_JUMP`]) while its eleven noises
    /// come from the ordinary steps beside it, and the poles of the eleven
    /// sources run as independent lanes.
    fn settle(&mut self, walks: usize) {
        const N: usize = instrument::MAX_SOURCES;
        let a = self.a;
        let mut s0 = [0.0f32; N];
        let mut s1 = [0.0f32; N];
        for i in 0..N {
            s0[i] = self.state[i][0];
            s1[i] = self.state[i][1];
        }
        let mut seed = self.seed;
        for _ in 0..walks {
            let mut x = seed;
            let mut w = [0.0f32; N];
            for wi in w.iter_mut() {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                *wi = (x as f32 / u32::MAX as f32) * 2.0 - 1.0;
            }
            seed = DRIFT_JUMP[0][(seed & 0xff) as usize]
                ^ DRIFT_JUMP[1][((seed >> 8) & 0xff) as usize]
                ^ DRIFT_JUMP[2][((seed >> 16) & 0xff) as usize]
                ^ DRIFT_JUMP[3][(seed >> 24) as usize];
            for i in 0..N {
                s0[i] += a * (w[i] - s0[i]);
                s1[i] += a * (s0[i] - s1[i]);
            }
        }
        self.seed = seed;
        for i in 0..N {
            self.state[i] = [s0[i], s1[i]];
        }
    }
    #[inline]
    fn advance(&mut self) {
        if self.countdown == 0 {
            if let Some(clock) = self.clock {
                self.advance_clock(clock);
            } else {
                self.walk();
                for i in 0..instrument::MAX_SOURCES {
                    let target = self.state[i][1] * self.scale;
                    self.step[i] = (target - self.cents[i]) / DRIFT_FRAMES as f32;
                }
            }
            self.countdown = DRIFT_FRAMES;
        }
        self.countdown -= 1;
        for i in 0..instrument::MAX_SOURCES {
            self.cents[i] += self.step[i];
        }
    }
}
/// How a voice without a ladder slides between keys: what `Legato` needs of
/// the note it started as, and its lowpass and level on the way.
#[derive(Clone, Copy, Debug)]
struct Slide {
    /// The key (MIDI), lowpass (Hz; a sweep's end) and Q it started with.
    key: f64,
    cutoff: f32,
    q: f64,
    seconds: f32,
    /// The lowpass's offset (octaves) and the gain: now, and where each goes
    /// at the pitch's own rate.
    octaves: [f32; 2],
    gain: [f32; 2],
    /// Frames to the lowpass's next retune.
    countdown: u32,
}
impl Slide {
    /// Head for `tone`, from a voice that started at `level`.
    fn aim(&mut self, tone: LegatoTone, level: f32) {
        self.octaves[1] = libm::log2f((tone.cutoff / self.cutoff).max(1e-6));
        self.gain[1] = if level > 0.0 { tone.level / level } else { 1.0 };
    }
}
#[derive(Clone, Copy, Debug)]
struct FilterSweep {
    from: f32,
    to: f32,
    duration: f64,
    /// The Q the lowpass is retuned with while it sweeps.
    q: f64,
    last: f32,
    retained: Option<f32>,
}
impl FilterSweep {
    fn value(&self, elapsed: f64) -> f32 {
        self.retained.unwrap_or_else(|| {
            if elapsed >= self.duration {
                self.to
            } else {
                (self.from as f64
                    * (self.to as f64 / self.from as f64)
                        .powf((elapsed / self.duration).clamp(0.0, 1.0))) as f32
            }
        })
    }
}
/// Construction data a family's voice reads beyond its modal profile. It is
/// passed once per admission and copied into the voice state.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::large_enum_variant)]
enum FamilyProfile {
    Tine(rhodes::TineProfile),
    Strings(ice::StringProfile),
    Resonator(resonator_voice::ResonatorProfile),
    Percussion(percussion_voice::PercussionProfile),
}
#[derive(Clone, Copy, Debug)]
pub struct ModalVoice {
    /// The host's instrument bus this voice plays into; it also keys the
    /// instrument scope the voice shares (see [`Route`]).
    bus: usize,
    destination: usize,
    start: f64,
    scheduled_frame: u64,
    start_offset: f64,
    sample_rate: f64,
    level: f64,
    attack: f64,
    release: f64,
    modes: [Mode; instrument::MAX_SOURCES],
    filter: Lowpass,
    pan: [f32; 2],
    volume: Target,
    pitch_bend: f64,
    fade: Option<Fade>,
    audible_fade: Option<Fade>,
    retained_envelope: Option<f32>,
    envelope_before_fade: Option<f32>,
    /// The voice's life, shared with the logical voice's ([`voice_life`]).
    life: voice_life::Life,
    /// When the release began (seconds; infinite while held).
    released_at: f64,
    clean_at: f64,
    started: bool,
    first_pull_frame: Option<u64>,
    initialized_at: Option<f64>,
    tremolo: Option<(Mode, f32, f32)>,
    notify_source_end: bool,
    source_ended: bool,
    initial_wave_clock: Option<f64>,
    filter_sweep: Option<FilterSweep>,
    /// The string's frequency-dependent loss (`InstrumentProfile::
    /// string_loss`): its lowpass, b3 and the frames to its next retune.
    loss: Option<([Lowpass; 2], f64, u32)>,
    /// Each mode's own pitch wander (`InstrumentProfile::drift`).
    drift: Option<Drift>,
    /// A legato note's pitch offset (cents): now, where it goes, and the
    /// per-sample share of the way (0: still).
    legato: [f32; 3],
    /// The glide of a voice without a ladder (`InstrumentProfile::glide`).
    slide: Option<Slide>,
    /// A strike's knock (`InstrumentProfile::knock`).
    knock: Option<Knock>,
    /// The voice plays a string from the engine's partial bank at its slot.
    string: bool,
    /// It plays the bowed section of its slot.
    bowed: bool,
    /// An analog voice's ladder and envelopes (`InstrumentProfile::synth`).
    synth: Option<synth::State>,
    /// Leakage level when the voice's wheel modes read the generator
    /// (negative: the voice is not on the generator).
    wheel_leak: f32,
    ice: Option<ice::State>,
    rhodes: Option<rhodes::State>,
    organ: Option<organ::State>,
    organ_destination: Option<usize>,
    piano: Option<piano::State>,
    /// A resonator piano note: its key-up and damper (the voice itself is
    /// the engine's resonator pool voice at this voice's slot).
    resonator: Option<resonator_voice::State>,
    /// A percussion hit: its pad, choke group and choke (the voice itself
    /// is the engine's percussion pool voice at this voice's slot).
    percussion: Option<percussion_voice::State>,
}
pub type GlassVoice = ModalVoice;
impl ModalVoice {
    #[cfg(all(test, feature = "reference"))]
    fn new(
        params: VoiceParams,
        instrument: instrument::Instrument,
        sample_rate: f64,
        current_time: f64,
    ) -> Result<Self, Error> {
        Self::construct(
            params,
            instrument.code() as usize,
            sample_rate,
            current_time,
            instrument::InstrumentProfile::new(instrument, sample_rate, params)?,
            None,
        )
    }
    /// Build a voice from its profile (parity references and tests; the
    /// engine admits through [`Self::construct_into`]).
    #[cfg(any(feature = "reference", test))]
    fn construct(
        params: VoiceParams,
        bus: usize,
        sample_rate: f64,
        current_time: f64,
        profile: instrument::InstrumentProfile,
        family: Option<FamilyProfile>,
    ) -> Result<Self, Error> {
        let mut voice = Self::idle(sample_rate);
        Self::construct_into(
            &mut voice,
            params,
            bus,
            sample_rate,
            current_time,
            &profile,
            family.as_ref(),
        )?;
        Ok(voice)
    }
    /// A silent, finished placeholder: the engine's staging storage before
    /// its first admission. Never rendered.
    fn idle(sample_rate: f64) -> Self {
        Self {
            bus: 0,
            destination: 0,
            start: 0.0,
            scheduled_frame: 0,
            start_offset: 0.0,
            sample_rate,
            level: 0.0,
            attack: 0.0,
            release: 0.0,
            modes: [Mode::EMPTY; instrument::MAX_SOURCES],
            filter: Lowpass::new(1000.0, sample_rate, 0.707),
            pan: [1.0; 2],
            volume: Target::constant(0.0),
            pitch_bend: 0.0,
            fade: None,
            audible_fade: None,
            retained_envelope: None,
            envelope_before_fade: None,
            life: voice_life::Life::Finished,
            released_at: 0.0,
            clean_at: 0.0,
            started: false,
            first_pull_frame: None,
            initialized_at: None,
            tremolo: None,
            notify_source_end: false,
            source_ended: false,
            initial_wave_clock: None,
            filter_sweep: None,
            loss: None,
            drift: None,
            legato: [0.0; 3],
            slide: None,
            knock: None,
            string: false,
            bowed: false,
            synth: None,
            wheel_leak: -1.0,
            ice: None,
            rhodes: None,
            organ: None,
            organ_destination: None,
            piano: None,
            resonator: None,
            percussion: None,
        }
    }
    /// Build a voice from its profile into `voice` (the engine's staging
    /// storage). Every timing and graph choice comes from the profile and
    /// the family data; nothing depends on which instrument the voice
    /// belongs to. The voice is written in place: admission runs on the
    /// audio thread and a voice is about 12 KiB, too large to build on its
    /// stack and move. On an error `voice` is left unspecified (the caller
    /// discards it).
    fn construct_into(
        voice: &mut Self,
        params: VoiceParams,
        bus: usize,
        sample_rate: f64,
        current_time: f64,
        profile: &instrument::InstrumentProfile,
        family: Option<&FamilyProfile>,
    ) -> Result<(), Error> {
        if ![
            params.midi,
            params.velocity,
            params.start_time,
            params.release,
            params.brightness,
            params.volume,
            params.attack,
        ]
        .into_iter()
        .all(f64::is_finite)
        {
            return Err(Error::InvalidParameter);
        }
        if params.start_time < current_time {
            return Err(Error::StartInPast);
        }
        let hz = 440.0 * 2.0_f64.powf((params.midi - 69.0) / 12.0);
        if !hz.is_finite() || !param(params.volume).is_finite() {
            return Err(Error::InvalidParameter);
        }
        let pan = param(profile.pan.unwrap_or(0.0));
        let angle = (pan + 1.0) * FRAC_PI_4;
        // Every field, written in place: the exhaustive pattern makes a
        // field added to the voice a compile error here until it is set.
        let Self {
            bus: voice_bus,
            destination,
            start,
            scheduled_frame,
            start_offset,
            sample_rate: voice_rate,
            level,
            attack,
            release,
            modes,
            filter,
            pan: voice_pan,
            volume,
            pitch_bend,
            fade,
            audible_fade,
            retained_envelope,
            envelope_before_fade,
            life,
            released_at,
            clean_at,
            started,
            first_pull_frame,
            initialized_at,
            tremolo,
            notify_source_end,
            source_ended,
            initial_wave_clock,
            filter_sweep,
            loss,
            drift,
            legato,
            slide,
            knock,
            string,
            bowed,
            synth,
            wheel_leak,
            ice,
            rhodes,
            organ,
            organ_destination,
            piano,
            resonator,
            percussion,
        } = voice;
        *voice_bus = bus;
        *destination = 0;
        *start = params.start_time;
        *scheduled_frame = source_frame(params.start_time, sample_rate);
        *start_offset =
            params.start_time * sample_rate - source_frame(params.start_time, sample_rate) as f64;
        *voice_rate = sample_rate;
        *level = profile.level;
        *attack = profile.attack;
        *release = profile.release;
        *filter = Lowpass::new(profile.cutoff, sample_rate, profile.q);
        *voice_pan = if profile.pan.is_some() {
            [angle.cos() as f32, angle.sin() as f32]
        } else {
            [1.0; 2]
        };
        *volume = Target::constant(params.volume);
        *pitch_bend = 0.0;
        *fade = None;
        *audible_fade = None;
        *retained_envelope = None;
        *envelope_before_fade = None;
        *life = voice_life::Life::Held;
        *released_at = f64::INFINITY;
        *clean_at = f64::INFINITY;
        *started = false;
        *first_pull_frame = None;
        *initialized_at = None;
        *tremolo = profile.tremolo.map(|(frequency, base, depth)| {
            (
                Mode {
                    frequency: frequency as f32,
                    ..Mode::EMPTY
                },
                base as f32,
                depth as f32,
            )
        });
        *notify_source_end = profile.notify_source_end;
        *source_ended = false;
        *initial_wave_clock = profile.initialize_at_admission.then_some(current_time);
        *organ_destination = None;
        *piano = None;
        *filter_sweep = profile.filter_sweep.map(|sweep| FilterSweep {
            from: sweep.from,
            to: sweep.to,
            duration: sweep.seconds,
            q: sweep.q,
            last: sweep.from,
            retained: None,
        });
        // At the onset the loss has removed nothing: its lowpass starts at
        // the top of the band and follows 1 / (2 pi sqrt(b3 t)) down.
        *loss = (profile.string_loss > 0.0).then(|| {
            (
                [Lowpass::new(0.45 * sample_rate, sample_rate, LOSS_Q_DB); 2],
                profile.string_loss,
                0,
            )
        });
        *string = profile.string.is_some();
        *bowed = profile.bowed.is_some();
        *synth = profile.synth.map(synth::State::new);
        *legato = [0.0; 3];
        *slide = profile.glide.map(|glide| Slide {
            key: params.midi,
            seconds: glide.seconds,
            cutoff: profile.filter_sweep.map_or(profile.cutoff as f32, |s| s.to),
            q: profile.q,
            octaves: [0.0; 2],
            gain: [1.0; 2],
            countdown: 0,
        });
        *knock = profile
            .knock
            .map(|k| Knock::new(k, sample_rate, params.start_time, params.midi));
        *drift = match profile.oscillator_clock {
            Some(clock) => Some(Drift::running(clock)),
            None => profile.drift.map(|(cents, hz)| {
                Drift::new(cents, hz, sample_rate, params.start_time, params.midi)
            }),
        };
        // The family's graph state comes from its family profile.
        *ice = None;
        *rhodes = None;
        *organ = None;
        *resonator = None;
        *percussion = None;
        match family {
            Some(FamilyProfile::Strings(profile)) => {
                *ice = Some(ice::State::new(sample_rate, profile)?);
            }
            Some(FamilyProfile::Tine(profile)) => {
                *rhodes = Some(rhodes::State::new(
                    sample_rate,
                    params,
                    current_time,
                    profile,
                )?);
            }
            Some(FamilyProfile::Resonator(profile)) => {
                *resonator = Some(resonator_voice::State::new(profile));
            }
            Some(FamilyProfile::Percussion(profile)) => {
                *percussion = Some(percussion_voice::State::new(profile));
            }
            None => {}
        }
        if let Some(voice) = profile.organ {
            let mut state = organ::State::new(sample_rate, voice)?;
            state.contacts = profile.contacts;
            *organ = Some(state);
        }
        modes.fill(Mode::EMPTY);
        for (index, spec) in profile.modes.into_iter().enumerate() {
            if profile.mode_mask & (1 << index) != 0 {
                modes[index] = Mode {
                    frequency: (hz * spec.ratio) as f32,
                    phase: 0.0,
                    level: spec.level as f32,
                    decay: spec.decay,
                    attack: spec.attack,
                    waveform: spec.waveform,
                    phase_offset: spec.phase,
                    on_release: spec.on_release,
                    tube: spec.tube,
                    release_offset: f64::INFINITY,
                    bend: Target::constant(spec.detune),
                    base_detune: spec.detune,
                    active: true,
                    stop: if profile.notify_source_end {
                        params.start_time + 9.0
                    } else {
                        f64::INFINITY
                    },
                    stop_frame: if profile.notify_source_end {
                        source_frame(params.start_time + 9.0, sample_rate)
                    } else {
                        u64::MAX
                    },
                    ..Mode::EMPTY
                };
            }
        }
        if let Some(percussion) = profile.organ.and_then(|o| o.percussion) {
            let mode = &mut modes[percussion.index];
            mode.stop = params.start_time + percussion.stop;
            mode.stop_frame = source_frame(mode.stop, sample_rate);
        }
        // A key on the tonewheel generator closes its drawbars and its
        // percussion onto the generator's wheels.
        *wheel_leak = -1.0;
        if let Some(organ_profile) = profile.organ {
            if let Some(leak) = organ_profile.wheels {
                *wheel_leak = leak;
                let click = organ_profile.click.map(|c| c.index);
                for (index, mode) in modes.iter_mut().enumerate() {
                    if mode.active && Some(index) != click {
                        if let Some(n) = organ::Wheels::wheel(f64::from(mode.frequency)) {
                            mode.wheel = n as i16;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn state(&self) -> VoiceState {
        VoiceState {
            released: self.life.released(),
            ended: self.life.finished(),
            pitch_bend: self.pitch_bend,
            mode_count: self.piano.as_ref().map_or_else(
                || self.modes.iter().filter(|m| m.active).count(),
                piano::State::source_count,
            ),
            source_ended: self.source_ended,
        }
    }
    fn envelope_level(&self, t: f64) -> f64 {
        if let Some(fade) = self.fade.filter(|fade| t >= fade.start) {
            fade.level * ((fade.end - t) / (fade.end - fade.start)).clamp(0.0, 1.0)
        } else {
            self.level * ((t - self.start) / self.attack).clamp(0.0, 1.0)
        }
    }
    fn envelope_sample(&self, t: f64) -> f32 {
        // The JS voice keeps double-precision levels for its release bookkeeping,
        // but writes each ramp endpoint through AudioParam's WebIDL float setter.
        if let Some(value) = self.retained_envelope {
            return value;
        }
        if let Some(fade) = self.audible_fade.filter(|fade| t >= fade.start) {
            if t >= fade.end {
                0.0
            } else {
                (param(fade.level) * ((fade.end - t) / (fade.end - fade.start)).clamp(0.0, 1.0))
                    as f32
            }
        } else if let Some(value) = self.envelope_before_fade {
            value
        } else {
            (param(self.level) * ((t - self.start) / self.attack).clamp(0.0, 1.0)) as f32
        }
    }
    fn end(&mut self, at: f64, duration: f64, now: f64) {
        if self.life.finished() {
            return;
        }
        let start = at.max(self.start);
        let level = self.envelope_level(start);
        self.apply_envelope(start, level, duration, now);
        for mode in &mut self.modes {
            mode.stop = start + duration + 0.02;
            mode.stop_frame = source_frame(mode.stop, self.sample_rate);
        }
        // The shared controller owns logical cleanup independently of source
        // stops. It delivers Clean; the destination cabinet remains prepared.
        self.clean_at = if self.organ.is_some()
            || self.piano.is_some()
            || self.resonator.is_some()
            || self.percussion.is_some()
        {
            f64::INFINITY
        } else {
            start + duration + 0.08
        };
    }
    fn apply_envelope(&mut self, start: f64, level: f64, duration: f64, now: f64) {
        // A release starts the key-off modes (once, at the first fade).
        let since_onset = (start - self.start).max(0.0);
        for mode in &mut self.modes {
            if mode.on_release && mode.release_offset == f64::INFINITY {
                mode.release_offset = since_onset;
            }
        }
        // New AudioParam events replace a pruned timeline. A future set event
        // leaves its previous intrinsic value in force until that event starts.
        if let Some(value) = self.retained_envelope.take() {
            self.envelope_before_fade = Some(value);
        }
        self.fade = Some(Fade {
            start,
            end: start + duration,
            level,
        });
        // JS remembers the requested fade, while AudioParam clamps each new
        // endpoint to the current time. A late release must not shorten its
        // initial level or move its original end into the future.
        self.audible_fade = Some(Fade {
            start: start.max(now),
            end: (start + duration).max(now),
            level,
        });
    }
    fn release(&mut self, at: f64, now: f64) {
        if let Some(rhodes) = &mut self.rhodes {
            if self.life.held() {
                self.life = self.life.release();
                let at = rhodes.release(at, now, self.release);
                // A raised felt leaves the tine its own ring.
                let end = if rhodes.grazing() {
                    rhodes.ring_end(at, self.release)
                } else {
                    at + self.release
                };
                for mode in &mut self.modes {
                    mode.stop = end + 0.1;
                    mode.stop_frame = source_frame(mode.stop, self.sample_rate);
                }
            }
            return;
        }
        if self.life.held() {
            self.life = self.life.release();
            self.released_at = at.max(self.start);
            if let Some(piano) = &mut self.piano {
                piano.key_up(at.max(now));
            }
            if let Some(state) = &mut self.resonator {
                // The key up is the damper, not a fade: the voice ends when
                // its modes have died and the host cleans it.
                state.key_up = source_frame(at.max(now), self.sample_rate);
                self.clean_at = f64::INFINITY;
                return;
            }
            if self.percussion.is_some() {
                // A drum hit is one-shot: the key up changes nothing; the
                // voice ends when its layers have died.
                self.clean_at = f64::INFINITY;
                return;
            }
            self.end(at, self.release, now);
        }
    }
    fn stop(&mut self, at: f64) {
        if let Some(state) = &mut self.percussion {
            // Withdrawn before its onset: it is never struck, so it never
            // sounds and chokes nothing.
            if !state.struck && source_frame(at, self.sample_rate) < self.scheduled_frame {
                state.withdrawn = true;
            }
        }
        if let Some(rhodes) = &mut self.rhodes {
            if !rhodes.stopped && !self.life.finished() {
                self.life = self.life.release();
                rhodes.stop(at);
                for mode in &mut self.modes {
                    mode.stop = at + 0.008;
                    mode.stop_frame = source_frame(mode.stop, self.sample_rate);
                }
            }
            return;
        }
        self.life = self.life.release();
        self.released_at = self.released_at.min(at.max(self.start));
        self.end(at, STOP_SECONDS, at);
    }
    fn pitch_bend(&mut self, semitones: f64, frame: u64, sample_rate: f64) {
        if self.life.held()
            || self
                .rhodes
                .as_ref()
                .is_some_and(|s| !s.stopped && !self.life.finished())
        {
            self.pitch_bend = semitones.clamp(-2.0, 2.0);
            for (index, mode) in self.modes.iter_mut().enumerate() {
                if mode.active {
                    // A tine voice bends its tones (and its tonebar), not
                    // its hammer.
                    if self.rhodes.is_some() && index == 4 {
                        continue;
                    }
                    if (self.ice.is_some() && index == 8)
                        || self.organ.is_some_and(|o| o.is_click(index))
                    {
                        mode.bend.set_k(
                            mode.base_detune + self.pitch_bend * 100.0,
                            frame,
                            0.025,
                            sample_rate,
                        );
                        continue;
                    }
                    mode.bend.set(
                        mode.base_detune + self.pitch_bend * 100.0,
                        frame,
                        0.025,
                        sample_rate,
                    );
                    mode.bend_a_rate = true;
                }
            }
        }
    }
    fn volume(&mut self, value: f64, frame: u64, sample_rate: f64) {
        if !self.life.finished() {
            self.volume.set(value, frame, 0.03, sample_rate);
        }
    }
    fn resume_ramps(&mut self, previous_frame: u64, frame: u64, sample_rate: f64) {
        if previous_frame == 0 || self.life.finished() {
            return;
        }
        let previous_time = (previous_frame - 1) as f64 / sample_rate;
        let now = frame as f64 / sample_rate;
        let prune_delay = 1.5 * AUTOMATION_QUANTUM as f64 / sample_rate;
        // HandleAllEventsInThePast removes a ramp when its final event is more
        // than 1.5 quanta old, preserving the last computed intrinsic value.
        // An unpulled suspension batch can cross that endpoint before it was
        // rendered. This audible retention is separate from logical fades.
        let end = self
            .audible_fade
            .map_or(self.start + self.attack, |fade| fade.end);
        if previous_time < end && end + prune_delay < now {
            self.retained_envelope = Some(self.envelope_sample(previous_time));
        }
        for mode in &mut self.modes {
            let end = self.start + mode.decay;
            if mode.active
                && !mode.on_release
                && previous_time >= self.start
                && previous_time < end
                && end + prune_delay < now
            {
                mode.retained_amplitude = Some(mode.amplitude(previous_time - self.start));
            }
        }
        if let Some(sweep) = &mut self.filter_sweep {
            let end = self.start + sweep.duration;
            if previous_time < end && end + prune_delay < now {
                sweep.retained = Some(sweep.value(previous_time - self.start));
            }
        }
    }
    #[inline]
    fn sample_piano(
        &mut self,
        bank: &piano::Bank,
        frame: u64,
        rate: f64,
    ) -> Result<[f32; 2], Error> {
        if self.life.finished() {
            return Ok([0.0; 2]);
        }
        if frame as f64 / rate >= self.clean_at {
            self.life = self.life.finish();
            return Ok([0.0; 2]);
        }
        let envelope = self.envelope_sample(frame as f64 / rate);
        let volume = self.volume.value(frame, rate);
        let state = self.piano.as_mut().ok_or(Error::InvalidParameter)?;
        let sample = state.sample(bank, &mut self.modes)?;
        self.source_ended = state.ended();
        Ok([sample[0] * envelope * volume, sample[1] * envelope * volume])
    }
    fn sample_tine(
        &mut self,
        tables: rhodes::Tables<'_>,
        delay: &mut rhodes::Delay,
        scope: &dyn scope::Read,
        noise: Option<&[f32]>,
        frame: u64,
        rate: f64,
    ) -> Option<[f32; 2]> {
        let time = frame as f64 / rate;
        if time >= self.clean_at {
            self.life = self.life.finish();
        }
        if self.life.finished() {
            return None;
        }
        let tine = self.rhodes.as_mut().expect("tine voice");
        let sample = tables.render(
            delay,
            tine,
            frame,
            &mut self.modes,
            scope,
            self.volume.value(frame, rate),
            noise,
        );
        if tine.silent() {
            for mode in &mut self.modes {
                if mode.stop_frame > frame {
                    mode.stop_frame = frame;
                    mode.stop = time;
                }
            }
        }
        if tine.rung_out(time) {
            self.source_ended = true;
        }
        Some(sample)
    }
    fn fold_gain(&self, newer: &ModalVoice, time: f64) -> Option<f32> {
        let old = self.resonator.as_ref()?;
        let new = newer.resonator.as_ref()?;
        if old.stopped
            || new.stopped
            || self.life.finished()
            || newer.life.finished()
            || new.bend != old.bend
        {
            return None;
        }
        let old_gain = self.envelope_sample(time) * self.volume.current() * old.touch.gain;
        let new_gain = newer.envelope_sample(time) * newer.volume.current() * new.touch.gain;
        (new_gain > 0.0 && old_gain.is_finite()).then(|| old_gain / new_gain)
    }
    /// A resonator note's next frame from its pool voice (`index` is this
    /// voice's slot), or `None` once it has finished. The key up lands the
    /// damper at its frame; a controller's source stop silences the voice;
    /// the source has ended once the voice is silent or a stop fade is over.
    #[inline]
    fn sample_resonator(
        &mut self,
        slot: &mut resonator_voice::Slot,
        frame: u64,
        rate: f64,
        sustain: bool,
        render_end: u64,
    ) -> Option<[f32; 2]> {
        if self.life.finished() {
            return None;
        }
        let time = frame as f64 / rate;
        if time >= self.clean_at {
            self.life = self.life.finish();
            return None;
        }
        if frame < self.scheduled_frame {
            return Some([0.0; 2]);
        }
        let state = self.resonator.as_mut()?;
        if !state.stopped && frame >= self.modes[0].stop_frame {
            slot.stop();
            state.stopped = true;
            state.stopped_now = true;
        }
        // A restruck string's own key up is not its damper's: the strike
        // that took it over lands it. With the sustain pedal down every
        // damper is off the strings: it lands when the pedal comes up.
        if !state.landed && frame >= state.key_up && state.follows == 0 && !sustain {
            slot.release(state.damper, state.lift);
            state.landed = true;
            state.landed_now = true;
        }
        // The bend, at control rate, from the source's detune (cents).
        if frame.is_multiple_of(resonator_voice::BEND_FRAMES) {
            let semitones = self.modes[0].bend.value(frame, rate) / 100.0;
            if semitones != state.bend {
                state.bend = semitones;
                slot.bend(semitones);
            }
        }
        // How far the pool may render this voice ahead (exclusive): to the
        // first frame at which anything may change it. The next bend point
        // (a fold lands at the end of one, so a voice that may fold renders
        // a bend point's frame alone), its stop, its damper landing, the
        // host's next commands (`render_end`); a restruck string follows its
        // leader's landing frame by frame.
        let mut end = (frame / resonator_voice::BEND_FRAMES + 1) * resonator_voice::BEND_FRAMES;
        end = end.min(render_end);
        if !state.stopped {
            end = end.min(self.modes[0].stop_frame);
        }
        if !state.landed && state.follows == 0 && !sustain && state.key_up > frame {
            end = end.min(state.key_up);
        }
        if state.follows != 0 || (state.leads && frame.is_multiple_of(resonator_voice::BEND_FRAMES)) {
            end = frame + 1;
        }
        let sample = slot.frame(frame, end);
        let touch = state.touch.sample(slot, frame, self.scheduled_frame, rate);
        let envelope = self.envelope_sample(time) * touch;
        let volume = self.volume.value(frame, rate);
        let faded = self.audible_fade.is_some_and(|fade| time >= fade.end);
        self.source_ended = faded || !slot.is_active();
        Some([sample[0] * envelope * volume, sample[1] * envelope * volume])
    }
    /// A percussion hit's next frame from its pool voice (`index` is this
    /// voice's slot), or `None` once it has finished. A later hit's choke
    /// lands at its frame; a controller's source stop silences the voice;
    /// the source has ended once the voice is silent or a stop fade is over.
    #[inline]
    fn sample_percussion(
        &mut self,
        source: &mut percussion::PercussionVoice,
        bank: Option<&piano::Bank>,
        frame: u64,
        rate: f64,
    ) -> Option<[f32; 2]> {
        if self.life.finished() {
            return None;
        }
        let time = frame as f64 / rate;
        if time >= self.clean_at {
            self.life = self.life.finish();
            return None;
        }
        if self.percussion.is_some_and(|s| s.withdrawn) {
            self.life = self.life.finish();
            self.source_ended = true;
            return None;
        }
        if frame < self.scheduled_frame {
            return Some([0.0; 2]);
        }
        let state = self.percussion.as_mut()?;
        if !state.stopped && frame >= self.modes[0].stop_frame {
            source.stop();
            state.stopped = true;
        }
        if !state.choked && frame >= state.choke_at {
            source.choke();
            state.choked = true;
        }
        let pcm = state.sample.and_then(|token| bank?.get_token(token));
        let sample = source.next_frame_with(pcm);
        let envelope = self.envelope_sample(time);
        let volume = self.volume.value(frame, rate);
        let faded = self.audible_fade.is_some_and(|fade| time >= fade.end);
        self.source_ended = faded || !source.is_active();
        Some([sample[0] * envelope * volume, sample[1] * envelope * volume])
    }
    #[allow(clippy::too_many_arguments)]
    fn sample(
        &mut self,
        frame: u64,
        sample_rate: f64,
        waveforms: Option<&WaveBank>,
        ice_bank: Option<(&ice::Bank, &[f32])>,
        tape: Option<&dyn scope::Read>,
        organ_click: Option<&[f32]>,
        drawbars: Option<&[f32; chain::drawbars::BARS]>,
        tube_closing: f32,
        wheels: Option<(&[f32; organ::WHEELS], &[f32; organ::WHEELS])>,
        string: Option<&mut partials::Bank>,
        section: Option<&mut bowed::Section>,
    ) -> [f32; 2] {
        if self.life.finished() {
            return [0.0; 2];
        }
        let time = frame as f64 / sample_rate;
        // How closed the tubes' discs are on this frame (0 open, 1 closed)
        // times the depth: each tube mode is scaled by 1 - tube * this.
        let initialized_at = self.initialized_at.or(self.initial_wave_clock);
        let volume = self.volume.value(frame, sample_rate);
        let scheduled_frame = self.scheduled_frame;
        if frame < scheduled_frame {
            return [0.0; 2];
        }
        if time >= self.clean_at {
            self.life = self.life.finish();
            return [0.0; 2];
        }
        // Source completion is an observation for the control host. It must
        // deliver the original onended -> clean operation; observing this flag
        // does not disconnect the graph or silently end the logical voice.
        if self.notify_source_end && frame >= self.modes[0].stop_frame {
            self.source_ended = true;
        }
        let start_offset = self.start_offset;
        let first_pull_frame = *self.first_pull_frame.get_or_insert(frame);
        // OscillatorHandler skips one output sample when the rounded scheduling
        // frame lies just before the true onset. This also applies when the
        // scheduled source's first pull follows an observed suspension gap.
        let onset_frame = first_pull_frame + u64::from(start_offset > 0.0);
        if frame < onset_frame {
            if let Some((lfo, _, _)) = &mut self.tremolo {
                let initial = initialized_at.is_some_and(|at| {
                    at >= (frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM) as f64 / sample_rate
                });
                lfo.initialize_phase(start_offset, lfo.frequency, sample_rate, initial, None);
            }
            for (index, mode) in self.modes.iter_mut().enumerate() {
                if self.organ.is_some_and(|o| o.is_click(index)) {
                    continue;
                }
                if mode.active && mode.connected {
                    let quantum = frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM;
                    // OscillatorHandler commits its fractional phase before a
                    // positive offset consumes the final sample of this pull.
                    // Capture the parameter rate before value() can converge a
                    // target. A later quantum's detune cannot remake this choice.
                    let sample_accurate = mode.bend.audio_rate(quantum, sample_rate)
                        || (self.ice.is_some() && mode.waveform.is_some())
                        || initialized_at.is_some_and(|at| at >= quantum as f64 / sample_rate);
                    let detune = mode.bend.value(quantum, sample_rate);
                    let frequency = (mode.frequency * (detune / 1200.0).exp2())
                        .clamp(-(sample_rate as f32) / 2.0, (sample_rate as f32) / 2.0);
                    mode.initialize_phase(
                        start_offset,
                        frequency,
                        sample_rate,
                        sample_accurate,
                        mode.waveform
                            .map(|shape| waveforms.expect("prepared waveform bank").table(shape)),
                    );
                }
            }
            return [0.0; 2];
        }
        let elapsed = time - self.start;
        let inverse_rate = (1.0 / sample_rate) as f32;
        let tape_modulator = self.ice.as_ref().and_then(ice::State::tape);
        let mut sum = 0.0_f32;
        let mut source_samples = [0.0; instrument::MAX_SOURCES];
        if let Some(drift) = &mut self.drift {
            drift.advance();
        }
        if self.legato[2] > 0.0 {
            self.legato[0] += (self.legato[1] - self.legato[0]) * self.legato[2];
        }
        for (index, mode) in self.modes.iter_mut().enumerate() {
            if !mode.active || !mode.connected {
                continue;
            }
            if let Some(ice) = &mut self.ice {
                if index == 8 {
                    mode.ended = frame >= mode.stop_frame;
                    source_samples[index] = ice.noise(
                        ice_bank.expect("prepared Ice bank").1,
                        frame,
                        start_offset,
                        mode.bend.value_k(frame / 128 * 128, sample_rate),
                        !mode.ended,
                    );
                    continue;
                }
            }
            if let Some(organ) = &mut self.organ {
                if organ.is_click(index) {
                    mode.ended |= frame >= mode.stop_frame;
                    sum += organ.click(
                        organ_click.expect("prepared Organ click"),
                        frame,
                        start_offset,
                        mode.bend.value_k(frame / 128 * 128, sample_rate),
                        !mode.ended,
                    );
                    continue;
                }
            }
            if !self.started || frame.is_multiple_of(AUTOMATION_QUANTUM) {
                // frequency.value and detune.value=0 insert SetValue events at
                // the original logical construction clock. Their current-quantum
                // a-rate path survives a later physical Construct/promotion.
                let initial = initialized_at.is_some_and(|at| {
                    at >= (frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM) as f64 / sample_rate
                });
                mode.frequency_a_rate = initial;
                mode.bend_a_rate = mode.bend.audio_rate(frame, sample_rate)
                    || initial
                    || (self.ice.is_some() && index < 8);
            }
            if !self.started {
                mode.onset_bend_a_rate = mode.bend_a_rate;
            }
            // A source consumes detune from index zero in its initial partial
            // quantum. Each source retains its own event and rate state.
            let parameter_frame = if mode.onset_bend_a_rate
                && frame / AUTOMATION_QUANTUM == first_pull_frame / AUTOMATION_QUANTUM
            {
                frame - onset_frame % AUTOMATION_QUANTUM
            } else {
                frame
            };
            let mut detune = mode.bend.value(parameter_frame, sample_rate);
            if let Some(drift) = &self.drift {
                detune += drift.cents[index];
            }
            detune += self.legato[0];
            if let Some(modulator) = tape_modulator.filter(|_| index < 8) {
                detune += tape
                    .expect("prepared tape motion")
                    .at(modulator, parameter_frame);
            }
            // Platform exp2f changes Ice's continuously modulated pitch by an
            // ulp. Keep the original float32 operation order on both targets.
            if mode.scale_for != (detune.to_bits(), mode.bend_a_rate) {
                mode.scale_for = (detune.to_bits(), mode.bend_a_rate);
                mode.scale = if mode.bend_a_rate {
                    libm::exp2f(detune * (1.0_f32 / 1200.0))
                } else {
                    libm::exp2f(detune / 1200.0)
                };
            }
            let scale = mode.scale;
            let frequency = (mode.frequency * scale)
                .clamp(-(sample_rate as f32) / 2.0, (sample_rate as f32) / 2.0);
            if !self.started {
                // A rounded positive onset offset can consume the last sample
                // of its first pull without producing any output. Preserve that
                // pull's initialization phase decision across the next quantum;
                // current-quantum parameter arithmetic above remains separate.
                let initial_pull_a_rate = initialized_at.is_some_and(|at| {
                    at >= (first_pull_frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM) as f64
                        / sample_rate
                });
                mode.initialize_phase(
                    start_offset,
                    frequency,
                    sample_rate,
                    mode.bend_a_rate || initial_pull_a_rate,
                    mode.waveform
                        .map(|shape| waveforms.expect("prepared waveform bank").table(shape)),
                );
            }
            if frame >= mode.stop_frame {
                mode.ended = true;
            }
            if let Some(shape) = mode.waveform {
                let table = waveforms.expect("prepared waveform bank").table(shape);
                let increment = if mode.bend_a_rate && !mode.frequency_a_rate {
                    (table.rate_scale() * mode.frequency) * scale
                } else {
                    frequency * table.rate_scale()
                };
                let oscillator = mode.oscillator.as_mut().expect("initialized source phase");
                let signal = oscillator.next_with_increment(
                    table,
                    frame,
                    frequency,
                    increment,
                    mode.bend_a_rate || mode.frequency_a_rate,
                );
                mode.phase = oscillator.phase() / table.size() as f64;
                // On the generator the key hears the wheel (and its
                // leakage), not an oscillator of its own.
                let signal = match wheels.filter(|_| mode.wheel >= 0) {
                    Some(w) => {
                        let n = mode.wheel as usize;
                        w.0[n] + self.wheel_leak * w.1[n]
                    }
                    None => signal,
                };
                if !mode.ended {
                    let mut value = signal * mode.amplitude(elapsed);
                    if mode.tube > 0.0 {
                        value *= 1.0 - mode.tube * tube_closing;
                    }
                    if let (Some(levels), Some(organ)) = (drawbars, &self.organ) {
                        if organ.is_drawbar(index) {
                            value *= levels[index];
                        }
                    }
                    if let Some(contacts) = self.organ.as_ref().and_then(|o| o.contacts) {
                        value *=
                            contacts.gate(index, elapsed as f32, (time - self.released_at) as f32);
                    }
                    if self.ice.is_some() {
                        source_samples[index] = value;
                    } else {
                        sum += value;
                    }
                }
            } else {
                if !mode.ended {
                    let mut value = (TAU * mode.phase).sin() as f32 * mode.amplitude(elapsed);
                    if mode.tube > 0.0 {
                        value *= 1.0 - mode.tube * tube_closing;
                    }
                    if let (Some(levels), Some(organ)) = (drawbars, &self.organ) {
                        if organ.is_drawbar(index) {
                            value *= levels[index];
                        }
                    }
                    if let Some(contacts) = self.organ.as_ref().and_then(|o| o.contacts) {
                        value *=
                            contacts.gate(index, elapsed as f32, (time - self.released_at) as f32);
                    }
                    sum += value;
                }
                let increment = if mode.bend_a_rate && !mode.frequency_a_rate {
                    (mode.frequency * inverse_rate) * scale
                } else {
                    frequency * inverse_rate
                };
                mode.phase = (mode.phase + increment as f64).fract();
            }
        }
        if let Some(ice) = &self.ice {
            sum = ice.mix(&source_samples, elapsed);
        }
        self.started = true;
        // A slide moves the lowpass from where its sweep has it.
        let gliding = self.slide.is_some() && self.legato[2] > 0.0;
        if let Some(sweep) = &mut self.filter_sweep {
            let frequency = sweep.value(elapsed);
            if frequency != sweep.last {
                if !gliding {
                    self.filter.retune(frequency as f64, sample_rate, sweep.q);
                }
                sweep.last = frequency;
            }
        }
        if let Some(slide) = self.slide.as_mut().filter(|_| gliding) {
            let share = self.legato[2];
            slide.octaves[0] += (slide.octaves[1] - slide.octaves[0]) * share;
            slide.gain[0] += (slide.gain[1] - slide.gain[0]) * share;
            if slide.countdown == 0 {
                let base = self.filter_sweep.as_ref().map_or(slide.cutoff, |s| s.last);
                let hz = (base * libm::exp2f(slide.octaves[0])).clamp(10.0, 24000.0);
                self.filter.retune(f64::from(hz), sample_rate, slide.q);
                slide.countdown = synth::CONTROL_FRAMES;
            }
            slide.countdown -= 1;
        }
        if let Some(knock) = &mut self.knock {
            sum += knock.next();
        }
        if let Some(bank) = string.filter(|_| self.string) {
            if self.released_at.is_finite() {
                bank.release(self.released_at);
            }
            bank.set_bend(self.pitch_bend as f32);
            sum += bank.sample(time);
        }
        // A bowed section: its mid joins the modes; its side (the two
        // bodies' difference, the section's width) is added after the pan.
        let mut side = 0.0f32;
        if let Some(section) = section.filter(|_| self.bowed) {
            if self.released_at.is_finite() {
                section.release(self.released_at);
            }
            section.set_bend(self.pitch_bend as f32);
            let (m, sd) = section.sample(time);
            sum += m;
            side = sd;
        }
        if let Some(state) = &mut self.synth {
            let since = if self.released_at.is_finite() {
                time - self.released_at
            } else {
                -1.0
            };
            sum = state.process(f64::from(sum), elapsed, since, sample_rate) as f32;
        }
        let mut filtered = self.filter.process(sum);
        if let Some((lowpass, b3, countdown)) = &mut self.loss {
            // Four real poles (two Q 0.5 sections) at sqrt(2) fc: a
            // partial at f well under fc is down 8.7 (f / fc)^2 dB, which
            // at fc = 1 / (2 pi sqrt(b3 t)) is the string's
            // 8.686 b3 (2 pi f)^2 t. Above fc the sections fall short of
            // the law's Gaussian (by then the partial is 25 dB down or
            // more). Retuned every 32 frames (fc moves as 1 / sqrt(t)).
            if *countdown == 0 {
                let t = elapsed.max(1e-4);
                let fc =
                    (std::f64::consts::SQRT_2 / (TAU * (*b3 * t).sqrt())).min(0.45 * sample_rate);
                for section in lowpass.iter_mut() {
                    section.retune(fc, sample_rate, LOSS_Q_DB);
                }
                *countdown = 32;
            }
            *countdown -= 1;
            for section in lowpass.iter_mut() {
                filtered = section.process(filtered);
            }
        }
        if let Some(ice) = &mut self.ice {
            filtered = ice.process(filtered, elapsed, ice_bank.expect("prepared Ice bank").0);
        }
        if let Some((lfo, base, depth)) = &mut self.tremolo {
            let initial = initialized_at.is_some_and(|at| {
                at >= (first_pull_frame / AUTOMATION_QUANTUM * AUTOMATION_QUANTUM) as f64
                    / sample_rate
            });
            lfo.initialize_phase(start_offset, lfo.frequency, sample_rate, initial, None);
            let modulation = (TAU * lfo.phase).sin() as f32 * *depth;
            filtered *= *base + modulation;
            lfo.phase = (lfo.phase + (lfo.frequency * inverse_rate) as f64).fract();
        }
        if let Some(slide) = self.slide.as_ref().filter(|_| gliding) {
            filtered *= slide.gain[0];
        }
        // Match AudioNode float32 boundaries, including panner -> envelope -> volume.
        let envelope = self.envelope_sample(time);
        [
            (filtered * self.pan[0] + side) * envelope * volume,
            (filtered * self.pan[1] - side) * envelope * volume,
        ]
    }
}

/// A strike's knock: white noise through a broad band (a one-pole
/// low-pass at `hz`, less a one-pole low-pass at KNOCK_FLOOR Hz: flat
/// between, 6 dB an octave outside), falling by 1/e every `decay` s from
/// the voice's first sample; seeded from the note so a render repeats.
#[derive(Clone, Copy, Debug)]
struct Knock {
    level: f32,
    a: f32,
    floor: f32,
    fall: f32,
    s: [f32; 2],
    seed: u32,
}
/// The knock's lower corner (Hz).
const KNOCK_FLOOR: f64 = 400.0;
impl Knock {
    fn new(k: [f32; 3], sample_rate: f64, start: f64, midi: f64) -> Self {
        let [level, hz, decay] = k;
        let mut seed = ((start * sample_rate) as u64 as u32).wrapping_mul(0x9E37_79B9)
            ^ ((midi * 64.0) as u32).wrapping_mul(0x85EB_CA6B)
            ^ 0xBB67_AE85;
        if seed == 0 {
            seed = 1;
        }
        Self {
            level,
            a: (1.0 - (-TAU * f64::from(hz) / sample_rate).exp()) as f32,
            floor: (1.0 - (-TAU * KNOCK_FLOOR / sample_rate).exp()) as f32,
            fall: (-1.0 / (f64::from(decay).max(1e-4) * sample_rate)).exp() as f32,
            s: [0.0; 2],
            seed,
        }
    }
    #[inline]
    fn next(&mut self) -> f32 {
        if self.level < 1e-7 {
            return 0.0;
        }
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        let white = 2.0 * (x as f32 / u32::MAX as f32) - 1.0;
        self.s[0] += self.a * (white - self.s[0]);
        self.s[1] += self.floor * (self.s[0] - self.s[1]);
        let out = (self.s[0] - self.s[1]) * self.level;
        self.level *= self.fall;
        out
    }
}

type VoiceSlot = Option<(VoiceId, GlassVoice)>;
// A one-voice engine is also the allocation-free validation probe used by
// pending-source promotion. Larger engines prepare their fixed slots on the
// heap so graph size cannot exhaust a callback owner or test thread's stack.
// Each storage also holds one spare slot (`inline[1]`), outside the `N` it
// derefs to: admission builds a voice there in place, never on the audio
// thread's stack, and copies it into its slot.
struct FixedStorage<T, const N: usize> {
    inline: [T; 2],
    heap: Option<Box<[T]>>,
}
impl<T: Default, const N: usize> FixedStorage<T, N> {
    fn new() -> Self {
        let heap = if N > 1 {
            let mut slots = Vec::with_capacity(N);
            slots.resize_with(N, T::default);
            Some(slots.into_boxed_slice())
        } else {
            None
        };
        Self {
            inline: [T::default(), T::default()],
            heap,
        }
    }
}
impl<T, const N: usize> FixedStorage<T, N> {
    fn spare(&self) -> &T {
        &self.inline[1]
    }
    fn spare_mut(&mut self) -> &mut T {
        &mut self.inline[1]
    }
    /// The `N` slots and the spare, borrowed together.
    fn slots_and_spare(&mut self) -> (&mut [T], &mut T) {
        let (inline, spare) = self.inline.split_at_mut(1);
        let slots = match &mut self.heap {
            Some(heap) => &mut heap[..],
            None => &mut inline[..N],
        };
        (slots, &mut spare[0])
    }
}
impl<T, const N: usize> std::ops::Deref for FixedStorage<T, N> {
    type Target = [T];
    fn deref(&self) -> &Self::Target {
        match &self.heap {
            Some(heap) => heap,
            None => &self.inline[..N],
        }
    }
}
impl<T, const N: usize> std::ops::DerefMut for FixedStorage<T, N> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match &mut self.heap {
            Some(heap) => heap,
            None => &mut self.inline[..N],
        }
    }
}
/// Fixed-capacity renderer. Event scheduling and voice-stealing policy belong to
/// the shared application/music layer; capacity exhaustion is explicit here.
/// One bus's vibraphone motor shaft, handed over from its chain's per-bar
/// `motor` block once per block (`InstrumentEngine::set_bus_motor`) and
/// turned on frame by frame from there.
#[derive(Clone, Copy, Debug)]
pub struct BusMotor {
    active: bool,
    /// The shaft's turn (0..1), its speed (Hz) and the depth.
    phase: f64,
    speed: f64,
    depth: f32,
}
impl BusMotor {
    const OFF: Self = Self {
        active: false,
        phase: 0.0,
        speed: 0.0,
        depth: 0.0,
    };
    /// `depth` times how closed the disc is: 0 open (the tube sounds),
    /// 1 closed, `(1 - cos 2 pi turn) / 2`.
    #[inline]
    fn closing(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        self.depth * (0.5 - 0.5 * (std::f64::consts::TAU * self.phase).cos()) as f32
    }
}

/// A worker's result for one original voice pull. A source which has ended
/// can omit its connection entirely. The bridge also observes life on this frame.
#[derive(Clone, Copy, Debug, Default)]
struct CachedVoiceFrame {
    sample: Option<[f32; 2]>,
    alive: bool,
    error: Option<Error>,
}

/// Minimal per-voice feedback for the renderer at a block boundary.
#[derive(Clone, Copy, Debug)]
pub struct VoiceActivity {
    pub source_ended: bool,
    pub ended: bool,
    pub rhodes_output: Option<f32>,
}

pub struct InstrumentEngine<const VOICES: usize> {
    sample_rate: f64,
    frame: u64,
    // Fixed capacity, allocated once during preparation. Larger voice graphs
    // must not create multi-megabyte array temporaries on host/test stacks.
    voices: FixedStorage<VoiceSlot, VOICES>,
    voice_order: FixedStorage<usize, VOICES>,
    voice_order_len: usize,
    waveforms: Option<WaveBank>,
    ice_bank: Option<ice::Bank>,
    rhodes_bank: Option<rhodes::Bank>,
    /// Next frame at which a released Reed 71 II may meet the hammer.
    reed_due: u64,
    /// Instrument-scope modulation, one per instrument bus that has played a
    /// tine or string voice on this engine (`Route::bus`). The storage is
    /// allocated with the first tine or string bank (preparation), so
    /// engines without those families (and their admission) never allocate it.
    scopes: Option<Box<Scopes>>,
    /// Noise bursts a host bound to instrument buses (`rebind_bus`), read
    /// by the tine and string voices on those buses instead of their bank's
    /// burst. Allocated with the scope storage.
    bursts: Option<Box<Bursts>>,
    organ_bank: Option<organ::Bank>,
    /// Live drawbar (busbar) levels per instrument bus, for the tonewheel
    /// voices there (`set_bus_drawbars`); allocated with the Organ bank.
    drawbars: Option<Box<[BusDrawbars; instrument::BUSES]>>,
    /// One string partial bank per voice slot (`prepare_partial_voices`).
    partials: Option<partials::Pool>,
    /// One bowed section per voice slot (`prepare_bowed_voices`).
    bowed: Option<bowed::Pool>,
    /// The tonewheel generator (prepared with the Organ bank).
    wheels: Option<Box<organ::Wheels>>,
    /// A voice played from the generator on the last frame.
    wheels_busy: bool,
    /// Each instrument bus's vibraphone motor shaft (`set_bus_motor`).
    motors: [BusMotor; instrument::BUSES],
    organ_destinations: Option<organ::Destinations>,
    /// The instrument bus the Organ cabinets play into.
    cabinet_bus: usize,
    routing_destinations: usize,
    piano_bank: Option<piano::Bank>,
    /// One resonator piano voice per voice slot (`prepare_resonator_voices`).
    resonators: Option<resonator_voice::Pool>,
    /// The first frame the host may change anything at again (its next
    /// commands; [`Self::set_render_end`]): resonator voices render ahead in
    /// blocks up to it. At or before the frame now: one frame at a time.
    render_end: u64,
    /// One percussion voice per voice slot (`prepare_percussion_voices`).
    percussion: Option<percussion_voice::Pool>,
    /// The resonator pianos' open strings, one bank per bridge (track):
    /// allocated with the resonator pool.
    open_strings: Option<Vec<open_strings::Bank>>,
    /// The sustain pedal (`set_sustain`): every damper off the strings.
    sustain: bool,
    /// This frame's resonator voices whose damper landed (or source
    /// stopped): the restruck strings that follow them land too.
    landed: [(u32, bool); 16],
    landed_count: usize,
}
type Scopes = [Option<(ScopeFamily, scope::Scope)>; instrument::BUSES];
/// One bus's live drawbar levels: where they head and where they are.
#[derive(Clone, Copy, Debug)]
struct BusDrawbars {
    active: bool,
    target: [f32; chain::drawbars::BARS],
    value: [f32; chain::drawbars::BARS],
}
impl BusDrawbars {
    const OFF: Self = Self {
        active: false,
        target: [1.0; chain::drawbars::BARS],
        value: [1.0; chain::drawbars::BARS],
    };
}
/// The glide of live drawbar levels (seconds, one-pole).
pub const DRAWBAR_GLIDE_SECONDS: f64 = 0.01;
type Bursts = [Option<blocks::PreparedBurst>; instrument::BUSES];
/// Which family's rule advances an instrument scope and which sine table it
/// reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeFamily {
    /// Advances while any of its tine voices is unfinished; the tine bank's
    /// sine table.
    Tine,
    /// Advances while one of its string voices is past its onset quantum with
    /// a tone source still connected; the shared sine table.
    Strings,
}
/// Where a started voice plays. `destination` is the routing destination
/// (a track, or the backing destination) and must be below
/// `routing_destinations()`; `bus` is the host's instrument bus id (below
/// `instrument::BUSES`), which `render_routed` reports with every sample and
/// which also keys the instrument scope a tine or string voice shares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Route {
    pub destination: usize,
    pub bus: usize,
}
struct WaveBank {
    sine: waveform::WaveTable,
    square: waveform::WaveTable,
    saw: waveform::WaveTable,
    triangle: waveform::WaveTable,
}
impl WaveBank {
    fn new(rate: f64) -> Result<Self, Error> {
        use waveform::{WaveTable as T, Waveform as W};
        Ok(Self {
            sine: T::new(W::Sine, rate)?,
            square: T::new(W::Square, rate)?,
            saw: T::new(W::Sawtooth, rate)?,
            triangle: T::new(W::Triangle, rate)?,
        })
    }
    fn table(&self, shape: waveform::Waveform) -> &waveform::WaveTable {
        match shape {
            waveform::Waveform::Sine => &self.sine,
            waveform::Waveform::Square => &self.square,
            waveform::Waveform::Sawtooth => &self.saw,
            waveform::Waveform::Triangle => &self.triangle,
        }
    }
}
pub type GlassEngine<const VOICES: usize> = InstrumentEngine<VOICES>;
impl<const VOICES: usize> InstrumentEngine<VOICES> {
    /// [`Self::new`] built straight into a box, for a host that keeps its
    /// engine on the heap (an engine is about 33 KiB, its inline slots kept
    /// for the allocation-free one-voice probe): the engine's construction
    /// then stays in this frame instead of passing by value through the
    /// host's own preparation.
    pub fn boxed(sample_rate: f64) -> Result<Box<Self>, Error> {
        Ok(Box::new(Self::new(sample_rate)?))
    }
    pub fn new(sample_rate: f64) -> Result<Self, Error> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(Error::InvalidSampleRate);
        }
        let mut voices = FixedStorage::new();
        // Admission's staging slot holds a voice from the start, so the
        // audio thread only ever overwrites it in place.
        *voices.spare_mut() = Some((VoiceId(0), ModalVoice::idle(sample_rate)));
        Ok(Self {
            sample_rate,
            frame: 0,
            voices,
            voice_order: FixedStorage::new(),
            voice_order_len: 0,
            waveforms: None,
            ice_bank: None,
            rhodes_bank: None,
            reed_due: u64::MAX,
            scopes: None,
            bursts: None,
            organ_bank: None,
            drawbars: None,
            motors: [BusMotor::OFF; instrument::BUSES],
            wheels: None,
            wheels_busy: false,
            partials: None,
            bowed: None,
            organ_destinations: None,
            cabinet_bus: 0,
            routing_destinations: 1,
            piano_bank: None,
            resonators: None,
            render_end: 0,
            percussion: None,
            open_strings: None,
            sustain: false,
            landed: [(0, false); 16],
            landed_count: 0,
        })
    }
    /// The sustain pedal is down (`true`) or up: with it down every open
    /// string of the resonator pianos rings (their sympathy), and every
    /// damper is off its strings: a released note still sounding is caught
    /// (its damper lifts again; what the felt took stays taken) and lands
    /// when the pedal comes up. No allocation.
    pub fn set_sustain(&mut self, down: bool) {
        if self.sustain && !down {
            if let Some(pool) = self.resonators.as_mut() {
                pool.pedal_up = self.frame;
            }
        }
        if down && !self.sustain {
            if let Some(pool) = self.resonators.as_mut() {
                for (j, slot) in self.voices.iter_mut().enumerate() {
                    let Some((_, voice)) = slot else { continue };
                    if voice.life.finished() {
                        continue;
                    }
                    let Some(state) = voice.resonator.as_mut() else {
                        continue;
                    };
                    pool.slots[j].book_contact_loss(state, self.frame, pool.pedal_up);
                    if state.landed && !state.stopped && pool.is_active(j) {
                        pool.relift(j);
                        state.landed = false;
                    }
                }
            }
        }
        // The tine voices' felts: held off while it is down (a released tine
        // still sounding is caught), landing at the Pedal's height when it
        // comes up.
        let time = self.frame as f64 / self.sample_rate;
        for (_, voice) in self.voices.iter_mut().flatten() {
            if voice.life.finished() {
                continue;
            }
            let Some(rhodes) = voice.rhodes.as_mut() else {
                continue;
            };
            if rhodes.set_sustain(down, time) {
                let end = rhodes.ring_end(time, voice.release) + 0.1;
                for mode in &mut voice.modes {
                    if mode.stop.is_finite() {
                        mode.stop = mode.stop.max(end);
                        mode.stop_frame = source_frame(mode.stop, voice.sample_rate);
                    }
                }
            }
        }
        self.sustain = down;
    }
    /// A restruck string: once the strike that took it over
    /// has settled, the earlier strike's motion is folded into it (one
    /// string, one voice), so a key struck again and again under a raised
    /// felt or the pedal holds one voice, not one per strike. The folded
    /// voice falls silent and its source ends. Control rate; no allocation.
    fn fold_followers(&mut self, cached: &impl Fn(usize) -> Option<CachedVoiceFrame>) {
        let Some(pool) = self.resonators.as_mut() else {
            return;
        };
        let frame = self.frame;
        let rate = self.sample_rate;
        let time = frame as f64 / rate;
        for j in 0..self.voices.len() {
            let Some((_, older)) = &self.voices[j] else {
                continue;
            };
            let Some(state) = older.resonator.as_ref() else {
                continue;
            };
            if state.follows == 0 || state.stopped || older.life.finished() {
                continue;
            }
            if cached(j).is_some() {
                continue;
            } // The worker folded this component.
            let Some(i) = self
                .voices
                .iter()
                .position(|v| v.as_ref().is_some_and(|(id, _)| id.0 == state.follows))
            else {
                continue;
            };
            let Some((_, newer)) = &self.voices[i] else {
                continue;
            };
            let Some(gain) = older.fold_gain(newer, time) else {
                continue;
            };
            if pool.absorb(i, j, gain) {
                if let Some((_, older)) = &mut self.voices[j] {
                    if let Some(state) = older.resonator.as_mut() {
                        state.stopped = true;
                    }
                }
            }
        }
    }
    /// The restruck strings whose owning strike's damper landed (or whose
    /// source stopped) this frame land (or stop) with it. No allocation.
    fn land_followers(&mut self) {
        if self.landed_count == 0 {
            return;
        }
        let Some(pool) = self.resonators.as_mut() else {
            self.landed_count = 0;
            return;
        };
        for e in 0..self.landed_count {
            let (leader, stop) = self.landed[e];
            for (j, slot) in self.voices.iter_mut().enumerate() {
                let Some((_, voice)) = slot else { continue };
                let Some(state) = voice.resonator.as_mut() else {
                    continue;
                };
                if state.follows != leader {
                    continue;
                }
                state.apply_damper(&mut pool.slots[j], stop);
            }
        }
        self.landed_count = 0;
    }
    /// The open strings' frame: every `UPDATE_FRAMES` the keys' states
    /// (which keys sound on each bank, the pedal), then each active bank
    /// driven by its voices and radiated to its owner. No allocation.
    fn render_open_strings(
        &mut self,
        cached: &impl Fn(usize) -> Option<CachedVoiceFrame>,
        emit: &mut impl FnMut(Option<VoiceId>, usize, usize, [f32; 2]),
    ) {
        let Some(banks) = self.open_strings.as_mut() else {
            return;
        };
        if self.frame.is_multiple_of(open_strings::UPDATE_FRAMES) {
            for bank in banks.iter_mut() {
                bank.sounding = [false; 128];
            }
            let mut driven = [false; open_strings::BANKS];
            for (slot, item) in self.voices.iter().enumerate() {
                let Some((_, voice)) = item else { continue };
                if voice.resonator.is_none()
                    || !cached(slot).map_or_else(|| !voice.life.finished(), |r| r.alive)
                {
                    continue;
                }
                if let Some(state) = &voice.resonator {
                    if let Some(bank) = banks.get_mut(usize::from(state.bank)) {
                        if state.key < 128 {
                            bank.sounding[usize::from(state.key)] = true;
                        }
                        driven[usize::from(state.bank)] = true;
                    }
                }
            }
            for (b, bank) in banks.iter_mut().enumerate() {
                if bank.owner.is_none() {
                    continue;
                }
                // The greater lift wins: the knob's height, or a foot
                // pedal's past its free play (CC64 down is full travel).
                let pedal = resonator_piano::pedal_rise(if self.sustain { 1.0 } else { 0.0 });
                bank.lift = bank.knob.max(pedal);
                bank.tick_quiet(driven[b]);
                bank.update();
            }
        }
        for bank in banks.iter_mut() {
            if let Some((destination, bus)) = bank.owner {
                if bank.is_active() || bank.input != 0.0 {
                    let out = bank.process();
                    emit(None, destination, bus, out);
                }
            }
        }
    }
    /// Prepare destination admission before voices or rendering. This is routing
    /// metadata only; voice banks and Organ cabinets retain their own preparation.
    pub fn prepare_routing(&mut self, count: usize) -> Result<(), Error> {
        if count == 0
            || self
                .organ_destinations
                .as_ref()
                .is_some_and(|d| d.len() > count)
        {
            return Err(Error::InvalidParameter);
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.routing_destinations = count;
        Ok(())
    }
    /// A live voice or a prepared shared acoustic output can send to this strip.
    pub fn has_routed_voice(&self, destination: usize) -> bool {
        self.voices
            .iter()
            .flatten()
            .any(|(_, v)| v.destination == destination)
            || self
                .organ_destinations
                .as_ref()
                .is_some_and(|d| d.route_active(destination))
            || self
                .open_strings
                .iter()
                .flatten()
                .any(|b| b.owner.is_some_and(|(d, _)| d == destination))
    }
    pub fn routing_destinations(&self) -> usize {
        self.routing_destinations
    }
    /// Admit a hand-written start command and its immutable route together.
    /// Rejected routes/starts do not move an existing voice. Later
    /// expression/release commands use command(). Parity reference only: the
    /// app starts voices from compiled definitions with a [`Route`].
    #[cfg(feature = "reference")]
    pub fn start_routed(&mut self, command: Command, destination: usize) -> Result<(), Error> {
        if destination >= self.routing_destinations {
            return Err(Error::InvalidParameter);
        }
        match command {
            Command::Start { .. }
            | Command::StartInstrument { .. }
            | Command::StartPendingPiano { .. } => {}
            Command::StartOrgan {
                destination: organ, ..
            } => {
                if organ.is_some_and(|d| d != destination) {
                    return Err(Error::InvalidParameter);
                }
            }
            _ => return Err(Error::InvalidParameter),
        }
        self.release_finished_piano_resources();
        self.reference_start(command, destination)
    }
    /// Prepare immutable tables before starting the audio callback. Repeated
    /// calls reuse the bank; the command/render path never constructs it.
    pub fn prepare_waveforms(&mut self) -> Result<(), Error> {
        if self.waveforms.is_some() {
            return Ok(());
        }
        if self.frame != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.waveforms = Some(WaveBank::new(self.sample_rate)?);
        Ok(())
    }
    /// Prepare the resonator piano family: one voice per voice slot, built
    /// on the heap here (about 40 KB each; ordinary-thread work, before
    /// rendering starts). Repeated calls reuse the pool. A resonator note
    /// starts only on a prepared engine (`NotPrepared` otherwise).
    pub fn prepare_resonator_voices(&mut self) -> Result<(), Error> {
        if self.resonators.is_some() {
            return Ok(());
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.resonators = Some(resonator_voice::Pool::new(self.sample_rate, VOICES)?);
        self.open_strings = Some(
            (0..open_strings::BANKS)
                .map(|_| open_strings::Bank::new(self.sample_rate as f32))
                .collect(),
        );
        Ok(())
    }
    /// The host renders frames up to `end` (exclusive) before it next sends
    /// a command: until then resonator voices may render ahead in blocks
    /// (bit for bit the same frames). A host that never says renders them a
    /// frame at a time.
    pub fn set_render_end(&mut self, end: u64) {
        self.render_end = end;
    }
    /// Previous audio slice drained, before either a serial or a parallel render.
    pub fn couple_piano(&mut self) {
        let (Some(banks), Some(pool)) = (self.open_strings.as_mut(), self.resonators.as_mut())
        else {
            return;
        };
        if self.voice_order_len == 0 || !banks.iter().any(|b| b.overtone && b.owner.is_some()) {
            return;
        }
        for bank in banks.iter_mut().filter(|b| b.overtone && b.owner.is_some()) {
            bank.reaction.begin(self.frame, self.sample_rate);
        }
        let mut slots = [0usize; VOICES];
        let mut n = 0;
        for &i in &self.voice_order[..self.voice_order_len] {
            let Some((_, v)) = &self.voices[i] else {
                continue;
            };
            let Some(s) = &v.resonator else { continue };
            if v.life.finished()
                || s.landed
                || s.stopped
                || v.scheduled_frame >= self.frame
                || v.modes[0].stop_frame <= self.frame
            {
                continue;
            }
            let Some(bank) = banks.get_mut(s.bank as usize) else {
                continue;
            };
            if !bank.overtone
                || !pool.slots[i].voice.overtone
                || bank.owner != Some((v.destination, v.bus))
            {
                continue;
            }
            bank.reaction.gather(&mut pool.slots[i].voice);
            slots[n] = i;
            n += 1;
        }
        for bank in banks.iter_mut().filter(|b| b.overtone && b.owner.is_some()) {
            bank.reaction.solve();
        }
        for &i in &slots[..n] {
            let Some((_, v)) = &self.voices[i] else {
                continue;
            };
            if let Some(s) = &v.resonator {
                banks[s.bank as usize]
                    .reaction
                    .return_to(&mut pool.slots[i].voice);
            }
        }
    }
    /// Whether the resonator piano family is prepared.
    pub fn resonator_voices_prepared(&self) -> bool {
        self.resonators.is_some()
    }
    /// Prepare the percussion family: one voice per voice slot, built on
    /// the heap here (ordinary-thread work, before rendering starts).
    /// Repeated calls reuse the pool. A percussion hit starts only on a
    /// prepared engine (`NotPrepared` otherwise).
    pub fn prepare_percussion_voices(&mut self) -> Result<(), Error> {
        if self.percussion.is_some() {
            return Ok(());
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.percussion = Some(percussion_voice::Pool::new(self.sample_rate, VOICES)?);
        Ok(())
    }
    /// Whether the percussion family is prepared.
    pub fn percussion_voices_prepared(&self) -> bool {
        self.percussion.is_some()
    }
    /// Prepare the hand-written Ice bank. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn prepare_ice(&mut self) -> Result<(), Error> {
        self.prepare_strings(blocks::NoiseBurst::ICE)
    }
    /// Prepare the string family (Ice's graph) with its seeded noise burst.
    /// Repeated calls reuse the bank; a different burst is refused
    /// (`InvalidParameter`) once prepared. Voices whose profile names
    /// another burst are not admitted.
    pub fn prepare_strings(&mut self, burst: blocks::NoiseBurst) -> Result<(), Error> {
        if let Some(bank) = &self.ice_bank {
            return if bank.burst == burst {
                Ok(())
            } else {
                Err(Error::InvalidParameter)
            };
        }
        if self.frame != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.prepare_waveforms()?;
        self.ice_bank = Some(ice::Bank::new(self.sample_rate, burst)?);
        self.prepare_bus_storage();
        Ok(())
    }
    /// Prepare the hand-written Rhodes bank. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn prepare_rhodes(&mut self, uniforms: &[f64]) -> Result<(), Error> {
        self.prepare_tine(uniforms, blocks::NoiseBurst::RHODES)
    }
    /// Prepare the tine family (Rhodes's graph): its host-noise burst from
    /// `burst.frames(rate)` uniforms in [0, 1), and one chorus delay line per
    /// voice slot. Repeated calls reuse the bank; a different burst is
    /// refused (`InvalidParameter`) once prepared.
    pub fn prepare_tine(
        &mut self,
        uniforms: &[f64],
        burst: blocks::NoiseBurst,
    ) -> Result<(), Error> {
        if let Some(bank) = &self.rhodes_bank {
            return if bank.burst == burst {
                Ok(())
            } else {
                Err(Error::InvalidParameter)
            };
        }
        if self.frame != 0 {
            return Err(Error::PreparationAfterStart);
        }
        let bank = rhodes::Bank::new(self.sample_rate, VOICES, uniforms, burst)?;
        self.rhodes_bank = Some(bank);
        self.prepare_bus_storage();
        Ok(())
    }
    /// Instrument-scope and bus-burst storage, allocated with the first tine
    /// or string bank (preparation).
    fn prepare_bus_storage(&mut self) {
        self.scopes
            .get_or_insert_with(|| Box::new([None; instrument::BUSES]));
        self.bursts
            .get_or_insert_with(|| Box::new(std::array::from_fn(|_| None)));
    }
    /// Open piano strings can still feed the mixer after the last voice
    /// has ended. Idle banks retain their owner, but send nothing.
    fn sounding_buses(&self) -> impl Iterator<Item = usize> + '_ {
        let voices = self.voice_order[..self.voice_order_len].iter().filter_map(|&slot| {
            let (_, voice) = self.voices[slot].as_ref()?;
            (!voice.life.finished()).then_some(voice.bus)
        });
        let strings = self.open_strings.iter().flatten().filter_map(|bank| {
            let (_, bus) = bank.owner?;
            (bank.is_active() || bank.input != 0.0).then_some(bus)
        });
        voices.chain(strings)
    }
    /// True for an unfinished voice (including a future onset) or ringing
    /// open strings. A custom bus must not be rebound while either can play.
    pub fn bus_active(&self, bus: usize) -> bool {
        self.sounding_buses().any(|b| b == bus)
    }
    /// Snapshot for tracking every custom bus's tail in one pass per block.
    pub fn active_buses(&self) -> [bool; instrument::BUSES] {
        let mut active = [false; instrument::BUSES];
        for bus in self.sounding_buses() {
            active[bus] = true;
        }
        active
    }
    /// The percussion envelope a key pressed at `at` on bus `bus` and
    /// destination `destination` joins: the trigger time of a key held
    /// there (all held keys share one, the onset of the first key of the
    /// group held since), or `None` when no key is held (the new key
    /// strikes a fresh envelope). On a tonewheel organ the percussion is
    /// one envelope on one busbar: every key down when it is struck sounds
    /// it, and a key added later sounds it at its decayed level.
    /// Allocation-free.
    pub fn organ_held_trigger(&self, bus: usize, destination: usize, at: f64) -> Option<f64> {
        self.voices.iter().flatten().find_map(|(_, voice)| {
            let organ = voice.organ.as_ref()?;
            (!voice.life.finished()
                && voice.bus == bus
                && voice.destination == destination
                && voice.start <= at
                && voice.released_at > at)
                .then(|| organ.profile.trigger.unwrap_or(voice.start))
        })
    }
    /// True while an Organ (tonewheel) key is held at `at` on instrument bus
    /// `bus` and routing destination `destination`: an unfinished voice
    /// there that started by `at` and was not released before it. The
    /// first-key condition of single-trigger percussion for definitions a
    /// host plays on their own bus (the built-in Organ's hosts keep their
    /// key ledger). Allocation-free.
    pub fn organ_key_held(&self, bus: usize, destination: usize, at: f64) -> bool {
        self.voices.iter().flatten().any(|(_, voice)| {
            voice.organ.is_some()
                && !voice.life.finished()
                && voice.bus == bus
                && voice.destination == destination
                && voice.start <= at
                && voice.released_at > at
        })
    }
    /// Set instrument bus `bus`'s live drawbar levels: from now on its
    /// tonewheel voices play drawbar `i` at `levels[i]` times their own
    /// level, gliding there with a 10 ms one-pole ([`DRAWBAR_GLIDE_SECONDS`])
    /// while voices sound (a bus with nothing sounding takes them at once,
    /// so a new chord never swells into a level set while it was silent).
    /// Buses never set play their voices as built (the built-in Organ).
    /// Allocation-free; refused for a bus out of range or a non-finite or
    /// negative level, and before the Organ bank is prepared (`NotPrepared`:
    /// the levels' storage comes with it).
    /// Hand bus `bus` its vibraphone motor's shaft (turn 0..1, speed Hz,
    /// depth 0..1) from its chain's per-bar `motor` block, or `None` (no
    /// motor: every tube open). Voices on the bus scale each mode by
    /// `1 - depth * tube * (1 - cos 2 pi turn) / 2`, the turn advancing at
    /// `speed` frame by frame until the next hand-over (once per block,
    /// so the shaft is continuous). Allocation-free; refused for a bus out
    /// of range or values out of range.
    pub fn set_bus_motor(
        &mut self,
        bus: usize,
        shaft: Option<(f64, f64, f64)>,
    ) -> Result<(), Error> {
        if bus >= instrument::BUSES {
            return Err(Error::InvalidParameter);
        }
        self.motors[bus] = match shaft {
            None => BusMotor::OFF,
            Some((phase, speed, depth)) => {
                if !phase.is_finite()
                    || !speed.is_finite()
                    || !(0.0..=1.0).contains(&depth)
                    || speed < 0.0
                {
                    return Err(Error::InvalidParameter);
                }
                BusMotor {
                    active: true,
                    phase: phase - phase.floor(),
                    speed,
                    depth: depth as f32,
                }
            }
        };
        Ok(())
    }
    pub fn set_bus_drawbars(
        &mut self,
        bus: usize,
        levels: [f32; chain::drawbars::BARS],
    ) -> Result<(), Error> {
        if bus >= instrument::BUSES || levels.iter().any(|l| !l.is_finite() || *l < 0.0) {
            return Err(Error::InvalidParameter);
        }
        let quiet = !self.bus_active(bus);
        let Some(drawbars) = self.drawbars.as_mut() else {
            return Err(Error::NotPrepared);
        };
        let d = &mut drawbars[bus];
        d.target = levels;
        if !d.active || quiet {
            d.value = levels;
        }
        d.active = true;
        Ok(())
    }
    /// Set track `track`'s own live drawbar levels: its tonewheel voices
    /// play them over their bus's (`set_bus_drawbars`), gliding as there
    /// while one of the track's voices sounds. For a track whose voices
    /// play through its own chain (its sound slot, a copy of the
    /// instrument's bus at the track's pad). `None` gives the track's
    /// voices back to their bus's levels. Allocation-free; refused for a
    /// track out of range or a non-finite or negative level, and before
    /// the Organ bank is prepared.
    pub fn set_track_drawbars(
        &mut self,
        track: usize,
        levels: Option<[f32; chain::drawbars::BARS]>,
    ) -> Result<(), Error> {
        if track >= instrument::INPUT_BUSES
            || levels.is_some_and(|l| l.iter().any(|l| !l.is_finite() || *l < 0.0))
        {
            return Err(Error::InvalidParameter);
        }
        let quiet = !self
            .voices
            .iter()
            .flatten()
            .any(|(_, voice)| voice.destination == track && !voice.life.finished());
        let Some(drawbars) = self.drawbars.as_mut() else {
            return Err(Error::NotPrepared);
        };
        let d = &mut drawbars[instrument::input_bus(track)];
        match levels {
            Some(levels) => {
                d.target = levels;
                if !d.active || quiet {
                    d.value = levels;
                }
                d.active = true;
            }
            None => *d = BusDrawbars::OFF,
        }
        Ok(())
    }
    /// Whether track `track` has its own drawbar levels.
    pub fn track_drawbars_set(&self, track: usize) -> bool {
        track < instrument::INPUT_BUSES
            && self
                .drawbars
                .as_ref()
                .is_some_and(|d| d[instrument::input_bus(track)].active)
    }
    /// The bus's live drawbar levels now (`None` when never set).
    pub fn bus_drawbars(&self, bus: usize) -> Option<[f32; chain::drawbars::BARS]> {
        self.drawbars
            .as_ref()?
            .get(bus)
            .filter(|d| d.active)
            .map(|d| d.value)
    }
    /// Make instrument bus `bus` a fresh instrument's, for a host that plays
    /// another definition there: its instrument scope is cleared (the next
    /// tine or string voice on it starts a new one, as on a fresh engine) and
    /// its tine and string voices read `burst` instead of their bank's
    /// (`None`: the bank's again). Only while no unfinished voice plays on
    /// the bus, and not the Organ cabinets' bus. Returns the burst the bus
    /// held, which the host drops off the audio thread; a refused rebind
    /// returns `burst` with the error (`PreparationAfterStart` while a
    /// voice plays on the bus, `NotPrepared` for a burst before any tine or
    /// string bank, `InvalidSampleRate` for a burst prepared at another rate). Allocation-free: the burst was
    /// prepared on an ordinary thread (`PreparedBurst::new`).
    #[allow(clippy::type_complexity)]
    pub fn rebind_bus(
        &mut self,
        bus: usize,
        burst: Option<blocks::PreparedBurst>,
    ) -> Result<Option<blocks::PreparedBurst>, (Error, Option<blocks::PreparedBurst>)> {
        if bus >= instrument::BUSES
            || (self.organ_destinations.is_some() && self.cabinet_bus == bus)
        {
            return Err((Error::InvalidParameter, burst));
        }
        if burst.as_ref().is_some_and(|b| b.rate() != self.sample_rate) {
            return Err((Error::InvalidSampleRate, burst));
        }
        if self.bus_active(bus) {
            return Err((Error::PreparationAfterStart, burst));
        }
        if burst.is_some() && self.bursts.is_none() {
            return Err((Error::NotPrepared, burst));
        }
        if let Some(scopes) = &mut self.scopes {
            scopes[bus] = None;
        }
        if let Some(drawbars) = &mut self.drawbars {
            drawbars[bus] = BusDrawbars::OFF;
        }
        Ok(match &mut self.bursts {
            Some(bursts) => std::mem::replace(&mut bursts[bus], burst),
            None => None,
        })
    }
    /// The burst description tine and string voices on `bus` must name:
    /// the bus's bound burst, else the family bank's.
    fn bus_burst(&self, bus: usize) -> Option<&blocks::PreparedBurst> {
        self.bursts.as_ref().and_then(|bursts| bursts[bus].as_ref())
    }
    /// Prepare the hand-written Organ bank. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn prepare_organ(&mut self) -> Result<(), Error> {
        if self.organ_bank.is_some() {
            return Ok(());
        }
        self.prepare_organ_with(Some(blocks::NoiseBurst::ORGAN))
    }
    /// Prepare the Organ bank with a key-click noise burst (a compiled
    /// definition's; `None` for a definition without a click). A bank
    /// already prepared with another burst is refused (`InvalidParameter`);
    /// voices whose click names another burst are too.
    pub fn prepare_organ_with(&mut self, burst: Option<blocks::NoiseBurst>) -> Result<(), Error> {
        if let Some(bank) = &self.organ_bank {
            return if bank.burst() == burst {
                Ok(())
            } else {
                Err(Error::InvalidParameter)
            };
        }
        if self.frame != 0 {
            return Err(Error::PreparationAfterStart);
        }
        let bank = organ::Bank::with_burst(self.sample_rate, burst)?;
        self.prepare_waveforms()?;
        self.organ_bank = Some(bank);
        self.drawbars = Some(Box::new([BusDrawbars::OFF; instrument::BUSES]));
        self.wheels = Some(Box::new(organ::Wheels::new(self.sample_rate)));
        Ok(())
    }
    /// Prepare the hand-written Organ bank and `count` cabinets on the
    /// Organ's bus. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn prepare_organ_destinations(&mut self, count: usize) -> Result<(), Error> {
        self.prepare_organ()?;
        self.prepare_organ_destinations_with(
            count,
            organ_cabinet::Profile::ORGAN,
            instrument::Instrument::Organ.code() as usize,
        )
    }
    /// Prepare `count` Organ destinations whose cabinets are built from
    /// `profile` (a compiled definition's scanner chorus and rotary cabinet)
    /// and play into instrument bus `bus`. The Organ bank must be prepared
    /// first (`prepare_organ_with`). Repeating the same preparation is
    /// accepted; a different count, profile or bus after preparation is
    /// refused.
    pub fn prepare_organ_destinations_with(
        &mut self,
        count: usize,
        profile: organ_cabinet::Profile,
        bus: usize,
    ) -> Result<(), Error> {
        if let Some(destinations) = &self.organ_destinations {
            return if destinations.len() == count
                && destinations.profile() == profile
                && self.cabinet_bus == bus
            {
                Ok(())
            } else {
                Err(Error::PreparationAfterStart)
            };
        }
        if bus >= instrument::BUSES {
            return Err(Error::InvalidParameter);
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        if self.organ_bank.is_none() {
            return Err(Error::NotPrepared);
        }
        let destinations = organ::Destinations::with_profile(self.sample_rate, count, profile)?;
        self.organ_destinations = Some(destinations);
        self.cabinet_bus = bus;
        Ok(())
    }
    /// Install immutable decoded resources before starting the render clock.
    /// This preparation API is not part of the allocation-free command path.
    pub fn prepare_piano_sample(&mut self, key: piano::Key, pcm: sample::Pcm) -> Result<(), Error> {
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.piano_bank
            .get_or_insert_with(piano::Bank::new)
            .insert(key, pcm)
    }
    /// Allocate renderer resource ownership before the sample clock starts.
    pub fn prepare_piano_resources(&mut self) -> Result<(), Error> {
        if self.piano_bank.is_some() {
            return Ok(());
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.piano_bank = Some(piano::Bank::new());
        Ok(())
    }
    /// Runtime ownership transfer; rejection returns all PCM to the caller.
    pub fn install_piano_sample(
        &mut self,
        sample: piano::PreparedSample,
    ) -> Result<(), piano::RejectedSample> {
        let error = if sample.pcm.info().rate != self.sample_rate {
            Some(Error::InvalidSampleRate)
        } else if self.piano_bank.is_none() {
            Some(Error::NotPrepared)
        } else {
            None
        };
        if let Some(error) = error {
            return Err(piano::RejectedSample { error, sample });
        }
        self.piano_bank.as_mut().unwrap().install(sample)
    }
    pub fn evict_piano_sample(&mut self, token: piano::SampleToken) -> Result<(), Error> {
        self.piano_bank
            .as_mut()
            .ok_or(Error::NotPrepared)?
            .evict(token)
    }
    pub fn retire_piano_sample(&mut self, token: piano::SampleToken) -> Result<(), Error> {
        self.piano_bank
            .as_mut()
            .ok_or(Error::NotPrepared)?
            .retire(token)
    }
    fn release_finished_piano_resources(&mut self) {
        if let Some(bank) = &mut self.piano_bank {
            for (_, voice) in self.voices.iter_mut().flatten() {
                if voice.life.finished() {
                    if let Some(state) = &mut voice.piano {
                        state.release(bank);
                    }
                    // A sampled drum hit's recording.
                    if let Some(token) = voice.percussion.as_mut().and_then(|s| s.sample.take()) {
                        bank.release_one(token);
                    }
                }
            }
        }
    }
    pub fn take_retired_piano_sample(&mut self) -> Option<piano::PreparedSample> {
        self.release_finished_piano_resources();
        self.piano_bank.as_mut()?.take_retired()
    }
    pub fn piano_resource_residency(&self) -> piano::Residency {
        self.piano_bank
            .as_ref()
            .map_or_else(piano::Residency::default, piano::Bank::residency)
    }
    /// Attach actual sources while retaining the original logical-envelope time.
    /// Released or cleaned voices intentionally return false without acquiring PCM.
    pub fn attach_piano_sources(
        &mut self,
        id: VoiceId,
        bindings: piano::Bindings,
    ) -> Result<bool, Error> {
        let (_, voice) = self
            .voices
            .iter_mut()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .ok_or(Error::UnknownVoice)?;
        if voice.life.released() {
            return Ok(false);
        }
        let bank = self.piano_bank.as_mut().ok_or(Error::NotPrepared)?;
        let state = voice.piano.as_ref().ok_or(Error::InvalidParameter)?;
        let mut next = state.attach(
            bank,
            self.sample_rate,
            self.frame,
            bindings,
            voice.pitch_bend,
        )?;
        next.retain(bank)?;
        voice.piano = Some(next);
        Ok(true)
    }
    pub fn attach_cached_piano_sources(&mut self, id: VoiceId) -> Result<bool, Error> {
        let (_, voice) = self
            .voices
            .iter()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .ok_or(Error::UnknownVoice)?;
        if voice.life.released() {
            return Ok(false);
        }
        let state = voice.piano.as_ref().ok_or(Error::InvalidParameter)?;
        let bindings =
            state.cached_bindings(self.piano_bank.as_ref().ok_or(Error::NotPrepared)?)?;
        self.attach_piano_sources(id, bindings)
    }
    pub fn piano_residency(&self) -> (usize, usize) {
        self.piano_bank
            .as_ref()
            .map_or((0, 0), |b| (b.len(), b.bytes()))
    }
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn current_time(&self) -> f64 {
        self.frame as f64 / self.sample_rate
    }
    /// Anchor a prepared, never-used graph to its host's first sample frame.
    /// This does not render elapsed silence or seek a running/suspended graph.
    /// Finish all preparation before calling; later preparation remains closed.
    pub fn anchor_initial_frame(&mut self, frame: u64) -> Result<(), Error> {
        if self.frame != 0 || self.voices.iter().any(Option::is_some) {
            return Err(Error::PreparationAfterStart);
        }
        if frame > 9_007_199_254_740_991 {
            return Err(Error::InvalidParameter);
        }
        self.frame = frame;
        Ok(())
    }
    /// An explicitly observed host suspension may advance its absolute clock by
    /// one host render batch without pulling the graph. Preserve oscillator/filter state;
    /// automation and scheduled events still refer to the original audio time.
    /// This is not a general seek or an underrun recovery operation.
    /// `maximum_gap_frames` is the host's observed processing-buffer budget,
    /// rounded to whole quanta. The supported ceiling is 16,384 frames (the
    /// Chromium destination FIFO ceiling), not a general clock-jump allowance.
    pub fn resume_suspended_frame(
        &mut self,
        frame: u64,
        maximum_gap_frames: u64,
    ) -> Result<(), Error> {
        if maximum_gap_frames == 0
            || maximum_gap_frames > 16_384
            || !maximum_gap_frames.is_multiple_of(AUTOMATION_QUANTUM)
            || frame < self.frame
            || frame - self.frame > maximum_gap_frames
            || !(frame - self.frame).is_multiple_of(AUTOMATION_QUANTUM)
            || (frame != self.frame
                && self
                    .organ_destinations
                    .as_ref()
                    .is_some_and(|d| !d.can_resume_suspended(self.frame)))
            || (frame != self.frame
                && self.voices.iter().flatten().any(|(_, v)| {
                    !v.life.finished()
                        && v.piano
                            .as_ref()
                            .is_some_and(|p| !p.can_resume_suspended(self.frame))
                }))
        {
            return Err(Error::InvalidParameter);
        }
        if frame != self.frame {
            for (_, voice) in self.voices.iter_mut().flatten() {
                // Retired resources no longer pull their parameter timelines.
                // Their cursors may be arbitrarily old; never finish that idle
                // interval on the audio thread. These states cannot reconnect.
                if voice.life.finished() {
                    continue;
                }
                voice.resume_ramps(self.frame, frame, self.sample_rate);
                if let Some(piano) = &mut voice.piano {
                    piano.resume_suspended_frame(frame);
                }
                voice
                    .volume
                    .resume_suspended(self.frame, frame, self.sample_rate);
                for mode in &mut voice.modes {
                    if mode.connected {
                        mode.bend
                            .resume_suspended(self.frame, frame, self.sample_rate);
                    }
                }
            }
            if let Some(destinations) = &mut self.organ_destinations {
                destinations.resume_suspended_frame(frame);
            }
        }
        self.frame = frame;
        Ok(())
    }
    pub fn state(&self, id: VoiceId) -> Option<VoiceState> {
        self.voices
            .iter()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .map(|(_, voice)| voice.state())
    }
    /// Preserve the original frequency/detune SetValue clock before the first
    /// pulled parameter quantum. This does not replay elapsed automation, change
    /// onset, or alter the existing no-metadata command path.
    pub fn initialize_source(&mut self, id: VoiceId, at: f64) -> Result<(), InitializationError> {
        if !at.is_finite() || at < 0.0 || at > self.current_time() {
            return Err(InitializationError::InvalidTime);
        }
        let (_, voice) = self
            .voices
            .iter_mut()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .ok_or(InitializationError::UnknownVoice)?;
        if voice.initialized_at.is_some() {
            return Err(InitializationError::AlreadyInitialized);
        }
        if voice.life.finished()
            || voice.started
            || voice.first_pull_frame.is_some()
            || at > voice.start
        {
            return Err(InitializationError::TooLate);
        }
        voice.initialized_at = Some(at);
        Ok(())
    }
    /// Last value actually rendered by the Rhodes output AudioParam model.
    /// Before its first pull the original GainNode intrinsic value is one.
    pub fn rhodes_output_value(&self, id: VoiceId) -> Option<f32> {
        self.voices
            .iter()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .and_then(|(_, v)| v.rhodes.as_ref().map(|s| s.output_value()))
    }
    /// End of a routed audio block. A disconnected oscillator would otherwise
    /// keep sending zeros to the mixer every frame until its storage is reused.
    /// Keep the slots themselves for state queries. Resonators can still be
    /// linked by a restrike, so retain those connections for damper processing.
    pub fn finish_routed_block(&mut self) {
        let mut keep = 0;
        let order = &mut self.voice_order[..self.voice_order_len];
        for i in 0..order.len() {
            let slot = order[i];
            if self.voices[slot]
                .as_ref()
                .is_some_and(|(_, v)| !v.life.finished() || v.resonator.is_some())
            {
                order[keep] = slot;
                keep += 1;
            }
        }
        self.voice_order_len = keep;
    }

    /// Visit storage in the same order as state() and rhodes_output_value().
    /// Collect just the values the renderer publishes at a block boundary.
    pub fn voice_activity(&self) -> impl Iterator<Item = (VoiceId, VoiceActivity)> + '_ {
        self.voices.iter().flatten().map(|(id, voice)| {
            let activity = VoiceActivity {
                source_ended: voice.source_ended,
                ended: voice.life.finished(),
                rhodes_output: voice.rhodes.as_ref().map(|rhodes| rhodes.output_value()),
            };
            (*id, activity)
        })
    }

    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .flatten()
            .filter(|(_, voice)| !voice.life.finished())
            .count()
    }
    /// Apply one controller effect without replaying aggregate release logic.
    /// Target timestamps are retained by the host; already elapsed AudioParam
    /// events clamp to this render frame. Future target scheduling is explicitly
    /// rejected: the controller reads the current host clock for these effects.
    /// Future envelope and source-stop times are supported.
    pub fn render_command(&mut self, id: VoiceId, command: RenderCommand) -> Result<(), Error> {
        let now = self.current_time();
        let (_, voice) = self
            .voices
            .iter_mut()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .ok_or(Error::UnknownVoice)?;
        match command {
            RenderCommand::ExponentialEnvelope { at, held, duration } => {
                if ![at, held, duration].into_iter().all(f64::is_finite)
                    || at < 0.0
                    || duration < 0.0
                    || !(held as f32).is_finite()
                    || held as f32 <= 0.0
                {
                    return Err(Error::InvalidParameter);
                }
                let state = voice.rhodes.as_mut().ok_or(Error::InvalidParameter)?;
                state.apply_envelope(at, held, duration, now);
            }
            RenderCommand::Envelope { at, held, duration } => {
                if voice.rhodes.is_some() {
                    return Err(Error::InvalidParameter);
                }
                if ![at, held, duration].into_iter().all(f64::is_finite)
                    || at < 0.0
                    || duration < 0.0
                    || !param(held).is_finite()
                {
                    return Err(Error::InvalidParameter);
                }
                if voice.percussion.is_some() {
                    // A drum hit ignores its key up; a shorter envelope (a
                    // stop or a steal) fades over its ramp.
                    voice.life = voice.life.release();
                    if duration < voice.release {
                        voice.apply_envelope(at, held, duration, now);
                    }
                    return Ok(());
                }
                if let Some(state) = &mut voice.resonator {
                    // The key is up: the damper lands then. The release
                    // itself (the controller's logical release, the voice's
                    // `release`) applies no fade; a shorter one (a stop or
                    // a steal) fades over its ramp.
                    state.key_up = state
                        .key_up
                        .min(source_frame(at.max(now), self.sample_rate));
                    voice.life = voice.life.release();
                    if duration < voice.release {
                        voice.apply_envelope(at, held, duration, now);
                    }
                    return Ok(());
                }
                voice.apply_envelope(at, held, duration, now);
                if let Some(piano) = &mut voice.piano {
                    // The key is up: a sampled voice with mechanics drops
                    // its dampers from then (nothing changes without them).
                    piano.key_up(at.max(now));
                    // An authoritative logical ending also cancels a pending
                    // sampled start; later readiness must not revive the key.
                    voice.life = voice.life.release();
                }
            }
            RenderCommand::Detune {
                mode,
                cents,
                requested_at,
                tau,
            } => {
                if voice.rhodes.is_some() && mode >= 4 {
                    return Err(Error::InvalidParameter);
                }
                if ![cents, requested_at, tau].into_iter().all(f64::is_finite)
                    || !param(cents).is_finite()
                    || requested_at < 0.0
                    || requested_at > now
                    || tau <= 0.0
                    || !param(tau).is_finite()
                    || param(tau) == 0.0
                {
                    return Err(Error::InvalidParameter);
                }
                if let Some(piano) = &mut voice.piano {
                    return piano.detune(mode, cents, tau);
                }
                let noise = (voice.ice.is_some() && mode == 8)
                    || voice.organ.is_some_and(|o| o.is_click(mode));
                // A tine voice's tonebar (slot 5) bends with its tone: the
                // tine controller bends only the four tone sources.
                let tonebar = voice.rhodes.is_some() && mode == 0 && voice.modes[5].active;
                let index = mode;
                let mode = voice
                    .modes
                    .get_mut(mode)
                    .filter(|mode| mode.active)
                    .ok_or(Error::InvalidParameter)?;
                if noise {
                    mode.bend.set_k(cents, self.frame, tau, self.sample_rate);
                } else {
                    mode.bend.set(cents, self.frame, tau, self.sample_rate);
                }
                mode.bend_a_rate = true;
                if tonebar && index == 0 {
                    let bar = &mut voice.modes[5];
                    bar.bend.set(cents, self.frame, tau, self.sample_rate);
                    bar.bend_a_rate = true;
                }
            }
            RenderCommand::Volume {
                value,
                requested_at,
                tau,
            } => {
                if ![value, requested_at, tau].into_iter().all(f64::is_finite)
                    || !param(value).is_finite()
                    || requested_at < 0.0
                    || requested_at > now
                    || tau <= 0.0
                    || !param(tau).is_finite()
                    || param(tau) == 0.0
                {
                    return Err(Error::InvalidParameter);
                }
                voice.volume.set(value, self.frame, tau, self.sample_rate);
            }
            RenderCommand::StopMode { mode, at } => {
                if voice.piano.as_ref().is_some_and(|p| !p.ready()) {
                    return Err(Error::InvalidParameter);
                }
                if !at.is_finite() || at < 0.0 {
                    return Err(Error::InvalidParameter);
                }
                // A grazed tine (the Pedal, the sustain pedal) rings on past
                // its release's stop.
                let at = voice.rhodes.as_ref().map_or(at, |r| r.deferred_stop(at));
                let mode = voice
                    .modes
                    .get_mut(mode)
                    .filter(|mode| mode.active)
                    .ok_or(Error::InvalidParameter)?;
                mode.stop = at;
                mode.stop_frame = source_frame(at, self.sample_rate);
            }
            RenderCommand::CleanMode { mode } => {
                if voice.piano.as_ref().is_some_and(|p| !p.ready()) {
                    return Err(Error::InvalidParameter);
                }
                let mode = voice
                    .modes
                    .get_mut(mode)
                    .filter(|mode| mode.active)
                    .ok_or(Error::InvalidParameter)?;
                mode.connected = false;
                mode.stop = now;
                mode.stop_frame = self.frame;
            }
            RenderCommand::Disconnect => voice.life = voice.life.finish(),
        }
        Ok(())
    }
    /// Start a modal voice from its profile (a compiled instrument
    /// definition's). The voice plays at `route`; Organ profiles use
    /// `start_organ_profile`. Tables the profile reads must be prepared.
    pub fn start_profile(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: instrument::InstrumentProfile,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if profile.has_organ() {
            return Err(Error::InvalidParameter);
        }
        let tables = (0..instrument::MAX_SOURCES)
            .any(|i| profile.mode_mask & (1 << i) != 0 && profile.modes[i].waveform.is_some());
        if tables && self.waveforms.is_none() {
            return Err(Error::NotPrepared);
        }
        if let Some(string) = profile.string {
            if !string.valid() {
                return Err(Error::InvalidParameter);
            }
            if self.partials.is_none() {
                return Err(Error::NotPrepared);
            }
            let index = self.admit(id, params, route, profile, None, None, None)?;
            let hz = 440.0 * 2.0_f64.powf((params.midi - 69.0) / 12.0);
            if let Some(bank) = self
                .partials
                .as_mut()
                .and_then(|pool| pool.banks.get_mut(index))
            {
                bank.start(string, hz, params.start_time);
            }
            return Ok(());
        }
        if let Some(bowed) = profile.bowed {
            if !bowed.valid() {
                return Err(Error::InvalidParameter);
            }
            if self.bowed.is_none() {
                return Err(Error::NotPrepared);
            }
            let index = self.admit(id, params, route, profile, None, None, None)?;
            let hz = 440.0 * 2.0_f64.powf((params.midi - 69.0) / 12.0);
            if let Some(section) = self
                .bowed
                .as_mut()
                .and_then(|pool| pool.sections.get_mut(index))
            {
                section.start(bowed, hz, params.start_time);
            }
            return Ok(());
        }
        let index = self.admit(id, params, route, profile, None, None, None)?;
        if let Some((_, voice)) = &mut self.voices[index] {
            if let Some(state) = &mut voice.synth {
                state.set_key(params.midi);
            }
        }
        Ok(())
    }
    /// Prepare the string partial banks: one per voice slot, built here on
    /// the heap (ordinary-thread work, before rendering starts).
    pub fn prepare_partial_voices(&mut self) -> Result<(), Error> {
        if self.partials.is_some() {
            return Ok(());
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.partials = Some(partials::Pool::new(self.sample_rate, VOICES));
        Ok(())
    }
    /// Prepare the bowed sections: one per voice slot, built here on the
    /// heap (ordinary-thread work, before rendering starts).
    pub fn prepare_bowed_voices(&mut self) -> Result<(), Error> {
        if self.bowed.is_some() {
            return Ok(());
        }
        if self.frame != 0 || self.active_voices() != 0 {
            return Err(Error::PreparationAfterStart);
        }
        self.bowed = Some(bowed::Pool::new(self.sample_rate, VOICES));
        Ok(())
    }
    /// Start a sampled voice from its profile (a compiled instrument
    /// definition's); the voice reads only the profile. `pending` admits the
    /// logical envelope before its recordings are ready (attach them later
    /// with `attach_piano_sources`); otherwise the cached recordings attach
    /// now.
    pub fn start_sampled(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: piano::SampledProfile,
        pending: bool,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if !profile.valid() {
            return Err(Error::InvalidParameter);
        }
        if pending && self.piano_bank.is_none() {
            return Err(Error::NotPrepared);
        }
        self.admit(
            id,
            params,
            route,
            instrument::InstrumentProfile::sampled(&profile),
            Some((profile, pending)),
            None,
            None,
        )
        .map(drop)
    }
    /// Start a resonator piano voice from its profile (a compiled
    /// definition's) and the tables it plays (`resonator_piano::Tables`,
    /// prepared off the audio thread). The engine must be prepared
    /// (`prepare_resonator_voices`). The voice is struck in place in the
    /// pool voice of the slot it lands in; a key the tables lack is admitted
    /// silent and ends at once (its source ends on the first frame). No
    /// allocation.
    pub fn start_resonator(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: resonator_voice::ResonatorProfile,
        tables: &resonator_piano::Tables,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if !profile.valid() {
            return Err(Error::InvalidParameter);
        }
        if self.resonators.is_none() {
            return Err(Error::NotPrepared);
        }
        let chain = resonator_voice::Chain::new(self.sample_rate, &profile)?;
        let index = self.admit(
            id,
            params,
            route,
            instrument::InstrumentProfile::resonator(&profile),
            None,
            Some(FamilyProfile::Resonator(profile)),
            None,
        )?;
        let key = resonator_voice::ResonatorProfile::key(params.midi);
        // A restrike: a voice of this key on this bridge
        // still sounding is the same string, already moving. Its damper
        // lifts again (what it took stays taken), its motion rings on under
        // the new strike, and the new key's up lands it.
        if let Some(state) = self.voices[index]
            .as_mut()
            .and_then(|(_, v)| v.resonator.as_mut())
        {
            state.key = key.unwrap_or(u8::MAX);
        }
        let owner = self.voices[index]
            .as_ref()
            .map(|(_, v)| (v.destination, v.bus));
        let mut leads = false;
        if let Some(owner) = owner {
            let pool = self.resonators.as_mut().expect("prepared resonator voices");
            for (j, slot) in self.voices.iter_mut().enumerate() {
                if j == index {
                    continue;
                }
                let Some((_, old)) = slot else { continue };
                if old.life.finished() {
                    continue;
                }
                let Some(state) = old.resonator.as_mut() else {
                    continue;
                };
                // A stolen strike can leave its string ringing. Admission
                // guarantees the previous owner of this id is gone. Detach
                // its followers before checking which strings the new
                // strike takes over, even if it plays on another bridge.
                if state.follows == id.0 {
                    state.follows = 0;
                }
                if state.stopped
                    || (old.destination, old.bus) != owner
                    || pool.slots[j].voice.overtone != tables.overtone
                    || Some(state.key) != key
                    || !pool.is_active(j)
                {
                    continue;
                }
                if state.landed {
                    pool.relift(j);
                    state.landed = false;
                }
                state.follows = id.0;
                leads = true;
            }
        }
        if leads {
            if let Some(state) = self.voices[index]
                .as_mut()
                .and_then(|(_, v)| v.resonator.as_mut())
            {
                state.leads = true;
            }
        }
        // The open strings of this voice's bridge (its destination and bus).
        if profile.sympathy > 0.0 {
            if let (Some(banks), Some((_, voice))) =
                (self.open_strings.as_mut(), self.voices[index].as_mut())
            {
                let owner = (voice.destination, voice.bus);
                let found = banks
                    .iter()
                    .position(|b| b.owner == Some(owner))
                    .or_else(|| {
                        banks
                            .iter()
                            .position(|b| b.owner.is_none() || !b.is_active())
                    });
                if let (Some(b), Some(state)) = (found, voice.resonator.as_mut()) {
                    let bank = &mut banks[b];
                    if bank.owner != Some(owner) {
                        bank.clear();
                        bank.owner = Some(owner);
                    }
                    if !bank.tuned_to(tables) {
                        bank.tune(tables);
                    }
                    bank.level = profile.sympathy as f32;
                    bank.knob = profile.lift as f32;
                    state.bank = b as u8;
                }
            }
        }
        let pool = self.resonators.as_mut().expect("prepared resonator voices");
        debug_assert!(index < pool.len());
        let onset = source_frame(params.start_time, self.sample_rate);
        let started = pool.start(
            index,
            tables,
            key,
            profile.velocity,
            profile.hardness,
            profile.felt,
            profile.centre,
            profile.damper_time,
            resonator_voice::seed(onset, key.unwrap_or(0)),
            &chain,
        );
        if started && profile.balance_chords {
            if let Some((_, voice)) = &mut self.voices[index] {
                if let Some(state) = &mut voice.resonator {
                    state.touch.velocity = profile.velocity as f32 * 127.0;
                    state.touch.pending = true;
                    pool.slots[index].contact_pending = tables.overtone;
                    pool.contact_due |= tables.overtone;
                    pool.next_balance = pool.next_balance.min(onset.max(self.frame));
                }
            }
        }
        Ok(())
    }
    /// Start a percussion hit from its profile (a compiled kit's pad). The
    /// engine must be prepared (`prepare_percussion_voices`). The hit is
    /// struck in place in the pool voice of the slot it lands in, seeded
    /// from its onset frame and pad; a profile without a sound (a note
    /// outside the pad map) is admitted silent and ends at once. The hit
    /// chokes every earlier hit of its pad or choke group on its bus and
    /// destination at its onset (and is choked at the onset of any such
    /// hit already queued after it); the chokes are decided when its onset
    /// comes ([`Self::strike_percussion`]), so a hit withdrawn before then
    /// chokes nothing. No allocation.
    pub fn start_percussion(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: percussion_voice::PercussionProfile,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if !profile.valid() {
            return Err(Error::InvalidParameter);
        }
        if self.percussion.is_none() {
            return Err(Error::NotPrepared);
        }
        // A sampled pad plays its recording when it is resident (else the
        // kit's synthesized pad): its length and channels, read now.
        let recording = profile.sample.and_then(|sample| {
            let pcm = self.piano_bank.as_ref()?.drum_sample(sample.token)?;
            let info = pcm.info();
            Some((sample, info.frames, info.channels == 2))
        });
        let index = self.admit(
            id,
            params,
            route,
            instrument::InstrumentProfile::percussion(&profile),
            None,
            Some(FamilyProfile::Percussion(profile)),
            None,
        )?;
        // Held until the voice has finished (`release_finished_piano_resources`).
        let recording = recording.filter(|(sample, _, _)| {
            self.piano_bank
                .as_mut()
                .is_some_and(|bank| bank.retain_one(sample.token).is_ok())
        });
        let pool = self
            .percussion
            .as_mut()
            .expect("prepared percussion voices");
        debug_assert!(index < pool.len());
        let onset = source_frame(params.start_time, self.sample_rate);
        pool.start(
            index,
            profile.sound.as_ref(),
            recording
                .as_ref()
                .map(|(sample, frames, stereo)| (sample, *frames, *stereo)),
            profile.velocity,
            percussion_voice::seed(onset, profile.pad),
        );
        // Monophonic per pad and choke groups: decided at its onset.
        let order = pool.admit(onset);
        if let Some((_, voice)) = &mut self.voices[index] {
            if let Some(state) = &mut voice.percussion {
                state.order = order;
                state.sample = recording.map(|(sample, _, _)| sample.token);
            }
        }
        Ok(())
    }
    /// Resolve onsets up to the command boundary while the engine owns all
    /// hits. Only timestamps are published here. The per-hit source and its
    /// choke fade still run at the original sample, independently on workers.
    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_percussion_strikes(&mut self, frames: usize) {
        let end = self.frame.saturating_add(frames as u64);
        while let Some(next) = self.percussion.as_ref().map(|p| p.next_strike) {
            if next >= end {
                break;
            }
            self.strike_percussion_at(next.max(self.frame));
        }
    }
    /// Strike every percussion hit whose onset has come by this frame
    /// (before the frame renders; audio thread, no allocation). A struck
    /// hit chokes, at its onset, the earlier hits (by onset, then
    /// admission) of its pad or choke group on its bus and destination,
    /// and is choked at the onset of a later such hit already struck.
    /// Withdrawn hits are never struck.
    fn strike_percussion(&mut self) {
        self.strike_percussion_at(self.frame);
    }
    fn strike_percussion_at(&mut self, frame: u64) {
        let Some(pool) = self.percussion.as_mut() else {
            return;
        };
        if frame < pool.next_strike {
            return;
        }
        let voices: &mut [VoiceSlot] = &mut self.voices;
        // A future strike sees the same voices the frame clock would see
        // after rendering through its previous sample. A scheduled clean
        // exactly on the strike frame happens after choke decisions.
        let advanced = frame > self.frame;
        let previous_time = frame.saturating_sub(1) as f64 / self.sample_rate;
        let live = |slot: &VoiceSlot| match slot {
            Some((_, v)) if !v.life.finished() && (!advanced || previous_time < v.clean_at) => v
                .percussion
                .filter(|s| !s.withdrawn)
                .map(|s| (v.scheduled_frame, (v.bus, v.destination), s)),
            _ => None,
        };
        let mut next = u64::MAX;
        for i in 0..voices.len() {
            let Some((onset, route, state)) = live(&voices[i]) else {
                continue;
            };
            if state.struck {
                continue;
            }
            if onset > frame {
                next = next.min(onset);
                continue;
            }
            let mut own = u64::MAX;
            for (j, slot) in voices.iter_mut().enumerate() {
                let Some((other, other_route, other_state)) = live(slot) else {
                    continue;
                };
                if j == i || other_route != route {
                    continue;
                }
                let earlier = (other, other_state.order) < (onset, state.order);
                if earlier && other_state.choked_by(state.pad, state.choke) {
                    if let Some((_, v)) = slot {
                        if let Some(s) = &mut v.percussion {
                            s.choke_at = s.choke_at.min(onset);
                        }
                    }
                } else if !earlier
                    && other_state.struck
                    && state.choked_by(other_state.pad, other_state.choke)
                {
                    own = own.min(other);
                }
            }
            if let Some((_, v)) = &mut voices[i] {
                if let Some(s) = &mut v.percussion {
                    s.struck = true;
                    s.choke_at = s.choke_at.min(own);
                }
            }
        }
        pool.next_strike = next;
    }
    /// Start a tine-family voice (Rhodes's graph) from its profile (a
    /// compiled instrument definition's); the voice reads only the profile.
    /// The engine must be prepared (`prepare_tine`) with the profile's noise
    /// burst, and the profile's instrument scope must match the one the first
    /// tine voice on the same bus started.
    pub fn start_tine(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: rhodes::TineProfile,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if !profile.valid() {
            return Err(Error::InvalidParameter);
        }
        let index = self.admit(
            id,
            params,
            route,
            instrument::InstrumentProfile::tine(&profile),
            None,
            Some(FamilyProfile::Tine(profile)),
            None,
        )?;
        if let Some((_, voice)) = self.voices[index].as_mut() {
            if let Some(rhodes) = voice.rhodes.as_mut() {
                rhodes.set_sustain(self.sustain, params.start_time);
            }
        }
        // Only schedule the additional contact check for possible pairs.
        // Either member can be admitted first by a sequencer.
        let mut incoming = false;
        // A key struck again strikes the same tine: an earlier note of it
        // still ringing past its key up (the Pedal, the sustain pedal) on
        // this bus fades out under the new strike.
        for (i, slot) in self.voices.iter_mut().enumerate() {
            let Some((_, voice)) = slot.as_mut() else {
                continue;
            };
            if i == index
                || voice.life.finished()
                || voice.bus != route.bus
                || voice.destination != route.destination
            {
                continue;
            }
            if let Some(rhodes) = voice.rhodes.as_mut() {
                if profile.reed_memory != rhodes.profile().reed_memory {
                    continue;
                }
                if !profile.reed_memory {
                    rhodes.restruck(params.midi, params.start_time);
                } else if rhodes.reed_key() == params.midi {
                    if voice.start < params.start_time {
                        incoming = true;
                    } else if voice.start > params.start_time {
                        rhodes.impact_pending = true;
                        self.reed_due = self.reed_due.min(voice.scheduled_frame);
                    }
                }
            }
        }
        if incoming {
            let (_, new) = self.voices[index].as_mut().unwrap();
            new.rhodes.as_mut().unwrap().impact_pending = true;
            self.reed_due = self.reed_due.min(new.scheduled_frame);
        }
        Ok(())
    }
    /// Resolve scheduled impacts in frame order before advancing a sample
    /// or dispatching voice workers. The ordinary render path only checks
    /// the due frame. No collection or allocation on the render thread.
    fn prepare_reed_impacts(&mut self) {
        self.reed_due = u64::MAX;
        let at = self.current_time();
        let Some(bank) = &self.rhodes_bank else {
            return;
        };
        let size = bank.sine.size() as f64;
        for i in 0..VOICES {
            let Some((_, new)) = &mut self.voices[i] else {
                continue;
            };
            let Some(state) = &mut new.rhodes else {
                continue;
            };
            if !state.impact_pending || new.life.finished() || state.stopped {
                continue;
            }
            if new.scheduled_frame > self.frame {
                self.reed_due = self.reed_due.min(new.scheduled_frame);
                continue;
            }
            state.impact_pending = false;
            let key = state.reed_key();
            let owner = (new.destination, new.bus);
            let mut last = f64::NEG_INFINITY;
            let mut transfer = None;
            for (j, slot) in self.voices.iter().enumerate() {
                let Some((_, old)) = slot else { continue };
                if i == j
                    || old.life.finished()
                    || old.start <= last
                    || (old.destination, old.bus) != owner
                {
                    continue;
                }
                let Some(reed) = &old.rhodes else { continue };
                if let Some(motion) = reed.reed_motion(key, at, &old.modes[0], size) {
                    last = old.start;
                    transfer = Some((j, motion));
                }
            }
            if let Some((j, motion)) = transfer {
                let (_, old) = self.voices[j].as_mut().unwrap();
                old.rhodes.as_mut().unwrap().yield_reed(at);
                let (_, new) = self.voices[i].as_mut().unwrap();
                new.rhodes.as_mut().unwrap().take_reed(motion, &mut new.modes[0]);
            }
        }
    }

    /// Start a string-family voice (Ice's graph) from its profiles (a
    /// compiled instrument definition's): `modes` carries the nine sources
    /// (frequencies, detunes, tables), the lowpass and sweep and the linear
    /// output envelope; `strings` the rest of the graph. The engine must be
    /// prepared (`prepare_strings`) with the profile's noise burst, and the
    /// instrument scope must match the one the first string voice on the
    /// same bus started.
    pub fn start_strings(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        modes: instrument::InstrumentProfile,
        strings: ice::StringProfile,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        self.check_route(route)?;
        if modes.has_organ()
            || modes.mode_mask != (1 << ice::SOURCES) - 1
            || (0..ice::SOURCES - 1).any(|i| modes.modes[i].waveform.is_none())
            || modes.modes[ice::SOURCES - 1].waveform.is_some()
            || !strings.valid()
        {
            return Err(Error::InvalidParameter);
        }
        self.admit(
            id,
            params,
            route,
            modes,
            None,
            Some(FamilyProfile::Strings(strings)),
            None,
        )
        .map(drop)
    }
    /// Start an Organ voice from its profile (a compiled instrument
    /// definition's): modal parts plus `organ::VoiceProfile`, as
    /// `InstrumentProfile::with_organ` builds them. `cabinet` selects a
    /// prepared Organ destination, which must be the route's destination
    /// (the cabinet, not the route, is checked against the prepared
    /// destinations), and the route's bus must be the one the cabinets were
    /// prepared for; `None` is the dry voice output at `route`. The host
    /// decides first-key percussion before building the profile.
    pub fn start_organ_profile(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        profile: instrument::InstrumentProfile,
        cabinet: Option<usize>,
        route: Route,
    ) -> Result<(), Error> {
        self.release_finished_piano_resources();
        match cabinet {
            None => self.check_route(route)?,
            Some(c) => {
                if c != route.destination || !self.cabinet_bus_is(route.bus) {
                    return Err(Error::InvalidParameter);
                }
            }
        }
        if !profile
            .organ_voice()
            .is_some_and(|organ| organ.valid(profile.mode_mask))
            || !profile.contacts().is_none_or(|c| c.valid())
        {
            return Err(Error::InvalidParameter);
        }
        self.admit(id, params, route, profile, None, None, cabinet)
            .map(drop)
    }
    /// Cabinet voices play into the cabinets' bus (unprepared cabinets are
    /// refused at admission as `NotPrepared`).
    fn cabinet_bus_is(&self, bus: usize) -> bool {
        self.organ_destinations.is_none() || self.cabinet_bus == bus
    }
    fn check_route(&self, route: Route) -> Result<(), Error> {
        if route.destination >= self.routing_destinations || route.bus >= instrument::BUSES {
            return Err(Error::InvalidParameter);
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn admit(
        &mut self,
        id: VoiceId,
        params: VoiceParams,
        route: Route,
        profile: instrument::InstrumentProfile,
        sampled: Option<(piano::SampledProfile, bool)>,
        family: Option<FamilyProfile>,
        cabinet: Option<usize>,
    ) -> Result<usize, Error> {
        let now = self.current_time();
        if self
            .voices
            .iter()
            .flatten()
            .any(|(candidate, voice)| *candidate == id && !voice.life.finished())
        {
            return Err(Error::DuplicateVoice);
        }
        // The voice is built in the voice storage's spare slot, not on the
        // audio thread's stack, and copied into its slot once admitted.
        let Some((staged_id, staged)) = self.voices.spare_mut() else {
            unreachable!("the staging slot is always filled");
        };
        *staged_id = id;
        ModalVoice::construct_into(
            staged,
            params,
            route.bus,
            self.sample_rate,
            now,
            &profile,
            family.as_ref(),
        )?;
        staged.destination = route.destination;
        if let Some((sampled, pending)) = sampled {
            staged.piano = Some(if pending {
                piano::State::pending_profile(self.sample_rate, params.start_time, sampled)?
            } else {
                piano::State::with_profile(
                    self.piano_bank.as_ref().ok_or(Error::NotPrepared)?,
                    self.sample_rate,
                    self.frame,
                    params.start_time,
                    sampled,
                )?
            });
        }
        let Some((_, voice)) = self.voices.spare() else {
            unreachable!("the staging slot is always filled");
        };
        if voice.ice.is_some() && self.ice_bank.is_none() {
            return Err(Error::NotPrepared);
        }
        if voice.rhodes.is_some() && self.rhodes_bank.is_none() {
            return Err(Error::NotPrepared);
        }
        // An Organ voice plays its bus's bound click burst, else the bank's
        // (a voice without a click needs only the prepared tables).
        if voice.organ.is_some() && self.organ_bank.is_none() && self.bus_burst(route.bus).is_none()
        {
            return Err(Error::NotPrepared);
        }
        // A family voice needs the burst its bank was prepared with, and
        // shares the instrument scope the first voice on its bus started.
        let scope = if let Some(state) = &voice.rhodes {
            let profile = state.profile();
            let burst = self
                .bus_burst(route.bus)
                .map_or(self.rhodes_bank.as_ref().unwrap().burst, |b| b.burst());
            if burst != profile.noise {
                return Err(Error::NotPrepared);
            }
            Some((ScopeFamily::Tine, profile.scope))
        } else if let Some(state) = &voice.ice {
            let profile = state.profile();
            let burst = self
                .bus_burst(route.bus)
                .map_or(self.ice_bank.as_ref().unwrap().burst, |b| b.burst());
            if burst != profile.noise {
                return Err(Error::NotPrepared);
            }
            Some((ScopeFamily::Strings, profile.scope))
        } else {
            None
        };
        if let Some((family, profile)) = scope {
            // A tine or string voice was admitted only with its bank, which
            // prepared the scope storage.
            if self.scopes.as_ref().expect("prepared scopes")[route.bus]
                .as_ref()
                .is_some_and(|(f, scope)| *f != family || *scope.profile() != profile)
            {
                return Err(Error::InvalidParameter);
            }
        }
        if let Some(click) = voice.organ.and_then(|o| o.profile.click) {
            let prepared = match self.bus_burst(route.bus) {
                Some(bound) => Some(bound.burst()),
                None => self.organ_bank.as_ref().and_then(organ::Bank::burst),
            };
            if Some(click.burst) != prepared {
                return Err(Error::InvalidParameter);
            }
        }
        let rhodes = voice.rhodes.is_some();
        let index = self
            .voices
            .iter()
            .position(|slot| slot.as_ref().is_none_or(|(_, voice)| voice.life.finished()))
            .ok_or(Error::Capacity)?;
        if rhodes {
            self.rhodes_bank.as_mut().unwrap().delays[index].reset();
            let scopes = self.scopes.as_mut().expect("prepared scopes");
            if let (Some((family, profile)), None) = (scope, &scopes[route.bus]) {
                scopes[route.bus] = Some((family, scope::Scope::new(self.frame, profile)));
            }
        }
        if let Some(destination) = cabinet {
            self.organ_destinations
                .as_mut()
                .ok_or(Error::NotPrepared)?
                .activate(destination, self.frame)?;
            if let Some((_, staged)) = self.voices.spare_mut() {
                staged.organ_destination = Some(destination);
            }
        }
        if let Some((
            _,
            ModalVoice {
                piano: Some(state), ..
            },
        )) = self.voices.spare_mut()
        {
            if state.ready() {
                state.retain(self.piano_bank.as_mut().unwrap())?;
            }
        }
        // A copy between two places in the storage (voices are `Copy`).
        // Both are borrowed first: `voices[index] = ..` would evaluate the
        // voice into a stack temporary before the overloaded index.
        let (slots, staged) = self.voices.slots_and_spare();
        slots[index] = *staged;
        // A reused storage slot is a newly connected voice. Routed buses
        // retain connection order, rather than moving it ahead of old keys.
        if let Some(position) = self.voice_order[..self.voice_order_len]
            .iter()
            .position(|i| *i == index)
        {
            self.voice_order
                .copy_within(position + 1..self.voice_order_len, position);
            self.voice_order_len -= 1;
        }
        self.voice_order[self.voice_order_len] = index;
        self.voice_order_len += 1;
        if let Some((ScopeFamily::Strings, profile)) = scope {
            let scopes = self.scopes.as_mut().expect("prepared scopes");
            if scopes[route.bus].is_none() {
                scopes[route.bus] =
                    Some((ScopeFamily::Strings, scope::Scope::new(self.frame, profile)));
            }
        }
        Ok(index)
    }
    /// The hand-written start commands: each builds its built-in profile from
    /// today's constants and admits it on the bus of its kind
    /// (`Instrument::code`). Parity reference only.
    #[cfg(feature = "reference")]
    fn reference_start(&mut self, command: Command, destination: usize) -> Result<(), Error> {
        use instrument::{Instrument as I, InstrumentProfile as P};
        let rate = self.sample_rate;
        let route = |instrument: I| Route {
            destination,
            bus: instrument.code() as usize,
        };
        match command {
            Command::Start { id, params } => {
                self.reference_instrument(id, I::Glass, params, false, route(I::Glass))
            }
            Command::StartInstrument {
                id,
                instrument,
                params,
            } => self.reference_instrument(id, instrument, params, false, route(instrument)),
            Command::StartPendingPiano {
                id,
                instrument,
                params,
            } => {
                if !matches!(instrument, I::Piano | I::Felt) {
                    return Err(Error::InvalidParameter);
                }
                if self.piano_bank.is_none() {
                    return Err(Error::NotPrepared);
                }
                self.reference_instrument(id, instrument, params, true, route(instrument))
            }
            Command::StartOrgan {
                id,
                params,
                options,
                destination: cabinet,
            } => {
                if cabinet.is_some() && !self.cabinet_bus_is(route(I::Organ).bus) {
                    return Err(Error::InvalidParameter);
                }
                let profile = P::organ(rate, params, options)?;
                self.admit(id, params, route(I::Organ), profile, None, None, cabinet)
                    .map(drop)
            }
            _ => Err(Error::InvalidParameter),
        }
    }
    #[cfg(feature = "reference")]
    fn reference_instrument(
        &mut self,
        id: VoiceId,
        instrument: instrument::Instrument,
        params: VoiceParams,
        pending: bool,
        route: Route,
    ) -> Result<(), Error> {
        use instrument::{Instrument as I, InstrumentProfile as P};
        let rate = self.sample_rate;
        let profile = P::new(instrument, rate, params)?;
        let (sampled, family) = match instrument {
            I::Piano | I::Felt => (
                Some((
                    piano::SampledProfile::new(rate, params, instrument == I::Felt)?,
                    pending,
                )),
                None,
            ),
            I::Rhodes => (
                None,
                Some(FamilyProfile::Tine(rhodes::TineProfile::new(params))),
            ),
            I::Ice => (
                None,
                Some(FamilyProfile::Strings(ice::StringProfile::new(params))),
            ),
            _ => (None, None),
        };
        // The hand-written Waves voice checked its tables after building.
        if instrument == I::Waves && self.waveforms.is_none() {
            ModalVoice::construct(params, route.bus, rate, self.current_time(), profile, None)?;
            return Err(Error::NotPrepared);
        }
        self.admit(id, params, route, profile, sampled, family, None)
            .map(drop)
    }
    pub fn command(&mut self, command: Command) -> Result<(), Error> {
        self.release_finished_piano_resources();
        let now = self.current_time();
        match command {
            Command::OrganSpeed { speed } => {
                return self
                    .organ_destinations
                    .as_mut()
                    .ok_or(Error::NotPrepared)?
                    .speed(speed)
            }
            Command::OrganChorus { chorus } => {
                return self
                    .organ_destinations
                    .as_mut()
                    .ok_or(Error::NotPrepared)?
                    .chorus(chorus)
            }
            _ => {}
        }
        #[cfg(feature = "reference")]
        if matches!(
            command,
            Command::Start { .. }
                | Command::StartInstrument { .. }
                | Command::StartPendingPiano { .. }
                | Command::StartOrgan { .. }
        ) {
            return self.reference_start(command, 0);
        }
        let id = match command {
            #[cfg(feature = "reference")]
            Command::Start { .. }
            | Command::StartInstrument { .. }
            | Command::StartOrgan { .. }
            | Command::StartPendingPiano { .. } => unreachable!(),
            Command::OrganSpeed { .. } | Command::OrganChorus { .. } => unreachable!(),
            Command::Release { id, .. }
            | Command::Stop { id }
            | Command::PitchBend { id, .. }
            | Command::Volume { id, .. }
            | Command::Clean { id }
            | Command::Live { id, .. }
            | Command::Legato { id, .. } => id,
        };
        let (index, (_, voice)) = self
            .voices
            .iter_mut()
            .enumerate()
            .filter_map(|(i, v)| v.as_mut().map(|v| (i, v)))
            .find(|(_, (candidate, _))| *candidate == id)
            .ok_or(Error::UnknownVoice)?;
        match command {
            #[cfg(feature = "reference")]
            Command::Start { .. }
            | Command::StartInstrument { .. }
            | Command::StartOrgan { .. }
            | Command::StartPendingPiano { .. } => unreachable!(),
            Command::OrganSpeed { .. } | Command::OrganChorus { .. } => unreachable!(),
            Command::Release { at, .. } => {
                let at = at.unwrap_or(now);
                if !at.is_finite() {
                    return Err(Error::InvalidParameter);
                }
                voice.release(at, now);
            }
            Command::Stop { .. } => voice.stop(now),
            Command::PitchBend { semitones, .. } => {
                if !semitones.is_finite() {
                    return Err(Error::InvalidParameter);
                }
                if let Some(piano) = &mut voice.piano {
                    if voice.life.held() {
                        let bend = semitones.clamp(-2.0, 2.0);
                        piano.bend(bend)?;
                        voice.pitch_bend = bend;
                    }
                } else {
                    voice.pitch_bend(semitones, self.frame, self.sample_rate);
                }
            }
            Command::Volume { value, .. } => {
                if !param(value).is_finite() {
                    return Err(Error::InvalidParameter);
                }
                voice.volume(value, self.frame, self.sample_rate);
            }
            Command::Clean { .. } => voice.life = voice.life.finish(),
            Command::Legato { midi, tone, .. } => {
                if !midi.is_finite() {
                    return Err(Error::InvalidParameter);
                }
                let rate = self.sample_rate;
                let (key, seconds) = match (&voice.synth, &voice.slide) {
                    (Some(state), _) => (state.key(), state.glide_seconds()),
                    (None, Some(slide)) => (slide.key, slide.seconds),
                    (None, None) => return Err(Error::InvalidParameter),
                };
                // An exponential slide, a third of the glide to 1/e.
                let tau = f64::from(seconds).max(1e-3) / 3.0;
                if let (Some(slide), Some(tone)) = (&mut voice.slide, tone) {
                    slide.aim(tone, voice.level as f32);
                }
                voice.legato[1] = ((midi - key) * 100.0) as f32;
                voice.legato[2] = (1.0 - (-1.0 / (tau * rate)).exp()) as f32;
            }
            Command::Live { values, .. } => {
                if let Some(state) = &mut voice.synth {
                    if values.synth.mask != 0 {
                        state.set_live(values.synth);
                    }
                }
                if voice.bowed && values.bowed.mask != 0 {
                    if let Some(section) = self
                        .bowed
                        .as_mut()
                        .and_then(|pool| pool.sections.get_mut(index))
                    {
                        section.set_live(values.bowed);
                    }
                }
            }
        }
        Ok(())
    }
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), Error> {
        if left.len() != right.len() {
            return Err(Error::UnequalChannels);
        }
        for (left, right) in left.iter_mut().zip(right.iter_mut()) {
            let mut sum = [0.0_f32; 2];
            self.render_frame(
                false,
                false,
                None,
                |_| None,
                |_, _, _, sample| {
                    sum[0] += sample[0];
                    sum[1] += sample[1];
                },
            )?;
            *left = sum[0];
            *right = sum[1];
        }
        Ok(())
    }
    /// Render one frame without collapsing its destination/instrument identity.
    /// Routed voices follow connection order, including reused storage slots;
    /// shared modulation advances once. Legacy process() keeps its original sum.
    /// The sink is synchronous DSP code and must not allocate or do host work.
    pub fn render_routed(
        &mut self,
        mut emit: impl FnMut(usize, usize, [f32; 2]),
    ) -> Result<(), Error> {
        self.render_routed_voices(|_, destination, bus, sample| emit(destination, bus, sample))
    }
    /// [`Self::render_routed`], naming the voice of each sample (`None`:
    /// an Organ destination's cabinet, which sums its voices), so a host
    /// can keep each voice on the route it started with.
    pub fn render_routed_voices(
        &mut self,
        emit: impl FnMut(Option<VoiceId>, usize, usize, [f32; 2]),
    ) -> Result<(), Error> {
        self.render_routed_with_cache(false, None, |_| None, emit)
    }
    fn render_routed_with_cache(
        &mut self,
        prepared: bool,
        staged_submix: Option<&[usize]>,
        cached: impl Fn(usize) -> Option<CachedVoiceFrame>,
        emit: impl FnMut(Option<VoiceId>, usize, usize, [f32; 2]),
    ) -> Result<(), Error> {
        if self
            .organ_destinations
            .as_ref()
            .is_some_and(|d| d.len() > self.routing_destinations)
        {
            return Err(Error::InvalidParameter);
        }
        self.render_frame(true, prepared, staged_submix, cached, emit)
    }
    fn advance_voice_clocks(&mut self) {
        // The tonewheel generator turns while keys are on it (stopped, its
        // wheels keep their phases to one another, all a key can hear).
        if self.wheels_busy {
            if let Some(wheels) = &mut self.wheels {
                wheels.advance();
            }
        }
        self.wheels_busy = false;
        // Each bus's motor shaft turns on.
        let rate = self.sample_rate;
        for m in self.motors.iter_mut().filter(|m| m.active) {
            m.phase += m.speed / rate;
            m.phase -= m.phase.floor();
        }
        // Live drawbar levels glide toward their targets.
        let glide = (1.0 - (-1.0 / (DRAWBAR_GLIDE_SECONDS * self.sample_rate)).exp()) as f32;
        for d in self
            .drawbars
            .iter_mut()
            .flat_map(|d| d.iter_mut())
            .filter(|d| d.active)
        {
            for (value, target) in d.value.iter_mut().zip(d.target) {
                *value += (target - *value) * glide;
            }
        }
        // Each instrument scope advances once per frame while its family's
        // rule holds for one of the voices on its bus.
        let mut advance = [false; instrument::BUSES];
        let scoped = self
            .scopes
            .as_ref()
            .is_some_and(|scopes| scopes.iter().any(Option::is_some));
        if scoped {
            for &slot in &self.voice_order[..self.voice_order_len] {
                let Some((_, voice)) = &self.voices[slot] else { continue };
                if voice.life.finished() || advance[voice.bus] {
                    continue;
                }
                advance[voice.bus] = if voice.rhodes.is_some() {
                    true
                } else {
                    voice.ice.as_ref().is_some_and(|s| s.tape().is_some())
                        && self.frame / 128 >= voice.scheduled_frame / 128
                        && voice.modes[..8].iter().any(|mode| {
                            mode.connected && self.frame / 128 < mode.stop_frame.div_ceil(128)
                        })
                };
            }
        }
        for (bus, scope) in self
            .scopes
            .iter_mut()
            .flat_map(|s| s.iter_mut())
            .enumerate()
        {
            match scope {
                Some((ScopeFamily::Strings, scope)) if advance[bus] => scope.next(
                    self.frame,
                    &self.waveforms.as_ref().expect("prepared waveforms").sine,
                ),
                Some((ScopeFamily::Tine, scope)) if advance[bus] => scope.next(
                    self.frame,
                    &self
                        .rhodes_bank
                        .as_ref()
                        .expect("prepared Rhodes bank")
                        .sine,
                ),
                _ => {}
            }
        }
    }
    fn render_frame(
        &mut self,
        routed: bool,
        prepared: bool,
        staged_submix: Option<&[usize]>,
        cached: impl Fn(usize) -> Option<CachedVoiceFrame>,
        mut emit: impl FnMut(Option<VoiceId>, usize, usize, [f32; 2]),
    ) -> Result<(), Error> {
        if !prepared {
            if self.frame >= self.reed_due {
                self.prepare_reed_impacts();
            }
            self.advance_voice_clocks();
            self.strike_percussion();
            self.prepare_piano_chords(self.frame.saturating_add(1));
        }
        // Direct voices in a staged block have already reached the mix.
        // The bridge and cabinet still need their input on each frame.
        let order = staged_submix.unwrap_or(&self.voice_order[..self.voice_order_len]);
        let count = if routed { order.len() } else { VOICES };
        for position in 0..count {
            let index = if routed {
                order[position]
            } else {
                position
            };
            let slot = &mut self.voices[index];
            let Some((id, voice)) = slot else {
                continue;
            };
            let id = Some(*id);
            if let Some(result) = cached(index) {
                if let Some(err) = result.error {
                    return Err(err);
                }
                if let Some(sample) = result.sample {
                    if let Some(destination) = voice.organ_destination {
                        self.organ_destinations
                            .as_mut()
                            .expect("prepared cabinets")
                            .add(destination, sample[0]);
                    } else {
                        if let Some(bank) = voice
                            .resonator
                            .as_ref()
                            .and_then(|s| self.open_strings.as_mut()?.get_mut(s.bank as usize))
                        {
                            bank.input += 0.5 * (sample[0] + sample[1]);
                        }
                        if staged_submix.is_none() {
                            emit(id, voice.destination, voice.bus, sample);
                        }
                    }
                }
                continue;
            }
            if voice.percussion.is_some() {
                let pool = self
                    .percussion
                    .as_mut()
                    .expect("prepared percussion voices");
                if let Some(sample) = voice.sample_percussion(
                    &mut pool.voices[index],
                    self.piano_bank.as_ref(),
                    self.frame,
                    self.sample_rate,
                ) {
                    emit(id, voice.destination, voice.bus, sample);
                }
                continue;
            }
            if voice.resonator.is_some() {
                let pool = self.resonators.as_mut().expect("prepared resonator voices");
                if let Some(sample) = voice.sample_resonator(
                    &mut pool.slots[index],
                    self.frame,
                    self.sample_rate,
                    self.sustain,
                    self.render_end,
                ) {
                    if let (Some(state), Some(id)) = (voice.resonator.as_mut(), id) {
                        if let Some(stop) = state
                            .take_landing()
                            .filter(|_| self.landed_count < self.landed.len())
                        {
                            self.landed[self.landed_count] = (id.0, stop);
                            self.landed_count += 1;
                        }
                    }
                    let bank = voice.resonator.as_ref().map_or(u8::MAX, |s| s.bank);
                    if let Some(bank) = self
                        .open_strings
                        .as_mut()
                        .and_then(|banks| banks.get_mut(usize::from(bank)))
                    {
                        bank.input += 0.5 * (sample[0] + sample[1]);
                    }
                    emit(id, voice.destination, voice.bus, sample);
                }
                continue;
            }
            if voice.piano.is_some() {
                let sample = voice.sample_piano(
                    self.piano_bank.as_ref().expect("prepared Piano samples"),
                    self.frame,
                    self.sample_rate,
                )?;
                emit(id, voice.destination, voice.bus, sample);
                continue;
            }
            if voice.rhodes.is_some() {
                // After a patch swap the old disconnected slot may remain
                // until reuse, while its instrument bus has released the LFO.
                if voice.life.finished() {
                    continue;
                }
                let noise = self
                    .bursts
                    .as_ref()
                    .and_then(|b| b[voice.bus].as_ref())
                    .map(blocks::PreparedBurst::noise);
                let scope = &self.scopes.as_ref().expect("prepared tine scope")[voice.bus]
                    .as_ref()
                    .unwrap()
                    .1;
                let (tables, delays) = self
                    .rhodes_bank
                    .as_mut()
                    .expect("prepared tine bank")
                    .parts();
                if let Some(sample) = voice.sample_tine(
                    tables,
                    &mut delays[index],
                    scope,
                    noise,
                    self.frame,
                    self.sample_rate,
                ) {
                    emit(id, voice.destination, voice.bus, sample);
                }
                continue;
            }
            let sample = voice.sample(
                self.frame,
                self.sample_rate,
                self.waveforms.as_ref(),
                self.ice_bank.as_ref().map(|bank| {
                    let noise = self
                        .bursts
                        .as_ref()
                        .and_then(|bursts| bursts[voice.bus].as_ref())
                        .map_or(&bank.noise[..], blocks::PreparedBurst::noise);
                    (bank, noise)
                }),
                self.scopes
                    .as_ref()
                    .and_then(|scopes| scopes[voice.bus].as_ref())
                    .map(|(_, scope)| scope as &dyn scope::Read),
                self.bursts
                    .as_ref()
                    .and_then(|bursts| bursts[voice.bus].as_ref())
                    .map(blocks::PreparedBurst::noise)
                    .or(self.organ_bank.as_ref().map(organ::Bank::click)),
                self.drawbars
                    .as_ref()
                    .and_then(|d| {
                        // A track whose voices play through its own chain
                        // (its sound slot) plays that chain's drawbars.
                        (voice.destination < instrument::INPUT_BUSES)
                            .then(|| &d[instrument::input_bus(voice.destination)])
                            .filter(|d| d.active)
                            .or(Some(&d[voice.bus]).filter(|d| d.active))
                    })
                    .map(|d| &d.value),
                // A track whose voices play through its own chain turns
                // that chain's motor, as with the drawbars.
                (voice.destination < instrument::INPUT_BUSES)
                    .then(|| &self.motors[instrument::input_bus(voice.destination)])
                    .filter(|m| m.active)
                    .or(Some(&self.motors[voice.bus]).filter(|m| m.active))
                    .map_or(0.0, BusMotor::closing),
                self.wheels.as_deref().map(|w| (&w.out, &w.leak)),
                self.partials
                    .as_mut()
                    .and_then(|pool| pool.banks.get_mut(index)),
                self.bowed
                    .as_mut()
                    .and_then(|pool| pool.sections.get_mut(index)),
            );
            if !prepared {
                self.wheels_busy |= voice.wheel_leak >= 0.0 && !voice.life.finished();
            }
            if let Some(destination) = voice.organ_destination {
                self.organ_destinations
                    .as_mut()
                    .expect("prepared Organ destinations")
                    .add(destination, sample[0]);
            } else {
                emit(id, voice.destination, voice.bus, sample);
            }
        }
        if let Some(destinations) = &mut self.organ_destinations {
            let bus = self.cabinet_bus;
            if routed {
                destinations
                    .sample_routed(|destination, sample| emit(None, destination, bus, sample))?;
            } else {
                // Preserve the legacy grouping: first sum all cabinet outputs,
                // then add that sum to the direct voice sum exactly once.
                emit(None, 0, bus, destinations.sample()?);
            }
        }
        self.land_followers();
        if self.frame.is_multiple_of(resonator_voice::BEND_FRAMES) {
            self.fold_followers(&cached);
        }
        self.render_open_strings(&cached, &mut emit);
        self.frame += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// The settle's table jump and lanes are the walk, bit for bit: every
    /// seed bit, rates from the schema's slowest to the fastest, every
    /// length up to the cap.
    #[test]
    fn the_drift_settle_is_the_walk_bit_for_bit() {
        for (k, hz) in [0.01, 0.05, 0.3, 0.4, 2.0, 9.0, 40.0].into_iter().enumerate() {
            for (start, midi) in [(0.0, 60.0), (1.234_567, 21.0), (93.75, 108.0), (0.012, 64.5)] {
                let fresh = || super::Drift::new(9.0 + k as f64, hz, 48_000.0, start, midi);
                for walks in [0usize, 1, 2, 11, 1000, 1590, 20_000] {
                    let (mut one, mut fast) = (fresh(), fresh());
                    for _ in 0..walks {
                        one.walk();
                    }
                    fast.settle(walks);
                    assert_eq!(one.seed, fast.seed, "{hz} {walks}");
                    for i in 0..crate::instrument::MAX_SOURCES {
                        assert_eq!(one.state[i][0].to_bits(), fast.state[i][0].to_bits(), "{hz} {walks} {i}");
                        assert_eq!(one.state[i][1].to_bits(), fast.state[i][1].to_bits(), "{hz} {walks} {i}");
                    }
                }
            }
        }
        // Every bit of the seed through the jump.
        for bit in 0..32 {
            let mut x = 1u32 << bit;
            let jumped = super::DRIFT_JUMP[(bit / 8) as usize][((x >> (8 * (bit / 8))) & 0xff) as usize];
            for _ in 0..crate::instrument::MAX_SOURCES {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
            }
            assert_eq!(jumped, x);
        }
    }
    use super::*;
    /// A target at rest answers inline; it is bit for bit the full
    /// evaluation (`value_moving`) at every frame, through glides that
    /// settle, retarget, and rest between.
    #[test]
    fn a_resting_target_is_evaluated_as_a_moving_one() {
        let rate = 48000.0;
        let mut fast = Target::constant(0.5);
        let mut full = fast;
        let events: [(u64, f64, f64); 4] = [(100, 1.0, 0.01), (9000, 0.0, 0.002), (30000, 0.25, 0.05), (90000, 0.25, 0.01)];
        let mut next = 0;
        for frame in 0..140_000u64 {
            if next < events.len() && events[next].0 == frame {
                let (_, v, tau) = events[next];
                fast.set(v, frame, tau, rate);
                full.set(v, frame, tau, rate);
                next += 1;
            }
            let (a, b) = (fast.value(frame, rate), full.value_moving(frame, rate));
            assert_eq!(a.to_bits(), b.to_bits(), "frame {frame}");
            assert_eq!(fast.last_frame, full.last_frame);
        }
        assert!(!fast.active, "the last glide settled");
    }
    fn voice() -> GlassEngine<4> {
        let mut engine = GlassEngine::new(48000.0).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams::default(),
            })
            .unwrap();
        engine
    }
    #[test]
    fn finished_routes_stay_queryable_and_reconnected_keys_join_last() {
        let mut engine = voice();
        let start = |id| Command::Start {
            id: VoiceId(id),
            params: GlassParams::default(),
        };
        engine.command(start(2)).unwrap();
        engine.command(start(3)).unwrap();
        engine
            .render_command(VoiceId(2), RenderCommand::Disconnect)
            .unwrap();
        engine.finish_routed_block();
        engine.finish_routed_block();
        assert!(engine.state(VoiceId(2)).unwrap().ended);
        for (id, activity) in engine.voice_activity() {
            let state = engine.state(id).unwrap();
            assert_eq!(activity.ended, state.ended);
            assert_eq!(activity.source_ended, state.source_ended);
            assert_eq!(activity.rhodes_output, engine.rhodes_output_value(id));
        }
        let order = |engine: &mut GlassEngine<4>| {
            let mut ids = Vec::new();
            engine
                .render_routed_voices(|id, _, _, _| ids.push(id.unwrap().0))
                .unwrap();
            ids
        };
        assert_eq!(order(&mut engine), [1, 3]);
        engine
            .command(Command::Start {
                id: VoiceId(4),
                params: GlassParams {
                    start_time: engine.current_time(),
                    ..GlassParams::default()
                },
            })
            .unwrap();
        engine.finish_routed_block();
        assert_eq!(order(&mut engine), [1, 3, 4]);
        assert_eq!(engine.active_voices(), 3);
    }

    #[test]
    fn chunk_boundaries_do_not_change_samples() {
        let mut a = voice();
        let mut b = voice();
        let mut al = [0.0; 1000];
        let mut ar = [0.0; 1000];
        let mut bl = [0.0; 1000];
        let mut br = [0.0; 1000];
        a.process(&mut al, &mut ar).unwrap();
        for (left, right) in bl.chunks_mut(73).zip(br.chunks_mut(73)) {
            b.process(left, right).unwrap();
        }
        assert_eq!(al, bl);
        assert_eq!(ar, br);
        assert!(al.iter().any(|x| x.abs() > 0.01));
    }
    #[test]
    fn automated_fractional_onset_and_retargeting_ignore_host_chunks() {
        let render = |chunk| {
            let mut engine = GlassEngine::<1>::new(44100.0).unwrap();
            engine
                .command(Command::Start {
                    id: VoiceId(1),
                    params: GlassParams {
                        start_time: 0.100013,
                        ..GlassParams::default()
                    },
                })
                .unwrap();
            engine
                .command(Command::PitchBend {
                    id: VoiceId(1),
                    semitones: 1.5,
                })
                .unwrap();
            let mut left = [0.0; 16000];
            let mut right = [0.0; 16000];
            for (a, b) in left[..12345]
                .chunks_mut(chunk)
                .zip(right[..12345].chunks_mut(chunk))
            {
                engine.process(a, b).unwrap();
            }
            engine
                .command(Command::PitchBend {
                    id: VoiceId(1),
                    semitones: -2.0,
                })
                .unwrap();
            engine
                .command(Command::Volume {
                    id: VoiceId(1),
                    value: 0.25,
                })
                .unwrap();
            for (a, b) in left[12345..]
                .chunks_mut(chunk)
                .zip(right[12345..].chunks_mut(chunk))
            {
                engine.process(a, b).unwrap();
            }
            left
        };
        assert_eq!(render(16000), render(73));
        assert_eq!(render(128), render(257));
    }
    #[test]
    fn late_release_clamps_audio_endpoints_but_keeps_logical_fade() {
        let mut voice = GlassVoice::new(
            GlassParams {
                start_time: 0.01,
                ..GlassParams::default()
            },
            instrument::Instrument::Glass,
            48000.0,
            0.0,
        )
        .unwrap();
        voice.release(0.1, 0.256);
        assert_eq!(voice.envelope_sample(0.256), 0.504_f32);
        assert!(
            (voice.envelope_sample(0.4) as f64 - 0.504 * (0.555 - 0.4) / (0.555 - 0.256)).abs()
                < 1e-7
        );
        assert_eq!(voice.envelope_sample(0.555), 0.0);
        voice.stop(0.3);
        let logical_level = 0.504 * (0.555 - 0.3) / (0.555 - 0.1);
        assert!((voice.envelope_sample(0.3) as f64 - logical_level).abs() < 1e-7);
        let mut expired = GlassVoice::new(
            GlassParams::default(),
            instrument::Instrument::Glass,
            48000.0,
            0.0,
        )
        .unwrap();
        expired.release(0.1, 0.7);
        assert_eq!(expired.envelope_sample(0.7), 0.0);
    }
    #[test]
    fn pending_bend_starts_at_first_oscillator_quantum() {
        let mut voice = GlassVoice::new(
            GlassParams {
                start_time: 0.100013,
                ..GlassParams::default()
            },
            instrument::Instrument::Glass,
            48000.0,
            0.0,
        )
        .unwrap();
        voice.pitch_bend(1.5, 0, 48000.0);
        assert_eq!(
            voice.sample(4800, 48000.0, None, None, None, None, None, 0.0, None, None, None),
            [0.0; 2]
        );
        assert_eq!(
            voice.sample(4801, 48000.0, None, None, None, None, None, 0.0, None, None, None),
            [0.0; 2]
        );
        assert_eq!(voice.modes[0].bend.start, 4736.0 / 48000.0);
        assert_eq!(voice.modes[0].bend.value, 0.0);
        assert!(
            voice.sample(4802, 48000.0, None, None, None, None, None, 0.0, None, None, None)[0]
                > 0.0
        );
        assert!(voice.modes[0].bend.value > 0.0 && voice.modes[0].bend.value < 1.0);
    }
    #[test]
    fn release_before_onset_is_silent_and_reclaimed() {
        let mut engine = GlassEngine::<1>::new(48000.0).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams {
                    start_time: 0.1,
                    ..GlassParams::default()
                },
            })
            .unwrap();
        engine.command(Command::Stop { id: VoiceId(1) }).unwrap();
        let mut left = [0.0; 12000];
        let mut right = [0.0; 12000];
        engine.process(&mut left, &mut right).unwrap();
        assert!(left.iter().all(|x| *x == 0.0));
        assert_eq!(engine.active_voices(), 0);
    }
    #[test]
    fn scheduled_release_blocks_later_bends_and_stop_reanchors_fade() {
        let mut engine = voice();
        engine
            .command(Command::PitchBend {
                id: VoiceId(1),
                semitones: 8.0,
            })
            .unwrap();
        engine
            .command(Command::Release {
                id: VoiceId(1),
                at: Some(0.5),
            })
            .unwrap();
        engine
            .command(Command::PitchBend {
                id: VoiceId(1),
                semitones: -2.0,
            })
            .unwrap();
        assert_eq!(engine.state(VoiceId(1)).unwrap().pitch_bend, 2.0);
        let mut left = [0.0; 4800];
        let mut right = [0.0; 4800];
        engine.process(&mut left, &mut right).unwrap();
        engine.command(Command::Stop { id: VoiceId(1) }).unwrap();
        engine.process(&mut left, &mut right).unwrap();
        assert!(left[500..].iter().all(|x| *x == 0.0));
    }
    #[test]
    fn high_modes_are_omitted_and_capacity_is_explicit() {
        let mut engine = GlassEngine::<1>::new(44100.0).unwrap();
        let params = GlassParams {
            midi: 108.0,
            ..GlassParams::default()
        };
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params,
            })
            .unwrap();
        assert_eq!(engine.state(VoiceId(1)).unwrap().mode_count, 3);
        assert_eq!(
            engine.command(Command::Start {
                id: VoiceId(2),
                params
            }),
            Err(Error::Capacity)
        );
        engine.command(Command::Clean { id: VoiceId(1) }).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(2),
                params,
            })
            .unwrap();
    }
    #[test]
    fn authoritative_envelope_does_not_recompute_level_or_stop_sources() {
        let mut engine = voice();
        engine
            .render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at: 0.0,
                    held: 0.123,
                    duration: 0.5,
                },
            )
            .unwrap();
        let voice = &engine.voices[0].as_ref().unwrap().1;
        assert_eq!(voice.fade.unwrap().level, 0.123);
        assert_eq!(voice.envelope_sample(0.25), (param(0.123) * 0.5) as f32);
        assert!(voice.modes.iter().all(|mode| mode.stop.is_infinite()));
        assert!(voice.clean_at.is_infinite());
        assert!(!voice.state().released);
    }
    #[test]
    fn source_effects_preserve_independent_targets_and_cannot_restart_ended_sources() {
        let mut engine = voice();
        engine
            .render_command(
                VoiceId(1),
                RenderCommand::Detune {
                    mode: 1,
                    cents: 130.0,
                    requested_at: 0.0,
                    tau: 0.025,
                },
            )
            .unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::StopMode { mode: 2, at: 0.001 })
            .unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::CleanMode { mode: 3 })
            .unwrap();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::StopMode { mode: 2, at: 10.0 })
            .unwrap();
        let voice = &engine.voices[0].as_ref().unwrap().1;
        assert_eq!(voice.modes[0].bend.target, 0.0);
        assert_eq!(voice.modes[1].bend.target, 130.0);
        assert!(voice.modes[2].ended);
        assert!(!voice.modes[3].connected);
        assert!(voice.fade.is_none());
        assert!(voice.clean_at.is_infinite());
        assert_eq!(
            engine.render_command(
                VoiceId(1),
                RenderCommand::Detune {
                    mode: 0,
                    cents: 2.0,
                    requested_at: 1.0,
                    tau: 0.025,
                }
            ),
            Err(Error::InvalidParameter)
        );
    }
    #[test]
    fn shared_profile_matches_source_construction_and_render_effects_are_chunk_invariant() {
        assert_eq!(
            GlassProfile::new(44100.0, 108.0, 0.7, 0.7)
                .unwrap()
                .mode_mask,
            7
        );
        let mut a = voice();
        let mut b = voice();
        for engine in [&mut a, &mut b] {
            engine
                .render_command(
                    VoiceId(1),
                    RenderCommand::Detune {
                        mode: 2,
                        cents: -117.0,
                        requested_at: 0.0,
                        tau: 0.025,
                    },
                )
                .unwrap();
            engine
                .render_command(
                    VoiceId(1),
                    RenderCommand::Envelope {
                        at: 0.012,
                        held: 0.37,
                        duration: 0.025,
                    },
                )
                .unwrap();
        }
        let (mut al, mut ar, mut bl, mut br) = ([0.0; 4096], [0.0; 4096], [0.0; 4096], [0.0; 4096]);
        a.process(&mut al, &mut ar).unwrap();
        for (l, r) in bl.chunks_mut(37).zip(br.chunks_mut(37)) {
            b.process(l, r).unwrap();
        }
        assert_eq!(al, bl);
        assert_eq!(ar, br);
    }
    #[test]
    fn observed_suspension_advances_only_the_bounded_host_clock() {
        let mut engine = voice();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        let before = engine.voices[0].as_ref().unwrap().1;
        engine.resume_suspended_frame(384, 256).unwrap();
        let after = engine.voices[0].as_ref().unwrap().1;
        assert_eq!(before.modes[0].phase, after.modes[0].phase);
        assert_eq!(before.filter.0.history(), after.filter.0.history());
        assert_eq!(engine.frame(), 384);
        assert_eq!(
            engine.resume_suspended_frame(256, 256),
            Err(Error::InvalidParameter)
        );
        assert_eq!(
            engine.resume_suspended_frame(768, 256),
            Err(Error::InvalidParameter)
        );
        assert_eq!(
            engine.resume_suspended_frame(512, 129),
            Err(Error::InvalidParameter)
        );
        assert_eq!(
            engine.resume_suspended_frame(512, 16_512),
            Err(Error::InvalidParameter)
        );
        assert_eq!(
            engine.resume_suspended_frame(385, 256),
            Err(Error::InvalidParameter)
        );
        assert_eq!(engine.frame(), 384);
    }
    #[test]
    fn suspension_never_replays_a_finished_voices_idle_target_history() {
        let mut engine = voice();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::Disconnect)
            .unwrap();
        let before = engine.voices[0].as_ref().unwrap().1;
        engine.process(&mut [0.0; 1024], &mut [0.0; 1024]).unwrap();
        engine
            .resume_suspended_frame(engine.frame() + 256, 256)
            .unwrap();
        let after = engine.voices[0].as_ref().unwrap().1;
        assert!(after.life.finished());
        assert_eq!(after.volume.last_frame, before.volume.last_frame);
        for (before, after) in before.modes.iter().zip(after.modes.iter()) {
            assert_eq!(after.bend.last_frame, before.bend.last_frame);
            assert_eq!(after.bend.value, before.bend.value);
        }
    }
    #[test]
    fn suspension_skips_disconnected_mode_targets_but_advances_live_targets() {
        let mut engine = voice();
        engine
            .command(Command::PitchBend {
                id: VoiceId(1),
                semitones: 1.0,
            })
            .unwrap();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::CleanMode { mode: 0 })
            .unwrap();
        let before = engine.voices[0].as_ref().unwrap().1.modes[0];
        engine.process(&mut [0.0; 1024], &mut [0.0; 1024]).unwrap();
        engine
            .resume_suspended_frame(engine.frame() + 256, 256)
            .unwrap();
        let after = engine.voices[0].as_ref().unwrap().1;
        assert!(!after.life.finished());
        assert!(!after.modes[0].connected);
        assert_eq!(after.modes[0].bend.last_frame, before.bend.last_frame);
        assert_eq!(after.modes[0].bend.value, before.bend.value);
        assert_eq!(after.volume.last_frame, Some(engine.frame() - 1));
        assert_eq!(after.modes[1].bend.last_frame, Some(engine.frame() - 1));
    }
    #[test]
    fn suspended_targets_preserve_value_until_the_next_pulled_sample() {
        let mut engine = voice();
        engine
            .command(Command::PitchBend {
                id: VoiceId(1),
                semitones: 1.0,
            })
            .unwrap();
        engine
            .command(Command::Volume {
                id: VoiceId(1),
                value: 0.25,
            })
            .unwrap();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        let before = engine.voices[0].as_ref().unwrap().1;
        engine.resume_suspended_frame(384, 256).unwrap();
        let resumed = engine.voices[0].as_ref().unwrap().1;
        assert_eq!(resumed.volume.value, before.volume.value);
        assert_eq!(resumed.modes[0].bend.value, before.modes[0].bend.value);
        engine.process(&mut [0.0; 1], &mut [0.0; 1]).unwrap();
        let after = engine.voices[0].as_ref().unwrap().1;
        for (old, new) in [
            (before.volume, after.volume),
            (before.modes[0].bend, after.modes[0].bend),
        ] {
            assert_eq!(
                new.value,
                old.value + (old.target - old.value) * old.discrete
            );
        }
    }
    #[test]
    fn onset_inside_a_suspended_batch_has_only_fractional_initial_phase() {
        let rate = 48000.0;
        let start_time = 192.25 / rate;
        let mut engine = GlassEngine::<1>::new(rate).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams {
                    start_time,
                    ..GlassParams::default()
                },
            })
            .unwrap();
        engine.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        engine.resume_suspended_frame(384, 256).unwrap();
        engine.process(&mut [0.0; 1], &mut [0.0; 1]).unwrap();
        let mode = engine.voices[0].as_ref().unwrap().1.modes[0];
        let offset = (source_frame(start_time, rate) as f64 - start_time * rate)
            * mode.frequency as f64
            / rate;
        assert_eq!(
            mode.phase,
            (offset + (mode.frequency * (1.0 / rate) as f32) as f64).fract()
        );
    }
    #[test]
    fn rounded_source_boundaries_do_not_compare_divided_seconds() {
        for (rate, start, scheduled, audible) in [
            (44100.0, 0.04 + 64.0 / 44100.0, 1828, 1829),
            (44100.0, 0.04 + 320.0 / 44100.0, 2084, 2084),
            (48000.0, 0.04 + 1344.0 / 48000.0, 3264, 3265),
        ] {
            assert_eq!(source_frame(start, rate), scheduled);
            let mut engine = GlassEngine::<1>::new(rate).unwrap();
            engine
                .command(Command::Start {
                    id: VoiceId(1),
                    params: GlassParams {
                        start_time: start,
                        ..GlassParams::default()
                    },
                })
                .unwrap();
            for _ in 0..audible {
                engine.process(&mut [0.0], &mut [0.0]).unwrap();
            }
            assert!(!engine.voices[0].as_ref().unwrap().1.started);
            engine.process(&mut [0.0], &mut [0.0]).unwrap();
            assert!(engine.voices[0].as_ref().unwrap().1.started);
        }
    }
    #[test]
    fn stop_uses_rounded_scheduling_frame_without_the_onset_offset() {
        let rate = 44100.0;
        let stop = 0.04 + 64.0 / rate;
        assert!(stop * rate > 1828.0);
        let mut engine = GlassEngine::<1>::new(rate).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams::default(),
            })
            .unwrap();
        engine
            .render_command(VoiceId(1), RenderCommand::StopMode { mode: 0, at: stop })
            .unwrap();
        engine.process(&mut [0.0; 1828], &mut [0.0; 1828]).unwrap();
        assert!(!engine.voices[0].as_ref().unwrap().1.modes[0].ended);
        engine.process(&mut [0.0], &mut [0.0]).unwrap();
        assert!(engine.voices[0].as_ref().unwrap().1.modes[0].ended);
    }
    #[test]
    fn target_replacement_skips_prior_event_just_below_the_frame_boundary() {
        let rate = 48000.0;
        let mut target = Target::constant(1.0);
        target.set(0.25, 6400, 0.03, rate);
        target.value(6911, rate);
        let previous = target.value;
        assert!((6912.0 / rate) * rate < 6912.0);
        target.set(0.8, 6912, 0.03, rate);
        assert_eq!(target.value(6912, rate), previous);
        let mut exact = Target::constant(1.0);
        exact.set(0.25, 5888, 0.03, rate);
        exact.value(6399, rate);
        let previous = exact.value;
        let next = previous + (exact.target - previous) * exact.discrete;
        exact.set(0.8, 6400, 0.03, rate);
        assert_eq!(exact.value(6400, rate), next);
    }
    #[test]
    fn suspended_attack_endpoint_retains_intrinsic_until_a_new_envelope_event() {
        let rate = 48000.0;
        let mut engine = GlassEngine::<1>::new(rate).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams {
                    start_time: 13248.0 / rate,
                    ..GlassParams::default()
                },
            })
            .unwrap();
        engine
            .process(&mut [0.0; 13440], &mut [0.0; 13440])
            .unwrap();
        let previous = engine.voices[0]
            .as_ref()
            .unwrap()
            .1
            .envelope_sample(13439.0 / rate);
        engine.resume_suspended_frame(13696, 256).unwrap();
        assert_eq!(
            engine.voices[0]
                .as_ref()
                .unwrap()
                .1
                .envelope_sample(13696.0 / rate),
            previous
        );
        let at = engine.current_time() + 0.1;
        engine
            .render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at,
                    held: 0.3,
                    duration: 0.2,
                },
            )
            .unwrap();
        let voice = &engine.voices[0].as_ref().unwrap().1;
        assert_eq!(voice.envelope_sample(at - 0.01), previous);
        assert_eq!(voice.envelope_sample(at), 0.3_f32);
        assert_eq!(voice.envelope_sample(at + 0.2), 0.0);
    }
    #[test]
    fn suspended_release_endpoint_retention_is_separate_from_logical_fade() {
        let rate = 44100.0;
        let mut engine = GlassEngine::<1>::new(rate).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams {
                    start_time: 0.04,
                    ..GlassParams::default()
                },
            })
            .unwrap();
        engine
            .render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at: 0.1,
                    held: 0.5,
                    duration: 18616.8 / rate - 0.1,
                },
            )
            .unwrap();
        engine
            .process(&mut [0.0; 18560], &mut [0.0; 18560])
            .unwrap();
        let previous = engine.voices[0]
            .as_ref()
            .unwrap()
            .1
            .envelope_sample(18559.0 / rate);
        engine.resume_suspended_frame(18816, 256).unwrap();
        let voice = &engine.voices[0].as_ref().unwrap().1;
        assert!(previous > 0.0);
        assert_eq!(voice.envelope_sample(engine.current_time()), previous);
        assert_eq!(voice.envelope_level(engine.current_time()), 0.0);
        engine
            .render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at: engine.current_time(),
                    held: 0.2,
                    duration: 0.1,
                },
            )
            .unwrap();
        assert_eq!(
            engine.voices[0]
                .as_ref()
                .unwrap()
                .1
                .envelope_sample(engine.current_time()),
            0.2_f32
        );
    }
}
