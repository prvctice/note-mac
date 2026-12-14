// LIVE.md pass 8, item 6: the knock's own velocity law, from the energy
// between the strings' partials (harm.mjs rec16: per sampled key and layer,
// the third-octave bands' energy in bins no partial owns, 20-150 ms after
// the strike, and the same bins' floor in the file's tail). Per key and
// band, where the band stands 10 dB over its floor in at least 8 layers:
//   res(L) = c + s x + q x^2,  x = (L - 9) / 16   (dB; robust least squares)
// then s and q as quadratics in the key per band (every sampled key; the Eb
// keys held out and scored). Written: knock-law.json, the per-band laws,
// for a later bake of the knock's modes and noise bands (their level at a
// strike = the table's + s x + q x^2 at the band's frequency) in place of
// pass 4's coupling of the knock to the strings' contact law.
// Caveat: 20-150 ms is the knock's ring and its noise's tail, not its first
// milliseconds; the law is the between-partial sound's, which is what a
// listener hears of the knock after the strike.
// usage: node knock-law.mjs  (reads artifacts/piano-live/p6/harm-rec16.json)
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const H = JSON.parse(fs.readFileSync(here + '../../../../../artifacts/piano-live/p6/harm-rec16.json'));
const CENTRES = [...Array(28)].map((_, i) => 31.25 * 2 ** (i / 3));
const held = k => k % 12 === 3;
function lsq(X, y, w) { const n = X[0].length, A = Array.from({ length: n }, () => Array(n + 1).fill(0)); X.forEach((x, i) => { for (let a = 0; a < n; a++) { for (let b = 0; b < n; b++) A[a][b] += w[i] * x[a] * x[b]; A[a][n] += w[i] * x[a] * y[i]; } });
  for (let i = 0; i < n; i++) { let p = i; for (let r = i + 1; r < n; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r; [A[i], A[p]] = [A[p], A[i]]; if (Math.abs(A[i][i]) < 1e-12) return null; for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; } }
  return A.map((r, i) => r[n] / r[i]); }
function robust(X, y) { let w = y.map(() => 1), c; for (let it = 0; it < 6; it++) { c = lsq(X, y, w); if (!c) return null; w = y.map((v, i) => { const e = v - X[i].reduce((s, x, j) => s + x * c[j], 0); return Math.abs(e) < 2 ? 1 : 2 / Math.abs(e); }); } return c; }
const per = {}; // per[band] = [{k, s, q, rms}]
for (const k of Object.keys(H).map(Number).filter(k => k < 108)) for (let b = 0; b < CENTRES.length; b++) {
  const X = [], y = [];
  for (let L = 1; L <= 16; L++) { const t = H[k][L]; if (!t) continue; const r = t.res[b], f = t.resFloor[b]; if (!(r > -200) || r - f < 10) continue; const x = (L - 9) / 16; X.push([1, x, x * x]); y.push(r); }
  if (y.length < 8) continue;
  const c = robust(X, y); if (!c) continue;
  (per[b] ??= []).push({ k, s: c[1], q: c[2] });
}
const law = {}, report = [];
for (const b of Object.keys(per).map(Number)) {
  const pts = per[b].filter(p => !held(p.k)); if (pts.length < 5) continue;
  const z = k => (k - 60) / 40, X = pts.map(p => [1, z(p.k), z(p.k) ** 2]);
  const cs = robust(X, pts.map(p => p.s)), cq = robust(X, pts.map(p => p.q)); if (!cs || !cq) continue;
  const f = (c, k) => c[0] + c[1] * z(k) + c[2] * z(k) ** 2;
  const ho = per[b].filter(p => held(p.k)), err = ho.length ? Math.sqrt(ho.reduce((a, p) => a + (p.s - f(cs, p.k)) ** 2, 0) / ho.length) : NaN;
  law[Math.round(CENTRES[b])] = { s: cs, q: cq, keys: per[b].length };
  report.push(`${String(Math.round(CENTRES[b])).padStart(5)} Hz: growth dB per unit velocity at A1/A3/A5/C7 ${[33, 57, 81, 96].map(k => f(cs, k).toFixed(0)).join('/')}; ${per[b].length} keys; held-out keys' slope off the law by ${err.toFixed(1)} dB/unit`);
}
fs.writeFileSync(here + 'knock-law.json', JSON.stringify({ note: 'per third-octave band centre (Hz): s, q coefficients of a quadratic in z = (key - 60) / 40; level(L) - level(9) = s x + q x^2, x = (L - 9) / 16, dB', law }));
console.log(report.join('\n'));
