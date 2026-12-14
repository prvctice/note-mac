//! Plain construction data for voice blocks that more than one renderer
//! family reads: multi-stage exponential envelopes, biquad settings and
//! prepared noise bursts. The hand-written instruments build these from
//! their constants; compiled instrument definitions build the same values.

/// Most stages in one [`Stages`] envelope.
pub const MAX_STAGES: usize = 4;

/// A multi-stage exponential envelope in seconds after the note's onset.
/// Stage `k` moves from `levels[k]` to `levels[k + 1]` and ends at
/// `ends[k]`; it starts where the previous stage ended (stage 0 at 0). Its
/// curve is `from * (to / from)^((t - start) / spans[k])`, normally with
/// `spans[k] = ends[k] - start`. Stage 0's progress is clamped to [0, 1] (a
/// note is evaluated up to a sample before its exact onset); later stages are
/// reached only inside their span. After the last stage the level holds.
/// Levels are single precision, as the original AudioParam values are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stages {
    pub levels: [f32; MAX_STAGES + 1],
    pub ends: [f64; MAX_STAGES],
    pub spans: [f64; MAX_STAGES],
    pub count: usize,
}
impl Stages {
    /// The level `t` seconds after onset.
    #[inline]
    pub fn level(&self, t: f64) -> f32 {
        let mut start = 0.0;
        for k in 0..self.count {
            if t < self.ends[k] {
                let progress = (t - start) / self.spans[k];
                let progress = if k == 0 {
                    progress.clamp(0.0, 1.0)
                } else {
                    progress
                };
                let (from, to) = (self.levels[k], self.levels[k + 1]);
                return (from as f64 * (to as f64 / from as f64).powf(progress)) as f32;
            }
            start = self.ends[k];
        }
        self.levels[self.count]
    }
    /// One to [`MAX_STAGES`] stages, positive finite levels, finite
    /// increasing ends after 0 and positive finite spans.
    pub fn valid(&self) -> bool {
        (1..=MAX_STAGES).contains(&self.count)
            && self.levels[..=self.count]
                .iter()
                .all(|l| l.is_finite() && *l > 0.0)
            && self.spans[..self.count]
                .iter()
                .all(|s| s.is_finite() && *s > 0.0)
            && self.ends[..self.count].iter().all(|e| e.is_finite())
            && self.ends[0] > 0.0
            && self.ends[..self.count].windows(2).all(|w| w[0] < w[1])
    }
}

/// One biquad's settings (its kind is fixed by the block it belongs to):
/// Web Audio frequency in Hz, Q and gain in dB (shelves).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    pub frequency: f64,
    pub q: f64,
    pub gain: f64,
}
impl Filter {
    pub const fn new(frequency: f64, q: f64, gain: f64) -> Self {
        Self { frequency, q, gain }
    }
    pub fn valid(&self) -> bool {
        self.frequency.is_finite() && self.q.is_finite() && self.gain.is_finite()
    }
}

/// How a burst's length in samples follows from `sr * seconds`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// `floor(sr * seconds)` (Rhodes's hammer, Ice's thump).
    Floor,
    /// `ceil(sr * seconds)` (the Organ's key click).
    Ceil,
}
/// The fade applied to sample `i` of a burst `length` samples long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fade {
    /// `(1 - i / length)^power` (Rhodes's hammer, Ice's thump).
    Power(f64),
    /// `exp(-i / (sr * decay))`, `decay` seconds (the Organ's key click).
    Decay(f64),
}
impl Fade {
    #[inline]
    fn at(self, i: usize, length: usize, rate: f64) -> f64 {
        match self {
            Self::Power(power) => (1.0 - i as f64 / length as f64).powf(power),
            Self::Decay(decay) => (-(i as f64) / (rate * decay)).exp(),
        }
    }
}

