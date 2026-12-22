/* Cumulus ink colour flow: travelling the colour chain (ink-deals.ts) continuously.

   A look's chain gives grounds G0 (the base), G1, G2 … and cloud deals D0 (the base), D1, D2 …, where Dj was dealt on
   G(j-1) and is allowed on Gj. A continuous colour phase c (always advancing; faster the more is played) drives both:
     clouds  each dot's local phase L = c + a broad slow wave across the frame + note pushes; it blends from its ink in
             deal floor(L) to its ink in the next deal as L crosses its own threshold (a soft stipple front);
     ground  phase c − 0.5 (staggered half a step), eased between consecutive grounds with a short rest at each ink,
             mixed in OKLCh along the shorter hue arc so the in-between colours keep their chroma (never grey or muddy).
   So while the clouds move from Dj to Dj+1 the ground is settling into Gj or leaving it: both deals are allowed there.
   The ground is always one flat colour across the frame. */
import type {RGB} from './palettes.js';
import type {Chain, Deal} from './ink-deals.js';
import type {InkName} from './looks-ink.js';
import {inkRGB} from './looks-ink.js';

/* ---- OKLab ---- */
const toLin = (v: number): number => (v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4));
const toSrgb = (v: number): number => (v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055);
export function oklab(c: RGB): [number, number, number] {
  const r = toLin(c[0]), g = toLin(c[1]), b = toLin(c[2]);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}
export function fromOklab(o: [number, number, number]): RGB {
  const l = (o[0] + 0.3963377774 * o[1] + 0.2158037573 * o[2]) ** 3, m = (o[0] - 0.1055613458 * o[1] - 0.0638541728 * o[2]) ** 3, s = (o[0] - 0.0894841775 * o[1] - 1.291485548 * o[2]) ** 3;
  const r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;
  const cl = (v: number): number => Math.min(1, Math.max(0, toSrgb(Math.min(1, Math.max(0, v)))));
  return [cl(r), cl(g), cl(b)];
}
/** a → b at t in OKLCh along the shorter hue arc (`long`: the other way round; OKLab when either end is nearly grey). */
export function glide(a: RGB, b: RGB, t: number, long = false): RGB {
  if (t <= 0) return a;
  if (t >= 1) return b;
  const A = oklab(a), B = oklab(b);
  const ca = Math.hypot(A[1], A[2]), cb = Math.hypot(B[1], B[2]);
  if (ca < 0.04 || cb < 0.04) return fromOklab([A[0] + (B[0] - A[0]) * t, A[1] + (B[1] - A[1]) * t, A[2] + (B[2] - A[2]) * t]);
  const ha = Math.atan2(A[2], A[1]);
  let dh = Math.atan2(B[2], B[1]) - ha;
  if (dh > Math.PI) dh -= 2 * Math.PI;
  if (dh < -Math.PI) dh += 2 * Math.PI;
  if (long) dh -= Math.sign(dh || 1) * 2 * Math.PI;
  const L = A[0] + (B[0] - A[0]) * t, C = ca + (cb - ca) * t, h = ha + dh * t;
  return fromOklab([L, C * Math.cos(h), C * Math.sin(h)]);
}

