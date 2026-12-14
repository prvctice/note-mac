//! Prepared nonlinear curves and streaming 2x/4x oversampling.
//! One immutable curve/kernel can serve many independent mono states. All
//! allocation and coefficient preparation precede rendering; process owns no
//! clock and performs no allocation, I/O, locks or callbacks.
use crate::Error;
use std::f64::consts::{PI, TAU};
const TAPS: usize = 128;

pub struct Curve {
    values: Box<[f32]>,
}
impl Curve {
    pub fn new(values: Vec<f32>) -> Result<Self, Error> {
        if values.len() < 2 || !values.iter().all(|v| v.is_finite()) {
            return Err(Error::InvalidParameter);
        }
        Ok(Self {
            values: values.into_boxed_slice(),
        })
    }
    pub fn tape() -> Self {
        Self::new(
            (0..2048)
                .map(|i| {
                    let x = i as f64 / 2047.0 * 2.0 - 1.0;
                    ((1.35 * x).tanh() / 1.35_f64.tanh()) as f32
                })
                .collect(),
        )
        .expect("finite tape curve")
    }
    pub fn rhodes() -> Self {
        Self::new(
            (0..2049)
                .map(|i| {
                    let x = i as f64 / 2048.0 * 2.0 - 1.0;
                    ((1.8 * (x + 0.14 * x * x)).tanh() / 1.8_f64.tanh()) as f32
                })
                .collect(),
        )
        .expect("finite Rhodes curve")
    }
    pub fn output_guard() -> Self {
        Self::new(
            (0..8193)
                .map(|i| {
                    let x = i as f64 / 8192.0 * 2.0 - 1.0;
                    let a = x.abs();
                    (x.signum()
                        * if a <= 0.7 {
                            a
                        } else {
                            0.7 + 0.19 * ((a - 0.7) / 0.19).tanh()
                        }) as f32
                })
                .collect(),
        )
        .expect("finite output guard curve")
    }
    pub fn values(&self) -> &[f32] {
        &self.values
    }
    #[inline]
    pub fn process(&self, input: f32) -> f32 {
        let last = self.values.len() - 1;
        let position = ((input + 1.0) * (last as f32 * 0.5)).clamp(0.0, last as f32);
        let index = (position as usize).min(last);
        let next = (index + 1).min(last);
        let fraction = position - index as f32;
        let a = self.values[index];
        let difference = self.values[next] - a;
        a + fraction * difference
    }
}
/// Blackman-windowed half-band interpolation/decimation. Coefficients are
/// normalized independently of sample rate; the same bank serves every voice.
pub struct Kernel2x {
    up: [f32; TAPS],
    down: [f32; TAPS],
    /// The widened taps (`WIDE`), referenced: no lookup per convolution.
    #[cfg_attr(not(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128"))), allow(dead_code))]
    wide: &'static [[[f64; 2]; TAPS / 2]; 2],
}
/// The kernels widened to f64 (exactly) in the order
/// [`History::convolve_many`] multiplies them: for each four-tap chunk `c`,
/// `[k[4c+3], k[4c+2]]` then `[k[4c+1], k[4c]]`. The coefficients do not
/// depend on anything, so one copy serves every kernel (held apart so the
/// structs that hold a kernel by value stay their size); it is filled by
/// the first [`Kernel2x::new`], before anything can process with one.
static WIDE: std::sync::OnceLock<[[[f64; 2]; TAPS / 2]; 2]> = std::sync::OnceLock::new();
/// Which of a [`Kernel2x`]'s two kernels a convolution uses.
#[derive(Clone, Copy)]
enum Taps {
    Up,
    Down,
}
impl Default for Kernel2x {
    fn default() -> Self {
        Self::new()
    }
}
impl Kernel2x {
    pub fn new() -> Self {
        let coefficient = |i: usize, scale: f64| {
            let center = i as f64 + 0.5;
            let phase = PI * (center - TAPS as f64 * 0.5);
            let sinc = phase.sin() / phase;
            let x = center / TAPS as f64;
            let window = 0.42 - 0.5 * (TAU * x).cos() + 0.08 * (2.0 * TAU * x).cos();
            (sinc * scale * window) as f32
        };
        let up: [f32; TAPS] = std::array::from_fn(|i| coefficient(i, 1.0));
        let down: [f32; TAPS] = std::array::from_fn(|i| coefficient(i, 0.5));
        let wide = WIDE.get_or_init(|| [Self::widen(&up), Self::widen(&down)]);
        Self { up, down, wide }
    }
    #[cfg_attr(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128")), allow(dead_code))]
    fn taps(&self, which: Taps) -> &[f32; TAPS] {
        match which {
            Taps::Up => &self.up,
            Taps::Down => &self.down,
        }
    }
    #[cfg(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128")))]
    fn wide(&self, which: Taps) -> &'static [[f64; 2]; TAPS / 2] {
        match which {
            Taps::Up => &self.wide[0],
            Taps::Down => &self.wide[1],
        }
    }
    fn widen(k: &[f32; TAPS]) -> [[f64; 2]; TAPS / 2] {
        std::array::from_fn(|i| {
            let c = i / 2;
            if i % 2 == 0 {
                [f64::from(k[4 * c + 3]), f64::from(k[4 * c + 2])]
            } else {
                [f64::from(k[4 * c + 1]), f64::from(k[4 * c])]
            }
        })
    }
}
#[derive(Clone, Copy, Debug)]
struct History {
    // Duplicated ring storage exposes a contiguous oldest-to-newest window.
    data: [f32; TAPS * 2],
    next: usize,
}
impl History {
    const fn new() -> Self {
        Self {
            data: [0.0; TAPS * 2],
            next: 0,
        }
    }
    fn push(&mut self, value: f32) {
        self.data[self.next] = value;
        self.data[self.next + TAPS] = value;
        self.next = (self.next + 1) & (TAPS - 1);
    }
    fn at(&self, delay: usize) -> f32 {
        self.data[(self.next + TAPS - 1 - delay) & (TAPS - 1)]
    }
    /// Whether `other` holds the same samples, oldest to newest, bit for
    /// bit (wherever each ring's write position is: nothing reads it but
    /// through the window).
    fn same(&self, other: &Self) -> bool {
        self.data[self.next..self.next + TAPS]
            .iter()
            .zip(&other.data[other.next..other.next + TAPS])
            .all(|(a, b)| a.to_bits() == b.to_bits())
    }
    /// One convolution: the reference [`Self::convolve2`] keeps (and its
    /// path on other architectures).
    #[cfg_attr(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128")), cfg(test))]
    fn convolve(&self, kernel: &[f32; TAPS]) -> f32 {
        // Independent double accumulators remove the long serial dependency;
        // contiguous four-sample windows let the native compiler vectorize.
        let mut sums = [0.0f64; 4];
        let samples = &self.data[self.next..self.next + TAPS];
        for (x, k) in samples.rchunks_exact(4).zip(kernel.as_chunks::<4>().0) {
            sums[0] += x[3] as f64 * k[0] as f64;
            sums[1] += x[2] as f64 * k[1] as f64;
            sums[2] += x[1] as f64 * k[2] as f64;
            sums[3] += x[0] as f64 * k[3] as f64;
        }
        ((sums[0] + sums[1]) + (sums[2] + sums[3])) as f32
    }
    /// Two [`Self::convolve`]s at once, each bit for bit its own: the same
    /// products (f32 samples and taps widened to f64, multiplied), added
    /// into the same four sums in the same order, with the same final
    /// grouping. `convolve`'s loop is bound by its two accumulator chains'
    /// latency; two convolutions side by side keep four chains in flight,
    /// and the taps come pre-widened (the widened taps, `WIDE`).
    #[inline]
    fn convolve2(a: &Self, ka: Taps, b: &Self, kb: Taps, kernel: &Kernel2x) -> [f32; 2] {
        Self::convolve_many([a, b], [ka, kb], kernel)
    }
    /// [`Self::convolve2`] for N convolutions side by side.
    #[inline]
    fn convolve_many<const N: usize>(h: [&Self; N], k: [Taps; N], kernel: &Kernel2x) -> [f32; N] {
        #[cfg(target_arch = "aarch64")]
        {
            use std::arch::aarch64::*;
            let w = k.map(|k| kernel.wide(k));
            let x: [&[f32; TAPS]; N] =
                h.map(|h| h.data[h.next..h.next + TAPS].try_into().expect("a full window"));
            // SAFETY: every load reads four f32 or two f64 inside the
            // arrays above (`at + 4 <= TAPS`, `2 c + 1 < TAPS / 2`).
            unsafe {
                let mut s = [[vdupq_n_f64(0.0); 2]; N];
                for c in 0..TAPS / 4 {
                    // `rchunks_exact(4)`'s chunk c: [x0, x1, x2, x3];
                    // sums[3], sums[2] += [x0 k3, x1 k2]; sums[1], sums[0] += [x2 k1, x3 k0].
                    let at = TAPS - 4 * (c + 1);
                    for j in 0..N {
                        let v = vld1q_f32(x[j].as_ptr().add(at));
                        s[j][0] = vaddq_f64(s[j][0], vmulq_f64(vcvt_f64_f32(vget_low_f32(v)), vld1q_f64(w[j][2 * c].as_ptr())));
                        s[j][1] = vaddq_f64(s[j][1], vmulq_f64(vcvt_high_f64_f32(v), vld1q_f64(w[j][2 * c + 1].as_ptr())));
                    }
                }
                s.map(|[s32, s10]| {
                    let (s3, s2) = (vgetq_lane_f64::<0>(s32), vgetq_lane_f64::<1>(s32));
                    let (s1, s0) = (vgetq_lane_f64::<0>(s10), vgetq_lane_f64::<1>(s10));
                    ((s0 + s1) + (s2 + s3)) as f32
                })
            }
        }
        // WebAssembly SIMD (the web engine is built with `+simd128`): the
        // NEON path's lanes, in the same order. `f64x2_promote_low_f32x4`
        // widens exactly as `vcvt_f64_f32`; there is no fused multiply-add
        // in simd128, so each product is rounded and then added, as in the
        // scalar and NEON paths: bit for bit the same sums.
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            use std::arch::wasm32::*;
            let w = k.map(|k| kernel.wide(k));
            let x: [&[f32; TAPS]; N] =
                h.map(|h| h.data[h.next..h.next + TAPS].try_into().expect("a full window"));
            // SAFETY: every load reads four f32 or two f64 inside the
            // arrays above (`at + 4 <= TAPS`, `2 c + 1 < TAPS / 2`);
            // `v128_load` has no alignment requirement.
            unsafe {
                let mut s = [[f64x2_splat(0.0); 2]; N];
                for c in 0..TAPS / 4 {
                    let at = TAPS - 4 * (c + 1);
                    for j in 0..N {
                        let v = v128_load(x[j].as_ptr().add(at).cast::<v128>());
                        let low = f64x2_promote_low_f32x4(v);
                        let high = f64x2_promote_low_f32x4(i32x4_shuffle::<2, 3, 2, 3>(v, v));
                        s[j][0] = f64x2_add(s[j][0], f64x2_mul(low, v128_load(w[j][2 * c].as_ptr().cast::<v128>())));
                        s[j][1] = f64x2_add(s[j][1], f64x2_mul(high, v128_load(w[j][2 * c + 1].as_ptr().cast::<v128>())));
                    }
                }
                s.map(|[s32, s10]| {
                    let (s3, s2) = (f64x2_extract_lane::<0>(s32), f64x2_extract_lane::<1>(s32));
                    let (s1, s0) = (f64x2_extract_lane::<0>(s10), f64x2_extract_lane::<1>(s10));
                    ((s0 + s1) + (s2 + s3)) as f32
                })
            }
        }
        #[cfg(not(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128"))))]
        {
            std::array::from_fn(|j| h[j].convolve(kernel.taps(k[j])))
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Shaper2x {
    input: History,
    even: History,
    odd: History,
    previous_odd: f32,
}
impl Default for Shaper2x {
    fn default() -> Self {
        Self::new()
    }
}
impl Shaper2x {
    pub const fn new() -> Self {
        Self {
            input: History::new(),
            even: History::new(),
            odd: History::new(),
            previous_odd: 0.0,
        }
    }
    pub const fn latency_frames() -> usize {
        TAPS
    }
    /// Finite resampler history. A curve with nonzero output at zero input
    /// continues producing DC after that history drains.
    pub const fn tail_frames() -> usize {
        2 * TAPS
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    /// Whether `other` would play exactly as this one from here on: the
    /// same histories (oldest to newest) and the same odd sample waiting.
    pub fn same_state(&self, other: &Self) -> bool {
        self.input.same(&other.input)
            && self.even.same(&other.even)
            && self.odd.same(&other.odd)
            && self.previous_odd.to_bits() == other.previous_odd.to_bits()
    }
    #[inline]
    pub fn process(&mut self, input: f32, curve: &Curve, kernel: &Kernel2x) -> f32 {
        self.process_with(input, kernel, |u| curve.process(u))
    }
    /// Two shapers (a stereo pair) each [`Shaper2x::process`]ing its own
    /// input: bit for bit the two calls, their four convolutions run
    /// side by side ([`History::convolve_many`]). The odd history's push of the
    /// previous odd sample does not depend on this frame, so it goes first.
    #[inline]
    pub fn process_pair(pair: &mut [Self; 2], input: [f32; 2], curve: &Curve, kernel: &Kernel2x) -> [f32; 2] {
        Self::process_pair_with(pair, input, kernel, |_, u| curve.process(u))
    }
    /// [`Self::process_pair`] through a computed curve `f(channel, u)`,
    /// called in the order the two [`Self::process_with`] calls would
    /// (each channel's even sample, then its odd one).
    #[inline]
    pub fn process_pair_with(
        pair: &mut [Self; 2],
        input: [f32; 2],
        kernel: &Kernel2x,
        f: impl Fn(usize, f32) -> f32,
    ) -> [f32; 2] {
        for (s, x) in pair.iter_mut().zip(input) {
            s.input.push(x);
            s.odd.push(s.previous_odd);
        }
        let [a, b] = pair;
        let [up_a, down_a, up_b, down_b] = History::convolve_many(
            [&a.input, &a.odd, &b.input, &b.odd],
            [Taps::Up, Taps::Down, Taps::Up, Taps::Down],
            kernel,
        );
        let mut y = [0.0f32; 2];
        for (ch, (s, up, down)) in [(a, up_a, down_a), (b, up_b, down_b)].into_iter().enumerate() {
            let even = f(ch, s.input.at(TAPS / 2));
            s.previous_odd = f(ch, up);
            s.even.push(even);
            y[ch] = down + 0.5 * s.even.at(TAPS / 2);
        }
        y
    }
    /// [`Shaper2x::process`] through a computed curve `f` instead of a
    /// prepared table (the same resampling, the same latency). `f` runs
    /// twice per input sample, at the oversampled rate.
    #[inline]
    pub fn process_with(&mut self, input: f32, kernel: &Kernel2x, f: impl Fn(f32) -> f32) -> f32 {
        // The odd history's push of the previous odd sample does not depend
        // on this frame: it goes first, and the up and down convolutions
        // run together (bit for bit the two `convolve`s).
        self.input.push(input);
        self.odd.push(self.previous_odd);
        let [up, down] = History::convolve2(&self.input, Taps::Up, &self.odd, Taps::Down, kernel);
        let even = f(self.input.at(TAPS / 2));
        self.previous_odd = f(up);
        self.even.push(even);
        down + 0.5 * self.even.at(TAPS / 2)
    }
}
#[derive(Clone, Copy, Debug)]
struct Up2x {
    input: History,
}
impl Up2x {
    const fn new() -> Self {
        Self {
            input: History::new(),
        }
    }
    #[cfg(test)]
    fn process(&mut self, input: f32, kernel: &Kernel2x) -> [f32; 2] {
        self.input.push(input);
        [self.input.at(TAPS / 2), self.input.convolve(&kernel.up)]
    }
}
#[derive(Clone, Copy, Debug)]
struct Down2x {
    even: History,
    odd: History,
    previous_odd: f32,
}
impl Down2x {
    const fn new() -> Self {
        Self {
            even: History::new(),
            odd: History::new(),
            previous_odd: 0.0,
        }
    }
    #[cfg(test)]
    fn process(&mut self, input: [f32; 2], kernel: &Kernel2x) -> f32 {
        self.even.push(input[0]);
        self.odd.push(self.previous_odd);
        self.previous_odd = input[1];
        self.odd.convolve(&kernel.down) + 0.5 * self.even.at(TAPS / 2)
    }
}
/// Two interpolation stages, one curve application, then two decimation stages.
/// Both stages use the same prepared kernels, with independent histories.
#[derive(Clone, Copy, Debug)]
pub struct Shaper4x {
    up: [Up2x; 2],
    down: [Down2x; 2],
}
impl Default for Shaper4x {
    fn default() -> Self {
        Self::new()
    }
}
impl Shaper4x {
    pub const fn new() -> Self {
        Self {
            up: [Up2x::new(); 2],
            down: [Down2x::new(); 2],
        }
    }
    pub const fn latency_frames() -> usize {
        TAPS + TAPS / 2
    }
    pub const fn tail_frames() -> usize {
        3 * TAPS
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    /// Whether `other` would play exactly as this one from here on (see
    /// [`Shaper2x::same_state`]).
    pub fn same_state(&self, other: &Self) -> bool {
        self.up.iter().zip(&other.up).all(|(a, b)| a.input.same(&b.input))
            && self.down.iter().zip(&other.down).all(|(a, b)| {
                a.even.same(&b.even)
                    && a.odd.same(&b.odd)
                    && a.previous_odd.to_bits() == b.previous_odd.to_bits()
            })
    }
    /// Bit for bit the two stages one after the other (each `Up2x` and
    /// `Down2x` call in turn), with convolutions that do not wait on one
    /// another run in pairs ([`History::convolve2`]): a decimator's odd
    /// history holds only earlier frames' samples, and the first inner
    /// stage's input is the outer stage's centre tap.
    pub fn process(&mut self, input: f32, curve: &Curve, kernel: &Kernel2x) -> f32 {
        let [u0, u1] = &mut self.up;
        let [d0, d1] = &mut self.down;
        u0.input.push(input);
        u1.input.push(u0.input.at(TAPS / 2));
        d1.odd.push(d1.previous_odd);
        d0.odd.push(d0.previous_odd);
        let [outer1, up_a] = History::convolve2(&u0.input, Taps::Up, &u1.input, Taps::Up, kernel);
        let [down_a, down_outer] = History::convolve2(&d1.odd, Taps::Down, &d0.odd, Taps::Down, kernel);
        let inner = [curve.process(u1.input.at(TAPS / 2)), curve.process(up_a)];
        d1.even.push(inner[0]);
        d1.previous_odd = inner[1];
        let middle0 = down_a + 0.5 * d1.even.at(TAPS / 2);
        u1.input.push(outer1);
        d1.odd.push(d1.previous_odd);
        let [up_b, down_b] = History::convolve2(&u1.input, Taps::Up, &d1.odd, Taps::Down, kernel);
        let inner = [curve.process(u1.input.at(TAPS / 2)), curve.process(up_b)];
        d1.even.push(inner[0]);
        d1.previous_odd = inner[1];
        let middle1 = down_b + 0.5 * d1.even.at(TAPS / 2);
        d0.even.push(middle0);
        d0.previous_odd = middle1;
        down_outer + 0.5 * d0.even.at(TAPS / 2)
    }
    /// A stereo pair of [`Self::process`]: bit for bit the two calls, the
    /// two channels' independent convolutions run side by side.
    pub fn process_pair(pair: &mut [Self; 2], input: [f32; 2], curve: &Curve, kernel: &Kernel2x) -> [f32; 2] {
        let [l, r] = pair;
        let ([lu0, lu1], [ld0, ld1]) = (&mut l.up, &mut l.down);
        let ([ru0, ru1], [rd0, rd1]) = (&mut r.up, &mut r.down);
        lu0.input.push(input[0]);
        ru0.input.push(input[1]);
        lu1.input.push(lu0.input.at(TAPS / 2));
        ru1.input.push(ru0.input.at(TAPS / 2));
        for d in [&mut *ld1, &mut *ld0, &mut *rd1, &mut *rd0] {
            d.odd.push(d.previous_odd);
        }
        let (u, d) = (Taps::Up, Taps::Down);
        let [l_outer1, l_up_a, r_outer1, r_up_a] =
            History::convolve_many([&lu0.input, &lu1.input, &ru0.input, &ru1.input], [u, u, u, u], kernel);
        let [l_down_a, l_down_outer, r_down_a, r_down_outer] =
            History::convolve_many([&ld1.odd, &ld0.odd, &rd1.odd, &rd0.odd], [d, d, d, d], kernel);
        let mut middle0 = [0.0f32; 2];
        for (ch, (u1, d1, up_a, down_a)) in
            [(&mut *lu1, &mut *ld1, l_up_a, l_down_a), (&mut *ru1, &mut *rd1, r_up_a, r_down_a)].into_iter().enumerate()
        {
            let inner = [curve.process(u1.input.at(TAPS / 2)), curve.process(up_a)];
            d1.even.push(inner[0]);
            d1.previous_odd = inner[1];
            middle0[ch] = down_a + 0.5 * d1.even.at(TAPS / 2);
        }
        lu1.input.push(l_outer1);
        ru1.input.push(r_outer1);
        ld1.odd.push(ld1.previous_odd);
        rd1.odd.push(rd1.previous_odd);
        let [l_up_b, l_down_b, r_up_b, r_down_b] =
            History::convolve_many([&lu1.input, &ld1.odd, &ru1.input, &rd1.odd], [u, d, u, d], kernel);
        let mut y = [0.0f32; 2];
        for (ch, (u1, d1, d0, up_b, down_b, down_outer)) in [
            (&mut *lu1, &mut *ld1, &mut *ld0, l_up_b, l_down_b, l_down_outer),
            (&mut *ru1, &mut *rd1, &mut *rd0, r_up_b, r_down_b, r_down_outer),
        ]
        .into_iter()
        .enumerate()
        {
            let inner = [curve.process(u1.input.at(TAPS / 2)), curve.process(up_b)];
            d1.even.push(inner[0]);
            d1.previous_odd = inner[1];
            let middle1 = down_b + 0.5 * d1.even.at(TAPS / 2);
            d0.even.push(middle0[ch]);
            d0.previous_odd = middle1;
            y[ch] = down_outer + 0.5 * d0.even.at(TAPS / 2);
        }
        y
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The shapers as they were written before their convolutions ran
    /// together: one convolution at a time, each stage in turn.
    fn reference_2x(s: &mut Shaper2x, input: f32, f: impl Fn(f32) -> f32, kernel: &Kernel2x) -> f32 {
        s.input.push(input);
        let even = f(s.input.at(TAPS / 2));
        let odd = f(s.input.convolve(&kernel.up));
        s.even.push(even);
        s.odd.push(s.previous_odd);
        s.previous_odd = odd;
        s.odd.convolve(&kernel.down) + 0.5 * s.even.at(TAPS / 2)
    }
    fn reference_4x(s: &mut Shaper4x, input: f32, curve: &Curve, kernel: &Kernel2x) -> f32 {
        let outer = s.up[0].process(input, kernel);
        let mut middle = [0.0; 2];
        for (sample, out) in outer.into_iter().zip(&mut middle) {
            let inner = s.up[1].process(sample, kernel).map(|x| curve.process(x));
            *out = s.down[1].process(inner, kernel);
        }
        s.down[0].process(middle, kernel)
    }
    /// A loud, busy test signal: noise, a low sine, silences and clipping.
    fn signal(n: usize, seed: u32) -> Vec<f32> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        (0..n)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let noise = (x as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let tone = (i as f32 * 0.013).sin();
                if (i / 700) % 5 == 3 {
                    0.0
                } else {
                    1.6 * tone + 0.7 * noise
                }
            })
            .collect()
    }
    #[test]
    fn the_shapers_with_their_convolutions_together_are_bit_for_bit_one_at_a_time() {
        let kernel = Kernel2x::new();
        let curve = Curve::tape();
        let (l, r) = (signal(6000, 1), signal(6000, 2));
        // 2x: mono, a pair, a pair through a computed curve.
        let (mut a, mut b, mut pair, mut with, mut with_ref) =
            ([Shaper2x::new(); 2], [Shaper2x::new(); 2], [Shaper2x::new(); 2], [Shaper2x::new(); 2], [Shaper2x::new(); 2]);
        // 4x: mono and a pair.
        let (mut c, mut d, mut quad) = ([Shaper4x::new(); 2], [Shaper4x::new(); 2], [Shaper4x::new(); 2]);
        let f = |u: f32| (2.0 * u).tanh();
        for i in 0..l.len() {
            let x = [l[i], r[i]];
            let want: [f32; 2] = std::array::from_fn(|ch| reference_2x(&mut a[ch], x[ch], |u| curve.process(u), &kernel));
            let mono: [f32; 2] = std::array::from_fn(|ch| b[ch].process(x[ch], &curve, &kernel));
            let both = Shaper2x::process_pair(&mut pair, x, &curve, &kernel);
            let computed = Shaper2x::process_pair_with(&mut with, x, &kernel, |_, u| f(u));
            let computed_want: [f32; 2] = std::array::from_fn(|ch| reference_2x(&mut with_ref[ch], x[ch], f, &kernel));
            assert_eq!(want.map(f32::to_bits), mono.map(f32::to_bits), "2x at {i}");
            assert_eq!(want.map(f32::to_bits), both.map(f32::to_bits), "2x pair at {i}");
            assert_eq!(computed_want.map(f32::to_bits), computed.map(f32::to_bits), "2x computed pair at {i}");
            let want4: [f32; 2] = std::array::from_fn(|ch| reference_4x(&mut c[ch], x[ch], &curve, &kernel));
            let mono4: [f32; 2] = std::array::from_fn(|ch| d[ch].process(x[ch], &curve, &kernel));
            let both4 = Shaper4x::process_pair(&mut quad, x, &curve, &kernel);
            assert_eq!(want4.map(f32::to_bits), mono4.map(f32::to_bits), "4x at {i}");
            assert_eq!(want4.map(f32::to_bits), both4.map(f32::to_bits), "4x pair at {i}");
        }
    }
    #[test]
    fn curve_validation_and_endpoint_saturation_are_explicit() {
        assert!(Curve::new(vec![0.0]).is_err());
        assert!(Curve::new(vec![0.0, f32::NAN]).is_err());
        let curve = Curve::new(vec![-1.0, 0.0, 1.0]).unwrap();
        for x in [-4.0, -1.0, -0.5, 0.0, 0.5, 1.0, 4.0] {
            assert_eq!(curve.process(x), x.clamp(-1.0, 1.0));
        }
        assert_eq!(Curve::tape().values().len(), 2048);
        assert_eq!(Curve::rhodes().process(0.0), 0.0);
    }
    #[test]
    fn oversampling_retains_the_original_delay_and_finite_impulse_tail() {
        let curve = Curve::new(vec![-1.0, 1.0]).unwrap();
        let kernel = Kernel2x::new();
        let mut state = Shaper2x::new();
        let output: Vec<_> = (0..512)
            .map(|i| state.process(if i == 0 { 1.0 } else { 0.0 }, &curve, &kernel))
            .collect();
        let maximum = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        assert_eq!(maximum, Shaper2x::latency_frames());
        assert!(output[Shaper2x::tail_frames()..].iter().all(|x| *x == 0.0));
        state.reset();
        assert_eq!(state.process(0.0, &curve, &kernel), 0.0);
    }
    #[test]
    fn shared_preparation_does_not_share_channel_history() {
        let curve = Curve::tape();
        let kernel = Kernel2x::new();
        let mut left = Shaper2x::new();
        let mut right = Shaper2x::new();
        let mut signal = false;
        for i in 0..512 {
            signal |= left.process(if i == 0 { 0.5 } else { 0.0 }, &curve, &kernel) != 0.0;
            assert_eq!(right.process(0.0, &curve, &kernel), 0.0);
        }
        assert!(signal);
    }
    #[test]
    fn fourfold_filtering_retains_delay_finite_tail_reset_and_independent_channels() {
        let curve = Curve::new(vec![-1.0, 1.0]).unwrap();
        let kernel = Kernel2x::new();
        let mut left = Shaper4x::new();
        let mut right = Shaper4x::new();
        let output: Vec<_> = (0..768)
            .map(|i| {
                assert_eq!(right.process(0.0, &curve, &kernel), 0.0);
                left.process(if i == 0 { 0.5 } else { 0.0 }, &curve, &kernel)
            })
            .collect();
        let maximum = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        assert_eq!(maximum, Shaper4x::latency_frames());
        assert!(output[Shaper4x::tail_frames()..].iter().all(|v| *v == 0.0));
        left.reset();
        assert_eq!(left.process(0.0, &curve, &kernel), 0.0);
    }
}
