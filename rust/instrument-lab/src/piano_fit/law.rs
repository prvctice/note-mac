//! Smooth whole-keyboard laws and the solvers behind them.
//!
//! - [`Surface`]: a penalised tensor-product cubic B-spline ("P-spline") in
//!   key and log2 partial number (or in key alone), fitted by weighted
//!   least squares with second-difference penalties and Huber reweighting.
//!   Its two smoothing weights are chosen by leave-one-key-out
//!   cross-validation over the fitted keys only, so the law is as smooth as
//!   the data can justify and no smoother.
//! - [`RigaudB`]: inharmonicity as two straight asymptotes in log B, one
//!   for the wound bass strings and one for the plain strings (Rigaud,
//!   David and Daudet, DAFx 2011 / JASA 2013):
//!   `B(k) = exp(bb k + cb) + exp(bt k + ct)`, fitted on log B.
//! - [`Stretch`]: tuning against equal temperament, a cubic in
//!   `x = (k - 69) / 39` (the Railsback curve's shape), fitted robustly.

/// Cubic B-spline basis values on `m` uniform functions over `[a, b]`
/// (constant outside). Returns the first index and four weights; with
/// `m == 1`, the constant function.
fn basis(u: f64, a: f64, b: f64, m: usize) -> (usize, [f64; 4], usize) {
    if m == 1 {
        return (0, [1.0, 0.0, 0.0, 0.0], 1);
    }
    let h = (b - a) / (m - 3) as f64;
    let s = ((u.clamp(a, b) - a) / h).max(0.0);
    let seg = (s.floor() as usize).min(m - 4);
    let t = s - seg as f64;
    let t2 = t * t;
    let t3 = t2 * t;
    (
        seg,
        [
            (1.0 - t).powi(3) / 6.0,
            (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0,
            (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0,
            t3 / 6.0,
        ],
        4,
    )
}

/// Solve the symmetric positive definite system `a x = b` (row-major `n x n`).
pub fn cholesky_solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s <= 0.0 {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * n + k] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k * n + i] * x[k];
        }
        x[i] = s / l[i * n + i];
    }
    Some(x)
}

/// One observation: key (MIDI), x (log2 partial number, or 0), value, weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obs {
    pub key: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
}

/// A smooth law in key and x.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub key_range: (f64, f64),
    pub x_range: (f64, f64),
    pub nk: usize,
    pub nx: usize,
    pub lambda: (f64, f64),
    pub coef: Vec<f64>,
}

/// How a law fits: weighted RMS residuals on the fitted keys, and the
/// leave-one-key-out cross-validation RMS (each key predicted by a law
/// fitted without it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub rms: f64,
    pub cv_rms: f64,
    pub points: usize,
}

fn wrms(pairs: impl Iterator<Item = (f64, f64)>) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for (r, wt) in pairs {
        s += wt * r * r;
        w += wt;
    }
    if w > 0.0 {
        (s / w).sqrt()
    } else {
        f64::NAN
    }
}

impl Surface {
    #[allow(clippy::needless_range_loop)] // tensor-product basis indices
    pub fn eval(&self, key: f64, x: f64) -> f64 {
        let (ik, bk, ck) = basis(key, self.key_range.0, self.key_range.1, self.nk);
        let (ix, bx, cx) = basis(x, self.x_range.0, self.x_range.1, self.nx);
        let mut v = 0.0;
        for a in 0..ck {
            for b in 0..cx {
                v += bk[a] * bx[b] * self.coef[(ik + a) * self.nx + ix + b];
            }
        }
        v
    }

