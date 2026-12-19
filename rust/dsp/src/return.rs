//! The mechanical return path, kept separate from the existing acoustic output.
//! Project the leading modes of nearby partials onto the same bridge coordinate.
//! Couple the radiating and transverse components through the board's local
//! mobility, then scatter the change back to the ACTUAL string oscillators.
//! Complex stereo state is a proxy for energy, not calibrated force in newtons.
use crate::resonator_piano::Voice;
const PARTS: usize = 10;
const LOW_BINS: usize = 224;
// Seven extra partials per key. A small set of bridge regions prevents
// widely separated keys driving the same high mode just because they beat.
const UPPER: usize = 7;
const REGIONS: usize = 3;
const LANES: usize = 132;
const BINS: usize = LOW_BINS + REGIONS * LANES;
const EDGES: [f32; UPPER] = [2450., 2600., 2760., 2910., 3300., 4100., 6048.];
const STEP: f32 = 8.0;
const ABSENT: usize = usize::MAX;
type Pair = [f32; 4]; // re,im of left, then right
#[derive(Clone, Copy, Debug)]
struct Port {
    index: usize,
    bin: usize,
    cross: Pair,
    peak: f32,
}
impl Default for Port {
    fn default() -> Self {
        Self {
            index: ABSENT,
            bin: 0,
            cross: [0.; 4],
            peak: 0.,
        }
    }
}
#[derive(Default, Clone, Debug)]
pub(super) struct Ports {
    ports: [Port; PARTS],
    upper: [Port; UPPER],
    region: usize,
}
impl Ports {
    pub(super) fn offer(&mut self, part: usize, index: usize, gain: f32) {
        if let Some(p) = self.ports.get_mut(part) {
            if gain.abs() > p.peak {
                p.peak = gain.abs();
                p.index = index;
            }
        }
    }
    // Selection is fixed during the strike. Each winning mode occupies
    // exactly one slot. Keep the original ten low slots separate.
    pub(super) fn select(
        &mut self,
        midi: u8,
        part: usize,
        index: usize,
        gain: f32,
        hz: f32,
        amplitude: f32,
    ) {
        self.region = match midi {
            0..=52 => 0,
            53..=72 => 1,
            _ => 2,
        };
        if part < PARTS {
            self.offer(part, index, gain);
        } else if hz >= 2000. && hz < EDGES[UPPER - 1] {
            let slot = EDGES.partition_point(|&edge| hz >= edge);
            let p = &mut self.upper[slot];
            if amplitude > p.peak {
                p.index = index;
                p.peak = amplitude;
            }
        }
    }
    pub(super) fn compact(&mut self, i: usize, last: usize, removed: u8, moved: u8) {
        if usize::from(removed) >= PARTS || usize::from(moved) >= PARTS {
            for p in &mut self.upper {
                if p.index == i {
                    *p = Port::default();
                } else if p.index == last {
                    p.index = i;
                }
            }
        }
        if let Some(p) = self.ports.get_mut(usize::from(removed)) {
            if p.index == i {
                *p = Port::default();
            }
        }
        if let Some(p) = self.ports.get_mut(usize::from(moved)) {
            if p.index == last {
                p.index = i;
            }
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Wave {
    normal: Pair,
    transverse: Pair,
    count: u32,
}
#[derive(Clone, Copy, Default)]
struct Response {
    loss: f32,
    phase: f32,
    transfer: f32,
    cross_loss: f32,
}
impl Response {
    fn at(hz: f64) -> Self {
        // Narrow-band elimination of the same twelve plate oscillators used
        // for radiation. Re(Y) is dissipative, Im(Y) shifts the phase.
        // Successive bending modes exert opposite rocking moments on the bridge.
        let (mut re, mut im, mut twist) = (0., 0., 0.);
        for (j, &(f, t60, g, _)) in crate::open_strings::board::MODES.iter().enumerate() {
            let x = core::f64::consts::PI * (hz * hz - f * f) * t60 / (hz * 6.907755278982137);
            let a = g / (1. + x * x);
            re += a;
            im -= a * x;
            twist += if j % 2 == 0 { -a * x } else { a * x };
        }
        let mag = libm::sqrt(re * re + im * im);
        let height = libm::sqrt(hz / 390.).min(1.6);
        Self {
            loss: (1.85 * re / (0.065 + re)) as f32,
            phase: (-2.6 * twist / (0.04 + mag)) as f32,
            transfer: (3.55 * height * mag / (0.048 + mag)) as f32,
            cross_loss: (0.5 + 0.67 * height) as f32,
        }
    }
    // Small local mobility models for the upper strings. These are design
    // parameters, not measurements of the Yamaha or a full plate simulation.
    // Complex response of damped bending modes, computed only at bank setup.
    fn upper(hz: f64, region: usize) -> Self {
        const MODES: [(f64, f64, f64); 10] = [
            (2090., 18., 0.63),
            (2310., 20., 0.64),
            (2510., 24., 1.0),
            (2700., 20., 0.65),
            (2960., 18., 0.8),
            (3230., 26., 0.87),
            (3560., 21., 0.94),
            (4020., 22., 0.73),
            (4720., 27., 0.78),
            (5510., 18., 0.59),
        ];
        let (mut re, mut im) = (0., 0.);
        for (j, (center, q, g)) in MODES.into_iter().enumerate() {
            let f = center * (1. + region as f64 * if j % 2 == 0 { 0.024 } else { -0.018 });
            let x = q * (hz / f - f / hz);
            let a = g / (1. + x * x);
            re += a;
            im -= x * a;
        }
        let mag = (re * re + im * im).sqrt();
        Self {
            loss: (0.14 + 0.36 * re) as f32,
            phase: (-3.2 * im) as f32,
            transfer: (1.8 + 4.7 * mag) as f32,
            cross_loss: (1.5 + hz / 4200.) as f32,
        }
    }
    // Implicit midpoint step of a symmetric two-port in the rotating frame.
    // Generator [-loss+i phase, i transfer; i transfer, 0]. The Hermitian
    // part is negative semidefinite, so this cannot create modal energy.
    fn scatter(self, w: &mut Wave, dt: f32) {
        let h = dt * 0.5 * (w.count as f32).sqrt().min(1.85);
        let a = self.transfer * h;
        let (d, e) = (1. + self.loss * h + a * a, self.phase * h);
        let inv = 1. / (d * d + e * e);
        let scale = 2. / w.count as f32;
        for l in [0, 2] {
            let (x, y) = (w.normal[l], w.normal[l + 1]);
            let (u, v) = (w.transverse[l], w.transverse[l + 1]);
            let (p, q) = (x - a * v, y + a * u);
            let (m, n) = ((d * p - e * q) * inv, (e * p + d * q) * inv);
            w.normal[l] = scale * (m - x);
            w.normal[l + 1] = scale * (n - y);
            w.transverse[l] = -scale * a * n;
            w.transverse[l + 1] = scale * a * m;
        }
    }
}
pub(crate) struct Bridge {
    admittance: Box<[Response]>,
    sums: Box<[Wave]>,
    used: Box<[usize]>,
    n: usize,
    strength: f32,
    #[cfg(test)]
    local: bool,
    upper_strength: f32,
    #[cfg(test)]
    upper_alone: bool,
    clock: u64,
    dt: f32,
    frames: f32,
}
impl Bridge {
    pub(crate) fn new() -> Self {
        let mut admittance = vec![Response::default(); BINS].into_boxed_slice();
        for (i, a) in admittance[..LOW_BINS].iter_mut().enumerate().skip(1) {
            let center = if i <= 64 { i * 8 } else { (i - 32) * 16 };
            *a = Response::at(center as f64);
        }
        for (i, a) in admittance[LOW_BINS..].iter_mut().enumerate() {
            *a = Response::upper((1920 + 32 * (i % LANES)) as f64, i / LANES);
        }
        Self {
            upper_strength: 1.0,
            #[cfg(test)]
            upper_alone: false,
            admittance,
            sums: vec![Wave::default(); BINS].into_boxed_slice(),
            used: vec![0; BINS].into_boxed_slice(),
            n: 0,
            strength: 1.0,
            #[cfg(test)]
            local: false,
            clock: 0,
            dt: 0.,
            frames: 0.,
        }
    }
    pub(crate) fn begin(&mut self, frame: u64, rate: f64) {
        self.frames = frame.saturating_sub(self.clock).min(256) as f32;
        self.clock = frame;
        self.dt = self.frames / rate as f32;
        for b in &self.used[..self.n] {
            self.sums[*b] = Wave::default();
        }
        self.n = 0;
    }
    pub(crate) fn solve(&mut self) {
        for &b in &self.used[..self.n] {
            let step = self.dt * self.strength;
            self.admittance[b].scatter(
                &mut self.sums[b],
                if b >= LOW_BINS {
                    step * self.upper_strength
                } else {
                    step
                },
            );
        }
    }
    pub(crate) fn gather(&mut self, voice: &mut Voice) {
        if self.strength == 0. || self.dt == 0. || !voice.settled() {
            return;
        }
        let region = voice.ports.region;
        for (slot, p) in voice
            .ports
            .ports
            .iter_mut()
            .chain(&mut voice.ports.upper)
            .enumerate()
        {
            let i = p.index;
            if i >= voice.live {
                continue;
            }
            let angle = voice.w0[i] * voice.bend;
            let freq = angle * voice.rate / (STEP * core::f32::consts::TAU);
            let old = if freq <= 64. {
                (freq + 0.5) as usize
            } else {
                32 + (freq * 0.5 + 0.5) as usize
            };
            let upper = slot >= PARTS || old >= LOW_BINS;
            let b = if upper {
                // Frequencies in Hz map to 32 Hz neighborhoods. Avoid
                // enlisting the fundamental on the highest piano keys.
                let hz = freq * STEP;
                if self.upper_strength == 0. || slot == 0 || !(1920.0..6048.0).contains(&hz) {
                    p.bin = 0;
                    continue;
                }
                LOW_BINS + region * LANES + ((hz - 1920.) / 32. + 0.5) as usize
            } else {
                old
            };
            if b == 0 || b >= BINS {
                p.bin = 0;
                continue;
            }
            p.bin = b;
            // Independent-port control takes the same local return step but
            // bypasses only the sharing of upper modes across the keyboard.
            let phase = angle * self.frames;
            let (c, s) = (libm::cosf(phase), libm::sinf(phase));
            let fade = 1. / (1. + self.admittance[b].cross_loss * self.dt);
            for l in [0, 2] {
                let (x, y) = (p.cross[l], p.cross[l + 1]);
                p.cross[l] = (c * x - s * y) * fade;
                p.cross[l + 1] = (s * x + c * y) * fade;
            }
            let state = [voice.re[i], voice.im[i], voice.re2[i], voice.im2[i]];
            #[cfg(test)]
            if upper && self.upper_alone {
                p.bin = 0;
                let mut solo = Wave {
                    normal: state,
                    transverse: p.cross,
                    count: 1,
                };
                self.admittance[b]
                    .scatter(&mut solo, self.dt * self.strength * self.upper_strength);
                voice.re[i] += solo.normal[0];
                voice.im[i] += solo.normal[1];
                voice.re2[i] += solo.normal[2];
                voice.im2[i] += solo.normal[3];
                for j in 0..4 {
                    p.cross[j] += solo.transverse[j];
                }
                continue;
            }
            let w = &mut self.sums[b];
            if w.count == 0 {
                self.used[self.n] = b;
                self.n += 1;
            }
            w.count += 1;
            for j in 0..4 {
                w.normal[j] += state[j];
                w.transverse[j] += p.cross[j];
            }
        }
        #[cfg(test)]
        if self.local {
            self.solve();
            self.return_to(voice);
            for &b in &self.used[..self.n] {
                self.sums[b] = Wave::default();
            }
            self.n = 0;
        }
    }
    pub(crate) fn return_to(&self, voice: &mut Voice) {
        if self.strength == 0. || self.dt == 0. || !voice.settled() {
            return;
        }
        for p in voice.ports.ports.iter_mut().chain(&mut voice.ports.upper) {
            let i = p.index;
            if i >= voice.live || p.bin == 0 {
                continue;
            }
            let w = &self.sums[p.bin];
            voice.re[i] += w.normal[0];
            voice.im[i] += w.normal[1];
            voice.re2[i] += w.normal[2];
            voice.im2[i] += w.normal[3];
            for j in 0..4 {
                p.cross[j] += w.transverse[j];
            }
        }
    }
}
#[cfg(test)]
#[path = "bridge_tests.rs"]
mod bridge_tests;
