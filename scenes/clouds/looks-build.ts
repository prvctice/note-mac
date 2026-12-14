/* Cumulus looks: the fine-dot material, built on the CPU for still look studies (looks.html).

   A cloud is a Body: a union of puffs (spheres heaped as cauliflower billows), optionally cut by a ragged flat base,
   with a little value-noise lumpiness. Its signed field f (positive inside) is sampled on the cloud's own tilted
   lattice, the way a voxel scan is: the outer lattice layer is kept densely but patchily, the next one or two thinly,
   so one body of dots is seen through to the faces behind it. A few strays fray just outside.

   Pitch: every body (or every distance band of a big layer) gets a lattice pitch from its distance to the camera, so
   on screen every dot is small (the renderer also clamps each dot between 0.12 % and 0.39 % of the frame width).

   Colour: each dot is lit by the sun through its own body (a short occlusion march), its facing, its height and its
   puff, then given one of the body's two or three rest colours by dithered choice, with per-dot grain: each dot its
   own slightly different colour, no smooth ramp.

   A note is a Light inside one body: the dots of that body glow in the note's hue, brightest at the light and falling
   off through the body's optical depth; dots between the camera and the light take little of it and are darkened, so
   they stand as silhouettes against the lit dots behind; dots near the light are pushed outward.

   Deterministic: mulberry32 from the seed, nothing else. */
import {mulberry32, type Random} from '../gl/random.js';
import type {RGB} from './palettes.js';

export type V3 = [number, number, number];

/* ---- noise ---- */
function h3(x: number, y: number, z: number, s: number): number {
  let h = Math.imul(x, 0x8da6b343) ^ Math.imul(y, 0xd8163841) ^ Math.imul(z, 0xcb1ab31f) ^ Math.imul(s, 0x165667b1);
  h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
  h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
  h ^= h >>> 15;
  return (h >>> 0) / 2147483648 - 1;
}
function vnoise(x: number, y: number, z: number, s: number): number {
  const xi = Math.floor(x), yi = Math.floor(y), zi = Math.floor(z);
  const xf = x - xi, yf = y - yi, zf = z - zi;
  const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf), w = zf * zf * (3 - 2 * zf);
  const a = h3(xi, yi, zi, s), b = h3(xi + 1, yi, zi, s), c = h3(xi, yi + 1, zi, s), d = h3(xi + 1, yi + 1, zi, s);
  const e = h3(xi, yi, zi + 1, s), f = h3(xi + 1, yi, zi + 1, s), g = h3(xi, yi + 1, zi + 1, s), k = h3(xi + 1, yi + 1, zi + 1, s);
  const l1 = a + (b - a) * u, l2 = c + (d - c) * u, l3 = e + (f - e) * u, l4 = g + (k - g) * u;
  const m1 = l1 + (l2 - l1) * v, m2 = l3 + (l4 - l3) * v;
  return m1 + (m2 - m1) * w;
}
export function fbm(x: number, y: number, z: number, s: number, octaves = 3): number {
  let a = 1, f = 1, t = 0, n = 0;
  for (let o = 0; o < octaves; o++) { t += a * vnoise(x * f, y * f, z * f, s + o * 101); n += a; a *= 0.5; f *= 2.03; }
  return t / n;
}

/* ---- bodies ---- */
export interface Puff { x: number; y: number; z: number; r: number; tone: number }
export interface Rules {
  /** Keep probability of the outermost lattice layer, of the inner layers, and of the halo just outside. */
  shell: number; inner: number; halo: number;
  /** Inner layers kept down to this many lattice steps under the surface. */
  innerDepth: number;
  /** Patchiness: thin places and holes, at this world scale, this strong (0 none .. 1 lacy). */
  patchScale: number; patchAmt: number;
  /** Share of shell dots that throw a stray a little way out. */
  strays: number;
  /** Keep only faces turned toward the camera (a sheet seen from one side). */
  frontOnly?: boolean;
}
export const DEFAULT_RULES: Rules = {shell: 0.85, inner: 0.3, halo: 0.05, innerDepth: 2.6, patchScale: 6, patchAmt: 0.5, strays: 0.01};

export class Body {
  puffs: Puff[] = [];
  cell = 1;
  /** Grid cell as a share of the largest puff (bigger: fewer entries for many small puffs). */
  cellFrac = 0.6;
  private map = new Map<number, number[]>();
  baseY = -1e9; baseRag = 0;
  noiseAmp = 0; noiseScale = 4;
  seed = 1;
  /** Rest colours, shadow to light (2 or 3). */
  palette: RGB[] = [];
  /** Light offset and contrast of the rest light; overall brightness. */
  bias = 0; contrast = 1; dim = 1;
  /** Toward the light that sets the rest colours. */
  sun: V3 = norm([0.3, 0.8, 0.5]);
  /** Lattice pitch on screen, reference px at 2880 wide; dot size as a share of the pitch. */
  pitchPx = 7; fill = 0.8;
  rules: Rules = {...DEFAULT_RULES};
  /** Flat poster inks, shadow to light (ink looks): each dot takes exactly one, chosen by dithered light; no grain,
      no dimming, no strays. Unset for the first sheet's looks, which keep their graded colour. */
  inks?: RGB[];
  /** Width of the stippled mix between neighbouring inks, as a share of the step (1: the whole step is a mix). */
  inkBand = 0.6;
  /** Ink looks: world scale of a broad tone field (whole regions of a cloud leaning to its light or its shadow ink). */
  toneScale = 0;
  /** Ink looks: past `thin[0]` world units from the camera the dots thin out, down to `thin[2]` of them at `thin[1]`. */
  thin?: [number, number, number];
  /** Lattice tilt (radians about x and z) and turn (about y). */
  tilt: V3 = [0.18, 0.15, 0.4];
  minY = 0; maxY = 1;
  /** Size of the body (for shadow reach). */
  scale = 10;
  last = -1; lastBase = false;
  constructor(init: Partial<Body> = {}) { Object.assign(this, init); }

