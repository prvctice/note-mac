//! Shared sample/velocity and tone construction for Grand piano and Felt.
//! File access, decoding, cache residency and playback readiness are host work.
use crate::Error;
#[cfg(feature = "reference")]
use crate::VoiceParams;
pub const LAYERS: [u8; 4] = [3, 7, 11, 15];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub velocity: u8,
    pub gain: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub root: u8,
    pub layers: [Layer; 2],
    /// Includes a zero-weight neighbor loaded by the original readiness path.
    pub required: usize,
    pub playback_rate: f32,
    pub attack: f64,
    pub level: f64,
    pub release: f64,
    pub lowpass: f64,
    pub body_gain: f64,
}
impl Plan {
    /// The hand-written Grand piano or Felt plan. Parity reference only: the
    /// app takes plans from the compiled definitions.
    #[cfg(feature = "reference")]
    pub fn new(rate: f64, params: VoiceParams, felt: bool) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        if ![
            params.midi,
            params.velocity,
            params.release,
            params.brightness,
            params.volume,
            params.start_time,
        ]
        .into_iter()
        .all(f64::is_finite)
        {
            return Err(Error::InvalidParameter);
        }
        let root =
            (21.0 + ((params.midi - 21.0) / 3.0 + 0.5).floor() * 3.0).clamp(21.0, 108.0) as u8;
        let velocity = params.velocity.clamp(0.01, 1.0);
        let position = ((velocity * 16.0 - 3.0) / 4.0).clamp(0.0, 3.0);
        let lower = position.floor() as usize;
        let upper = (lower + 1).min(3);
        let blend = position - lower as f64;
        let layers = if lower == upper {
            [Layer {
                velocity: LAYERS[lower],
                gain: 1.0,
            }; 2]
        } else {
            [
                Layer {
                    velocity: LAYERS[lower],
                    gain: 1.0 - blend,
                },
                Layer {
                    velocity: LAYERS[upper],
                    gain: blend,
                },
            ]
        };
        let playback_rate = 2.0_f64.powf((params.midi - f64::from(root)) / 12.0) as f32;
        let release = if felt { 0.22 } else { 0.12 } + params.release * 0.2;
        let lowpass = ((if felt {
            1700.0 + velocity * velocity * 2600.0
        } else {
            6500.0 + velocity * velocity * 12000.0
        }) * params.brightness)
            .clamp(0.0, rate * 0.45);
        if !playback_rate.is_finite()
            || release < 0.0
            || !release.is_finite()
            || !(lowpass as f32).is_finite()
        {
            return Err(Error::InvalidParameter);
        }
        Ok(Self {
            root,
            layers,
            required: if lower == upper { 1 } else { 2 },
            playback_rate,
            attack: if felt { 0.006 } else { 0.0015 },
            level: (if felt { 0.9 } else { 0.82 }) * (0.5 + 0.5 * velocity),
            release,
            lowpass,
            body_gain: if felt { 1.5 } else { 0.0 },
        })
    }
    pub fn source_count(&self) -> usize {
        self.layers[..self.required]
            .iter()
            .filter(|l| l.gain >= 0.001)
            .count()
    }
}

/// A short filtered noise burst a sampled voice adds (a hammer's strike, a
/// damper's landing): white noise through a one-pole low-pass and a
/// bandpass, both at `hz` (the bandpass at Q `q`), with
/// an exponential decay of time constant `decay` seconds, at `level`
/// (linear, against the recording). Level 0 is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Burst {
    pub level: f64,
    pub hz: f64,
    pub q: f64,
    pub decay: f64,
}
impl Burst {
    pub const NONE: Self = Self {
        level: 0.0,
        hz: 1000.0,
        q: 0.7,
        decay: 0.01,
    };
    fn valid(&self) -> bool {
        [self.level, self.hz, self.q, self.decay]
            .into_iter()
            .all(|x| x.is_finite() && (x as f32).is_finite())
            && self.level >= 0.0
            && self.hz > 0.0
            && self.q > 0.0
            && self.decay > 0.0
    }
}

