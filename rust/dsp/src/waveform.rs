//! Prepared band-limited oscillator tables for the website's basic waveforms.
//! Construction allocates off the render thread. Sampling is bounded and has
//! no allocation or host calls. The Fourier/lookup conventions are documented
//! in docs/rust/SHARED-RENDERER.md; this is an independent Rust implementation.
use crate::Error;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Square,
    Sawtooth,
    Triangle,
}
pub struct WaveTable {
    samples: Box<[f32]>,
    size: usize,
    bands: usize,
    lowest: f32,
    rate_scale: f32,
    uniform_below_hz: f32,
}

/// Source-owned oscillator phase; the host supplies the absolute audio frame.
/// Four-lane float accumulation restarts at each 128-frame audio quantum, while
/// its continuation phase is double. This preserves the reference's rounding
/// without making the output depend on the caller's buffer boundaries.
#[derive(Clone, Copy, Debug)]
pub struct Oscillator {
    phase: f64,
    block: Option<PhaseBlock>,
}
#[derive(Clone, Copy, Debug)]
struct PhaseBlock {
    frame: u64,
    phase: f64,
    increment: f32,
    length: u64,
    vector_length: u64,
    lanes: [f32; 4],
}
impl Oscillator {
    /// Initial phase uses table-index units, including the source's fractional
    /// onset offset. The existing source owner decides when to start/pull it.
    pub fn new(phase: f64) -> Self {
        Self { phase, block: None }
    }
    pub fn phase(&self) -> f64 {
        self.phase
    }
    pub fn next(&mut self, table: &WaveTable, frame: u64, frequency: f32, audio_rate: bool) -> f32 {
        let increment = frequency * table.rate_scale;
        self.next_with_increment(table, frame, frequency, increment, audio_rate)
    }
    /// The shared source parameter model can supply an increment with its
    /// original float32 multiplication order, independently of lookup frequency.
    pub fn next_with_increment(
        &mut self,
        table: &WaveTable,
        frame: u64,
        frequency: f32,
        increment: f32,
        audio_rate: bool,
    ) -> f32 {
        let size = table.size as f32;
        if !audio_rate && increment < 0.3 {
            self.block = None;
            let sample = table.sample_precise(self.phase, frequency);
            self.phase = wrap64(self.phase + increment as f64, size as f64);
            return sample;
        }
        if audio_rate {
            self.block = None;
            let sample = table.sample(self.phase, (1.0 / table.rate_scale) * increment);
            self.phase = wrap64(self.phase + increment as f64, size as f64);
            return sample;
        }
        if self
            .block
            .is_none_or(|b| frame >= b.frame + b.length || b.increment != increment)
        {
            let length = 128 - frame % 128;
            let phase = self.phase as f32;
            self.block = Some(PhaseBlock {
                frame,
                phase: self.phase,
                increment,
                length,
                vector_length: length / 4 * 4,
                lanes: std::array::from_fn(|i| wrap32(phase + i as f32 * increment, size)),
            });
        }
        let block = self.block.as_mut().unwrap();
        let offset = frame - block.frame;
        let phase = if offset < block.vector_length {
            let lane = offset as usize % 4;
            let value = block.lanes[lane] as f64;
            if lane == 3 {
                for phase in &mut block.lanes {
                    *phase = wrap32(*phase + 4.0 * increment, size);
                }
            }
            value
        } else {
            let vector_end = block.phase + (block.vector_length as f32 * increment) as f64;
            wrap64(vector_end + (offset - block.vector_length) as f64 * increment as f64, size as f64)
        };
        let sample = table.sample(phase, frequency);
        self.phase = if offset + 1 == block.length {
            wrap64(block.phase + (block.length as f32 * increment) as f64, size as f64)
        } else {
            wrap64(phase + increment as f64, size as f64)
        };
        sample
    }
}
impl WaveTable {
    #[cfg(test)]
    pub(crate) fn samples_ptr_for_test(&self) -> *const f32 {
        self.samples.as_ptr()
    }
    pub fn new(shape: Waveform, sample_rate: f64) -> Result<Self, Error> {
        if !sample_rate.is_finite()
            || sample_rate <= 0.0
            || !(sample_rate as f32).is_finite()
            || sample_rate as f32 == 0.0
        {
            return Err(Error::InvalidSampleRate);
        }
        let size: usize = if sample_rate <= 24000.0 {
            2048
        } else if sample_rate <= 88200.0 {
            4096
        } else {
            16384
        };
        let lowest = sample_rate as f32 / size as f32;
        let rate_scale = size as f32 / sample_rate as f32;
        if lowest == 0.0 || !rate_scale.is_finite() {
            return Err(Error::InvalidSampleRate);
        }
        let bands = 3 * size.ilog2() as usize;
        let mut samples = vec![0.0_f32; size * bands];
        let mut real = vec![0.0_f64; size];
        let mut imag = vec![0.0_f64; size];
        let mut normalization = 1.0_f32;
        for band in 0..bands {
            let exponent = -(band as f32 * 400.0) / 1200.0;
            let count = ((2.0_f64.powf(exponent as f64) as f32) * (size / 2) as f32) as usize;
            if shape == Waveform::Sine && band > 0 {
                if count >= 1 {
                    samples.copy_within(0..size, band * size);
                }
                continue;
            }
            real.fill(0.0);
            imag.fill(0.0);
            for harmonic in 1..=count.min(size / 2 - 1) {
                let pi_factor = 2.0 / (harmonic as f32 * std::f32::consts::PI);
                let coefficient = match shape {
                    Waveform::Sine => {
                        if harmonic == 1 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    Waveform::Square => {
                        if harmonic % 2 == 1 {
                            2.0 * pi_factor
                        } else {
                            0.0
                        }
                    }
                    Waveform::Sawtooth => pi_factor * if harmonic % 2 == 1 { 1.0 } else { -1.0 },
                    Waveform::Triangle => {
                        if harmonic % 2 == 1 {
                            2.0 * (pi_factor * pi_factor)
                                * if (harmonic - 1) / 2 % 2 == 0 {
                                    1.0
                                } else {
                                    -1.0
                                }
                        } else {
                            0.0
                        }
                    }
                };
                // Conjugate bins produce an odd, positive-slope time function.
                let value = coefficient as f64 * size as f64;
                imag[harmonic] = -value;
                imag[size - harmonic] = value;
            }
            inverse_fft(&mut real, &mut imag);
            let table = &mut samples[band * size..(band + 1) * size];
            for (sample, value) in table.iter_mut().zip(&real) {
                *sample = (*value / size as f64) as f32;
            }
            if band == 0 {
                let peak = table
                    .iter()
                    .fold(0.0_f32, |peak, value| peak.max(value.abs()));
                if peak > 0.0 {
                    normalization = 1.0 / peak;
                }
            }
            for value in table {
                *value *= normalization;
            }
        }
        Ok(Self {
            samples: samples.into_boxed_slice(),
            size,
            bands,
            lowest,
            rate_scale,
            // A sine has only its fundamental. Below one quarter of the
            // sample rate both neighboring bands still contain that harmonic.
            uniform_below_hz: if shape == Waveform::Sine {
                sample_rate as f32 * 0.25
            } else {
                0.0
            },
        })
    }
    /// Prepared reference sine periods keep sub-Hz modulation deterministic.
    /// A period is waveform data, not a rendered note or a browser callback.
    pub(crate) fn canonical_sine(sample_rate: f64) -> Result<Self, Error> {
        let mut table = Self::new(Waveform::Sine, sample_rate)?;
        let bytes: &[u8] = match table.size {
            2048 => include_bytes!("../assets/sine-2048.f32"),
            4096 => include_bytes!("../assets/sine-4096.f32"),
            16384 => include_bytes!("../assets/sine-16384.f32"),
            _ => unreachable!(),
        };
        for band in table.samples.chunks_mut(table.size) {
            if band[table.size / 4] != 0.0 {
                for (sample, bytes) in band.iter_mut().zip(bytes.as_chunks::<4>().0) {
                    *sample = f32::from_le_bytes(*bytes);
                }
            }
        }
        Ok(table)
    }
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn rate_scale(&self) -> f32 {
        self.rate_scale
    }
    pub fn storage_bytes(&self) -> usize {
        self.samples.len() * size_of::<f32>()
    }

    /// Phase is a finite table index in [0, size); frequency is already clamped
    /// to the device Nyquist. Callers retain the phase and source clock.
    #[inline]
    pub fn sample(&self, index: f64, frequency: f32) -> f32 {
        if (frequency * self.rate_scale).abs() < 0.3 {
            return self.sample_precise(index, frequency);
        }
        let at = index as usize;
        let mask = self.size - 1;
        let fraction = index as f32 - at as f32;
        let lookup = |band: usize| {
            let table = &self.samples[band * self.size..(band + 1) * self.size];
            table[at & mask] + fraction * (table[(at + 1) & mask] - table[at & mask])
        };
        if frequency.abs() < self.uniform_below_hz {
            return lookup(0) + 0.0; // The normal blend also adds zero.
        }
        let (upper, lower, blend) = self.selection(frequency);
        let high = lookup(upper);
        high + blend * (lookup(lower) - high)
    }
    #[inline]
    fn selection(&self, frequency: f32) -> (usize, usize, f32) {
        let ratio = if frequency != 0.0 {
            frequency.abs() / self.lowest
        } else {
            0.5
        };
        // Sweeping pitch needs identical band blending across native and WASM;
        // platform log2f can differ by an ulp before the float32 lookup.
        let range =
            (1.0 + (libm::log2f(ratio) * 1200.0) / 400.0).clamp(0.0, (self.bands - 1) as f32);
        let upper = range as usize;
        let lower = (upper + 1).min(self.bands - 1);
        (upper, lower, range - upper as f32)
    }
    fn sample_precise(&self, index: f64, frequency: f32) -> f32 {
        let (upper, lower, blend) = self.selection(frequency);
        let increment = (frequency * self.rate_scale).abs();
        let at = index as usize;
        let interpolate = |band: usize| {
            let table = &self.samples[band * self.size..(band + 1) * self.size];
            if increment >= 0.3 {
                let t = (index as f32 - at as f32) as f64;
                return (1.0 - t) * table[at] as f64 + t * table[(at + 1) & (self.size - 1)] as f64;
            }
            // Lagrange interpolation through the neighboring three/five points.
            let radius = if increment >= 0.16 { 1 } else { 2 };
            let t = index - at as f64;
            let mut value = 0.0;
            for i in -radius..=radius {
                let mut weight = 1.0;
                for j in -radius..=radius {
                    if i != j {
                        weight *= (t - j as f64) / (i - j) as f64;
                    }
                }
                let sample = (at as isize + i as isize).rem_euclid(self.size as isize) as usize;
                value += weight * table[sample] as f64;
            }
            value
        };
        ((1.0 - blend as f64) * interpolate(upper) + blend as f64 * interpolate(lower)) as f32
    }
}

// Iterative radix-two inverse transform. All scratch belongs to construction;
// no FFT dependency or preparation work enters the sample callback.
fn inverse_fft(real: &mut [f64], imag: &mut [f64]) {
    let n = real.len();
    let shift = usize::BITS - n.ilog2();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if j > i {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }
    let mut span = 2;
    while span <= n {
        let angle = TAU / span as f64;
        let (step_imag, step_real) = angle.sin_cos();
        for start in (0..n).step_by(span) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for offset in 0..span / 2 {
                let a = start + offset;
                let b = a + span / 2;
                let tr = wr * real[b] - wi * imag[b];
                let ti = wr * imag[b] + wi * real[b];
                (real[b], imag[b]) = (real[a] - tr, imag[a] - ti);
                real[a] += tr;
                imag[a] += ti;
                (wr, wi) = (
                    wr * step_real - wi * step_imag,
                    wr * step_imag + wi * step_real,
                );
            }
        }
        span *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sine_lookup_matches_band_blending_including_the_nyquist_transition() {
        for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0] {
            for build in [
                |r| WaveTable::new(Waveform::Sine, r),
                WaveTable::canonical_sine,
            ] {
                let fast = build(rate).unwrap();
                let mut reference = build(rate).unwrap();
                reference.uniform_below_hz = 0.0;
                for i in -2048..=2048 {
                    let frequency = (rate as f32 * 0.5) * (i as f32 / 2048.0);
                    let index = (f64::from(i + 2048) * 171.127) % fast.size() as f64;
                    assert_eq!(
                        fast.sample(index, frequency).to_bits(),
                        reference.sample(index, frequency).to_bits(),
                        "{rate} Hz sample rate, {frequency} Hz oscillator, phase {index}"
                    );
                }
            }
        }
    }
    #[test]
    fn the_phase_wrap_is_rem_euclid_bit_for_bit() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for size in [2048.0f64, 4096.0, 1.0, 3.5] {
            let edges = [0.0, -0.0, size, 2.0 * size, -size, size - f64::EPSILON * size, -1e-300, 1e-300, 2.0 * size - 1e-9, f64::NAN, f64::INFINITY];
            for e in edges.into_iter().chain((0..200_000).map(|_| (next() as f64 / u64::MAX as f64 - 0.4) * 3.0 * size)) {
                assert_eq!(wrap64(e, size).to_bits(), e.rem_euclid(size).to_bits(), "{e} in {size}");
                let (e32, s32) = (e as f32, size as f32);
                assert_eq!(wrap32(e32, s32).to_bits(), e32.rem_euclid(s32).to_bits(), "{e32} in {s32}");
            }
        }
    }
    #[test]
    fn prepared_tables_are_periodic_finite_and_have_no_dc() {
        for shape in [
            Waveform::Sine,
            Waveform::Square,
            Waveform::Sawtooth,
            Waveform::Triangle,
        ] {
            let table = WaveTable::new(shape, 48000.0).unwrap();
            assert_eq!(table.size(), 4096);
            for band in table.samples.chunks(table.size) {
                assert!(band.iter().all(|v| v.is_finite() && v.abs() <= 1.1));
                assert!(band.iter().map(|v| *v as f64).sum::<f64>().abs() < 1e-4);
                assert!(band[0].abs() < 1e-6);
            }
            assert!(table.samples[(table.bands - 1) * table.size..]
                .iter()
                .all(|v| *v == 0.0));
        }
    }
    #[test]
    fn invalid_rate_fails_before_preparation_and_rate_sizes_are_explicit() {
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE, 1e-40] {
            assert!(matches!(
                WaveTable::new(Waveform::Triangle, rate),
                Err(Error::InvalidSampleRate)
            ));
        }
        assert_eq!(
            WaveTable::new(Waveform::Triangle, 24000.0).unwrap().size(),
            2048
        );
        assert_eq!(
            WaveTable::new(Waveform::Triangle, 96000.0).unwrap().size(),
            16384
        );
    }
}

/// `x.rem_euclid(size)` for `size > 0`, without `fmod` when `x` is within a
/// period of the range (a phase advanced by one step): the same value. In
/// `[0, size)` it is `x`; in `[size, 2 size)` `fmod` gives `x - size` exactly,
/// and the subtraction is exact there (Sterbenz); in `(-size, 0)` `fmod`
/// gives `x` and `rem_euclid` adds `size`, as here. Anything else (or NaN)
/// takes `rem_euclid` itself.
#[inline]
fn wrap64(x: f64, size: f64) -> f64 {
    if x >= 0.0 && x < size {
        x
    } else if x >= size && x < 2.0 * size {
        x - size
    } else if x < 0.0 && x > -size {
        x + size
    } else {
        x.rem_euclid(size)
    }
}
/// [`wrap64`] in f32.
#[inline]
fn wrap32(x: f32, size: f32) -> f32 {
    if x >= 0.0 && x < size {
        x
    } else if x >= size && x < 2.0 * size {
        x - size
    } else if x < 0.0 && x > -size {
        x + size
    } else {
        x.rem_euclid(size)
    }
}