  index(): void {
    let m = 0, y0 = 1e9, y1 = -1e9;
    for (const p of this.puffs) { m = Math.max(m, p.r); y0 = Math.min(y0, p.y - p.r); y1 = Math.max(y1, p.y + p.r); }
    this.minY = Math.max(y0, this.baseY); this.maxY = y1;
    this.scale = Math.max(1e-3, y1 - this.minY);
    const c = this.cell = Math.max(1e-3, m * this.cellFrac);
    this.map.clear();
    this.puffs.forEach((p, i) => {
      const pad = p.r + c;
      const ax = Math.floor((p.x - pad) / c), bx = Math.floor((p.x + pad) / c);
      const ay = Math.floor((p.y - pad) / c), by = Math.floor((p.y + pad) / c);
      const az = Math.floor((p.z - pad) / c), bz = Math.floor((p.z + pad) / c);
      for (let ix = ax; ix <= bx; ix++) for (let iy = ay; iy <= by; iy++) for (let iz = az; iz <= bz; iz++) {
        const k = key(ix, iy, iz);
        const l = this.map.get(k);
        if (l) l.push(i); else this.map.set(k, [i]);
      }
    });
  }
  /** Signed distance to the union of puffs (positive inside), down to −cell. */
  sdu(x: number, y: number, z: number): number {
    const c = this.cell, list = this.map.get(key(Math.floor(x / c), Math.floor(y / c), Math.floor(z / c)));
    if (!list) { this.last = -1; return -c; }
    let best = -1e9, bi = -1;
    for (let n = 0; n < list.length; n++) {
      const p = this.puffs[list[n]], dx = x - p.x, dy = y - p.y, dz = z - p.z;
      const d = p.r - Math.sqrt(dx * dx + dy * dy + dz * dz);
      if (d > best) { best = d; bi = list[n]; }
    }
    this.last = bi;
    return Math.max(best, -c);
  }
  /** The field: the union, its lumpiness, the base cut. */
  f(x: number, y: number, z: number): number {
    let d = this.sdu(x, y, z);
    this.lastBase = false;
    if (this.noiseAmp) { const s = 1 / this.noiseScale; d += this.noiseAmp * fbm(x * s, y * s, z * s, this.seed, 2); }
    if (this.baseY > -1e8) {
      const b = y - this.baseY - this.baseRag * fbm(x * 0.07, 0.5, z * 0.07, this.seed + 7, 2);
      if (b < d) { d = b; this.lastBase = true; }
    }
    return d;
  }
  /** Lipschitz bound of f (for skipping empty space safely). */
  lip(): number { return 1 + (this.noiseAmp ? 2.5 * this.noiseAmp / this.noiseScale : 0) + (this.baseRag ? 0.3 * this.baseRag : 0); }
  bounds(): {lo: V3; hi: V3} {
    const lo: V3 = [1e9, 1e9, 1e9], hi: V3 = [-1e9, -1e9, -1e9];
    for (const p of this.puffs) for (let a = 0; a < 3; a++) { const c = a === 0 ? p.x : a === 1 ? p.y : p.z; lo[a] = Math.min(lo[a], c - p.r); hi[a] = Math.max(hi[a], c + p.r); }
    const pad = this.cell * 0.5 + 0.5;
    for (let a = 0; a < 3; a++) { lo[a] -= pad; hi[a] += pad; }
    lo[1] = Math.max(lo[1], this.baseY - 2 - this.baseRag);
    return {lo, hi};
  }
}
const key = (ix: number, iy: number, iz: number): number => ((ix + 4096) * 8192 + (iy + 4096)) * 8192 + (iz + 4096);
export function norm(v: number[]): V3 { const l = Math.hypot(v[0], v[1], v[2]) || 1; return [v[0] / l, v[1] / l, v[2] / l]; }

