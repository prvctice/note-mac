//! Mono biquad state used by instrument voices and future shared mixer/effect
//! graphs. Coefficient changes preserve history; each channel owns its state.
//! Parameters follow the Web Audio filter equations, including float32 parameter
//! values and dB Q for low/highpass. No allocation or clock lives in this module.
use crate::Error;
use std::f64::consts::{SQRT_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Lowpass,
    Highpass,
    Bandpass,
    Lowshelf,
    Highshelf,
    Peaking,
}
impl Kind {
    pub fn from_code(code: u32) -> Option<Self> {
        [
            Self::Lowpass,
            Self::Highpass,
            Self::Bandpass,
            Self::Lowshelf,
            Self::Highshelf,
            Self::Peaking,
        ]
        .get(code as usize)
        .copied()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefficients {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}
impl Coefficients {
    /// Mixer EQ arithmetic follows the browser's exp-based gain, normalized
    /// frequency and reciprocal normalization. Keep established voice filters'
    /// arithmetic intact; float feedback makes these last-bit choices visible
    /// to numerical comparisons while coefficients are being automated.
    pub(crate) fn web_audio_eq(
        kind: Kind,
        rate: f64,
        frequency: f64,
        q: f64,
        gain: f64,
    ) -> Result<Self, Error> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err(Error::InvalidSampleRate);
        }
        if ![frequency, q, gain]
            .into_iter()
            .all(|v| v.is_finite() && (v as f32).is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        if !matches!(kind, Kind::Lowshelf | Kind::Peaking | Kind::Highshelf) {
            return Err(Error::InvalidParameter);
        }
        let frequency = (f64::from(frequency as f32) / (rate * 0.5)).clamp(0.0, 1.0);
        let q = f64::from(q as f32).max(0.0);
        // Chromium's pow10 helper calls a float-argument/float-result wrapper
        // around double fdlibm exp, then promotes that result back to double.
        let exponent = ((f64::from(gain as f32) / 40.0) * std::f64::consts::LN_10) as f32;
        let a = f64::from(libm::exp(f64::from(exponent)) as f32);
        if !a.is_finite() || a == 0.0 {
            return Err(Error::InvalidParameter);
        }
        let c = if frequency == 0.0 {
            Self::constant(if kind == Kind::Highshelf { a * a } else { 1.0 })
        } else if frequency == 1.0 {
            Self::constant(if kind == Kind::Lowshelf { a * a } else { 1.0 })
        } else if kind == Kind::Peaking && q == 0.0 {
            Self::constant(a * a)
        } else {
            let omega = std::f64::consts::PI * frequency;
            let sine = libm::sin(omega);
            let cosine = libm::cos(omega);
            let (b, d) = if kind == Kind::Peaking {
                let alpha = sine / (2.0 * q);
                (
                    [1.0 + alpha * a, -2.0 * cosine, 1.0 - alpha * a],
                    [1.0 + alpha / a, -2.0 * cosine, 1.0 - alpha / a],
                )
            } else {
                let alpha = 0.5 * sine * libm::sqrt(2.0);
                let cross = 2.0 * libm::sqrt(a) * alpha;
                let plus = a + 1.0;
                let minus = a - 1.0;
                if kind == Kind::Lowshelf {
                    (
                        [
                            a * (plus - minus * cosine + cross),
                            2.0 * a * (minus - plus * cosine),
                            a * (plus - minus * cosine - cross),
                        ],
                        [
                            plus + minus * cosine + cross,
                            -2.0 * (minus + plus * cosine),
                            plus + minus * cosine - cross,
                        ],
                    )
                } else {
                    (
                        [
                            a * (plus + minus * cosine + cross),
                            -2.0 * a * (minus + plus * cosine),
                            a * (plus + minus * cosine - cross),
                        ],
                        [
                            plus - minus * cosine + cross,
                            2.0 * (minus - plus * cosine),
                            plus - minus * cosine - cross,
                        ],
                    )
                }
            };
            let inverse = 1.0 / d[0];
            Self {
                b0: b[0] * inverse,
                b1: b[1] * inverse,
                b2: b[2] * inverse,
                a1: d[1] * inverse,
                a2: d[2] * inverse,
            }
        };
        if [c.b0, c.b1, c.b2, c.a1, c.a2]
            .into_iter()
            .all(f64::is_finite)
        {
            Ok(c)
        } else {
            Err(Error::InvalidParameter)
        }
    }
    fn constant(gain: f64) -> Self {
        Self {
            b0: gain,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
    fn normalized(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b0: b[0] / a[0],
            b1: b[1] / a[0],
            b2: b[2] / a[0],
            a1: a[1] / a[0],
            a2: a[2] / a[0],
        }
    }
    /// The existing modal-voice lowpass arithmetic, shared without changing its
    /// operation order. Those callers already validate/clamp their profile.
    pub(crate) fn lowpass(frequency: f64, sample_rate: f64, q: f64) -> Self {
        Self::lowpass_with(frequency, sample_rate, Self::lowpass_q(q))
    }
    /// The Q term of [`Self::lowpass`] (`10^(q/20)`): a filter retuned every
    /// frame with the same Q remembers it (the same function of the same
    /// value, the same bits).
    pub(crate) fn lowpass_q(q: f64) -> f64 {
        libm::pow(10.0, (q as f32 as f64) / 20.0)
    }
    /// [`Self::lowpass`] with its Q term ([`Self::lowpass_q`]) given.
    pub(crate) fn lowpass_with(frequency: f64, sample_rate: f64, q_term: f64) -> Self {
        let omega = TAU * (frequency as f32 as f64) / sample_rate;
        // A swept filter repeatedly exposes platform sin/cos rounding through
        // its feedback. Use the same prepared arithmetic on native and WASM.
        let alpha = libm::sin(omega) / (2.0 * q_term);
        let c = libm::cos(omega);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - c) * 0.5 / a0,
            b1: (1.0 - c) / a0,
            b2: (1.0 - c) * 0.5 / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
        }
    }
    pub fn new(kind: Kind, rate: f64, frequency: f64, q: f64, gain: f64) -> Result<Self, Error> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err(Error::InvalidSampleRate);
        }
        if ![frequency, q, gain]
            .into_iter()
            .all(|n| n.is_finite() && (n as f32).is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        let hz = (frequency as f32 as f64).clamp(0.0, rate * 0.5);
        let q = q as f32 as f64;
        let gain = gain as f32 as f64;
        let a = 10.0_f64.powf(gain / 40.0);
        let edge = hz == 0.0 || hz == rate * 0.5;
        let result = match kind {
            Kind::Lowpass if hz == 0.0 => Self::constant(0.0),
            Kind::Lowpass if edge => Self::constant(1.0),
            Kind::Highpass if hz == 0.0 => Self::constant(1.0),
            Kind::Highpass if edge => Self::constant(0.0),
            Kind::Bandpass if edge => Self::constant(0.0),
            Kind::Bandpass if q <= 0.0 => Self::constant(1.0),
            Kind::Peaking if edge => Self::constant(1.0),
            Kind::Peaking if q <= 0.0 => Self::constant(a * a),
            Kind::Lowshelf if hz == 0.0 => Self::constant(1.0),
            Kind::Lowshelf if edge => Self::constant(a * a),
            Kind::Highshelf if hz == 0.0 => Self::constant(a * a),
            Kind::Highshelf if edge => Self::constant(1.0),
            Kind::Lowpass => Self::lowpass(hz, rate, q),
            _ => {
                let omega = TAU * hz / rate;
                let c = omega.cos();
                let s = omega.sin();
                match kind {
                    Kind::Highpass => {
                        let alpha = s / (2.0 * 10.0_f64.powf(q / 20.0));
                        Self::normalized(
                            [(1.0 + c) * 0.5, -(1.0 + c), (1.0 + c) * 0.5],
                            [1.0 + alpha, -2.0 * c, 1.0 - alpha],
                        )
                    }
                    Kind::Bandpass => {
                        let alpha = s / (2.0 * q);
                        Self::normalized([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
                    }
                    Kind::Peaking => {
                        let alpha = s / (2.0 * q);
                        Self::normalized(
                            [1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a],
                            [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a],
                        )
                    }
                    Kind::Lowshelf | Kind::Highshelf => {
                        let cross = s * SQRT_2 * a.sqrt();
                        let plus = a + 1.0;
                        let minus = a - 1.0;
                        if kind == Kind::Lowshelf {
                            Self::normalized(
                                [
                                    a * (plus - minus * c + cross),
                                    2.0 * a * (minus - plus * c),
                                    a * (plus - minus * c - cross),
                                ],
                                [
                                    plus + minus * c + cross,
                                    -2.0 * (minus + plus * c),
                                    plus + minus * c - cross,
                                ],
                            )
                        } else {
                            Self::normalized(
                                [
                                    a * (plus + minus * c + cross),
                                    -2.0 * a * (minus + plus * c),
                                    a * (plus + minus * c - cross),
                                ],
                                [
                                    plus - minus * c + cross,
                                    2.0 * (minus - plus * c),
                                    plus - minus * c - cross,
                                ],
                            )
                        }
                    }
                    Kind::Lowpass => unreachable!(),
                }
            }
        };
        if [result.b0, result.b1, result.b2, result.a1, result.a2]
            .into_iter()
            .all(f64::is_finite)
        {
            Ok(result)
        } else {
            Err(Error::InvalidParameter)
        }
    }
    /// Audio EQ Cookbook (RBJ) coefficients in double precision with a
    /// linear Q for every kind (Butterworth is 0.7071), for the effect
    /// chains (`chain`). Unlike [`Self::new`] nothing is rounded to float32
    /// and low/highpass Q is not in dB. `frequency` is clamped to
    /// 1 Hz..0.49·rate, `q` to at least 0.01. Gain is in dB (shelves and
    /// peaks; ignored by the others).
    pub fn rbj(kind: Kind, rate: f64, frequency: f64, q: f64, gain: f64) -> Result<Self, Error> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err(Error::InvalidSampleRate);
        }
        if ![frequency, q, gain].into_iter().all(f64::is_finite) {
            return Err(Error::InvalidParameter);
        }
        let hz = frequency.clamp(1.0, 0.49 * rate);
        let w = std::f64::consts::TAU * hz / rate;
        let (sine, cosine) = (w.sin(), w.cos());
        let alpha = sine / (2.0 * q.max(0.01));
        let a = 10.0_f64.powf(gain / 40.0);
        let root = a.sqrt();
        let (b, d) = match kind {
            Kind::Lowpass => (
                [(1.0 - cosine) * 0.5, 1.0 - cosine, (1.0 - cosine) * 0.5],
                [1.0 + alpha, -2.0 * cosine, 1.0 - alpha],
            ),
            Kind::Highpass => (
                [(1.0 + cosine) * 0.5, -(1.0 + cosine), (1.0 + cosine) * 0.5],
                [1.0 + alpha, -2.0 * cosine, 1.0 - alpha],
            ),
            Kind::Bandpass => (
                [alpha, 0.0, -alpha],
                [1.0 + alpha, -2.0 * cosine, 1.0 - alpha],
            ),
            Kind::Peaking => (
                [1.0 + alpha * a, -2.0 * cosine, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cosine, 1.0 - alpha / a],
            ),
            Kind::Lowshelf => (
                [
                    a * ((a + 1.0) - (a - 1.0) * cosine + 2.0 * root * alpha),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cosine),
                    a * ((a + 1.0) - (a - 1.0) * cosine - 2.0 * root * alpha),
                ],
                [
                    (a + 1.0) + (a - 1.0) * cosine + 2.0 * root * alpha,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cosine),
                    (a + 1.0) + (a - 1.0) * cosine - 2.0 * root * alpha,
                ],
            ),
            Kind::Highshelf => (
                [
                    a * ((a + 1.0) + (a - 1.0) * cosine + 2.0 * root * alpha),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cosine),
                    a * ((a + 1.0) + (a - 1.0) * cosine - 2.0 * root * alpha),
                ],
                [
                    (a + 1.0) - (a - 1.0) * cosine + 2.0 * root * alpha,
                    2.0 * ((a - 1.0) - (a + 1.0) * cosine),
                    (a + 1.0) - (a - 1.0) * cosine - 2.0 * root * alpha,
                ],
            ),
        };
        let result = Self::normalized(b, d);
        if [result.b0, result.b1, result.b2, result.a1, result.a2]
            .into_iter()
            .all(f64::is_finite)
        {
            Ok(result)
        } else {
            Err(Error::InvalidParameter)
        }
    }
    /// The magnitude response |H(e^jw)| at `frequency` for `rate`.
    pub fn magnitude(&self, frequency: f64, rate: f64) -> f64 {
        let w = std::f64::consts::TAU * frequency / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let num = (self.b0 + self.b1 * c1 + self.b2 * c2).hypot(-self.b1 * s1 - self.b2 * s2);
        let den = (1.0 + self.a1 * c1 + self.a2 * c2).hypot(-self.a1 * s1 - self.a2 * s2);
        num / den
    }
}
/// A filter history under this plays nothing an f32 can hold, ever.
pub(crate) const FAINT: f64 = 1e-60;
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    coefficients: Coefficients,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}
impl Biquad {
    /// Whether `other` filters with the same coefficients.
    pub fn same_coefficients(&self, other: &Biquad) -> bool {
        self.coefficients == other.coefficients
    }
    pub const fn new(coefficients: Coefficients) -> Self {
        Self {
            coefficients,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
    pub fn retune(&mut self, coefficients: Coefficients) {
        self.coefficients = coefficients;
    }
    /// Conservative impulse-tail bound at the original 16-bit silence floor.
    /// Repeated nonzero poles use the supplied cap; current Rhodes filters have
    /// distinct poles. Coefficients and sample recurrence are unchanged.
    pub(crate) fn tail_frames(&self, cap: f64) -> f64 {
        let c = self.coefficients;
        let d = c.a1 * c.a1 - 4.0 * c.a2;
        let tail = if d < 0.0 {
            let x = -c.a1 * 0.5;
            let y = (-d).sqrt() * 0.5;
            let radius = x.hypot(y);
            if radius >= 1.0 {
                return cap;
            }
            let real = (c.b0 * x) * x - (c.b0 * y) * y + c.b1 * x + c.b2;
            let imag = (c.b0 * x) * y + (c.b0 * y) * x + c.b1 * y;
            let amplitude = 2.0 * real.hypot(imag) / (2.0 * y);
            if amplitude == 0.0 {
                0.0
            } else {
                1.0 + ((1.0 / 32768.0) / amplitude).ln() / radius.ln()
            }
        } else if d > 0.0 {
            let a = (-c.a1 + d.sqrt()) * 0.5;
            let b = (-c.a1 - d.sqrt()) * 0.5;
            let large = if a.abs() >= b.abs() { a } else { b };
            let small = c.a2 / large;
            let amplitude = ((c.b0 * large * large + c.b1 * large + c.b2) / (small - large)).abs()
                + ((c.b0 * small * small + c.b1 * small + c.b2) / (small - large)).abs();
            if large.abs() >= 1.0 {
                return cap;
            }
            if amplitude == 0.0 {
                0.0
            } else {
                1.0 + ((1.0 / 32768.0) / amplitude).ln() / large.abs().ln()
            }
        } else if c.a1 == 0.0 {
            2.0
        } else {
            cap
        };
        if tail.is_finite() {
            tail.clamp(0.0, cap)
        } else {
            cap
        }
    }
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
    /// Whether its history is all zeros (either sign): fed zeros, it plays
    /// zeros and stays so.
    pub(crate) fn is_clear(&self) -> bool {
        self.x1 == 0.0 && self.x2 == 0.0 && self.y1 == 0.0 && self.y2 == 0.0
    }
    /// Whether, fed zeros from now on, it plays exact zeros (as f32) for
    /// good: its inputs are zeros and what rings in its outputs is under
    /// [`FAINT`], which no stable section can lift to an f32's resolution
    /// (about 1e-45). Its history still decays: [`Self::idle`] runs it.
    pub(crate) fn faint(&self) -> bool {
        self.x1 == 0.0 && self.x2 == 0.0 && self.y1.abs() < FAINT && self.y2.abs() < FAINT
    }
    /// A frame of zeros, as `process` runs it (nothing to do once it holds
    /// only zeros).
    #[inline]
    pub(crate) fn idle(&mut self) {
        if !self.is_clear() {
            self.process(0.0);
        }
    }
    #[cfg(test)]
    pub(crate) fn history(&self) -> [f64; 4] {
        [self.x1, self.x2, self.y1, self.y2]
    }
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let c = self.coefficients;
        let x = input as f64;
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y as f32
    }
    /// The browser's automated-coefficient path stores each output as float32
    /// before feeding it back. Static filters retain double output histories.
    /// Keep this separate so existing instrument/static filters are unchanged.
    pub(crate) fn process_automated(&mut self, input: f32) -> f32 {
        let output = self.process(input);
        self.y1 = f64::from(output);
        output
    }
}
#[cfg(test)]
mod tests {
    /// A lowpass tuned with its remembered Q term is the lowpass, bit for bit.
    #[test]
    fn a_remembered_lowpass_q_is_the_lowpass_bit_for_bit() {
        for q in [-3.0, 0.0, 0.6, 0.707, 0.85, 3.0, 12.5] {
            for hz in [20.0, 240.0, 1234.5, 8000.0, 16000.0, 23999.0] {
                let a = Coefficients::lowpass(hz, 48000.0, q);
                let b = Coefficients::lowpass_with(hz, 48000.0, Coefficients::lowpass_q(q));
                assert_eq!([a.b0, a.b1, a.b2, a.a1, a.a2].map(f64::to_bits), [b.b0, b.b1, b.b2, b.a1, b.a2].map(f64::to_bits));
            }
        }
    }
    use super::*;
    #[test]
    fn endpoints_and_zero_q_have_finite_explicit_limits() {
        for kind in [
            Kind::Lowpass,
            Kind::Highpass,
            Kind::Bandpass,
            Kind::Lowshelf,
            Kind::Highshelf,
            Kind::Peaking,
        ] {
            for frequency in [-1.0, 0.0, 70.0, 24000.0, 30000.0] {
                let mut filter =
                    Biquad::new(Coefficients::new(kind, 48000.0, frequency, 0.0, -10.0).unwrap());
                for n in 0..512 {
                    assert!(filter.process(if n == 0 { 1.0 } else { 0.0 }).is_finite());
                }
            }
        }
    }
    #[test]
    fn retuning_keeps_the_tail_and_reset_returns_to_zero_state() {
        let first = Coefficients::new(Kind::Lowpass, 48000.0, 800.0, 0.6, 0.0).unwrap();
        let second = Coefficients::new(Kind::Highpass, 48000.0, 70.0, 1.0, 0.0).unwrap();
        let mut filter = Biquad::new(first);
        assert!(filter.process(1.0) > 0.0);
        filter.retune(second);
        assert_ne!(filter.process(0.0), 0.0);
        filter.reset();
        assert_eq!(filter.process(0.0), 0.0);
    }
    #[test]
    fn invalid_coefficients_are_rejected_before_state_changes() {
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                Coefficients::new(Kind::Lowpass, rate, 800.0, 1.0, 0.0),
                Err(Error::InvalidSampleRate)
            ));
        }
        for value in [f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(Coefficients::new(Kind::Highshelf, 48000.0, 800.0, 1.0, value).is_err());
        }
        assert!(Kind::from_code(6).is_none());
    }
}