    #[allow(clippy::needless_range_loop)] // tensor-product basis indices
    fn solve(
        obs: &[Obs],
        key_range: (f64, f64),
        x_range: (f64, f64),
        nk: usize,
        nx: usize,
        lambda: (f64, f64),
        robust: bool,
    ) -> Option<Self> {
        let p = nk * nx;
        let mut weights: Vec<f64> = obs.iter().map(|o| o.w).collect();
        let mut out: Option<Self> = None;
        for round in 0..if robust { 4 } else { 1 } {
            let mut a = vec![0.0; p * p];
            let mut rhs = vec![0.0; p];
            for (o, &w) in obs.iter().zip(&weights) {
                if w <= 0.0 {
                    continue;
                }
                let (ik, bk, ck) = basis(o.key, key_range.0, key_range.1, nk);
                let (ix, bx, cx) = basis(o.x, x_range.0, x_range.1, nx);
                let mut idx = [0usize; 16];
                let mut val = [0.0f64; 16];
                let mut c = 0;
                for i in 0..ck {
                    for j in 0..cx {
                        idx[c] = (ik + i) * nx + ix + j;
                        val[c] = bk[i] * bx[j];
                        c += 1;
                    }
                }
                for i in 0..c {
                    rhs[idx[i]] += w * val[i] * o.y;
                    for j in 0..c {
                        a[idx[i] * p + idx[j]] += w * val[i] * val[j];
                    }
                }
            }
            // Second differences along key and along x.
            let mut pen = |coeffs: [(usize, f64); 3], lam: f64| {
                for &(i, ci) in &coeffs {
                    for &(j, cj) in &coeffs {
                        a[i * p + j] += lam * ci * cj;
                    }
                }
            };
            if nk >= 3 {
                for i in 0..nk - 2 {
                    for j in 0..nx {
                        pen(
                            [
                                (i * nx + j, 1.0),
                                ((i + 1) * nx + j, -2.0),
                                ((i + 2) * nx + j, 1.0),
                            ],
                            lambda.0,
                        );
                    }
                }
            }
            if nx >= 3 {
                for i in 0..nk {
                    for j in 0..nx - 2 {
                        pen(
                            [
                                (i * nx + j, 1.0),
                                (i * nx + j + 1, -2.0),
                                (i * nx + j + 2, 1.0),
                            ],
                            lambda.1,
                        );
                    }
                }
            }
            for i in 0..p {
                a[i * p + i] += 1e-9;
            }
            let coef = cholesky_solve(&a, &rhs, p)?;
            let s = Self {
                key_range,
                x_range,
                nk,
                nx,
                lambda,
                coef,
            };
            if robust && round < 3 {
                // Huber weights at 1.345 robust standard deviations.
                let res: Vec<f64> = obs
                    .iter()
                    .map(|o| (o.y - s.eval(o.key, o.x)).abs())
                    .collect();
                let scale = (1.4826 * crate::piano_study::median(&res)).max(1e-9);
                for ((w, o), r) in weights.iter_mut().zip(obs).zip(&res) {
                    let c = 1.345 * scale;
                    *w = if *r <= c { o.w } else { o.w * c / r };
                }
            }
            out = Some(s);
        }
        out
    }

    /// Fit with smoothing chosen by leave-one-key-out cross-validation from
    /// a grid; `nx == 1` makes a law in key alone.
    pub fn fit(
        obs: &[Obs],
        key_range: (f64, f64),
        x_range: (f64, f64),
        nk: usize,
        nx: usize,
    ) -> Option<(Self, Fit)> {
        if obs.is_empty() {
            return None;
        }
        let mut keys: Vec<f64> = obs.iter().map(|o| o.key).collect();
        keys.sort_by(f64::total_cmp);
        keys.dedup();
        let grid = [0.001, 0.01, 0.1, 1.0, 10.0, 100.0, 1000.0];
        let xs: &[f64] = if nx >= 3 { &grid } else { &[0.0] };
        let mut best: Option<((f64, f64), f64)> = None;
        for &lk in &grid {
            for &lx in xs {
                let mut res = Vec::new();
                for &k in &keys {
                    let train: Vec<Obs> = obs.iter().copied().filter(|o| o.key != k).collect();
                    let Some(s) = Self::solve(&train, key_range, x_range, nk, nx, (lk, lx), true)
                    else {
                        continue;
                    };
                    for o in obs.iter().filter(|o| o.key == k) {
                        res.push((o.y - s.eval(o.key, o.x), o.w));
                    }
                }
                // Robust CV: residuals over 4 MADs count at that size.
                let abs: Vec<f64> = res.iter().map(|r| r.0.abs()).collect();
                let cap = 4.0 * 1.4826 * crate::piano_study::median(&abs).max(1e-9);
                let cv = wrms(res.iter().map(|&(r, w)| (r.clamp(-cap, cap), w)));
                if cv.is_finite() && best.is_none_or(|b| cv < b.1) {
                    best = Some(((lk, lx), cv));
                }
            }
        }
        let (lambda, _) = best?;
        let s = Self::solve(obs, key_range, x_range, nk, nx, lambda, true)?;
        // Report plain (uncapped) RMS for both.
        let rms = wrms(obs.iter().map(|o| (o.y - s.eval(o.key, o.x), o.w)));
        let mut cv = Vec::new();
        for &k in &keys {
            let train: Vec<Obs> = obs.iter().copied().filter(|o| o.key != k).collect();
            if let Some(t) = Self::solve(&train, key_range, x_range, nk, nx, lambda, true) {
                for o in obs.iter().filter(|o| o.key == k) {
                    cv.push((o.y - t.eval(o.key, o.x), o.w));
                }
            }
        }
        Some((
            s,
            Fit {
                rms,
                cv_rms: wrms(cv.into_iter()),
                points: obs.len(),
            },
        ))
    }
}

