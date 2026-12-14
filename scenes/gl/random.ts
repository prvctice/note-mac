/* A seeded generator for build-time layout (mulberry32). Scenes never use Math.random: the same seed builds the same
   picture, in the app, in a still and in a film export. */

export interface Random {
  /** Uniform in [0, 1). */
  (): number;
  /** Integer in [lo, hi]. */
  int(lo: number, hi: number): number;
  /** Uniform in [lo, hi). */
  range(lo: number, hi: number): number;
  pick<T>(list: readonly T[]): T;
  chance(p: number): boolean;
}

export function mulberry32(seed: number): Random {
  let a = seed >>> 0;
  const next = (): number => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const r = next as Random;
  r.int = (lo, hi) => lo + Math.floor(next() * (hi - lo + 1));
  r.range = (lo, hi) => lo + next() * (hi - lo);
  r.pick = list => list[Math.floor(next() * list.length)];
  r.chance = p => next() < p;
  return r;
}

/** A stable 32-bit hash of a number (for per-id choices that need no generator state). */
export function hash32(n: number): number {
  let h = Math.imul((n * 1000) | 0, 0x9e3779b1) ^ 0x85ebca6b;
  h = Math.imul(h ^ (h >>> 16), 0x7feb352d);
  h = Math.imul(h ^ (h >>> 15), 0x846ca68b);
  return (h ^ (h >>> 16)) >>> 0;
}
