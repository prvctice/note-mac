//! Rhodes's FM/hammer voice and prepared stereo graph (the tine family).
//! Host entropy is supplied before rendering; no random source, allocation or
//! host call enters a sample. Every sound-shaping number a voice reads comes
//! from its [`TineProfile`]; the hand-written Rhodes builds one from its
//! constants and compiled definitions build the same data.
#[cfg(feature = "reference")]
use crate::scope::Modulator;
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    blocks::{Filter, NoiseBurst, Stages},
    scope::ScopeProfile,
    waveform::WaveTable,
    waveshaper::{Curve, Kernel2x, Shaper2x},
    Error, Mode, VoiceParams,
};

/// Longest chorus delay a tine voice's delay line holds, in seconds.
pub const MAX_DELAY_SECONDS: f64 = 0.05;

/// The pickup a tine voice can play through in place of the fixed `rhodes`
/// curve (the shaper stage, still oversampled 2x).
///
/// The source mix times `drive` is the tine tip's displacement `u`, in
/// pickup widths. An electromagnetic pickup (Rhodes) sees the flux of a
/// pole the tine swings past, `L(z) = 1 / (1 + z^2)` at `z = u - offset`:
/// the tine rests `offset` widths off the pole's axis (the voicing), so
/// small swings pass nearly linearly and large ones fold over the pole,
/// adding the second harmonic first and then the odd "bark" (the
/// nonlinearity depends on the swing, so the bark follows velocity and
/// key). An electrostatic reed pickup (Wurlitzer) sees the overlap of a
/// reed swinging through a slot in a charged plate, a flatter-topped,
/// steeper-sided bump `S(z) = 1 / (1 + z^4)` at `z = u - max(offset,`
/// [`REED_OFFSET`]`)`: rich in both even and odd harmonics even for a small
/// swing, the reed's nasal buzz. `reed` blends the two (0 magnetic, 1
/// reed). Each curve is centred (0 at rest) and scaled to unit slope at
/// rest, so a small swing passes at the same level whatever the voicing;
/// the DC the asymmetry leaves is the `dc` highpass's.
///
/// For a small swing `a sin(wt)` the curve is `u + c2 u^2 + ...`, so the
/// second harmonic is `|c2| a / 2` of the fundamental: magnetic
/// `c2 = (6 o^2 - 2) / (4 o (1 + o^2))` (zero at `o = 1/sqrt(3)`, where
/// only odd harmonics come), reed `c2 = (20 o^4 - 12) / (8 o (1 + o^4))`.
///
/// References: the tine-past-a-pole flux model follows the pickup analysis
/// in Shear, "The Electromagnetically Sustained Rhodes Piano" (UCSB, 2011);
/// the Wurlitzer's pickup is the reed-in-slot capacitor of the 200A service
/// manual (the reeds biased at about 150 V against the slotted plate).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pickup {
    /// The tine's rest position off the pole's axis, in pickup widths
    /// ([`Pickup::OFFSET`]).
    pub offset: f32,
    /// Blend from the electromagnetic pole (0) to the electrostatic reed (1).
    pub reed: f32,
    /// What the voice hears: `false` the curve itself (the flux, or the
    /// reed's capacitance), `true` its rate of change, the voltage the coil
    /// (or the reed's charging current) actually delivers. A coil's EMF is
    /// `dPhi/dt = L'(u) du/dt`, so harmonic `k` of the flux arrives `k`
    /// times stronger and a tine's swing `a` at `f` Hz arrives in proportion
    /// to `a f`: a long bass tine's wide swing and a short treble tine's
    /// narrow fast one come out at similar levels, as on the instrument.
    /// Scaled to unit gain for a small swing at [`EMF_HZ`]. With the EMF
    /// the voice's output envelope (its onset and key-up fade) acts on the
    /// tine before the pickup, where the hammer and the damper act.
    pub emf: bool,
}
/// The frequency at which the EMF output has unit gain for a small swing.
pub const EMF_HZ: f64 = 250.0;
/// The reed's rest offset is at least this (pickup widths): nearer the
/// slot's centre its fundamental vanishes and its unit-slope scaling would
/// blow large swings up.
pub const REED_OFFSET: f32 = 0.4;
impl Pickup {
    /// The accepted rest offsets: at 0 the tine sits on the pole's axis and
    /// its fundamental vanishes (all octave), so the offset stays off it.
    pub const OFFSET: (f32, f32) = (0.15, 3.0);
    pub fn valid(&self) -> bool {
        self.offset.is_finite()
            && (Self::OFFSET.0..=Self::OFFSET.1).contains(&self.offset)
            && self.reed.is_finite()
            && (0.0..=1.0).contains(&self.reed)
    }
    /// The curves' constants.
    fn prepare(&self) -> PickupCurve {
        let o = self.offset;
        let rest = 1.0 / (1.0 + o * o);
        // dL/dz at z = -o is 2o / (1 + o^2)^2.
        let slope = 2.0 * o * rest * rest;
        let r = o.max(REED_OFFSET);
        let r4 = r * r * r * r;
        let reed_rest = 1.0 / (1.0 + r4);
        // dS/dz at z = -r is 4r^3 / (1 + r^4)^2.
        let reed_slope = 4.0 * r * r * r * reed_rest * reed_rest;
        PickupCurve {
            offset: o,
            rest,
            gain: 1.0 / slope,
            reed_offset: r,
            reed_rest,
            reed_gain: 1.0 / reed_slope,
            reed: self.reed,
        }
    }
    /// The pickup's output for a displacement `u` (unit slope at rest).
    pub fn shape(&self, u: f32) -> f32 {
        self.prepare().shape(u)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PickupCurve {
    offset: f32,
    rest: f32,
    gain: f32,
    reed_offset: f32,
    reed_rest: f32,
    reed_gain: f32,
    reed: f32,
}
impl PickupCurve {
    #[inline]
    fn shape(&self, u: f32) -> f32 {
        let z = u - self.offset;
        let magnetic = (1.0 / (1.0 + z * z) - self.rest) * self.gain;
        if self.reed <= 0.0 {
            return magnetic;
        }
        let z = u - self.reed_offset;
        let z2 = z * z;
        let reed = (1.0 / (1.0 + z2 * z2) - self.reed_rest) * self.reed_gain;
        magnetic + (reed - magnetic) * self.reed
    }
}

/// A tine voice's tonebar: a sine near the tone (slot 5), its own level
/// over time, summed with the tine before the pickup. The tonebar is the
/// heavy tuned bar the tine is screwed to; energy flows from the struck
/// tine into it and back, so the sustain blooms in after the attack and
/// beats slowly where the two are not exactly in tune.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tonebar {
    /// Frequency ratio (to the note).
    pub ratio: f64,
    pub level: Stages,
}

/// A tine voice's damper: when the key comes up (a release, not a stop),
/// the voice's noise burst plays again through its own bandpass (run twice,
/// so its skirts fall 12 dB per octave and the thump stays a muffled low
/// "tup" with nothing above a few kHz) and gain, after the output
/// envelope: the felt landing on the tine.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Damper {
    pub filter: Filter,
    pub gain: f32,
}
/// Releases shorter than this are stops (a stolen voice), which do not
/// drop the damper.
pub const DAMPER_MIN_RELEASE: f64 = 0.012;

