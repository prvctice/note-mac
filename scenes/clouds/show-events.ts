/* Cumulus show events: the approved set-pieces as 3D dot objects for an immersive sky.

   Pure, deterministic (mulberry32 from a seed), no GL. Each builder returns a ShowEvent:
     pos    local x, y, z per dot (3 floats). Local frame: y up; the event's own axes are documented per builder.
     size   world size of each dot's square (lattice pitch × fill, for the camera it was sampled for).
     tone   0..1 light value per dot: choose the shadow-to-light ink by dither (looks-build inkIndex(n, tone, 0.4, u)).
     group  index into `groups` (distinct parts: body, columns, fountain arcs, plume, rings...).
     birth  0..1 the order dots should arrive as the event forms (0 first).
     anim   4 floats per dot whose meaning is given by its group's `motion`; the group's `params` hold shared data.
   Placement: the event is built at `place.origin` turned by `place.yaw` (radians about y) relative to a camera at the
   world origin, and sampled on the approved tilted lattice for `cam` (the lattice pitch, the frustum cull and the
   facing/thinning are view-dependent, as in the approved stills). To use it elsewhere, rebuild it with the scene's own
   camera, or reuse the dots and accept that far-sampled parts are coarse up close.
   world = origin + Ryaw · local, Ryaw: wx = c·lx + s·lz, wz = −s·lx + c·lz (c = cos yaw, s = sin yaw).

   Events: tower (with columns and fountains), rollerTrain, mackerelField, cloudStreet, halo, punchHole, and deck (the
   floor of cloud the camera sits in or just above). */
import {mulberry32, type Random} from '../gl/random.js';
import {Body, Dots, billow, fbm, heap, norm, refFocal, sampleBody, type Camera, type InkRecord, type Puff, type Rules, type V3} from './looks-build.js';

export const PITCH = 6.5;
export interface Placement { origin: V3; yaw?: number }
export interface EventGroup { name: string; motion: string; params: Record<string, number | number[]> }
export interface ShowEvent {
  name: string; n: number;
  pos: Float32Array; size: Float32Array; tone: Float32Array; group: Uint8Array; birth: Float32Array; anim: Float32Array;
  groups: EventGroup[]; place: Placement;
}

/* ---- plumbing ---- */
class Out {
  pos: number[] = []; size: number[] = []; tone: number[] = []; group: number[] = []; birth: number[] = []; anim: number[] = [];
  push(x: number, y: number, z: number, s: number, tone: number, g: number, birth: number, a0 = 0, a1 = 0, a2 = 0, a3 = 0): void {
    this.pos.push(x, y, z); this.size.push(s); this.tone.push(tone); this.group.push(g); this.birth.push(Math.min(1, Math.max(0, birth))); this.anim.push(a0, a1, a2, a3);
  }
  done(name: string, groups: EventGroup[], place: Placement): ShowEvent {
    return {name, n: this.size.length, pos: Float32Array.from(this.pos), size: Float32Array.from(this.size), tone: Float32Array.from(this.tone),
      group: Uint8Array.from(this.group), birth: Float32Array.from(this.birth), anim: Float32Array.from(this.anim), groups, place};
  }
}
const TONE_INKS: [number, number, number][] = [[0, 0, 0], [1, 1, 1]];
/** A body whose dots record their light (tone) instead of taking an ink. */
export function toneBody(init: Partial<Body>): Body { return new Body({...init, inks: TONE_INKS}); }
const toWorld = (p: Placement, x: number, y: number, z: number): V3 => {
  const c = Math.cos(p.yaw ?? 0), s = Math.sin(p.yaw ?? 0);
  return [p.origin[0] + c * x + s * z, p.origin[1] + y, p.origin[2] - s * x + c * z];
};
const toLocal = (p: Placement, x: number, y: number, z: number): V3 => {
  const c = Math.cos(p.yaw ?? 0), s = Math.sin(p.yaw ?? 0), dx = x - p.origin[0], dz = z - p.origin[2];
  return [c * dx - s * dz, y - p.origin[1], s * dx + c * dz];
};
/** World size of a directly placed dot at a world point, matching the lattice dots there. */
const dotSize = (cam: Camera, w: V3): number => Math.hypot(w[0] - cam.pos[0], w[1] - cam.pos[1], w[2] - cam.pos[2]) * PITCH * 0.8 / refFocal(cam);

/** Samples a body built in local coordinates; `each` gets the local position and tone of every dot. */
function sampleLocal(body: Body, place: Placement, cam: Camera, seed: number, index: number,
  each: (x: number, y: number, z: number, s: number, tone: number) => void): void {
  body.puffs = body.puffs.map(p => { const w = toWorld(place, p.x, p.y, p.z); return {...p, x: w[0], y: w[1], z: w[2]}; });
  if (body.baseY > -1e8) body.baseY += place.origin[1];
  body.index();
  const dots = new Dots(), rec: InkRecord = {L: [], u: []};
  sampleBody(body, index, cam, dots, seed, {bands: 0, coarse: 0, fine: 0}, rec);
  for (let i = 0; i < dots.n; i++) {
    const o = i * 8, l = toLocal(place, dots.f[o], dots.f[o + 1], dots.f[o + 2]);
    each(l[0], l[1], l[2], dots.f[o + 3], Math.min(1, Math.max(0, rec.L[i])));
  }
}
const towerRules = (w: number, shell = 0.5): Rules => ({shell, inner: 0.06, halo: 0.03, innerDepth: 2.2, patchScale: w / 14, patchAmt: 0.8, strays: 0});

