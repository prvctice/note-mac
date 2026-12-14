//! Synthesized percussion: one voice type that plays any drum pad from its
//! parameters ([`PadParams`]), the DSP of the `percussion` instrument family.
//!
//! A pad is the sum of four layers, each optional (a zero level skips it):
//!
//! - **Body**: up to three pinged modal resonators (a fundamental and two
//!   partials) sharing an exponential **pitch envelope**. A resonator is a
//!   damped rotating phasor struck by a raised-cosine pulse of `strike`
//!   seconds; a zero-width strike is a single-sample impulse, which makes
//!   the body a phase-reset sine oscillator (the kick). A wider strike
//!   rounds the attack the way a bridged-T drum circuit's ping does (toms,
//!   snare shells, rims). Each mode keeps its decay through the sweep (the
//!   rotation's magnitude is the decay, its angle the pitch).
//! - **Noise**: white noise through a highpass, an optional band-pass and a
//!   lowpass (state-variable filters), on its own envelope: a short linear
//!   attack, then an exponential decay. `bursts` > 1 restrikes it that many
//!   times `spacing` apart, each with the short `burst_decay`, the last one
//!   with the full decay: a hand clap.
//! - **Metal**: up to six band-limited (polyBLEP) square oscillators at
//!   inharmonic ratios ([`METAL_808`] by default) through a steep (24 dB an
//!   octave) highpass and a band-pass: hats, cymbals and (with two squares)
//!   a cowbell. A second, lower band (its own highpass an octave under its
//!   band-pass) with its own decay gives cymbals their low wash and a
//!   cowbell its two-stage ring.
//! - **Click**: a short pinged resonator plus a little white noise: the
//!   beater's contact.
//!
//! The sum runs through an optional soft-clip **drive** (with a bias for
//! even harmonics), all at [`OVERSAMPLE`] times the output rate, and is
//! decimated by a half-band FIR. At the output rate: an optional highpass,
//! a DC blocker, the level, the choke fade and a constant-power pan.
//!
//! **Velocity changes the timbre**, not only the level ([`Response`]):
//! softer hits are darker (every filter and the click lower by up to
//! `tone` octaves), shorter (`decay`), with less pitch sweep (`sweep`) and
//! a quieter noise layer (`noise_db`). **Every hit varies** a little
//! ([`Variation`]): its tuning by up to `cents`, its level by up to `db`,
//! its decays by up to `decay`, a new noise seed and new metal phases, all
//! drawn from the hit's `seed`, so a render is reproducible bit for bit.
//!
//! **Choke** ([`PercussionVoice::choke`]) fades the voice out over
//! [`CHOKE_SECONDS`] on a raised cosine, never a hard cut. A **retrigger**
//! of a sounding voice (`start` while active) carries the last output
//! sample into the new hit and lets it decay over [`RETRIGGER_SECONDS`],
//! so the restart is never a step.
//!
//! Construction ([`PercussionVoice::new`]) is ordinary-thread work; every
//! other method runs on the audio thread and never allocates, frees or
//! locks.

/// The internal rate is this many times the output rate.
pub const OVERSAMPLE: usize = 2;
/// A choke's fade (seconds): 4 ms, within the 3-5 ms a drum machine's choke
/// uses; a raised cosine from the current level to silence.
pub const CHOKE_SECONDS: f32 = 0.004;
/// A retrigger's carry-over decay (seconds, time constant).
pub const RETRIGGER_SECONDS: f32 = 0.0012;
/// The voice ends once everything it could still play is under this
/// amplitude (-110 dB full scale).
pub const SILENCE: f32 = 3.2e-6;
/// The longest a hit may sound (seconds), whatever its decays.
pub const MAX_SECONDS: f32 = 12.0;
/// The six square oscillators of the classic analog hat and cymbal circuit
/// (205.3, 304.4, 369.6, 522.7, 540 and 800 Hz), as ratios of the lowest.
pub const METAL_808: [f32; 6] = [1.0, 1.482_7, 1.800_3, 2.546_0, 2.630_3, 3.896_7];
/// Most bursts a noise layer strikes.
pub const MAX_BURSTS: usize = 8;

/// One body partial (the fundamental is [`Body::hz`] at ratio 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partial {
    /// Frequency as a ratio of the body's (it follows the pitch sweep).
    pub ratio: f32,
    /// Amplitude (0 is off).
    pub level: f32,
    /// Time to fall 60 dB (seconds).
    pub decay: f32,
}
impl Partial {
    pub const OFF: Self = Self {
        ratio: 1.0,
        level: 0.0,
        decay: 0.1,
    };
}

/// The tuned body: pinged resonators under one pitch envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Amplitude of the fundamental (0 turns the body off).
    pub level: f32,
    /// The fundamental the sweep settles on (Hz).
    pub hz: f32,
    /// The fundamental's time to fall 60 dB (seconds).
    pub decay: f32,
    /// How far above `hz` the pitch starts (semitones; negative rises).
    pub sweep: f32,
    /// The sweep's time constant (seconds): it falls by 1/e in this time.
    pub sweep_time: f32,
    /// The strike pulse's width (seconds): 0 is an impulse (a phase-reset
    /// sine); wider rounds the attack.
    pub strike: f32,
    pub partials: [Partial; 2],
}
impl Body {
    pub const OFF: Self = Self {
        level: 0.0,
        hz: 100.0,
        decay: 0.2,
        sweep: 0.0,
        sweep_time: 0.01,
        strike: 0.0,
        partials: [Partial::OFF; 2],
    };
}

/// The noise layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    /// Amplitude (0 is off).
    pub level: f32,
    /// Linear rise of each burst (seconds; at least one sample).
    pub attack: f32,
    /// The last burst's time to fall 60 dB (seconds).
    pub decay: f32,
    /// Filter corners (Hz); 0 leaves that filter out.
    pub highpass: f32,
    pub bandpass: f32,
    pub lowpass: f32,
    /// The band-pass's Q.
    pub q: f32,
    /// How many times the noise is struck (1..=[`MAX_BURSTS`]).
    pub bursts: u8,
    /// Seconds between bursts.
    pub spacing: f32,
    /// Every burst but the last falls 60 dB in this time (seconds).
    pub burst_decay: f32,
}
impl Noise {
    pub const OFF: Self = Self {
        level: 0.0,
        attack: 0.0005,
        decay: 0.2,
        highpass: 0.0,
        bandpass: 0.0,
        lowpass: 0.0,
        q: 0.707,
        bursts: 1,
        spacing: 0.01,
        burst_decay: 0.02,
    };
}

/// The metal layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metal {
    /// Amplitude of the high band (0 is off, with `low_level`).
    pub level: f32,
    /// The lowest square's frequency (Hz); the others follow `ratios`.
    pub hz: f32,
    /// The squares' frequency ratios.
    pub ratios: [f32; 6],
    /// How many squares sound (1..=6).
    pub count: u8,
    /// High band: highpass, then band-pass at `bandpass` with `q` (a 0
    /// corner leaves that filter out).
    pub highpass: f32,
    pub bandpass: f32,
    pub q: f32,
    /// The high band's time to fall 60 dB (seconds).
    pub decay: f32,
    /// The low band: band-pass corner (Hz), amplitude and decay.
    pub low_bandpass: f32,
    pub low_level: f32,
    pub low_decay: f32,
}
impl Metal {
    pub const OFF: Self = Self {
        level: 0.0,
        hz: 205.3,
        ratios: METAL_808,
        count: 6,
        highpass: 6000.0,
        bandpass: 9000.0,
        q: 1.0,
        decay: 0.1,
        low_bandpass: 3500.0,
        low_level: 0.0,
        low_decay: 0.5,
    };
}

/// The click layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    /// Amplitude (0 is off).
    pub level: f32,
    /// The click resonator (Hz).
    pub hz: f32,
    /// Time to fall 60 dB (seconds).
    pub decay: f32,
    /// The share of white noise in the click (0..1).
    pub noise: f32,
}
impl Click {
    pub const OFF: Self = Self {
        level: 0.0,
        hz: 3000.0,
        decay: 0.004,
        noise: 0.3,
    };
}

/// How velocity changes a hit (v in 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Response {
    /// Level is `v^curve`.
    pub curve: f32,
    /// At v = 0 every filter and the click sit this many octaves lower.
    pub tone: f32,
    /// At v = 0 the decays are shorter by this fraction.
    pub decay: f32,
    /// At v = 0 the pitch sweep is shallower by this fraction.
    pub sweep: f32,
    /// At v = 0 the noise layer is this many dB louder (negative: quieter)
    /// relative to the rest.
    pub noise_db: f32,
}
impl Response {
    pub const DEFAULT: Self = Self {
        curve: 1.5,
        tone: 1.0,
        decay: 0.25,
        sweep: 0.4,
        noise_db: 0.0,
    };
}

