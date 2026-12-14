/* Cumulus live sky: formation templates for the takeover scene (sky-scene.ts).

   A template is one formation's whole sky, built once (in a worker, cached) from the show-events library with the
   approved inside shots' layouts and cameras: cumulus massifs standing round you, within the mackerel rows, rollers breaking over you,
   flying down a cloud street. Plus two ENGULF decks around the camera (a floor below and a ceiling above, mirrored)
   that close in as the layer matures. Every dot carries everything the shader needs to move it, so instances of a
   template (the layers) share its buffers and only their build state (born, leaves, forced ink) changes.

   Per dot (5 vec4 attributes):
     P  world x, y, z, world size
     M  tone class (0 shade, 1 lit, 2 accent: which of its piece's three dealt inks the dot wears),
        motion kind, birth (0..1 arrival order inside its event), density rank (0..1: shown when below the layer's
        density)
     A, X1, X2  motion data by kind:
        0 drift      (decks, massifs, roller layers)
        1 column     A = (x, z, y0, y1): y climbs and loops
        2 fountain   A = (τ, T), X1 = (p0, g), X2 = (v): p(τ) = p0 + vτ − (0, gτ², 0), τ loops
        3 curl       A = (r/R0), X1 = (crest centre), X2 = (roll axis): inner dots curl over after the crest arrives
        4 wave       A = (x, z local), X1 = (amplitude, width, lift sign): travelling packets lift rows and recolour
        5 stream     A = (along), X1 = (near along, length, speed, origin z): the street streams toward you, wrapping
        6, 7 engulf  A = (order): the floor rises / the ceiling sinks into place as the layer closes
   Roles: an A-piece is lit A with shade B (the winning formations); a B-piece is lit B with shade C (the next sky's
   clouds: they stay standing when A becomes the ground); an accent piece is lit C with shade D. Accents by part:
   (round 8) inks are dealt per piece by the scene; dots carry a tone class (see below). No columns or fountains:
   the library's tower is not used (its shaft and crown spray read as a phallus; the owner rejected it). */
import {hash32, mulberry32} from '../gl/random.js';
import {camera, fbm, inkIndex, type Camera, type V3} from './looks-build.js';
import {cloudStreet, deck, mackerelField, massif, rollerTrain, type ShowEvent} from './show-events.js';

/** Bump when anything that shapes a template changes (the baked files and the IndexedDB cache carry it). */
export const TEMPLATE_VERSION = 'sky-t11';
export type Formation = 'massifs' | 'mackerel' | 'rollers' | 'street';
export const FORMATIONS: Formation[] = ['massifs', 'mackerel', 'rollers', 'street'];
export interface CamSpec { pos: V3; pitch: number; fov: number; yaw: number }
/** The approved inside shots' viewpoints (inside-page.ts): in or just above the clouds. */
export const CAMS: Record<Formation, CamSpec> = {
  massifs: {pos: [0, 30, 0], pitch: 11, fov: 72, yaw: 0},
  mackerel: {pos: [0, -3, 0], pitch: 7, fov: 72, yaw: 0},
  rollers: {pos: [0, 8, 0], pitch: 13, fov: 74, yaw: 3},
  street: {pos: [0, 0, 0], pitch: 5, fov: 72, yaw: 0}
};
export function camOf(s: CamSpec): Camera {
  const y = s.yaw * Math.PI / 180, p = s.pitch * Math.PI / 180;
  return camera(s.pos, [s.pos[0] - Math.sin(y) * 100, s.pos[1] + Math.tan(p) * 100, s.pos[2] - Math.cos(y) * 100], s.fov);
}

export interface EventInfo { name: string; compact: boolean; start: number; count: number }
export interface Template {
  kind: Formation; n: number; cam: CamSpec;
  P: Float32Array; M: Float32Array; A: Float32Array; X1: Float32Array; X2: Float32Array;
  /** Event per dot, and the rest screen position (x, y in half-heights, y up) and depth per dot. */
  ev: Uint16Array; S: Float32Array; seed: Uint8Array;
  events: EventInfo[]; buildMs: number;
}

const D2R = Math.PI / 180;
interface Part { ev: ShowEvent; compact: boolean; role: (e: ShowEvent, i: number) => number; engulf?: 'floor' | 'lens' | 'back'; camY?: number; speed?: number; accent?: (e: ShowEvent, i: number) => boolean }
/** The LENS: cloud right around the camera, two shells (40–70 and 110–170 units) stratified over the whole view so
    that, shown with large dots, it closes the frame; it arrives last, from the frame's edges and bottom inward, in
    lobes. Local = world, the camera at its own position. */
