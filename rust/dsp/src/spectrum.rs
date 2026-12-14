//! The Mixer display's live spectrum (docs/ui-pass/DIRECTION.md, The Mixer's live levels): one strip's signal in
//! third-octave bands, 25 Hz to 16 kHz (the ISO centres), as each band's RMS in dBFS over the meter's interval.
//!
//! A tap, never in the signal path: it reads the strip's output (the meters' mono downmix, after its EQ and fader)
//! and writes nothing back. Fixed cost and no allocation once built: a band-pass biquad per band (RBJ, constant 0 dB
//! peak gain, Q of a third of an octave), each band's squares summed until `take`. A band at or past 0.45 of the rate
//! (16 kHz at 32 kHz) reads silent. Per sample: 29 biquads in f64 (the 25 Hz band needs f64's precision at 48 kHz).

/// The bands' centres (Hz): ISO 266 third octaves, 25 Hz to 16 kHz.
pub const CENTRES: [f64; BANDS] = [
    25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0,
    1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0,
];
pub const BANDS: usize = 29;
/// A band under this (dBFS) reads silent.
pub const FLOOR: f32 = -120.0;

#[derive(Clone, Copy, Default)]
struct Band {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
    sum: f64,
    on: bool,
}

pub struct Analyser {
    bands: [Band; BANDS],
    count: u32,
}

