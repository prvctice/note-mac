//! `plate`: a steel reverb plate, the kind 1970s studios used for length
//! (the EMT 140: a sheet of steel about 2 m by 1 m and half a millimetre
//! thick, hung in a frame, driven at one point by a moving-coil exciter and
//! picked up by two contact microphones; a damping pad brought nearer the
//! plate shortens its decay).
//!
//! What makes it a plate and not a room:
//!
//! - **Bending waves disperse.** A plate carries sound as bending waves,
//!   whose speed rises with the square root of frequency (`c = sqrt(w) (D /
//!   rho h)^(1/4)`), so the highs reach the pickups first and the lows
//!   after: each crossing is a downward chirp. For a 0.5 mm steel plate the
//!   group velocity at 1 kHz is about 140 m/s, so over 1.5 m the lows of
//!   150 Hz arrive about 17 ms after 1 kHz and 25 ms after 6 kHz. The
//!   model's dispersion is a cascade of first-order all-passes whose corners
//!   ([`CORNERS_HZ`]) were fitted so the cascade's group delay follows the
//!   plate's `f^(-1/2)` law (less its value at 12 kHz, a bulk delay the
//!   lines carry) within 2 % from 150 Hz to 6 kHz. The path from the
//!   exciter to the pickups runs through [`INPUT_CASCADES`] copies (the
//!   same law, eight times the size: 150 Hz 18 ms after 6 kHz, a real
//!   plate's order), and every loop of the network through one copy (0.7
//!   ms at 1 kHz per pass, 2.3 at 150 Hz), so the chirp is in the onset and
//!   keeps smearing through the tail. Measured on the block's impulse
//!   response (energy centroids of the first 60 ms, band-passed): 250 Hz
//!   arrives 8.6-9.2 ms after 4 kHz at every rate, against the drive's law
//!   of 12.0 ms (`plate_disperses_its_lows_after_its_highs`). A loop's dispersion is far smaller
//!   than one crossing of a real plate: the cost of eight full laws per
//!   loop was not paid, and after a few passes the tail is as smeared
//!   either way.
//! - **No room.** There are no early reflections and no size: the input
//!   goes straight into the plate, and the plate's echo density is high
//!   from the start (eight short loops, 7-21 ms of bulk delay, mixed by a
//!   Hadamard matrix every pass).
//! - **Damping.** `decay` is the RT60 in seconds at 1 kHz (each loop's gain
//!   from its length there, Jot); a first-order shelf in each loop makes
//!   frequencies above `damping_hz` decay `1 - 0.9 damping` times as long.
//!   The loops are longer at low frequencies by their dispersion, so the
//!   lows ring slightly longer than `decay` (by the loop's 2.3 ms at 150 Hz
//!   over 7-21 ms: up to 1.2 times), as a plate's bass does.
//! - **Thin at the bottom.** A plate barely moves at the lowest
//!   frequencies; `low_cut` (a 12 dB/octave high-pass on the drive) is
//!   where the studio's send was cut, so the plate never muddies the low
//!   end.
//! - **The exciter's top.** The moving-coil driver and the contact
//!   pickups pass little above about 12 kHz: a 12 dB/octave low-pass at
//!   [`DRIVER_HZ`] on the drive.
//! - **Two pickups.** The left and right outputs read the loops with two
//!   orthogonal sign patterns (two contact microphones at different
//!   points); `width` scales the side signal.
//!
//! The input is the mono sum (the plate has one driver). `predelay` is the
//! send's tape or line delay; when it changes, the read point jumps by a
//! 30 ms cross-fade (no pitch bend). The wet level is normalised as the
//! `reverb` block's is (about the dry sound's energy at `mix` 0.5 for a 2 s
//! decay, growing as the fourth root of the decay), so a plate and a room at
//! the same `mix` sit at about the same level (`plate_level_matches_the_room`).
use super::util::{DelayLine, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};