/// How much each hit varies (uniform, plus or minus).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variation {
    pub cents: f32,
    pub db: f32,
    /// A fraction of every decay.
    pub decay: f32,
}
impl Variation {
    pub const DEFAULT: Self = Self {
        cents: 4.0,
        db: 0.5,
        decay: 0.03,
    };
    pub const NONE: Self = Self {
        cents: 0.0,
        db: 0.0,
        decay: 0.0,
    };
}

/// Everything one pad plays: its layers and its output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadParams {
    pub body: Body,
    pub noise: Noise,
    /// How strongly the moving head excites the wires (0 = independent noise).
    pub wires: f32,
    pub metal: Metal,
    pub click: Click,
    /// Soft-clip drive, 0 (clean) to 1.
    pub drive: f32,
    /// The drive's bias (even harmonics), -0.5..0.5.
    pub bias: f32,
    /// Output highpass corner (Hz); 0 leaves it out.
    pub highpass: f32,
    /// Output amplitude.
    pub level: f32,
    /// -1 (left) to 1 (right), constant power.
    pub pan: f32,
    pub response: Response,
    pub variation: Variation,
}
impl PadParams {
    /// A silent pad (every layer off).
    pub const SILENT: Self = Self {
        body: Body::OFF,
        noise: Noise::OFF,
        wires: 0.0,
        metal: Metal::OFF,
        click: Click::OFF,
        drive: 0.0,
        bias: 0.0,
        highpass: 0.0,
        level: 1.0,
        pan: 0.0,
        response: Response::DEFAULT,
        variation: Variation::DEFAULT,
    };

    /// Every value finite and in its range.
    pub fn valid(&self) -> bool {
        let r = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
        let corner = |x: f32| r(x, 0.0, 96000.0);
        let b = &self.body;
        let n = &self.noise;
        let m = &self.metal;
        let c = &self.click;
        let s = &self.response;
        let v = &self.variation;
        r(b.level, 0.0, 8.0)
            && r(b.hz, 5.0, 20000.0)
            && r(b.decay, 0.001, 30.0)
            && r(b.sweep, -48.0, 72.0)
            && r(b.sweep_time, 0.0001, 2.0)
            && r(b.strike, 0.0, 0.01)
            && b.partials
                .iter()
                .all(|p| r(p.ratio, 0.05, 40.0) && r(p.level, 0.0, 8.0) && r(p.decay, 0.001, 30.0))
            && r(n.level, 0.0, 8.0)
            && r(n.attack, 0.0, 0.1)
            && r(n.decay, 0.001, 30.0)
            && corner(n.highpass)
            && corner(n.bandpass)
            && corner(n.lowpass)
            && r(n.q, 0.1, 40.0)
            && (1..=MAX_BURSTS as u8).contains(&n.bursts)
            && r(n.spacing, 0.0005, 0.1)
            && r(n.burst_decay, 0.001, 2.0)
            && r(m.level, 0.0, 8.0)
            && r(m.hz, 10.0, 8000.0)
            && m.ratios.iter().all(|x| r(*x, 0.1, 40.0))
            && (1..=6).contains(&m.count)
            && corner(m.highpass)
            && corner(m.bandpass)
            && r(m.q, 0.1, 40.0)
            && r(m.decay, 0.001, 30.0)
            && corner(m.low_bandpass)
            && r(m.low_level, 0.0, 8.0)
            && r(m.low_decay, 0.001, 30.0)
            && r(c.level, 0.0, 8.0)
            && r(c.hz, 20.0, 40000.0)
            && r(c.decay, 0.0001, 0.2)
            && r(c.noise, 0.0, 1.0)
            && r(self.drive, 0.0, 1.0)
            && r(self.wires, 0.0, 1.0)
            && r(self.bias, -0.5, 0.5)
            && r(self.highpass, 0.0, 20000.0)
            && r(self.level, 0.0, 8.0)
            && r(self.pan, -1.0, 1.0)
            && r(s.curve, 0.1, 6.0)
            && r(s.tone, 0.0, 6.0)
            && r(s.decay, 0.0, 0.95)
            && r(s.sweep, 0.0, 1.0)
            && r(s.noise_db, -48.0, 24.0)
            && r(v.cents, 0.0, 100.0)
            && r(v.db, 0.0, 6.0)
            && r(v.decay, 0.0, 0.5)
    }
}

/// A pad's player controls: what a drum machine's per-voice knobs turn.
/// Each maps onto the pad's underlying parameters ([`PadParams::with_controls`]);
/// [`Controls::NEUTRAL`] leaves the pad as authored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    /// Semitones: the body and metal follow fully, the click and the
    /// noise's band half as far.
    pub tune: f32,
    /// 0..1, 0.5 as authored: every decay times 2^(4 (decay - 0.5)), a
    /// quarter to four times.
    pub decay: f32,
    /// 0..1, 0.5 as authored: every filter and the click move
    /// 3 (tone - 0.5) octaves, the body's partials 12 (tone - 0.5) dB.
    pub tone: f32,
    /// 0..1: the soft-clip drive (absolute, not relative).
    pub drive: f32,
    /// Output amplitude (linear).
    pub level: f32,
    /// -1..1.
    pub pan: f32,
    /// 0..1, 0.5 as authored: the pitch sweep's depth (none at 0, double at
    /// 1) and the click 12 (punch - 0.5) dB.
    pub punch: f32,
    /// 0..1, 0.5 as authored: the noise layer 24 (snap - 0.5) dB (a snare's
    /// wires, a tom's skin noise).
    pub snap: f32,
    /// 0..1, 0.5 as authored: a clap's burst spacing times
    /// 2^(2 (spread - 0.5)); the metal's ratios stretched or squeezed.
    pub spread: f32,
    /// Output highpass corner (Hz); 0 leaves it out.
    pub highpass: f32,
}
impl Controls {
    pub const NEUTRAL: Self = Self {
        tune: 0.0,
        decay: 0.5,
        tone: 0.5,
        drive: 0.0,
        level: 1.0,
        pan: 0.0,
        punch: 0.5,
        snap: 0.5,
        spread: 0.5,
        highpass: 0.0,
    };
}

impl PadParams {
    /// This pad under player controls `c`, clamped into range (see
    /// [`Controls`]). The authored drive, level, pan and highpass are
    /// replaced by the controls'. No allocation.
    pub fn with_controls(&self, c: &Controls) -> Self {
        let fin = |x: f32, d: f32| if x.is_finite() { x } else { d };
        let tune = fin(c.tune, 0.0).clamp(-48.0, 48.0);
        let unit = |x: f32| fin(x, 0.5).clamp(0.0, 1.0);
        let pitch = libm::exp2f(tune / 12.0);
        let half = libm::exp2f(tune / 24.0);
        let decay = libm::exp2f(4.0 * (unit(c.decay) - 0.5));
        let tone = unit(c.tone) - 0.5;
        let bright = libm::exp2f(3.0 * tone);
        let partials = libm::powf(10.0, 12.0 * tone / 20.0);
        let punch = unit(c.punch);
        let snap = libm::powf(10.0, 24.0 * (unit(c.snap) - 0.5) / 20.0);
        let spread = unit(c.spread) - 0.5;
        let mut p = *self;
        let b = &mut p.body;
        b.hz *= pitch;
        b.decay *= decay;
        b.sweep *= 2.0 * punch;
        for partial in &mut b.partials {
            partial.decay *= decay;
            partial.level *= partials;
        }
        let n = &mut p.noise;
        n.level *= snap;
        n.decay *= decay;
        n.highpass *= bright;
        n.bandpass *= bright * half;
        n.lowpass *= bright;
        n.spacing *= libm::exp2f(2.0 * spread);
        let m = &mut p.metal;
        m.hz *= pitch;
        m.decay *= decay;
        m.low_decay *= decay;
        m.highpass *= bright;
        m.bandpass *= bright;
        m.low_bandpass *= bright;
        let stretch = 1.0 + 0.4 * spread;
        for r in &mut m.ratios {
            *r = libm::powf(*r, stretch);
        }
        let k = &mut p.click;
        k.hz *= bright * half;
        k.level *= libm::powf(10.0, 12.0 * (punch - 0.5) / 20.0);
        p.drive = fin(c.drive, 0.0);
        p.level = fin(c.level, 1.0);
        p.pan = fin(c.pan, 0.0);
        p.highpass = fin(c.highpass, 0.0);
        p.clamped()
    }