/* ---- shapes ---- */
export interface HeapOptions {
  x: number; y: number; z: number;
  /** Width (x), height above the base, depth (z) of the body. */
  w: number; h: number; d: number;
  /** Towers rising out of the body (count, height as a share of h). */
  towers?: number;
  /** Billow generations, children per puff, and how much they climb (0 any way .. 1 up). */
  gens?: number; kids?: number; up?: number;
  /** Smallest billow radius. */
  minR?: number;
  /** Flat base (default true). */
  flat?: boolean;
  /** Squash: >1 flattens the billows vertically (a deck), <1 lifts. */
  squash?: number;
}
/** Cumulus: core lobes along x, towers, then billows heaped on billows (cauliflower). */
export function heap(rand: Random, o: HeapOptions): Puff[] {
  const ps: Puff[] = [], flat = o.flat ?? true;
  // Core lobes along x, overlapping (never a row of separate balls), smaller toward the ends.
  const r0 = Math.min(o.d * 0.5, o.h * 0.55);
  const span = Math.max(0, o.w / 2 - r0 * 0.8);
  const n = Math.max(1, Math.ceil(2 * span / (r0 * 0.55)) + 1);
  for (let k = 0; k < n; k++) {
    const u = n === 1 ? 0 : k / (n - 1) * 2 - 1;
    const r = r0 * rand.range(0.88, 1.08) * (1 - 0.22 * Math.abs(u));
    ps.push({x: o.x + u * span, y: o.y + (flat ? r * 0.55 : 0), z: o.z + rand.range(-0.15, 0.15) * o.d, r, tone: rand()});
  }
  const towers = o.towers ?? 0;
  for (let t = 0; t < towers; t++) {
    const x = o.x + rand.range(-0.28, 0.28) * o.w, z = o.z + rand.range(-0.15, 0.15) * o.d;
    const top = o.y + o.h * (t === 0 ? 1 : rand.range(0.55, 0.8));
    let r = Math.min(o.d * 0.42, o.w * 0.22), y = o.y + r * 0.8;
    while (y + r * 0.6 < top) {
      ps.push({x: x + rand.range(-0.12, 0.12) * r, y, z: z + rand.range(-0.1, 0.1) * r, r, tone: rand()});
      y += r * 0.75; r *= 0.93;
    }
  }
  let gen = ps.slice();
  const gens = o.gens ?? 3, up = o.up ?? 0.55, minR = o.minR ?? 0, squash = o.squash ?? 1;
  for (let g = 1; g <= gens; g++) {
    const next: Puff[] = [];
    const kids = (o.kids ?? 4) + (g === 1 ? 5 : 0);
    // The first generation covers the core lobes all round (no smooth walls); later ones climb.
    const upG = g === 1 ? up * 0.4 : up;
    for (const p of gen) for (let k = 0; k < kids; k++) {
      let dx = rand() * 2 - 1, dy = rand() * 2 - 1, dz = rand() * 2 - 1;
      const l = Math.hypot(dx, dy, dz) || 1; dx /= l; dy /= l; dz /= l;
      dy = dy * (1 - upG) + Math.abs(dy) * upG + upG * 0.35;
      const nn = norm([dx, dy / squash, dz]);
      const r = p.r * rand.range(0.42, 0.62);
      if (r < minR) continue;
      const s = p.r * rand.range(0.72, 0.95);
      const c = {x: p.x + nn[0] * s, y: p.y + nn[1] * s, z: p.z + nn[2] * s, r, tone: rand()};
      if (flat && c.y - r * 0.2 < o.y) continue;
      next.push(c);
    }
    // Not push(...next): a big generation overflows the call stack (tens of thousands of arguments).
    for (const q of next) ps.push(q);
    gen = next;
  }
  return ps;
}

/** Heaps billows onto existing puffs: `gens` generations of `kids` each, climbing (up > 0) or hanging (up < 0). */
export function billow(rand: Random, roots: Puff[], o: {gens: number; kids: number; up: number; ratio?: [number, number]}): Puff[] {
  const out: Puff[] = [];
  let gen = roots;
  const [r0, r1] = o.ratio ?? [0.38, 0.55];
  for (let g = 0; g < o.gens; g++) {
    const next: Puff[] = [];
    const kids = Math.max(1, o.kids - g);
    for (const p of gen) for (let k = 0; k < kids; k++) {
      let dx = rand() * 2 - 1, dy = rand() * 2 - 1, dz = rand() * 2 - 1;
      const l = Math.hypot(dx, dy, dz) || 1; dx /= l; dy /= l; dz /= l;
      const u = Math.abs(o.up), sg = Math.sign(o.up) || 1;
      dy = dy * (1 - u) + sg * (Math.abs(dy) * u + u * 0.3);
      const nn = norm([dx, dy, dz]);
      const r = p.r * rand.range(r0, r1), sp = p.r * rand.range(0.7, 0.92);
      next.push({x: p.x + nn[0] * sp, y: p.y + nn[1] * sp, z: p.z + nn[2] * sp, r, tone: rand()});
    }
    for (const q of next) out.push(q);
    gen = next;
  }
  return out;
}

/** A light just inside the face of a body that the camera sees at `aim`: march the camera's ray to the surface, then
    `depth` world units on. Falls back to the nearest puff if the ray misses. */
export function lightAt(body: Body, cam: {pos: V3}, aim: V3, depth: number): V3 {
  const d = norm([aim[0] - cam.pos[0], aim[1] - cam.pos[1], aim[2] - cam.pos[2]]);
  const far = Math.hypot(aim[0] - cam.pos[0], aim[1] - cam.pos[1], aim[2] - cam.pos[2]) * 2;
  const step = Math.max(0.05, body.cell * 0.05);
  for (let t = 0; t < far; t += step) {
    const x = cam.pos[0] + d[0] * t, y = cam.pos[1] + d[1] * t, z = cam.pos[2] + d[2] * t;
    if (body.f(x, y, z) > 0) return [x + d[0] * depth, y + d[1] * depth, z + d[2] * depth];
  }
  return insidePoint(body, aim, 0.5);
}

