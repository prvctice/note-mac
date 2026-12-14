//! `spring`: a spring reverb tank, the one in a guitar amp or an organ
//! (two or three coiled springs between a driving and a pickup
//! transducer, as Accutronics built them for Fender and Hammond).
//!
//! What makes it a spring and not a room or a plate:
//!
//! - **It chirps.** A helical spring carries its low band (below a
//!   transition near 4.5 kHz) dispersively, slower the higher the
//!   frequency, so every transient returns as a rising chirp, and again on
//!   every trip along the spring: the "drip" and "boing". The model (after
//!   Välimäki, Parker and Abel, "Parametric spring reverberation effect",
//!   JAES 2010) puts [`SECTIONS`] stretched first-order all-passes
//!   `(a + z^-K) / (1 + a z^-K)` in each spring's loop, `K` the rate over
//!   twice [`TOP_HZ`] (rounded), so each section's group delay rises from
//!   `K (1 - a) / (1 + a)` at DC to `K (1 + a) / (1 - a)` at the band's
//!   top ([`spring_group_delay`]). `a` is solved at each rate
//!   ([`spring_allpass`]) so that one trip delays 3 kHz [`CHIRP_SECONDS`]
//!   (5 ms) more than 500 Hz, and the top of the band more (4 kHz 7-10
//!   ms). The response's periodic copies above the band are filtered out
//!   with it.
//! - **It is band-limited.** The transducers pass about 100 Hz to 4.5
//!   kHz: the drive is high-passed at [`LOW_HZ`] and low-passed at
//!   [`TOP_HZ`] (24 dB/octave each), and the output low-passed at `tone`
//!   (24 dB/octave, at most [`TOP_HZ`]).
//! - **It is driven.** `drive` (dB) pushes the driving amplifier into the
//!   transducer: a tanh at unity small-signal gain, so it thickens loud
//!   notes without changing quiet ones (after the drive's band-limit, so
//!   its harmonics stay in the band the springs carry).
//! - **Its springs differ.** `springs` (2 or 3) loops of different lengths
//!   ([`TRIP_MS`] at 1 kHz), each with its own dispersion, decay and a
//!   gentle loss of top per trip (a one-pole at [`LOOP_HZ`]); two springs
//!   are left and right, a third shared between them in opposite polarity.
//!
//! `decay` is the RT60 at 1 kHz (each loop's gain from its trip time; the
//! lows, whose trips are a little shorter and lose less top, ring up to
//! about 1.2 times as long, as a tank's do); the
//! input is the mono sum (one transducer). The wet level is normalised so
//! that at the same `decay` and `mix` the tank's energy is about the fdn
//! `reverb`'s. A tank fed exact silence for a full trip after its ring has
//! fallen 140 dB is cleared to exact zeros and idles until sound returns.
use super::util::{DelayLine, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};
use crate::biquad::{Biquad, Coefficients, Kind};
use std::f64::consts::TAU;

pub(crate) const PARAMS: [Param; 5] = [
    Param::new("decay", "s", 0.5, 6.0, 2.0, 0.05),
    Param::new("tone", "Hz", 1000.0, 4500.0, 4500.0, 0.03),
    Param::new("drive_db", "dB", 0.0, 24.0, 6.0, 0.03),
    Param::new("width", "", 0.0, 1.0, 1.0, 0.03),
    Param::MIX,
];
/// The `springs` a tank may have.
pub const SPRINGS: [u8; 2] = [2, 3];
/// Stretched all-pass sections in each spring's loop.
pub const SECTIONS: usize = 96;
/// One trip's chirp: 3 kHz arrives this long after 500 Hz (seconds). The
/// sections' coefficient is solved for it at each rate (the stretch `K` is
/// whole, so the band's top moves a little with the rate).
pub const CHIRP_SECONDS: f64 = 0.005;
/// The band the transducers carry (Hz).
pub const LOW_HZ: f64 = 100.0;
pub const TOP_HZ: f64 = 4500.0;
/// Each spring's trip (ms) at 1 kHz, dispersion included.
pub const TRIP_MS: [f64; 3] = [37.0, 43.5, 51.0];
/// The loss of top per trip.
const LOOP_HZ: f64 = 9000.0;
/// The third spring's share of each side.
const THIRD: f64 = 0.6;
/// Wet level against the `reverb` block's (see `spring_level_matches_the_room`).
const LEVEL: f64 = 1.2;

