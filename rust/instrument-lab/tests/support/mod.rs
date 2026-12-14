//! Known-answer signal synthesis for the capture tests: plucked strings
//! (Karplus-Strong with an exactly tuned allpass), piano-like partial
//! stacks, a glottal-pulse voice through formants, a reverberant room's
//! impulse response with known per-band RT60, predelay and direct-to-reverb
//! ratio, hiss, hum, crackle, tape wow and flutter (a varying read speed),
//! tanh drive, a log-domain feed-forward compressor, and EQ. Everything is
//! seeded and deterministic.
#![allow(dead_code)]
use note_instrument_lab::capture::dsp::{Fft, Rng};
use note_instrument_lab::Audio;
use std::f64::consts::PI;
#[path = "../../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;

/// External-bank transport tests run on a deterministically generated fixture.
pub fn sampled_options() -> note_instrument_lab::Options {
    note_instrument_lab::Options {
        samples: piano_bank::directory(),
        ..Default::default()
    }
}

pub mod known;
pub mod measure;

pub fn samples(rate: f64, seconds: f64) -> usize {
    (rate * seconds).round() as usize
}

/// Mix `x` into `out` starting at `at` seconds, scaled by `gain`.
pub fn mix(out: &mut [f64], x: &[f64], rate: f64, at: f64, gain: f64) {
    let a = samples(rate, at);
    for (i, v) in x.iter().enumerate() {
        if a + i < out.len() {
            out[a + i] += gain * v;
        }
    }
}

pub fn audio(rate: f64, left: &[f64], right: &[f64]) -> Audio {
    Audio {
        rate: rate as u32,
        left: left.iter().map(|v| *v as f32).collect(),
        right: right.iter().map(|v| *v as f32).collect(),
    }
}
pub fn mono(rate: f64, x: &[f64]) -> Audio {
    audio(rate, x, x)
}

/// An independently synthesized stereo reference note for capture tests.
pub fn piano_take(key: u8, velocity: f64, seconds: f64) -> Audio {
    let rate = 48_000.0;
    let hz = 440.0 * 2.0_f64.powf((f64::from(key) - 69.0) / 12.0);
    let partials = (5.0 + 10.0 * velocity) as usize;
    let left = piano(rate, hz, seconds, 4.8, partials, 0.00004, None, u64::from(key));
    let mut note = mono(rate, &left);
    for (l, r) in note.left.iter_mut().zip(&mut note.right) {
        *l *= velocity as f32;
        *r *= (velocity * 0.9) as f32;
    }
    note
}

