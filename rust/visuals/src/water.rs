//! Portable Pool surface. Arithmetic is f64 until each original Float32Array
//! write; the renderer, event sources and frame clock belong to the host.
use std::ops::Range;
/// Construction bound, shared by native and browser hosts. A largest surface
/// owns five 4 MiB grids plus the fixed 56-square current solver.
pub const MAX_GRID_DIMENSION: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Dimensions,
    Allocation,
}

// These sampling helpers execute per cell. Intentional inlining keeps the
// size-optimized WASM build from outlining their small branches and temporary
// sample plans inside the hot loops; arithmetic and public semantics stay exact.
#[inline(always)]
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.min(b)
    }
}
#[inline(always)]
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.max(b)
    }
}
fn dimensions(n: usize, size: f64) -> Result<usize, Error> {
    if !(2..=MAX_GRID_DIMENSION).contains(&n) || !size.is_finite() || size <= 0.0 {
        return Err(Error::Dimensions);
    }
    n.checked_mul(n)
        .filter(|&len| len <= isize::MAX as usize / 4)
        .ok_or(Error::Dimensions)
}
fn grid(len: usize) -> Result<Vec<f32>, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| Error::Allocation)?;
    out.resize(len, 0.0);
    Ok(out)
}
fn range(low: f64, high: f64, n: usize) -> Range<usize> {
    let low = max(1.0, low);
    let high = min((n - 1) as f64, high);
    if !low.is_finite() || !high.is_finite() || low >= high {
        0..0
    } else {
        low as usize..high.ceil() as usize
    }
}
#[derive(Clone, Debug)]
pub struct Region {
    pub columns: Range<usize>,
    pub rows: Range<usize>,
}
fn region(n: usize, size: f64, x: f64, z: f64, radius: f64, scale: f64) -> Region {
    let cx = (x / size + 0.5) * (n as f64 - 1.0);
    let cy = (z / size + 0.5) * (n as f64 - 1.0);
    let r = radius / size * scale;
    Region {
        columns: range((cx - 3.0 * r).floor(), cx + 3.0 * r, n),
        rows: range((cy - 3.0 * r).floor(), cy + 3.0 * r, n),
    }
}