/// The piano action and stereo placement a sampled voice can add to its
/// recordings. [`Mechanics::NONE`] is the plain voice (bit for bit).
///
/// - `hammer`: the strike's noise at the onset (felt on string, the key
///   bottoming on the bed);
/// - `damper`: after the key goes up the strings fall with this time
///   constant (seconds; 0 = no damper model, the envelope's release alone);
///   a key without dampers (a piano's top octave and a half) passes a long
///   one. The voice reports its sources ended once they are 100 dB down;
/// - `damper_noise`: the damper felt landing on the strings at the key up;
/// - `width`: the recording's side signal scale (1 = as recorded, 0 =
///   mono), then `pan` (-1 left .. 1 right, equal power) places it;
/// - `seed`: this strike's noise sequence (so strikes differ);
/// - `align`: when above 0, each recording starts this many seconds before
///   its own attack ([`crate::sample::Pcm::onset`]) plus the profile's
///   `offset`, instead of at `offset`: the layers of one note then line up
///   (recordings whose pre-roll differs by milliseconds cancel each other's
///   low partials when blended), and the pre-roll's latency is gone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mechanics {
    pub hammer: Burst,
    pub damper: f64,
    pub damper_noise: Burst,
    pub width: f64,
    pub pan: f64,
    pub seed: u32,
    pub align: f64,
}
impl Default for Mechanics {
    fn default() -> Self {
        Self::NONE
    }
}
impl Mechanics {
    pub const NONE: Self = Self {
        hammer: Burst::NONE,
        damper: 0.0,
        damper_noise: Burst::NONE,
        width: 1.0,
        pan: 0.0,
        seed: 0,
        align: 0.0,
    };
    /// Whether anything is added to the plain voice.
    pub fn active(&self) -> bool {
        *self
            != Self {
                seed: self.seed,
                ..Self::NONE
            }
    }
    fn valid(&self) -> bool {
        self.hammer.valid()
            && self.damper_noise.valid()
            && [self.damper, self.width, self.pan, self.align]
                .into_iter()
                .all(|x| x.is_finite() && (x as f32).is_finite())
            && self.damper >= 0.0
            && (0.0..=0.05).contains(&self.align)
            && (0.0..=2.0).contains(&self.width)
            && (-1.0..=1.0).contains(&self.pan)
    }
}

/// Plain construction data for a sampled voice: which recordings play at
/// what gains and rate, the envelope (`plan`), and the tone filters. The
/// hand-written Grand piano and Felt build it from their constants
/// ([`SampledProfile::new`]); compiled instrument definitions build it from
/// evaluated expressions. The voice reads only this, never the instrument.
#[derive(Clone, Copy, Debug)]
pub struct SampledProfile {
    pub plan: Plan,
    /// Tone lowpass Q; the cutoff is `plan.lowpass`.
    pub lowpass_q: f64,
    /// Body low-shelf corner in Hz and its Q; the gain is `plan.body_gain` dB.
    pub shelf_frequency: f64,
    pub shelf_q: f64,
    /// Seconds into each recording where playback starts.
    pub offset: f64,
    /// The action noises, damper and placement ([`Mechanics::NONE`]: none).
    pub mechanics: Mechanics,
}
impl SampledProfile {
    /// The hand-written Grand piano (`felt` false) or Felt profile. Parity
    /// reference only.
    #[cfg(feature = "reference")]
    pub fn new(rate: f64, params: VoiceParams, felt: bool) -> Result<Self, Error> {
        Ok(Self {
            plan: Plan::new(rate, params, felt)?,
            lowpass_q: 0.707,
            shelf_frequency: 220.0_f64.min(rate * 0.45),
            shelf_q: 0.707,
            offset: 0.004,
            mechanics: Mechanics::NONE,
        })
    }
    /// Checks an externally built profile: one or two layers of the
    /// recorded bank, finite values, a positive attack and a non-negative
    /// release and offset.
    pub fn valid(&self) -> bool {
        let p = &self.plan;
        let finite = |x: f64| x.is_finite() && (x as f32).is_finite();
        (1..=2).contains(&p.required)
            && p.layers[..p.required].iter().all(|l| {
                Key {
                    root: p.root,
                    layer: l.velocity,
                }
                .valid()
                    && finite(l.gain)
            })
            && p.playback_rate.is_finite()
            && p.playback_rate > 0.0
            && [
                p.attack,
                p.level,
                p.release,
                p.lowpass,
                p.body_gain,
                self.lowpass_q,
                self.shelf_frequency,
                self.shelf_q,
                self.offset,
            ]
            .into_iter()
            .all(finite)
            && p.attack > 0.0
            && p.release >= 0.0
            && self.offset >= 0.0
            && self.mechanics.valid()
    }
}

