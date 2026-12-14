//! Sample-rate conversion: a live, drift-compensating monitor resampler for
//! the output callback, and an offline windowed-sinc resampler for takes.
use super::capture::{InputShared, MonitorConsumer, MONITOR_FRAMES};
use super::clock::mono_ns;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Smoothing time constant of the measured ring fill (s).
const FILL_TAU_S: f64 = 0.25;
/// Proportional time constant: a fill error of E seconds changes the rate by E/T.
const LOOP_P_S: f64 = 4.0;
/// Integral time constant; with LOOP_P_S this is a critically damped loop.
const LOOP_I_S: f64 = 16.0;
/// Largest rate correction the loop may apply (0.5 %, ~8.6 cents).
const MAX_CORRECTION: f64 = 0.005;
/// Smallest target fill, in seconds of input (128 frames at 48 kHz), for
/// very small callbacks.
const MIN_TARGET_S: f64 = 128.0 / 48_000.0;
/// Jitter headroom over one pull plus one input callback, in seconds of
/// input (32 frames at 48 kHz).
const TARGET_MARGIN_S: f64 = 32.0 / 48_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorStats {
    pub underruns: u64,
    pub overruns: u64,
    /// Input frames consumed per output frame, including the drift correction.
    pub ratio: f64,
    /// Smoothed, phase-corrected ring fill in input frames.
    pub fill: f64,
    /// Target ring fill in input frames.
    pub target: f64,
    pub primed: bool,
}

/// Output-callback side of input monitoring. `render` never allocates.
pub struct MonitorResampler {
    input: MonitorConsumer,
    shared: Arc<InputShared>,
    out_rate: u32,
    in_rate: u32,
    generation: u64,
    /// Hermite window x[-1], x[0], x[1], x[2]; output lies between x[0] and x[1].
    window: [[f32; 2]; 4],
    phase: f64,
    ratio: f64,
    integral: f64,
    smoothed: f64,
    max_pull: usize,
    primed: bool,
    underruns: u64,
    overruns: u64,
}

#[inline]
fn hermite(w: &[[f32; 2]; 4], t: f32) -> [f32; 2] {
    let mut out = [0.0; 2];
    for (c, out) in out.iter_mut().enumerate() {
        let (xm1, x0, x1, x2) = (w[0][c], w[1][c], w[2][c], w[3][c]);
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        *out = ((c3 * t + c2) * t + c1) * t + x0;
    }
    out
}

impl MonitorResampler {
    pub fn new(out_rate: u32, input: MonitorConsumer, shared: Arc<InputShared>) -> Self {
        let mut resampler = Self {
            input,
            shared,
            out_rate: out_rate.max(1),
            in_rate: 0,
            generation: u64::MAX,
            window: [[0.0; 2]; 4],
            phase: 0.0,
            ratio: 1.0,
            integral: 0.0,
            smoothed: 0.0,
            max_pull: 0,
            primed: false,
            underruns: 0,
            overruns: 0,
        };
        resampler.reset();
        resampler
    }

    fn nominal(&self) -> f64 {
        self.in_rate.max(1) as f64 / self.out_rate as f64
    }

    fn reset(&mut self) {
        self.in_rate = self.shared.rate.load(Ordering::Acquire).max(1);
        self.window = [[0.0; 2]; 4];
        self.phase = 0.0;
        self.integral = 0.0;
        self.smoothed = 0.0;
        self.max_pull = 0;
        self.primed = false;
        self.ratio = self.nominal();
    }

    /// Target fill in input frames, as [`Self::measured_fill`] sees it at
    /// render time before the pull: one output pull plus one input callback
    /// plus 32 frames (at 48 kHz) of jitter headroom, never below 128 frames
    /// at 48 kHz. Margin and floor are in time, so they scale with the rate.
    ///
    /// The measured fill counts half an input callback less than the ring
    /// holds just before a delivery, so the ring never falls below
    /// `pull + burst / 2 + margin` before a pull: after the pull at least
    /// half an input callback plus the margin is left. The monitor path adds
    /// `target - burst / 2` input frames over device latency (4.7 ms at
    /// 48 kHz with 128-frame callbacks; `tests/monitor_latency.rs`).
    pub fn target(&self) -> f64 {
        let rate = self.in_rate.max(1) as f64;
        let pull = self.max_pull as f64 * self.nominal();
        let burst = self.shared.callback_frames.load(Ordering::Relaxed) as f64;
        (pull + burst + TARGET_MARGIN_S * rate)
            .max(MIN_TARGET_S * rate)
            .min(MONITOR_FRAMES as f64 / 3.0)
    }