/* ---- the sampler ---- */
export interface Camera { pos: V3; fwd: V3; right: V3; up: V3; fovY: number; aspect: number }
export function camera(pos: V3, target: V3, fovYDeg: number, aspect = 16 / 9, roll = 0): Camera {
  const fwd = norm([target[0] - pos[0], target[1] - pos[1], target[2] - pos[2]]);
  // right = fwd × (0, 1, 0); up = right × fwd.
  let right = norm([-fwd[2], 0, fwd[0]]);
  let up = norm([right[1] * fwd[2] - right[2] * fwd[1], right[2] * fwd[0] - right[0] * fwd[2], right[0] * fwd[1] - right[1] * fwd[0]]);
  if (roll) {
    const c = Math.cos(roll), s = Math.sin(roll);
    const r2: V3 = [right[0] * c + up[0] * s, right[1] * c + up[1] * s, right[2] * c + up[2] * s];
    up = [up[0] * c - right[0] * s, up[1] * c - right[1] * s, up[2] * c - right[2] * s];
    right = r2;
  }
  return {pos, fwd, right, up, fovY: fovYDeg * Math.PI / 180, aspect};
}
/** Reference focal length in px for a 2880×1620 frame. */
export const refFocal = (cam: Camera): number => 810 / Math.tan(cam.fovY / 2);

/** Interleaved dots: x, y, z, size, r, g, b, body. */
export class Dots {
  f = new Float32Array(8 * 65536);
  n = 0;
  push(x: number, y: number, z: number, s: number, r: number, g: number, b: number, body: number): void {
    if ((this.n + 1) * 8 > this.f.length) { const g2 = new Float32Array(this.f.length * 2); g2.set(this.f); this.f = g2; }
    const o = this.n * 8, f = this.f;
    f[o] = x; f[o + 1] = y; f[o + 2] = z; f[o + 3] = s; f[o + 4] = r; f[o + 5] = g; f[o + 6] = b; f[o + 7] = body;
    this.n++;
  }
}

function rotation(t: V3): number[] {
  const [a, b, c] = t;
  const ca = Math.cos(a), sa = Math.sin(a), cb = Math.cos(b), sb = Math.sin(b), cc = Math.cos(c), sc = Math.sin(c);
  const Rx = [1, 0, 0, 0, ca, -sa, 0, sa, ca], Rz = [cb, -sb, 0, sb, cb, 0, 0, 0, 1], Ry = [cc, 0, sc, 0, 1, 0, -sc, 0, cc];
  const mul = (A: number[], B: number[]): number[] => { const M = new Array(9).fill(0); for (let r = 0; r < 3; r++) for (let q = 0; q < 3; q++) for (let k = 0; k < 3; k++) M[r * 3 + q] += A[r * 3 + k] * B[k * 3 + q]; return M; };
  return mul(Ry, mul(Rx, Rz));
}

/** Pick one of the rest colours for a light value, dithered between neighbours, with per-dot grain. */
function restColour(pal: RGB[], L: number, rand: Random, out: number[]): void {
  const t = Math.min(0.999, Math.max(0, L)) * (pal.length - 1);
  const i = Math.floor(t), fr = t - i;
  const q = Math.min(1, Math.max(0, (fr - 0.25) / 0.5)), sm = q * q * (3 - 2 * q);
  const c = rand() < sm ? pal[Math.min(pal.length - 1, i + 1)] : pal[i];
  // Grain: value ±9 %, each channel ±3 %, and a slight pull toward the other neighbour.
  const o = pal[rand() < sm ? i : Math.min(pal.length - 1, i + 1)];
  const mix = rand() * 0.15, v = 1 + (rand() - 0.5) * 0.18;
  for (let k = 0; k < 3; k++) out[k] = (c[k] * (1 - mix) + o[k] * mix) * v * (1 + (rand() - 0.5) * 0.06);
}

/** One flat ink for a light value: the two neighbouring inks mixed dot by dot in proportion (a stipple), nothing else. */
function inkPick(inks: RGB[], L: number, band: number, rand: Random, out: number[], rec?: InkRecord): void {
  const u = rand(), c = inks[inkIndex(inks.length, L, band, u)];
  out[0] = c[0]; out[1] = c[1]; out[2] = c[2];
  if (rec) { rec.L.push(L); rec.u.push(u); }
}
/** Which of `n` inks (shadow to light) a dot takes for light L and its dither draw u (the live scene recolours with this). */
export function inkIndex(n: number, L: number, band: number, u: number): number {
  const t = Math.min(0.999, Math.max(0, L)) * (n - 1);
  const i = Math.floor(t), q = Math.min(1, Math.max(0, (t - i - 0.5) / band + 0.5));
  return u < q ? Math.min(n - 1, i + 1) : i;
}
/** Optional record of each ink dot's light and dither draw, in push order (ink looks only). */
export interface InkRecord { L: number[]; u: number[] }

export interface SampleStats { bands: number; coarse: number; fine: number }

