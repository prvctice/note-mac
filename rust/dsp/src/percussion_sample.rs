//! A sampled pad's body (the drum machine's sampler): the recording read
//! at its pitch by a band-limited interpolator, through the tone filter and
//! the decay envelope, one or two channels. [`crate::percussion::PercussionVoice`]
//! wraps it in the drive, the level, the choke fade and the pan or balance.
//!
//! **Reading.** A Kaiser-windowed sinc ([`ZEROS`] zero crossings a side,
//! [`PHASES`] phases a crossing, linearly interpolated between phases). Its
//! cutoff follows the pitch: pitched up by `r`, the kernel widens by `r` and
//! its cutoff falls to the output's Nyquist over `r`, so what the shift
//! would push past Nyquist is filtered out of the recording first instead
//! of folding back (no aliasing). At unity rate on the output-rate path the
//! reader returns the stored samples themselves (no interpolation error).
//!
//! **Rate.** Without drive the body runs at the output rate. With drive it
//! runs at the voice's oversampled rate, so the soft clip's harmonics are
//! removed by the voice's half-band decimator rather than folded.
//!
//! Construction ([`SampleBody::new`]) is ordinary-thread work (it builds the
//! kernel, shared by every clone); everything else is allocation-free.
use crate::sample::Pcm;
use std::sync::Arc;

/// Zero crossings of the kernel on each side (at unity rate).
pub const ZEROS: usize = 16;
/// Kernel table points between two zero crossings.
pub const PHASES: usize = 512;
/// The kernel's cutoff as a fraction of Nyquist (the passband edge is a
/// little under it, the stopband a little over).
const CUTOFF: f64 = 0.94;
/// Kaiser window shape: about 90 dB of stopband.
const BETA: f64 = 9.0;

fn i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
    }
    sum
}

/// The one-sided kernel h(x), x in source samples at unity rate, sampled
/// every 1 / PHASES from 0 to ZEROS (one guard point).
fn kernel() -> Arc<[f32]> {
    let n = ZEROS * PHASES;
    let raw: Vec<f64> = (0..=n + 1)
        .map(|k| {
            let x = k as f64 / PHASES as f64;
            if x >= ZEROS as f64 {
                return 0.0;
            }
            let t = std::f64::consts::PI * CUTOFF * x;
            let sinc = if x == 0.0 { 1.0 } else { t.sin() / t };
            let w = i0(BETA * (1.0 - (x / ZEROS as f64).powi(2)).max(0.0).sqrt()) / i0(BETA);
            CUTOFF * sinc * w
        })
        .collect();
    // Unity gain at DC: the taps at whole offsets sum to 1.
    let total: f64 = raw[0] + 2.0 * (1..ZEROS).map(|z| raw[z * PHASES]).sum::<f64>();
    raw.iter().map(|v| (v / total) as f32).collect()
}

/// One sampled hit's state.
#[derive(Clone, Debug)]
pub struct SampleBody {
    kernel: Arc<[f32]>,
    pub(crate) on: bool,
    /// Source position and step per path sample.
    pos: f64,
    step: f64,
    /// Read the stored samples as they are (unity rate, whole positions).
    exact: bool,
    /// The kernel's scale (1, or 1 / the step when it is over 1) and the
    /// source samples it reaches on each side.
    scale: f32,
    reach: isize,
    pub(crate) stereo: bool,
    amp: f32,
    env: f32,
    /// Path samples so far, and before the decay's fall.
    elapsed: u64,
    hold: u64,
    k: f32,
    /// The tone filter per channel: (filter, highpass).
    filters: [Option<(crate::percussion::ToneFilter, bool)>; 2],
}

impl SampleBody {
    /// Ordinary thread: builds the shared kernel.
    pub fn new() -> Self {
        Self {
            kernel: kernel(),
            on: false,
            pos: 0.0,
            step: 1.0,
            exact: true,
            scale: 1.0,
            reach: ZEROS as isize,
            stereo: false,
            amp: 0.0,
            env: 0.0,
            elapsed: 0,
            hold: u64::MAX,
            k: 1.0,
            filters: [None, None],
        }
    }

