/* Cumulus looks: six still look studies in the fine-dot material (each silent, and with notes sounding).

   looks.html?look=1&notes=0&width=2880&height=1620&dpr=2&save=look1a-three-clouds
     look   1 three clouds · 2 deck and towers · 3 inside the sheets · 4 born from notes · 5 ceiling · 6 cloud street
     notes  0 silent, 1 with two or three notes sounding (look 4: the clouds the notes made)
     seed   layout seed (default 7)
   looks.html?sheet=1 composes the twelve saved stills into artifacts/clouds/stills/looks-sheet.png.

   Everything is built on the CPU (looks-build.ts), sorted back to front and drawn once as gl.POINTS squares through
   the shared GL layer. The play page (study.html) is untouched. */
import {createGLContext} from '../gl/context.js';
import {createProgram} from '../gl/program.js';
import {fitSurface} from '../gl/surface.js';
import {mulberry32, type Random} from '../gl/random.js';
import {HUES, type RGB} from './palettes.js';
import {Body, Dots, billow, camera, finish, heap, lightAt, norm, pack, sampleBody, fbm, type Camera, type Light, type Puff, type SampleStats, type V3} from './looks-build.js';

const hex = (s: string): RGB => { const n = parseInt(s.slice(1), 16); return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255]; };
const C = {
  periwinkle: hex('#8e9ade'), slate: hex('#4f5e98'), indigo: hex('#1d1e4f'), ash: hex('#d9dbe6'),
  cream: hex('#efe2c9'), peach: hex('#e2a080'), maroon: hex('#561d33')
};
const hue = (name: string): RGB => (HUES.find(h => h.name === name) ?? HUES[0]).rgb;
const scale = (c: RGB, k: number): RGB => [c[0] * k, c[1] * k, c[2] * k];

export interface Look { name: string; cam: Camera; bodies: Body[]; lights: Light[]; fog: {start: number; len: number} }

/* ---- the six looks ---- */
function threeClouds(rand: Random, notes: boolean): Look {
  const cam = camera([0, -27, 0], [0, -8, -120], 40);
  const A = new Body({seed: 11, palette: [C.indigo, C.periwinkle, C.ash], sun: norm([0.45, 0.8, 0.45]), pitchPx: 6.5, bias: 0.02, tilt: [0.2, -0.16, 0.5],
    rules: {shell: 0.85, inner: 0.3, halo: 0.05, innerDepth: 2.6, patchScale: 5, patchAmt: 0.5, strays: 0.012}, noiseAmp: 0.5, noiseScale: 2.5});
  A.puffs = heap(rand, {x: -26, y: -26, z: -125, w: 58, h: 42, d: 40, towers: 1, gens: 3, kids: 4, up: 0.6, minR: 2});
  A.baseY = -26; A.baseRag = 1.5;
  const B = new Body({seed: 12, palette: [C.maroon, C.peach, C.cream], sun: norm([0.5, 0.7, 0.4]), pitchPx: 6.5, bias: -0.05, contrast: 1.1, tilt: [-0.17, 0.2, 1.1],
    rules: {shell: 0.8, inner: 0.25, halo: 0.05, innerDepth: 2.4, patchScale: 7, patchAmt: 0.6, strays: 0.012}, noiseAmp: 0.7, noiseScale: 3.5});
  B.puffs = heap(rand, {x: 44, y: -34, z: -210, w: 130, h: 24, d: 52, towers: 0, gens: 3, kids: 4, up: 0.45, minR: 3});
  B.baseY = -34; B.baseRag = 2;
  const Cc = new Body({seed: 13, palette: [C.slate, C.periwinkle, C.cream], sun: norm([0.3, 0.8, 0.5]), pitchPx: 6, bias: 0.05, tilt: [0.15, 0.22, -0.7],
    rules: {shell: 0.6, inner: 0.15, halo: 0.08, innerDepth: 2.2, patchScale: 2.5, patchAmt: 0.85, strays: 0.03}, noiseAmp: 0.35, noiseScale: 1.6});
  Cc.puffs = heap(rand, {x: 26, y: 2, z: -92, w: 22, h: 9, d: 13, gens: 2, kids: 4, up: 0.5, minR: 0.9});
  Cc.baseY = 2; Cc.baseRag = 0.6;
  const bodies = [A, B, Cc];
  bodies.forEach(b => b.index());
  const lights: Light[] = notes ? [
    {body: 0, at: lightAt(A, cam, [-34, -10, -125], 5), hue: hue('hot pink'), r: 12, s: 3, push: 0.14},
    {body: 1, at: lightAt(B, cam, [62, -28, -210], 6), hue: hue('electric blue'), r: 15, s: 3, push: 0.1},
    {body: 2, at: lightAt(Cc, cam, [28, 5, -92], 2), hue: hue('acid yellow'), r: 5, s: 2.6, push: 0.18}
  ] : [];
  return {name: 'three-clouds', cam, bodies, lights, fog: {start: 150, len: 300}};
}