/** Samples one body into dots: a single lattice, or bands of pitch by distance for a body that runs away in depth. */
export function sampleBody(body: Body, index: number, cam: Camera, out: Dots, seed: number, stats: SampleStats, rec?: InkRecord): void {
  const rand = mulberry32(seed * 7919 + index * 104729 + 13);
  const F = refFocal(cam), {lo, hi} = body.bounds();
  // Distance range of the box from the camera.
  let dmin = 1e9, dmax = 0;
  for (const x of [lo[0], hi[0]]) for (const y of [lo[1], hi[1]]) for (const z of [lo[2], hi[2]]) dmax = Math.max(dmax, Math.hypot(x - cam.pos[0], y - cam.pos[1], z - cam.pos[2]));
  {
    const cx = Math.min(hi[0], Math.max(lo[0], cam.pos[0])), cy = Math.min(hi[1], Math.max(lo[1], cam.pos[1])), cz = Math.min(hi[2], Math.max(lo[2], cam.pos[2]));
    dmin = Math.max(4, Math.hypot(cx - cam.pos[0], cy - cam.pos[1], cz - cam.pos[2]));
  }
  const RATIO = 1.45;
  const bands: [number, number][] = [];
  if (dmax / dmin < RATIO * 1.15) bands.push([0, 1e9]);
  else for (let a = dmin; a < dmax; a *= RATIO) bands.push([a, a * RATIO]);
  const R = rotation(body.tilt);
  const tanY = Math.tan(cam.fovY / 2), tanX = tanY * cam.aspect;
  const lip = body.lip(), rules = body.rules, sun = body.sun;
  const col = [0, 0, 0];
  stats.bands += bands.length;
  bands.forEach(([b0, b1], bi) => {
    const single = b1 > 1e8;
    const dRef = single ? Math.hypot((lo[0] + hi[0]) / 2 - cam.pos[0], (lo[1] + hi[1]) / 2 - cam.pos[1], (lo[2] + hi[2]) / 2 - cam.pos[2]) : Math.sqrt(b0 * b1);
    const h = dRef * body.pitchPx / F;
    const soft = 0.12;
    const lo2: V3 = [...lo], hi2: V3 = [...hi];
    if (!single) for (let a = 0; a < 3; a++) { lo2[a] = Math.max(lo2[a], cam.pos[a] - b1 * (1 + soft)); hi2[a] = Math.min(hi2[a], cam.pos[a] + b1 * (1 + soft)); }
    if (lo2[0] >= hi2[0] || lo2[1] >= hi2[1] || lo2[2] >= hi2[2]) return;
    // Lattice-space box (u = Rᵀ p).
    let u0 = 1e9, u1 = -1e9, v0 = 1e9, v1 = -1e9, w0 = 1e9, w1 = -1e9;
    for (const x of [lo2[0], hi2[0]]) for (const y of [lo2[1], hi2[1]]) for (const z of [lo2[2], hi2[2]]) {
      const u = R[0] * x + R[3] * y + R[6] * z, v = R[1] * x + R[4] * y + R[7] * z, w = R[2] * x + R[5] * y + R[8] * z;
      u0 = Math.min(u0, u); u1 = Math.max(u1, u); v0 = Math.min(v0, v); v1 = Math.max(v1, v); w0 = Math.min(w0, w); w1 = Math.max(w1, w);
    }
    const B = 4, H = B * h;
    const i0 = Math.floor(u0 / H), i1 = Math.ceil(u1 / H), j0 = Math.floor(v0 / H), j1 = Math.ceil(v1 / H), k0 = Math.floor(w0 / H), k1 = Math.ceil(w1 / H);
    const cellR = H * 0.87 * lip;
    const inMax = rules.innerDepth * h, outMax = 3 * h;
    const world = (u: number, v: number, w: number, o: number[]): void => { o[0] = R[0] * u + R[1] * v + R[2] * w; o[1] = R[3] * u + R[4] * v + R[5] * w; o[2] = R[6] * u + R[7] * v + R[8] * w; };
    const p = [0, 0, 0];
    const bandW = (d: number): number => {
      if (single) return 1;
      const t = Math.log(d / b0) / Math.log(RATIO); // 0..1 inside the band
      const s = soft / Math.log(RATIO) * 0.9;
      if (bi > 0 && t < s) return t < -s ? 0 : 0.5 + 0.5 * t / s;
      if (bi < bands.length - 1 && t > 1 - s) return t > 1 + s ? 0 : 0.5 - 0.5 * (t - 1) / s;
      if (t < (bi > 0 ? -s : -1e9) || t > (bi < bands.length - 1 ? 1 + s : 1e9)) return 0;
      return 1;
    };
    for (let ck = k0; ck < k1; ck++) for (let cj = j0; cj < j1; cj++) for (let ci = i0; ci < i1; ci++) {
      world((ci + 0.5) * H, (cj + 0.5) * H, (ck + 0.5) * H, p);
      // Outside the band, the frustum or the box: skip.
      const rx = p[0] - cam.pos[0], ry = p[1] - cam.pos[1], rz = p[2] - cam.pos[2];
      const dist = Math.sqrt(rx * rx + ry * ry + rz * rz), hc = H * 0.87;
      if (!single && (dist + hc < b0 / (1 + soft) || dist - hc > b1 * (1 + soft))) continue;
      const zc = rx * cam.fwd[0] + ry * cam.fwd[1] + rz * cam.fwd[2];
      if (zc < -hc) continue;
      const xc = rx * cam.right[0] + ry * cam.right[1] + rz * cam.right[2], yc = rx * cam.up[0] + ry * cam.up[1] + rz * cam.up[2];
      if (Math.abs(xc) > (zc + hc) * tanX * 1.04 + hc * 1.5 || Math.abs(yc) > (zc + hc) * tanY * 1.04 + hc * 1.5) continue;
      if (p[0] < lo2[0] - hc || p[0] > hi2[0] + hc || p[1] < lo2[1] - hc || p[1] > hi2[1] + hc || p[2] < lo2[2] - hc || p[2] > hi2[2] + hc) continue;
      stats.coarse++;
      const dc = body.f(p[0], p[1], p[2]);
      if (dc > inMax + cellR || dc < -outMax - cellR) continue;
      for (let kk = 0; kk < B; kk++) for (let jj = 0; jj < B; jj++) for (let ii = 0; ii < B; ii++) {
        const u = (ci * B + ii) * h, v = (cj * B + jj) * h, w = (ck * B + kk) * h;
        world(u, v, w, p);
        const x = p[0], y = p[1], z = p[2];
        stats.fine++;
        const d = body.f(x, y, z);
        if (d >= inMax || d <= -outMax) continue;
        const pi = body.last, isBase = body.lastBase;
        let prob: number, kind: number;
        if (d >= 0 && d < h) { prob = rules.shell; kind = 0; }
        else if (d >= h) { prob = rules.inner; kind = 1; }
        else { const q = 1 + d / outMax; prob = rules.halo * q * q; kind = 2; }
        const ps = rules.patchScale;
        const patch = fbm(x / ps, y / ps, z / ps, body.seed + 31, 3);
        const keep = Math.min(1, Math.max(0.04, 0.82 + rules.patchAmt * 2.4 * patch - 0.35 * rules.patchAmt));
        prob *= kind === 2 ? 0.5 + 0.5 * keep : keep;
        const dx = x - cam.pos[0], dy = y - cam.pos[1], dz = z - cam.pos[2], dd = Math.sqrt(dx * dx + dy * dy + dz * dz);
        prob *= bandW(dd);
        if (body.thin) { const q = Math.min(1, Math.max(0, (dd - body.thin[0]) / (body.thin[1] - body.thin[0]))); prob *= 1 - (1 - body.thin[2]) * q; }
        // Normal: away from the puff's centre, or down on the base.
        let nx = 0, ny = -1, nz = 0, pr = body.cell;
        if (pi >= 0) {
          const P = body.puffs[pi]; pr = P.r;
          if (!isBase) { const l = Math.hypot(x - P.x, y - P.y, z - P.z) || 1; nx = (x - P.x) / l; ny = (y - P.y) / l; nz = (z - P.z) / l; }
        }
        // Faces seen edge-on thin out, so outlines dissolve instead of ending on a hard rim.
        const graze = Math.abs(nx * dx + ny * dy + nz * dz) / (dd || 1), gq = Math.min(1, graze / 0.45);
        if (kind !== 2) prob *= 0.3 + 0.7 * gq * gq * (3 - 2 * gq);
        if (rand() >= prob) continue;
        if (rules.frontOnly && kind !== 2 && nx * dx + ny * dy + nz * dz > -0.1 * dd) continue;
        // Sun through the body.
        // Sun through the body: near (the puff's own scale) and far (the body's scale), so a small billow on the
        // shadow side of a big cloud stays in shadow.
        const S = Math.min(body.scale, 8 * pr);
        let occ = 0;
        for (const st of [0.5 * pr + h, 1.2 * pr + h, 0.25 * S + pr, 0.5 * S + pr]) if (body.sdu(x + sun[0] * st, y + sun[1] * st, z + sun[2] * st) > 0) occ++;
        const sunT = 1 - occ / 4 * 0.9;
        // Openness: a crevice between billows has other puffs just outside it.
        let cr = 0;
        for (const st of [0.45 * pr + h, 0.9 * pr + h]) if (body.sdu(x + nx * st, y + ny * st, z + nz * st) > 0) cr++;
        const open = 1 - cr * 0.4;
        const facing = nx * sun[0] + ny * sun[1] + nz * sun[2];
        const toCam = -(nx * dx + ny * dy + nz * dz) / (dd || 1);
        const ht = Math.min(1, Math.max(0, (y - body.minY) / Math.max(1e-3, body.maxY - body.minY)));
        const tone = pi >= 0 ? body.puffs[pi].tone : 0.5;
        let L = body.bias + 0.08 + 0.62 * sunT * Math.max(0, 0.15 + 0.85 * facing) + 0.12 * open - 0.06 + 0.14 * ht + 0.14 * (tone - 0.5)
          + 0.1 * fbm(x / (ps * 2.5), y / (ps * 2.5), z / (ps * 2.5), body.seed + 77, 2) - 0.25 * Math.max(0, -toCam);
        // Ink looks: the light alone picks the ink (no per-puff tone or noise), so form reads in coherent stipple.
        // A smooth tone: the billow's facing, the body's own shadow at its own scale, and height; then dithered.
        if (body.inks) {
          let far = 0;
          for (const st of [0.25 * S + pr, 0.5 * S + pr]) if (body.sdu(x + sun[0] * st, y + sun[1] * st, z + sun[2] * st) > 0) far++;
          const ts = body.toneScale;
          L = body.bias + 0.5 + 0.22 * facing + 0.25 * (0.5 - far / 2) + 0.25 * (ht - 0.5) - 0.2 * Math.max(0, -toCam)
            + (ts ? 0.45 * fbm(x / ts, y / ts, z / ts, body.seed + 503, 2) : 0);
        }
        if (kind === 1) L -= 0.15;
        L = 0.5 + (L - 0.5) * body.contrast;
        if (body.inks) {
          inkPick(body.inks, L, body.inkBand, rand, col, rec);
          out.push(x, y, z, h * body.fill, col[0], col[1], col[2], index);
          continue;
        }
        restColour(body.palette, L, rand, col);
        const dim = body.dim * (kind === 2 ? 0.8 : kind === 1 ? 0.85 : 1);
        const size = h * body.fill;
        out.push(x, y, z, size, col[0] * dim, col[1] * dim, col[2] * dim, index);
        // A stray: a little way out along the normal, back on the lattice.
        if (kind === 0 && rand() < rules.strays) {
          const push = (2 + -Math.log(1 - rand() * 0.99) * 3) * h;
          const sx = x + nx * push + (rand() - 0.5) * 3 * h, sy = y + ny * push * (ny < 0 ? 0.3 : 1) + (rand() - 0.5) * 3 * h, sz = z + nz * push + (rand() - 0.5) * 3 * h;
          const lu = Math.round((R[0] * sx + R[3] * sy + R[6] * sz) / h) * h, lv = Math.round((R[1] * sx + R[4] * sy + R[7] * sz) / h) * h, lw = Math.round((R[2] * sx + R[5] * sy + R[8] * sz) / h) * h;
          world(lu, lv, lw, p);
          const fade = 0.55 + 0.35 * Math.exp(-push / (6 * h));
          out.push(p[0], p[1], p[2], size, col[0] * dim * fade, col[1] * dim * fade, col[2] * dim * fade, index);
        }
      }
    }
  });
}