    /// Every value pulled into its range (non-finite values to a safe
    /// default), so the result is [`Self::valid`].
    pub fn clamped(&self) -> Self {
        let c = |x: f32, lo: f32, hi: f32| if x.is_finite() { x.clamp(lo, hi) } else { lo };
        let corner = |x: f32| c(x, 0.0, 96000.0);
        let mut p = *self;
        let b = &mut p.body;
        b.level = c(b.level, 0.0, 8.0);
        b.hz = c(b.hz, 5.0, 20000.0);
        b.decay = c(b.decay, 0.001, 30.0);
        b.sweep = c(b.sweep, -48.0, 72.0);
        b.sweep_time = c(b.sweep_time, 0.0001, 2.0);
        b.strike = c(b.strike, 0.0, 0.01);
        for q in &mut b.partials {
            q.ratio = c(q.ratio, 0.05, 40.0);
            q.level = c(q.level, 0.0, 8.0);
            q.decay = c(q.decay, 0.001, 30.0);
        }
        let n = &mut p.noise;
        n.level = c(n.level, 0.0, 8.0);
        n.attack = c(n.attack, 0.0, 0.1);
        n.decay = c(n.decay, 0.001, 30.0);
        n.highpass = corner(n.highpass);
        n.bandpass = corner(n.bandpass);
        n.lowpass = corner(n.lowpass);
        n.q = c(n.q, 0.1, 40.0);
        n.bursts = n.bursts.clamp(1, MAX_BURSTS as u8);
        n.spacing = c(n.spacing, 0.0005, 0.1);
        n.burst_decay = c(n.burst_decay, 0.001, 2.0);
        let m = &mut p.metal;
        m.level = c(m.level, 0.0, 8.0);
        m.hz = c(m.hz, 10.0, 8000.0);
        for r in &mut m.ratios {
            *r = c(*r, 0.1, 40.0);
        }
        m.count = m.count.clamp(1, 6);
        m.highpass = corner(m.highpass);
        m.bandpass = corner(m.bandpass);
        m.q = c(m.q, 0.1, 40.0);
        m.decay = c(m.decay, 0.001, 30.0);
        m.low_bandpass = corner(m.low_bandpass);
        m.low_level = c(m.low_level, 0.0, 8.0);
        m.low_decay = c(m.low_decay, 0.001, 30.0);
        let k = &mut p.click;
        k.level = c(k.level, 0.0, 8.0);
        k.hz = c(k.hz, 20.0, 40000.0);
        k.decay = c(k.decay, 0.0001, 0.2);
        k.noise = c(k.noise, 0.0, 1.0);
        p.drive = c(p.drive, 0.0, 1.0);
        p.wires = c(p.wires, 0.0, 1.0);
        p.bias = c(p.bias, -0.5, 0.5);
        p.highpass = c(p.highpass, 0.0, 20000.0);
        p.level = c(p.level, 0.0, 8.0);
        p.pan = c(p.pan, -1.0, 1.0);
        let s = &mut p.response;
        s.curve = c(s.curve, 0.1, 6.0);
        s.tone = c(s.tone, 0.0, 6.0);
        s.decay = c(s.decay, 0.0, 0.95);
        s.sweep = c(s.sweep, 0.0, 1.0);
        s.noise_db = c(s.noise_db, -48.0, 24.0);
        let v = &mut p.variation;
        v.cents = c(v.cents, 0.0, 100.0);
        v.db = c(v.db, 0.0, 6.0);
        v.decay = c(v.decay, 0.0, 0.5);
        p
    }
}

/// A pad whose body is a user sample (the drum machine's sampler): a
/// one-shot read from a prepared recording at the engine's rate, in place of
/// the synthesized layers. It runs through the same voice as a synthesized
/// pad's drive, level, choke fade and pan, so choke groups, monophony and
/// the voice pool treat it like any other hit ([`crate::percussion_sample`]).
/// A stereo recording stays stereo: both channels through the same tone,
/// decay and drive, the pan knob a balance (centre unchanged); a mono one
/// is placed by the pan as a synthesized pad is.
///
/// - `rate`: playback rate (1 as recorded): the tune knob, 2^(semitones/12),
///   ±24 semitones. Read by a band-limited (windowed-sinc) interpolator
///   whose band narrows when pitched up, so nothing folds back; at unity
///   the stored samples come out exactly.
/// - `decay` (0..1): at or above 0.5 the sample plays to its end; below,
///   it holds for `len * 2^(-10 (0.5 - decay))` and then falls 60 dB in
///   half that again (at 0, a 32nd of its length).
/// - `tone` (0..1): 0.5 is as recorded (no filter); below, a lowpass from
///   20 kHz down to 312 Hz at 0; above, a highpass from 20 Hz up to
///   1.28 kHz at 1 (12 dB an octave).
/// - `curve`: the level at velocity v is `v^curve`, as the kit's pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleParams {
    pub token: crate::piano::SampleToken,
    pub rate: f32,
    pub decay: f32,
    pub tone: f32,
    pub curve: f32,
}
impl SampleParams {
    /// Two octaves down and up.
    pub const MIN_RATE: f32 = 0.25;
    pub const MAX_RATE: f32 = 4.0;
    /// The tune knob's reach on a sampled pad (semitones).
    pub const MAX_TUNE: f32 = 24.0;
    /// From the pad's controls: tune in semitones (clamped to ±24), decay
    /// and tone 0..1 (non-finite: as recorded).
    pub fn from_controls(
        token: crate::piano::SampleToken,
        tune: f32,
        decay: f32,
        tone: f32,
        curve: f32,
    ) -> Self {
        let fin = |x: f32, d: f32| if x.is_finite() { x } else { d };
        let tune = fin(tune, 0.0).clamp(-Self::MAX_TUNE, Self::MAX_TUNE);
        Self {
            token,
            rate: libm::exp2f(tune / 12.0).clamp(Self::MIN_RATE, Self::MAX_RATE),
            decay: fin(decay, 0.5).clamp(0.0, 1.0),
            tone: fin(tone, 0.5).clamp(0.0, 1.0),
            curve: fin(curve, Response::DEFAULT.curve).clamp(0.1, 6.0),
        }
    }
    pub fn valid(&self) -> bool {
        let r = |x: f32, lo: f32, hi: f32| x.is_finite() && x >= lo && x <= hi;
        r(self.rate, Self::MIN_RATE, Self::MAX_RATE)
            && r(self.decay, 0.0, 1.0)
            && r(self.tone, 0.0, 1.0)
            && r(self.curve, 0.1, 6.0)
    }
    /// The fraction of the sample played before the decay's fall (1: all).
    pub fn hold(&self) -> f32 {
        if self.decay >= 0.5 {
            1.0
        } else {
            libm::exp2f(-10.0 * (0.5 - self.decay))
        }
    }
}

// ---------------------------------------------------------------------------
// Building blocks.

/// SplitMix64 step: a uniform in [0, 1).
fn uniform(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}
/// A uniform in [-1, 1).
fn signed(state: &mut u64) -> f32 {
    uniform(state) * 2.0 - 1.0
}

/// The per-sample multiplier that falls 60 dB in `t60` seconds at `rate`.
pub(crate) fn decay_k(t60: f32, rate: f32) -> f32 {
    libm::expf(-6.907_755 / (t60.max(1e-5) * rate))
}

/// sin and cos of `theta` in [0, pi], to about 1e-7.
#[inline(always)]
fn sincos(theta: f32) -> (f32, f32) {
    let x = theta - std::f32::consts::FRAC_PI_2;
    let x2 = x * x;
    // sin x and cos x on [-pi/2, pi/2] (Taylor to x^11 and x^12).
    let s = x
        * (1.0
            + x2 * (-1.0 / 6.0
                + x2 * (1.0 / 120.0
                    + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0 + x2 * (-1.0 / 39_916_800.0))))));
    let c = 1.0
        + x2 * (-0.5
            + x2 * (1.0 / 24.0
                + x2 * (-1.0 / 720.0
                    + x2 * (1.0 / 40320.0
                        + x2 * (-1.0 / 3_628_800.0 + x2 * (1.0 / 479_001_600.0))))));
    // sin(theta) = cos(x), cos(theta) = -sin(x); renormalized so a
    // rotation keeps its magnitude.
    let (sin, cos) = (c, -s);
    let n = 1.5 - 0.5 * (sin * sin + cos * cos);
    (sin * n, cos * n)
}

/// 2^x for the pitch envelope (x in about -6..6), to about 2e-5.
#[inline(always)]
fn exp2(x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    // 2^f on [0, 1): a degree-5 polynomial.
    let p = 1.0
        + f * (std::f32::consts::LN_2
            + f * (0.240_226_5 + f * (0.055_504_11 + f * (0.009_618_13 + f * 0.001_333_36))));
    p * f32::from_bits(((i as i32 + 127).clamp(1, 254) as u32) << 23)
}

/// tanh by a smooth rational (exact slope 0 at +-3, where it reaches 1).
#[inline(always)]
fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

/// A sampled pad's tone filter is the same filter.
pub(crate) type ToneFilter = Svf;

/// A topology-preserving state-variable filter (fixed coefficients).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Svf {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    ic1: f32,
    ic2: f32,
}
impl Svf {
    const PASS: Self = Self {
        k: 1.0,
        a1: 1.0,
        a2: 0.0,
        a3: 0.0,
        ic1: 0.0,
        ic2: 0.0,
    };
    /// Corner `hz` at `rate` (kept under 0.45 of it), resonance `q`.
    pub(crate) fn new(hz: f32, q: f32, rate: f32) -> Self {
        let f = hz.clamp(1.0, rate * 0.45);
        let g = libm::tanf(std::f32::consts::PI * f / rate);
        let k = 1.0 / q.max(0.05);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self {
            k,
            a1,
            a2,
            a3: g * a2,
            ic1: 0.0,
            ic2: 0.0,
        }
    }
    /// (lowpass, bandpass, highpass)
    #[inline(always)]
    fn tick(&mut self, v0: f32) -> (f32, f32, f32) {
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1, v0 - self.k * v1 - v2)
    }
    #[inline(always)]
    pub(crate) fn lowpass(&mut self, x: f32) -> f32 {
        self.tick(x).0
    }
    /// Unity gain at the centre.
    #[inline(always)]
    fn bandpass(&mut self, x: f32) -> f32 {
        let k = self.k;
        self.tick(x).1 * k
    }
    #[inline(always)]
    pub(crate) fn highpass(&mut self, x: f32) -> f32 {
        self.tick(x).2
    }
}