/// How far the damper felt rises off the tine at full lift, mm ([I]: the
/// damper arm's travel when the sustain rail lifts it).
pub const TINE_RISE_MM: f32 = 2.0;
/// How deep a resting felt presses into the tine's swing, mm ([I]):
/// through this depth of the tine's excursion into the felt its grip goes
/// from nothing to full.
pub const TINE_GRIP_MM: f32 = 0.6;
/// A tine's swing at the damper struck at velocity 1, mm, at C4 ([I]), and
/// its fall per octave up (shorter tines swing less).
pub const TINE_MM_C4: f32 = 1.2;
pub const TINE_MM_PER_OCTAVE: f32 = 0.7;
/// Frames between the raised felt's re-reading of the tine's swing.
const GRAZE_FRAMES: u32 = 64;
/// A released tine ringing on under a raised felt has rung out once its own
/// decay and what the felt took have brought its swing to -100 dB of its
/// strike (heard through the pickup and the amp, which squeeze the strike,
/// -78 dB or less of the note's loudest): from there it fades a further
/// 80 dB over [`RUNG_OUT_FADE`] seconds and its sources end, far under
/// anything heard, so the end is no step. Past its tone's last stage the
/// tine goes on decaying at that stage's rate (a tone's stages are drawn
/// for a held note, which may hold its last level; a free tine does not).
const RUNG_OUT: f64 = 1e-5;
const RUNG_OUT_FADE: f64 = 0.1;
/// A key struck again while its earlier note still rings under a raised
/// felt strikes the same tine: the new strike takes it over and the earlier
/// voice fades out (80 dB) over this many seconds from the new onset, under
/// the new hammer, so one tine never piles up into a voice per strike.
const RESTRIKE_FADE: f64 = 0.03;

/// A tine's swing at the damper at its strike, mm: proportional to the
/// velocity, smaller up the keyboard.
pub fn tine_mm(midi: f64, velocity: f64) -> f32 {
    TINE_MM_C4
        * libm::powf(TINE_MM_PER_OCTAVE, ((midi as f32) - 60.0) / 12.0)
        * (velocity.clamp(0.0, 1.0) as f32)
}
/// How much of a resting felt's grip a tine swinging `amp_mm` feels with
/// the felt raised `lift` (0..1 of [`TINE_RISE_MM`]): the Piano's felt
/// ([`crate::resonator_piano::felt_grip_at`]) at the tine's sizes.
pub fn tine_grip(lift: f32, amp_mm: f32) -> f32 {
    crate::resonator_piano::felt_grip_at(TINE_RISE_MM, TINE_GRIP_MM, lift, amp_mm)
}

/// The damper raised off the tine after the key went up (the Pedal's lift,
/// or the sustain pedal): the tine rings on at its own decay with the
/// felt taking energy only as fast as it grips (`grip` times the full
/// damper's rate, the rate of the release fade).
#[derive(Clone, Copy, Debug)]
struct Graze {
    start: f64,
    level: f32,
    /// The felt's take so far (1 at the key up).
    m: f64,
    /// The per-sample factor until the next re-reading.
    step: f64,
    /// The full damper's loss rate (per second): ln(1e4) over the release.
    rate: f64,
    /// The release (seconds) it replaced.
    release: f64,
    /// The felt is down on the tine (false while the sustain pedal holds it
    /// off).
    landed: bool,
    countdown: u32,
    /// The tine's own decay past its tone's last stage (1 until then).
    tail: f64,
    /// When its key was struck again (infinite until it is).
    restrike: f64,
    /// The rung-out fade ([`RUNG_OUT`]): its gain (1 until it begins) and
    /// per-sample factor (1 until it begins).
    fade: f64,
    fade_step: f64,
}
impl Graze {
    fn new(start: f64, level: f32, release: f64, landed: bool) -> Self {
        Self {
            start,
            level,
            m: 1.0,
            step: 1.0,
            rate: (1e4f64).ln() / release.max(1e-3),
            release,
            landed,
            countdown: 0,
            tail: 1.0,
            restrike: f64::INFINITY,
            fade: 1.0,
            fade_step: 1.0,
        }
    }
}

