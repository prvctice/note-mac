// LIVE.md pass 6, step 2: laws along the keyboard from the per-key fits
// (hammer-fit.mjs key, in artifacts/piano-live/p6/fit/), and the held-out
// check: each Eb key with the law's parameters only (its takes' speeds and
// its partials' offsets and flat levels fitted on the fitted layers, as for
// every key), scored on every reading, the held-out layers' partials above
// 2 kHz separately. The same for pass 4's smooth pulse ('old'), each with its
// own law.
//
// usage: node hammer-law.mjs phys|old [eval]  -> hammer-law-<kind>.json
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fitKey, OUT, unpack, unpackS, layerLaw } from './hammer-fit.mjs';
import { SAMPLED, held } from './hammer-data.mjs';
const here = fileURLToPath(new URL('.', import.meta.url));
const kind = process.argv[2] ?? 'phys';
const fits = {};
for (const k of SAMPLED) { const f = OUT + `${kind}-${k}.json`; if (fs.existsSync(f)) fits[k] = JSON.parse(fs.readFileSync(f)); }
const fitted = Object.keys(fits).map(Number).filter(k => !held(k));
// weighted least squares, polynomial in z = (k - 60) / 40
function poly(xs, ys, ws, deg) {
  const n = deg + 1, A = Array.from({ length: n }, () => Array(n + 1).fill(0));
  xs.forEach((x, i) => { const z = (x - 60) / 40, b = [...Array(n)].map((_, j) => z ** j); for (let r = 0; r < n; r++) { for (let c = 0; c < n; c++) A[r][c] += ws[i] * b[r] * b[c]; A[r][n] += ws[i] * b[r] * ys[i]; } });
  for (let i = 0; i < n; i++) { let p = i; for (let r = i + 1; r < n; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r; [A[i], A[p]] = [A[p], A[i]]; for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; } }
  const c = A.map((r, i) => r[n] / r[i]);
  return k => { const z = (k - 60) / 40; return c.reduce((s, cj, j) => s + cj * z ** j, 0); };
}
const names = kind === 'stulov' ? ['ln m', 'ln Q0', 'p', 'ln alpha'] : kind === 'phys' ? ['ln m', 'ln K', 'p', 'logit eps'] : ['ln T0', 'alpha', 'q'];
const ws = fitted.map(k => 1 / Math.max(1, fits[k].fit.rms) ** 2);
const law = names.map((_, j) => poly(fitted, fitted.map(k => fits[k].x[j]), ws, 2));
const lawX = k => names.map((_, j) => law[j](k));
console.log('per key (own fit) and the law:');
for (const k of Object.keys(fits).map(Number)) {
  const x = fits[k].x, lx = lawX(k);
  const show = y => (kind === 'stulov' ? (t => `m ${(t.m * 1e3).toFixed(1)} g Q0 ${(t.K / 1e3 ** t.p).toFixed(0)} N/mm^p p ${t.p.toFixed(2)} alpha ${(t.alpha * 1e3).toFixed(3)} ms`)(unpackS(y, k)) : kind === 'phys' ? (t => `m ${(t.m * 1e3).toFixed(1)} g K ${t.K.toExponential(1)} p ${t.p.toFixed(2)} eps ${t.eps.toFixed(2)}`)(unpack(y, k)) : `T0 ${(Math.exp(y[0]) * 1e6).toFixed(0)} us alpha ${y[1].toFixed(2)} q ${y[2].toFixed(1)}`);
  console.log(`${held(k) ? 'H' : ' '} ${k}: own ${show(x)} | law ${show(lx)} | own rms ${fits[k].fit.rms.toFixed(2)} held-layers ${fits[k].heldLayers.rms.toFixed(2)}`);
}
// the layers' speeds over the keyboard (median of the fitted keys)
const speeds = [...Array(16)].map((_, i) => { const s = fitted.map(k => fits[k].speeds[i]).sort((a, b) => a - b); return s[s.length >> 1]; });
console.log('median take speed per layer:', speeds.map(u => (kind !== 'old' ? Math.exp(u).toFixed(2) : u.toFixed(1))).join(' '));
// the takes' layer-9 strike per key (a quadratic law): the reference speed
const u9law = poly(fitted, fitted.map(k => fits[k].speeds[8]), fitted.map(() => 1), 2);
const out = { kind, u9: Object.fromEntries([...Array(88)].map((_, i) => [21 + i, u9law(21 + i)])), coef: null, law: Object.fromEntries([...Array(88)].map((_, i) => [21 + i, lawX(21 + i)])), speeds, own: Object.fromEntries(fitted.map(k => [k, fits[k].x])) };
fs.writeFileSync(here + `hammer-law-${kind}.json`, JSON.stringify(out));
if (process.argv[3] === 'eval') {
  console.log('held-out keys with the law (speeds, offsets and flat levels fitted per take/partial):');
  let a = 0, an = 0, b = 0, bn = 0;
  for (const k of SAMPLED.filter(held)) {
    const r = fitKey(k, kind, { x: lawX(k), fixed: true, rounds: 3 });
    console.log(`  ${k}: all fitted layers ${r.fit.rms.toFixed(2)} dB (${r.fit.n}); held layers >2k ${r.heldLayers.rms.toFixed(2)} (${r.heldLayers.n})`);
    a += r.fit.rms ** 2 * r.fit.n; an += r.fit.n; b += r.heldLayers.rms ** 2 * r.heldLayers.n; bn += r.heldLayers.n;
    fs.writeFileSync(OUT + `${kind}-law-${k}.json`, JSON.stringify(r));
  }
  console.log(`  pooled: ${Math.sqrt(a / an).toFixed(2)} dB; held layers >2k ${Math.sqrt(b / bn).toFixed(2)} dB`);
}
