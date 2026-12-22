//! Fractional reads for moving delay lines. Build each table once on the
//! preparation thread. The renderer holds an immutable reference and never
//! consults the lock, allocates, or synthesizes coefficients.
use super::util::DelayLine;
use std::f64::consts::PI;
use std::sync::OnceLock;

const PHASES: usize = 256;

// Retain the flanger's original weights, read order, and through-zero latency.
pub(super) fn flanger() -> &'static Kernel<16> {
    static TABLE: OnceLock<Kernel<16>> = OnceLock::new();
    TABLE.get_or_init(|| Kernel::new(8.0))
}

// A 1 ms chorus delay already supplies enough history at ordinary rates.
// Never pad the dry path or move the echoes. Preserve the original sound
// of built-in instrument chains and the shortest delays at low sample rates.
pub(super) struct Reader(Option<&'static Kernel<20>>);
impl Reader {
    pub(super) fn new(rate: f64, rack: bool) -> Self {
        static TABLE: OnceLock<Kernel<20>> = OnceLock::new();
        Self((rack && rate >= 12000.0).then(|| TABLE.get_or_init(|| Kernel::new(11.0))))
    }
    #[inline]
    pub(super) fn read(&self, line: &DelayLine, delay: f64) -> f32 {
        match self.0 {
            // The oldest tap is floor(delay) + 10, at most capacity + 3.
            Some(kernel) if delay >= 9.0 && delay < line.capacity() - 6.0 => {
                if delay.fract() == 0.0 {
                    return line.tap(delay as usize);
                }
                kernel.read(line, delay)
            }
            _ => line.read(delay),
        }
    }
}

/// The tabulated read kernel: row `p` holds the weights of the samples
/// `TAPS/2 - 1` frames newer to `TAPS/2` frames older than the integer
/// part, for a fraction `p / PHASES`; rows sum to 1.
pub(super) struct Kernel<const TAPS: usize> {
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
impl<const TAPS: usize> Kernel<TAPS> {
    fn new(beta: f64) -> Self {
        let half = (TAPS / 2) as f64;
        let norm = bessel_i0(beta);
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
                        bessel_i0(beta * (1.0 - r * r).sqrt()) / norm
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
    pub(super) fn read(&self, line: &DelayLine, delay: f64) -> f32 {
        let whole = delay.floor();
        let position = (delay - whole) * PHASES as f64;
        let p = (position as usize).min(PHASES - 1);
        let t = (position - p as f64) as f32;
        let (a, b) = (&self.rows[p], &self.rows[p + 1]);
        let first = whole as usize + 1 - TAPS / 2;
        // Sum four samples at a time on the rack. Keep the existing flanger
        // summation order, including its rounding, exactly as it was.
        if TAPS == 20 {
            if let Some(samples) = line.window::<TAPS>(first) {
                let mut lanes = [0.0_f32; 4];
                for i in (0..TAPS).step_by(4) {
                    for j in 0..4 {
                        let k = i + j;
                        let weight = a[k] + (b[k] - a[k]) * t;
                        lanes[j] += weight * samples[TAPS - 1 - k];
                    }
                }
                return (lanes[0] + lanes[1]) + (lanes[2] + lanes[3]);
            }
        }
        let mut sum = 0.0f32;
        for k in 0..TAPS {
            let w = a[k] + (b[k] - a[k]) * t;
            sum += w * line.tap(first + k);
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    // Exercise a modulation path against an exactly delayed sinusoid. Error here
    // includes gain and phase errors as well as unintended sidebands, and must
    // not be confused with noise or THD measurements of a whole instrument.
    fn sweep(rate: f64, hz: f64) -> [f64; 2] {
        let mut line = DelayLine::new((rate * 0.012) as usize);
        let readers = [Reader::new(rate, false), Reader::new(rate, true)];
        let mut power = 0.;
        let mut error = [0.; 2];
        for i in 0..(3. * rate) as usize {
            let t = i as f64 / rate;
            let delay = (0.008 + 0.00125 * (1. + (t * TAU * 0.6).sin())) * rate;
            line.push((hz * TAU * t).sin() as f32);
            if i < 4096 {
                continue;
            }
            let wanted = (hz * TAU * (i as f64 - delay) / rate).sin();
            power += wanted * wanted;
            for (j, r) in readers.iter().enumerate() {
                let value = r.read(&line, delay);
                if j == 0 {
                    assert_eq!(value.to_bits(), line.read(delay).to_bits());
                }
                error[j] += (value as f64 - wanted).powi(2);
            }
        }
        error.map(|p| 10. * (p / power).log10())
    }

    #[test]
    fn moving_high_partials_keep_their_shape() {
        for rate in [44100., 48000., 96000.] {
            for hz in [440., 1000., 5000., 10000., 15000.] {
                let [before, after] = sweep(rate, hz);
                println!("sweep {rate} {hz} {before:.2} {after:.2}");
                let limit = if hz == 15000. { -68. } else { -94. };
                assert!(after < limit, "{rate} Hz / {hz} Hz: {after} dB");
                if hz == 10000. {
                    assert!(before - after > 48.);
                }
            }
        }
    }

    #[test]
    fn reads_match_reference_through_wrap_and_integer_taps_are_exact() {
        let mut line = DelayLine::new(90);
        let rack = Reader::new(48000., true);
        let kernel = rack.0.unwrap();
        for i in 0..512 {
            line.push(((i as f32) * 1.134).sin());
            for whole in [9usize, 20, 52, 117] {
                assert_eq!(rack.read(&line, whole as f64), line.tap(whole));
                for frac in [0.000001, 0.125, 0.37, 0.5, 0.873, 0.999999] {
                    let phase = frac * PHASES as f64;
                    let p = phase.floor() as usize;
                    let mut expected = 0.;
                    for k in 0..20 {
                        let a = kernel.rows[p][k];
                        let b = kernel.rows[p + 1][k];
                        expected +=
                            line.tap(whole - 9 + k) * (a + (b - a) * (phase - p as f64) as f32);
                    }
                    assert!((rack.read(&line, whole as f64 + frac) - expected).abs() < 1e-6);
                }
            }
            for d in [8.99, 118., 118.01, 119.5, 124.] {
                assert_eq!(rack.read(&line, d), line.read(d));
            }
            for rate in [8000., 11025.] {
                let reader = Reader::new(rate, true);
                for d in [1., 2.125, 8.99, 16.25, 18.991] {
                    assert_eq!(reader.read(&line, d), line.read(d));
                }
            }
        }
    }
}