pub(crate) const PARAMS: [Param; 7] = [
    Param::new("decay", "s", 0.5, 8.0, 2.4, 0.05),
    Param::new("predelay", "s", 0.0, 0.15, 0.01, 0.0),
    Param::new("damping", "", 0.0, 1.0, 0.5, 0.05),
    Param::new("damping_hz", "Hz", 1000.0, 16000.0, 5000.0, 0.05),
    Param::new("low_cut", "Hz", 20.0, 1000.0, 120.0, 0.03),
    Param::new("width", "", 0.0, 1.0, 1.0, 0.03),
    Param::MIX,
];
const LINES: usize = 8;
/// The loops' bulk delays (ms), before their dispersion.
pub const BULK_MS: [f64; LINES] = [7.1, 8.9, 10.7, 12.4, 14.3, 16.1, 18.7, 21.3];
/// One dispersion law's all-pass corners (Hz).
pub const CORNERS_HZ: [f64; 8] = [53.0, 348.0, 813.0, 2148.0, 2332.0, 4504.0, 4549.0, 4577.0];
/// Copies of the law on the path from the exciter to the loops.
pub const INPUT_CASCADES: usize = 8;
/// Each loop's corners scaled a little differently, so the loops do not
/// disperse in lockstep.
const SPREAD: [f64; LINES] = [0.92, 0.97, 1.03, 0.95, 1.06, 1.0, 0.94, 1.08];
const LEFT: [f64; LINES] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const RIGHT: [f64; LINES] = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
const INJECT: [f64; LINES] = [1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, -1.0];
const FADE_SECONDS: f64 = 0.03;
/// The exciter's and pickups' top (Hz).
pub const DRIVER_HZ: f64 = 12000.0;
/// Wet level against the `reverb` block's (measured; see the module doc).
const LEVEL: f64 = 0.63;

/// The analogue group delay (seconds) at `hz` of first-order all-passes
/// with these corners: `sum 2 w_c / (w_c^2 + w^2)`.
pub fn group_delay(corners: &[f64], hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz;
    corners
        .iter()
        .map(|c| {
            let wc = std::f64::consts::TAU * c;
            2.0 * wc / (wc * wc + w * w)
        })
        .sum()
}

/// `(c - z^-1) / (1 - c z^-1)`: the bilinear first-order all-pass with its
/// corner pre-warped.
#[derive(Clone, Copy, Default)]
struct Allpass {
    c: f64,
    x1: f64,
    y1: f64,
}
impl Allpass {
    fn new(hz: f64, rate: f64) -> Self {
        let k = (std::f64::consts::PI * hz.min(0.45 * rate) / rate).tan();
        Self {
            c: (1.0 - k) / (1.0 + k),
            x1: 0.0,
            y1: 0.0,
        }
    }
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.c * (x + self.y1) - self.x1;
        self.x1 = x;
        self.y1 = if y.abs() < 1e-30 { 0.0 } else { y };
        self.y1
    }
}

/// First-order shelf: gain `dc` below `hz`, `hf` above.
#[derive(Clone, Copy, Default)]
struct Shelf {
    b0: f64,
    b1: f64,
    a1: f64,
    x1: f64,
    y1: f64,
}
impl Shelf {
    fn tune(&mut self, dc: f64, hf: f64, hz: f64, rate: f64) {
        let k = (std::f64::consts::PI * hz.min(0.45 * rate) / rate).tan();
        self.b0 = (hf + dc * k) / (1.0 + k);
        self.b1 = (dc * k - hf) / (1.0 + k);
        self.a1 = (k - 1.0) / (1.0 + k);
    }
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = if y.abs() < 1e-30 { 0.0 } else { y };
        self.y1
    }
}

