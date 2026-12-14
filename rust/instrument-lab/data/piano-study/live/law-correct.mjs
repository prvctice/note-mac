// LIVE.md pass 11: the law's own bias, learnt from the fitted keys and taken
// out of every key.
//
// The keyboard's law (the law keys' modes; at the fitted keys, even-law.mjs)
// misses each recorded key two ways: the key's own unevenness (its take,
// its unison, its voicing: no law can know it) and the law's bias, a
// smooth error in key and frequency that is the same at every key (the
// law's level spectrum or decay in some range is off). The second is
// removable. Per fitted key, per table partial, per guard window w
// (decay-guard.mjs WIN), the residual of a RENDER of the law against that
// key's recording, in the level guard's form (each window's energy against
// the whole note's first window, engine minus recording, the two channels'
// mean; windows within 10 dB of the recording's floor skipped):
//   d_w(k, f).
// The bias surface c_w(k, f) is a kernel regression of the residuals over
// the fitted keys (Gaussian in key, width HK semitones, and in ln f, width
// HF; points weighted by the partial's share of its key's first-0.4 s
// energy; Huber; shrunk toward 0 by a prior weight W0, so where the
// fitted keys say little the law stands). Never across the trichord break
// at A2 or the last damper (key 90). HK, HF and W0 are chosen by leave-one-
// fitted-key-out on the fitted keys alone. The held-out keys are never read
// here: they only judge the result afterwards (decay-guard.mjs).
//
// Every key's partials (law, held-out and the fitted keys made law) then
// take the correction: per partial, a level shift, a scale of every mode's
// T60 and a gain on its aftersound modes (those slower than its strongest
// mode), chosen so the partial's mode energies (each mode's power over the
// window, summed: the beat averaged) move by c_w in every window (least
// squares over the windows, a small ridge on the two shape terms). What
// the correction cannot reach in shape it leaves.
// The fitted keys' residuals from the corrected law are their own
// character: written to even-residuals.json (level, tilt, early, middle,
// late) by even-score.mjs, kept as data, not played.
// usage: node law-correct.mjs <tables in (the law)> <render tag (p8/n/<tag>-voice-<k>-9.wav)> <tables out> [--cv]
import fs from 'node:fs';
import { takeBands } from './decay-fit.mjs';
import { WIN } from './decay-guard.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const A = here + '../../../../../artifacts/piano-live/';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
const [inF, tag, outF] = process.argv.slice(2);
const T = JSON.parse(fs.readFileSync(inF, 'utf8'));
const TR = JSON.parse(fs.readFileSync(here + '../../../../instrument/tables/note-grand.json', 'utf8')); // roles
const fitted = TR.keys.filter(k => k.role === 'fitted').map(k => k.midi);
const BREAKS = [45, 90], seg = k => BREAKS.filter(b => k >= b).length;
const NW = WIN.length;
// residuals of the render against the recording, per fitted key
export function residuals(k, recPath, engPath, table) {
  const key = table.keys.find(x => x.midi === k);
  const ps = key.partials.map((p, j) => ({ n: j + 1, hz: p[0] })).filter(p => p.hz < 16000);
  const r = takeBands(recPath, ps), e = takeBands(engPath, ps);
  const win = (b, c, j) => WIN.map(([a, z]) => { let s = 0, n = 0; b.t.forEach((t, i) => { if (t >= a && t < z) { s += b.EC[c][j][i]; n++; } }); return n ? s / n : NaN; });
  const R = [0, 1].map(c => ps.map((_, j) => win(r, c, j))), E = [0, 1].map(c => ps.map((_, j) => win(e, c, j)));
  const R0 = [0, 1].map(c => R[c].reduce((a, x) => a + (x[0] > 0 ? x[0] : 0), 0)), E0 = [0, 1].map(c => E[c].reduce((a, x) => a + (x[0] > 0 ? x[0] : 0), 0));
  const share = ps.map((_, j) => [0, 1].reduce((a, c) => a + [0, 1, 2, 3].reduce((s, w) => s + (R[c][j][w] || 0), 0), 0)), tot = share.reduce((a, b) => a + b, 0);
  return ps.map((p, j) => ({ hz: p.hz, j, wt: share[j] / tot, d: WIN.map((_, w) => { const v = [0, 1].map(c => { const rv = R[c][j][w], ev = E[c][j][w]; if (!(rv > 0 && ev > 0) || db(rv) < db(r.floorC[c][j]) + 10) return NaN; return (db(ev) - db(E0[c])) - (db(rv) - db(R0[c])); }).filter(isFinite); return v.length ? v.reduce((a, b) => a + b, 0) / v.length : NaN; }) }));
}
// the bias surface at (k, hz) for window w from points [{k, lf, wt, d}]
function surface(pts, k, hz, w, HK, HF, W0, skip) {
  const lf = Math.log(hz); let sw = W0, s = 0; const near = [];
  for (const p of pts) { if (p.k === skip || seg(p.k) !== seg(k) || !isFinite(p.d[w])) continue; const kw = Math.exp(-0.5 * ((p.k - k) / HK) ** 2) * Math.exp(-0.5 * ((p.lf - lf) / HF) ** 2) * p.wt; if (kw < 1e-6) continue; near.push([kw, p.d[w]]); }
  let est = 0; for (let it = 0; it < 3; it++) { sw = W0; s = 0; for (const [kw, d] of near) { const r = Math.abs(d - est), h = r < 6 ? 1 : 6 / r; sw += kw * h; s += kw * h * d; } est = s / sw; }
  return est;
}
const fitPts = [];
if (!process.env.PTS) for (const k of fitted) { const rec = A + `ref16/${nm(k)}v9.wav`; if (!fs.existsSync(rec)) continue;
  for (const p of residuals(k, rec, A + `p8/n/${tag}-voice-${k}-9.wav`, T)) fitPts.push({ k, lf: Math.log(p.hz), wt: p.wt, d: p.d }); }