impl Surface {
    /// Leave-one-key-out residuals at fixed smoothing, on the keys `test`
    /// only (each predicted by the surface fitted on every other key's
    /// observations): `(residual, weight)` per observation of those keys.
    #[allow(clippy::too_many_arguments)]
    pub fn cv_residuals(
        obs: &[Obs],
        key_range: (f64, f64),
        x_range: (f64, f64),
        nk: usize,
        nx: usize,
        lambda: (f64, f64),
        test: &[f64],
    ) -> Vec<(f64, f64)> {
        let mut res = Vec::new();
        for &k in test {
            let train: Vec<Obs> = obs.iter().copied().filter(|o| o.key != k).collect();
            let Some(s) = Self::solve(&train, key_range, x_range, nk, nx, lambda, true) else {
                continue;
            };
            for o in obs.iter().filter(|o| o.key == k) {
                res.push((o.y - s.eval(o.key, o.x), o.w));
            }
        }
        res
    }

    /// The robust fit at fixed smoothing (no cross-validation).
    pub fn solve_pub(
        obs: &[Obs],
        key_range: (f64, f64),
        x_range: (f64, f64),
        nk: usize,
        nx: usize,
        lambda: (f64, f64),
    ) -> Option<Self> {
        Self::solve(obs, key_range, x_range, nk, nx, lambda, true)
    }

    /// The robust cross-validated RMS of `cv_residuals` (residuals over
    /// four MADs count at that size, as [`Surface::fit`] scores).
    pub fn robust_rms(res: &[(f64, f64)]) -> f64 {
        if res.is_empty() {
            return f64::NAN;
        }
        let abs: Vec<f64> = res.iter().map(|r| r.0.abs()).collect();
        let cap = 4.0 * 1.4826 * crate::piano_study::median(&abs).max(1e-9);
        wrms(res.iter().map(|&(r, w)| (r.clamp(-cap, cap), w)))
    }
}

/// Levenberg-Marquardt on `r(p)` (numeric Jacobian).
pub fn levenberg(mut p: Vec<f64>, r: impl Fn(&[f64]) -> Vec<f64>) -> Vec<f64> {
    let cost = |p: &[f64]| r(p).iter().map(|v| v * v).sum::<f64>();
    let mut mu = 1e-3;
    let mut c = cost(&p);
    for _ in 0..200 {
        let r0 = r(&p);
        let n = p.len();
        let m = r0.len();
        let mut j = vec![0.0; m * n];
        for k in 0..n {
            let h = 1e-6 * p[k].abs().max(1e-3);
            let mut q = p.clone();
            q[k] += h;
            let r1 = r(&q);
            for i in 0..m {
                j[i * n + k] = (r1[i] - r0[i]) / h;
            }
        }
        let mut a = vec![0.0; n * n];
        let mut g = vec![0.0; n];
        for i in 0..m {
            for x in 0..n {
                g[x] += j[i * n + x] * r0[i];
                for y in 0..n {
                    a[x * n + y] += j[i * n + x] * j[i * n + y];
                }
            }
        }
        let mut improved = false;
        for _ in 0..20 {
            let mut d = a.clone();
            for x in 0..n {
                d[x * n + x] *= 1.0 + mu;
                d[x * n + x] += 1e-12;
            }
            let Some(step) = cholesky_solve(&d, &g, n) else {
                mu *= 10.0;
                continue;
            };
            let q: Vec<f64> = p.iter().zip(&step).map(|(a, b)| a - b).collect();
            let cq = cost(&q);
            if cq < c {
                let done = (c - cq) < 1e-12 * c.max(1e-30);
                p = q;
                c = cq;
                mu = (mu * 0.3).max(1e-12);
                improved = !done;
                break;
            }
            mu *= 10.0;
        }
        if !improved {
            break;
        }
    }
    p
}

