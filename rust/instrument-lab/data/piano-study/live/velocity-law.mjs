// LIVE.md pass 7, item 4: the velocity map as a law in key. Each recorded
// take's own strike (hammer-fit.mjs: its impulse in dB for 'old', its log
// hammer speed for 'stulov') is a nuisance; what the engine needs is how the
// strike grows with the MIDI velocity at every key. Per key, the takes'
// strikes re the reference layer (9, v 9/16) are fitted by
//   d(L, k) = a(k) x + b(k) x^2,  x = (L - 9) / 16,
// with a and b quadratic in the key, on the fitted keys and layers 2-16
// (layer 1 reads too few partials to place its takes). The Eb keys are held
// out. usage: node velocity-law.mjs <kind> -> velocity-law-<kind>.json
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { OUT } from './hammer-fit.mjs';
import { SAMPLED, held } from './hammer-data.mjs';
const here = fileURLToPath(new URL('.', import.meta.url));
const kind = process.argv[2] ?? 'old';
const fits = {}; for (const k of SAMPLED) { const f = OUT + `${kind}-${k}.json`; if (fs.existsSync(f)) fits[k] = JSON.parse(fs.readFileSync(f)); }
const scale = kind === 'old' ? 1 : 20 / Math.LN10; // dB of strike (log speed in dB for the hammer)
// rows: [k, x, d]
const rows = [];
for (const k of Object.keys(fits).map(Number)) { const u = fits[k].speeds; for (let L = 2; L <= 16; L++) rows.push([k, (L - 9) / 16, (u[L - 1] - u[8]) * scale, held(k)]); }
// 6 coefficients: a = a0 + a1 z + a2 z^2, b = b0 + b1 z + b2 z^2, z = (k - 60) / 40
const basis = (k, x) => { const z = (k - 60) / 40; return [x, x * z, x * z * z, x * x, x * x * z, x * x * z * z]; };
function solve(rs, w) { const n = 6, A = Array.from({ length: n }, () => Array(n + 1).fill(0)); rs.forEach((r, i) => { const b = basis(r[0], r[1]); for (let a = 0; a < n; a++) { for (let c = 0; c < n; c++) A[a][c] += w[i] * b[a] * b[c]; A[a][n] += w[i] * b[a] * r[2]; } });
  for (let i = 0; i < n; i++) { let p = i; for (let r = i + 1; r < n; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r; [A[i], A[p]] = [A[p], A[i]]; for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; } }
  return A.map((r, i) => r[n] / r[i]); }
const train = rows.filter(r => !r[3]);
let w = train.map(() => 1), c;
for (let it = 0; it < 6; it++) { c = solve(train, w); w = train.map(r => { const e = r[2] - basis(r[0], r[1]).reduce((s, b, j) => s + b * c[j], 0); return Math.abs(e) < 2 ? 1 : 2 / Math.abs(e); }); }
const law = (k, x) => basis(k, x).reduce((s, b, j) => s + b * c[j], 0);
const rms = rs => Math.sqrt(rs.reduce((s, r) => s + (r[2] - law(r[0], r[1])) ** 2, 0) / rs.length);
// the common map (one law for every key) for comparison
const common = (() => { const xs = [...new Set(train.map(r => r[1]))]; const m = {}; for (const x of xs) { const v = train.filter(r => r[1] === x).map(r => r[2]).sort((a, b) => a - b); m[x] = v[v.length >> 1]; } return m; })();
const rmsC = rs => Math.sqrt(rs.reduce((s, r) => s + (r[2] - common[r[1]]) ** 2, 0) / rs.length);
console.log(`${kind}: strike re layer 9 (dB), law in key: fitted keys ${rms(train).toFixed(2)} dB rms, held-out keys ${rms(rows.filter(r => r[3])).toFixed(2)}; one map for all keys: ${rmsC(train).toFixed(2)} / ${rmsC(rows.filter(r => r[3])).toFixed(2)}`);
for (const k of [21, 33, 45, 57, 69, 81, 93, 105]) console.log(`  key ${k}: layer 1/3/15/16 re 9: ${[1, 3, 15, 16].map(L => law(k, (L - 9) / 16).toFixed(1)).join(' / ')} dB`);
fs.writeFileSync(here + `velocity-law-${kind}.json`, JSON.stringify({ kind, scale, coef: c, note: 'd(L,k) = a x + b x^2, x = (L-9)/16; a,b quadratic in z=(k-60)/40; dB of strike' }));