/// A pinged modal resonator: a damped rotating phasor. Its imaginary part
/// is the output, so an impulse into the real part starts a sine at zero.
#[derive(Clone, Copy, Debug, Default)]
struct Mode {
    re: f32,
    im: f32,
    /// Per-sample decay.
    r: f32,
    level: f32,
    ratio: f32,
    /// The rotation (cos, sin) while the pitch holds.
    c: f32,
    s: f32,
}
impl Mode {
    #[inline(always)]
    fn step(&mut self, c: f32, s: f32, input: f32) -> f32 {
        let re = self.r * (c * self.re - s * self.im) + input;
        let im = self.r * (s * self.re + c * self.im);
        self.re = re;
        self.im = im;
        im
    }
    fn magnitude(&self) -> f32 {
        self.re.abs() + self.im.abs()
    }
}

/// A band-limited square: phase in [0, 1), increment per sample.
#[inline(always)]
fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}
#[inline(always)]
fn square(phase: f32, dt: f32) -> f32 {
    let mut v = if phase < 0.5 { 1.0 } else { -1.0 };
    v += blep(phase, dt);
    let half = if phase < 0.5 {
        phase + 0.5
    } else {
        phase - 0.5
    };
    v - blep(half, dt)
}

/// Half-band decimator taps (odd offsets 1, 3, ... 2 * HALF - 1 from the
/// centre; the centre tap is 0.5 and the even ones are 0).
const HALF: usize = 16;
/// History length (a power of two above 4 * HALF).
const HISTORY: usize = 128;
fn half_band_taps() -> (f32, [f32; HALF]) {
    // A Kaiser-windowed sinc, beta 8 (80 dB down from 28 kHz at 96 kHz), 4 * HALF - 1
    // taps.
    fn i0(x: f64) -> f64 {
        let mut sum = 1.0;
        let mut term = 1.0;
        let q = x * x / 4.0;
        for k in 1..40 {
            term *= q / (k * k) as f64;
            sum += term;
        }
        sum
    }
    let beta = 8.0;
    let m = (4 * HALF - 1) as f64; // taps
    let centre = (m - 1.0) / 2.0;
    let mut taps = [0.0f32; HALF];
    let mut total = 0.5f64;
    let mut raw = [0.0f64; HALF];
    for (k, tap) in raw.iter_mut().enumerate() {
        let n = (2 * k + 1) as f64;
        let sinc = (std::f64::consts::PI * n / 2.0).sin() / (std::f64::consts::PI * n);
        let w = i0(beta * (1.0 - (n / centre).powi(2)).max(0.0).sqrt()) / i0(beta);
        *tap = sinc * w;
        total += 2.0 * *tap;
    }
    // Unity gain at DC.
    for (t, r) in taps.iter_mut().zip(raw) {
        *t = (r / total) as f32;
    }
    ((0.5 / total) as f32, taps)
}

// ---------------------------------------------------------------------------
// The voice.

/// One percussion voice. Build it off the audio thread ([`Self::new`]); then
/// [`Self::start`], [`Self::next_frame`], [`Self::choke`], [`Self::stop`] and
/// [`Self::is_active`] never allocate.
#[derive(Clone, Debug)]
pub struct PercussionVoice {
    rate: f32,
    rate2: f32,
    taps: [f32; HALF],
    /// The centre tap.
    centre: f32,
    history: [f32; HISTORY],
    write: usize,
    active: bool,
    /// Internal samples since the strike.
    elapsed: u32,
    limit: u32,
    // Body.
    body: [Mode; 3],
    body_on: bool,
    /// 2 pi hz / rate2 with this hit's detune.
    body_theta: f32,
    sweep: f32,
    sweep_k: f32,
    swept: bool,
    strike_len: u32,
    strike_rot: (f32, f32),
    strike_phase: (f32, f32),
    strike_gain: f32,
    // Noise.
    rng: u32,
    noise_on: bool,
    noise_level: f32,
    wires: f32,
    noise_env: f32,
    noise_attack: f32,
    noise_rising: bool,
    noise_k: f32,
    noise_burst_k: f32,
    bursts: [u32; MAX_BURSTS],
    burst_count: u8,
    burst_next: u8,
    noise_hp: Option<Svf>,
    noise_bp: Option<Svf>,
    noise_lp: Option<Svf>,
    // Metal.
    metal_on: bool,
    metal_count: usize,
    metal_phase: [f32; 6],
    metal_inc: [f32; 6],
    /// The high band's highpass: two stages, 24 dB an octave.
    metal_hp: [Svf; 2],
    /// The low band's own highpass, an octave under its band-pass.
    metal_low_hp: Svf,
    /// The high band's band-pass (none at a 0 corner).
    metal_bp: Option<Svf>,
    metal_low: Svf,
    metal_level: f32,
    metal_env: f32,
    metal_k: f32,
    metal_low_level: f32,
    metal_low_env: f32,
    metal_low_k: f32,
    // Click.
    click: Mode,
    click_on: bool,
    /// The click's rotation (sin, cos).
    click_rot: (f32, f32),
    click_noise: f32,
    click_noise_env: f32,
    // Sample (a sampled pad's body, [`crate::percussion_sample`]).
    sampled: bool,
    recording: crate::percussion_sample::SampleBody,
    /// The right channel's decimator history, carry and last output (a
    /// stereo recording; the left uses the voice's own).
    history_r: [f32; HISTORY],
    carry_r: f32,
    last_r: f32,
    /// Path samples left once the body has ended (the decimator's tail).
    tail: u32,
    /// A stereo recording's balance gains (centre: both 1).
    balance: [f32; 2],
    // Drive.
    drive: f32,
    bias: f32,
    bias_offset: f32,
    drive_norm: f32,
    // Output.
    highpass: Option<Svf>,
    dc_x: f32,
    dc_y: f32,
    dc_r: f32,
    gain: f32,
    pan: [f32; 2],
    fade: f32,
    fade_step: f32,
    fading: bool,
    carry: f32,
    carry_k: f32,
    last: f32,
}

impl PercussionVoice {
    /// A silent voice at output rate `rate` (ordinary thread).
    pub fn new(rate: f64) -> Result<Self, crate::Error> {
        if !rate.is_finite() || !(8000.0..=384_000.0).contains(&rate) {
            return Err(crate::Error::InvalidSampleRate);
        }
        let rate = rate as f32;
        let rate2 = rate * OVERSAMPLE as f32;
        let (centre, taps) = half_band_taps();
        Ok(Self {
            rate,
            rate2,
            taps,
            centre,
            history: [0.0; HISTORY],
            write: 0,
            active: false,
            elapsed: 0,
            limit: 0,
            body: [Mode::default(); 3],
            body_on: false,
            body_theta: 0.0,
            sweep: 0.0,
            sweep_k: 0.0,
            swept: false,
            strike_len: 0,
            strike_rot: (1.0, 0.0),
            strike_phase: (1.0, 0.0),
            strike_gain: 0.0,
            rng: 1,
            noise_on: false,
            noise_level: 0.0,
            wires: 0.0,
            noise_env: 0.0,
            noise_attack: 0.0,
            noise_rising: false,
            noise_k: 0.0,
            noise_burst_k: 0.0,
            bursts: [0; MAX_BURSTS],
            burst_count: 0,
            burst_next: 0,
            noise_hp: None,
            noise_bp: None,
            noise_lp: None,
            metal_on: false,
            metal_count: 0,
            metal_phase: [0.0; 6],
            metal_inc: [0.0; 6],
            metal_hp: [Svf::PASS; 2],
            metal_low_hp: Svf::PASS,
            metal_bp: None,
            metal_low: Svf::PASS,
            metal_level: 0.0,
            metal_env: 0.0,
            metal_k: 0.0,
            metal_low_level: 0.0,
            metal_low_env: 0.0,
            metal_low_k: 0.0,
            click: Mode::default(),
            click_on: false,
            click_rot: (1.0, 0.0),
            click_noise: 0.0,
            click_noise_env: 0.0,
            sampled: false,
            recording: crate::percussion_sample::SampleBody::new(),
            history_r: [0.0; HISTORY],
            carry_r: 0.0,
            last_r: 0.0,
            tail: 0,
            balance: [1.0; 2],
            drive: 0.0,
            bias: 0.0,
            bias_offset: 0.0,
            drive_norm: 1.0,
            highpass: None,
            dc_x: 0.0,
            dc_y: 0.0,
            dc_r: 1.0 - 2.0 * std::f32::consts::PI * 5.0 / rate,
            gain: 0.0,
            pan: [std::f32::consts::FRAC_1_SQRT_2; 2],
            fade: 1.0,
            fade_step: 1.0 / (CHOKE_SECONDS * rate),
            fading: false,
            carry: 0.0,
            carry_k: libm::expf(-1.0 / (RETRIGGER_SECONDS * rate)),
            last: 0.0,
        })
    }

