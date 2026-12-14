// LIVE.md pass 9, item 2: the guard. Every sampled key, the voice alone at
// the reference layer (9, velocity 9/16, which the 4-layer bake never had:
// it interpolated it from layers 7 and 11 through the old excitation law)
// against the key's own recording at layer 9: each partial's level re its
// fundamental, 20-150 ms after the strike, and its early decay (dB/s from
// 20-150 ms to 150-400 ms), both measured by one estimator on both (energy
// within +-W Hz of the recording's partial frequency, W = min(20 Hz, 0.45
// spacing), Hann windows, both channels). Only partials the recording reads
// 10 dB over the energy between partials and over its floor in both windows.
// A key violates when (fitted keys; law keys are listed, not judged):
//   level: the energy-weighted rms of the partial differences > 2 dB, or
//          any partial within 30 dB of the strongest off by more than 6 dB;
//   decay: any partial within 30 dB of the strongest decaying more than
//          10 dB/s faster or slower than its recording.
// usage: node partial-guard.mjs [tag] [layer]   (renders: p8/n/<tag>-voice-<k>-<L>.wav)
//        import { partialsAt } from './partial-guard.mjs'
import fs from 'node:fs';
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
import { partialsOf as harmPartials } from './harm.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const T = JSON.parse(fs.readFileSync(new URL('../../../../instrument/tables/note-grand.json', import.meta.url)));
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
function spec(w, on, len) { const N = 16384, P = new Float64Array(N / 2); for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < len; i++) re[i] = (c[on + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / len)); fft(re, im); for (let k = 0; k < N / 2; k++) P[k] += re[k] ** 2 + im[k] ** 2; } return { P, df: w.rate / N }; }
// per partial: level (20-150 ms), level (150-400 ms), between (20-150 ms), floor
export function partialsAt(path, k) {
  const w = readWav(path), s0 = strike(w), r = w.rate;
  const W1 = spec(w, s0 + Math.round(0.02 * r), Math.round(0.13 * r)), W2 = spec(w, s0 + Math.round(0.15 * r), Math.round(0.25 * r));
  const F = spec(w, w.ch[0].length - Math.round(0.95 * r), Math.round(0.25 * r));
  const ps = harmPartials(k), sp = ps.length > 1 ? ps[1].hz - ps[0].hz : 1e9;
  const sum = (S, c, h) => { let e = 0; for (let b = Math.max(1, Math.floor((c - h) / S.df)); b <= Math.ceil((c + h) / S.df) && b < S.P.length; b++) e += S.P[b]; return 10 * Math.log10(e + 1e-30); };
  return ps.map(p => { const h = Math.min(20, 0.45 * sp); return { n: p.n, hz: p.hz, y1: sum(W1, p.hz, h), y2: sum(W2, p.hz, h) + 10 * Math.log10(0.13 / 0.25), between: sum(W1, p.hz + 0.5 * sp, h), floor: sum(F, p.hz, h) }; });
}
export function compareKey(rec, eng) {
  const r1 = rec[0].y1, e1 = eng[0].y1, top = Math.max(...rec.map(p => p.y1));
  const rows = [];
  rec.forEach((p, i) => { const q = eng[i]; if (!q || p.n === 1) return;
    if (p.y1 - p.between < 10 || p.y1 - p.floor < 10 || p.y2 - p.floor < 10) return;
    const dl = (q.y1 - e1) - (p.y1 - r1), slope = y => (y.y2 - y.y1) / 0.2; // dB/s between the windows' centres (85 ms -> 275 ms)
    rows.push({ n: p.n, hz: p.hz, dl, dd: slope(q) - slope(p), w: 10 ** ((p.y1 - top) / 10), near: p.y1 > top - 30 }); });
  const ws = rows.reduce((a, r) => a + r.w, 0), rms = Math.sqrt(rows.reduce((a, r) => a + r.w * r.dl * r.dl, 0) / (ws || 1));
  return { rows, rms, badLevel: rows.filter(r => r.near && Math.abs(r.dl) > 6), badDecay: rows.filter(r => r.near && Math.abs(r.dd) > 10) };
}
if (process.argv[1]?.endsWith('partial-guard.mjs')) {
  const [tag = 'ship', L = '9'] = process.argv.slice(2);
  const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
  let viol = 0; const lines = [];
  for (let k = 21; k <= 105; k += 3) {
    const nm = names[k % 12] + (Math.floor(k / 12) - 1), role = T.keys.find(x => x.midi === k).role;
    const c = compareKey(partialsAt(A + `ref16/${nm}v${L}.wav`, k), partialsAt(A + `p8/n/${tag}-voice-${k}-${L}.wav`, k));
    const bad = role === 'fitted' && (c.rms > 2 || c.badLevel.length || c.badDecay.length);
    if (bad) viol++;
    lines.push(`${bad ? 'VIOLATES' : role === 'fitted' ? 'ok      ' : `(${role})`.padEnd(8)} ${nm.padEnd(4)} level rms ${c.rms.toFixed(1)} dB over ${c.rows.length} partials` +
      (c.badLevel.length ? `; level off >6 dB: ${c.badLevel.map(r => `${r.n}:${r.dl.toFixed(0)}`).join(' ')}` : '') +
      (c.badDecay.length ? `; decay off >10 dB/s: ${c.badDecay.map(r => `${r.n}:${r.dd.toFixed(0)}`).join(' ')}` : ''));
  }
  console.log(lines.join('\n') + `\n${viol} fitted keys violate (layer ${L}, tag ${tag})`);
}