/// A first-order allpass coefficient whose phase delay at `w` (rad/sample)
/// is exactly `d` samples.
fn allpass_for(d: f64, w: f64) -> f64 {
    let delay = |a: f64| {
        // H = (a + z^-1) / (1 + a z^-1)
        let (c, s) = (w.cos(), w.sin());
        let num = (a + c, -s);
        let den = (1.0 + a * c, -a * s);
        let phase = num.1.atan2(num.0) - den.1.atan2(den.0);
        -phase / w
    };
    let (mut lo, mut hi) = (-0.999, 0.999);
    // Phase delay falls as a rises.
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if delay(mid) > d {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// A Karplus-Strong pluck at exactly `hz`: averaging loop filter with loss
/// `loss` per period, a tuning allpass, a seeded noise burst. With `damp`,
/// the loop's gain drops at that time (seconds) so the string dies in about
/// 80 ms (a muted string). Peak normalized to 1.
pub fn pluck(
    rate: f64,
    hz: f64,
    seconds: f64,
    loss: f64,
    damp: Option<f64>,
    seed: u64,
) -> Vec<f64> {
    // The string is simulated at 48 kHz and resampled, so it sounds the
    // same at every rate (a Karplus-Strong loop's brightness and
    // dispersion depend on the rate it runs at).
    if rate != 48000.0 {
        let x = pluck(48000.0, hz, seconds, loss, damp, seed);
        let mut y = note_instrument_lab::capture::dsp::resample(&x, 48000.0, rate);
        y.resize(samples(rate, seconds), 0.0);
        return y;
    }
    let p = rate / hz;
    let n = (p - 0.5 - 0.1).floor() as usize;
    let frac = p - 0.5 - n as f64;
    let a = allpass_for(frac, 2.0 * PI * hz / rate);
    let mut rng = Rng::new(seed);
    let mut line: Vec<f64> = (0..n).map(|_| rng.uniform() * 2.0 - 1.0).collect();
    // Soften the burst a little (a pick, not white noise).
    for i in 1..n {
        line[i] = 0.6 * line[i] + 0.4 * line[i - 1];
    }
    let mean = line.iter().sum::<f64>() / n as f64;
    for v in line.iter_mut() {
        *v -= mean;
    }
    let total = samples(rate, seconds);
    let damp_at = damp.map(|d| samples(rate, d));
    let damp_gain = 10f64.powf(-3.0 / (0.08 * hz));
    let mut out = Vec::with_capacity(total);
    let (mut idx, mut prev, mut ap_x, mut ap_y) = (0usize, 0.0, 0.0, 0.0);
    for i in 0..total {
        let x = line[idx];
        out.push(x);
        let g = if damp_at.is_some_and(|d| i >= d) {
            loss * damp_gain
        } else {
            loss
        };
        let avg = 0.5 * (x + prev) * g;
        prev = x;
        let y = a * avg + ap_x - a * ap_y;
        ap_x = avg;
        ap_y = y;
        line[idx] = y;
        idx = (idx + 1) % n;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    out.iter().map(|v| v / peak).collect()
}

/// A piano-like tone: `partials` stiff-string partials (f_k = k f0
/// sqrt(1 + B k^2)), amplitudes 1/k, each decaying with T60 `t60 / (1 +
/// 0.25 (k - 1))`, a 3 ms attack and, with `damp`, a 15 ms damper. Peak
/// about 1.
#[allow(clippy::too_many_arguments)]
pub fn piano(
    rate: f64,
    hz: f64,
    seconds: f64,
    t60: f64,
    partials: usize,
    b: f64,
    damp: Option<f64>,
    seed: u64,
) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    let n = samples(rate, seconds);
    let mut out = vec![0.0; n];
    for k in 1..=partials {
        let kf = k as f64;
        let f = kf * hz * (1.0 + b * kf * kf).sqrt();
        if f > 0.45 * rate {
            break;
        }
        let amp = 1.0 / kf;
        let tau = (t60 / (1.0 + 0.25 * (kf - 1.0))) / 6.907755;
        let phase = rng.uniform() * 2.0 * PI;
        let w = 2.0 * PI * f / rate;
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f64 / rate;
            *o += amp * (w * i as f64 + phase).sin() * (-t / tau).exp();
        }
    }
    let attack = samples(rate, 0.003);
    for (i, o) in out.iter_mut().enumerate() {
        if i < attack {
            *o *= i as f64 / attack as f64;
        }
        if let Some(d) = damp {
            let t = i as f64 / rate;
            if t > d {
                *o *= (-(t - d) / 0.015 * 6.907755 / 3.0).exp();
            }
        }
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    out.iter().map(|v| v / peak).collect()
}

/// A sung vowel: Rosenberg glottal pulses at `hz` with vibrato (`vib_hz`,
/// `vib_cents` peak), through formant resonators (an "ah": 700, 1220,
/// 2600 Hz), started and stopped by consonants ("ta ... t"): a 6 ms onset
/// and an 8 ms stop at `seconds`.
pub fn voice(rate: f64, hz: f64, seconds: f64, vib_hz: f64, vib_cents: f64, seed: u64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    let n = samples(rate, seconds + 0.05);
    let mut phase = rng.uniform();
    let vib_phase = rng.uniform() * 2.0 * PI;
    let mut src = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate;
        let f = hz * 2f64.powf(vib_cents * (2.0 * PI * vib_hz * t + vib_phase).sin() / 1200.0);
        phase += f / rate;
        phase -= phase.floor();
        // Rosenberg pulse: open 0-0.4 rising, 0.4-0.6 falling, closed after.
        let g = if phase < 0.4 {
            0.5 * (1.0 - (PI * phase / 0.4).cos())
        } else if phase < 0.6 {
            (0.5 * PI * (phase - 0.4) / 0.2).cos()
        } else {
            0.0
        };
        src.push(g + 0.01 * rng.gaussian());
    }
    // Differentiate (lip radiation) and filter through formants.
    let mut d: Vec<f64> = (0..n)
        .map(|i| if i == 0 { 0.0 } else { src[i] - src[i - 1] })
        .collect();
    let mut out = vec![0.0; n];
    for (f, bw, gain) in [
        (700.0, 110.0, 1.0),
        (1220.0, 120.0, 0.5),
        (2600.0, 160.0, 0.25),
    ] {
        // Two-pole resonator.
        let r = (-PI * bw / rate).exp();
        let c = 2.0 * r * (2.0 * PI * f / rate).cos();
        let (mut y1, mut y2) = (0.0, 0.0);
        for (i, x) in d.iter().enumerate() {
            let v = (1.0 - r) * x + c * y1 - r * r * y2;
            y2 = y1;
            y1 = v;
            out[i] += gain * v;
        }
    }
    d.clear();
    let (on, off) = (samples(rate, 0.006), samples(rate, 0.008));
    let stop = samples(rate, seconds);
    for (i, o) in out.iter_mut().enumerate() {
        let g = if i < on {
            0.5 - 0.5 * (PI * i as f64 / on as f64).cos()
        } else if i >= stop {
            let j = i - stop;
            if j < off {
                0.5 + 0.5 * (PI * j as f64 / off as f64).cos()
            } else {
                0.0
            }
        } else {
            1.0
        };
        *o *= g;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    out.iter().map(|v| v / peak).collect()
}

/// A sustained organ-like tone (four harmonics), constant level, 20 ms
/// attack and release.
pub fn organ(rate: f64, hz: f64, seconds: f64) -> Vec<f64> {
    let n = samples(rate, seconds);
    let edge = samples(rate, 0.02);
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let v: f64 = [(1.0, 1.0), (2.0, 0.5), (3.0, 0.3), (4.0, 0.2)]
                .iter()
                .map(|(k, a)| a * (2.0 * PI * k * hz * t).sin())
                .sum();
            let g = (i as f64 / edge as f64)
                .min(1.0)
                .min((n - i) as f64 / edge as f64);
            0.5 * v * g
        })
        .collect()
}

