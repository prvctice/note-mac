//! Prepared stereo room and zero-latency partitioned convolution. Preparation
//! owns allocation/planning. Rendering owns fixed histories, scratch and future
//! output; no threads, locks, I/O or allocation run in process/reset.
use crate::Error;
use rustfft::{num_complex::Complex32, Fft, FftPlannerScalar};
use std::sync::Arc;

const HEAD: usize = 128;
const QUANTUM: usize = 128;
const BLOCK: usize = 2048;
pub const MAX_IMPULSE_FRAMES: usize = 1_048_576;
type Spectrum = Box<[Complex32]>;
fn zeros(n: usize) -> Result<Spectrum, Error> {
    let mut values = Vec::new();
    values.try_reserve_exact(n).map_err(|_| Error::Capacity)?;
    values.resize(n, Complex32::new(0.0, 0.0));
    Ok(values.into_boxed_slice())
}

/// Raw impulse, before ConvolverNode-style normalization. Mono impulses are
/// duplicated; stereo inputs still retain independent convolution histories.
pub struct Impulse {
    rate: f64,
    samples: Box<[[f32; 2]]>,
    channels: usize,
    scale: f32,
}
impl Impulse {
    pub fn new(
        rate: f64,
        left: Vec<f32>,
        right: Option<Vec<f32>>,
        normalize: bool,
    ) -> Result<Self, Error> {
        if !rate.is_finite()
            || !(8000.0..=384000.0).contains(&rate)
            || left.is_empty()
            || left.len() > MAX_IMPULSE_FRAMES
            || !left.iter().all(|s| s.is_finite())
            || right
                .as_ref()
                .is_some_and(|r| r.len() != left.len() || !r.iter().all(|s| s.is_finite()))
        {
            return Err(Error::InvalidParameter);
        }
        let rate = f64::from(rate as f32);
        let channels = if right.is_some() { 2 } else { 1 };
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(left.len())
            .map_err(|_| Error::Capacity)?;
        samples.extend(
            left.iter()
                .enumerate()
                .map(|(i, l)| [*l, right.as_ref().map_or(*l, |r| r[i])]),
        );
        let scale = if normalize {
            let mut power = 0.0_f64;
            for pair in &samples {
                for sample in &pair[..channels] {
                    power += f64::from(*sample) * f64::from(*sample);
                }
            }
            let power =
                (libm::sqrt(power / (channels * samples.len()) as f64) as f32).max(0.000125);
            let calibration = libm::pow(10.0, f64::from(-58.0_f32 * 0.05)) as f32;
            let mut scale = 1.0_f32 / power;
            scale *= calibration;
            scale *= 44100.0_f32 / rate as f32;
            scale
        } else {
            1.0
        };
        Ok(Self {
            rate,
            samples: samples.into_boxed_slice(),
            channels,
            scale,
        })
    }
    /// The existing NOTE room: one RNG shared across both channels, the authored
    /// pre-delay, damped noise, onset ramp and channel-offset early reflections.
    pub fn room(rate: f64, normalize: bool) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidParameter);
        }
        let rate = f64::from(rate as f32);
        let length = (rate * 2.4).floor() as usize;
        let start = (rate * 0.016).floor() as usize;
        let mut channels = [Vec::new(), Vec::new()];
        let mut seed = 127_u32;
        for (ch, data) in channels.iter_mut().enumerate() {
            data.try_reserve_exact(length)
                .map_err(|_| Error::Capacity)?;
            data.resize(length, 0.0);
            let mut low = 0.0_f64;
            let mut dc = 0.0_f64;
            for (i, sample) in data.iter_mut().enumerate().skip(start) {
                let t = i as f64 / rate - 0.016;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = f64::from(seed) / 2147483648.0 - 1.0;
                low += 0.19 * (n - low);
                dc += 0.004 * (low - dc);
                *sample = (((low - dc) * libm::exp(-t * 3.6)
                    + (n - low) * 0.15 * libm::exp(-t * 7.0))
                    * (t / 0.03).min(1.0)) as f32;
            }
            for (j, t) in [0.027, 0.041, 0.067, 0.093].iter().enumerate() {
                let index = ((t + ch as f64 * 0.003) * rate).floor() as usize;
                data[index] = (f64::from(data[index]) + 0.12 / (j + 1) as f64) as f32;
            }
        }
        let [left, right] = channels;
        Self::new(rate, left, Some(right), normalize)
    }
    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn samples(&self) -> &[[f32; 2]] {
        &self.samples
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    pub fn len(&self) -> usize {
        self.samples.len()
    }
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

struct Kernel {
    block: usize,
    offset: usize,
    parts: usize,
    coefficients: [Spectrum; 2],
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
}
/// Immutable coefficients and FFT plans. Construct on the preparation thread,
/// then move into a renderer before it starts. The raw impulse remains readable.
pub struct Prepared {
    impulse: Impulse,
    head: [[f32; 2]; HEAD],
    head_length: usize,
    head_active: [bool; 2],
    kernels: Vec<Kernel>,
    future_length: usize,
    tail_frames: usize,
}
impl Prepared {
    pub fn new(impulse: Impulse) -> Result<Self, Error> {
        let mut head = [[0.0; 2]; HEAD];
        let mut head_active = [false; 2];
        let head_length = impulse.len().min(HEAD);
        for (target, source) in head.iter_mut().zip(impulse.samples()) {
            for ch in 0..2 {
                target[ch] = source[ch] * impulse.scale;
                head_active[ch] |= target[ch] != 0.0;
            }
        }
        let mut planner = FftPlannerScalar::<f32>::new();
        let mut kernels = Vec::new();
        let mut block = HEAD;
        let mut future_span = 0;
        let mut tail_frames = head_length - 1;
        loop {
            let offset = if block == BLOCK { block * 2 } else { block };
            if offset >= impulse.len() {
                break;
            }
            let length = (if block == BLOCK {
                impulse.len() - offset
            } else if block * 2 == BLOCK {
                block * 3
            } else {
                block
            })
            .min(impulse.len() - offset);
            if impulse.samples[offset..offset + length]
                .iter()
                .any(|s| s[0] != 0.0 || s[1] != 0.0)
            {
                let fft_size = block * 2;
                let parts = length.div_ceil(block);
                let forward = planner.plan_fft_forward(fft_size);
                let inverse = planner.plan_fft_inverse(fft_size);
                let mut scratch = zeros(forward.get_inplace_scratch_len())?;
                let mut coefficients = [zeros(parts * fft_size)?, zeros(parts * fft_size)?];
                for (ch, channel) in coefficients.iter_mut().enumerate() {
                    for (part, values) in channel.chunks_exact_mut(fft_size).enumerate() {
                        for (i, target) in values.iter_mut().take(block).enumerate() {
                            if let Some(sample) = impulse
                                .samples
                                .get(offset + part * block + i)
                                .filter(|_| part * block + i < length)
                            {
                                target.re = sample[ch] * impulse.scale;
                            }
                        }
                        forward.process_with_scratch(values, &mut scratch);
                        // The inverse FFT is unnormalized; powers of two make
                        // this scaling exact, without a render-time extra pass.
                        for value in values {
                            *value /= fft_size as f32;
                        }
                    }
                    if !channel.iter().all(|v| v.re.is_finite() && v.im.is_finite()) {
                        return Err(Error::InvalidParameter);
                    }
                }
                future_span = future_span.max(offset + fft_size);
                tail_frames = tail_frames.max(offset + (parts + 1) * block - 1);
                kernels.push(Kernel {
                    block,
                    offset,
                    parts,
                    coefficients,
                    forward,
                    inverse,
                });
            }
            if block == BLOCK {
                break;
            }
            block *= 2;
        }
        Ok(Self {
            impulse,
            head,
            head_length,
            head_active,
            kernels,
            future_length: (future_span + 1).next_power_of_two(),
            tail_frames,
        })
    }
    pub fn impulse(&self) -> &Impulse {
        &self.impulse
    }
    /// Conservative processing tail, including FFT partition padding. This is
    /// not added latency: every actual impulse tap keeps its original position.
    pub fn tail_frames(&self) -> usize {
        self.tail_frames
    }
}

struct Job {
    write: usize,
    part: usize,
    start: u64,
    active: [bool; 2],
}
struct Stage {
    history: [Spectrum; 2],
    flags: [Box<[bool]>; 2],
    work: [Spectrum; 2],
    scratch: Spectrum,
    phase: usize,
    write: usize,
    input_active: [bool; 2],
    job: Option<Job>,
}
impl Stage {
    fn new(kernel: &Kernel) -> Result<Self, Error> {
        let fft_size = kernel.block * 2;
        // One extra history slot lets the following input block fill while a
        // deferred job still reads the oldest block in its own convolution.
        let history = [
            zeros((kernel.parts + 1) * fft_size)?,
            zeros((kernel.parts + 1) * fft_size)?,
        ];
        Ok(Self {
            history,
            flags: [
                vec![false; kernel.parts + 1].into_boxed_slice(),
                vec![false; kernel.parts + 1].into_boxed_slice(),
            ],
            work: [zeros(fft_size)?, zeros(fft_size)?],
            scratch: zeros(
                kernel
                    .forward
                    .get_inplace_scratch_len()
                    .max(kernel.inverse.get_inplace_scratch_len()),
            )?,
            phase: 0,
            write: 0,
            input_active: [false; 2],
            job: None,
        })
    }
    fn reset(&mut self) {
        for history in &mut self.history {
            history.fill(Complex32::new(0.0, 0.0));
        }
        for flags in &mut self.flags {
            flags.fill(false);
        }
        for work in &mut self.work {
            work.fill(Complex32::new(0.0, 0.0));
        }
        self.scratch.fill(Complex32::new(0.0, 0.0));
        self.phase = 0;
        self.write = 0;
        self.input_active = [false; 2];
        self.job = None;
    }
    fn process(&mut self, kernel: &Kernel, input: [f32; 2], frame: u64, future: &mut [[f32; 2]]) {
        let size = kernel.block * 2;
        let histories = kernel.parts + 1;
        if self.phase == 0 {
            for ch in 0..2 {
                self.history[ch][self.write * size..(self.write + 1) * size]
                    .fill(Complex32::new(0.0, 0.0));
                self.flags[ch][self.write] = false;
            }
            self.input_active = [false; 2];
        }
        for (ch, sample) in input.into_iter().enumerate() {
            self.history[ch][self.write * size + self.phase].re = sample;
            self.input_active[ch] |= sample != 0.0;
        }
        self.phase += 1;
        if self.phase == kernel.block {
            debug_assert!(
                self.job.is_none(),
                "Previous deferred convolution missed its deadline"
            );
            for ch in 0..2 {
                self.flags[ch][self.write] = self.input_active[ch];
                if self.input_active[ch] {
                    kernel.forward.process_with_scratch(
                        &mut self.history[ch][self.write * size..(self.write + 1) * size],
                        &mut self.scratch,
                    );
                }
                self.work[ch].fill(Complex32::new(0.0, 0.0));
            }
            self.job = Some(Job {
                write: self.write,
                part: 0,
                start: frame + 1 - kernel.block as u64 + kernel.offset as u64,
                active: [false; 2],
            });
            self.write = (self.write + 1) % histories;
            self.phase = 0;
        }
        if !(frame + 1).is_multiple_of(QUANTUM as u64) {
            return;
        }
        let Some(job) = self.job.as_mut() else {
            return;
        };
        let budget = if kernel.offset >= 2 * kernel.block {
            kernel.parts.div_ceil(kernel.block / QUANTUM)
        } else {
            kernel.parts
        };
        let end = (job.part + budget).min(kernel.parts);
        for part in job.part..end {
            let index = (job.write + histories - part) % histories;
            for ch in 0..2 {
                if !self.flags[ch][index] {
                    continue;
                }
                job.active[ch] = true;
                let input = &self.history[ch][index * size..(index + 1) * size];
                let coefficients = &kernel.coefficients[ch][part * size..(part + 1) * size];
                for ((output, x), h) in self.work[ch].iter_mut().zip(input).zip(coefficients) {
                    output.re += x.re * h.re - x.im * h.im;
                    output.im += x.re * h.im + x.im * h.re;
                }
            }
        }
        job.part = end;
        if job.part != kernel.parts {
            return;
        }
        let job = self.job.take().unwrap();
        debug_assert!(
            job.start > frame,
            "Convolution tried to write output after its sample time"
        );
        let mask = future.len() - 1;
        for (ch, work) in self.work.iter_mut().enumerate() {
            if !job.active[ch] {
                continue;
            }
            kernel.inverse.process_with_scratch(work, &mut self.scratch);
            for (i, sample) in work.iter().enumerate() {
                future[(job.start as usize + i) & mask][ch] += sample.re;
            }
        }
    }
}

pub struct Convolver {
    prepared: Prepared,
    stages: Vec<Stage>,
    history: [[f32; 2]; HEAD],
    future: Box<[[f32; 2]]>,
    frame: u64,
}
impl Convolver {
    pub fn new(prepared: Prepared) -> Result<Self, Error> {
        let mut stages = Vec::new();
        for kernel in &prepared.kernels {
            stages.push(Stage::new(kernel)?);
        }
        let mut future = Vec::new();
        future
            .try_reserve_exact(prepared.future_length)
            .map_err(|_| Error::Capacity)?;
        future.resize(prepared.future_length, [0.0; 2]);
        Ok(Self {
            prepared,
            stages,
            history: [[0.0; 2]; HEAD],
            future: future.into_boxed_slice(),
            frame: 0,
        })
    }
    pub fn prepared(&self) -> &Prepared {
        &self.prepared
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.future.fill([0.0; 2]);
        self.frame = 0;
        for stage in &mut self.stages {
            stage.reset();
        }
    }
    /// Finite stereo input; mono buses duplicate their input before this call.
    /// Arbitrary host chunk sizes preserve the same sample/partition clocks.
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let index = self.frame as usize & (HEAD - 1);
        self.history[index] = input;
        let mut direct = [0.0_f64; 2];
        for (ch, direct) in direct.iter_mut().enumerate() {
            if !self.prepared.head_active[ch] {
                continue;
            }
            for tap in 0..self.prepared.head_length {
                *direct += f64::from(self.history[(index + HEAD - tap) & (HEAD - 1)][ch])
                    * f64::from(self.prepared.head[tap][ch]);
            }
        }
        let index = self.frame as usize & (self.future.len() - 1);
        let delayed = self.future[index];
        self.future[index] = [0.0; 2];
        for (stage, kernel) in self.stages.iter_mut().zip(&self.prepared.kernels) {
            stage.process(kernel, input, self.frame, &mut self.future);
        }
        self.frame += 1;
        [direct[0] as f32 + delayed[0], direct[1] as f32 + delayed[1]]
    }
}

#[cfg(test)]
#[path = "convolver_tests.rs"]
mod tests;
