//! Coupled string modes, fitted straight from the recordings (M2).
//!
//! A partial of a struck unison is not one decaying sinusoid: the two or
//! three strings, coupled through the bridge, ring as two or three normal
//! modes a fraction of a hertz apart with different decays (Weinreich).
//! Their sum is what the analysis reads as beating and as a two-stage
//! decay; both come from the same mode pair. So instead of measuring the
//! envelope's shape and building modes that read the same, each partial's
//! modes are fitted directly:
//!
//! 1. **Subband.** Both channels are mixed down by the partial's measured
//!    frequency and low-passed by three cascaded boxcars two partial
//!    periods long (each a sinc, so the neighbouring partials fall in its
//!    nulls), and sampled every few milliseconds from just after the
//!    attack to where the partial meets the noise. A damped mode `c e^(st)`
//!    stays `c R(s) e^(st)`, with `R` the filter's known response, so the
//!    poles are untouched and the amplitudes are corrected exactly.
//! 2. **ESPRIT.** The rotational invariance of the subband's signal
//!    subspace (both channels' Hankel snapshots, a complex Hermitian
//!    eigendecomposition by Jacobi rotations) gives one to three poles, over
//!    the whole span and over its early and late parts (the slow
//!    aftersound is 30-40 dB down by the time it rules, so the whole span
//!    alone would miss it).
//! 3. **Refine.** Variable projection: the poles are adjusted by
//!    Levenberg-Marquardt, the amplitudes (per channel) solved by weighted
//!    least squares, every sample weighted by the inverse of the
//!    envelope so a decibel counts the same at the onset and in the tail.
//!    The order (one, two or three modes) is chosen by the Bayesian
//!    information criterion, and an order whose modes cancel each other
//!    (amplitudes far over the envelope they sum to) is refused.
//!
//! The mono voice plays one amplitude per mode: its power is the mean of
//! the channels', and its phase against the partial's strongest mode is
//! the phase of the channels' summed cross product, so the beat pattern
//! the two channels share survives.
use super::law::levenberg;
use crate::piano_study::Signal;
use rustfft::num_complex::Complex;

pub type C = Complex<f64>;

/// Most modes per partial.
pub const MAX_ORDER: usize = 3;

/// One partial's subband: complex samples per channel at `t` seconds after
/// the onset, plus the filter it went through.
#[derive(Clone, Debug)]
pub struct Subband {
    pub hz: f64,
    pub t: Vec<f64>,
    pub y: [Vec<C>; 2],
    /// Boxcar length (samples) and the sample rate.
    pub boxcar: usize,
    pub rate: f64,
}

impl Subband {
    /// The cascade's response to `e^(s t)` (s per second), centred.
    pub fn response(&self, s: C) -> C {
        let m = self.boxcar;
        let half = (m as f64 - 1.0) / 2.0;
        let mut acc = C::new(0.0, 0.0);
        for k in 0..m {
            acc += (-s * ((k as f64 - half) / self.rate)).exp();
        }
        let b = acc / m as f64;
        b * b * b
    }
}

/// Each boxcar is a whole number of partial periods (so the neighbours sit
/// in its nulls), at least two and at least 40 ms (a narrow band keeps the
/// noise out), at most 80 ms.
pub fn boxcar_seconds(f0: f64) -> f64 {
    let periods = (0.04 * f0).ceil().max(2.0);
    (periods / f0).min(0.08)
}

/// Mix `sig` down by `hz` (phase zero at `onset`), low-pass, and sample at
/// `hop` seconds from `from` to `to` seconds after the onset.
pub fn subband(
    sig: &Signal,
    onset: usize,
    hz: f64,
    f0: f64,
    from: f64,
    to: f64,
    hop: f64,
) -> Subband {
    let rate = sig.rate;
    let boxcar = (boxcar_seconds(f0) * rate).round().max(3.0) as usize | 1;
    let delay = 3 * (boxcar - 1) / 2;
    let n = (((to - from) / hop).floor() as usize).max(1);
    let centre = |j: usize| onset as f64 + (from + j as f64 * hop) * rate;
    let first = centre(0).round() as isize - delay as isize - 2;
    let last = centre(n - 1).round() as isize + delay as isize + 2;
    let lo = first.max(0) as usize;
    let hi = (last.max(0) as usize).min(sig.len());
    let step = hz / rate;
    let mut t = Vec::with_capacity(n);
    let mut y = [Vec::with_capacity(n), Vec::with_capacity(n)];
    if hi <= lo + 3 * boxcar {
        return Subband {
            hz,
            t,
            y,
            boxcar,
            rate,
        };
    }
    for (c, ch) in [&sig.left, &sig.right].into_iter().enumerate() {
        // Mix, then three running means.
        let mut z: Vec<C> = (lo..hi)
            .map(|i| {
                let ph = (step * (i as f64 - onset as f64)).fract() * std::f64::consts::TAU;
                C::new(ph.cos(), -ph.sin()) * ch[i]
            })
            .collect();
        for _ in 0..3 {
            let mut acc = C::new(0.0, 0.0);
            let mut out = vec![C::new(0.0, 0.0); z.len()];
            for i in 0..z.len() {
                acc += z[i];
                if i >= boxcar {
                    acc -= z[i - boxcar];
                }
                out[i] = acc / boxcar as f64;
            }
            z = out;
        }
        for j in 0..n {
            let at = centre(j).round() as usize + delay;
            if at < lo + 3 * boxcar || at >= hi {
                continue;
            }
            if c == 0 {
                t.push((at - delay) as f64 / rate - onset as f64 / rate);
            }
            y[c].push(z[at - lo]);
        }
    }
    let len = y[0].len().min(y[1].len()).min(t.len());
    t.truncate(len);
    y[0].truncate(len);
    y[1].truncate(len);
    Subband {
        hz,
        t,
        y,
        boxcar,
        rate,
    }
}