pub fn fft_convolve(x: &[f64], h: &[f64]) -> Vec<f64> {
    let len = x.len() + h.len() - 1;
    let size = len.next_power_of_two();
    let fft = Fft::new(size);
    let (mut ar, mut ai) = (vec![0.0; size], vec![0.0; size]);
    let (mut br, mut bi) = (vec![0.0; size], vec![0.0; size]);
    ar[..x.len()].copy_from_slice(x);
    br[..h.len()].copy_from_slice(h);
    fft.forward(&mut ar, &mut ai);
    fft.forward(&mut br, &mut bi);
    for k in 0..size {
        let (r, i) = (ar[k] * br[k] - ai[k] * bi[k], ar[k] * bi[k] + ai[k] * br[k]);
        ar[k] = r;
        ai[k] = i;
    }
    fft.inverse(&mut ar, &mut ai);
    ar.truncate(len);
    ar
}

/// The test's own octave split: raised-cosine crossovers in log frequency,
/// 1/6 octave each side of the geometric band edges, open ends.
fn band_gain(f: f64, b: usize) -> f64 {
    let centre = 125.0 * 2f64.powi(b as i32);
    let step = |edge: f64| {
        if f <= 0.0 {
            return 0.0;
        }
        let x = (f / edge).log2() * 6.0;
        if x <= -1.0 {
            0.0
        } else if x >= 1.0 {
            1.0
        } else {
            0.5 + 0.5 * (0.5 * PI * x).sin()
        }
    };
    let lo = if b == 0 {
        1.0
    } else {
        step(centre / 2f64.sqrt())
    };
    let hi = if b == 6 {
        1.0
    } else {
        1.0 - step(centre * 2f64.sqrt())
    };
    (lo * hi).sqrt()
}

pub struct RoomSpec {
    pub rt60: [f64; 7],
    pub predelay: f64,
    /// Direct energy over reverberant energy (whole IR), dB.
    pub drr_db: f64,
    pub seed: u64,
    /// Stereo tails with this correlation, or mono.
    pub correlation: Option<f64>,
}
pub const ROOM: [f64; 7] = [1.3, 1.15, 1.0, 0.9, 0.8, 0.65, 0.5];