/// Rigaud's whole-keyboard inharmonicity law.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigaudB {
    /// Bass (wound strings) asymptote: slope per key and intercept, in ln B.
    pub bass: (f64, f64),
    /// Treble (plain strings) asymptote.
    pub treble: (f64, f64),
}
impl RigaudB {
    pub fn b(&self, key: f64) -> f64 {
        (self.bass.0 * key + self.bass.1).exp() + (self.treble.0 * key + self.treble.1).exp()
    }
    /// Fit on (key, B, weight) with Huber reweighting on ln B.
    pub fn fit(points: &[(f64, f64, f64)]) -> Self {
        let mut w: Vec<f64> = points.iter().map(|p| p.2).collect();
        // Start: published curve shape (2.5e-4 at A0 falling, 3e-4 at C4
        // rising to 6e-3 at C7).
        let mut p = vec![
            -0.06,
            (2.5e-4f64).ln() + 0.06 * 21.0,
            0.083,
            (3e-4f64).ln() - 0.083 * 60.0,
        ];
        for _ in 0..4 {
            let ww = w.clone();
            p = levenberg(p, |q| {
                let law = Self {
                    bass: (q[0], q[1]),
                    treble: (q[2], q[3]),
                };
                points
                    .iter()
                    .zip(&ww)
                    .map(|(&(k, b, _), &wt)| wt.sqrt() * (b.ln() - law.b(k).ln()))
                    .collect()
            });
            let law = Self {
                bass: (p[0], p[1]),
                treble: (p[2], p[3]),
            };
            let res: Vec<f64> = points
                .iter()
                .map(|&(k, b, _)| (b.ln() - law.b(k).ln()).abs())
                .collect();
            let scale = (1.4826 * crate::piano_study::median(&res)).max(1e-6);
            for ((wt, pt), r) in w.iter_mut().zip(points).zip(&res) {
                let c = 1.345 * scale;
                *wt = if *r <= c { pt.2 } else { pt.2 * c / r };
            }
        }
        Self {
            bass: (p[0], p[1]),
            treble: (p[2], p[3]),
        }
    }
}

/// Stretch tuning: cents against equal temperament.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub coef: [f64; 4],
}
impl Stretch {
    pub fn cents(&self, key: f64) -> f64 {
        let x = (key - 69.0) / 39.0;
        self.coef[0] + x * (self.coef[1] + x * (self.coef[2] + x * self.coef[3]))
    }
    /// Robust cubic fit on (key, cents, weight).
    pub fn fit(points: &[(f64, f64, f64)]) -> Self {
        let mut w: Vec<f64> = points.iter().map(|p| p.2).collect();
        let mut coef = [0.0; 4];
        for _ in 0..5 {
            let mut a = vec![0.0; 16];
            let mut b = vec![0.0; 4];
            for (&(k, c, _), &wt) in points.iter().zip(&w) {
                let x = (k - 69.0) / 39.0;
                let v = [1.0, x, x * x, x * x * x];
                for i in 0..4 {
                    b[i] += wt * v[i] * c;
                    for j in 0..4 {
                        a[i * 4 + j] += wt * v[i] * v[j];
                    }
                }
            }
            for i in 0..4 {
                a[i * 4 + i] += 1e-9;
            }
            if let Some(x) = cholesky_solve(&a, &b, 4) {
                coef.copy_from_slice(&x);
            }
            let law = Self { coef };
            let res: Vec<f64> = points
                .iter()
                .map(|&(k, c, _)| (c - law.cents(k)).abs())
                .collect();
            let scale = (1.4826 * crate::piano_study::median(&res)).max(1e-6);
            for ((wt, pt), r) in w.iter_mut().zip(points).zip(&res) {
                let c = 1.345 * scale;
                *wt = if *r <= c { pt.2 } else { pt.2 * c / r };
            }
        }
        Self { coef }
    }
}

