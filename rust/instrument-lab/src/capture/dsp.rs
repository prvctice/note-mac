//! Signal tools shared by the capture analysis: an FFT with precomputed
//! twiddles, windows, a windowed-sinc resampler, zero-phase FFT filtering
//! of long signals in chunks, octave-band weights, RBJ biquads, a seeded
//! random source and small statistics. Everything is deterministic.
use std::f64::consts::PI;

// ---------------------------------------------------------------- FFT

/// A radix-2 complex FFT of one size, with its twiddles and bit reversal.
pub struct Fft {
    n: usize,
    cos: Vec<f64>,
    sin: Vec<f64>,
    rev: Vec<u32>,
}
impl Fft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        let rev = (0..n as u32)
            .map(|i| i.reverse_bits() >> (32 - bits))
            .collect();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / n as f64;
                (a.cos(), a.sin())
            })
            .unzip();
        Self { n, cos, sin, rev }
    }
    pub fn len(&self) -> usize {
        self.n
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    fn run(&self, re: &mut [f64], im: &mut [f64], inverse: bool) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        for i in 0..n {
            let j = self.rev[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { -1.0 } else { 1.0 };
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let c = self.cos[k * step];
                    let s = sign * self.sin[k * step];
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
        if inverse {
            let scale = 1.0 / n as f64;
            for v in re.iter_mut().chain(im.iter_mut()) {
                *v *= scale;
            }
        }
    }
    pub fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        self.run(re, im, false);
    }
    /// The inverse transform, scaled by 1/n.
    pub fn inverse(&self, re: &mut [f64], im: &mut [f64]) {
        self.run(re, im, true);
    }
    /// The power spectrum (bins 0..=n/2) of `x` times `window`, zero padded.
    pub fn power(&self, x: &[f64], window: &[f64]) -> Vec<f64> {
        let mut re = vec![0.0; self.n];
        let mut im = vec![0.0; self.n];
        for (i, (v, w)) in x.iter().zip(window).enumerate().take(self.n) {
            re[i] = v * w;
        }
        self.forward(&mut re, &mut im);
        (0..=self.n / 2)
            .map(|k| re[k] * re[k] + im[k] * im[k])
            .collect()
    }
}

pub fn hann(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
        .collect()
}
/// The 4-term Blackman-Harris window (sidelobes below -92 dB).
pub fn blackman_harris(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let p = 2.0 * PI * i as f64 / n as f64;
            0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos()
        })
        .collect()
}
/// Quadratic interpolation of a peak at bin `k` of `db` (log magnitudes):
/// the fractional bin offset and the interpolated level.
pub fn parabolic(db: &[f64], k: usize) -> (f64, f64) {
    if k == 0 || k + 1 >= db.len() {
        return (0.0, db[k]);
    }
    let (a, b, c) = (db[k - 1], db[k], db[k + 1]);
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-12 {
        return (0.0, b);
    }
    let p = (0.5 * (a - c) / d).clamp(-0.5, 0.5);
    (p, b - 0.25 * (a - c) * p)
}

// ---------------------------------------------------------- resampling

