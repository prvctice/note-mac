//! `saturation`: tape, tube or transformer transfer curves with drive,
//! bias (asymmetry, which adds even harmonics), a post tone low-pass,
//! output trim and 1x, 2x or 4x oversampling (the shared half-band
//! `waveshaper` kernels).
//!
//! The curve is applied as `f(drive * x + bias) - f(bias)`, divided by
//! `drive * f'(bias)`, so the small-signal gain is 1 at every drive. A DC
//! blocker removes what asymmetric clipping leaves. The `transformer`
//! curve also saturates its lows harder (a +4 dB low-shelf at 110 Hz
//! before the curve, undone after it).
//!
//! **Drive adds density, not level.** Clipping lowers a loud signal's RMS
//! (at 24 dB of drive a -13 dBFS signal would lose 12 dB), so the block
//! tracks the RMS of what goes into the curve and of what comes out (both
//! stereo-linked, 0.3 s) and restores the difference: the wet signal's
//! loudness follows the dry's at every drive, while its peaks are
//! squashed. The tracking holds still below -70 dBFS (it does not swell up
//! out of silence) and starts at the gain a -18 dBFS signal needs, so a
//! first note is already at level. `output_db` trims after it (and the
//! `tone` low-pass after the tracking, so `tone` darkens as set).
//!
//! **No thump after the music.** Asymmetric clipping makes a DC offset
//! that follows the signal's envelope, and a DC blocker alone turns its
//! fall at the end of the music into a slow 8 Hz tail (-69 dBFS 0.1-0.4 s
//! after a hard stop at bias 0.5 and 24 dB of drive, louder with the level
//! restored). Once the curve's input has been silent (under -70 dBFS) for
//! 5 ms the blocker's corner rises from 8 to 80 Hz, so the tail is
//! gone a few milliseconds after the music and nothing changes while it
//! plays.
//!
//! **Oversampling 2 is at least 2x**: above [`FOUR_TIMES_ABOVE_DB`] of
//! drive the block runs 4x (aliases at 18 dB of drive fall from -39 dBc
//! to under -60), back to 2x below 10 dB; it cross-fades between the two
//! (in phase: the 2x path is delayed to the 4x path's latency, which is
//! the block's latency). Oversampling 1 and 4 are what they say.
use super::util::{db_to_gain, DcBlock, OnePole, Smooth};
use super::{Param, SaturationCurve, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use crate::waveshaper::{Curve, Kernel2x, Shaper2x, Shaper4x};

pub(crate) const PARAMS: [Param; 5] = [
    Param::new("drive_db", "dB", 0.0, 36.0, 6.0, 0.03),
    Param::new("bias", "", -1.0, 1.0, 0.0, 0.03),
    Param::new("tone", "Hz", 1000.0, 20000.0, 20000.0, 0.03),
    Param::new("output_db", "dB", -24.0, 12.0, 0.0, 0.02),
    Param::MIX,
];

/// Above this drive (dB) an `oversampling: 2` block runs at 4x.
pub const FOUR_TIMES_ABOVE_DB: f64 = 12.0;
/// Below this drive (dB) it returns to 2x.
const TWO_TIMES_BELOW_DB: f64 = 10.0;
/// The loudness tracking's time constant (seconds), the level it holds
/// still under, and the level its starting gain is set for.
const TRACK_SECONDS: f64 = 0.3;
const TRACK_FLOOR: f64 = 1e-7; // -70 dBFS RMS
const TRACK_START_DB: f64 = -18.0;
/// The tracking's gain stays in this range (dB).
const TRACK_MIN: f64 = 0.5;
const TRACK_MAX: f64 = 64.0;
/// The input counts as silent once its power has stayed under this
/// (-70 dBFS) for this long; then the DC blocker closes fast.
const SILENT: f64 = 1e-7;
const SILENT_SECONDS: f64 = 0.005;
/// The DC blocker's corner while music plays and while it is silent.
const DC_HZ: f64 = 8.0;
const DC_SILENT_HZ: f64 = 80.0;
/// The curve tables span inputs -RANGE..RANGE (beyond that they hold).
const RANGE: f64 = 8.0;

/// The analytic curve, slope 1 at 0 (and a matching extra bias for tube).
pub fn curve(kind: SaturationCurve, x: f64) -> f64 {
    match kind {
        SaturationCurve::Tape => x.tanh(),
        // A softer knee than tanh, the classic triode-like 2.5-norm curve.
        SaturationCurve::Tube => x / (1.0 + x.abs().powf(2.5)).powf(0.4),
        // A firmer knee than the tube, closer to iron core saturation.
        SaturationCurve::Transformer => x / (1.0 + x.abs().powi(3)).powf(1.0 / 3.0),
    }
}
/// Bias the curve always carries (tube: a slightly asymmetric operating
/// point), added to the `bias` parameter.
fn intrinsic_bias(kind: SaturationCurve) -> f64 {
    match kind {
        SaturationCurve::Tube => 0.12,
        _ => 0.0,
    }
}
fn slope(kind: SaturationCurve, x: f64) -> f64 {
    let h = 1e-5;
    (curve(kind, x + h) - curve(kind, x - h)) / (2.0 * h)
}

/// Frames the 2x path is delayed to line up with the 4x path.
const ALIGN: usize = Shaper4x::latency_frames() - Shaper2x::latency_frames();
/// A switch runs the incoming path this long (its histories fill), then
/// cross-fades this long.
const WARM: u32 = Shaper4x::tail_frames() as u32;
const CROSS: u32 = 128;

/// `oversampling: 2`: 2x at low drive, 4x at high.
struct Adaptive {
    two: [Shaper2x; 2],
    four: [Shaper4x; 2],
    align: [[f32; ALIGN]; 2],
    at: usize,
    /// The path heard (the one being left during a switch).
    four_on: bool,
    /// Frames into a switch (0: none).
    switch: u32,
}
impl Adaptive {
    fn new(drive_db: f64) -> Self {
        Self {
            two: [Shaper2x::new(); 2],
            four: [Shaper4x::new(); 2],
            align: [[0.0; ALIGN]; 2],
            at: 0,
            four_on: drive_db > FOUR_TIMES_ABOVE_DB,
            switch: 0,
        }
    }
    #[inline]
    fn two(&mut self, ch: usize, u: f32, table: &Curve, kernel: &Kernel2x) -> f32 {
        let v = self.two[ch].process(u, table, kernel);
        std::mem::replace(&mut self.align[ch][self.at], v)
    }
    #[inline]
    fn process(
        &mut self,
        u: [f32; 2],
        drive_db: f64,
        table: &Curve,
        kernel: &Kernel2x,
    ) -> [f32; 2] {
        if self.switch == 0 {
            let want = if self.four_on {
                drive_db > TWO_TIMES_BELOW_DB
            } else {
                drive_db > FOUR_TIMES_ABOVE_DB
            };
            if want != self.four_on {
                self.switch = 1;
            }
        }
        let mut y = [0.0f32; 2];
        if self.switch == 0 {
            if self.four_on {
                y = Shaper4x::process_pair(&mut self.four, u, table, kernel);
            } else {
                // Both channels' 2x shapers at once (bit for bit `two`).
                let v = Shaper2x::process_pair(&mut self.two, u, table, kernel);
                for ch in 0..2 {
                    y[ch] = std::mem::replace(&mut self.align[ch][self.at], v[ch]);
                }
                self.at = (self.at + 1) % ALIGN;
            }
            return y;
        }
        // Switching: both run; the new path fades in once it is warm.
        let w = ((self.switch.saturating_sub(WARM)) as f32 / CROSS as f32).min(1.0);
        for ch in 0..2 {
            let a = self.two(ch, u[ch], table, kernel);
            let b = self.four[ch].process(u[ch], table, kernel);
            let (old, new) = if self.four_on { (b, a) } else { (a, b) };
            y[ch] = old + w * (new - old);
        }
        self.at = (self.at + 1) % ALIGN;
        self.switch += 1;
        if self.switch > WARM + CROSS {
            self.four_on = !self.four_on;
            self.switch = 0;
        }
        y
    }
    /// Run both paths on a constant input until every history holds it.
    fn prime(&mut self, u: f32, table: &Curve, kernel: &Kernel2x) {
        for _ in 0..WARM {
            for ch in 0..2 {
                self.two(ch, u, table, kernel);
                self.four[ch].process(u, table, kernel);
            }
            self.at = (self.at + 1) % ALIGN;
        }
    }
    fn reset(&mut self) {
        self.two = [Shaper2x::new(); 2];
        self.four = [Shaper4x::new(); 2];
        self.align = [[0.0; ALIGN]; 2];
        self.at = 0;
        self.switch = 0;
    }
}

enum Oversampler {
    One,
    Adaptive(Box<Adaptive>),
    Four(Box<[Shaper4x; 2]>),
}

/// The loudness tracking: input and output power (stereo-linked) and the
/// gain that matches them.
#[derive(Clone, Copy, Debug)]
struct Track {
    input: f64,
    output: f64,
    gain: f64,
    start: f64,
    coefficient: f64,
}
impl Track {
    fn new(rate: f64, start: f64) -> Self {
        Self {
            input: 0.0,
            output: 0.0,
            gain: start,
            start,
            coefficient: 1.0 - (-1.0 / (TRACK_SECONDS * rate)).exp(),
        }
    }
    #[inline]
    fn next(&mut self, input: f64, output: f64) -> f64 {
        self.input += (input - self.input) * self.coefficient;
        self.output += (output - self.output) * self.coefficient;
        if self.input > TRACK_FLOOR && self.output > 1e-30 {
            self.gain = (self.input / self.output)
                .sqrt()
                .clamp(TRACK_MIN, TRACK_MAX);
        }
        self.gain
    }
    fn reset(&mut self) {
        self.input = 0.0;
        self.output = 0.0;
        self.gain = self.start;
    }
}

/// The gain that restores a -18 dBFS Gaussian signal's RMS through the
/// normalised curve (the tracking's starting point).
fn start_gain(kind: SaturationCurve, drive: f64, bias: f64) -> f64 {
    let sigma = db_to_gain(TRACK_START_DB);
    let offset = curve(kind, bias);
    let normal = 1.0 / (drive * slope(kind, bias));
    let (mut input, mut output, mut mean, mut weight) = (0.0, 0.0, 0.0, 0.0);
    let n = 400;
    for i in 0..=n {
        let z = (i as f64 / n as f64 - 0.5) * 12.0;
        let w = (-0.5 * z * z).exp();
        let x = sigma * z;
        let y = (curve(kind, drive * x + bias) - offset) * normal;
        input += w * x * x;
        output += w * y * y;
        mean += w * y;
        weight += w;
    }
    // The DC blocker takes the mean away.
    let (mean, output) = (mean / weight, output / weight);
    let variance = (output - mean * mean).max(1e-30);
    ((input / weight) / variance)
        .sqrt()
        .clamp(TRACK_MIN, TRACK_MAX)
}

fn oversampled_latency(oversampling: u32) -> usize {
    match oversampling {
        2 | 4 => Shaper4x::latency_frames(),
        _ => 0,
    }
}
pub(crate) struct Saturation {
    rate: f64,
    kind: SaturationCurve,
    table: Curve,
    kernel: Box<Kernel2x>,
    over: Oversampler,
    drive: Smooth,
    bias: Smooth,
    tone: Smooth,
    output: Smooth,
    offset: f64,
    normal: f64,
    lowpass: [OnePole; 2],
    pre: [Biquad; 2],
    post: [Biquad; 2],
    dc: [DcBlock; 2],
    track: Track,
    /// The input's power delayed to the shaper's latency, and how long it
    /// has been silent (frames) against how long counts.
    quiet: u32,
    quiet_after: u32,
    envelope_delay: Box<[[f64; 2]]>,
    envelope_at: usize,
    countdown: u32,
    /// `db_to_gain` of the drive (it moves only at control rate) and of
    /// the output trim, remembered.
    drive_db: super::util::DbGain,
    output_db: super::util::DbGain,
}
impl Saturation {
    pub fn new(rate: f64, kind: SaturationCurve, oversampling: u32, v: &[f64]) -> Self {
        let table = Curve::new(
            (0..8193)
                .map(|i| curve(kind, (i as f64 / 4096.0 - 1.0) * RANGE) as f32)
                .collect(),
        )
        .expect("finite saturation curve");
        let over = match oversampling {
            2 => Oversampler::Adaptive(Box::new(Adaptive::new(v[0]))),
            4 => Oversampler::Four(Box::new([Shaper4x::new(); 2])),
            _ => Oversampler::One,
        };
        let start = start_gain(kind, db_to_gain(v[0]), v[1] + intrinsic_bias(kind));
        let shelf = |gain: f64| {
            Biquad::new(
                Coefficients::rbj(
                    Kind::Lowshelf,
                    rate,
                    110.0,
                    std::f64::consts::FRAC_1_SQRT_2,
                    gain,
                )
                .unwrap(),
            )
        };
        let (pre, post) = if kind == SaturationCurve::Transformer {
            ([shelf(4.0); 2], [shelf(-4.0); 2])
        } else {
            ([shelf(0.0); 2], [shelf(0.0); 2])
        };
        let mut s = Self {
            rate,
            kind,
            table,
            kernel: Box::new(Kernel2x::new()),
            over,
            drive: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            bias: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            tone: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            output: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            offset: 0.0,
            normal: 1.0,
            lowpass: [OnePole::new(v[2], rate); 2],
            pre,
            post,
            dc: [DcBlock::new(rate, DC_HZ, DC_SILENT_HZ); 2],
            track: Track::new(rate, start),
            quiet: 0,
            quiet_after: (SILENT_SECONDS * rate) as u32,
            envelope_delay: vec![[0.0; 2]; oversampled_latency(oversampling).max(1)]
                .into_boxed_slice(),
            envelope_at: 0,
            countdown: 0,
            drive_db: super::util::DbGain::new(),
            output_db: super::util::DbGain::new(),
        };

        s.derive();
        s.prime();
        s
    }
    /// Fill the oversampler's histories with the silent input's operating
    /// point (the bias), as if the block had always been running: a biased
    /// curve otherwise starts from f(0) and steps to f(bias), a thump the
    /// DC blocker turns into a low, decaying pulse when a chain is
    /// installed.
    fn prime(&mut self) {
        let u = ((self.bias.value + intrinsic_bias(self.kind)) / RANGE) as f32;
        match &mut self.over {
            Oversampler::One => {}
            Oversampler::Adaptive(a) => a.prime(u, &self.table, &self.kernel),
            Oversampler::Four(s) => {
                for _ in 0..Shaper4x::tail_frames() {
                    for s in s.iter_mut() {
                        s.process(u, &self.table, &self.kernel);
                    }
                }
            }
        }
    }
    pub fn latency(&self) -> usize {
        match self.over {
            Oversampler::One => 0,
            Oversampler::Adaptive(_) | Oversampler::Four(_) => Shaper4x::latency_frames(),
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.drive.set(value),
            1 => self.bias.set(value),
            2 => self.tone.set(value),
            3 => self.output.set(value),
            _ => {}
        }
    }
    fn derive(&mut self) {
        let bias = self.bias.value + intrinsic_bias(self.kind);
        let drive = db_to_gain(self.drive.value);
        self.offset = curve(self.kind, bias);
        self.normal = 1.0 / (drive * slope(self.kind, bias));
        for p in self.lowpass.iter_mut() {
            p.tune(self.tone.value, self.rate);
        }
    }
    fn control(&mut self) {
        if self.drive.moving() || self.bias.moving() || self.tone.moving() {
            self.drive.advance(CONTROL_FRAMES);
            self.bias.advance(CONTROL_FRAMES);
            self.tone.advance(CONTROL_FRAMES);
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
        let drive = self.drive_db.get(self.drive.value);
        let bias = self.bias.value + intrinsic_bias(self.kind);
        let output = self.output_db.get(self.output.next());
        let transformer = self.kind == SaturationCurve::Transformer;
        let mut pre = x;
        if transformer {
            for (ch, v) in pre.iter_mut().enumerate() {
                *v = self.pre[ch].process(*v);
            }
        }
        let u = pre.map(|v| ((drive * f64::from(v) + bias) / RANGE) as f32);
        let shaped = match &mut self.over {
            Oversampler::One => u.map(|u| self.table.process(u)),
            Oversampler::Adaptive(a) => a.process(u, self.drive.value, &self.table, &self.kernel),
            Oversampler::Four(s) => Shaper4x::process_pair(s, u, &self.table, &self.kernel),
        };
        // The input's power, delayed to the shaper's latency, drives the
        // loudness tracking and the DC blocker's silence.
        let now = pre.map(|v| f64::from(v) * f64::from(v));
        let late = if self.latency() == 0 {
            now
        } else {
            let late = std::mem::replace(&mut self.envelope_delay[self.envelope_at], now);
            self.envelope_at = (self.envelope_at + 1) % self.envelope_delay.len();
            late
        };
        let power_in = 0.5 * (late[0] + late[1]);
        self.quiet = if power_in < SILENT {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        let silent = self.quiet > self.quiet_after;
        let mut blocked = [0.0f64; 2];
        for ch in 0..2 {
            let centred = (f64::from(shaped[ch]) - self.offset) * self.normal;
            self.dc[ch].close(silent);
            blocked[ch] = self.dc[ch].process(centred);
        }
        let power = |v: [f64; 2]| 0.5 * (v[0] * v[0] + v[1] * v[1]);
        let gain = self.track.next(power_in, power(blocked)) * output;
        let mut y = [0.0f32; 2];
        for ch in 0..2 {
            let leveled = blocked[ch] * gain;
            let toned = if self.tone.value < 19999.0 {
                self.lowpass[ch].lowpass(leveled)
            } else {
                leveled
            };
            y[ch] = if transformer {
                self.post[ch].process(toned as f32)
            } else {
                toned as f32
            };
        }
        y
    }
    /// Whether, fed exact silence from here on (no parameter moving), the
    /// block plays exact zeros and only its clocks move ([`Self::idle`]):
    /// the shaper holds the bias's operating point (a step on a copy
    /// leaves its histories as they are), the DC blocker has let that
    /// point's offset through to zero, and the delayed power, the tone
    /// low-pass and the transformer's shelves hold nothing. Allocation-free
    /// (the shaper copy is on the stack).
    pub fn rests(&self) -> bool {
        if self.drive.moving() || self.bias.moving() || self.tone.moving() || self.output.moving() {
            return false;
        }
        let transformer = self.kind == SaturationCurve::Transformer;
        if transformer && !self.pre.iter().chain(&self.post).all(Biquad::faint) {
            return false;
        }
        if self.tone.value < 19999.0 && !self.lowpass.iter().all(|p| p.faint()) {
            return false;
        }
        if self.latency() != 0 && !self.envelope_delay.iter().all(|p| p[0] == 0.0 && p[1] == 0.0) {
            return false;
        }
        // What `process` feeds the curve for a silent input (the sign of
        // a zero input cannot reach it: the bias is added).
        let drive = db_to_gain(self.drive.value);
        let bias = self.bias.value + intrinsic_bias(self.kind);
        let u = ((drive * 0.0 + bias) / RANGE) as f32;
        let shaped = match &self.over {
            Oversampler::One => [self.table.process(u); 2],
            Oversampler::Adaptive(a) => {
                let want = if a.four_on {
                    self.drive.value > TWO_TIMES_BELOW_DB
                } else {
                    self.drive.value > FOUR_TIMES_ABOVE_DB
                };
                if a.switch != 0 || want != a.four_on {
                    return false;
                }
                if a.four_on {
                    let mut copy = a.four;
                    let y = Shaper4x::process_pair(&mut copy, [u; 2], &self.table, &self.kernel);
                    if !copy.iter().zip(&a.four).all(|(c, s)| c.same_state(s)) {
                        return false;
                    }
                    y
                } else {
                    let mut copy = a.two;
                    let y = Shaper2x::process_pair(&mut copy, [u; 2], &self.table, &self.kernel);
                    let aligned = (0..2).all(|ch| a.align[ch].iter().all(|v| v.to_bits() == y[ch].to_bits()));
                    if !aligned || !copy.iter().zip(&a.two).all(|(c, s)| c.same_state(s)) {
                        return false;
                    }
                    y
                }
            }
            Oversampler::Four(s) => {
                let mut copy = **s;
                let y = Shaper4x::process_pair(&mut copy, [u; 2], &self.table, &self.kernel);
                if !copy.iter().zip(s.iter()).all(|(c, s)| c.same_state(s)) {
                    return false;
                }
                y
            }
        };
        (0..2).all(|ch| self.dc[ch].holds((f64::from(shaped[ch]) - self.offset) * self.normal))
    }
    /// One frame of exact silence while [`Self::rests`] holds: what
    /// `process` changes then (its control clock, the silence count and
    /// the DC blocker's corner, the loudness tracking's decay), and
    /// nothing else.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        // `power_in` is 0 for a silent input.
        self.quiet = self.quiet.saturating_add(1);
        let silent = self.quiet > self.quiet_after;
        for dc in self.dc.iter_mut() {
            dc.close(silent);
        }
        self.track.next(0.0, 0.0);
        // The filters' decay, as `process` runs them on the silence.
        let transformer = self.kind == SaturationCurve::Transformer;
        if transformer {
            for f in self.pre.iter_mut() {
                f.idle();
            }
        }
        if self.tone.value < 19999.0 {
            for p in self.lowpass.iter_mut() {
                p.idle();
            }
        }
        if transformer {
            for f in self.post.iter_mut() {
                f.idle();
            }
        }
    }
    pub fn reset(&mut self) {
        match &mut self.over {
            Oversampler::One => {}
            Oversampler::Adaptive(a) => a.reset(),
            Oversampler::Four(s) => s.iter_mut().for_each(Shaper4x::reset),
        }
        self.track.reset();
        self.quiet = 0;
        self.envelope_delay.fill([0.0; 2]);
        for f in self.pre.iter_mut().chain(self.post.iter_mut()) {
            f.reset();
        }
        self.dc = [DcBlock::new(self.rate, DC_HZ, DC_SILENT_HZ); 2];
        self.prime();
    }
}