/// Eigen-decomposition of a complex Hermitian matrix (row-major `n x n`)
/// by Jacobi rotations: eigenvalues and eigenvectors (columns of `v`).
pub fn hermitian_eigen(a: &[C], n: usize) -> (Vec<f64>, Vec<C>) {
    let mut a = a.to_vec();
    let mut v = vec![C::new(0.0, 0.0); n * n];
    for i in 0..n {
        v[i * n + i] = C::new(1.0, 0.0);
    }
    for _ in 0..60 {
        let mut off = 0.0;
        let mut diag = 0.0;
        for i in 0..n {
            diag += a[i * n + i].norm_sqr();
            for j in i + 1..n {
                off += a[i * n + j].norm_sqr();
            }
        }
        if off <= 1e-26 * diag.max(1e-300) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                let b = apq.norm();
                if b <= 1e-300 {
                    continue;
                }
                let e = apq / b; // e^(i phi)
                let app = a[p * n + p].re;
                let aqq = a[q * n + q].re;
                let tau = (aqq - app) / (2.0 * b);
                let t = tau.signum() / (tau.abs() + (1.0 + tau * tau).sqrt());
                let t = if tau == 0.0 { 1.0 } else { t };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                // G on (p, q): [[c, s], [-s e*, c e*]] (e* = conj(e)).
                let g = [C::new(c, 0.0), C::new(s, 0.0), -e.conj() * s, e.conj() * c];
                for k in 0..n {
                    let (x, y) = (a[k * n + p], a[k * n + q]);
                    a[k * n + p] = x * g[0] + y * g[2];
                    a[k * n + q] = x * g[1] + y * g[3];
                }
                for k in 0..n {
                    let (x, y) = (a[p * n + k], a[q * n + k]);
                    a[p * n + k] = g[0].conj() * x + g[2].conj() * y;
                    a[q * n + k] = g[1].conj() * x + g[3].conj() * y;
                }
                for k in 0..n {
                    let (x, y) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = x * g[0] + y * g[2];
                    v[k * n + q] = x * g[1] + y * g[3];
                }
            }
        }
    }
    ((0..n).map(|i| a[i * n + i].re).collect(), v)
}

/// Solve the complex system `a x = b` (row-major `n x n`), partial pivoting.
pub fn complex_solve(a: &[C], b: &[C], n: usize) -> Option<Vec<C>> {
    let mut m = a.to_vec();
    let mut x = b.to_vec();
    for col in 0..n {
        let p =
            (col..n).max_by(|&i, &j| m[i * n + col].norm().total_cmp(&m[j * n + col].norm()))?;
        if m[p * n + col].norm() < 1e-300 {
            return None;
        }
        if p != col {
            for k in 0..n {
                m.swap(p * n + k, col * n + k);
            }
            x.swap(p, col);
        }
        for r in 0..n {
            if r != col {
                let f = m[r * n + col] / m[col * n + col];
                if f.norm() == 0.0 {
                    continue;
                }
                for k in col..n {
                    let v = m[col * n + k];
                    m[r * n + k] -= f * v;
                }
                let v = x[col];
                x[r] -= f * v;
            }
        }
    }
    Some((0..n).map(|i| x[i] / m[i * n + i]).collect())
}

