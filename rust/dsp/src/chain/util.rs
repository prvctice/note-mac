//! Small allocation-free pieces the chain blocks share: parameter
//! smoothing, a seeded random source, fractional delay lines, one-pole
//! filters and the "follow the music" activity gate.
use super::Stereo;

/// Per-sample one-pole smoothing toward a target, settling exactly.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Smooth {
    pub value: f64,
    target: f64,
    coefficient: f64,
}
impl Smooth {
    /// Starts at `value` (no glide); `seconds` is the time constant.
    pub fn new(value: f64, rate: f64, seconds: f64) -> Self {
        Self {
            value,
            target: value,
            coefficient: if seconds <= 0.0 {
                1.0
            } else {
                1.0 - (-1.0 / (seconds * rate)).exp()
            },
        }
    }
    pub fn set(&mut self, target: f64) {
        self.target = target;
    }
    pub fn target(&self) -> f64 {
        self.target
    }
    pub fn moving(&self) -> bool {
        self.value != self.target
    }
    #[inline]
    pub fn next(&mut self) -> f64 {
        if self.value != self.target {
            let step = (self.target - self.value) * self.coefficient;
            self.value += step;
            if (self.target - self.value).abs() <= 1e-9 * (1.0 + self.target.abs()) {
                self.value = self.target;
            }
        }
        self.value
    }
    /// Advance `frames` samples at once (control-rate parameters).
    pub fn advance(&mut self, frames: u32) {
        for _ in 0..frames {
            if !self.moving() {
                break;
            }
            self.next();
        }
    }
}

/// Seeded PCG32: deterministic noise and randomness for every block.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rng {
    state: u64,
}
impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut rng = Self {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x853C_49E6_748F_EA9B,
        };
        rng.next_u32();
        rng
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        shifted.rotate_right((old >> 59) as u32)
    }
    /// Uniform in [0, 1).
    #[inline]
    pub fn unit(&mut self) -> f64 {
        f64::from(self.next_u32()) * (1.0 / 4_294_967_296.0)
    }
    /// Uniform in [-1, 1).
    #[inline]
    pub fn bipolar(&mut self) -> f64 {
        self.unit() * 2.0 - 1.0
    }
    /// Approximately normal, unit variance (sum of four uniforms).
    #[inline]
    pub fn gauss(&mut self) -> f64 {
        // Var of U(-1,1) is 1/3; four of them sum to 4/3.
        (self.bipolar() + self.bipolar() + self.bipolar() + self.bipolar())
            * 0.866_025_403_784_438_6
    }
}

/// A random walk smoothed to a slow, band-limited drift in [-1, 1]
/// (tape wow drift, delay wobble). `hz` is its rough bandwidth.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drift {
    rng: Rng,
    target: f64,
    value: f64,
    velocity: f64,
    countdown: u32,
    period: u32,
    coefficient: f64,
}
impl Drift {
    pub fn new(seed: u64, rate: f64, hz: f64) -> Self {
        let period = ((rate / hz.max(0.01)) as u32).max(1);
        Self {
            rng: Rng::new(seed),
            target: 0.0,
            value: 0.0,
            velocity: 0.0,
            countdown: 0,
            period,
            coefficient: 1.0 - (-std::f64::consts::TAU * hz / rate).exp(),
        }
    }
    #[inline]
    pub fn next(&mut self) -> f64 {
        if self.countdown == 0 {
            self.target = self.rng.bipolar();
            self.countdown = self.period;
        }
        self.countdown -= 1;
        // Two cascaded one-poles: smooth, no corners.
        self.velocity += (self.target - self.velocity) * self.coefficient;
        self.value += (self.velocity - self.value) * self.coefficient;
        self.value
    }
}

/// A sine oscillator in phase steps (rate-independent frequency).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lfo {
    phase: f64,
}
impl Lfo {
    pub fn new(phase: f64) -> Self {
        Self {
            phase: phase.rem_euclid(1.0),
        }
    }
    #[inline]
    pub fn next(&mut self, hz: f64, rate: f64) -> f64 {
        let value = (std::f64::consts::TAU * self.phase).sin();
        self.skip(hz, rate);
        value
    }
    /// [`Self::next`]'s step without its value (a resting chain: the phase
    /// moves on exactly as it would).
    #[inline]
    pub fn skip(&mut self, hz: f64, rate: f64) {
        self.phase += hz / rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
    }
}