/// A prepared noise burst, built once per engine and shared by every voice
/// that plays it: `seconds` long (rounded to samples by `rounding`), white
/// noise times `fade`. The noise comes from host uniforms in [0, 1) mapped
/// to `2u - 1` (`seed: None`), or from the 32-bit linear congruential
/// generator `seed = seed * 1664525 + 1013904223` read as `seed / 2^31`
/// (`seed: Some(start)`). Rhodes's hammer, Ice's thump and the Organ's key
/// click are all bursts; their voices decide how a note plays one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseBurst {
    pub seconds: f64,
    pub rounding: Rounding,
    pub fade: Fade,
    pub seed: Option<i32>,
}
impl NoiseBurst {
    /// Rhodes's hammer: 60 ms of host noise, fade power 1.6. The
    /// hand-written bursts are parity reference only.
    #[cfg(feature = "reference")]
    pub const RHODES: Self = Self {
        seconds: 0.06,
        rounding: Rounding::Floor,
        fade: Fade::Power(1.6),
        seed: None,
    };
    /// Ice's thump: 50 ms of seeded noise (seed 127), fade power 2.2.
    #[cfg(feature = "reference")]
    pub const ICE: Self = Self {
        seconds: 0.05,
        rounding: Rounding::Floor,
        fade: Fade::Power(2.2),
        seed: Some(127),
    };
    /// The Organ's key click: 12 ms (rounded up) of seeded noise (seed 87)
    /// decaying with a 2 ms time constant.
    #[cfg(feature = "reference")]
    pub const ORGAN: Self = Self {
        seconds: 0.012,
        rounding: Rounding::Ceil,
        fade: Fade::Decay(0.002),
        seed: Some(87),
    };
    /// Burst length in samples at `rate`.
    pub fn frames(&self, rate: f64) -> usize {
        match self.rounding {
            Rounding::Floor => (rate * self.seconds).floor() as usize,
            Rounding::Ceil => (rate * self.seconds).ceil() as usize,
        }
    }
    /// A positive length of at most one second, and a finite non-negative
    /// fade power or a finite positive decay.
    pub fn valid(&self) -> bool {
        self.seconds.is_finite()
            && self.seconds > 0.0
            && self.seconds <= 1.0
            && match self.fade {
                Fade::Power(power) => power.is_finite() && power >= 0.0,
                Fade::Decay(decay) => decay.is_finite() && decay > 0.0,
            }
    }
    /// The burst's samples at `rate`. A host burst reads `uniforms` (exactly
    /// [`Self::frames`] of them, each in [0, 1)); a seeded burst ignores
    /// them. Refuses an invalid burst or wrong uniforms.
    pub(crate) fn prepare(&self, rate: f64, uniforms: &[f64]) -> Result<Box<[f32]>, crate::Error> {
        if !self.valid() {
            return Err(crate::Error::InvalidParameter);
        }
        let length = self.frames(rate);
        let samples: Vec<f32> = match self.seed {
            Some(start) => {
                let mut seed = start;
                (0..length)
                    .map(|i| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed as f64 / 2147483648.0 * self.fade.at(i, length, rate)) as f32
                    })
                    .collect()
            }
            None => {
                if uniforms.len() != length
                    || uniforms
                        .iter()
                        .any(|v| !v.is_finite() || !(0.0..1.0).contains(v))
                {
                    return Err(crate::Error::InvalidParameter);
                }
                uniforms
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| ((v * 2.0 - 1.0) * self.fade.at(i, length, rate)) as f32)
                    .collect()
            }
        };
        Ok(samples.into_boxed_slice())
    }
}

/// A noise burst prepared on an ordinary thread for one instrument bus
/// (`InstrumentEngine::rebind_bus`): its description, the sample rate it was
/// prepared at and its samples. Moving one into or out of an engine does not
/// allocate; the host drops a returned one off the audio thread.
#[derive(Debug, PartialEq)]
pub struct PreparedBurst {
    burst: NoiseBurst,
    rate: f64,
    noise: Box<[f32]>,
}
impl PreparedBurst {
    /// Prepare `burst` at `rate` (`uniforms` as [`NoiseBurst`]'s host noise
    /// needs them, see `frames`). Ordinary-thread work: it allocates.
    pub fn new(rate: f64, burst: NoiseBurst, uniforms: &[f64]) -> Result<Self, crate::Error> {
        if !rate.is_finite() || !(1.0..=384000.0).contains(&rate) {
            return Err(crate::Error::InvalidSampleRate);
        }
        Ok(Self {
            burst,
            rate,
            noise: burst.prepare(rate, uniforms)?,
        })
    }
    pub fn burst(&self) -> NoiseBurst {
        self.burst
    }
    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub(crate) fn noise(&self) -> &[f32] {
        &self.noise
    }
}
