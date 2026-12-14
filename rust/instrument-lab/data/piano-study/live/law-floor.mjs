// LIVE.md pass 11: what a law can predict at a key it never saw, before any
// engine render. The decay guard's measure (decay-guard.mjs, per channel,
// weights the recording's first-0.4 s energy share, windows WIN, early /
// middle / late) applied to MODEL trajectories: decay-fit.json's per-mic
// two-motion model per partial,
//   P_c(t) = e^{-2 s1 t} + r_c^2 e^{-2 s2 t} + 2 r_c e^{-(s1+s2) t} cos(2 pi df t + phi_c),
// evaluated at the band frames' centres, against each sampled key's own
// recording (ref16, layer 9). Parameter sets per key:
//   own       the key's own fit (the model's floor);
//   ownBF     its own envelope, the beat removed (cos term 0);
//   lawEnv    the envelope (s1, s2, r) from the law, its own beat (df, phi_c, r_c / r);
//   lawBeat   its own envelope, the beat from the law (|df| law, phi_c = PHI);
//   law       both from the law;  lawBF  the law's envelope, no beat.
// The law: each of ln s1, ln s2, ln r (rms of the mics), ln |df| per fitted
// key read at the partial's frequency (log-frequency interpolation over the
// key's fitted partials, the nearest end outside them), then a robust local
// linear fit in key over the fitted keys within +-HALF semitones (tricube x
// Huber), never across BREAKS (A2's trichords, the last damper). At a fitted
// key the law is the fit through its neighbours AND itself (LOO=1: leave the
// key out, as for a held-out key).
// Also (pass 11, second part): traj* sets, the law carried as the
// beat-free TRAJECTORY (each fitted key's own envelope in the windows, a
// robust local fit in key at the partial's frequency, then (s1, s2, r)
// fitted to it): trajBF without a beat, traj with the law's beat,
// trajOwnBeat with the key's own.
// usage: node law-floor.mjs  [env HALF=9 PHI=0 LOO=1 BEATK=1 DFK=1 OUT=<json>]
import fs from 'node:fs';
import { takeBands } from './decay-fit.mjs';
import { WIN } from './decay-guard.mjs';
import { partialsOf } from './harm.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const REF = here + '../../../../../artifacts/piano-live/ref16/';
const F = JSON.parse(fs.readFileSync(here + 'decay-fit.json'));
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
const HALF = +(process.env.HALF ?? 9), PHI = +(process.env.PHI ?? 0), LOO = process.env.LOO === '1';
const BREAKS = [45, 90], seg = k => BREAKS.filter(b => k >= b).length;
const GROUPS = [['early', [1, 2, 3]], ['middle', [4, 5]], ['late', [6]]];
const fitted = Object.keys(F).map(Number).filter(k => k % 12 !== 3 && k < 108).sort((a, b) => a - b);
const held = Object.keys(F).map(Number).filter(k => k % 12 === 3);
// a fitted key's parameter curves in ln f
const curve = k => F[k].partials.map(q => { const st = q.stereo, r = Math.sqrt((st.rL ** 2 + st.rR ** 2) / 2); return { lf: Math.log(q.hz), v: { s1: Math.log(st.s1), s2: Math.log(st.s2), r: Math.log(Math.max(r, 1e-4)), df: Math.log(Math.max(Math.abs(st.df), 0.01)) } }; }).sort((a, b) => a.lf - b.lf);
const C = Object.fromEntries(fitted.map(k => [k, curve(k)]));
export function readAt(c, lf, key) { if (lf <= c[0].lf) return c[0].v[key]; if (lf >= c[c.length - 1].lf) return c[c.length - 1].v[key];
  for (let i = 1; i < c.length; i++) if (lf <= c[i].lf) { const u = (lf - c[i - 1].lf) / (c[i].lf - c[i - 1].lf); return c[i - 1].v[key] + u * (c[i].v[key] - c[i - 1].v[key]); } }