/// Tuning derived from inharmonicity, as a tuner sets it by ear (Rigaud,
/// David and Daudet's aural tuning model): every octave is tuned so that
/// partial `2m` of its lower key meets partial `m` of its upper key, where
/// the octave type `m` (1 for a 2:1 octave, 2 for 4:2, 3 for 6:3) slides
/// log-linearly from the bass to the treble. The temperament octave
/// A3-A4 is divided equally, and the whole tuning sits at an offset from
/// A4 = 440 Hz. Three numbers, and B (its own law) does the rest: the
/// stretch follows from the strings, not from a curve drawn through the
/// keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OctaveTuning {
    /// A4's offset from 440 Hz, cents.
    pub offset: f64,
    /// The octave type at A0 and at C8 (ln).
    pub ln_m: (f64, f64),
    pub b: RigaudB,
}

impl OctaveTuning {
    pub fn m(&self, key: f64) -> f64 {
        let x = ((key - 21.0) / 87.0).clamp(0.0, 1.0);
        (self.ln_m.0 + x * (self.ln_m.1 - self.ln_m.0)).exp()
    }

    /// Partial 1's frequency against equal temperament, cents, for keys
    /// 0-127 (A0-C8 tuned; outside that, the end octaves continued).
    #[allow(clippy::needless_range_loop)] // keys index each other an octave apart
    pub fn cents_all(&self) -> [f64; 128] {
        let nominal = |k: usize| 440.0 * 2f64.powf((k as f64 - 69.0) / 12.0);
        let b = |k: usize| self.b.b(k as f64).clamp(1e-6, 0.2);
        // String fundamentals F (partial n at n F sqrt(1 + B n^2)).
        let mut f = [0.0f64; 128];
        let p1 = |k: usize, f: f64| f * (1.0 + b(k)).sqrt();
        let from_p1 = |k: usize, p: f64| p / (1.0 + b(k)).sqrt();
        f[69] = from_p1(69, 440.0 * 2f64.powf(self.offset / 1200.0));
        // Octave match: F_hi m sqrt(1 + B_hi m^2) = F_lo 2m sqrt(1 + B_lo 4 m^2).
        let ratio = |lo: usize, hi: usize, m: f64| {
            2.0 * (1.0 + b(lo) * 4.0 * m * m).sqrt() / (1.0 + b(hi) * m * m).sqrt()
        };
        f[57] = f[69] / ratio(57, 69, self.m(63.0));
        // The temperament octave: partial 1s equally spaced.
        let (a, z) = (p1(57, f[57]).ln(), p1(69, f[69]).ln());
        for k in 58..69 {
            f[k] = from_p1(k, (a + (z - a) * (k - 57) as f64 / 12.0).exp());
        }
        for k in 70..128 {
            f[k] = f[k - 12] * ratio(k - 12, k, self.m(k as f64 - 6.0));
        }
        for k in (0..57).rev() {
            f[k] = f[k + 12] / ratio(k, k + 12, self.m(k as f64 + 6.0));
        }
        let mut out = [0.0; 128];
        for k in 0..128 {
            out[k] = 1200.0 * (p1(k, f[k]) / nominal(k)).log2();
        }
        out
    }

    pub fn cents(&self, key: f64) -> f64 {
        let all = self.cents_all();
        let k = key.clamp(0.0, 127.0);
        let i = (k.floor() as usize).min(126);
        let t = k - i as f64;
        all[i] + t * (all[i + 1] - all[i])
    }