function lens(seed: number, cam: Camera): ShowEvent {
  const rand = mulberry32(seed * 131 + 7), tanY = Math.tan(cam.fovY / 2), tanX = tanY * cam.aspect;
  const pos: number[] = [], size: number[] = [], tone: number[] = [], anim: number[] = [];
  const step = 0.022;
  for (const [r0, r1] of [[40, 70], [110, 170]]) for (let v = -1.08; v < 1.08; v += step) for (let u = -tanX / tanY * 1.08; u < tanX / tanY * 1.08; u += step) {
    const x = (u + (rand() - 0.5) * step) * tanY, y = (v + (rand() - 0.5) * step) * tanY, r = r0 + (r1 - r0) * rand();
    const d = Math.hypot(x, y, 1);
    const w: V3 = [cam.pos[0] + (cam.right[0] * x + cam.up[0] * y + cam.fwd[0]) / d * r, cam.pos[1] + (cam.right[1] * x + cam.up[1] * y + cam.fwd[1]) / d * r, cam.pos[2] + (cam.right[2] * x + cam.up[2] * y + cam.fwd[2]) / d * r];
    const edge = Math.max(Math.abs(u) / (tanX / tanY), Math.max(0, -v));
    const order = 0.55 * (1 - Math.min(1, edge)) + 0.45 * (fbm(u * 1.3 + 17.3, v * 1.3 + 5.1, r0 / 100 + 2.2, 1401 + seed, 3) * 0.9 + 0.5);
    pos.push(...w); size.push(r * 0.05); tone.push(rand()); anim.push(Math.min(1, Math.max(0, order)), 0, 0, 0);
  }
  const n = size.length;
  return {name: 'lens', n, pos: Float32Array.from(pos), size: Float32Array.from(size), tone: Float32Array.from(tone), group: new Uint8Array(n), birth: new Float32Array(n), anim: Float32Array.from(anim),
    groups: [{name: 'lens', motion: 'lens', params: {}}], place: {origin: [0, 0, 0]}};
}

/* Each dot has a tone CLASS: 0 shade, 1 lit, 2 accent (structural: crown caps, every fourth mackerel row, a roller's
   inner coil, a street cloud's lee band, the decks' terminator band). The layer deals each piece three inks of its
   four (lit, shade, accent), so the class picks the dot's ink. */
const midBand = (e: ShowEvent, i: number): boolean => e.tone[i] > 0.42 && e.tone[i] < 0.56;
const lee = (e: ShowEvent, i: number): boolean => e.tone[i] > 0.3 && e.tone[i] < 0.55;