if (process.env.DUMP) fs.writeFileSync(process.env.DUMP, JSON.stringify(fitPts));
// smoothing by leave-one-fitted-key-out (the energy-weighted rms of what is left)
const cvScore = (HK, HF, W0) => { let s = 0, n = 0; for (const p of fitPts) for (let w = 0; w < NW; w++) { if (!isFinite(p.d[w])) continue; const c = surface(fitPts, p.k, Math.exp(p.lf), w, HK, HF, W0, p.k); s += p.wt * (p.d[w] - c) ** 2; n += p.wt; } return Math.sqrt(s / n); };
let HK = +(process.env.HK ?? 6), HF = +(process.env.HF ?? 0.35), W0 = +(process.env.W0 ?? 0.05);
if (process.argv.includes('--cv')) { let best = null; console.log(`no correction: ${cvScore(1, 1, 1e9).toFixed(3)}`);
  for (const hk of [3, 6, 12, 24]) for (const hf of [0.2, 0.35, 0.7, 1.4]) for (const w0 of [0.01, 0.05, 0.2]) { const v = cvScore(hk, hf, w0); if (!best || v < best.v) best = { v, hk, hf, w0 }; }
  console.log(`leave-one-key-out best: HK ${best.hk} HF ${best.hf} W0 ${best.w0}: ${best.v.toFixed(3)}`); HK = best.hk; HF = best.hf; W0 = best.w0; }
// the partial's mode energies per window (incoherent: the beat averaged)
const wm = (s, a, z) => (Math.exp(-2 * s * a) - Math.exp(-2 * s * z)) / (2 * s * (z - a));
const traj = modes => WIN.map(([a, z]) => db(modes.reduce((e, m) => e + m[2] * m[2] * wm(6.908 / m[1], a, z), 0)));
function realize(row, c) { // c[w] dB per window; returns the new row
  const modes = row.slice(3), strongest = modes.reduce((b, m) => (m[2] > b[2] ? m : b), modes[0]), D0 = traj(modes);
  let best = null;
  for (let al = -1.2; al <= 1.2001; al += 0.05) for (let be = -2.4; be <= 2.4001; be += 0.1) {
    const ms = modes.map(m => [m[0], Math.min(200, m[1] * Math.exp(al)), m[2] * (m[1] > strongest[1] ? Math.exp(be) : 1), m[3]]), D = traj(ms);
    const diff = D.map((x, w) => x - D0[w] - (isFinite(c[w]) ? c[w] : 0)), del = -diff.reduce((a, b) => a + b, 0) / NW; // the level shift takes the mean
    const e = diff.reduce((a, x) => a + (x + del) ** 2, 0) + 0.5 * al * al + 0.1 * be * be;
    if (!best || e < best.e) best = { e, ms, del }; }
  return [row[0], Number((row[1] + best.del).toFixed(4)), row[2], ...best.ms.map(m => m.map(x => Number(x.toFixed(5))))];
}
// KEEP_FROM=<w>: windows from w on are held where the law has them (c = 0):
// the late window's residual is the key's own aftersound, not a bias
const KEEP_FROM = +(process.env.KEEP_FROM ?? NW);
let moved = 0; const stats = [];
for (const k of T.keys) { if (k.midi === 108) continue;
  k.partials = k.partials.map(row => { if (row[0] >= 16000) return row; const c = WIN.map((_, w) => (w >= KEEP_FROM ? 0 : surface(fitPts, k.midi, row[0], w, HK, HF, W0, null))); if (c.every(x => Math.abs(x) < 0.05)) return row; moved++; stats.push(c); return realize(row, c.map(x => -x)); }); } // the bias taken OUT (d is engine minus recording) }
fs.writeFileSync(outF, JSON.stringify(T));
const mean = w => (stats.reduce((a, c) => a + Math.abs(c[w]), 0) / stats.length).toFixed(2);
console.log(`HK ${HK} HF ${HF} W0 ${W0}: ${moved} partials corrected; mean |c| per window ${WIN.map((_, w) => mean(w)).join(' ')}`);
