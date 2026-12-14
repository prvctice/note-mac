//! Fixed stereo EQ -> optional stereo pan -> gain. Product policy (strip names,
//! dB fader floors/ranges, saved values and channel ownership) stays in the shared
//! mixer model. The host supplies its band specification and linear gain.
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    Error, Target,
};
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub kind: Kind,
    pub frequency: f64,
    pub q: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Specification {
    pub bands: [Band; 3],
    pub pan: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameters {
    pub gain: f64,
    pub pan: f64,
    pub eq: [f64; 3],
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            eq: [0.0; 3],
        }
    }
}
impl Parameters {
    pub(crate) fn keep(&mut self, field: Field, value: f64) {
        match field {
            Field::Gain => self.gain = value,
            Field::Pan => self.pan = value,
            _ => self.eq[field as usize - 2] = value,
        }
    }

    fn values(self) -> [f64; 5] {
        [self.gain, self.pan, self.eq[0], self.eq[1], self.eq[2]]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Field {
    Gain,
    Pan,
    Low,
    Mid,
    High,
}
impl Field {
    pub fn from_code(code: u32) -> Option<Self> {
        [Self::Gain, Self::Pan, Self::Low, Self::Mid, Self::High]
            .get(code as usize)
            .copied()
    }
}

pub(crate) fn pan(input: [f32; 2], value: f32, sample_accurate: bool) -> [f32; 2] {
    pan_with(input, value, sample_accurate, pan_gains(value, sample_accurate))
}
/// The pan's two gains (cos, sin of its angle) for `value`: what
/// [`pan_with`] multiplies by.
pub(crate) fn pan_gains(value: f32, sample_accurate: bool) -> (f64, f64) {
    let angle = if sample_accurate {
        let p = f64::from(value);
        (if p <= 0.0 { p + 1.0 } else { p }) * FRAC_PI_2
    } else {
        f64::from(if value <= 0.0 { value + 1.0 } else { value }) * FRAC_PI_2
    };
    (libm::cos(angle), libm::sin(angle))
}
/// [`pan`] with its gains already computed ([`pan_gains`]).
#[inline]
pub(crate) fn pan_with(input: [f32; 2], value: f32, sample_accurate: bool, (l, r): (f64, f64)) -> [f32; 2] {
    if sample_accurate {
        // The automated path keeps angle, trig and mixing in double precision.
        let p = f64::from(value);
        if p <= 0.0 {
            [
                (f64::from(input[0]) + f64::from(input[1]) * l) as f32,
                (f64::from(input[1]) * r) as f32,
            ]
        } else {
            [
                (f64::from(input[0]) * l) as f32,
                (f64::from(input[1]) + f64::from(input[0]) * r) as f32,
            ]
        }
    } else {
        // Constant stereo pan first adds one in float, then computes float gains.
        let (l, r) = (l as f32, r as f32);
        if value <= 0.0 {
            [input[0] + input[1] * l, input[1] * r]
        } else {
            [input[0] * l, input[1] + input[0] * r]
        }
    }
}

#[derive(Clone, Debug)]
pub struct Strip {
    rate: f64,
    specification: Specification,
    requested: Parameters,
    targets: [Target; 5],
    filters: [[Biquad; 2]; 3],
    filter_automated: [bool; 3],
    gains: [f32; 3],
    origin: u64,
    frame: u64,
    /// The pan's gains for the last (value bits, sample-accurate) asked:
    /// a pan at rest costs no trigonometry per frame.
    pan_for: (u32, bool),
    pan_gains: (f64, f64),
}
impl Strip {
    pub fn new(
        rate: f64,
        specification: Specification,
        parameters: Parameters,
    ) -> Result<Self, Error> {
        Self::new_at(rate, specification, parameters, 0)
    }
    /// A lazily activated instance can start at its host's current sample clock.
    /// Its initial values are immediate, as when browser strip nodes are created.
    pub fn new_at(
        rate: f64,
        specification: Specification,
        parameters: Parameters,
        frame: u64,
    ) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        let rate = f64::from(rate as f32);
        if !parameters
            .values()
            .iter()
            .all(|v| v.is_finite() && (*v as f32).is_finite())
            || parameters.gain < 0.0
            || parameters.pan.abs() > 1.0
            || (!specification.pan && parameters.pan != 0.0)
        {
            return Err(Error::InvalidParameter);
        }
        let coefficient = |i: usize| {
            let band = specification.bands[i];
            Coefficients::web_audio_eq(band.kind, rate, band.frequency, band.q, parameters.eq[i])
        };
        let coefficients = [coefficient(0)?, coefficient(1)?, coefficient(2)?];
        let filters = coefficients.map(|c| [Biquad::new(c); 2]);
        Ok(Self {
            rate,
            specification,
            requested: parameters,
            targets: parameters.values().map(Target::constant),
            filters,
            filter_automated: [false; 3],
            gains: parameters.eq.map(|g| g as f32),
            origin: frame,
            frame,
            pan_for: (u32::MAX, false),
            pan_gains: (0.0, 0.0),
        })
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn requested(&self) -> Parameters {
        self.requested
    }
    pub fn smoothed(&self) -> [f32; 5] {
        self.targets.map(|t| t.value)
    }
    /// Initialization is only available before the first processed sample. A
    /// rejected update leaves all live state unchanged.
    pub fn initialize(&mut self, parameters: Parameters) -> Result<(), Error> {
        if self.frame != self.origin {
            return Err(Error::InvalidParameter);
        }
        let next = Self::new_at(self.rate, self.specification, parameters, self.origin)?;
        *self = next;
        Ok(())
    }
    pub(crate) fn resume_suspended_frame(&mut self, frame: u64) {
        for target in &mut self.targets {
            target.resume_suspended(self.frame, frame, self.rate);
        }
        self.frame = frame;
    }
    /// Validate once for all live instances, including a strip with no voices.
    pub(crate) fn validate_target(
        rate: f64, specification: Specification, field: Field, value: f64, tau: f64,
    ) -> Result<(), Error> {
        if !value.is_finite()
            || !(value as f32).is_finite()
            || !tau.is_finite()
            || !(tau as f32).is_finite()
            || tau as f32 <= 0.0
        {
            return Err(Error::InvalidParameter);
        }
        match field {
            Field::Gain if value < 0.0 => return Err(Error::InvalidParameter),
            Field::Pan if !specification.pan || value.abs() > 1.0 => {
                return Err(Error::InvalidParameter)
            }
            Field::Low | Field::Mid | Field::High => {
                let band = specification.bands[field as usize - 2];
                Coefficients::web_audio_eq(band.kind, rate, band.frequency, band.q, value)?;
            }
            _ => {}
        }
        Ok(())
    }
    pub fn set_target(&mut self, field: Field, value: f64, tau: f64) -> Result<(), Error> {
        Self::validate_target(self.rate, self.specification, field, value, tau)?;
        self.apply_target(field, value, tau);
        Ok(())
    }
    pub(crate) fn apply_target(&mut self, field: Field, value: f64, tau: f64) {
        self.targets[field as usize].set_current(value, self.frame, tau, self.rate);
        if (field as usize) >= 2 && !self.frame.is_multiple_of(crate::AUTOMATION_QUANTUM) {
            self.filter_automated[field as usize - 2] = self.varying(field as usize);
        }
        self.requested.keep(field, value);
    }
    /// Finite stereo input. A mono source is duplicated before entering the
    /// strip, matching the website's explicit two-channel input node.
    pub fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        if self.frame == self.origin || self.frame.is_multiple_of(crate::AUTOMATION_QUANTUM) {
            for i in 0..3 {
                self.filter_automated[i] = self.varying(i + 2);
            }
        }
        for (i, band) in self.specification.bands.iter().enumerate() {
            let gain = self.targets[i + 2].value(self.frame, self.rate);
            if gain != self.gains[i] {
                let c = Coefficients::web_audio_eq(
                    band.kind,
                    self.rate,
                    band.frequency,
                    band.q,
                    f64::from(gain),
                )
                .expect("Validated strip gain trajectory");
                for filter in &mut self.filters[i] {
                    filter.retune(c);
                }
                self.gains[i] = gain;
            }
            for (sample, filter) in input.iter_mut().zip(&mut self.filters[i]) {
                *sample = if self.filter_automated[i] {
                    filter.process_automated(*sample)
                } else {
                    filter.process(*sample)
                };
            }
        }
        if self.specification.pan {
            let value = self.targets[1].value(self.frame, self.rate);
            let accurate = self.targets[1].audio_rate(self.frame, self.rate);
            if (value.to_bits(), accurate) != self.pan_for {
                self.pan_for = (value.to_bits(), accurate);
                self.pan_gains = pan_gains(value, accurate);
            }
            input = pan_with(input, value, accurate, self.pan_gains);
        }
        let gain = self.targets[0].value(self.frame, self.rate);
        self.frame += 1;
        [input[0] * gain, input[1] * gain]
    }
    fn varying(&self, field: usize) -> bool {
        // The browser compares a complete parameter quantum and chooses its
        // double-history static path again once all 128 values are identical.
        // Probe a copy so the live current-clock parameter state is untouched.
        let mut target = self.targets[field];
        let first = target.value(self.frame, self.rate);
        let end = (self.frame / crate::AUTOMATION_QUANTUM + 1) * crate::AUTOMATION_QUANTUM - 1;
        target.value(end, self.rate) != first
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(pan: bool) -> Specification {
        Specification {
            bands: [
                Band {
                    kind: Kind::Lowshelf,
                    frequency: 120.0,
                    q: 1.0,
                },
                Band {
                    kind: Kind::Peaking,
                    frequency: 1000.0,
                    q: 0.8,
                },
                Band {
                    kind: Kind::Highshelf,
                    frequency: 6000.0,
                    q: 1.0,
                },
            ],
            pan,
        }
    }
    #[test]
    fn stereo_pan_preserves_center_and_folds_the_opposite_channel_at_the_edges() {
        assert_eq!(pan([0.4, -0.2], 0.0, false), [0.4, -0.2]);
        assert_eq!(pan([0.4, -0.2], -1.0, false), [0.2, 0.0]);
        let right = pan([0.4, -0.2], 1.0, false);
        assert!(right[0].abs() < 1e-15);
        assert_eq!(right[1], 0.2);
    }
    #[test]
    fn master_rejects_pan_and_bad_controls_without_mutating_the_strip() {
        let mut s = Strip::new(48000.0, spec(false), Parameters::default()).unwrap();
        let before = s.requested();
        assert!(s.set_target(Field::Pan, 0.2, 0.007).is_err());
        assert!(s.set_target(Field::Gain, -1.0, 0.007).is_err());
        assert!(s.set_target(Field::Low, f64::NAN, 0.007).is_err());
        assert!(s.set_target(Field::Gain, 0.0, 0.0).is_err());
        assert_eq!(s.requested(), before);
        s.process([0.2; 2]);
        assert!(s.initialize(Parameters::default()).is_err());
    }
    #[test]
    fn initialized_fader_off_stays_silent_while_all_filter_histories_advance() {
        let mut s = Strip::new_at(
            48000.0,
            spec(true),
            Parameters {
                gain: 0.0,
                eq: [12.0, -12.0, 12.0],
                ..Default::default()
            },
            8192,
        )
        .unwrap();
        for _ in 0..1000 {
            assert_eq!(s.process([0.9, -0.7]), [0.0; 2]);
        }
        assert_eq!(s.frame(), 9192);
    }
}