/* ---- notes ---- */
export interface Light {
  /** The body the light is inside (index), and where. */
  body: number; at: V3;
  hue: RGB;
  /** Fall-off radius (world), strength (1 = the core reaches full hue), push (share of the radius at the core). */
  r: number; s: number; push: number;
}
/** A point inside a body: the puff nearest to `near`, pulled toward its centre. */
export function insidePoint(body: Body, near: V3, depth = 0.6): V3 {
  let best = 1e18, bp: Puff | null = null;
  for (const p of body.puffs) { const d = (p.x - near[0]) ** 2 + (p.y - near[1]) ** 2 + (p.z - near[2]) ** 2 - (p.r * 2) ** 2; if (d < best) { best = d; bp = p; } }
  if (!bp) return near;
  return [bp.x + (near[0] - bp.x) * (1 - depth), bp.y + (near[1] - bp.y) * (1 - depth), bp.z + (near[2] - bp.z) * (1 - depth)];
}

/** Fog to black with distance, then every light into the dots of its body. Positions move last. */
export function finish(dots: Dots, bodies: Body[], lights: Light[], cam: Camera, fog: {start: number; len: number}): void {
  const f = dots.f, n = dots.n;
  const moves = new Float32Array(n * 3);
  for (let i = 0; i < n; i++) {
    const o = i * 8;
    const x = f[o], y = f[o + 1], z = f[o + 2];
    const dx = x - cam.pos[0], dy = y - cam.pos[1], dz = z - cam.pos[2], dist = Math.sqrt(dx * dx + dy * dy + dz * dz);
    const fogK = Math.exp(-Math.max(0, dist - fog.start) / fog.len);
    let r = f[o + 4], g = f[o + 5], b = f[o + 6];
    const bi = f[o + 7];
    let gr = 0, gg = 0, gb = 0, dark = 0, mx = 0, my = 0, mz = 0;
    for (const L of lights) {
      if (L.body !== bi) continue;
      const lx = x - L.at[0], ly = y - L.at[1], lz = z - L.at[2], d = Math.sqrt(lx * lx + ly * ly + lz * lz);
      // Lateral distance from the camera's line through the light, and depth relative to the light.
      const cx = L.at[0] - cam.pos[0], cy = L.at[1] - cam.pos[1], cz = L.at[2] - cam.pos[2], cl = Math.sqrt(cx * cx + cy * cy + cz * cz);
      const along = (lx * cx + ly * cy + lz * cz) / cl;
      const lat = Math.sqrt(Math.max(0, d * d - along * along));
      // In front of the light, near its line of sight: a silhouette.
      if (along < -0.3 * L.r) dark = Math.max(dark, Math.min(1, L.s) * Math.exp(-lat / (0.6 * L.r)) * Math.min(1, (-along - 0.3 * L.r) / (0.4 * L.r)) * 0.6);
      if (d > 4 * L.r) continue;
      // Optical depth through the body from the light to the dot.
      const body = bodies[L.body];
      let ins = 0;
      const steps = 7;
      for (let s = 1; s < steps; s++) { const t = s / steps; if (body.sdu(L.at[0] + lx * t, L.at[1] + ly * t, L.at[2] + lz * t) > 0) ins++; }
      const tau = ins / (steps - 1) * d / L.r;
      let I = L.s * Math.exp(-1.1 * d / L.r) * Math.exp(-0.5 * tau);
      // Dots between the camera and the light see its glow through the body only dimly: silhouettes.
      if (along < 0) I *= 0.3 + 0.7 * Math.exp(-(-along) / (0.35 * L.r));
      gr += L.hue[0] * I; gg += L.hue[1] * I; gb += L.hue[2] * I;
      const push = L.push * L.r * Math.exp(-((d / (0.8 * L.r)) ** 2));
      if (d > 1e-4) { mx += lx / d * push; my += ly / d * push; mz += lz / d * push; }
    }
    dark = Math.min(0.85, dark);
    const gsum = Math.max(gr, gg, gb);
    const keep = (1 - dark) * (1 - 0.85 * Math.min(1, gsum));
    r = r * keep + gr * 1.15; g = g * keep + gg * 1.15; b = b * keep + gb * 1.15;
    // Past full, the hue climbs a little toward white at the core.
    const over = Math.max(0, gsum - 1);
    if (over > 0) { const w = Math.min(0.35, over * 0.25); r += (1 - r) * w; g += (1 - g) * w; b += (1 - b) * w; }
    f[o + 4] = Math.min(1, r * fogK); f[o + 5] = Math.min(1, g * fogK); f[o + 6] = Math.min(1, b * fogK);
    moves[i * 3] = mx; moves[i * 3 + 1] = my; moves[i * 3 + 2] = mz;
  }
  for (let i = 0; i < n; i++) { const o = i * 8; f[o] += moves[i * 3]; f[o + 1] += moves[i * 3 + 1]; f[o + 2] += moves[i * 3 + 2]; }
}