/// Eigenvalues of a complex `k x k` matrix, k <= 3 (Durand-Kerner on the
/// characteristic polynomial).
fn small_eigenvalues(m: &[C], k: usize) -> Vec<C> {
    match k {
        1 => vec![m[0]],
        2 => {
            let tr = m[0] + m[3];
            let det = m[0] * m[3] - m[1] * m[2];
            let d = (tr * tr - det * 4.0).sqrt();
            vec![(tr + d) / 2.0, (tr - d) / 2.0]
        }
        _ => {
            let tr = m[0] + m[4] + m[8];
            let minors =
                m[0] * m[4] - m[1] * m[3] + m[0] * m[8] - m[2] * m[6] + m[4] * m[8] - m[5] * m[7];
            let det = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
                + m[2] * (m[3] * m[7] - m[4] * m[6]);
            // lambda^3 - tr lambda^2 + minors lambda - det
            let p = |l: C| ((l - tr) * l + minors) * l - det;
            let mut r = [
                C::new(0.4, 0.9),
                C::new(0.4, 0.9).powu(2),
                C::new(0.4, 0.9).powu(3),
            ];
            let scale = tr.norm().max(1e-3);
            for x in r.iter_mut() {
                *x *= scale;
            }
            for _ in 0..200 {
                let mut moved = 0.0f64;
                for i in 0..3 {
                    let mut den = C::new(1.0, 0.0);
                    for j in 0..3 {
                        if j != i {
                            den *= r[i] - r[j];
                        }
                    }
                    if den.norm() < 1e-300 {
                        r[i] += C::new(1e-6, 1e-6);
                        continue;
                    }
                    let d = p(r[i]) / den;
                    r[i] -= d;
                    moved = moved.max(d.norm());
                }
                if moved < 1e-14 * scale {
                    break;
                }
            }
            r.to_vec()
        }
    }
}

/// ESPRIT on samples `a..b` of the channels: `order` poles, as `s` per
/// second (`ln z / hop`).
pub fn esprit(
    sb: &Subband,
    a: usize,
    b: usize,
    order: usize,
    hop: f64,
    step: usize,
) -> Option<Vec<C>> {
    let step = step.max(1);
    let len = b.saturating_sub(a);
    if len < step * 3 * (order + 2) {
        return None;
    }
    let l = (len / step / 3).clamp(order + 1, 40);
    let w = l + 1;
    let mut r = vec![C::new(0.0, 0.0); w * w];
    let mut h = vec![C::new(0.0, 0.0); w];
    for ch in &sb.y {
        for i in a..b - l * step {
            for (p, v) in h.iter_mut().enumerate() {
                *v = ch[i + p * step];
            }
            for p in 0..w {
                let hp = h[p];
                for q in p..w {
                    r[p * w + q] += hp * h[q].conj();
                }
            }
        }
    }
    let hop = hop * step as f64;
    for p in 0..w {
        for q in 0..p {
            r[p * w + q] = r[q * w + p].conj();
        }
    }
    let (vals, vecs) = hermitian_eigen(&r, w);
    let mut idx: Vec<usize> = (0..w).collect();
    idx.sort_by(|&i, &j| vals[j].total_cmp(&vals[i]));
    let us: Vec<usize> = idx[..order].to_vec();
    // U1 = rows 0..l, U2 = rows 1..=l of the signal subspace.
    let k = order;
    let mut g = vec![C::new(0.0, 0.0); k * k];
    let mut h = vec![C::new(0.0, 0.0); k * k];
    for i in 0..k {
        for j in 0..k {
            for row in 0..l {
                let u1i = vecs[row * w + us[i]];
                g[i * k + j] += u1i.conj() * vecs[row * w + us[j]];
                h[i * k + j] += u1i.conj() * vecs[(row + 1) * w + us[j]];
            }
        }
    }
    // Phi = G^-1 H, column by column.
    let mut phi = vec![C::new(0.0, 0.0); k * k];
    for j in 0..k {
        let col: Vec<C> = (0..k).map(|i| h[i * k + j]).collect();
        let x = complex_solve(&g, &col, k)?;
        for i in 0..k {
            phi[i * k + j] = x[i];
        }
    }
    let z = small_eigenvalues(&phi, k);
    Some(
        z.iter()
            .map(|z| {
                let z = if z.norm() < 1e-12 {
                    C::new(1e-12, 0.0)
                } else {
                    *z
                };
                z.ln() / hop
            })
            .collect(),
    )
}

/// A fitted mode: its pole (per second; `-re` is the decay rate, `im / 2 pi`
/// the offset from the subband's frequency in Hz) and its amplitude in
/// each channel at the onset, as the signal's own phasor (`x = Im(a e^(st)
/// e^(i 2 pi hz t))`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitMode {
    pub s: C,
    pub amp: [C; 2],
}
impl FitMode {
    /// A floor mode: one that falls slower than 60 dB in 300 s (the band's
    /// steady floor, hum or a sympathetic string, fitted so it does not
    /// bend the real modes, and left out of the tables).
    pub fn is_floor(&self) -> bool {
        self.s.re > -3.0 * std::f64::consts::LN_10 / 300.0
    }
    pub fn t60(&self) -> f64 {
        3.0 * std::f64::consts::LN_10 / (-self.s.re).max(1e-6)
    }
    pub fn hz(&self) -> f64 {
        self.s.im / std::f64::consts::TAU
    }
}