    /// The output rate.
    pub fn sample_rate(&self) -> f64 {
        f64::from(self.rate)
    }

    /// Strike the pad: `params` at velocity `velocity` (0..1), varied by
    /// `seed`. A sounding voice carries its last sample into the new hit
    /// and lets it decay ([`RETRIGGER_SECONDS`]). Invalid params leave the
    /// voice silent and return false. No allocation.
    pub fn start(&mut self, params: &PadParams, velocity: f32, seed: u32) -> bool {
        let carry = if self.active { self.last } else { 0.0 };
        if !params.valid() || !velocity.is_finite() {
            self.stop();
            return false;
        }
        let v = velocity.clamp(0.0, 1.0);
        let soft = 1.0 - v;
        let rate2 = self.rate2;
        let nyquist2 = rate2 * 0.45;
        let mut state = u64::from(seed) ^ 0x5851_F42D_4C95_7F2D;
        // This hit's variation.
        let var = params.variation;
        let cents = signed(&mut state) * var.cents;
        let db = signed(&mut state) * var.db;
        let decay_var = 1.0 + signed(&mut state) * var.decay;
        let detune = libm::exp2f(cents / 1200.0);
        let resp = params.response;
        let tone = libm::exp2f(-resp.tone * soft);
        let decay_scale = (1.0 - resp.decay * soft) * decay_var;
        let sweep_scale = 1.0 - resp.sweep * soft;
        let noise_gain = libm::powf(10.0, resp.noise_db * soft / 20.0);
        let amp = libm::powf(v.max(1e-4), resp.curve) * libm::powf(10.0, db / 20.0);
        let corner = |hz: f32| (hz * tone).min(nyquist2);

        self.elapsed = 0;
        self.active = true;
        self.limit = (MAX_SECONDS * rate2) as u32;

        // Body.
        let b = params.body;
        self.body_on = b.level > 0.0 || b.partials.iter().any(|p| p.level > 0.0);
        self.body_theta = 2.0 * std::f32::consts::PI * b.hz * detune / rate2;
        self.sweep = b.sweep * sweep_scale;
        self.sweep_k = libm::expf(-1.0 / (b.sweep_time * rate2));
        self.swept = false;
        let levels = [b.level, b.partials[0].level, b.partials[1].level];
        let decays = [b.decay, b.partials[0].decay, b.partials[1].decay];
        let ratios = [1.0, b.partials[0].ratio, b.partials[1].ratio];
        for i in 0..3 {
            self.body[i] = Mode {
                re: 0.0,
                im: 0.0,
                r: decay_k(decays[i] * decay_scale, rate2),
                level: levels[i] * amp,
                ratio: ratios[i],
                c: 1.0,
                s: 0.0,
            };
        }
        // The strike: a raised cosine of strike_len samples whose sum is 1.
        self.strike_len = ((b.strike * rate2).round() as u32).max(1);
        let step = 2.0 * std::f32::consts::PI / self.strike_len as f32;
        self.strike_rot = (libm::cosf(step), libm::sinf(step));
        // Phase of sample 0's centre: step / 2; cos(-pi + step / 2).
        let p0 = -std::f32::consts::PI + step * 0.5;
        self.strike_phase = (libm::cosf(p0), libm::sinf(p0));
        // The window's samples sum to its length, but a one-sample window
        // is its peak, 2: an impulse of 1.
        self.strike_gain = if self.strike_len == 1 {
            0.5
        } else {
            1.0 / self.strike_len as f32
        };

        // Noise.
        let n = params.noise;
        self.rng = (seed ^ 0x9E37_79B9).max(1);
        self.noise_on = n.level > 0.0;
        self.noise_level = n.level * amp * noise_gain;
        self.wires = if self.body_on { params.wires } else { 0.0 };
        self.noise_env = 0.0;
        self.noise_attack = 1.0 / (n.attack * rate2).max(1.0);
        self.noise_rising = true;
        self.noise_k = decay_k(n.decay * decay_scale, rate2);
        self.noise_burst_k = decay_k(n.burst_decay, rate2);
        self.burst_count = n.bursts;
        self.burst_next = 1;
        let mut at = 0.0f32;
        for (i, slot) in self.bursts.iter_mut().enumerate() {
            if i > 0 {
                // Each gap varies by up to 15 % (a hand clap is not a clock).
                at += n.spacing * (1.0 + 0.15 * signed(&mut state));
            }
            *slot = (at * rate2) as u32;
        }
        self.noise_hp = (n.highpass > 0.0).then(|| Svf::new(corner(n.highpass), 0.707, rate2));
        self.noise_bp = (n.bandpass > 0.0).then(|| Svf::new(corner(n.bandpass), n.q, rate2));
        self.noise_lp = (n.lowpass > 0.0 && corner(n.lowpass) < nyquist2)
            .then(|| Svf::new(corner(n.lowpass), 0.707, rate2));

        // Metal.
        let m = params.metal;
        self.metal_on = m.level > 0.0 || m.low_level > 0.0;
        self.metal_count = usize::from(m.count);
        for i in 0..6 {
            let hz = (m.hz * m.ratios[i] * detune).min(nyquist2);
            self.metal_inc[i] = hz / rate2;
            // Free-running oscillators: each hit meets them at new phases.
            self.metal_phase[i] = uniform(&mut state);
        }
        // A fourth-order Butterworth highpass (Q 0.54 and 1.31).
        self.metal_hp = if m.highpass > 0.0 {
            [
                Svf::new(corner(m.highpass), 0.541_2, rate2),
                Svf::new(corner(m.highpass), 1.306_6, rate2),
            ]
        } else {
            [Svf::PASS; 2]
        };
        self.metal_bp = (m.bandpass > 0.0).then(|| Svf::new(corner(m.bandpass), m.q, rate2));
        self.metal_low = Svf::new(corner(m.low_bandpass.max(20.0)), m.q, rate2);
        self.metal_low_hp = Svf::new(corner(m.low_bandpass.max(20.0)) * 0.5, 0.707, rate2);
        self.metal_level = m.level * amp / m.count as f32;
        self.metal_low_level = m.low_level * amp / m.count as f32;
        self.metal_env = 1.0;
        self.metal_low_env = 1.0;
        self.metal_k = decay_k(m.decay * decay_scale, rate2);
        self.metal_low_k = decay_k(m.low_decay * decay_scale, rate2);

        // Click: louder on hard hits beyond the level curve.
        let c = params.click;
        self.click_on = c.level > 0.0;
        let click_hz = corner(c.hz);
        let theta = 2.0 * std::f32::consts::PI * click_hz / rate2;
        self.click_rot = sincos(theta.min(std::f32::consts::PI));
        let click_level = c.level * amp * libm::sqrtf(v);
        self.click = Mode {
            re: 0.0,
            im: 0.0,
            r: decay_k(c.decay, rate2),
            level: click_level * (1.0 - c.noise),
            ratio: 1.0,
            c: 0.0,
            s: 0.0,
        };
        self.click_noise = click_level * c.noise;
        self.click_noise_env = 1.0;
        self.sampled = false;

        // Drive: tanh(pre (x + bias)) less its offset, normalized so a
        // full-scale input stays near full scale.
        self.drive = 1.0 + 9.0 * params.drive * params.drive;
        self.bias = params.bias * (params.drive > 0.0) as u8 as f32;
        self.bias_offset = soft_clip(self.drive * self.bias);
        self.drive_norm = if params.drive > 0.0 {
            1.0 / (soft_clip(self.drive * (1.0 + self.bias)) - self.bias_offset).max(0.1)
        } else {
            1.0
        };

        // Output.
        self.highpass =
            (params.highpass > 0.0).then(|| Svf::new(params.highpass, 0.707, self.rate));
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.history = [0.0; HISTORY];
        self.write = 0;
        self.gain = params.level;
        let angle = (params.pan + 1.0) * std::f32::consts::FRAC_PI_4;
        self.pan = [libm::cosf(angle), libm::sinf(angle)];
        self.fade = 1.0;
        self.fading = false;
        self.carry = carry;
        self.last = 0.0;
        true
    }

