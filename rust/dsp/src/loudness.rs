//! Loudness and true peak (ITU-R BS.1770-4): K-weighting, gated integrated
//! loudness, and the peak of the signal oversampled 4x. Both meters read a
//! recording a block at a time ([`Loudness`], [`TruePeak`]), so a long song
//! is never held whole; [`integrated_loudness`] and [`true_peak_db`] read a
//! slice through the same code. Offline measurement: not for the audio
//! callback (the loudness meter's block means grow with the recording).
use std::f64::consts::PI;

/// Power in dB, floored at -200 dB.
pub fn db_power(power: f64) -> f64 {
    if power > 1e-20 {
        10.0 * power.log10()
    } else {
        -200.0
    }
}
/// Amplitude in dB, floored at -200 dB.
pub fn db_amplitude(amplitude: f64) -> f64 {
    db_power(amplitude * amplitude)
}

/// One section of the K-weighting pair.
#[derive(Clone, Copy)]
pub struct Section {
    b: [f64; 3],
    a: [f64; 3],
    z: [f64; 2],
}
impl Section {
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[1] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[2] * y;
        y
    }
}
/// The BS.1770 K-weighting pair (shelving pre-filter, RLB highpass) at
/// `rate`, from the analog prototypes (as libebur128 derives them).
pub fn k_weighting(rate: f64) -> [Section; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Section {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let highpass = Section {
        b: [1.0, -2.0, 1.0],
        a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    [shelf, highpass]
}

/// Short-term loudness looks back this many 100 ms hops (3 s).
const SHORT_HOPS: usize = 30;

/// Gated integrated loudness, fed a frame at a time (400 ms blocks every
/// 100 ms, absolute gate -70 LUFS, relative gate -10 LU), stereo with unit
/// channel weights. Keeps the block's weighted powers in a ring; only one
/// mean per 100 ms lives for the whole recording. Block and hop are rounded
/// independently.
pub struct Loudness {
    filters: [[Section; 2]; 2],
    ring: Vec<f64>,
    step: usize,
    sum: f64,
    index: usize,
    powers: Vec<f64>,
    /// The mean power of each of the last 3 s of hops, and the running one.
    recent: [f64; SHORT_HOPS],
    hops: usize,
    hop: f64,
}
impl Loudness {
    pub fn new(rate: f64) -> Self {
        Self {
            filters: [k_weighting(rate), k_weighting(rate)],
            ring: vec![0.0; (0.4 * rate).round() as usize],
            step: (0.1 * rate).round() as usize,
            sum: 0.0,
            index: 0,
            powers: Vec::new(),
            recent: [0.0; SHORT_HOPS],
            hops: 0,
            hop: 0.0,
        }
    }
    pub fn push(&mut self, left: f32, right: f32) {
        let block = self.ring.len();
        let mut power = 0.0;
        for (sample, pair) in [left, right].into_iter().zip(&mut self.filters) {
            let shaped = pair[0].process(f64::from(sample));
            power += pair[1].process(shaped).powi(2);
        }
        let index = self.index;
        self.sum += power - std::mem::replace(&mut self.ring[index % block], power);
        if index + 1 >= block && (index + 1 - block) % self.step == 0 {
            // A block under the absolute gate never counts: not kept, so a
            // meter left running on silence does not grow.
            let mean = self.sum / block as f64;
            if mean > ABSOLUTE_GATE_POWER {
                self.powers.push(mean);
            }
        }
        self.hop += power;
        if (index + 1) % self.step == 0 {
            self.recent[self.hops % SHORT_HOPS] = self.hop / self.step as f64;
            self.hops += 1;
            self.hop = 0.0;
        }
        self.index += 1;
    }
    /// Short-term loudness, LUFS: the last 3 s, ungated; `None` before 3 s
    /// have been heard, or when they are under -70 LUFS.
    pub fn short_term(&self) -> Option<f64> {
        if self.hops < SHORT_HOPS {
            return None;
        }
        let mean = self.recent.iter().sum::<f64>() / SHORT_HOPS as f64;
        (mean > ABSOLUTE_GATE_POWER).then(|| -0.691 + 10.0 * mean.log10())
    }
    /// LUFS; `None` when no block passes the gates (silence, or shorter
    /// than one block).
    pub fn integrated(&self) -> Option<f64> {
        let loudness = |p: f64| -0.691 + 10.0 * p.log10();
        let absolute: Vec<f64> = self
            .powers
            .iter()
            .copied()
            .filter(|p| *p > 0.0 && loudness(*p) > -70.0)
            .collect();
        if absolute.is_empty() {
            return None;
        }
        let relative = loudness(absolute.iter().sum::<f64>() / absolute.len() as f64) - 10.0;
        let gated: Vec<f64> = absolute
            .into_iter()
            .filter(|p| loudness(*p) > relative)
            .collect();
        Some(loudness(gated.iter().sum::<f64>() / gated.len() as f64))
    }
}
/// Gated integrated loudness of a whole stereo slice, LUFS ([`Loudness`]).
pub fn integrated_loudness(left: &[f32], right: &[f32], rate: f64) -> Option<f64> {
    if left.len() < (0.4 * rate).round() as usize {
        return None;
    }
    let mut meter = Loudness::new(rate);
    for (&l, &r) in left.iter().zip(right) {
        meter.push(l, r);
    }
    meter.integrated()
}

/// The power at -70 LUFS.
const ABSOLUTE_GATE_POWER: f64 = 1.1724e-7;

const PHASES: usize = 4;
const TAPS: usize = 32;

/// The largest absolute value of the signal oversampled 4x (BS.1770-4 Annex
/// 2) by a 128-tap Hann-windowed sinc interpolator (32 taps per phase;
/// under 0.01 dB error up to 0.4·fs), or the sample peak if larger, fed a
/// frame at a time. Points within 16 samples of the recording's ends are not
/// interpolated: its edge is not part of the signal.
pub struct TruePeak {
    kernel: [[f64; TAPS]; PHASES],
    /// The last TAPS samples of each channel, written twice so a window is
    /// one contiguous slice, oldest first.
    history: [[f64; 2 * TAPS]; 2],
    at: usize,
    seen: usize,
    peak: f64,
}
impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}
impl TruePeak {
    pub fn new() -> Self {
        let half = TAPS as f64 / 2.0;
        let kernel = std::array::from_fn(|phase| {
            std::array::from_fn(|t| {
                // Distance from the interpolated point to input tap t.
                let x = t as f64 - (half - 1.0) - phase as f64 / PHASES as f64;
                let sinc = if x == 0.0 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                let window = 0.5 + 0.5 * (PI * x / (half + 1.0)).cos();
                sinc * window
            })
        });
        Self {
            kernel,
            history: [[0.0; 2 * TAPS]; 2],
            at: 0,
            seen: 0,
            peak: 0.0,
        }
    }
    pub fn push(&mut self, left: f32, right: f32) {
        for (history, sample) in self.history.iter_mut().zip([left, right]) {
            let v = f64::from(sample);
            history[self.at] = v;
            history[self.at + TAPS] = v;
            self.peak = self.peak.max(v.abs());
        }
        self.at = (self.at + 1) % TAPS;
        self.seen += 1;
        if self.seen < TAPS {
            return;
        }
        for history in &self.history {
            let window = &history[self.at..self.at + TAPS];
            for k in self.kernel.iter().skip(1) {
                let sum: f64 = window.iter().zip(k).map(|(s, c)| s * c).sum();
                self.peak = self.peak.max(sum.abs());
            }
        }
    }
    /// dBTP.
    pub fn db(&self) -> f64 {
        db_amplitude(self.peak)
    }
}
/// True peak of a whole stereo slice, dBTP ([`TruePeak`]).
pub fn true_peak_db(left: &[f32], right: &[f32]) -> f64 {
    let mut meter = TruePeak::new();
    for (&l, &r) in left.iter().zip(right) {
        meter.push(l, r);
    }
    meter.db()
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    const RATE: f64 = 48_000.0;
    fn sine(frequency: f64, db: f64, seconds: f64, phase: f64) -> Vec<f32> {
        let a = 10f64.powf(db / 20.0);
        (0..(seconds * RATE) as usize)
            .map(|n| (a * (2.0 * PI * frequency * n as f64 / RATE + phase).sin()) as f32)
            .collect()
    }
    /// EBU Tech 3341 case 1 and BS.1770's own reference: a stereo 1 kHz sine
    /// at -23 dBFS reads -23 LUFS, integrated and short-term; one channel of
    /// 997 Hz at 0 dBFS reads -3.01.
    #[test]
    fn reference_sines_read_their_loudness() {
        let tone = sine(1000.0, -23.0, 20.0, 0.0);
        let mut meter = Loudness::new(RATE);
        for (n, &x) in tone.iter().enumerate() {
            meter.push(x, x);
            if n == 2 * RATE as usize {
                assert_eq!(meter.short_term(), None, "not 3 s yet");
            }
        }
        let (i, s) = (meter.integrated().unwrap(), meter.short_term().unwrap());
        assert!((i + 23.0).abs() < 0.1, "{i}");
        assert!((s + 23.0).abs() < 0.1, "{s}");
        let full = sine(997.0, 0.0, 5.0, 0.0);
        let one = integrated_loudness(&full, &vec![0.0; full.len()], RATE).unwrap();
        assert!((one + 3.01).abs() < 0.1, "{one}");
    }
    #[test]
    fn silence_reads_nothing_and_keeps_nothing() {
        let tone = sine(1000.0, -23.0, 5.0, 0.0);
        let mut meter = Loudness::new(RATE);
        for &x in &tone {
            meter.push(x, x);
        }
        let heard = meter.integrated().unwrap();
        for _ in 0..(60.0 * RATE) as usize {
            meter.push(0.0, 0.0);
        }
        assert!(meter.powers.len() < 60, "{}", meter.powers.len());
        assert_eq!(meter.short_term(), None);
        // Only the three blocks straddling the end are added to it.
        assert!((meter.integrated().unwrap() - heard).abs() < 0.2);
    }
    /// A sine at a quarter of the rate, sampled 45 degrees off its crests:
    /// the samples peak 3 dB under the wave.
    #[test]
    fn true_peak_finds_what_lies_between_samples() {
        let tone = sine(12_000.0, 0.0, 0.5, PI / 4.0);
        let sample = tone.iter().fold(0f32, |p, x| p.max(x.abs()));
        assert!((db_amplitude(f64::from(sample)) + 3.01).abs() < 0.05);
        let peak = true_peak_db(&tone, &tone);
        assert!(peak.abs() < 0.2, "{peak}");
    }
}