/// Construction data for one tine voice. Source slots are fixed: 0 tone,
/// 1 FM carrier, 2 FM modulator, 3 bell, 4 hammer noise, 5 the optional
/// tonebar. The graph is `((tone + carrier) + bell) + hammer (+ tonebar)`
/// -> drive -> 2x `rhodes` shaper (or the [`Pickup`]) -> highpass (`dc`)
/// -> `post` gain -> low shelf (`body`) -> high shelf (`air`) -> lowpass ->
/// dry + chorus delay * mix -> equal-power pan -> exponential output
/// envelope (+ the optional [`Damper`] at the key up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TineProfile {
    /// Reed 71 carries a released reed's motion across the next strike.
    pub reed_memory: bool,
    /// Exponential output onset seconds (from 0.0001 to `level`).
    pub attack: f64,
    /// Output envelope peak.
    pub level: f32,
    /// Heard release seconds (exponential to 0.0001).
    pub release: f64,
    /// Frequency ratios of the tone, carrier, modulator and bell.
    pub ratios: [f64; 4],
    pub tone: Stages,
    pub carrier: Stages,
    pub bell: Stages,
    /// FM index (carrier deviation in Hz per unit of modulator output),
    /// falling exponentially from `index[0]` to `index[1]`.
    pub index: [f32; 2],
    /// The index reaches `index[1]` at `(onset + index_end[0]) + index_end[1]`.
    pub index_end: [f64; 2],
    pub noise: NoiseBurst,
    /// Hammer noise bandpass and its gain after the filter.
    pub hammer: Filter,
    pub hammer_gain: f32,
    /// Gain into the shaper.
    pub drive: f32,
    /// Highpass after the shaper, then the `post` gain.
    pub dc: Filter,
    pub post: f32,
    /// Low shelf, high shelf and lowpass (gain in dB on the shelves).
    pub body: Filter,
    pub air: Filter,
    pub lowpass: Filter,
    /// Chorus delay seconds, its modulator and the wet mix added to dry.
    pub delay: f32,
    pub delay_mod: Option<usize>,
    pub delay_mix: f32,
    /// Equal-power pan position (-1..1) and its modulator.
    pub pan: f32,
    pub pan_mod: Option<usize>,
    /// The instrument scope the modulators belong to (shared by every
    /// voice of the instrument on an engine).
    pub scope: ScopeProfile,
    /// The pickup in place of the `rhodes` curve (`None`: the curve).
    pub pickup: Option<Pickup>,
    /// The tonebar in slot 5 (`None`: no slot 5).
    pub tonebar: Option<Tonebar>,
    /// The key-up damper (`None`: none).
    pub damper: Option<Damper>,
    /// The damper felt's height off the tine at the key up (0..1 of
    /// [`TINE_RISE_MM`]; the Pedal knob). 0: the felt lands as a fade over
    /// `release` (as before the pedal); above, it grazes ([`tine_grip`]);
    /// 1: the tine rings free.
    pub lift: f32,
}
impl TineProfile {
    /// How long after its onset a note may still sound once its key is up
    /// with the felt raised (the Pedal): its own decay to [`RUNG_OUT`], the
    /// fade from there, and the sources' and chorus delay's ends after it.
    /// `None` with the felt down (`lift` 0): the key up's release ends it.
    /// The voice reports its own end sooner (`VoiceState::source_ended`);
    /// this bounds the host's cleanup.
    pub fn ring_seconds(&self) -> Option<f64> {
        (self.lift > 0.0).then(|| self.rung_out_seconds() + RUNG_OUT_FADE + 0.1 + MAX_DELAY_SECONDS)
    }
    /// The tone's per-second decay past its last stage, at that stage's
    /// rate (as a natural log; `None` when the last stage does not fall).
    fn tail_decay(&self) -> Option<f64> {
        let t = &self.tone;
        let n = t.count;
        if n == 0 {
            return None;
        }
        let k = (f64::from(t.levels[n]) / f64::from(t.levels[n - 1])).ln() / t.spans[n - 1];
        (k.is_finite() && k < 0.0).then_some(k)
    }
    /// Seconds after the onset when the free tine's own decay (its tone,
    /// then [`Self::tail_decay`]) reaches [`RUNG_OUT`] of its strike: its
    /// tone's last stage end when it does not decay past it.
    fn rung_out_seconds(&self) -> f64 {
        let t = &self.tone;
        let n = t.count;
        if n == 0 {
            return 0.0;
        }
        let end = t.ends[n - 1];
        let last = f64::from(t.levels[n]) / f64::from(t.levels[1.min(n)]).max(1e-12);
        match self.tail_decay() {
            Some(k) if last > RUNG_OUT => end + (RUNG_OUT / last).ln() / k,
            _ => end,
        }
    }
    /// Rhodes's shared motion: pan tremolo 3.9 Hz x 0.62 and chorus delay
    /// sweep 0.38 Hz x 1.6 ms.
    #[cfg(feature = "reference")]
    pub const RHODES_SCOPE: ScopeProfile = ScopeProfile {
        modulators: [
            Modulator::single(3.9, 0.62),
            Modulator::single(0.38, 0.0016),
        ],
        count: 2,
    };
    /// The hand-written Rhodes voice, from its constants. Parity reference
    /// only.
    #[cfg(feature = "reference")]
    pub fn new(p: VoiceParams) -> Self {
        let v = p.velocity.clamp(0.0, 1.0);
        let pitch = ((p.midi - 36.0) / 48.0).clamp(0.0, 1.0);
        let hz = 440.0 * 2.0_f64.powf((p.midi - 69.0) / 12.0);
        let decay = 8.5 + (2.4 - 8.5) * pitch;
        let carrier_peak = (0.26 + v * 0.3) as f32;
        let bell_peak = (0.03 + v * v * 0.2) as f32;
        let bell_end = 0.5 + (1.0 - pitch) * 0.6;
        Self {
            attack: 0.002,
            level: 1.0,
            release: p.release.min(1.2) * 0.55 + 0.06,
            reed_memory: false,
            lift: 0.0,
            ratios: [1.0, 1.0, 14.02, 3.98],
            tone: Stages {
                levels: [0.0001, 1.0, 0.36, 0.05, 0.0],
                ends: [0.005, decay * 0.35, decay, 0.0],
                spans: [0.005 - 0.0, decay * 0.35 - 0.005, decay - decay * 0.35, 0.0],
                count: 3,
            },
            carrier: Stages {
                levels: [0.0001, carrier_peak, 0.12, 0.008, 0.0],
                ends: [0.004, 0.5, decay * 0.8, 0.0],
                spans: [0.004 - 0.0, 0.5 - 0.004, decay * 0.8 - 0.5, 0.0],
                count: 3,
            },
            bell: Stages {
                levels: [0.0001, bell_peak, 0.0005, 0.0, 0.0],
                ends: [0.002, bell_end, 0.0, 0.0],
                spans: [0.002 - 0.0, bell_end - 0.002, 0.0, 0.0],
                count: 2,
            },
            index: [
                (hz * (0.3 + v * v * 3.2)) as f32,
                ((hz * (0.3 + v * v * 3.2)) * 0.03).max(0.01) as f32,
            ],
            index_end: [0.14, v * 0.22],
            noise: NoiseBurst::RHODES,
            hammer: Filter::new(1500.0 + v * 1800.0, 1.0, 0.0),
            hammer_gain: ((0.08 + v * v * 0.42) * 0.4) as f32,
            drive: ((0.18 + v * v * 0.18) + ((0.32 + v * v * 0.55) - (0.18 + v * v * 0.18)) * pitch)
                as f32,
            dc: Filter::new(12.0, std::f64::consts::FRAC_1_SQRT_2, 0.0),
            post: (0.55 * (0.35 + v * 0.65)) as f32,
            body: Filter::new(180.0, 1.0, 0.5),
            air: Filter::new(4600.0, 1.0, -6.5),
            lowpass: Filter::new(
                ((1000.0 + v * v * 3800.0) * p.brightness).clamp(400.0, 12000.0),
                0.9,
                0.0,
            ),
            delay: 0.011,
            delay_mod: Some(1),
            delay_mix: 0.28,
            pan: 0.0,
            pan_mod: Some(0),
            scope: Self::RHODES_SCOPE,
            pickup: None,
            tonebar: None,
            damper: None,
        }
    }
    /// Every value finite, positive envelope times, valid stages, noise and
    /// scope, modulators that exist, and a chorus delay that stays inside
    /// 0..[`MAX_DELAY_SECONDS`] at full modulation.
    pub fn valid(&self) -> bool {
        let modulation = |m: Option<usize>| -> Option<f32> {
            match m {
                None => Some(0.0),
                Some(i) if self.scope.has(i) => Some(
                    self.scope.modulators[i].lfos[..self.scope.modulators[i].count]
                        .iter()
                        .map(|l| l.depth.abs())
                        .sum(),
                ),
                Some(_) => None,
            }
        };
        let (Some(delay_swing), Some(pan_swing)) =
            (modulation(self.delay_mod), modulation(self.pan_mod))
        else {
            return false;
        };
        self.attack.is_finite()
            && self.attack > 0.0
            && self.level.is_finite()
            && self.level > 0.0
            && self.release.is_finite()
            && self.lift.is_finite()
            && (0.0..=1.0).contains(&self.lift)
            && self.ratios.iter().all(|r| r.is_finite())
            && [self.tone, self.carrier, self.bell]
                .iter()
                .all(Stages::valid)
            && self.index.iter().all(|i| i.is_finite() && *i > 0.0)
            && self.index_end.iter().all(|e| e.is_finite())
            && self.index_end[0] + self.index_end[1] > 0.0
            && self.noise.seed.is_none()
            && self.noise.valid()
            && [self.hammer, self.dc, self.body, self.air, self.lowpass]
                .iter()
                .all(Filter::valid)
            && [
                self.hammer_gain,
                self.drive,
                self.post,
                self.delay_mix,
                self.pan,
            ]
            .iter()
            .all(|g| g.is_finite())
            && self.scope.valid()
            && self.delay.is_finite()
            && self.delay >= 0.0
            && f64::from(self.delay + delay_swing) <= MAX_DELAY_SECONDS
            && (self.pan - pan_swing) >= -1.0
            && (self.pan + pan_swing) <= 1.0
            && self.pickup.is_none_or(|p| p.valid())
            && self
                .tonebar
                .is_none_or(|t| t.ratio.is_finite() && t.ratio > 0.0 && t.level.valid())
            && self
                .damper
                .is_none_or(|d| d.filter.valid() && d.gain.is_finite() && d.gain >= 0.0)
    }
}

