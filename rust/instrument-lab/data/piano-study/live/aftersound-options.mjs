// LIVE.md pass 10, A: how should a key that was never recorded get its
// decay? Scored on the held-out (Eb) keys against their own recordings, in
// the model domain (no render): each option predicts every readable
// partial's components; the predicted power trajectory (decay-guard.mjs's
// windows, each re the first) is compared with the recording's band power
// at layer 9, weighted by the partial's share of the note's first 0.4 s.
// Options:
//   shipped   the tables' own modes for the key (laws of the bake, plus
//             top-two-stage above F#6)
//   interp    every parameter interpolated in key between the two fitted
//             neighbours at the partial's frequency (decay-apply.mjs)
//   laws      ln s1, ln s2 and ln r as smooth laws in key and ln frequency
//             (a robust polynomial over the fitted keys' two-component
//             fits), the beat |df| drawn per partial from the fitted keys'
//             measured distribution at that frequency (log-normal), its
//             phase uniform; scored as the mean over 30 draws
//   laws-nobeat  the laws with no second-component detune
//   own, own-two the held-out key's OWN fit (three components where chosen,
//             or two): the estimator's floor, not a prediction
// usage: node aftersound-options.mjs
import fs from 'node:fs';
import { takeBands } from './decay-fit.mjs';
import { partialsOf } from './harm.mjs';
import { WIN } from './decay-guard.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const A = here + '../../../../../artifacts/piano-live/';
const F = JSON.parse(fs.readFileSync(here + 'decay-fit.json'));
const T = JSON.parse(fs.readFileSync(here + '../../../../instrument/tables/note-grand.json'));
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const db = x => 10 * Math.log10(x + 1e-30);
const fitted = Object.keys(F).map(Number).filter(k => k % 12 !== 3 && k < 108).sort((a, b) => a - b);
// power trajectory of a set of components [{g, s, df, ph}] in the windows (dense sampling)
const trajOf = comps => WIN.map(([a, b]) => { let e = 0, n = 0; for (let t = a; t < b; t += 0.002) { let re = 0, im = 0; for (const c of comps) { const m = c.g * Math.exp(-c.s * t), w = 2 * Math.PI * c.df * t + c.ph; re += m * Math.cos(w); im += m * Math.sin(w); } e += re * re + im * im; n++; } return e / n; });
// laws: robust polynomial in z and u = ln f
const rows = []; for (const k of fitted) for (const q of F[k].partials) rows.push({ z: (k - 60) / 40, u: Math.log(q.hz / 1000), l1: Math.log(q.s1), l2: Math.log(q.s2), lr: Math.log(Math.max(q.r, 1e-3)), ldf: Math.log(Math.max(Math.abs(q.df), 0.01)) });
const basis = r => [1, r.z, r.z * r.z, r.u, r.u * r.u, r.z * r.u];
function law(key) { const n = 6; let w = rows.map(() => 1), c;
  for (let it = 0; it < 6; it++) { const M = Array.from({ length: n }, () => Array(n + 1).fill(0)); rows.forEach((r, i) => { const b = basis(r); for (let a = 0; a < n; a++) { for (let q = 0; q < n; q++) M[a][q] += w[i] * b[a] * b[q]; M[a][n] += w[i] * b[a] * r[key]; } });
    for (let i = 0; i < n; i++) { let p = i; for (let r = i + 1; r < n; r++) if (Math.abs(M[r][i]) > Math.abs(M[p][i])) p = r; [M[i], M[p]] = [M[p], M[i]]; for (let r = 0; r < n; r++) if (r !== i) { const f = M[r][i] / M[i][i]; for (let q = i; q <= n; q++) M[r][q] -= f * M[i][q]; } }
    c = M.map((r, i) => r[n] / r[i]); const res = rows.map(r => r[key] - basis(r).reduce((s, b, j) => s + b * c[j], 0)); const mad = res.map(Math.abs).sort((a, b) => a - b)[res.length >> 1] * 1.48;
    w = res.map(e => (Math.abs(e) < 2 * mad ? 1 : 2 * mad / Math.abs(e))); if (key === 'ldf') law.sd = mad; }
  return r => basis(r).reduce((s, b, j) => s + b * c[j], 0); }