export function localFit(pts, half) { // pts [[x, y]] -> value at x = 0 (robust local linear)
  pts = pts.filter(p => isFinite(p[1])); if (!pts.length) return NaN; if (pts.length < 2) return pts[0][1];
  let w = pts.map(([x]) => (1 - (Math.abs(x) / (half + 1)) ** 3) ** 3), a = 0;
  for (let it = 0; it < 4; it++) { let sw = 0, sx = 0, sy = 0, sxx = 0, sxy = 0; pts.forEach(([x, y], i) => { sw += w[i]; sx += w[i] * x; sy += w[i] * y; sxx += w[i] * x * x; sxy += w[i] * x * y; });
    const den = sw * sxx - sx * sx, b = Math.abs(den) > 1e-9 ? (sw * sxy - sx * sy) / den : 0; a = (sy - b * sx) / sw;
    const res = pts.map(([x, y]) => y - a - b * x), mad = [...res.map(Math.abs)].sort((p, q) => p - q)[res.length >> 1] * 1.48 + 0.05;
    w = pts.map(([x], i) => (1 - (Math.abs(x) / (half + 1)) ** 3) ** 3 * (Math.abs(res[i]) < 1.5 * mad ? 1 : 1.5 * mad / Math.abs(res[i]))); }
  return a;
}
const law = (k, hz, key) => localFit(fitted.filter(m => Math.abs(m - k) <= HALF && seg(m) === seg(k) && !(LOO && m === k)).map(m => [m - k, readAt(C[m], Math.log(hz), key)]), HALF);
const BEATK = +(process.env.BEATK ?? 1), DFK = +(process.env.DFK ?? 1);
function model(p, c, t, beat = true) { const r = c ? p.rR : p.rL, ph = c ? p.phR : p.phL, a = Math.exp(-2 * p.s1 * t), b = Math.exp(-2 * p.s2 * t);
  return a + r * r * b + (beat ? (p.k ?? 1) * 2 * r * Math.sqrt(a * b) * Math.cos(2 * Math.PI * p.df * t + ph) : 0); }
// the beat-free trajectory (dB re window 0) of an envelope, on a fine grid, windows WIN plus two later ones
export const XWIN = [...WIN, [3, 5], [5, 8]];
const wm = (s, a, z) => (s < 1e-9 ? 1 : (Math.exp(-2 * s * a) - Math.exp(-2 * s * z)) / (2 * s * (z - a)));
export const envTraj = (s1, s2, r) => { const w = XWIN.map(([a, z]) => wm(s1, a, z) + r * r * wm(s2, a, z)); return w.map(x => db(x) - db(w[0])); };
// fit (s1, s2, r) to a target trajectory (dB re window 0, entries 1..): grid then refine
export function fitEnv(D) { let best = null; const tryP = (l1, l2, lr) => { if (l2 > l1) return; const m = envTraj(Math.exp(l1), Math.exp(l2), Math.exp(lr)); let e = 0, n = 0; for (let i = 1; i < D.length; i++) if (isFinite(D[i])) { const d = m[i] - D[i]; e += d * d * (i >= WIN.length ? 0.5 : 1); n++; } e /= n; if (!best || e < best.e) best = { e, l1, l2, lr }; };
  for (let l1 = Math.log(0.05); l1 <= Math.log(100); l1 += 0.25) for (let l2 = Math.log(0.02); l2 <= l1; l2 += 0.25) for (let lr = -6; lr <= 2; lr += 0.4) tryP(l1, l2, lr);
  for (let st = 0.12; st > 0.01; st /= 2) { const b0 = { ...best }; for (const a of [-st, 0, st]) for (const b of [-st, 0, st]) for (const c of [-2 * st, 0, 2 * st]) tryP(b0.l1 + a, b0.l2 + b, b0.lr + c); }
  return { s1: Math.exp(best.l1), s2: Math.exp(best.l2), r: Math.exp(best.lr), e: Math.sqrt(best.e) }; }