pub(crate) struct Plate {
    rate: f64,
    p: [Smooth; 6],
    low_cut: Biquad,
    top: Biquad,
    pre: DelayLine,
    /// The predelay read now and the one faded to (frames), and the fade's
    /// frames left.
    pre_now: usize,
    pre_next: usize,
    fade_left: u32,
    /// The drive's copies of the law, each fed the previous copy's output
    /// of one frame before (a frame of delay between copies lets the copies
    /// run side by side: 7 frames in all, nothing audible).
    input: [[Allpass; 8]; INPUT_CASCADES],
    between: [f64; INPUT_CASCADES],
    loops: [[Allpass; 8]; LINES],
    lines: [DelayLine; LINES],
    lengths: [usize; LINES],
    damping: [Shelf; LINES],
    out_gain: f64,
    countdown: u32,
}
impl Plate {
    pub fn new(rate: f64, v: &[f64]) -> Self {
        let p = std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing));
        let lengths = BULK_MS.map(|ms| ((ms / 1000.0 * rate).round() as usize).max(2));
        let pre_frames = (PARAMS[1].max * rate).ceil() as usize + 4;
        let pre = ((v[1] * rate).round() as usize).min(pre_frames - 2);
        let mut plate = Self {
            rate,
            p,
            low_cut: Biquad::new(
                Coefficients::rbj(
                    Kind::Highpass,
                    rate,
                    v[4].min(0.45 * rate),
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ),
            top: Biquad::new(
                Coefficients::rbj(
                    Kind::Lowpass,
                    rate,
                    DRIVER_HZ.min(0.45 * rate),
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ),
            pre: DelayLine::new(pre_frames),
            pre_now: pre,
            pre_next: pre,
            fade_left: 0,
            input: std::array::from_fn(|_| CORNERS_HZ.map(|c| Allpass::new(c, rate))),
            between: [0.0; INPUT_CASCADES],
            loops: std::array::from_fn(|l| {
                std::array::from_fn(|i| Allpass::new(CORNERS_HZ[i] * SPREAD[l], rate))
            }),
            lines: lengths.map(|n| DelayLine::new(n + 2)),
            lengths,
            damping: [Shelf::default(); LINES],
            out_gain: 0.0,
            countdown: 0,
        };
        plate.derive();
        plate
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    /// Each loop's gain and shelf from the decay and damping; the low cut.
    fn derive(&mut self) {
        let rate = self.rate;
        let decay = self.p[0].value.max(0.05);
        let ratio = 1.0 - 0.9 * self.p[2].value.clamp(0.0, 1.0);
        for l in 0..LINES {
            let corners = CORNERS_HZ.map(|c| c * SPREAD[l]);
            let seconds = self.lengths[l] as f64 / rate + group_delay(&corners, 1000.0);
            let dc = 10f64.powf(-3.0 * seconds / decay);
            let hf = 10f64.powf(-3.0 * seconds / (decay * ratio.max(0.05)));
            self.damping[l].tune(dc, hf, self.p[3].value, rate);
        }
        self.out_gain = LEVEL * 1.8 * (2.0 / decay.max(0.2)).powf(0.25) / (LINES as f64).sqrt();
        let low = Coefficients::rbj(
            Kind::Highpass,
            rate,
            self.p[4].value.min(0.45 * rate),
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        self.low_cut.retune(low);
    }
    fn control(&mut self) {
        let moving =
            self.p[0].moving() || self.p[2].moving() || self.p[3].moving() || self.p[4].moving();
        for p in self.p.iter_mut() {
            p.advance(CONTROL_FRAMES);
        }
        if moving {
            self.derive();
        }
        let want =
            ((self.p[1].value * self.rate).round() as usize).min(self.pre.capacity() as usize - 2);
        if self.fade_left == 0 && want != self.pre_now {
            self.pre_next = want;
            self.fade_left = (FADE_SECONDS * self.rate) as u32;
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let mono = 0.5 * (x[0] + x[1]);
        let driven = self.top.process(self.low_cut.process(mono));
        self.pre.push(driven);
        let mut d = if self.fade_left > 0 {
            let total = (FADE_SECONDS * self.rate) as u32;
            let t = 1.0 - f64::from(self.fade_left) / f64::from(total.max(1));
            self.fade_left -= 1;
            let a = f64::from(self.pre.tap(self.pre_now));
            let b = f64::from(self.pre.tap(self.pre_next));
            if self.fade_left == 0 {
                self.pre_now = self.pre_next;
            }
            a + (b - a) * t
        } else {
            f64::from(self.pre.tap(self.pre_now))
        };
        let mut v: [f64; INPUT_CASCADES] =
            std::array::from_fn(|k| if k == 0 { d } else { self.between[k - 1] });
        for stage in 0..CORNERS_HZ.len() {
            for (k, copy) in self.input.iter_mut().enumerate() {
                v[k] = copy[stage].process(v[k]);
            }
        }
        self.between = v;
        d = v[INPUT_CASCADES - 1];
        // Each loop: its bulk delay, its dispersion, its damping.
        // Stage by stage across the loops: eight independent chains in step.
        let mut r: [f64; LINES] =
            std::array::from_fn(|l| f64::from(self.lines[l].tap(self.lengths[l] - 1)));
        for stage in 0..CORNERS_HZ.len() {
            for l in 0..LINES {
                r[l] = self.loops[l][stage].process(r[l]);
            }
        }
        for l in 0..LINES {
            r[l] = self.damping[l].process(r[l]);
        }
        let (mut left, mut right) = (0.0, 0.0);
        for l in 0..LINES {
            left += LEFT[l] * r[l];
            right += RIGHT[l] * r[l];
        }
        // Hadamard mix (orthonormal), then back into the loops with the drive.
        let mut h = r;
        let mut span = 1;
        while span < LINES {
            for i in (0..LINES).step_by(2 * span) {
                for j in i..i + span {
                    let (a, b) = (h[j], h[j + span]);
                    h[j] = a + b;
                    h[j + span] = a - b;
                }
            }
            span *= 2;
        }
        let norm = 1.0 / (LINES as f64).sqrt();
        for l in 0..LINES {
            self.lines[l].push((h[l] * norm + d * 0.5 * INJECT[l]) as f32);
        }
        let g = self.out_gain;
        let (mid, side) = (
            0.5 * (left + right) * g,
            0.5 * (left - right) * g * self.p[5].value,
        );
        [(mid + side) as f32, (mid - side) as f32]
    }
    /// Whether, fed exact silence, the plate plays exact zeros from here on
    /// and only its control clock moves ([`Self::idle`]): the plate, the
    /// drive's dispersion and every filter hold nothing, and no predelay
    /// cross-fade is under way or due.
    pub fn rests(&self) -> bool {
        let want =
            ((self.p[1].value * self.rate).round() as usize).min(self.pre.capacity() as usize - 2);
        self.fade_left == 0
            && want == self.pre_now
            && !self.p[1].moving()
            && self.between.iter().all(|v| *v == 0.0)
            && self.input.iter().chain(&self.loops).flatten().all(|a| a.x1 == 0.0 && a.y1 == 0.0)
            && self.damping.iter().all(|s| s.x1 == 0.0 && s.y1 == 0.0)
            && self.low_cut.faint()
            && self.top.faint()
            && self.pre.is_clear()
            && self.lines.iter().all(DelayLine::is_clear)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock, as `process` runs it.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        self.low_cut.idle();
        self.top.idle();
    }
    pub fn tail_frames(&self) -> u64 {
        // The slowest loop at the longest decay with the lows' extra length,
        // down 90 dB past the predelay.
        let decay = PARAMS[0].max * 1.25 * 1.5;
        ((decay + PARAMS[1].max) * self.rate) as u64
    }
    pub fn reset(&mut self) {
        self.pre.clear();
        for l in self.lines.iter_mut() {
            l.clear();
        }
        self.between = [0.0; INPUT_CASCADES];
        for a in self
            .input
            .iter_mut()
            .flatten()
            .chain(self.loops.iter_mut().flatten())
        {
            a.x1 = 0.0;
            a.y1 = 0.0;
        }
        for s in self.damping.iter_mut() {
            s.x1 = 0.0;
            s.y1 = 0.0;
        }
        self.low_cut.reset();
        self.top.reset();
        self.pre_now = self.pre_next;
        self.fade_left = 0;
    }
}