    pub fn stats(&self) -> MonitorStats {
        MonitorStats {
            underruns: self.underruns,
            overruns: self.overruns,
            ratio: self.ratio,
            fill: self.smoothed,
            target: self.target(),
            primed: self.primed,
        }
    }

    /// Ring fill plus the input-callback phase: frames the input device has
    /// captured since its last delivery, minus half a delivery. The raw fill
    /// seen at render time steps by a whole input buffer as the two
    /// callbacks drift past each other; this sum does not, so the loop
    /// follows the true clock ratio instead of the callback beat.
    fn measured_fill(&self, mono_now: u64) -> f64 {
        for _ in 0..4 {
            let before = self.shared.anchor();
            let fill = self.input.len() as f64;
            let after = self.shared.anchor();
            if before != after {
                continue;
            }
            let Some(anchor) = after else { return fill };
            let burst = anchor.frames as f64;
            let elapsed =
                mono_now.saturating_sub(anchor.mono_ns) as f64 * self.in_rate as f64 / 1e9;
            return fill + elapsed.min(1.5 * burst) - 0.5 * burst;
        }
        self.input.len() as f64
    }

    /// Output callback: fills exactly `out.len()` frames.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        self.render_at(out, mono_ns());
    }

    /// `render` with an explicit `mono_ns()` reading, for simulations that
    /// run faster than real time (pair with `InputProcessor::process_at`).
    pub fn render_at(&mut self, out: &mut [[f32; 2]], mono_now: u64) {
        if out.is_empty() {
            return;
        }
        let generation = self.shared.generation();
        if !self.shared.monitoring.load(Ordering::Acquire) {
            // Stale frames must not play when monitoring resumes.
            self.input.skip(MONITOR_FRAMES);
            if self.primed || self.generation != generation {
                self.reset();
                self.generation = generation;
            }
            out.fill([0.0; 2]);
            return;
        }
        if generation != self.generation {
            // A new stream: old and new frames cannot be told apart, so start over.
            self.input.skip(MONITOR_FRAMES);
            self.reset();
            self.generation = generation;
        }
        self.max_pull = self.max_pull.max(out.len());
        let target = self.target();
        let fill = self.input.len() as f64;
        if !self.primed {
            if fill < target {
                out.fill([0.0; 2]);
                return;
            }
            self.primed = true;
            self.smoothed = self.measured_fill(mono_now);
        }
        let overrun_at = (4.0 * target).min(MONITOR_FRAMES as f64 * 0.75);
        if fill > overrun_at {
            self.input.skip((fill - target) as usize);
            self.overruns += 1;
            self.smoothed = self.measured_fill(mono_now);
        }
        let measured = self.measured_fill(mono_now);
        let dt = out.len() as f64 / self.out_rate as f64;
        self.smoothed += (measured - self.smoothed) * (1.0 - (-dt / FILL_TAU_S).exp());
        // Fill error in seconds of input; positive means too much buffered,
        // so consume faster (raise the ratio).
        let error = (self.smoothed - target) / self.in_rate as f64;
        self.integral = (self.integral + error / (LOOP_P_S * LOOP_I_S) * dt)
            .clamp(-MAX_CORRECTION, MAX_CORRECTION);
        let correction = (error / LOOP_P_S + self.integral).clamp(-MAX_CORRECTION, MAX_CORRECTION);
        self.ratio = self.nominal() * (1.0 + correction);

        for i in 0..out.len() {
            while self.phase >= 1.0 {
                match self.input.pop() {
                    Some(frame) => {
                        self.window = [self.window[1], self.window[2], self.window[3], frame];
                        self.phase -= 1.0;
                    }
                    None => {
                        // Underrun: silence, then re-prime to the target.
                        out[i..].fill([0.0; 2]);
                        self.underruns += 1;
                        self.primed = false;
                        return;
                    }
                }
            }
            out[i] = hermite(&self.window, self.phase as f32);
            self.phase += self.ratio;
        }
    }
}

