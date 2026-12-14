//! Stereo bus compressor following Chromium's Web Audio dynamics compressor.
//! Fixed lookahead storage is prepared before rendering. One detector
//! links both channels; envelopes advance in 32-frame divisions, parameters in
//! 128-frame quanta, independently of the host's buffer/chunk sizes.
//! Reference and redistribution notice: ../licenses/chromium-compressor.txt.
use crate::Error;
use std::f32::consts::FRAC_PI_2;

const DELAY: usize = 1024;
const Z1: f32 = 0.09;
const Z2: f32 = 0.16;
const Z3: f32 = 0.42;
const Z4: f32 = 0.98;
// Retain the published C++ float literals for reference comparison.
#[allow(clippy::excessive_precision)]
const A: f32 = 0.9999999999999998_f32 * Z1 + 1.8432219684323923e-16_f32 * Z2
    - 1.9373394351676423e-16_f32 * Z3
    + 8.824516011816245e-18_f32 * Z4;
// Retain the published C++ float literals for reference comparison.
#[allow(clippy::excessive_precision)]
const B: f32 = -1.5788320352845888_f32 * Z1 + 2.3305837032074286_f32 * Z2
    - 0.9141194204840429_f32 * Z3
    + 0.1623677525612032_f32 * Z4;
// Retain the published C++ float literals for reference comparison.
#[allow(clippy::excessive_precision)]
const C: f32 = 0.5334142869106424_f32 * Z1 - 1.272736789213631_f32 * Z2
    + 0.9258856042207512_f32 * Z3
    - 0.18656310191776226_f32 * Z4;
// Retain the published C++ float literals for reference comparison.
#[allow(clippy::excessive_precision)]
const D: f32 = 0.08783463138207234_f32 * Z1 - 0.1694162967925622_f32 * Z2
    + 0.08588057951595272_f32 * Z3
    - 0.00429891410546283_f32 * Z4;
// Retain the published C++ float literals for reference comparison.
#[allow(clippy::excessive_precision)]
const E: f32 = -0.042416883008123074_f32 * Z1 + 0.1115693827987602_f32 * Z2
    - 0.09764676325265872_f32 * Z3
    + 0.028494263462021576_f32 * Z4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameters {
    pub threshold: f32,
    pub knee: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            threshold: -24.0,
            knee: 30.0,
            ratio: 12.0,
            attack: 0.003,
            release: 0.25,
        }
    }
}
impl Parameters {
    pub const SUITE: Self = Self {
        threshold: -14.0,
        knee: 12.0,
        ratio: 2.0,
        attack: 0.025,
        release: 0.2,
    };
    pub const RHODES: Self = Self {
        threshold: -12.0,
        knee: 12.0,
        ratio: 4.0,
        attack: 0.001,
        release: 0.15,
    };
    pub fn valid(self) -> bool {
        [
            (-100.0..=0.0).contains(&self.threshold),
            (0.0..=40.0).contains(&self.knee),
            (1.0..=20.0).contains(&self.ratio),
            (0.0..=1.0).contains(&self.attack),
            (0.0..=1.0).contains(&self.release),
        ]
        .into_iter()
        .all(|valid| valid)
    }
}
fn db(linear: f32) -> f32 {
    20.0 * libm::log10f(linear)
}
// Chromium's fdlibm float wrappers evaluate in double precision, then round.
fn pow(x: f32, y: f32) -> f32 {
    libm::pow(f64::from(x), f64::from(y)) as f32
}
fn linear(decibels: f32) -> f32 {
    libm::powf(10.0, 0.05 * decibels)
}
fn finite(x: f32, fallback: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        fallback
    }
}
fn flush(x: f32) -> f32 {
    if x.is_subnormal() {
        0.0
    } else {
        x
    }
}

