//! `chorus` and `ensemble`, plus the two simple stereo blocks `width` and
//! `gain` (`trim`).
//!
//! The chorus runs one modulated voice per channel, the right a quarter
//! cycle behind the left (times `spread`). The ensemble is the string
//! machine's three voices per channel at 120° apart (the right `spread`
//! sixths of a cycle behind the left), each with a fast 6.1 Hz shimmer at
//! a fifth of the depth on top of the slow sweep. `spread` is live: the
//! right channel's phase offset follows it every sample.
//!
//! The wet signal is high-passed at [`WET_HIGHPASS_HZ`] (24 dB/octave,
//! Linkwitz-Riley: the ensemble's voices sum coherently in the bass), so
//! a chorus blended with its dry signal leaves the bass whole instead of
//! combing it, and the bass never builds up in the feedback loop. `mix` 1
//! is the wet signal alone, so it has no bass: blend below 1.
//!
//! `feedback` returns the voices' average (the ensemble's three voices sum
//! to their average, not to their equal-power level, before feeding back),
//! so the loop gain never exceeds |`feedback`| <= 0.6 and the loop is
//! stable at every setting.
use super::util::{DelayLine, Smooth};
use super::{ChorusMode, Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use std::f64::consts::TAU;

/// The wet signal's high-pass corner (two Butterworth sections, -6 dB).
pub const WET_HIGHPASS_HZ: f64 = 180.0;
/// The ensemble's fast shimmer rate.
const SHIMMER_HZ: f64 = 6.1;

pub(crate) const CHORUS: [Param; 6] = [
    Param::new("rate", "Hz", 0.05, 8.0, 0.6, 0.05),
    Param::new("depth", "ms", 0.0, 10.0, 2.5, 0.05),
    Param::new("delay", "ms", 1.0, 30.0, 8.0, 0.2),
    Param::new("spread", "", 0.0, 1.0, 1.0, 0.05),
    Param::new("feedback", "", -0.6, 0.6, 0.0, 0.03),
    Param::new("mix", "", 0.0, 1.0, 0.5, 0.03),
];
pub(crate) const WIDTH: [Param; 3] = [
    Param::new("width", "", 0.0, 2.0, 1.0, 0.03),
    Param::new("bass_mono", "Hz", 0.0, 500.0, 0.0, 0.05),
    Param::MIX,
];
pub(crate) const GAIN: [Param; 3] = [
    Param::new("gain_db", "dB", -60.0, 24.0, 0.0, 0.02),
    Param::new("pan", "", -1.0, 1.0, 0.0, 0.03),
    Param::MIX,
];

pub(crate) struct Chorus {
    rate: f64,
    mode: ChorusMode,
    p: [Smooth; 5],
    lines: [DelayLine; 2],
    reader: super::sinc::Reader,
    /// The slow sweep's and the shimmer's phases (cycles, 0..1); each
    /// voice and channel reads them at its own offset.
    sweep: f64,
    shimmer: f64,
    highpass: [[Biquad; 2]; 2],
    feedback: [f64; 2],
}
#[inline]
fn sine(cycles: f64) -> f64 {
    (TAU * cycles).sin()
}
fn wet_highpass(rate: f64) -> Biquad {
    Biquad::new(
        Coefficients::rbj(
            Kind::Highpass,
            rate,
            WET_HIGHPASS_HZ,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap(),
    )
}
impl Chorus {
    pub fn new(rate: f64, mode: ChorusMode, v: &[f64], rack: bool) -> Self {
        let frames = ((30.0 + 10.0 * 1.3) / 1000.0 * rate) as usize + 8;
        Self {
            rate,
            mode,
            p: std::array::from_fn(|i| Smooth::new(v[i], rate, CHORUS[i].smoothing)),
            lines: [DelayLine::new(frames), DelayLine::new(frames)],
            reader: super::sinc::Reader::new(rate, rack),
            sweep: 0.0,
            shimmer: 0.0,
            highpass: [[wet_highpass(rate); 2]; 2],
            feedback: [0.0; 2],
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        let rate = self.rate;
        let hz = self.p[0].next();
        let depth = self.p[1].next() / 1000.0 * rate;
        let delay = self.p[2].next() / 1000.0 * rate;
        let spread = self.p[3].next();
        let feedback = self.p[4].next();
        let (sweep, shimmer) = (self.sweep, self.shimmer);
        self.sweep = (sweep + hz / rate).fract();
        self.shimmer = (shimmer + SHIMMER_HZ / rate).fract();
        let mut y = [0.0f32; 2];
        for ch in 0..2 {
            let c = ch as f64;
            self.lines[ch].push((f64::from(x[ch]) + self.feedback[ch] * feedback) as f32);
            // The voices' average feeds back; the output carries the
            // ensemble's three voices at equal power (sqrt 3 times their
            // average), since their sweeps decorrelate them.
            let (average, level) = match self.mode {
                ChorusMode::Chorus => {
                    let m = sine(sweep + 0.25 * c * spread);
                    let v = f64::from(self.reader.read(&self.lines[ch], delay + depth * 0.5 * (1.0 + m)));
                    (v, 1.0)
                }
                ChorusMode::Ensemble => {
                    let mut sum = 0.0;
                    for k in 0..3 {
                        let voice = k as f64 / 3.0;
                        let slow = sine(sweep + voice + c * spread / 6.0);
                        // The shimmer runs the other way round the stereo
                        // field: the left takes the right's offset.
                        let fast = sine(shimmer + voice + (1.0 - c) * spread / 6.0);
                        let d = delay + depth * 0.5 * (1.0 + slow) + depth * 0.1 * (1.0 + fast);
                        sum += f64::from(self.reader.read(&self.lines[ch], d));
                    }
                    (sum / 3.0, 3.0_f64.sqrt())
                }
            };
            let first = self.highpass[ch][0].process(average as f32);
            let wet = f64::from(self.highpass[ch][1].process(first));
            self.feedback[ch] = wet;
            y[ch] = (wet * level) as f32;
        }
        y
    }
    /// Whether, fed exact silence, the chorus plays exact zeros from here
    /// on and only its sweeps move ([`Self::idle`]): nothing in its lines,
    /// its wet high-pass or its feedback.
    pub fn rests(&self) -> bool {
        self.feedback == [0.0; 2]
            && self.highpass.iter().flatten().all(Biquad::faint)
            && self.lines.iter().all(DelayLine::is_clear)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the
    /// parameters' glides and the sweeps' phases move as `process` moves
    /// them.
    #[inline]
    pub fn idle(&mut self) {
        let rate = self.rate;
        let hz = self.p[0].next();
        for p in &mut self.p[1..] {
            p.next();
        }
        self.sweep = (self.sweep + hz / rate).fract();
        self.shimmer = (self.shimmer + SHIMMER_HZ / rate).fract();
        for f in self.highpass.iter_mut().flatten() {
            f.idle();
        }
    }
    pub fn tail_frames(&self) -> u64 {
        // The furthest read is delay + depth (+ 20% shimmer on ensemble).
        // Bound the entire glide, including negative feedback and its return
        // one frame later. The wet high-pass adds a few ms per pass.
        let upper = |p: Smooth| p.value.max(p.target());
        let depth = match self.mode {
            ChorusMode::Chorus => 1.0,
            ChorusMode::Ensemble => 1.2,
        };
        let sweep_ms = upper(self.p[2]) + depth * upper(self.p[1]);
        let feedback = self.p[4].value.abs().max(self.p[4].target().abs());
        let passes = if feedback <= 1e-7 {
            1.0
        } else {
            (-7.0 / feedback.log10()).ceil()
        };
        // -140 dB through the loop, including the interpolator's ten older
        // samples. Allow the 180 Hz wet filters to finish their own decay.
        let period = (sweep_ms + 4.0) * 0.001 * self.rate + 11.0;
        (period * passes + 0.025 * self.rate).ceil() as u64
    }

    pub fn reset(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        for f in self.highpass.iter_mut().flatten() {
            f.reset();
        }
        self.feedback = [0.0; 2];
    }
}

/// `width`: mid/side; side times `width` (0 mono, 1 unchanged, 2 twice as
/// wide), with the side high-passed at `bass_mono` (24 dB/octave) so the
/// lows stay centred.
pub(crate) struct Width {
    rate: f64,
    width: Smooth,
    bass: Smooth,
    high: [Biquad; 2],
    countdown: u32,
}
impl Width {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let mut w = Self {
            rate,
            width: Smooth::new(v[0], rate, WIDTH[0].smoothing),
            bass: Smooth::new(v[1], rate, WIDTH[1].smoothing),
            high: [Biquad::new(
                Coefficients::rbj(
                    Kind::Highpass,
                    rate,
                    20.0,
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            countdown: 0,
        };
        w.retune();
        w
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.width.set(value),
            1 => self.bass.set(value),
            _ => {}
        }
    }
    fn retune(&mut self) {
        let hz = self.bass.value.max(1.0);
        let a = Coefficients::rbj(Kind::Highpass, self.rate, hz, 0.5412, 0.0).unwrap();
        let b = Coefficients::rbj(Kind::Highpass, self.rate, hz, 1.3066, 0.0).unwrap();
        self.high = [Biquad::new(a), Biquad::new(b)].map(|mut f| {
            f.reset();
            f
        });
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            if self.bass.moving() {
                self.bass.advance(CONTROL_FRAMES);
                let hz = self.bass.value.max(1.0);
                self.high[0]
                    .retune(Coefficients::rbj(Kind::Highpass, self.rate, hz, 0.5412, 0.0).unwrap());
                self.high[1]
                    .retune(Coefficients::rbj(Kind::Highpass, self.rate, hz, 1.3066, 0.0).unwrap());
            }
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let width = self.width.next() as f32;
        let mid = 0.5 * (x[0] + x[1]);
        let mut side = 0.5 * (x[0] - x[1]);
        if self.bass.value >= 1.0 {
            let first = self.high[0].process(side);
            side = self.high[1].process(first);
        }
        side *= width;
        [mid + side, mid - side]
    }
    /// Whether, fed exact silence, it plays exact zeros (its side
    /// high-pass holds nothing).
    pub fn rests(&self) -> bool {
        self.high.iter().all(Biquad::faint)
    }
    pub fn reset(&mut self) {
        for f in self.high.iter_mut() {
            f.reset();
        }
    }
}

/// `gain` / `trim`: level in dB and an equal-power balance (`pan`).
pub(crate) struct Gain {
    gain: Smooth,
    pan: Smooth,
    db: super::util::DbGain,
}
impl Gain {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        Self {
            gain: Smooth::new(v[0], rate, GAIN[0].smoothing),
            pan: Smooth::new(v[1], rate, GAIN[1].smoothing),
            db: super::util::DbGain::new(),
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.gain.set(value),
            1 => self.pan.set(value),
            _ => {}
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        let g = self.db.get(self.gain.next());
        let pan = self.pan.next();
        if pan == 0.0 {
            let g = g as f32;
            return [x[0] * g, x[1] * g];
        }
        // Balance: the far side falls, the near side stays.
        let left = if pan > 0.0 { (1.0 - pan).sqrt() } else { 1.0 };
        let right = if pan < 0.0 { (1.0 + pan).sqrt() } else { 1.0 };
        [
            (f64::from(x[0]) * g * left) as f32,
            (f64::from(x[1]) * g * right) as f32,
        ]
    }
}