use crate::{
    biquad::{Biquad, Coefficients, Kind},
    sample::{Config, Source},
    Mode,
};
pub const MAX_RESIDENT_SAMPLES: usize = 64;
pub const MAX_RESIDENT_BYTES: usize = 192 * 1024 * 1024;
/// Bank recordings (Salamander Grand: 30 roots x 4 layers).
const BANK_KEYS: usize = 120;
/// The root that marks a zone key: a recording a definition names by file
/// (a captured or user sample set) rather than a bank recording. Bank
/// roots are 21..=108, so root 0 never names one.
pub const ZONE_ROOT: u8 = 0;
/// Zones one renderer can hold keys for (`Key::zone(0..=255)`).
pub const MAX_ZONES: usize = 256;
/// Every key the bank indexes: the bank recordings, then the zones.
pub const KEYS: usize = BANK_KEYS + MAX_ZONES;
/// A recording the sampled voice plays. Bank recordings are `{ root, layer
/// }` (layer = recorded velocity of 16); file zones are `Key::zone(i)`:
/// `{ root: ZONE_ROOT, layer: i }`, so a plan's two layers of one note can
/// name two zones under one root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub root: u8,
    pub layer: u8,
}
impl Key {
    /// The key of file zone `index` of a definition's zones.
    pub const fn zone(index: u8) -> Self {
        Self {
            root: ZONE_ROOT,
            layer: index,
        }
    }
    /// The zone this key names, if it is a zone key.
    pub fn zone_index(self) -> Option<u8> {
        (self.root == ZONE_ROOT).then_some(self.layer)
    }
    pub fn valid(self) -> bool {
        self.index().is_some()
    }
    fn index(self) -> Option<usize> {
        if let Some(zone) = self.zone_index() {
            return Some(BANK_KEYS + usize::from(zone));
        }
        if !(21..=108).contains(&self.root) || !(self.root - 21).is_multiple_of(3) {
            return None;
        }
        LAYERS
            .iter()
            .position(|v| *v == self.layer)
            .map(|layer| usize::from((self.root - 21) / 3) * 4 + layer)
    }
}
mod resources;
pub use resources::{Bank, PreparedSample, RejectedSample, Residency, SampleToken, RESOURCE_SLOTS};
#[derive(Clone, Copy, Debug)]
struct LayerSource {
    token: SampleToken,
    source: Source,
    gain: f32,
    stop: f64,
}
#[derive(Clone, Copy, Debug)]
struct FilterActivity {
    tail: f64,
    last_input: u64,
    active: bool,
}
impl FilterActivity {
    fn new(filter: Biquad, rate: f64) -> Self {
        Self {
            tail: filter.tail_frames(rate * 30.0),
            last_input: 0,
            active: true,
        }
    }
    // Web Audio's silent-input flag belongs to a whole 128-frame quantum.
    // Each filter keeps its own tail after its upstream node becomes silent.
    fn update(&mut self, frame: u64, input: bool) -> bool {
        self.active = input || self.last_input as f64 + self.tail >= frame as f64;
        if input {
            self.last_input = frame + 128;
        }
        self.active
    }
}
/// One running noise burst: a bandpass over seeded white noise with an
/// exponential envelope, started at a frame.
#[derive(Clone, Copy, Debug)]
struct BurstState {
    filter: Biquad,
    /// A one-pole low-pass at the centre before the bandpass, so the
    /// burst falls 12 dB an octave above it (felt and wood, no hiss).
    smooth: f32,
    pole: f32,
    level: f32,
    fall: f32,
    gain: f32,
    started: bool,
}
impl BurstState {
    fn new(burst: Burst, rate: f64) -> Result<Self, Error> {
        Ok(Self {
            filter: Biquad::new(Coefficients::new(
                Kind::Bandpass,
                rate,
                burst.hz.min(rate * 0.45),
                burst.q,
                0.0,
            )?),
            smooth: 0.0,
            pole: (-std::f64::consts::TAU * burst.hz.min(rate * 0.45) / rate).exp() as f32,
            level: burst.level as f32,
            fall: (-1.0 / (burst.decay * rate)).exp() as f32,
            gain: 0.0,
            started: false,
        })
    }
    fn start(&mut self) {
        if self.level > 0.0 && !self.started {
            self.started = true;
            self.gain = self.level;
        }
    }
    #[inline]
    fn next(&mut self, noise: f32) -> f32 {
        if self.gain < 1e-7 {
            self.gain = 0.0;
            return 0.0;
        }
        self.smooth = noise + self.pole * (self.smooth - noise);
        let y = self.filter.process(self.smooth) * self.gain;
        self.gain *= self.fall;
        y
    }
}