/// The stretch `K` (frames) at `rate`.
pub fn spring_stretch(rate: f64) -> usize {
    ((rate / (2.0 * TOP_HZ)).round() as usize).max(1)
}
fn group_delay(a: f64, hz: f64, rate: f64) -> f64 {
    let k = spring_stretch(rate) as f64;
    let w = TAU * hz / rate * k;
    SECTIONS as f64 * k * (1.0 - a * a) / (1.0 + 2.0 * a * w.cos() + a * a) / rate
}
/// The sections' coefficient at `rate`: the one (0.05..0.4, where the
/// chirp from 500 Hz to 3 kHz grows with it at every rate) whose chirp is
/// [`CHIRP_SECONDS`]; the top of the band, nearer the transition, chirps
/// more (4 kHz arrives 7-10 ms after 500 Hz, depending on where the whole
/// stretch puts the band's top).
pub fn spring_allpass(rate: f64) -> f64 {
    let chirp = |a: f64| group_delay(a, 3000.0, rate) - group_delay(a, 500.0, rate);
    let (mut lo, mut hi) = (0.05, 0.4);
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if chirp(mid) > CHIRP_SECONDS {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    0.5 * (lo + hi)
}
/// One spring's dispersion delay (seconds) at `hz`: the group delay of
/// [`SECTIONS`] stretched all-passes at `rate`.
pub fn spring_group_delay(hz: f64, rate: f64) -> f64 {
    group_delay(spring_allpass(rate), hz, rate)
}

fn butterworth(kind: Kind, rate: f64, hz: f64, q: f64) -> Biquad {
    Biquad::new(Coefficients::rbj(kind, rate, hz.min(0.45 * rate), q, 0.0).unwrap())
}

pub(crate) struct Spring {
    rate: f64,
    springs: usize,
    stretch: usize,
    allpass: f64,
    decay: Smooth,
    tone: Smooth,
    drive: Smooth,
    width: Smooth,
    /// Each spring's bulk line, its length (frames) and trip (seconds).
    lines: [DelayLine; 3],
    bulk: [usize; 3],
    trip: [f64; 3],
    /// The sections' histories: `[spring][K][section]` of inputs and of
    /// outputs, one shared cursor (every section has the same `K`), each
    /// section's input this frame (the pipeline) and a scratch row.
    xs: Box<[f64]>,
    ys: Box<[f64]>,
    cursor: usize,
    stage: [[f64; SECTIONS]; 3],
    next: [f64; SECTIONS],
    /// Each loop's gain, the top-loss one-pole (coefficient, states) and
    /// what returns to the line's input.
    gain: [f64; 3],
    loss: f64,
    lp: [f64; 3],
    returned: [f64; 3],
    /// The drive's band (two high-pass, two low-pass sections) and the
    /// output's `tone` low-pass (two sections per side).
    band: [Biquad; 4],
    out: [[Biquad; 2]; 2],
    countdown: u32,
    /// Frames of exact silence in with the loop's level under the floor.
    quiet: usize,
    asleep: bool,
    drive_db: super::util::DbGain,
}
impl Spring {
    pub fn new(rate: f64, springs: u8, v: &[f64]) -> Self {
        let springs = usize::from(springs).clamp(2, 3);
        let stretch = spring_stretch(rate);
        let allpass = spring_allpass(rate);
        let dispersion = group_delay(allpass, 1000.0, rate) * rate;
        let mut bulk = [0usize; 3];
        let mut trip = [0.0; 3];
        for s in 0..3 {
            // The pipeline's frames (one a section) are part of the trip.
            let frames = (TRIP_MS[s] / 1000.0 * rate - dispersion - SECTIONS as f64)
                .round()
                .max(1.0);
            bulk[s] = frames as usize;
            trip[s] = (frames + SECTIONS as f64 + dispersion) / rate;
        }
        let history = 3 * SECTIONS * stretch;
        let mut block = Self {
            rate,
            springs,
            stretch,
            allpass,
            decay: Smooth::new(v[0], rate, PARAMS[0].smoothing),
            tone: Smooth::new(v[1], rate, PARAMS[1].smoothing),
            drive: Smooth::new(v[2], rate, PARAMS[2].smoothing),
            width: Smooth::new(v[3], rate, PARAMS[3].smoothing),
            lines: bulk.map(|b| DelayLine::new(b + 1)),
            bulk,
            trip,
            xs: vec![0.0; history].into_boxed_slice(),
            ys: vec![0.0; history].into_boxed_slice(),
            cursor: 0,
            stage: [[0.0; SECTIONS]; 3],
            next: [0.0; SECTIONS],
            gain: [0.0; 3],
            loss: (-TAU * LOOP_HZ.min(0.45 * rate) / rate).exp(),
            lp: [0.0; 3],
            returned: [0.0; 3],
            band: [
                butterworth(Kind::Highpass, rate, LOW_HZ, 0.5412),
                butterworth(Kind::Highpass, rate, LOW_HZ, 1.3066),
                butterworth(Kind::Lowpass, rate, TOP_HZ, 0.5412),
                butterworth(Kind::Lowpass, rate, TOP_HZ, 1.3066),
            ],
            out: [[
                butterworth(Kind::Lowpass, rate, v[1], 0.5412),
                butterworth(Kind::Lowpass, rate, v[1], 1.3066),
            ]; 2],
            countdown: 0,
            drive_db: super::util::DbGain::new(),
            quiet: 0,
            asleep: true,
        };
        block.regain();
        block
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.decay.set(value),
            1 => self.tone.set(value),
            2 => self.drive.set(value),
            3 => self.width.set(value),
            _ => {}
        }
    }
    /// The top loss's gain at `hz`.
    fn loss_at(&self, hz: f64) -> f64 {
        let w = TAU * hz / self.rate;
        let a = self.loss;
        (1.0 - a) / (1.0 - 2.0 * a * w.cos() + a * a).sqrt()
    }
    /// Each loop's gain for the RT60 `decay` at 1 kHz, the top loss's
    /// gain there divided out.
    fn regain(&mut self) {
        let lp = self.loss_at(1000.0);
        for s in 0..3 {
            self.gain[s] = (10f64.powf(-3.0 * self.trip[s] / self.decay.value) / lp).min(0.999);
        }
    }
    /// The slowest RT60 (seconds) of any spring at any frequency of the
    /// band: a trip is longer where it disperses more and its gain is
    /// higher where the top loss is less.
    fn slowest(&self, decay: f64) -> f64 {
        let lp = self.loss_at(1000.0);
        let dispersion = |hz: f64| group_delay(self.allpass, hz, self.rate);
        let mut slowest: f64 = decay;
        for s in 0..self.springs {
            let g = (10f64.powf(-3.0 * self.trip[s] / decay) / lp).min(0.999);
            for hz in [60.0, 150.0, 400.0, 1000.0, 2000.0, 3000.0, 3800.0, 4300.0] {
                let trip = self.trip[s] - dispersion(1000.0) + dispersion(hz);
                let per_trip = (g * self.loss_at(hz)).log10();
                slowest = slowest.max(-3.0 * trip / per_trip);
            }
        }
        slowest
    }
    fn retone(&mut self) {
        let hz = self.tone.value;
        for side in self.out.iter_mut() {
            side[0].retune(
                Coefficients::rbj(
                    Kind::Lowpass,
                    self.rate,
                    hz.min(0.45 * self.rate),
                    0.5412,
                    0.0,
                )
                .unwrap(),
            );
            side[1].retune(
                Coefficients::rbj(
                    Kind::Lowpass,
                    self.rate,
                    hz.min(0.45 * self.rate),
                    1.3066,
                    0.0,
                )
                .unwrap(),
            );
        }
    }
    /// The longest trip (frames), dispersion at its slowest included.
    fn longest(&self) -> usize {
        self.bulk[2] + SECTIONS * (self.stretch * 5 + 1) + 64
    }
    pub fn tail_frames(&self) -> u64 {
        let decay = self.slowest(self.decay.target().max(self.decay.value));
        // From a loop driven past full scale to -140 dB at its slowest
        // decay, then the trip the idle check waits.
        (decay * 170.0 / 60.0 * self.rate) as u64 + 2 * self.longest() as u64
    }
    fn clear(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        self.xs.fill(0.0);
        self.ys.fill(0.0);
        self.stage = [[0.0; SECTIONS]; 3];
        self.lp = [0.0; 3];
        self.returned = [0.0; 3];
        for f in self.band.iter_mut().chain(self.out.iter_mut().flatten()) {
            f.reset();
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            if self.decay.moving() {
                self.decay.advance(CONTROL_FRAMES);
                self.regain();
            }
            if self.tone.moving() {
                self.tone.advance(CONTROL_FRAMES);
                self.retone();
            }
            self.drive.advance(CONTROL_FRAMES);
            self.width.advance(CONTROL_FRAMES);
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let silent = x[0] == 0.0 && x[1] == 0.0;
        if self.asleep {
            if silent {
                return [0.0; 2];
            }
            self.asleep = false;
            self.quiet = 0;
        }
        // The driving transducer: the mono sum, band-limited, driven.
        let mono = 0.5 * (x[0] + x[1]);
        let mut banded = mono;
        for f in self.band.iter_mut() {
            banded = f.process(banded);
        }
        let g = self.drive_db.get(self.drive.value);
        let driven = (g * f64::from(banded)).tanh() / g;
        // Each spring: its line, then its dispersion.
        let mut v = [0.0f64; 3];
        let mut level = 0.0f64;
        for s in 0..self.springs {
            let u = driven + self.gain[s] * self.returned[s];
            level = level.max(u.abs());
            let line = &mut self.lines[s];
            line.push(u as f32);
            v[s] = f64::from(line.tap(self.bulk[s] - 1));
        }
        // The sections run as a pipeline: each takes what the one before
        // it gave a frame ago, so all of them update independently (the
        // frames this adds are taken off the bulk line).
        let k = self.stretch;
        let a = self.allpass;
        let at = self.cursor;
        for (s, vs) in v.iter_mut().enumerate().take(self.springs) {
            let row = (s * k + at) * SECTIONS;
            let xs = &mut self.xs[row..row + SECTIONS];
            let ys = &mut self.ys[row..row + SECTIONS];
            let stage = &mut self.stage[s];
            let out = &mut self.next;
            for m in 0..SECTIONS {
                let y = a * (stage[m] - ys[m]) + xs[m];
                xs[m] = stage[m];
                ys[m] = y;
                out[m] = y;
            }
            stage[0] = *vs;
            stage[1..].copy_from_slice(&out[..SECTIONS - 1]);
            *vs = out[SECTIONS - 1];
        }
        self.cursor = if at + 1 == k { 0 } else { at + 1 };
        for s in 0..self.springs {
            // The trip's loss of top.
            self.lp[s] = v[s] + (self.lp[s] - v[s]) * self.loss;
            self.returned[s] = self.lp[s];
        }
        let (left, right) = if self.springs == 3 {
            let n = 1.0 / (1.0 + THIRD * THIRD).sqrt();
            ((v[0] + THIRD * v[2]) * n, (v[1] - THIRD * v[2]) * n)
        } else {
            (v[0], v[1])
        };
        let width = self.width.value;
        let mid = 0.5 * (left + right);
        let side = 0.5 * (left - right) * width;
        let mut y = [0.0f32; 2];
        for (ch, wet) in [mid + side, mid - side].into_iter().enumerate() {
            let first = self.out[ch][0].process((wet * LEVEL) as f32);
            y[ch] = self.out[ch][1].process(first);
        }
        // Idle once exact silence has run a full trip under -140 dB.
        if silent && level < 1e-7 {
            self.quiet += 1;
            if self.quiet > self.longest() {
                self.clear();
                self.asleep = true;
                return [0.0; 2];
            }
        } else {
            self.quiet = 0;
        }
        y
    }
    pub fn reset(&mut self) {
        self.clear();
        self.asleep = true;
        self.quiet = 0;
    }
}