/// Four sample addresses and interpolation coordinates, useful when a host
/// owns a mutable texture mirror. This keeps scalar sampling to four reads.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub indices: [Option<usize>; 4],
    pub u: f64,
    pub v: f64,
}
impl Sample {
    #[inline(always)]
    pub fn new(n: usize, x: f64, y: f64) -> Self {
        let x = max(0.0, min(n as f64 - 1.001, x));
        let y = max(0.0, min(n as f64 - 1.001, y));
        if n < 2 || !x.is_finite() || !y.is_finite() {
            return Self {
                indices: [None; 4],
                u: f64::NAN,
                v: f64::NAN,
            };
        }
        let i = x.floor() as usize;
        let j = y.floor() as usize;
        let k = j.checked_mul(n).and_then(|k| k.checked_add(i));
        Self {
            indices: [
                k,
                k.and_then(|k| k.checked_add(1)),
                k.and_then(|k| k.checked_add(n)),
                k.and_then(|k| k.checked_add(n))
                    .and_then(|k| k.checked_add(1)),
            ],
            u: x - i as f64,
            v: y - j as f64,
        }
    }
    #[inline(always)]
    pub fn world(n: usize, size: f64, x: f64, z: f64) -> Self {
        Self::new(
            n,
            (x / size + 0.5) * (n as f64 - 1.0),
            (z / size + 0.5) * (n as f64 - 1.0),
        )
    }
    #[inline(always)]
    pub fn mix(self, values: [f64; 4]) -> f64 {
        let [a, b, c, d] = values;
        (a * (1.0 - self.u) + b * self.u) * (1.0 - self.v)
            + (c * (1.0 - self.u) + d * self.u) * self.v
    }
    #[inline(always)]
    pub fn read(self, values: &[f32]) -> f64 {
        self.mix(self.indices.map(|i| {
            i.and_then(|i| values.get(i))
                .map_or(f64::NAN, |&v| f64::from(v))
        }))
    }
}
#[inline(always)]
pub fn sample_grid(values: &[f32], n: usize, x: f64, y: f64) -> f64 {
    Sample::new(n, x, y).read(values)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CurrentField {
    X,
    Z,
    NextX,
    NextZ,
    Pressure,
    NextPressure,
    Divergence,
}
pub struct Currents {
    n: usize,
    pub size: f64,
    grids: [Vec<f32>; 7],
}
impl Currents {
    pub fn new(size: f64, n: usize) -> Result<Self, Error> {
        let len = dimensions(n, size)?;
        Ok(Self {
            n,
            size,
            grids: [
                grid(len)?,
                grid(len)?,
                grid(len)?,
                grid(len)?,
                grid(len)?,
                grid(len)?,
                grid(len)?,
            ],
        })
    }
    pub fn n(&self) -> usize {
        self.n
    }
    pub fn field(&self, field: CurrentField) -> &[f32] {
        &self.grids[field as usize]
    }
    pub fn field_mut(&mut self, field: CurrentField) -> &mut [f32] {
        &mut self.grids[field as usize]
    }
    pub fn push_region(&self, x: f64, z: f64, radius: f64) -> Region {
        region(self.n, self.size, x, z, radius, self.n as f64 - 1.0)
    }
    pub fn push(&mut self, x: f64, z: f64, dx: f64, dz: f64, radius: f64) {
        let n = self.n;
        let cx = (x / self.size + 0.5) * (n as f64 - 1.0);
        let cy = (z / self.size + 0.5) * (n as f64 - 1.0);
        let r = radius / self.size * (n as f64 - 1.0);
        for j in range((cy - 3.0 * r).floor(), cy + 3.0 * r, n) {
            for i in range((cx - 3.0 * r).floor(), cx + 3.0 * r, n) {
                let ix = i as f64 - cx;
                let jy = j as f64 - cy;
                let w = (-(ix * ix + jy * jy) / (r * r)).exp();
                let k = j * n + i;
                self.grids[0][k] = max(-2.0, min(2.0, f64::from(self.grids[0][k]) + dx * w)) as f32;
                self.grids[1][k] = max(-2.0, min(2.0, f64::from(self.grids[1][k]) + dz * w)) as f32;
            }
        }
    }
    pub fn step(&mut self, dt: f64) {
        let n = self.n;
        let scale = (n as f64 - 1.0) / self.size;
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let k = j * n + i;
                let bx = i as f64 - f64::from(self.grids[0][k]) * dt * scale;
                let by = j as f64 - f64::from(self.grids[1][k]) * dt * scale;
                let sample = Sample::new(n, bx, by);
                self.grids[2][k] = (sample.read(&self.grids[0]) * (-dt * 0.65).exp()) as f32;
                self.grids[3][k] = (sample.read(&self.grids[1]) * (-dt * 0.65).exp()) as f32;
            }
        }
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let k = j * n + i;
                self.grids[6][k] =
                    (0.5 * (f64::from(self.grids[2][k + 1]) - f64::from(self.grids[2][k - 1])
                        + f64::from(self.grids[3][k + n])
                        - f64::from(self.grids[3][k - n]))) as f32;
            }
        }
        self.grids[4].fill(0.0);
        self.grids[5].fill(0.0);
        for _ in 0..14 {
            for j in 1..n - 1 {
                for i in 1..n - 1 {
                    let k = j * n + i;
                    self.grids[5][k] = ((f64::from(self.grids[4][k - 1])
                        + f64::from(self.grids[4][k + 1])
                        + f64::from(self.grids[4][k - n])
                        + f64::from(self.grids[4][k + n])
                        - f64::from(self.grids[6][k]))
                        * 0.25) as f32;
                }
            }
            self.grids.swap(4, 5);
        }
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let k = j * n + i;
                let edge = i.min(j).min(n - 1 - i).min(n - 1 - j);
                let fade = min(1.0, edge as f64 / 4.0);
                self.grids[0][k] = ((f64::from(self.grids[2][k])
                    - 0.5 * (f64::from(self.grids[4][k + 1]) - f64::from(self.grids[4][k - 1])))
                    * fade) as f32;
                self.grids[1][k] = ((f64::from(self.grids[3][k])
                    - 0.5 * (f64::from(self.grids[4][k + n]) - f64::from(self.grids[4][k - n])))
                    * fade) as f32;
            }
        }
    }
    pub fn sample_x(&self, x: f64, z: f64) -> f64 {
        Sample::world(self.n, self.size, x, z).read(&self.grids[0])
    }
    pub fn sample_z(&self, x: f64, z: f64) -> f64 {
        Sample::world(self.n, self.size, x, z).read(&self.grids[1])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WaveField {
    Height,
    Previous,
    Next,
    Advected,
    AdvectedPrevious,
}
pub struct Waves {
    n: usize,
    pub size: f64,
    pub accumulator: f64,
    pub currents: Currents,
    grids: [Vec<f32>; 5],
}
impl Waves {
    pub fn new(n: usize, size: f64) -> Result<Self, Error> {
        let len = dimensions(n, size)?;
        Ok(Self {
            n,
            size,
            accumulator: 0.0,
            currents: Currents::new(size, 56)?,
            grids: [grid(len)?, grid(len)?, grid(len)?, grid(len)?, grid(len)?],
        })
    }
    pub fn n(&self) -> usize {
        self.n
    }
    pub fn field(&self, field: WaveField) -> &[f32] {
        &self.grids[field as usize]
    }
    pub fn field_mut(&mut self, field: WaveField) -> &mut [f32] {
        &mut self.grids[field as usize]
    }
    pub fn impulse_region(&self, x: f64, z: f64, radius: f64) -> Region {
        region(self.n, self.size, x, z, radius, self.n as f64)
    }
    pub fn impulse(&mut self, x: f64, z: f64, strength: f64, radius: f64) {
        let n = self.n;
        let cx = (x / self.size + 0.5) * (n as f64 - 1.0);
        let cy = (z / self.size + 0.5) * (n as f64 - 1.0);
        let r = radius / self.size * n as f64;
        for j in range((cy - r * 3.0).floor(), cy + r * 3.0, n) {
            for i in range((cx - r * 3.0).floor(), cx + r * 3.0, n) {
                let ix = i as f64 - cx;
                let jy = j as f64 - cy;
                let d = (ix * ix + jy * jy) / (r * r);
                let k = j * n + i;
                self.grids[0][k] =
                    (f64::from(self.grids[0][k]) + strength * (1.0 - d * 0.35) * (-d).exp()) as f32;
            }
        }
    }
    pub fn stir(&mut self, x: f64, z: f64, dx: f64, dz: f64) {
        self.currents.push(x, z, dx * 5.0, dz * 5.0, 0.5);
    }
    pub fn step(&mut self, dt: f64) -> bool {
        self.accumulator += min(dt, 0.05);
        let mut steps = 0;
        while self.accumulator >= 1.0 / 60.0 && steps < 3 {
            steps += 1;
            self.accumulator -= 1.0 / 60.0;
            self.currents.step(1.0 / 60.0);
            let n = self.n;
            let scale = (n as f64 - 1.0) / self.size;
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let k = y * n + x;
                    let wx = (x as f64 / (n as f64 - 1.0) - 0.5) * self.size;
                    let wz = (y as f64 / (n as f64 - 1.0) - 0.5) * self.size;
                    let flow = Sample::world(self.currents.n, self.currents.size, wx, wz);
                    let bx = x as f64 - flow.read(&self.currents.grids[0]) * scale / 60.0;
                    let by = y as f64 - flow.read(&self.currents.grids[1]) * scale / 60.0;
                    let sample = Sample::new(n, bx, by);
                    self.grids[3][k] = sample.read(&self.grids[0]) as f32;
                    self.grids[4][k] = sample.read(&self.grids[1]) as f32;
                }
            }
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let k = y * n + x;
                    let h = &self.grids[3];
                    let p = &self.grids[4];
                    let lap = f64::from(h[k - 1])
                        + f64::from(h[k + 1])
                        + f64::from(h[k - n])
                        + f64::from(h[k + n])
                        - 4.0 * f64::from(h[k]);
                    let edge = x.min(y).min(n - 1 - x).min(n - 1 - y);
                    let absorb = if edge < 10 {
                        0.88 + 0.012 * edge as f64
                    } else {
                        0.9995
                    };
                    self.grids[2][k] = ((f64::from(h[k])
                        + (f64::from(h[k]) - f64::from(p[k])) * 0.988
                        + 0.23 * (1.0 + 0.08 * (f64::from(h[k]) * 4.0).tanh()) * lap)
                        * absorb) as f32;
                }
            }
            let (first, last) = self.grids.split_at_mut(3);
            first[1].copy_from_slice(&last[0]);
            self.grids.swap(0, 2);
        }
        steps > 0
    }
    pub fn sample(&self, x: f64, z: f64) -> f64 {
        Sample::world(self.n, self.size, x, z).read(&self.grids[0])
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct SpringState {
    pub x: f64,
    pub v: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct SpringStep {
    pub x: f64,
    pub r: f64,
    pub decay: f64,
}
impl SpringStep {
    pub fn new(state: SpringState, target: f64, dt: f64, omega: f64) -> Self {
        let e = state.x - target;
        let r = state.v + omega * e;
        let decay = (-omega * dt).exp();
        Self {
            x: target + (e + r * dt) * decay,
            r,
            decay,
        }
    }
    pub fn velocity(self, previous: f64, dt: f64, omega: f64) -> f64 {
        (previous - omega * self.r * dt) * self.decay
    }
}
pub fn spring(state: &mut SpringState, target: f64, dt: f64, omega: f64) -> f64 {
    let next = SpringStep::new(*state, target, dt, omega);
    state.x = next.x;
    state.v = next.velocity(state.v, dt, omega);
    state.x
}
#[derive(Clone, Copy, Debug)]
pub struct TurnStep {
    pub distance: f64,
    pub velocity: f64,
}
impl TurnStep {
    pub fn new(velocity: f64, rate: f64, dt: f64, damping: f64) -> Self {
        let dt = max(0.0, min(dt, 0.05));
        let rate = max(-0.12, min(0.12, rate));
        let decay = (-damping * dt).exp();
        let difference = velocity - rate;
        Self {
            distance: rate * dt + difference * (1.0 - decay) / damping,
            velocity: rate + difference * decay,
        }
    }
}
pub fn drift_turn(state: &mut SpringState, rate: f64, dt: f64, damping: f64) -> f64 {
    let next = TurnStep::new(state.v, rate, dt, damping);
    state.x += next.distance;
    state.v = next.velocity;
    state.x
}