/// A circular delay line with Hermite fractional reads. Sized at
/// preparation (allocates there only).
#[derive(Clone, Debug)]
pub(crate) struct DelayLine {
    data: Box<[f32]>,
    mask: usize,
    write: usize,
}
impl DelayLine {
    /// Holds at least `frames` of history (plus interpolation margin).
    pub fn new(frames: usize) -> Self {
        let size = (frames + 4).next_power_of_two();
        Self {
            data: vec![0.0; size].into_boxed_slice(),
            mask: size - 1,
            write: 0,
        }
    }
    /// The longest delay a read may ask for.
    pub fn capacity(&self) -> f64 {
        (self.data.len() - 4) as f64
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.data[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }
    /// The sample written `delay` (whole) frames before the last push
    /// (`delay` 0 is the last push).
    #[inline]
    pub fn tap(&self, delay: usize) -> f32 {
        self.data[(self.write + self.mask - delay.min(self.mask)) & self.mask]
    }
    /// Chronological history ending at tap `newest`. A window that straddles
    /// the circular buffer wraps through the ordinary tap path instead.
    #[inline]
    pub(super) fn window<const N: usize>(&self, newest: usize) -> Option<&[f32; N]> {
        let first = self.write.wrapping_sub(newest + N) & self.mask;
        self.data.get(first..first + N)?.try_into().ok()
    }
    /// Fractional read, `delay` >= 1 frames back from the last push.
    #[inline]
    pub fn read(&self, delay: f64) -> f32 {
        let delay = delay.clamp(1.0, self.capacity());
        let whole = delay.floor();
        let t = (delay - whole) as f32;
        let i = whole as usize;
        let x0 = self.tap(i - 1);
        let x1 = self.tap(i);
        let x2 = self.tap(i + 1);
        let x3 = self.tap(i + 2);
        // Hermite (Catmull-Rom) between x1 (t=0) and x2 (t=1).
        let c1 = 0.5 * (x2 - x0);
        let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
        let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
        ((c3 * t + c2) * t + c1) * t + x1
    }
    pub fn clear(&mut self) {
        self.data.fill(0.0);
    }
    /// Whether every sample held is zero (either sign): fed zeros, it then
    /// reads zeros wherever it is read, whatever its write position.
    pub fn is_clear(&self) -> bool {
        self.data.iter().all(|x| *x == 0.0)
    }
}

/// One-pole lowpass (rate-independent corner via the matched exponential).
#[derive(Clone, Copy, Debug)]
pub(crate) struct OnePole {
    a: f64,
    y: f64,
}
impl OnePole {
    pub fn new(hz: f64, rate: f64) -> Self {
        let mut p = Self { a: 0.0, y: 0.0 };
        p.tune(hz, rate);
        p
    }
    pub fn tune(&mut self, hz: f64, rate: f64) {
        self.a = (-std::f64::consts::TAU * hz.clamp(0.01, 0.49 * rate) / rate).exp();
    }
    #[inline]
    pub fn lowpass(&mut self, x: f64) -> f64 {
        self.y = x + (self.y - x) * self.a;
        self.y
    }
    #[inline]
    pub fn highpass(&mut self, x: f64) -> f64 {
        x - self.lowpass(x)
    }
    /// Whether it holds nothing (fed zeros, it stays at zero).
    pub fn is_clear(&self) -> bool {
        self.y == 0.0
    }
    /// Whether, fed zeros, it plays nothing an f32 can hold, ever (see
    /// `Biquad::faint`); [`Self::idle`] keeps its decay.
    pub fn faint(&self) -> bool {
        self.y.abs() < crate::biquad::FAINT
    }
    /// A frame of zeros, as `lowpass` or `highpass` runs it.
    #[inline]
    pub fn idle(&mut self) {
        if self.y != 0.0 {
            self.lowpass(0.0);
        }
    }
}

/// DC blocker: a first-order highpass at `hz`, which can close faster (at
/// `closed_hz`) while its input is known to be silent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DcBlock {
    r: f64,
    open: f64,
    closed: f64,
    x1: f64,
    y1: f64,
}
impl DcBlock {
    pub fn new(rate: f64, hz: f64, closed_hz: f64) -> Self {
        let r = |hz: f64| (-std::f64::consts::TAU * hz / rate).exp();
        Self {
            r: r(hz),
            open: r(hz),
            closed: r(closed_hz),
            x1: 0.0,
            y1: 0.0,
        }
    }
    /// Use the fast corner (`true`) or the normal one.
    #[inline]
    pub fn close(&mut self, closed: bool) {
        self.r = if closed { self.closed } else { self.open };
    }
    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = if y.abs() < 1e-30 { 0.0 } else { y };
        self.y1
    }
    /// Whether a constant input `x` passes as exact zeros and leaves it
    /// as it is: it last heard `x` and its output has died away.
    pub fn holds(&self, x: f64) -> bool {
        self.x1 == x && self.y1 == 0.0
    }
}