/// Offline resampler: 32 zero crossings each side, Kaiser window.
const ZEROS: f64 = 32.0;
const KAISER_BETA: f64 = 9.0;
/// Cutoff relative to the lower Nyquist, leaving room for the transition band.
const ROLLOFF: f64 = 0.97;
/// Kernel phases per input sample; weights are linearly interpolated between them.
const PHASES: usize = 1024;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..200 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a8, a_tail) = a.as_chunks::<8>();
    let (b8, b_tail) = b.as_chunks::<8>();
    let mut acc = [0.0f32; 8];
    for (x, y) in a8.iter().zip(b8) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let tail: f32 = a_tail.iter().zip(b_tail).map(|(x, y)| x * y).sum();
    acc.iter().sum::<f32>() + tail
}

/// Ordinary thread only. `ratio` = output frames per input frame. Output has
/// `round(frames · ratio)` frames; output frame j samples input position j/ratio.
/// `ratio == 1.0` returns a bit-identical copy.
pub fn resample_offline(interleaved: &[f32], channels: usize, ratio: f64) -> Vec<f32> {
    if ratio == 1.0 {
        return interleaved.to_vec();
    }
    if channels == 0 || !ratio.is_finite() || ratio <= 0.0 {
        return Vec::new();
    }
    let frames = interleaved.len() / channels;
    let fc = ROLLOFF * ratio.min(1.0);
    let half = (ZEROS / fc).ceil() as usize;
    let taps = 2 * half;
    let i0_beta = bessel_i0(KAISER_BETA);
    // bank[p][m] = h(p/PHASES + half - 1 - m), each row normalized to unity DC gain.
    let mut bank = vec![0.0f32; (PHASES + 1) * taps];
    let mut row = vec![0.0f64; taps];
    for p in 0..=PHASES {
        let frac = p as f64 / PHASES as f64;
        for (m, w) in row.iter_mut().enumerate() {
            let t = frac + half as f64 - 1.0 - m as f64;
            let u = (t / half as f64).clamp(-1.0, 1.0);
            let window = bessel_i0(KAISER_BETA * (1.0 - u * u).sqrt()) / i0_beta;
            *w = fc * sinc(fc * t) * window;
        }
        let sum: f64 = row.iter().sum();
        for (dst, w) in bank[p * taps..(p + 1) * taps].iter_mut().zip(&row) {
            *dst = (w / sum) as f32;
        }
    }
    let planes: Vec<Vec<f32>> = (0..channels)
        .map(|c| {
            interleaved[..frames * channels]
                .iter()
                .skip(c)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect();
    let out_frames = (frames as f64 * ratio).round() as usize;
    let mut out = vec![0.0f32; out_frames * channels];
    let mut weights = vec![0.0f32; taps];
    for j in 0..out_frames {
        let x = j as f64 / ratio;
        let base = x.floor();
        let fp = (x - base) * PHASES as f64;
        let p = (fp as usize).min(PHASES - 1);
        let a = (fp - p as f64) as f32;
        let (b0, b1) = (
            &bank[p * taps..(p + 1) * taps],
            &bank[(p + 1) * taps..(p + 2) * taps],
        );
        for ((w, &lo), &hi) in weights.iter_mut().zip(b0).zip(b1) {
            *w = lo + a * (hi - lo);
        }
        let first = base as i64 - half as i64 + 1;
        let frame = &mut out[j * channels..(j + 1) * channels];
        if first >= 0 && first as usize + taps <= frames {
            let first = first as usize;
            for (dst, plane) in frame.iter_mut().zip(&planes) {
                *dst = dot(&plane[first..first + taps], &weights);
            }
        } else {
            for (dst, plane) in frame.iter_mut().zip(&planes) {
                let mut acc = 0.0f32;
                for (m, w) in weights.iter().enumerate() {
                    let i = first + m as i64;
                    if i >= 0 && (i as usize) < frames {
                        acc += plane[i as usize] * w;
                    }
                }
                *dst = acc;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::capture::input_rings;
    use super::*;
    use std::f64::consts::TAU;

    /// Residual after a least-squares fit of a·sin + b·cos + c at `freq`
    /// (cycles per sample), relative to the fitted tone, in dB.
    fn thd_n_db(signal: &[f64], freq: f64) -> f64 {
        let basis = |n: usize| {
            let w = TAU * freq * n as f64;
            [w.sin(), w.cos(), 1.0]
        };
        let mut ata = [[0.0f64; 3]; 3];
        let mut aty = [0.0f64; 3];
        for (n, &y) in signal.iter().enumerate() {
            let b = basis(n);
            for r in 0..3 {
                aty[r] += b[r] * y;
                for c in 0..3 {
                    ata[r][c] += b[r] * b[c];
                }
            }
        }
        // Solve the 3x3 normal equations by Gaussian elimination.
        let mut m = [[0.0f64; 4]; 3];
        for r in 0..3 {
            m[r][..3].copy_from_slice(&ata[r]);
            m[r][3] = aty[r];
        }
        for col in 0..3 {
            for r in col + 1..3 {
                let f = m[r][col] / m[col][col];
                let pivot = m[col];
                for (dst, p) in m[r][col..].iter_mut().zip(&pivot[col..]) {
                    *dst -= f * p;
                }
            }
        }
        let mut x = [0.0f64; 3];
        for r in (0..3).rev() {
            let s: f64 = (r + 1..3).map(|c| m[r][c] * x[c]).sum();
            x[r] = (m[r][3] - s) / m[r][r];
        }
        let (mut tone, mut resid) = (0.0, 0.0);
        for (n, &y) in signal.iter().enumerate() {
            let b = basis(n);
            let fit = x[0] * b[0] + x[1] * b[1];
            tone += fit * fit;
            let e = y - fit - x[2];
            resid += e * e;
        }
        10.0 * (resid / tone).log10()
    }

    fn sine(rate: f64, freq: f64, frames: usize, amp: f64) -> Vec<f32> {
        (0..frames)
            .map(|n| (amp * (TAU * freq * n as f64 / rate).sin()) as f32)
            .collect()
    }

    #[test]
    fn audio_input_offline_identity_is_bit_exact() {
        let input: Vec<f32> = (0..999)
            .map(|i| ((i * 7919) % 1000) as f32 * 1e-3 - 0.5)
            .collect();
        let mut odd = input.clone();
        odd[3] = -0.0;
        odd[4] = f32::from_bits(1); // subnormal
        let out = resample_offline(&odd, 3, 1.0);
        assert_eq!(
            out.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            odd.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
        );
        assert!(resample_offline(&input, 0, 1.5).is_empty());
        assert!(resample_offline(&input, 1, f64::NAN).is_empty());
    }

    #[test]
    fn audio_input_offline_upsampling_is_clean_and_the_right_length() {
        let frames = 88200;
        let input = sine(44100.0, 1000.0, frames, 0.5);
        let stereo: Vec<f32> = input.iter().flat_map(|&s| [s, -s]).collect();
        let ratio = 48000.0 / 44100.0;
        let out = resample_offline(&stereo, 2, ratio);
        let out_frames = out.len() / 2;
        assert_eq!(out.len() % 2, 0);
        assert!((out_frames as f64 - frames as f64 * ratio).abs() <= 1.0);
        let left: Vec<f64> = out.iter().step_by(2).map(|&x| x as f64).collect();
        let right: Vec<f64> = out.iter().skip(1).step_by(2).map(|&x| -x as f64).collect();
        let middle = &left[9600..out_frames - 9600];
        let db = thd_n_db(middle, 1000.0 / 48000.0);
        assert!(db < -90.0, "THD+N {db:.1} dB");
        assert!(thd_n_db(&right[9600..out_frames - 9600], 1000.0 / 48000.0) < -90.0);
        // Gain is unity in the passband and the phase is not delayed.
        let n = 20_000;
        let expect = 0.5 * (TAU * 1000.0 * n as f64 / 48000.0).sin();
        assert!((left[n] - expect).abs() < 1e-4, "{} vs {expect}", left[n]);
        // A drift factor keeps working.
        let drift = resample_offline(&input, 1, ratio * 1.000_012_3);
        assert!((drift.len() as f64 - frames as f64 * ratio * 1.000_012_3).abs() <= 1.0);
    }

    #[test]
    fn audio_input_offline_downsampling_rejects_content_above_the_new_nyquist() {
        let frames = 96000;
        let high = resample_offline(&sine(96000.0, 30000.0, frames, 0.5), 1, 0.5);
        let low = resample_offline(&sine(96000.0, 1000.0, frames, 0.5), 1, 0.5);
        assert_eq!(high.len(), 48000);
        let rms = |s: &[f32]| {
            (s.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
        };
        let atten = 20.0 * (rms(&high[4800..43200]) / (0.5 / 2f64.sqrt())).log10();
        assert!(atten < -60.0, "30 kHz only attenuated {atten:.1} dB");
        let pass = 20.0 * (rms(&low[4800..43200]) / (0.5 / 2f64.sqrt())).log10();
        assert!(pass.abs() < 0.01, "1 kHz passband gain {pass:.3} dB");
    }

    /// Release-mode budget check: `cargo test --release -- --ignored offline_minute`.
    #[test]
    #[ignore]
    fn audio_input_offline_minute_of_stereo_is_fast() {
        let input: Vec<f32> = sine(44100.0, 440.0, 44100 * 60 * 2, 0.5);
        let started = std::time::Instant::now();
        let out = resample_offline(&input, 2, 48000.0 / 44100.0 * 1.000_012_3);
        let took = started.elapsed();
        assert_eq!(out.len() % 2, 0);
        eprintln!("one minute of 44.1 kHz stereo -> 48 kHz in {took:?}");
        assert!(took < std::time::Duration::from_millis(500), "{took:?}");
    }

    /// Event-driven simulation of an input device whose clock runs `ppm`
    /// fast against the output device, for `seconds` of host time.
    struct Run {
        left: Vec<f32>,
        resampler: MonitorResampler,
        fills: Vec<f64>,
        ratios: Vec<f64>,
    }

    #[derive(Clone, Copy)]
    struct Sim {
        in_rate: u32,
        out_rate: u32,
        ppm: f64,
        seconds: f64,
        in_block: usize,
        out_block: usize,
        /// Each callback runs up to this late (uniform), never out of order.
        jitter_s: f64,
    }

    impl Sim {
        fn new(in_rate: u32, out_rate: u32, ppm: f64) -> Self {
            Self {
                in_rate,
                out_rate,
                ppm,
                seconds: 62.0,
                in_block: 256,
                out_block: 256,
                jitter_s: 0.0,
            }
        }
    }

    fn simulate_with(sim: Sim) -> Run {
        let Sim {
            in_rate,
            out_rate,
            ppm,
            seconds,
            in_block,
            out_block,
            jitter_s,
        } = sim;
        let (mut processor, _rec, monitor, shared) = input_rings();
        processor.attach(in_rate, 2);
        shared.monitoring.store(true, Ordering::Release);
        let mut resampler = MonitorResampler::new(out_rate, monitor, shared.clone());
        let in_period = in_block as f64 / (in_rate as f64 * (1.0 + ppm * 1e-6));
        let out_period = out_block as f64 / out_rate as f64;
        // Nominal callback times; each runs `late` after it.
        let (mut t_in, mut t_out) = (0.0f64, 0.0013f64);
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut jitter = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 * jitter_s
        };
        let (mut late_in, mut late_out) = (jitter(), jitter());
        let mut n_in = 0usize;
        let mut buf = vec![0.0f32; in_block * 2];
        let mut out = vec![[0.0f32; 2]; out_block];
        let mut left = Vec::new();
        let mut fills = Vec::new();
        let mut ratios = Vec::new();
        while t_out < seconds {
            if t_in + late_in <= t_out + late_out {
                for k in 0..in_block {
                    let s =
                        (0.5 * (TAU * 1000.0 * (n_in + k) as f64 / in_rate as f64).sin()) as f32;
                    buf[2 * k] = s;
                    buf[2 * k + 1] = s;
                }
                let delivered = ((t_in + late_in) * 1e9) as u64;
                processor.process_at(&buf, 2, (t_in * 1e9) as u64, delivered);
                n_in += in_block;
                t_in += in_period;
                // A late callback cannot overtake the next one.
                late_in = jitter().max(late_in - in_period);
            } else {
                resampler.render_at(&mut out, ((t_out + late_out) * 1e9) as u64);
                left.extend(out.iter().map(|f| f[0]));
                fills.push(resampler.input.len() as f64);
                ratios.push(resampler.stats().ratio);
                t_out += out_period;
                late_out = jitter().max(late_out - out_period);
            }
        }
        Run {
            left,
            resampler,
            fills,
            ratios,
        }
    }

    /// Every Buffer step (`device::BUFFER_STEPS`) on both devices, and the
    /// largest at 192 kHz (4096-frame callbacks): no underrun, no overrun,
    /// the target one pull plus one input callback plus the margin.
    #[test]
    fn audio_input_monitor_holds_at_every_buffer_step() {
        for (rate, block) in [(48000, 128), (48000, 512), (48000, 1024), (192000, 4096)] {
            eprintln!("{rate} Hz, {block}-frame callbacks");
            check_monitor_with(Sim {
                in_block: block,
                out_block: block,
                ..Sim::new(rate, rate, 30.0)
            });
        }
        // Unequal steps: the input at its own default, the output smallest.
        check_monitor_with(Sim {
            in_block: 512,
            out_block: 128,
            ..Sim::new(48000, 48000, -20.0)
        });
    }

    fn check_monitor(in_rate: u32, out_rate: u32, ppm: f64) {
        check_monitor_with(Sim::new(in_rate, out_rate, ppm));
    }

    fn check_monitor_with(sim: Sim) {
        let Sim {
            in_rate,
            out_rate,
            ppm,
            ..
        } = sim;
        let Run {
            left,
            resampler,
            fills,
            ratios,
        } = simulate_with(sim);
        let stats = resampler.stats();
        assert_eq!(stats.underruns, 0, "{stats:?}");
        assert_eq!(stats.overruns, 0, "{stats:?}");
        assert!(stats.primed);
        let target = stats.target;
        // One pull plus one input callback plus the margin, and no more.
        let pull = sim.out_block as f64 * in_rate as f64 / out_rate as f64;
        let floor = pull + sim.in_block as f64;
        assert!(
            target >= floor && target <= floor + 32.0 * in_rate as f64 / 48000.0 + 1e-9,
            "{target}"
        );
        // After the loop settles the ring stays near the target. Fills are
        // read after each pull, so they sit about one pull below it.
        let settled = &fills[fills.len() / 4..];
        let (lo, hi) = settled
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), &f| (lo.min(f), hi.max(f)));
        assert!(
            lo >= 16.0 && hi < target + 300.0,
            "fill {lo}..{hi} around {target}"
        );
        // On average the loop found the device ratio: nominal · (1 + ppm).
        let expected = in_rate as f64 * (1.0 + ppm * 1e-6) / out_rate as f64;
        let tail = &ratios[ratios.len() / 2..];
        let mean = tail.iter().sum::<f64>() / tail.len() as f64;
        assert!(
            (mean / expected - 1.0).abs() < 50e-6,
            "mean ratio {mean} vs {expected}"
        );
        let worst = tail
            .iter()
            .fold(0.0f64, |m, r| m.max((r / expected - 1.0).abs()));
        assert!(worst < 200e-6, "ratio wandered {worst}");
        // Pitch: 1 kHz on the input device clock, measured on the output.
        let tail = &left[left.len() - 30 * out_rate as usize..];
        let crossings: Vec<usize> = (1..tail.len())
            .filter(|&i| tail[i - 1] < 0.0 && tail[i] >= 0.0)
            .collect();
        let cycles = (crossings.len() - 1) as f64;
        let span = (crossings[crossings.len() - 1] - crossings[0]) as f64 / out_rate as f64;
        let freq = cycles / span;
        assert!((freq / 1000.0 - 1.0).abs() < 1e-3, "{freq} Hz");
        // And it is a clean sine, not just the right pitch.
        let peak = tail.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 0.01, "peak {peak}");
    }

    #[test]
    fn audio_input_monitor_44k1_to_48k_tracks_a_drifting_device() {
        check_monitor(44100, 48000, 100.0);
    }

    #[test]
    fn audio_input_monitor_48k_to_48k_tracks_a_drifting_device() {
        check_monitor(48000, 48000, 100.0);
    }

    #[test]
    fn audio_input_monitor_48k_to_48k_tracks_a_slow_device() {
        check_monitor(48000, 48000, -100.0);
    }

    #[test]
    fn audio_input_monitor_128_frame_callbacks_track_a_drifting_device() {
        for (in_rate, out_rate, ppm) in [(48000, 48000, 100.0), (48000, 48000, -100.0)] {
            check_monitor_with(Sim {
                in_block: 128,
                out_block: 128,
                ..Sim::new(in_rate, out_rate, ppm)
            });
        }
        check_monitor_with(Sim {
            in_block: 128,
            out_block: 128,
            ..Sim::new(44100, 48000, 80.0)
        });
        check_monitor_with(Sim {
            in_block: 128,
            out_block: 128,
            ..Sim::new(96000, 96000, 100.0)
        });
    }

    #[test]
    fn audio_input_monitor_unequal_callbacks_track_a_drifting_device() {
        for (in_block, out_block) in [(128, 512), (512, 128), (480, 256)] {
            check_monitor_with(Sim {
                in_block,
                out_block,
                ..Sim::new(48000, 48000, 100.0)
            });
        }
    }

    #[test]
    fn audio_input_monitor_late_callbacks_do_not_underrun() {
        // Every callback runs up to 1 ms late, independently on each side.
        for (in_block, out_block) in [(128, 128), (256, 256), (128, 256)] {
            check_monitor_with(Sim {
                in_block,
                out_block,
                jitter_s: 0.001,
                ..Sim::new(48000, 48000, 100.0)
            });
        }
    }

    #[test]
    fn audio_input_monitor_target_scales_with_the_rate() {
        for (rate, block, want) in [
            (48000u32, 128usize, 128.0 + 128.0 + 32.0),
            (96000, 128, 128.0 + 128.0 + 64.0),
            (44100, 128, 128.0 + 128.0 + 29.4),
            // Tiny callbacks meet the floor: 128 frames at 48 kHz.
            (48000, 32, 128.0),
            (96000, 32, 256.0),
        ] {
            let (mut processor, _rec, monitor, shared) = input_rings();
            processor.attach(rate, 2);
            shared.monitoring.store(true, Ordering::Release);
            let mut r = MonitorResampler::new(rate, monitor, shared.clone());
            processor.process_at(&vec![0.0f32; block * 2], 2, 0, 0);
            r.render_at(&mut vec![[0.0; 2]; block], 0);
            assert!(
                (r.target() - want).abs() < 1e-9,
                "{rate} {block}: {}",
                r.target()
            );
        }
    }

    #[test]
    fn audio_input_monitor_underrun_overrun_and_reset() {
        let (mut processor, _rec, monitor, shared) = input_rings();
        processor.attach(48000, 2);
        let mut r = MonitorResampler::new(48000, monitor, shared.clone());
        let mut out = vec![[1.0f32; 2]; 128];
        let buf = vec![0.25f32; 256 * 2];
        // Monitoring off: silence, nothing queued.
        processor.process(&buf, 2, 0);
        r.render(&mut out);
        assert!(out.iter().all(|f| *f == [0.0, 0.0]));
        shared.monitoring.store(true, Ordering::Release);
        processor.process(&buf, 2, 0);
        r.render(&mut out);
        assert!(!r.stats().primed, "below the 416-frame target");
        processor.process(&buf, 2, 0);
        r.render(&mut out);
        assert!(r.stats().primed);
        for _ in 0..8 {
            r.render(&mut out);
        }
        assert_eq!(r.stats().underruns, 1);
        assert!(out.iter().all(|f| *f == [0.0, 0.0]));
        // Flood: discarded back to the target.
        for _ in 0..12 {
            processor.process(&buf, 2, 0);
        }
        r.render(&mut out);
        assert_eq!(r.stats().overruns, 1);
        assert!(r.input.len() <= 416);
        // New stream: reset and re-prime.
        processor.attach(44100, 2);
        r.render(&mut out);
        assert!(!r.stats().primed);
        assert_eq!(r.input.len(), 0);
        assert!((r.stats().ratio - 44100.0 / 48000.0).abs() < 1e-12);
    }
}
