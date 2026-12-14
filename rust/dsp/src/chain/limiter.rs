//! `limiter`: a look-ahead true-peak limiter, the last safety on a bus.
//!
//! The detector estimates the continuous signal's peak between each pair
//! of samples (4x polyphase windowed-sinc interpolation, 32 taps per
//! phase, the way a true-peak meter reads it) and asks for the gain that
//! keeps it at `ceiling_db`. That request is held over the look-ahead
//! window (a sliding minimum), released upward with the `release` time
//! constant and averaged over the look-ahead (a box filter), so the gain
//! is already down when a peak leaves the delay line and every gain change
//! is a ramp at least `LOOKAHEAD_SECONDS` long: no clicks, no overshoot.
//! Stereo-linked. Below the ceiling the gain is exactly 1, so the block is
//! a pure delay of [`Limiter::latency`] frames.
use super::util::{db_to_gain, gain_to_db, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};

pub(crate) const PARAMS: [Param; 4] = [
    Param::new("ceiling_db", "dBTP", -24.0, 0.0, -1.0, 0.02),
    Param::new("release", "s", 0.005, 1.0, 0.08, 0.02),
    // Gain into the limiter (the rack's Limiter "Push"): at 0 dB nothing
    // is multiplied, so a limiter without it is bit for bit as before.
    Param::new("push_db", "dB", 0.0, 24.0, 0.0, 0.02),
    Param::MIX,
];
/// How far ahead the limiter looks (its gain ramps are this long).
pub const LOOKAHEAD_SECONDS: f64 = 0.0015;
/// Interpolation taps per phase; the estimate sits between the middle two.
const TAPS: usize = 32;
const PHASES: usize = 4;
/// The detector's own delay: its estimate at frame n covers samples
/// n - TAPS/2 and n - TAPS/2 + 1.
const DETECTOR_DELAY: usize = TAPS / 2;
/// Head-room under the ceiling for the interpolator's own error.
const MARGIN_DB: f64 = 0.05;

/// The interpolation kernels for the phases between two samples.
fn kernels() -> [[f32; TAPS]; PHASES - 1] {
    let half = TAPS as f64 / 2.0;
    std::array::from_fn(|p| {
        let phase = (p + 1) as f64 / PHASES as f64;
        let mut k = [0.0f64; TAPS];
        for (t, value) in k.iter_mut().enumerate() {
            let x = t as f64 - (half - 1.0) - phase;
            let sinc = (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x);
            let window = 0.5 + 0.5 * (std::f64::consts::PI * x / (half + 1.0)).cos();
            *value = sinc * window;
        }
        // Unity at DC, so a constant reads as itself.
        let sum: f64 = k.iter().sum();
        k.map(|v| (v / sum) as f32)
    })
}