/// One partial's fit.
#[derive(Clone, Debug)]
pub struct PartialFit {
    pub hz: f64,
    pub modes: Vec<FitMode>,
    /// Weighted RMS of the fit (about the error in nepers).
    pub error: f64,
    /// Span fitted, seconds after the onset.
    pub span: (f64, f64),
}

fn weights(sb: &Subband, floor: f64) -> Vec<f64> {
    let env: Vec<f64> = (0..sb.t.len())
        .map(|j| ((sb.y[0][j].norm_sqr() + sb.y[1][j].norm_sqr()) / 2.0).sqrt())
        .collect();
    (0..env.len())
        .map(|j| {
            let lo = j.saturating_sub(2);
            let hi = (j + 3).min(env.len());
            let m = env[lo..hi].iter().sum::<f64>() / (hi - lo) as f64;
            // The first 1.5 s (what is heard as the attack's decay, and
            // where the analyser reads the early decay and the knee)
            // counts twice.
            let early = if sb.t[j] < 1.5 { 2.0 } else { 1.0 };
            early / (m + floor).max(1e-12)
        })
        .collect()
}

/// For poles `s`, the weighted least-squares amplitudes per channel (as
/// mixed-signal amplitudes at t = 0, before the filter's response) and the
/// weighted residuals.
#[allow(clippy::needless_range_loop)] // the two channels side by side
fn project(sb: &Subband, w: &[f64], s: &[C]) -> Option<([Vec<C>; 2], Vec<f64>)> {
    let k = s.len();
    let resp: Vec<C> = s.iter().map(|&s| sb.response(s)).collect();
    let n = sb.t.len();
    let basis: Vec<Vec<C>> = (0..k)
        .map(|m| sb.t.iter().map(|&t| (s[m] * t).exp() * resp[m]).collect())
        .collect();
    let mut g = vec![C::new(0.0, 0.0); k * k];
    for a in 0..k {
        for b in 0..k {
            let mut acc = C::new(0.0, 0.0);
            for j in 0..n {
                acc += basis[a][j].conj() * basis[b][j] * (w[j] * w[j]);
            }
            g[a * k + b] = acc;
        }
    }
    for a in 0..k {
        let d = g[a * k + a].re.abs().max(1e-300);
        g[a * k + a] += C::new(1e-12 * d, 0.0);
    }
    let mut amps: [Vec<C>; 2] = [Vec::new(), Vec::new()];
    let mut res = Vec::with_capacity(4 * n);
    for c in 0..2 {
        let rhs: Vec<C> = (0..k)
            .map(|a| {
                let mut acc = C::new(0.0, 0.0);
                for j in 0..n {
                    acc += basis[a][j].conj() * sb.y[c][j] * (w[j] * w[j]);
                }
                acc
            })
            .collect();
        let x = complex_solve(&g, &rhs, k)?;
        for j in 0..n {
            let mut m = C::new(0.0, 0.0);
            for a in 0..k {
                m += x[a] * basis[a][j];
            }
            let e = (sb.y[c][j] - m) * w[j];
            res.push(e.re);
            res.push(e.im);
        }
        amps[c] = x;
    }
    Some((amps, res))
}

