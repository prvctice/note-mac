//! `reverb` (`algorithm: "fdn"`): an eight-line feedback delay network.
//!
//! - **Predelay** then **early reflections**: eight taps 7-79 ms (scaled by
//!   `size`) alternating left and right, at `early`.
//! - **Input**: a low cut and high cut, then four Schroeder all-passes per
//!   channel (`diffusion`) smear the onset.
//! - **Late field**: eight delay lines (31-73 ms times the size factor,
//!   which runs from 0.3 at size 0 to 1.8 at size 1, see [`size_factor`])
//!   mixed by an orthonormal 8x8 Hadamard matrix and fed with varied signs,
//!   so a mono input is not a Hadamard eigenvector and the echo density
//!   builds at once. Each line's loop gain gives exactly `decay` seconds of
//!   RT60 for its length (Jot): `10^(-3 L / (rate T60))`. A first-order
//!   shelf in each loop makes frequencies above `damping_hz` decay
//!   `1 - 0.9 damping` times as long, so damping does not depend on the
//!   sample rate.
//! - **Whole-sample lines**: the four unmodulated lines are whole samples
//!   long and read without interpolation, and the four modulated lines
//!   (slow sines, up to 0.6 ms at `modulation` 1, so long tails do not ring
//!   metallic) are read through first-order all-pass interpolation, which
//!   passes every frequency at unit gain. No loop loses top end to its
//!   reads, so the decay at 10 kHz is `decay` at every rate and size.
//! - **Size and predelay never bend pitch.** A delay that glides shifts the
//!   pitch of everything inside it (Doppler), so neither glides: when
//!   `size` or `predelay` changes, every delay (lines, early taps and the
//!   predelay) jumps to its new whole-sample length by a 30 ms linear
//!   cross-fade between the old and new read points, at the pitch it had.
//!   The cross-fade dips an uncorrelated tail by at most 3 dB at its middle
//!   (about 1.8 dB on average over the fade).
//! - **Output**: two orthogonal sign patterns over the lines decorrelate
//!   left and right; `width` scales the side signal.
//! - **Longer lows** (`bass_ratio`, 1 by default): a second first-order
//!   shelf in each loop, at 200 Hz, makes the lows decay `bass_ratio` times
//!   as long as `decay` (a hall's bass ratio, Beranek: 1.1-1.25).
//! - **Mono lows** (`mono_below`, off at 20 Hz): a Linkwitz-Riley
//!   crossover (fourth order) there splits the wet mid and side; the side's
//!   low band is dropped and the mid's raised to carry its power, so the
//!   room's low end is kept, in the middle, as a real room's reverberant lows are heard on
//!   headphones without the swim of a wide decorrelated bass. Use it in
//!   place of `low_cut`, which removes the room's lows from its input
//!   (docs/piano/LIVE.md, 13).
use super::util::{DelayLine, Lfo, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};