/// Windowed-sinc (Kaiser, beta 9) resampling of `x` from `from` to `to` Hz,
/// cut at 0.97 of the lower Nyquist, 32 zero crossings each side. The
/// identity when the rates are equal.
pub fn resample(x: &[f64], from: f64, to: f64) -> Vec<f64> {
    if (from - to).abs() < 1e-9 {
        return x.to_vec();
    }
    let ratio = from / to; // input samples per output sample
    let cutoff = (to / from).min(1.0) * 0.97; // in cycles per input sample * 2
    let zeros = 32.0;
    let half = zeros / cutoff; // half width in input samples
    const PHASES: usize = 512;
    let table_len = (half * PHASES as f64).ceil() as usize + 2;
    let i0 = |v: f64| {
        // Modified Bessel function of the first kind, order zero.
        let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
        while term > 1e-12 * sum {
            term *= (v / (2.0 * k)) * (v / (2.0 * k));
            sum += term;
            k += 1.0;
        }
        sum
    };
    let beta = 9.0;
    let norm = i0(beta);
    let table: Vec<f64> = (0..table_len)
        .map(|i| {
            let t = i as f64 / PHASES as f64; // input samples from centre
            if t >= half {
                return 0.0;
            }
            let arg = PI * t * cutoff;
            let sinc = if t == 0.0 { 1.0 } else { arg.sin() / arg };
            let w = i0(beta * (1.0 - (t / half) * (t / half)).max(0.0).sqrt()) / norm;
            cutoff * sinc * w
        })
        .collect();
    let kernel = |t: f64| {
        let p = t.abs() * PHASES as f64;
        let i = p as usize;
        if i + 1 >= table.len() {
            return 0.0;
        }
        let f = p - i as f64;
        table[i] * (1.0 - f) + table[i + 1] * f
    };
    let out_len = ((x.len() as f64) / ratio).floor() as usize;
    let reach = half.ceil() as isize;
    (0..out_len)
        .map(|n| {
            let t = n as f64 * ratio;
            let c = t.floor() as isize;
            let mut acc = 0.0;
            for k in (c - reach)..=(c + reach + 1) {
                if k < 0 || k as usize >= x.len() {
                    continue;
                }
                acc += x[k as usize] * kernel(t - k as f64);
            }
            acc
        })
        .collect()
}

// ------------------------------------------------------ band filtering

/// The analysis octave bands' centres (Hz).
pub const OCTAVES: [f64; 7] = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
/// Half the width (octaves) of the raised-cosine crossover between bands.
pub const CROSSOVER_OCTAVES: f64 = 1.0 / 6.0;

/// A smooth step in log frequency: 0 well below `edge`, 1 well above, the
/// two halves of a raised cosine over `edge * 2^(+-half)`.
pub fn log_step(f: f64, edge: f64, half: f64) -> f64 {
    if f <= 0.0 {
        return 0.0;
    }
    let x = (f / edge).log2() / half; // -1..1 across the crossover
    if x <= -1.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        0.5 + 0.5 * (0.5 * PI * x).sin()
    }
}
/// The power weight of octave band `b` at `f`: the bands' weights sum to
/// one across the covered range (88 Hz - 11.3 kHz). With `open_ends`, the
/// first band extends to DC and the last to Nyquist (for IR synthesis).
pub fn octave_weight(f: f64, b: usize, open_ends: bool) -> f64 {
    let lo = OCTAVES[b] / 2f64.sqrt();
    let hi = OCTAVES[b] * 2f64.sqrt();
    let above_lo = if open_ends && b == 0 {
        1.0
    } else {
        log_step(f, lo, CROSSOVER_OCTAVES)
    };
    let below_hi = if open_ends && b == OCTAVES.len() - 1 {
        1.0
    } else {
        1.0 - log_step(f, hi, CROSSOVER_OCTAVES)
    };
    above_lo * below_hi
}

/// Zero-phase filtering of a stereo pair through several real gain curves
/// at once (the pair travels as one complex signal), in chunks with long
/// margins so any length fits in bounded memory. `visit(band, left, right)`
/// receives each band's whole filtered signal.
pub fn filter_bands(
    left: &[f64],
    right: &[f64],
    rate: f64,
    gains: &[&dyn Fn(f64) -> f64],
    mut visit: impl FnMut(usize, &[f64], &[f64]),
) {
    let len = left.len();
    let margin = (0.5 * rate) as usize;
    let size = (len + 2 * margin)
        .next_power_of_two()
        .clamp(1 << 12, 1 << 19);
    let body = size.saturating_sub(2 * margin).max(1);
    let fft = Fft::new(size);
    let curves: Vec<Vec<f64>> = gains
        .iter()
        .map(|g| {
            (0..=size / 2)
                .map(|k| g(k as f64 * rate / size as f64))
                .collect()
        })
        .collect();
    let mut outs: Vec<(Vec<f64>, Vec<f64>)> = gains
        .iter()
        .map(|_| (vec![0.0; len], vec![0.0; len]))
        .collect();
    let mut at = 0;
    while at < len {
        let start = at as isize - margin as isize;
        let mut re = vec![0.0; size];
        let mut im = vec![0.0; size];
        for i in 0..size {
            let j = start + i as isize;
            if j >= 0 && (j as usize) < len {
                re[i] = left[j as usize];
                im[i] = right[j as usize];
            }
        }
        fft.forward(&mut re, &mut im);
        for (curve, out) in curves.iter().zip(outs.iter_mut()) {
            let mut r2 = re.clone();
            let mut i2 = im.clone();
            for k in 0..size {
                let g = curve[if k <= size / 2 { k } else { size - k }];
                r2[k] *= g;
                i2[k] *= g;
            }
            fft.inverse(&mut r2, &mut i2);
            let n = body.min(len - at);
            out.0[at..at + n].copy_from_slice(&r2[margin..margin + n]);
            out.1[at..at + n].copy_from_slice(&i2[margin..margin + n]);
        }
        at += body;
    }
    for (b, (l, r)) in outs.iter().enumerate() {
        visit(b, l, r);
    }
}

