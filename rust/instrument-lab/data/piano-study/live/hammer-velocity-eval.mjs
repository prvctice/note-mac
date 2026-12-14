// LIVE.md pass 6: what the engine would play. Every take's partial levels
// predicted from the MIDI velocity alone (no per-take freedom): each
// model's own velocity map gives the take's impulse or hammer speed; only
// the per-partial offset and flat level are fitted (on the fitted layers).
// Models: 'shipped' (pass 4: the tables' per-key slope and contact law),
// 'old' (the smooth contact law refitted here on 16 layers, its layers'
// median impulse smoothed), 'phys' (the hammer law, the layers' median
// speeds smoothed). Reported: rms over every reading of every sampled key,
// by register, held-out keys separately.
// usage: node hammer-velocity-eval.mjs
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fitKey } from './hammer-fit.mjs';
import { SAMPLED, held, keyOf } from './hammer-data.mjs';
const here = fileURLToPath(new URL('.', import.meta.url));
const smooth = arr => { // quadratic through layers 2..16, evaluated at 1..16
  const xs = [], ys = []; arr.forEach((y, i) => { if (i >= 1) { xs.push(i + 1); ys.push(y); } });
  const n = 3, A = Array.from({ length: n }, () => Array(n + 1).fill(0));
  xs.forEach((x, i) => { const b = [1, x, x * x]; for (let r = 0; r < n; r++) { for (let c = 0; c < n; c++) A[r][c] += b[r] * b[c]; A[r][n] += b[r] * ys[i]; } });
  for (let i = 0; i < n; i++) for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; }
  const c = A.map((r, i) => r[n] / r[i]); return [...Array(16)].map((_, i) => c[0] + c[1] * (i + 1) + c[2] * (i + 1) ** 2);
};
const lawOld = JSON.parse(fs.readFileSync(here + 'hammer-law-old.json'));
const lawPhys = JSON.parse(fs.readFileSync(here + 'hammer-law-phys.json'));
const uOld = smooth(lawOld.speeds), uPhys = smooth(lawPhys.speeds);
const models = {
  shipped: k => { const e = keyOf(k).excitation; return { kind: 'old', x: [Math.log(e[3]), e[4], e[5]], u: [...Array(16)].map((_, i) => e[0] * ((i + 1) / 16 - 0.5625)) }; },
  old: k => ({ kind: 'old', x: lawOld.law[k], u: uOld }),
  phys: k => ({ kind: 'phys', x: lawPhys.law[k], u: uPhys }),
};
const reg = k => (k < 45 ? 'bass A0-G#2' : k < 69 ? 'middle A2-G#4' : 'treble A4-A7');
const acc = {};
const which = process.argv[2] ? process.argv[2].split(',') : Object.keys(models);
for (const k of SAMPLED) {
  const line = [];
  for (const name of which) {
    const m = models[name](k);
    const r = fitKey(k, m.kind, { x: m.x, u: m.u, fixed: true, rounds: 1 });
    const all = r.resid; // fitted layers' residuals and held layers' >2k
    for (const [n, hz, l, e, h] of all) {
      for (const g of [`${name} ${held(k) ? 'held-out keys' : 'fitted keys'}`, `${name} ${reg(k)}`, `${name} ${l <= 6 ? 'soft (1-6)' : l <= 11 ? 'middle (7-11)' : 'loud (12-16)'}`]) { const a = (acc[g] ??= [0, 0, 0]); a[0] += e * e; a[1]++; a[2] += e; }
    }
    line.push(`${name} ${r.fit.rms.toFixed(2)}`);
  }
  console.log(`${held(k) ? 'H' : ' '} ${k}: ` + line.join(' | '));
}
for (const g of Object.keys(acc).sort()) { const a = acc[g]; console.log(`${g.padEnd(28)} rms ${Math.sqrt(a[0] / a[1]).toFixed(2)} dB, mean ${(a[2] / a[1]).toFixed(2)} (${a[1]})`); }