/* ---- notes in flat inks ---- */
export interface InkNote {
  body: number; at: V3;
  /** Core ink, ring ink. */
  core: RGB; ring: RGB;
  /** Radius of the ring (world); the core is `coreK` of it. Push: share of the radius at the core. */
  r: number; coreK?: number; push: number;
  /** Dots more than this share of the radius on the camera's side of the note keep their rest inks. */
  front?: number;
}
/** Ink looks: every note swaps the dots of its body around a point inside it to its inks, in hard steps (core, ring),
    with a lumpy edge; dots on the camera's side of the note keep their rest inks and stand in front of it. Dots near
    the core are pushed outward. No light, no fog: colours stay exactly the inks. Returns the number of swapped dots. */
export function finishInk(dots: Dots, notes: InkNote[], cam: Camera, seed: number): number {
  const f = dots.f, n = dots.n, moves = new Float32Array(n * 3);
  let swapped = 0;
  for (let i = 0; i < n; i++) {
    const o = i * 8, x = f[o], y = f[o + 1], z = f[o + 2], bi = f[o + 7];
    let mx = 0, my = 0, mz = 0, best = 1e9, ink: RGB | null = null;
    notes.forEach((N, k) => {
      if (N.body !== bi) return;
      const lx = x - N.at[0], ly = y - N.at[1], lz = z - N.at[2], d = Math.sqrt(lx * lx + ly * ly + lz * lz);
      if (d > 2 * N.r) return;
      const cx = N.at[0] - cam.pos[0], cy = N.at[1] - cam.pos[1], cz = N.at[2] - cam.pos[2], cl = Math.hypot(cx, cy, cz);
      const along = (lx * cx + ly * cy + lz * cz) / cl;
      const push = N.push * N.r * Math.exp(-((d / (0.7 * N.r)) ** 2));
      if (d > 1e-4) { mx += lx / d * push; my += ly / d * push; mz += lz / d * push; }
      // A lumpy edge: the radius breathes with a little noise so the swap is a billow, not a ball.
      const s = 1 / (0.35 * N.r), lump = 1 + 0.35 * fbm(x * s, y * s, z * s, seed + 401 + k * 17, 2);
      const q = d / (N.r * lump);
      if (q > 1 || along < -(N.front ?? 0.3) * N.r) return;
      if (q < best) { best = q; ink = q < (N.coreK ?? 0.45) ? N.core : N.ring; }
    });
    if (ink) { const c = ink as RGB; f[o + 4] = c[0]; f[o + 5] = c[1]; f[o + 6] = c[2]; swapped++; }
    moves[i * 3] = mx; moves[i * 3 + 1] = my; moves[i * 3 + 2] = mz;
  }
  for (let i = 0; i < n; i++) { const o = i * 8; f[o] += moves[i * 3]; f[o + 1] += moves[i * 3 + 1]; f[o + 2] += moves[i * 3 + 2]; }
  return swapped;
}

