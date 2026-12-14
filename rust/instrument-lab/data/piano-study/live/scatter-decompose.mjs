// LIVE.md pass 10, B: the key-to-key scatter split by its physical sources.
// Data: every sampled key's readable partials at a layer (hammer-partials-16.json:
// 20-150 ms energy, 6 dB over between, 10 dB over the floor), each re its
// key's total partial energy. A smooth law S(key, f) (a robust polynomial:
// 1, z, z^2 times 1, u, u^2, u^3, with z = (key - 60) / 40, u = log2(f / 1 kHz))
// is taken out; the residual is split as
//   e(k, f) = R(f) + c_k + t_k u + rest
// R: one function of frequency common to every key (the board and the mics),
// in twelfth-octave bins; c_k, t_k: each key's own level and tilt (its
// hammer's voicing); rest: what is left. Alternating least squares. Each
// part's share of the residual's variance; then R checked by leaving keys
// out (R from the even-numbered sampled keys predicts the odd ones' residual
// after their own c, t, and vice versa).
// usage: node scatter-decompose.mjs [layer]
import { HP } from './hammer-data.mjs';
const L = +(process.argv[2] ?? 11);
const keys = Object.keys(HP).map(Number).filter(k => k < 108);
const pts = [];
for (const k of keys) { const ps = HP[k][L].filter(p => p[2] - p[3] >= 6 && p[2] - p[4] >= 10 && p[1] >= 150 && p[1] < 12000); if (ps.length < 3) continue; const tot = 10 * Math.log10(ps.reduce((s, p) => s + 10 ** (p[2] / 10), 0)); for (const p of ps) pts.push({ k, n: p[0], f: p[1], u: Math.log2(p[1] / 1000), y: p[2] - tot }); }
function solve(rows, ys, w, n) { const A = Array.from({ length: n }, () => Array(n + 1).fill(0)); rows.forEach((x, i) => { for (let a = 0; a < n; a++) { for (let b = 0; b < n; b++) A[a][b] += w[i] * x[a] * x[b]; A[a][n] += w[i] * x[a] * ys[i]; } }); for (let a = 0; a < n; a++) A[a][a] += 1e-9;
  for (let i = 0; i < n; i++) { let p = i; for (let r = i + 1; r < n; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r; [A[i], A[p]] = [A[p], A[i]]; for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; } } return A.map((r, i) => r[n] / r[i]); }
