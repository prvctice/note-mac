// LIVE.md pass 10, B: how far real keys sit from a smooth law. The
// reference's 29 sampled keys at layer 11, 20-520 ms after the strike:
// third-octave band levels re the key's own total (both channels' power).
// (pass 10: per half-octave band of the readable partials, below)
// Per band, a quadratic in key (robust) over the keys whose fundamental is
// at or under the band; the residuals' standard deviation per band, and the
// correlation of neighbouring bands' residuals (key by key), and of bands an
// octave apart. usage: node voicing-scatter.mjs [layer]

const A = new URL('../../../../../artifacts/piano-live/ref16/', import.meta.url).pathname.replace(/%20/g, ' ');
const L = +(process.argv[2] ?? 11), names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const keys = [...Array(29)].map((_, i) => 21 + 3 * i);
// per key: the readable partials' levels re the key's total partial energy
// (hammer-partials-16.json, harm.mjs, 20-150 ms), averaged in power per
// half-octave band from 125 Hz (harmonic placement no longer decides a band)
import { HP } from './hammer-data.mjs';
const EDGES = [...Array(14)].map((_, i) => 125 * 2 ** (i / 2));
const CB = EDGES.slice(0, -1).map((e, i) => Math.sqrt(e * EDGES[i + 1]));
const B = keys.map(k => { const ps = HP[k][L].filter(p => p[2] - p[3] >= 6 && p[2] - p[4] >= 10); const tot = 10 * Math.log10(ps.reduce((s, p) => s + 10 ** (p[2] / 10), 0));
  return CB.map((_, b) => { const q = ps.filter(p => p[1] >= EDGES[b] && p[1] < EDGES[b + 1]); return q.length ? 10 * Math.log10(q.reduce((s, p) => s + 10 ** (p[2] / 10), 0) / q.length) - tot : NaN; }); });
const f0 = k => 440 * 2 ** ((k - 69) / 12);
const res = keys.map(() => new Array(CB.length).fill(NaN)), sd = [];
for (let b = 0; b < CB.length; b++) {
  const pts = keys.map((k, i) => [k, B[i][b], i]).filter(([k, y]) => !isNaN(y));
  if (pts.length < 8) { sd.push(NaN); continue; }
  let w = pts.map(() => 1), c = [0, 0, 0];
  for (let it = 0; it < 5; it++) { const A3 = [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]]; pts.forEach(([k, y], i) => { const z = (k - 60) / 40, bz = [1, z, z * z]; for (let r = 0; r < 3; r++) { for (let q = 0; q < 3; q++) A3[r][q] += w[i] * bz[r] * bz[q]; A3[r][3] += w[i] * bz[r] * y; } });
    for (let i = 0; i < 3; i++) for (let r = 0; r < 3; r++) if (r !== i) { const f = A3[r][i] / A3[i][i]; for (let q = i; q < 4; q++) A3[r][q] -= f * A3[i][q]; } c = A3.map((r, i) => r[3] / r[i]);
    w = pts.map(([k, y]) => { const z = (k - 60) / 40, e = y - (c[0] + c[1] * z + c[2] * z * z); return Math.abs(e) < 6 ? 1 : 6 / Math.abs(e); }); }
  pts.forEach(([k, y, i]) => { const z = (k - 60) / 40; res[i][b] = y - (c[0] + c[1] * z + c[2] * z * z); });
  const r = pts.map(([, , i]) => res[i][b]); sd.push(Math.sqrt(r.reduce((s, x) => s + x * x, 0) / r.length));
}
const corr = (b1, b2) => { const xs = [], ys = []; res.forEach(r => { if (!isNaN(r[b1]) && !isNaN(r[b2])) { xs.push(r[b1]); ys.push(r[b2]); } }); if (xs.length < 8) return NaN; const mx = xs.reduce((a, b) => a + b) / xs.length, my = ys.reduce((a, b) => a + b) / ys.length; let sxy = 0, sxx = 0, syy = 0; xs.forEach((x, i) => { sxy += (x - mx) * (ys[i] - my); sxx += (x - mx) ** 2; syy += (ys[i] - my) ** 2; }); return sxy / Math.sqrt(sxx * syy); };
console.log(`layer ${L}: per half-octave band of partials, the keys' scatter about a smooth law in key (dB rms), and the residuals' correlation with the next band up and with the band an octave up`);
for (let b = 0; b < CB.length; b++) if (!isNaN(sd[b])) console.log(`${String(Math.round(CB[b])).padStart(6)} Hz: ${sd[b].toFixed(1)} dB; next band r ${corr(b, b + 1).toFixed(2)}; octave r ${corr(b, b + 2).toFixed(2)}`);