function deckAndTowers(rand: Random, notes: boolean): Look {
  const cam = camera([0, 55, 0], [0, 55 - Math.tan(11 * Math.PI / 180) * 100, -100], 44);
  const deck = new Body({seed: 21, palette: [C.indigo, C.slate, C.periwinkle], sun: norm([0.75, 0.35, 0.2]), pitchPx: 6.5, bias: -0.08, contrast: 1.45, tilt: [0.16, 0.14, 0.35],
    rules: {shell: 0.8, inner: 0.15, halo: 0.04, innerDepth: 2.2, patchScale: 9, patchAmt: 0.7, strays: 0.008}, noiseAmp: 1.4, noiseScale: 3});
  // A rolling deck: heaped cauliflower cells of different heights, black gaps where the deck breaks.
  const roots: Puff[] = [];
  for (let z = -20; z > -820;) {
    const sp = 11;
    const half = 0.95 * -z + 80;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const cell = fbm(x / 140, 0.5, z / 140, 5), gap = fbm(x / 110, 2.5, z / 110, 8) + 0.3 * fbm(x / 35, 3.5, z / 35, 9);
      if (gap > 0.14) continue;
      const edge = Math.max(0.4, Math.min(1, (0.14 - gap) / 0.25));
      const r = rand.range(7, 11) * (0.8 + 0.5 * cell) * edge;
      const lift = 12 * cell + 3 * fbm(x / 40, 1, z / 40, 6) - (1 - edge) * r;
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: -r * 0.4 + lift, z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  deck.puffs = roots.concat(billow(rand, roots, {gens: 2, kids: 4, up: 0.75}));
  deck.baseY = -24;
  const tower = (seed: number, x: number, z: number, w: number, h: number, d: number, towers: number): Body => {
    const b = new Body({seed, palette: [C.maroon, C.peach, C.cream], sun: norm([0.6, 0.55, 0.45]), pitchPx: 6.5, bias: 0, contrast: 1.15, tilt: [-0.18, 0.16, rand.range(-1, 1)],
      rules: {shell: 0.85, inner: 0.3, halo: 0.05, innerDepth: 2.6, patchScale: w / 14, patchAmt: 0.5, strays: 0.012}, noiseAmp: w / 150, noiseScale: w / 30});
    b.puffs = heap(rand, {x, y: -6, z, w, h, d, towers, gens: 3, kids: 4, up: 0.7, minR: w / 70});
    b.baseY = -6;
    return b;
  };
  const bodies = [deck, tower(22, -120, -320, 120, 105, 75, 1), tower(23, 210, -600, 170, 150, 110, 1), tower(24, -20, -1000, 240, 190, 150, 0)];
  bodies.forEach(b => b.index());
  const lights: Light[] = notes ? [
    {body: 1, at: lightAt(bodies[1], cam, [-110, 45, -320], 8), hue: hue('hot pink'), r: 16, s: 3, push: 0.12},
    {body: 0, at: lightAt(deck, cam, [-30, 4, -150], 5), hue: hue('cyan'), r: 20, s: 3, push: 0.1},
    {body: 2, at: lightAt(bodies[2], cam, [210, 60, -600], 12), hue: hue('orange'), r: 26, s: 3, push: 0.1}
  ] : [];
  return {name: 'deck-and-towers', cam, bodies, lights, fog: {start: 260, len: 420}};
}

function insideSheets(rand: Random, notes: boolean): Look {
  const cam = camera([0, 0, 0], [0.05, -0.02, -1], 55);
  const tx = Math.tan(cam.fovY / 2) * cam.aspect, ty = Math.tan(cam.fovY / 2);
  // A layer: heaped billows at one depth, each seen from its front only (no rims), placed by frame position.
  const layer = (seed: number, D: number, palette: RGB[], dim: number, shell: number, spots: [number, number, number][]): Body => {
    const b = new Body({seed, palette, dim, sun: norm([0.35, 0.75, 0.55]), pitchPx: 5.5, fill: 0.8, contrast: 1.2, tilt: [rand.range(-0.25, 0.25), rand.range(-0.25, 0.25), rand.range(-1.5, 1.5)],
      rules: {shell, inner: 0.12, halo: 0.04, innerDepth: 2.2, patchScale: D * 0.06, patchAmt: 0.55, strays: 0.01, frontOnly: true}, noiseAmp: D * 0.008, noiseScale: D * 0.03});
    for (const [u, v, k] of spots) {
      const w = D * tx * k;
      b.puffs.push(...heap(rand, {x: u * D * tx, y: v * D * ty, z: -D - w * 0.2, w, h: w * 0.45, d: w * 0.5, flat: false, gens: 3, kids: 4, up: 0.35, minR: w / 60}));
    }
    return b;
  };
  const bodies = [
    // Near: a periwinkle sheet sweeping down from the upper left, open on the right.
    layer(31, 26, [C.slate, C.periwinkle], 1, 0.62, [[-0.75, 0.55, 1.1], [-0.2, 0.1, 0.9], [0.25, -0.55, 0.85]]),
    // Behind it: maroon, across the middle.
    layer(32, 48, [scale(C.maroon, 0.75), scale(C.maroon, 1.5)], 0.95, 0.7, [[-0.5, -0.25, 1.1], [0.35, 0.2, 1.1], [0.95, -0.4, 0.8]]),
    // Further: peach, upper right.
    layer(33, 80, [scale(C.peach, 0.5), C.peach], 0.8, 0.65, [[0.55, 0.55, 1.2], [-0.3, 0.75, 0.8], [1.0, 0.0, 0.7]]),
    // Far: a dim indigo body, low.
    layer(34, 125, [C.indigo, C.slate], 0.65, 0.6, [[0.1, -0.7, 1.3], [-0.8, -0.1, 0.9]])
  ];
  bodies.forEach(b => b.index());
  const lights: Light[] = notes ? [
    {body: 1, at: lightAt(bodies[1], cam, [-0.45 * 48 * tx, -0.2 * 48 * ty, -48], 4), hue: hue('magenta'), r: 10, s: 3, push: 0.12},
    {body: 2, at: lightAt(bodies[2], cam, [0.5 * 80 * tx, 0.5 * 80 * ty, -80], 6), hue: hue('teal'), r: 16, s: 3, push: 0.1}
  ] : [];
  return {name: 'inside-sheets', cam, bodies, lights, fog: {start: 40, len: 110}};
}

function bornFromNotes(rand: Random, notes: boolean): Look {
  const cam = camera([0, 0, 0], [0, 0, -180], 40);
  const wisp = (seed: number, x: number, y: number, z: number, w: number, h: number): Body => {
    const b = new Body({seed, palette: [C.indigo, C.slate, C.periwinkle], dim: 0.9, bias: 0, sun: norm([0.3, 0.8, 0.5]), pitchPx: 6, tilt: [0.2, 0.18, rand.range(-1, 1)],
      rules: {shell: 0.45, inner: 0.08, halo: 0.08, innerDepth: 2, patchScale: w / 10, patchAmt: 0.9, strays: 0.04}, noiseAmp: h * 0.08, noiseScale: w / 14});
    b.puffs = heap(rand, {x, y, z, w, h, d: h * 1.6, gens: 2, kids: 4, up: 0.3, minR: w / 40, squash: 1.6});
    b.baseY = y; b.baseRag = h * 0.3;
    return b;
  };
  const bodies: Body[] = [wisp(41, -85, 30, -260, 64, 7), wisp(42, 100, -46, -300, 80, 8), wisp(43, 20, 62, -360, 50, 6)];
  const lights: Light[] = [];
  if (notes) {
    // Clouds bloomed where notes were struck: [x, y, z, radius, age s, hue].
    const blooms: [number, number, number, number, number, string][] = [
      [-70, 16, -230, 40, 4.0, 'acid yellow'],
      [72, 38, -215, 27, 2.2, 'orange'],
      [-4, -30, -175, 17, 1.0, 'cyan'],
      [62, -34, -150, 9, 0.35, 'hot pink']
    ];
    blooms.forEach(([x, y, z, R, age, name], k) => {
      const pale = Math.min(1, age / 4);
      const b = new Body({seed: 44 + k, palette: pale > 0.6 ? [C.slate, C.periwinkle, C.ash] : [C.indigo, C.periwinkle, C.ash], bias: 0.05 + 0.12 * pale, sun: norm([0.35, 0.8, 0.5]),
        pitchPx: 6, tilt: [rand.range(-0.25, 0.25), rand.range(-0.25, 0.25), rand.range(-1.5, 1.5)],
        rules: {shell: 0.85 - 0.3 * pale, inner: 0.3 - 0.15 * pale, halo: 0.05 + 0.05 * pale, innerDepth: 2.6, patchScale: R * 0.22, patchAmt: 0.4 + 0.45 * pale, strays: 0.01 + 0.03 * pale},
        noiseAmp: R * 0.02, noiseScale: R * 0.08});
      b.puffs = heap(rand, {x, y, z, w: R * 1.9, h: R * 1.3, d: R * 1.4, flat: false, gens: 3, kids: 4, up: 0.25, minR: R * 0.07});
      bodies.push(b);
      b.index();
      lights.push({body: bodies.length - 1, at: lightAt(b, cam, [x, y + R * 0.1, z], R * 0.3), hue: hue(name), r: R * (0.5 + 0.15 * pale), s: 3.6 * Math.exp(-age / 1.6) + 0.35, push: 0.14 * Math.exp(-age)});
    });
  }
  bodies.forEach(b => b.index());
  return {name: 'born-from-notes', cam, bodies, lights, fog: {start: 200, len: 300}};
}

function ceiling(rand: Random, notes: boolean): Look {
  const up = 22 * Math.PI / 180;
  const cam = camera([0, 0, 0], [0, Math.tan(up) * 100, -100], 58);
  const body = new Body({seed: 51, palette: [C.indigo, C.slate, C.periwinkle], sun: norm([0.25, -0.55, 0.8]), pitchPx: 6.5, bias: -0.05, contrast: 1.35, tilt: [0.15, -0.2, 0.6],
    rules: {shell: 0.85, inner: 0.25, halo: 0.05, innerDepth: 2.4, patchScale: 6, patchAmt: 0.55, strays: 0.01}, noiseAmp: 1.4, noiseScale: 3});
  // One continuous layer overhead: cells hanging lobes underneath, ragged gaps to open black.
  const roots: Puff[] = [];
  const base = 42;
  for (let z = 60; z > -1100;) {
    const sp = 11;
    const half = 0.95 * Math.abs(z) + 140;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const m = fbm(x / 85, 0.5, z / 85, 9) + 0.35 * fbm(x / 28, 2.5, z / 28, 10);
      if (m > 0.1) continue;
      const edge = Math.max(0.35, Math.min(1, (0.1 - m) / 0.25));
      const r = rand.range(7, 11) * (0.6 + 0.4 * edge);
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: base + r * 0.6 + 5 * fbm(x / 90, 3, z / 90, 11) + (1 - edge) * r * 0.6, z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  body.puffs = roots.concat(billow(rand, roots, {gens: 2, kids: 4, up: -0.7}));
  const bodies = [body];
  bodies.forEach(b => b.index());
  const lights: Light[] = notes ? [
    {body: 0, at: lightAt(body, cam, [-50, 42, -90], 6), hue: hue('magenta'), r: 18, s: 3, push: 0.08},
    {body: 0, at: lightAt(body, cam, [100, 42, -300], 10), hue: hue('acid green'), r: 32, s: 3, push: 0.06},
    {body: 0, at: lightAt(body, cam, [-200, 42, -600], 14), hue: hue('orange'), r: 50, s: 3, push: 0.05}
  ] : [];
  return {name: 'ceiling', cam, bodies, lights, fog: {start: 220, len: 520}};
}

function cloudStreet(rand: Random, notes: boolean): Look {
  // Two rows of small cumulus on one wind, their flat bases on one level just above the eye, running to one point.
  const dir = norm([0.28, 0, -1]), side = norm([1, 0, 0.28]);
  const cam = camera([0, 0, 0], [dir[0] * 100, 9, dir[2] * 100], 44);
  const bodies: Body[] = [];
  const base = 16;
  for (const lane of [-1, 1]) for (let k = 0; k < 18; k++) {
    const t = 70 + k * 78 + (lane > 0 ? 36 : 0) + rand.range(-10, 10);
    const off = lane * (lane < 0 ? 62 : 70) + rand.range(-8, 8);
    const w = rand.range(40, 62), h = rand.range(16, 30), d = rand.range(28, 40);
    const x = dir[0] * t + side[0] * off, z = dir[2] * t + side[2] * off;
    const b = new Body({seed: 60 + k * 2 + (lane > 0 ? 1 : 0), palette: [C.maroon, C.peach, C.cream], sun: norm([0.75, 0.45, 0.35]), pitchPx: 6.5, bias: -0.04, contrast: 1.2,
      tilt: [rand.range(-0.25, 0.25), rand.range(-0.25, 0.25), rand.range(-1.5, 1.5)],
      rules: {shell: 0.85, inner: 0.28, halo: 0.05, innerDepth: 2.6, patchScale: w / 12, patchAmt: 0.5, strays: 0.012}, noiseAmp: w / 140, noiseScale: w / 22});
    b.puffs = heap(rand, {x, y: base, z, w, h, d, towers: rand() < 0.4 ? 1 : 0, gens: 3, kids: 4, up: 0.65, minR: w / 45});
    b.baseY = base; b.baseRag = 0.8;
    bodies.push(b);
  }
  bodies.forEach(b => b.index());
  const lit = (k: number, name: string, r: number): Light => {
    const b = bodies[k], c = b.puffs[Math.floor(b.puffs.length / 2) % b.puffs.length];
    return {body: k, at: lightAt(b, cam, [c.x, base + 8, c.z], r * 0.4), hue: hue(name), r, s: 3, push: 0.12};
  };
  // Right row, first three clouds: a run of notes down the street.
  const lights: Light[] = notes ? [lit(18, 'cyan', 16), lit(19, 'electric blue', 15), lit(20, 'hot pink', 14)] : [];
  return {name: 'cloud-street', cam, bodies, lights, fog: {start: 200, len: 520}};
}

const LOOKS: Record<number, (rand: Random, notes: boolean) => Look> = {1: threeClouds, 2: deckAndTowers, 3: insideSheets, 4: bornFromNotes, 5: ceiling, 6: cloudStreet};
export const LOOK_NAMES: Record<number, string> = {1: 'three-clouds', 2: 'deck-and-towers', 3: 'inside-sheets', 4: 'born-from-notes', 5: 'ceiling', 6: 'cloud-street'};

/* ---- build and draw ---- */
export function buildLook(n: number, notes: boolean, seed: number): {look: Look; dots: Dots; stats: SampleStats & {perBody: number[]}} {
  // The layout draws from one generator in a fixed order, so the silent and sounding stills share every cloud.
  const rand = mulberry32(seed * 1013 + n * 7);
  const look = LOOKS[n](rand, notes);
  const dots = new Dots(), stats = {bands: 0, coarse: 0, fine: 0, perBody: [] as number[]};
  look.bodies.forEach((b, i) => { const before = dots.n; sampleBody(b, i, look.cam, dots, seed, stats); stats.perBody.push(dots.n - before); });
  finish(dots, look.bodies, look.lights, look.cam, look.fog);
  return {look, dots, stats};
}

const VERT = `#version 300 es
in vec4 a_pos;
in vec4 a_col;
uniform mat4 u_vp;
uniform vec3 u_cam, u_fwd;
uniform float u_focal, u_minPx, u_maxPx;
out vec3 v_col;
void main() {
  float z = dot(a_pos.xyz - u_cam, u_fwd);
  if (z < 0.3) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 1.0; v_col = vec3(0.0); return; }
  gl_Position = u_vp * vec4(a_pos.xyz, 1.0);
  gl_PointSize = clamp(a_pos.w * u_focal / z, u_minPx, u_maxPx);
  v_col = a_col.rgb;
}`;
const FRAG = `#version 300 es
precision mediump float;
in vec3 v_col;
out vec4 o;
void main() { o = vec4(v_col, 1.0); }`;

export function viewProj(cam: Camera, aspect: number): Float32Array {
  const f = 1 / Math.tan(cam.fovY / 2), near = 0.3, far = 6000;
  const P = [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, 2 * far * near / (near - far), 0];
  const {right: r, up: u, fwd: w, pos: e} = cam;
  const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const V = [r[0], u[0], -w[0], 0, r[1], u[1], -w[1], 0, r[2], u[2], -w[2], 0, -dot(r, e), -dot(u, e), dot(w, e), 1];
  const M = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let rr = 0; rr < 4; rr++) { let s = 0; for (let k = 0; k < 4; k++) s += P[k * 4 + rr] * V[c * 4 + k]; M[c * 4 + rr] = s; }
  return M;
}

export function draw(canvas: HTMLCanvasElement, packed: {pos: Float32Array; col: Uint8Array; count: number}, cam: Camera, dpr: number, ground: RGB = [0, 0, 0]): {width: number; height: number; minPx: number; maxPx: number} {
  const ctx = createGLContext(canvas, {preserveDrawingBuffer: true});
  if (!ctx) throw new Error('No WebGL 2');
  const surface = fitSurface(canvas, {cap: dpr, maxMegapixels: 40});
  const {gl} = ctx, W = surface.width, H = surface.height;
  const prog = createProgram(ctx, 'looks', VERT, FRAG);
  const vao = ctx.createVertexArray(), bp = ctx.createBuffer(), bc = ctx.createBuffer();
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, bp); gl.bufferData(gl.ARRAY_BUFFER, packed.pos, gl.STATIC_DRAW);
  const ap = prog.attribute('a_pos'); gl.enableVertexAttribArray(ap); gl.vertexAttribPointer(ap, 4, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ARRAY_BUFFER, bc); gl.bufferData(gl.ARRAY_BUFFER, packed.col, gl.STATIC_DRAW);
  const ac = prog.attribute('a_col'); gl.enableVertexAttribArray(ac); gl.vertexAttribPointer(ac, 4, gl.UNSIGNED_BYTE, true, 0, 0);
  gl.viewport(0, 0, W, H);
  gl.clearColor(ground[0], ground[1], ground[2], 1); gl.clear(gl.COLOR_BUFFER_BIT);
  gl.disable(gl.BLEND);
  prog.use();
  prog.set('u_vp', viewProj(cam, W / H));
  prog.set('u_cam', cam.pos); prog.set('u_fwd', cam.fwd);
  // Dot size: lattice pitch on screen × fill, clamped to 0.12 %–0.39 % of the frame width.
  const minPx = Math.max(1, 0.0012 * W), maxPx = 0.0039 * W;
  prog.set('u_focal', (H / 2) / Math.tan(cam.fovY / 2)); prog.set('u_minPx', minPx); prog.set('u_maxPx', maxPx);
  gl.drawArrays(gl.POINTS, 0, packed.count);
  gl.bindVertexArray(null);
  return {width: W, height: H, minPx: Math.round(minPx * 10) / 10, maxPx: Math.round(maxPx * 10) / 10};
}