pub(crate) const PARAMS: [Param; 14] = [
    Param::new("size", "", 0.0, 1.0, 0.5, 0.3),
    Param::new("decay", "s", 0.1, 20.0, 1.8, 0.05),
    Param::new("predelay", "s", 0.0, 0.3, 0.02, 0.1),
    Param::new("damping", "", 0.0, 1.0, 0.4, 0.05),
    Param::new("damping_hz", "Hz", 500.0, 16000.0, 4500.0, 0.05),
    Param::new("diffusion", "", 0.0, 1.0, 0.7, 0.05),
    Param::new("modulation", "", 0.0, 1.0, 0.3, 0.05),
    Param::new("width", "", 0.0, 1.0, 1.0, 0.03),
    Param::new("early", "", 0.0, 1.0, 0.3, 0.03),
    Param::new("low_cut", "Hz", 20.0, 1000.0, 80.0, 0.03),
    Param::new("high_cut", "Hz", 1000.0, 20000.0, 12000.0, 0.03),
    Param::new("mono_below", "Hz", 20.0, 1000.0, 20.0, 0.03),
    Param::new("bass_ratio", "", 0.5, 2.0, 1.0, 0.05),
    Param::new("mix", "", 0.0, 1.0, 0.25, 0.03),
];
const LINES: usize = 8;
const LENGTHS_MS: [f64; LINES] = [31.71, 37.33, 41.87, 47.13, 53.29, 59.93, 67.73, 73.11];
const DIFFUSERS_MS: [f64; 4] = [4.771, 3.595, 12.73, 9.307];
const EARLY_MS: [f64; 8] = [7.1, 11.3, 17.9, 23.3, 31.7, 43.1, 59.3, 79.1];
const EARLY_GAIN: [f64; 8] = [0.84, 0.72, 0.63, 0.56, 0.47, 0.40, 0.32, 0.26];
const MOD_HZ: [f64; 4] = [0.31, 0.47, 0.73, 1.07];
/// How much later each early reflection arrives from the opposite side's
/// source: 62.5 us, three frames at 48 kHz (whole frames at every rate;
/// counted in frames it was half as long at 96 kHz, which moved the
/// reflections' comb notch from 8 to 16 kHz and raised their energy by
/// about 2 dB against 48 kHz).
const CROSS_SECONDS: f64 = 3.0 / 48000.0;
const MAX_PREDELAY: f64 = 0.3;
const MAX_MOD_MS: f64 = 0.6;
/// Signs of the left and right output taps (orthogonal rows).
const LEFT: [f64; LINES] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const RIGHT: [f64; LINES] = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
/// Signs of the input injection into the lines: no Hadamard row, so a mono
/// input spreads over every line from the first pass.
const INJECT: [f64; LINES] = [1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, -1.0];
/// Size and predelay changes cross-fade over this long.
const FADE_SECONDS: f64 = 0.03;
/// The size factor at size 0 and 1.
const MIN_FACTOR: f64 = 0.3;
const MAX_FACTOR: f64 = 1.8;
/// The `bass_ratio` shelf's corner.
const BASS_HZ: f64 = 200.0;

/// The delay-length scale for `size`: 0.3 at 0 (lines 9.5-22 ms, the
/// shortest that do not ring as combs) to 1.8 at 1, exponentially.
pub fn size_factor(size: f64) -> f64 {
    MIN_FACTOR * (MAX_FACTOR / MIN_FACTOR).powf(size.clamp(0.0, 1.0))
}