fn cost(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Whether the modes' amplitudes stay near the envelope they sum to (an
/// over-fitted order has huge mode pairs that cancel).
#[allow(clippy::needless_range_loop)] // the two channels side by side
fn plausible(sb: &Subband, s: &[C], amps: &[Vec<C>; 2], max_hz: f64) -> bool {
    if s.iter()
        .any(|s| s.re >= 0.05 || s.re < -400.0 || (s.im / std::f64::consts::TAU).abs() > max_hz)
    {
        return false;
    }
    let mut biggest = 0.0f64;
    for c in 0..2 {
        let sum: f64 = amps[c].iter().map(|a| a.norm()).sum();
        biggest = biggest.max(sum);
    }
    // The envelope's largest value over the span.
    let mut env = 0.0f64;
    for j in 0..sb.t.len() {
        for c in 0..2 {
            let mut m = C::new(0.0, 0.0);
            for (a, s) in amps[c].iter().zip(s) {
                m += a * (s * sb.t[j]).exp();
            }
            env = env.max(m.norm());
        }
    }
    // Back at the onset the modes may sum higher than in the span.
    let mut at0 = 0.0f64;
    for c in 0..2 {
        let m: C = amps[c].iter().sum();
        at0 = at0.max(m.norm());
    }
    biggest <= 4.0 * env.max(at0)
}

/// Fit one partial's subband with one to [`MAX_ORDER`] modes.
pub fn fit_subband(sb: &Subband, hop: f64, max_hz: f64, floor: f64) -> Option<PartialFit> {
    let n = sb.t.len();
    if n < 24 {
        return None;
    }
    let w = weights(sb, floor);
    // (BIC, poles, amplitudes per channel, weighted residual)
    type Candidate = (f64, Vec<C>, [Vec<C>; 2], f64);
    let mut best: Option<Candidate> = None;
    let nobs = (4 * n) as f64;
    let early_end =
        sb.t.iter()
            .position(|&t| t >= sb.t[0] + 1.0)
            .unwrap_or(n)
            .max(n / 4)
            .min(n);
    let late_start = n / 3;
    for order in 1..=MAX_ORDER {
        let mut inits: Vec<Vec<C>> = Vec::new();
        // Each segment at full rate and decimated so the pencil spans half
        // of it (mode pairs a fraction of a hertz apart need seconds to
        // tell apart).
        let steps = |a: usize, b: usize| [1, ((b - a) / 80).max(1)];
        for step in steps(0, n) {
            if let Some(s) = esprit(sb, 0, n, order, hop, step) {
                inits.push(s);
            }
        }
        // Fast modes from the first second, slow ones from the last two
        // thirds.
        for a in 1..order {
            for (se, sl) in [(1, 1), (steps(0, early_end)[1], steps(late_start, n)[1])] {
                let (Some(mut s), Some(l)) = (
                    esprit(sb, 0, early_end, a, hop, se),
                    esprit(sb, late_start, n, order - a, hop, sl),
                ) else {
                    continue;
                };
                s.extend(l);
                inits.push(s);
            }
        }
        if order >= 2 {
            for step in steps(late_start, n) {
                if let Some(l) = esprit(sb, late_start, n, order, hop, step) {
                    inits.push(l);
                }
            }
        }
        let mut tried: Vec<(f64, Vec<C>)> = inits
            .into_iter()
            .filter(|s| s.iter().all(|v| v.re.is_finite() && v.im.is_finite()))
            .map(|s| {
                let s: Vec<C> = s
                    .into_iter()
                    .map(|v| {
                        C::new(
                            v.re.clamp(-300.0, 0.0),
                            v.im.clamp(-max_hz * 6.3, max_hz * 6.3),
                        )
                    })
                    .collect();
                let c = project(sb, &w, &s).map_or(f64::INFINITY, |(_, r)| cost(&r));
                (c, s)
            })
            .filter(|(c, _)| c.is_finite())
            .collect();
        tried.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, s0) in tried.into_iter().take(3) {
            let p0: Vec<f64> = s0.iter().flat_map(|s| [s.re, s.im]).collect();
            let resid = |p: &[f64]| -> Vec<f64> {
                let s: Vec<C> = p.chunks(2).map(|c| C::new(c[0].min(0.04), c[1])).collect();
                project(sb, &w, &s).map_or_else(|| vec![1e3; 4 * n], |(_, r)| r)
            };
            let p = levenberg(p0, resid);
            let s: Vec<C> = p.chunks(2).map(|c| C::new(c[0].min(0.04), c[1])).collect();
            let Some((amps, r)) = project(sb, &w, &s) else {
                continue;
            };
            if !plausible(sb, &s, &amps, max_hz) {
                continue;
            }
            let rss = cost(&r);
            let params = (6 * order) as f64;
            let bic = nobs * (rss / nobs).max(1e-300).ln() + params * nobs.ln();
            if best.as_ref().is_none_or(|b| bic < b.0) {
                best = Some((bic, s, amps, rss));
            }
        }
    }
    let (_, mut s, mut amps, mut rss) = best?;
    // A mode that never reaches a twentieth of the envelope anywhere in
    // the span (a fit of the noise) is dropped and the rest re-solved.
    loop {
        let weak = (0..s.len()).find(|&k| {
            sb.t.iter().enumerate().all(|(j, &t)| {
                let env = ((sb.y[0][j].norm_sqr() + sb.y[1][j].norm_sqr()) / 2.0).sqrt();
                let r = sb.response(s[k]);
                let m = ((amps[0][k] * r).norm_sqr() + (amps[1][k] * r).norm_sqr()) / 2.0;
                m.sqrt() * (s[k].re * t).exp() < 0.05 * env
            })
        });
        let Some(k) = weak.filter(|_| s.len() > 1) else {
            break;
        };
        s.remove(k);
        let (a, r) = project(sb, &w, &s)?;
        amps = a;
        rss = cost(&r);
    }
    let modes = (0..s.len())
        .map(|k| FitMode {
            s: s[k],
            // x = Im(z0 e^(...)) mixes down to z0 / (2i): z0 = 2i c.
            amp: [amps[0][k] * C::new(0.0, 2.0), amps[1][k] * C::new(0.0, 2.0)],
        })
        .collect();
    Some(PartialFit {
        hz: sb.hz,
        modes,
        error: (rss / nobs * 2.0).sqrt(),
        span: (sb.t[0], sb.t[n - 1]),
    })
}

