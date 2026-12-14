// LIVE.md pass 7, test 2: is a partial's fast growth the hammer, or a
// product of lower partials (a string or bridge nonlinearity) landing near it?
// In a long window (Hann, `len` s from 20 ms after the strike, zero-padded to
// 0.09 Hz bins, both channels' power) the measured partial peaks f_a, f_b
// are found near the tables' frequencies; then the level exactly at f_a + f_b
// (the product, within +-0.6 Hz) and at the true partial f_c (its own peak,
// searched away from the product) are read at every layer. A product of
// two partials grows as their sum in dB (quadratic) or more; a partial
// struck by the hammer grows as the hammer makes it.
// usage: node products.mjs <midi> <len s> a+b=c ...
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
import { keyOf } from './hammer-data.mjs';
const W = new URL('../../../../../artifacts/piano-live/ref16/', import.meta.url);
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const midi = +process.argv[2], len = +process.argv[3];
const triples = process.argv.slice(4).map(s => s.split(/[+=]/).map(Number));
const nm = names[midi % 12] + (Math.floor(midi / 12) - 1);
const tab = keyOf(midi).partials.map(p => p[0]);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const rows = [];
for (let L = 1; L <= 16; L++) {
  const w = readWav(decodeURIComponent(new URL(`${nm}v${L}.wav`, W).pathname)), on = strike(w) + Math.round(0.02 * w.rate), n = Math.round(len * w.rate);
  const N = 1 << Math.ceil(Math.log2(w.rate / 0.09)); const P = new Float64Array(N / 2);
  for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < n; i++) re[i] = (c[on + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / n)); fft(re, im); for (let k = 0; k < N / 2; k++) P[k] += re[k] ** 2 + im[k] ** 2; }
  const df = w.rate / N, db = k => 10 * Math.log10(P[k] + 1e-30);
  const peak = (lo, hi) => { let b = Math.round(lo / df); for (let k = Math.round(lo / df); k <= Math.round(hi / df); k++) if (P[k] > P[b]) b = k; return b; };
  const fpk = {}; const f = n2 => (fpk[n2] ??= peak(tab[n2 - 1] - 4, tab[n2 - 1] + 4) * df);
  const out = [];
  for (const [a, b, c] of triples) {
    const fs = f(a) + f(b), kp = peak(fs - 0.6, fs + 0.6);
    // the true partial: its peak within +-4 Hz of the table, at least 2.5 Hz from the product
    const ft = tab[c - 1]; let kc = null;
    for (let k = Math.round((ft - 4) / df); k <= Math.round((ft + 4) / df); k++) if (Math.abs(k * df - fs) > 2.5 && (kc === null || P[k] > P[kc])) kc = k;
    out.push({ prod: db(kp), part: db(kc), a: db(Math.round(f(a) / df)), b: db(Math.round(f(b) / df)), fs, fc: kc * df });
  }
  rows.push(out);
}
triples.forEach(([a, b, c], j) => {
  const r0 = rows[0][j];
  console.log(`${nm} ${a}+${b}=${c}: product at ${r0.fs.toFixed(1)} Hz, partial ${c} at ${r0.fc.toFixed(1)} Hz (table ${tab[c - 1].toFixed(1)}); dB per layer 1..16 (and growth from layer 3)`);
  const g = (k, L) => rows[L][j][k] - rows[2][j][k];
  console.log('  partial a+b sum:', rows.map((r, L) => (g('a', L) + g('b', L)).toFixed(0).padStart(4)).join(''));
  console.log('  product        :', rows.map((r, L) => g('prod', L).toFixed(0).padStart(4)).join(''), '| level', rows.map(r => r[j].prod.toFixed(0)).join(' '));
  console.log('  true partial   :', rows.map((r, L) => g('part', L).toFixed(0).padStart(4)).join(''), '| level', rows.map(r => r[j].part.toFixed(0)).join(' '));
  console.log('  partial a alone:', rows.map((r, L) => g('a', L).toFixed(0).padStart(4)).join(''));
});