const lumRGB = (x: RGB): number => 0.2126 * toLin(x[0]) + 0.7152 * toLin(x[1]) + 0.0722 * toLin(x[2]);
const contrastRGB = (a: RGB, b: RGB): number => { const x = lumRGB(a), y = lumRGB(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
/** Which way round the hue wheel a ground glide goes, and the lowest contrast of its in-between grounds with `lits`
    (the clouds' lit inks while it runs). Dark warm in-betweens read as brown (mud): the way with fewer of them wins;
    otherwise the way with more contrast (the short way unless the long way is clearly better). */
export function glideChoice(a: RGB, b: RGB, lits: RGB[]): {long: boolean; min: number} {
  const worst = (lng: boolean): number => { let m = 99; for (let i = 1; i < 10; i++) { const g = glide(a, b, i / 10, lng); for (const l of lits) m = Math.min(m, contrastRGB(g, l)); } return m; };
  const muddy = (lng: boolean): number => { let m = 0; for (let i = 1; i < 10; i++) { const o = oklab(glide(a, b, i / 10, lng)), C = Math.hypot(o[1], o[2]), h = Math.atan2(o[2], o[1]) * 180 / Math.PI; if (o[0] < 0.62 && C > 0.04 && h > 35 && h < 115) m++; } return m; };
  const s = worst(false), l = worst(true), ms = muddy(false), ml = muddy(true);
  const long = ms !== ml ? ml < ms : l > s + 0.3 && s < 2;
  return {long, min: long ? l : s};
}

/* ---- the flow of one look ---- */
export interface Flow { grounds: InkName[]; groundRGB: RGB[]; deals: Deal[]; long: boolean[]; minContrast: number[] }
export function flowOf(chain: Chain): Flow {
  const grounds: InkName[] = [chain.approvedGround], deals: Deal[] = [chain.deal0];
  for (const s of chain.steps) { if (s.kind === 'ground') grounds.push(s.ground); else deals.push(s.deal); }
  // Keep them paired: deal j and ground j.
  const n = Math.min(grounds.length, deals.length);
  const groundRGB = grounds.slice(0, n).map(g => inkRGB(g)), ds = deals.slice(0, n);
  // Each ground glide G(k) → G(k+1) runs while the clouds are mostly in deal k+1 (then k+2): it goes the way round the
  // hue wheel whose in-between grounds keep the most contrast with those clouds' lit inks (the short way unless the long
  // way is clearly better).
  const long: boolean[] = [], minContrast: number[] = [];
  for (let k = 0; k + 1 < n; k++) {
    const lits: RGB[] = [];
    for (const d of [ds[k + 1], ds[k + 2]]) if (d?.pairs) for (const p of d.pairs) lits.push(inkRGB(p[0]));
    const g = glideChoice(groundRGB[k], groundRGB[k + 1], lits);
    long.push(g.long); minContrast.push(g.min);
  }
  return {grounds: grounds.slice(0, n), groundRGB, deals: ds, long, minContrast};
}
/** Ease between two inks with a short rest at each (rest share at each end of a step). */
export const REST = 0.04;
export function restEase(u: number): number {
  const v = Math.min(1, Math.max(0, (u - REST) / (1 - 2 * REST)));
  return v * v * (3 - 2 * v);   // smoothstep: eased, but it never sits on an ink for long
}
/** The ground at colour phase c (it runs half a step behind the clouds). */
export function groundAt(f: Flow, c: number): RGB {
  const g = Math.max(0, Math.min(f.groundRGB.length - 1.0001, c - 0.5));
  const k = Math.floor(g);
  return glide(f.groundRGB[k], f.groundRGB[k + 1] ?? f.groundRGB[k], restEase(g - k), f.long[k] ?? false);
}

/* ---- a dot's colour (the shader's, mirrored for checks) ---- */
// BLEND_HALF: a dot crosses from one ink to the next over 0.2 of a step (about 2.4 s at steady playing; ~0.45 s when a
// note's push carries it, whose ramp is at most ~0.45 steps a second).
export const WAVE_AMP = 0.5, WAVE_OMEGA = 0.02, BLEND_HALF = 0.1, TH_LO = 0.25, TH_SPAN = 0.5;
/** How long a note's push takes to ramp in at a dot once its front arrives (longer for a bigger push). */
export const pushRamp = (lead: number): number => 0.6 + 1.5 * lead;
function hu(x: number): number {
  x ^= x >>> 16; x = Math.imul(x, 0x7feb352d); x ^= x >>> 15; x = Math.imul(x, 0x846ca68b); x ^= x >>> 16;
  return x >>> 0;
}
/** The shader's h01(id, s). */
export function h01(id: number, s: number): number { return (hu((Math.imul(id, 0x9e3779b1) + Math.imul(s, 0x85ebca6b)) >>> 0) >>> 8) / 16777216; }
export const smoothstep = (a: number, b: number, x: number): number => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
/** The broad wave: half-height screen position n, look time t, colour phase c, group. */
export function wave(nx: number, ny: number, t: number, c: number, group: number, aspect: number): number {
  const lambda = 2 * aspect, a = 0.5;   // a diagonal, about one frame width long
  const arg = 2 * Math.PI * (nx * Math.cos(a) + ny * Math.sin(a)) / lambda - WAVE_OMEGA * t + group * 0.5;
  return WAVE_AMP * Math.min(1, c / 1.5) * Math.sin(arg);   // eased in over the first 1.5 steps: the look enters on its base colours
}