/// Fit partial `hz` of a take: the subband from 40 ms (or the filter's
/// own settling) to where the partial is last 10 dB over its noise, at
/// most 600 samples.
pub fn fit_partial(sig: &Signal, onset: usize, end: usize, hz: f64, f0: f64) -> Option<PartialFit> {
    let rate = sig.rate;
    let span_end = (end.saturating_sub(onset)) as f64 / rate;
    let from = (1.5 * boxcar_seconds(f0)).max(0.04);
    if span_end < from + 0.4 {
        return None;
    }
    // A first look at a coarse hop finds where the partial meets the noise.
    let coarse = subband(sig, onset, hz, f0, from, span_end, 0.02);
    if coarse.t.len() < 20 {
        return None;
    }
    let env: Vec<f64> = (0..coarse.t.len())
        .map(|j| {
            10.0 * ((coarse.y[0][j].norm_sqr() + coarse.y[1][j].norm_sqr()) / 2.0)
                .max(1e-30)
                .log10()
        })
        .collect();
    let smooth: Vec<f64> = (0..env.len())
        .map(|j| {
            let lo = j.saturating_sub(3);
            let hi = (j + 4).min(env.len());
            env[lo..hi].iter().sum::<f64>() / (hi - lo) as f64
        })
        .collect();
    // The noise: the same band half a partial spacing away, between the
    // partials (where the boxcars' first null puts the partial itself),
    // its median level over the take.
    let gap = subband(sig, onset, hz + 0.5 * f0, f0, from, span_end, 0.02);
    let mut noise: Vec<f64> = (0..gap.t.len())
        .map(|j| {
            10.0 * ((gap.y[0][j].norm_sqr() + gap.y[1][j].norm_sqr()) / 2.0)
                .max(1e-30)
                .log10()
        })
        .collect();
    if noise.is_empty() {
        return None;
    }
    noise.sort_by(f64::total_cmp);
    let min = noise[noise.len() / 2];
    let top = smooth.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if top - min < 15.0 {
        return None;
    }
    let last = (0..smooth.len()).rev().find(|&j| smooth[j] >= min + 10.0)?;
    let to = coarse.t[last];
    if to < from + 0.4 {
        return None;
    }
    let hop = ((to - from) / 600.0).max(0.004);
    let sb = subband(sig, onset, hz, f0, from, to, hop);
    // A unison mode sits within 10 cents (or 0.3 Hz) of its partial; one
    // further away is a neighbour, the room or the soundboard.
    let max_hz = (0.006 * hz)
        .max(0.3)
        .min(0.25 * f0)
        .min(12.0)
        .min(0.45 / hop);
    // The subband's noise (amplitude), so the weights stop growing there.
    let floor = 10f64.powf(min / 20.0);
    fit_subband(&sb, hop, max_hz, floor)
}

/// A take's fitted partials.
#[derive(Clone, Debug)]
pub struct TakeModes {
    pub name: String,
    pub midi: u8,
    pub layer: u8,
    /// (n, fit) for the partials worth fitting.
    pub partials: Vec<(usize, PartialFit)>,
}

/// Fit every partial of `take` (up to [`super::measure::LIVES`]) that the
/// analysis found standing within 70 dB of the strongest and over -105
/// dBFS.
pub fn fit_take(
    take: &crate::piano_study::Take,
    data: &super::measure::TakeData,
) -> Result<TakeModes, String> {
    let sig = Signal::read(&take.path)?;
    let on = crate::piano_study::onset(&sig);
    let end = crate::piano_study::usable_end(&sig);
    let top = data
        .lives
        .iter()
        .map(|l| l.initial_db)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut partials = Vec::new();
    for l in &data.lives {
        let found = data.peaks.iter().any(|p| p.0 == l.n);
        if !(l.initial_db > -105.0 && l.initial_db >= top - 70.0 && (found || l.n <= 3)) {
            continue;
        }
        if let Some(f) = fit_partial(&sig, on, end, l.hz, data.f0) {
            partials.push((l.n, f));
        }
    }
    Ok(TakeModes {
        name: take.name.clone(),
        midi: take.midi,
        layer: take.layer,
        partials,
    })
}

fn c_json(c: C) -> serde_json::Value {
    serde_json::json!([
        crate::piano_study::r(c.re, 7),
        crate::piano_study::r(c.im, 7)
    ])
}