// --------------------------------------------------------------- biquad

/// An RBJ cookbook biquad (transposed direct form II).
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Biquad {
    fn from(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: [b[0] / a[0], b[1] / a[0], b[2] / a[0]],
            a: [a[1] / a[0], a[2] / a[0]],
            z: [0.0; 2],
        }
    }
    pub fn lowpass(rate: f64, f: f64, q: f64) -> Self {
        let w = 2.0 * PI * f / rate;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        Self::from(
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            [1.0 + al, -2.0 * c, 1.0 - al],
        )
    }
    pub fn highpass(rate: f64, f: f64, q: f64) -> Self {
        let w = 2.0 * PI * f / rate;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        Self::from(
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
            [1.0 + al, -2.0 * c, 1.0 - al],
        )
    }
    pub fn peaking(rate: f64, f: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f / rate;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        Self::from(
            [1.0 + al * a, -2.0 * c, 1.0 - al * a],
            [1.0 + al / a, -2.0 * c, 1.0 - al / a],
        )
    }
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
    pub fn run(mut self, x: &[f64]) -> Vec<f64> {
        x.iter().map(|v| self.process(*v)).collect()
    }
}

// ---------------------------------------------------------------- random

/// A seeded xorshift64* source with Gaussian draws (Box-Muller).
#[derive(Clone, Debug)]
pub struct Rng(u64, Option<f64>);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, None)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn gaussian(&mut self) -> f64 {
        if let Some(v) = self.1.take() {
            return v;
        }
        let u1 = self.uniform().max(1e-300);
        let u2 = self.uniform();
        let r = (-2.0 * u1.ln()).sqrt();
        let (s, c) = (2.0 * PI * u2).sin_cos();
        self.1 = Some(r * s);
        r * c
    }
}

// ------------------------------------------------------------ statistics