function parts(kind: Formation, cam: Camera, cy: number): Part[] {
  const A = (): number => 0;
  const engulf = (seed: number): Part[] => {
    const floor = deck(seed, cam, {place: {origin: [0, cy - 26, 0]}, z0: -4, z1: -2200, shell: 0.42});
    return [{ev: floor, compact: false, role: A, engulf: 'floor', camY: cy}, {ev: lens(seed, cam), compact: false, role: A, engulf: 'lens', camY: cy}];
  };
  if (kind === 'massifs') {
    // Cumulus massifs standing on the deck around you: broad, many-lobed, wider than tall; one B massif and a far
    // accent one. Sunlit crown rims take the first accent.
    // Accent: the sunlit caps of the upper crowns.
    const cap = (e: ShowEvent, i: number): boolean => e.anim[i * 4 + 2] > 0.58 && e.tone[i] > 0.5;
    const m = (seed: number, x: number, z: number, w: number, h: number, crowns: number, role: number): Part => ({
      ev: massif(seed, cam, {place: {origin: [x, 0, z]}, w, h, crowns}), compact: true, role: () => role, accent: cap});
    return [
      {ev: deck(3, cam, {z1: -2200}), compact: false, role: A, accent: midBand},
      m(31, -480, -340, 920, 460, 5, 0), m(32, 520, -480, 1040, 520, 6, 1), m(33, -40, -1000, 1520, 760, 7, 0),
      m(34, -1300, -1300, 1400, 640, 6, 0), m(35, 1250, -1450, 1300, 600, 6, 2), m(36, 100, -2300, 1900, 700, 8, 1),
      ...engulf(301)
    ];
  }
  if (kind === 'mackerel') {
    const interference = (x: number, z: number): number => Math.sin(z / 60 + 0.5) + Math.sin((x * 0.866 + z * 0.5) / 52 + 1.7) + Math.sin((x * -0.866 + z * 0.5) / 66 + 2.9);
    const ev = mackerelField(9, cam, {place: {origin: [0, 0, 0]}, z0: 30, z1: -2200, row: 17, across: 13, r: 1.3, widen: 1.9, lift: (x, z) => 9 * interference(x, z)});
    const low = mackerelField(19, cam, {place: {origin: [0, -75, 0]}, z0: 0, z1: -2400, row: 22, across: 17, r: 1.7, widen: 1.9, gapT: 0.3, gapS: 170, lift: (x, z) => 12 * interference(x * 0.8, z * 0.8)});
    // Accent: every fourth row.
    const row = (e: ShowEvent, i: number): boolean => Math.round(e.anim[i * 4]) % 4 === 1;
    return [
      {ev: low, compact: false, role: A, accent: row},
      {ev, compact: false, role: A, accent: row},
      ...engulf(501)
    ];
  }
  if (kind === 'rollers') {
    return [
      {ev: deck(5, cam, {place: {origin: [0, -40, 0]}, z1: -340, shell: 0.5}), compact: false, role: A, accent: midBand},
      {ev: rollerTrain(5, cam, {place: {origin: [-700, 0, -400]}, n: 5, dx: 360, R0: 150, turns: 1.05, len: 120, slice: 0.1}), compact: true, role: A},
      {ev: rollerTrain(6, cam, {place: {origin: [-1150, 60, -1450]}, n: 8, dx: 320, R0: 125, turns: 0.95, len: 280, slice: 0.14}), compact: true, role: () => 1},
      {ev: rollerTrain(7, cam, {place: {origin: [-2100, 150, -2700]}, n: 11, dx: 400, R0: 150, turns: 0.9, len: 380, slice: 0.16}), compact: true, role: A},
      ...engulf(701)
    ];
  }
  // street
  const lanes = [-120, 120, -330, 330, -560, 560];
  return [
    {ev: deck(1, cam, {place: {origin: [0, -260, 0]}, z1: -2600, shell: 0.34, scale: 1.6}), compact: false, role: A, accent: midBand},
    {ev: cloudStreet(1, cam, {place: {origin: [0, -34, 0]}, lanes, z0: -20, z1: -3200, gap: [95, 140], w: [95, 150], h: [55, 105], towerChance: 0}), compact: false,
      role: A, speed: 22, accent: lee},
    {ev: cloudStreet(12, cam, {place: {origin: [0, 150, 0]}, lanes: [-230, 230, -520, 520], z0: -60, z1: -3200, gap: [110, 160], w: [110, 170], h: [40, 80], towerChance: 0}), compact: false, role: A, speed: 22, accent: lee},
    ...engulf(101)
  ];
}