#[derive(Clone, Copy)]
struct Curve {
    threshold: f32,
    linear_threshold: f32,
    knee: f32,
    ratio: f32,
    knee_threshold: f32,
    db_knee_threshold: f32,
    db_yknee_threshold: f32,
    k: f32,
}
impl Curve {
    fn new(p: Parameters) -> Self {
        let mut curve = Self {
            threshold: p.threshold,
            linear_threshold: linear(p.threshold),
            knee: p.knee,
            ratio: p.ratio,
            knee_threshold: 0.0,
            db_knee_threshold: 0.0,
            db_yknee_threshold: 0.0,
            k: 0.0,
        };
        curve.k = curve.k_at_slope(1.0 / p.ratio);
        curve.db_knee_threshold = p.threshold + p.knee;
        curve.knee_threshold = linear(curve.db_knee_threshold);
        curve.db_yknee_threshold = db(curve.knee_curve(curve.knee_threshold, curve.k));
        curve
    }
    fn knee_curve(self, x: f32, k: f32) -> f32 {
        if x < self.linear_threshold {
            x
        } else {
            self.linear_threshold
                + (1.0 - libm::exp(f64::from(-k * (x - self.linear_threshold))) as f32) / k
        }
    }
    fn saturate(self, x: f32) -> f32 {
        if x < self.knee_threshold {
            self.knee_curve(x, self.k)
        } else {
            linear(self.db_yknee_threshold + (1.0 / self.ratio) * (db(x) - self.db_knee_threshold))
        }
    }
    fn k_at_slope(self, desired: f32) -> f32 {
        let db_x = self.threshold + self.knee;
        let x = linear(db_x);
        let x2 = (f64::from(x) * 1.001) as f32;
        let db_x2 = db(x2);
        let (mut minimum, mut maximum, mut k) = (0.1, 10000.0, 5.0);
        for _ in 0..15 {
            let slope = if x < self.linear_threshold {
                1.0
            } else {
                (db(self.knee_curve(x2, k)) - db(self.knee_curve(x, k))) / (db_x2 - db_x)
            };
            if slope < desired {
                maximum = k;
            } else {
                minimum = k;
            }
            k = libm::sqrtf(minimum * maximum);
        }
        k
    }
}

