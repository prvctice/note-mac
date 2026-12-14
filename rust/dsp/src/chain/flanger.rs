//! `flanger`: tape flanging, the effect two tape machines made before any
//! pedal did: the same music on two decks, one slowed by a thumb on its
//! reel flange, summed. A short delay `d` summed with the dry sound is a
//! comb: notches at odd multiples of `1 / (2 d)`, evenly spaced in Hz (the
//! metallic, harmonic "jet" a phaser's few notches do not make).
//!
//! The swept delay is `d = delay (1 + depth m)` (`delay` 0.1..10 ms,
//! `depth` 0..1, so `d` spans up to 0..2 `delay`), `m` the rounded triangle
//! of the phaser (`sin(pi/2 tri)`) at `rate`. `spread` puts the right
//! side's sweep up to half a cycle behind the left. The sweep is computed
//! every [`CONTROL_FRAMES`] frames and the delay interpolated linearly per
//! frame, and every control glides, so the sweep never steps.
//!
//! **The read is a windowed sinc**, not a cubic: a swept read is a
//! resampler, and a cubic's error at a moving fraction is a sideband
//! family around every high partial (measured: -26 dB under a 10 kHz sine
//! at 44.1 kHz, swept 0-10 ms at 0.5 Hz). Here [`TAPS`] taps of a
//! Kaiser-windowed sinc, tabulated at [`PHASES`] fractions and blended
//! linearly between them, keep it 67 dB down at 10 kHz, 81 dB at 5 kHz
//! and 90 dB at 1 kHz (the same sweep, 44.1-96 kHz). The kernel reaches [`TAPS`]/2 frames ahead, so both decks and the
//! dry path run [`LATENCY`] frames late (the chain lines the dry signal up
//! for `mix`).
//!
//! **Feedback** (`feedback`, -0.95..0.95: negative inverts it) returns the
//! swept read to the line's input through a rational tanh, so the comb's
//! peaks ring toward self-oscillation but never past it: the returned
//! signal is held under 1 and the loop's gain under 0.95. The loop is the
//! swept delay plus [`LOOP_SECONDS`] (the kernel's reach and the frame the
//! returned sample waits, as at 48 kHz) at every rate: counted in frames,
//! it was half as long at 96 kHz, and the comb's resonances moved (at
//! feedback 0.85 a held 1 kHz tone swung 8.6 dB at 96 kHz, 10.6 at 48 and
//! 11.1 at 44.1).
//!
//! **Through zero** (`through_zero: true`): the second deck. The dry sound
//! is itself delayed by `delay` (the reference deck) and the swept deck,
//! in opposite polarity, moves around it: their difference in time passes
//! through zero twice a cycle (`depth` above 0), and there the two cancel
//! completely, the null of tape flanging. The wet sound then runs `delay`
//! behind the input (blend it at `mix` 1; below 1 the undelayed dry combs
//! with it).
//!
//! The output is the deck sum halved: `(x + read) / 2`, or `(reference -
//! read) / 2` through zero; `mix` 1 is the whole effect, 0 the dry sound.
use super::util::{DelayLine, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use std::f64::consts::PI;

pub(crate) const PARAMS: [Param; 7] = [
    Param::new("delay", "ms", 0.1, 10.0, 2.0, 0.1),
    Param::new("depth", "", 0.0, 1.0, 0.7, 0.05),
    Param::new("rate", "Hz", 0.02, 5.0, 0.2, 0.1),
    Param::new("feedback", "", -0.95, 0.95, 0.0, 0.03),
    Param::new("spread", "", 0.0, 1.0, 0.0, 0.05),
    Param::new("tone", "Hz", 1000.0, 20000.0, 20000.0, 0.03),
    Param::MIX,
];
/// The longest the line is read (ms): twice the longest `delay`.
const LONGEST_MS: f64 = 20.0;
/// The read kernel's length, its tabulated fractions and its window.
pub const TAPS: usize = 16;
pub const PHASES: usize = 256;
const KAISER_BETA: f64 = 8.0;
/// Frames every path runs late (the kernel's reach ahead).
pub const LATENCY: usize = TAPS / 2;
/// The feedback loop's length beyond the swept delay (seconds): at 48 kHz
/// the kernel's reach ([`LATENCY`]) and the frame the returned sample waits.
pub const LOOP_SECONDS: f64 = (LATENCY + 1) as f64 / 48000.0;

/// The tabulated read kernel: row `p` holds the weights of the samples
/// `TAPS/2 - 1` frames newer to `TAPS/2` frames older than the integer
/// part, for a fraction `p / PHASES`; rows sum to 1.
pub(crate) struct Kernel {
    rows: Box<[[f32; TAPS]]>,
}
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..40 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}
impl Kernel {
    pub fn new() -> Self {
        let half = (TAPS / 2) as f64;
        let rows = (0..=PHASES)
            .map(|p| {
                let frac = p as f64 / PHASES as f64;
                let mut row = [0.0f64; TAPS];
                for (k, w) in row.iter_mut().enumerate() {
                    // Sample k sits at delay (integer part) + k - (TAPS/2 - 1).
                    let t = k as f64 - (half - 1.0) - frac;
                    let sinc = if t.abs() < 1e-12 {
                        1.0
                    } else {
                        (PI * t).sin() / (PI * t)
                    };
                    let r = t / half;
                    let window = if r.abs() >= 1.0 {
                        0.0
                    } else {
                        bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / bessel_i0(KAISER_BETA)
                    };
                    *w = sinc * window;
                }
                let sum: f64 = row.iter().sum();
                row.map(|w| (w / sum) as f32)
            })
            .collect();
        Self { rows }
    }
    /// The line's sample `delay` frames (at least `TAPS/2 - 1`) before the
    /// last push.
    #[inline]
    fn read(&self, line: &DelayLine, delay: f64) -> f32 {
        let whole = delay.floor();
        let position = (delay - whole) * PHASES as f64;
        let p = (position as usize).min(PHASES - 1);
        let t = (position - p as f64) as f32;
        let (a, b) = (&self.rows[p], &self.rows[p + 1]);
        let first = whole as usize + 1 - TAPS / 2;
        let mut sum = 0.0f32;
        for k in 0..TAPS {
            let w = a[k] + (b[k] - a[k]) * t;
            sum += w * line.tap(first + k);
        }
        sum
    }
}