/// Sliding minimum over the last `width` values (a monotonic queue in a
/// fixed ring).
struct MinWindow {
    values: Box<[f64]>,
    frames: Box<[u64]>,
    head: usize,
    len: usize,
    width: u64,
}
impl MinWindow {
    fn new(width: usize) -> Self {
        Self {
            values: vec![1.0; width + 1].into_boxed_slice(),
            frames: vec![0; width + 1].into_boxed_slice(),
            head: 0,
            len: 0,
            width: width as u64,
        }
    }
    #[inline]
    fn push(&mut self, frame: u64, value: f64) -> f64 {
        let cap = self.values.len();
        while self.len > 0 {
            let back = (self.head + self.len - 1) % cap;
            if self.values[back] >= value {
                self.len -= 1;
            } else {
                break;
            }
        }
        let at = (self.head + self.len) % cap;
        self.values[at] = value;
        self.frames[at] = frame;
        self.len += 1;
        while self.frames[self.head] + self.width <= frame {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.values[self.head]
    }
    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

pub(crate) struct Limiter {
    rate: f64,
    ceiling: Smooth,
    release: Smooth,
    push: Smooth,
    /// Linear `push_db` (exactly 1 at 0 dB: the input is not touched).
    push_gain: f32,
    ceiling_gain: f64,
    release_coefficient: f64,
    kernels: [[f32; TAPS]; PHASES - 1],
    /// The last TAPS samples per channel, written twice so the window is
    /// one contiguous slice (`history[ch][at..at + TAPS]`, oldest first).
    history: [[f32; 2 * TAPS]; 2],
    at: usize,
    hold: MinWindow,
    smoothed: f64,
    boxcar: Box<[f64]>,
    box_at: usize,
    box_sum: f64,
    delay: Box<[Stereo]>,
    delay_at: usize,
    frame: u64,
    gain: f64,
    countdown: u32,
}
/// Look-ahead frames for `seconds` at `rate`.
fn lookahead_frames(rate: f64, seconds: f64) -> usize {
    ((seconds * rate).ceil() as usize).max(1)
}
/// The latency of a limiter at `rate` looking `seconds` ahead
/// ([`Limiter::latency`], without building one).
pub(crate) fn latency_frames(rate: f64, seconds: f64) -> usize {
    lookahead_frames(rate, seconds) + DETECTOR_DELAY - 1
}
impl Limiter {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        Self::with_lookahead(rate, v, LOOKAHEAD_SECONDS)
    }
    /// [`Self::new`] looking `seconds` ahead (its gain ramps are that long).
    pub fn with_lookahead(rate: f64, v: &[f64], seconds: f64) -> Self {
        let lookahead = lookahead_frames(rate, seconds);
        let mut limiter = Self {
            rate,
            ceiling: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            release: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            push: Smooth::new(v.get(2).copied().unwrap_or(0.0), rate, PARAMS[2].smoothing),
            push_gain: 1.0,
            ceiling_gain: 1.0,
            release_coefficient: 0.0,
            kernels: kernels(),
            history: [[0.0; 2 * TAPS]; 2],
            at: 0,
            hold: MinWindow::new(lookahead + 1),
            smoothed: 1.0,
            boxcar: vec![1.0; lookahead].into_boxed_slice(),
            box_at: 0,
            box_sum: lookahead as f64,
            delay: vec![[0.0; 2]; lookahead + DETECTOR_DELAY - 1].into_boxed_slice(),
            delay_at: 0,
            frame: 0,
            gain: 1.0,
            countdown: 0,
        };
        limiter.derive();
        limiter
    }
    /// Frames the output is delayed (look-ahead plus the detector's own).
    pub fn latency(&self) -> usize {
        self.delay.len()
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.ceiling.set(value),
            1 => self.release.set(value),
            2 => self.push.set(value),
            _ => {}
        }
    }
    /// Current gain reduction in dB (<= 0).
    pub fn reduction(&self) -> f64 {
        gain_to_db(self.gain).min(0.0)
    }
    fn derive(&mut self) {
        self.ceiling_gain = db_to_gain(self.ceiling.value - MARGIN_DB);
        self.release_coefficient = (-1.0 / (self.release.value.max(1e-5) * self.rate)).exp();
        self.push_gain = if self.push.value == 0.0 {
            1.0
        } else {
            db_to_gain(self.push.value) as f32
        };
    }
    fn control(&mut self) {
        if self.ceiling.moving() || self.release.moving() || self.push.moving() {
            self.ceiling.advance(CONTROL_FRAMES);
            self.release.advance(CONTROL_FRAMES);
            self.push.advance(CONTROL_FRAMES);
            self.derive();
        }
    }
    /// The estimated true peak of the stretch between the middle two
    /// samples of the history (both channels).
    #[inline]
    fn peak(&self) -> f32 {
        let mut peak = 0.0f32;
        for history in &self.history {
            let window: &[f32; TAPS] = history[self.at..self.at + TAPS].try_into().unwrap();
            peak = peak
                .max(window[TAPS / 2 - 1].abs())
                .max(window[TAPS / 2].abs());
            for k in &self.kernels {
                let mut sum = [0.0f32; 4];
                for (w, c) in window.as_chunks::<4>().0.iter().zip(k.as_chunks::<4>().0) {
                    for i in 0..4 {
                        sum[i] += w[i] * c[i];
                    }
                }
                peak = peak.max((sum[0] + sum[1] + sum[2] + sum[3]).abs());
            }
        }
        peak
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let x = if self.push_gain == 1.0 {
            x
        } else {
            [x[0] * self.push_gain, x[1] * self.push_gain]
        };
        for (history, v) in self.history.iter_mut().zip(x) {
            history[self.at] = v;
            history[self.at + TAPS] = v;
        }
        self.at = (self.at + 1) % TAPS;
        let peak = f64::from(self.peak());
        let request = if peak > self.ceiling_gain {
            self.ceiling_gain / peak
        } else {
            1.0
        };
        let held = self.hold.push(self.frame, request);
        self.frame += 1;
        self.smoothed = if held < self.smoothed {
            held
        } else {
            held + (self.smoothed - held) * self.release_coefficient
        };
        if self.smoothed > 1.0 - 1e-12 {
            self.smoothed = 1.0;
        }
        // Box average over the look-ahead: exact sums each lap, so the
        // running sum never drifts.
        self.box_sum += self.smoothed - self.boxcar[self.box_at];
        self.boxcar[self.box_at] = self.smoothed;
        self.box_at += 1;
        if self.box_at == self.boxcar.len() {
            self.box_at = 0;
            self.box_sum = self.boxcar.iter().sum();
        }
        self.gain = (self.box_sum / self.boxcar.len() as f64).min(1.0);
        let out = self.delay[self.delay_at];
        self.delay[self.delay_at] = x;
        self.delay_at = (self.delay_at + 1) % self.delay.len();
        if self.gain >= 1.0 {
            out
        } else {
            let g = self.gain as f32;
            [out[0] * g, out[1] * g]
        }
    }
    pub fn reset(&mut self) {
        self.history = [[0.0; 2 * TAPS]; 2];
        self.at = 0;
        self.hold.clear();
        self.smoothed = 1.0;
        self.boxcar.fill(1.0);
        self.box_at = 0;
        self.box_sum = self.boxcar.len() as f64;
        self.delay.fill([0.0; 2]);
        self.delay_at = 0;
        self.gain = 1.0;
    }
    /// The gain applied to the frame [`Self::process`] last returned (1
    /// below the ceiling).
    pub fn gain(&self) -> f64 {
        self.gain
    }
}
