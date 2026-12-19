//! Streaming low-rank time basis. No output lookahead.
//! Keep the original Bank's states authoritative at every update boundary.
use super::MAX_OPEN_MODES;
const N: usize = 32;
const R: usize = 16;
type Pair = [f32; 2];
type VecR = [f32; R];
type Basis = [VecR; N];
include!("mri_basis.rs");
#[derive(Default, Copy, Clone)]
struct Row {
    re: VecR,
    im: VecR,
    p: Pair,
    step: Pair,
    pan: Pair,
    drive: f32,
}
#[inline(always)]
fn dot(a: &VecR, b: &VecR) -> f32 {
    let mut acc = [0.; 4];
    for j in 0..R {
        acc[j % 4] += a[j] * b[j];
    }
    acc.iter().sum()
}
#[inline(always)]
fn mul([x, y]: Pair, [a, b]: Pair) -> Pair {
    [x * a - y * b, x * b + y * a]
}
pub(super) struct Model {
    basis: &'static Basis,
    rows: Box<[Row]>,
    impulses: Box<[[f32; N]]>,
    ir: [Pair; N],
    free: [Pair; N],
    input: [f32; N],
    cursor: usize,
    pub valid: bool,
    pub aligned: bool,
    pub supported: bool,
    pub grip: f32,
    pub held: [bool; 128],
}
impl Model {
    pub fn new(rate: f32) -> Self {
        Self {
            basis: if rate == 44100. { &B44 } else { &B48 },
            rows: vec![Row::default(); MAX_OPEN_MODES].into_boxed_slice(),
            impulses: vec![[0.; N]; MAX_OPEN_MODES].into_boxed_slice(),
            ir: [[0.; 2]; N],
            free: [[0.; 2]; N],
            input: [0.; N],
            cursor: 0,
            valid: false,
            aligned: false,
            supported: rate == 44100. || rate == 48000.,
            grip: -1.,
            held: [false; 128],
        }
    }
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.aligned = false;
        self.valid = false;
        self.grip = -1.;
    }
    // An interrupted interval, e.g. a direct bench caller updating off the
    // engine clock. Replay just the inputs already emitted with the old poles.
    pub fn flush(&mut self, n: usize, re: &mut [f32], im: &mut [f32]) {
        if self.cursor > 0 {
            for (i, row) in self.rows[..n].iter().enumerate() {
                let mut v = [re[i], im[i]];
                for x in &self.input[..self.cursor] {
                    v = mul(row.p, v);
                    v[0] += row.drive * x;
                }
                re[i] = v[0];
                im[i] = v[1];
            }
        }
        self.cursor = 0;
        self.aligned = false;
    }
    // Cache rows by the actual complex pole, including partial pedal positions.
    pub fn project(
        &mut self,
        n: usize,
        pr: &[f32],
        pi: &[f32],
        drive: &[f32],
        gl: &[f32],
        gr: &[f32],
    ) {
        let mut changed = false;
        for i in 0..n {
            let p = [pr[i], pi[i]];
            let m = &mut self.rows[i];
            if self.valid && m.p == p {
                continue;
            }
            changed = true;
            let ir = &mut self.impulses[i];
            let mut re = [0.; R];
            let mut im = [0.; R];
            let (mut x, mut y) = (1f64, 0f64);
            for t in 0..N {
                let b = &self.basis[t];
                for j in 0..R {
                    re[j] += x as f32 * b[j];
                    im[j] += y as f32 * b[j];
                }
                ir[t] = drive[i] * y as f32;
                (x, y) = (
                    x * p[0] as f64 - y * p[1] as f64,
                    x * p[1] as f64 + y * p[0] as f64,
                );
            }
            *m = Row {
                re,
                im,
                p,
                step: [x as f32, y as f32],
                pan: [gl[i], gr[i]],
                drive: drive[i],
            };
        }
        if changed {
            self.ir = [[0.; 2]; N];
            for i in 0..n {
                let a = &self.impulses[i];
                for j in 0..N {
                    self.ir[j][0] += gl[i] * a[j];
                    self.ir[j][1] += gr[i] * a[j];
                }
            }
        }
        self.valid = true;
    }
    #[inline(never)]
    fn begin(&mut self, n: usize, re: &[f32], im: &[f32]) {
        let mut l = [0.; R];
        let mut r = [0.; R];
        for (i, m) in self.rows[..n].iter().enumerate() {
            let [a, b] = mul(m.p, [re[i], im[i]]);
            for j in 0..R {
                let v = a * m.im[j] + b * m.re[j];
                l[j] += m.pan[0] * v;
                r[j] += m.pan[1] * v;
            }
        }
        for i in 0..N {
            self.free[i] = [dot(&l, &self.basis[i]), dot(&r, &self.basis[i])];
        }
    }
    #[inline(never)]
    fn finish(&self, n: usize, re: &mut [f32], im: &mut [f32]) {
        let mut f = [0.; R];
        for i in 0..N {
            for j in 0..R {
                f[j] += self.input[i] * self.basis[N - 1 - i][j];
            }
        }
        for (i, m) in self.rows[..n].iter().enumerate() {
            let [a, b] = mul(m.step, [re[i], im[i]]);
            re[i] = a + m.drive * dot(&m.re, &f);
            im[i] = b + m.drive * dot(&m.im, &f);
        }
    }
    #[inline]
    pub fn sample(&mut self, x: f32, n: usize, re: &mut [f32], im: &mut [f32]) -> Pair {
        let t = self.cursor;
        if t == 0 {
            self.begin(n, re, im)
        }
        self.input[t] = x;
        let mut y = self.free[t];
        for d in 1..=t {
            let v = self.input[t - d];
            y[0] += self.ir[d][0] * v;
            y[1] += self.ir[d][1] * v;
        }
        self.cursor = t + 1;
        if self.cursor == N {
            self.finish(n, re, im);
            self.cursor = 0;
            self.aligned = false;
        }
        y
    }
}
