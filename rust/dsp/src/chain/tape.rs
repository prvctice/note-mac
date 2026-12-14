//! `tape`: a tape transport and head. Wow and flutter modulate one shared
//! read delay (both channels ride the same tape), the head bump is a
//! low-frequency peak, high-frequency loss a low-pass, and hiss is seeded
//! noise that follows the music (it fades in under sound and away 1.5 s
//! after it). `hiss_db` is the hiss as it sits on the tape (RMS dBFS); the
//! playback losses shape it as they shape the music. `age` wears
//! everything at once: a more random wander (more of the wow and flutter
//! comes from drift), a slightly lower top end and occasional dropouts
//! (brief level dips).
//!
//! **Wow and flutter are peak pitch deviation in percent, and that is what
//! you get.** A delay modulated as D·sin(2πft) changes pitch by 2πfD, so
//! the wow sine's delay excursion is `percent / 100 / (2π f)`. `drift`
//! (plus half the `age`) hands that share of the wow and of the flutter to
//! band-limited random wander, scaled by the wander's own steepest slope,
//! so the sum of the sine and the wander never deviates more than the set
//! percent. The read point sits just behind the deepest excursion, so the
//! block's latency is only that excursion (about 1 ms at typical
//! settings).
//!
//! **Moving the settings never bends the pitch.** A changing modulation
//! depth moves the read point and so shifts the pitch while it moves; the
//! depths therefore move at a limited rate, so the pitch error while they
//! move stays under 0.1 % (1.7 cents, below hearing): deepening the wow
//! from 0.1 % to 0.4 % at 0.55 Hz takes about 1.7 s.
//!
//! **`hf_loss` is the -3 dB point.** The loss is one 12 dB/octave
//! Butterworth low-pass (RBJ, Q 1/√2): exactly -3.01 dB at `hf_loss` at
//! every rate (at age 0). Age lowers the corner to
//! `hf_loss * (1 - 0.25 * age)` (about 0.4 octave at full age). A worn
//! Type I cassette is about `hf_loss` 8000-10000.
//!
//! **The tape saturates, its top end first.** `saturation_db` is the level
//! (dBFS, a sine's peak) at which the oxide saturates: the recorded signal
//! goes through `tanh(x / s) * s` (`s` that level as a gain), so a signal
//! well under it passes unchanged and one near it is compressed and gains
//! odd harmonics. Before the curve the signal is pre-emphasised as a
//! studio recorder's record amplifier does (NAB at 15 ips: a first-order
//! shelf rising from 3183 Hz, the 50 µs time constant, levelling 16.4 dB
//! up at 21 kHz), and after it de-emphasised by the exact inverse (the
//! playback amplifier). Small signals come back unchanged; loud ones lose
//! their top end first, because the emphasis drives the highs nearer
//! saturation: the high-frequency compression against level of a hot
//! 2-inch tape (at 15 ips a 10 kHz tone saturates 6-10 dB before a 1 kHz
//! one). At `saturation_db` 30 (its top, the default) the stage is out of
//! the path: the block is exactly as it was without it. The curve runs
//! at the block's rate (no oversampling): a 5 kHz tone 6 dB under the
//! saturation level folds its 7th harmonic back at -74 dBc (44.1 kHz) and
//! -78 dBc (48 kHz). Measured at the saturation level: a 1 kHz tone
//! compressed 2.0 dB with its third harmonic at -25 dBc (no even ones), a
//! 10 kHz tone 8-10 dB (`tape_saturates_its_top_end_first`).
use super::util::{Activity, DelayLine, Drift, Lfo, OnePole, Rng, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

pub(crate) const PARAMS: [Param; 12] = [
    Param::new("wow", "%", 0.0, 2.0, 0.08, 0.05),
    Param::new("wow_rate", "Hz", 0.1, 4.0, 0.55, 0.05),
    Param::new("flutter", "%", 0.0, 0.5, 0.03, 0.05),
    Param::new("flutter_rate", "Hz", 2.0, 25.0, 7.0, 0.05),
    Param::new("drift", "", 0.0, 1.0, 0.3, 0.05),
    Param::new("bump_db", "dB", 0.0, 6.0, 1.5, 0.03),
    Param::new("bump_hz", "Hz", 30.0, 200.0, 85.0, 0.03),
    Param::new("hf_loss", "Hz", 1500.0, 22000.0, 16000.0, 0.03),
    Param::new("hiss_db", "dBFS", -120.0, -40.0, -96.0, 0.03),
    Param::new("age", "", 0.0, 1.0, 0.0, 0.05),
    Param::new("saturation_db", "dBFS", -30.0, 30.0, 30.0, 0.03),
    Param::MIX,
];
/// At or above this `saturation_db` the stage is out of the path.
pub const SATURATION_OFF_DB: f64 = 30.0;
/// The record pre-emphasis: NAB 15 ips, 50 µs (3183 Hz), levelled at 21 kHz.
pub const EMPHASIS_HZ: f64 = 3183.0;
pub const EMPHASIS_TOP_HZ: f64 = 21000.0;

/// A first-order shelf `(s + wz) / (s + wp) * wp / wz` (unity at DC),
/// bilinear with both corners pre-warped; `inverse` is its exact
/// reciprocal.
#[derive(Clone, Copy, Debug)]
struct Shelf {
    b0: f64,
    b1: f64,
    a1: f64,
    z: f64,
}
impl Shelf {
    fn new(rate: f64, zero: f64, pole: f64) -> Self {
        let k = 2.0 * rate;
        let warp = |hz: f64| k * (std::f64::consts::PI * hz.min(0.45 * rate) / rate).tan();
        let (wz, wp) = (warp(zero), warp(pole));
        let g = wp / wz;
        let d = k + wp;
        Self {
            b0: g * (k + wz) / d,
            b1: g * (wz - k) / d,
            a1: (wp - k) / d,
            z: 0.0,
        }
    }
    /// Transposed direct form II.
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z;
        self.z = self.b1 * x - self.a1 * y;
        y
    }
    fn reset(&mut self) {
        self.z = 0.0;
    }
}
const HISS_HOLD: f64 = 1.5;
const HISS_RELEASE: f64 = 1.0;
/// The hiss's fade once the chain is leaving the mix.
const HISS_LEAVING: f64 = 0.1;
/// Bandwidths of the wow and flutter wander.
const DRIFT_HZ: f64 = 0.7;
const FLUTTER_DRIFT_HZ: f64 = 9.0;
/// The wander's steepest slope per unit of output and radian per second
/// of bandwidth: a full-scale step through its two one-poles rises at most
/// 2/e times its bandwidth; 0.75 leaves a margin for overlapping steps.
const DRIFT_SLOPE: f64 = 0.75;
/// The flutter share wander can take at full drift.
const FLUTTER_DRIFT: f64 = 0.3;
/// The most the depths may move the read point per frame (summed over the
/// components); each moves it by at most twice its own change, so the
/// pitch error while settings move is under 0.1 %.
const DEPTH_SLEW: f64 = 0.0005;
/// How much age lowers the high-frequency corner at full age.
const AGE_DARKENING: f64 = 0.25;
/// The flutter's second sine (its rate ratio).
const FLUTTER_RATIO: f64 = 1.73;