/// The running action of a voice with [`Mechanics`].
#[derive(Clone, Copy, Debug)]
struct Action {
    rate: f64,
    noise: u32,
    hammer: BurstState,
    damper_noise: BurstState,
    /// Seconds of the key up, once it went up.
    key_up: Option<f64>,
    /// The damper's gain on the strings and its per-frame fall.
    damping: f32,
    fall: f32,
    width: f32,
    pan: [f32; 2],
}
impl Action {
    fn new(m: Mechanics, rate: f64) -> Result<Self, Error> {
        let angle = (m.pan + 1.0) * std::f64::consts::FRAC_PI_4;
        Ok(Self {
            rate,
            noise: m.seed.wrapping_mul(2_654_435_761).wrapping_add(0x9e37_79b9) | 1,
            hammer: BurstState::new(m.hammer, rate)?,
            damper_noise: BurstState::new(m.damper_noise, rate)?,
            key_up: None,
            damping: 1.0,
            fall: if m.damper > 0.0 {
                (-1.0 / (m.damper * rate)).exp() as f32
            } else {
                1.0
            },
            width: m.width as f32,
            pan: [
                (angle.cos() * std::f64::consts::SQRT_2) as f32,
                (angle.sin() * std::f64::consts::SQRT_2) as f32,
            ],
        })
    }
    #[inline]
    fn white(&mut self) -> f32 {
        // xorshift32: a fixed sequence per strike.
        let mut x = self.noise;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.noise = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    /// The strings' damper gain and the action noise for one frame at
    /// `time` seconds (the noise is mono, placed with the voice).
    #[inline]
    fn frame(&mut self, time: f64, start: f64) -> (f32, f32) {
        if time >= start {
            self.hammer.start();
        }
        if self.key_up.is_some_and(|up| time >= up) {
            self.damper_noise.start();
            self.damping *= self.fall;
            if self.damping < 1e-5 {
                self.damping = 0.0;
            }
        }
        let n = self.white();
        let noise = self.hammer.next(n) + self.damper_noise.next(n);
        (self.damping, noise)
    }
    #[inline]
    fn place(&self, [l, r]: [f32; 2]) -> [f32; 2] {
        let mid = 0.5 * (l + r);
        let side = 0.5 * (l - r) * self.width;
        [(mid + side) * self.pan[0], (mid - side) * self.pan[1]]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bindings(pub [Option<SampleToken>; 2]);
impl Bindings {
    pub fn cached(bank: &Bank, plan: Plan) -> Result<Self, Error> {
        let mut tokens = [None; 2];
        for (i, layer) in plan.layers[..plan.required].iter().enumerate() {
            tokens[i] = Some(
                bank.cached_token(Key {
                    root: plan.root,
                    layer: layer.velocity,
                })
                .ok_or(Error::NotPrepared)?,
            );
        }
        Ok(Self(tokens))
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    plan: Plan,
    offset: f64,
    start: f64,
    ready: bool,
    retained: bool,
    sources: [Option<LayerSource>; 2],
    tone: [Biquad; 2],
    body: [Biquad; 2],
    tone_activity: FilterActivity,
    body_activity: FilterActivity,
    channels: usize,
    action: Option<Action>,
    align: f64,
}
impl State {
    /// The logical voice before its recordings attach, from a profile.
    pub fn pending_profile(rate: f64, start: f64, profile: SampledProfile) -> Result<Self, Error> {
        let plan = profile.plan;
        let tone = Biquad::new(Coefficients::new(
            Kind::Lowpass,
            rate,
            plan.lowpass,
            profile.lowpass_q,
            0.0,
        )?);
        let body = Biquad::new(Coefficients::new(
            Kind::Lowshelf,
            rate,
            profile.shelf_frequency,
            profile.shelf_q,
            plan.body_gain,
        )?);
        Ok(Self {
            plan,
            offset: profile.offset,
            start,
            ready: false,
            retained: false,
            sources: [None; 2],
            channels: 1,
            tone: [tone; 2],
            body: [body; 2],
            tone_activity: FilterActivity::new(tone, rate),
            body_activity: FilterActivity::new(body, rate),
            align: profile.mechanics.align,
            action: if profile.mechanics.active() {
                Some(Action::new(profile.mechanics, rate)?)
            } else {
                None
            },
        })
    }
    /// The key went up at `at` seconds: the damper falls from then (a voice
    /// with [`Mechanics`]; otherwise nothing changes).
    pub fn key_up(&mut self, at: f64) {
        if let Some(action) = &mut self.action {
            if action.key_up.is_none() && at.is_finite() {
                action.key_up = Some(at);
            }
        }
    }
    /// A voice with its cached recordings attached now, from a profile.
    pub fn with_profile(
        bank: &Bank,
        rate: f64,
        frame: u64,
        start: f64,
        profile: SampledProfile,
    ) -> Result<Self, Error> {
        let state = Self::pending_profile(rate, start, profile)?;
        state.attach(bank, rate, frame, Bindings::cached(bank, state.plan)?, 0.0)
    }
    pub fn cached_bindings(&self, bank: &Bank) -> Result<Bindings, Error> {
        Bindings::cached(bank, self.plan)
    }
    pub fn attach(
        &self,
        bank: &Bank,
        rate: f64,
        frame: u64,
        bindings: Bindings,
        bend: f64,
    ) -> Result<Self, Error> {
        if self.ready
            || !bend.is_finite()
            || bindings.0[self.plan.required..].iter().any(Option::is_some)
        {
            return Err(Error::InvalidParameter);
        }
        // Validate the entire original ready pair, including zero-weight neighbors.
        for (i, layer) in self.plan.layers[..self.plan.required].iter().enumerate() {
            let token = bindings.0[i].ok_or(Error::NotPrepared)?;
            bank.admissible(
                token,
                Key {
                    root: self.plan.root,
                    layer: layer.velocity,
                },
            )
            .ok_or(Error::NotPrepared)?;
        }
        let mut next = *self;
        let mut index = 0;
        for (i, layer) in self.plan.layers[..self.plan.required].iter().enumerate() {
            if layer.gain < 0.001 {
                continue;
            }
            let token = bindings.0[i].unwrap();
            let pcm = bank.get_token(token).unwrap();
            let offset = if self.align > 0.0 {
                (pcm.onset() - self.align).max(0.0) + self.offset
            } else {
                self.offset
            };
            let mut source = Source::new(
                pcm.info(),
                rate,
                frame,
                Config {
                    start: self.start.max(frame as f64 / rate),
                    offset,
                    playback_rate: f64::from(self.plan.playback_rate),
                },
            )?;
            source.detune(bend * 100.0, 0.025)?;
            next.sources[index] = Some(LayerSource {
                token,
                source,
                gain: layer.gain as f32,
                stop: f64::INFINITY,
            });
            index += 1;
        }
        next.channels = next
            .sources
            .iter()
            .flatten()
            .map(|s| bank.get_token(s.token).unwrap().info().channels)
            .max()
            .unwrap_or(1);
        next.ready = true;
        Ok(next)
    }
    fn tokens(&self) -> [Option<SampleToken>; 2] {
        self.sources.map(|s| s.map(|s| s.token))
    }
    pub fn retain(&mut self, bank: &mut Bank) -> Result<(), Error> {
        if !self.ready || self.retained {
            return Err(Error::InvalidParameter);
        }
        bank.retain(self.tokens())?;
        self.retained = true;
        Ok(())
    }
    pub fn release(&mut self, bank: &mut Bank) {
        if self.retained {
            bank.release(self.tokens());
            self.retained = false;
        }
    }
    pub fn source_count(&self) -> usize {
        self.sources.iter().flatten().count()
    }
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub(crate) fn can_resume_suspended(&self, previous: u64) -> bool {
        self.sources
            .iter()
            .flatten()
            .all(|s| s.source.frame() == previous)
    }
    pub(crate) fn resume_suspended_frame(&mut self, frame: u64) {
        if let Some(layer) = self.sources.iter().flatten().next() {
            let gap = frame - layer.source.frame();
            self.tone_activity.last_input += gap;
            self.body_activity.last_input += gap;
        }
        for layer in self.sources.iter_mut().flatten() {
            layer.source.resume_suspended_frame(frame);
        }
    }
    pub fn detune(&mut self, index: usize, cents: f64, tau: f64) -> Result<(), Error> {
        self.sources
            .get_mut(index)
            .and_then(Option::as_mut)
            .ok_or(Error::InvalidParameter)?
            .source
            .detune(cents, tau)
    }
    pub fn bend(&mut self, semitones: f64) -> Result<(), Error> {
        let mut next = *self;
        for layer in next.sources.iter_mut().flatten() {
            layer.source.detune(semitones * 100.0, 0.025)?;
        }
        *self = next;
        Ok(())
    }
    pub fn sample(
        &mut self,
        bank: &Bank,
        modes: &mut [Mode; crate::instrument::MAX_SOURCES],
    ) -> Result<[f32; 2], Error> {
        if !self.ready {
            return Ok([0.0; 2]);
        }
        let frame = self
            .sources
            .iter()
            .flatten()
            .next()
            .map_or(0, |l| l.source.frame());
        if frame.is_multiple_of(128) {
            let channels = self
                .sources
                .iter()
                .enumerate()
                .filter_map(|(i, layer)| {
                    layer
                        .as_ref()
                        .filter(|l| {
                            modes[i].connected
                                && l.source.ended_frame().is_none_or(|end| end > frame)
                        })
                        .and_then(|l| bank.get_token(l.token))
                        .map(|pcm| pcm.info().channels)
                })
                .max();
            let tone_active = self.tone_activity.update(frame, channels.is_some());
            self.body_activity.update(frame, tone_active);
            let channels = channels.unwrap_or(1);
            if channels != self.channels {
                // Original max-channel inputs fall back to mono when the final
                // stereo source is disabled. Biquad channel reinitialization
                // clears its history; retain fixed storage while preserving it.
                for filter in self.tone.iter_mut().chain(self.body.iter_mut()) {
                    filter.reset();
                }
                self.channels = channels;
            }
        }
        let mut sum = [0.0; 2];
        for (index, layer) in self.sources.iter_mut().enumerate() {
            let Some(layer) = layer else {
                continue;
            };
            let mode = &mut modes[index];
            if mode.stop != layer.stop {
                layer.source.stop(mode.stop)?;
                layer.stop = mode.stop;
            }
            let pcm = bank.get_token(layer.token).ok_or(Error::NotPrepared)?;
            let mut left = [0.0];
            let mut right = [0.0];
            layer.source.process(pcm, &mut left, &mut right)?;
            mode.ended = layer.source.ended_frame().is_some();
            if mode.connected {
                sum[0] += left[0] * layer.gain;
                sum[1] += right[0] * layer.gain;
            }
        }
        if let Some(action) = &mut self.action {
            // The action's noise goes through the voice's tone filters with
            // the strings: a felt voice's thump is as dark as its notes.
            let (damping, noise) = action.frame(frame as f64 / action.rate, self.start);
            sum[0] = sum[0] * damping + noise;
            sum[1] = sum[1] * damping + noise;
        }
        for (channel, value) in sum.iter_mut().enumerate() {
            let tone = if self.tone_activity.active {
                self.tone[channel].process(*value)
            } else {
                0.0
            };
            *value = if self.body_activity.active {
                self.body[channel].process(tone)
            } else {
                0.0
            };
        }
        if let Some(action) = &self.action {
            sum = action.place(sum);
        }
        Ok(sum)
    }
    pub fn ended(&self) -> bool {
        self.ready
            && (self
                .sources
                .iter()
                .flatten()
                .all(|l| l.source.ended_frame().is_some())
                || self.action.is_some_and(|a| {
                    a.damping == 0.0 && a.hammer.gain == 0.0 && a.damper_noise.gain == 0.0
                }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mechanics() -> Mechanics {
        Mechanics {
            hammer: Burst {
                level: 0.05,
                hz: 600.0,
                q: 0.9,
                decay: 0.01,
            },
            damper: 0.05,
            damper_noise: Burst {
                level: 0.02,
                hz: 300.0,
                q: 0.9,
                decay: 0.03,
            },
            width: 0.5,
            pan: -0.4,
            seed: 7,
            align: 0.0015,
        }
    }
    #[test]
    fn plain_mechanics_are_inactive_and_any_part_activates_them() {
        assert!(!Mechanics::NONE.active());
        assert!(!Mechanics {
            seed: 99,
            ..Mechanics::NONE
        }
        .active());
        assert!(mechanics().active());
        assert!(Mechanics {
            width: 0.9,
            ..Mechanics::NONE
        }
        .active());
        assert!(mechanics().valid());
        assert!(!Mechanics {
            pan: 1.5,
            ..mechanics()
        }
        .valid());
        assert!(!Mechanics {
            damper: -1.0,
            ..mechanics()
        }
        .valid());
    }
    #[test]
    fn the_damper_falls_by_its_time_constant_from_the_key_up() {
        let rate = 48000.0;
        let mut a = Action::new(mechanics(), rate).unwrap();
        a.key_up = Some(1.0);
        // Held: no damping.
        let (g, _) = a.frame(0.5, 0.0);
        assert_eq!(g, 1.0);
        // 0.1 s after the key up: exp(-0.1 / 0.05) = -17.4 dB.
        let mut g = 1.0;
        for n in 0..=(0.1 * rate) as usize {
            g = a.frame(1.0 + n as f64 / rate, 0.0).0;
        }
        let db = 20.0 * f64::from(g).log10();
        assert!((db - (-17.37)).abs() < 0.1, "{db}");
        // It reaches exact silence (the voice then reports its end).
        for n in 0..(2.0 * rate) as usize {
            g = a.frame(1.2 + n as f64 / rate, 0.0).0;
        }
        assert_eq!(g, 0.0);
    }
    #[test]
    fn the_hammer_sounds_at_the_onset_and_the_damper_felt_at_the_key_up() {
        let rate = 48000.0;
        let mut a = Action::new(mechanics(), rate).unwrap();
        let energy = |a: &mut Action, from: f64, to: f64| {
            let mut e = 0.0;
            for n in (from * rate) as usize..(to * rate) as usize {
                let (_, x) = a.frame(n as f64 / rate, 0.1);
                e += f64::from(x * x);
            }
            e
        };
        assert_eq!(energy(&mut a, 0.0, 0.1), 0.0, "silent before the onset");
        let strike = energy(&mut a, 0.1, 0.15);
        assert!(strike > 0.0);
        energy(&mut a, 0.15, 0.4);
        assert!(
            energy(&mut a, 0.4, 0.5) < strike * 1e-6,
            "the strike decays"
        );
        a.key_up = Some(0.6);
        assert!(energy(&mut a, 0.5, 0.6) < strike * 1e-6);
        assert!(
            energy(&mut a, 0.6, 0.65) > strike * 1e-3,
            "the damper lands"
        );
        // Strikes with other seeds differ; the same seed repeats.
        let run = |seed| {
            let mut a = Action::new(
                Mechanics {
                    seed,
                    ..mechanics()
                },
                rate,
            )
            .unwrap();
            (0..480)
                .map(|n| a.frame(n as f64 / rate, 0.0).1)
                .collect::<Vec<_>>()
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }
    #[test]
    fn placement_narrows_the_side_and_pans_at_equal_power() {
        let a = Action::new(mechanics(), 48000.0).unwrap();
        // A pure side signal is scaled by the width.
        let [l, r] = Action::new(
            Mechanics {
                pan: 0.0,
                ..mechanics()
            },
            48000.0,
        )
        .unwrap()
        .place([1.0, -1.0]);
        assert!((l - 0.5).abs() < 1e-6 && (r + 0.5).abs() < 1e-6);
        // A mono signal panned left keeps its power.
        let [l, r] = a.place([1.0, 1.0]);
        assert!(l > r);
        assert!((l * l + r * r - 2.0).abs() < 1e-5, "{}", l * l + r * r);
        // Width 1, pan 0 is the identity.
        let plain = Action::new(
            Mechanics {
                hammer: Burst::NONE,
                damper_noise: Burst::NONE,
                damper: 0.0,
                width: 1.0,
                pan: 0.0,
                seed: 1,
                align: 0.0,
            },
            48000.0,
        )
        .unwrap();
        let [l, r] = plain.place([0.3, -0.7]);
        assert!((l - 0.3).abs() < 1e-6 && (r + 0.7).abs() < 1e-6);
    }
    #[test]
    fn adjacent_dynamics_keep_recorded_levels_and_zero_weight_readiness_neighbor() {
        for (v, expected) in [
            (0.01, (3, 7, 0.0)),
            (0.1875, (3, 7, 0.0)),
            (0.3125, (3, 7, 0.5)),
            (0.4375, (7, 11, 0.0)),
            (0.6875, (11, 15, 0.0)),
        ] {
            let p = Plan::new(
                48000.0,
                VoiceParams {
                    velocity: v,
                    ..Default::default()
                },
                false,
            )
            .unwrap();
            assert_eq!(p.required, 2);
            assert_eq!(
                (p.layers[0].velocity, p.layers[1].velocity, p.layers[1].gain),
                expected
            );
            assert_eq!(p.layers[0].gain + p.layers[1].gain, 1.0);
            assert_eq!(p.source_count(), if expected.2 == 0.0 { 1 } else { 2 });
        }
        let p = Plan::new(
            48000.0,
            VoiceParams {
                velocity: 1.0,
                ..Default::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(p.required, 1);
        assert_eq!(
            p.layers[0],
            Layer {
                velocity: 15,
                gain: 1.0
            }
        );
    }
    #[test]
    fn roots_round_up_at_minor_third_midpoints_and_clamp_to_the_recorded_bank() {
        for (midi, root) in [
            (0.0, 21),
            (21.0, 21),
            (22.4999, 21),
            (22.5, 24),
            (59.0, 60),
            (60.0, 60),
            (61.4999, 60),
            (61.5, 63),
            (127.0, 108),
        ] {
            let p = Plan::new(
                48000.0,
                VoiceParams {
                    midi,
                    ..Default::default()
                },
                false,
            )
            .unwrap();
            assert_eq!(p.root, root);
            assert_eq!(
                p.playback_rate,
                2.0_f64.powf((midi - f64::from(root)) / 12.0) as f32
            );
        }
    }
    #[test]
    fn felt_and_grand_use_their_own_authored_tone_and_damper_envelopes() {
        let params = VoiceParams {
            velocity: 0.5,
            release: 1.0,
            brightness: 0.5,
            ..Default::default()
        };
        let grand = Plan::new(48000.0, params, false).unwrap();
        let felt = Plan::new(48000.0, params, true).unwrap();
        assert_eq!(grand.lowpass, 4750.0);
        assert_eq!(felt.lowpass, 1175.0);
        assert_eq!(
            (grand.attack, grand.release, grand.body_gain),
            (0.0015, 0.32, 0.0)
        );
        assert_eq!((felt.attack, felt.body_gain), (0.006, 1.5));
        assert!((felt.release - 0.42).abs() < 1e-14);
        assert_eq!(grand.level, 0.82 * 0.75);
        assert_eq!(felt.level, 0.9 * 0.75);
    }
}