export function buildTemplate(kind: Formation, now: () => number = () => 0): Template {
  const t0 = now();
  const spec = CAMS[kind], cam = camOf(spec), cy = spec.pos[1];
  const ps = parts(kind, cam, cy);
  // Where the formations, fully built and grown for closing, already cover the frame, the lens is not needed: keep
  // its dots only over the openings.
  {
    const GX = 96, GY = 54, cov = new Float32Array(GX * GY), tanY = Math.tan(cam.fovY / 2), F = 810 / tanY, cell = (2880 / GX) * (1620 / GY);
    for (const p of ps) {
      if (p.engulf === 'lens') continue;
      const e = p.ev, c = Math.cos(e.place.yaw ?? 0), sn = Math.sin(e.place.yaw ?? 0), [ox, oy, oz] = e.place.origin;
      for (let i = 0; i < e.n; i++) {
        if (e.group[i] === 2 || (p.engulf && e.tone[i] < 0)) continue;
        const x = e.pos[i * 3], y = e.pos[i * 3 + 1], z = e.pos[i * 3 + 2];
        const rx = ox + c * x + sn * z - cam.pos[0], ry = oy + y - cam.pos[1], rz = oz - sn * x + c * z - cam.pos[2];
        const zc = rx * cam.fwd[0] + ry * cam.fwd[1] + rz * cam.fwd[2];
        if (zc < 1) continue;
        const sx = (rx * cam.right[0] + ry * cam.right[1] + rz * cam.right[2]) / zc / tanY / cam.aspect, sy = (rx * cam.up[0] + ry * cam.up[1] + rz * cam.up[2]) / zc / tanY;
        const gx = Math.floor((sx + 1) / 2 * GX), gy = Math.floor((1 - sy) / 2 * GY);
        if (gx < 0 || gx >= GX || gy < 0 || gy >= GY) continue;
        const px = Math.min(11.2, Math.max(3.5, e.size[i] * F / zc)) * 1.8;
        cov[gy * GX + gx] += px * px / cell * 0.6;      // 0.6: overlap
      }
    }
    const lp = ps.find(p => p.engulf === 'lens');
    // The whole lens also goes BEHIND everything (drawn first): wherever the formations still leave the ground open
    // at the end, it closes it; the filtered lens closes the true openings in front.
    if (lp) ps.push({...lp, engulf: 'back'});
    if (lp) {
      const e = lp.ev, keep: number[] = [];
      for (let i = 0; i < e.n; i++) {
        const rx = e.pos[i * 3] - cam.pos[0], ry = e.pos[i * 3 + 1] - cam.pos[1], rz = e.pos[i * 3 + 2] - cam.pos[2];
        const zc = rx * cam.fwd[0] + ry * cam.fwd[1] + rz * cam.fwd[2];
        const sx = (rx * cam.right[0] + ry * cam.right[1] + rz * cam.right[2]) / zc / tanY / cam.aspect, sy = (rx * cam.up[0] + ry * cam.up[1] + rz * cam.up[2]) / zc / tanY;
        const gx = Math.floor((sx + 1) / 2 * GX), gy = Math.floor((1 - sy) / 2 * GY);
        const c2 = gx >= 0 && gx < GX && gy >= 0 && gy < GY ? cov[gy * GX + gx] : 0;
        if (c2 < 0.75) keep.push(i);
      }
      const pick = (arr: Float32Array | Uint8Array, w: number): Float32Array => { const o = new Float32Array(keep.length * w); keep.forEach((i, j) => { for (let q = 0; q < w; q++) o[j * w + q] = arr[i * w + q]; }); return o; };
      lp.ev = {...e, n: keep.length, pos: pick(e.pos, 3), size: pick(e.size, 1), tone: pick(e.tone, 1), group: new Uint8Array(keep.length), birth: new Float32Array(keep.length), anim: pick(e.anim, 4)};
    }
  }
  let n = 0;
  for (const p of ps) n += p.ev.n;
  // Gather, then sort far to near (painter's order, as the stills).
  const order = new Int32Array(n), dist = new Float32Array(n), src = new Int32Array(n * 2);
  let k = 0;
  ps.forEach((p, pi) => {
    const e = p.ev, c = Math.cos(e.place.yaw ?? 0), s = Math.sin(e.place.yaw ?? 0), [ox, oy, oz] = e.place.origin;
    for (let i = 0; i < e.n; i++) {
      const x = e.pos[i * 3], y = e.pos[i * 3 + 1], z = e.pos[i * 3 + 2];
      const wx = ox + c * x + s * z, wy = oy + y, wz = oz - s * x + c * z;
      dist[k] = p.engulf === 'back' ? 1e9 : Math.hypot(wx - cam.pos[0], wy - cam.pos[1], wz - cam.pos[2]);
      src[k * 2] = pi; src[k * 2 + 1] = i; order[k] = k; k++;
    }
  });
  order.sort((a, b) => dist[b] - dist[a]);
  const P = new Float32Array(n * 4), M = new Float32Array(n * 4), A = new Float32Array(n * 4), X1 = new Float32Array(n * 4), X2 = new Float32Array(n * 4);
  const ev = new Uint16Array(n), S = new Float32Array(n * 3), seed = new Uint8Array(n);
  const rand = mulberry32(4242 + FORMATIONS.indexOf(kind));
  const tanY = Math.tan(cam.fovY / 2), tanX = tanY * cam.aspect;
  // Engulf order fields per part: near first plus large lobes.
  for (let j = 0; j < n; j++) {
    const kk = order[j], pi = src[kk * 2], i = src[kk * 2 + 1], p = ps[pi], e = p.ev;
    const c = Math.cos(e.place.yaw ?? 0), s = Math.sin(e.place.yaw ?? 0), [ox, oy, oz] = e.place.origin;
    const x = e.pos[i * 3], y = e.pos[i * 3 + 1], z = e.pos[i * 3 + 2];
    const wx = ox + c * x + s * z, wy = oy + y, wz = oz - s * x + c * z;
    P[j * 4] = wx; P[j * 4 + 1] = wy; P[j * 4 + 2] = wz; P[j * 4 + 3] = e.size[i];
    const g = e.group[i];
    // Shade only in the darker part (bodies read as their lit ink, shade underneath, as in the approved stills).
    let slot = inkIndex(2, Math.min(1, e.tone[i] + (kind === 'mackerel' ? 0.2 : 0.42)), 0.4, rand());
    if (p.accent?.(e, i)) slot = 2;
    let kindM = 0;
    const a = e.anim, mo = e.groups[g]?.motion ?? '';
    if (p.engulf === 'lens' || p.engulf === 'back') {
      kindM = 8; slot = 1;
      // Rank the order (uniform 0..1) so the lens closes at an even pace.
      A[j * 4] = e.anim[i * 4];
    } else if (p.engulf) {
      kindM = 6;
      // Sparse shade only: the engulfing cloud is the winning ink.
      slot = e.tone[i] < 0.18 ? 0 : 1;
      const d = Math.min(1, Math.hypot(wx - cam.pos[0], wz - cam.pos[2]) / 2200);
      A[j * 4] = Math.min(1, Math.max(0, 0.5 * Math.sqrt(d) + 0.5 * (fbm(wx / 260 + 37.1, wy / 400 + 11.3, wz / 260 - 19.7, 1301) * 0.9 + 0.5)));
    } else if (mo.startsWith('stream: y')) {
      kindM = 1; A.set([ox + a[i * 4], a[i * 4 + 1] + oz, a[i * 4 + 2] + oy, a[i * 4 + 3] + oy], j * 4);
    } else if (mo.startsWith('ballistic')) {
      kindM = 2;
      const arcs = e.groups[g].params.arcs as number[], ai = a[i * 4] * 7;
      A.set([a[i * 4 + 1], a[i * 4 + 2], 0, 0], j * 4);
      X1.set([ox + arcs[ai], oy + arcs[ai + 1], oz + arcs[ai + 2], arcs[ai + 6]], j * 4);
      X2.set([arcs[ai + 3], arcs[ai + 4], arcs[ai + 5], 0], j * 4);
    } else if (mo.startsWith('curl')) {
      kindM = 3;
      const cents = e.groups[g].params.centres as number[], ci = a[i * 4], cx = a[i * 4 + 1], cyy = a[i * 4 + 2], R0 = cents[ci * 3 + 2];
      const rn = Math.hypot(x - cx, y - cyy) / R0;
      if (rn < 0.42 && slot === 1) slot = 2;   // the inner coil
      A.set([rn, 0, 0, 0], j * 4);
      X1.set([ox + c * cx + s * z, oy + cyy, oz - s * cx + c * z, 0], j * 4);
      X2.set([s, 0, c, 0], j * 4);
    } else if (mo.startsWith('wave')) {
      kindM = 4;
      A.set([a[i * 4 + 1], a[i * 4 + 2], 0, 0], j * 4);
      const amp = (e.groups[g].params.A as number), W = e.groups[g].params.W as number;
      X1.set([amp * 1.6, W, oy > cam.pos[1] ? -1 : 1, 0], j * 4);
    } else if (mo.startsWith('stream: z')) {
      kindM = 5;
      const len = e.groups[g].params.length as number;
      A.set([a[i * 4 + 1], 0, 0, 0], j * 4);
      X1.set([20, len, p.speed ?? 22, oz], j * 4);
    }
    // Roller crests arrive as a whole curl filling in (a limb rising alone first reads as an upright stub).
    const birth = kindM === 3 ? Math.min(1, 0.15 + 0.7 * (0.3 * Math.max(0, (e.birth[i] - 0.15) / 0.85) + 0.7 * rand())) : e.birth[i];
    M[j * 4] = slot; M[j * 4 + 1] = kindM; M[j * 4 + 2] = birth;
    M[j * 4 + 3] = kindM === 1 || kindM === 2 || kindM >= 6 ? 0 : rand();
    ev[j] = pi;
    // Rest screen position (half-heights, y up) and depth.
    const rx = wx - cam.pos[0], ry = wy - cam.pos[1], rz = wz - cam.pos[2];
    const zc = rx * cam.fwd[0] + ry * cam.fwd[1] + rz * cam.fwd[2];
    const sx = (rx * cam.right[0] + ry * cam.right[1] + rz * cam.right[2]) / Math.max(0.3, zc) / tanY;
    const sy = (rx * cam.up[0] + ry * cam.up[1] + rz * cam.up[2]) / Math.max(0.3, zc) / tanY;
    S[j * 3] = sx; S[j * 3 + 1] = sy; S[j * 3 + 2] = zc;
    // Seeds: wisps of the spatial parts where a low field over the frame is highest (~8 %), and the first
    // fifth of the compact formations.
    if (!p.engulf && Math.abs(sx) < tanX / tanY * 1.05 && Math.abs(sy) < 1.05) {
      const f = fbm(sx * 1.5 + 13.7, sy * 1.5 + 7.1, pi * 1.9 + 3.3, 919, 3);
      if (p.compact ? e.birth[i] < 0.12 && f > 0.05 : f > 0.32 && rand() < 0.8) seed[j] = 1;
    }
  }
  // The lens's order ranked 0..1 (it closes at an even pace with the layer's closing).
  const lensIdx: number[] = [];
  for (let j = 0; j < n; j++) if (M[j * 4 + 1] === 8) lensIdx.push(j);
  lensIdx.sort((a2, b2) => A[a2 * 4] - A[b2 * 4]).forEach((j, r) => { A[j * 4] = (r + 0.5) / lensIdx.length; });
  const events: EventInfo[] = ps.map((p, pi) => ({name: p.engulf ? 'engulf-' + p.engulf : p.ev.name, compact: p.compact, start: pi, count: p.ev.n}));
  return {kind, n, cam: spec, P, M, A, X1, X2, ev, S, seed, events, buildMs: Math.round(now() - t0)};
}
export const templateBuffers = (t: Template): ArrayBuffer[] => [t.P.buffer, t.M.buffer, t.A.buffer, t.X1.buffer, t.X2.buffer, t.ev.buffer, t.S.buffer, t.seed.buffer] as ArrayBuffer[];
export {D2R};