/// Every delay of the network in whole frames: the late lines' loop
/// lengths, the early taps (predelay included) and the predelay.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Lengths {
    late: [usize; LINES],
    early: [usize; 8],
    pre: usize,
}
impl Lengths {
    fn new(size: f64, predelay: f64, rate: f64) -> Self {
        let factor = size_factor(size);
        let pre = (predelay.clamp(0.0, MAX_PREDELAY) * rate).round() as usize;
        Self {
            late: LENGTHS_MS.map(|ms| ((ms / 1000.0 * factor * rate).round() as usize).max(2)),
            early: EARLY_MS.map(|ms| pre + ((ms / 1000.0 * factor * rate).round() as usize).max(1)),
            pre,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Shelf {
    b0: f64,
    b1: f64,
    a1: f64,
    x1: f64,
    y1: f64,
}
impl Shelf {
    /// First-order shelf: gain `dc` below `hz`, `hf` above (bilinear,
    /// prewarped at `hz`).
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

struct Allpass {
    line: DelayLine,
    delay: usize,
}
impl Allpass {
    #[inline]
    fn process(&mut self, x: f64, g: f64) -> f64 {
        let delayed = f64::from(self.line.tap(self.delay - 1));
        let v = x + g * delayed;
        self.line.push(v as f32);
        delayed - g * v
    }
}

pub(crate) struct Reverb {
    rate: f64,
    p: [Smooth; 13],
    pre: [DelayLine; 2],
    low_cut: [Biquad; 2],
    high_cut: [Biquad; 2],
    /// The crossover at `mono_below`: two cascaded Butterworth high-passes
    /// and low-passes (Linkwitz-Riley, fourth order) for the wet side and
    /// mid: `[side high, side low, mid high, mid low]`, two sections each.
    mono: [[Biquad; 2]; 4],
    /// Running powers of the wet's low mid and low side (30 ms), and the
    /// one-pole coefficient.
    low_power: [f64; 2],
    power_k: f64,
    diffusers: [[Allpass; 4]; 2],
    lines: [DelayLine; LINES],
    /// The lengths read now and, while `fade` < 1, the ones faded to.
    now: Lengths,
    next: Lengths,
    fade: f64,
    fade_step: f64,
    /// The modulated lines' all-pass interpolators (previous outputs), one
    /// per read point (now, next).
    interpolators: [[f64; 2]; 4],
    damping: [Shelf; LINES],
    /// Each loop's low shelf (`bass_ratio`; unity when 1).
    bass: [Shelf; LINES],
    lfo: [Lfo; 4],
    out_gain: f64,
    /// [`CROSS_SECONDS`] in whole frames.
    cross: usize,
    countdown: u32,
}

/// Read a late line `length` frames long, `modulation` frames (>= 0)
/// longer, before this frame's write: whole samples when unmodulated,
/// first-order all-pass interpolation otherwise (unit gain at every
/// frequency; the fraction is kept in 0.5..1.5, where the all-pass is
/// best damped).
#[inline]
fn late_read(line: &DelayLine, length: usize, modulation: f64, state: &mut f64) -> f64 {
    if modulation <= 0.0 {
        *state = f64::from(line.tap(length - 1));
        return *state;
    }
    let delay = (length - 1) as f64 + modulation;
    let whole = (delay - 0.5).floor();
    let fraction = delay - whole;
    let eta = (1.0 - fraction) / (1.0 + fraction);
    let i = whole as usize;
    let y = eta * f64::from(line.tap(i)) + f64::from(line.tap(i + 1)) - eta * *state;
    *state = if y.abs() < 1e-30 { 0.0 } else { y };
    *state
}

#[inline]
fn hadamard(x: &mut [f64; LINES]) {
    let mut h = 1;
    while h < LINES {
        let mut i = 0;
        while i < LINES {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
            i += h * 2;
        }
        h *= 2;
    }
    let scale = 1.0 / (LINES as f64).sqrt();
    for v in x.iter_mut() {
        *v *= scale;
    }
}

impl Reverb {
    pub fn new(rate: f64, seed: u64, v: &[f64]) -> Self {
        let p: [Smooth; 13] = std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing));
        let pre_frames = ((MAX_PREDELAY + EARLY_MS[7] / 1000.0 * MAX_FACTOR + CROSS_SECONDS) * rate)
            as usize
            + 8;
        let line_frames =
            |ms: f64| ((ms / 1000.0 * MAX_FACTOR + MAX_MOD_MS / 1000.0) * rate) as usize + 8;
        let diffuser = |ms: f64, spread: f64| {
            let delay = ((ms * spread / 1000.0) * rate).round().max(2.0) as usize;
            Allpass {
                line: DelayLine::new(delay + 2),
                delay,
            }
        };
        let lengths = Lengths::new(v[0], v[2], rate);
        // Seeded LFO phases: two reverbs with different seeds differ.
        let mut phase = super::util::Rng::new(seed);
        let mut reverb = Self {
            rate,
            pre: [DelayLine::new(pre_frames), DelayLine::new(pre_frames)],
            low_cut: [Biquad::new(
                Coefficients::rbj(
                    Kind::Highpass,
                    rate,
                    v[9],
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            high_cut: [Biquad::new(
                Coefficients::rbj(
                    Kind::Lowpass,
                    rate,
                    v[10],
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            mono: {
                let c = |kind| {
                    Biquad::new(
                        Coefficients::rbj(kind, rate, v[11], std::f64::consts::FRAC_1_SQRT_2, 0.0)
                            .unwrap(),
                    )
                };
                [
                    [c(Kind::Highpass), c(Kind::Highpass)],
                    [c(Kind::Lowpass), c(Kind::Lowpass)],
                    [c(Kind::Highpass), c(Kind::Highpass)],
                    [c(Kind::Lowpass), c(Kind::Lowpass)],
                ]
            },
            low_power: [0.0; 2],
            power_k: 1.0 - (-1.0 / (0.03 * rate)).exp(),
            diffusers: [
                DIFFUSERS_MS.map(|ms| diffuser(ms, 1.0)),
                DIFFUSERS_MS.map(|ms| diffuser(ms, 1.071)),
            ],
            lines: LENGTHS_MS.map(|ms| DelayLine::new(line_frames(ms))),
            now: lengths,
            next: lengths,
            fade: 1.0,
            fade_step: 1.0 / (FADE_SECONDS * rate).max(1.0),
            interpolators: [[0.0; 2]; 4],
            damping: [Shelf::default(); LINES],
            bass: [Shelf::default(); LINES],
            lfo: std::array::from_fn(|_| Lfo::new(phase.unit())),
            out_gain: 0.0,
            cross: ((CROSS_SECONDS * rate).round() as usize).max(1),
            countdown: 0,
            p,
        };
        reverb.derive();
        reverb
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    fn derive(&mut self) {
        let rate = self.rate;
        let decay = self.p[1].value;
        let hf_decay = decay * (1.0 - 0.9 * self.p[3].value);
        let corner = self.p[4].value;
        // Loop gains for the lengths being faded to (the ones that stay).
        let low_decay = decay * self.p[12].value;
        for ((damping, bass), length) in self
            .damping
            .iter_mut()
            .zip(self.bass.iter_mut())
            .zip(self.next.late)
        {
            let frames = length as f64;
            let dc = 10.0_f64.powf(-3.0 * frames / (rate * decay));
            let hf = 10.0_f64.powf(-3.0 * frames / (rate * hf_decay));
            damping.tune(dc, hf, corner, rate);
            let low = 10.0_f64.powf(-3.0 * frames / (rate * low_decay));
            bass.tune(low / dc, 1.0, BASS_HZ, rate);
        }
        // About unit energy for a 2 s decay, so `mix` 0.5 sets the reverb's
        // energy near the dry sound's; longer decays grow as the fourth
        // root, not the square root, of their length.
        self.out_gain = 1.8 * (2.0 / decay.max(0.2)).powf(0.25);
        let low = Coefficients::rbj(
            Kind::Highpass,
            rate,
            self.p[9].value,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        let high = Coefficients::rbj(
            Kind::Lowpass,
            rate,
            self.p[10].value,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        for f in self.low_cut.iter_mut() {
            f.retune(low);
        }
        for f in self.high_cut.iter_mut() {
            f.retune(high);
        }
        let corner = self.p[11].value;
        let hp = Coefficients::rbj(
            Kind::Highpass,
            rate,
            corner,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        let lp = Coefficients::rbj(
            Kind::Lowpass,
            rate,
            corner,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        for (k, pair) in self.mono.iter_mut().enumerate() {
            for f in pair.iter_mut() {
                f.retune(if k % 2 == 0 { hp } else { lp });
            }
        }
    }
    fn control(&mut self) {
        let mut changed = false;
        // Size and predelay jump (by a cross-fade) to their targets; the
        // rest glide.
        if self.fade >= 1.0 {
            let want = Lengths::new(self.p[0].target(), self.p[2].target(), self.rate);
            if want != self.now {
                self.next = want;
                self.fade = 0.0;
                // The new read points' interpolators start from the old.
                for state in self.interpolators.iter_mut() {
                    state[1] = state[0];
                }
                changed = true;
            }
        }
        if self.p.iter().any(Smooth::moving) {
            for p in self.p.iter_mut() {
                p.advance(CONTROL_FRAMES);
            }
            changed = true;
        }
        if changed {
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
        let rate = self.rate;
        let diffusion = 0.72 * self.p[5].value;
        let modulation = self.p[6].value * MAX_MOD_MS / 1000.0 * rate;
        // The cross-fade's weights for the old and new read points.
        let fading = self.fade < 1.0;
        let t = self.fade;
        let (now, next) = (self.now, self.next);
        // Input filtering and predelay.
        let mut early = [0.0f64; 2];
        let mut input = [0.0f64; 2];
        for ch in 0..2 {
            // The low cut is off at 20 Hz, the high cut at 20 kHz.
            let mut filtered = x[ch];
            if self.p[9].value > 20.0 {
                filtered = self.low_cut[ch].process(filtered);
            }
            if self.p[10].value < 20000.0 {
                filtered = self.high_cut[ch].process(filtered);
            }
            self.pre[ch].push(filtered);
            input[ch] = f64::from(self.pre[ch].tap(now.pre));
            if fading {
                input[ch] += t * (f64::from(self.pre[ch].tap(next.pre)) - input[ch]);
            }
        }
        let early_level = self.p[8].value;
        if early_level > 0.0 {
            let cross = self.cross;
            let reflection = |pre: &[DelayLine; 2], ch: usize, d: usize| {
                // Each reflection arrives from the opposite side's source too.
                f64::from(pre[ch].tap(d)) * 0.7 + f64::from(pre[1 - ch].tap(d + cross)) * 0.3
            };
            for (k, gain) in EARLY_GAIN.iter().enumerate() {
                let ch = k % 2;
                let mut s = reflection(&self.pre, ch, now.early[k]);
                if fading {
                    s += t * (reflection(&self.pre, ch, next.early[k]) - s);
                }
                early[ch] += s * gain * early_level;
            }
        }
        // Diffusion.
        if diffusion > 0.0 {
            for (diffusers, sample) in self.diffusers.iter_mut().zip(input.iter_mut()) {
                for ap in diffusers.iter_mut() {
                    *sample = ap.process(*sample, diffusion);
                }
            }
        }
        // Late field.
        let mut y = [0.0f64; LINES];
        for i in 0..LINES {
            let mut scratch = [0.0f64; 2];
            let (m, states) = if i % 2 == 1 {
                let m = if modulation > 0.0 {
                    modulation * (1.0 + self.lfo[i / 2].next(MOD_HZ[i / 2], rate))
                } else {
                    0.0
                };
                (m, &mut self.interpolators[i / 2])
            } else {
                (0.0, &mut scratch)
            };
            let mut read = late_read(&self.lines[i], now.late[i], m, &mut states[0]);
            if fading {
                let new = late_read(&self.lines[i], next.late[i], m, &mut states[1]);
                read += t * (new - read);
            }
            y[i] = self.damping[i].process(read);
            if self.p[12].value != 1.0 {
                y[i] = self.bass[i].process(y[i]);
            }
        }
        if fading {
            self.fade = (self.fade + self.fade_step).min(1.0);
            if self.fade >= 1.0 {
                self.now = self.next;
                for state in self.interpolators.iter_mut() {
                    state[0] = state[1];
                }
            }
        }
        let mut late = [0.0f64; 2];
        for i in 0..LINES {
            late[0] += LEFT[i] * y[i];
            late[1] += RIGHT[i] * y[i];
        }
        let mut feedback = y;
        hadamard(&mut feedback);
        for i in 0..LINES {
            let inject = input[i % 2] * 0.5 * INJECT[i];
            self.lines[i].push((feedback[i] + inject) as f32);
        }
        let g = self.out_gain / (LINES as f64).sqrt();
        let wet = [late[0] * g + early[0], late[1] * g + early[1]];
        let mut mid = 0.5 * (wet[0] + wet[1]);
        let mut side = 0.5 * (wet[0] - wet[1]);
        // The low end in the middle at the power it had: the side's lows
        // are removed and the mid's lows raised by the running power ratio
        // (root 2 for an uncorrelated late field, less where the wet is
        // already centred): off at 20 Hz.
        if self.p[11].value > 20.0 {
            let band = |pair: &mut [Biquad; 2], x: f64| {
                let first = pair[0].process(x as f32);
                f64::from(pair[1].process(first))
            };
            let side_high = band(&mut self.mono[0], side);
            let side_low = band(&mut self.mono[1], side);
            let mid_high = band(&mut self.mono[2], mid);
            let mid_low = band(&mut self.mono[3], mid);
            let k = self.power_k;
            self.low_power[0] += k * (mid_low * mid_low - self.low_power[0]);
            self.low_power[1] += k * (side_low * side_low - self.low_power[1]);
            let gain = if self.low_power[0] > 1e-24 {
                ((self.low_power[0] + self.low_power[1]) / self.low_power[0])
                    .sqrt()
                    .min(2.0)
            } else {
                1.0
            };
            side = side_high;
            mid = mid_high + gain * mid_low;
        }
        let side = side * self.p[7].value;
        [(mid + side) as f32, (mid - side) as f32]
    }
    /// Whether, fed exact silence, the reverb plays exact zeros from here
    /// on and only its clocks move ([`Self::idle`]): every line, diffuser
    /// and filter in use holds nothing, and no size or predelay
    /// cross-fade is under way or due.
    pub fn rests(&self) -> bool {
        let clear = |filters: &[Biquad]| filters.iter().all(Biquad::faint);
        self.fade >= 1.0
            && self.interpolators.iter().all(|s| s[0] == 0.0 && s[1] == 0.0)
            && self.damping.iter().all(|s| s.x1 == 0.0 && s.y1 == 0.0)
            && (self.p[12].value == 1.0 || self.bass.iter().all(|s| s.x1 == 0.0 && s.y1 == 0.0))
            && (self.p[9].value <= 20.0 || clear(&self.low_cut))
            && (self.p[10].value >= 20000.0 || clear(&self.high_cut))
            && (self.p[11].value <= 20.0
                || self.mono.iter().all(|pair| clear(pair)))
            && Lengths::new(self.p[0].target(), self.p[2].target(), self.rate) == self.now
            && self.pre.iter().chain(&self.lines).all(DelayLine::is_clear)
            && (self.p[5].value <= 0.0 || self.diffusers.iter().flatten().all(|d| d.line.is_clear()))
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock and the modulation's phases move as `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let modulation = self.p[6].value * MAX_MOD_MS / 1000.0 * self.rate;
        if modulation > 0.0 {
            for (lfo, hz) in self.lfo.iter_mut().zip(MOD_HZ) {
                lfo.skip(hz, self.rate);
            }
        }
        // The input and crossover filters' decay, as `process` runs them.
        if self.p[9].value > 20.0 {
            self.low_cut.iter_mut().for_each(Biquad::idle);
        }
        if self.p[10].value < 20000.0 {
            self.high_cut.iter_mut().for_each(Biquad::idle);
        }
        if self.p[11].value > 20.0 {
            self.mono.iter_mut().flatten().for_each(Biquad::idle);
            let k = self.power_k;
            for p in self.low_power.iter_mut() {
                *p += k * (0.0 - *p);
            }
        }
    }
    pub fn tail_frames(&self) -> u64 {
        let rate = self.rate;
        let max_line = LENGTHS_MS[7] / 1000.0 * size_factor(self.p[0].target()) * rate;
        // To -120 dB: twice the RT60, plus the predelay and the longest line.
        let longest = self.p[1].target() * self.p[12].target().max(1.0);
        (self.p[2].target() * rate + max_line + 2.0 * longest * rate) as u64
    }
    pub fn reset(&mut self) {
        for l in self.pre.iter_mut().chain(self.lines.iter_mut()) {
            l.clear();
        }
        for d in self.diffusers.iter_mut().flatten() {
            d.line.clear();
        }
        for f in self.low_cut.iter_mut().chain(self.high_cut.iter_mut()) {
            f.reset();
        }
        for f in self.mono.iter_mut().flatten() {
            f.reset();
        }
        self.low_power = [0.0; 2];
        for s in self.damping.iter_mut().chain(self.bass.iter_mut()) {
            s.x1 = 0.0;
            s.y1 = 0.0;
        }
        self.interpolators = [[0.0; 2]; 4];
    }
}