pub(crate) struct Bank {
    noise: Box<[f32]>,
    pub burst: NoiseBurst,
    curve: Curve,
    kernel: Kernel2x,
    pub delays: Box<[Delay]>,
    pub sine: WaveTable,
}
impl Bank {
    pub fn new(
        rate: f64,
        voices: usize,
        uniforms: &[f64],
        burst: NoiseBurst,
    ) -> Result<Self, Error> {
        if !rate.is_finite() || !(1.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        if burst.seed.is_some() || !burst.valid() {
            return Err(Error::InvalidParameter);
        }
        let noise = burst.prepare(rate, uniforms)?;
        let delays = (0..voices)
            .map(|_| Delay::new(rate))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Ok(Self {
            noise,
            burst,
            curve: Curve::rhodes(),
            kernel: Kernel2x::new(),
            delays,
            sine: WaveTable::canonical_sine(rate)?,
        })
    }
}
#[derive(Debug)]
pub(crate) struct Delay {
    samples: Box<[f32]>,
    write: usize,
    rate: f32,
}
impl Delay {
    fn new(rate: f64) -> Self {
        Self {
            samples: vec![0.0; 128 + (rate * MAX_DELAY_SECONDS).ceil() as usize].into_boxed_slice(),
            write: 0,
            rate: rate as f32,
        }
    }
    pub fn reset(&mut self) {
        self.samples.fill(0.0);
        self.write = 0;
    }
    fn sample(&mut self, input: f32, seconds: f32) -> f32 {
        self.samples[self.write] = input;
        let length = self.samples.len();
        // The vector delay path rounds both the time and wrapped read position
        // to float32. Keep these operations separate from interpolation.
        let mut position = self.write as f32 + (length as f32 - seconds.max(0.0) * self.rate);
        if position >= length as f32 {
            position -= length as f32;
        }
        let a = position as usize;
        let b = (a + 1) % length;
        let value = self.samples[a] + (position - a as f32) * (self.samples[b] - self.samples[a]);
        self.write = (self.write + 1) % length;
        value
    }
}
// Node silence is distinct from small numerical samples. Track the original
// quantum boundary and analytic tail; parameters still advance while silent.
#[derive(Clone, Copy, Debug)]
struct TailGate {
    last_input_end: f64,
    latency: f64,
    tail: f64,
    quantum: Option<u64>,
    input: bool,
    output: bool,
}
impl TailGate {
    fn new(tail: f64, latency: f64) -> Self {
        Self {
            last_input_end: 0.0,
            latency,
            tail,
            quantum: None,
            input: false,
            output: false,
        }
    }
    fn active(&mut self, frame: u64, rate: f64, input: bool) -> bool {
        let q = frame / 128 * 128;
        if self.quantum == Some(q) && self.input == input {
            return self.output;
        }
        self.quantum = Some(q);
        self.input = input;
        let active = input || self.last_input_end + self.latency + self.tail >= q as f64 / rate;
        self.output = active;
        if input {
            self.last_input_end = (q + 128) as f64 / rate;
        }
        active
    }
}
#[derive(Clone, Copy, Debug)]
struct Fade {
    start: f64,
    end: f64,
    level: f32,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    start: f64,
    created: f64,
    rate: f64,
    first: Option<u64>,
    started: bool,
    profile: TineProfile,
    modulation: [f32; 128],
    hammer: Biquad,
    dc: Biquad,
    body: Biquad,
    air: Biquad,
    filter: Biquad,
    shaper: Shaper2x,
    noise_started: bool,
    noise_position: f64,
    fade: Option<Fade>,
    output_value: f32,
    source_ends: [Option<u64>; 6],
    pickup: Option<PickupCurve>,
    /// The EMF pickup's previous curve output and its scale
    /// (`rate / (2 pi EMF_HZ)`; 0 for a flux pickup).
    emf_previous: f32,
    emf_gain: f32,
    damper_filter: [Biquad; 2],
    /// When the damper drops (the key up) and how far its burst has played.
    damper_at: Option<f64>,
    damper_position: usize,
    /// The envelope level a stop faded from (the damper follows a stop).
    stop_level: f32,
    hammer_tail: TailGate,
    shaper_tail: TailGate,
    dc_tail: TailGate,
    body_tail: TailGate,
    air_tail: TailGate,
    filter_tail: TailGate,
    delay_tail: TailGate,
    pub stopped: bool,
    /// The released tine under a raised felt ([`Graze`]).
    graze: Option<Graze>,
    /// The engine's sustain pedal is down.
    sustain: bool,
    /// The tine's swing at the strike, mm ([`tine_mm`]).
    swing: f32,
    /// The grazed tine has rung out and faded ([`RUNG_OUT`]).
    silent: bool,
    /// The tine's per-sample decay past its tone's last stage (1: none).
    tail_step: f64,
    /// The key (MIDI note) the tine belongs to.
    key: f64,
    /// A scheduled impact must see the old stroke at contact, not at admission.
    pub(super) impact_pending: bool,
    /// Cross the two pickup/filter histories during the physical handoff.
    joining: bool,
    yielding_at: f64,
    /// Each source's detune scale (`exp2f`) for the last (detune bits,
    /// audio-rate) it was asked for, and the pan's (cos, sin) for the last
    /// pan: a tine that is not bent or panned in motion pays neither per
    /// frame. The same functions of the same values: bit for bit.
    scales: [(u32, bool, f32); 6],
    pan_for: u32,
    pan_gains: (f64, f64),
}
fn exp(from: f32, to: f32, t: f64, begin: f64, end: f64) -> f32 {
    if t >= end {
        return to;
    }
    (from as f64 * (to as f64 / from as f64).powf(((t - begin) / (end - begin)).clamp(0.0, 1.0)))
        as f32
}
/// The two quadratures of the fundamental, in reed travel units. Velocity
/// is divided by angular frequency so both components have the same scale.
pub(super) struct ReedMotion {
    x: f64,
    v: f64,
    age: f64,
    free: f64,
}

impl State {
    pub(super) fn reed_key(&self) -> f64 {
        self.key
    }

    /// Only already released reeds qualify. Include both felt-down and
    /// pedal-held releases, excluding stolen notes and earlier handoffs.
    pub(super) fn reed_motion(
        &self,
        key: f64,
        at: f64,
        mode: &Mode,
        table_size: f64,
    ) -> Option<ReedMotion> {
        if !self.profile.reed_memory
            || self.key != key
            || !self.started
            || self.stopped
            || self.silent
            || self.yielding_at.is_finite()
            || !mode.connected
            || mode.ended
            || self.start >= at
        {
            return None;
        }
        let up = if let Some(g) = self.graze {
            g.start
        } else {
            let f = self.fade?;
            if f.end <= at || f.end - f.start < DAMPER_MIN_RELEASE {
                return None;
            }
            f.start
        };
        if up > at {
            return None;
        }
        // The oscillator is already pointing at the next sample, including
        // any live pitch bend. Read before any lane advances this frame.
        let angle = mode.oscillator?.phase() * (std::f64::consts::TAU / table_size);
        let (sin, cos) = angle.sin_cos();
        let age = at - self.start;
        let swing = f64::from(self.profile.tone.level(age) * self.envelope(at));
        Some(ReedMotion {
            x: swing * sin,
            v: swing * cos,
            age,
            free: at - up,
        })
    }

    pub(super) fn yield_reed(&mut self, at: f64) {
        self.yielding_at = at;
    }

    /// A reduced one-mode impact. Keep the remaining reed displacement and
    /// velocity; the hammer supplies a velocity impulse. Short key travel
    /// limits the impulse and a light strike absorbs less of a ringing reed.
    /// The transfer constants describe Reed 71's action.
    pub(super) fn take_reed(&mut self, motion: ReedMotion, mode: &mut Mode) {
        fn deficit(t: f64) -> f64 {
            (1.0 + t) * (-t).exp()
        }
        let peak = f64::from(self.profile.tone.levels[1] * self.profile.level);
        if peak < 1e-7 {
            return;
        }
        let travel = 1.0 - 0.13 * deficit(motion.age / 0.040)
            - 0.105 * deficit(motion.free / 0.025);
        let hit = peak * travel.sqrt();
        let incoming = motion.x.hypot(motion.v);
        let retain = 0.40 + 0.32 * incoming / (peak + incoming);
        let x = motion.x * retain;
        let v = hit + motion.v * retain;
        // No more energy than the two independent components, no pile-up
        // above one full stroke, and no vanishing key at destructive phase.
        let cap = hit.hypot(incoming * retain).min(1.26_f64.max(peak));
        let target = x.hypot(v).clamp(0.48 * hit, cap);
        let gain = (target / peak) as f32;
        mode.phase_offset = x.atan2(v) / std::f64::consts::TAU;
        let tone = &mut self.profile.tone;
        for level in &mut tone.levels[..=tone.count] {
            *level *= gain;
        }
        // The remaining motion is also felt when the damper next lands.
        self.swing *= gain;
        // A barely audible tail does not need to soften the fresh attack.
        self.joining = incoming > 0.015 * peak;
    }