pub fn db(power: f64) -> f64 {
    10.0 * power.max(1e-30).log10()
}
pub fn undb(db: f64) -> f64 {
    10f64.powf(db / 10.0)
}
pub fn mean(x: &[f64]) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    x.iter().sum::<f64>() / x.len() as f64
}
/// The `p`-quantile (0..1, linear interpolation) of `x`.
pub fn quantile(x: &[f64], p: f64) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    let mut v: Vec<f64> = x.iter().copied().filter(|v| !v.is_nan()).collect();
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let at = p.clamp(0.0, 1.0) * (v.len() - 1) as f64;
    let i = at.floor() as usize;
    let f = at - i as f64;
    if i + 1 < v.len() {
        v[i] * (1.0 - f) + v[i + 1] * f
    } else {
        v[i]
    }
}
pub fn median(x: &[f64]) -> f64 {
    quantile(x, 0.5)
}
/// A least-squares line through (x, y): (slope, intercept, correlation r).
pub fn line_fit(x: &[f64], y: &[f64]) -> (f64, f64, f64) {
    let n = x.len().min(y.len()) as f64;
    if n < 2.0 {
        return (f64::NAN, f64::NAN, 0.0);
    }
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxx += (a - mx) * (a - mx);
        sxy += (a - mx) * (b - my);
        syy += (b - my) * (b - my);
    }
    if sxx <= 0.0 {
        return (f64::NAN, my, 0.0);
    }
    let slope = sxy / sxx;
    let r = if syy > 0.0 {
        sxy / (sxx * syy).sqrt()
    } else {
        1.0
    };
    (slope, my - slope * mx, r)
}
/// Solve the small dense system `a x = b` (Gaussian elimination with
/// partial pivoting); `None` when singular.
pub fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-300 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        let (top, rest) = a.split_at_mut(c + 1);
        let pivot = &top[c];
        for (r, row) in rest.iter_mut().enumerate() {
            let f = row[c] / pivot[c];
            for (x, p) in row[c..n].iter_mut().zip(&pivot[c..n]) {
                *x -= f * p;
            }
            b[c + 1 + r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}
/// Least squares for columns `basis` (each a sample series) against `y`.
pub fn least_squares(basis: &[Vec<f64>], y: &[f64]) -> Option<Vec<f64>> {
    let m = basis.len();
    let mut a = vec![vec![0.0; m]; m];
    let mut b = vec![0.0; m];
    for i in 0..m {
        for j in i..m {
            let s: f64 = basis[i].iter().zip(&basis[j]).map(|(p, q)| p * q).sum();
            a[i][j] = s;
            a[j][i] = s;
        }
        b[i] = basis[i].iter().zip(y).map(|(p, q)| p * q).sum();
    }
    solve(a, b)
}
/// A moving average of `x` over `w` samples, centred.
pub fn smooth(x: &[f64], w: usize) -> Vec<f64> {
    let w = w.max(1);
    let mut prefix = Vec::with_capacity(x.len() + 1);
    prefix.push(0.0);
    for v in x {
        prefix.push(prefix.last().unwrap() + v);
    }
    let h = w / 2;
    (0..x.len())
        .map(|i| {
            let a = i.saturating_sub(h);
            let b = (i + w - h).min(x.len());
            (prefix[b] - prefix[a]) / (b - a) as f64
        })
        .collect()
}
pub fn hz_to_key(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / 440.0).log2()
}
pub fn key_to_hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}
pub fn note_name(key: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[key.rem_euclid(12) as usize],
        key.div_euclid(12) - 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fft_matches_a_direct_dft() {
        let n = 64;
        let x: Vec<f64> = (0..n).map(|i| ((i * 7 % 13) as f64 - 6.0) / 7.0).collect();
        let mut re = x.clone();
        let mut im = vec![0.0; n];
        Fft::new(n).forward(&mut re, &mut im);
        for k in 0..n {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let p = -2.0 * PI * (k * i) as f64 / n as f64;
                a += v * p.cos();
                b += v * p.sin();
            }
            assert!((re[k] - a).abs() < 1e-9 && (im[k] - b).abs() < 1e-9);
        }
        Fft::new(n).inverse(&mut re, &mut im);
        for (a, b) in re.iter().zip(&x) {
            assert!((a - b).abs() < 1e-12);
        }
    }
    #[test]
    fn resampling_keeps_a_sine_and_its_level() {
        for (from, to) in [(44100.0, 48000.0), (96000.0, 48000.0), (48000.0, 44100.0)] {
            let f = 1234.5;
            let x: Vec<f64> = (0..(from * 0.5) as usize)
                .map(|i| (2.0 * PI * f * i as f64 / from).sin())
                .collect();
            let y = resample(&x, from, to);
            let mut worst: f64 = 0.0;
            for (n, v) in y.iter().enumerate().skip(2000).take(y.len() - 4000) {
                let e = (2.0 * PI * f * n as f64 / to).sin();
                worst = worst.max((v - e).abs());
            }
            assert!(worst < 1e-3, "{from}->{to}: {worst}");
        }
    }
    #[test]
    fn octave_weights_sum_to_one() {
        for f in [100.0, 177.0, 300.0, 1414.0, 5000.0, 9500.0] {
            let s: f64 = (0..7).map(|b| octave_weight(f, b, false)).sum();
            assert!((s - 1.0).abs() < 1e-9, "{f}: {s}");
        }
        let s: f64 = (0..7).map(|b| octave_weight(30.0, b, true)).sum();
        assert!((s - 1.0).abs() < 1e-12);
    }
}