/* ---- baked templates: one binary file per formation (sky-bake.mjs writes them; the scene fetches them first) ----
   'SKY1', u32 header length, JSON header {version, kind, n, cam, events, buildMs}, padding to 4 bytes, then P, M, A,
   X1, X2 (n·4 float32 each), S (n·3 float32), ev (n uint16, padded to 4), seed (n uint8). */
export function encodeTemplate(t: Template): Uint8Array {
  const head = new TextEncoder().encode(JSON.stringify({version: TEMPLATE_VERSION, kind: t.kind, n: t.n, cam: t.cam, events: t.events, buildMs: t.buildMs}));
  const h0 = 8 + head.length, h = Math.ceil(h0 / 4) * 4, n = t.n, evBytes = Math.ceil(n * 2 / 4) * 4;
  const total = h + n * 16 * 5 + n * 12 + evBytes + n;
  const out = new Uint8Array(total), dv = new DataView(out.buffer);
  out.set([83, 75, 89, 49], 0); dv.setUint32(4, head.length, true); out.set(head, 8);
  let o = h;
  for (const arr of [t.P, t.M, t.A, t.X1, t.X2, t.S]) { out.set(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength), o); o += arr.byteLength; }
  out.set(new Uint8Array(t.ev.buffer, t.ev.byteOffset, t.ev.byteLength), o); o += evBytes;
  out.set(t.seed, o);
  return out;
}
export function decodeTemplate(buf: ArrayBuffer): Template | null {
  const u = new Uint8Array(buf);
  if (u.length < 8 || u[0] !== 83 || u[1] !== 75 || u[2] !== 89 || u[3] !== 49) return null;
  const len = new DataView(buf).getUint32(4, true);
  const head = JSON.parse(new TextDecoder().decode(u.subarray(8, 8 + len))) as {version: string; kind: Formation; n: number; cam: CamSpec; events: EventInfo[]; buildMs: number};
  if (head.version !== TEMPLATE_VERSION) return null;
  const n = head.n, h = Math.ceil((8 + len) / 4) * 4, evBytes = Math.ceil(n * 2 / 4) * 4;
  let o = h;
  const f = (k: number): Float32Array => { const a = new Float32Array(buf, o, n * k); o += n * k * 4; return a; };
  const P = f(4), M = f(4), A = f(4), X1 = f(4), X2 = f(4), S = f(3);
  const ev = new Uint16Array(buf, o, n); o += evBytes;
  const seed = new Uint8Array(buf, o, n);
  return {kind: head.kind, n, cam: head.cam, P, M, A, X1, X2, ev, S, seed, events: head.events, buildMs: head.buildMs};
}