    /// Strike a sampled pad: `sample` (a recording of `frames` frames at
    /// the output rate, stereo or not) in place of the layers, with `pad`'s
    /// drive, level and pan (its controls'). The recording itself is read
    /// at every [`Self::next_frame_with`]. Invalid params leave the voice
    /// silent and return false. No allocation.
    pub fn start_sample(
        &mut self,
        pad: &PadParams,
        sample: &SampleParams,
        frames: usize,
        stereo: bool,
        velocity: f32,
        seed: u32,
    ) -> bool {
        if !sample.valid() || frames < 2 {
            self.stop();
            return false;
        }
        // A sampled hit retriggering one carries both its channels.
        let previous = (self.active && self.sampled).then_some((self.last, self.last_r));
        let body = PadParams {
            drive: pad.drive,
            level: pad.level,
            pan: pad.pan,
            response: Response {
                curve: sample.curve,
                ..Response::DEFAULT
            },
            variation: Variation::NONE,
            ..PadParams::SILENT
        };
        if !self.start(&body, velocity, seed) {
            return false;
        }
        // Clean: at the output rate. Driven: oversampled, decimated after
        // the soft clip.
        let driven = pad.drive > 0.0;
        let (path, path_rate) = if driven {
            (OVERSAMPLE, self.rate2)
        } else {
            (1, self.rate)
        };
        let v = velocity.clamp(0.0, 1.0);
        let amp = libm::powf(v.max(1e-4), sample.curve);
        self.recording.start(
            frames,
            stereo,
            sample.rate,
            path,
            path_rate,
            sample.hold(),
            sample.tone,
            amp,
        );
        self.sampled = true;
        self.history_r = [0.0; HISTORY];
        self.tail = if driven { (4 * HALF) as u32 } else { 0 };
        let (carry_l, carry_r) = previous.unwrap_or((self.carry, self.carry));
        self.carry = carry_l;
        self.carry_r = carry_r;
        self.last_r = 0.0;
        // A stereo recording: the pan is a balance (equal power at the
        // side that falls, the centre unchanged).
        let p = pad.pan.clamp(-1.0, 1.0);
        let fall = |x: f32| libm::cosf(x * std::f32::consts::FRAC_PI_2);
        self.balance = [
            if p > 0.0 { fall(p) } else { 1.0 },
            if p < 0.0 { fall(-p) } else { 1.0 },
        ];
        true
    }

    /// Fade out over [`CHOKE_SECONDS`] (a choke group or a retrigger of the
    /// same pad on another voice).
    pub fn choke(&mut self) {
        if self.active {
            self.fading = true;
        }
    }

    /// Silence at once.
    pub fn stop(&mut self) {
        self.active = false;
        self.carry = 0.0;
        self.last = 0.0;
        self.carry_r = 0.0;
        self.last_r = 0.0;
    }

