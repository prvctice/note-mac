//! `reverb` (`algorithm: "impulse"`): convolution with a measured or
//! captured impulse response, through the shared zero-latency partitioned
//! `convolver`. The response is resampled to the chain's rate (windowed
//! sinc) and scaled to unit energy at preparation, so `gain_db` 0 means a
//! white-noise input gives about the same wet as dry level. Then predelay,
//! a low and high cut on the wet signal, and `width`.
use super::util::{DelayLine, Smooth};
use super::{ChainError, ImpulseData, Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use crate::convolver::{Convolver, Impulse as Ir, Prepared, MAX_IMPULSE_FRAMES};

pub(crate) const PARAMS: [Param; 6] = [
    Param::new("predelay", "s", 0.0, 0.3, 0.0, 0.1),
    Param::new("gain_db", "dB", -24.0, 24.0, 0.0, 0.02),
    Param::new("low_cut", "Hz", 20.0, 1000.0, 20.0, 0.03),
    Param::new("high_cut", "Hz", 1000.0, 20000.0, 20000.0, 0.03),
    Param::new("width", "", 0.0, 1.0, 1.0, 0.03),
    Param::new("mix", "", 0.0, 1.0, 0.25, 0.03),
];
const MAX_PREDELAY: f64 = 0.3;

/// Windowed-sinc resampling of one channel (preparation only).
pub fn resample(input: &[f32], from: f64, to: f64) -> Vec<f32> {
    if from == to {
        return input.to_vec();
    }
    const ZEROS: f64 = 24.0;
    let ratio = to / from;
    let cutoff = ratio.min(1.0) * 0.97;
    let length = ((input.len() as f64) * ratio).ceil() as usize;
    let half = (ZEROS / cutoff).ceil() as isize;
    let mut out = Vec::with_capacity(length);
    for n in 0..length {
        let t = n as f64 / ratio;
        let centre = t.floor() as isize;
        let mut sum = 0.0;
        for k in centre - half..=centre + half {
            if k < 0 || k as usize >= input.len() {
                continue;
            }
            let x = (t - k as f64) * cutoff;
            let sinc = if x.abs() < 1e-12 {
                1.0
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
            };
            let w = (t - k as f64) / (half as f64 + 1.0);
            let window = if w.abs() >= 1.0 {
                0.0
            } else {
                // Blackman over [-1, 1].
                0.42 + 0.5 * (std::f64::consts::PI * w).cos()
                    + 0.08 * (2.0 * std::f64::consts::PI * w).cos()
            };
            sum += f64::from(input[k as usize]) * sinc * window * cutoff;
        }
        out.push(sum as f32);
    }
    out
}

pub(crate) struct ImpulseReverb {
    rate: f64,
    p: [Smooth; 5],
    convolver: Box<Convolver>,
    pre: [DelayLine; 2],
    low: [Biquad; 2],
    high: [Biquad; 2],
    frames: usize,
    countdown: u32,
    db: super::util::DbGain,
}
impl ImpulseReverb {
    pub fn new(rate: f64, data: &ImpulseData, v: &[f64]) -> Result<Self, ChainError> {
        let mut left = resample(&data.left, data.rate, rate);
        let mut right = data.right.as_ref().map(|r| resample(r, data.rate, rate));
        if left.is_empty() || left.len() > MAX_IMPULSE_FRAMES {
            return Err(ChainError::Impulse(
                "the impulse response is empty or longer than the convolver allows",
            ));
        }
        let mut energy: f64 = left.iter().map(|s| f64::from(*s).powi(2)).sum();
        let channels = if let Some(r) = &right {
            energy += r.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
            2.0
        } else {
            1.0
        };
        let energy = energy / channels;
        if !(energy.is_finite() && energy > 1e-20) {
            return Err(ChainError::Impulse(
                "the impulse response is silent or not finite",
            ));
        }
        let scale = (1.0 / energy.sqrt()) as f32;
        for s in left.iter_mut().chain(right.iter_mut().flatten()) {
            *s *= scale;
        }
        let frames = left.len();
        let ir = Ir::new(rate, left, right, false).map_err(ChainError::Dsp)?;
        let convolver =
            Convolver::new(Prepared::new(ir).map_err(ChainError::Dsp)?).map_err(ChainError::Dsp)?;
        let pre_frames = (MAX_PREDELAY * rate) as usize + 8;
        let mut r = Self {
            rate,
            p: std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing)),
            convolver: Box::new(convolver),
            pre: [DelayLine::new(pre_frames), DelayLine::new(pre_frames)],
            low: [Biquad::new(
                Coefficients::rbj(
                    Kind::Highpass,
                    rate,
                    v[2],
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            high: [Biquad::new(
                Coefficients::rbj(
                    Kind::Lowpass,
                    rate,
                    v[3],
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            frames,
            countdown: 0,
            db: super::util::DbGain::new(),
        };
        r.derive();
        Ok(r)
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    fn derive(&mut self) {
        let low = Coefficients::rbj(
            Kind::Highpass,
            self.rate,
            self.p[2].value,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        let high = Coefficients::rbj(
            Kind::Lowpass,
            self.rate,
            self.p[3].value,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        for f in self.low.iter_mut() {
            f.retune(low);
        }
        for f in self.high.iter_mut() {
            f.retune(high);
        }
    }
    fn control(&mut self) {
        if self.p[2].moving() || self.p[3].moving() {
            self.p[2].advance(CONTROL_FRAMES);
            self.p[3].advance(CONTROL_FRAMES);
            self.derive();
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let predelay = self.p[0].next() * self.rate;
        let mut input = x;
        for (line, (sample, out)) in self.pre.iter_mut().zip(x.iter().zip(input.iter_mut())) {
            line.push(*sample);
            if predelay >= 1.0 {
                *out = line.read(predelay);
            }
        }
        let wet = self.convolver.process(input);
        let gain = self.db.get(self.p[1].next()) as f32;
        let mut y = [0.0f32; 2];
        // The low cut is off at 20 Hz, the high cut at 20 kHz.
        let (low, high) = (self.p[2].value > 20.0, self.p[3].value < 20000.0);
        for ch in 0..2 {
            let mut v = wet[ch];
            if low {
                v = self.low[ch].process(v);
            }
            if high {
                v = self.high[ch].process(v);
            }
            y[ch] = v * gain;
        }
        let width = self.p[4].next() as f32;
        let mid = 0.5 * (y[0] + y[1]);
        let side = 0.5 * (y[0] - y[1]) * width;
        [mid + side, mid - side]
    }
    pub fn tail_frames(&self) -> u64 {
        (self.p[0].target() * self.rate) as u64 + self.frames as u64 + 256
    }
    pub fn reset(&mut self) {
        self.convolver.reset();
        for l in self.pre.iter_mut() {
            l.clear();
        }
        for f in self.low.iter_mut().chain(self.high.iter_mut()) {
            f.reset();
        }
    }
}
