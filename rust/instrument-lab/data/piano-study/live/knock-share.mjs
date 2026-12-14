// LIVE.md pass 11, third part: how much of a key's first 30 ms is the strings
// and how much the knock. (a) In the engine, exactly: the onset judge's
// 0-30 ms band energy (onset-judge.mjs) of a render with the tables' knock
// silenced (every knock mode and noise band at -200 dB) against the full
// render: the knock's share of each octave band. (b) In the recordings, an
// estimate: the knock is broadband and the strings are lines, so in the
// strike's first frame (decay-fit.mjs earlyBands' 1024-sample Hann, 0-21 ms)
// the power midway between partials, per Hz, against the power at the
// partials, per Hz, bounds the knock's share at the partials (where the
// partials are resolved: spacing over 3 bins, A2 up). The same estimate on
// the full render is checked against (a).
// usage: node knock-share.mjs <tag with knock> <tag without knock>
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
import { partialsOf } from './harm.mjs';
import { onset, OCT } from './onset-judge.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const xr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, xi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k + l / 2] = re[i + k] - xr; im[i + k + l / 2] = im[i + k] - xi; re[i + k] += xr; im[i + k] += xi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
function lineShare(path, k) { const w = readWav(path), on = strike(w), N = 1024, df = w.rate / N, ps = partialsOf(k).filter(p => p.hz < 12000); const sp = ps[1].hz - ps[0].hz; if (sp < 3 * df) return null;
  const P = new Float64Array(N / 2); for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < N; i++) { re[i] = (c[on + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / N)); } fft(re, im); for (let i = 0; i < N / 2; i++) P[i] += re[i] ** 2 + im[i] ** 2; }
  let line = 0, betw = 0; for (const p of ps) { const b = Math.round(p.hz / df), m = Math.round((p.hz + sp / 2) / df); for (let i = b - 1; i <= b + 1; i++) line += P[i] ?? 0; for (let i = m - 1; i <= m + 1; i++) betw += P[i] ?? 0; }
  return Math.min(1, betw / line); }
const [tagK, tagN] = process.argv.slice(2);
const reg = [['A0-Gb2', 21, 42], ['A2-Gb4', 45, 66], ['A4-Gb6', 69, 90], ['A6-A7', 93, 105]];
for (const [lab, a, z] of reg) { const ks = []; for (let k = a; k <= z; k += 3) ks.push(k);
  const kn = OCT.map((_, i) => { let s = 0, n = 0; for (const k of ks) { const f = onset(A + `p8/n/${tagK}-voice-${k}-9.wav`)[i], g = onset(A + `p8/n/${tagN}-voice-${k}-9.wav`)[i]; if (OCT[i] * Math.SQRT2 < 27.5 * 2 ** ((k - 21) / 12)) continue; s += Math.max(0, 1 - g.e0 / f.e0); n++; } return n ? (100 * s / n).toFixed(0) : '.'; });
  const est = (tag, rec) => { const v = ks.map(k => lineShare(rec ? A + `ref16/${nm(k)}v9.wav` : A + `p8/n/${tag}-voice-${k}-9.wav`, k)).filter(x => x !== null); return v.length ? (100 * v.reduce((x, y) => x + y, 0) / v.length).toFixed(0) + '%' : '-'; };
  console.log(`${lab}: engine, knock's share of 0-30 ms by octave band 63..8k (%): ${kn.join(' ')} | between-partials estimate at the partials, first frame: engine ${est(tagK, false)}, engine without knock ${est(tagN, false)}, recordings ${est(null, true)}`); }