/// The sweep's shape (the phaser's): the triangle rounded at its turns.
#[inline]
fn shape(phase: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    (0.5 * PI * (1.0 - 4.0 * (p - 0.5).abs())).sin()
}
/// The swept delay (frames) for a sweep position `m`.
pub fn flanger_delay(delay_ms: f64, depth: f64, m: f64, rate: f64) -> f64 {
    delay_ms * (1.0 + depth * m) / 1000.0 * rate
}
#[inline]
fn soft(v: f64) -> f64 {
    let v = v.clamp(-3.0, 3.0);
    v * (27.0 + v * v) / (27.0 + 9.0 * v * v)
}

pub(crate) struct Flanger {
    rate: f64,
    through_zero: bool,
    delay: Smooth,
    depth: Smooth,
    hz: Smooth,
    feedback: Smooth,
    spread: Smooth,
    tone: Smooth,
    phase: f64,
    /// Each side's swept delay now (frames) and its step per frame.
    at: [f64; 2],
    step: [f64; 2],
    /// The reference deck's delay now (frames) and its step.
    reference: f64,
    reference_step: f64,
    countdown: u32,
    lines: [DelayLine; 2],
    kernel: Kernel,
    /// The dry path, [`LATENCY`] frames late.
    dry: [[f32; LATENCY]; 2],
    dry_at: usize,
    returned: [f64; 2],
    /// The feedback's one-pole low-pass (`tone`): coefficient and state.
    lowpass: f64,
    lp: [f64; 2],
    silent: [u32; 2],
    /// Frames the feedback reads further back than the output's read so
    /// the loop is [`LOOP_SECONDS`] longer than the swept delay at every
    /// rate: exactly 0 at 48 kHz (one read serves both), 9 at 96 kHz,
    /// -0.73 at 44.1 kHz.
    loop_extra: f64,
}
impl Flanger {
    pub fn new(rate: f64, through_zero: bool, v: &[f64]) -> Self {
        let loop_extra = (LATENCY + 1) as f64 * (rate / 48000.0 - 1.0);
        // The same as LOOP_SECONDS * rate - (LATENCY + 1), written so it is exactly 0 at 48 kHz.
        debug_assert!((loop_extra - (LOOP_SECONDS * rate - (LATENCY + 1) as f64)).abs() < 1e-6);
        let frames =
            (LONGEST_MS / 1000.0 * rate) as usize + TAPS + 8 + loop_extra.max(0.0).ceil() as usize;
        let mut block = Self {
            rate,
            through_zero,
            delay: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            depth: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            hz: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            feedback: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            spread: Smooth::new(v[4], rate, PARAMS[4].smoothing),
            tone: Smooth::new(v[5], rate, PARAMS[5].smoothing),
            phase: 0.0,
            at: [0.0; 2],
            step: [0.0; 2],
            reference: 0.0,
            reference_step: 0.0,
            countdown: 0,
            lines: [DelayLine::new(frames), DelayLine::new(frames)],
            kernel: Kernel::new(),
            dry: [[0.0; LATENCY]; 2],
            dry_at: 0,
            returned: [0.0; 2],
            lowpass: 0.0,
            lp: [0.0; 2],
            silent: [0; 2],
            loop_extra,
        };
        block.at = block.target();
        block.reference = block.delay.value / 1000.0 * rate + LATENCY as f64;
        block.retone();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.delay.set(value),
            1 => self.depth.set(value),
            2 => self.hz.set(value),
            3 => self.feedback.set(value),
            4 => self.spread.set(value),
            5 => self.tone.set(value),
            _ => {}
        }
    }
    /// The left side's swept delay now (ms): the block's meter.
    pub fn delay_ms(&self) -> f64 {
        (self.at[0] - LATENCY as f64) / self.rate * 1000.0
    }
    pub fn latency(&self) -> usize {
        LATENCY
    }
    pub fn tail_frames(&self) -> u64 {
        // The loop rings at most 0.95 a pass of at most 20 ms: -120 dB in
        // 270 passes.
        let fb = self.feedback.target().abs().max(self.feedback.value.abs());
        let passes = if fb < 1e-3 { 1.0 } else { 6.0 / -fb.log10() };
        (passes * LONGEST_MS / 1000.0 * self.rate) as u64 + 2048
    }
    fn retone(&mut self) {
        let hz = self.tone.value.min(0.45 * self.rate);
        self.lowpass = if self.tone.value >= 19999.0 {
            0.0
        } else {
            (-2.0 * PI * hz / self.rate).exp()
        };
    }
    fn target(&self) -> [f64; 2] {
        let (delay, depth) = (self.delay.value, self.depth.value);
        let offset = 0.5 * self.spread.value;
        let late = LATENCY as f64;
        let highest = self.lines[0].capacity() - TAPS as f64;
        [
            (flanger_delay(delay, depth, shape(self.phase), self.rate).max(0.0) + late)
                .min(highest),
            (flanger_delay(delay, depth, shape(self.phase - offset), self.rate).max(0.0) + late)
                .min(highest),
        ]
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.delay.advance(CONTROL_FRAMES);
            self.depth.advance(CONTROL_FRAMES);
            self.hz.advance(CONTROL_FRAMES);
            self.spread.advance(CONTROL_FRAMES);
            if self.tone.moving() {
                self.tone.advance(CONTROL_FRAMES);
                self.retone();
            }
            self.phase += self.hz.value * f64::from(CONTROL_FRAMES) / self.rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
            let next = self.target();
            let n = f64::from(CONTROL_FRAMES);
            self.step = [(next[0] - self.at[0]) / n, (next[1] - self.at[1]) / n];
            let reference = self.delay.value / 1000.0 * self.rate + LATENCY as f64;
            self.reference_step = (reference - self.reference) / n;
            // In silence, a loop that has fallen 180 dB ends in exact
            // zeros (no denormal crawl; silence out).
            for ch in 0..2 {
                if self.silent[ch] >= CONTROL_FRAMES && self.lp[ch].abs() < 1e-9 {
                    self.returned[ch] = 0.0;
                    self.lp[ch] = 0.0;
                }
            }
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let feedback = self.feedback.next();
        self.reference += self.reference_step;
        let mut y = [0.0f32; 2];
        for (ch, out) in y.iter_mut().enumerate() {
            self.at[ch] += self.step[ch];
            let dry = f64::from(x[ch]);
            if dry == 0.0 {
                self.silent[ch] = self.silent[ch].saturating_add(1);
            } else {
                self.silent[ch] = 0;
            }
            let back = feedback * soft(self.returned[ch]);
            let line = &mut self.lines[ch];
            let back = if dry == 0.0 && back.abs() < 1e-9 {
                0.0
            } else {
                back
            };
            line.push((dry + back) as f32);
            let read = f64::from(self.kernel.read(line, self.at[ch]));
            let late = std::mem::replace(&mut self.dry[ch][self.dry_at], x[ch]);
            // The loop's own read, [`LOOP_SECONDS`] behind the sweep.
            let looped = if self.loop_extra == 0.0 || feedback == 0.0 {
                read
            } else {
                f64::from(self.kernel.read(line, self.at[ch] + self.loop_extra))
            };
            // The returned signal passes the tape's top (`tone`).
            self.lp[ch] = looped + (self.lp[ch] - looped) * self.lowpass;
            self.returned[ch] = self.lp[ch];
            *out = if self.through_zero {
                let reference = f64::from(self.kernel.read(line, self.reference));
                (0.5 * (reference - read)) as f32
            } else {
                (0.5 * (f64::from(late) + read)) as f32
            };
        }
        self.dry_at = (self.dry_at + 1) % LATENCY;
        y
    }
    pub fn reset(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        self.returned = [0.0; 2];
        self.lp = [0.0; 2];
        self.dry = [[0.0; LATENCY]; 2];
    }
}