// smooth law, robust
const basis = p => { const z = (p.k - 60) / 40, u = p.u, out = []; for (const zz of [1, z, z * z]) for (const uu of [1, u, u * u, u * u * u]) out.push(zz * uu); return out; };
let w = pts.map(() => 1), c;
for (let it = 0; it < 6; it++) { c = solve(pts.map(basis), pts.map(p => p.y), w, 12); w = pts.map(p => { const e = p.y - basis(p).reduce((s, x, j) => s + x * c[j], 0); return Math.abs(e) < 8 ? 1 : 8 / Math.abs(e); }); }
pts.forEach(p => { p.e = p.y - basis(p).reduce((s, x, j) => s + x * c[j], 0); p.bin = Math.round(12 * p.u); });
const varOf = a => { const m = a.reduce((x, y) => x + y, 0) / a.length; return a.reduce((x, y) => x + (y - m) ** 2, 0) / a.length; };
function decompose(set, binsFrom = null) {
  const R = {}, ck = {}, tk = {};
  for (let it = 0; it < 20; it++) {
    // per key c, t given R
    for (const k of new Set(set.map(p => p.k))) { const q = set.filter(p => p.k === k); const r = solve(q.map(p => [1, p.u]), q.map(p => p.e - (R[p.bin] ?? 0)), q.map(() => 1), 2); ck[k] = r[0]; tk[k] = r[1]; }
    if (binsFrom) break;
    // R per bin given c, t (bins seen by at least 3 keys)
    const acc = {}; for (const p of set) { const v = p.e - ck[p.k] - tk[p.k] * p.u; (acc[p.bin] ??= { s: 0, n: 0, keys: new Set() }); acc[p.bin].s += v; acc[p.bin].n++; acc[p.bin].keys.add(p.k); }
    for (const b in acc) R[b] = acc[b].keys.size >= 3 ? acc[b].s / acc[b].n : 0;
    // keep R zero-mean over the bins
    const bs = Object.keys(R), m = bs.reduce((s, b) => s + R[b], 0) / bs.length; for (const b of bs) R[b] -= m;
  }
  return { R, ck, tk };
}
const all = decompose(pts);
const v0 = varOf(pts.map(p => p.e));
const afterR = varOf(pts.map(p => p.e - (all.R[p.bin] ?? 0)));
const afterKey = varOf(pts.map(p => p.e - all.ck[p.k] - all.tk[p.k] * p.u));
const afterBoth = varOf(pts.map(p => p.e - (all.R[p.bin] ?? 0) - all.ck[p.k] - all.tk[p.k] * p.u));
console.log(`layer ${L}: ${pts.length} partials of ${new Set(pts.map(p => p.k)).size} keys; residual about the smooth law ${Math.sqrt(v0).toFixed(1)} dB rms`);
console.log(`  the common response R(f) alone explains ${(100 * (1 - afterR / v0)).toFixed(0)} % of its variance; each key's level and tilt alone ${(100 * (1 - afterKey / v0)).toFixed(0)} %; both ${(100 * (1 - afterBoth / v0)).toFixed(0)} %; what is left ${Math.sqrt(afterBoth).toFixed(1)} dB rms`);
// leave keys out: R from half the keys, the other half's residual after their own level and tilt
for (const [name, a, b] of [['even keys -> odd', 0, 1], ['odd keys -> even', 1, 0]]) {
  const train = pts.filter(p => Math.round((p.k - 21) / 3) % 2 === a), test = pts.filter(p => Math.round((p.k - 21) / 3) % 2 === b);
  const d = decompose(train); const own = decompose(test.map(p => ({ ...p })), true); // the test keys' own c, t with R = 0
  const withR = decompose(test.map(p => ({ ...p, e: p.e - (d.R[p.bin] ?? 0) })), true);
  const base = varOf(test.map(p => p.e - own.ck[p.k] - own.tk[p.k] * p.u)), pred = varOf(test.map(p => p.e - (d.R[p.bin] ?? 0) - withR.ck[p.k] - withR.tk[p.k] * p.u));
  console.log(`  held out (${name}): after each key's own level and tilt ${Math.sqrt(base).toFixed(2)} dB rms; adding R from the other keys ${Math.sqrt(pred).toFixed(2)} dB rms (${(100 * (1 - pred / base)).toFixed(0)} % of that variance)`);
}
// the strike comb in what is left: 20 log10 |sin(n pi x0)| (x0 from hammer-comb's law, floored at -30 dB)
import { x0Law } from './hammer-fit.mjs';
const rest = pts.map(p => p.e - (all.R[p.bin] ?? 0) - all.ck[p.k] - all.tk[p.k] * p.u), comb = pts.map(p => 20 * Math.log10(Math.max(Math.abs(Math.sin(p.n * Math.PI * x0Law(p.k))), 0.0316)));
const mc = comb.reduce((a, b) => a + b, 0) / comb.length, mr = rest.reduce((a, b) => a + b, 0) / rest.length; let sxy = 0, sxx = 0; comb.forEach((x, i) => { sxy += (x - mc) * (rest[i] - mr); sxx += (x - mc) ** 2; });
const bc = sxy / sxx, afterComb = varOf(rest.map((r, i) => r - bc * (comb[i] - mc)));
console.log(`  the strike comb explains ${(100 * (1 - afterComb / varOf(rest))).toFixed(0)} % of what is left (slope ${bc.toFixed(2)}); then ${Math.sqrt(afterComb).toFixed(1)} dB rms remains`);
const tilt = Object.values(all.tk), lvl = Object.values(all.ck);
console.log(`  per-key tilt: sd ${Math.sqrt(varOf(tilt)).toFixed(2)} dB per octave; per-key level sd ${Math.sqrt(varOf(lvl)).toFixed(2)} dB; R(f) sd over its bins ${Math.sqrt(varOf(Object.values(all.R))).toFixed(1)} dB`);
