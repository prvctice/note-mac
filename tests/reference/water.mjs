/* Shared water: extracted unchanged from Pool. World-space currents and waves; no renderer or scene dependencies. */
// The original fluid stages, in world coordinates: advection, pressure projection,
// and drag momentum. A coarse grid keeps this independent of display resolution.
function sampleGrid(a, n, x, y) {
    x = Math.max(0, Math.min(n - 1.001, x));
    y = Math.max(0, Math.min(n - 1.001, y));
    const i = Math.floor(x), j = Math.floor(y), u = x - i, v = y - j, k = j * n;
    return (a[k + i] * (1 - u) + a[k + i + 1] * u) * (1 - v) + (a[k + n + i] * (1 - u) + a[k + n + i + 1] * u) * v;
}
class Currents {
    constructor(size, n = 56) { this.size = size; this.n = n; for (const key of ['x', 'z', 'nextX', 'nextZ', 'pressure', 'nextPressure', 'divergence'])
        this[key] = new Float32Array(n * n); }
    push(x, z, dx, dz, radius = .5) {
        const n = this.n, cx = (x / this.size + .5) * (n - 1), cy = (z / this.size + .5) * (n - 1), r = radius / this.size * (n - 1);
        for (let j = Math.max(1, Math.floor(cy - 3 * r)); j < Math.min(n - 1, cy + 3 * r); j++)
            for (let i = Math.max(1, Math.floor(cx - 3 * r)); i < Math.min(n - 1, cx + 3 * r); i++) {
                const w = Math.exp(-((i - cx) ** 2 + (j - cy) ** 2) / (r * r)), k = j * n + i;
                this.x[k] = Math.max(-2, Math.min(2, this.x[k] + dx * w));
                this.z[k] = Math.max(-2, Math.min(2, this.z[k] + dz * w));
            }
    }
    step(dt) {
        const { n, size, x, z, nextX: u, nextZ: v, divergence: d } = this, scale = (n - 1) / size;
        for (let j = 1; j < n - 1; j++)
            for (let i = 1; i < n - 1; i++) {
                const k = j * n + i, bx = i - x[k] * dt * scale, by = j - z[k] * dt * scale;
                u[k] = sampleGrid(x, n, bx, by) * Math.exp(-dt * .65);
                v[k] = sampleGrid(z, n, bx, by) * Math.exp(-dt * .65);
            }
        for (let j = 1; j < n - 1; j++)
            for (let i = 1; i < n - 1; i++) {
                const k = j * n + i;
                d[k] = .5 * (u[k + 1] - u[k - 1] + v[k + n] - v[k - n]);
            }
        this.pressure.fill(0);
        this.nextPressure.fill(0);
        for (let pass = 0; pass < 14; pass++) {
            const p = this.pressure, q = this.nextPressure;
            for (let j = 1; j < n - 1; j++)
                for (let i = 1; i < n - 1; i++) {
                    const k = j * n + i;
                    q[k] = (p[k - 1] + p[k + 1] + p[k - n] + p[k + n] - d[k]) * .25;
                }
            this.pressure = q;
            this.nextPressure = p;
        }
        const p = this.pressure;
        for (let j = 1; j < n - 1; j++)
            for (let i = 1; i < n - 1; i++) {
                const k = j * n + i, edge = Math.min(i, j, n - 1 - i, n - 1 - j), fade = Math.min(1, edge / 4);
                x[k] = (u[k] - .5 * (p[k + 1] - p[k - 1])) * fade;
                z[k] = (v[k] - .5 * (p[k + n] - p[k - n])) * fade;
            }
    }
    sampleX(x, z) { return sampleGrid(this.x, this.n, (x / this.size + .5) * (this.n - 1), (z / this.size + .5) * (this.n - 1)); }
    sampleZ(x, z) { return sampleGrid(this.z, this.n, (x / this.size + .5) * (this.n - 1), (z / this.size + .5) * (this.n - 1)); }
}
// Coupled height field: one physical surface shared by optics and buoyancy.
class Waves {
    constructor(n = 160, size = 14) { this.n = n; this.size = size; this.height = new Float32Array(n * n); this.previous = new Float32Array(n * n); this.next = new Float32Array(n * n); this.accumulator = 0; this.currents = new Currents(size); this.advected = new Float32Array(n * n); this.advectedPrevious = new Float32Array(n * n); }
    impulse(x, z, strength = .05, radius = .12) {
        const { n, size, height } = this;
        let cx = (x / size + .5) * (n - 1), cy = (z / size + .5) * (n - 1), r = radius / size * n;
        for (let j = Math.max(1, Math.floor(cy - r * 3)); j < Math.min(n - 1, cy + r * 3); j++)
            for (let i = Math.max(1, Math.floor(cx - r * 3)); i < Math.min(n - 1, cx + r * 3); i++) {
                let d = ((i - cx) ** 2 + (j - cy) ** 2) / (r * r);
                height[j * n + i] += strength * (1 - d * .35) * Math.exp(-d);
            }
    }
    stir(x, z, dx, dz) { this.currents.push(x, z, dx * 5, dz * 5); }
    step(dt) {
        this.accumulator += Math.min(dt, .05);
        let steps = 0;
        while (this.accumulator >= 1 / 60 && steps++ < 3) {
            this.accumulator -= 1 / 60;
            const { n, height, previous, next: o } = this;
            this.currents.step(1 / 60);
            const h = this.advected, p = this.advectedPrevious, flow = this.currents, scale = (n - 1) / this.size;
            // Advect both time levels together, preserving the wave's momentum.
            for (let y = 1; y < n - 1; y++)
                for (let x = 1; x < n - 1; x++) {
                    const k = y * n + x, wx = (x / (n - 1) - .5) * this.size, wz = (y / (n - 1) - .5) * this.size;
                    const bx = x - flow.sampleX(wx, wz) * scale / 60, by = y - flow.sampleZ(wx, wz) * scale / 60;
                    h[k] = sampleGrid(height, n, bx, by);
                    p[k] = sampleGrid(previous, n, bx, by);
                }
            for (let y = 1; y < n - 1; y++)
                for (let x = 1; x < n - 1; x++) {
                    let k = y * n + x, lap = h[k - 1] + h[k + 1] + h[k - n] + h[k + n] - 4 * h[k], edge = Math.min(x, y, n - 1 - x, n - 1 - y);
                    let absorb = edge < 10 ? .88 + .012 * edge : .9995;
                    o[k] = (h[k] + (h[k] - p[k]) * .988 + .23 * (1 + .08 * Math.tanh(h[k] * 4)) * lap) * absorb;
                }
            previous.set(h);
            this.height = o;
            this.next = height;
        }
        return steps > 0;
    }
    sample(x, z) { let u = Math.max(0, Math.min(this.n - 1.001, (x / this.size + .5) * (this.n - 1))), v = Math.max(0, Math.min(this.n - 1.001, (z / this.size + .5) * (this.n - 1))); let i = Math.floor(u), j = Math.floor(v), a = u - i, b = v - j, h = this.height, n = this.n; return (h[j * n + i] * (1 - a) + h[j * n + i + 1] * a) * (1 - b) + (h[(j + 1) * n + i] * (1 - a) + h[(j + 1) * n + i + 1] * a) * b; }
}
function spring(p, target, dt, omega = 4) { const e = p.x - target, r = p.v + omega * e, d = Math.exp(-omega * dt); p.x = target + (e + r * dt) * d; p.v = (p.v - omega * r * dt) * d; return p.x; }
// Integrate angular momentum without heading targets or angle-wrap discontinuities.
function driftTurn(state, rate, dt, damping = .7) {
    dt = Math.max(0, Math.min(dt, .05));
    rate = Math.max(-.12, Math.min(.12, rate));
    const decay = Math.exp(-damping * dt), difference = state.v - rate;
    state.x += rate * dt + difference * (1 - decay) / damping;
    state.v = rate + difference * decay;
    return state.x;
}
const api = { Currents, sampleGrid, Waves, spring, driftTurn };
export const NoteWater = api;