const TR = Object.fromEntries(fitted.map(k => [k, F[k].partials.map(q => { const st = q.stereo, r = Math.sqrt((st.rL ** 2 + st.rR ** 2) / 2); return { lf: Math.log(q.hz), v: Object.fromEntries(envTraj(st.s1, st.s2, r).map((x, i) => ['w' + i, x])) }; }).sort((a, b) => a.lf - b.lf)]));
const lawTraj = (k, hz) => XWIN.map((_, i) => (i === 0 ? 0 : localFit(fitted.filter(m => Math.abs(m - k) <= HALF && seg(m) === seg(k) && !(LOO && m === k)).map(m => [m - k, readAt(TR[m], Math.log(hz), 'w' + i)]), HALF)));
const winAvg = (t, y) => WIN.map(([a, z]) => { let e = 0, n = 0; t.forEach((tt, i) => { if (tt >= a && tt < z) { e += y[i]; n++; } }); return n ? e / n : NaN; });
const out = {};
for (const k of Object.keys(F).map(Number).sort((a, b) => a - b)) {
  const ps = partialsOf(k).filter(p => p.hz < 16000), b = takeBands(REF + `${nm(k)}v9.wav`, ps);
  const byN = new Map(F[k].partials.map(q => [q.n, q]));
  const rec = [0, 1].map(c => ps.map((_, j) => winAvg(b.t, b.EC[c][j])));
  const share = ps.map((_, j) => [0, 1, 2, 3].reduce((a, w) => a + (rec[0][j][w] + rec[1][j][w]), 0) || 0), tot = share.reduce((a, x) => a + x, 0);
  const sets = { own: [], ownBF: [], lawEnv: [], lawBeat: [], law: [], lawBF: [], trajBF: [], traj: [], trajOwnBeat: [] };
  ps.forEach((p, j) => { const q = byN.get(p.n); if (!q) { for (const s in sets) sets[s].push(null); return; }
    const st = q.stereo, r = Math.sqrt((st.rL ** 2 + st.rR ** 2) / 2);
    const L = { s1: Math.exp(law(k, p.hz, 's1')), s2: Math.exp(law(k, p.hz, 's2')), r: Math.exp(law(k, p.hz, 'r')), df: Math.exp(law(k, p.hz, 'df')) };
    const own = { ...st };
    const env = (e, beat) => ({ s1: e.s1, s2: e.s2, rL: e.r * beat.kL, rR: e.r * beat.kR, df: beat.df, phL: beat.phL, phR: beat.phR, k: beat.k });
    const TE = fitEnv(lawTraj(k, p.hz));
    const ownBeat = { kL: st.rL / r, kR: st.rR / r, df: st.df, phL: st.phL, phR: st.phR }, lawBeatP = { kL: 1, kR: 1, df: L.df * DFK, phL: PHI, phR: PHI, k: BEATK };
    sets.own.push([own, true]); sets.ownBF.push([own, false]);
    sets.lawEnv.push([env({ s1: L.s1, s2: L.s2, r: L.r }, ownBeat), true]);
    sets.lawBeat.push([env({ s1: st.s1, s2: st.s2, r }, lawBeatP), true]);
    sets.law.push([env({ s1: L.s1, s2: L.s2, r: L.r }, lawBeatP), true]); sets.trajBF.push([env(TE, lawBeatP), false]); sets.traj.push([env(TE, lawBeatP), true]); sets.trajOwnBeat.push([env(TE, ownBeat), true]); sets.lawBF.push([env({ s1: L.s1, s2: L.s2, r: L.r }, lawBeatP), false]); });
  out[k] = {};
  for (const [name, set] of Object.entries(sets)) {
    const g = {}; let cov = 0; ps.forEach((_, j) => { if (set[j]) cov += share[j] / tot; });
    for (const [gn, wins] of GROUPS) { let s = 0, w = 0;
      for (let c = 0; c < 2; c++) ps.forEach((_, j) => { if (!set[j]) return; const [pp, beat] = set[j]; const m = winAvg(b.t, Array.from(b.t, t => Math.max(model(pp, c, t, beat), 1e-12)));
        for (const i of wins) { const rv = rec[c][j][i]; if (!(rv > 0) || db(rv) < db(b.floor[j]) + 10 || !(rec[c][j][0] > 0)) continue;
          const d = (db(m[i]) - db(m[0])) - (db(rv) - db(rec[c][j][0])), wt = share[j] / tot; s += wt * d * d; w += wt; } });
      g[gn] = w ? Math.sqrt(s / w) : NaN; }
    g.cov = cov; out[k][name] = g; }
  process.stderr.write('.');
}
const mean = (sel, s, g) => { const v = Object.entries(out).filter(([k]) => sel(+k)).map(([, o]) => o[s][g]).filter(isFinite); return (v.reduce((a, b) => a + b, 0) / v.length).toFixed(2); };
console.log(`\nHALF ${HALF} PHI ${PHI} LOO ${LOO}: decay guard on the model, per channel, mean early / middle / late`);
for (const s of Object.keys(out[21])) console.log(`${s.padEnd(8)} held-out ${['early', 'middle', 'late'].map(g => mean(k => held.includes(k), s, g)).join(' / ')}   fitted ${['early', 'middle', 'late'].map(g => mean(k => fitted.includes(k), s, g)).join(' / ')}   coverage held ${mean(k => held.includes(k), s, 'cov')}`);
if (process.env.OUT) fs.writeFileSync(process.env.OUT, JSON.stringify(out));