/// Delay excursion per unit of peak pitch deviation (seconds) for a sine
/// at `hz`, and for the wander at bandwidth `hz`.
fn sine_seconds(hz: f64) -> f64 {
    1.0 / (TAU * hz)
}
fn drift_seconds(hz: f64) -> f64 {
    1.0 / (DRIFT_SLOPE * TAU * hz)
}
/// The deepest read delay any setting can reach (seconds): every
/// component at its largest at once.
fn max_delay_seconds() -> f64 {
    let wow = PARAMS[0].max / 100.0;
    let flutter = PARAMS[2].max / 100.0;
    let amplitude = wow * sine_seconds(PARAMS[1].min)
        + wow * drift_seconds(DRIFT_HZ)
        + flutter * sine_seconds(PARAMS[3].min)
        + flutter * FLUTTER_DRIFT * drift_seconds(FLUTTER_DRIFT_HZ);
    2.0 * amplitude
}

pub(crate) struct Tape {
    rate: f64,
    p: [Smooth; 11],
    /// Record pre-emphasis and playback de-emphasis per channel.
    emphasis: [Shelf; 2],
    deemphasis: [Shelf; 2],
    lines: [DelayLine; 2],
    wow: Lfo,
    flutter: Lfo,
    flutter2: Lfo,
    drift: Drift,
    flutter_noise: Drift,
    /// Delay amplitudes (frames) of the wow sine, the wow wander, the
    /// flutter sines and the flutter wander: where they are and where they
    /// are heading. The read delay is `2 + sum(depth * (1 + m))`, each `m`
    /// in -1..1.
    depth: [f64; 4],
    target: [f64; 4],
    bump: [Biquad; 2],
    loss: [Biquad; 2],
    hiss_rng: [Rng; 2],
    hiss_high: [OnePole; 2],
    hiss_low: [Biquad; 2],
    hiss_scale: f64,
    activity: Activity,
    dropout_rng: Rng,
    dropout: f64,
    dropout_target: f64,
    dropout_left: u32,
    /// The hiss's fade (seconds): `HISS_RELEASE`, or `HISS_LEAVING` once
    /// released.
    hiss_release: f64,
    countdown: u32,
    /// The dropout glide's coefficient (4 ms), and the hiss level's and
    /// the oxide's saturation `db_to_gain`, remembered.
    dropout_k: f64,
    hiss_db: super::util::DbGain,
    saturation_db: super::util::DbGain,
}
/// The hiss's colour: 400 Hz to 9 kHz, the same at every rate.
fn hiss_filters(rate: f64) -> ([OnePole; 2], [Biquad; 2]) {
    (
        [OnePole::new(400.0, rate); 2],
        [Biquad::new(
            Coefficients::rbj(
                Kind::Lowpass,
                rate,
                9000.0,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            )
            .unwrap(),
        ); 2],
    )
}
impl Tape {
    pub fn new(rate: f64, seed: u64, v: &[f64]) -> Self {
        let p = std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing));
        let frames = (max_delay_seconds() * rate) as usize + 8;
        let (hiss_high, hiss_low) = hiss_filters(rate);
        // Calibrate the hiss filters' noise gain to unit RMS.
        let mut rng = Rng::new(seed ^ 0xA5A5);
        let (mut hh, mut hl) = hiss_filters(rate);
        let mut power = 0.0;
        let n = (rate * 0.5) as usize;
        for i in 0..n + 2048 {
            let y = f64::from(hl[0].process(hh[0].highpass(rng.gauss()) as f32));
            if i >= 2048 {
                power += y * y;
            }
        }
        let hiss_scale = 1.0 / (power / n as f64).sqrt();
        let loss = |hz: f64| {
            Biquad::new(Coefficients::rbj(Kind::Lowpass, rate, hz, FRAC_1_SQRT_2, 0.0).unwrap())
        };
        let mut tape = Self {
            rate,
            p,
            emphasis: [Shelf::new(rate, EMPHASIS_HZ, EMPHASIS_TOP_HZ); 2],
            deemphasis: [Shelf::new(rate, EMPHASIS_TOP_HZ, EMPHASIS_HZ); 2],
            lines: [DelayLine::new(frames), DelayLine::new(frames)],
            wow: Lfo::new(0.0),
            flutter: Lfo::new(0.25),
            flutter2: Lfo::new(0.6),
            drift: Drift::new(seed ^ 1, rate, DRIFT_HZ),
            flutter_noise: Drift::new(seed ^ 2, rate, FLUTTER_DRIFT_HZ),
            depth: [0.0; 4],
            target: [0.0; 4],
            bump: [Biquad::new(Coefficients::rbj(Kind::Peaking, rate, v[6], 1.0, v[5]).unwrap());
                2],
            loss: [loss(v[7]); 2],
            hiss_rng: [Rng::new(seed ^ 3), Rng::new(seed ^ 4)],
            hiss_high,
            hiss_low,
            hiss_scale,
            activity: Activity::new(rate, HISS_HOLD, HISS_RELEASE),
            dropout_rng: Rng::new(seed ^ 5),
            dropout: 1.0,
            dropout_target: 1.0,
            dropout_left: 0,
            hiss_release: HISS_RELEASE,
            countdown: 0,
            dropout_k: 1.0 - (-1.0 / (0.004 * rate)).exp(),
            hiss_db: super::util::DbGain::new(),
            saturation_db: super::util::DbGain::new(),
        };
        tape.retune();
        // Start at the settings' depths: no settling at the first note.
        tape.depth = tape.target;
        tape
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    /// The chain is leaving the mix: the hiss stops holding on after the
    /// music and fades within 0.1 s of the input going silent.
    pub fn release(&mut self) {
        self.hiss_release = HISS_LEAVING;
        self.activity.release_now(self.rate, HISS_LEAVING);
    }
    fn age(&self) -> f64 {
        self.p[9].value
    }
    /// The share of the wow and flutter that wanders at random.
    fn drift_amount(&self) -> f64 {
        (self.p[4].value + 0.5 * self.age()).min(1.0)
    }
    /// The four components' delay amplitudes (frames) at the current
    /// settings.
    fn depths(&self) -> [f64; 4] {
        let drift = self.drift_amount();
        let wow = self.p[0].value / 100.0;
        let flutter = self.p[2].value / 100.0;
        [
            (1.0 - drift) * wow * sine_seconds(self.p[1].value),
            drift * wow * drift_seconds(DRIFT_HZ),
            (1.0 - FLUTTER_DRIFT * drift) * flutter * sine_seconds(self.p[3].value),
            FLUTTER_DRIFT * drift * flutter * drift_seconds(FLUTTER_DRIFT_HZ),
        ]
        .map(|seconds| seconds * self.rate)
    }
    /// The low-pass corner: `hf_loss`, lowered a little by age.
    fn corner(&self) -> f64 {
        self.p[7].value * (1.0 - AGE_DARKENING * self.age())
    }
    fn retune(&mut self) {
        let bump = Coefficients::rbj(
            Kind::Peaking,
            self.rate,
            self.p[6].value,
            1.0,
            self.p[5].value,
        )
        .unwrap();
        let loss =
            Coefficients::rbj(Kind::Lowpass, self.rate, self.corner(), FRAC_1_SQRT_2, 0.0).unwrap();
        for f in self.bump.iter_mut() {
            f.retune(bump);
        }
        for f in self.loss.iter_mut() {
            f.retune(loss);
        }
        self.target = self.depths();
    }
    fn control(&mut self) {
        if self.p.iter().any(Smooth::moving) {
            for p in self.p.iter_mut() {
                p.advance(CONTROL_FRAMES);
            }
            self.retune();
        }
    }
    /// Move the depths toward their targets, together no faster than
    /// [`DEPTH_SLEW`] frames per frame.
    #[inline]
    fn slew(&mut self) {
        if self.depth == self.target {
            return;
        }
        let total: f64 = self
            .depth
            .iter()
            .zip(&self.target)
            .map(|(d, t)| (t - d).abs())
            .sum();
        if total <= DEPTH_SLEW {
            self.depth = self.target;
        } else {
            let k = DEPTH_SLEW / total;
            for (d, t) in self.depth.iter_mut().zip(&self.target) {
                *d += (t - *d) * k;
            }
        }
    }
    fn dropout_gain(&mut self) -> f64 {
        let age = self.age();
        if self.dropout_left == 0 {
            // About 0.4 dropouts a second at full age.
            let chance = 0.4 * age * age / self.rate;
            if self.dropout_rng.unit() < chance {
                let depth = 1.0 - (0.2 + 0.4 * self.dropout_rng.unit()) * age;
                self.dropout_target = depth.max(0.25);
                self.dropout_left = ((0.03 + 0.09 * self.dropout_rng.unit()) * self.rate) as u32;
            } else {
                self.dropout_target = 1.0;
            }
        } else {
            self.dropout_left -= 1;
        }
        // 4 ms glide in and out.
        let k = self.dropout_k;
        self.dropout += (self.dropout_target - self.dropout) * k;
        self.dropout
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.slew();
        let rate = self.rate;
        let (wow_hz, flutter_hz) = (self.p[1].value, self.p[3].value);
        // Each component's modulation, in -1..1.
        let wow = self.wow.next(wow_hz, rate);
        let wander = self.drift.next();
        let flutter = self.flutter.next(flutter_hz, rate) * 0.8
            + self.flutter2.next(flutter_hz * FLUTTER_RATIO, rate) * 0.2 / FLUTTER_RATIO;
        let flutter_wander = self.flutter_noise.next();
        let d = self.depth;
        let delay = 2.0
            + d[0] * (1.0 + wow)
            + d[1] * (1.0 + wander)
            + d[2] * (1.0 + flutter)
            + d[3] * (1.0 + flutter_wander);
        let dropout = self.dropout_gain();
        let activity = self.activity.next(x);
        let hiss_gain = self.hiss_db.get(self.p[8].value) * self.hiss_scale * activity;
        let mut y = [0.0f32; 2];
        let saturation = self.p[10].value;
        let x = if saturation < SATURATION_OFF_DB {
            // Record: emphasis, the oxide's curve, playback: its inverse.
            let s = self.saturation_db.get(saturation);
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let e = self.emphasis[ch].process(f64::from(x[ch]));
                let t = (e / s).tanh() * s;
                out[ch] = self.deemphasis[ch].process(t) as f32;
            }
            out
        } else {
            x
        };
        for ch in 0..2 {
            self.lines[ch].push(x[ch]);
            let read = self.lines[ch].read(delay);
            // Hiss lives on the tape: the playback head's losses shape it
            // as they shape the music.
            let hiss = if hiss_gain > 0.0 {
                let n = self.hiss_rng[ch].gauss();
                f64::from(self.hiss_low[ch].process(self.hiss_high[ch].highpass(n) as f32))
                    * hiss_gain
            } else {
                0.0
            };
            let played = (f64::from(read) * dropout + hiss) as f32;
            let bumped = self.bump[ch].process(played);
            y[ch] = self.loss[ch].process(bumped);
        }
        y
    }
    /// Whether, fed exact silence, the tape plays exact zeros from here on
    /// and only its transport moves ([`Self::idle`]): nothing on the tape,
    /// nothing an f32 can hear in the head's filters, and the hiss's gate
    /// shut (it opens only for sound).
    pub fn rests(&self) -> bool {
        self.activity.is_shut()
            && self
                .emphasis
                .iter()
                .chain(&self.deemphasis)
                .all(|s| s.z.abs() < crate::biquad::FAINT)
            && self.bump.iter().chain(&self.loss).all(Biquad::faint)
            && self.lines.iter().all(DelayLine::is_clear)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the
    /// transport moves exactly as `process` moves it (the control clock,
    /// the depths' slew, the wow and flutter phases, the wander, the
    /// dropouts, the hiss's gate); nothing is played.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.slew();
        let rate = self.rate;
        let (wow_hz, flutter_hz) = (self.p[1].value, self.p[3].value);
        self.wow.skip(wow_hz, rate);
        self.drift.next();
        self.flutter.skip(flutter_hz, rate);
        self.flutter2.skip(flutter_hz * FLUTTER_RATIO, rate);
        self.flutter_noise.next();
        self.dropout_gain();
        self.activity.next([0.0; 2]);
        // The head's filters decay as `process` runs them on the silence.
        let saturation = self.p[10].value;
        if saturation < SATURATION_OFF_DB {
            let s = self.saturation_db.get(saturation);
            for ch in 0..2 {
                if self.emphasis[ch].z != 0.0 || self.deemphasis[ch].z != 0.0 {
                    let e = self.emphasis[ch].process(0.0);
                    let t = (e / s).tanh() * s;
                    self.deemphasis[ch].process(t);
                }
            }
        }
        for f in self.bump.iter_mut().chain(self.loss.iter_mut()) {
            f.idle();
        }
    }
    pub fn tail_frames(&self) -> u64 {
        // The deepest read any setting reaches: hosts may cache the tail.
        let deepest = 2.0 + max_delay_seconds() * self.rate;
        (deepest.ceil() as u64) + self.activity.tail_frames(self.rate, self.hiss_release)
    }
    pub fn reset(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        for f in self.bump.iter_mut().chain(self.loss.iter_mut()) {
            f.reset();
        }
        for f in self.emphasis.iter_mut().chain(self.deemphasis.iter_mut()) {
            f.reset();
        }
    }
}