    /// Start reading a recording of `frames` frames: `rate` its playback
    /// rate (1 as recorded), `path` the samples per output frame (1 or the
    /// oversampling), `path_rate` the path's rate in Hz, `hold` the
    /// fraction held before the decay's fall, `tone` 0..1, `amp` the
    /// velocity's level. No allocation.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start(
        &mut self,
        frames: usize,
        stereo: bool,
        rate: f32,
        path: usize,
        path_rate: f32,
        hold: f32,
        tone: f32,
        amp: f32,
    ) {
        let step = f64::from(rate) / path as f64;
        self.on = frames >= 2;
        self.pos = 0.0;
        self.step = step;
        // Pitched up past the output's Nyquist: narrow the band first.
        let up = f64::from(rate).max(1.0);
        self.scale = (1.0 / up) as f32;
        // Unity rate at the output rate: the stored samples themselves.
        self.exact = step == 1.0 && up == 1.0;
        self.reach = (ZEROS as f64 * up).ceil() as isize;
        self.stereo = stereo;
        self.amp = amp;
        self.env = 1.0;
        self.elapsed = 0;
        let length = (frames.saturating_sub(1)) as f64 / step;
        if hold >= 1.0 {
            self.hold = u64::MAX;
            self.k = 1.0;
        } else {
            let held = (length * f64::from(hold)) as f32;
            self.hold = held as u64;
            // The fall: half the hold, at least 4 ms.
            self.k = crate::percussion::decay_k((0.5 * held / path_rate).max(0.004), path_rate);
        }
        let t = tone - 0.5;
        let filter = if t < -1e-4 {
            Some((
                crate::percussion::ToneFilter::new(20000.0 * libm::exp2f(12.0 * t), 0.707, path_rate),
                false,
            ))
        } else if t > 1e-4 {
            Some((
                crate::percussion::ToneFilter::new(20.0 * libm::exp2f(12.0 * t), 0.707, path_rate),
                true,
            ))
        } else {
            None
        };
        self.filters = [filter, filter];
    }

    /// Reads per path sample for worker scheduling. A unity-rate pad can
    /// read the stored sample, while transposition widens the sinc kernel.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn render_cost(&self) -> u16 {
        if !self.on {
            return 1;
        }
        let reads = if self.exact { 1 } else { 2 * self.reach as u16 };
        let channels = 1 + u16::from(self.stereo);
        channels * (reads + 1 + u16::from(self.filters[0].is_some()))
    }

    /// Channel `data` at the current position.
    #[inline]
    fn read(&self, data: &[f32]) -> f32 {
        let pos = self.pos;
        let i = pos.floor();
        let at = i as isize;
        if self.exact && pos == i {
            return data.get(at as usize).copied().unwrap_or(0.0);
        }
        let len = data.len() as isize;
        let from = (at - self.reach + 1).max(0);
        let to = (at + self.reach).min(len - 1);
        let scale = self.scale;
        let phases = PHASES as f32;
        let last = ZEROS * PHASES;
        let mut acc = 0.0f32;
        let mut j = from;
        while j <= to {
            let d = ((pos - j as f64).abs() as f32) * scale * phases;
            let k = d as usize;
            if k < last {
                let f = d - k as f32;
                let h = self.kernel[k] + (self.kernel[k + 1] - self.kernel[k]) * f;
                acc += data[j as usize] * h;
            }
            j += 1;
        }
        acc * scale
    }

    /// The next path sample of each channel (the right is the left's for a
    /// mono recording), through the tone filter and the decay. The body
    /// ends at the recording's end, without it, or once the decay is
    /// silent. No allocation.
    #[inline]
    pub(crate) fn tick(&mut self, pcm: Option<&Pcm>) -> [f32; 2] {
        if !self.on {
            return [0.0; 2];
        }
        let Some(left) = pcm.and_then(|p| p.channel(0)) else {
            self.on = false;
            return [0.0; 2];
        };
        if self.pos > (left.len() - 1) as f64 {
            self.on = false;
            return [0.0; 2];
        }
        let mut out = [self.read(left), 0.0];
        let right = if self.stereo {
            pcm.and_then(|p| p.channel(1))
        } else {
            None
        };
        if let Some(right) = right {
            out[1] = self.read(right);
        }
        let channels = if right.is_some() { 2 } else { 1 };
        for (x, filter) in out.iter_mut().zip(&mut self.filters).take(channels) {
            if let Some((f, high)) = filter {
                *x = if *high { f.highpass(*x) } else { f.lowpass(*x) };
            }
            *x = *x * self.amp * self.env;
        }
        if channels == 1 {
            out[1] = out[0];
        }
        self.pos += self.step;
        if self.elapsed >= self.hold {
            self.env *= self.k;
            if self.env * self.amp < crate::percussion::SILENCE * 0.1 {
                self.on = false;
            }
        }
        self.elapsed += 1;
        out
    }
}

impl Default for SampleBody {
    fn default() -> Self {
        Self::new()
    }
}