/* ======================================================================================================== deck */
/** DECK: a rolling floor of heaped cauliflower cells with ragged gaps, receding to the horizon (the approved D deck).
    Local frame: y up, the deck's top near y = 0..+15, base cut at y = −24; it runs from z = z0 to z1 (negative = ahead)
    and widens with distance. Camera: 20–60 units above y = 0 for "just above the clouds", or at y ≈ 5 to sit in it.
    Group 0 `drift`: anim = [x, z, cell (0..1), 0]; move all dots by wind·t and wrap in z for an endless deck. */
export function deck(seed: number, cam: Camera, o: {z0?: number; z1?: number; scale?: number; shell?: number; place?: Placement; gap?: number}): ShowEvent {
  const rand = mulberry32(seed * 977 + 11), place = o.place ?? {origin: [0, 0, 0]};
  const k = o.scale ?? 1, gapT = o.gap ?? 0.14;
  const roots: Puff[] = [];
  for (let z = o.z0 ?? -20; z > (o.z1 ?? -1500);) {
    const sp = 11 * k, half = 1.2 * -z + 120;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const cell = fbm(x / 140, 0.5, z / 140, 5 + seed), gap = fbm(x / 110, 2.5, z / 110, 8 + seed) + 0.3 * fbm(x / 35, 3.5, z / 35, 9 + seed);
      if (gap > gapT) continue;
      const edge = Math.max(0.4, Math.min(1, (gapT - gap) / 0.25));
      const r = rand.range(7, 11) * k * (0.8 + 0.5 * cell) * edge;
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: -r * 0.4 + 12 * cell * k + 3 * fbm(x / 40, 1, z / 40, 6) - (1 - edge) * r, z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  const b = toneBody({seed: 21 + seed, sun: norm([0.6, 0.6, 0.3]), pitchPx: PITCH, bias: 0.05, contrast: 2.8, inkBand: 0.35, toneScale: 50, tilt: [0.16, 0.14, 0.35],
    rules: {shell: o.shell ?? 0.34, inner: 0.04, halo: 0.02, innerDepth: 2, patchScale: 9, patchAmt: 0.8, strays: 0}, noiseAmp: 1.4, noiseScale: 3});
  b.puffs = roots.concat(billow(rand, roots, {gens: 2, kids: 4, up: 0.75}));
  b.baseY = -24 * k; b.thin = [300, Math.abs(o.z1 ?? 1500), 0.3];
  const out = new Out();
  sampleLocal(b, place, cam, seed, 0, (x, y, z, s, t) => out.push(x, y, z, s, t, 0, Math.min(1, -z / Math.abs(o.z1 ?? 1500)), x, z, fbm(x / 140, 0.5, z / 140, 5 + seed) * 0.5 + 0.5));
  return out.done('deck', [{name: 'deck', motion: 'drift: p += wind * t, wrap z over the deck length', params: {length: Math.abs((o.z1 ?? -1500) - (o.z0 ?? -20))}}], place);
}

/* ======================================================================================================== tower */
function towerPuffs(rand: Random, w: number, h: number, lean: number): {puffs: Puff[]; top: V3} {
  const ps: Puff[] = [];
  let y = 0, tx = 0;
  while (y < h) {
    const u = y / h, r = w * 0.5 * (0.62 + 0.18 * u + 0.5 * Math.max(0, (u - 0.82) / 0.18));
    tx = lean * u * h;
    ps.push({x: tx + rand.range(-0.12, 0.12) * r, y: y + r * 0.35, z: rand.range(-0.12, 0.12) * r, r, tone: rand()});
    for (let k = 0; k < 2; k++) { const a = rand() * Math.PI * 2; ps.push({x: tx + Math.cos(a) * r * 0.6, y: y + r * rand.range(0.1, 0.6), z: Math.sin(a) * r * 0.6, r: r * 0.7, tone: rand()}); }
    y += r * 0.55;
  }
  for (let k = 0; k < 9; k++) { const a = k / 9 * Math.PI * 2 + rand() * 0.4; ps.push({x: tx + Math.cos(a) * w * 0.32, y: h - w * 0.05 + rand() * w * 0.12, z: Math.sin(a) * w * 0.22, r: w * 0.3, tone: rand()}); }
  return {puffs: ps.concat(billow(rand, ps, {gens: 2, kids: 4, up: 0.55})), top: [tx, h + w * 0.25, 0]};
}
/** TOWER: a thunderhead column (base at local y = 0, crown at y ≈ h) with dashed columns of dots climbing inside it and
    fountain arcs thrown from the crown that fall down its sides and on past the base (rain onto the deck below).
    Sizes from the approved still: w 110–300, h 300–1100 (h > camera's view height makes it leave the top of the frame).
    Place 250–1200 units away; for "among the towers", 150–300 units away on either side of the camera.
    Group 0 body `grow`: anim = [height fraction 0..1, radius from axis, 0, 0]: reveal dots with height < h(t), or scale
      y by growth(t); birth = height fraction, so it climbs.
    Group 1 columns `stream`: anim = [x, z, y0, y1]; dot y = y0 + fract(birth + speed·t)·(y1 − y0) (dots rise and loop).
    Group 2 fountains `ballistic`: anim = [arc index, time along arc τ, arc duration T, 0]; params.arcs holds 7 floats per
      arc (p0x, p0y, p0z, vx, vy, vz, g): p(τ) = p0 + v·τ − (0, g·τ², 0). Animate τ' = fract(τ/T + rate·t)·T. */
export function tower(seed: number, cam: Camera, o: {place: Placement; w: number; h: number; lean?: number; columns?: number; fountains?: number; fall?: number; spread?: number}): ShowEvent {
  const rand = mulberry32(seed * 7907 + 3), out = new Out();
  const t = towerPuffs(rand, o.w, o.h, o.lean ?? 0);
  const b = toneBody({seed: 300 + seed, sun: norm([0.55, 0.65, 0.5]), pitchPx: PITCH, bias: 0.06, contrast: 2.8, inkBand: 0.35, toneScale: o.w / 3,
    tilt: [-0.18, 0.16, rand.range(-1, 1)], rules: towerRules(o.w), noiseAmp: o.w / 150, noiseScale: o.w / 30});
  b.puffs = t.puffs; b.baseY = -4;
  const H = o.h + o.w * 0.3;
  sampleLocal(b, o.place, cam, seed, 0, (x, y, z, s, tn) => { const f = Math.max(0, y / H); out.push(x, y, z, s, tn, 0, f + 0.05 * rand(), f, Math.hypot(x, z), 0, 0); });
  // Columns: dashed streams climbing inside.
  const pitchAt = (lx: number, ly: number, lz: number): number => dotSize(cam, toWorld(o.place, lx, ly, lz)) / 0.8;
  for (let c = 0; c < (o.columns ?? 0); c++) {
    const cx = rand.range(-0.22, 0.22) * o.w, cz = rand.range(-0.15, 0.15) * o.w, ph = rand() * 10;
    const y0 = o.h * rand.range(0.02, 0.2), y1 = t.top[1] * rand.range(0.85, 1.0);
    for (let y = y0; y < y1;) {
      const lean = t.top[0] * y / o.h, p = pitchAt(cx + lean, y, cz);
      y += p;
      if (Math.sin(y / (o.w * 0.08) + ph) + 0.6 * fbm(cx, y / 30, cz, 77) < -0.3) continue;
      for (let j = -1; j <= 1; j++) if (rand() < (j === 0 ? 0.95 : 0.45)) out.push(cx + lean + j * p, y, cz, p * 0.8, 1, 1, 0.3 + 0.5 * (y - y0) / (y1 - y0), cx + lean + j * p, cz, y0, y1);
    }
  }
  // Fountains.
  const arcs: number[] = [];
  const spread = o.spread ?? 1, fall = o.fall ?? 1;
  for (let f = 0; f < (o.fountains ?? 0); f++) {
    const a = rand() * Math.PI * 2, vo = rand.range(0.25, 0.6) * o.w * spread, vu = rand.range(0.25, 0.55) * o.w, g = vu * vu / (rand.range(0.12, 0.25) * o.w) / 2;
    const p0: V3 = [t.top[0] + Math.cos(a) * o.w * 0.15, t.top[1] - o.w * 0.05, Math.sin(a) * o.w * 0.1];
    const v: V3 = [Math.cos(a) * vo, vu, Math.sin(a) * vo * 0.5 * spread];
    const drop = t.top[1] * fall * rand.range(0.4, 1.1) + o.w * 0.3;
    const T = (vu + Math.sqrt(vu * vu + 2 * g * drop)) / g;
    const ai = arcs.length / 7;
    arcs.push(...p0, ...v, g);
    let last: V3 | null = null;
    for (let tt = 0; tt < T; tt += 0.0015) {
      const p: V3 = [p0[0] + v[0] * tt, p0[1] + v[1] * tt - g * tt * tt, p0[2] + v[2] * tt];
      const pi = pitchAt(p[0], p[1], p[2]);
      if (last && Math.hypot(p[0] - last[0], p[1] - last[1], p[2] - last[2]) < pi * 0.9) continue;
      last = p;
      const fade = 1 - tt / T, tone = rand() < 0.65 ? 1 : 0.5;
      if (rand() < 0.35 + 0.6 * fade) out.push(p[0], p[1], p[2], pi * 0.8, tone, 2, 0.8 + 0.2 * tt / T, ai, tt, T, 0);
      if (rand() < 0.5 * fade) out.push(p[0] + pi, p[1], p[2], pi * 0.8, tone, 2, 0.8 + 0.2 * tt / T, ai, tt, T, 0);
    }
  }
  return out.done('tower', [
    {name: 'body', motion: 'grow: reveal by height fraction anim[0] < h(t); breathe radius anim[1]', params: {w: o.w, h: o.h}},
    {name: 'columns', motion: 'stream: y = y0 + fract(birth + speed*t)*(y1-y0), x = anim[0], z = anim[1]', params: {speed: 0.25}},
    {name: 'fountains', motion: 'ballistic: p(τ) = p0 + v τ − (0, g τ², 0) from params.arcs[7*arc]', params: {arcs}}
  ], o.place);
}

/* ======================================================================================================== rollers */
/** ROLLER TRAIN: Kelvin–Helmholtz billows: a layer whose top curls into a train of breaking crests.
    Local frame: +x is downwind (the crests curl over toward +x), y up, z along the roll axes (each crest is a roll
    running from z = −len/2 to +len/2). Layer top near y = 0. Crests i = 0..n−1 centred at x = i·dx, radius R0.
    Yaw −π/2 turns +x toward the camera (+z world): the train breaks toward you. Approved: R0 40–60, dx 110–150.
    Group 0 layer `drift`: anim = [x, z, 0, 0].
    Group 1 crests `curl`: anim = [crest i, centre x, centre y, angle θ about it]; rotate each dot about (cx, cy) in the
      x–y plane by −ω·t (clockwise for +x downwind) while the train advances along x at params.speed; birth = curve
      position (limb first, tip last), so a crest rises and then curls over. */
export function rollerTrain(seed: number, cam: Camera, o: {place: Placement; n: number; dx: number; R0: number; turns: number; len: number; shear?: number; layer?: boolean; layerX?: [number, number]; slice?: number}): ShowEvent {
  const rand = mulberry32(seed * 6151 + 5), out = new Out();
  const centres: number[] = [];
  const ps: Puff[] = [];
  const shear = o.shear ?? 0.25, base = -4;
  for (let i = 0; i < o.n; i++) {
    const cx = i * o.dx + rand.range(-0.08, 0.08) * o.dx, R0 = o.R0 * rand.range(0.85, 1.15), cy = base + R0 * 0.95, turn = o.turns * rand.range(0.9, 1.1);
    centres.push(cx, cy, R0);
    const curve: [number, number, number, number][] = [];
    for (let t = 0; t <= 1; t += 0.04) curve.push([cx - R0 * (1.5 - 0.5 * t), base + t * (cy - base), R0 * (0.34 - 0.04 * t), t * 0.3]);
    for (let k = 0; k <= 60; k++) {
      const s = k / 60, th = Math.PI - s * turn * Math.PI * 2, R = R0 * Math.exp(-0.42 * s * turn * 2);
      curve.push([cx + R * Math.cos(th), cy + R * Math.sin(th), R0 * (0.3 - 0.17 * s), 0.3 + 0.7 * s]);
    }
    for (let z = -o.len / 2; z < o.len / 2;) {
      const wob = 0.12 * o.dx * fbm(i * 3.1, z / 90, 0.5, 44);
      let lx = 1e9, ly = 1e9;
      for (const [x, y, r, b] of curve) {
        if (Math.hypot(x - lx, y - ly) < r * 0.5) continue;
        lx = x; ly = y;
        ps.push({x: x + wob + shear * (y - base), y, z: z + rand.range(-0.2, 0.2) * r, r: r * rand.range(0.9, 1.1), tone: b + i * 1000});
      }
      z += o.R0 * (o.slice ?? 0.16) * rand.range(0.8, 1.2);
    }
  }
  const crest = toneBody({seed: 402 + seed, sun: norm([-0.5, 0.75, 0.4]), pitchPx: PITCH, bias: 0.04, contrast: 2.8, inkBand: 0.35, toneScale: 60, tilt: [-0.15, 0.2, 0.7],
    rules: towerRules(80), noiseAmp: 0.5, noiseScale: 3});
  crest.puffs = ps.concat(billow(rand, ps, {gens: 1, kids: 2, up: 0.3, ratio: [0.35, 0.5]}));
  const nearest = (x: number): number => { let bi = 0, bd = 1e9; for (let i = 0; i < o.n; i++) { const d = Math.abs(x - centres[i * 3]); if (d < bd) { bd = d; bi = i; } } return bi; };
  if (o.layer ?? true) {
    const [x0, x1] = o.layerX ?? [-o.dx * 2, o.n * o.dx + o.dx];
    const lp: Puff[] = [];
    for (let x = x0; x < x1; x += 14) for (let z = -o.len / 2; z < o.len / 2; z += 14 * rand.range(0.85, 1.15)) lp.push({x: x + rand.range(-4, 4), y: -14 + 5 * fbm(x / 70, 0, z / 70, 3), z, r: rand.range(12, 17), tone: rand()});
    const layer = toneBody({seed: 401 + seed, sun: norm([-0.5, 0.75, 0.4]), pitchPx: PITCH, bias: 0, contrast: 2.6, inkBand: 0.35, toneScale: 80, tilt: [0.16, 0.14, 0.35],
      rules: {shell: 0.36, inner: 0.04, halo: 0.02, innerDepth: 2, patchScale: 10, patchAmt: 0.8, strays: 0}, noiseAmp: 1.6, noiseScale: 4});
    layer.puffs = lp.concat(billow(rand, lp, {gens: 1, kids: 3, up: 0.5}));
    layer.baseY = -30;
    sampleLocal(layer, o.place, cam, seed, 0, (x, y, z, s, t) => out.push(x, y, z, s, t, 0, 0.2 * rand(), x, z, 0, 0));
  }
  crest.index();
  sampleLocal(crest, o.place, cam, seed, 1, (x, y, z, s, t) => {
    const i = nearest(x), cx = centres[i * 3], cy = centres[i * 3 + 1];
    out.push(x, y, z, s, t, 1, 0.15 + 0.12 * i / Math.max(1, o.n - 1) + 0.7 * Math.min(1, Math.max(0, (y + 4) / (centres[i * 3 + 2] * 2))), i, cx, cy, Math.atan2(y - cy, x - cx));
  });
  return out.done('rollerTrain', [
    {name: 'layer', motion: 'drift: x += speed*t', params: {speed: 6}},
    {name: 'crests', motion: 'curl: rotate (x,y) about (anim[1], anim[2]) by -omega*t, scaled by distance; advance x by speed*t', params: {centres, omega: 0.6, speed: 6}}
  ], o.place);
}

/* ======================================================================================================== mackerel */
/** MACKEREL FIELD: a vast rippled sheet of small cloudlets in rows (rows run along x, spaced `row` in z), at local y = 0,
    from z = z0 to z1 (negative = ahead), widening with distance. Seen from below (approved tableau: camera under it,
    looking up) or from above (camera 30–80 units over it: ripples racing under you to the horizon).
    Group 0 `wave`: anim = [row index, x, z, ripple phase]; a travelling packet lifts and recolours rows:
      lift(x, z, t) = A·exp(−((z − z0 − c·t + 22 sin(x/140)) / W)²); offset y by ±lift (toward the camera), and swap
      the dot to the accent ink where lift > A/2. Several packets at different angles give interference. */
export function mackerelField(seed: number, cam: Camera, o: {place: Placement; z0?: number; z1?: number; row?: number; across?: number; r?: number; widen?: number; lift?: (x: number, z: number) => number; gapT?: number; gapS?: number}): ShowEvent {
  const rand = mulberry32(seed * 3301 + 7), out = new Out();
  const row = o.row ?? 13, across = o.across ?? 10.5, rr = o.r ?? 1, z1 = o.z1 ?? -1250;
  const b = toneBody({seed: 501 + seed, sun: norm([0.2, -0.3, 0.9]), pitchPx: 6, bias: 0.05, contrast: 2.6, inkBand: 0.4, toneScale: 0, tilt: [0.15, -0.2, 0.6],
    rules: {shell: 0.62, inner: 0.1, halo: 0.02, innerDepth: 2, patchScale: 4 * rr, patchAmt: 0.55, strays: 0}, noiseAmp: 0.4 * rr, noiseScale: 2 * rr});
  const ps: Puff[] = [];
  let ri = 0;
  for (let z = o.z0 ?? -20; z > z1; ri++) {
    const half = (o.widen ?? 1.7) * Math.abs(z) + 60;
    for (let x = -half; x < half; x += across * rand.range(0.85, 1.15)) {
      const gs = o.gapS ?? 260, gap = fbm((x + 7919) / gs, 1.5, (z - 4271) / gs, 31 + seed); // offset: the hash is degenerate at the origin
      if (gap > (o.gapT ?? 0.22)) continue;
      const r = rand.range(3.2, 4.4) * rr * (gap > 0.1 ? 0.75 : 1);
      const y = 1.5 * rr * fbm(x / 50, 0, z / 50, 32) + (o.lift ? o.lift(x, z) : 0);
      ps.push({x: x + rand.range(-1.5, 1.5) * rr, y, z: z + 2.5 * rr * Math.sin(x / (47 * rr)) + rand.range(-1, 1) * rr, r, tone: ri});
      ps.push({x: x + rand.range(-2.5, 2.5) * rr, y: y - r * 0.5, z: z + rand.range(-2, 2) * rr, r: r * 0.65, tone: ri});
    }
    z -= row * rand.range(0.92, 1.08);
  }
  b.puffs = ps; b.cellFrac = 2; b.thin = [500 * rr, Math.abs(z1), 0.35];
  sampleLocal(b, o.place, cam, seed, 0, (x, y, z, s, t) => out.push(x, y, z, s, t, 0, Math.min(1, ((o.z0 ?? -20) - z) / Math.abs(z1)), Math.round(-z / row), x, z, Math.sin(x / 140)));
  return out.done('mackerelField', [{name: 'cloudlets', motion: 'wave: lift and recolour rows inside a travelling packet; see doc', params: {row, A: 6 * rr, W: 55 * rr, c: 120}}], o.place);
}

/* ======================================================================================================== cloud street */
/** CLOUD STREET: rows (lanes) of small cumulus on one wind, flat bases at local y = 0, running from z = z0 to z1.
    Lanes at x = lanes[i] + bend(z); `bend` lets a street curve, `braid` lifts alternate lanes over each other.
    Approved: cloud w 26–50, h 11–26, spacing 52–95 along a lane; camera between lanes at base height + 5..15 flies
    down the street, or below the bases (approved tableau, 15 under) looking up the rows.
    Group 0 `stream`: anim = [lane, along (−z), cloud index, 0]; move every dot +z by speed·t, wrap over the street
      length (the street streams toward and past the camera); birth = along / length (the street forms from far to near,
      or reverse it). */
export function cloudStreet(seed: number, cam: Camera, o: {place: Placement; lanes: number[]; z0?: number; z1?: number; gap?: [number, number]; w?: [number, number]; h?: [number, number]; bend?: (z: number) => number; braid?: number; laneY?: (lane: number, z: number) => number; towerChance?: number}): ShowEvent {
  const rand = mulberry32(seed * 4409 + 13), out = new Out();
  const z1 = o.z1 ?? -2300;
  const ps: Puff[] = [];
  let ci = 0;
  o.lanes.forEach((lane, li) => {
    let z = (o.z0 ?? -40) - rand() * 70;
    while (z > z1) {
      const w = rand.range(...(o.w ?? [26, 44])), h = rand.range(...(o.h ?? [11, 22]));
      const x = lane + (o.bend ? o.bend(z) : 0) + rand.range(-8, 8);
      let y = o.laneY ? o.laneY(li, z) : 0;
      if (o.braid) y += o.braid * Math.sin(z / 220 + li * Math.PI);
      const cps = heap(rand, {x, y, z, w, h, d: w * 0.7, towers: rand() < (o.towerChance ?? 0.3) ? 1 : 0, gens: 3, kids: 4, up: 0.65, minR: w / 45});
      for (const p of cps) { p.tone = li * 100000 + ci; ps.push(p); }
      ci++;
      z -= rand.range(...(o.gap ?? [76, 118]));
    }
  });
  const b = toneBody({seed: 600 + seed, sun: norm([-0.45, 0.65, 0.6]), pitchPx: PITCH, bias: 0.1, contrast: 2.7, inkBand: 0.35, toneScale: 12,
    tilt: [rand.range(-0.25, 0.25), rand.range(-0.25, 0.25), rand.range(-1.5, 1.5)], rules: towerRules(36), noiseAmp: 0.25, noiseScale: 1.2});
  b.puffs = ps; b.thin = [1100, Math.abs(z1), 0.45];
  if (!o.braid && !o.laneY) { b.baseY = -0.5; b.baseRag = 0.6; }
  const len = Math.abs(z1 - (o.z0 ?? -40));
  sampleLocal(b, o.place, cam, seed, 0, (x, y, z, s, t) => {
    let li = 0, bd = 1e9; o.lanes.forEach((l, i) => { const d = Math.abs(x - l - (o.bend ? o.bend(z) : 0)); if (d < bd) { bd = d; li = i; } });
    out.push(x, y, z, s, t, 0, Math.min(1, -z / len), li, -z, 0, 0);
  });
  return out.done('cloudStreet', [{name: 'clouds', motion: 'stream: z += speed*t, wrap over params.length', params: {length: len, speed: 40}}], o.place);
}

/* ======================================================================================================== halo */
/** HALO: a cirrostratus veil on a plane facing the camera with the 22° ring (sharp inner edge, darker sky just inside),
    sundogs, parhelic circle, and at `peak` the 46° ring, upper tangent arc and circumzenithal arc.
    Local frame: the plane z = 0, x right, y up, the sun at the origin; place it at distance D toward the sun, yaw so
    its +z faces the camera. Angles are converted with D (world = D·tan(deg)). D 2000–4000 keeps it in the far sky,
    behind the deck, so the lower rings sink into the cloud sea.
    Groups: 0 veil `stream` (anim = [x, y, 0, 0]: slide along x by wind·t, fbm density stays), 1 rings `ring`
    (anim = [ring radius deg, angle, kind 0 inner edge / 1 white / 2 arc, 0]: grow radius from 0 to anim[0] at birth),
    2 sun (anim zero). Tone: 0 = shadow ink (royal), 0.5 = edge ink (crimson), 1 = light (white); the rings' inner edge
    takes tone 0.5. */
export function halo(seed: number, cam: Camera, o: {place: Placement; D: number; peak?: boolean; extent?: number; veil?: number}): ShowEvent {
  const rand = mulberry32(seed * 2273 + 17), out = new Out();
  const D = o.D, deg = (a: number): number => D * Math.tan(a * Math.PI / 180), ext = deg(o.extent ?? 62);
  const pitch = dotSize(cam, o.place.origin) / 0.8 * 1.1;
  const peak = o.peak ?? false;
  const sunR = deg(1.3);
  for (let gy = -ext * 0.75; gy < ext * 0.75; gy += pitch) for (let gx = -ext; gx < ext; gx += pitch) {
    const x = gx + (rand() - 0.5) * pitch * 0.2, y = gy;
    const v = fbm(x / deg(30), y / deg(5), 0, 1001 + seed) + 0.45 * fbm(x / deg(10), y / deg(2.2), 3, 1002 + seed);
    let dens = Math.max(0, (o.veil ?? (peak ? 0.42 : 0.32)) + v * 1.1);
    const a = Math.atan(Math.hypot(x, y) / D) * 180 / Math.PI;
    const dx = Math.atan(x / D) * 180 / Math.PI, dy = Math.atan(y / D) * 180 / Math.PI;
    let tone = rand() < 0.35 + 0.4 * v ? 1 : 0, g = 0, R = 0, kind = 0;
    const ring = (Rr: number, wid: number): number => { const t = a - Rr; return t < 0 ? (t > -2.5 ? -0.55 : 0) : t < wid ? 1 - t / wid : 0; };
    const r22 = ring(22, 2.6), r46 = peak ? ring(46, 3.2) : 0;
    if (r22 < 0) dens *= 0.45;
    const hr = Math.max(r22, r46);
    if (hr > 0) { dens = Math.max(dens, 0.35 + 0.6 * hr); const t = r22 > 0 ? a - 22 : a - 46; tone = t < 0.55 ? 0.5 : 1; g = 1; R = r22 > 0 ? 22 : 46; kind = t < 0.55 ? 0 : 1; }
    for (const side of [-1, 1]) {
      const ddx = side * dx - 22.6;
      if (ddx > -1.2 && ddx < (peak ? 9 : 6) && Math.abs(dy) < 1.6 - ddx * 0.08) {
        const k = Math.max(0, 1 - Math.max(0, ddx) / (peak ? 9 : 6));
        dens = Math.max(dens, 0.4 + 0.6 * k); tone = ddx < 0.4 ? 0.5 : 1; g = 1; R = 22; kind = 2;
      }
    }
    if (Math.abs(dy) < (peak ? 0.45 : 0.3) && a > 3) { dens = Math.max(dens, peak ? 0.85 : 0.6); tone = 1; g = 1; R = a; kind = 2; }
    if (peak) {
      const tyc = 22 + 0.018 * dx * dx;
      if (Math.abs(dy - tyc) < 1.1 && Math.abs(dx) < 16) { dens = Math.max(dens, 0.8); tone = dy - tyc > 0.2 ? 1 : 0.5; g = 1; R = 22; kind = 2; }
      const cz = Math.hypot(dx, dy - 66);
      if (cz > 16 && cz < 19.5 && dy > 46 && Math.abs(dx) < 24) { dens = 0.9; tone = cz < 17.5 ? 0 : 0.5; g = 1; R = 46; kind = 2; }
    }
    if (a < 1.6 || rand() > dens) continue;
    const s = pitch * 0.8 * (rand() < 0.15 ? 1.25 : 1);
    out.push(x, y, 0, s, tone, g, g ? 0.4 + 0.6 * Math.min(1, a / 50) : 0.4 * rand(), g ? R : x, g ? Math.atan2(y, x) : y, kind, 0);
  }
  for (let gy = -sunR; gy <= sunR; gy += pitch * 0.85) for (let gx = -sunR; gx <= sunR; gx += pitch * 0.85) if (Math.hypot(gx, gy) < sunR && rand() < 0.92) out.push(gx, gy, 1, pitch * 0.8, 1, 2, 0);
  return out.done('halo', [
    {name: 'veil', motion: 'stream: x += wind*t', params: {}},
    {name: 'rings', motion: 'ring: radius grows to anim[0] (deg) at birth; position = D*tan(r)*(cos anim[1], sin anim[1])', params: {D}},
    {name: 'sun', motion: 'none', params: {}}
  ], o.place);
}

/* ======================================================================================================== punch */
/** PUNCH HOLE: an altocumulus deck (cells r 5–7.5 on an 8.5 grid, at local y = 0) with fallstreak holes punched in it,
    a hanging comma-shaped plume of ice dots under each. holes: [x, z, R]. Seen from above (camera 60–150 units over it,
    the hole at your feet, the ground ink showing through) or from below (approved tableau).
    Group 0 deck `open`: anim = [signed distance to the nearest hole's edge, angle about that hole, hole index, 0]:
      grow R(t): dots whose distance < R(t) − R are pushed out radially (rim crowds) then vanish; rim dots (d < 9)
      take the accent ink at peak.
    Group 1 plume `fall`: anim = [hole index, t along plume 0..1, 0, 0]: dots sink by fall·t and fan out with t. */
export function punchHole(seed: number, cam: Camera, o: {place: Placement; holes: [number, number, number][]; z0?: number; z1?: number; widen?: number; plumes?: boolean}): ShowEvent {
  const rand = mulberry32(seed * 1559 + 19), out = new Out();
  const hd = (x: number, z: number): [number, number, number] => {
    let m = 1e9, bi = 0, ang = 0;
    o.holes.forEach(([hx, hz, R], i) => { const d = Math.hypot(x - hx, z - hz) - R * (1 + 0.025 * Math.sin(Math.atan2(z - hz, x - hx) * 7)); if (d < m) { m = d; bi = i; ang = Math.atan2(z - hz, x - hx); } });
    return [m, ang, bi];
  };
  const roots: Puff[] = [];
  for (let z = o.z0 ?? 40; z > (o.z1 ?? -1300);) {
    const sp = 8.5, half = (o.widen ?? 1) * Math.abs(z) + 160;
    for (let x = -half; x < half; x += sp * rand.range(0.85, 1.15)) {
      const m = fbm(x / 110, 0.5, z / 110, 1109) + 0.3 * fbm(x / 26, 2.5, z / 26, 1110);
      if (m > 0.16) continue;
      const d = hd(x, z)[0];
      if (d < 0) continue;
      const r = rand.range(5, 7.5) * (d < 14 ? 0.6 + 0.4 * d / 14 : 1);
      roots.push({x: x + rand.range(-0.3, 0.3) * sp, y: r * 0.6 + 3 * fbm(x / 90, 3, z / 90, 1111), z: z + rand.range(-0.3, 0.3) * sp, r, tone: rand()});
    }
    z -= sp * rand.range(0.85, 1.1);
  }
  const b = toneBody({seed: 1101 + seed, sun: norm([0.25, 0.75, 0.5]), pitchPx: 6.2, bias: 0.1, contrast: 3.2, inkBand: 0.32, toneScale: 90, tilt: [0.15, -0.2, 0.6],
    rules: {shell: 0.36, inner: 0.05, halo: 0.02, innerDepth: 2, patchScale: 5, patchAmt: 0.8, strays: 0}, noiseAmp: 0.8, noiseScale: 2.5});
  b.puffs = roots.concat(billow(rand, roots, {gens: 1, kids: 3, up: 0.7}));
  b.thin = [200, Math.abs(o.z1 ?? 1300), 0.18];
  sampleLocal(b, o.place, cam, seed, 0, (x, y, z, s, t) => { const [d, a, i] = hd(x, z); out.push(x, y, z, s, t, 0, Math.min(1, Math.max(0, 1 - d / 400)) * 0.3 + 0.7 * rand() * 0.2, d, a, i, 0); });
  if (o.plumes ?? true) o.holes.forEach(([hx, hz, R], k) => {
    const f = toneBody({seed: 1120 + k + seed, sun: norm([0.25, 0.75, 0.5]), pitchPx: 6, bias: 0, contrast: 2.6, inkBand: 0.4, toneScale: 30, tilt: [0.2, 0.3, rand()],
      rules: {shell: 0.45, inner: 0.05, halo: 0.03, innerDepth: 2, patchScale: 4, patchAmt: 0.85, strays: 0}, noiseAmp: 0.6, noiseScale: 2.5});
    const ps: Puff[] = [];
    for (let t = 0; t < 1; t += 0.02) {
      const y = 4 - t * R * 0.55, x = hx + R * 0.25 * Math.sin(t * 2.2) - t * t * R * 0.3, z = hz + t * R * 0.15, r = R * (0.2 - 0.12 * t);
      for (let j = 0; j < 3; j++) ps.push({x: x + rand.range(-1, 1) * r * 0.8, y: y + rand.range(-0.5, 0.5) * r, z: z + rand.range(-1, 1) * r * 0.8, r: r * rand.range(0.6, 1), tone: t});
    }
    f.puffs = ps;
    sampleLocal(f, o.place, cam, seed, 1 + k, (x, y, z, s, t) => out.push(x, y, z, s, t, 1, 0.6 + 0.4 * Math.min(1, -y / (R * 0.55)), k, Math.min(1, Math.max(0, -y / (R * 0.55))), 0, 0));
  });
  return out.done('punchHole', [
    {name: 'deck', motion: 'open: hole radius R(t); dots with anim[0] < R(t)-R pushed out along anim[1], then gone', params: {holes: o.holes.flat()}},
    {name: 'plume', motion: 'fall: y -= fall*t*anim[1]; fan out with anim[1]', params: {}}
  ], o.place);
}

/* ======================================================================================================== massif */
/** MASSIF (added for the live sky): a cumulus mountain, broad and many-lobed, clearly wider than tall: `crowns`
    overlapping heaps across the width at different heights (stepped, ragged, flattened tops), never a column.
    Local frame: y up, base at y = 0, width along x (centred), depth along z. Sizes: w 500–1400, h ≤ 0.55·w.
    Group 0 `bud`: anim = [crown, x / (w/2), y / h, 0]; birth = 0.75·(height in four steps) + 0.25·distance from the
    centre: a broad low base first, each step spreading outward before the next rises, so the massif is a wide dome at
    every stage of its arrival and no narrow upright part ever stands alone. */
export function massif(seed: number, cam: Camera, o: {place: Placement; w: number; h: number; d?: number; crowns?: number}): ShowEvent {
  const rand = mulberry32(seed * 8513 + 29), out = new Out();
  const n = o.crowns ?? 5, d = o.d ?? o.w * 0.45, ps: Puff[] = [];
  for (let k = 0; k < n; k++) {
    const u = n === 1 ? 0 : k / (n - 1) * 2 - 1;
    // Crowns: highest a little off centre, lower toward the ends; each crown wider than tall.
    const hk = o.h * (0.55 + 0.45 * (1 - Math.abs(u + 0.2 * rand.range(-1, 1))) ** 1.3) * rand.range(0.85, 1.05);
    const wk = Math.max(hk * 1.6, o.w / n * 1.7);
    const cx = u * (o.w / 2 - wk * 0.4), cz = rand.range(-0.25, 0.25) * d;
    const cps = heap(rand, {x: cx, y: rand.range(0, 0.12) * o.h, z: cz, w: wk, h: hk, d: d * rand.range(0.7, 1), towers: 0, gens: 3, kids: 4, up: 0.45, minR: o.w / 140});
    for (const p of cps) { p.tone = k; ps.push(p); }
  }
  const b = toneBody({seed: 900 + seed, sun: norm([-0.45, 0.7, 0.55]), pitchPx: PITCH, bias: 0.08, contrast: 2.8, inkBand: 0.35, toneScale: o.w / 12,
    tilt: [rand.range(-0.2, 0.2), 0.16, rand.range(-1, 1)], rules: towerRules(o.w / 3, 0.45), noiseAmp: o.w / 400, noiseScale: o.w / 90});
  b.puffs = ps; b.baseY = -2; b.baseRag = 0.5;
  sampleLocal(b, o.place, cam, seed, 0, (x, y, z, s, t) => {
    const fx = Math.min(1, Math.abs(x) / (o.w / 2)), fy = Math.min(1, Math.max(0, y / o.h));
    out.push(x, y, z, s, t, 0, 0.75 * Math.min(0.75, Math.floor(fy * 4) / 4) + 0.25 * fx * 0.9 + 0.025 * rand(), 0, x / (o.w / 2), fy, 0);
  });
  return out.done('massif', [{name: 'body', motion: 'bud: birth = 0.5 height + 0.5 distance from the centre', params: {w: o.w, h: o.h}}], o.place);
}