    /// Still sounding.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Relative work per frame for native voice scheduling. Read the active
    /// synthesis layers or recording resampler, including oversampling.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn render_cost(&self) -> u16 {
        if !self.active {
            return 1;
        }
        if self.sampled {
            let cost = self.recording.render_cost();
            return if self.drive > 1.0 {
                cost * OVERSAMPLE as u16 + 2 * HALF as u16
            } else {
                cost
            };
        }
        let mut layers = 1 + u16::from(self.click_on);
        if self.body_on {
            let modes = self.body.iter().filter(|mode| mode.level > 0.0).count() as u16;
            layers += modes * if self.swept { 1 } else { 3 };
        }
        if self.noise_on {
            layers += 1 + u16::from(self.noise_hp.is_some())
                + u16::from(self.noise_bp.is_some()) + u16::from(self.noise_lp.is_some());
        }
        if self.metal_on {
            layers += self.metal_count as u16 + 4 + u16::from(self.metal_bp.is_some());
        }
        HALF as u16 + OVERSAMPLE as u16 * layers
    }

    /// Being choked (fading out).
    pub fn is_choking(&self) -> bool {
        self.active && self.fading
    }

    /// One internal-rate sample of the layers, before the drive.
    #[inline(always)]
    fn layers(&mut self) -> f32 {
        let mut sum = 0.0;
        let t = self.elapsed;
        if self.body_on {
            // The strike pulse (one sample when its width is 0).
            let input = if t < self.strike_len {
                let (c, s) = self.strike_phase;
                let pulse = (1.0 + c) * self.strike_gain;
                let (rc, rs) = self.strike_rot;
                self.strike_phase = (c * rc - s * rs, c * rs + s * rc);
                pulse
            } else {
                0.0
            };
            if !self.swept {
                // The pitch sweep, until it is under a thousandth of a
                // semitone; then the rotations hold.
                let theta = self.body_theta * exp2(self.sweep * (1.0 / 12.0));
                self.sweep *= self.sweep_k;
                for mode in self.body.iter_mut().filter(|m| m.level > 0.0) {
                    let (s, c) = sincos((theta * mode.ratio).min(std::f32::consts::PI * 0.9));
                    mode.c = c;
                    mode.s = s;
                }
                self.swept = self.sweep.abs() < 1e-3;
            }
            for mode in self.body.iter_mut().filter(|m| m.level > 0.0) {
                let (c, s) = (mode.c, mode.s);
                sum += mode.level * mode.step(c, s, input);
            }
        }
        if self.noise_on || self.click_on {
            // xorshift32
            let mut x = self.rng;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.rng = x;
            let white = (x as i32) as f32 * (1.0 / 2_147_483_648.0);
            if self.noise_on {
                if self.burst_next < self.burst_count && t >= self.bursts[self.burst_next as usize]
                {
                    self.burst_next += 1;
                    self.noise_rising = true;
                }
                if self.noise_rising {
                    self.noise_env += self.noise_attack;
                    if self.noise_env >= 1.0 {
                        self.noise_env = 1.0;
                        self.noise_rising = false;
                    }
                } else if self.burst_next < self.burst_count {
                    self.noise_env *= self.noise_burst_k;
                } else {
                    self.noise_env *= self.noise_k;
                }
                // Rectify the head motion before filtering the wire excitation.
                // The partials beat against one another, so a hard stroke
                // rattles in clusters and a ghost stroke mostly brushes.
                let mut x = white;
                if self.wires > 0.0 {
                    let contact = (sum.abs() * 2.6).min(1.0);
                    x *= 1.0 + self.wires * (1.55 * contact - 0.54);
                }
                if let Some(f) = &mut self.noise_hp {
                    x = f.highpass(x);
                }
                if let Some(f) = &mut self.noise_bp {
                    x = f.bandpass(x);
                }
                if let Some(f) = &mut self.noise_lp {
                    x = f.lowpass(x);
                }
                sum += x * self.noise_env * self.noise_level;
            }
            if self.click_on {
                let input = if t == 0 { 1.0 } else { 0.0 };
                let (s, c) = self.click_rot;
                sum += self.click.level * self.click.step(c, s, input);
                sum += white * self.click_noise * self.click_noise_env;
                self.click_noise_env *= self.click.r;
            }
        }
        if self.metal_on {
            let mut x = 0.0;
            for i in 0..self.metal_count {
                let dt = self.metal_inc[i];
                x += square(self.metal_phase[i], dt);
                let p = self.metal_phase[i] + dt;
                self.metal_phase[i] = if p >= 1.0 { p - 1.0 } else { p };
            }
            let steep = self.metal_hp[0].highpass(x);
            let steep = self.metal_hp[1].highpass(steep);
            let high = match &mut self.metal_bp {
                Some(f) => f.bandpass(steep),
                None => steep,
            };
            let low = self.metal_low.bandpass(self.metal_low_hp.highpass(x));
            sum += high * self.metal_level * self.metal_env
                + low * self.metal_low_level * self.metal_low_env;
            self.metal_env *= self.metal_k;
            self.metal_low_env *= self.metal_low_k;
        }
        self.elapsed = t + 1;
        sum
    }

    /// The largest amplitude anything still sounding could reach.
    fn remaining(&self) -> f32 {
        let mut bound = 0.0;
        if self.body_on {
            bound += self
                .body
                .iter()
                .map(|m| m.level * m.magnitude())
                .sum::<f32>();
            if self.elapsed < self.strike_len {
                bound += 1.0;
            }
        }
        if self.noise_on {
            bound += self.noise_level
                * (1.0 + 1.01 * self.wires)
                * (self.noise_env
                    + if self.burst_next < self.burst_count || self.noise_rising {
                        1.0
                    } else {
                        0.0
                    });
        }
        if self.metal_on {
            // The squares sum to at most `count`; the band-passes ring a
            // little above it.
            bound += (self.metal_level * self.metal_env
                + self.metal_low_level * self.metal_low_env)
                * self.metal_count as f32
                * 4.0;
        }
        if self.click_on {
            bound +=
                self.click.level * self.click.magnitude() + self.click_noise * self.click_noise_env;
        }
        bound * self.drive * self.drive_norm * self.gain + self.dc_y.abs()
    }

    /// Half-band decimation of `history` (newest at `write - 1`).
    #[inline(always)]
    fn decimate(&self, history: &[f32; HISTORY]) -> f32 {
        let newest = self.write.wrapping_sub(1);
        let centre = newest.wrapping_sub(2 * HALF - 1) & (HISTORY - 1);
        let mut y = history[centre] * self.centre;
        for (k, tap) in self.taps.iter().enumerate() {
            let d = 2 * k + 1;
            let a = history[centre.wrapping_sub(d) & (HISTORY - 1)];
            let b = history[(centre + d) & (HISTORY - 1)];
            y += tap * (a + b);
        }
        y
    }

    /// A sampled pad's next frame: the body (clean, or driven at the
    /// oversampled rate and decimated), the level, the choke fade, the
    /// retrigger carry, then the pan (mono) or balance (stereo). No DC
    /// blocker: a recording keeps its lows, and the soft clip (no bias)
    /// adds no offset.
    #[inline]
    fn next_sample_frame(&mut self, pcm: Option<&crate::sample::Pcm>) -> [f32; 2] {
        let mut out = if self.drive > 1.0 {
            let (drive, norm) = (self.drive, self.drive_norm);
            let clip = |x: f32| soft_clip(drive * x) * norm;
            for _ in 0..OVERSAMPLE {
                let [l, r] = self.recording.tick(pcm);
                self.history[self.write] = clip(l);
                self.history_r[self.write] = clip(r);
                self.write = (self.write + 1) & (HISTORY - 1);
            }
            if !self.recording.on {
                self.tail = self.tail.saturating_sub(OVERSAMPLE as u32);
            }
            [self.decimate(&self.history), self.decimate(&self.history_r)]
        } else {
            self.recording.tick(pcm)
        };
        let stereo = self.recording.stereo;
        for x in &mut out {
            *x *= self.gain;
        }
        if self.fading {
            self.fade -= self.fade_step;
            if self.fade <= 0.0 {
                self.stop();
                return [0.0; 2];
            }
            let (s, _) = sincos(std::f32::consts::FRAC_PI_2 * self.fade);
            for x in &mut out {
                *x *= s * s;
            }
        }
        if self.carry != 0.0 || self.carry_r != 0.0 {
            out[0] += self.carry;
            out[1] += self.carry_r;
            self.carry *= self.carry_k;
            self.carry_r *= self.carry_k;
            if self.carry.abs() < SILENCE && self.carry_r.abs() < SILENCE {
                self.carry = 0.0;
                self.carry_r = 0.0;
            }
        }
        self.last = out[0];
        self.last_r = out[1];
        if !self.recording.on && self.tail == 0 && self.carry == 0.0 && self.carry_r == 0.0 {
            self.stop();
        }
        if stereo {
            [out[0] * self.balance[0], out[1] * self.balance[1]]
        } else {
            [out[0] * self.pan[0], out[0] * self.pan[1]]
        }
    }

    /// The next output frame (left, right). Silent once the voice has
    /// ended. No allocation.
    #[inline]
    pub fn next_frame(&mut self) -> [f32; 2] {
        self.next_frame_with(None)
    }

    /// [`Self::next_frame`] for a sampled pad: `pcm` is the recording it
    /// was struck with ([`Self::start_sample`]; the caller keeps it alive
    /// and unchanged while the voice sounds). Without it a sampled body
    /// ends. No allocation.
    #[inline]
    pub fn next_frame_with(&mut self, pcm: Option<&crate::sample::Pcm>) -> [f32; 2] {
        if !self.active {
            return [0.0; 2];
        }
        if self.sampled {
            return self.next_sample_frame(pcm);
        }
        for _ in 0..OVERSAMPLE {
            let mut x = self.layers();
            if self.drive > 1.0 {
                x = (soft_clip(self.drive * (x + self.bias)) - self.bias_offset) * self.drive_norm;
            }
            self.history[self.write] = x;
            self.write = (self.write + 1) & (HISTORY - 1);
        }
        // Half-band decimation: the newest sample is at write - 1, the
        // centre 2 * HALF - 1 samples before it.
        let newest = self.write.wrapping_sub(1);
        let centre = newest.wrapping_sub(2 * HALF - 1) & (HISTORY - 1);
        let mut y = self.history[centre] * self.centre;
        for (k, tap) in self.taps.iter().enumerate() {
            let d = 2 * k + 1;
            let a = self.history[centre.wrapping_sub(d) & (HISTORY - 1)];
            let b = self.history[(centre + d) & (HISTORY - 1)];
            y += tap * (a + b);
        }
        if let Some(f) = &mut self.highpass {
            y = f.highpass(y);
        }
        // DC blocker.
        let dc = y - self.dc_x + self.dc_r * self.dc_y;
        self.dc_x = y;
        self.dc_y = dc;
        let mut out = dc * self.gain;
        if self.fading {
            self.fade -= self.fade_step;
            if self.fade <= 0.0 {
                self.stop();
                return [0.0; 2];
            }
            // Raised cosine from 1 to 0: sin^2(pi/2 fade).
            let (s, _) = sincos(std::f32::consts::FRAC_PI_2 * self.fade);
            out *= s * s;
        }
        out += self.carry;
        self.carry *= self.carry_k;
        self.last = out;
        if self.elapsed & 63 == 0
            && self.elapsed > 2 * (4 * HALF) as u32
            && (self.elapsed >= self.limit
                || (self.remaining() < SILENCE && self.carry.abs() < SILENCE))
        {
            self.stop();
        }
        [out * self.pan[0], out * self.pan[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kick() -> PadParams {
        PadParams {
            body: Body {
                level: 1.0,
                hz: 50.0,
                decay: 0.6,
                sweep: 24.0,
                sweep_time: 0.03,
                ..Body::OFF
            },
            click: Click {
                level: 0.3,
                ..Click::OFF
            },
            ..PadParams::SILENT
        }
    }

    fn render(voice: &mut PercussionVoice, frames: usize) -> Vec<[f32; 2]> {
        (0..frames).map(|_| voice.next_frame()).collect()
    }

    #[test]
    fn sincos_and_exp2_are_accurate() {
        for i in 0..=1000 {
            let t = std::f32::consts::PI * i as f32 / 1000.0;
            let (s, c) = sincos(t);
            assert!((s - t.sin()).abs() < 2e-6, "{t}");
            assert!((c - t.cos()).abs() < 2e-6, "{t}");
        }
        for i in -600..=600 {
            let x = i as f32 / 100.0;
            let rel = (exp2(x) - x.exp2()).abs() / x.exp2();
            assert!(rel < 1e-4, "{x}: {rel}");
        }
    }

    #[test]
    fn half_band_passes_dc_and_rejects_its_stop_band() {
        let (centre, taps) = half_band_taps();
        let response = |f: f64| {
            // f as a fraction of the internal rate.
            let mut h = f64::from(centre);
            for (k, t) in taps.iter().enumerate() {
                let n = (2 * k + 1) as f64;
                h += 2.0 * f64::from(*t) * (2.0 * std::f64::consts::PI * f * n).cos();
            }
            h
        };
        assert!((response(0.0) - 1.0).abs() < 1e-6);
        // Passband to 20 kHz of 96 kHz within 0.1 dB.
        for i in 0..=100 {
            let f = 0.2083 * i as f64 / 100.0;
            let db = 20.0 * response(f).abs().log10();
            assert!(db.abs() < 0.1, "{f}: {db}");
        }
        // Stop band from 28 kHz of 96 kHz: at least 78 dB down.
        for i in 0..=100 {
            let f = 0.2917 + (0.5 - 0.2917) * i as f64 / 100.0;
            let db = 20.0 * response(f).abs().max(1e-12).log10();
            assert!(db < -78.0, "{f}: {db}");
        }
    }

    #[test]
    fn a_kick_starts_at_zero_sweeps_down_and_ends() {
        let mut v = PercussionVoice::new(48000.0).unwrap();
        assert!(v.start(&kick(), 1.0, 7));
        let out = render(&mut v, 48000 * 2);
        assert!(out[0][0].abs() < 1e-3);
        let peak = out.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(peak > 0.3 && peak < 1.6, "{peak}");
        assert!(!v.is_active(), "a 0.6 s kick ends within 2 s");
    }

    #[test]
    fn a_body_of_level_one_peaks_at_one_whatever_its_strike() {
        for strike in [0.0, 0.00002, 0.0005, 0.002] {
            let mut pad = kick();
            pad.click.level = 0.0;
            pad.body.strike = strike;
            pad.body.sweep = 0.0;
            pad.body.decay = 5.0;
            pad.variation = Variation::NONE;
            let mut v = PercussionVoice::new(48000.0).unwrap();
            v.start(&pad, 1.0, 1);
            let peak = render(&mut v, 4800)
                .iter()
                .map(|f| f[0].abs() / std::f32::consts::FRAC_1_SQRT_2)
                .fold(0.0, f32::max);
            // The DC blocker lifts the first swing a few per cent.
            assert!((0.9..1.05).contains(&peak), "strike {strike}: {peak}");
        }
    }

    #[test]
    fn the_body_sweeps_down_onto_its_frequency() {
        let mut pad = kick();
        pad.click.level = 0.0;
        pad.body.hz = 100.0;
        pad.body.decay = 3.0;
        pad.body.sweep = 24.0;
        pad.body.sweep_time = 0.03;
        pad.variation = Variation::NONE;
        let mut v = PercussionVoice::new(48000.0).unwrap();
        v.start(&pad, 1.0, 1);
        let out: Vec<f32> = render(&mut v, 48000).iter().map(|f| f[0]).collect();
        let rate_at = |from: usize, to: usize| {
            out[from..to]
                .windows(2)
                .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
                .count() as f32
                * 48000.0
                / (to - from) as f32
        };
        // Two octaves up at the strike, settled after a quarter second.
        let early = rate_at(48, 48 + 480);
        assert!(early > 250.0, "{early}");
        let late = rate_at(24000, 48000);
        assert!((late - 100.0).abs() < 2.5, "{late}");
    }

    #[test]
    fn a_metal_bank_without_filters_plays_its_squares() {
        let pad = PadParams {
            metal: Metal {
                level: 1.0,
                hz: 500.0,
                ratios: [1.0; 6],
                count: 1,
                highpass: 0.0,
                bandpass: 0.0,
                decay: 2.0,
                ..Metal::OFF
            },
            variation: Variation::NONE,
            ..PadParams::SILENT
        };
        let mut v = PercussionVoice::new(48000.0).unwrap();
        v.start(&pad, 1.0, 1);
        let out = render(&mut v, 48 + 4800);
        let ups = out[48..]
            .windows(2)
            .filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0)
            .count();
        // 500 Hz for 0.1 s, near full scale.
        assert!((49..=51).contains(&ups), "{ups}");
        let peak = out.iter().fold(0.0f32, |m, f| m.max(f[0].abs()));
        assert!(peak > 0.6, "{peak}");
    }

    #[test]
    fn the_click_rings_at_its_frequency() {
        for hz in [1500.0f32, 3000.0, 6000.0] {
            let pad = PadParams {
                click: Click {
                    level: 1.0,
                    hz,
                    decay: 0.05,
                    noise: 0.0,
                },
                variation: Variation::NONE,
                ..PadParams::SILENT
            };
            let mut v = PercussionVoice::new(48000.0).unwrap();
            v.start(&pad, 1.0, 1);
            let out = render(&mut v, 48 + 960);
            // Zero crossings over 20 ms, past the decimator's latency (and
            // its pre-ringing), give its frequency.
            let ups = out[48..]
                .windows(2)
                .filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0)
                .count() as f32;
            let measured = ups / 0.02;
            assert!((measured - hz).abs() < 0.05 * hz, "{hz}: {measured}");
        }
    }

    #[test]
    fn the_same_seed_renders_the_same_hit_and_another_varies() {
        let mut a = PercussionVoice::new(48000.0).unwrap();
        let mut b = PercussionVoice::new(48000.0).unwrap();
        a.start(&kick(), 0.8, 11);
        b.start(&kick(), 0.8, 11);
        assert_eq!(render(&mut a, 4800), render(&mut b, 4800));
        a.start(&kick(), 0.8, 11);
        b.start(&kick(), 0.8, 12);
        assert_ne!(render(&mut a, 4800), render(&mut b, 4800));
    }

    #[test]
    fn a_choke_fades_within_five_milliseconds_without_a_step() {
        let mut v = PercussionVoice::new(48000.0).unwrap();
        let mut hat = PadParams {
            metal: Metal {
                level: 1.0,
                decay: 2.0,
                ..Metal::OFF
            },
            ..PadParams::SILENT
        };
        hat.variation = Variation::NONE;
        v.start(&hat, 1.0, 3);
        let before = render(&mut v, 2400);
        let largest = before
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max);
        v.choke();
        let mut prev = before.last().unwrap()[0];
        let mut frames = 0;
        while v.is_active() {
            let f = v.next_frame()[0];
            assert!((f - prev).abs() <= largest * 1.05 + 1e-6);
            prev = f;
            frames += 1;
        }
        assert!(frames <= (0.005 * 48000.0) as usize, "{frames}");
        assert!(frames >= (0.003 * 48000.0) as usize, "{frames}");
    }

    #[test]
    fn a_choked_kick_fades_from_where_it_was() {
        let mut v = PercussionVoice::new(48000.0).unwrap();
        let mut pad = kick();
        pad.variation = Variation::NONE;
        v.start(&pad, 1.0, 1);
        let out = render(&mut v, 4800);
        let (before, last) = (out[4798][0], out[4799][0]);
        assert!(last.abs() > 0.01);
        v.choke();
        let next = v.next_frame()[0];
        // The first faded step is the kick's own step, not a drop.
        assert!(
            (next - last).abs() < 1.5 * (last - before).abs() + 1e-4,
            "{before} {last} -> {next}"
        );
    }

    #[test]
    fn a_retrigger_carries_the_last_sample_instead_of_stepping() {
        let mut v = PercussionVoice::new(48000.0).unwrap();
        let mut pad = kick();
        pad.variation = Variation::NONE;
        v.start(&pad, 1.0, 1);
        let out = render(&mut v, 300);
        let last = out.last().unwrap()[0];
        assert!(last.abs() > 0.05);
        v.start(&pad, 1.0, 2);
        let next = v.next_frame()[0];
        assert!((next - last).abs() < 0.02, "{last} -> {next}");
    }

    #[test]
    fn wire_contact_is_repeatable_and_needs_a_head() {
        let mut pad = PadParams {
            noise: Noise { level: 0.7, decay: 0.28, ..Noise::OFF },
            ..PadParams::SILENT
        };
        let hit = |pad: &PadParams, wires| {
            let mut voice = PercussionVoice::new(48000.).unwrap();
            assert!(voice.start(&PadParams { wires, ..*pad }, 0.9, 7));
            render(&mut voice, 12000)
        };
        assert_eq!(hit(&pad, 0.0), hit(&pad, 1.0));
        pad.body = Body { level: 0.56, hz: 177., decay: 0.24, ..Body::OFF };
        let coupled = hit(&pad, 0.9);
        assert_eq!(coupled, hit(&pad, 0.9));
        assert_ne!(coupled, hit(&pad, 0.0));
        assert!(coupled.iter().flatten().all(|x| x.is_finite()));
        pad.wires = 1.1;
        assert!(!pad.valid());
        assert_eq!(pad.clamped().wires, 1.0);
    }

    #[test]
    fn velocity_darkens_shortens_and_softens() {
        let snare = PadParams {
            body: Body {
                level: 0.6,
                hz: 180.0,
                decay: 0.2,
                ..Body::OFF
            },
            noise: Noise {
                level: 0.6,
                decay: 0.25,
                highpass: 1000.0,
                lowpass: 9000.0,
                ..Noise::OFF
            },
            variation: Variation::NONE,
            ..PadParams::SILENT
        };
        let measure = |vel: f32| {
            let mut v = PercussionVoice::new(48000.0).unwrap();
            v.start(&snare, vel, 5);
            let out = render(&mut v, 24000);
            let energy: f32 = out.iter().map(|f| f[0] * f[0]).sum();
            let diff: f32 = out.windows(2).map(|w| (w[1][0] - w[0][0]).powi(2)).sum();
            (energy, diff / energy)
        };
        let (soft_e, soft_bright) = measure(0.3);
        let (hard_e, hard_bright) = measure(1.0);
        assert!(hard_e > soft_e * 4.0);
        assert!(
            hard_bright > soft_bright * 1.2,
            "{soft_bright} {hard_bright}"
        );
    }

    #[test]
    fn neutral_controls_keep_the_pad_and_extremes_stay_valid() {
        let mut pad = kick();
        pad.noise = Noise {
            level: 0.3,
            highpass: 900.0,
            ..Noise::OFF
        };
        pad.metal.level = 0.4;
        let neutral = pad.with_controls(&Controls::NEUTRAL);
        assert_eq!(neutral.body, pad.body);
        assert!((neutral.noise.highpass - 900.0).abs() < 1e-3);
        for x in [-1e9, -48.0, 0.0, 1.0, 48.0, 1e9, f32::NAN] {
            let c = Controls {
                tune: x,
                decay: x,
                tone: x,
                drive: x,
                level: x,
                pan: x,
                punch: x,
                snap: x,
                spread: x,
                highpass: x,
            };
            assert!(pad.with_controls(&c).valid(), "{x}");
        }
        let up = pad.with_controls(&Controls {
            tune: 12.0,
            ..Controls::NEUTRAL
        });
        assert!((up.body.hz - 100.0).abs() < 1e-3);
    }

    #[test]
    fn a_voice_stays_small_enough_to_move() {
        // Voices live in the engine's heap pool; this is what one costs
        // there (the sampler's right channel adds a decimator history).
        let size = std::mem::size_of::<PercussionVoice>();
        println!("PercussionVoice: {size} bytes");
        assert!(size < 4096, "{size}");
    }

    #[test]
    fn invalid_params_leave_the_voice_silent() {
        let mut v = PercussionVoice::new(48000.0).unwrap();
        let mut pad = kick();
        pad.body.hz = f32::NAN;
        assert!(!v.start(&pad, 1.0, 1));
        assert!(!v.is_active());
        assert_eq!(v.next_frame(), [0.0; 2]);
    }
}