/** Back to front (painter's order; the dots are opaque squares): returns positions+size and colours in draw order. */
export function pack(dots: Dots, cam: Camera): {pos: Float32Array; col: Uint8Array; count: number} {
  const n = Math.min(dots.n, (1 << 22) - 1), f = dots.f;
  const keys = new Float64Array(n);
  const near = 0.5, far = 5000, lr = Math.log(far / near);
  for (let i = 0; i < n; i++) {
    const o = i * 8;
    const z = (f[o] - cam.pos[0]) * cam.fwd[0] + (f[o + 1] - cam.pos[1]) * cam.fwd[1] + (f[o + 2] - cam.pos[2]) * cam.fwd[2];
    const q = Math.round((1 - Math.log(Math.min(far, Math.max(near, z)) / near) / lr) * 65535);
    keys[i] = q * 4194304 + i;
  }
  keys.sort();
  const pos = new Float32Array(n * 4), col = new Uint8Array(n * 4);
  for (let k = 0; k < n; k++) {
    const i = keys[k] % 4194304, o = i * 8;
    pos[k * 4] = f[o]; pos[k * 4 + 1] = f[o + 1]; pos[k * 4 + 2] = f[o + 2]; pos[k * 4 + 3] = f[o + 3];
    col[k * 4] = Math.round(Math.max(0, Math.min(1, f[o + 4])) * 255);
    col[k * 4 + 1] = Math.round(Math.max(0, Math.min(1, f[o + 5])) * 255);
    col[k * 4 + 2] = Math.round(Math.max(0, Math.min(1, f[o + 6])) * 255);
    col[k * 4 + 3] = 255;
  }
  return {pos, col, count: n};
}