impl Analyser {
    pub fn new(rate: f64) -> Self {
        // A third of an octave: Q = sqrt(2^(1/3)) / (2^(1/3) - 1).
        let r = libm::cbrt(2.0);
        let q = libm::sqrt(r) / (r - 1.0);
        let bands = core::array::from_fn(|i| {
            let f = CENTRES[i];
            if !(rate > 0.0) || f >= 0.45 * rate {
                return Band::default();
            }
            let w = core::f64::consts::TAU * f / rate;
            let alpha = libm::sin(w) / (2.0 * q);
            let a0 = 1.0 + alpha;
            Band {
                b0: alpha / a0,
                b2: -alpha / a0,
                a1: -2.0 * libm::cos(w) / a0,
                a2: (1.0 - alpha) / a0,
                on: true,
                ..Band::default()
            }
        });
        Self { bands, count: 0 }
    }
    /// Silence: the filters' memory and the sums (a new strip to analyse).
    pub fn reset(&mut self) {
        for b in &mut self.bands {
            b.z1 = 0.0;
            b.z2 = 0.0;
            b.sum = 0.0;
        }
        self.count = 0;
    }
    /// One sample of the strip (stereo, downmixed as the meters do).
    #[inline]
    pub fn process(&mut self, stereo: [f32; 2]) {
        let x = f64::from((stereo[0] + stereo[1]) * 0.5);
        for b in &mut self.bands {
            // Transposed direct form II; b1 is 0 for a band-pass.
            let y = b.b0 * x + b.z1;
            b.z1 = b.z2 - b.a1 * y;
            b.z2 = b.b2 * x - b.a2 * y;
            b.sum += y * y;
        }
        self.count = self.count.saturating_add(1);
    }
    /// Each band's RMS (dBFS) since the last take, `FLOOR` or under for silence; the sums start again. `None` before
    /// any sample.
    pub fn take(&mut self) -> Option<[f32; BANDS]> {
        if self.count == 0 {
            return None;
        }
        let n = f64::from(self.count);
        let out = core::array::from_fn(|i| {
            let b = &mut self.bands[i];
            let ms = b.sum / n;
            b.sum = 0.0;
            // Denormal guard: a decaying filter's memory far under the floor is silence.
            if b.z1.abs() < 1e-30 && b.z2.abs() < 1e-30 {
                b.z1 = 0.0;
                b.z2 = 0.0;
            }
            if b.on && ms > 1e-13 {
                (10.0 * libm::log10(ms)) as f32
            } else {
                FLOOR
            }
        });
        self.count = 0;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // A sine of a whole number of its periods (about `seconds`), so one call follows the last without a jump.
    fn sine(a: &mut Analyser, rate: f64, f: f64, amp: f32, seconds: f64) {
        let periods = (f * seconds).round().max(1.0);
        let n = (rate * periods / f).round() as usize;
        for i in 0..n {
            let x = amp * (core::f64::consts::TAU * f * i as f64 / rate).sin() as f32;
            a.process([x, x]);
        }
    }
    fn loudest(bands: &[f32; BANDS]) -> usize {
        (0..BANDS).max_by(|&i, &j| bands[i].total_cmp(&bands[j])).unwrap()
    }
    #[test]
    fn a_sine_lands_in_its_band_at_its_level() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for (band, &f) in CENTRES.iter().enumerate() {
                let mut a = Analyser::new(rate);
                sine(&mut a, rate, f, 0.5, 0.5); // settle
                a.take();
                sine(&mut a, rate, f, 0.5, 0.5);
                let bands = a.take().unwrap();
                assert_eq!(loudest(&bands), band, "{f} Hz at {rate}: {bands:?}");
                // A sine of amplitude 0.5 is −9.03 dBFS RMS (as the meters read it); within a dB.
                assert!((bands[band] - -9.03).abs() < 1.0, "{f} Hz at {rate}: {} dB", bands[band]);
                // A second-order band's skirts: a third of an octave away 7 dB down, two thirds 12.6 dB.
                if band + 2 < BANDS && CENTRES[band + 2] < 0.4 * rate {
                    assert!(bands[band + 1] < bands[band] - 6.0 && bands[band + 2] < bands[band] - 11.0, "{f} Hz: {bands:?}");
                }
            }
        }
    }
    #[test]
    fn a_sine_between_two_centres_shows_in_both_never_lost() {
        let rate = 48_000.0;
        let mut a = Analyser::new(rate);
        let f = libm::sqrt(1000.0 * 1250.0); // the edge between the 1 kHz and 1.25 kHz bands
        sine(&mut a, rate, f, 0.5, 0.5);
        a.take();
        sine(&mut a, rate, f, 0.5, 0.5);
        let b = a.take().unwrap();
        assert!(b[16] > -13.0 && b[17] > -13.0, "{b:?}");
    }
    #[test]
    fn silence_reads_the_floor_and_levels_follow_the_amplitude() {
        let rate = 48_000.0;
        let mut a = Analyser::new(rate);
        assert!(a.take().is_none());
        for _ in 0..4800 {
            a.process([0.0; 2]);
        }
        assert!(a.take().unwrap().iter().all(|&v| v == FLOOR));
        sine(&mut a, rate, 100.0, 1.0, 0.5);
        a.take();
        sine(&mut a, rate, 100.0, 1.0, 0.5);
        let loud = a.take().unwrap()[6];
        sine(&mut a, rate, 100.0, 0.1, 0.5);
        a.take();
        sine(&mut a, rate, 100.0, 0.1, 0.5);
        let quiet = a.take().unwrap()[6];
        assert!((loud - -3.01).abs() < 1.0 && (loud - quiet - 20.0).abs() < 0.5, "{loud} {quiet}");
        // A band past 0.45 of the rate reads silent.
        let mut low = Analyser::new(32_000.0);
        sine(&mut low, 32_000.0, 15_000.0, 0.5, 0.2);
        assert_eq!(low.take().unwrap()[BANDS - 1], FLOOR);
    }
    #[test]
    fn its_cost_is_small() {
        // A second of 48 kHz audio through the bank (release builds: about a millisecond; reported, not judged).
        let mut a = Analyser::new(48_000.0);
        let t = std::time::Instant::now();
        sine(&mut a, 48_000.0, 440.0, 0.5, 1.0);
        let took = t.elapsed();
        std::hint::black_box(a.take());
        eprintln!("spectrum: one second of 48 kHz audio in {took:?} (sine generation included)");
    }
}
