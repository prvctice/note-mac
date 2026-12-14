/* The approved Shimmer looks as parameter sets, one per look-dev script, and the morph between them.

   r9  streak_r9.py  rest: darker world, sparse round glowing dabs, round specks, hot cores
   r4  gust_r4.py    playing: dark storm grade, blobs broken apart, traced petal outlines
   r3  gust_r3.py    harder: bright, exposure-normalised per clip
   r2  gust_r2.py    peak: brightest, absolute emitters, blown highlights

   One intensity value (0 rest .. 1 peak) sits between two neighbouring keyframes. Scalars are interpolated; the parts
   whose structure differs between scripts (which score, which cells, absolute or relative emitters) are evaluated for
   both neighbours in the shader and mixed, so every keyframe still renders its script exactly. */

export interface Look {
  name: string;
  /** 1: r2's absolute emitter rule (fixed luminance/saturation thresholds); 0: the relative rule (rank + quantiles). */
  abs: number;
  /** Emitter score quantiles (relative rule). */
  qlo: number; qhi: number;
  /** Weight of the small-bright-detail term in the emitter mask. */
  peak: number;
  /** Which score: 0 = texture as a weight (r3/r4), 1 = texture as a gate (r9). */
  score: number;
  /** Cell break-up: 0 none, 9 or 13 px cells, with its smoothstep edges. */
  cells: number; cellLo: number; cellHi: number;
  /** Emitter gain before the defocus. */
  gain: number;
  /** Defocus: gaussian sigma (px at 1280 wide), gain of the blurred and of the sharp emitters. */
  sigma: number; g1: number; g0: number;
  /** World exposure: relative (k / median luminance) or absolute (k). */
  expoRelative: boolean; expo: number;
  /** Base curve: x / (x + a) * b. */
  baseA: number; baseB: number;
  /** Longest drag as a fraction of the width. */
  lmax: number;
  /** Dash brightness = sA + sB * gust. */
  sA: number; sB: number;
  /** Hot cores (r9). */
  hot: number;
  /** How much of the sharp world a full gust sweeps away. */
  keep: number;
  /** Fine layer weights: r2's lin specks, r3/r4's hue specks, r9's round specks. */
  fineAbs: number; fineHue: number; fineSpeck: number;
}

const common = {abs: 0, peak: 0.6, score: 0, cells: 0, cellLo: 0, cellHi: 1, gain: 1.6, sigma: 3.2, g1: 1.4, g0: 0.25,
  expoRelative: true, lmax: 0.16, sA: 0.6, sB: 1.6, hot: 0, keep: 0.75, fineAbs: 0, fineHue: 1, fineSpeck: 0};

export const LOOKS: Record<string, Look> = {
  r9: {...common, name: 'r9', qlo: 0.9, qhi: 0.99, peak: 0.25, score: 1, cells: 13, cellLo: 0.5, cellHi: 0.68, sigma: 2.6, g1: 3.6, g0: 0,
    expo: 0.010, baseA: 0.06, baseB: 0.14, lmax: 0.15, sA: 0.45, sB: 2.8, hot: 1, keep: 0.9, fineHue: 0, fineSpeck: 1},
  r4: {...common, name: 'r4', qlo: 0.84, qhi: 0.985, cells: 9, cellLo: 0.45, cellHi: 0.7, expo: 0.010, baseA: 0.06, baseB: 0.14},
  r3: {...common, name: 'r3', qlo: 0.72, qhi: 0.97, gain: 2.2, expo: 0.045, baseA: 0.12, baseB: 0.55},
  // r2 has no relative emitters; its quantile fields are unused (abs = 1). Its world is lin * 0.32 through the same curve.
  r2: {...common, name: 'r2', abs: 1, qlo: 0.72, qhi: 0.97, gain: 1, expoRelative: false, expo: 0.32, baseA: 0.12, baseB: 0.55, fineAbs: 1, fineHue: 0}
};

/** Where each look sits on the intensity axis. */
export const KEYFRAMES: ReadonlyArray<readonly [number, string]> = [[0, 'r9'], [0.35, 'r4'], [0.7, 'r3'], [1, 'r2']];

export interface Blend { a: Look; b: Look; t: number }

export function blendAt(intensity: number): Blend {
  const x = Math.min(1, Math.max(0, intensity));
  for (let k = 0; k < KEYFRAMES.length - 1; k++) {
    const [p0, n0] = KEYFRAMES[k], [p1, n1] = KEYFRAMES[k + 1];
    if (x <= p1 || k === KEYFRAMES.length - 2) return {a: LOOKS[n0], b: LOOKS[n1], t: Math.min(1, Math.max(0, (x - p0) / (p1 - p0)))};
  }
  return {a: LOOKS.r2, b: LOOKS.r2, t: 0};
}

/** Intensity of a named look (to pin a still to it). */
export function intensityOf(name: string): number {
  const k = KEYFRAMES.find(([, n]) => n === name);
  return k ? k[0] : 0;
}

const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

/** The scalar parameters of a blend; exposure is interpolated in the log domain, after resolving relative exposure. */
export function scalars(blend: Blend, medianLum: number) {
  const {a, b, t} = blend;
  const ex = (l: Look): number => l.expoRelative ? l.expo / (medianLum + 1e-4) : l.expo;
  return {
    sigma: lerp(a.sigma, b.sigma, t), g1: lerp(a.g1, b.g1, t), g0: lerp(a.g0, b.g0, t),
    expo: Math.exp(lerp(Math.log(ex(a)), Math.log(ex(b)), t)),
    baseA: lerp(a.baseA, b.baseA, t), baseB: lerp(a.baseB, b.baseB, t),
    lmax: lerp(a.lmax, b.lmax, t), sA: lerp(a.sA, b.sA, t), sB: lerp(a.sB, b.sB, t), hot: lerp(a.hot, b.hot, t),
    keep: lerp(a.keep, b.keep, t),
    fineAbs: lerp(a.fineAbs, b.fineAbs, t), fineHue: lerp(a.fineHue, b.fineHue, t), fineSpeck: lerp(a.fineSpeck, b.fineSpeck, t)
  };
}