    /// Fit the offset and the octave types on (key, cents, weight), Huber
    /// reweighted, with `b` the inharmonicity law.
    pub fn fit(points: &[(f64, f64, f64)], b: RigaudB) -> Self {
        let mut w: Vec<f64> = points.iter().map(|p| p.2).collect();
        let mut p = vec![0.0, 3f64.ln(), 1.0f64.ln()];
        let law = |q: &[f64]| Self {
            offset: q[0],
            ln_m: (q[1].clamp(-0.7, 2.3), q[2].clamp(-0.7, 2.3)),
            b,
        };
        for _ in 0..4 {
            let ww = w.clone();
            p = levenberg(p, |q| {
                let all = law(q).cents_all();
                points
                    .iter()
                    .zip(&ww)
                    .map(|(&(k, c, _), &wt)| wt.sqrt() * (c - all[k.round() as usize]))
                    .collect()
            });
            let all = law(&p).cents_all();
            let res: Vec<f64> = points
                .iter()
                .map(|&(k, c, _)| (c - all[k.round() as usize]).abs())
                .collect();
            let scale = (1.4826 * crate::piano_study::median(&res)).max(1e-6);
            for ((wt, pt), r) in w.iter_mut().zip(points).zip(&res) {
                let c = 1.345 * scale;
                *wt = if *r <= c { pt.2 } else { pt.2 * c / r };
            }
        }
        law(&p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_recovers_a_smooth_function_and_ignores_an_outlier() {
        let f = |k: f64, x: f64| 0.02 * (k - 60.0) + 1.5 * x - 0.2 * x * x;
        let mut obs = Vec::new();
        for k in (21..=105).step_by(3) {
            for n in 1..=20 {
                let x = (n as f64).log2();
                obs.push(Obs {
                    key: k as f64,
                    x,
                    y: f(k as f64, x),
                    w: 1.0,
                });
            }
        }
        obs[40].y += 30.0;
        let (s, fit) = Surface::fit(&obs, (21.0, 108.0), (0.0, 6.6), 8, 6).unwrap();
        assert!(fit.points == obs.len());
        for k in [30.0, 61.0, 90.0] {
            for x in [0.0, 2.0, 4.0] {
                assert!(
                    (s.eval(k, x) - f(k, x)).abs() < 0.2,
                    "{k} {x}: {} vs {}",
                    s.eval(k, x),
                    f(k, x)
                );
            }
        }
    }

    #[test]
    fn rigaud_and_stretch_come_back() {
        let truth = RigaudB {
            bass: (-0.07, (2.4e-4f64).ln() + 0.07 * 21.0),
            treble: (0.09, (2.5e-4f64).ln() - 0.09 * 60.0),
        };
        let pts: Vec<(f64, f64, f64)> = (21..100)
            .step_by(3)
            .map(|k| (k as f64, truth.b(k as f64), 1.0))
            .collect();
        let fit = RigaudB::fit(&pts);
        for k in [25.0, 45.0, 70.0, 95.0] {
            assert!((fit.b(k) / truth.b(k) - 1.0).abs() < 0.01, "{k}");
        }
        let st = Stretch {
            coef: [0.5, 8.0, 3.0, 12.0],
        };
        let pts: Vec<(f64, f64, f64)> = (21..105)
            .step_by(3)
            .map(|k| (k as f64, st.cents(k as f64), 1.0))
            .collect();
        let fit = Stretch::fit(&pts);
        assert!((fit.cents(30.0) - st.cents(30.0)).abs() < 1e-6);
    }

    #[test]
    fn octave_tuning_matches_its_octaves_and_comes_back() {
        let b = RigaudB {
            bass: (-0.07, (2.4e-4f64).ln() + 0.07 * 21.0),
            treble: (0.09, (2.5e-4f64).ln() - 0.09 * 60.0),
        };
        let t = OctaveTuning {
            offset: 1.5,
            ln_m: (3f64.ln(), 1.2f64.ln()),
            b,
        };
        let all = t.cents_all();
        assert!((all[69] - 1.5).abs() < 1e-9);
        // Stretched: the treble sharp, the bass flat, and growing outward.
        assert!(all[96] > all[84] && all[84] > all[72] && all[72] > all[69]);
        assert!(all[24] < all[36] && all[36] < all[57]);
        // Partial 2m of C5 meets partial m of C6.
        let hz = |k: usize, n: f64| {
            let p1 = 440.0 * 2f64.powf((k as f64 - 69.0) / 12.0 + all[k] / 1200.0);
            let bb = b.b(k as f64);
            p1 / (1.0 + bb).sqrt() * n * (1.0 + bb * n * n).sqrt()
        };
        let m = t.m(90.0);
        assert!((hz(84, 2.0 * m) / hz(96, m) - 1.0).abs() < 1e-12);
        let pts: Vec<(f64, f64, f64)> = (21..105)
            .step_by(3)
            .map(|k| (k as f64, all[k], 1.0))
            .collect();
        let fit = OctaveTuning::fit(&pts, b);
        for k in [24usize, 50, 80, 100] {
            assert!(
                (fit.cents(k as f64) - all[k]).abs() < 0.05,
                "{k}: {} {}",
                fit.cents(k as f64),
                all[k]
            );
        }
    }
}