/// An impulse response: unit direct sound, then from the predelay a
/// band-shaped noise tail, each octave decaying at its RT60 from the same
/// level. Returns (left, right).
pub fn room_ir(rate: f64, spec: &RoomSpec) -> (Vec<f64>, Vec<f64>) {
    let longest = spec.rt60.iter().copied().fold(0.0, f64::max);
    let len = samples(rate, spec.predelay + longest * 1.2);
    let size = len.next_power_of_two();
    let fft = Fft::new(size);
    let mut rng = Rng::new(spec.seed);
    let tail = |rng: &mut Rng| -> Vec<f64> {
        let mut out = vec![0.0; len];
        for b in 0..7 {
            let (mut re, mut im): (Vec<f64>, Vec<f64>) =
                ((0..size).map(|_| rng.gaussian()).collect(), vec![0.0; size]);
            fft.forward(&mut re, &mut im);
            for k in 0..size {
                let kk = if k <= size / 2 { k } else { size - k };
                let g = band_gain(kk as f64 * rate / size as f64, b);
                re[k] *= g;
                im[k] *= g;
            }
            fft.inverse(&mut re, &mut im);
            let decay = 6.907755 / spec.rt60[b];
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f64 / rate - spec.predelay;
                if t >= 0.0 {
                    *o += re[i] * (-decay * t).exp();
                }
            }
        }
        out
    };
    let l = tail(&mut rng);
    let r = match spec.correlation {
        Some(c) => {
            let o = tail(&mut rng);
            l.iter()
                .zip(&o)
                .map(|(a, b)| c * a + (1.0 - c * c).sqrt() * b)
                .collect()
        }
        None => l.clone(),
    };
    let energy =
        0.5 * (l.iter().map(|v| v * v).sum::<f64>() + r.iter().map(|v| v * v).sum::<f64>());
    let g = (10f64.powf(-spec.drr_db / 10.0) / energy).sqrt();
    let mut l: Vec<f64> = l.iter().map(|v| v * g).collect();
    let mut r: Vec<f64> = r.iter().map(|v| v * g).collect();
    l[0] += 1.0;
    r[0] += 1.0;
    (l, r)
}

/// Convolve a dry mono signal with a (left, right) IR.
pub fn in_room(dry: &[f64], ir: &(Vec<f64>, Vec<f64>)) -> (Vec<f64>, Vec<f64>) {
    let mut l = fft_convolve(dry, &ir.0);
    let mut r = fft_convolve(dry, &ir.1);
    l.truncate(dry.len());
    r.truncate(dry.len());
    (l, r)
}

pub fn hiss(n: usize, rms: f64, seed: u64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    (0..n).map(|_| rms * rng.gaussian()).collect()
}
/// Mains hum: harmonics k of `f` at amplitudes `levels[k-1]` (peak).
pub fn hum(rate: f64, n: usize, f: f64, levels: &[f64]) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            levels
                .iter()
                .enumerate()
                .map(|(k, a)| a * (2.0 * PI * (k + 1) as f64 * f * t + 0.3 * k as f64).sin())
                .sum()
        })
        .collect()
}
/// Crackle: `count` clicks (0.2 ms decaying 7 kHz rings, random sign) of peak
/// `amp` at seeded times avoiding `[0, start)`.
pub fn clicks(rate: f64, n: usize, count: usize, amp: f64, start: f64, seed: u64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    let mut out = vec![0.0; n];
    let a = samples(rate, start);
    let tau = 0.0002 * rate;
    for _ in 0..count {
        let at = a + (rng.uniform() * (n - a - 200) as f64) as usize;
        let sign = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
        // A 0.2 ms ring at 7 kHz, the same at any rate.
        for j in 0..(10.0 * tau) as usize {
            let t = j as f64 / rate;
            out[at + j] +=
                sign * amp * (-(j as f64) / tau).exp() * (2.0 * PI * 7000.0 * t + 0.5).cos();
        }
    }
    out
}

