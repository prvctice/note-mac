//! `eq`: up to eight bands of high-pass, low-pass, shelves, peaks and
//! band-pass (RBJ biquads, double precision, linear Q). High- and low-pass
//! bands may be 12 or 24 dB per octave (one or two Butterworth-shaped
//! sections; at 24 dB the band's Q shapes the corner section).
use super::util::Smooth;
use super::{EqBand, EqShape, Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};

pub(crate) const BAND: [Param; 3] = [
    Param::new("frequency", "Hz", 20.0, 20000.0, 1000.0, 0.03),
    Param::new("q", "", 0.1, 18.0, std::f64::consts::FRAC_1_SQRT_2, 0.03),
    Param::new("gain_db", "dB", -24.0, 24.0, 0.0, 0.03),
];

struct Band {
    shape: EqBand,
    frequency: Smooth,
    q: Smooth,
    gain: Smooth,
    sections: [[Biquad; 2]; 2],
    count: usize,
}

pub(crate) struct Eq {
    rate: f64,
    bands: Box<[Band]>,
    countdown: u32,
}

fn kind(shape: EqShape) -> Kind {
    match shape {
        EqShape::Highpass => Kind::Highpass,
        EqShape::Lowpass => Kind::Lowpass,
        EqShape::LowShelf => Kind::Lowshelf,
        EqShape::HighShelf => Kind::Highshelf,
        EqShape::Peak => Kind::Peaking,
        EqShape::Bandpass => Kind::Bandpass,
    }
}

/// The sections of one band at its current settings (also used by tests
/// to compute the expected response).
pub(crate) fn coefficients(
    shape: EqBand,
    rate: f64,
    frequency: f64,
    q: f64,
    gain: f64,
) -> ([Coefficients; 2], usize) {
    let k = kind(shape.shape);
    let steep = shape.slope == 24 && matches!(shape.shape, EqShape::Highpass | EqShape::Lowpass);
    if steep {
        // Fourth-order Butterworth: Q 0.5412 and 1.3066; the band's Q scales
        // the resonant section around Butterworth (0.7071 = flat).
        let shaped = 1.3066 * (q / std::f64::consts::FRAC_1_SQRT_2);
        (
            [
                Coefficients::rbj(k, rate, frequency, 0.5412, 0.0).unwrap(),
                Coefficients::rbj(k, rate, frequency, shaped, 0.0).unwrap(),
            ],
            2,
        )
    } else {
        let c = Coefficients::rbj(k, rate, frequency, q, gain).unwrap();
        ([c, c], 1)
    }
}

impl Eq {
    pub fn new(rate: f64, shapes: &[EqBand], values: &[f64]) -> Self {
        let bands = shapes
            .iter()
            .enumerate()
            .map(|(i, shape)| {
                let v = &values[i * 3..i * 3 + 3];
                let (c, count) = coefficients(*shape, rate, v[0], v[1], v[2]);
                Band {
                    shape: *shape,
                    frequency: Smooth::new(v[0], rate, BAND[0].smoothing),
                    q: Smooth::new(v[1], rate, BAND[1].smoothing),
                    gain: Smooth::new(v[2], rate, BAND[2].smoothing),
                    sections: [[Biquad::new(c[0]); 2], [Biquad::new(c[1]); 2]],
                    count,
                }
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            rate,
            bands,
            countdown: 0,
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(band) = self.bands.get_mut(local / 3) {
            match local % 3 {
                0 => band.frequency.set(value),
                1 => band.q.set(value),
                _ => band.gain.set(value),
            }
        }
    }
    fn control(&mut self) {
        for band in self.bands.iter_mut() {
            if band.frequency.moving() || band.q.moving() || band.gain.moving() {
                band.frequency.advance(CONTROL_FRAMES);
                band.q.advance(CONTROL_FRAMES);
                band.gain.advance(CONTROL_FRAMES);
                let (c, _) = coefficients(
                    band.shape,
                    self.rate,
                    band.frequency.value,
                    band.q.value,
                    band.gain.value,
                );
                for (section, c) in band.sections.iter_mut().zip(c) {
                    for filter in section.iter_mut() {
                        filter.retune(c);
                    }
                }
            }
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let mut y = x;
        for band in self.bands.iter_mut() {
            for section in band.sections[..band.count].iter_mut() {
                y[0] = section[0].process(y[0]);
                y[1] = section[1].process(y[1]);
            }
        }
        y
    }
    /// Whether, fed exact silence, it plays exact zeros from here on (the
    /// sections in use hold nothing an f32 can hear).
    pub fn rests(&self) -> bool {
        self.bands
            .iter()
            .all(|b| b.sections[..b.count].iter().flatten().all(Biquad::faint))
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock and the sections' decay, as `process` runs them.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        for band in self.bands.iter_mut() {
            for f in band.sections[..band.count].iter_mut().flatten() {
                f.idle();
            }
        }
    }
    pub fn reset(&mut self) {
        for band in self.bands.iter_mut() {
            for section in band.sections.iter_mut() {
                for filter in section.iter_mut() {
                    filter.reset();
                }
            }
        }
    }
}