    pub fn new(
        rate: f64,
        p: VoiceParams,
        created: f64,
        profile: &TineProfile,
    ) -> Result<Self, Error> {
        let filter = |kind, f: Filter| {
            Coefficients::new(kind, rate, f.frequency, f.q, f.gain).map(Biquad::new)
        };
        let hammer = filter(Kind::Bandpass, profile.hammer)?;
        let dc = filter(Kind::Highpass, profile.dc)?;
        let body = filter(Kind::Lowshelf, profile.body)?;
        let air = filter(Kind::Highshelf, profile.air)?;
        let lowpass = filter(Kind::Lowpass, profile.lowpass)?;
        let damper_filter = match profile.damper {
            Some(d) => filter(Kind::Bandpass, d.filter)?,
            None => hammer,
        };
        let damper_filter = [damper_filter, damper_filter];
        let gate = |filter: Biquad| TailGate::new(filter.tail_frames(rate * 30.0) / rate, 0.0);
        Ok(Self {
            start: p.start_time,
            created,
            rate,
            first: None,
            started: false,
            profile: *profile,
            modulation: [0.0; 128],
            hammer,
            dc,
            body,
            air,
            filter: lowpass,
            source_ends: [None; 6],
            pickup: profile.pickup.map(|p| p.prepare()),
            emf_previous: 0.0,
            emf_gain: match profile.pickup {
                Some(p) if p.emf => (rate / (std::f64::consts::TAU * EMF_HZ)) as f32,
                _ => 0.0,
            },
            damper_filter,
            damper_at: None,
            damper_position: 0,
            stop_level: 1.0,
            hammer_tail: gate(hammer),
            shaper_tail: TailGate::new(0.0, 128.0 / rate),
            dc_tail: gate(dc),
            body_tail: gate(body),
            air_tail: gate(air),
            filter_tail: gate(lowpass),
            delay_tail: TailGate::new(MAX_DELAY_SECONDS, 0.0),
            shaper: Shaper2x::new(),
            noise_started: false,
            noise_position: 0.0,
            fade: None,
            output_value: 1.0,
            stopped: false,
            graze: None,
            sustain: false,
            swing: tine_mm(p.midi, p.velocity),
            silent: false,
            tail_step: profile.tail_decay().map_or(1.0, |k| (k / rate).exp()),
            key: p.midi,
            impact_pending: false,
            joining: false,
            yielding_at: f64::INFINITY,
            scales: [(u32::MAX, false, 0.0); 6],
            pan_for: u32::MAX,
            pan_gains: (0.0, 0.0),
        })
    }
    pub fn profile(&self) -> &TineProfile {
        &self.profile
    }
    pub fn output_value(&self) -> f32 {
        self.output_value
    }
    pub fn apply_envelope(&mut self, at: f64, held: f64, duration: f64, now: f64) {
        if duration >= DAMPER_MIN_RELEASE && self.begin_graze(at.max(now), held as f32, duration) {
            return;
        }
        if duration < DAMPER_MIN_RELEASE {
            // A stop (a steal): whatever the felt was doing, the voice goes.
            self.graze = None;
        }
        if duration >= DAMPER_MIN_RELEASE {
            self.drop_damper(at.max(now));
        }
        self.fade = Some(Fade {
            start: at.max(now),
            end: (at + duration).max(now),
            level: held as f32,
        });
    }
    pub fn envelope(&self, time: f64) -> f32 {
        if let Some(g) = self.graze.filter(|g| time >= g.start) {
            if self.fade.is_none_or(|f| f.start < g.start) {
                return (f64::from(g.level) * g.m * g.tail * g.fade) as f32;
            }
        }
        if let Some(fade) = self.fade.filter(|f| time >= f.start) {
            return exp(fade.level, 0.0001, time, fade.start, fade.end);
        }
        if time < self.start {
            // The output gain's intrinsic value before its first event.
            return 1.0;
        }
        if self.emf_gain > 0.0 {
            // On the tine (the EMF pickup), the onset is the hammer's
            // contact: the swing rises as a raised cosine over `attack`, so
            // the tine's velocity has no step. An exponential rise from
            // -80 dB there ends at about ln(1e4) / attack, ten times a bass
            // tine's own velocity: a click in the coil's voltage.
            let t = ((time - self.start) / self.profile.attack.max(1e-6)).clamp(0.0, 1.0);
            return (self.profile.level as f64 * 0.5 * (1.0 - (std::f64::consts::PI * t).cos()))
                as f32;
        }
        exp(
            0.0001,
            self.profile.level,
            time,
            self.start,
            self.start + self.profile.attack,
        )
    }
    pub fn release(&mut self, at: f64, now: f64, duration: f64) -> f64 {
        let at = at.max(now).max(self.start + 0.003);
        let level = if at > now {
            self.profile.level
        } else {
            self.output_value.max(0.0001)
        };
        if duration >= DAMPER_MIN_RELEASE && self.begin_graze(at, level, duration) {
            return at;
        }
        self.fade = Some(Fade {
            start: at,
            end: at + duration,
            level,
        });
        if duration >= DAMPER_MIN_RELEASE {
            self.drop_damper(at);
        }
        at
    }
    /// The key up with the felt raised (the Pedal) or held off (the
    /// sustain pedal): the tine rings on under it ([`Graze`]) instead of
    /// fading. False (nothing done) when the felt simply lands.
    fn begin_graze(&mut self, at: f64, level: f32, duration: f64) -> bool {
        if !(self.profile.lift > 0.0 || self.sustain) || self.stopped {
            return false;
        }
        self.fade = None;
        self.graze = Some(Graze::new(at, level, duration, !self.sustain));
        if !self.sustain && self.profile.lift < 1.0 {
            self.drop_damper(at);
        }
        true
    }
    /// A source stop asked for at `at` (the release's own stop, after its
    /// fade): a grazed tine's sources ring on to its own end instead. A stop
    /// (a steal) is not deferred.
    pub fn deferred_stop(&self, at: f64) -> f64 {
        match self.graze {
            Some(g) if !self.stopped && !self.silent => {
                at.max(self.ring_end(g.start, g.release) + 0.1)
            }
            _ => at,
        }
    }
    /// The engine's sustain pedal went down or up at `time`. Down, every
    /// released tine still sounding is caught: its felt lifts off (what it
    /// took stays taken). Up, the felts land again, at the Pedal's height.
    /// True when a release fade was caught (the voice's sources must ring
    /// to [`State::ring_end`] now). No allocation.
    pub fn set_sustain(&mut self, down: bool, time: f64) -> bool {
        self.sustain = down;
        if self.stopped || self.silent {
            return false;
        }
        if down {
            if let Some(g) = self.graze.as_mut() {
                if time >= g.start {
                    g.landed = false;
                }
                return false;
            }
            if let Some(fade) = self.fade.filter(|f| time >= f.start && time < f.end) {
                let level = exp(fade.level, 0.0001, time, fade.start, fade.end);
                self.fade = None;
                self.graze = Some(Graze::new(time, level, fade.end - fade.start, false));
                return true;
            }
            return false;
        }
        let lift = self.profile.lift;
        if let Some(g) = self.graze.as_mut() {
            if !g.landed && time >= g.start {
                g.landed = true;
                g.countdown = 0;
                if lift < 1.0 {
                    let at = time.max(g.start);
                    self.drop_damper(at);
                }
            }
        }
        false
    }
    /// When a tine released at `at` and left to ring stops sounding: its
    /// own decay to [`RUNG_OUT`] and the fade from there, or the release if
    /// longer.
    pub fn ring_end(&self, at: f64, release: f64) -> f64 {
        let own = if self.profile.tone.count > 0 {
            self.start + self.profile.rung_out_seconds() + RUNG_OUT_FADE
        } else {
            at
        };
        own.max(at + release)
    }
    /// Key `key` was struck again at `at` (a new voice on the same bus):
    /// if this is its tine, released and still ringing under a raised or
    /// held-off felt, it fades out under the new strike ([`RESTRIKE_FADE`])
    /// and ends. No allocation.
    pub fn restruck(&mut self, key: f64, at: f64) {
        if key != self.key || self.stopped || self.silent {
            return;
        }
        if let Some(g) = self.graze.as_mut() {
            g.restrike = g.restrike.min(at.max(g.start));
        }
    }
    /// The released tine is under a raised or held-off felt.
    pub fn grazing(&self) -> bool {
        self.graze.is_some()
    }
    /// A tine left ringing under a raised or held-off felt is over at
    /// `time`: it has rung out and faded, or its sources have reached the
    /// stop [`Self::deferred_stop`] gave them (its own end) and the
    /// chorus delay has emptied. Its host may clean it.
    pub fn rung_out(&self, time: f64) -> bool {
        match self.graze {
            Some(g) if !self.stopped => {
                self.silent || time >= self.ring_end(g.start, g.release) + 0.1 + MAX_DELAY_SECONDS
            }
            _ => false,
        }
    }
    /// A grazed tine has rung out and faded ([`RUNG_OUT`]): its sources
    /// may stop and the voice has ended.
    pub fn silent(&self) -> bool {
        self.silent
    }
    /// The key went up: the damper (if any) lands at `at`, once.
    fn drop_damper(&mut self, at: f64) {
        if self.profile.damper.is_some() && self.damper_at.is_none() {
            self.damper_at = Some(at);
        }
    }
    pub fn stop(&mut self, now: f64) {
        let level = self.output_value.max(0.0001);
        self.stopped = true;
        self.stop_level = level;
        self.fade = Some(Fade {
            start: now,
            end: now + 0.006,
            level,
        });
    }
    // All buffers belong to a prepared fixed slot. The caller controls source
    // ownership and supplies the engine's one shared modulation clock.
    #[allow(clippy::too_many_arguments)]
    pub fn sample(
        &mut self,
        frame: u64,
        modes: &mut [Mode; crate::instrument::MAX_SOURCES],
        table: &WaveTable,
        noise: &[f32],
        curve: &Curve,
        kernel: &Kernel2x,
        delay: &mut Delay,
        scope: &dyn crate::scope::Read,
        volume: f32,
    ) -> [f32; 2] {
        let p = &self.profile;
        let time = frame as f64 / self.rate;
        let scheduled = crate::source_frame(self.start, self.rate);
        let offset = self.start * self.rate - scheduled as f64;
        let first = if frame >= scheduled {
            *self.first.get_or_insert(frame)
        } else {
            scheduled
        };
        let onset = first + u64::from(offset > 0.0);
        let mut samples = [0.0; 6];
        self.modulation[(frame % 128) as usize] = 0.0;
        // The tonebar (slot 5) stops with the tone.
        let tone_stop = modes[0].stop_frame;
        let order = [2, 0, 1, 3, 5];
        let sources = if p.tonebar.is_some() { 5 } else { 4 };
        for &i in &order[..sources] {
            let mode = &mut modes[i];
            if i == 5 && frame >= tone_stop {
                mode.stop_frame = mode.stop_frame.min(tone_stop);
            }
            if frame >= mode.stop_frame {
                mode.ended = true;
                self.source_ends[i].get_or_insert(mode.stop_frame);
            }
            if frame < onset || !mode.connected {
                if frame >= scheduled && mode.connected && offset > 0.0 {
                    // An initial partial quantum can contain only the skipped
                    // sample. Commit its phase before the next quantum changes
                    // the intrinsic frequency parameter's processing rate.
                    let q = frame / 128 * 128;
                    let accurate = mode.bend.audio_rate(q, self.rate)
                        || self.created >= q as f64 / self.rate
                        || i == 1;
                    let detune = mode.bend.value(q, self.rate);
                    let frequency = (mode.frequency * libm::exp2f(detune / 1200.0))
                        .clamp(-self.rate as f32 / 2.0, self.rate as f32 / 2.0);
                    mode.initialize_phase(offset, frequency, self.rate, accurate, Some(table));
                }
                continue;
            }
            let quantum = frame / 128 * 128;
            let initial = self.created >= quantum as f64 / self.rate;
            let audio_rate = mode.bend.audio_rate(quantum, self.rate) || initial;
            if !self.started {
                mode.onset_bend_a_rate = audio_rate;
            }
            let parameter_frame =
                if (mode.onset_bend_a_rate || i == 1) && frame / 128 == first / 128 {
                    frame - onset % 128
                } else {
                    frame
                };
            let detune = mode.bend.value(parameter_frame, self.rate);
            let memo = &mut self.scales[i];
            if (memo.0, memo.1) != (detune.to_bits(), audio_rate) {
                *memo = (
                    detune.to_bits(),
                    audio_rate,
                    if audio_rate {
                        libm::exp2f(detune * (1.0_f32 / 1200.0))
                    } else {
                        libm::exp2f(detune / 1200.0)
                    },
                );
            }
            let scale = memo.2;
            let base = if i == 1 {
                mode.frequency + self.modulation[(parameter_frame % 128) as usize]
            } else {
                mode.frequency
            };
            let hz = (base * scale).clamp(-self.rate as f32 / 2.0, self.rate as f32 / 2.0);
            let accurate = audio_rate || i == 1;
            if !self.started {
                mode.initialize_phase(offset, hz, self.rate, accurate, Some(table));
            }
            let increment = if audio_rate && !initial && i != 1 {
                (table.rate_scale() * mode.frequency) * scale
            } else {
                hz * table.rate_scale()
            };
            let value = mode
                .oscillator
                .as_mut()
                .expect("Rhodes source phase")
                .next_with_increment(table, frame, hz, increment, accurate);
            if !mode.ended {
                samples[i] = value;
            }
            if i == 2 {
                self.modulation[(frame % 128) as usize] = samples[2]
                    * exp(
                        p.index[0],
                        p.index[1],
                        time,
                        self.start,
                        self.start + p.index_end[0] + p.index_end[1],
                    );
            }
        }
        let elapsed = time - self.start;
        let tone = p.tone.level(elapsed);
        let carrier = p.carrier.level(elapsed);
        let bell = p.bell.level(elapsed);
        let mut hammer = 0.0;
        let noise_end = modes[4]
            .stop_frame
            .min(scheduled.saturating_add(noise.len() as u64));
        if frame >= noise_end {
            modes[4].ended = true;
            self.source_ends[4].get_or_insert(noise_end);
        }
        let q = frame / 128 * 128;
        let source_active = |i: usize| {
            modes[i].connected
                && (q + 128) > scheduled
                && q < modes[i]
                    .stop_frame
                    .min(self.source_ends[i].unwrap_or(u64::MAX))
        };
        let noise_active = source_active(4) && q < noise_end;
        let hammer_active = self.hammer_tail.active(frame, self.rate, noise_active);
        let mix_active = [0, 1, 3].into_iter().any(source_active)
            || hammer_active
            || (p.tonebar.is_some() && source_active(5));
        if frame >= scheduled && modes[4].connected && !modes[4].ended {
            if !self.noise_started {
                self.noise_position = (-offset).max(0.0);
                self.noise_started = true;
            }
            let p = self.noise_position as usize;
            if p < noise.len() {
                let fraction = self.noise_position - p as f64;
                let a = noise[p] as f64;
                let b = noise[(p + 1).min(noise.len() - 1)] as f64;
                hammer = ((1.0 - fraction) * a + fraction * b) as f32;
                self.noise_position += 1.0;
            }
        }
        hammer = if hammer_active {
            self.hammer.process(hammer) * p.hammer_gain
        } else {
            0.0
        };
        let mut mixed = ((samples[0] * tone + samples[1] * carrier) + samples[3] * bell) + hammer;
        if let Some(tonebar) = &p.tonebar {
            mixed += samples[5] * tonebar.level.level(elapsed);
        }
        // With the EMF pickup the envelope moves the tine, before the pickup
        // (the damper's felt stops the tine, not the speaker): as the swing
        // falls, the bark it made falls faster than the fundamental, so a
        // key up darkens as it fades, as the instrument does.
        if let Some(g) = self.graze.as_mut() {
            if time >= g.start && !self.stopped && !self.silent {
                if time >= g.restrike {
                    let step = ((1e-4f64).ln() / (RESTRIKE_FADE * self.rate)).exp();
                    g.fade_step = g.fade_step.min(step);
                }
                if g.countdown == 0 {
                    // The felt's grip on the tine's swing now: the strike's
                    // swing, its own decay since, what the felt has taken
                    // (none while the sustain pedal holds it off).
                    let peak = p.tone.levels[1.min(p.tone.count)].abs().max(1e-12);
                    let own = (p.tone.level(elapsed).abs() / peak).min(1.0) * g.tail as f32;
                    g.step = if g.landed {
                        let swing = self.swing * (g.m as f32) * own;
                        let grip = f64::from(tine_grip(p.lift, swing));
                        (-grip * g.rate / self.rate).exp()
                    } else {
                        1.0
                    };
                    // Rung out: the tine's own ring and the felt have taken
                    // it to -100 dB of its strike; it fades out from there.
                    let held = f64::from(g.level) / f64::from(p.level).max(1e-12);
                    if g.fade_step == 1.0 && held * g.m * f64::from(own) <= RUNG_OUT {
                        g.fade_step = ((1e-4f64).ln() / (RUNG_OUT_FADE * self.rate)).exp();
                    }
                    g.countdown = GRAZE_FRAMES;
                }
                g.countdown -= 1;
                g.m = (g.m * g.step).max(1e-8);
                if p.tone.count > 0 && elapsed >= p.tone.ends[p.tone.count - 1] {
                    g.tail *= self.tail_step;
                }
                g.fade *= g.fade_step;
                if g.fade <= 1e-4 {
                    // -180 dB of the strike: its sources end.
                    self.silent = true;
                }
            }
        }
        let envelope = self.envelope(time);
        let on_tine = self.emf_gain > 0.0;
        if on_tine {
            mixed *= envelope;
        }
        let shaper_active = self.shaper_tail.active(frame, self.rate, mix_active);
        let shaped = if !shaper_active {
            0.0
        } else if let Some(pickup) = self.pickup {
            self.shaper
                .process_with(mixed * p.drive, kernel, |u| pickup.shape(u))
        } else {
            self.shaper.process(mixed * p.drive, curve, kernel)
        };
        let shaped = if self.emf_gain > 0.0 {
            // The coil's voltage: the flux's first difference (within 0.4 dB
            // of the derivative up to 5 kHz at 48 kHz).
            let d = (shaped - self.emf_previous) * self.emf_gain;
            self.emf_previous = shaped;
            d
        } else {
            shaped
        };
        let dc_active = self.dc_tail.active(frame, self.rate, shaper_active);
        let dc = if dc_active {
            self.dc.process(shaped) * p.post
        } else {
            0.0
        };
        let body_active = self.body_tail.active(frame, self.rate, dc_active);
        let body = if body_active {
            self.body.process(dc)
        } else {
            0.0
        };
        let air_active = self.air_tail.active(frame, self.rate, body_active);
        let air = if air_active {
            self.air.process(body)
        } else {
            0.0
        };
        let filter_active = self.filter_tail.active(frame, self.rate, air_active);
        let dry = if filter_active {
            self.filter.process(air)
        } else {
            0.0
        };
        let delayed = if self.delay_tail.active(frame, self.rate, filter_active) {
            let seconds = match p.delay_mod {
                Some(m) => p.delay + scope.at(m, frame),
                None => p.delay,
            };
            delay.sample(dry, seconds) * p.delay_mix
        } else {
            0.0
        };
        let signal = dry + delayed;
        let pan = match p.pan_mod {
            Some(m) => p.pan + scope.at(m, frame),
            None => p.pan,
        };
        if pan.to_bits() != self.pan_for {
            let angle = (pan as f64 * 0.5 + 0.5) * std::f64::consts::FRAC_PI_2;
            self.pan_for = pan.to_bits();
            self.pan_gains = (angle.cos(), angle.sin());
        }
        let (cos, sin) = self.pan_gains;
        self.output_value = envelope;
        // The gain after the pickup (the envelope already moved the tine).
        let mut heard = if on_tine { 1.0 } else { envelope };
        if p.reed_memory {
            // The state transfer above happens before the pickup. Its EMF
            // differentiator and filters need a few milliseconds to settle.
            // Use complementary smoothstep weights so the old voice never
            // doubles the new one and neither boundary has a gain step.
            let cross = |age: f64| {
                let u = ((age - 0.001) / 0.005).clamp(0.0, 1.0);
                (u * u * (3.0 - 2.0 * u)) as f32
            };
            if self.joining {
                heard *= cross(elapsed);
                self.joining = elapsed < 0.006;
            }
            if time >= self.yielding_at {
                let age = time - self.yielding_at;
                heard *= 1.0 - cross(age);
                if age >= 0.006 {
                    self.silent = true;
                }
            }
        }
        if frame >= onset {
            self.started = true;
        }
        let out = [
            ((signal as f64 * cos) as f32) * heard * volume,
            ((signal as f64 * sin) as f32) * heard * volume,
        ];
        match (p.damper, self.damper_at) {
            (Some(damper), Some(at)) if time >= at && self.damper_position < noise.len() => {
                let felt = self.damper_filter[0].process(noise[self.damper_position]);
                let mut thump = self.damper_filter[1].process(felt) * damper.gain * volume;
                self.damper_position += 1;
                if self.stopped {
                    // A stop after the key up takes the damper down with it.
                    thump *= (envelope / self.stop_level).min(1.0);
                }
                [
                    out[0] + (thump as f64 * cos) as f32,
                    out[1] + (thump as f64 * sin) as f32,
                ]
            }
            _ => out,
        }
    }
}
/// Immutable prepared tine resources, shared by jobs; every voice owns its delay line.
#[derive(Clone, Copy)]
pub(crate) struct Tables<'a> {
    sine: &'a WaveTable,
    noise: &'a [f32],
    curve: &'a Curve,
    kernel: &'a Kernel2x,
}
impl Bank {
    pub(crate) fn parts(&mut self) -> (Tables<'_>, &mut [Delay]) {
        (
            Tables {
                sine: &self.sine,
                noise: &self.noise,
                curve: &self.curve,
                kernel: &self.kernel,
            },
            &mut self.delays,
        )
    }
}
impl Tables<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render(
        self,
        delay: &mut Delay,
        state: &mut State,
        frame: u64,
        modes: &mut [Mode; crate::instrument::MAX_SOURCES],
        scope: &dyn crate::scope::Read,
        volume: f32,
        noise: Option<&[f32]>,
    ) -> [f32; 2] {
        state.sample(
            frame,
            modes,
            self.sine,
            noise.unwrap_or(self.noise),
            self.curve,
            self.kernel,
            delay,
            scope,
            volume,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{instrument::Instrument, Command, InstrumentEngine, VoiceId};
    fn start(id: u32, at: f64) -> Command {
        Command::StartInstrument {
            id: VoiceId(id),
            instrument: Instrument::Rhodes,
            params: VoiceParams {
                start_time: at,
                ..VoiceParams::default()
            },
        }
    }
    #[test]
    fn entropy_and_slot_storage_are_validated_and_prepared_once() {
        let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
        assert_eq!(e.command(start(1, 0.0)), Err(Error::NotPrepared));
        assert_eq!(e.prepare_rhodes(&[0.5; 4]), Err(Error::InvalidParameter));
        assert!(e.rhodes_bank.is_none());
        assert!(e.waveforms.is_none());
        let mut noise = vec![0.5; 2880];
        noise[3] = f64::NAN;
        assert_eq!(e.prepare_rhodes(&noise), Err(Error::InvalidParameter));
        noise[3] = 1.0;
        assert_eq!(e.prepare_rhodes(&noise), Err(Error::InvalidParameter));
        noise[3] = 0.0;
        e.prepare_rhodes(&noise).unwrap();
        let bank = e.rhodes_bank.as_ref().unwrap();
        let pointers = (
            bank.noise.as_ptr(),
            bank.delays[0].samples.as_ptr(),
            bank.delays[1].samples.as_ptr(),
        );
        e.command(start(1, 0.0)).unwrap();
        e.command(start(2, 0.0)).unwrap();
        assert_eq!(e.command(start(3, 0.0)), Err(Error::Capacity));
        e.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        e.prepare_rhodes(&noise).unwrap();
        let bank = e.rhodes_bank.as_ref().unwrap();
        assert_eq!(
            pointers,
            (
                bank.noise.as_ptr(),
                bank.delays[0].samples.as_ptr(),
                bank.delays[1].samples.as_ptr()
            )
        );
        let mut late = InstrumentEngine::<1>::new(48000.0).unwrap();
        late.process(&mut [0.0; 1], &mut [0.0; 1]).unwrap();
        assert_eq!(
            late.prepare_rhodes(&noise),
            Err(Error::PreparationAfterStart)
        );
    }
    #[test]
    fn buffer_onset_is_independent_of_the_oscillator_positive_fraction_skip() {
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        e.prepare_rhodes(&vec![0.75; 2880]).unwrap();
        e.command(start(1, 0.019000000000000003)).unwrap();
        e.process(&mut [0.0; 913], &mut [0.0; 913]).unwrap();
        let state = e.voices[0].as_ref().unwrap().1.rhodes.unwrap();
        assert!(state.noise_started);
        assert_eq!(state.noise_position, 1.0);
        assert!(!state.started);
        e.process(&mut [0.0; 1], &mut [0.0; 1]).unwrap();
        let state = e.voices[0].as_ref().unwrap().1.rhodes.unwrap();
        assert_eq!(state.noise_position, 2.0);
        assert!(state.started);
    }
    #[test]
    fn whole_graph_controls_and_shared_clocks_ignore_host_buffer_boundaries() {
        let render = |chunk: usize| {
            let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
            e.prepare_rhodes(&vec![0.25; 2880]).unwrap();
            e.command(start(1, 0.010013)).unwrap();
            let mut l = vec![0.0; 32768];
            let mut r = l.clone();
            for (end, command) in [
                (
                    4096,
                    Command::Release {
                        id: VoiceId(1),
                        at: None,
                    },
                ),
                (
                    8192,
                    Command::PitchBend {
                        id: VoiceId(1),
                        semitones: 1.5,
                    },
                ),
                (12288, start(2, 12288.0 / 48000.0 + 0.000013)),
                (16384, Command::Stop { id: VoiceId(1) }),
                (16400, Command::Stop { id: VoiceId(1) }),
                (20480, Command::Clean { id: VoiceId(1) }),
                (
                    24576,
                    Command::Volume {
                        id: VoiceId(2),
                        value: 0.4,
                    },
                ),
                (32768, Command::Clean { id: VoiceId(2) }),
            ] {
                let mut frame = e.frame() as usize;
                while frame < end {
                    let next = (frame + chunk).min(end);
                    e.process(&mut l[frame..next], &mut r[frame..next]).unwrap();
                    frame = next;
                }
                e.command(command).unwrap();
            }
            assert_eq!(e.active_voices(), 0);
            assert_ne!(l, r);
            assert!(l.iter().any(|v| v.abs() > 0.001));
            (l, r)
        };
        let expected = render(2048);
        assert_eq!(expected, render(73));
        assert_eq!(expected, render(1));
    }
    #[test]
    fn released_bends_remain_live_but_stops_and_cleanup_do_not_repeat() {
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        e.prepare_rhodes(&vec![0.5; 2880]).unwrap();
        e.command(start(1, 0.0)).unwrap();
        e.command(Command::Release {
            id: VoiceId(1),
            at: Some(0.5),
        })
        .unwrap();
        e.command(Command::PitchBend {
            id: VoiceId(1),
            semitones: 1.5,
        })
        .unwrap();
        assert_eq!(e.state(VoiceId(1)).unwrap().pitch_bend, 1.5);
        let original = e.voices[0]
            .as_ref()
            .unwrap()
            .1
            .rhodes
            .unwrap()
            .fade
            .unwrap();
        e.command(Command::Release {
            id: VoiceId(1),
            at: Some(0.2),
        })
        .unwrap();
        assert_eq!(
            e.voices[0]
                .as_ref()
                .unwrap()
                .1
                .rhodes
                .unwrap()
                .fade
                .unwrap()
                .start,
            original.start
        );
        e.command(Command::Stop { id: VoiceId(1) }).unwrap();
        e.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        e.command(Command::Stop { id: VoiceId(1) }).unwrap();
        assert_eq!(
            e.voices[0]
                .as_ref()
                .unwrap()
                .1
                .rhodes
                .unwrap()
                .fade
                .unwrap()
                .start,
            0.0
        );
        e.command(Command::PitchBend {
            id: VoiceId(1),
            semitones: -1.0,
        })
        .unwrap();
        assert_eq!(e.state(VoiceId(1)).unwrap().pitch_bend, 1.5);
        e.command(Command::Clean { id: VoiceId(1) }).unwrap();
        assert_eq!(e.active_voices(), 0);
        e.command(start(2, e.current_time())).unwrap();
        assert!(e.rhodes_bank.as_ref().unwrap().delays[0]
            .samples
            .iter()
            .all(|v| *v == 0.0));
    }
    #[test]
    fn explicit_exponential_effect_uses_its_authoritative_gain_and_validates_before_mutation() {
        use crate::RenderCommand;
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        e.prepare_rhodes(&vec![0.5; 2880]).unwrap();
        e.command(start(1, 0.0)).unwrap();
        assert_eq!(e.rhodes_output_value(VoiceId(1)), Some(1.0));
        for held in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e-99] {
            assert_eq!(
                e.render_command(
                    VoiceId(1),
                    RenderCommand::ExponentialEnvelope {
                        at: 0.0,
                        held,
                        duration: 0.006
                    }
                ),
                Err(Error::InvalidParameter)
            );
        }
        assert_eq!(
            e.render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at: 0.0,
                    held: 1.0,
                    duration: 0.008
                }
            ),
            Err(Error::InvalidParameter)
        );
        e.render_command(
            VoiceId(1),
            RenderCommand::ExponentialEnvelope {
                at: 0.0,
                held: 0.37,
                duration: 0.006,
            },
        )
        .unwrap();
        e.process(&mut [0.0; 1], &mut [0.0; 1]).unwrap();
        assert_eq!(e.rhodes_output_value(VoiceId(1)), Some(0.37));
        e.process(&mut [0.0; 288], &mut [0.0; 288]).unwrap();
        assert_eq!(e.rhodes_output_value(VoiceId(1)), Some(0.0001));
    }
}