impl TakeModes {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name, "midi": self.midi, "layer": self.layer,
            "partials": self.partials.iter().map(|(n, f)| serde_json::json!({
                "n": n, "hz": crate::piano_study::r(f.hz, 4), "error": crate::piano_study::r(f.error, 4),
                "span": [crate::piano_study::r(f.span.0, 3), crate::piano_study::r(f.span.1, 3)],
                "modes": f.modes.iter().map(|m| serde_json::json!({
                    "t60": crate::piano_study::r(m.t60(), 4), "hz": crate::piano_study::r(m.hz(), 4),
                    "left": c_json(m.amp[0]), "right": c_json(m.amp[1]),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let c = |a: &serde_json::Value| Some(C::new(a[0].as_f64()?, a[1].as_f64()?));
        let partials = v["partials"]
            .as_array()?
            .iter()
            .filter_map(|p| {
                let modes = p["modes"]
                    .as_array()?
                    .iter()
                    .filter_map(|m| {
                        let t60 = m["t60"].as_f64()?;
                        let hz = m["hz"].as_f64()?;
                        Some(FitMode {
                            s: C::new(
                                -3.0 * std::f64::consts::LN_10 / t60,
                                hz * std::f64::consts::TAU,
                            ),
                            amp: [c(&m["left"])?, c(&m["right"])?],
                        })
                    })
                    .collect();
                Some((
                    p["n"].as_u64()? as usize,
                    PartialFit {
                        hz: p["hz"].as_f64()?,
                        modes,
                        error: p["error"].as_f64()?,
                        span: (p["span"][0].as_f64()?, p["span"][1].as_f64()?),
                    },
                ))
            })
            .collect();
        Some(Self {
            name: v["name"].as_str()?.to_owned(),
            midi: v["midi"].as_u64()? as u8,
            layer: v["layer"].as_u64()? as u8,
            partials,
        })
    }
}

impl PartialFit {
    /// The mono amplitude per mode (complex, at the onset) the voice plays:
    /// the channels' mean power, and the phase of the channels' summed
    /// cross product with the strongest mode (whose own phase is the
    /// stronger channel's).
    pub fn mono(&self) -> Vec<C> {
        let k = self.modes.len();
        let power: Vec<f64> = self
            .modes
            .iter()
            .map(|m| (m.amp[0].norm_sqr() + m.amp[1].norm_sqr()) / 2.0)
            .collect();
        let r = (0..k)
            .max_by(|&a, &b| power[a].total_cmp(&power[b]))
            .unwrap_or(0);
        let rm = &self.modes[r];
        let base = if rm.amp[0].norm() >= rm.amp[1].norm() {
            rm.amp[0].arg()
        } else {
            rm.amp[1].arg()
        };
        (0..k)
            .map(|i| {
                let m = &self.modes[i];
                let cross = m.amp[0] * rm.amp[0].conj() + m.amp[1] * rm.amp[1].conj();
                let ph = if i == r { 0.0 } else { cross.arg() };
                C::from_polar(power[i].sqrt(), base + ph)
            })
            .collect()
    }
}

/// The level (dB re a full-scale sinusoid) of modes `(s, amplitude)` every
/// `hop` seconds from the onset: what a partial's envelope reads.
pub fn envelope_db(modes: &[(C, C)], hop: f64, frames: usize) -> Vec<f64> {
    (0..frames)
        .map(|i| {
            let t = i as f64 * hop;
            let mut z = C::new(0.0, 0.0);
            for (s, a) in modes {
                z += a * (s * t).exp();
            }
            20.0 * z.norm().max(1e-15).log10()
        })
        .collect()
}

/// How the fitted modes read against the recording, partial by partial
/// (1-12): the analyser's `life` of the modes' mono envelope beside the
/// recording's own reading.
pub struct Check {
    pub n: usize,
    pub level: (f64, f64),
    pub early: (Option<f64>, Option<f64>),
    pub late: (Option<f64>, Option<f64>),
    pub two_stage: (bool, bool),
    pub beat: (bool, bool),
    pub read: (bool, bool),
}

pub fn check(fit: &TakeModes, data: &super::measure::TakeData) -> Vec<Check> {
    let window = crate::piano_study::partials::envelope_window(48000.0, data.f0) as f64 / 48000.0;
    let mut out = Vec::new();
    for (n, f) in &fit.partials {
        if *n > 12 {
            continue;
        }
        let Some(rec) = data.lives.iter().find(|l| l.n == *n) else {
            continue;
        };
        let mono = f.mono();
        let modes: Vec<(C, C)> = f.modes.iter().zip(&mono).map(|(m, a)| (m.s, *a)).collect();
        let hop = 0.005;
        let frames = (super::fit::span_seconds(fit.midi) / hop) as usize;
        let db = envelope_db(&modes, hop, frames);
        let life = crate::piano_study::partials::life(
            &crate::piano_study::partials::Envelope {
                n: *n,
                hz: f.hz,
                db,
            },
            hop,
            window,
        );
        out.push(Check {
            n: *n,
            level: (life.initial_db, rec.initial_db),
            early: (life.early_slope, rec.early),
            late: (life.late_slope, rec.late),
            two_stage: (life.two_stage.is_some(), rec.two_stage.is_some()),
            beat: (life.beat.is_some(), rec.beat.is_some()),
            read: (life.slope.is_some(), rec.slope.is_some()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(modes: &[(f64, f64, f64, f64)], hz: f64, seconds: f64) -> Signal {
        // (detune Hz, T60 s, amplitude, phase)
        let rate = 48000.0;
        let len = (seconds * rate) as usize;
        let mut left = vec![0.0; len];
        let mut seed = 12345u64;
        for (i, v) in left.iter_mut().enumerate() {
            let t = i as f64 / rate;
            for &(d, t60, a, ph) in modes {
                let sigma = 3.0 * std::f64::consts::LN_10 / t60;
                *v += a * (-sigma * t).exp() * (std::f64::consts::TAU * (hz + d) * t + ph).sin();
            }
            // A little noise at -90 dB.
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *v += 3e-5 * (((seed >> 33) as f64 / 2f64.powi(31)) - 1.0);
        }
        Signal {
            rate,
            right: left.clone(),
            left,
        }
    }

    #[test]
    fn hermitian_eigen_diagonalises() {
        let a = [
            C::new(2.0, 0.0),
            C::new(1.0, 1.0),
            C::new(0.0, -0.5),
            C::new(1.0, -1.0),
            C::new(3.0, 0.0),
            C::new(0.25, 0.0),
            C::new(0.0, 0.5),
            C::new(0.25, 0.0),
            C::new(1.0, 0.0),
        ];
        let (vals, v) = hermitian_eigen(&a, 3);
        for k in 0..3 {
            for i in 0..3 {
                let mut av = C::new(0.0, 0.0);
                for j in 0..3 {
                    av += a[i * 3 + j] * v[j * 3 + k];
                }
                assert!((av - v[i * 3 + k] * vals[k]).norm() < 1e-9);
            }
        }
    }

    #[test]
    fn a_coupled_pair_comes_back() {
        // Prompt 1.5 s and aftersound 12 s, 0.6 Hz apart, the aftersound
        // 20 dB under: beating that turns into a slow tail.
        let modes = [(0.0, 1.5, 0.3, 0.0), (0.6, 12.0, 0.03, 1.0)];
        let sig = synth(&modes, 220.0, 8.0);
        let fit = fit_partial(&sig, 0, sig.len(), 220.0, 220.0).expect("fit");
        assert_eq!(fit.modes.len(), 2, "{fit:?}");
        let mut m = fit.modes.clone();
        m.sort_by(|a, b| a.t60().total_cmp(&b.t60()));
        assert!((m[0].t60() / 1.5 - 1.0).abs() < 0.05, "{m:?}");
        assert!((m[1].t60() / 12.0 - 1.0).abs() < 0.1, "{m:?}");
        assert!((m[1].hz() - m[0].hz() - 0.6).abs() < 0.02, "{m:?}");
        assert!((m[0].amp[0].norm() / 0.3 - 1.0).abs() < 0.05, "{m:?}");
        assert!((m[1].amp[0].norm() / 0.03 - 1.0).abs() < 0.1, "{m:?}");
        // Phase: sin(wt + ph) = Im(e^(i ph) e^(iwt)).
        let rel = (m[1].amp[0] / m[0].amp[0]).arg();
        assert!((rel - 1.0).abs() < 0.1, "{rel}");
    }

    #[test]
    fn one_mode_stays_one() {
        let sig = synth(&[(0.0, 3.0, 0.2, 0.3)], 440.0, 6.0);
        let fit = fit_partial(&sig, 0, sig.len(), 440.0, 440.0).expect("fit");
        // Anything beside the one mode is the noise, 40 dB and more down.
        let mut m = fit.modes.clone();
        m.sort_by(|a, b| b.amp[0].norm().total_cmp(&a.amp[0].norm()));
        assert!(
            m[1..]
                .iter()
                .all(|x| x.amp[0].norm() < 0.01 * m[0].amp[0].norm()),
            "{fit:?}"
        );
        assert!((m[0].t60() / 3.0 - 1.0).abs() < 0.03);
        assert!((m[0].amp[0].arg() - 0.3).abs() < 0.05);
    }
}