pub struct Compressor {
    rate: f32,
    parameters: Parameters,
    pending: Option<Parameters>,
    curve: Curve,
    post_gain: f32,
    delay: [[f32; DELAY]; 2],
    read: usize,
    write: usize,
    latency: usize,
    frame: u64,
    detector: f32,
    gain: f32,
    desired: f32,
    envelope_rate: f32,
    max_attack_diff: f32,
    meter: f32,
    meter_release: f32,
    reported_reduction: f32,
    /// The gain last warped (its bits) and its warped value and dB: a gain
    /// at rest (no reduction, nearly always) is warped once, not per frame.
    warped_for: u32,
    warped: f32,
    warped_db: f32,
}
impl Compressor {
    pub fn new(rate: f64, parameters: Parameters) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) || !parameters.valid() {
            return Err(Error::InvalidParameter);
        }
        let rate = rate as f32;
        let curve = Curve::new(parameters);
        let latency = ((0.006_f32 * rate) as usize).min(DELAY - 1);
        Ok(Self {
            rate,
            parameters,
            pending: None,
            curve,
            post_gain: pow(1.0 / curve.saturate(1.0), 0.6),
            delay: [[0.0; DELAY]; 2],
            read: 0,
            write: latency,
            latency,
            frame: 0,
            detector: 0.0,
            gain: 1.0,
            desired: 0.0,
            envelope_rate: 0.0,
            max_attack_diff: -1.0,
            meter: 1.0,
            meter_release: (1.0 - libm::exp(-1.0 / (f64::from(0.325_f32) * f64::from(rate))))
                as f32,
            reported_reduction: 0.0,
            warped_for: u32::MAX,
            warped: 0.0,
            warped_db: 0.0,
        })
    }
    /// k-rate settings take effect at the next 128-frame boundary. Invalid
    /// settings leave both active and queued parameters unchanged.
    pub fn set_parameters(&mut self, parameters: Parameters) -> Result<(), Error> {
        if !parameters.valid() {
            return Err(Error::InvalidParameter);
        }
        self.pending = Some(parameters);
        Ok(())
    }
    pub fn latency_frames(&self) -> usize {
        self.latency
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn reduction(&self) -> f32 {
        self.reported_reduction
    }
    /// Start over with `parameters` exactly as [`Self::new`] at this rate
    /// would, in place: no temporary of this (look-ahead sized) value is
    /// built on the caller's stack, so a callback can reconfigure a bus.
    /// Invalid parameters change nothing. Allocation-free.
    pub fn configure(&mut self, parameters: Parameters) -> Result<(), Error> {
        if !parameters.valid() {
            return Err(Error::InvalidParameter);
        }
        self.curve = Curve::new(parameters);
        self.post_gain = pow(1.0 / self.curve.saturate(1.0), 0.6);
        self.parameters = parameters;
        self.reset();
        Ok(())
    }
    /// Settle the envelopes as a long silence would (no gain reduction),
    /// keeping the look-ahead contents: a compressor that has not been
    /// running joins a sounding bus without first pulling the gain down.
    pub fn warm(&mut self) {
        self.detector = 1.0;
        self.desired = 1.0;
        self.gain = 1.0;
        self.max_attack_diff = -1.0;
        self.meter = 0.0;
        self.reported_reduction = 0.0;
    }
    pub fn reset(&mut self) {
        for line in self.delay.iter_mut() {
            line.fill(0.0);
        }
        self.read = 0;
        self.write = self.latency;
        self.frame = 0;
        self.detector = 0.0;
        self.gain = 1.0;
        self.desired = 0.0;
        self.envelope_rate = 0.0;
        self.max_attack_diff = -1.0;
        self.meter = 1.0;
        self.reported_reduction = 0.0;
        self.pending = None;
    }
    fn division(&mut self) {
        self.detector = finite(self.detector, 1.0);
        self.desired = (libm::asin(f64::from(self.detector)) as f32) / FRAC_PI_2;
        let releasing = self.desired > self.gain;
        let diff = if self.desired == 0.0 {
            if releasing {
                -1.0
            } else {
                1.0
            }
        } else {
            db(self.gain / self.desired)
        };
        self.envelope_rate = if releasing {
            self.max_attack_diff = -1.0;
            let x = 0.25 * (finite(diff, -1.0).clamp(-12.0, 0.0) + 12.0);
            let x2 = x * x;
            let x3 = x2 * x;
            let x4 = x2 * x2;
            let release = self.rate * self.parameters.release;
            let frames = release * A
                + release * B * x
                + release * C * x2
                + release * D * x3
                + release * E * x4;
            linear(5.0 / frames)
        } else {
            self.max_attack_diff = self.max_attack_diff.max(finite(diff, 1.0));
            let x = 0.25 / self.max_attack_diff.max(0.5);
            1.0 - pow(x, 1.0 / (self.parameters.attack.max(0.001) * self.rate))
        };
    }
    /// Finite stereo input. Mono sources must be duplicated before this bus,
    /// as Web Audio's speaker upmix does. No allocation, locks or I/O occur.
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if self.frame.is_multiple_of(128) {
            if let Some(p) = self.pending.take() {
                if p.threshold != self.parameters.threshold
                    || p.knee != self.parameters.knee
                    || p.ratio != self.parameters.ratio
                {
                    self.curve = Curve::new(p);
                    self.post_gain = pow(1.0 / self.curve.saturate(1.0), 0.6);
                }
                self.parameters = p;
            }
        }
        if self.frame.is_multiple_of(32) {
            self.division();
        }
        self.delay[0][self.write] = input[0];
        self.delay[1][self.write] = input[1];
        let magnitude = input[0].abs().max(input[1].abs());
        let attenuation = if magnitude <= 0.0001 {
            1.0
        } else {
            self.curve.saturate(magnitude) / magnitude
        };
        let rate = if attenuation > self.detector {
            linear((-db(attenuation)).max(2.0) / (0.0025 * self.rate)) - 1.0
        } else {
            1.0
        };
        self.detector = finite(
            (self.detector + (attenuation - self.detector) * rate).min(1.0),
            1.0,
        );
        if self.envelope_rate < 1.0 {
            self.gain += (self.desired - self.gain) * self.envelope_rate;
        } else {
            self.gain = (self.gain * self.envelope_rate).min(1.0);
        }
        if self.gain.to_bits() != self.warped_for {
            self.warped_for = self.gain.to_bits();
            self.warped = libm::sin(f64::from(FRAC_PI_2 * self.gain)) as f32;
            self.warped_db = db(self.warped);
        }
        let warped = self.warped;
        let total = self.post_gain * warped;
        let reduction = self.warped_db;
        if reduction < self.meter {
            self.meter = reduction;
        } else {
            self.meter += (reduction - self.meter) * self.meter_release;
        }
        let output = [
            flush(self.delay[0][self.read] * total),
            flush(self.delay[1][self.read] * total),
        ];
        self.read = (self.read + 1) & (DELAY - 1);
        self.write = (self.write + 1) & (DELAY - 1);
        self.frame += 1;
        if self.frame.is_multiple_of(32) {
            self.detector = flush(self.detector);
            self.gain = flush(self.gain);
        }
        if self.frame.is_multiple_of(128) {
            self.reported_reduction = self.meter;
        }
        output
    }
}

#[cfg(test)]
#[path = "compressor_tests.rs"]
mod tests;