const L1 = law('l1'), L2 = law('l2'), LR = law('lr'), LDF = law('ldf'); const dfSd = law.sd;
let seed = 7; const rnd = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
const gauss = () => Math.sqrt(-2 * Math.log(rnd() + 1e-12)) * Math.cos(2 * Math.PI * rnd());
const curve = k => F[k].partials.map(q => ({ lf: Math.log(q.hz), l1: Math.log(q.s1), l2: Math.log(q.s2), lr: Math.log(Math.max(q.r, 1e-4)), df: Math.abs(q.df) })).sort((a, b) => a.lf - b.lf);
const readAt = (c, lf) => { if (lf <= c[0].lf) return c[0]; if (lf >= c[c.length - 1].lf) return c[c.length - 1]; for (let i = 1; i < c.length; i++) if (lf <= c[i].lf) { const a = c[i - 1], b = c[i], u = (lf - a.lf) / (b.lf - a.lf); const m = key => a[key] + u * (b[key] - a[key]); return { l1: m('l1'), l2: m('l2'), lr: m('lr'), df: m('df') }; } };
const two = (s1, s2, r, df, ph) => { const g = Math.sqrt(1 + r * r); return [{ g: 1 / g, s: s1, df: 0, ph: 0 }, { g: r / g, s: s2, df, ph }]; };
const score = {};
for (const k of Object.keys(F).map(Number).filter(k => k % 12 === 3 && k < 108)) {
  const nm = names[k % 12] + (Math.floor(k / 12) - 1), ps = partialsOf(k).filter(p => p.hz < 16000), rec = takeBands(A + `ref16/${nm}v9.wav`, ps);
  const recT = ps.map((_, j) => WIN.map(([a, b]) => { let e = 0, n = 0; rec.t.forEach((t, i) => { if (t >= a && t < b) { e += rec.E[j][i]; n++; } }); return n ? e / n : NaN; }));
  const share = recT.map(x => (x[0] + x[1] + x[2] + x[3]) || 0), tot = share.reduce((a, b) => a + b, 0);
  const key = T.keys.find(x => x.midi === k), lo = [...fitted].reverse().find(m => m < k), hi = fitted.find(m => m > k), u = (k - lo) / (hi - lo), cl = curve(lo), ch = curve(hi);
  const ownBy = new Map(F[k].partials.map(q => [q.n, q]));
  const options = {
    own: (j, hz) => { const q = ownBy.get(j + 1); if (!q) return null; if (q.three) { const t = q.three, g = Math.sqrt(1 + t.r[0] ** 2 + t.r[1] ** 2); return [{ g: 1 / g, s: t.s[0], df: 0, ph: 0 }, { g: t.r[0] / g, s: t.s[1], df: t.d[0], ph: t.ph[0] }, { g: t.r[1] / g, s: t.s[2], df: t.d[1], ph: t.ph[1] }]; } return two(q.s1, q.s2, q.r, q.df, q.phi); },
    'own-two': (j, hz) => { const q = ownBy.get(j + 1); if (!q) return null; return two(q.s1, q.s2, q.r, q.df, q.phi); },
    shipped: (j, hz) => { const p = key.partials[j]; if (!p) return null; return p.slice(3).map(m => ({ g: m[2], s: 6.908 / m[1], df: m[0], ph: m[3] })); },
    interp: (j, hz) => { const a = readAt(cl, Math.log(hz)), b = readAt(ch, Math.log(hz)), m = q => (1 - u) * a[q] + u * b[q]; return two(Math.exp(m('l1')), Math.exp(m('l2')), Math.exp(m('lr')), m('df'), 0); },
    laws: (j, hz) => { const r = { z: (k - 60) / 40, u: Math.log(hz / 1000) }; return two(Math.exp(L1(r)), Math.exp(L2(r)), Math.exp(LR(r)), Math.exp(LDF(r) + dfSd * gauss()), 2 * Math.PI * rnd()); },
    'laws-nobeat': (j, hz) => { const r = { z: (k - 60) / 40, u: Math.log(hz / 1000) }; return two(Math.exp(L1(r)), Math.exp(L2(r)), Math.exp(LR(r)), 0, 0); },
  };
  for (const [name, opt] of Object.entries(options)) {
    const draws = name === 'laws' ? 30 : 1, acc = { early: 0, middle: 0, late: 0 }, wsum = { early: 0, middle: 0, late: 0 };
    for (let d = 0; d < draws; d++) ps.forEach((p, j) => { const comps = opt(j, p.hz); if (!comps) return; const pt = trajOf(comps), rt = recT[j], wt = share[j] / tot;
      [['early', [1, 2, 3]], ['middle', [4, 5]], ['late', [6]]].forEach(([g, wins]) => { for (const i of wins) { if (!(rt[i] > 0) || db(rt[i]) < db(rec.floor[j]) + 10 || !(rt[0] > 0)) continue; const e = (db(pt[i]) - db(pt[0])) - (db(rt[i]) - db(rt[0])); acc[g] += wt * e * e; wsum[g] += wt; } }); });
    (score[name] ??= {})[nm] = Object.fromEntries(Object.keys(acc).map(g => [g, Math.sqrt(acc[g] / (wsum[g] || 1))]));
  }
}
for (const [name, s] of Object.entries(score)) { const keys = Object.keys(s); const m = g => (keys.reduce((a, k) => a + s[k][g], 0) / keys.length).toFixed(2);
  console.log(`${name.padEnd(12)} held-out keys, mean weighted rms trajectory error dB: early ${m('early')}, middle ${m('middle')}, late ${m('late')} | late per key ${keys.map(k => `${k} ${s[k].late.toFixed(1)}`).join(' ')}`); }