/// Tape speed variation: wow and flutter as sinusoidal pitch deviations
/// (peak cents), read with cubic interpolation.
pub fn tape(x: &[f64], rate: f64, wow: (f64, f64), flutter: (f64, f64)) -> Vec<f64> {
    let mut pos = 0.0;
    let mut out = Vec::with_capacity(x.len());
    let mut i = 0;
    while pos < (x.len() - 3) as f64 {
        let t = i as f64 / rate;
        let cents = wow.1 * (2.0 * PI * wow.0 * t).sin()
            + flutter.1 * (2.0 * PI * flutter.0 * t + 1.0).sin();
        let k = pos.floor() as usize;
        let f = pos - k as f64;
        let p0 = if k == 0 { x[0] } else { x[k - 1] };
        let (p1, p2, p3) = (x[k], x[k + 1], x[k + 2]);
        let v = p1
            + 0.5
                * f
                * (p2 - p0
                    + f * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + f * (3.0 * (p1 - p2) + p3 - p0)));
        out.push(v);
        pos += 2f64.powf(cents / 1200.0);
        i += 1;
    }
    out.resize(x.len(), 0.0);
    out
}

/// A log-domain feed-forward compressor (Giannoulis, Massberg and Reiss
/// 2012: hard knee, branching peak smoothing of the gain reduction), linked
/// stereo, no makeup.
pub fn compress(
    l: &[f64],
    r: &[f64],
    rate: f64,
    threshold: f64,
    ratio: f64,
    attack: f64,
    release: f64,
) -> (Vec<f64>, Vec<f64>) {
    let aa = (-1.0 / (attack * rate)).exp();
    let ar = (-1.0 / (release * rate)).exp();
    let mut gr = 0.0;
    let mut ol = Vec::with_capacity(l.len());
    let mut or = Vec::with_capacity(l.len());
    for (a, b) in l.iter().zip(r) {
        let level = 20.0 * a.abs().max(b.abs()).max(1e-12).log10();
        let target = ((level - threshold) * (1.0 - 1.0 / ratio)).max(0.0);
        gr = if target > gr {
            aa * gr + (1.0 - aa) * target
        } else {
            ar * gr + (1.0 - ar) * target
        };
        let g = 10f64.powf(-gr / 20.0);
        ol.push(a * g);
        or.push(b * g);
    }
    (ol, or)
}

/// Pink noise (power density falling 3 dB per octave) of RMS `rms`.
pub fn pink(n: usize, rms: f64, seed: u64) -> Vec<f64> {
    let size = n.next_power_of_two();
    let fft = Fft::new(size);
    let mut rng = Rng::new(seed);
    let (mut re, mut im): (Vec<f64>, Vec<f64>) =
        ((0..size).map(|_| rng.gaussian()).collect(), vec![0.0; size]);
    fft.forward(&mut re, &mut im);
    for k in 0..size {
        let kk = if k <= size / 2 { k } else { size - k };
        let g = if kk == 0 {
            0.0
        } else {
            1.0 / (kk as f64).sqrt()
        };
        re[k] *= g;
        im[k] *= g;
    }
    fft.inverse(&mut re, &mut im);
    re.truncate(n);
    let r = (re.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    re.iter().map(|v| v * rms / r).collect()
}

/// An exact tilt EQ in the frequency domain: `db_per_octave` about 1 kHz.
pub fn tilt(x: &[f64], rate: f64, db_per_octave: f64) -> Vec<f64> {
    let size = x.len().next_power_of_two();
    let fft = Fft::new(size);
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    re[..x.len()].copy_from_slice(x);
    fft.forward(&mut re, &mut im);
    for k in 0..size {
        let kk = if k <= size / 2 { k } else { size - k };
        let f = (kk as f64 * rate / size as f64).max(1.0);
        let g = 10f64.powf(db_per_octave * (f / 1000.0).log2() / 20.0);
        re[k] *= g;
        im[k] *= g;
    }
    fft.inverse(&mut re, &mut im);
    re.truncate(x.len());
    re
}

pub fn close(name: &str, value: f64, expected: f64, tolerance: f64) {
    println!("{name}: {value:.4} (expected {expected:.4} ± {tolerance})");
    assert!(
        (value - expected).abs() <= tolerance,
        "{name}: {value} is not within {tolerance} of {expected}"
    );
}
pub fn within(name: &str, value: f64, expected: f64, fraction: f64) {
    println!(
        "{name}: {value:.4} (expected {expected:.4} ± {:.0}%)",
        fraction * 100.0
    );
    assert!(
        (value - expected).abs() <= fraction * expected.abs(),
        "{name}: {value} is not within {:.0}% of {expected}",
        fraction * 100.0
    );
}
pub fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}