/// Follows whether music is playing, so generated noise (hiss, hum,
/// crackle) lives under the music and fades away after it instead of
/// hissing forever on an idle bus. 0..1; opens in 30 ms, holds `hold`
/// seconds after the signal falls under -84 dBFS, then fades over
/// `release` seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Activity {
    level: f64,
    hold: u64,
    held: u64,
    attack: f64,
    release: f64,
}
pub(crate) const ACTIVITY_FLOOR: f32 = 6.3e-5; // -84 dBFS
impl Activity {
    pub fn new(rate: f64, hold: f64, release: f64) -> Self {
        Self {
            level: 0.0,
            hold: (hold * rate) as u64,
            held: u64::MAX,
            attack: 1.0 - (-1.0 / (0.03 * rate)).exp(),
            release: 1.0 - (-1.0 / (release * rate / 4.6)).exp(),
        }
    }
    #[inline]
    pub fn next(&mut self, x: Stereo) -> f64 {
        if x[0].abs().max(x[1].abs()) > ACTIVITY_FLOOR {
            self.held = 0;
        } else {
            // u64::MAX means "never active" and stays there.
            self.held = self.held.saturating_add(1);
        }
        let open = self.held <= self.hold;
        let target = if open { 1.0 } else { 0.0 };
        let coefficient = if open { self.attack } else { self.release };
        self.level += (target - self.level) * coefficient;
        // -60 dB under the noise's own level: it is gone.
        if self.level < 1e-3 && !open {
            self.level = 0.0;
        }
        self.level
    }
    /// Whether the gate is shut and stays shut while its input is silent.
    pub fn is_shut(&self) -> bool {
        self.level == 0.0 && self.held > self.hold
    }
    /// Stop holding open after the sound: from now the gate closes as soon
    /// as its input is silent and fades over `release` seconds (a source
    /// leaving the mix).
    pub fn release_now(&mut self, rate: f64, release: f64) {
        self.hold = 0;
        self.release = 1.0 - (-1.0 / (release * rate / 4.6)).exp();
    }
    /// Frames after the last sound until the gate is shut.
    pub fn tail_frames(&self, rate: f64, release: f64) -> u64 {
        self.hold + (release * rate * 1.6) as u64
    }
}

#[inline]
pub(crate) fn db_to_gain(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}
/// [`db_to_gain`] remembered for the last level asked: a level that holds
/// still (a settled parameter, nearly always) costs a compare, not a
/// `powf`. The same function of the same value: bit for bit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DbGain {
    db: u64,
    gain: f64,
}
impl DbGain {
    /// Nothing remembered yet (a NaN's bits, which no level has).
    pub const fn new() -> Self {
        Self { db: u64::MAX, gain: 0.0 }
    }
    #[inline]
    pub fn get(&mut self, db: f64) -> f64 {
        if db.to_bits() != self.db {
            self.db = db.to_bits();
            self.gain = db_to_gain(db);
        }
        self.gain
    }
}
/// `f(x)` remembered for the last `x` asked (any pure function of one
/// value: the same value gives the same bits).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Memo<T: Copy> {
    x: u64,
    y: T,
}
impl<T: Copy> Memo<T> {
    pub const fn new(y: T) -> Self {
        Self { x: u64::MAX, y }
    }
    #[inline]
    pub fn get(&mut self, x: f64, f: impl FnOnce(f64) -> T) -> T {
        if x.to_bits() != self.x {
            self.x = x.to_bits();
            self.y = f(x);
        }
        self.y
    }
}
#[inline]
pub(crate) fn gain_to_db(gain: f64) -> f64 {
    20.0 * gain.max(1e-12).log10()
}
#[inline]
pub(crate) fn flush(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-30 {
        x
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A level that glides, settles, jumps and holds, with signed zeros.
    fn levels() -> Vec<f64> {
        let mut s = Smooth::new(-6.0, 48000.0, 0.02);
        let mut out = Vec::new();
        for (i, target) in [-6.0, 3.5, 0.0, -0.0, -120.0, 12.0].into_iter().enumerate() {
            s.set(target);
            // Long enough for each glide to settle (to 1e-9) and hold.
            for _ in 0..(40_000 + 300 * i) {
                out.push(s.next());
            }
        }
        out
    }
    #[test]
    fn a_remembered_gain_is_the_gain_bit_for_bit() {
        let mut memo = DbGain::new();
        let mut angle = Memo::new((0.0, 1.0));
        for db in levels() {
            assert_eq!(memo.get(db).to_bits(), db_to_gain(db).to_bits(), "{db}");
            let mix = (db + 120.0) / 132.0;
            let (s, c) = angle.get(mix, |m| (m * std::f64::consts::FRAC_PI_2).sin_cos());
            let (ws, wc) = (mix * std::f64::consts::FRAC_PI_2).sin_cos();
            assert_eq!((s.to_bits(), c.to_bits()), (ws.to_bits(), wc.to_bits()));
        }
    }
    /// The work bound: a settled level costs no `powf` per frame, only
    /// one per value it takes.
    #[test]
    fn a_settled_level_is_converted_once() {
        let mut memo = Memo::new(0.0);
        let mut calls = 0;
        let values = levels();
        let distinct = values.windows(2).filter(|w| w[0].to_bits() != w[1].to_bits()).count() + 1;
        for db in &values {
            memo.get(*db, |d| {
                calls += 1;
                db_to_gain(d)
            });
        }
        assert_eq!(calls, distinct);
        assert!(calls < values.len() / 2, "{calls} conversions for {} frames", values.len());
    }
}
