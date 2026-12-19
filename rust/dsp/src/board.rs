//! A small shared modal soundboard. The existing sum of modeled strings
//! at the bridge drives twelve damped bending modes. The output is added
//! once to the bus, never fed back to the strings or other board modes.
//! Parameters are deliberately broad design values, not a fit to a
//! particular piano. Frequencies in Hz, T60 in seconds, modal mobility at
//! resonance relative to dry, and left/right radiation asymmetry.
const N: usize = 12;
pub(crate) const MODES: [(f64, f64, f64, f32); N] = [
    (118., 0.155, 0.045, -0.04),
    (173., 0.129, 0.057, 0.07),
    (247., 0.095, 0.071, -0.10),
    (332., 0.073, 0.094, 0.17),
    (451., 0.063, 0.131, -0.18),
    (568., 0.051, 0.158, 0.21),
    (736., 0.041, 0.202, 0.19),
    (943., 0.032, 0.235, -0.24),
    (1196., 0.026, 0.239, 0.28),
    (1491., 0.020, 0.186, -0.20),
    (1977., 0.016, 0.174, 0.25),
    (2626., 0.013, 0.138, -0.22),
];

const STRENGTH: f64 = 1.0;

#[derive(Default)]
pub(super) struct Board {
    a: [f32; N],
    b: [f32; N],
    drive: [f32; N],
    side: [f32; N],
    y1: [f32; N],
    y2: [f32; N],
    x1: f32,
    x2: f32,
}

impl Board {
    pub(super) fn new(rate: f32) -> Self {
        let mut board = Self::default();
        let rate = f64::from(rate);
        for (j, &(hz, t60, level, pan)) in MODES.iter().enumerate() {
            if hz >= 0.45 * rate {
                continue;
            }
            // Velocity response of a damped oscillator, normalized so its
            // resonant amplitude is independent of damping and sample rate.
            // Pole radius exp(-ln(1000)/(fs*T60)), zeros at DC and Nyquist.
            let r2 = libm::exp(-13.815_510_557_964_274 / (rate * t60));
            let w = core::f64::consts::TAU * hz / rate;
            board.a[j] = ((1.0 + r2) * libm::cos(w)) as f32;
            board.b[j] = -r2 as f32;
            // Bank::process scales the bridge sum by the sympathetic
            // coupling. Normalize to the NOTE grand's 0.46 setting.
            board.drive[j] = (level * STRENGTH * (1.0 - r2) * 0.5 / 0.46) as f32;
            board.side[j] = pan;
        }
        board
    }

    pub(super) fn reset(&mut self) {
        self.y1.fill(0.);
        self.y2.fill(0.);
        self.x1 = 0.;
        self.x2 = 0.;
    }

    // Match the bank's denormal and idle handling on the control clock.
    pub(super) fn energy(&mut self) -> f32 {
        let mut peak = self.x1.abs().max(self.x2.abs());
        for j in 0..N {
            let amplitude = self.y1[j].abs().max(self.y2[j].abs());
            if amplitude < 1.0e-12 {
                self.y1[j] = 0.;
                self.y2[j] = 0.;
            }
            peak = peak.max(amplitude);
        }
        peak * peak
    }

    #[inline]
    pub(super) fn radiate(&mut self, x: f32, strings: [f32; 2]) -> [f32; 2] {
        let delta = x - self.x2;
        self.x2 = self.x1;
        self.x1 = x;
        let mut mid = [0.0; 4];
        let mut side = [0.0; 4];
        for group in 0..(N / 4) {
            for lane in 0..4 {
                let j = group * 4 + lane;
                let v = self.a[j] * self.y1[j] + self.b[j] * self.y2[j] + self.drive[j] * delta;
                self.y2[j] = self.y1[j];
                self.y1[j] = v;
                mid[lane] += v;
                side[lane] += v * self.side[j];
            }
        }
        let m: f32 = mid.iter().sum();
        let s: f32 = side.iter().sum();
        [strings[0] + (m - s), strings[1] + (m + s)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_rings_briefly_and_resets() {
        for rate in [44_100, 48_000, 96_000] {
            let mut b = Board::new(rate as f32);
            let mut peak = 0.0f32;
            for i in 0..rate / 2 {
                let y = b.radiate(if i == 0 { 0.46 } else { 0.0 }, [0.; 2]);
                for v in y {
                    assert!(v.is_finite());
                    peak = peak.max(v.abs());
                }
            }
            assert!(peak < 0.1 && (STRENGTH == 0.0 || peak > 0.0));
            assert!(b.energy() < 1e-14);
            b.radiate(0.46, [0.; 2]);
            b.reset();
            assert_eq!(b.radiate(0., [1., -1.]), [1., -1.]);
        }
    }
}
